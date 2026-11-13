# Living Minds' divergence harness (`engine/minds-harness`, crate `engine-minds-harness`)

Living Minds Phase 1. The design is the Living Minds spec, [Living Minds: Neural NPC System — Design Spec](https://claude.ai/artifact/W8QSgYd3GyWzWKi18WDSZr), "Evaluation" and "QA and phase showcases". The plan is `DECISIONS.md`, "Living Minds Phase 1 plan" (approved Nov 13): eleven steps, each with its design points asked when it starts. The module itself is `docs/spec/minds.md`.

**What it is for.** A shipped build has no run seed (the spec's R2), so no test can compare one run with another. The harness plays many headless runs of one world and measures the spread: how far apart runs drift over game time, and whether they collapse into a few outcomes. Later phases use it as their measure.

**Tests run so far** (the owner's standing go-ahead of Nov 13 covers this crate's tests and programs, natively and in the foreground): step 1's 14 tests, natively, all passing. Not run on WebAssembly; the crate was checked to build for it. Step 2a's world builder is in `engine-minds` and its test runs are logged in `docs/spec/minds.md`.

## The crate (Phase 1 step 1)

**Decided** Nov 13 (`DECISIONS.md`, "Living Minds Phase 1 step 1").
- **A library beside `engine-minds`,** chosen over a tool crate under `benches/` and over a module inside `engine-minds`: the spec has Phase 2's training take its trajectories from the harness and Phase 6's test game run it on its own data.
- **Headless and without Burn.** It depends on `engine-minds` only so far; `engine-ecs` joins when a step needs it.
- **Its command-line program** comes with step 9.

## The runner (`runner`, Phase 1 step 1)

A batch plays many runs of one world, each from its own seed, for a number of game-days.

- **`Playthrough`** is what the harness plays: one method, `play_day`. How long a game-day is and what happens in one is the world's business (step 2).
- **`BatchPlan { runs, days, threads }`.** A plan with no threads is refused (`BatchError::NoThreads`). More threads than runs is the same as one each. `machine_threads()` is how many this machine can run at once.
- **`play_batch(plan, source, start, read)`** gives a `RunRecord { run, seed, days }` for every run, in run order.
    - `start(run, entropy)` makes a run's world from its entropy.
    - `read(world, day)` is called at the start, as day 0, and after each day played, so `days` has one more entry than the plan's days.
- **`draw_seeds(source, runs)`** draws a seed for each run from the source, in run order. `play_batch` draws them all before any run starts; a source that fails stops the batch before any world is made.

**Mine, not asked:**
- **A run's entropy is a fixed stream from a seed, and the seed is in its record.** The seeds come from the source the caller passes in, so with the operating system's entropy no two batches are alike, and with a fixed source a batch can be played again, which the tests do. One run of interest can be played again by itself from its seed. This is the harness, a developer's tool; a shipped build still has no seed. `engine-minds` already says of `FixedEntropy` that it is "for tests and the headless harness".
- **Threads change only the time taken.** Each thread takes the next run nobody has; a run shares nothing with another. A test compares a batch on 1, 2, 5, 13 and 40 threads.
- **The start is read as day 0,** so a later step can measure how far apart runs already are before anything happens.
- **A run that panics takes the batch with it,** on several threads as on one.
- **On the web a batch plays on one thread** whatever the plan says: asking a browser's WebAssembly for a thread fails. Whether the harness runs on the web at all is asked at step 11.

**Tests** (`tests/runner.rs`, 14): every run is read at its start and after each day; records come back in order with the seeds `draw_seeds` gives; 200 seeds are all different and 20 runs all end differently; a run played again from its record's seed ends the same; the same source gives the same batch and another source a different one; a batch is the same on any number of threads; four threads play at least two runs at once and never more than four; one thread plays one at a time; a run is told its number; no runs, no days, no threads and a dry source. They did not build before the runner existed.

## Open

- **Step 2, the harness's world** (the owner's answers, Nov 13; `DECISIONS.md`, "Living Minds Phase 1 step 2"): the harness builds a world from a game's documents, first the showcase village's, with the code that does it moved into engine-minds; and four things happen in it over game-years: world events by chance, organic events between NPCs, mood changing how events land, and a festival on the calendar. **Built so far (2a, first half):** `engine_minds::setup` builds a world and its schedule from the eleven documents, and the showcase uses it (`docs/spec/minds.md`, "A world from a game's documents"). **Not built:** the harness's own `Playthrough` over such a world, and the four happenings. Each has design questions still to ask, as do a game-day's length and a harness step's size. My split: 2a the world from documents and a game-day; 2b events by chance; 2c mood; 2d organic events; 2e the festival.
- **Whether the harness runs on the web** (step 11), and how the long run is left unattended (step 10).
