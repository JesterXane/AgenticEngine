# ECS Phase 6: what uses the old world

Step 1 of the design's port (`docs/design/ecs.md`, "Migration from the current ECS"). It lists everything in the merged tree that touches the old entity system. "The old ECS" means `engine_core::world::World<E>` and its `Handle`, plus `engine_core::schedule::Schedule` (`DECISIONS.md`, Nov 4, "ECS replaces the fat-struct world"). Surveyed on Nov 10 at merge commit 64399ae.

## The old pieces

| Piece | Where | What it is |
| --- | --- | --- |
| `World<E>`, `Handle` | `engine/core/src/world.rs` | A generational slot map of one entity type `E`, with a 64-bit flag mask per entity and `iter_matching(mask)`. |
| `Schedule<S, I>`, `System` | `engine/core/src/schedule.rs` | Plain `fn(&mut S, &I)` systems, with declared reads, writes and queues, run in one order. |
| `SceneStack`, `Director` | `engine/core/src/scene.rs` | The game's scene stack (Title, Play, Pause), each scene kind with its own `Schedule`. |

## Who uses them

| User | Uses | How |
| --- | --- | --- |
| `engine-render` `Scene` | `World<Node>`, `Handle` | The draw tree: every node is a slot in `World<Node>`, with parents and children by `Handle`. Every renderer API that names a node takes a `Handle`. |
| `engine-render` `flipbook`, `coverage`, `lint` | `Handle` | They name draw nodes. |
| `engine-ui` (`ui.rs`, `draw.rs`) | `Handle` | It keeps the scene nodes it draws. |
| `engine-physics` `ActorGrid` | `Handle` | A broad-phase grid keyed by the game's entity handles. |
| `engine-behavior`, `engine-physics` replay tests | `World<Animal>`, `World<Person>` | Test worlds of fat structs. |
| `examples/sample-game` | `World<Entity>`, `Handle`, `Schedule`, `SceneStack` | The one game on the old world. Its state is one fat `Entity` struct (pos, vel, size, on_ground, patrol), with player, spark and enemy kinds by flag. It has 13 systems, `Events<Handle>` for collects and hits, and the render nodes kept in step by `render_sync`. About 1,235 lines. |
| `examples/gi-level`, `glassworks`, `look-test`, every `ecs-*` example | `Handle` (as scene nodes) | They place draw nodes. |
| `engine-core` tests (`world.rs`, `schedule.rs`, `scene.rs`) | everything | The old pieces' own tests. |

The ECS's own `engine/ecs/src/entity.rs` names the old world only in a comment.

## What has nothing to port

- **Saved data:** none exists. No game saves scenes or prefabs in the old format, so step 5's one-time converter has nothing to convert.
- **`engine-audio`:** it depends on `engine-core` for maths only, not the world.

## Order, per the design

Transforms and hierarchy, then rendering extraction, physics, gameplay, and tools last. Here that means:
1. the renderer's `Scene`;
2. `engine-ui` and the GI scenes, which place nodes;
3. `engine-physics`' `ActorGrid`;
4. the sample game, the scene stack and the behavior tests;
5. deleting `World<E>` and `Schedule`, then forbidding them in the check.

The open questions are in `DECISIONS.md`'s Phase 6 rows once they're answered.
