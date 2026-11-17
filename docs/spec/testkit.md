# Test kit (`engine/testkit`, crate `engine-testkit`)

Public test stand-ins and harnesses for engine and game tests (`DECISIONS.md`, "Test kit is public"). Games use it as a dev-dependency.

## Replay and golden hashes (`replay`)

**Decided** (Oct 30): Phase 1 step 2.

- `replay(&mut state, &inputs, every, step)` applies inputs in order. It returns `(step, hash)` checkpoints before the first input, after every `every` inputs, and after the last input, using `engine-core`'s `StateHash`.
- `assert_golden(&checkpoints, &GOLDEN)` panics on a mismatch. The message names the first differing checkpoint and lists every actual checkpoint. `first_mismatch` returns the same message without panicking.
- Goldens are constants in the test. The same test runs natively and as WebAssembly (`cargo xtask check`). Today both builds reach the same hashes. They no longer have to (`DECISIONS.md`, "Web and native no longer have to match"), so when they first diverge, each target gets its own golden. Each build must always reproduce its own. Changing a golden needs a commit-message line saying what behavior changed and why (CLAUDE.md rule 5).

Tests:
- `tests/replay.rs` covers checkpoint placement and mismatch messages.
- `tests/golden_pcg32.rs` is the first golden: 10,000 PCG32 draws, recorded natively and reproduced by the WebAssembly build.

## Scripted input (`input`)

`run_script(&mut map, &[&[events], ...])` applies each step's host events to an `ActionMap` and takes one `InputFrame` per step, so tests drive input without a window (`tests/input.rs`).

## Storage stand-ins (`storage`)

- `MemoryBackend` keeps saves in `saves` and corrupt ones in `set_aside`, which tests can read and seed; `with(namespace, text)` starts it with one save.
- `FailingBackend::everything()` fails every call, like blocked storage. `FailingBackend::writes()` fails only writes, like full storage. Its flags can be set one by one.
- Tests: `tests/storage.rs` (its track G, M14 cases, list and remove, first run 2026-11-13 with the rest of the file, natively and as Wasm in Node: 11 pass).

## Fake clock (`clock`)

`FakeClock::new(ns)` implements `engine-platform`'s `Clock`. `advance(ns)` (saturating) and `set(ns)` (backward too) move it. Clones share one time, so a test keeps one handle and gives another to the code under test. Tests: `tests/clock.rs` (with the M14 `FakeWallClock`, first run 2026-11-13 natively and as Wasm in Node: 4 pass).

## Recording render backend (`render`)

`RecordingBackend` implements `engine-render`'s `RenderBackend` and keeps every submitted `Frame` in `frames`. `describe(&frame)` gives one line per item in draw order, for example `world layer 2: sprite texture 3 at (170.00, 100.00)`: the pass, layer, what it draws (sprite texture, mesh, text, ray, a light (its radius, or the shape it adds), or a distortion by kind), where its origin lands in logical viewport pixels, and any tint other than white. A projective ground (track G, M5 step 6) has no screen place of its own, so its line gives its floor rectangle, plane and tile instead: `world layer 0: ground texture 7 over x -20.00 to 20.00, depth 10.00 to 310.00 at y 0.00, tiles 4.00 by 8.00` (then its detail texture, `, detail texture 9 tiles 0.50 by 2.00`, and any tint). Tests: `tests/render.rs`; the ground's line in `engine/render/tests/ground.rs` (run Nov 12, passing). With the `debug-view` feature (track A step 2), `describe` ends with one line per debug overlay shape in world units, for example `debug solid: box (0.00, 40.00) to (160.00, 60.00)`, `debug ground line: line (0.00, 40.00) to (64.00, 30.50)` or `debug slope: polygon (0.00, 32.00) (32.00, 0.00) (32.00, 32.00)`, and from step 3 `debug light radius: circle at (10.00, 20.00) radius 60.00` and `debug sprite anchor: cross at (1.00, 1.00)`; tests in `tests/render_debug.rs`.

## Pixel goldens (`pixels`)

- **`pixel_hash(size, rgba)`** is XXH3-64 of the width, height and bytes.
- **`check_pixels` and `assert_pixels`** compare against the golden for the test's `Rasterizer` (WARP, Lavapipe, SwiftShader, or WebGPU on the pinned GPU).
    - `WebGpuUnpinned` (WebGPU on any other GPU) skips goldens with a notice, after the test's own sanity checks.
    - Goldens are exact, one per rasterizer, kept as constants in the test.
    - A missing golden fails, like a wrong one. The message gives the actual hash.
    - Natively, the image is written as a PNG to `target/pixel-failures/<test>-<rasterizer>.png` (the `png` crate) for review. In the browser, where there's no file to write, the message carries it as a PNG data URL (`; image: data:image/png;base64,...`, `base64` is RFC 4648's), for a script to save from the test output.
