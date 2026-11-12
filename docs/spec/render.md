# Render (`engine/render`, crate `engine-render`)

Layer 3 of the architecture in `SPEC.md`. **Decided** (Oct 30): Phase 3a (`DECISIONS.md`, "Render foundation (Phase 3a)" and "Render API"); research in `reports/Phase 3 render audio asset stacks.md`. Steps 1 (the scene graph and backend interface), 2 (the GPU device, offscreen targets, readback and pixel goldens), 3 (sprites and atlases, `DECISIONS.md`, "Sprites and atlases") 4 (shapes and the unified renderer, "Shapes") 5a (MSDF text, "Text, part a") 5b (runtime text, "Text, part b") 6 (camera, render scale and timing) 7 (presenting, with the window surface in `engine-host`) and 8 (the sample game drawn: the 3a gate, met Oct 31) are built.

## Colors (`color`)

- **`Color`:** linear light with premultiplied alpha, as f32 components, usually in [0, 1]. Color above 1 is light brighter than white: kept in HDR, clamped by 8-bit targets.
    - `Color::linear(r, g, b, a)` premultiplies straight linear components.
    - `Color::srgb8(r, g, b, a)` decodes straight sRGB bytes with the IEC 61966-2-1 curve, using the engine's libm functions, so it is the same on every target.
    - `to_srgb8()` reverses it. All 256 grey levels round-trip exactly, and fully transparent gives `[0, 0, 0, 0]`.
- **`multiply`** tints componentwise.
- **Why premultiplied** (my judgment, approved): no dark fringes on scaled painted edges, and normal and additive drawing share one blend mode.

## Transforms (`transform`)

