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

## Step 2: the split API (the glue half is in `docs/spec/glue.md`, "The platformer controller")

**Decided** (`DECISIONS.md`, 2026-11-18, "Track C step 2, the controller in the glue"):
- **`Motion`** is the controller's state: everything but the actor. `Motion::step(&mut actor, ...)` steps an actor held elsewhere, such as the glue's `Body`.
- **`Body`** is an actor plus its `Motion`. It derefs to the motion, so `body.vel` and the other fields read as before; lanternfold needed no change.
- **`against_wall(actor, side, solids)`** is now a free function.

Tests: `tests/split.rs` (1), run natively on 2026-11-18. Over 300 scripted steps with every power, a separate `Motion` and actor give the same events, actor and state as `Body`, step for step. lanternfold's `tests/parity.rs` passes with its goldens unchanged.

## Step 3: hooks for future moves

**Decided** (`DECISIONS.md`, 2026-11-18, "Track C step 3, hooks for future moves"):
- **`Move`** is a trait a game implements for a swim, a ladder or a grapple swing. While one is active it steps the body instead of the built-in moves. Its `step` gets the motion, the actor, the controls, the tuning and the solids, and returns `MoveStep { events, done }`.
- **`MoveZone { name, shape, needs_climb, start }`** is a zone in the room (water, a ladder): a trigger shape named in the map, with a function that makes its move.
- **`Moves`** is a body's zones plus the active move:
    - `Moves::step` starts a zone's move when the body enters the zone (with `climb` pressed if `needs_climb`), and ends it when the body leaves or the move is done;
    - `Moves::start(name, move)` starts a move by a call, such as a grapple, which ends only when it says so;
    - `active()`, `began()` and `ended()` report it;
    - with no move active, `Moves::step` is `Motion::step` exactly.
- **`Controls` gains `climb`** (−1 up to 1 down), read only by takeover moves. lanternfold sets it to 0.

**My own judgments, as built:**
- **Re-entry waits:** a zone whose move ended while the body was still inside won't start again until the body has left it, so a swimmer that leaps out isn't caught at once.
- **Begin and end are reported by `Moves`,** not as new `Event` variants, which would break a game's exhaustive match.
- **`Move` needs `boxed()`** (so `Moves` can be cloned), plus `Send` and `Sync`, so moves can live in an ECS component.
- **Zones are checked in their list order.**

In the glue, `Takeovers(Moves)` is an optional component, and `step_controllers` steps through it when present.

Tests: `tests/moves.rs` (5), plus the glue's `tests/controllers.rs` (4, one new), run natively and on WebAssembly in Node on 2026-11-18, all passing. They cover:
- no change with no move active;
- a zone's move starting on entry and ending on leaving;
- a ladder needing up or down, and a move ending itself;
- a move started by a call;
- re-entry waiting until the body leaves;
- a takeover through the glue holding a body against gravity until released.

## Step 4: the tuning file reloading

**Decided** (`DECISIONS.md`, 2026-11-18, "Track C step 4, the tuning file reloading"):
- **Gating:** desktop dev builds only, behind a `dev-reload` feature on engine-platformer and the glue. It is off by default and native only, so a game's dev profile turns it on.
- **`TuningFile::open(path, every)`** reads the file and starts watching it.
- **`poll(now)`** looks no more often than `every`. If the file's modified time has changed, it reads the file again:
    - `Ok` gives the new tuning, which becomes the last good one;
    - `Err` names the file and what is wrong, and the last good tuning is kept;
    - each change is reported once, and the next save is tried again.
- **In the glue,** `TuningFiles` holds the files, each for its kind's row, plus `errors`. `reload_tunings` (start of `Phase::Input`) swaps a good save into `ControllerKinds`; a bad one is logged with `eprintln` and kept in `errors`.

**My own judgments, as built:**
- **`poll` takes the time** as an argument, so tests can drive it; `reload_tunings` passes `Instant::now()`.
- **A missing file at open is an error;** a file that later vanishes or won't read is a bad save.

Tests: `tests/reload.rs` (3, feature `dev-reload`) and the glue's `tests/tuning_reload.rs` (1, feature `dev-reload`), run natively on 2026-11-18, all passing. They cover:
- a saved change is read once, and not before the interval;
- a bad save keeps the last good tuning and is reported once, then a fixed save is read;
- a missing file is an error at open;
- through the ECS, a save reaches its kind and a bad one is kept out.

The tests set the file's modified time themselves, so a change is seen however coarse the file system's clock is.

## Step 5: the arc preview

**Decided** (`DECISIONS.md`, 2026-11-18, "Track C step 5, the arc preview"):
- **`preview(motion, actor, powers, tuning, solids)`** returns the `Arc`s from a standing body, facing its way at full run:
    - the held jump;
    - a tap;
    - with the power, a double jump, pressed again at the held jump's peak.
- **How each is traced:** by stepping a copy of the controller (its state and actor, with scripted controls) until it lands or hits a solid, so it is exactly what play does. The body itself is left alone.
- **Each `Arc`** has its kind, the feet's path step by step, and whether it landed.
- **Nothing is previewed** while the body is in the air.
- **F7** (the host, with `debug-view`) toggles `Runner::debug_arcs()`. The game draws the arcs with `engine_glue::arc_shapes` as the overlay's `DebugKind::Arc` lines.

**My own judgments, as built:**
- **Where a trace stops:** at a landing, at a wall (its speed across zeroed), at a ceiling (its rise zeroed), or after ten seconds.
- **The arc's colour** is pink, `(1.0, 0.55, 0.8)` linear, chosen to stand apart from the overlay's other kinds.
- **Host test change:** the test that used F7 as a key the host doesn't take now uses F8.