- **`gpu(rasterizer)`** (native) opens the pinned rasterizer and checks its reported version. It fails with "run `cargo xtask fetch-tools`" if the tools are missing.
    - **WARP:** it copies `tools/warp/1.0.20/d3d10warp.dll` next to the test binary, where D3D12 loads it in place of Windows' own copy (as wgpu's CI does). It then requires the DX12 adapter "Microsoft Basic Render Driver" with driver `1.0.20.0`.
    - **Lavapipe:** it points `VK_DRIVER_FILES` at `tools/mesa/26.1.3/lvp_icd.x86_64.json` before any Vulkan instance exists. It then requires a CPU Vulkan adapter reporting Mesa 26.1.3.
- **`gpu_swiftshader()`** (browser, async) creates a WebGL2 adapter through an `OffscreenCanvas` and requires it to be SwiftShader.
- **`gpu_webgpu()`** (browser, async) opens the machine's GPU through WebGPU and names its rasterizer from the browser's own adapter info: `WebGpu` when it reports `WEBGPU_PIN` (`intel`, `xe-lpg`), else `WebGpuUnpinned` (`webgpu_rasterizer`). wgpu's `AdapterInfo` is empty on the browser backend, so the browser is asked (`DECISIONS.md`, "3b-P step 1, pinning WebGPU goldens").
- **`browser_gpu()`** (browser, async) is every browser test's device: SwiftShader's WebGL2, or WebGPU when built with `ENGINE_BROWSER_GPU=webgpu` (`browser_webgpu()`), as `cargo xtask check`'s "test wasm WebGPU" step does: it runs the same tests with Chrome's SwiftShader flags left out, in its own target folder (`target/webgpu`). Without a WebGPU adapter at all, that step fails rather than skips.
- **`block_on`** (native) runs wgpu's immediately ready futures.
- **`draw_test_triangle` and `check_test_triangle`:** a fixed red, green and blue triangle with sanity checks (black corners, colored middle), so a golden is never recorded from a blank render.

Tests: `tests/pixels.rs`.

**Open:** the recording audio sink (Phase 3d).

## GI reference (`gi_reference`, 3b-GI M1)

