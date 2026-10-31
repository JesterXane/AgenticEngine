# Render (`engine/render`, crate `engine-render`)

Layer 3 of the architecture in `SPEC.md`. **Decided** (Oct 30): Phase 3a (`DECISIONS.md`, "Render foundation (Phase 3a)" and "Render API"); research in `reports/Phase 3 render audio asset stacks.md`. Steps 1 (the scene graph and backend interface), 2 (the GPU device, offscreen targets, readback and pixel goldens), 3 (sprites and atlases, `DECISIONS.md`, "Sprites and atlases") and 4 (shapes and the unified renderer, "Shapes") are built.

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

## Shapes (`shapes`, step 4)

- **`Shape`:** parts drawn in order. Each `Part` has a `Path`, a `Style` and a `Paint`. `Part::fill(path, paint)` fills non-zero; `Part::stroke(path, stroke, paint)` strokes.
- **`Path`** (shape units, f32, y down): `move_to`, `line_to`, `quad_to`, `cubic_to`, `arc` (center, radii, sweep and axis rotation, from the current point, as lyon's `arc`), `close` and `extend`. Helpers: `rect`, `rounded_rect`, `circle`, `ellipse`, `polygon` (closed) and `polyline` (open). `flatten(tolerance)` gives `Polyline`s.
- **`Style`:** `Fill(NonZero | EvenOdd)` or `Stroke` (width; join miter, round or bevel; cap butt, square or round; miter limit; optional `Dash`). `Stroke::new(width)` uses lyon's defaults: miter joins, butt caps, miter limit 4.
- **`dash(lines, dash)`:** on and off lengths in shape units, shifted by `offset` (wrapping both ways); an odd pattern repeats to even. Each subpath starts the pattern again, a closed one dashes its closing side, and zero-length dashes are dropped. Each dash is stroked as an open subpath with its own caps.
- **`Paint`:** `Solid(color)`, `Linear { start, end, stops, spread }` or `Radial { center, radius, stops, spread }`, with `Spread::Pad | Repeat | Reflect`.
    - **`ramp(stops)`** bakes a gradient into a 256-texel row: texel i at (i + 0.5) / 256, interpolated in linear light, stored as premultiplied sRGB. It holds the end colors past the first and last stops; equal offsets make a hard stop.
- **`Shape::validate`:** finite path numbers, positive stroke widths, miter limits of at least 1, dash lengths of at least 0 with a positive sum, at least one stop with offsets from 0 to 1 that never decrease, distinct linear ends and a positive radial radius.
- **`tessellate(shape, ramp_rows, tolerance)`** gives one `MeshData` (`MeshVertex`: position, paint and mode, 32 bytes; `u32` indices) with lyon's fill and stroke tessellators. Solid vertices carry their color. Gradient vertices carry their gradient coordinates (linear: the position along it; radial: the offset from the center over the radius), their ramp row, and the kind and spread.
- **Zoom buckets:** `bucket(scale)` is the smallest k (from -8 to 8) with 2^k at or above the drawn scale; `bucket_tolerance(k)` is 0.1 px (`TOLERANCE_PX`) over 2^k. `BucketCache` keeps one value per mesh and bucket and frees it after 120 frames unused (`EVICT_AFTER`).
- **Determinism:** tessellation is render-only. lyon may use std trigonometry for arcs, so native and Wasm vertices could differ; the goldens are per rasterizer.

## Batching (`batch`)

- **`batch(frame, region, mesh_known)`** turns a frame into instances in draw order: the world pass, then the screen pass.
    - A run of consecutive sprites on the same page (`Source::Page`), or of the same mesh at the same zoom bucket (`Source::Mesh`), is one instanced `Draw`. Anything else breaks the batch, and the decided order is never changed.
    - A mesh's bucket comes from the larger axis scale of its view-times-node transform. A mesh at zero or non-finite scale draws nothing and isn't counted.
    - Groups draw nothing. Sprites and meshes whose id isn't loaded are skipped and counted.
- **`Instance`** (56 bytes, f32): a 2×3 affine to logical viewport pixels (computed in f64), a UV rectangle and the linear premultiplied tint. For a sprite the affine maps the unit quad (from its anchor, size, node transform and pass view); for a mesh it maps shape units, and the UVs are unused.
- **`Stats`:** draws, mesh draws, instances and skipped items.

## Renderer (`renderer`)

- **`Renderer::new(gpu)`** uses 4 MSAA samples (`DEFAULT_SAMPLES`). `with_samples(gpu, 1 | 4)` lets a game or quality tier drop to 1; other counts, or 4 on an adapter that can't, are errors.
- **Atlases:** `load_atlas(gpu, builder)` packs (pages capped at `page_limit(gpu)`, the smaller of 4096 and the device's limit), uploads each page as `Rgba8UnormSrgb`, and renders its mip levels on the GPU. Each level is the average of the 2×2 texels above it, read with `textureLoad` in linear light. It fails if an id is already loaded. `unload_atlas(handle)` frees the pages; their ids draw nothing until loaded again.
- **Shapes:** `add_shape(gpu, id, shape)` validates and test-tessellates the shape and stores each gradient's ramp row. It fails if the id is taken. Ramp rows live in one texture that doubles when full, uploading every row again. `remove_shape(id)` frees the shape, its rows and its meshes. Meshes are tessellated per zoom bucket on first use and freed after 120 frames unused (`cached_meshes()` counts them).
- **`render(gpu, frame, viewport, target, clear)`** clears to `clear`, draws the batches with premultiplied "over" blending, and returns the stats.
    - With 4 samples it draws into an MSAA target (kept until the target size changes) and resolves into `target`.
    - The logical viewport is stretched over the whole target.
    - Sprites sample their page trilinearly. Meshes take solid colors from their vertices, or sample their ramp row after the spread folds the gradient position into 0 to 1 (pad clamps, repeat wraps, reflect mirrors).
    - Each draw binds its instances at their buffer offset, so draws don't rely on a base instance.
- **Edges:** with 4 samples, shape and rotated sprite edges are smoothed. With 1 sample they show stair steps.

Tests:
- `tests/image.rs`, `tests/atlas.rs`, `tests/shapes.rs` and `tests/batch.rs` run headless, natively and in the browser.
- Two scenes (`tests/common/mod.rs`) have goldens on WARP, lavapipe (`tests/gpu.rs`) and SwiftShader (`tests/browser.rs`). Sanity checks run before each golden.
    - **Sprites** (1 sample): two atlases, overlap, a tint, a rotation, a checkerboard at a quarter size (mipmaps) and a screen-pass sprite. The checks cover the stats, the background, the checker at mid grey (188, which needs mipmaps), and the blob drawn on top.
    - **Shapes** (1 and 4 samples): a gradient panel with a round-joined outline, a reflecting radial orb, an even-odd star, a dashed zigzag with square caps, a small circle drawn 8× bigger, repeating stripes and two rotated sprites. The checks cover the stats, the star's empty middle, the colors, and that 4 samples add more than 50 edge shades.

## Backends (`backend`)

`RenderBackend::submit(&Frame)` draws a frame. The test kit's `RecordingBackend` keeps frames, and `describe(&frame)` gives one readable line per item (`docs/spec/testkit.md`).

Tests: `tests/color_transform.rs`, `tests/scene.rs`.

## Open (later 3a steps)

- **5:** text.
- **6:** camera hookup and timing.
- **7:** the window surface.
- **8:** the sample game drawn.
