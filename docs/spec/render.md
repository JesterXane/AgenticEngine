# Render (`engine/render`, crate `engine-render`)

Layer 3 of the architecture in `SPEC.md`. **Decided** (Oct 30): Phase 3a (`DECISIONS.md`, "Render foundation (Phase 3a)" and "Render API"); research in `reports/Phase 3 render audio asset stacks.md`. Steps 1 (the scene graph and backend interface), 2 (the GPU device, offscreen targets, readback and pixel goldens) and 3 (sprites and atlases, `DECISIONS.md`, "Sprites and atlases") are built.

## Colors (`color`)

- **`Color`:** linear light with premultiplied alpha, as f32 components in [0, 1].
    - `Color::linear(r, g, b, a)` premultiplies straight linear components.
    - `Color::srgb8(r, g, b, a)` decodes straight sRGB bytes with the IEC 61966-2-1 curve, using the engine's libm functions, so it is the same on every target.
    - `to_srgb8()` reverses it. All 256 grey levels round-trip exactly, and fully transparent gives `[0, 0, 0, 0]`.
- **`multiply`** tints componentwise.
- **Why premultiplied** (my judgment, approved): no dark fringes on scaled painted edges, and normal and additive drawing share one blend mode.

## Transforms (`transform`)

- **`Transform`:** a translation, a rotation in radians and a scale, applied as scale, then rotate, then translate.
    - The y axis points down, so positive rotation is clockwise on screen.
    - `Transform::lerp` blends translation and scale linearly and rotation the short way round. It gives exactly `a` at 0 and `b` at 1.
- **`Affine`:** `[a, b, c, d, e, f]` with `then_local` (a parent composed with a child) and `apply`.

## Scene graph (`scene`)

- **`Scene`** keeps the game's render nodes between frames. A render-sync system at the end of each simulation step updates them, and render state stays outside the simulation hash.
- **`add(pass, parent, layer, visual, transform)`** returns a generational `Handle` (the engine's `World`).
    - `Pass::World` is drawn through the `View` (center and zoom, from the camera). `Pass::Screen` is in logical viewport pixels, for UI.
    - A parent must be in the same pass.
    - A new node starts where it is, without blending in.
- **Changing nodes:** `set_transform`, `teleport`, `set_visual`, `set_layer`, `set_visible` and `remove` (the whole subtree). Each returns false for a stale handle.
- **Visuals:**
    - `Group` draws nothing and only carries a transform for its children.
    - `Sprite` has a `TextureId`, a source rectangle in texels, a size, an anchor and a tint.
    - `Mesh` has a `MeshId` and a tint.
- **Interpolation:** `begin_step()` copies each node's (and the view's) current transform to its previous one, and `set_*` changes the current. `frame(alpha, viewport)` blends by alpha, so motion is smooth at display rates above the step rate. `teleport` and `teleport_view` skip the blend.
- **Draw order** within a pass: by layer, then tree order (depth-first, a node before its children, siblings and roots in insertion order). Hiding a node hides its subtree.
- **`Frame`:** a world `PassFrame` and a screen `PassFrame`, each with its map to logical viewport pixels and its `DrawItem`s (node, layer, transform, visual) in draw order.

## GPU (`gpu`, Phase 3a step 2)

- **wgpu `=30.0.1`**, re-exported as `engine_render::wgpu`.
    - Native builds compile the DX12, Metal and Vulkan backends.
    - The web build compiles WebGL2 only.
- **`Gpu::new(adapter)`** (async) opens a device with wgpu's WebGL2 limits (`Limits::downlevel_webgl2_defaults`), raised only to the adapter's texture sizes. Code that runs natively therefore also fits the web floor: no storage buffers, 16 KiB uniform bindings.
- **`Target::new(gpu, size)`** is an offscreen `Rgba8UnormSrgb` texture (`TARGET_FORMAT`), stored as sRGB and blended in linear light. `clear(gpu, color)` fills it.
- **`read_rgba(gpu, target)`** (async) returns tightly packed sRGB RGBA bytes, top row first.
    - It copies with rows padded to wgpu's 256-byte alignment, then strips the padding.
    - Natively it blocks on the GPU.
    - In the browser it polls between the page's tasks, using a `setTimeout` wake built from wasm-bindgen and web-sys, because a page can't block on WebGL. Blocking there timed out.

