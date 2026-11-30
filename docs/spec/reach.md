# Reach: the reachability checker (track D)

`engine-reach` proves which places a room lets the platformer controller reach, by search over its real physics.

Decided in `DECISIONS.md` on 2026-11-19:
- **"Track D with Q's play tool":**
    - a coarse grid, then seeded samples;
    - 2 s per room, counted in steps;
    - run in the game's tests and by a command;
    - Q's tools split between xtask and MCP.
- **"Track D's crate, gates and steps":**
    - a new crate;
    - gates in the room file;
    - seven steps.

## Step 1: the search

`search(setup, starts)` runs from the start feet positions. Each start first settles where it stands. Then it tries input sequences in two phases:
- **The coarse grid** (`grid(powers)`): every sequence from every spot reached.
    - Walks either way of 8, 24 and 64 steps.
    - Jumps running left, standing or running right, at once or 10 steps in, tapped (4 steps) or held (24).
    - With a double or wall jump: no second press, or one 8 or 20 steps after.
    - With the dash: no dash, or one 12 steps after.
- **Seeded samples:** 24 random sequences from each spot, in the order reached. A new spot found goes back to the grid.

Each sequence runs the real controller until it lands, up to 240 steps (4 s). A body that falls out of the room is dropped.

**Spots** are feet positions keyed to a 32-unit column (`CELL`) and the ground's y.

**What it gives** (`Reach`):
- every spot reached, in order;
- where the body left the room's bounds: the top middle of its box, or the side it crossed, with a unit of slack at the sides; one per spot left from;
- the steps run;
- whether the budget ran out before both phases were done.

**The budget** is `ROOM_BUDGET`, 6,000,000 controller steps. The search here ran about 3.4 million steps a second in release, so the budget is about 1.8 s on this machine. Counted in steps, the same setup reaches the same spots in the same number of steps on every machine.

**Mine, not asked:** the grid's values, the samples per spot, the cell, the 240-step limit and the side slack.

Tests: `tests/search.rs`, 5, native and wasm:
- walking reaches the whole floor;
- a ledge is reached within a jump, beyond one only with the double jump, and never beyond that;
- the same setup gives the same spots and steps;
- a small budget stops the search and says so;
- leaving the bounds is reported.

## Step 2: areas, ways and the reports

**Decided** (`DECISIONS.md`, 2026-11-19, "Track D step 2, areas and ways"). The room format's `[[area]]` and `[[way]]` are in `docs/spec/rooms.md`. `check_room(room, solids, tuning, body, budget)` proves each way, in the room's own bounds; `check_room_bounds` takes others. It finds:
- **`Softlock`:** the way can't be crossed with its `with` and `needs`.
- **`Break { without }`:** it can be crossed without one of its needs. A need also in `with` isn't taken away.
- **`Escape { at, side }`:** the body left the bounds other than by an exit's span, one a cell and side.
- **`UnknownMove`:** a move name the controller has no power for.
- **`NoStart`:** the from-area has no standing spot.
- **`Capped`:** a search ran out of its share of the budget.

**How a way is crossed.** Starts are the standing spots a body settles on, dropped every cell along the from-area's top, with the whole body inside the area's width. The way is crossed when a reached spot stands inside the to-area, or when the body leaves by the exit's span on its edge.

**Budget and seed.** The room's budget is pooled: each search gets what is left of it over the searches still to run, so one that ends early or never runs leaves its share to the rest (it was split evenly until 2026-11-30). The seed is the room name's hash.

**The search records escapes per side,** so a crossing by an exit isn't hidden behind an earlier escape out of the top. Above or below counts only within the room's width; beyond it, the body has already left by a side.

**Mine, not asked:**
- dropping starts along the area's top;
- one report per cell and side;
- the pooled budget;
- the seed;
- escapes counted only within the room's width.

Tests: `tests/check.rs`, 6, native and wasm.

## Step 3, in the engine: game moves and held-only ways

**Decided** (`DECISIONS.md`, 2026-11-19, "Track D step 3, lanternfold's checks").

**Game moves.** `check_room` takes a `Pieces`: the game's own moves (`knows`), and the room's solids with those moves held (`solids`), their pieces opened or unfolded. Each search runs over the solids for the game's moves it holds. A fixed `Solids` is a `Pieces` with no moves of its own.

**Held-only ways.** Each crossed way is searched again with tapped jumps only (`Setup::taps`: holds of at most `TAP`, 4 steps, in the grid and the samples). If only held jumps cross it, the check reports `HeldOnly`, unless the way says `held = true`. A way now takes 2 searches plus one per need.

**Starts.** A start whose body would begin inside a solid is skipped, so an area drawn over a wall or a door doesn't start inside it.

**Mine, not asked:**
- a tap is held at most 4 steps;
- a second press is held as long as the first, up to 12 steps;
- starts inside solids are skipped.

Tests: `tests/check.rs`, now 9:
- **The flare:** with the door sealed floor to ceiling, the way needs the flare; with it 300 high in open sky (the try-out before Nov 17), the check reports a break without the flare.
- **The 150-high step:** with lanternfold's tuning before Nov 17 it is held-only. With today's tuning and today's 120-high step it is clean. Marked `held = true`, it is accepted.
- **No start:** an area inside a solid has none.

## The checker's speed

**Decided** (`DECISIONS.md`, 2026-11-30, "Track D, the checker's speed"). The 6-million-step budget (about 2 s) was measured on a flat test room. In lanternfold's room 1, whose ground line has 723 points, the controller ran 18 times slower per step: 189,000 steps a second against 3.5 million with a flat floor. Two changes:
- **engine-physics finds a ground line's segments by search** (`GroundLine::ramps_near`, a binary search of its x-sorted points; `ramp_at`), with the same results step for step. lanternfold's replay goldens are unchanged.
- **A crossing search stops when it crosses** (`search_until`, with `Found::Spot` or `Found::Escape`), as does the tapped one. Only the break searches explore everything, so escapes are found only as far as a crossing search got.

lanternfold's room 1 checks (`tests/reach.rs`, 3) took 47.3 s before these changes and 2.4 s after.

## Step 3 in lanternfold

- **lanternfold 5b5aa36** proves room 1's try-out, and finds both Nov 17 cases.
- **lanternfold b1eca43** reads a map room's `file`. It reports any way between built rooms until how one is crossed is decided; none exist yet.

## Step 4: the reach report

**Decided** (`DECISIONS.md`, 2026-11-30, "Track D step 4, the reach report").
- **`check(...)`** gives a `RoomCheck`: the problems, the steps used and the budget. `check_room_bounds` returns its problems.
- **`report(room, check)`** prints each way with "proved" or its problems in words, then the escapes and the steps used.
- **`cargo xtask reach --tuning <file> --body <w>x<h> <room files>`** (`xtask/src/reach.rs`) checks rooms with only the controller's moves, prints the reports, and fails on a problem.
- **lanternfold's `cargo run --release --bin reach`** prints room 1's try-out with its own moves. Today both ways are proved, in 1,154,631 steps of 6,000,000.

**Mine, not asked:** the report's wording and layout.

Tests: `tests/report.rs` (1) and xtask's reach tests (2, plus the task's parse).

## Step 5: Q's play tool

In `engine-play`; see `docs/spec/play.md`. Track Q's done-when run is lanternfold's `data/play/first-step.play.toml`.

## Still to build

- **Step 6:** the MCP tools and the say-what's-rough report.
- **Step 7:** the demo.