`DECISIONS.md`, the "3b-GI M1" rows; `docs/design/2d-gi.md`, section 2. A deterministic 2D path tracer over a texel grid, the CPU reference that GI's GPU results are checked against.
- **`GiScene { size, emission, albedo, opacity, sky }`:** linear RGB per texel, row by row from the top; opacity is per channel too, so tinted glass passes tinted light. `GiScene::new(size)` is clear and dark, and `index(x, y)` gives a texel's place.
- **Transport:** a ray marches texel by texel (Amanatides and Woo's grid traversal), skipping the texel it starts in, and takes the length ℓ it runs inside each one.
    - A texel with opacity α > 0 passes (1 − α)^ℓ of the light behind it and adds its radiance (emission plus reflected light) times 1 − (1 − α)^ℓ, so an opaque texel shows exactly its radiance.
    - A glow (α = 0 in every channel) adds emission × ℓ and shades nothing.
    - A ray leaving the grid sees the sky through whatever transmittance is left.
- **`fluence_at(scene, reflected, point, rays)`** sums radiance over `rays` evenly spaced directions, turned by a fixed offset hashed from the point's texel, times 2π / rays. That grid brings reflected light, glows and the sky.
- **Light shapes:** `emitters(scene)` groups emitting occluder texels (some opacity and emission) 8-connected into light shapes. Each shape's emission is integrated over the angle it spans from the point, at 16× the grid's density (at least 8 rays), counting only that shape's light; a point inside a shape samples the whole circle (`DECISIONS.md`, "3b-GI M1, 2D emitter spans"). `fluence_with` takes the shapes found once.
- **`radiance_bins(scene, reflected, point, rays_per_bin)`** gives the mean radiance in each of `BINS` (64) equal arcs, from the same rays `fluence_at` casts, so the bins times 2π / 64 add up to the fluence.
- **`reflecting(scene)`** lists the texels that reflect: occluding, with some albedo, and on a surface, meaning at least one free neighbour of 8 (outside the grid counts as free). Buried texels stay dark (`DECISIONS.md`, "3b-GI M1, after the first reference run"). `texel_center(size, i)` gives a texel's middle.
- **`trace(scene, rays)`** gives `Traced { fluence, reflected, bounces, converged }`. Each reflecting texel reflects albedo × `gathered(...)`: with a surface normal (`surface_normal`, toward its free neighbours of 8), the 2D Lambertian ½ ∫ L·max(0, cos θ to the normal), which is L under even light; open on opposite sides, φ / 2π (`DECISIONS.md`, "3b-GI M1, Lambertian walls"). Bounces iterate.
    - **Stopping (`DECISIONS.md`, "3b-GI M1 step 3" and "stopping on the remainder"):** the added light must shrink by a ratio r that is steady over 3 passes in total. Then the bounce stops, adding the geometric rest Δ·r / (1 − r) per texel, when either:
        - every texel's own ratio is within 1% of r, and that estimate settles within 0.1%; or
        - every texel's leftover, with r the larger of the total's ratio and its own, is under 0.1% of its value (increments under 1e-12 of the value count as done). Inner texels of thick walls need this; `lit_wall` never settled texel by texel.
    - `converged` is false if `MAX_BOUNCES` (64) comes first.
    - Fluence is then taken at every texel's center. It's deterministic, bit for bit.
    - In release, the 128² closed boxes at albedo 0.9 and 0.99 settle in 53 passes.

Tests: `tests/gi_reference.rs`, natively and in the browser (4 s there):
- an 8-texel disc against the exact angle its texel squares subtend, within 0.2% at 5 distances and 3 directions;
- an empty grid and the sky;
- an opaque ring shutting light out, and a half-transparent ring against an independently integrated Beer–Lambert value, within 1%;
- a glow adding light without shading;
- bounce adding light, converging, staying under the geometric bound, and being deterministic;
- bounce reaching the exact fixed point of its rays, solved directly, within 0.1% in small boxes: albedo 0.9 and 0.99, walls 3 thick, and a 10×10 block;
- `lit_wall` and a sphere room converging at 32 rays;
- a 2×2 light 130 texels off at its exact angle (1e-3) with 256 rays;
- a lamp seen through a 1-texel gap at its exact visible sliver (0.5%);
- light shapes grouping 8-connected, glows excluded;
- buried texels not reflecting;
- a furnace box (walls emitting E at albedo 0.5 and 0.9) at radiance E / (1 − a) inside, within 1%;
- surface normals: a flat face, an inner corner, the grid's edge, and none for a wall open on both sides.

The continuous 2L·asin(R/d) check at R = 128 runs in `cargo xtask gi-reference` (M1 step 3).

## GI scenes (`gi_scenes`, 3b-GI M1 step 2a)

`DECISIONS.md`, "3b-GI M1, the scene set", "tinted transmission" and "glass depth"; `docs/design/2d-gi.md`, 2.2 and 8.1. Rasterizing, and the standard 2D scenes as `GiScene`s.
- **`coverage(size, shape)`** gives each texel's share of a `Shape` (disc, turned rectangle, or soft-edged disc), from 16×16 samples.
- **`draw(scene, shape, paint)`** applies the decided occluder rule. `Paint { emission, albedo, alpha, color, mode }`:
    - **Binary:** opaque where coverage × alpha ≥ 0.5.
    - **Fractional:** opacity 1 − (1 − coverage × alpha) × color per channel.
    - **Glow:** adds emission × coverage and never occludes.
- **Scenes,** all rooms with 4-texel walls, so the sky never reaches inside; 128×128 unless noted:
    - `closed_box(albedo)`;
    - `thin_wall(thickness, offset, angle)`;
    - `ringing_probe()` (256×256);
    - `small_lights(n)`;
    - `area_lights()`;
    - `dense_occluders()`;
    - `bleed_box(red)`;
    - `switch_room(on)` (the lamp occludes either way);
    - `lit_wall()`;
    - `light_entry(center)`;
    - the occluder set: `occluder_room()`, `soft_rock(mode)`, `glow_over_wall()`, `glass(mode)` (2 texels thick) and `threshold(alpha)`.

Tests in `tests/gi_scenes.rs`, natively and in the browser (19 s there):
- coverage;
- each occluder rule;
- every scene's size and closed walls;
- each scene holding what its test needs;
- the occluder set;
- glass passing (0.5 × (0.5 + 0.5 × color))² per channel within 1%.

## Directional GI on sprites (`gi_sprites`, 3b-GI M1 step 2b)

`DECISIONS.md`, "3b-GI M1 step 2b, directional light on sprites"; `docs/design/2d-gi.md`, 4.5 and 6.1.
- **Shading:** each of the 64 bins acts as one of `lit_mapped`'s lights. Its weight is its share of the fluence, per channel, and its direction `toward(k, elevation)` is the bin's middle raised by e toward the viewer.
    - `normal_shade(bins, n, e)` is Σ weight × max(0, n·d).
    - `six_way_shade(bins, a, b, e)` is Σ weight × `six_way_light`'s half-axis rule, mixed toward flat by A's alpha.
    - Both are ratios to the flat sprite's GI light, so they don't depend on GI's calibration.
- **The sphere:** `engine-render`'s six-way test sphere, 32 texels (`sphere_normal`, and `sphere_maps` quantized to 8 bits as the GPU samples them), at the middle of `gi_scenes::sphere_room(SphereLights::{Orbit(k), Opposite, Strip})`.
    - It occludes (white, albedo 1). Its texels read GI at `read_point`: one texel past its surface along their outward normal.
    - `SPHERE_TEXELS` are the 5 texels the six-way test's 12 checks fall on.

Tests in `tests/gi_sprites.rs`, natively and in the browser (9 s there):
- the bins adding up to the fluence;
- one bin shading exactly as `engine-render`'s `six_way_light` does for one point light;
- even light shading by elevation (sin e face-on, cos e / π sideways);
- the sphere scenes' sphere and lights;
- the read points;
- a lamp on the right lighting the right side, and none reaching the left side's edge.

## Height-field GI (`gi_heights`, 3b-GI M1 step 2c)

`DECISIONS.md`, "3b-GI M1 step 2c"; `docs/design/2d-gi.md`, 6.2. The true answer for top-down and isometric scenes.
- **`HeightScene { size, heights, lamps, sky }`:** each texel holds a column from the floor (height 0) up to its height, in texels. `column(shape, height)` raises one where the shape covers at least half a texel. A `Lamp { center, radius, radiance }` is a sphere.
- **Transport:** rays go in 3D and are blocked where they pass through a column. The starting texel is skipped. The floor neither occludes nor reflects, so a ray under it passes under the columns. Direct light only: columns are black, and a ray that meets nothing sees the sky.
- **`fluence_at(scene, point, azimuths, elevations)`** integrates each lamp's light over its own cone: azimuths × elevations / 16 directions (at least 16), spread evenly in solid angle by a golden-angle spiral, where no column or nearer lamp is in the way. An unblocked lamp gives exactly L·Ω (`DECISIONS.md`, "3b-GI M1, after the first reference run"). The rest (the sky) comes from evenly spaced azimuths (turned by the 2D reference's per-texel offset) times evenly spaced elevations, each ring weighted by its cos(elevation) solid angle. Grid rays meeting a lamp bring nothing, but the lamp still blocks what's behind it.
- **`visibility(scene, point, lamp, samples)`** is the share of a lamp the point sees, from points spread over its disc by a golden-angle spiral.
- **The scene:** `gi_scenes::height_walls()` is design 6.2's top-down scene at 16 texels a unit. A lamp of radius 2 sits at height 16 in a room whose walls stand 64 tall, with walls of heights 8, 16 and 32, 12 texels out.

