# Glue (`engine/glue`, crate `engine-glue`)

Track G's module types as ECS components, resources and systems. Design and questions: `docs/design/g-ecs-glue.md` (Q1 to Q9).

## As built: every choice of the builder's own, in one place

Steps 1 to 14 of the design are built. Each choice below was the builder's ("Mine, not asked"). The owner confirmed the 30 of them as a group (`DECISIONS.md`, 2026-11-13, "Track G, the ECS glue crate as built"). They are listed again, with their reasons, in each step's section further down. The choices added afterwards, for obstacles (section "Obstacles") and the path parts (section "M12 paths"), are not among the 30 and are not yet confirmed.

**Design gaps filled** (where the design left something out that the code needed):
1. **`ScaledDt` and `advance_clock`** (step 10). The design had players advance by "the `ScaledClock` if present, else `FixedDt`". A plain system can't ask whether a resource exists, and the clock gives a step's length only from `advance`. So the step's scaled seconds are a resource: `advance_clock` fills it from the clock, or a game without hit-stops sets it to its fixed step.
2. **`AlertBefore`** (step 3): the alert at the step's start, noted by `sense` and read by `settle`. Without it, an animal alarmed by a hit between steps would call when the hunt replay's doesn't.
3. **`Hurtbox::half_depth`** (step 5): the card's thickness, which `HurtCard::facing` needs.
4. **`CardForward`** (step 5): the way cards face. `viewer_forward` (step 8) sets it from the viewer; a game whose cards face elsewhere sets it itself.
5. **`CardGrid`** (step 5): the grid of card footprints, made by the game with its bounds and cell.
6. **`ShotLimits { linger_steps, max_flight }` and `Shot::stopped_for`** (step 5): the design's "stopped longer than a setting, or flown longer than one".
7. **`AimSettings::cover_mask`** (step 9): the layers that hide a target from the eye.
8. **`AimHeight`** (step 9): the height `aim_from_bodies` puts a mark's point at.
9. **`avoid_seconds`** in the kind table (step 3): the hunt replay passed a constant 1.
10. **`DiceSeed`** (step 4): the seed `dice` rolls with. `dice` came in step 4 rather than step 6, since wander needs it.
11. **`Body::middle()`** (step 3): `pos + remainder + size / 2`, where an animal senses from and is sensed at.

**What is saved** (step 13):

12. **More wrappers are saved than the design listed.** The design listed `Body`, `Velocity`, `Shot`, `Hurtbox`, `Assist`, `Eye`, `Steering`, `Wandering`, `Key`, `Kind` and `Lifetime`. Also saved: `Group`, `EyeHeight`, `Facing`, `Viewer`, `AimMark`, `AimHeight` and `Sensed`, the other plain ones.
13. **`Drive` is opaque, not saved:** it is plain, but `think` rewrites it every step. So are `Moved`, `AlertBefore` and `ShownView`.
14. **Mirror types:** the plain wrappers are saved through glue-local mirror types with fixed stable ids (`engine_glue::<Name>`). A `Key` inside a value is saved as its number.
15. **After a load,** a game re-adds the per-step components and rebuilds `Showing` from the saved bodies and vehicles. `world_from_slot` inserts `Keys` if the save had none.

**How things behave:**

16. **`Group` and `Kind` share one number space** (after step 4): an animal without a `Group` calls in its `Kind`'s group, so `Group(0)` and an ungrouped kind-0 animal share a call gap.
17. **`Depth` holds an `Option`** (step 12), so a game can clear a node's Z. Removing the component leaves the last Z, since extraction doesn't track removals. Runs count depth changes in `Extracted::depths`.
18. **Optional components:**
    - a body without `Moved` still moves, and one without `Velocity` doesn't (step 2);
    - a body without a `Key` isn't in the crowd (step 2);
    - `Wandering` is optional, and `wander` and `hold_still` both set add both, wander first (step 4).
19. **Alarm by sight** reads a neighbour's own width and its kind's stature, through `Keys`. The hunt passed the watcher's own, which is the same there. Neighbours are found on the animal's own layers (step 4).
20. **The aiming eye** is the `Viewer` with an `Assist`; a viewer without one looks by the sources' summed input (step 9). One `Viewer` at a time: two panic (step 8).
21. **Cards and frames:**
    - a card's middle leaves out the body's remainder, as both plain replays do (step 5);
    - `show_frames` keeps the sprite's tint (white if it isn't a sprite yet) and replaces `Drawn` by a command, only when the sprite changed (step 10).
22. **Lifetimes:** `Lifetime(n)` lives through `n` steps, one at least, so `Lifetime(0)` goes on the first step (step 11).
23. **Refusals panic, naming what was wrong** (steps 1, 3, 5, 6, 8, 12):
    - a key another entity holds;
    - a `Key` without `Keys`;
    - a kind, shape or projectile kind past its table;
    - two viewers;
    - a `Depth` that isn't finite.

    `step_now` panics past `u32::MAX` steps.
24. **Keys** (step 1): an explicit key may be given again once its holder is gone; only the counter never reuses a key.

**Names and shapes:**

25. `Keys::next_key`, `entity`, `len` and `is_empty`; the `STEP_NOW` constant; `WindPlace::now`; `viewer_forward`; `aim_from_bodies`; `bend_at_fire`'s arguments; `SlotError`; and the mirror types' field names.
26. `view` takes `&mut World`, where the design wrote `&World`, since a query needs it.
27. `Intent`'s hash is a flag, then the action, since `Option` has no `StateHash`. `Intent<A>`'s `Component` is written by hand, so the derive doesn't reflect the game's type.
28. **Generic systems:** a generic system such as `animate::<F, E>` is named with its type parameters, so a game names it with `.named("animate")` to order against it (step 10).
29. **A schedule checks its resources when it is built,** so a game inserts `StepNow::default()`, `WindNow` and `ScaledDt` before building (steps 1, 3, 10).
30. **engine-extract's tests also run on WebAssembly** now, with the workspace's existing `wasm-bindgen-test` (step 12).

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
- **`Group(u16)`:** a component, the call group a game sets (a flock id). Decided Nov 13 (`DECISIONS.md`, 2026-11-13, "Track G, ECS glue steps 3 and 4: call groups and movement", item 1). An animal without one calls in its `Kind`'s group, so groups and kinds share one number space. Reflected, with the stable id `engine_glue::Group`; its hash writes the bytes of a `u16`. (Added after step 4.)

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

`Body` and `Velocity` are saved through mirror types (step 13, below).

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
- **`settle`** (`Phase::PrePhysics`, after the senses): `Awareness::settle`, then the kind's `AlarmSettings::call` from the alert at the step's start to the alert now, from the body's middle, offered to `Calls` for the animal's group: its `Group`, or its `Kind` without one.
- **`send_calls`** (`Phase::PrePhysics`, after `settle`): `GroupCalls::take(step)` into `Heard`, heard on the next step.
- **`SenseKinds(Vec<SenseKind>)`:** the per-kind table (Q5). A row has sight, rays, scent, hearing, awareness, alarm, flock, leader, wander, eye height and stature, as the design lists, plus `avoid_seconds`. `get(kind)` panics, naming the kind, past the table's end.
- **`Staggers { look, sniff }`:** how often sight and scent are checked.

Mine, not asked:
- **`AlertBefore(Alert)`:** a component, marked opaque. A call is given only when the alert goes from not alarmed at the step's start to alarmed after the settle, and the senses come between, so the start's alert has to be kept. `sense` (step 4) notes it and `settle` reads it. Without it, an animal whose level a hit filled between steps would call when the hunt replay's doesn't (`tests/awareness.rs`, `an_alarm_already_showing_at_the_steps_start_gives_no_call`).
- **`Body::middle()`** (`src/bodies.rs`): `pos + remainder + size / 2`. It is where an animal's senses are and where others sense it (the hunt replay's `place`).
- **`avoid_seconds`** in the table: the hunt replay passes a constant 1 to `avoid_collisions`. Settings are passed in, so it is a setting.
- `WindPlace::now`, and the panic on a kind past the table.

## M13 part 2: senses, steering and what is shown (step 4, `src/steering.rs`)

