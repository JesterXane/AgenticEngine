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

## Still to build

- **Step 2:** areas, ways and the reports.
- **Step 3:** lanternfold's checks.
- **Step 4:** the xtask reach report.
- **Step 5:** Q's play tool.
- **Step 6:** the MCP tools and the say-what's-rough report.
- **Step 7:** the demo.
