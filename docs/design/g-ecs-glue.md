# Track G: the ECS glue crate: design draft

**Status: Decided** (written Nov 13, 2026; the owner answered Q1 to Q9 the same day, each with the recommendation: `DECISIONS.md`, 2026-11-13, "Track G, the ECS glue crate"). The names of components and systems marked "Mine, not asked" stay the builder's until the owner says otherwise.

How to read it:
- File citations are paths on `phase-1-rust` at commit 5bbf078. Line numbers can drift.
- `DECISIONS.md` adds rows at the top, so rows are named by date and title.
- **"Mine, not asked"** marks my own choices. None of them is a decision. Each is open to change.
- Section 9 holds the questions. Each has options and a recommendation.

---

## 1. Why, and what is already decided

**Why now.** The owner chose that harvest-1621 runs on the engine's ECS from the start, "so the ECS glue crate is built first", as an engine step with its own design questions. Not chosen: plain structs for now (`DECISIONS.md`, 2026-11-13, "Track G, the game's build plan and what comes before its step 1"; harvest-1621 `DECISIONS.md`, 2026-11-13, "The build plan, before step 1", answer A). The game's plan calls this "gap 1" (harvest-1621 `docs/plan.md`, section 1).

**Decided** (`DECISIONS.md`, 2026-11-10, "Track G resumes after the ECS merge", the "Components" item):
- Track G's per-entity state becomes ECS components through **wrapper components in a glue crate**.
- The pattern to follow is engine-extract's `Placed(Transform)`.
- **The module crates stay free of the ECS.**
- The examples named are M8's `Actor`, M11's `BrainState`, M6's clip `Player`, and M9 and M13's state.
- This replaced "a field of the game's entity struct" in the Nov 9 track G rows.

**Left Open by the same row:** the crate's name, its wrappers, and whether it holds ready-made systems. They are "asked when it is built". That is now.

**Also decided, and binding here:**
- **The boundary** (`docs/design/game-modules-plan.md`, "The boundary", approved Nov 9): game-specific systems stay in the game. Only general modules go in the engine. The test: "a second game of another genre, such as the metroidvania, could use the module unchanged, with only its settings passed in".
- **Settings are passed in, never imported** (`SPEC.md`, principle 3).
- **Extraction** (`DECISIONS.md`, 2026-11-10, "ECS Phase 6 step 5, extraction"): the renderer keeps its own `Scene`. Entities with `Drawn` and `Placed` get a node, recorded in `DrawNode`. The sample game copies a changed position into `Placed` with a `place` system.
- **Phases and the scene stack** (`DECISIONS.md`, 2026-11-10, "ECS Phase 6, the engine port"): each scene kind has its own ECS `Phases`; `Director::run` runs them. engine-core keeps no dependency on the ECS.
- **Determinism** (`DECISIONS.md`, 2026-11-04, "Determinism retired engine-wide" and "ECS deterministic mode"): deterministic mode is a scheduler flag, off by default, for the same binary on the same platform. Games opt components into the world hash with `register_hashed::<T>()` on the engine's `StateHash`.
- **Goldens** (`CLAUDE.md` rule 5): a changed golden means simulation behavior changed, and the commit says what and why. Shared native and Wasm goldens stay until they first differ.
- **M14 and ECS saves** (`DECISIONS.md`, 2026-11-10, "Track G resumes after the ECS merge", the M14 item): `Slots::save` stores a map of byte values, so `World::save()` bytes fit a slot as they are. "A test proving that round trip is still owed."
- **Before the game's step 1**, the own test files of M1, M8, M11, M12, M14 and M16 are run and fixed (`DECISIONS.md`, 2026-11-13, the same row, item 2). M8, M11 and M12's first runs are merged (commit 5bbf078, "Merge track-g/tests-f"). I did not check M1, M14 and M16.
- **No new dependency without asking** (`CLAUDE.md` rule 4). This crate needs none: only path dependencies on engine crates.

---

## 2. What exists today

### The ECS, as built (`docs/spec/ecs.md`)

- **Components:** any `Send + Sync + 'static` type. A component is opaque (left out of saves) unless it is `Reflect`.
- **`Reflect` lives in engine-ecs.** The module crates don't depend on the ECS, so none of their types is `Reflect`. A wrapper must supply it.
- **Systems** are plain functions of `Query`, `Res`, `ResMut`, `Commands`, `MessageWriter` and `MessageReader`. `SystemParam` is sealed, so no crate outside engine-ecs can add a parameter type.
- **Phases:** `Input`, `PrePhysics`, `Physics`, `PostPhysics` each step (`run_step`); `Presentation`, `FrameEnd` each frame (`run_frame`). Within a phase, `.after` and `.before` order systems. An unordered clash fails the build.
- **Row order:** swap-remove on despawn (`DECISIONS.md`, 2026-11-04, "ECS row order"). So after a despawn, a query no longer visits entities in spawn order.
- **Saves:** `world.save()` gives bytes; `world.load(bytes)` needs a fresh world with every saved type registered.
    - On load **every entity gets a new handle**. Entity values inside reflected components are remapped.
    - **Hooks don't fire during a load.** Maps kept by hooks must be rebuilt by hand (the ECS rebuilds its own stable-id map itself).
    - A loaded world "may store its entities in another order".
