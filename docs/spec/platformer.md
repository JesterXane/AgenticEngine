# The platformer controller (`engine/platformer`, crate `engine-platformer`)

Track C (`DECISIONS.md`, 2026-11-18, "Track C, the platformer controller", "Track C's steps",
"Track C step 1, the port" and "Track C step 1, lanternfold's two failing movement tests").

## Step 1: the port

**Decided:**
- **What it is:** lanternfold's `src/movement.rs`, ported with its tests. Its parts:
    - **`Tuning`** and **`read_tuning`**: the tuning and its reader.
    - **`Powers`:** double jump, wall jump, dash and glide.
    - **`Controls`:** the stick, plus jump pressed, jump held and dash pressed.
    - **`Event`:** jumped, double jumped, wall jumped, dashed, landed and clung.
    - **`Body`:** an `Actor` with velocity, facing, wall, dash, glide and slide state; its `step` is the controller.
    - **`reach`:** a closed-form `Reach` for a tuning: jump and double-jump heights, and the gaps crossed by a jump, a double jump, a dash and a glide.
- **The moves:**
    - run, at near-instant speed;
    - a variable jump, its rise cut on release but not before `tap_time`;
    - a faster fall than rise;
    - coyote time and a buffered press;
    - double jump;
    - wall cling, slide and jump, with a stick lock;
    - a dash, once in the air;
    - a glide;
    - slides down slopes over 30°.
- **The tuning file:** lanternfold's 22 flat keys, at the top level, read with `engine_agent::doc`. A missing, unknown or non-numeric key is an error naming it.
- **No default tuning:** the engine ships none. Each game gives its own file; the tests use `tests/data/movement.toml`, which has lanternfold's numbers.
- **lanternfold runs on it** (lanternfold 1105f03). Its `src/movement.rs` re-exports this crate and keeps `data/movement.toml`. Its parity test passes with its goldens unchanged.

**My own judgment, as built:** the only code change from lanternfold is the reader's check for unknown keys. `sqrt` is `engine_core::math::sqrt`, which is `f64::sqrt`, so the results are bit-identical.

**Two tests fixed** (they already failed in lanternfold):
- **The held jump** is checked against the height that 60 steps a second actually give, computed in the test. That height is 12.4 below the closed form's 270.
- **The glide test** drops its body from 2,000 higher, so it is still falling when checked.

Tests: `tests/movement.rs` (5) and `tests/tuning.rs` (3) were run natively and on WebAssembly in Node on 2026-11-18, and all passed.

## Step 2, part 1: the split API

**Decided** (`DECISIONS.md`, 2026-11-18, "Track C step 2, the controller in the glue"):
- **`Motion`** is the controller's state: everything but the actor. `Motion::step(&mut actor, ...)` steps an actor held elsewhere, such as the glue's `Body`.
- **`Body`** is an actor plus its `Motion`. It derefs to the motion, so `body.vel` and the other fields read as before; lanternfold needed no change.
- **`against_wall(actor, side, solids)`** is now a free function.

Tests: `tests/split.rs` (1), run natively on 2026-11-18. Over 300 scripted steps with every power, a separate `Motion` and actor give the same events, actor and state as `Body`, step for step. lanternfold's `tests/parity.rs` passes with its goldens unchanged.

## Still to build (track C's steps)

- **C2:** the glue wrapper, and the bridge from track I's `PlatformMove`.
- **C3:** hooks for grapple, swimming and ladders.
- **C4:** the tuning file reloading in desktop dev builds.
- **C5:** the arc preview in the debug view.
- Then the demo.