Tests:
- `tests/gpu.rs` (native, WARP and lavapipe) checks the pinned adapters, the WebGL2 limits, clear and readback with unaligned rows, and the triangle goldens.
- `tests/browser.rs` (SwiftShader in headless Chrome) checks the same.

## Images (`image`, step 3)

- **`Image::new(size, rgba)`:** straight-alpha sRGB RGBA8, top row first. It needs a nonzero size and four bytes per pixel.
- **`Image::decode_png(bytes)`** (`png =0.18.1`): every color type is expanded to RGBA8 and treated as sRGB. 16-bit channels keep their high byte, palettes take their tRNS alpha, and gAMA and iCCP are ignored.
- **`premultiply(pixel)`** premultiplies in linear light and stores the result as sRGB again (`Color::to_srgb8_premultiplied`). It uses a 64 KiB table built once, so whole pages stay cheap. Opaque pixels are unchanged.

## Atlases (`atlas`, step 3)

- **`AtlasBuilder::new(mip_levels)`** collects a set of images (`add(id, image)`). The game picks the ids. `default()` uses `DEFAULT_MIP_LEVELS` (4, down to 1/16).
- **Cells:** `padding()` is 2^mip-levels texels. Each image sits in a cell aligned to that, with a border that wide on every side, so no mip level mixes two images. The whole cell is the image's edge texels extruded outwards.
- **Packing (`layout()`):** shelves, tallest cells first (then wider, then the order added). A full shelf starts the next one below; a full page starts a new page.
    - Pages are at most `page_limit()`: `MAX_PAGE` (4096) unless `set_page_limit` lowers it, rounded down to the alignment. Each page shrinks to the smallest aligned size that holds its cells.
    - Errors: an id added twice, an image too big for a page, or borders too wide for the page.
- **`pages(layout)`** draws each page's full-size level: premultiplied sRGB RGBA8.

## Sprites (`sprites`, step 3)

- **`batch(frame, region)`** turns a frame into instances in draw order: the world pass, then the screen pass.
    - Consecutive sprites on the same page share one instanced `Draw`; a page change breaks the batch, and the decided order is never changed.
    - Groups draw nothing. Meshes (until step 4) and sprites whose texture isn't loaded are skipped and counted.
    - **`Instance`** (56 bytes, f32): a 2×3 affine from the unit quad to logical viewport pixels (computed in f64 from the anchor, size, node transform and pass view), the UV rectangle on the page, and the linear premultiplied tint.
    - **`Stats`:** draws, instances and skipped items.
- **`SpriteRenderer`:**
    - **`load_atlas(gpu, builder)`** packs (pages capped at `page_limit(gpu)`, the smaller of 4096 and the device's limit), uploads each page as `Rgba8UnormSrgb`, and renders its mip levels on the GPU. Each level is the average of the 2×2 texels above it, read with `textureLoad` in linear light. It fails if an id is already loaded.
    - **`unload_atlas(handle)`** frees the pages; their ids draw nothing until loaded again.
    - **`render(gpu, frame, viewport, target)`** draws over what the target holds, with premultiplied "over" blending and trilinear filtering, and returns the stats. The logical viewport is stretched over the whole target. Each draw binds its instances at their buffer offset, so draws don't rely on a base instance.
- **Known limit:** quad edges aren't anti-aliased, so an image whose content touches its edge shows stair steps when rotated. Painted art with transparent margins doesn't.

Tests:
- `tests/image.rs`, `tests/atlas.rs` and `tests/sprites.rs` run headless, natively and in the browser.
- The sprite scene (`tests/common/mod.rs`) has two atlases, overlap, a tint, a rotation, a checkerboard at a quarter size (mipmaps) and a screen-pass sprite. It has goldens on WARP, lavapipe (`tests/gpu.rs`) and SwiftShader (`tests/browser.rs`). Sanity checks run before the golden: the stats, the background, the checker at mid grey (188, which needs mipmaps), and the blob drawn on top.

## Backends (`backend`)

`RenderBackend::submit(&Frame)` draws a frame. The test kit's `RecordingBackend` keeps frames, and `describe(&frame)` gives one readable line per item (`docs/spec/testkit.md`).

Tests: `tests/color_transform.rs`, `tests/scene.rs`.

## Open (later 3a steps)

- **4:** lyon shapes.
- **5:** text.
- **6:** camera hookup and timing.
- **7:** the window surface.
- **8:** the sample game drawn.
