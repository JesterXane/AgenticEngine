# Glue (`engine/glue`, crate `engine-glue`)

Track G's module types as ECS components, resources and systems. Design and questions: `docs/design/g-ecs-glue.md` (Q1 to Q9).

## Decided

**Decided** (Nov 13): `DECISIONS.md`, 2026-11-13, "Track G, the ECS glue crate", each answer the design's recommendation:
- **Q1:** one crate, `engine-glue`, at `engine/glue`. Path dependencies on engine crates only; `unsafe` is forbidden.
- **Q2:** wrapper components plus systems for the steps every game does the same way. Game decisions (tree contexts, intents, what hits and bumps do, when to fire or save) stay in the game.
- **Q3:** entities carry a saved `Key(u32)`. Anything gathered across entities is sorted by it.
- **Q4:** wrappers of plain types are saveable; those over private-field state are marked not saved.
- **Q5:** a `Kind` component picks a row of per-kind settings tables, which are resources.
- **Q7:** only what the game's rough loop uses is built before its step 1.
- **Q8:** each step's own test files run after the step, natively and on WebAssembly.

Also binding (`DECISIONS.md`, 2026-11-10, "Track G resumes after the ECS merge"): per-entity state becomes ECS components through wrapper components here, after engine-extract's `Placed(Transform)`, and the module crates stay free of the ECS.

The component and system names are the design's own choices ("Mine, not asked" there), kept as written.

## Keys and kinds (step 1, `src/keys.rs`)