Tests:
- `tests/preview.rs` (4), run natively and on WebAssembly in Node on 2026-11-18, all passing:
    - the held jump rises 257.6, as play does, and lands;
    - a tap rises less;
    - a double jump shows only with the power;
    - a wall ends the arc where it is hit;
    - nothing is previewed in the air, and the body is left alone.
- The host's `tests/debug_toggle.rs` (11, one new: F7 flips the preview and the game never hears it).
- The render's `tests/debug_view.rs` (22, one new: the arc's colour, never filled).
- The glue's `tests/controllers.rs` (5 with `debug-view`, one new: a standing controller's arcs as overlay lines from its feet).

## The steep slide, fixed (2026-11-18)

**Decided** (`DECISIONS.md`, 2026-11-18, "The controller's steep slide, fixed"). Found while making track C's demo, and ported as-is from lanternfold: on a slope over 30° the slide never gathered speed, and crept at about 40 a second. Three changes fix it:
- **A sliding body follows its slope down** after each move, by as far as that move dropped, as `Actor::walk_x` steps down walkable slopes. Past the slope's end it stays in the air.
- **Meeting the slope it slides on** keeps the slide's speed; it isn't a landing.
- **On a slope too steep to stand on,** the stick doesn't brake the body: the slide owns the motion.

Tests: `tests/slide.rs` (1): with the stick released, the body stays on a 48° slope and passes 600 a second within 20 steps. It failed at 43 a second before the fix. lanternfold's try-out goldens were re-recorded.

## Still to build (track C's steps)

- Done: the demo, `examples/controller-demo`, linked in `ROADMAP.md`.

## Dropping through one-way platforms (track B2b)

**Decided** (`DECISIONS.md`, 2026-11-30, "Track B2, B3 and B5" and "the plan").

Standing on ground that is all one-way (B2a), a jump press with `Controls::climb` at `DROP_DOWN` (0.5) or more drops through instead of jumping.
- The controller sets the actor's `drop_through`, and nothing counts as ground until the feet are below the top it dropped from. Then the flag clears.
- On any two-way ground, down and jump is a jump as before.
- A jump from below rises through a one-way platform and lands on it.

**Mine, not asked:**
- down read from `climb` rather than a new control;
- the 0.5 threshold;
- the drop's end at the feet passing the top;
- no event for a drop.

Tests: `tests/drop.rs`, 5:
- a drop through the ledge onto the floor;
- down and jump on two-way ground is a jump;
- a jump without down is a jump;
- up through the ledge onto it;
- a replay up and down through it, against its golden.

## Corner correction and the ledge climb-up (track B5a)

**Decided** (`DECISIONS.md`, 2026-11-30, "Track B2, B3 and B5" and "the plan"): each assist is off by default.

- Two optional tuning keys, `corner_correction` and `ledge_climb`, both in units and both 0 (off) when left out. `OPTIONAL` lists them, and every other key is still required.
- **Corner correction:**
  - A rising head stopped by a ceiling is nudged sideways by the smallest amount, up to `corner_correction`, that lets it rise a unit. It tries the facing side first, and the jump goes on.
  - A dash stopped by a step is nudged up onto it, if the step is at most `corner_correction` high.
- **Ledge climb-up:** in the air, pressing toward a wall that stops it, the body climbs on when the ledge's top is at most `ledge_climb` above its feet. It goes up that much and one unit on, and its rise ends.
- engine-reach's search runs the same controller, so it sees the assists a tuning sets.

**Mine, not asked:**
- the keys being optional;
- the nudge order;
- the one-unit tests;
- a climb ending the rise;
- a dash nudged only upward.

Tests: `tests/assists.rs`, 7:
- off unless set;
- a head nudged past a 4-unit corner, but not a 12-unit one;
- a dash up a 6-high step;
- a jump 12 short of a ledge climbs on;
- not pressing toward the ledge doesn't climb;
- a replay of both assists, against its golden.

## Surfaces in the controller, and the cling height (track B5b)

**Decided** (`DECISIONS.md`, 2026-11-30, "Track B2, B3 and B5"): a hazard is an event and the game hurts; the minimum cling height defaults to 0.

- **Optional tuning keys** (`OPTIONAL` now pairs each optional key with its value when left out):
  - `cling_min_height`, 0 by default;
  - `slippery_grip`, 1 by default, which leaves slippery ground unchanged until a game sets it.
- **Clinging:** a wall can be clung to only if none of its solids is tagged no-cling, and it covers at least `cling_min_height` of the body's height. The cover counts the rows its boxes and whole tiles fill beside the body.
- **Slippery ground:** on ground that is all slippery, the ground acceleration is multiplied by `slippery_grip`.
- **Hazards:** `Event::Hazard(solid)` comes every step the body touches a hazard-tagged solid on any side, sorted, for the game to hurt. lanternfold and controller-demo ignore it for now.
- When nothing is tagged and there is no minimum cling height, none of this is looked at. Without that shortcut, lanternfold's reach tests went from 2.4 s to 6.6 s.

**Mine, not asked:**
- the grip as a multiplier, defaulting to 1;
- all ground slippery, not any;
- hazard events every step, on all four sides;
- how the cover is measured.

Room-file keys for surfaces are not built yet.

Tests: `tests/surfaces.rs`, 5:
- no-cling;
- the minimum height;
- the grip;
- a hazard named;
- a replay across a slippery floor with a cling on one wall and none on a no-cling wall, against its golden.