- **The world hash:** `world.state_hash()` covers every row's entity handle and each chunk's length, plus what a game registers.
- **Shared components** need `Eq + Hash`, which settings with `f64` fields don't have.
- **Messages** are buffered, handed over at sync points in built order, and dropped when nobody reads them.

### Extraction and the sample game

- `engine/extract/src/lib.rs`: `Placed(Transform)`, `Drawn { pass, layer, visual, visible }` and `DrawNode(NodeId)`. It copies transforms, visuals and visibility only. None of the three is `Reflect`.
- `examples/sample-game/src/lib.rs`: components split from the old fat entity (`Pos`, `Vel`, `Size`, …), systems chained with `.after` in `Phase::Physics`, then an exclusive `render_sync` in `PostPhysics` that runs the `Extraction`. Its replay hash is the game's own `StateHash for Sim`, read in spawn order from a `Roster` resource. It does not use `world.state_hash()` or `world.save()`.

### The module replays

Every module replay already keeps its entities in a small ECS world, with the module types as plain fields of the test's own components. Each runs a hand-written loop, not a schedule, and hashes its own state in spawn order.

| Replay | Test file | Golden |
| --- | --- | --- |
| M8 kitchen: a chef and 40 wanderers, 600 steps | `engine/physics/tests/replay.rs` | recorded |
| M9 hunt: volleys at 32 animals, 600 steps | `engine/physics/tests/projectile_replay.rs` | recorded Nov 12 |
| M10 aim assist | `engine/physics/tests/aim_assist_replay.rs` | recorded Nov 12 |
| M11 behavior | `engine/behavior/tests/replay.rs` | recorded |
| M12 paths | `engine/behavior/tests/path_replay.rs` | recorded (commit eea5918) |
| M13 hunt: 48 animals, senses, alarm, shots, 1,200 steps | `engine/behavior/tests/hunt_replay.rs` | re-recorded Nov 13 |

Two facts matter for parity:
- **Keys are `u32`, not `Entity`.** Animals are keyed by `e.index()` (which equals spawn order there), shots by their own launch counter, the hunter by `u32::MAX`.
- **M13's replay checks that visiting the animals in reverse order gives the same hashes** (double buffering, M13-Q11 A). So its per-animal work can be split into separate systems without changing a result.

---

## 3. Each module's per-entity state

"Plain" means public fields, `Clone`, and a `StateHash`: it could be a component as it is. "Private" means the fields are private, so a wrapper can't read or rebuild them for a save without a change to the module crate.

| Module | Per-entity state | Plain? | What a wrapper adds | Where it lives |
| --- | --- | --- | --- | --- |
| M8 collision | `Actor { pos, size, remainder, layer, mask }` | Plain, `Copy` | `Component`, `Reflect`, hash opt-in; the position at the step's start and this step's hits | `engine/physics/src/actor.rs` |
| M8 broadphase | `ActorGrid<K>`: one per world, rebuilt each step | Plain | A resource keyed by the glue's key | `engine/physics/src/actor_grid.rs` |
| M9 projectiles | `Projectile<K> { trajectory, arc_start, time, pierce_left, passed, stopped }` | Plain (pub fields, a `Vec`) | Which `ProjectileKind` it uses, by index | `engine/physics/src/projectile.rs` |
| M9 targets | `HurtCard` per step, `HurtShape` per kind | Plain | A per-entity card, a shape index, a layer | `engine/physics/src/hurt.rs` |
| M9/M13 wind | `WindSettings::at(step, seed)`: no stored state | — | A resource holding this step's `Wind` | `engine/physics/src/wind.rs` |
| M10 aim assist | `AssistState<K> { target, held, last_class }` | Plain, `Copy` | `Component` on the aiming entity; candidates built from targets | `engine/core/src/aim_assist.rs` |
| M5 first person | `EyePose { position, yaw, pitch, fov }` | Plain, `Copy` | `Component` on the viewer; `Look` is a setting | `engine/core/src/first_person.rs` |
| M5 drawing | render `Eye` on the `View`; `direction_view(heading, yaw, n, mirror)` | Plain | A presentation step: `view_from_pose` to the scene's view | `engine/render/src/first_person.rs` |
| M11 behavior | `BrainState` (ticks, intent, memory, …) | **Private** | `Component`; the game's intent type beside it; the tree per kind in a resource | `engine/behavior/src/tree.rs` |
| M12 paths | `Follower` (waypoints, progress) | **Private** | `Component`; a path request; the grid in a resource | `engine/behavior/src/path/follow.rs` |
| M13 awareness | `Awareness<K>` (level, state, alarm step, memories) | **Private** | `Component`; per-kind settings | `engine/behavior/src/sense/awareness.rs` |
| M13 alarm | `GroupCalls<G, K>`: one per world | **Private** | A resource | `engine/behavior/src/sense/alarm.rs` |
| M13 buffers | `NoiseQueue<K>`, `Snapshot<K, T>`: one per world | **Private** | Resources, flipped once a step | `engine/behavior/src/sense/buffer.rs` |
| M13 steering | `Vehicle { velocity, heading, max_force, max_speed }`, `Wander { offset }` | Plain, `Copy` | `Component`s | `engine/behavior/src/steer/` |
| M13 sight, scent, hearing | `Stagger`, `SightSettings`, `ScentSettings`, `HearingSettings`, `AlarmSettings`, `AwarenessSettings` | Plain settings | Per-kind tables, not per entity | `engine/behavior/src/sense/` |
| M6 flipbooks | `Player` (clip, playhead, speed, blend, queue) | **Private** | `Component`; clips in a resource; fired events as messages | `engine/core/src/animation.rs` |
| M6 rigs | `Pose { local }`; scene-side `RigNodes` | Plain | `Component`; rig nodes need their own extraction | `engine/core/src/skeleton.rs`, `engine/render/src/rig.rs` |
| M7 particles | None. Closed form from seed, slot and scene time | — | Nothing: an emitter already rides in `Drawn` as `Visual::Particles` | `engine/render/src/particles.rs` |
| M7 stateful bursts | `engine-fx`, decided Nov 10 ("Track G on the new dev box") | **Not built** | Wrappers when it is built | — |
| M3 positional audio | `Listener`, an audio `Emitter` per voice, the `Spatializer` (game thread) | Plain | A voice component, the listener from the viewer; presentation only, not hashed, not saved | `engine/audio/src/spatial.rs`, `spatializer.rs` |
| M14 save slots | No per-entity state | — | Helpers that put `World::save()` bytes in a slot | `engine/platform/src/storage/slots.rs` |