Tests in `tests/gi_heights.rs`, natively and in the browser (1 s there):
- a lamp against its exact solid angle, within 1%, and a far small lamp exactly (1e-9) with a coarse grid;
- the sky over the whole sphere;
- walls casting the shadow their height gives: full shadow and full light where the lamp's extremes say, and a penumbra brightening with distance;
- the floor neither occluding nor lighting (a lamp below it is seen under a column);
- the heights scene.

Mutations checked: columns reaching under the floor, and walls 20% short, each fail.

## Layered GI (`gi_layers`, 3b-GI M1 step 2d)

`DECISIONS.md`, "3b-GI M1 step 2d"; `docs/design/2d-gi.md`, 4.7 and 6.3. The true answer that the per-layer and thin-volume options (A to D) are measured against.
- **`LayeredScene { size, layers, lamps, sky }`:**
    - Each `Layer { depth, thickness, grid }` is a slab centered `depth` texels behind the playfield, holding a 2D-reference texel grid; each texel is a box through the slab.
    - Lamps are spheres (`gi_heights::Lamp`), each tagged with its layer.
- **Transport:** the 2D reference's rule inside each slab, with optical length measured with depth scaled by 1/T. A texel then acts as a unit cube: crossed in-plane or face-on, it passes (1 − α), and a glow seen face-on adds its emission once. Rays go in straight 3D lines. Direct light only. Rays leaving the cards' extent see the sky.
- **`fluence_at(scene, point, azimuths, elevations)`** gives a `Fluence { by_layer, sky }` (with `total()`): the 3D fluence as in 2c, split by which layer's emitters it came from. Lamps' light comes over their cones, through the slabs in the way. Each layer's emitting texels form light shapes (8-connected): opaque ones are integrated by area over their texel boxes' faces turned toward the point (evenly spaced points weighted by cos θ · area / r², faces against an opaque neighbour skipped), and other shapes over the cones of their bounding spheres, each counting only its own light (`DECISIONS.md`, "3b-GI M1, layer light shapes"). The grid of directions brings glows and the sky. The point's own texel is skipped inside a slab.
- **The diorama:** `gi_scenes::layered_diorama()`, with 128×128 cards in slabs 8 thick at depths from parallax (camera 64 out).
    - Background (depth 64): a rock wall with a cool glow.
    - Playfield (depth 0): ground, two pillars and a warm lamp.
    - Foreground (depth −10.7): fractional leaf bars.
    - `LAYERED_RECEIVERS` reads free and fractional texels at their mid-plane, and the opaque background one unit in front of its face (design 4.5).

