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

## Still to build

- **5c:** frames on WARP with the optional debug view, contact sheets, and the files written.
- **5d:** lanternfold's `play` binary and the done-when run.