M1 UI, M2 on-screen controls, M4 depth and M16 loading hold no per-entity simulation state. M4 needs per-node settings that extraction doesn't copy yet (section 7).

---

## 4. What the crate contains, and what it doesn't

### Contains

- **Wrapper components** for the module types in section 3, each a newtype or a small struct around the module's own type.
- **A per-entity key** (question Q3), so module functions that take a key `K` get one that survives saves.
- **Resources** for the per-world module state: the actor grid, the wind, the noise and "shown" buffers, the group calls, and per-kind settings tables.
- **Ready-made systems** only for steps that every game does the same way (question Q2). Each takes its settings from resources the game fills.
- **Save helpers:** registration of every reflected wrapper, and moving `World::save()` bytes in and out of an M14 slot.
- **Presentation helpers** that write extraction's `Drawn` and `Placed`: flipbook frames, the first-person view, later voices.

### Doesn't contain

- **Nothing harvest-specific:** no animals, weapons, orders, stations, ingredients, days or pay.
- **No game decisions:** which senses a kind uses, what a behavior tree's actions are, what a hit does, when a shot is fired, when to save.
- **No new behavior in the modules.** It calls their functions. It changes none of their results.
- **No drawing of its own.** Extraction stays the only thing that touches `Scene` nodes.
- **No new external dependency** (`CLAUDE.md` rule 4).

**The boundary test, applied (Mine, not asked):** a side-view metroidvania guard that sees, hears and chases the player should use the same components and systems unchanged. Step 14 builds that as a test.

---

## 5. Components and systems per module

All names are Mine, not asked. "Saved" means `Reflect`, so `World::save()` keeps it. "Hashed" means its `StateHash` delegates to the module type's, and a `register` call opts it into `world.state_hash()`.

### Shared pieces

