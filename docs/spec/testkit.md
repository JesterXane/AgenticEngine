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

`RecordingBackend` implements `engine-render`'s `RenderBackend` and keeps every submitted `Frame` in `frames`. `describe(&frame)` gives one line per item in draw order, for example `world layer 2: sprite texture 3 at (170.00, 100.00)`: the pass, layer, what it draws, where its origin lands in logical viewport pixels, and any tint other than white. Tests: `tests/render.rs`.

**Open:** the recording audio sink (Phase 3d).