- **`Sensed { stature, scent, movement, posture, visible }`:** a component on whatever can be sensed (the hunter; a metroidvania's player), written by the game. Saved through a mirror type (step 13). Where it is comes from its `Body`'s middle, and who it is from its `Key`. The `movement` field was decided Nov 13 (same row, item 2): the game writes it each step, like posture (not chosen: working it out from velocity).
- **`sense`** (`Phase::PrePhysics`, after `crowd`): each animal first notes its alert as the step begins in `AlertBefore`. Then it senses from its body's middle, facing its vehicle's heading:
    - every `Sensed` thing but itself, in key order: by sight past the scenery (`see_among`) on its `Staggers::look` steps, then by scent on `WindNow`'s velocity on its `Staggers::sniff` steps;
    - the noises in `Heard`, its own left out;
    - alarm caught by sight (`visible_fraction`, `AlarmSettings::catch`) from neighbours that showed themselves alarmed. Neighbours are found in `Crowd` on its own layers, at their shown places.
- **`Steering(Vehicle)`** and **`Wandering(Wander)`:** components whose hashes are the module types'. Saved through mirror types (step 13).
- **`Drive { top_speed, flee_from, follow, wander, hold_still }`:** what the game's `think` asks of the steering. Marked opaque.
- **`steer`** (`Phase::PrePhysics`, after the game's `think`): the decided budget order (M13-Q7 C), which is:
    1. avoid neighbours (`avoid_collisions` with the body's width and the kind's `avoid_seconds`);
    2. separation;
    3. flee from `flee_from`;
    4. follow the `follow` animal as it was shown, or flock if it wasn't;
    5. wander (with a `Wandering`), then hold still.

  It writes the vehicle's new velocity into `Velocity`, for `move_bodies`.
- **`show`** (`Phase::PostPhysics`, before `flip`): records each animal's `Shown`: its boid at its body's middle, and `AlarmSettings::spreads`.
- **`dice(key, step, seed)`:** M11's `Dice` with the key in the slot index's place. **`DiceSeed(u64)`** is the seed resource it is rolled with.

Mine, not asked:
- **A neighbour's width and stature for alarm by sight are its own:** its `Body` width and its kind's stature, found through `Keys`. The hunt replay passes the watcher's own, which is the same there, since neighbours are always of its kind. A neighbour that is gone is skipped.
- **Neighbours are those on the animal's own layers** (the hunt's `kind.layer`).
- `DiceSeed` and its name; `Wandering` is optional (`wander` without one adds nothing); `wander` and `hold_still` both set add both, wander first.
- `dice` comes in this step, not step 6, since wander needs it.

## M9 projectiles (step 5, `src/shots.rs`)

- **`Shot { kind, flight: Projectile<Key>, stopped_for }`:** a component; `kind` is a row of `ProjectileKinds`. Its hash is the kind, the flight and `stopped_for`. Saved through mirror types (step 13). The projectile is a sphere (`DECISIONS.md`, 2026-11-12, "Track G, choices revisited in the M9, M3 and M13 demos", M9 item 6); the glue only calls `Projectile::step`.
- **`Hurtbox { card, shape, layer, pose, half_depth }`:** a component, saved through a mirror type (step 13). `shape` is a row of `HurtShapes`; `pose` is the clip frame the game sets.
- **`ProjectileKinds(Vec<ProjectileKind>)`** and **`HurtShapes(Vec<HurtShape>)`:** the game's settings tables. Not saved.
- **`cards`** (`Phase::Physics`, after `move_bodies`): each `Hurtbox` with a `Body` gets `HurtCard::facing` the `CardForward`. The card runs from the middle of its box's whole units at the step's start (`Moved::before`) to the middle now, on the ground, as both plain replays place cards.
- **`fly_shots`** (`Phase::Physics`, after `cards`):
    - It rebuilds the `CardGrid` from every hurtbox's footprint.
    - Every shot that hasn't stopped flies a step in `WindNow` past the scenery, against the hurtboxes the grid finds near its chord.
    - The hits are sent as `ProjectileHit<Key>` messages, sorted by shot key, and then in the order each shot met them (a stable sort).
- **`spent_shots`** (`Phase::Physics`, after the game's hit reactions): counts a stopped shot's steps. It despawns a shot once it has been stopped for more than `ShotLimits::linger_steps`, or has flown more than `ShotLimits::max_flight` seconds.
- **`launch(commands, keys, kinds, kind, origin, velocity, wind) -> Key`:** spawns a `Shot` with a new key. When to fire is the game's.

Mine, not asked:
- **`Hurtbox::half_depth`:** the design's `Hurtbox` has no card thickness, which `HurtCard::facing` needs.
- **`CardForward(Vec2)`:** the design says cards face the viewer (M5), which isn't built yet (step 8), so the game sets the forward. Named apart from M5's `Facing`.
- **`CardGrid(ActorGrid<Key>)`:** the design's "ActorGrid of card footprints". The game makes it with its bounds and cell.
- **`ShotLimits { linger_steps, max_flight }`** and **`Shot::stopped_for`:** the design's "stopped for longer than a setting, or flown longer than one". With `linger_steps` 0 a shot goes on the step it stops, as both plain replays do.
- A card's middle leaves out the body's remainder, as both plain replays' cards do.
- Shapes and kinds past their tables panic, naming them.

**The projectile parity replay** (`tests/projectile_replay.rs`): the M9 hunt of `engine/physics/tests/projectile_replay.rs` through the glue.
- Animals carry `Key`, `Body`, `Velocity`, `Moved` and `Hurtbox`. Their wandering, bounces, fright and poses are the test's own systems, as are the hits' effects and the firing.
- Shots share the key space, so the test keeps a key-to-launch-number map for its log and hash, as the design said. Keys are handed out in launch order, so hits sorted by key come in launch order.
- It matches the plain golden at all 11 checkpoints.

## M11 behavior (step 6, `src/brains.rs`)

- **`Brain(BrainState)`:** a component, marked opaque (Q4: private fields, not saved). Its hash is the brain's.
- **`Intent<A>(Option<A>)`:** a component, generic over the game's action type, marked opaque on purpose. Its hash is whether there is one, then the action's hash.
- **`Trees<A, C, K>(Vec<Tree<A, C, K>>)`:** a resource, a tree per `Kind`. `get(kind)` panics, naming it, past the end. Not saved.
- **No tick system** (the design's recommendation under Q2): a tree's `Context` is built from the game's own data, so the game writes its own `think`, with `Trees` and `dice` (step 4). The test shows one.

Mine, not asked:
- `Intent`'s hash. `Option` has no `StateHash` in engine-core, so it is a flag, then the action.
- `Intent<A>`'s `Component` is implemented by hand, since `A` is the game's type and the derive would reflect it.

## The M13 hunt through the glue (step 7, `tests/hunt_replay.rs`)

No new crate code. The M13 hunt of `engine/behavior/tests/hunt_replay.rs` runs through the glue's systems in `Phases`, in this order:
- **Input:** `step_now`, `wind` and the game's hunter.
- **PrePhysics:** `crowd`, `sense`, `settle`, `send_calls`, the game's `think` (`Trees`, `dice`, `Drive`), then `steer`.
- **Physics:** `move_bodies`, `cards`, `fly_shots`, the game's hit reactions, `spent_shots`, then the game's footsteps and firing.
- **PostPhysics:** `show`, then `flip`.

How the test matches the plain replay:
- **Keys:** animals keep keys 0 to 47, given explicitly, and the hunter `u32::MAX`. The hunter is a `Sensed` entity with a zero-size `Body` whose middle is exactly his place.
- **Call groups:** no animal has a `Group`, so each calls in its `Kind`'s group, as the plain replay's flocks do.
- **The hash** reads the plain replay's fields in its order, by key.
    - Shots are written by their launch numbers.
    - The plain replay keys call groups by a `u8` and the glue by a `u16`, so the test writes each group's last call (`GroupCalls::last_call`) in the plain replay's bytes. A step's offers are always taken by the checkpoint.

**It matches the plain golden** (re-recorded 2026-11-13 for group calls) at all 21 checkpoints, natively and on WebAssembly. It matches again on 1, 2, 4 and 8 threads, with the deterministic flag off and on (design test 6). On WebAssembly's stable build a world runs on one thread (`docs/spec/ecs.md`, "The web"), so there the thread counts check only that the setting changes nothing.

Not carried over: the plain replay's own counts of smells, hidden sightings and calls, and its tests of them. They are not glue state, and the plain replay still checks them. Design test 5 (rows reordered by despawns) is in `tests/steering.rs` (step 4), not in this replay.

## M5 first person (step 8, `src/eye.rs`)

- **`Eye(EyePose)`:** a component, whose hash is the pose's. **`EyeHeight(f64)`** is how high it stands over its body. Both are saved through mirror types (step 13).
- **`Viewer`:** a tag on the eye that draws and listens; saved (step 13). Only one entity may have it.
- **`eye_follows_body`** (`Phase::Physics`, after `move_bodies`): an eye with a `Body` and an `EyeHeight` stands over the body's middle at that height. Its turn, look and field of view are left alone.
- **`Facing { heading, views, mirror }`:** a billboard's heading and painted views, set by the game.
- **`ShownView(DirectionView)`:** what a billboard shows, marked opaque.
- **`direction_views`** (`Phase::PostPhysics`): `ShownView` from `direction_view(heading, viewer's yaw, views, mirror)`. With no viewer nothing changes.
- **`view(&mut World, logical_height) -> Option<View>`:** the viewer's eye through `view_from_pose`, for the game's render sync. It is `None` with no viewer.
- **`viewer_forward`** (`Phase::Physics`, before `cards`): sets `CardForward` to the viewer's forward, so cards face the viewer, as the design says. A game whose cards face another way (the hunt replay's face the field's middle) leaves it out and sets `CardForward` itself.

`engine-glue` now also depends on `engine-render`, without its default features as engine-extract has it (Q1).

Mine, not asked:
- `view` takes `&mut World`, since a query state needs one. The design wrote `&World`.
- Two viewers panic, naming the count.
- `viewer_forward` and its name, and leaving `CardForward` alone with no viewer.
- `Facing::heading` is the game's to set, for example from a vehicle's heading.

## M10 aim assist (step 9, `src/aim.rs`)

- **`Assist(AssistState<Key>)`:** a component on the aiming eye, whose hash is the state's. Saved through a mirror type (step 13).
- **`AimMark { radius, priority, point, velocity }`:** a component on what may be aimed at. The game writes the aim point and velocity each step. Decided Nov 13: `DECISIONS.md`, 2026-11-13, "Track G, ECS glue step 9: where aim candidates come from" (not chosen: worked out from the body at the step's start; from the hurt card). Both are saved (step 13).
- **`aim_from_bodies`** (optional, `Phase::PostPhysics` after the moves): an `AimMark` with a `Body` and an `AimHeight` gets its point over the body's middle at that height, and its velocity from the body's `Velocity`. This is the decided helper for ground animals.
- **`AimSettings { window, tuning, look, cover_mask }`**, **`LookInput(Vec<LookSource>)`** (written by the game) and **`AimNow(Option<AimTarget<Key>>)`:** resources.
- **`aim`** (`Phase::PrePhysics`): for the `Viewer` with an `Assist`, every `AimMark` becomes a candidate, in key order. `mark_hidden` from the eye on `cover_mask`, then `choose_target`, into `AimNow`. With no aiming eye there is no target.
- **`look`** (`Phase::PrePhysics`, after `aim`): `assist_look` on the viewer's eye from `LookInput`. A viewer without an `Assist` gets `Look::apply` on the sources' summed deltas and sticks.
- **`bend_at_fire(settings, state, target, kind, origin, velocity, wind, weapon_cone) -> Vec3`:** `AssistSettings::bend_cone`, then `bend_shot`. Without a target the velocity is unchanged.

Mine, not asked:
- `AimSettings::cover_mask`: the layers `mark_hidden` casts on, the shots' mask in both existing users.
- `AimHeight` and the helper's name and phase.
- The aiming eye is the `Viewer` with an `Assist`. The no-assist look sums the sources' input.
- `bend_at_fire`'s shape.

**The aim-assist parity replay** (`tests/aim_assist_replay.rs`): the pad hunt of `engine/physics/tests/aim_assist_replay.rs` through the glue's `aim`, `look`, `launch`, `fly_shots` and `bend_at_fire`.
- The game writes the deer's marks and cards from their scripted path at the step's end.
- It sets `CardForward` in Input, since the replay's cards face the eye's forward before the look turns it.
- It matches the plain golden `HUNT_GOLDEN`.

## M6 flipbooks (step 10, `src/flipbooks.rs`)

- **`Animated(Player)`:** a component, marked opaque (Q4: private fields, not saved). Its hash is the player's.
- **`Clips<F, E>(Vec<Clip<F, E>>)`:** the game's clips, not saved.
- **`ScaledDt(f64)`:** the step's length in scaled seconds.
- **`advance_clock`** (optional, the start of `Phase::Input`): advances the game's `ScaledClock` by `FixedDt` and sets `ScaledDt`.
- **`animate::<F, E>`** (`Phase::Physics`): `Player::advance` by `ScaledDt`. What fires is sent as `(Key, Fired<E>)` messages, sorted by key and then in the order each player fired them.
- **`show_frames::<E>`** (`Phase::PostPhysics`, before the render sync): an `Animated` with a `Drawn` shows its frame's `FrameImage::sprite`, keeping its sprite's tint. `Drawn` is replaced (by a command) only when the sprite changed, so a still sprite costs extraction nothing.

`engine-glue` now also depends on `engine-extract` (Q1).

**Generic systems:** `Phases::add` takes `animate::<FrameImage, Ev>`. This settles the design's "Not confirmed" item. Such a system is named with its type parameters (`animate<FrameImage, Ev>`), so a game orders against it after giving it a short name with `.named("animate")`.

Mine, not asked:
- **`ScaledDt` and `advance_clock`:** the design said players advance by "the `ScaledClock` resource if present, else `FixedDt`". A plain system can't ask whether a resource is present, and `ScaledClock` gives no step length except from `advance`. So the step's scaled length is a resource: `advance_clock` fills it from the clock, or a game without hit-stops sets it to its fixed step.
- `show_frames` keeps the tint (white for a visual that isn't a sprite yet) and changes `Drawn` by a command, so an unchanged `Drawn` isn't marked changed.

## M7 one-shot effects (step 11, `src/lifetimes.rs`)

- **No wrapper for emitters:** a continuous emitter is `Drawn { visual: Visual::Particles(..) }` as it is.
- **`Lifetime(u32)`:** steps left. Reflected (saved), with the fixed id `engine_glue::Lifetime`; its hash writes the bytes of a `u32`. The design names it as the builder's own.
- **`lifetimes`** (`Phase::PostPhysics`): each `Lifetime` loses a step, and an entity whose lifetime is then 0 is despawned by a command. So `Lifetime(n)` lives through `n` steps, one at least.

Mine, not asked: `Lifetime(0)` goes on the first step, as `Lifetime(1)` does.

## Extraction's per-node depth (step 12, in `engine/extract/src/lib.rs`)

Decided Nov 13 (`DECISIONS.md`, 2026-11-13, "Track G, the ECS glue crate", Q6): per-node settings that extraction didn't copy are added to engine-extract, depth first. Q7 builds only depth before the game's step 1, for the kitchen's painter's sort and billboards at depth. Draw order, sort root, the opaque mark, flash and rig nodes are not built.

- **`Depth(Option<f64>)`:** a component beside `Drawn` and `Placed`, the node's Z (`Scene::set_z`), blended from the step before as a transform is. `None` clears it.
- **`Extraction::run`** sets a new node's Z when it makes the node, and a node's Z whenever its `Depth` changes, counting the latter in **`Extracted::depths`**. A still `Depth` costs one change-tick test. Entities without a `Depth` are drawn as before: the sample game has none, and its drawing tests (`examples/sample-game/tests/drawn.rs`) still pass natively and on WebAssembly.
- A Z that isn't finite panics, naming the entity.

Mine, not asked:
- `Depth` holds an `Option`, so a game can clear a node's Z. Removing the component leaves the node's last Z, since extraction doesn't track removals.
- The `Extracted::depths` count.
- engine-extract's tests now also run on WebAssembly: its `wasm-bindgen-test` dev-dependency is the workspace's existing `=0.3.80`, and `tests/extract.rs` gained the usual attribute line.

## Saves (step 13, `src/saves.rs`)

Decided Nov 13 (`DECISIONS.md`, 2026-11-13, "Track G, the ECS glue crate", Q4): wrappers of plain types are saveable now. Those over private-field state are marked not saved, and a game saves between rounds.

- **Saved**, each with a fixed stable id `engine_glue::<Name>`:
    - `Key`, `Kind`, `Group`, `Lifetime`, `Viewer` and `AimHeight` derive `Reflect` themselves.
    - `Body`, `Velocity`, `Steering`, `Wandering`, `Eye`, `EyeHeight`, `Facing`, `AimMark`, `Assist`, `Shot`, `Hurtbox` and `Sensed` are saved through glue-local mirror types. A mirror has the same fields, derives `Reflect`, and converts both ways; the module crates stay free of the ECS. A `Key` inside a value (a shot's passed targets, the assist's target) is saved as its number.
    - The `Keys` resource: its counter and skip list.
- **Opaque on purpose**, so the reflection lint lists them apart:
    - over M13, M11 and M6 private state: `Aware`, `Brain`, `Intent<A>`, `Animated`;
    - rewritten every step: `Moved`, `AlertBefore`, `Drive`, `ShownView`.
- **Not saved:** the settings tables, clips and trees; the scenery and both grids; the wind (worked out again from the saved step); the noise, shown and call buffers (private fields); drawing.
- **`register_saved(&mut World)`:** declares every saved glue component and `Keys`, on the world that saves and on the fresh world a save loads into.
- **`world_to_slot(&World)`** gives the world's save bytes under **`WORLD_KEY`** (`"world"`), for M14's `Slots::save`; the game adds its own keys beside it.
- **`world_from_slot(values, fresh world)`** loads them, then `rebuild_keys`. It fails with `SlotError::NoWorld` or `SlotError::Load`.
- **What a game does after a load:** it inserts its settings, grids and buffers again, and adds the per-step components again: `Moved`, `Drive`, `AlertBefore`, and `Aware` where it saves between rounds. It rebuilds `Showing` from each animal's saved body and vehicle, as `show` would record them. `tests/saves.rs` does this.

**Measured** (M14's owed test): a hunt-sized world in one slot, natively. The world is 48 animals with every component the hunt gives them, a viewer and 14 shots in flight. It is 16,208 bytes of world and 21,838 bytes of save text with its metadata. Six slots with a last-good copy each are 12 copies, about 262 KB, against the web's 1 MiB for every slot together (`WEB_BUDGET`). The design's estimate was about 65 KB of world bytes a slot.

Mine, not asked:
- **Which wrappers are saved:** the design listed `Body`, `Velocity`, `Shot`, `Hurtbox`, `Assist`, `Eye`, `Steering`, `Wandering`, `Key`, `Kind` and `Lifetime`. I also save the other plain ones: `Group`, `EyeHeight`, `Facing`, `Viewer`, `AimMark`, `AimHeight` and `Sensed`.
- **`Drive` is opaque:** it is plain, but it is rewritten every step by the game's `think`.
- The mirror types' field names, and the `SlotError` names.
- `world_from_slot` inserts `Keys` if the save had none.

## The boundary test (step 14, `tests/boundary.rs`)

The design's boundary test: "a second game of another genre … could use the module unchanged, with only its settings passed in" (`docs/design/game-modules-plan.md`, "The boundary"; the glue design, section 4). No crate code changed for it.

- **The scene:** a side-view castle corridor whose y points down. A floor of tiles, and a curtain that hides and stops nobody. Two guards stand on one watch (`Group(3)`); one faces the curtain and one faces away. A player walks toward them from behind the curtain and stops past it.
- **The glue parts it uses:**
    - `Key`, `Kind` and `Group`;
    - `crowd` and `move_bodies` on that plane;
    - `sense` (sight past the curtain, hearing), `settle`, `send_calls`, `Trees` and `dice`;
    - `steer` from `Drive` (following the player's shown place), then `show` and `flip`;
    - `animate` and `show_frames` through extraction;
    - a `Lifetime` on the "!" over a guard who gives chase.
- **The test's own parts:** gravity, the script, and what alarm makes a guard do.
- **What it checks:**
    - The curtain hides the player until he passes it, though he is in range long before.
    - The guard facing the curtain is alarmed and calls. The one facing away learns of it only from the call, a step later, and is alarmed by it.
    - The watch gives one call in its gap.
    - Both guards chase toward the player and run (the run clip shows), standing on the floor all along. Each "!" goes after 30 steps.
    - The run is the same every time, and on 1 and 4 threads with the deterministic flag on.
    - Every figure is drawn from its body's bottom middle, where its sprite is anchored (added after the glue demo found the figures drawn from the top-left).

Nothing in the crate names hunts, animals, weapons or harvest. The test needed no glue change.

## Obstacles (after step 14, in `src/steering.rs`)

Decided Nov 13 (`DECISIONS.md`, 2026-11-13, "Track G, ECS glue: steering avoids obstacles"): the glue's steering takes obstacles, through engine-behavior's existing `avoid_obstacles`, so animals curve smoothly round them. Not chosen: keeping harvest-1621's walk-away with `Drive::flee_from`.

- **`Obstacle { radius }`:** a component. It makes a circle of that radius at the entity's `Body` middle, as M13's obstacles are circles the game passes in (`docs/spec/behavior.md`, steering). The game puts it on what animals should go round, such as the hunter. Reflected (saved), with the fixed id `engine_glue::Obstacle`, and `register_saved` declares it.
- **In `steer`:** every steered animal gets `avoid_obstacles` first in its budget, ahead of `avoid_collisions`, separation and flee.
    - It avoids every obstacle except its own.
    - Its corridor is half its body's width to each side, and its kind's `avoid_seconds` long.
    - The obstacles are taken in key order.
    - With no obstacles present the term is zero, which the budget ignores, so every existing replay keeps its golden.

Mine, not asked:
- **The shape: a component, not a resource list.** The obstacle follows its body, as `Sensed` does.
- **No filter:** there is no layer or kind filter, so every steered animal avoids every `Obstacle`. A game that wants some animals not to avoid something leaves the component off.
- **First in the budget:** M13-Q7 C names "avoid" first and doesn't separate obstacles from neighbours. Obstacles go ahead of neighbours, as [P2] ranks obstacle avoidance highest. My judgment; not from a source I opened for this.
- **The corridor's half width is half the body's width.** `avoid_collisions` takes the full width as its clearance, as before.
- **The lookahead reuses `avoid_seconds`.** It is the kind's setting for `avoid_collisions` too; there is no separate setting.
- **An obstacle with no `Body` is left out.**

## M12 paths (after step 14, `src/paths.rs`)

Decided Nov 15 (`DECISIONS.md`, 2026-11-15, "Track G, ECS glue: path parts for diners"): the design's path parts are built now, as an engine step, so a game's NPCs (harvest-1621's diners first) walk real paths over M12's grid pathfinding. Not chosen: fixed lanes in game data; diners appearing seated.

- **`PathRequest { goal, class }`:** a component, the game's ask to plan a path to `goal` (world units, on M8's plane) on size class `class`'s grid. `plan_paths` uses it up. It is saved, through a mirror type.
- **`Path`:** a component holding M12's `Follower` over the planned waypoints, with the goal and class, the grid nodes the plan crosses, and the grid's revision when it was planned. Read through `follower()`, `goal()`, `class()`, `nodes()` and `waiting()`. Opaque on purpose (Q4: the follower's fields are private); a game asks again after a load.
- **`PathSteer(Steer)`:** a component, this step's M12 `Steer` (`Move(velocity)`, `Arrived` or `Repath`). Opaque, since it is rewritten every step.
- **`Nav { classes, origin, cell }`:** a resource holding M12's `SizeClasses`, and where the grid lies on M8's plane (cell (0, 0) at `origin`, `cell` units wide). The game's; not saved. Doors and dropped things are M12 stamps on `classes`.
- **`PathBudget { per_step, node_cap, retry_steps }`** and **`PathKinds(Vec<FollowSettings>)`** (a row per `Kind`, which panics naming a kind past the table): resources.
- **`plan_paths`** (`Phase::PrePhysics`, after the game's `think`) plans at most `per_step` paths a step, in key order, each A* capped at `node_cap` nodes, then smoothed, with waypoints at cell centres, from the middle of the entity's `Body`. A plan is due for:
    - each new `PathRequest`;
    - each repath the follower asked for;
    - each path a stamp has changed the grid under (`changed_since`);
    - each waiting path whose wait is over.

  Plans not made this step are made on a later one. A goal with no path (or off the grid) leaves the path waiting `retry_steps` before it is tried again.
- **`follow_paths`** (`Phase::PrePhysics`, after `plan_paths`): `Follower::update` from the body's middle with the kind's `PathKinds` row, into `PathSteer`. A repath is planned by `plan_paths` on a later step. The entity is asked to stand still (`Move(zero)`) while it has no path to follow, and while a new `PathRequest` waits, so an old path's arrival isn't reported for a new goal.
- **`steer`** follows a `PathSteer::Move` by `match_velocity`. This is the decided budget order's "follow the path", after flocking or following a leader and before wander and hold still. The game sets `Drive::top_speed` at least to the path's speed.

Mine, not asked:
- **`Path` is a struct, not the design's `Path(Follower)`.** Repaths after a stamp need the nodes and the planned revision (as M12's hall replay keeps them), and a repath needs the goal.
- **The wait for an unreachable goal,** and `PathBudget::retry_steps` (M12's hall replay waits 60 steps).
- **`PathKinds`** as the table for follow settings. M13's `SenseKinds` is left alone.
- **`Nav::origin` and `Nav::cell`;** a position is on the cell its floor falls in.
- **Standing still while waiting, and while a new request waits.**
- **Where the path goes in `steer`'s budget:** after flocking, before wander and hold still.
- **A request beats an existing path,** whose plan it replaces.

**The diner replay** (`tests/diner_replay.rs`) keeps its own golden, recorded natively on its first run (2026-11-15).
- **The scene:** twelve diners come in at a street door one by one. Each walks through the glue (`plan_paths`, `follow_paths`, `steer`, M8's `move_bodies` through the room's tiles as solids) to a seat beside a table, sits 240 steps and walks back out. A dropped sack blocks the aisle inside the door from step 500 to 900.
- **It checks:**
    - every diner sits and leaves, and no body is ever inside a wall;
    - some path crosses the sack's cells before it falls, and none does from 20 steps after it falls until it is picked up;
    - the same hashes every run.
- **Why M12's own path replay can't run through the glue to its golden:** its walkers move freely by `pos += velocity × dt`, not through M8 bodies. They also plan the moment they need to, where the glue plans on the next step within a budget.

## The animals' jitter fixes (2026-11-15)

Decided Nov 15 (`DECISIONS.md`, 2026-11-15, "Track G, the animals' jitter"): the engine-side causes harvest-1621's motion log found are fixed in the engine for every game, and the game drops its workarounds after. Each is a setting a game turns on; off (the value every existing caller passes), behaviour and goldens are as before. The module-side fixes are in `docs/spec/behavior.md` ("The animals' jitter fixes"), `docs/spec/physics.md` and `docs/spec/core.md`. Branch `track-g/jitter`.

- **`SenseKind::heading: HeadingSettings`:** `steer` steps each vehicle with `Vehicle::steer_with` and its kind's heading settings (a slowest speed the heading follows at, a most it turns in a second). `HeadingSettings::FREE` is the step from before.
- **`Drive::stand`:** an animal told to stand brakes with its whole budget and takes no other steering (no obstacle or collision avoidance, separation, flee, flock, leader, path or wander), so it stops dead in `speed / (max_force × dt)` steps and stays. It wins over every other `Drive` field. Before, `hold_still` was last in the budget, so separation and the flock kept a grazing animal shuffling; `hold_still` is unchanged.
- **`SenseKind::swerve: Swerve`:** how hard `steer`'s `avoid_obstacles` and `avoid_collisions` step aside (`Swerve::Full` at top speed, as before; `Swerve::Eased` just hard enough to clear in the time left). A herd member's step out of its leader's way is `LeaderSettings::swerve`, in the kind's `leader`.
- **`SenseKind::contain: Option<Containment>`:** the area the kind keeps inside, by engine-behavior's `contain`, first in `steer`'s budget, ahead of obstacles. `None` keeps nowhere, as before.
- **`move_bodies` counts touch:** M8's moves now take `Touch::Hits` by default (the owner's answer, 2026-11-15), so a body pressing into a solid it touches by part of a unit a step is stopped by it in its `Moved` on every side, every step (`docs/spec/physics.md`). The opt-in `move_bodies_touching` this branch first added is gone, being the same. The kitchen replay's copied golden moved with M8's and was re-recorded.
- **`ViewMargin(f64)` and `direction_views_with_margin`** (`Phase::PostPhysics`, in place of `direction_views`): the view a billboard shows is kept until its heading, against the viewer's yaw, is the margin past that view's edge, then changes to the one `direction_view` picks. It covers mirrored views (a mirrored view is the far side's, `count - index` round) and one mirrored view (two halves of a turn). A margin of 0 or below is `direction_views`. Before, a heading wavering on an edge flickered the card every step. harvest-1621's game uses 10 degrees (its `data/animals.toml`, `view_margin`).

Mine, not asked:
- **A `Drive` flag that skips the rest, not hold-still moved earlier** (the jitter brief left the choice to me). Moving hold-still ahead of the flock terms would stop a moving animal sooner but not keep it still: once it is at rest, braking asks for nothing and the budget goes to separation and the flock again, the shuffle the motion log found. Skipping them is what keeps it still. A flag keeps every existing caller's `hold_still` as it was.
- **Containment first in the budget,** ahead of obstacles: staying in the area outranks the rest, and since it asks for little until the predicted place is well out, it leaves the budget to the others near the edge. A fleeing animal that meets the edge keeps its run along it (the game's "a fleeing animal running along what it touches").
- **Per kind, not per animal:** a game with pens per group can give each group its own kind row. Not saved, as the rest of `SenseKinds`.
- **A resource and a second system, not a field on `Facing`:** `Facing` is saved and hashed, so a field there would move every hash and the save format; the ECS has no optional resource, so `direction_views` can't read one that may be missing. A game opts in by scheduling `direction_views_with_margin` and inserting `ViewMargin`.
- **After a load** the kept view starts from view 0 (`ShownView` isn't saved), and changes at once unless the heading is within the margin of view 0: a billboard loaded within the margin of view 0's edge can show view 0 until it turns away. A run never saved and one saved and loaded can show different views for a while; no hash covers `ShownView`.
- **Standing skips avoidance too.** A standing animal doesn't step aside for a neighbour or an obstacle; the walker steers round it (its own `avoid_collisions` and separation), as the test shows. Keeping avoidance would let a passer-by shove the stander again.
- **Where the new settings live:** per kind in `SenseKinds`, beside the flock, leader and wander settings, not in the saved and hashed `Steering`, so tuning reaches old saves and no hash moves.

Run 2026-11-15 at the owner's word, every glue test file, natively and on WebAssembly in Node, after the last fix: all passed (`jitter.rs` 16 on both, 15 after M8's touch default merged two of its tests into one; the refusals that are native only account for the usual differences in `awareness.rs`, `brains.rs`, `eye.rs` and `keys.rs`). No golden moved: the kitchen, projectile, hunt, aim-assist and diner replays, the boundary test and the steering parity match on both targets.

Tests (written before the code, except the swerve's, written with it): `tests/jitter.rs`: with free heading settings a fleeing animal turns round in a step; with a turn rate its heading never turns more than the rate a step and is round in the time the rate gives; below the kind's slowest speed the heading holds while it backs away. A neighbour walking past inside personal space shoves an animal holding still (the cause); one told to stand stays exactly where it is, with `hold_still` set or not; standing brakes by the whole budget a step to nothing, over a threat and a wander, its heading held. `steer` passes the kind's swerve to obstacle avoidance (one step equals the module call with it, and the eased step turns by less than the full). Without an area a fleeing animal runs off the field (the control); with the kind's area it never goes more than the budget times the look-ahead past the edge, never bounces back off it, and runs on along it. A body pressing into a wall at 0.3 a step, its remainder zeroed on each hit, is stopped by `move_bodies` 12 steps in 12 on either side (before M8's touch default, 3 in 12 on the right). With no margin a heading wavering a degree each side of an edge changes the view every step (the cause), for eight views and for one mirrored view; with 10 degrees it never does; past the margin the view changes, and is kept on the way back until the margin past the new view's edge; a margin of 0 shows what `direction_views` shows for 400 random headings and six view counts; with no viewer nothing changes.

## The debug overlay's physics shapes (track A step 2, `src/debug.rs`, feature `debug-view`)

Decided Nov 17 (`DECISIONS.md`, "Track A step 2"): `debug_shapes(solids, actors)` turns a game's `Solids` and its actors' boxes into `engine_render::debug::DebugShape`s for `Scene::set_debug`, in this order: solid boxes, the tile map's solid tiles row by row, its slope tiles' outlines (`TileMap::slope_outline`), each ground line's segments, then the actors. It takes plain `Aabb`s for actors, so a game without the ECS uses it too. Tests: `tests/debug_view.rs` (every kind in order; nothing for empty physics).

## Runtime solids and triggers (track B4c, `src/areas.rs`)

Decided Nov 17 (`DECISIONS.md`, "Track B4c, triggers in the overlay and the ECS glue"): the physics' runtime solids (B1a) and triggers (B4a, B4b) as components.

- **`SolidBody { aabb, layer, enabled }`:** a solid box an entity owns. **`sync_solids`** (for the start of `Phase::PrePhysics`) keeps the `Scenery`'s boxes as the `SolidBody` entities say, by entity order so slots come out the same each run: a box removed for each entity gone, added for each new one, moved or enabled and disabled as its component changed, and added again when its layers change (`Solids` has no layer setter). **`SolidLinks`** holds each entity's `SolidHandle`.
- **`TriggerArea { shape, mask }`:** a trigger an entity owns. **`TriggerSet`** holds the `Triggers` and, privately, each entity's handle and who each slot and actor key named at the last step. **`step_triggers`** (for `Phase::PostPhysics`, after the bodies moved) keeps the triggers as the areas say (removed, added, reshaped, and added again when the mask changes, which `Triggers` has no setter for), steps them with every entity that has a `Key` and a `Body` (the key as `u64`, its box and layers) and writes the step's events into **`TriggerEvents`**, cleared each step: `AreaEvent { area, actor, phase }`, naming entities. An exit names the area and actor as they were at the last step, so a despawned one is still named.
- **The overlay:** `trigger_shapes(&Triggers)` (feature `debug-view`, in `src/debug.rs`) gives each live, enabled trigger as its shape, of the `Trigger` kind (pale violet outlines, never filled).
- **The builder's own (not asked):** the links resources rather than handles stored on the entities; entity order for determinism; remove and add for a layer or mask change; the event's actor named from the last step's key map for exits; neither component saved yet (no save format was asked for).

Tests: `tests/areas.rs` (a solid body added, moved, disabled, enabled and removed with its entity; a layer change kept; the same spawns giving the same slots; an actor entering, staying and leaving an area, named; a despawned area and a despawned actor exiting named as they were; a shape and a mask change kept; events cleared each step) and `tests/debug_view.rs` (each live, enabled trigger drawn as its shape).

## Emissive props (track O step 4, `src/glow.rs`)

Decided Nov 18 (`DECISIONS.md`, "Track O step 4, emissive props" and "how the glue keeps an emissive prop in the scene"): glowing art plus its point light, as an ECS component.

- **`Glowing { pass, layer, art, light, light_at, glow, visible }`:** on an entity with extract's `Placed`. `Glowing::new(pass, layer, art, light)` is shown at glow 1 with the light at the art's origin; `.light_at(at)` puts it elsewhere on the art, in the art's units. Not saved, as drawing isn't.
- **`GlowSync`**, run by the game next to `Extraction::run` (`GlowSync::new(world)`, then `run(world, scene)` each step, returning `Glowed { made, moved, restyled, removed }`):
    - a new prop gets its art at its `Placed`, self-lit by its glow (`Scene::set_lit` 1 − glow, clamped 0 to 1: unlit at glow 1, lit like any sprite at glow 0), and its light as the art's child at `light_at` on the same layer; `GlowNode { art, light }` records them;
    - a changed `Placed` moves the art, and the light with it;
    - a changed `Glowing` draws both again: the art's lit amount (1 − glow, clamped 0 to 1) with its tint as painted, a sprite's tint scaled by the glow only above 1 (`DECISIONS.md`, 2026-11-18, "Emissive props at low glow"), and the light's colour times the glow level (below 0 counts as 0; alpha and the light's reach kept), the light at `light_at`, and both shown or hidden;
    - a gone entity's art is removed, its light with it.
- **The light query** sees a prop's light like any point light, at its glow level.
- **The builder's own (not asked):** only a sprite's tint is scaled above glow 1; a negative glow counts as 0; a still prop costs one change-tick test, as in extraction.

Tests: `tests/glow.rs` (unlit art and its light on it; a still prop costing nothing and a moved one taking its light along; the glow level blending the art from self-lit to lit with its tint as painted, out at 0 lit like any sprite rather than black, brighter above 1, and scaling the light's colour, reach and alpha kept, below 0 as 0; the light query reading a prop's light and its glow; a hidden prop drawing and lighting nothing, and a gone one leaving the scene).

## The combat kit (track H step 2, `src/combat.rs`)

Decided Nov 18 (`DECISIONS.md`, "Track H step 2, the glue"): `engine-combat`'s rules (`docs/spec/combat.md`) as components and systems.

- **`Combatant { at, shapes }`:** where a fighter stands this step and its posed shapes (`engine_combat::Posed`), filled by the game every step: from `CombatShapes::pose`, or its own code for code-posed figures. **`Health { vitals, moved }`:** a target's `Vitals`, and how far its push moved it along x this step. Neither is saved.
- **`resolve_hits`** (after the game fills the `Combatant`s): clears `CombatEvents`, then tries every hitter-target pair once, hitters then targets by `Key`, never an entity on itself. A hitter's first hit shape, in its shapes' order, that meets a target's hurt shape (`meets`) lands through the target's `Vitals` (from the hitter's `at` x to the target's), and a target's safe time after damage stops later hits that step. Each landed hit is a **`CombatEvent { hitter, target, hit, outcome }`** in **`CombatEvents`**.
- **`hit_stops`** (after `resolve_hits`): each landed hit's hit-stop, queued on the game's `ScaledClock`. **`step_health`**: by `ScaledDt`, every target's safe time and stun count down and `Health::moved` takes its push's move.
- **The game** sets its own velocity from an event's `outcome.impulse` and moves by `Health::moved`.
- **Responses** (track H step 4; `DECISIONS.md`, 2026-11-18, "Track H step 4, creature responses"): hits and areas reach a target's `Vitals` by name (`take_hit`), so its `[responses]` apply; a hitter or area owner whose `Health` is harmless (stunned and harmless while stunned) lands nothing that step.
- **Areas** (track H step 3; `DECISIONS.md`, 2026-11-18, "Track H step 3, area effects"): **`AreaEffect { area, hit, spent }`** on the entity that fired it, the hitter. **`step_areas`** grows each ring by `ScaledDt`. **`resolve_areas`** (after `resolve_hits`, before `hit_stops`, adding to the same `CombatEvents`): each unspent area, by its entity's `Key`, tries each target it hasn't yet (by `Key`, never its own entity) once its ring reaches one of the target's hurt shapes, the hit coming from the area's centre. A ring at its reach makes that last check, then is spent; removing it is the game's. The builder's own: a target reached in its safe time counts as passed.
- **The builder's own (not asked):** `Health` wraps `Vitals` (a foreign type can't be a component); neither component is saved; each landed hit queues its own hit-stop, back to back; `hit_stops` is its own system so a game without a clock needn't add it.

Tests: `tests/combat.rs` (a stunned hitter harmless while stunned landing nothing; an area hitting each target once as its ring reaches it, nearer first, never its own entity, and a spent ring hitting no newcomer; a hit landing once with its first shape and its hit-stop queued; the safe time stopping the next hits, and events cleared each step; pairs in `Key` order, a target's safe time stopping a later hitter; a mask meeting only its layers, and no one hitting themselves; a stun's push recorded each step).

## Platformer creatures (track I step 3, `src/platforms.rs`)

**Decided** (`DECISIONS.md`, 2026-11-18, "Track I step 3, platformer actions in the glue"):

**Components:**
- **`PlatformAct`:** the action a game's tree sets with `set` (`Patrol { a, b }`, `GoTo(point)`, `Chase(Key)`, `Flee(Key)`, or none). Setting a different action starts it afresh.
- **`PlatformRequest { goal }`:** the ask for a route.
- **`PlatformRoute`:** the I2 follower, its goal and its state. Read through `follower()`, `goal()` and `waiting()`.
- **`PlatformMove(Intent)`:** this step's movement intent, for the game's controller.
- All four are opaque. Not saved.

**Resources:**
- **`PlatformNav { graphs }`:** one graph per movement profile. It is the game's: built from the room and rebuilt when its solids change.
- **`PlatformKinds`:** a row per `Kind`: its graph, its `PlatformSettings`, `chase_steps` and `flee_reach` (milliseconds of travel). A kind past the table panics, naming it.
- **`PlatformBudget { per_step, node_cap, retry_steps }`.**

**Systems, all `Phase::PrePhysics`, in this order:**
1. **`platform_actions`**, after the game's `think`, turns each act into requests:
    - **Patrol:** asks for `a`, then for the other end on each arrival.
    - **Go to:** asks once.
    - **Chase:** asks for the target's feet when the target's span changes, and every `chase_steps` steps while it stays on one span.
    - **Flee:** when it starts and when the threat's span changes, it asks for the middle of the floor reachable within `flee_reach` that is farthest from the threat (ties go to the cheaper, then the lower index).
    - **No action:** drops the route and stands.
2. **`plan_platform_routes`:** at most `per_step` plans a step, in key order, from the body's `feet()`. Due are new requests, repaths and waits that are over. An unreachable goal waits `retry_steps`.
3. **`follow_platform_routes`:** each follower's step into `PlatformMove`. It is grounded if anything is under the body's box in `Scenery`.
    - A repath it asks for (an off-plan landing, no progress, a rebuilt graph's new fingerprint) is planned on a later step.
    - Meanwhile the creature stands: `Run(0)` on the ground, `Air(0)` in the air.

**My own judgments, as built:**
- **Plans wait for the ground.** A plan falls due only while the body is grounded, and a creature in the air keeps to its current route until it lands. In the air, a new path would have no span to start from. The first run of the chase test found this: a replan in mid-jump stopped the chaser over a gap.
- **`feet(body)`** is the box's bottom middle, plus the remainder.
- **Patrol's "arrived"** is the previous step's `PlatformMove`.
- **A target or threat whose body is gone** is ignored for that step.

Tests: `tests/platforms.rs` (6), run natively and on WebAssembly in Node on 2026-11-18, all passing. Each creature is moved by the test's controller at its profile's speeds and gravity. It checks:
- go to a ledge across a gap;
- patrol alternating its ends;
- chase across both gaps, then back to A when the target is carried there;
- flee to D, the farthest floor, with the reach to get there, and to its own floor's middle with none;
- the budget in key order, and no action standing still;
- a rebuilt graph's repath, after which the creature still arrives.

## The platformer controller (track C step 2, `src/controllers.rs`)

**Decided** (`DECISIONS.md`, 2026-11-18, "Track C step 2, the controller in the glue"):

**Components:**
- **`Controller { motion, powers }`:** engine-platformer's state and the powers learned.
- **`Pad(Controls)`:** this step's controls.
- Both are opaque, and not saved.

**Resources:**
- **`ControllerKinds`:** a tuning per `Kind`. A kind past the table panics, naming it.
- **`ControllerEvents`:** this step's events, `(Key, Event)` in key order.

**Systems and the check:**
- **`step_controllers`** (`Phase::Physics`) steps each controller's own `Body` from its `Pad`, by `FixedDt`, among the `Scenery`.
    - A controlled body moves only here, so it takes no `Velocity`.
- **`pads_from_moves`** (`Phase::PrePhysics`, after `follow_platform_routes`) maps track I's intents directly:
    - run: the stick;
    - jump: jump pressed and held, plus the stick;
    - air: jump held, plus the stick;
    - anything else: no input.
- **`profile_promises(profile, tuning)`** lists where a hand-written `[movement]` profile promises more than its tuning can do. An empty list means it promises no more. It compares:
    - walk against run;
    - jump height against the stepped jump's peak;
    - for jumps and falls, how far across each comes down at every depth from its peak to 1,000 below, against the controller's arc at 60 steps a second, jump held and at full run.

**My own judgments, as built:**
- **Where the stepped arc touches down:** the check takes the controller's position at the step that reaches a depth. A body moved a step at a time touches down there, not between steps. The test's first run found a false warning when the check interpolated between steps.
- **Depths** are checked every 10 units.
- **The check's tolerance** is half a unit.

Tests: `tests/controllers.rs` (3), run natively and on WebAssembly in Node on 2026-11-18, all passing:
- a pad steps the entity's body exactly as engine-platformer's `Body` steps its own, with the same events, over 240 scripted steps;
- the check passes a fair profile and warns on a profile that jumps too high, reaches too far, or walks too fast;
- a creature told to go across a 150-unit gap gets there on the controller, with one jump, driven by its intents.

## Not built yet

- Design step 15 (`docs/design/g-ecs-glue.md`, section 11): the `DECISIONS.md` row, the `ROADMAP.md` line and the demo document (Q9), which are the coordinating session's. Later, when the game first needs each: M6 rigs, M3 voices, engine-fx wrappers, and the rest of Q6 (draw order, sort root, the opaque mark, flash, rig nodes).

## Tests

- `tests/keys.rs` (step 1): a key hashes as its `u32` and a kind as its `u16`; both spawn and read back; keys are handed out in order and filed; a despawned key is unfiled and never handed out again; removing or replacing refiles; explicit keys are filed and skipped by the counter after they go; an explicit key may be given again once free; a held key is refused and a missing `Keys` is refused (both native only, since a panic aborts on WebAssembly); after a save and load, `rebuild_keys` files every key again and the counter carries on.
- `tests/clock.rs` (step 1): `step_now` gives systems the step being run, and inserts `StepNow` when it's missing.
- `tests/bodies.rs` (step 2): `Body` and `Velocity` hash as `Actor` and `Vec2`; the wrappers spawn and read back; `move_bodies` equals `move_x` then `move_y` on 20 seeded rooms of 30 bodies for 10 steps, with `Moved` right; a body without `Moved` moves and one without `Velocity` stays; `crowd` answers every query as a grid built by hand from the step-start positions, leaving out an unkeyed body; a move reaches the crowd on the next step; a game system orders after `move_bodies` by name.
- `tests/kitchen_replay.rs` (step 2): the kitchen through the glue matches the plain replay's golden (copied from `engine/physics/tests/replay.rs`), and is the same every run.
- `tests/awareness.rs` (step 3): `wind` equals `WindSettings::at` for 1,000 steps; `Shown` hashes as the hunt replay's; `Aware`, `Heard`, `Showing` and `Calls` hash as the module types keyed by `u32`; `Aware` spawns and reads back; `settle` and `send_calls` equal the module calls the hunt makes, on 40 animals of three kinds (one silent) with random stimuli for 600 steps; a call is heard on the next step only; an alert already showing at the step's start gives no call; two flocks of one kind with their own `Group`s keep their own call gaps, without groups the kind is the group, and a grouped and an ungrouped animal call apart; `Group` hashes as its `u16`; `flip` hands over both buffers; a kind picks its row, and one past the table is refused (native only).
- `tests/steering.rs` (step 4): a small hunt (a calling flock of 20, a silent herd of 10 behind a lead animal, a hedge, trees, a swinging wind, a hunter walking a loop) run through the glue equals the hunt replay's `animal_step` loop after every one of 900 steps: every body, vehicle, wander state and meter, and the noise, shown and call buffers. The run is checked to cover sight, wariness, alarm and calls. The same holds for 300 steps with rows reordered by despawns. Also: the wrappers hash as the module types; `dice` puts the key where the slot was; `sense` notes the alert as the step began; `steer` works without a `Wandering`.
- `tests/shots.rs` (step 5): `cards` faces the card forward from the step's start to its end; `fly_shots` equals `Projectile::step` against every target, with hits sorted by shot key, on 6 seeded ranges of 40 shots of two kinds stored in the reverse of key order, for 40 steps; `spent_shots` removes after lingering stopped and after the longest flight; `launch` spawns with a new key and `Projectile::launch`'s flight; a shot's hash.
- `tests/projectile_replay.rs` (step 5): the projectile hunt through the glue matches the plain replay's golden (copied from `engine/physics/tests/projectile_replay.rs`), and hits animals and scenery.
- `tests/brains.rs` (step 6): `Brain` and `Intent` hash as said; a kind picks its tree, and one past the end is refused (native only); a game `think` through the glue (`Trees`, `dice` by key, 24 animals keyed out of storage order, a tree with a random node) equals ticking each brain with `Dice` by key for 300 steps, and every action comes up.
- `tests/hunt_replay.rs` (step 7): the hunt through the glue matches the plain replay's golden (copied from `engine/behavior/tests/hunt_replay.rs`), and does on 1, 2, 4 and 8 threads with the deterministic flag off and on.
- `tests/eye.rs` (step 8): `Eye` hashes as `EyePose`, and the wrappers read back; the eye stands over its body's middle at its height after the move, and one with no body stays; `direction_views` equals `direction_view` against the viewer's yaw, and does nothing without a viewer; `view` is the viewer's eye through `view_from_pose`, or `None`; two viewers are refused (native only); `viewer_forward` sets `CardForward` to the viewer's forward, and leaves it without one.
- `tests/aim.rs` (step 9): `Assist` hashes as `AssistState`; `aim` and `look` equal `choose_target` and `assist_look` for 200 steps with marks stored in the reverse of key order and a post that hides some; a viewer without `Assist` looks by the summed input, and nobody aims; `aim_from_bodies` fills the marks; `bend_at_fire` equals `bend_cone` and `bend_shot`, and changes nothing without a target.
- `tests/aim_assist_replay.rs` (step 9): the pad hunt through the glue matches the plain replay's golden (copied from `engine/physics/tests/aim_assist_replay.rs`).
- `tests/flipbooks.rs` (step 10): `Animated` hashes as `Player`; `animate::<FrameImage, Ev>` (a generic system) equals `Player::advance` by the scaled step on three players stored in the reverse of key order, with a switch partway, and sends what fired in key order; `advance_clock` gives the clock's scaled step through a hit-stop; `show_frames` draws the frame shown through extraction (the scene's frame has its sprite) and restyles only when the frame changes (six times in a second of a three-frame loop); it keeps the sprite's tint.
- `tests/lifetimes.rs` (step 11): a lifetime hashes as its `u32`; entities with lifetimes 0 to 4 live their steps and go, their keys unfiled, and one without stays.
- `engine/extract/tests/depth.rs` (step 12): a new node gets its depth and one without has none; a changed depth sets the node's Z and a still one costs nothing; a depth added later reaches the node; a depth that isn't finite is refused (native only).
- `tests/saves.rs` (step 13): every saved wrapper reads back from its value; a world with every saved wrapper saves and loads equal by key, its opaque components left out; the reflection lint finds no unmarked glue component, and the opaque ones are listed as meant; a world without the types registered, or a slot with no world, is refused. A flock of 30 is saved after 300 of 600 steps through `Slots` and the in-memory backend, with a game key beside it; it is loaded into a fresh world and carries on to the same hashes as a run never saved, with lifetimes running out (so keys go and rows move) on the way. A hunt-sized world fits a slot within the web budget, its size reported.
- `tests/boundary.rs` (step 14): a side-view guard post runs on the glue unchanged (the curtain hides, the call carries, one call a watch, the chase, the run clip, the "!"s go); it is the same every run and on 1 and 4 threads.
- `tests/obstacles.rs` (after step 14): an animal walking at an obstacle curves round it, never touching, and carries on past it, where without the obstacle it walks through; `steer` puts the obstacle first in the budget, ahead of flee, by the animal's half width over the kind's `avoid_seconds`; an animal doesn't avoid its own obstacle; an obstacle without a body is left out; an obstacle is saved.
- `tests/paths.rs` (M12 paths): a request becomes the path M12 plans (A*, smoothed, cell centres) and is followed as M12 follows it; a bigger class plans on its inflated grid, and a cell beside a wall is out of its reach; at most `per_step` requests are planned a step, in key order; an unreachable goal stands still and is tried again after the retry steps; a path through a cell stamped shut is planned again; arriving is reported, and a held-still walker's repath is planned on the next step; `steer` follows the path by matching its velocity; a request is saved and `Path` and `PathSteer` are opaque on purpose; a new request stands the entity still until it is planned.
- `tests/diner_replay.rs` (M12 paths): every diner walks in, sits and walks out; the replay matches its golden; it is the same every run.

Run 2026-11-13 after step 1: natively 12 passed; on WebAssembly in Node 10 passed (the two refusals are native only). After step 2: `tests/bodies.rs` natively 7 passed, on WebAssembly 7 passed; `tests/kitchen_replay.rs` natively 2 passed, on WebAssembly 2 passed. After step 3: `tests/awareness.rs` natively 10 passed, on WebAssembly 9 passed (the refusal is native only); every earlier file still passes on both. After step 4: `tests/steering.rs` natively 6 passed, on WebAssembly 6 passed; every earlier file still passes on both. After `Group`: `tests/awareness.rs` natively 14 passed, on WebAssembly 13 passed. After step 5: `tests/shots.rs` natively 5 passed, on WebAssembly 5 passed; `tests/projectile_replay.rs` natively 2 passed, on WebAssembly 2 passed; every earlier file still passes on both. After step 6: `tests/brains.rs` natively 4 passed, on WebAssembly 3 passed (the refusal is native only); every earlier file still passes on both. After step 7: `tests/hunt_replay.rs` natively 2 passed, on WebAssembly 2 passed; every earlier file still passes on both. After step 8: `tests/eye.rs` natively 7 passed, on WebAssembly 6 passed (the refusal is native only); every earlier file still passes on both. After step 9: `tests/aim.rs` natively 5 passed, on WebAssembly 5 passed; `tests/aim_assist_replay.rs` natively 1 passed, on WebAssembly 1 passed; every earlier file still passes on both. After step 10: `tests/flipbooks.rs` natively 5 passed, on WebAssembly 5 passed; every earlier file still passes on both. After step 11: `tests/lifetimes.rs` natively 2 passed, on WebAssembly 2 passed; every earlier file still passes on both. After step 12: `engine/extract/tests/depth.rs` natively 4 passed, on WebAssembly 3 passed; `engine/extract/tests/extract.rs` natively 2 passed, on WebAssembly 2 passed (its first Wasm run); `examples/sample-game/tests/drawn.rs` natively 7 passed, on WebAssembly 7 passed. After step 13: `tests/saves.rs` natively 6 passed, on WebAssembly 6 passed; every earlier file still passes on both. After step 14: `tests/boundary.rs` natively 2 passed, on WebAssembly 2 passed (it needed no crate change, so it passed on its first run rather than failing first); every earlier file still passes on both. After the boundary test's placement fix: `tests/boundary.rs` natively 2 passed, on WebAssembly 2 passed. After obstacles: `tests/obstacles.rs` natively 5 passed, on WebAssembly 5 passed; every other glue file, the kitchen, projectile, hunt and aim-assist replays and the steering parity among them, still passes on both with no obstacles present, their goldens unchanged. After the path parts: `tests/paths.rs` natively 9 passed, on WebAssembly 9 passed; `tests/diner_replay.rs` natively 3 passed, on WebAssembly 3 passed (its golden recorded natively on its first run, and reached on WebAssembly); every other glue file still passes on both, its goldens unchanged.

## Maps (`maps`; the walkable village, map build 2)

`map_tiles`, `map_ranks`, `map_solids` and `map_nav` read a game's map (`engine-map`) into the renderer's tile grid, collision and the path grid. They are described with the map, in `docs/spec/map.md`, "Read into the parts that use it". Not track G's: added for Living Minds' walkable village (`DECISIONS.md`, 2026-11-15, "the walkable village").

### The view following the player (map build 6)

`view_following(at, view, map)` gives the top-left corner, in tiles, of a view of `view` tiles that follows someone at `at` on a map of `map` cells: centred on them and kept within the map's edges, or, on a map smaller than the view (an inside), the map centred in it (decided Nov 15, "Close in following the player character that you are moving"; 480 by 270 art pixels is 15 tiles by 8.4375 at 32-pixel tiles). Tested in `tests/maps.rs` (4): the middle, the corners, and a small map.

## The running game's agent tools (track D+Q step 6b)

**Decided** (`DECISIONS.md`, 2026-11-30, "Track D+Q step 6, the agent tools and the rough report"): engine operations plus game hooks.

Behind the `agent` feature, `agent::register_game_tools(service, tools)` registers six operations on engine-ecs-agent's service:

| Operation | Scope | Arguments | Answer |
| --- | --- | --- | --- |
| `rooms.list` | read | none | the rooms and the current one |
| `player.teleport` | write | `x`, `y` | ok |
| `powers.get` | read | none | each power, held or not |
| `powers.set` | write | `powers`: names to true or false | ok |
| `debug.view` | write | `on` | ok |
| `reach.check` | read | none | engine-reach's printed report |

`debug.view` sets the `DebugView` resource, which the game reads each frame. The rest call the game's `GameTools`: its rooms, a teleport, its powers and their setter, and what to check (a `CheckInput`: the room, its `Pieces`, the tuning, the body and the bounds).

Bad arguments are refused, naming the argument. A refusal from the game is the operation's error, saying why.

**Mine, not asked:** the operations' names, arguments and answers.

Tests: `tests/agent.rs`, 2, with the feature:
- reads answer at once;
- writes change the game once approved;
- bad arguments and the game's refusals are errors.

## Moving solids in the ECS (track B3b)

**Decided** (`DECISIONS.md`, 2026-11-30, "Track B2, B3 and B5" and "the plan").

- **`MovingSolid { target }`** on a `SolidBody` entity is the box's wanted top-left corner. `move_solids` moves the box there each step, to the whole units below the target, through `Solids::move_solid` (B3a). The fraction carries over to the next step.
  - Every `Body` is carried or pushed, in entity order.
  - The entity's `SolidBody` follows, so `sync_solids` leaves the box where it is.
- **`Squishes`** lists each squeezed actor and its solid, as `(actor, solid)` entities. It is cleared each step.
- **`SolidPath::new(points, speed, ping_pong)`** sets the target along waypoints, at `speed` units a second, through `follow_solid_paths`. It goes back and forth, or round from the last point to the first.
- **Order in `Phase::PrePhysics`:** `sync_solids`, then `follow_solid_paths`, then `move_solids`, then the controllers.

**Mine, not asked:**
- a target rather than a velocity;
- whole units by `floor`;
- the path's two modes;
- neither component saved yet;
- `SolidBody` has no one-way flag yet, so one-way moving boxes need `Solids::set_one_way` by hand.

Tests: `tests/moving_solids.rs`, 5:
- a target reached, carrying a rider;
- a squish named;
- a path back and forth;
- a closed path looping;
- a replay of a lift on a path with a rider, against its golden.