| Item | Kind | Saved | Hashed | Notes |
| --- | --- | --- | --- | --- |
| `Key(u32)` | component | yes | yes | Question Q3. Its `StateHash` writes the same bytes as a `u32`, so hashes match the module replays' `u32` keys. |
| `Keys` | resource | yes | no | Next key, and a key-to-entity map. Hooks keep the map. Keys are never reused. A key can be given explicitly (tests, or the game's fixed ids); a taken one is refused. |
| `rebuild_keys(&mut World)` | function | — | — | Hooks don't fire during a load, so the map is rebuilt after one. |
| `StepNow(u32)` | resource | no | no | `SystemParam` is sealed, so systems can't read `world.step()`. A tiny exclusive system copies it at the start of `Input`. |
| `FixedDt(f64)` | resource | no | no | The step's length, as the sample game's `Dt`. |
| `Kind(u16)` | component | yes | yes | Question Q5: picks a row in each settings table. |
| `dice(key, step, seed)` | function | — | — | M11's `Dice` with the key in place of the slot index. |

### M8 collision

- **Components:** `Body(Actor)`; `Velocity(Vec2)` (units a second, on M8's plane); `Moved { before: IVec2, hit_x: Option<Hit>, hit_y: Option<Hit> }` (this step's start and hits, not saved).
- **Resources:** `Scenery(Solids)` (the level's solids, the game's, not saved); `Crowd(ActorGrid<Key>)` (rebuilt each step, not saved).
- **Systems:**
    - `crowd` (`PrePhysics`, first): clears and refills the grid from every `Body` as it stands at the step's start.
    - `move_bodies` (`Physics`): `move_x` then `move_y` by `Velocity × dt`; records `Moved`. What a bump does (bounce, stop, zero the remainder) is the game's, read from `Moved`.

### M9 projectiles

- **Components:** `Shot { kind: u16, flight: Projectile<Key> }`; `Hurtbox { card: HurtCard, shape: u16, layer: u32, pose: Option<(ClipId, usize)> }`.
- **Resources:** `ProjectileKinds(Vec<ProjectileKind>)`, `HurtShapes(Vec<HurtShape>)` (settings, not saved); `WindPlace { settings, seed }` (settings) and `WindNow(Wind)` (this step's).
- **Messages:** `ProjectileHit<Key>`, sent **sorted by shot key, then in the order the step returned them**. Swap-remove changes row order, so without the sort the hit order would change.
- **Systems:**
    - `wind` (`Input`): `WindNow` from `settings.at(step, seed)`.
    - `cards` (`Physics`, after `move_bodies`): each `Hurtbox` with a `Body` gets `HurtCard::facing(now, before, forward, half_depth)`, facing the viewer (M5). A game with other cards sets them itself.
    - `fly_shots` (`Physics`, after `cards`): every shot steps against the targets an `ActorGrid` of card footprints finds. M9's replay already checks that the grid and the full list agree.
    - `spent_shots` (`Physics`, after `fly_shots`): despawns shots stopped for longer than a setting, or flown longer than one.
- **Helper:** `launch(commands, keys, kind, origin, velocity, wind)` spawns a `Shot` with a new key. When to fire is the game's.

### M10 aim assist

- **Components:** `Assist(AssistState<Key>)` on the aiming entity; `AimMark { radius, priority }` on targets.
- **Resources:** `AimSettings { window, tuning, look }` (settings); `LookInput(Vec<LookSource>)` (the step's look sources, written by the game from its input map); `AimNow(Option<AimTarget<Key>>)`.
- **Systems** (`PrePhysics`, in this order, as `examples/aim-tuning/src/hunt.rs` runs them):
    - `aim`: candidates from every `AimMark`, `mark_hidden` from the eye, `choose_target`;
    - `look`: `assist_look` on the viewer's `Eye` (or `Look::apply` with no `Assist`).
- **Helper:** the bend at fire time (`bend_shot` with `AimNow`), called by the game's fire system.

### M5 first person

- **Components:** `Eye(EyePose)`; `Viewer` (a tag: whose eye draws and listens); `EyeHeight(f64)`; `Facing { heading, views: u32, mirror: bool }` and `ShownView(DirectionView)` for painted billboards.
- **Systems:**
    - `eye_follows_body` (`Physics`, after `move_bodies`): the eye stands over its `Body`'s middle at its height.
    - `direction_views` (`PostPhysics`): `ShownView` from `direction_view(heading, eye yaw, views, mirror)`. Which sprite each view is stays the game's (the art is the game's).
- **Presentation helper:** `view(&World, logical_height) -> View` from the `Viewer`'s `Eye` through `view_from_pose`, for the game's render sync to give `Scene::set_view`.

### M11 behavior

- **Components:** `Brain(BrainState)`; `Intent<A>(Option<A>)`, generic over the game's action type.
- **Resources:** `Trees<A, C, K>(Vec<Tree<A, C, K>>)`, one tree per kind.
- **System:** depends on question Q2. A tree's `Context` is built from the game's own data, so a ready-made tick system would need a trait the game implements. I recommend none: the game writes its own small `think` system, using `dice` and `Trees`, between `settle` and `steer` below.

### M12 pathfinding (later, question Q7)

- **Components:** `Path(Follower)`; `PathRequest { goal: Vec2, class: u8 }`; `PathSteer(Steer)`.
- **Resources:** `Nav(SizeClasses)`; `PathBudget { per_step, node_cap }`.
- **Systems** (`PrePhysics`): `plan_paths` (A* for requests, by key, at most `per_step` a step); `follow_paths` (writes `PathSteer`; `Repath` makes a new request).

### M13 perception, flocking, wind and scent

- **Components:** `Aware(Awareness<Key>)`; `Steering(Vehicle)`; `Wandering(Wander)`; `Sensed { stature, scent, posture, visible }` on whatever can be sensed (the hunter; a metroidvania's player); `Drive { top_speed, flee_from: Option<Vec2>, follow: Option<Key>, wander: bool, hold_still: bool }`, written by the game from its intent.
- **Resources:** `Heard(NoiseQueue<Key>)`; `Showing(Snapshot<Key, Shown>)` with `Shown { boid, alarmed }`; `Calls(GroupCalls<u16, Key>)`; per-kind settings tables `SenseKinds` (sight, rays, scent, hearing, awareness, alarm, flock, leader, wander, eye height, stature); `Staggers { look, sniff }`.
- **Systems** (`PrePhysics` unless said), in the order the hunt replay's `animal_step` runs them:
    - `sense`: staggered sight past the scenery, scent on `WindNow`, hearing from `Heard`, and alarm caught by sight from neighbours shown alarmed;
    - `settle`: `Awareness::settle`, then each animal's call offered to `Calls`;
    - `send_calls`: `Calls::take(step)` into `Heard`;
    - (the game's `think`: trees, intents, `Drive`);
    - `steer`: the decided budget order, avoid, separate, flee, flock or follow, then the rest (`docs/spec/behavior.md`, steering, M13-Q7 C), from `Drive`; writes `Velocity`;
    - `show` (`PostPhysics`, after moves): records each animal's `Shown`;
    - `flip` (`PostPhysics`, last): `Heard` and `Showing` flip.

### M6 animation

- **Components:** `Animated(Player)`.
- **Resources:** `Clips<F, E>(Vec<Clip<F, E>>)` (game data, not saved).
- **Messages:** `(Key, Fired<E>)`.
- **Systems:**
    - `animate` (`Physics`): `Player::advance` by scaled seconds (the `ScaledClock` resource if present, else `FixedDt`), sending fired events.
    - `show_frames` (`PostPhysics`, presentation helper): sets `Drawn.visual` to the frame's sprite **only when the image changed**, so a still sprite costs extraction nothing.
- **Rigs** (later, question Q7): `Posed(Pose)`, and an extraction of rig nodes, which `engine-extract` doesn't have.

### M7 particles and juice

- **No wrapper.** A continuous emitter is `Drawn { visual: Visual::Particles(emitter) }` already.
- **`Lifetime(u32)`** (Mine, not asked): steps left; a `lifetimes` system (`PostPhysics`) despawns at zero. For one-shot effects such as the hit puff in the game's step 7.
- **Shake, flash, hit-stop** are world-level resources already (`Shake`, `ScaledClock`). A per-node flash needs an extraction addition (section 7).
- **engine-fx** isn't built; its wrappers come with it.

### M3 positional audio (later, question Q7)

- **Components:** `Voice { id: Option<VoiceId>, emitter: Emitter, gain }`.
- **Resource:** the `Spatializer`.
- **System:** `place_voices` (`Presentation`): the listener from the `Viewer`'s eye, each voice's emitter from its `Body`. The host still sends the commands. Not hashed and not saved: sound leaves the simulation, as the sample game's `Outbox<Sound>` does. Web output waits on the AudioWorklet (harvest-1621 `docs/plan.md`, gap 3).

### M14 save slots

- **No component.** Functions:
    - `register_saved(&mut World)`: every reflected wrapper, resource and the key map, so a load finds them;
    - `world_to_slot(&World) -> BTreeMap<String, Vec<u8>>` under one key, `"world"`; the game adds its own keys;
    - `world_from_slot(values, fresh world) -> Result<World, …>`, then `rebuild_keys`.

---

## 6. The order of a step, and why

The order follows the two orders already tested: the hunt replay's `step` and `animal_step` (`engine/behavior/tests/hunt_replay.rs`) and aim-tuning's `advance` (`examples/aim-tuning/src/hunt.rs`). Game systems slot in between by the glue's exported system names. Mine, not asked.

| # | Phase | System | From | Why here |
| --- | --- | --- | --- | --- |
| 1 | Input | `step_now`, `wind` | glue | Everything later reads this step's number and wind. |
| 2 | Input | the game's input | game | Fills `LookInput` and the walk. |
| 3 | PrePhysics | `crowd` | glue | Neighbours are found where everyone stood at the step's start (hunt replay, item 1). |
| 4 | PrePhysics | `aim`, then `look` | glue | Aim picks a target before the look turns toward it (aim-tuning). |
| 5 | PrePhysics | `sense`, `settle`, `send_calls` | glue | Senses read last step's buffers, so order among animals doesn't matter (M13-Q11 A). Calls made now are heard next step. |
| 6 | PrePhysics | `think` | game | Decides on what was just sensed. |
| 7 | PrePhysics | `plan_paths`, `follow_paths`, `steer` | glue | Steering needs the intent and the path. |
| 8 | Physics | `move_bodies`, `eye_follows_body` | glue | Moves through M8; solids stop them. |
| 9 | Physics | the game's bump reactions | game | Reads `Moved`. |
| 10 | Physics | `cards` | glue | A card needs the step's start and end (hunt replay, item 3). |
| 11 | Physics | the game's fire (before or after 12) | game | The hunt replay fires after shots move (new shots fly next step); aim-tuning fires before (they fly this step). The game picks by ordering its system. |
| 12 | Physics | `fly_shots`, then the game's hit reactions, then `spent_shots` | glue, game, glue | Hits, then removal (hunt replay, items 4 to 6). |
| 13 | Physics | `animate` | glue | Events fired this step reach systems next step. |
| 14 | PostPhysics | `show`, `direction_views`, `lifetimes`, the game's `place`, `flip` | glue, game | What others see is recorded after moves; buffers flip last (hunt replay, end of `step`). |
| 15 | PostPhysics | the game's render sync (`show_frames`, `Extraction::run`, `set_view`) | game, glue helpers | As the sample game's exclusive `render_sync`. |
| 16 | Presentation | `place_voices` | glue | Per frame, outside the simulation. |

**Splitting the hunt replay's per-animal loop into separate systems changes nothing,** because each animal reads only its own state, the grid built at the step's start and last step's buffers. The replay's reversed-order test already proves that its results don't depend on visit order.

---

## 7. Drawing: how it gets its data

- **As the sample game does:** simulation components, then a `place` copy into `Placed`, then `Extraction::run` in an exclusive `render_sync` (`examples/sample-game/src/lib.rs`, `play_phases`).
- **The glue writes only `Drawn` and `Placed`** (and computes a `View`). Extraction stays the only thing that touches `Scene` nodes. Mine, not asked.
- **Flipbooks:** `show_frames` sets `Drawn.visual` to `player.image(clips).sprite(tint)`, as `engine_render::flipbook::show` does, only when it changed.
- **First person:** `view_from_pose` from the `Viewer`'s eye; `ShownView` for billboards.
- **Gaps in extraction today** (question Q6): it copies transform, visual and visibility only. The hunt and kitchen also need per-node settings it doesn't copy:
    - `Scene::set_z` (M4's depth, for the kitchen's painter's sort and billboards at depth);
    - `set_draw_order`, `set_sort_root`, `set_opaque` (M4);
    - `set_flash` (M7's hit flash);
    - rig node trees (M6 rigs).
- **After a load,** `Drawn`, `Placed` and `DrawNode` aren't there: none is reflected, and a node id means nothing in a new scene. The game re-adds `Drawn` from its own saved data (a kind, say) as it does at spawn. `place` rebuilds `Placed`. Mine, not asked.

---

## 8. Determinism, replays and saves

### The module replays still match

- **The glue changes no module crate**, except perhaps for saves (question Q4, option a). Accessor functions change no result.
- **The six module replays in section 2 are not touched.** They keep their own loops and goldens.

### New replays through the glue

Each runs the same scenario through the glue's components and systems, in `Phases`, and hashes with a test-side hash that reads the same fields in the same order. The aim is **the same golden constants** as the plain replays (copied into the test, with the file they come from named).

| Replay | Expected to match? | Why, or what may move |
| --- | --- | --- |
| M8 kitchen | yes | One archetype per kind, chef spawned first, no despawns: storage order is spawn order. Keys 0 to 40 equal `e.index()`. The wanderers' dice stay the test's own system. |
| M9 projectile hunt | yes, if shots keep a launch counter | Shots and animals share one key space in the glue, so a shot's key isn't its old `id`. The test keeps a key-to-launch-number map for its log and hash. Hits are sorted by key, which reproduces launch order. |
| M10 aim assist | yes | One viewer, no despawns. |
| M13 hunt | yes | Keys given explicitly: animals 0 to 47, the hunter `u32::MAX`, as the replay's `HUNTER`. The per-animal split is order-free (above). |
| M11, M12 | yes, when their glue is built | — |

If one can't match, the step says exactly why and records its own golden, per `CLAUDE.md` rule 5. It doesn't change the plain replay's.

### Rules the glue keeps so results don't depend on row order (Mine, not asked)

- No system draws randomness in iteration order. Dice come from `hash3(key, step, …)`, as M11 and M13 already do.
- Anything that collects across entities (hits, calls, neighbours) is sorted by key before use. `ActorGrid::query` already returns sorted keys.
- A test spawns with despawns in between (so swap-remove reorders rows) and checks the hashes are unchanged.
- A test runs the hunt on 1, 2, 4 and 8 threads, with the deterministic flag off and on, as `engine/ecs/tests/determinism.rs` does.

### Two hashes

- **The game's own hash** (as the sample game's `StateHash for Sim`): reads by key, skips handles. Goldens use it.
- **`world.state_hash()`** with the wrappers registered: for repeat-run tests only. It includes handles and row order, so it changes after a load.

### Saves through M14

- `World::save()` bytes go in a slot under `"world"`, with the game's own keys beside them.
- **What is saved** depends on question Q4. Under my recommendation: the plain wrappers (`Body`, `Velocity`, `Shot`, `Hurtbox`, `Assist`, `Eye`, `Steering`, `Wandering`, `Key`, `Kind`, `Lifetime`) through glue-local mirror types with `#[derive(Reflect)]` and conversions both ways. The private ones (`Brain`, `Aware`, `Path`, `Animated`, and the M13 buffers) are marked `#[component(opaque)]`, so the reflection lint lists them as opaque on purpose.
- **Not saved:** settings tables, clips, scenery, the grid, the wind (recomputed from the saved step), drawing, voices.
- **Keys survive a load; handles don't.** Dice, staggering and tie-breaks use keys, so a loaded world continues as an unsaved one would, for what was saved.
- **Size (my arithmetic, not measured):** the web budget is 1 MiB for every slot together, with metadata and last-good copies (`engine/platform/src/storage/slots.rs`, `WEB_BUDGET`). Six slots with a last-good copy each is 12 copies, so about 87 KB of save text each. Save text is base64 (`text.rs`), a third larger, so about 65 KB of world bytes a slot. The owed test reports the real size.

---

## 9. Design questions for the owner

Only where no existing decision settles it.

**Q1. The crate's name and shape.**
- (a) **`engine-glue`** at `engine/glue`, one crate. It depends on engine-ecs, engine-core, engine-physics, engine-behavior, engine-extract and engine-render (without default features, as extract does); engine-audio when M3's part comes. Simulation and presentation are separate modules inside.
- (b) Two crates: `engine-glue` for the simulation (no render or audio), and presentation helpers added to `engine-extract`.
- (c) Another name, such as `engine-parts` or `engine-kit`.
- **Recommendation: (a).** The decisions and code comments already say "the glue crate" (for example `engine/physics/src/projectile.rs`), so the name is easy to find. One crate is one dependency for a game.

**Q2. Ready-made systems, or wrappers only?** (Open in "Track G resumes after the ECS merge".)
- (a) Wrappers and resources only. The game writes every system.
- (b) **Wrappers plus systems for steps every game does the same way** (section 5): grid, moves, wind, cards, shots, aim and look, senses and settle, calls, steering from `Drive`, buffer flips, animation, lifetimes. Decisions stay the game's: trees' `Context`, intents, what hits and bumps do, firing, saving.
- (c) Wrappers plus whole pipelines, such as a complete "animal step".
- **Recommendation: (b).** (a) makes every game rewrite the hunt replay's 150 lines of plumbing. (c) fails the boundary test: the hunt replay's animal step mixes in which senses, which intents and which steering a kind uses.

**Q3. The per-entity key that module types are keyed by** (`Projectile<K>`, `Awareness<K>`, `AssistState<K>`, `ActorGrid<K>`, `Dice::entity`, `Stagger::due`).
- (a) The `Entity` handle. ECS-native, and saves remap it. But a load gives new handles, so dice, staggering and tie-breaks change after a load. The `Entity` hash includes the generation, so no glue replay can reach the existing goldens.
- (b) **A saved `Key(u32)` component, handed out by the glue and never reused,** with a key-to-entity map rebuilt after loads. Loaded games continue identically, and the glue replays can reach the existing goldens.
- (c) The ECS's `StableId` (128 bits). Saved and mapped already, but `Dice` and `Stagger` take a `u32`, so it would be cut down.
- **Recommendation: (b).**

**Q4. Saving state whose fields are private** (`BrainState`, `Awareness`, `Follower`, `Player`, `GroupCalls`, `NoiseQueue`, `Snapshot`).
- (a) Each module crate gains a plain "parts" type with public fields and `to_parts` / `from_parts`. Still no ECS in the modules. Everything saves, so a save mid-hunt resumes exactly.
- (b) **For now, those wrappers are opaque on purpose.** Saves happen between rounds, and the game re-spawns what is live. The plain wrappers are reflected now. (a) is added when a game first needs to save mid-round.
- (c) Move `Reflect` and its derive into engine-core, so modules derive it. A large change to the signed-off ECS.
- **Recommendation: (b).** Every option for the game's auto-save in its step 3 is between rounds (harvest-1621 `docs/plan.md`, "Step 3"). It keeps the module crates unchanged.

**Q5. Where per-kind settings live** (sight, awareness, alarm, flock, projectile kinds, hurt shapes, trees, clips).
- (a) **A `Kind(u16)` component, and settings tables in resources the game fills at start.** Not saved, so tuning changes reach old saves.
- (b) Shared components. Chunks group by kind. Needs `Eq + Hash` wrappers by bit pattern, and the settings would be saved with the world unless opted out.
- (c) Settings inside each wrapper. Simple, but a copy per entity, and saved.
- **Recommendation: (a).** It follows "settings are passed in" (`SPEC.md`, principle 3).

**Q6. The per-node drawing settings extraction doesn't copy** (z, draw order, sort root, opaque mark, flash, rig nodes).
- (a) **engine-extract gains small components for them** (`Depth(z)`, `Flashing`, …), copied when changed, as `Placed` and `Drawn` are. Rig nodes come with M6 rigs.
- (b) The glue runs a second extraction for them.
- (c) The game sets them on the `DrawNode` after extraction.
- **Recommendation: (a).** One place touches `Scene` nodes, as the Phase 6 extraction decision set up. It is a change to engine-extract, so it is its own step.

**Q7. How much to build before the game's step 1.**
- (a) Every module in section 5.
- (b) **What the rough loop's 13 steps use:** M8, M9, M10, M5, M11, M13, M6 flipbooks, M7 lifetimes, M14 helpers, and Q6's `Depth` for the kitchen. M12 paths (deepening step D26, diners), M6 rigs (D43) and M3 voices (D49) come as small glue steps when the game reaches them.
- **Recommendation: (b).** It reaches the game's step 1 sooner. The plan's rough loop has no diners, rigs or positional sound.

**Q8. Running this crate's tests, and pushing.** The standing rule is no tests until told (`CLAUDE.md` rule 5). The owner allowed it for M15, M2 to M13 (Nov 12) and the game's own steps (Nov 13), but nothing says so for this crate.
- (a) **Run this crate's own test files after each step** (only those), as for those modules, and push after each step.
- (b) Write them, and run them when the owner says.
- **Recommendation: (a).** TDD needs each test seen failing, then passing. The parity replays are the proof that the goldens carry over.

**Q9. A demo document** (`CLAUDE.md` rule 9 covers every finished phase and sub-phase).
- (a) **Yes, at the end:** stills of the hunt and kitchen parity scenes drawn through extraction, natively and on the web, with the parity results.
- (b) No: it is plumbing, and the game's step 13 document shows it working.
- **Recommendation: (a)**, since the rule says any sub-phase, and this is the first time the modules run as ECS systems.

---

## 10. Tests it needs (written first, red then green)

Natively and as WebAssembly in Node, as the other crates' tests are.

1. **Each wrapper:** spawns, reads back, and its hash equals the module type's own hash.
2. **Each reflected wrapper:** value round trip; a world with it saves and loads equal.
3. **Keys:** unique, never reused after despawn, explicit keys refused when taken, the map right after a load (hooks are silent there).
4. **Each system against the module function it calls,** on a tiny world. For example, `move_bodies` equals `Actor::move_x` then `move_y`.
5. **Row order:** the same scenario with despawns that reorder rows gives the same game hash.
6. **Threads:** the hunt through the glue on 1, 2, 4 and 8 threads, deterministic flag off and on, gives the same hashes.
7. **Parity replays** (section 8): kitchen, projectile hunt, aim assist, M13 hunt, matching the plain replays' goldens.
8. **M14's owed test:** a world's save bytes through `Slots` with the in-memory test backend, loaded back equal, and its size reported against the web budget.
9. **Save and continue:** run 300 steps, save, load into a fresh world, run on; for what is saved, the game hash matches a run without the save.
10. **Drawing:** with the recording backend, a flipbook entity shows the right sprite after extraction, and `Drawn` changes only when the frame changes.
11. **The boundary test:** a small side-view guard and player built from the same components and systems, with no glue code changed.

---

## 11. Steps to build it

Each is one commit, tests first. The order follows the game's needs and puts each parity replay right after the parts it uses. Steps 6 and 12 depend on Q4 and Q6.

| # | Step | Tests it adds |
| --- | --- | --- |
| 1 | The crate: `Cargo.toml` with path dependencies only, `unsafe` forbidden, workspace member, `Key`, `Keys`, `rebuild_keys`, `StepNow`, `FixedDt`, `Kind` | 1, 3 |
| 2 | M8: `Body`, `Velocity`, `Moved`, `Scenery`, `Crowd`; `crowd`, `move_bodies` | 1, 4; kitchen parity |
| 3 | M13 part 1: `wind`; `Heard`, `Showing`, `Calls`, `flip`; `Aware`, `settle`, `send_calls`; the settings tables | 1, 4 |
| 4 | M13 part 2: `Sensed`, `sense`; `Steering`, `Wandering`, `Drive`, `steer`; `show` | 4, 5 |
| 5 | M9: `Shot`, `Hurtbox`, the kinds and shapes, `cards`, `fly_shots`, `spent_shots`, `launch` | 1, 4, 5; projectile parity |
| 6 | M11: `Brain`, `Intent<A>`, `Trees`, `dice` | 1, 4 |
| 7 | The M13 hunt through the glue | M13 hunt parity; threads (6) |
| 8 | M5: `Eye`, `Viewer`, `EyeHeight`, `eye_follows_body`, `Facing`, `direction_views`, the `view` helper | 1, 4 |
| 9 | M10: `Assist`, `AimMark`, `AimSettings`, `LookInput`, `aim`, `look`, the bend helper | aim assist parity |
| 10 | M6 flipbooks: `Animated`, `Clips`, `animate`, fired messages, `show_frames` | 4, 10 |
| 11 | M7: `Lifetime`, `lifetimes` | 4 |
| 12 | engine-extract's per-node additions (Q6), `Depth` first | extraction tests in `engine/extract/tests` |
| 13 | Saves: mirrors and `Reflect` for the plain wrappers, opaque marks, `register_saved`, the slot helpers | 2, 8, 9 |
| 14 | The boundary test | 11 |
| 15 | `docs/spec/glue.md`, the `DECISIONS.md` row, `ROADMAP.md` line, and the demo document if Q9 is (a) | — |
| Later | M12 paths, M6 rigs, M3 voices, engine-fx wrappers, when the game first needs each (Q7) | each its own |

---

## 12. Not confirmed

- That `Phases::add` takes a generic function such as `animate::<FrameImage, E>` as a system. I didn't find a test of it. Step 10 checks it.
- That a glue replay reaches each plain golden exactly. Section 8 gives the reasons I expect it to; each step's parity test settles it.
- The world save's real size for the game. Test 8 measures it.
