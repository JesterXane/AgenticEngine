# Platform (`engine/platform`, crate `engine-platform`)

Layer 1 of the architecture in `SPEC.md`: fixed-step loop, input, storage and the window host. Platform layer: winit and gilrs, with Steam Input on Steam builds (`DECISIONS.md`). Only timing exists so far.

## Timing (`timing`)

**Decided** (Oct 30): Phase 1 step 5.

- **`FixedStep::new(rate_hz, max_frame_ns, max_steps)`:**
    - The simulation steps by `dt() = 1 / rate_hz` seconds.
    - `advance(elapsed_ns)` returns `Frame { steps, alpha }`: run `steps` steps, then draw `alpha` (in [0, 1)) of the way toward the next step.
- **Integer time:** the accumulator holds `elapsed_ns × rate_hz` and takes one step per 1e9, which is exact for whole-number rates. An hour of 60 Hz frames gives exactly 216,000 steps; Meat Grinder's f64 version needed a 1e-9 fudge.
- **Stalls:**
    - Each frame's time is clamped to `max_frame_ns`, and the excess is dropped (Meat Grinder used 0.25 s).
    - At most `max_steps` steps run per frame. Extra whole steps are dropped; the fraction of a step is kept.
- **Elapsed time** is a u64: the host saturates a clock that goes backward to 0.
- **`FpsCounter::new(sample_ns)`:** `tick(elapsed_ns)` counts frames. `value()` is the last completed window's rate, rounded half up, and reads 0 until the first window ends (Meat Grinder's behavior).

Tests: `tests/timing.rs`, which includes Meat Grinder's `tests/loop.test.js` cases converted to nanoseconds.