- **`Key(u32)`:** a component. Reflected (saved), with the fixed stable id `engine_glue::Key`. Its `StateHash` writes the same bytes as a `u32`, so hashes match the module replays' `u32` keys. Ordered, so module types keyed by `K: Copy + Ord` take it.
- **`Keys`:** a resource. The game inserts `Keys::default()` before the first `Key` is spawned.
    - `next_key()` hands out the counter's next number. Keys are never reused: a despawned key is never handed out again.
    - `entity(key)`, `len()` and `is_empty()` read the key-to-entity map.
    - `Key`'s hooks keep the map: `on_insert` files the entity, `on_replace` unfiles it (so a despawn, a removal or a new value all unfile the old key).
    - **Explicit keys:** a game may spawn `Key(n)` itself (tests; a fixed id such as the hunt's hunter, `u32::MAX`). One another live entity holds panics, naming both. One at or past the counter is remembered, so the counter skips it even after its holder goes.
    - Reflected, with the stable id `engine_glue::Keys`. The counter and the skip list are saved; the map is not.
- **`rebuild_keys(&mut World)`:** files every `Key` again, from scratch. Hooks are silent during a load, so a game calls it after one.
- **`Kind(u16)`:** a component. Reflected, with the stable id `engine_glue::Kind`; its hash writes the bytes of a `u16`.

Mine, not asked:
- The method names `next_key`, `entity`, `len`, `is_empty`.
- Refusals panic, as engine-ecs's `StableId` does for a held id.
- A missing `Keys` panics with the fix in the message, since a hook can't insert a resource.
- An explicit key may be given again once its holder is gone (it is the game's own choice to reuse it). Only the counter never reuses.
- The fixed stable ids, so moving the code keeps old saves loadable.

## The step's number and length (step 1, `src/clock.rs`)

- **`StepNow(u32)`:** a resource holding the step being run, as `World::step` counts it (0 on the first). Not saved, not hashed.
- **`step_now(&mut World)`:** an exclusive system that sets it, for the start of `Phase::Input`, added as `phases.add_exclusive(Phase::Input, STEP_NOW, step_now)`. `SystemParam` is sealed, so systems can't read the world's count themselves.
- **`FixedDt(f64)`:** a resource, the step's length in seconds, which the game inserts.

Mine, not asked:
- The `STEP_NOW` constant, `"step_now"`, for orders.
- `step_now` panics past `u32::MAX` steps rather than wrapping.
- A schedule checks its resources when built, so a game inserts `StepNow::default()` before building one that reads it. `step_now` also inserts it if missing.

## M8 collision (step 2, `src/bodies.rs`)

- **`Body(Actor)`:** a component around M8's actor; its hash is the actor's.
- **`Velocity(Vec2)`:** units a second on M8's plane; its hash is the vector's.
- **`Moved { before, hit_x, hit_y }`:** this step's start and what stopped each axis. Marked opaque: never saved, rewritten each step.
- **`Scenery(Solids)`:** the level's solids, a resource the game fills. Not saved.
- **`Crowd(ActorGrid<Key>)`:** the crowd grid, a resource the game makes with the level's bounds and a cell size. Not saved.
- **`crowd`** (for the start of `Phase::PrePhysics`): clears the grid and inserts every body that has a `Key`, with its box and layer, as it stands at the step's start. Queries come back sorted by key.
- **`move_bodies`** (`Phase::Physics`): for every body with a `Velocity`, `move_x(v.x × dt)` then `move_y(v.y × dt)` through the scenery, recording `Moved`. What a bump does (bounce, stop, zero the remainder) is the game's, ordered `.after("move_bodies")`.

`Body` and `Velocity` are not reflected yet. They are saved through mirror types in design step 13 (section 8 of the design), so this step leaves them unmarked rather than opaque.

Mine, not asked:
- `Moved` is optional: a body without one still moves. A body without a `Velocity` doesn't move.
- A body without a `Key` moves but isn't in the crowd.
- `Moved::default()` (start at the origin, no hits) is what a game spawns with.

**When the crowd is built** (Decided Nov 13: `DECISIONS.md`, 2026-11-13, "Track G, ECS glue step 2: when the crowd grid is built"). `crowd` stays at the start of `PrePhysics`, holding positions at the step's start. A game that needs neighbours after the moves runs `crowd` again in `PostPhysics`, before its own query. Not chosen: moving `crowd` after the moves; a glue-only golden for the kitchen.

Why it came up: with only the step-start grid, the kitchen's count of who the chef meets lags one step, and 9 of its 11 checkpoints matched the plain golden (steps 180 and 600, where the chef overlaps someone, did not).

**The kitchen parity replay** (`tests/kitchen_replay.rs`): the M8 kitchen of `engine/physics/tests/replay.rs` through the glue. `crowd` runs at the start of `PrePhysics` and again in `PostPhysics` for the count. The test's own systems are the walk and dice, the bounces and the count. It hashes the plain replay's fields by key, and matches the plain golden at all 11 checkpoints.

## M13 part 1: wind, buffers, calls and awareness (step 3, `src/awareness.rs`)

- **`WindPlace { settings, seed }`:** a resource, the game's. `now(step)` gives that step's `WindNow`.
- **`WindNow(Wind)`:** this step's wind. **`wind`** (`Phase::Input`, after `step_now`) sets it from `WindSettings::at(step, seed)`. Not saved: it's worked out again from the step. A game inserts `place.now(0)` before building.
- **`Shown { boid, alarmed }`:** what an animal shows the others. Its hash is the boid's place, velocity and heading, then the flag, as the hunt replay's own `Shown` is.
- **`Heard(NoiseQueue<Key>)`**, **`Showing(Snapshot<Key, Shown>)`** and **`Calls(GroupCalls<u16, Key>)`:** resources, each hashing as the module type does. Not saved.
- **`flip`** (`Phase::PostPhysics`, last): flips `Heard` and `Showing`.
- **`Aware(Awareness<Key>)`:** a component, marked opaque (Q4: private fields, not saved). Its hash is the meter's, so it equals an `Awareness<u32>` keyed by the same numbers.
- **`settle`** (`Phase::PrePhysics`, after the senses): `Awareness::settle`, then the kind's `AlarmSettings::call` from the alert at the step's start to the alert now, from the body's middle, offered to `Calls` for the animal's group.
- **`send_calls`** (`Phase::PrePhysics`, after `settle`): `GroupCalls::take(step)` into `Heard`, heard on the next step.
- **`SenseKinds(Vec<SenseKind>)`:** the per-kind table (Q5). A row has sight, rays, scent, hearing, awareness, alarm, flock, leader, wander, eye height and stature, as the design lists, plus `avoid_seconds`. `get(kind)` panics, naming the kind, past the table's end.
- **`Staggers { look, sniff }`:** how often sight and scent are checked.

Mine, not asked:
- **`AlertBefore(Alert)`:** a component, marked opaque. A call is given only when the alert goes from not alarmed at the step's start to alarmed after the settle, and the senses come between, so the start's alert has to be kept. `sense` (step 4) notes it and `settle` reads it. Without it, an animal whose level a hit filled between steps would call when the hunt replay's doesn't (`tests/awareness.rs`, `an_alarm_already_showing_at_the_steps_start_gives_no_call`).
- **`Body::middle()`** (`src/bodies.rs`): `pos + remainder + size / 2`. It is where an animal's senses are and where others sense it (the hunt replay's `place`).
- **`avoid_seconds`** in the table: the hunt replay passes a constant 1 to `avoid_collisions`. Settings are passed in, so it is a setting.
- **The group a call is offered for is the animal's `Kind`.** The hunt has one flock per kind. The design names `GroupCalls<u16, Key>` but not where the group comes from; this is listed as a question in the step 4 report.
- `WindPlace::now`, and the panic on a kind past the table.

## Not built yet

- Design steps 4 to 15 (`docs/design/g-ecs-glue.md`, section 11).

## Tests

- `tests/keys.rs` (step 1): a key hashes as its `u32` and a kind as its `u16`; both spawn and read back; keys are handed out in order and filed; a despawned key is unfiled and never handed out again; removing or replacing refiles; explicit keys are filed and skipped by the counter after they go; an explicit key may be given again once free; a held key is refused and a missing `Keys` is refused (both native only, since a panic aborts on WebAssembly); after a save and load, `rebuild_keys` files every key again and the counter carries on.
- `tests/clock.rs` (step 1): `step_now` gives systems the step being run, and inserts `StepNow` when it's missing.
- `tests/bodies.rs` (step 2): `Body` and `Velocity` hash as `Actor` and `Vec2`; the wrappers spawn and read back; `move_bodies` equals `move_x` then `move_y` on 20 seeded rooms of 30 bodies for 10 steps, with `Moved` right; a body without `Moved` moves and one without `Velocity` stays; `crowd` answers every query as a grid built by hand from the step-start positions, leaving out an unkeyed body; a move reaches the crowd on the next step; a game system orders after `move_bodies` by name.
- `tests/kitchen_replay.rs` (step 2): the kitchen through the glue matches the plain replay's golden (copied from `engine/physics/tests/replay.rs`), and is the same every run.
- `tests/awareness.rs` (step 3): `wind` equals `WindSettings::at` for 1,000 steps; `Shown` hashes as the hunt replay's; `Aware`, `Heard`, `Showing` and `Calls` hash as the module types keyed by `u32`; `Aware` spawns and reads back; `settle` and `send_calls` equal the module calls the hunt makes, on 40 animals of three kinds (one silent) with random stimuli for 600 steps; a call is heard on the next step only; an alert already showing at the step's start gives no call; `flip` hands over both buffers; a kind picks its row, and one past the table is refused (native only).

Run 2026-11-13 after step 1: natively 12 passed; on WebAssembly in Node 10 passed (the two refusals are native only). After step 2: `tests/bodies.rs` natively 7 passed, on WebAssembly 7 passed; `tests/kitchen_replay.rs` natively 2 passed, on WebAssembly 2 passed. After step 3: `tests/awareness.rs` natively 10 passed, on WebAssembly 9 passed (the refusal is native only); every earlier file still passes on both.
