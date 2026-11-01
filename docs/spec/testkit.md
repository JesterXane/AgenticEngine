# Test kit (`engine/testkit`, crate `engine-testkit`)

Public test stand-ins and harnesses for engine and game tests (`DECISIONS.md`, "Test kit is public"). Games use it as a dev-dependency.

## Replay and golden hashes (`replay`)

**Decided** (Oct 30): Phase 1 step 2.

- `replay(&mut state, &inputs, every, step)` applies inputs in order. It returns `(step, hash)` checkpoints before the first input, after every `every` inputs, and after the last input, using `engine-core`'s `StateHash`.
- `assert_golden(&checkpoints, &GOLDEN)` panics on a mismatch. The message names the first differing checkpoint and lists every actual checkpoint. `first_mismatch` returns the same message without panicking.
- Goldens are constants in the test. The same test runs natively and as WebAssembly (`cargo xtask check`), so both builds must reach the same hashes. Changing a golden needs a commit-message line saying what behavior changed and why (CLAUDE.md rule 5).

Tests:
- `tests/replay.rs` covers checkpoint placement and mismatch messages.
- `tests/golden_pcg32.rs` is the first golden: 10,000 PCG32 draws, recorded natively and reproduced by the WebAssembly build.

## Scripted input (`input`)

`run_script(&mut map, &[&[events], ...])` applies each step's host events to an `ActionMap` and takes one `InputFrame` per step, so tests drive input without a window (`tests/input.rs`).

## Storage stand-ins (`storage`)

- `MemoryBackend` keeps saves in `saves` and corrupt ones in `set_aside`, which tests can read and seed; `with(namespace, text)` starts it with one save.
- `FailingBackend::everything()` fails every call, like blocked storage. `FailingBackend::writes()` fails only writes, like full storage. Its flags can be set one by one.
- Tests: `tests/storage.rs`.

## Fake clock (`clock`)

`FakeClock::new(ns)` implements `engine-platform`'s `Clock`. `advance(ns)` (saturating) and `set(ns)` (backward too) move it. Clones share one time, so a test keeps one handle and gives another to the code under test. Tests: `tests/clock.rs`.

## Recording render backend (`render`)

`RecordingBackend` implements `engine-render`'s `RenderBackend` and keeps every submitted `Frame` in `frames`. `describe(&frame)` gives one line per item in draw order, for example `world layer 2: sprite texture 3 at (170.00, 100.00)`: the pass, layer, what it draws (sprite texture, mesh, text, ray, a light (its radius, or the shape it adds), or a distortion by kind), where its origin lands in logical viewport pixels, and any tint other than white. Tests: `tests/render.rs`.

## Pixel goldens (`pixels`)

- **`pixel_hash(size, rgba)`** is XXH3-64 of the width, height and bytes.
- **`check_pixels` and `assert_pixels`** compare against the golden for the test's `Rasterizer` (WARP, Lavapipe or SwiftShader).
    - Goldens are exact, one per rasterizer, kept as constants in the test.
    - A missing golden fails, like a wrong one. The message gives the actual hash.
    - Natively, the image is written as a PNG to `target/pixel-failures/<test>-<rasterizer>.png` (the `png` crate) for review.
- **`gpu(rasterizer)`** (native) opens the pinned rasterizer and checks its reported version. It fails with "run `cargo xtask fetch-tools`" if the tools are missing.
    - **WARP:** it copies `tools/warp/1.0.20/d3d10warp.dll` next to the test binary, where D3D12 loads it in place of Windows' own copy (as wgpu's CI does). It then requires the DX12 adapter "Microsoft Basic Render Driver" with driver `1.0.20.0`.
    - **Lavapipe:** it points `VK_DRIVER_FILES` at `tools/mesa/26.1.3/lvp_icd.x86_64.json` before any Vulkan instance exists. It then requires a CPU Vulkan adapter reporting Mesa 26.1.3.
- **`gpu_swiftshader()`** (browser, async) creates a WebGL2 adapter through an `OffscreenCanvas` and requires it to be SwiftShader.
- **`block_on`** (native) runs wgpu's immediately ready futures.
- **`draw_test_triangle` and `check_test_triangle`:** a fixed red, green and blue triangle with sanity checks (black corners, colored middle), so a golden is never recorded from a blank render.

Tests: `tests/pixels.rs`.

**Open:** the recording audio sink (Phase 3d).
