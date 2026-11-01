# Roadmap

Adapted from the research document's roadmap for a separate repo. In the research, Meat Grinder was the first customer; here it is a reference to port from (whether it later imports the engine is open). The **phase order is Decided** (Oct 30). Store builds are in scope for the first game, but where the wrapper work goes is **Open** (`DECISIONS.md`, question 3).

## Phase 0: Ship Meat Grinder (in its own repo)

Meat Grinder releases Oct 31, 2026. Items the research flagged for that launch are listed in the research doc's Open questions (iPhone audio session, the unprefixed `intro_seen` save key, itch.io's AI disclosure, and `structuredClone` on iOS below 15.4 if the physics deaths ship). They are Meat Grinder work, not this repo's.

## Phase 1: Foundations

**Decided (re-planned for Rust, Oct 30).** Each step is one change, built test-first. Steps 6 and 8 use winit and gilrs, with Steam Input on Steam builds (`DECISIONS.md`). ARM is not covered by the gate until hosted CI exists. Meat Grinder's modules are references for behavior and test cases, not code to port. Done: PCG32 in `engine-core` (`docs/spec/core.md`).

1. **Done (Oct 30): Tests on both targets.** Run every crate's tests natively and as WebAssembly in Node, using the `wasm-bindgen-test` crate with `wasm-bindgen-test-runner` as Cargo's runner for `wasm32-unknown-unknown`. By default it runs in Node; headless Chrome and Firefox are options ([wasm-bindgen guide](https://github.com/wasm-bindgen/wasm-bindgen/blob/main/guide/src/wasm-bindgen-test/browsers.md)). One command runs the whole suite: native and Wasm tests, clippy, format.
2. **Done (Oct 30): Replay-hash harness** (`engine-testkit`). Runs a step function over recorded inputs and hashes the state. Native and Wasm tests assert the same committed golden hash, which checks that both builds agree without running them together. Its first use is PCG32 sequences.
3. **Done (Oct 30): Safari 15.0 gate** (`cargo xtask check`, last step). Until a game's web build exists, it checks the release Wasm test binaries, which contain all engine code. It removes the `target_features` section itself rather than with `wasm-opt --strip-target-features`, because that rewrite emits compact imports (binaryen 132+) that the Safari-only check can't parse. An engine build with `+simd128` fails the gate. Original plan: Build the release `.wasm` and validate it against the Safari 15.0 feature set with `wasm-opt`. That set: rustc's defaults (multivalue, mutable-globals, reference-types, sign-ext, nontrapping-fptoint, bulk-memory, per [rustc's target page](https://github.com/rust-lang/rust/blob/main/src/doc/rustc/src/platform-support/wasm32-unknown-unknown.md)) are all in Safari 15, while SIMD (16.4), exceptions (15.2) and threads are not ([webassembly.org feature table](https://github.com/WebAssembly/website/blob/main/features.json)). Validating the `.wasm` directly does not catch SIMD, because `wasm-opt` accepts the features a module declares. The gate must first run `wasm-opt --all-features --strip-target-features`, then validate with the Safari 15.0 flags. I verified this on Oct 30: a SIMD build passed the direct check and failed the two-step one. A test proves the gate rejects a SIMD build.
4. **Done (Oct 30): Deterministic math** (`engine-core`; `docs/spec/core.md`).
    - An integer hash, chosen from cited options.
    - PCG32 float helpers.
    - Easing.
    - Trig and other approximated functions (sin, cos, atan2, exp, pow) built from exact operations, with the method chosen from cited options (Box2D v3 writes its own trig).
    - Golden hashes cover every function on both targets.
5. **Done (Oct 30): Fixed-step loop** (`engine-platform`; `docs/spec/platform.md`). `advance` takes elapsed time, so no fake clock was needed; it moves to step 8, where the host reads a real clock. Original plan: Pure accumulator logic: fixed `dt`, a cap on steps per frame, and the interpolation fraction for drawing between steps. Tested with a fake clock; Meat Grinder's `loop.js` tests serve as the behavior reference.
6. **Done (Oct 30): Input action map** (`engine-platform`; `docs/spec/platform.md`). The owner widened its scope to include pointer positions and analog axes. Original plan:
    - Bindings by physical key, pointer and touch, and gamepad. Press counting per step, and release of everything on focus loss.
    - Pure logic fed by events, so tests drive it with a scripted event source from the test kit.
7. **Done (Oct 30): Storage** (`engine-platform`; `docs/spec/platform.md`). The localStorage backend moves to step 8. Original plan:
    - One interface with backends for native files and browser storage.
    - Namespaced keys, versions, ordered migrations, export and import.
    - Blocked or full storage degrades instead of crashing; in-memory and always-failing stand-ins live in the test kit.
8. **Done (Oct 30): Window host** (`engine-host`; `docs/spec/host.md`). A new crate, so `engine-platform` stays headless. Native windows and the browser canvas share one winit host; a demo app (`examples/host-demo`) is the web build the Safari gate checks. Steam Input is not wired in yet: it needs steamworks-rs, which is not approved. Original plan: A native window and a browser canvas that run the fixed-step loop and feed input. Size and DPI fitting replace Meat Grinder's canvas fit. Pause on focus loss. Extend the Safari 15.0 gate to this web build's final `.wasm`, after `wasm-bindgen`. Also moved here: the browser localStorage save backend (from step 7) and a fake clock for the test kit (from step 5).

**Moved out of Phase 1:**
- **Phase 3, with their layers:**
    - The recording render backend, the recording audio sink, font loading and quality tiers.
    - Old-Safari *browser* behavior: no `structuredClone`, no OffscreenCanvas 2D. With Rust these matter only in the small JavaScript glue, which step 3's feature gate does not cover.
- **When a game needs them:** share and clipboard.
- **Phase 2:** debug overrides.

**Gate:**
- Every Phase 1 crate passes its tests natively and as Wasm.
- Replay golden hashes match on both.
- The release `.wasm` passes the Safari 15.0 feature gate.
- The window host runs the loop and reads keyboard and gamepad input, natively and in headless Chrome.

## Phase 2: Systems-first core

**Decided** (Oct 30): seven steps, each one change, built test-first (`DECISIONS.md`, "Phase 2 plan").

1. **Done (Oct 30): World** (`engine-core`; `docs/spec/core.md`). The game's own entity struct in a growable array, with engine slots, generational handles and flags.
2. **Done (Oct 30): Scheduler** (`engine-core`; `docs/spec/core.md`). Systems in a fixed order, declaring the resources and event queues they read and write; `build` rejects mismatched declarations.
3. **Done (Oct 30): Event queues** (`engine-core`; `docs/spec/core.md`). Queues cleared at the end of each step, capped outboxes the host drains, and given resources, all registered on the schedule.
4. **Done (Oct 30): Timelines and tweens** (`engine-core`; `docs/spec/core.md`). Keyframe and event tracks on a playhead, an `Ease` enum, `Lerp`, and a scaled clock with hit-stops generalizing Meat Grinder's dual clock (`death.js` `updateDeath`).
5. **Done (Oct 30): Scene stack** (`engine-core`; `docs/spec/core.md`). The game's scenes on a stack with immediate transitions, per-scene update and draw flags, per-scene lifecycle inboxes, and a director running each active scene's schedule.
6. **Camera:** all 22 of Keren's "Scroll Back" techniques in one per-axis pipeline, in two commits. **6a done (Oct 30)** (`engine-core`; `docs/spec/core.md`): locking, averaging, static- and dual-forward focus, the window with push and pull zones, platform- and position-snapping, lerp and spring smoothing, edges, zoom and the offset hook. **6b done (Oct 30):** auto-scroll, camera- and cinematic-paths, projected, target, cue, region and gesture focus, region-based anchors, zoom-to-fit.
7. **Done (Oct 30): Sample game** (`examples/sample-game`). An original tiny side-scroller running entirely on systems: world and flags, one schedule per scene, event queues and a sound outbox, hit-stop, a safe-time playhead, the scene stack (play, paused, win, over) and the camera. A scripted playthrough (`tests/replay.rs`) wins, with golden checkpoints matching natively and as WebAssembly.

**Phase 2 gate: met (Oct 30).**

**Gate:** a small sample game runs entirely on systems, and a recorded input log replays to the same state hash.

## Phase 3: Look, juice, sound, and the agent pipeline

**From Nov 1 on, every phase and sub-phase ends with a demo document** (`CLAUDE.md` rule 9): a Claude document showcasing what it added, with screenshots from real renders (before and after where it matters), linked here when made.

**Decided** (Oct 30): five sub-phases (`DECISIONS.md`, "Phase 3 plan"); research in `reports/Phase 3 render audio asset stacks.md`.

- **3a, render foundation** (`DECISIONS.md`, "Render foundation (Phase 3a)"). Steps:
    1. **Done (Oct 30):** recording render backend and render API (`engine-render`; `docs/spec/render.md`): a retained scene graph with world and screen passes, hierarchy, layers and interpolation, and linear premultiplied colors.
    2. **Done (Oct 30):** wgpu device, offscreen target and readback; the pinned test rasterizers (WARP 1.0.20, Mesa 26.1.3 lavapipe, SwiftShader in Chrome) via `cargo xtask fetch-tools`, and exact-hash pixel goldens on all three.
    3. **Done (Oct 31):** instanced sprite batcher and atlases: packing at run time, mipmaps built on the GPU, PNG input, and pixel goldens on all three rasterizers.
    4. **Done (Oct 31):** shapes (lyon): fills, strokes, dashes, linear and radial gradients, per-zoom tessellation, and MSAA (1 or 4 samples) in one renderer for sprites and shapes.
    5. Text, in two parts (`DECISIONS.md`, "Text, part a"):
        - 5a. **Done (Oct 31):** MSDF text: Noto Sans baked offline by `cargo xtask bake-font` (with kerning), the text API, layout, outline and shadow, and goldens on all three rasterizers.
        - 5b. **Done (Oct 31):** runtime text behind the same API. glyphon passed a WebGL2 spike but couldn't rotate or keep the draw order, so cosmic-text shapes, swash rasterizes, and glyphs become distance fields drawn by our MSDF pipeline. It's behind the `runtime-text` feature.
    6. **Done (Oct 31):** camera and viewport hookup (`View::from_camera`), render scale with dynamic resolution, CPU timing from the engine's clock, GPU timing with wgpu-profiler, and an on-screen timing overlay.
    7. **Done (Oct 31):** window surface on the host (native and web, WebGL2). The host renders the game's scene at the render scale and presents it letterboxed, and recovers from a lost surface or device.
    8. **Done (Oct 31):** the sample game drawn (`examples/sample-game/src/draw.rs`). The look is made in code: a stone tile and exit door atlas, shape characters with eyes, glowing sparks and a HUD and banners in Noto Sans. A `render_sync` system runs last in every scene. The scripted replay has goldens at six checkpoints plus one interpolated frame: a describe hash (the same natively and in Wasm) and exact pixel goldens on WARP, lavapipe and SwiftShader. The replay's state goldens are unchanged.

    **3a gate: met (Oct 31).**
- **3b, look** (`DECISIONS.md`, "Phase 3b plan"; research in `reports/Ori and Hollow Knight look techniques.md`). Steps:
    1. **Done (Oct 31):** layer groups with their own targets, render scale, parallax and zoom (`engine/render/src/groups.rs`); HDR (`Rgba16Float` groups into an `Rg11b10Ufloat` scene) with an 8-bit fallback, on by default where the device renders it. Goldens on WARP, lavapipe and SwiftShader; the earlier goldens are unchanged.
    2. **Done (Oct 31):** per-group Gaussian blur (layered depth of field) in viewport pixels with a guard band (`engine/render/src/groups.rs`), and per-layer fog with a height gradient and desaturation, kept in the scene and ramped across layer ranges (`engine/render/src/fog.rs`). Goldens on WARP, lavapipe and SwiftShader; the earlier goldens are unchanged.
    3. **Done (Oct 31):** lighting I (`engine/render/src/light.rs`): point and spot lights with Karis's windowed inverse-square falloff, shape lights (sprites and meshes), light rays and a ray visual with drifting dust, ambient ranges in the scene, per-node lit amounts (0 is emissive), and a light buffer per layer group read by the item shaders (light / 2 in 8-bit). Goldens on WARP, lavapipe and SwiftShader; the earlier goldens are unchanged.
    4. **Done (Oct 31):** lighting II, six-way painted light maps: `AtlasBuilder::add_lit` with two maps in Unity's layout (and `LightMaps::pack` from six greyscale images), map pages beside color pages, pseudo-normal Lambert against four light targets (undirected, color and intensity, six half-axis weights) in groups with point lights and mapped art, light heights for rims, and an emissive mask. Goldens on WARP, lavapipe and SwiftShader; the earlier goldens are unchanged.
    5. **Done (Oct 31):** bloom (`engine/render/src/bloom.rs`): Jimenez's mip chain via LearnOpenGL (13-tap downsample with a Karis average first, 3×3 tent upsample) with Flick's soft threshold, settings in the scene blended between steps, a bloom amount per layer group, an additive combine before tone mapping; HDR only. Goldens on WARP, lavapipe and SwiftShader; the earlier goldens are unchanged.
    6. **Done (Oct 31):** final pass (`engine/render/src/finish.rs`, `lut.rs`): exposure, Khronos PBR Neutral tone mapping without its offset, `.cube` LUT grading with a two-LUT mix, an elliptical vignette and interleaved-gradient-noise dither, set in the scene and blended; on by default in HDR, and in 8-bit when a finish asks for it. Goldens on WARP, lavapipe and SwiftShader; the earlier scenes opt out of tone mapping and dither, so their goldens are unchanged.
    7. **Done (Oct 31):** distortion and sway (`engine/render/src/distortion.rs`, `sway.rs`): texture, haze and shockwave-ring distortion nodes bending their layer group and those behind it through half-size offset buffers (HDR), and sprites swaying as bending strips on the scene time in a blended scene wind. Goldens on WARP, lavapipe and SwiftShader; the earlier goldens are unchanged.
    8. **Done (Oct 31):** native-tier motion blur (`engine/render/src/motion.rs`): per-vertex step motion from the scene's previous and current transforms and views, a velocity target beside each moving layer group's color, tile and neighbourhood maxima, and a blur along them by the shutter; off on WebGL2. Goldens on WARP and lavapipe; the earlier goldens are unchanged.
    9. **Done (Oct 31):** coverage and overdraw report (`engine/render/src/coverage.rs`): a headless CPU report of each item's contribution to the final image (through masks kept at atlas load, mesh triangles and glyph boxes, per layer group), overdraw stats and a heatmap, a prune list, readable lines; the last frame's measured pass cost and target memory; a GPU overdraw view counting fragments, natively and on WebGL2. Goldens on WARP, lavapipe and SwiftShader; the earlier goldens are unchanged.
    10. **Done (Nov 1):** hand-drawn pen (`engine/render/src/pen.rs`), ported from Meat Grinder's `hand.js`: shapes with a pen wobble along every edge and lay their strokes down as swelling, tapering ink, with an optional edge shade, boiling 8 times a second on scene time. Goldens on WARP, lavapipe and SwiftShader; the earlier goldens are unchanged.
    11. **Done (Nov 1):** cut-paper letters (`engine/render/src/letters.rs`), ported from Meat Grinder's `letters.js`: its glyph table, roughed edges and off-true letters with its sine hash, laid out, fitted and made into vector shapes with the optional poster stack. Goldens on WARP, lavapipe and SwiftShader; the earlier goldens are unchanged.
    12. **Done (Nov 1):** texture compression (`engine/render/src/packed.rs`, `ktx2.rs`, `xtask/src/pack.rs`): `cargo xtask pack-atlas` packs shipped art into BC7 and ASTC 4×4 KTX2 pages (zstd, mips made like the GPU's, straight color with bleeding) plus PNG fallbacks and a text layout; the runtime reads them with its own KTX2 reader and ruzstd, picking ASTC, then BC7, then PNGs. Goldens on WARP and lavapipe (BC7) and SwiftShader (BC7 and ASTC); the earlier goldens are unchanged.
    - **Gate for 3b: met (Nov 1)** (`examples/look-test`): a diorama using every 3b feature and a feature grid (each feature off and on), at 1920×1080 with goldens on WARP, lavapipe and SwiftShader; the coverage report and the measured pass cost within the owner-approved budgets (`DECISIONS.md`, "3b gate budgets"). The host gained `Game::render` for the grid.
    - **Demo document for 3b: made (Nov 1)** (`CLAUDE.md` rule 9): [AgenticEngine Phase 3b: the look](https://claude.ai/artifact/QFGWeiofKAS9DvSS8m5j4M), every 3b feature in real renders (the diorama, each feature off and on, coverage and cost).
    - Dropped for now: the film finish and ink figures with IK.
- **3b-lint, scene lint** (added Nov 1; `DECISIONS.md`, "Demo safeguards"): automated composition checks for demo scenes, extending the coverage report: grounding, unintended crossings, buried art and tile seams. Its own design questions, built test-first, then run by `examples/look-test`'s tests and every later demo scene's. Runs before 3b-GI.
- **3b-GI, 2D and 2.5D global illumination** (added Nov 1 at the owner's request; brief in `docs/2d-gi-brief.md`, reference prototype `docs/2d-lumen-prototype.html`). Runs after the 3b gate and before 3c: it builds on 3b's layer groups, HDR scene, light buffers, six-way light maps and final pass, 3c's particles and flashes should be able to emit into it, and the Phase 3 bar test should judge the look with it. Real-time GI of our own design for 2D and 2.5D, inspired by Lumen and built on radiance cascades over a 2D distance field, with quality first and cost flat in the number of lights. It must solve the prototype's known weaknesses: ringing, leaks through thin walls, off-screen lights popping in, the neighbor-sampling wall hack, shimmer under camera motion, fixed resolutions, and no normal or height support. Steps, in the brief's order:
    1. Engine findings from the code, with citations, and the owner's answers (checkpoint).
    2. Sourced research: radiance cascades from Sannikov's paper with its artifact fixes and merge strategies; how other engines do 2D lighting and GI; where they fall short.
    3. The design document, `docs/design/2d-gi.md` (or where the owner confirms): goals, a quality bar with a pass/fail test per item, a performance bar on the owner's target hardware (cost flat from 1 to 1,000 lights), architecture, the options to measure, 2.5D features, the public API, tests and the comparison method.
    4. Milestones added here, each shipping something testable (suggested: distance field and debug view, base cascades, bounce, artifact fixes and temporal stability, a measured performance pass, 2.5D features, public API and docs), then built one change at a time.
- **3c, juice and effects:** particles, splats, shake, flash, slow motion, the spectacle kit.
- **3d, audio:** mixer, synth kit, voices, sequencer, the recording sink (open question 14).
- **3e, agent pipeline:** style bible, asset recipes, model-asset path, critics, contact sheets, provenance log (open questions 4 and 5).

**Gate:** palette and image checks pass, and the **bar test** scene (`SPEC.md`) passes the owner's side-by-side review.

## Phase 4: Physics and behavior

Port `engine/gore` (fix its README test command); platformer movement layer; hitboxes and hurtboxes; broadphase grid; decision systems and pathfinding; neural-net brain with offline training.

**Gate:** a trained NPC clears a test level.

## Phase 5: First new game

Genre open (`DECISIONS.md`, question 7). Built from engine modules plus its own content, `SPEC.md` and config, with the genre pack it needs.

## Starting the first build session

1. Read `CLAUDE.md`, `SPEC.md`, `DECISIONS.md`, this file.
2. Ask the owner to confirm or change the Open items needed for Phase 1 (questions 1, 3 and 10 were answered Oct 30; question 2, language, is still open).
3. Record the answers in `DECISIONS.md`, then start Phase 1 with its test kit, one change per request.