Since 3c-A step 2a the module lives in `engine-core` (`engine_core::transform`), so bones can use it (`DECISIONS.md`, track G "M6 rest", Q16 A); `engine_render::transform` re-exports it, so every path and behaviour is unchanged. `docs/spec/core.md` points here.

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
    - `Text` has a `TextId` (laid out by the renderer's `set_text`) and a tint, drawn from the node's origin in text units.
    - `Light` (world pass only; the scene leaves it out of the screen pass) adds into its layer group's light buffer and draws nothing in the scene. `Ray` is a shaft of light drawn additively (see "Lighting I").
    - `Distortion` (world pass only) bends what's behind it in its layer group and draws nothing itself (see "Distortion and sway").
- **Camera:** `View::from_camera(&camera)` is the engine camera's view center (shake offset included), zoom and distance. A render-sync system passes it to `set_view` each step, or to `teleport_view` on a cut. `view.shaken(sample)` adds a trauma shake's offset to the center and its roll to the rotation (`engine_core::shake`).
- **`View::new(center, zoom)`** makes a flat view (no distance); every `View` in the engine, its tests and examples is made this way or by struct update, so new fields don't break them (`DECISIONS.md`, 2026-11-09, "Track G wave 1, the builders' questions"). `distance` (see "Depth and perspective") blends between steps where both steps have one; one set with none before holds over the step.
- **Rotation** (3b-C step 5, `DECISIONS.md`, "3b-C step 5"):
    - `View::rotation` is the camera's roll in radians about its center. Positive turns the camera clockwise, so the world turns counterclockwise on screen.
    - `matrix` turns the world by −rotation, then zooms. The frame blends the angle straight between steps; past a full turn, a game sets the next angle on from the last, or teleports.
    - Every layer group turns by the same angle, whatever its parallax. The screen pass stays upright.
    - `world_bounds(viewport)` is the world box around the turned viewport, which covers its corners.
    - Fog (5b) turns with the world. Each pass's globals carry the world's up on screen (`batch::up_on_screen`, (0, 1) level). The sprite, mesh and text shaders measure their fog coordinate along it, and fog heights are mapped as distances along it, so a band stays level in the world.
    - Water (5c) mirrors across its line as the line turns with the world. Each water pixel carries the point on the line straight up the water from it and the water's down direction on screen. The mirror is the point opposite across that line, kept above it. A source off any side of the scene reflects nothing when turned (only off the top when level). GI's water mirror uses the same line.
    - GI (5d) is computed in a world-aligned domain, so its sky from above and everything it lights turn with the world. A turned view's domain covers the viewport's diagonal on both axes, the same at every angle, so spinning never remakes its targets. GI's read and debug views map each group UV to the domain through the full inverse of the view: `taps[8]` holds the linear part, through `turned_offscreen`.
    - Mapped art (normal and six-way) turns with the world. The sprite shader turns each art normal into the light buffers' screen axes for 3b's point lights (`normal_on_screen`). GI's direction, in the world's axes like the art, is read through the full screen-to-domain map (the direction uniform's `linear`). Its height-shadow walk is turned into screen axes (`world_to_screen`). All of these reduce to the level case at angle 0.
    - Distortion and motion blur (5e): a texture distortion's painted red and green offsets run along the world's x and up on screen (`distortion::texture_offset_on_screen`, through `globals.up`), so they turn with the world. Ring and haze offsets are radial and isotropic, and motion blur's velocities come from the full step affines, so rotation already passes through them.
- **Interpolation:** `begin_step()` copies each node's (and the view's) current transform to its previous one, and `set_*` changes the current. `frame(alpha, viewport)` blends by alpha, so motion is smooth at display rates above the step rate. `teleport` and `teleport_view` skip the blend.
- **Lighting:** `set_lighting(ranges)` and `teleport_lighting(ranges)` set the world's ambient light ranges (checked by `light::validate`), blended or cut between steps like fog; `lighting()` gives them. `set_lit(handle, amount)`: how much light and ambient change a node, 0 (emissive) to 1 (the default), clamped, NaN counting as 1. `set_time(seconds)` and `teleport_time(seconds)`: the scene's time, blended between steps, for animated looks such as rays' dust.
- **Clocks** (`DECISIONS.md`, "3c step 1b"): `set_real_time(seconds)` and `teleport_real_time(seconds)` set the scene's real time beside it, blended the same way; the frame carries both (`Frame::time`, `Frame::real_time`). `set_clock(handle, Some(Clock::Real))` makes a node and its subtree animate by the real time, so they run on through slow motion and hit-stops; a node below can set its own, and `None` inherits again. `Clock::Scaled` is the default. Each `DrawItem` carries its resolved `time`, which its particles, rays, haze, ripples, glints, sway and light flicker read. Mesh pen boil stays on the scaled time.
- **Flash** (`DECISIONS.md`, "3c step 2, flash"): `set_flash(handle, Some(Flash { color, amount }))` (checked by `Flash::check`: amount 0 to 1, colour finite and at least 0; `Flash::white(amount)`) mixes what a sprite, mesh or text node draws toward the colour by the amount, after its lighting and fog, keeping its alpha and shape. Children inherit it unless they set their own (amount 0 for none), and `None` inherits again. It isn't blended between steps: the game sets the amount each step. It reaches the GPU as each instance's `flash` field (colour, amount): sprite and mesh instances are 168 bytes (attribute 11) and glyphs 152 (attribute 9). GI's passes ignore it.
- **Screen flash** (`DECISIONS.md`, "3c step 2, flash"): `set_screen_flash(ScreenFlash { color, amount })` and `teleport_screen_flash` (checked: amount and colour finite and at least 0; `ScreenFlash::OFF` by default, blended between steps; `Frame::screen_flash`). It adds `color × amount` of light to the whole world image before bloom, exposure and tone mapping: the final pass adds it to the scene it reads, and the first bloom downsample to every tap, which is the same as adding it to the scene and the bloom source. It glows and never reaches pure white through the tone map. The screen pass draws after the final pass, so the UI is untouched. In 8-bit a flash that adds light runs the final pass, as an exposure does.
- **Node trails** (`trail`; `DECISIONS.md`, "3c step 5, ribbons, trails and smears"): `set_trail(handle, Some(Trail { offset, seconds, width, color, fade, art, glow, texture }))` (checked by `Trail::check`; `Trail::new(seconds, color)` is a soft stretched strip from the origin, 4 units to 0 wide, fading out) keeps a history of where the trailed point (`offset`, in the node's space) was. Each `begin_step` records the point's place in its pass's space as the last step left it, stamped with the node's clock time (its own or the nearest above it), by `record`: a time the same as the newest replaces it (hitstop holds the trail), an earlier time starts again (a rewind), and past `MAX_TRAIL_SAMPLES` (64) the oldest goes. `teleport` of the node and `set_trail` start the history afresh; a teleport of a node above it does not (my choice; it streaks). A frame's item carries `trail: Option<TrailDraw>`, its points from `trail_points`: the head where the point is now at the item's time, the kept places older than that within `seconds`, newest first, and the tail end placed between the two kept places either side of `now − seconds`. Each point's `f` is its age over the seconds: width from head to tail by `f`, colour × (1 − fade × f), and u is f (stretched) or the distance back from the head over the tile length (tiled). Fewer than two points draw nothing. A trailed group gets an item for its trail alone. **Drawing** (step 5d): batching gives a trailed item, just before its own visual, a particle instance in its pass's space (`trail_instance`) with one slot drawing a quad between each two points; its row holds its colour (texel 4), ribbon kind 3 and its point count (texel 10), its widths and fade (11), its tile length (12), and from `TRAIL_POINT_TEXEL` (13) each point's place, `f` (`RibbonPoint::f`) and u. The particle vertex shader joins the stored points as it joins a particle trail's, so trails take every particle pipeline (lit, velocity, GI) with no pipeline of their own. Checked on the RTX 5070 Ti: `juice-shots` swings a blade with a trail from its tip and checks each segment's middle against the frame's points: all drawn, 0 stray pixels, at four times; the glassworks renders are byte-identical to step 5b's.
- **Smears** (`smear`; `DECISIONS.md`, "3c step 5, ribbons, trails and smears"): `set_smear(handle, Some(Smear { stretch, frames }))` (checked by `Smear::check`; `Smear::stretch(seconds)` has no frames) on a sprite node. Every draw item carries `velocity`: how far its origin moved from the previous step's place to the current one in its pass, over its clock's time for that step (0 when the clock held, so hitstop smears nothing). Batching draws a smeared sprite through `smeared`: the fastest `SmearFrame { speed, texture, source }` the speed reaches replaces its art (size and anchor kept) and nothing stretches; with none reached, its transform is stretched along the motion about its origin (I + k·d·dᵀ) so its extent that way grows by speed × `stretch` world units, with no squash across. Other visuals ignore a smear. My details: the speed from the step's motion, the stretch about the origin, and the fastest frame winning. Not yet checked on a GPU (`a_smeared_sprite_stretches_along_its_motion` waits for the owner's go-ahead); its GPU path is the sprite's, with the transform or art swapped.
- **Motion blur:** `set_motion_blur(blur)` and `teleport_motion_blur(blur)` (checked; blended between steps with the samples cut; `motion_blur()` gives it), off by default. Each `DrawItem` also carries its transform at the previous and current steps (`previous`, `current`), each `PassFrame` its views at both (`views`; identity for the screen pass), and the `Frame` the camera's `View` at both (`views`); layer groups see both through their parallax and zoom (see "Motion blur").
- **Sway and wind:** `set_sway(handle, Option<Sway>)` (checked; `Ok(false)` for a stale handle) makes a sprite node sway; `set_wind(wind)` and `teleport_wind(wind)` set the wind every sway swings in (blended between steps; `wind()` gives it). The world `PassFrame` carries the interpolated wind (the screen pass's is calm), and each `DrawItem` its node's sway.
- **Finish:** `set_finish(finish)` and `teleport_finish(finish)` (checked by `Finish::check`), blended between steps (see "Final pass"); `finish()` gives it. `Finish::DEFAULT` tone maps and dithers.
- **Bloom:** `set_bloom(bloom)` and `teleport_bloom(bloom)` (checked by `Bloom::check`; a bad setting is an error and leaves bloom as it was), blended between steps with the mip count cut; `bloom()` gives it. Off by default (see "Bloom").
- **Fog:** `set_fog(ranges)` and `teleport_fog(ranges)` set the world's fog ranges (checked by `fog::validate`; a bad range is an error and leaves the fog as it was), and `fog()` gives them. Frames blend fog from the previous step when the ranges cover the same layers, and cut to the new ones otherwise (see "Blur and fog").
- **Draw order** within a pass: by layer, then tree order (depth-first, a node before its children, siblings and roots in insertion order). Hiding a node hides its subtree.
- **Sorted layers:** world layers the game sorts draw back to front by a key instead of tree order (see "Z and sorting").
- **`Frame`:** a world `PassFrame` and a screen `PassFrame`, each with its map to logical viewport pixels, its `DrawItem`s (node, layer, transform, visual, lit amount) in draw order and its fog and ambient light ranges (none for the screen pass), plus the interpolated `View` the world pass was made with (`View::matrix(viewport)` is its map), the interpolated scene time and the interpolated bloom and finish.

## GPU (`gpu`, Phase 3a step 2)

- **wgpu `=30.0.1`**, re-exported as `engine_render::wgpu`.
    - Native builds compile the DX12, Metal and Vulkan backends.
    - The web build compiles WebGPU and WebGL2 (3b-P step 1).
- **`Gpu::new(adapter)`** (async) opens a device with limits by tier (below): WebGL2 with wgpu's WebGL2 limits (`Limits::downlevel_webgl2_defaults`) raised only to the adapter's texture sizes; WebGPU and native with the adapter's own limits. It also requests the timestamp-query features the adapter has, for GPU timing (WARP and lavapipe have all three; WebGL2 none), and `RG11B10UFLOAT_RENDERABLE` where the adapter has it, for the HDR scene target. Code meant for the WebGL2 tier must still fit its floor: no storage buffers, 16 KiB uniform bindings.
- **Device loss:** `Gpu::new` sets the device's lost callback; `gpu.is_lost()` polls and reports it. wgpu-core 30.0.1 calls that callback only once a lost device's queued work is done (`Device::maintain`), and meanwhile makes new resources invalid without an error. Rendering on a lost device doesn't panic: GPU timing, the one part that maps buffers each frame, turns itself off for good once the loss is seen or its readback fails inside a validation error scope.
- **`Target::copy_from(gpu, source, at)`** copies a same-format target into this one with its top-left texel at `at` (failing if it doesn't fit), for frames composed from tiles; targets can be copied into (`COPY_DST`) for it.
- **`Target::new(gpu, size)`** is an offscreen `Rgba8UnormSrgb` texture (`TARGET_FORMAT`), stored as sRGB and blended in linear light. `clear(gpu, color)` fills it.
- **`read_rgba(gpu, target)`** (async) returns tightly packed sRGB RGBA bytes, top row first.
    - It copies with rows padded to wgpu's 256-byte alignment, then strips the padding.
    - Natively it blocks on the GPU, for at most `GPU_WAIT_LIMIT` (60 s): a stalled device fails with "waiting for the GPU: it didn't finish within 60 s" (`wait_error`) instead of hanging a test run.
    - In the browser it polls between the page's tasks, using a `setTimeout` wake built from wasm-bindgen and web-sys, because a page can't block on WebGL. Blocking there timed out.

Tests:
- `tests/gpu.rs` (native, WARP and lavapipe) checks the pinned adapters, the adapter's own limits, clear and readback with unaligned rows, and the triangle goldens; and that frames rendered on a destroyed device, before anything notices, don't panic, that `is_lost` reports the loss once the queued work is done, and that GPU timing is then off.
- `tests/browser.rs` (headless Chrome) checks the same on SwiftShader's WebGL2, and on WebGPU in `cargo xtask check`'s WebGPU step.

## Tiers and capabilities (`gpu`, sub-phase 3b-P steps 1 and 2)

- **`Gpu::tier()`:** `WebGl2`, `WebGpu` or `Native`, from the adapter's backend; the only place that reads it (`DECISIONS.md`, "3b-P sequencing and step 1").
- **`Gpu::capabilities()`:** the tier and what the opened device can do: `float_targets` (`Rg16Float` renders, blends and filters), `compute` (the device runs compute shaders with storage buffers: WebGPU and native), `timestamps`, `bc`, `astc`, `etc2` (the device's features) and `color_attachments` (its limit).
- **The renderer** keys distortion to `float_targets` and motion blur to "not WebGL2, with float targets and two color attachments" (`DECISIONS.md`, "Motion blur"). HDR keeps its own format probe (`hdr_support`).
- **Web backends:** the web build compiles wgpu's WebGPU backend beside WebGL2; the host tries WebGPU first (`docs/spec/host.md`).
- **Limits** (step 2): WebGL2 devices open with the WebGL2 limits raised to the adapter's texture sizes; WebGPU and native devices with the adapter's own limits, so compute, storage buffers and storage textures work there (`DECISIONS.md`, "3b-P step 2"). There is no engine compute API yet: it comes with its first real user.
- **`read_buffer(gpu, buffer)`** (async) reads a buffer (`COPY_SRC`) back once the GPU has written it, waiting like `read_rgba`.
- **Portable WGSL:** Chrome's WGSL compiler rejects `*` mixed with `^` without parentheses, which wgpu's native compiler accepts; the rays shader's noise hash broke every lit WebGPU frame until parenthesized (the meaning is unchanged: the native goldens held).

Tests: `tests/gpu.rs` (the native tier and its capabilities, the adapter's own limits, and the first compute test: a kernel filling a storage buffer with `i * i + 7` and one writing a 16x16 `Rgba8Unorm` storage texture, read back exactly on WARP and lavapipe), `tests/browser.rs` (each web tier and its capabilities and limits, and the compute test on WebGPU, none on WebGL2), `tests/browser_look.rs` (motion blur off on WebGL2 and on on WebGPU). Every browser pixel test also has a WebGPU golden on the pinned GPU (`docs/spec/testkit.md`).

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
- **Light maps:** `add_lit(id, image, [a, b])` adds an image with its six-way light maps, each its size (a mismatch is a layout error), in Unity's layout ([VFX Graph manual](https://docs.unity3d.com/Packages/com.unity.visualeffectgraph@17.0/manual/six-way-lighting.html)): A holds right, top and back; B holds left, bottom and front, with an emissive mask in alpha. `LightMaps::pack([right, top, back, left, bottom, front], emissive)` builds them from greyscale images (their red channel). A page with any lit art gets `maps`: two map pages laid out like it, linear RGBA8 (not premultiplied), extruded like color, with A's alpha set to 255 where art has maps and 0 elsewhere.

- **Normal art:** `add_normal(id, image, normal_map, height_map)` adds an image with a normal map (each of x, y, z as 0.5 + v / 2, y up; a normal pointing away is treated as sideways) and an optional height map (its red channel), each its size. `LightMaps::pack_normal` packs them into the same two map pages: A right, top, height; B left, bottom, front, no emissive mask. `Placement::normal` and `Region::normal` say which kind an image is, and its instances carry a negative lit amount. Under 3b's point lights it shades by the half-axis rule, as six-way art painted from the same normal does. Not in packed atlases yet (`DECISIONS.md`, "3b-GI M7, normal art").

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

## Text (`text`, step 5a)

- **Fonts are baked offline** by `cargo xtask bake-font [<font.ttf> <out-stem> [<chars.txt>]]` (`xtask/src/font.rs`). With no arguments it bakes the engine's default font, Noto Sans Regular (`assets/fonts/`, SIL OFL 1.1), into `assets/fonts/noto-sans.msdf.txt` and `noto-sans-0.msdf.png`.
    - Glyphs are 48 texels per em with an 8-texel distance range, padded by half the range. Pages are at most 1024 texels.
    - Kerning is baked by shaping every character pair with harfrust (ligatures off), so no shaper ships at run time.
    - The metrics file is our own line format, documented in `text.rs`: em size, range, ascender, descender, line gap, pages, glyphs (advance, plane rectangle in em units, page and atlas rectangle in texels) and kerning pairs.
- **`Font::parse(metrics)`** reads a baked font. Errors name their line; a font without a .notdef glyph, or with a glyph off its page, is an error. `glyph(c)` falls back to `notdef()`; `kerning(a, b)` and `line_advance()` are in em units; `reach()` is how far the field extends past an edge.
- **`TextSpec`:** font, string, size (text units per em), color, `Align::Left | Center | Right`, optional wrap width, line height (times the font's line advance), anchor (0 to 1 within the text's box), optional `Outline { width, color }` and optional `Shadow { offset, blur, color }`. `TextSpec::new(font, string, size)` is white, left-aligned, unwrapped, line height 1, anchored at the top left.
- **`layout(font, spec)`** gives a `TextLayout`: each drawn glyph's quad in text units, page and UVs; the box size; the line count; and the style in atlas texels.
    - Pens advance by glyph advances plus kerning. `\n` starts a line. With a wrap width, words (split at spaces) fill each line greedily, and a word wider than the box gets a line of its own.
    - Each line is aligned in the box (the wrap width, or else the widest line), and the anchor moves the box around the node's origin.
    - Missing characters draw .notdef. Spaces advance without drawing.
    - Errors: a size or line height that isn't positive, or an outline plus shadow blur wider than the font reaches (4 texels: 1/12 em for the default bake).

## Runtime text (`runtime_text` and `glyphs`, step 5b)

- **The `runtime-text` feature** (on by default) adds cosmic-text `=0.19.0` with only `std` and `swash`, so no system fonts are read. It adds about 1.4 MB of wasm code (measured on a -O3 test binary). An MSDF-only game turns default features off. engine-testkit and xtask depend on engine-render without default features, so `--no-default-features` really reaches its tests.
- **`RuntimeFonts`** holds one cosmic-text font system. `add(bytes)` returns the family name; a font added later fills in characters the named one lacks.
    - `line_metrics(family)` gives the ascender and line advance in em, from swash's metrics. They match the baked font's for Noto Sans.
    - `shape(family, spec)` shapes with harfrust through cosmic-text (kerning, ligatures, marks, bidi), wraps words at the box width, and places baselines, alignment and the anchor exactly as the MSDF layout does. Whitespace is left out of the glyphs. It applies the same checks as the MSDF path, with a reach of 1/12 em (`REACH_EM`).
    - `rasterize(glyph, bucket)` has swash draw the glyph unhinted at 4× the bucket. The coverage becomes a signed distance field, is shrunk back to the bucket, and is encoded like the baked MSDF in all three channels, with a range of bucket / 6 texels. A glyph with no ink gives none.
- **`glyphs`** (built either way): `distance_field` is an exact Euclidean distance transform (Felzenszwalb and Huttenlocher), with pixels inside from coverage 128 up. Then `downsample`, `encode_field`, `size_bucket` (drawn pixels per em rounded up to a power of two, 8 to 256), and `ShelfPacker` for glyph pages.
- **In the renderer:**
    - `add_runtime_font(id, bytes)` registers a runtime font; font ids are shared with baked fonts. `set_text` with a runtime font shapes the text once.
    - Before each frame is batched, every runtime text gets a layout for the bucket it's drawn at, made from its glyphs' fields packed into runtime glyph pages (1024 texels, at most 4, as `Rgba8Unorm`).
    - When the pages fill, they are cleared at most once a frame and filled again. Glyphs that still don't fit are left out of that frame. `set_runtime_glyph_pages(size, count)` changes the pages (and clears them); `runtime_glyph_resets()` counts the clears.
    - Layouts unused for 120 frames are freed (`cached_text_layouts()`). `text_layout(id)` shows baked layouts only.
- **Batching** passes each text's drawn scale to the text lookup, so the renderer can pick the bucket. Runtime glyphs draw through the MSDF pipeline, so outline, shadow, rotation, tint, MSAA and draw order all work.
- **Scripts:** the tests cover Latin (kerning, the fi ligature, a combining accent) and runic fallback from `assets/fonts/runic/` (Noto Sans Runic, 9,808 bytes, SIL OFL 1.1, the same pinned commit). Other scripts need their own fonts.

## Batching (`batch`)

- **`batch(frame, region, mesh_known, text)`** turns a frame into instances in draw order: the world pass, then the screen pass. `batch_passes(passes, ...)` does the same for any list of passes. Each item animates at its own time (`DrawItem::time`, from its node's clock).
- **`Batches::append(other)`** adds another batch's draws after these, never merged with them, with their instance ranges shifted past these instances, and returns the added draws' range. The renderer batches each layer group and the screen pass this way, into one instance upload.
    - A run of consecutive sprites on the same page (`Source::Page`), or of the same mesh at the same zoom bucket (`Source::Mesh`), is one instanced `Draw`. Anything else breaks the batch, and the decided order is never changed.
    - A mesh's bucket comes from the larger axis scale of its view-times-node transform. A mesh at zero or non-finite scale draws nothing and isn't counted.
    - Groups draw nothing. Sprites, meshes and texts whose id isn't loaded are skipped and counted.
    - **Text** adds one `TextInstance` (136 bytes) per drawn glyph, in its own list, with draws on `Source::Font` pages. A shadow draws all of a text's glyphs first, moved by its offset. Each instance carries the fill and outline colors (times the tint), and the font range, screen pixels per atlas texel (from the drawn scale), outline width and blur, in texels.
- **`Instance`** (152 bytes, f32; then 16 bytes of sway (a swaying sprite's free-end shift over its width, stiffness, segments and whether its top is free, all 0 without sway), 24 of the step's motion (the current step's affine through the pass's current view, less the previous step's: all 0 for still items, lights and other instances without motion), and 8 of the node's gloss (strength and sharpness, all 0 without; `docs/spec/glints.md`)): a 2×3 affine to logical viewport pixels (computed in f64), a UV rectangle, the linear premultiplied tint, the layer's ambient and the node's lit amount (all 0 where unlit), and the layer's fog: its color and desaturation, and its two heights (mapped into logical viewport pixels through the pass's view, which never rotates) with the amounts there. For a sprite the affine maps the unit quad (from its anchor, size, node transform and pass view); for a mesh it maps shape units, and the UVs are unused. Text instances carry the same fog. Items with no fog range, and every screen-pass item, get all-zero fog.
- **Lights** go in their own draws (`light_draws`), batched after each pass's items so they never break the items' draws: point lights as `LightInstance`s (48 bytes: center, radius and core in viewport pixels, color, and the direction with the cone's cosines, or -2 and -1 without a cone) on `Source::Lights`; shape lights as sprite and mesh instances with their tint and no fog or lighting; light rays as `RayInstance`s (72 bytes: the unit square's affine, color, the widths over the wider one, softness and dust amount, and dust cells along, across and scrolled) on `Source::Rays`. Scene rays are item draws on `Source::Rays`. Lights and rays that fail their check are skipped and counted.
- **Sway and distortion:** swaying sprites draw apart on `Source::SwayPage` (as strips). Distortion nodes go in `distortion_draws` as `DistortionInstance`s (72 bytes: the unit quad's affine, a texture's UVs, the kind and strength in viewport pixels and a haze's cells or a ring's radius and width over its half-side, and a haze's drift) on `Source::Distort` (haze and ring) or `Source::DistortPage` (texture); bad ones are skipped and counted.
- **`Stats`:** draws (light and distortion draws too), mesh draws, instances (every kind) and skipped items.
- **Pixel-art snapping** (3b-C step 2, `DECISIONS.md`, "3b-C step 2"):
    - A sprite whose `Region::nearest` is set (its atlas samples nearest) has its corner moved to the nearest whole art pixel. One art pixel is the sprite's drawn width or height over its source texels.
    - The grid is fixed in the world: it starts at the pass view's image of the world origin, rounded to a whole device pixel. So all pixel art shares one grid while the camera moves smoothly, a device pixel at a time.
    - `batch_passes_at(passes, time, device_scale, ...)` takes the target's device pixels per logical viewport pixel; the renderer passes its target's. `batch` and `batch_passes` snap with 0, which leaves the grid's origin unrounded. `snap_to_art_pixels(affine, texels, Snap)` is the rule.
    - Rotated or sheared sprites, and everything that isn't a nearest sprite, are left where they are. GI's own batching doesn't snap.
    - A layer group at a render scale other than 1 isn't pixel-exact.
    - Tests: `tests/batch.rs` (the grid, the camera, nearest only) and `tests/gpu.rs` (only source texels under fractional scroll with 4× MSAA).

## Renderer (`renderer`)

- **`Renderer::new(gpu)`** uses 4 MSAA samples (`DEFAULT_SAMPLES`). `with_samples(gpu, 1 | 4)` lets a game or quality tier drop to 1; other counts, or 4 on an adapter that can't, are errors.
- **Atlases:** `load_atlas(gpu, builder)` packs (pages capped at `page_limit(gpu)`, the smaller of 4096 and the device's limit), uploads each page as `Rgba8UnormSrgb`, and renders its mip levels on the GPU. Each level is the average of the 2×2 texels above it, read with `textureLoad` in linear light. It fails if an id is already loaded. `unload_atlas(handle)` frees the pages; their ids draw nothing until loaded again.
- **Sampling per atlas** (3b-C steps 1 and 3, `DECISIONS.md`, "3b-C step 1" and "3b-C step 3"):
    - `AtlasBuilder::set_sampling(Sampling::Linear | Sampling::Nearest)` picks how its sprites are sampled. Linear is the default. Nearest is for pixel art.
    - A nearest page binds the linear sampler with its page uniform's y set to 1. The sprite shader then reads its color sharp-bilinear: each texel solid, blended over one device pixel at its edges.
        - At a whole number of device pixels per texel on the texel grid (`Fit::Integer` with snapping), that is exactly the nearest result: whole blocks.
        - At a scale such as 4.5×, or rotated or scaled, texels look even and edges stay smooth.
        - Light maps and GI's reads of the page stay plain linear.
    - `set_atlas_sampling(gpu, handle, sampling)` changes a loaded atlas, packed ones included, by rebinding its pages. It is false if the atlas isn't loaded.
    - Pixel art draws at the window's resolution, and GI, fog, bloom and blurs stay smooth over it, by the owner's choice.
    - **Exact colours** (`DECISIONS.md`, "3b-C gate, exact colour"): every device pixel is one of the art's colours only in 8-bit, with the finish's tone map and dither off. HDR's `Rg11b10Ufloat` scene target moves some 8-bit colours down a level (13 to 16% of the gate scene's pixels on an RTX 5070 Ti). So a pixel-art game that needs exact colours turns HDR off (`set_hdr(gpu, false)`), as `examples/pixel-camera` does.
    - Tests: in `tests/gpu.rs`, the nearest checker drawn 4× (whole blocks), the sampling change, and sharp-bilinear at 4.5×.
- **Shapes:** `add_shape(gpu, id, shape)` validates and test-tessellates the shape and stores each gradient's ramp row. It fails if the id is taken. Ramp rows live in one texture that doubles when full, uploading every row again. `remove_shape(id)` frees the shape, its rows and its meshes. Meshes are tessellated per zoom bucket on first use and freed after 120 frames unused (`cached_meshes()` counts them).
- **Text:** `add_font(gpu, id, font, pages)` uploads a baked font's decoded page PNGs as `Rgba8Unorm` (distances, never premultiplied), and fails if the id is taken or the pages don't match the metrics. `set_text(id, spec)` lays a text out (replacing any with that id) and fails if its font isn't added; `remove_text(id)` and `text_layout(id)`.
- **`render(gpu, frame, viewport, target, clear)`** clears to `clear`, draws the batches with premultiplied "over" blending, and returns the stats.
    - With 4 samples it draws into an MSAA target (kept until the target size changes) and resolves into `target`.
    - The logical viewport is stretched over the whole target.
    - Sprites sample their page trilinearly. Meshes take solid colors from their vertices, or sample their ramp row after the spread folds the gradient position into 0 to 1 (pad clamps, repeat wraps, reflect mirrors).
    - Glyphs take the median of the page's three channels as the signed distance and turn it into coverage over one screen pixel (or over the blur, for a shadow). The outline is the edge moved out by its width, under the fill.
    - Each draw binds its instances at their buffer offset, so draws don't rely on a base instance.
- **Edges:** with 4 samples, shape and rotated sprite edges are smoothed. With 1 sample they show stair steps.

Tests:
- `tests/image.rs`, `tests/atlas.rs`, `tests/shapes.rs`, `tests/text.rs`, `tests/glyphs.rs`, `tests/runtime_text.rs` (with the feature) and `tests/batch.rs` run headless, natively and in the browser.
- Four scenes (`tests/common/mod.rs`) have goldens on WARP, lavapipe (`tests/gpu.rs`) and SwiftShader (`tests/browser.rs`). Sanity checks run before each golden.
    - **Sprites** (1 sample): two atlases, overlap, a tint, a rotation, a checkerboard at a quarter size (mipmaps) and a screen-pass sprite. The checks cover the stats, the background, the checker at mid grey (188, which needs mipmaps), and the blob drawn on top.
    - **Shapes** (1 and 4 samples): a gradient panel with a round-joined outline, a reflecting radial orb, an even-odd star, a dashed zigzag with square caps, a small circle drawn 8× bigger, repeating stripes and two rotated sprites. The checks cover the stats, the star's empty middle, the colors, and that 4 samples add more than 50 edge shades.
    - **Text** (1 and 4 samples): small text, big text with an outline and a soft shadow, a rotated line, and a wrapped, centered paragraph. The checks cover the stats, the fill color in the middle of the big I, and enough outline, shadow and rotated-line pixels.
    - **Runtime text** (1 and 4 samples, with the feature): the same texts shaped at run time, plus a ligature, an accent, runes from the fallback font and text drawn 4× bigger. The checks count fill, outline, shadow, rotated-line and zoomed-text pixels. On WARP and lavapipe its 1-sample and 4-sample images are identical, since every glyph quad's edge is fully transparent padding.
- GPU tests also cover runtime font errors, per-bucket layouts and their eviction, and clearing full glyph pages.

## Layer groups and HDR (`groups`, `renderer`, Phase 3b step 1)

- **`LayerGroup { layers, scale, parallax, zoom, blur, bloom }`:** a range of world layers drawn into its own offscreen target. `LayerGroup::new(layers)` has scale 1, parallax (1, 1), zoom 1, no blur and bloom 1 (how much it feeds bloom; implicit groups feed 1). `view(camera_view)` is the group's view: the center times the parallax, the zoom times the zoom factor. Parallax 0 stays put, 1 moves with the playfield, above 1 rushes past.
- **`validate(groups)`:** layer ranges must not be empty or overlap; scales must be 0.25 (`MIN_SCALE`) to 1; zooms above 0; parallax finite; blur finite and at least 0; bloom 0 to 1. Returns the groups sorted back to front, with scales rounded to sixteenths.
- **`split(frame, groups, viewport)`** splits the world pass, back to front. Layers outside every group form implicit groups between them (scale 1, the camera's view), spanning the layers they hold. Groups with nothing to draw are left out. Each `GroupFrame` holds its group, whether it's implicit, and a `Frame` with its world items through its view and no screen items.
- **In the renderer:** `set_groups(groups)` (validated; none means one implicit group) and `groups()`. `hdr()` and `set_hdr(gpu, on)`: a new renderer renders HDR where `hdr_support(gpu, samples)` passes, and turning it on elsewhere fails, leaving it off.
    - **`hdr_support`:** `Rgba16Float` (`HDR_GROUP_FORMAT`) must be renderable, blendable and filterable with the renderer's samples, and `Rg11b10Ufloat` (`HDR_SCENE_FORMAT`) with 1. On WebGL2 that needs the color-buffer-float extensions (wgpu-hal 30.0.1 `src/gles/adapter.rs`); on WebGPU backends the scene format also needs the device feature. WARP, lavapipe and SwiftShader's WebGL2 pass with 1 and 4 samples.
    - **Frames with groups or HDR:** each group draws into its own target, its target size times its scale, cleared transparent, with MSAA only at scale 1 (MSAA targets are shared per format and size). In HDR the group targets are `Rgba16Float`, and they composite back to front, upscaled linearly, into an `Rg11b10Ufloat` scene target cleared to the clear color; the output pass draws the scene through the final pass (see "Final pass"). In 8-bit the group targets are `Rgba8UnormSrgb` and composite straight over the cleared output. The screen pass draws last, onto the output, at full resolution.
    - **8-bit without groups** draws straight into the target, as before groups, so the goldens recorded before them are unchanged; they pin 8-bit with `set_hdr(gpu, false)`.
    - Group targets and pipelines (per kind, format and sample count) are made on first use and kept.
- **HDR precision:** the scene format keeps 6 mantissa bits for red and green and 5 for blue, so a frame without groups drawn in HDR is within 3 sRGB levels of the 8-bit one on WARP and lavapipe.

Tests: `tests/groups.rs` (headless: validation, assignment, implicit groups, views, the frame's view); `tests/batch.rs` (passes and appending). `tests/gpu.rs` and `tests/browser_look.rs`: HDR support and the default, set-time validation, the HDR-against-8-bit bound, and two scenes:
- **Layer groups** (4 samples, HDR and 8-bit goldens on WARP, lavapipe and SwiftShader): a background group at half scale and half parallax, the playfield, a foreground group at 1.2× zoom and parallax, and a screen sprite. The checks cover the stats, that each group's sprite moved where its view puts it, and the UI on top.
- **HDR proof** (1 sample): two additive white glows (2.0 together) in a back group under a 50% black veil in a front group. The middle is white in HDR, and 187 or 188 in 8-bit, where the back group's target clamps the glow to 1.

## Blur and fog (`groups`, `fog`, `renderer`, Phase 3b step 2)

- **Blur:** a group's `blur` is a radius in viewport (logical) pixels, so it looks the same at any window size, render scale or group scale; 0 is none.
    - **`blur_taps(radius_texels)`:** a Gaussian with sigma a third of the radius, over the texels it reaches, normalised. Neighbouring texels pair into one bilinear sample between them (linear sampling: at most 9 samples a side for 16 texels). Past `MAX_BLUR_TEXELS` (16) the taps spread wider instead of growing; lower the group's scale to blur further without that. The renderer applies it across and down at the group's resolution: radius times the group's texels per viewport pixel on each axis.
    - **`guard_band(blur, size, viewport)`:** a blurred group renders past the viewport by its radius, in whole texels on each axis. Its target grows by the band on every side; its pass sees its view moved by the band and a viewport grown to match, so art just off screen is drawn and blurs in. The composite reads the inside of the band.
    - **Passes:** after the group's draw (and MSAA resolve), the blur runs across into a per-group scratch target, then down back into the group's target, in HDR or 8-bit. Each blur pass is timed as part of the frame.
    - **Uniforms:** each pass's globals (its viewport) and each offscreen pass's parameters (the part of the source it reads, and the blur's step and taps) are slots of one buffer each, bound with dynamic offsets. MSAA targets are kept per format and size and dropped when a frame doesn't use them.
- **Fog (`fog`):** `Fog { color, heights, amounts, desaturate }`. The amount runs from `amounts.0` at world height `heights.0` to `amounts.1` at `heights.1`, clamped outside; with equal heights `amounts.0` applies everywhere. Heights are in the layer's own world space, so a parallax group's fog follows its view. `Fog::NONE`, `Fog::flat(color, amount)`, and `amount_at(y)` (what the shaders compute).
    - **Shading** (sprite, mesh and text shaders): the pixel's premultiplied color is desaturated toward its Rec. 709 luma (0.2126, 0.7152, 0.0722 on linear RGB, the sRGB weights: [Imatest](https://www.imatest.com/docs/luminance/)), then mixed toward the fog color times its alpha by the amount at its height. Clear pixels stay clear, and additive glows (alpha 0) dim without taking the fog's color. With no desaturation and no amount the shader returns the pixel untouched, so unfogged drawing is unchanged.
    - **`FogRange { layers, near, far }`:** `far` at its first (backmost) layer, `near` at its last, evenly between (color, heights, amounts and desaturation all ramp). `FogRange::new(layers, fog)` is the same fog throughout; `at(layer)` gives a layer's fog.
    - **`validate(ranges)`:** layer ranges not empty and not overlapping; colors finite and at least 0 (HDR light above 1 is fine; alpha is ignored); heights finite; amounts and desaturation 0 to 1. Returns them sorted back to front. `fog_at(ranges, layer)` finds a layer's fog; `blend(previous, current, t)` is what frames use.
    - The screen pass (UI) is never fogged. Layer groups carry the frame's fog ranges into their passes.

Tests: `tests/fog.rs` (headless: amounts and heights, ramps, validation, lookup, scene blending and cuts, fog in sprite and mesh instances with mapped heights, none on screen items); `tests/groups.rs` (blur validation, the taps against the discrete Gaussian they replace, the spread past 16 texels, guard bands, fog carried into groups); `tests/batch.rs` (the new instance sizes and byte order, fog on world text only). `tests/gpu.rs` and `tests/browser_look.rs`:
- **Blur and fog** (4 samples, HDR and 8-bit goldens on WARP, lavapipe and SwiftShader): a half-scale group blurred 4 pixels with a square inside the view and one just off its left edge; playfield squares under half of blue fog, a black height gradient and full desaturation; a UI square on a fogged layer. The checks cover the stats, the blur reaching 2 pixels past the square's edge (past what the half-scale upscale softens), background well clear of it, the off-screen square blurring in through the guard band, each fog's color, and the UI unfogged.
- **Full-scale blur with MSAA** (checks only, two frames): the same scene with the blurred group at scale 1, so its MSAA target is its own size.
- **Meshes and text** (checks only): a white panel mesh and white text under half of blue fog against the same unfogged; every pure white pixel turns half blue.

## Lighting I (`light`, `ramp`, `renderer`, Phase 3b step 3)

- **Point and spot lights:** `PointLight { color, radius, core, cone, height }` (`PointLight::new(color, radius, core)` lights every way, at height 0). `height` is world units toward the viewer (negative behind the art, for rims), used by six-way light maps; the falloff stays in the plane. `falloff(d, radius, core)` is Karis's windowed inverse square ("Real Shading in Unreal Engine 4", SIGGRAPH 2013 course notes, p. 12, eq. 9: `saturate(1 - (d/r)^4)^2 / (d^2 + 1)`), with d over the core: 1 at the center, half at the core's distance before the window, 0 from the radius out; changing the radius barely changes the near light. A spot (`Cone { inner, outer }`, half-angles in radians) points along its node's x axis; `cone_factor` is 1 within `inner`, 0 past `outer`, a smoothstep of the cosine between (our choice). `check()`: radius and core above 0, color finite and at least 0, 0 ≤ inner ≤ outer ≤ π.
- **Rays:** `Ray { length, widths, softness, color, dust, dust_scale, speed }` (`Ray::new(length, width, color)`: even, half soft, no dust), a shaft along its node's x axis from its origin. It fades in over its first tenth and out as the square of what's left, softly at its sides (`softness` of each half-width), and is broken up by value noise (an integer hash per cell) in cells `dust_scale` world units big, drifting `speed` units a second by the scene time. `check()`: length and dust scale above 0, widths at least 0 with one above, softness and dust 0 to 1, speed finite.
- **`Light`:** `Point`, `Sprite` (a painted cookie added with its tint), `Mesh` (e.g. a radial-gradient blob) or `Ray`. A light node's layer picks the layer group it lights, drawn through that group's view; to light two groups, add two lights.
- **Ambient (`LightRange`):** an ambient color at each end of a span of layers, ramped like fog. `validate`, `ambient_at`. Both fog and lighting ranges are a `ramp::LayerRamp<T>` (`new`, `at`, and `ramp::validate`, `value_at`, `blend`).
- **Glows:** `Color::glow(r, g, b)` is light added over whatever is beneath (alpha 0), Hollow Knight's "soft transparent shapes" ([Unity case study](https://unity.com/case-study/hollow-knight)).
- **Six-way painted light maps** (Phase 3b step 4; `DECISIONS.md`, "Six-way painted light maps"). The CPU reference, which the shaders follow:
    - `pseudo_normal(a, b)`: (right - left, top - bottom, front - back), normalized (x right, y up, z toward the viewer); facing the viewer where the maps are equal. Will of the Wisps' maps "were combined into a pseudo-normal map" ([TheGamer](https://www.thegamer.com/ori-and-the-will-of-the-wisps-art-interview/)); no source gives a formula, so the rest is ours.
    - `point_light_sample(light, at, facing, pixel)` gives a `LightSample`: the light's color times its falloff and cone, that intensity, and the intensity along the six half-axes of the direction to the light (`plus`, `minus`); samples `add`.
    - `six_way_light(ambient, sample, a, b)`: with maps, `(ambient + undirected) * front + color * (max(n, 0) . plus + max(-n, 0) . minus) / intensity`; without, `ambient + undirected + color`; mixed by A's alpha. For one light it is Lambert wherever the normal and the light share an octant; opposite lights light both sides rather than cancelling.
    - `texel_lit(lit, a, b)`: the node's lit amount times 1 minus the emissive mask, where there are maps.
- **In the renderer:**
    - A frame with ambient ranges or lights always draws through layer groups (an implicit one at least).
    - Atlas pages bind their color, the sampler and map pages A and B (a black 1×1 texture without maps); map pages are `Rgba8Unorm` with mip levels box-filtered as stored.
    - A group with point lights that draws a page with maps renders four light targets at once (WebGL2 allows four color attachments and 32 bytes per sample, which four `Rgba16Float` targets use exactly): undirected light (shape lights and rays), the point lights' color with their summed intensity in alpha, and the six half-axis weights in two. Point lights carry their height in viewport pixels in the instance color's alpha. Other groups keep one light buffer.
    - The sprite shader shades every texel through `lit_mapped`, sampling its maps with gradients taken before the lit branch; texels without maps and pages without them light exactly as before. Meshes and text read the same buffers flat (`ambient + undirected + color`).
    - A group with lights gets a light buffer of its target's size (guard band included), cleared black, into which its lights add with additive blending: point lights as instanced quads over their radius (so there's no light cap), shape lights and light rays through `fs_light` entry points. HDR light buffers are `Rgba16Float`; 8-bit ones are `Rgba8Unorm` storing light / 2 (`LIGHT_FORMAT_8BIT`), so light reaches 2 at 7 bits of precision.
    - The group's sprite, mesh and text shaders read the buffer at their pixel (`textureLoad`) and do `rgb *= mix(1, ambient + light, lit)`, then fog. Groups without lights read a black 1×1 texture (ambient only). Unlit layers and the screen pass return the pixel untouched, so drawing without lighting is unchanged.
    - Each pass's globals carry a light scale: 1 in HDR; in 8-bit light passes write half and item passes read double.
    - Scene rays draw additively with the items (unlit and unfogged). GPU timing labels light and ray draws "lights" and "rays"; they count toward the frame time but have no `GpuTimings` field.

Tests: `tests/light.rs` (headless: the falloff against eq. 9, cones, checks, glows, ambient ramps, the scene's lighting, lit amounts and time, lit instances, point light, shape light and ray instances, skipped lights, byte layouts, appending, and shape lights never breaking item draws); `tests/groups.rs` (lights stay in their layer's group, groups carry the time); `tests/batch.rs` (the new sizes); engine-testkit `tests/render.rs` (lights and rays describe). `tests/gpu.rs` and `tests/browser_look.rs`:
- **Lit scene** (4 samples, HDR and 8-bit goldens on WARP, lavapipe and SwiftShader): white walls under 0.1 ambient with a point light, a spot, a shape light and a light ray, an emissive square, an unlit square, and a ray in the air. The checks cover the stats, each light's brightness against its formula within 3 levels (the point light's falloff at two distances, the spot ahead, at its edge and outside its cone), the ambient alone, the shape light, the light ray and beside it, the emissive and unlit squares at full white, and the ray in the air.
- **Lights in a layer group** (checks only, natively): the lit scene in one full-scale group is pixel-identical to it without groups.
- **Six-way scene** (4 samples, HDR and 8-bit goldens on WARP, lavapipe and SwiftShader): procedurally painted spheres with six-way maps, each in its own layer group, lit from the right, from behind (a rim), from both sides, and dimly from the front with an emissive middle, and a flat disc without maps on the same page. Twelve texels match the CPU reference within 4 levels, and the lit side, rim, both sides and glow beat their dark counterparts by at least 40 levels.

Six-way tests also live in `tests/light.rs` (the pseudo-normal, Lambert where normal and light share an octant, opposite lights, undirected light through the front map, the emissive mask, light samples and heights) and `tests/atlas.rs` (packing, map pages laid out like color, size checks).

## Bloom (`bloom`, `renderer`, Phase 3b step 5)

- **`Bloom { strength, threshold, soft, mips, radius }`:** `Bloom::OFF` (strength 0), `Bloom::new(strength, threshold)` (half-soft knee, 6 mips, radius 0.005), `is_on()`, `check()` (strength and soft 0 to 1, threshold finite and at least 0, mips 1 to 8, radius finite and above 0). Lerping blends every setting but takes the mips from the newer.
- **Method:** Jimenez's mip chain (Call of Duty: Advanced Warfare, SIGGRAPH 2014), as [LearnOpenGL, "Physically Based Bloom"](https://learnopengl.com/Guest-Articles/2022/Phys.-Based-Bloom) describes it, with Jasper Flick's soft threshold ([Catlike Coding, "Bloom"](https://catlikecoding.com/unity/tutorials/advanced-rendering/bloom/)). The CPU reference: `prefilter(color, threshold, soft)` (brightness the largest component, knee = threshold × soft, contribution = max(soft curve, brightness - threshold) / brightness), `karis_weight(color)` (1 / (1 + luma), with the Rec. 709 luma of the linear color, where LearnOpenGL takes it of the sRGB-encoded color), `mip_sizes(target, mips)` (half the target rounded up, halving, stopping at 1×1), and the filters' weights `DOWNSAMPLE_WEIGHTS` (13 taps) and `TENT_WEIGHTS` (3×3), which generate the shaders' code.
- **In the renderer** (HDR only; 8-bit draws the same with bloom on or off):
    - The scene composite also writes a bloom source (`Rg11b10Ufloat`, full size) in the same pass: each group's color times its bloom amount, with its own alpha, so a non-blooming group in front hides the glow behind it. The clear color doesn't bloom.
    - The first downsample, to half size, soft-thresholds each of the 13 taps and sums LearnOpenGL's five groups (the four quadrants of the outer taps and the inner four) each weighted by its Karis weight, against fireflies. The rest of the chain downsamples with the 13-tap filter; then 3×3 tents (`radius` apart in texture coordinates) upsample from the smallest mip back to the first, each added into the next larger.
    - The output pass adds `strength` times the first mip over the mip count to the scene (additive; in the final pass, before exposure and tone mapping). Each bloom pass is timed as part of the frame.

Tests: `tests/bloom.rs` (headless: settings and their checks, scene blending with the mips cut, groups' bloom amounts, the prefilter against Flick's formula, the Karis weight, mip sizes, the filters' weights summing to 1). `tests/gpu.rs` and `tests/browser_look.rs`:
- **Bloom scene** (4 samples, HDR golden on WARP, lavapipe and SwiftShader): a glow 8 times white in a blooming group, the same glow in a group with bloom 0, and a square at 0.4 below the threshold of 1, at strength 0.5 over 3 mips. The checks cover a halo beside the first glow that fades further out, the glow itself white, and no halo beside the non-blooming glow, from the dim square, or in the far corner.
- **8-bit** (natively): the bloom scene is pixel-identical with bloom on and off.

## Distortion and sway (`distortion`, `sway`, `renderer`, Phase 3b step 7)

- **`Distortion`:** `Texture { sprite, strength }` (the sprite's red and green as painted, 128 neutral, `(v - 128) / 127` times strength, times its alpha: `texture_offset`), `Haze { size, strength, scale, speed }` (two channels of value noise in cells `scale` world units big, drifting `speed` units a second along x on the scene time, faded over the outer fifth of every side: `haze_fade`) or `Ring { radius, width, strength }` (pushing outward by a smoothstep of the distance to the radius over half the width: `ring_offset`). Strength is the largest shift in viewport pixels at zoom 1 (it scales with the node's drawn size). `check()`: strength finite, a haze's size and scale above 0 and speed finite, a ring's radius at least 0 and width above 0. The offset-buffer method is GPU Gems 2 ch. 19 ([NVIDIA](https://developer.nvidia.com/gpugems/gpugems2/part-ii-shading-lighting-and-shadows/chapter-19-generic-refraction-simulation)).
- **Refraction presets** (3b-C step 6, `DECISIONS.md`, "3b-C step 6"): constructors returning an ordinary `Distortion`, which a game can still change. The values are my choices:
    - `heat_shimmer(size, strength)`: haze in 6-unit cells drifting 40 a second. Turn its node by `RISING` (a quarter turn back) and it rises.
    - `glass(size, strength)`: still haze in 48-unit cells.
    - `underwater(size, strength)`: haze in 96-unit cells drifting 12 a second.
    - `shockwave(reach, strength, age, duration)`: the ring at that age.
        - The radius eases out to the reach as 1 − (1 − t)².
        - The width narrows from 15% of the reach to half that.
        - The strength fades as (1 − t)².
        - None outside the duration, or for a duration or reach that isn't above 0.
    - Tests: `tests/distortion.rs`.
- **In the renderer** (HDR only, where the device renders, blends and filters `Rg16Float`, `OFFSET_FORMAT`): a group with distortion nodes adds their offsets into a buffer half its target's size (guard band included). The scene composite stops after that group; one pass resamples the scene so far through the offsets (bilinear; shifts under 1/64 of a pixel ignored, so undistorted pixels copy exactly) into the second scene target, and later groups composite there. So a group's distortion bends it and the groups behind it, never the groups in front or the UI. A ring is shaped in screen space, so rotating its node doesn't turn its push. The bloom source isn't bent.
- **`Sway { amplitude, frequency, wavelength, stiffness, segments, free }`:** `Sway::new(amplitude, frequency, wavelength)` (stiffness 2, 8 segments, free at the top); `check()` (amplitude finite, frequency at least 0, wavelength above 0, stiffness at least 1, 2 to 16 segments). `FreeEnd::Top` (grass) or `Bottom` (hanging moss).
- **`Wind { strength, lean }`:** `Wind::DEFAULT` (1, 0); `check()`; blended between steps.
- **`shift(sway, wind, time, x)`:** the free end's shift, `amplitude × (wind.strength × sin(2π (frequency × time − x / wavelength)) + wind.lean)`, with the engine's deterministic sine, for a node at world x. `bend(t, stiffness)` = t^stiffness, the share of it at t from the anchor. The sin and cos of time and position is the GPU Gems ch. 7 grass idea (via the research report).
- **In the renderer:** a swaying sprite draws as a 34-vertex strip (rows beyond its segments collapse onto the last); the sprite shader moves each row by the shift times its distance from the anchor to the power of the stiffness. Sprites without sway draw as before.

Tests: `tests/distortion.rs` (headless: checks, the ring, texture and haze references, distortion batching and none on screen, sway checks, the shift with time, position and wind, the bend, the scene's sway and wind, swaying instances and their draws). engine-testkit `tests/render.rs` (distortions describe by kind). `tests/gpu.rs` and `tests/browser_look.rs`:
- **Motion scene** (4 samples, HDR golden on WARP, lavapipe and SwiftShader), checked against the same scene without its distortions: a ring in the back group bends the striped background on it and nowhere else; a neutral texture distortion changes nothing; a white square in the front group over the ring stays exactly white; a swaying blade's foot stays while its top has swung right by the CPU's shift.
- **8-bit** (natively): the motion scene is pixel-identical with distortion and without.

## Motion blur (`motion`, `renderer`, Phase 3b step 8)

- **Tier:** `Renderer::motion_blur_supported()` is true on backends other than GL (Vulkan, DX12, Metal); WebGL2, the baseline, draws the same with blur on or off (smears come in 3c). HDR and 8-bit alike.
- **Turning it off:** `set_motion_blur(false)` turns it off for every scene: scenes' settings are ignored, and no motion passes or targets are made. A quality tier uses this (3b-P gate). `motion_blur()` is supported and not turned off. Turning it on where it isn't supported is an error. The test is `motion_blur_can_be_turned_off_for_every_scene` (WARP).
- **`MotionBlur { shutter, samples }`:** `MotionBlur::OFF` (shutter 0), `MotionBlur::new(shutter)` (4 samples), `is_on()`, `check()` (shutter 0 to 2, samples 1 to 16). The shutter is the share of a simulation step's motion each pixel is blurred over (not of a displayed frame, as Bevy's shutter angle is: [Bevy MotionBlur](https://docs.rs/bevy/latest/bevy/post_process/motion_blur/struct.MotionBlur.html)), so the blur is the same at any display rate and in replays.
- **CPU reference:** `step_motion(previous, current)` (the current affine less the previous), `velocity(motion, point)` (how far a point moved) and `motion_taps(samples)` (2 × samples + 1 taps from -0.5 to 0.5 of the motion). `MOTION_TILE` is 8.
- **In the renderer:** a layer group whose sprites or meshes moved over the step draws with the item pipelines' velocity variants: its pass writes a second, `Rg16Float` target (with the group's MSAA) holding each pixel's motion times its coverage, blended over. Text, rays and lights write no motion. Then three passes: each 8×8 tile's largest motion, each tile's largest among itself and its eight neighbours (so a sprite's silhouette smears outward, the artifact Bevy lists for per-pixel blur), and the blur along `shutter` × that motion, `2 × samples + 1` equal taps centred on the pixel, into the group's scratch target (still pixels copy exactly). A depth-of-field blur runs after it, from wherever the result is. Groups without motion, and frames with blur off, draw as before. McGuire et al.'s "A Reconstruction Filter for Plausible Motion Blur" (I3D 2012) is the published tile approach; its paper couldn't be opened, so this design isn't confirmed to match it.

Tests: `tests/motion.rs` (headless: settings and checks, scene blending, previous and current transforms through parents, the step views, parallax groups' views, the step motion, instances' motion through the view, the taps). `tests/gpu.rs` (WARP, lavapipe): the native tier has motion blur; the motion blur scene's golden (a square moving 20 pixels a step at shutter 0.5 over a still background, with a still square), checked against the same frame without blur (the square smears behind and ahead; everything away from it is exact); the same in 8-bit; and a camera pan smearing a still square. `tests/browser_look.rs`: on SwiftShader (WebGL2) motion blur is unsupported and the frame equals the frame without it.

## Coverage and overdraw (`coverage`, `renderer`, Phase 3b step 9)

- **Why:** Moon's "visual impact" tooling for Will of the Wisps found and deleted "invisible or barely contributing assets" ([Nintendo Life](https://www.nintendolife.com/news/2021/01/feature_moon_studios_on_ori_and_the_will_of_the_wisps_journey_from_xbox_to_switch)). Moon didn't publish how they measured it; the measure here is our own.
- **`coverage(frame, groups, viewport, settings, lookup)`** (headless) rasterizes the frame at `CoverageSettings::scale` of the viewport (`DEFAULT`: 0.25, pruning under 0.1% of the screen), one sample at each cell's centre, through each layer group's view (parallax and zoom; no guard band), then the screen pass. Shapes come from a `CoverageLookup`:
    - sprites: their texture's `Mask` (its alpha averaged down to at most 64 a side, `Mask::from_image`), times the tint's alpha;
    - meshes: their triangles at the base tolerance (a solid part's alpha; a gradient counts as opaque), times the tint's alpha;
    - text: its glyph boxes, times its color's and tint's alpha;
    - rays: their box; they hide nothing. Lights and distortions draw nothing into the scene and are left out.
- **Contribution:** front to back, each item's weight at a cell times the light still passing through everything above it (1 less each alpha above). The weight is the larger of its alpha and its brightness (Rec. 709 luma of the tint, at most 1), so additive glows count by brightness while hiding nothing. Summed over cells and divided by the cell count, it is the share of the final image the item decides.
- **`CoverageReport`:** the grid size; per item (`ItemImpact`: node, layer, kind, layer group or none for the screen pass, covered share, contribution) in draw order; mean layers a cell over the screen and over covered cells, the peak, a histogram (0 to 7 layers, then 8 or more), each group's layers a cell; `prune` (items under `prune_below`, least first); each cell's count. `lines()` reads it out (items on the prune list marked "(prune)"); `heatmap()` is an `Image`, a pixel a cell, colored by `heat(layers)` (black, then blue at 1, green at 4, yellow at 8, red at 16 and white from 32, blended linearly in linear light; `HEAT_STOPS`). `Image::encode_png` writes it out.
- **`Renderer::coverage(frame, viewport, settings)`** uses the renderer's layer groups and its own lookup: masks made when an atlas loads (dropped when it unloads), added shapes, baked texts and runtime texts' cached layouts.
- **Pass cost:** `Renderer::last_frame_cost()` is the last rendered frame's `FrameCost`: each `PassCost` (label, size, samples, attachments written at once: the frame, layer groups, light buffers, motion, blur, offsets, scene, distort, bloom), `pixels` (samples written over all passes) and `memory` (bytes of every offscreen target kept, MSAA targets included). `lines()` reads it out. It is measured from what the renderer did, not predicted.
- **GPU overdraw view:** `Renderer::set_overdraw_view(true)` draws frames as a heat map: every item (each group's through its own view, then the screen pass and the overlay) drawn with count pipelines (the item shaders' `fs_count` entry point) adding 1/32 per fragment into an `Rgba8Unorm` target without MSAA, so it counts to 32; then a pass colors each pixel by `heat`. It counts fragments rasterized, transparent ones included (what the GPU pays for), where the CPU report counts what the masks cover. Native and WebGL2.

Tests: `tests/coverage.rs` (headless: a hidden item contributes nothing, a veil shares, an additive glow counts by brightness, clear mask texels, mask averaging, mesh triangles, glyph boxes, parallax groups, the prune list's order and threshold, the default quarter grid, the lines, the heatmap colors and PNG round trip, the pass cost's totals and lines). `tests/gpu.rs` and `tests/browser_look.rs`: the overdraw scene (three overlapping squares) in the overdraw view draws 1, 2, 3, 2 and 1 layers where expected, with one golden on WARP, lavapipe and SwiftShader; the CPU report agrees on the same scene; the cost of an 8-bit frame (one MSAA pass, its MSAA target's memory) and an HDR group frame (three groups at their sizes and samples, the scene, the frame).

## Hand-drawn pen (`pen`, `shapes`, `renderer`, Phase 3b step 10)

- **What:** Meat Grinder's `handPen` (`src/hand.js`, gore-engine branch) ported to shapes. A shape with `pen: Some(Pen)` wobbles a little along every edge, and its strokes are laid down as ink that swells, thins and tapers. The wobble boils on scene time. Sprites and text are never wobbled; shapes without a pen draw exactly as before.
- **`Pen`:** `Pen::DEFAULT` is Meat Grinder's `hand` settings in screen pixels: wobble 1.2, wavelength 30, step 10, small 0.04 (a short path wobbles at most 4% of its length), min path 24 (parts less than this round, twice their box's width plus height, are exact), max points 200, thickness 0.35, taper to 0.35 over 10, min ink 1.6, boil 8 a second, no edge shade. `check()` reports values out of range; `Shape::validate` calls it.
- **Ported functions** (checked against Meat Grinder's JavaScript under node): `hash(a, b, c)` (its sum in doubles then ECMAScript ToInt32, so seeds past 2^53 lose low bits as they do there), `noise` (cosine-eased value noise, looping on a period), `wobble` (resampled every `step`, each point moved along its averaged normal; closed paths fit a whole number of knots round, so there's no seam), `widths`, `ribbon` (an open stroke as one polygon) and `ribbon_ring` (a closed stroke's two edges, the inner reversed, filled non-zero).
- **`hand(shape, pen, seed, scale)`** returns the drawn shape and each new part's original part (for gradient rows):
    - fills become wobbled polygons;
    - strokes at least `min_ink` pixels wide become filled ink (dashes cut after the wobble, each dash its own ribbon);
    - thinner strokes stay strokes along the wobbled path;
    - each part's seed mixes the shape's seed with its path's points, so a fill and an outline along the same path wobble alike.
- **Edge shade:** `EdgeShade::new(color)` is Meat Grinder's `ao.edge` (3 pixels, alpha 0.28, fills at least 40 pixels round). After each fill come two rings inside its wobbled outline, inward by the outline's winding: twice the width at 0.45 of the alpha, then the width at 0.55. The inner edge is offset along the averaged normals, so at a sharp corner it sits width ÷ √2 from each side.
- **Boil:** `boil_frame(id, time, rate)` = floor(time × rate + hash(id, 7)), so each shape turns over at its own moment in the beat (0 when the rate is 0); `pen_seed(id, frame)` = floor(hash(id, frame, 3) × 10⁹).
- **In the renderer:** a pen shape is drawn through `hand` at its zoom bucket's scale (`bucket_scale`) and tessellated. The mesh cache keeps one mesh per shape and bucket with the boil frame it was drawn for, and replaces it (`BucketCache::insert`) when the boil moves on. The coverage report measures the exact shape.

Tests: `tests/pen.rs` (headless: the defaults and checks, the hash and a wobbled square, a wobbled line at twice the scale, a ribbon and a ring against Meat Grinder's values, noise, the wobble's bounds and zoom, no seam, ink widths and tapers, boil frames, a fill and its outline alike, ink rings, tapered and dashed ribbons, small parts exact, the edge shade's place and alpha, validation). `tests/shapes.rs`: `bucket_scale`, `BucketCache::insert`. `tests/gpu.rs` and `tests/browser_look.rs`: the pen scene (a circle with an ink outline and edge shade, a tapered line) checked and matched to goldens on WARP, lavapipe and SwiftShader; the same moment draws the same from the cache; an eighth of a second later it differs.

## Cut-paper letters (`letters`, Phase 3b step 11)

- **What:** Meat Grinder's hand-cut poster letters (`src/letters.js`, and `handStack` in `src/render.js`) ported: heavy, condensed block capitals built from straight polygon strokes, each edge roughed as if cut by hand, each letter turned and lifted a little off true. Nothing random: the same text always cuts the same.
- **`GLYPHS`:** Meat Grinder's table on a 100-tall grid (y down from the cap line to the baseline): 0 to 9, A to Z, '.', the apostrophe and space, each a width and strokes wound the same way so overlaps fill as one.
- **`Lettering::DEFAULT`:** Meat Grinder's `lettering.hand`: cap height 0.72 of the size, tracking 6, edges cut into runs of at most 8 with each point nudged up to 2.2, letters turned up to 0.035 radians and lifted up to 2.5 (grid units).
- **`hash(i, k)`:** Meat Grinder's letter hash (from its `zones.js`): the fraction of sin(i × 127.1 + k × 311.7) × 43758.5453, its sine from libm (`engine_core::math::sin`) so it's the same natively and in WebAssembly; it matches Meat Grinder's values under node. `line_seed(text)` folds the text's UTF-16 units (s × 31 + unit, mod 100003, from 7), from the text as given.
- **`cut_line(text, size, lettering)`** gives a `CutLine` centered on (0, 0) in pixels: its width, size, letters (`CutLetter`: the character as given, left edge, width, roughed strokes) and `replaced` (characters with no glyph, drawn as spaces). Lowercase is cut as capitals. `fit_line(text, size, max_width, lettering)` shrinks a line to fit; `bottom_at(letter, x)` is the lowest edge straight down `x`, for drips and the like.
- **`CutLine::to_shape(color, stack)`** is a `Shape` (no pen) of non-zero fills: with a `Stack` (`Stack::new(shadow, shadow_color, offset_color)`, offset share 0.5), the shadow copy `shadow` pixels down and right, then the offset copy part of the way to it, then the letters.

Tests: `tests/letters.rs` (headless: the defaults, the glyph table and its winding, the hash and line seed, `cut_line("MEAT 42", 100)` against Meat Grinder's points, centering and repeatability, lowercase and replaced characters, `fit_line`, `bottom_at`, `to_shape` with and without a stack). `tests/gpu.rs` and `tests/browser_look.rs`: the letters scene ("CUT 42" with the stack), checked down the C's bottom bar (the letter, the red copy, the shadow) and matched to goldens on WARP, lavapipe and SwiftShader.

## Packed atlases and texture compression (`packed`, `ktx2`, xtask `pack-atlas`, Phase 3b step 12)

- **Offline:** `cargo xtask pack-atlas <manifest> <out dir>` packs shipped art with the engine's own `AtlasBuilder` (packer, borders, alignment), so packed and runtime atlases lay out alike.
    - **Manifest** (our line format): `#` comments, `mip_levels N` (default 4), `page_limit N` (default 4096), `raw`, `image <id> <path>`, `lit <id> <path> <map_a> <map_b>`, paths relative to the manifest. Errors name the line.
    - Pages grow to multiples of 4 (transparent texels right and below) for 4×4 blocks.
    - **Output:** `<name>.layout` (`AtlasLayout::to_text`); per page (and per light-map page) a `.png` holding exactly what a runtime atlas uploads (premultiplied sRGB color; linear map data), and unless the atlas is `raw`, `.bc7.ktx2`, `.astc.ktx2` and `.etc2.ktx2` files encoded by ctt 0.6.1 (bc7enc-rdo and astcenc at the slow preset; etcpak, ETC2 RGBA8, which has no presets; 3b-P step 4), zstd level 19 per level.
    - **Mips:** made by xtask as the renderer's mip pass makes them for runtime atlases (`MIP_SHADER`: a 2×2 box average in linear light of the stored values for color; plain averages for map data); ctt only encodes. ctt's own mip filter put compressed pages up to 41 levels off when drawn small.
    - **Straight color:** compressed color levels are stored unpremultiplied in sRGB, each clear texel taking the average color of its colored neighbours, ring by ring (still clear), so filtering across an edge pulls in no black. Light-map pages stay as they are.
    - **Masks:** each image's coverage mask (at most 64 a side) goes into the layout, for the coverage report.
    - **Edges:** each image's full-size edge profile (`lint::Edges`) goes into the layout, for the scene lint (3b-lint).
    - A test re-packs the committed fixture (`engine/render/tests/data/packed/`) and checks the files match byte for byte; ctt gave identical files run to run when it was packed.
    - **Byte report** (3c-A step 7; `DECISIONS.md`, track G "M6 rest": the report first reports, then checks a character-art share the owner sets; design M6-Q24 A). After packing, the tool prints `pack::report(out, name)` (`ByteReport::to_text`). The report gives the images and pages, and the images' texels against the colour pages' texels (cell borders, padding and block rounding as a share). For each format written (ASTC, BC7, ETC2 and PNG; PNG only for a raw atlas) it gives the GPU bytes once loaded (`AtlasLayout::gpu_bytes`: every colour and map page with its mips; PNG pages count as RGBA8) and the download bytes (the files' sizes). There is no pass or fail yet. Tests (written, not yet run): xtask's `the_byte_report_counts_gpu_and_download_bytes_per_format` and `a_raw_atlas_reports_png_bytes_only`; `tests/gpu.rs`'s `a_packed_atlas_takes_the_gpu_bytes_its_report_gives` (the renderer's `gpu_memory().atlases` after loading the fixture, in every format the device takes); `tests/gpu_memory.rs`'s `format_bytes_is_texture_bytes_without_the_texture`.
- **`ktx2::parse`:** our reader for what we write: an 80-byte header, then 24-byte level entries, level 0 the largest (as the `ktx2` 0.5.0 crate reads them); Vulkan formats 145/146 (BC7 linear/sRGB), 157/158 (ASTC 4×4 linear/sRGB) and 151/152 (ETC2 RGBA8 linear/sRGB); supercompression none or zstd (2), decoded by ruzstd 0.9.1. Errors: not KTX2, other formats, other supercompression, not 2D, sizes that aren't multiples of 4, too many levels, a level past the end of the file or of the wrong size, broken zstd data.
- **`AtlasLayout`:** `parse` and `to_text` (lines `atlas`, `mip_levels`, `raw`, `page <i> <w> <h> [maps]`, `place <id> <page> <x> <y> <w> <h>`, `mask <id> <w> <h> <hex>`, `edges <id> <w> <top rows> <bottom rows>` with four hex digits a column and `ffff` for none), `file(page, PageFile, PageFormat)` names page files `<name>-<page>[-a|-b].<png|bc7.ktx2|astc.ktx2|etc2.ktx2>`.
- **Loading:** `Renderer::load_packed_atlas(gpu, &layout, files)` picks `PageFormat::choose(device features, raw)`: ASTC where the device has `TEXTURE_COMPRESSION_ASTC`, else BC7 where it has `TEXTURE_COMPRESSION_BC`, else ETC2 where it has `TEXTURE_COMPRESSION_ETC2` (the fallback for mobile GPUs without ASTC; `DECISIONS.md`, "3b-P step 4"), else PNGs. `PageFormat::feature` and `holds` give each format's device feature and KTX2 formats. `load_packed_atlas_as` forces one, failing if the device doesn't take it. Every page is read and checked (format, sRGB for color and linear for maps, size) before anything is loaded, so a bad file leaves nothing behind. KTX2 levels upload as they are; PNG pages upload with mips made on the GPU, as runtime atlases do. Regions, masks, edges and unloading work as for runtime atlases. `Gpu::new` requests the three compression features where the adapter has them.
- **Straight pages in the shaders:** each atlas page's bind group holds a small uniform saying whether its color is straight; `page_color` premultiplies after sampling where it is (sprites, shape lights, texture distortions).
- **Measured error** (WARP, Nov 1): against the same art in a runtime atlas, BC7 pages are within 12 levels everywhere but the faintest texels of a soft edge, where a 4×4 block runs from clear to opaque and BC7's alpha steps are coarse: 15 pixels of the fixture, worst 24. Every BC7 encoder in ctt came within a few levels of that. Straight color brought the count down from 28.
- **ETC2's error** (SwiftShader, Nov 1): worst 33, 35 of 3,840 pixels over 24, mean 1.44 (BC7 there: worst 24, mean 1.07; ASTC: 18, 0.18), on the soft, partly transparent rim of the fixture's disc. etcpak is the only ETC2-with-alpha encoder in ctt and has no better setting; ETC2 has its own tolerance of 33 (`DECISIONS.md`, "3b-P step 4, ETC2's tolerance").

Tests: `tests/packed.rs` (headless: the KTX2 reader on hand-made files, plain and zstd, every format and error; the layout's text round trip and errors; file names; format choice). xtask (`pack.rs`): manifests and their errors, block padding, mips like the GPU's, straight levels with bleeding, packing the fixture (layout, PNGs, all three KTX2 sets with 3 levels each in the right formats), a raw atlas writing PNGs only, and the committed fixture matching a fresh pack. `tests/gpu.rs` (WARP, lavapipe; both take BC7, neither ASTC nor ETC2) and `tests/browser_look.rs` (SwiftShader takes all three; the Intel GPU's WebGPU only BC7): the fixture's sprites at full size and a third, from PNG pages exactly equal to a runtime atlas, and from each compressed format the device takes within 24 levels of it (33 for ETC2), with goldens; a format the device lacks is refused; a missing file, a map page in place of a color page, and loading twice fail clearly.

## GPU memory (`coverage`, `gpu`, `renderer`, 3b-P gate)

`DECISIONS.md`, "3b-P gate, traits 33 and 34: accounting and API".
- **`gpu::texture_bytes(texture)`:** a texture's bytes, summing every mip level's blocks (texels, or 4×4 blocks for compressed formats, partial blocks rounded up) at the format's block size, times its layers and samples. Driver padding and copies are not counted. `gpu::format_bytes(format, size, levels, layers)` gives the same count without a texture (3c-A step 7). `PageFormat::texture_format` gives the format a colour page is uploaded in.
- **`Renderer::gpu_memory()`** returns `GpuMemory { targets, atlases, fonts, luts, ramps, meshes, buffers, other }`, with `total()` and `lines()`:
    - targets is what `FrameCost::memory` counts, MSAA included;
    - atlases and fonts are their pages' textures, which `Page` now keeps;
    - luts are their 3D textures;
    - ramps is the gradient ramp texture;
    - meshes are the cached shapes' vertex and index buffers;
    - buffers are the instance and uniform buffers;
    - other is the fallback textures (black, no LUT, no light) and the page-alpha buffers.
    The output target the caller renders into is not included.
- The host's swapchain is counted by `engine_host::hdr_output::swapchain_bytes` (`docs/spec/host.md`).

Tests: `tests/gpu_memory.rs` (WARP) covers the bytes of plain, mipmapped, MSAA, array and BC7 textures, and each kind growing and shrinking as atlases, LUTs, shapes and frames come and go. After a frame, the targets equal the frame cost's memory.

## Prewarming (`renderer`, 3b-P gate)

`DECISIONS.md`, "3b-P gate, prewarming and the switch".
- **`Renderer::prewarm(gpu, frame, viewport, size)`** draws `frame` once into a temporary target of the output format at `size`, making every pipeline and target it needs. Call it ahead of a scene change (during a fade, for example), with the scene's layer groups already set.
- **No trace:** timings, the frame interval and the frame cost are restored afterwards. The GPU timer is paused, so no queries are begun, while earlier frames' results still arrive and are kept; empty profiler frames are skipped.
- **`pipeline_count()`** reports how many render pipelines have been made.
- On the Intel Arc (DX12), the look grid's first frame after a switch took 133 ms cold, and 26 ms after a prewarm.
- Tests: `prewarming_makes_a_frames_pipelines_and_targets_and_leaves_no_trace` (WARP). The first real frame after a prewarm makes no pipeline or target, and the timings and frame cost are unchanged.

## Scene lint (`lint`, `renderer`, sub-phase 3b-lint)

- **Why:** the 3b diorama first shipped floating grass, grass through the cart and floating arch feet that the builder's own look missed (`DECISIONS.md`, "Demo safeguards"). The lint checks demo scenes' composition automatically; its rules are the owner's (`DECISIONS.md`, "3b-lint, scene lint: approach" through "3b-lint's first findings").
- **Edges:** `Edges::from_image` keeps, per texture column, the highest and lowest texel of at least half alpha (128 of 255), at full size. Runtime atlases make them when they load, packed layouts carry them (`edges` lines), and `CoverageLookup::edges` serves them (none by default); `Renderer` drops them when an atlas unloads. Meshes' edges come from their triangles of at least half alpha.
- **`LintSpec`:** what a scene means, built by its test. Items are named by `Select` (a texture, mesh or text id, `on_layer` to narrow it to one layer): `backdrop` (anything may overlap or hide it; never buried), `surface`, `stands_on(props, surface)`, `rooted_in(props, surface)` (the surface must be declared), `may_overlap(a, b)` (either way round), `may_hide(front, hidden)`, `accept(check, items, reason)`.
- **`lint(frame, groups, viewport, spec, settings, lookup)`** (headless; `Renderer::lint` with the renderer's groups and art) checks one frame, through each layer group's view:
    - **Grounding**, on the edges in viewport pixels: a prop's feet are the columns whose lowest opaque point lies within `feet` (4%) of the art's height of its lowest point, each run of adjacent columns one foot. A foot's surface top is the highest opaque point of the surface column covering it (the nearest such, when several surfaces do). A standing foot is judged where it comes closest: more than `tolerance` (2 px at 1080p, scaled by the viewport's height) above is **floating**, below is **sunk**. A rooted foot is **floating** if any of it rises more than the tolerance above. No surface under a foot is floating with no amount.
    - **Crossings**, on the coverage grid (`scale`, a quarter of the viewport): two items whose cells of at least half alpha overlap on more than `crossing` (0.05%) of the screen, unless either is a backdrop, the pair may overlap, or one is grounded on the other.
    - **Burial**: an item (not a backdrop) whose cells are more than `burial` (half) hidden, where hidden means under half the light passing through what is drawn in front of it, leaving out what may hide it.
- **`pixels(rgba, size, frame, groups, viewport, spec, settings, lookup)`** (`Renderer::lint_pixels`) checks a rendered frame:
    - **Seams:** where two upright sprites of one texture on one layer meet edge to edge (within half a pixel), on each row both are opaque, the step across the joint (the largest channel difference) against the largest step up to `seam_reach` (3) pixels inside either tile; a row is over when it exceeds that by more than `seam_margin` (8 of 255), and the joint is a seam when over `seam_rows` (10%) of its rows are.
    - **Repetition:** three or more copies of one art on one layer in a row, from the frame's placements: origins level, sizes and successive spacings within `repetition` (2%) of each other.
- **`Findings`:** each `Finding` has its check, item (node, art, layer), the other item for a crossing or seam, an amount (pixels at 1080p; a share of the screen; a share hidden; a share of rows; a count), where (viewport pixels), the frame's time, and the spec's reason when it accepts it. `failing()` lists the rest, `is_clean()`, `lines()`, `extend()` (findings over several frames).
- **The look test** (`examples/look-test/src/lint_spec.rs`, `tests/look_lint.rs`) lints the diorama at the golden moment and 8 moments across one camera cycle, its golden render's seams and repetition, and each grid tile at the golden moment, each with its spec and accepted findings.

Tests: `tests/lint.rs` (headless: edges, standing and floating and sunk props with a bed that isn't a foot, rooted props, mesh feet, no surface below, a layer group's view, crossings over and under the threshold, declared overlaps and backdrops and see-through items, burial over and under half and declared, accepted findings and their reasons, layer-narrowed selectors, the frame's time, an undeclared surface, a seam, a joint as rough as the art, a seam on few and many rows, repetition and its variations), `tests/packed.rs` (edges lines and their errors), `tests/gpu.rs` (atlases keep edges until unloaded), and the look test's lint tests.

## Final pass (`finish`, `lut`, `renderer`, Phase 3b step 6)

- **Order:** the scene plus bloom, times 2^`exposure`, tone mapped, encoded to sRGB and graded by a mix of two LUTs, vignetted, dithered. The screen pass (UI) draws after, untouched.
- **`Finish { exposure, tone_map, dither, grade, vignette }`:** `Finish::DEFAULT` (exposure 0, tone mapping and dither on, no grade or vignette); `check()` (exposure finite; a grade's mix 0 to 1; a vignette's strength 0 to 1, radius at least 0, softness above 0, color finite and at least 0); `needs_8_bit_pass()` (an exposure, a grade, a vignette or the dither; the dither alone counts since the 3b-P gate, so 8-bit with the default finish runs the whole pass, tone curve included). Lerping blends exposure, a grade's mix when both name the same LUTs and a vignette when both have one; otherwise the newer settings.
    - `Grade { from, to, mix }` (`Grade::one(lut)`); `Vignette { strength, radius, softness, color }`.
- **Tone mapping:** `tone_map(color)` is Khronos PBR Neutral ([spec](https://github.com/KhronosGroup/ToneMapping/blob/main/PBR_Neutral/README.md)) without its 0.04 offset: colors whose largest component is at most 0.76 (`COMPRESSION_START`) pass through exactly; brighter ones compress below 1 toward white, desaturating at 0.15 (`DESATURATION`), without hue shifts.
- **LUTs (`lut`):** `Lut::parse_cube(text)` reads a `.cube` file: `LUT_3D_SIZE` 2 to 256, optional `DOMAIN_MIN`/`DOMAIN_MAX`, `TITLE`, `#` comments, entries with red changing fastest ([colour-science reader](https://colour.readthedocs.io/en/latest/_modules/colour/io/luts/iridas_cube.html), after Adobe's 2013 Cube LUT Specification). Errors: a 1D table, a size out of range or missing, an empty domain, a wrong number of entries, values that aren't finite numbers, unknown keywords. `Lut::identity(size)`, `to_cube(title)` (a starting file for artists), `entry(r, g, b)`, `sample(color)` (trilinear, in the file's domain) and `resample(size)` (over the unit domain, the file's domain folded in).
    - `Renderer::add_lut(gpu, id, lut)` (fails if the id is taken) resamples to 32³ (`LUT_SIZE`) and uploads an `Rgba16Float` 3D texture (half floats rounded to nearest by `finish::f16_bits`); `remove_lut(id)`. A grade naming a LUT that isn't added draws ungraded. LUTs are sampled at texel centers in sRGB-encoded space after tone mapping.
- **Vignette:** `vignette_amount(uv, vignette)`: an ellipse shaped to the screen (1 at the middle of every edge), a smoothstep from the radius over the softness, times the strength; the color is mixed in linear light.
- **Dither:** `ign(x, y)` is Jimenez's interleaved gradient noise (constants as given by [demofox](https://blog.demofox.org/2022/01/01/interleaved-gradient-noise-a-different-kind-of-low-discrepancy-sequence/)).
    - Since the 3b-P gate, `dither_offset(u, v, levels)` turns it into a **triangular** dither of −1 to 1 level, by the triangle's inverse CDF. Within half a level of black and white it blends to the old ±0.5 uniform noise, so black and white stay exact. The source is Mikkel Gjøl, "Banding in Games: A Noisy Rant", revision 5: uniform noise leaves "almost no noise near 'correct' values" ("noise modulation").
    - It is applied in encoded space, in the 8-bit final pass and in the HDR10 presenter (in 10-bit codes), and is the same every frame, so goldens and replays stay exact.
- **In the renderer:** HDR frames always draw the output through the final pass (`Kind::Final`, which also adds bloom). 8-bit frames do when `needs_8_bit_pass()`: the groups (an implicit one at least) composite into an 8-bit scene target first, and the same pass runs, tone curve included. Otherwise 8-bit draws as before. With tone mapping, dither, exposure, grade, vignette and bloom all off, the final pass returns the scene exactly.

Tests: `tests/finish.rs` (headless: `.cube` parsing with red fastest, the identity round trip, domains, errors, half floats, the tone curve against the Khronos formula with no offset, IGN against demofox's constants, the vignette, settings and their checks, scene blending and LUT cuts). `tests/gpu.rs` (also LUT ids) and `tests/browser_look.rs`:
- **Finish scene** (4 samples, HDR and 8-bit goldens on WARP, lavapipe and SwiftShader): a grey strip from 0 to 4 times white and a reddish square, under +0.5 stops, a mix a quarter of the way from a red-blue swap LUT to the identity, and a black vignette, plus a red UI square. Each square's middle matches the CPU reference (exposure, `tone_map`, the resampled LUTs, `vignette_amount`) within 2 levels; the UI is untouched; the last square is darker toward the edge.
- The scenes from before this step turn tone mapping and dither off (`common::untoned`), so they keep testing their own features and their goldens are unchanged. Since the 3b-P gate the shape, text, runtime-text and packed scenes do too, because the dither alone now runs 8-bit's final pass.
- **Banding (checklist trait 7, `tests/banding.rs`, WARP and lavapipe):**
    - The scene: dark ramps at 1920×1080 (horizontal and vertical from black to 10% linear, and a radial glow) on four paths: HDR, 8-bit, HDR10 and a no-dither control.
    - The check: the 99th-percentile run of one output level along each ramp must be at most 12 px (measured 5 to 10 px with the dither), and the control must fail it (22 to 47 px).
    - A golden covers every dithered output.

## HDR display output (`hdr`, `renderer`, `present`, sub-phase 3b-P step 6)

`DECISIONS.md`, the "3b-P step 6" rows. Native only; the web stays SDR (open).
- **Choosing (`hdr`):** `choose_output(formats, info, on)` gives `Output::{Sdr, Scrgb, Hdr10}`. On an HDR display it picks scRGB where the surface offers `Rgba16Float` with `ExtendedSrgbLinear`, else HDR10 where it offers `Rgb10a2Unorm` with `Bt2100Pq`. An HDR display is one whose wgpu `DisplayHdrInfo` coarse range says HDR, or whose EDR headroom can rise above 1 (macOS). `Output::surface()` gives the format and colour space.
- **Levels:** `levels(info, edr, paper_white, peak)` gives `Levels { paper_white_nits, peak_nits, unit_nits }`.
    - Paper white is the game's setting, else Windows' SDR-white level, else 80 nits; on macOS EDR, 100 nits (owner's choice, since macOS reports no nits).
    - The peak is the game's setting, else the reported peak, else EDR headroom × paper white, else paper white. It is never under paper white.
    - The unit (what scRGB's 1.0 means) is 80 nits, or paper white on EDR.
- **PQ:** `pq_encode`/`pq_decode` use the constants of Rec. ITU-R BT.2100-3 (02/2025), Table 4 (`PQ_M1` … `PQ_C3`).
- **The curve:** `eetf(signal, peak)` is Report ITU-R BT.2408-9 (03/2026) Annex 5's EETF, with LB 0, LW 10 000 and no black lift (b = 0). It is 1:1 below the knee KS = 1.5·maxLum − 0.5, then rolls off along the Hermite spline to the peak. `tone_map(c, paper, peak)` applies it in maxRGB: all three channels are scaled by what the curve does to the largest.
- **In the final pass:** `Renderer::set_hdr_output(gpu, Some(levels))` needs HDR rendering, and `set_hdr` won't turn that off while HDR output is on. `output_format()` is then `HDR_OUTPUT_FORMAT` (`Rgba16Float`), into which the output pass and the screen pass draw: linear, 1.0 = paper white.
    - The graded SDR colour (Neutral, LUTs, as before) is multiplied by `highlight_ratio(c, levels)`, which is max(EETF in maxRGB)/max(Neutral). It is 1 under Neutral's 0.76 knee, so mid-tones look as graded in SDR. The vignette comes after.
    - There is no dither. The UI lands at paper white.
- **Presenting:** `Presenter::hdr(gpu, output, &levels)` bakes the levels into its shader. An SDR output is an error.
    - **scRGB:** multiplied by paper white ÷ unit.
    - **HDR10:** `BT709_TO_BT2020` (Rec. ITU-R BT.2087-0, to its printed 4 decimals), × paper-white nits, PQ, plus a dither of −0.5 to 0.5 of a 10-bit code by interleaved gradient noise.
    - The bars are encoded the same way, without the dither (`encode_scrgb`, `encode_hdr10`).
- **Readback:** `gpu::read_pixels(gpu, target)` reads any format's texels (8 bytes a pixel for `Rgba16Float`), and `read_rgba` uses it. `finish::f16_value(bits)` reads half floats exactly.

Tests:
- `tests/hdr.rs` (headless):
    - PQ against BT.2100's ends and BT.2408's "58%-PQ" at 203 nits.
    - The EETF: 1:1 below the knee, the peak at the top, slope 1 through the knee, rising.
    - maxRGB, the matrix, the output choice, the levels, the ratio and both encoders.
- `tests/finish.rs`: the half-float reader.
- `tests/gpu.rs` (WARP and lavapipe, goldens over the float bytes, failures written as an 8-bit preview by `testkit::pixels::check_preview`):
    - The finish scene with HDR output at 200-nit paper white and a 1000-nit peak: each square against the CPU reference within 2%; the brightest above 1.5× paper white and under the peak; the UI exactly (1, 0, 0).
    - Both presenter encodings against `encode_scrgb`/`encode_hdr10` (within half-float rounding, or one 10-bit code plus the dither), bars included.
    - HDR output refused without HDR rendering. Every earlier golden is unchanged.

## Render scale (`scale`, step 6)

- **`RenderScale::new(quality)`:** a factor from 0.5 to 1, rounded to 1/16. `target_size(viewport.render_size())` is the render target's size at the current factor (at least 1×1).
- **`with_dynamic(budget_ms)`** turns on dynamic resolution. Feed each frame's cost to `observe(ms)`, usually `Renderer::frame_cost_ms()`; costs that aren't positive numbers are ignored.
    - Over 95% of the budget on average over the last 30 frames: the factor times 0.9, rounded down to 1/16.
    - Under 75% over the last 120: plus 1/16.
    - The factor never rises above the quality or falls below the floor (`set_floor`, default 0.5). Each change starts the history again.
- Upscaling the target to the screen comes with the window surface (step 7).
- **`clamp_side(size)`** scales a size down, keeping its shape, so its longer side is at most `MAX_SIDE` (4096), each side rounded down and at least 1 (`DECISIONS.md`, "3b-P step 4"). The host clamps its render target with it everywhere, and on the web also the canvas itself (`docs/spec/host.md`).

## Timing and the overlay (`timing`, `renderer`, step 6)

- **CPU:** `renderer.set_clock(clock)` (the engine's `Clock`; the host passes its own). `timings()` then gives the last frame's `FrameTimings` in milliseconds: text preparation, batching (with the overlay), uploads, encoding and submitting, the total, and the interval since the previous frame started.
- **GPU** (wgpu-profiler `=0.28.0`, without puffin or tracy, wherever the device has timestamp queries: natively, and on WebGPU in browsers since 3b-P step 5, where Chrome rounds timestamps to 100 µs): every render pass is timed through its timestamp writes, under the label its cost names it by (`PassCost`: light, layer group, motion, blur, offsets, scene, distort, bloom, frame, overdraw), and each draw through queries nested inside its pass. `gpu_timings()` gives the latest finished frame's `GpuTimings`, a few frames late: the frame total, each pass label's time (repeats summed, in the order first drawn), and the sprite, mesh and text draws. `take_gpu_timings()` hands over every finished frame's since the last call, oldest first (at most 4096 wait), for benchmarks.
    - There are none on WebGL2, on adapters without timestamps, or after `set_gpu_timing(false)`. Each frame's end takes in every frame the GPU has finished, not just one.
    - Uploads go through `queue.write_*`, which GPU timestamps can't time, and mip levels are rendered when an atlas loads, not per frame. So neither has a GPU scope.
- **`frame_cost_ms()`:** the GPU frame time where there is one, else the CPU interval, for dynamic resolution.
- **Overlay:** `set_overlay(Some(Overlay { font, size, corner }))`, with a baked MSDF font (a runtime font or unknown id is an error). It's drawn last, 4 logical pixels in from its corner, white with a thin black outline, as three lines:
    - the CPU and (where there are any) GPU frame milliseconds, averaged over 30 frames;
    - the frame's draws and instances;
    - the target size.

  It's built before its own frame finishes, so it shows the frames before it. Its glyphs aren't counted in the frame's stats. `overlay_text()` gives the last text.

Tests: `tests/scale.rs` (headless). `tests/gpu.rs` covers CPU timings with a stepping clock, GPU timings on WARP and lavapipe, frame cost and the overlay (with goldens); `tests/browser.rs` covers the overlay golden on SwiftShader and that WebGL2 has no GPU timings.

## Presenting (`present`, step 7)

- **`surface_format(formats)`:** `Bgra8UnormSrgb`, then `Rgba8UnormSrgb`, then any sRGB format, else the first. `present_mode(vsync)`: Fifo or AutoNoVsync. `alpha_mode(modes)`: Opaque where offered, else the first.
- **`Presenter::new(gpu, format)`; `present_to(gpu, source, dest_view, rect, bars)`** clears the destination to the bar color and draws the source target into `rect` (device pixels) with linear filtering, which upscales a render-scaled target. On a non-sRGB destination the shader applies the sRGB curve itself, and the bars are encoded too. `present(gpu, source, dest_target, ...)` does the same into a stand-in target.
- **`Target::with_format`** makes targets of other formats. Every target can now be sampled, so it can be presented.
- Tests: `tests/present.rs` (headless). The present golden (`tests/gpu.rs`, `tests/browser.rs`) is the sprite scene rendered at half resolution and letterboxed into a 160×90 stand-in surface. A non-sRGB stand-in must match it within 1 per channel.

## Backends (`backend`)

`RenderBackend::submit(&Frame)` draws a frame. The test kit's `RecordingBackend` keeps frames, and `describe(&frame)` gives one readable line per item (`docs/spec/testkit.md`).

Tests: `tests/color_transform.rs`, `tests/scene.rs`.

## Z and sorting (`sort`, `scene`, track G M4 step 4)

**Decided** (Nov 9): `DECISIONS.md`, "Track G, M1 UI, M14 save slots, M16 loading, M4 depth and M6 animation" (M4-Q3, Q5 to Q7, Q16; design in `docs/design/g-depth-animation.md`). The painter's sort; a depth buffer stays opt-in for later, after the sorting prototype.

- **Z:** `Scene::set_z(handle, Option<f64>)` and `teleport_z` (finite, or none to clear; `Ok(false)` for a stale handle). Z adds down the tree and blends between steps like a transform. A Z set this step with none before holds over the whole step.
- **Sorted layers:** `Scene::set_sorting(Vec<LayerSort>)` (checked and put in layer order by `sort::validate`: ranges not empty and not overlapping, axes finite; a bad setting leaves the sorting as it was), `sorting()` gives them. Not blended. Only the world pass sorts.
- **Key:** Z where the node or an ancestor set one, else `axis · origin`, the node's interpolated origin in its pass's space. Keys are depths, as Unity's custom sort axis is: the biggest draws first. The y axis points down, so a top-down or three-quarter layer sorts along `(0, -1)`.
- **Sort roots** (as Unity's Sorting Group): a sort root's whole subtree sorts at the root's key and keeps tree order inside. Root nodes are sort roots unless `set_sort_root(handle, false)` unmarks them; other nodes only when marked. The outermost sort root above an item decides; an item under none sorts alone.
- **Order:** by layer, then within a sorted layer by key, with a stable sort, so equal keys (−0 counts as 0) and unsorted layers keep tree order. With no sorted layers the order is exactly as before.
- **Where:** in `Scene::pass_frame`, so the recording backend, the coverage report, the lint, halos and GI batching all see the one order. GI's inject pass blends albedo in that order, back to front.
- **Details** (Decided Nov 9, "Track G wave 1, the builders' questions": the builder's details accepted): the sort settings are per layer range on the scene, since the sort runs where layer groups aren't known; sorting is world-only; nested sort roots don't sort inside an outer one; Z is an `Option`, so "Z if set" can be told apart, with `teleport_z` beside `set_z`.

Tests: `tests/sorting.rs` (order by key then tree order, Z and its inheritance, sort roots, blending and teleporting, refusals, the recording backend, the coverage report, GI batching) and `tests/gpu_sorting.rs` (a three-quarter room with figures behind and in front of a counter, WARP and lavapipe; goldens to record).

## Depth and perspective (`groups`, `scene`, track G M4 steps 1, 2 and 5)

**Decided** (Nov 9): `DECISIONS.md`, "Track G, ... M4 depth" (M4-Q1, Q2, Q4) and "Track G wave 1, the builders' questions" (the distance on `View`; groups scroll by s).

- **The camera's distance:** `View::distance` (and `engine_core::camera::Camera::distance`, passed by `View::from_camera`): how far the camera is in front of the playfield plane (depth 0), in world units. Perspective uses it only above 0 and finite; otherwise, or with none, the view is flat. A dolly is the game changing it.
- **A group's depth:** `LayerGroup::depth` (finite, checked by `validate`; negative is in front of the playfield). With a distance `D`, `depth_scale(view)` is `s = D / (D + depth)` (1 without a depth or a distance), and the group's view is (center · parallax, zoom · s · zoom factor) at the frame's view and at both steps: true perspective with factors 1, the art-directed factors multiplying. A painted backdrop keeps its painted size with zoom `1/s`.
- **At or behind the camera** (`D + depth` at most 0): `depth_scale` is none and `split` leaves the group's items out; a step's view there takes the frame's.
- **Billboard Z:** `LayerGroup::billboard` (off by default; only in a group with a depth, under a distance): `split` draws a node at its Z at `D / (D + depth + z)`, which is the group's scale times `(D + depth) / (D + depth + z)` about the group's view center (the vanishing point), still facing the camera. Each item's map stays a 2D affine, so instances, shaders and GI's affine views are unchanged; its previous and current transforms are projected at their own steps, so motion follows. A node at or behind the camera isn't drawn. Light between billboard nodes ignores their Z (the group stays one GI plane).
- **Draw items** carry `z`, `z_previous` and `z_current` (Z down the tree) and `depth`: Z in the scene's frame, plus the group's depth once split (for depth fog).
- **GI across depth:** `GiDomain::inject` (no gap given) now marks its injection `gap_from_depths`, and `GiInjection::gap_between(from, to)` is the two groups' depth difference when both have a depth, else the stored gap; the renderer uses it. `inject_at`'s gap is the game's, even 0. GI under a dolly is M5's (M4-Q14): today a depth group's GI domain size follows the zoom, so a dolly remakes its targets, which `tests/gi_depth.rs` pins.
- **Not built:** group blur from depth (M4 step 7: no curve decided), the depth pass (step 8, after the sorting prototype).

Tests: `tests/depth.rs` (defaults, s exactly, factors multiplying, groups at or behind the camera, refusals, the dolly at both steps, the camera's distance, billboard Z in front and behind, relative to the group, unchanged without Z or billboarding, motion from projected affines, items' Z and depth), `tests/gi_depth.rs` (the derived gap, the game's gap winning, the dolly pin), `tests/gpu_depth.rs` (a perspective diorama and billboard Z, WARP and lavapipe; goldens to record).

## Depth fog (`fog`, `batch`, track G M4 step 6)

**Decided** (Nov 9): the same rows (M4-Q11 A: per instance by Z).

- **`Fog::depths` and `depth_amounts`:** a fog also runs between two depths (equal depths: the first amount everywhere), 0 by default (no depth fog). `validate` checks depths finite and depth amounts 0 to 1; frames blend them like the rest.
- **Per instance:** `amount_at_depth(depth)`; an item's fog is `at_depth(item.depth)`: the height ramp raised to at least the depth's amount, still one clamped ramp (moved to start where the ramp crosses that amount, or flat when the amount tops the ramp), so the shader's amount is the larger of the two at every height. It is folded on the CPU into the instance's existing fog fields, so shaders and the instance layout are unchanged. GI's densities keep the fog's own heights.
- Without depth fog, or below the ramp, the fog is exactly as before; items without a depth get none; the screen pass has no fog.

Tests: `tests/depth_fog.rs` (defaults, the depth ramp, the larger of the two at every height for rising, falling and flat ramps, refusals, blending, instances' folded fog, a group's depth counting), `tests/gpu_depth.rs` (squares at three depths, WARP and lavapipe; golden to record).

## Draw order inside a sort root (`scene`, 3c-A step 3a)

`DECISIONS.md`, "3c-A step 3, slot draw order". `set_draw_order(handle, Some(n))` gives a node a draw order inside its sort-root unit (the outermost sort root above it, or itself); its descendants inside the unit inherit it, and a unit's top is 0 without one. Items sort by layer, then (in sorted layers) their key, then unit (in the order units are met), then draw order; the sort is stable, so equal ones keep tree order. Units keep their place against each other, so a draw order never moves an item out of its unit. With none set, frames are as before (the glassworks renders byte-identical). Test: `tests/scene.rs`, `draw_order_reorders_items_inside_a_sort_root_only` (written, not yet run).

## Rigs (`rig`, 3c-A step 2d)

`DECISIONS.md`, track G "M6 rest" (rigs are node hierarchies with front and back copies); design `docs/design/g-animation-particles.md`, M6-Q17 C.

- **`add_rig(scene, pass, parent, layer, at, skeleton)`** adds a sort-root group at `at`, then a group node a bone (`engine_core::skeleton`) under its parent bone's node, each at its setup pose, all on `layer`; it gives `RigNodes { root, bones, pass, layer }`.
- **`attach(scene, rig, bone, visual, local)`** adds any visual as a child of a bone's node, drawn in tree order after what the bone already holds.
- **`sync(scene, rig, pose)`** sets each bone's node to the pose's local transform for the step. The scene blends each local transform between steps, so at any alpha a child bone stays on its parent's end (a world transform blended on its own would open the joint).
- **Slots and skins** (step 3b): `Skin { name, entries }` maps a slot's attachment names to art (`SkinEntry { slot, name, visual, local }`); `combine(skins)` takes them in order, a later entry for a slot and name replacing an earlier one (a body skin plus a hat skin). `add_slots(scene, rig, slots, skins)` adds a node for each attachment on its slot's bone, its draw order the slot's index, so slots draw in slot order across the bone tree, each shown only while its slot shows it. `sync_slots(scene, rig_slots, pose)` shows each slot's attachment and tints it (`tinted`: sprites and meshes, the colour premultiplied by its alpha). `RigSlots::check_clip` refuses a slot clip naming an attachment the slot lacks. Front and back copies of a part are two slots, one shown at a time.
- Tests, written, not yet run: `tests/rig.rs` (the nodes, a synced pose placed where the skeleton computes it, a joint held at alpha 0.5 through a half-turn step; skins combining, slots in slot order across bones with one attachment shown and tinted, unknown attachments refused) and `tests/gpu.rs`, `a_rig_draws_each_bone_where_its_skeleton_puts_it` (a swinging arm at four times on WARP and lavapipe; its golden is recorded at 3c-A's gate).

## Flipbook sprites (`flipbook`, track G M6 step 1c)

**Decided** (Nov 9): the same row (M6-Q4: one atlas image per frame). Clips and players live in the simulation (`engine_core::animation`, `docs/spec/core.md`).

- **`FrameImage { texture, texels, size, anchor }`:** all of one atlas image, so each frame keeps its mip border; `sprite(tint)` is its `Sprite` (source `0, 0, texels`).
- **`show(scene, node, player, clips, tint)`:** a render-sync system's call each step: sets the node's visual to the sprite of the frame the player shows (false for a stale handle). Visuals don't blend, so a frame between steps shows the current step's image.

Tests: `tests/flipbook.rs` (the recording backend's lines per step, between steps, tint and stale nodes) and `tests/gpu_flipbook.rs` (a ping-pong flipbook at four times, WARP and lavapipe; goldens to record).

## Open

- **Dynamic text:** the renderer reaches a game only in `Game::load`, so a game registers every string it shows up front, as the sample game does. A per-frame graphics hook is left for later. The same holds for layer groups and their blur: a game sets them in `load`, so focus pulls wait for that hook. Fog lives in the scene and can change every step.
