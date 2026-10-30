# Core (`engine/core`, crate `engine-core`)

Layer 2 of the architecture in `SPEC.md`: fat-struct world, system scheduler, event queues, timelines and tweens, scene stack, camera, deterministic math. Only the random generator exists so far.

## Random numbers (`rng`)

**Decided** (Oct 30): PCG32, XSH-RR output, 64-bit state plus a stream selector ([pcg-random.org](https://www.pcg-random.org/download.html)). Research and speed numbers are in `docs/research.md`, "Seeded random generators".

- `Pcg32::new(seed, stream)` matches pcg-c's `pcg32_srandom_r`; different streams never overlap.
- `next_u32`, `below(bound)` (unbiased, `pcg32_boundedrand_r`) and `advance(delta)` (jump in O(log delta); `delta.wrapping_neg()` goes back) match pcg-c.
- `to_parts` and `from_parts` save and restore the full state.
- Integer operations only, so native and WebAssembly builds give the same sequence.

Tests: `engine/core/tests/pcg32.rs` reruns pcg-c's `check-pcg32` harness and compares all five rounds with its published expected output (`tests/fixtures/check-pcg32.out`).

**Open:** floating-point helpers (for example a value in [0, 1)), and the native-versus-WebAssembly replay test, which needs a way to run tests under `wasm32` (for example the `wasm-bindgen-test` crate, or a WASI target run in Node).
