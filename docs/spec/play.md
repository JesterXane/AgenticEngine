# Play: the headless play tool (track Q)

`engine-play` runs a game headless from a script. It saves frames, contact sheets and an event log, so an agent can check its work in motion, not only in stills.

Decided in `DECISIONS.md`, 2026-11-30, "Track D+Q step 5, the play tool":
- an engine crate over a `Playable` trait a game implements, run from the game's own binary (lanternfold: `cargo run --release --bin play -- <script>`);
- scripts as TOML steps by time;
- frames on WARP, the debug overlay optional;
- the done-when run on today's room.

## Step 5a: the script

`Script::read` reads a TOML run:

| Table | Key | What it is |
| --- | --- | --- |
| `[play]` | `steps` | how many steps the run takes (required) |
| | `room` | which room, as the game names it (optional) |
| | `powers` | the moves held, as the game names them (optional) |
| | `debug` | frames with the debug overlay (optional, default false) |
| `[[input]]` | `at` or `when` | at a step, or each time a game condition becomes true |
| | `press` or `hold` | an action, pressed or held |
| | `for` | how many steps it is held |
| `[[shot]]` | `at` or `event` | at a step, or when a game event happens |
| | `every` | an event shot on every occurrence, not only the first |

Every problem is named at its line: the key's own, or its table's. Inputs and shots keep their table's line.

**Mine, not asked:**
- `press` holds the action for `for` steps, 1 if not given;
- `hold` holds it to the end, or for `for` steps if given;
- a `when` input fires each time its condition turns true;
- an event shot saves the event's first time, unless `every = true`;
- an `at` past the run's steps is refused.

Tests: `tests/script.rs`, 2, native and wasm.

## Step 5b: the runner

`run(script, game, capture)` runs a script over a `Playable`. The game says the actions, conditions and events it knows (`actions`, `conditions`, `events`), whether a condition holds now (`condition`), and steps with the held and pressed actions by name, giving that step's events (`step`).

**Before it runs,** every name the script uses is checked against the game's. Unknown ones are all reported at their lines, with the names the game has, and nothing steps.

**Each step:**
1. The inputs whose step it is fire, and so do those whose condition has just become true (false or unread before).
2. Each input holds its action for its steps, or to the end. It is pressed on the step its hold begins.
3. The game steps.
4. Shots are captured after their step, or after their event (the first time, or every time).

**The log** records each input fired (by what it does: "hold" to the end, or "press" for a time), each event and each shot. `capture(game, step, why)` gets the game, to draw the frame (5c).

**Mine, not asked:** the `Playable` trait's shape, the order within a step, and the log's wording.

Tests: `tests/run.rs`, 2, native and wasm, with a stand-in game:
- a run's inputs, events, shots and log;
- unknown names refused before running.

## Step 5c: frames, contact sheets and files

**Decided** (`DECISIONS.md`, 2026-11-30, "Track D+Q step 5, the play tool" and "Track D+Q step 5c, the play tool's debug view").
- **`draw(gpu, renderer, scene, size, clear, debug)`** renders a game's scene at a size on the GPU it is given (a game's play binary gives WARP).
    - With the crate's `debug-view` feature, the debug overlay's shapes are drawn over it, and the renderer is told to show them.
    - Without the feature, a request for them is refused, naming the feature. The feature passes through to engine-render's, off by default as track A keeps it.
- **`contact_sheet(frames, across, shrink)`** sets frames in a grid. Each is shrunk by a whole factor (a pixel the mean of its block) over a white strip with its step in 3-by-5 block digits.
- **`write(dir, name, frames, log)`** saves `<name>-step<NNNNN>.png` for each frame, `<name>-sheet.png` (4 across, a quarter size) and `<name>-log.txt`.

**Mine, not asked:** the sheet's layout, colours and digits, and its 4 across at a quarter size.

Tests, native and wasm except the drawing and the files, which are native only:
- `tests/frames.rs`, 2: the sheet and the files;
- `tests/draw.rs`, 2 with or without the feature: an empty scene is its clear colour, to two levels, since the renderer's output varies it a little; and the debug box drawn with the feature, refused without it.

## Step 5d: lanternfold, and track Q's done-when

lanternfold 090431b: `src/play.rs` implements `Playable`, and `src/bin/play.rs` runs a script:

    cargo run --release --features play --bin play -- <script> [out]

It draws on WARP, and its `play` feature turns on the overlay for that binary alone.

**The done-when run** is `data/play/first-step.play.toml`, on today's try-out: hold right, tap jump when blocked. The log shows the first step cleared: blocked at step 58, one tap, landed on it at step 75. The frame at 75 shows, in the debug view, the wanderer's box on the step's solid.

**Found on the way:** the controller reports `Landed` every step the body stands, so lanternfold's `landed` is its own touch-down (on the ground after being in the air).

## Still to build

- **`cargo xtask play`** for the engine's own examples (decided with step 5): it needs an example implementing `Playable`.

## `cargo xtask play` and controller-demo's course

**Decided** (`DECISIONS.md`, 2026-11-30, "Track D+Q, `cargo xtask play`'s first example"): controller-demo is the first engine example with a play binary.

- **The command:** `cargo xtask play <example> <script> [<out folder>]` runs `cargo run --release -p <example> --bin <example>-play -- <script> [<out folder>]`.
  - Today, controller-demo is the only example with a play binary. Any other example is refused, and the error names the ones that have one.
- **The course** (`examples/controller-demo/src/play.rs`):
  - the real controller, with lanternfold's tuning, on a floor, a ledge 160 high from x 700, and a wall at the ledge's far end;
  - actions `left`, `right`, `jump`, `dash`;
  - conditions `blocked`, `on-ground`;
  - the controller's events by name, with `landed` counted only on touch-down;
  - powers `double-jump`, `wall-jump`, `dash`, `glide`.
- **The play binary:** frames on WARP at 960 by 540. Scripts must leave out `room`, and must not set `debug`.
- **Its script:** `data/play/course.play.toml` runs right, jumps when blocked and dashes at step 120. The run:
  - blocked and jumps at step 77;
  - lands on the ledge at step 100;
  - dashes at step 120;
  - ends with its feet at (1665, 840).

**Mine, not asked:**
- the course's shape and colours;
- the command's form;
- that xtask runs the example's binary through cargo rather than linking the example.

Tests:
- controller-demo `tests/play.rs` (4): the names; the script climbs the ledge and dashes; a power not given goes unused; an unknown power is refused.
- xtask `play_runs_an_examples_play_binary`.