Tests in `tests/gi_layers.rs`, natively and in the browser (14 s there):
- a lamp against its exact solid angle in its own layer and another (1%);
- the sky;
- a wall shadowing its own layer;
- a texel passing (1 − α) face-on, against an exact integral over the lamp's cone (0.2%), and in-plane (1%);
- a far small lamp exactly (1e-9) with a coarse grid;
- an emitting patch at the exact solid angle of its face, on its axis and far off it (1%), and seen edge-on from 1 unit in front of its card (0.5%);
- the diorama: its depths, light crossing layers, and a pillar's shadow.

Mutations checked: true 3D length in place of unit-cube texels, and a layer never shadowing itself, each fail.

## GI reference files (`gi_files`, and `cargo xtask gi-reference`; 3b-GI M1 step 3b)

`DECISIONS.md`, the "3b-GI M1 step 3" rows.
- **Format:** data as little-endian f32 (`encode`, `decode`), and a `Manifest` per reference as `key: value` text with these keys:
    - `name`, `kind` (`field`, `thin-walls`, `sphere-bins`, `heights` or `layers`) and `size`;
    - `rays`, `bounces` and `converged`;
    - `layout`, the values' order in words;
    - `spots`;
    - a `file` line per data file, with its hash: the engine's `StateHasher` over its bytes (`hash`). `Manifest::check` compares a file against it.
- **`cargo xtask gi-reference [--only <name>]`** (it re-runs itself in release) writes to `engine/testkit/references/gi/`.
    - First it checks the tracer against 2·asin(R/d) for a disc of radius 128 at 2R, 3R and 4R, within 1%: measured 0.543%.
    - Then it runs 36 jobs, one thread per core. Each doubles its rays from 1,024 until its spot values change by under 0.5% (at most 65,536), and refuses an unconverged bounce.
    - **20 full fields:** fluence per texel, and reflected light per reflecting texel, rounded to f32 before the final fluence pass. Spot texels are 8 lit free texels, Pcg32-drawn.
    - **Thin walls** at 0°, 30° and 45° and open: each variant's mean direct fluence over texels 88..104 × 56..72.
    - **10 sphere scenes:** 64 bins at the 5 sphere texels, bounce included.
    - **Heights:** visibility per floor texel (256 samples), and 3D fluence on a 4-texel floor grid.
    - **Layers:** the 6 receivers' fluence by source layer and sky.
    - 3D ray counts split into azimuths × elevations as squarely as they can.

Tests: `tests/gi_files.rs` (round trips, a changed byte failing its hash, bad manifests refused), and xtask's unit tests (the 0.5% rule, doubling, spot texels, the job list, the azimuth split, task parsing).

**The committed references** (Nov 2, 2026): 36 under `engine/testkit/references/gi/`, 4.8 MB, made in about 10 minutes on 22 cores. `.gitattributes` keeps the data binary and the manifests LF, so the hashes hold on every checkout.
- Most settled at 2,048 rays. The red bleed box needed 4,096, dense occluders 8,192, and heights 32,768.
- Every bounce converged, in 8 to 32 passes.

`tests/gi_references.rs` embeds them all with `include_bytes!`, natively and in the browser:
- every file against its manifest's hash and its kind's size, every value finite and at least 0;
- the 8 spot texels of the 0.9 closed box, the red bleed box and fractional glass, recomputed bit for bit from the committed reflected light.
