# Living Minds' divergence harness (`engine/minds-harness`, crate `engine-minds-harness`)

Living Minds Phase 1. The design is the Living Minds spec, [Living Minds: Neural NPC System — Design Spec](https://claude.ai/artifact/W8QSgYd3GyWzWKi18WDSZr), "Evaluation" and "QA and phase showcases". The plan is `DECISIONS.md`, "Living Minds Phase 1 plan" (approved Nov 13): eleven steps, each with its design points asked when it starts. The module itself is `docs/spec/minds.md`.

**What it is for.** A shipped build has no run seed (the spec's R2), so no test can compare one run with another. The harness plays many headless runs of one world and measures the spread: how far apart runs drift over game time, and whether they collapse into a few outcomes. Later phases use it as their measure.

**Tests run so far** (the owner's standing go-ahead of Nov 13 covers this crate's tests and programs, natively and in the foreground): `cargo test -p engine-minds-harness`, 25 passing (step 1's 14, step 2a's 8 and step 2b's 3). Not run on WebAssembly; the crate was checked to build for it. Step 2a's world builder is in `engine-minds` and its test runs are logged in `docs/spec/minds.md`.

## The crate (Phase 1 step 1)

**Decided** Nov 13 (`DECISIONS.md`, "Living Minds Phase 1 step 1").
- **A library beside `engine-minds`,** chosen over a tool crate under `benches/` and over a module inside `engine-minds`: the spec has Phase 2's training take its trajectories from the harness and Phase 6's test game run it on its own data.
- **Headless and without Burn.** It depends on `engine-minds` and, since step 2a, `engine-ecs`.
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

## The world a run plays (`world`, Phase 1 step 2a)

**Decided** Nov 13 (`DECISIONS.md`, "Living Minds Phase 1 step 2" and "step 2a").
- **The harness plays any game's documents,** built by `engine_minds::setup` (`docs/spec/minds.md`, "A world from a game's documents"). The first are the Phase 0 showcase's village: 50 villagers in nine regions.
- **For that village a game-day is one game hour and a step is a sixth of a game second.** Both are the owner's, chosen from timings (below), and are `Clock::default()`.

**`Clock { day_seconds, steps_a_second }`** says how a world keeps time; `steps_a_day()` is 21,600 for the default. A clock with no day or no steps is refused.

**`MindsWorld::new(&loaded, entropy, clock)`** is a world at game time 0 with its schedule built: nobody playing, on one thread, with the default `WorldSettings`. It is a `Playthrough`: `play_day` takes a day's steps.
- `step()` moves game time on by the clock's step and runs every system; `steps()`, `seconds()`, `clock()`, `minds()`, `world()` and `world_mut()` read it or reach into it.
- A batch makes one for each run from the same `Loaded`: `play_batch(plan, source, |_, entropy| MindsWorld::new(&loaded, entropy, clock).unwrap(), read)`.

**The timings the owner chose from** (Nov 13; the showcase village, one thread, a release build, six game hours at each step size, seed 1; a throwaway test, not kept):

| Step | A game hour takes | Chats a game hour | Region changes a villager a game hour |
|---|---|---|---|
| 1/60 s, the showcase's own | 1.80 s | 6,944 | 86.0 |
| 1/6 s, **chosen** | 0.37 s | 6,886 | 86.6 |
| 1 s | 0.17 s | 6,167 | 82.3 |
| 10 s | 0.035 s | 2,614 | 25.4 |

The 1/60 s row ran 1.85 game hours, not six. At the chosen step and day a game-year of 365 days is about 136 seconds a run on one thread, so a hundred villages for three game-years is about 11 processor-hours. The machine has 24 threads.

**Mine, not asked:**
- **The world is built with the default settings,** 60 steps a second, as it was when timed. So a Near mind thinks every 6 steps, which at this step is once a game second where the showcase's villagers think ten times a second; and the world's entropy takes a new key every 3,600 steps, which is every 600 game seconds. The timings above were taken this way.
- **With no player every mind is Near,** because the showcase's tiers document says so (`without_a_player`). Bot players are step 3.
- **The village has no paces and nobody is ill:** those are the showcase's own, not in the documents (`docs/spec/minds.md`, "A world from a game's documents").
- **The tests read the showcase's documents where the showcase keeps them** (`examples/minds-village/data`), so the harness does not depend on the showcase's crate, which draws.

**Tests** (`tests/world.rs`, 8): the default clock; the village starts with its fifty villagers at time 0; six steps are a game second, in the world's `GameTime` too; a day plays every step of it; five game minutes change the villagers and someone talks; a seed decides how a village plays; a clock with no day or no steps is refused; a batch of four villages plays through the runner, no two alike, the same on one thread and three. They use a clock whose day is a game minute, to stay quick. They did not build before the module existed.

## What happens in the village (Phase 1 step 2b on)

**World events by chance** (the owner's answers, Nov 13; `DECISIONS.md`, "Living Minds Phase 1 step 2b"). The part is engine-minds' (`docs/spec/minds.md`, "World events by chance"); a `MindsWorld` adds its system to its schedule, so the events document's chance events happen in every harness world.

The showcase village's events document now has four kinds, each about 12 times a game-year (a mean gap of 109,500 game seconds):

| Kind | Place feeling | Mood | Salience | Also | Where |
|---|---|---|---|---|---|
| `wolf_attack` | −0.9 | afraid +0.9 | 0.9 | makes the wolf known; wakes sleepers | tagged wild or river: mill, ford, wood |
| `fire` | −0.6 | afraid +0.6 | 0.7 | wakes sleepers | smithy, mill |
| `fair` | +0.6 | cheerful +0.6 | 0.6 | | tagged trade: market |
| `good_harvest` | +0.4 | cheerful +0.4 | 0.4 | | farm, orchard |

The wolf attack's effects are the showcase's own; the other three kinds' numbers were my proposal, which the owner took. The showcase itself never fires them.

**Tests** (3 more in `tests/world.rs`): the village's four kinds and where each may happen; each comes to 12 a game-year at the default clock, by `chance_within`; with the gaps cut to half a game minute, every kind happens within five game minutes of a harness village.

**Not measured yet:** a whole game-year of the village with its events. Step 9's command does that.

## Open

- **Step 2, the harness's world** (the owner's answers, Nov 13; `DECISIONS.md`, "Living Minds Phase 1 step 2"): the harness builds a world from a game's documents, first the showcase village's, with the code that does it moved into engine-minds; and four things happen in it over game-years: world events by chance, organic events between NPCs, mood changing how events land, and a festival on the calendar. **Built (2a):** `engine_minds::setup` builds a world and its schedule from the eleven documents, the showcase uses it, and the harness plays it with a clock (see "The world a run plays"). **Built (2b):** world events by chance (see "What happens in the village"). **Built (2c):** a witness's mood changes how an event lands, in engine-minds, on in the harness's village and in the showcase alike (`docs/spec/minds.md`, "A witness's mood and how an event lands"). **Built (2d), Nov 14:** organic events between NPCs, in engine-minds, in the ten builds the owner approved (`docs/design/minds-organic-events.md`; `DECISIONS.md`, "organic events: the build order"; `docs/spec/minds.md`, "Organic events, build 1" to "build 10"). They are on wherever a game's documents turn them on, and the showcase village's documents do, which are the ones the harness's tests play (`tests/world.rs`). What 2d does to a run over game-years has not been measured. **Not built:** 2e the festival, which the owner's direction of Nov 14 ("Nothing should be scripted") puts in question: asked before it is designed. My split: 2a the world from documents and a game-day; 2b events by chance; 2c mood; 2d organic events; 2e the festival.
- **Whether the harness runs on the web** (step 11), and how the long run is left unattended (step 10).
