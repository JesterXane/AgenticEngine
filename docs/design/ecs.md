# Engine ECS: Design Plan

Nov 4, 2026 · @James Matthew Godowns

> **Repo copy.** The owner's plan, copied from https://claude.ai/artifact/PyTxBHWoGEvwcgWbo24P6x on Nov 4, 2026, with its two diagrams written out as text. It is the design source for `engine-ecs`. Where this copy and `DECISIONS.md` differ, `DECISIONS.md` wins; the Nov 4 rows there answer most of the open questions below and amend the row order.

## Summary

The engine gets a new ECS, written from scratch in Rust and designed around the gaps existing ECSs leave open rather than as a re-implementation of any one of them. It replaces the current custom ECS entirely.

What it combines:

- **Chunked hybrid storage** with an adaptive storage choice driven by measured churn, not guessed up front.
- **Relationships** that are many-to-many, wildcard-queryable and non-fragmenting by default.
- **One query engine** shared by Rust code and agents, so a query an agent writes is the same plan the game runs.
- **A scheduler** with automatic parallelism, an optional deterministic mode, GPU work as graph nodes, and a WASM path.
- **An agent API** where reads are free and every write is a transaction with a dry-run diff, undo and permissions.
- **Three-tier hot reload** that always has a working fallback.
- **Copy-on-write snapshots** whose cost tracks what changed, not the size of the world.
- **Built-in LOD and signals**, adopted from Unreal's Mass and extended: LOD bands the scheduler enforces, and signals with payloads and delays.

It is built in eight phases. Each ends with automated checks, a showcase demo and your sign-off.

## Requirements

Every requirement comes from your answers today or from what you've told me about the engine.

| ID | Requirement | Source |
| --- | --- | --- |
| E1 | Replace the current custom ECS entirely. | Your answer |
| E2 | Build our own, better than what exists: find the gaps in other ECSs and fill them. | Your answer |
| E3 | Scale is unknown, so the design must scale and state its limits. Measure tiers of 10K, 100K and 1M entities. | Your answer ("not sure") |
| E4 | Multiplayer is undecided: keep the door open without paying for it now. | Your answer |
| E5 | Reflection and schema, so agents and tools can read component data. | Your answer |
| E6 | A live inspect-and-edit API for agents on a running world. | Your answer |
| E7 | Hot reload of systems and components. | Your answer |
| E8 | Snapshots and replay. | Your answer |
| E9 | Runs on desktop, Steam Deck-class handhelds and the web (WASM); consoles later. | Earlier answer |
| E10 | Hosts the Living Minds NPC module: its components, LOD tiers and GPU batches. | Living Minds spec |
| E11 | Written in Rust and built by AI agents while you direct. | What you've told me |
| E12 | Study Unreal Engine 5's ECS, adopt what it does well, and improve on its gaps. | Your request |

## State of the art

Each leading ECS is excellent at something different; none combines all of it, and each has a documented edge this design improves on.

| ECS | Best at | Where it stops |
| --- | --- | --- |
| [bevy\_ecs](https://docs.rs/crate/bevy_ecs/0.19.0) 0.19 (Rust, June 2026) | Automatic parallel scheduling from each system's declared access; tables by default with per-component opt-in to sparse sets; change detection; observers; usable standalone | Storage is a choice the programmer makes up front per component. [Relationships](https://bevy.org/learn/migration-guides/0-15-to-0-16/) are one-to-many |
| [Bevy Remote Protocol](https://docs.rs/crate/bevy_remote/latest) | JSON-RPC 2.0 over HTTP to get, query, insert, mutate and watch components on a running app, with a schema endpoint, all through reflection | No authentication is mentioned; custom handlers run with exclusive World access; no transactions or undo |
| [Bevy hot patching](https://docs.rs/crate/bevy_hotpatching_experiments/latest/source/readme.md) (community crate on Dioxus' subsecond) | Patches system and observer bodies in a running app | Only the topmost binary is patched; patched systems run exclusively, not in parallel; changing component field types is unsupported |
| [flecs](https://deepwiki.com/SanderMertens/flecs/4.1-relationship-pairs) (C) | Relationship pairs: many targets per relation, wildcard queries, exclusive relations, pair observers | Pairs fragment archetypes by default; `DontFragment` and sparse storage are opt-in. C core, so Rust use goes through bindings |
| [Flecs Explorer](https://github.com/flecs-hub/explorer) | A web UI for a running app over a local REST interface (port 27750), with queries and stats | A monitoring and learning tool, not a safe write path for agents |
| [EnTT](https://github.com/skypjack/EnTT) (C++) | Pay-for-what-you-use speed, built-in runtime reflection, an execution graph builder | No built-in multithreading is stated |
| [Unity Entities](https://docs.unity3d.com/Packages/com.unity.entities@1.3/api/Unity.Entities.EntityArchetype.ChunkCapacity.html) (C#) | Fixed 16 KB chunks, so capacity per chunk follows from component sizes | Unity-only |
| [Unreal Engine 5 Mass](https://dev.epicgames.com/documentation/unreal-engine/overview-of-mass-entity-in-unreal-engine) (C++) | Simulation LOD, representation switching, wake-up signals, shared and per-chunk data, and trait-based entity templates, built in | Several plugins still experimental; determinism not planned; no replication best practice yet ([Epic, April 2025](https://forums.unrealengine.com/t/mass-entity-roadmap-vision-and-more-questions/2527030/3)) |

This design borrows openly: Unity's fixed chunks, Bevy's access-driven scheduler and reflection-based remote protocol, flecs' pairs and query language. The next section lists what it does that they don't.

## Lessons from Unreal Engine 5's Mass

Unreal's Mass framework builds in what general ECSs leave to the game: simulation LOD, representation switching, wake-up signals and data-driven entity templates. This plan adopts all four and extends each. Epic's own roadmap also shows what to avoid.

| Mass feature | What Mass does | What this plan does |
| --- | --- | --- |
| [Fragments, tags, chunk fragments](https://dev.epicgames.com/documentation/unreal-engine/overview-of-mass-entity-in-unreal-engine) | Per-entity data, presence-only tags, and data stored once per chunk, used for things like LOD | The same three, as components, tags and chunk components |
| [Shared and const shared fragments](https://x157.github.io/UE5/Mass/DataTypes) | One block of data shared by many entities; changing it affects all of them | Shared components, deduplicated by value; the const kind also groups chunks by value |
| Traits and MassEntityConfig | Traits bundle fragments and processors into a behavior; config assets list traits and can inherit from a parent | Trait templates as reflected data that agents can read, diff and propose; each compiles to its archetype once |
| [Mass LOD](https://dev.epicgames.com/documentation/en-us/unreal-engine/overview-of-mass-gameplay-in-unreal-engine) | Four levels (High, Medium, Low, Off) with distances and maximum counts, feeding representation, simulation and replication; simulation LOD allows variable update rates | LOD bands in the core: chunks grouped by band, tick rates declared per band and enforced by the scheduler (G9) |
| Mass Representation | Per level: a high- or low-resolution actor, an instanced static mesh, or nothing; actors are pooled | Representation by band in the renderer, with pooled resources |
| Mass Signals | Named, payload-free signals that wake one entity; Mass otherwise favors pulling | Signals with typed payloads and delays, on a timer wheel (G10) |
| [Processing phases](https://dev.epicgames.com/documentation/unreal-engine/API/Runtime/MassEntity/FMassProcessingPhaseManager) | Processors run in phases tied to engine tick groups, from PrePhysics to FrameEnd | Named phases, each with its own graph |
| Command buffer | Composition changes are queued and applied at the end of a processing batch | The same, plus coalescing to one move per entity |
| Replication | One-way, server to clients, with per-client relevancy and update rate; experimental | Kept for later; per-client relevancy can reuse LOD bands |
| [Relations](https://dev.epicgames.com/documentation/en-us/unreal-engine/API/Runtime/MassEntity/FRelationTypeTraits) | Relation types with hierarchy options and destruction observers appear in current API docs; Epic listed relationships as in progress in April 2025 | First-class from Phase 2, with traits and cleanup policies |
| Debugging | MassInsights debugging and profiling arrived in 5.6 | The profiler plus the agent API, readable by agents as well as people |

What Epic's staff said on the [Mass roadmap thread](https://forums.unrealengine.com/t/mass-entity-roadmap-vision-and-more-questions/2527030/3) (April 2025), and how this plan answers it:

- **Several Mass plugins remain experimental, with no date for beta; some may never be fully supported.** Every phase here ends at a gate, so nothing ships half-supported.
- **Determinism is not planned; only processor execution order is deterministic.** Deterministic mode is a scheduler flag here (G8).
- **No Blueprint support, because it would negate Mass's performance gains.** Agents and tools here work through queries and transactions, which cost nothing per entity when unused.
- **No replication best practice yet.** Stable ids, change ticks and LOD bands are in place before multiplayer is designed.
- **Signal payloads and entity disabling were still under investigation.** Payloads and delays (G10) and enable bits (G2) are in this plan from the start.

## Gaps and our answers

Ten gaps, each with the design answer that closes it. These are the selling points; the sections after this one specify them.

| # | Gap in existing ECSs | Our answer |
| --- | --- | --- |
| G1 | Storage class is chosen by hand, up front, per component; a wrong guess costs either iteration speed or add/remove speed | **Adaptive storage.** The engine measures add/remove churn per component and recommends switching between chunked and sparse storage; agents can propose the switch with the measurement attached. It is applied only at load or hot reload, never mid-frame |
| G2 | Toggling a component moves the entity to another archetype | **Enable bits.** Components marked enableable stay in place; a per-chunk bitmask turns them on and off without moving data |
| G3 | Relationships are either one-to-many (Bevy) or fragment archetypes by default (flecs) | **Non-fragmenting pairs by default.** Many-to-many pairs with wildcards and traversal live in a relation index; fragmenting is an opt-in for hot query paths |
| G4 | Live access for tools has no safety model: no permissions, transactions or undo | **Transactional agent API.** Reads are free; writes are previewed as diffs, applied at a sync point, journaled and undoable, behind permission scopes |
| G5 | Hot reload patches function bodies only, drops parallelism and can't change component layouts | **Three tiers:** scheduler-aware patching that keeps parallelism, reflection-driven layout migration, and a warm restart that restores a snapshot |
| G6 | Snapshotting means serializing the whole world | **Copy-on-write chunks.** A snapshot costs what changed since the last one, which makes rewind, diffs and replay cheap |
| G7 | Typed queries and tool queries are separate systems | **One query engine.** Rust-typed queries and a string DSL compile to the same cached plan |
| G8 | Parallel scheduling and determinism pull against each other | **Deterministic mode** as a scheduler flag: fixed order, fixed timestep and canonical iteration, for future lockstep or rollback, off by default |
| G9 | LOD sits outside the core: general ECSs leave it to the game, and in Unreal's Mass it is a set of gameplay plugins | **LOD bands in the scheduler.** Chunks are grouped by band, systems declare a tick rate per band, and the scheduler skips chunks that aren't due |
| G10 | Wake-up signals carry no data and can't be scheduled ahead; Mass signals are payload-free | **Signals with payloads and delays** on a timer wheel; entities asleep until signaled cost nothing per frame |

G1, G3, G4, G5, G9 and G10 come from the sources in State of the art and Lessons from Unreal Engine 5's Mass. G2, G6, G7 and G8 describe common practice rather than a documented limit of any one ECS; Unity Entities, for example, already offers enableable components.

## Architecture overview

The world core holds all data. Engine modules run as scheduled systems, and the dev-only agent layer reaches the core through transactions at sync points.

Diagram, "One world core; scheduler and agents reach it through queries and commands" (arrows show who calls whom):

- **Engine modules, written as systems:** game systems (gameplay, physics, UI); Living Minds (NPC minds, dialogue); renderer (reads dirty chunks); networking, later (delta replication). They run as systems on the scheduler.
- **Scheduler:** system graph (access sets, ambiguity check); executor (CPU workers or one WASM thread); GPU nodes (async readback next frame). It reaches the core through queries and commands.
- **World core:** entities (generational and stable ids); chunk storage (16 KB SoA, enable bits, ticks); sparse sets and relations (high-churn data, pair index); query engine (typed and DSL, cached); commands (coalesced at sync points); hooks and observers (reactive queries, messages).
- **Agent layer, dev builds only:** agent API over MCP (transactions, undo); reflection (schema, migrations); hot reload (three tiers); snapshots (copy-on-write, replay). It reaches the core through transactions at sync points.

Nothing touches component memory directly: modules go through queries and commands, and agents through transactions. That single path is what makes change tracking, snapshots and safe agent edits possible.

## Entities and storage

Entities are 64-bit generational handles. Component data lives in fixed 16 KB chunks of struct-of-arrays columns, with sparse sets for high-churn components and enable bits for toggles that shouldn't move data.

**Entity handles**

- **Runtime handle:** 32-bit index plus 32-bit generation, `Copy`. Despawn bumps the generation, so a stale handle is detected instead of aliasing a new entity.
- **Location record:** 8 bytes per live entity (archetype id, chunk, row), giving O(1) lookup from handle to data.
- **Stable id (optional):** a 128-bit id for save files, the network and agent references, with a side map to the runtime handle. Runtime handles stay small; anything that must outlive a session uses the stable id.

**Archetypes and chunks**

- An archetype is the sorted set of component ids (plus fragmenting relation pairs) an entity has. Add and remove transitions between archetypes are cached as graph edges, so each transition is computed once.
- Each archetype stores its entities in fixed 16 KB chunks. A chunk holds an entity array, one 64-byte-aligned column per component, a change tick per column, an enable bitmask per enableable component, and a version number.
- Capacity = (16,384 − header) ÷ (8-byte entity id + component sizes). Example: `Position` (8 B) + `Velocity` (8 B) + `Health` (4 B) with a 64-byte header gives 16,320 ÷ 28 = 582 entities per chunk.
- Chunk size is configurable per platform and is benchmarked in Phase 0.

Why fixed chunks instead of growable tables: addresses stay stable while an archetype grows, parallel work splits cleanly by chunk, and change ticks, copy-on-write snapshots and GPU uploads all work at chunk granularity.

**Other storage classes**

- **Sparse sets** for components added and removed often: a dense array plus a paged sparse index, O(1) add and remove with no archetype move, slower iteration.
- **Enable bits** for components that switch on and off (stunned, visible, selected): toggling flips a bit; queries skip disabled rows.
- **Tags** (zero-sized components) live only in the archetype signature, with no column.
- **Shared components:** one value referenced by many entities, such as a unit type's stats or an NPC class's settings. Values are deduplicated by hash. The const kind also groups entities into chunks by value, so every entity in a chunk shares it and a query reads it once per chunk. Unreal's Mass has shared and const shared fragments.
- **Chunk components:** one value per chunk rather than per entity, such as the chunk's LOD band, bounds or visibility. Systems test them before touching any row. Unreal's Mass uses chunk fragments the same way.
- **Large components** (over 1 KB, proposed) get a lint warning, because they cut chunk capacity; split them into hot and cold parts or store the cold part sparse.

**Adaptive storage (G1)**

- Telemetry counts adds and removes per component per second, relative to its population.
- Past a threshold, the profiler flags the component as a sparse-set candidate; a chunked candidate is flagged when it is iterated far more than it churns.
- Switching happens only at load or hot reload. An agent can propose the change with the measurement attached for you to approve.

## Queries and iteration

One query engine serves Rust code and agents (G7). Typed queries and a string DSL compile to the same plan, and cached queries update their archetype list as new archetypes appear.

```rust
fn movement(mut q: Query<(&mut Position, &Velocity), Without<Frozen>>, time: Res<Time>) {
    q.par_for_each_chunk(|mut chunk| {
        for (pos, vel) in chunk.iter_mut() {
            pos.0 += vel.0 * time.dt;
        }
    });
}
```

The same query as an agent writes it: `Position, Velocity, !Frozen`. The DSL follows flecs' style, including relations: `Position, (ChildOf, $parent), $parent: Ship`.

**Terms:** read, write, optional, with, without, added, changed, enabled, relation pairs with wildcards, and traversal (up to a parent, or cascade in depth order).

**How it runs**

- **Cached queries** keep their list of matching archetypes. A new archetype is tested once against every registered query, with a component-id bitset for fast rejection.
- **Uncached queries** serve one-off lookups, such as an agent's ad-hoc question.
- **Chunk iteration:** the inner loop runs over contiguous columns, so the compiler can vectorize it. Parallel iteration splits work by chunk across workers.
- **Random access:** handle → location record → column row, O(1).
- **Safety:** typed queries are checked at compile time for aliasing; DSL queries are validated against the schema before they run.

## Structural changes and commands

Structural changes never happen mid-iteration. Systems record them in command buffers, per system and per chunk (amended from "per-thread" on Nov 4, `DECISIONS.md`, "ECS executor"), which are merged and applied at sync points, so each entity moves archetypes at most once per batch.

- **Per-chunk buffers** need no locks while systems run, and merge in chunk order, so the result doesn't depend on which worker ran which chunk (amended from "per-worker" on Nov 4).
- **Coalescing:** several adds and removes on the same entity collapse into one final signature and one move, instead of a move per operation.
- **Bulk spawn** writes straight into fresh chunks.
- **Sync points** are inserted by the scheduler only where a later system needs the result of earlier commands.
- **Exclusive access** to the whole world is available at a sync point, for agent transactions and editor tools.

## Change detection, events and observers

Change detection is coarse by default and precise where asked: every chunk column carries a change tick, and components that need per-entity precision opt in.

**Change ticks**

- **Per chunk column (always on):** taking write access to a column marks its tick. A `Changed<T>` query skips every chunk whose tick is older than the system's last run, without looking at a single entity.
- **Per entity (opt-in):** `#[component(track = "entity")]` adds a tick per row, for components where precision matters, such as anything replicated over a network.
- **Why the split:** per-entity ticks on every component cost memory and a write on every mutation. Chunk ticks cost 8 bytes per column per chunk and answer "did anything here change?", which is what renderers, snapshots and most systems ask.

**Hooks, observers and messages**

- **Hooks:** `on_add`, `on_insert`, `on_replace` and `on_remove`, defined on the component and run while commands are applied. Use them for invariants, such as keeping an index current.
- **Observers:** systems triggered by an event, run while commands are applied. Their order is deterministic: registration order plus explicit before and after.
- **Reactive queries:** an observer that fires when an entity starts or stops matching a query, for example "an `Enemy` enters `InRange` of the player". This replaces hand-written added-and-removed bookkeeping.
- **Signals (G10):** wake one entity, now or after a delay, with an optional typed payload: `signal(npc, Wake, after = 5 s, payload)`. Delayed signals sit on a timer wheel, and an entity asleep until signaled costs nothing per frame. Unreal's Mass signals are payload-free, with payloads still under investigation there.
- **Messages:** buffered events for frame-to-frame communication, with explicit readers and a defined lifetime.
- **Removal tracking:** removed components and despawned entities are buffered until every reader has seen them once.

## Relationships and hierarchies

Relationships are first-class (relation, target) pairs (G3): many-to-many, wildcard-queryable, traversable, and non-fragmenting by default, so a thousand different targets don't create a thousand archetypes.

- **Pairs** carry optional data: `(Likes, bob)` can hold a weight; `(Owns, sword)` can hold an acquisition time.
- **Indexed storage (default):** pairs live in a relation index, one per relation, holding source-to-targets and target-to-sources adjacency in sparse form. Adding a pair never moves the entity.
- **Fragmenting storage (opt-in):** the pair joins the archetype signature, so queries over it become plain archetype matches. Use it for hot, stable relations such as a static scene hierarchy.
- **Wildcards:** `(Likes, *)` matches any target and `(*, bob)` any relation, in both typed and DSL queries.
- **Traversal:** `up` reads a component from the nearest ancestor (inheritance); `cascade` iterates in depth order (transform propagation).

| Trait | Effect |
| --- | --- |
| Exclusive | At most one target per entity; adding a new one replaces the old |
| Symmetric | Adding (A, B) also adds (B, A) |
| Transitive | Queries follow chains: if A is in B and B is in C, A matches "in C" |
| Acyclic | Adding a pair that would close a cycle is rejected |
| Cleanup policy | When the target despawns: remove the pair, despawn the source, or fail loudly |

**Built-in relations:**

- `ChildOf`: exclusive, acyclic, fragmenting by default for transform propagation.
- `IsA`: prefabs and inheritance; instances read the prefab's components until they override one.

Game code defines its own, such as `Knows`, `Trusts` and `Owns`. Living Minds relationship slots can become `(Trusts, npc)` pairs with data, without fragmenting anything.

## Scheduling and parallelism

Systems declare their data access; the scheduler builds a conflict graph and runs everything that can safely run in parallel. The same graph runs single-threaded on the web, and GPU work appears as nodes in it.

**Building the graph**

- **Access sets:** read or write per component, resource and relation, or exclusive world access. Conflicts are computed with bitsets.
- **Ordering:** explicit before and after, system sets, and run conditions. Simulation runs on a fixed-timestep schedule; presentation runs on the frame schedule.
- **Phases:** named phases (input, pre-physics, physics, post-physics, presentation, frame end) tie systems to engine subsystems, the way Unreal's Mass ties processors to tick groups. Each phase has its own graph.
- **LOD bands (G9):** every entity sits in a band (High, Medium, Low or Off), recomputed by a shared LOD system from distance, visibility and importance, with a maximum count per band. Each chunk holds one band, so a band change moves the row to a sibling chunk of the same archetype. Systems declare a tick rate per band, such as 30 Hz near and 1 Hz far, and the scheduler skips whole chunks that aren't due. Living Minds' Near, Mid and Far tiers become bands.
- **Ambiguity detection:** two conflicting systems with no order between them are reported, naming both systems and the data they fight over. In strict mode this is a build error. Agents writing systems get a precise, fixable message instead of a heisenbug.

**Running it**

- **Executor:** a work-stealing pool with one worker per core, plus chunk-level parallelism inside a system (`par_for_each_chunk`).
- **GPU nodes:** a system can declare GPU work. The scheduler submits it after the frame's render passes, within a per-frame GPU budget, and delivers results as a message the next frame, so nothing stalls. This is how Living Minds runs its `think` and `speak` batches when the device benchmark picks the GPU.
- **Web:** with cross-origin isolation, workers run on threads; without it, a single-threaded executor runs the same graph in the same order.
- **Profiling:** per-system timings, chunk counts and command volumes feed the profiler and the agent API.

**Deterministic mode (G8)**

A scheduler flag, off by default, for future lockstep or rollback multiplayer:

- Fixed timestep and a fixed topological order.
- Canonical iteration order: chunks in creation order, rows in deterministic order (swap-remove, amended from "insertion order" on Nov 4, `DECISIONS.md`, "ECS row order").
- Commands applied sorted by system order, then entity.
- No reliance on hash-map iteration order anywhere in the core.

The determinism guarantee holds for the same binary on the same platform; floating-point results can differ across CPU architectures and compilers.

## Reflection, schema and serialization

Every component and resource derives a schema at compile time: field names, types, units, ranges, docs and editor hints, plus a version and its migrations. Tools and agents read and write data safely without bespoke code per type.

```rust
/// Hit points; the entity despawns at zero.
#[derive(Component, Reflect)]
#[component(version = 2, storage = "auto")]
struct Health {
    #[schema(range = 0..=1000, unit = "hp")]
    current: u16,
    max: u16,
}
```

- **Stable type ids:** a hash of the type path plus its version, identical across builds. Snapshots, saves and hot reload depend on it.
- **Migrations:** a registered function turns version 1 data into version 2. It runs on load and on hot reload.
- **Two formats:** a columnar binary format, written a chunk at a time, for snapshots and saves; JSON for the agent API and the editor.
- **JSON Schema export:** agents validate a write against the schema before sending it, so bad writes fail before they reach the world.
- **Doc comments become schema docs**, so an agent asking about `Health` reads the same sentence a programmer does.
- **Entity templates from traits:** a trait bundles components, default values and the systems that act on them, such as `Avoidance` or `Talks`. A template lists traits and can inherit from a parent, as Unreal's MassEntityConfig assets do. Templates are reflected data, so agents can read, diff and propose them, and each compiles to its archetype once so bulk spawns write straight into chunks.
- **Opaque components** (no `Reflect`) are allowed but invisible to agents and snapshots; a lint flags them.

## Agent API: live inspect and edit

Dev builds expose the running world to coding agents through an MCP server (G4). Agents query, inspect, diff and profile freely; every write is a transaction that previews its diff, applies at a sync point, and can be undone.

| Operation | What it does | Permission |
| --- | --- | --- |
| `schema.list`, `schema.get` | Component, resource, relation and system schemas | Read |
| `world.query` | Run a DSL query, with paging and field projection | Read |
| `entity.get` | All components and relationships of one entity | Read |
| `world.watch` | Stream changes for a query, driven by change ticks | Read |
| `systems.graph` | Schedule graph, access sets, ambiguities and timings | Read |
| `profile.capture` | Frame timings, chunk occupancy, churn statistics | Read |
| `snapshot.take`, `snapshot.diff` | Capture the world; diff two snapshots | Read |
| `tx.preview` | Dry-run a batch of edits and return the diff | Read |
| `tx.commit` | Apply the batch at the next sync point, journaled | Write, needs your approval |
| `tx.undo` | Revert the last committed transaction | Write |
| `time.pause`, `time.step` | Pause, or advance one fixed update | Control |

**Safety model**

- **Dev builds only:** the server is compiled out of release builds.
- **Loopback only by default**, with a token generated per session.
- **Scopes:** read, write and control. Writes need your approval, per transaction or as a standing allow for the session.
- **Journal:** every committed write records who sent it, what it changed and the diff, which powers undo and an audit trail.
- **Budgets:** agent requests are served at sync points within a per-frame time budget, with size limits, so a runaway agent can't stall the game.

Compared with today's tools: the Bevy Remote Protocol covers reads and writes over JSON-RPC but mentions no authentication and has no transactions or undo, and a community [MCP bridge](https://docs.rs/crate/bevy_brp_mcp/0.22.3) already connects it to agents. Flecs Explorer serves a local REST interface for monitoring. This API is built for agents from the start: transactional, permissioned and reversible.

## Hot reload

Hot reload has three tiers so something always works (G5): patch system code in place, migrate changed component layouts through reflection, and fall back to a warm restart that restores a snapshot.

| Tier | What changes | How | Limits |
| --- | --- | --- | --- |
| 1. Code patch | System and observer bodies | Binary patching in the style of Dioxus' subsecond. The scheduler re-registers the patched function with its original access set, so it keeps running in parallel | A changed signature rebuilds the schedule. If the patcher, like today's Bevy crate, patches only the top binary, engine-crate edits fall to tier 3 |
| 2. Layout migration | Component and resource fields added, removed, renamed or retyped | Snapshot the affected columns through reflection, reload the code, map fields by name with defaults or a registered migration, rebuild those chunks | Needs `Reflect` on those types; an ambiguous retype needs a written migration |
| 3. Warm restart | Anything else, such as big refactors or new crates | Take a snapshot, restart the process, restore the snapshot, camera and editor state | Target under 2 s for a 100K-entity world, measured in Phase 5 |

- **Data hot reload** (assets, configs, schemas, Living Minds data files) is always on and needs no code reload.
- **Platforms:** code hot reload is a desktop development feature. Handheld and web builds use tier 3, or data hot reload only.
- **The gap closed:** today's Bevy hot-patching crate runs patched systems exclusively, not in parallel, and does not support changing component field types. Tiers 1 and 2 address both.

## Snapshots, replay and multiplayer readiness

Chunks are copy-on-write, so a snapshot costs time proportional to what changed, not to the size of the world (G6). That makes frequent snapshots, diffs, rewind and future netcode cheap.

**Snapshots**

- **Copy-on-write:** a snapshot keeps references to the current version of every chunk. The next write to a chunk copies its 16 KB once; untouched chunks are shared.
- **Incremental:** a delta is the set of chunks whose version changed since the base snapshot. Sparse sets and the relation index are versioned the same way, by page.
- **Formats:** in memory (instant), columnar binary on disk (saves and bug reports), and JSON diffs for agents.
- **Rewind in dev builds:** a ring buffer of recent snapshots lets you scrub back the last few seconds. Its memory cost is only the chunks that changed.

**Replay**

A replay is a snapshot plus the recorded inputs and entropy draws that followed it, using the developer-only capture from the Living Minds spec. Shipped builds cannot record, so the Living Minds rule that shipped runs are not reproducible still holds.

**Multiplayer readiness (E4)**

What exists from day one, because snapshots and agents need it anyway:

- Stable ids that can double as network ids.
- Change ticks for delta replication, with per-entity ticks opt-in on replicated components.
- Deterministic mode in the scheduler, for lockstep or rollback.

What waits until you decide: replication, prediction, interest management and transport. When it comes, per-client relevancy and update rate can reuse the LOD bands, as Unreal's Mass replication LOD does.

One constraint to know now: Living Minds NPCs are deliberately non-deterministic. In multiplayer they would run on the server or host and replicate to clients; rollback would apply only to deterministic gameplay entities.

## Engine integration

The renderer, the GPU and the Living Minds module all read the world through change ticks, so each touches only the chunks that changed.

**Rendering**

- **Dirty-chunk extraction:** each frame, the renderer reads only chunks of render-relevant components whose tick moved, and writes them into instance buffers. A static scene costs nearly nothing to extract.
- **Stable buffer ranges:** because chunk addresses are stable, each chunk maps to a fixed range of a GPU buffer, so an upload is one contiguous copy.
- **Representation by LOD band:** High draws the full sprite or model with animation, Medium a cheaper version, Low an instanced batch, and Off nothing. Switching is a band change, and renderer resources are pooled. This follows Unreal's Mass Representation, which switches between high- and low-resolution actors, instanced static meshes and no representation.

**GPU-resident columns (opt-in)**

- A column can mirror into a GPU buffer, uploaded by dirty range.
- Compute systems, such as particles or global-illumination probes, can write on the GPU and read back asynchronously through GPU nodes in the schedule.
- If the renderer uses wgpu, the ECS uses the renderer's own device and queue, as the Living Minds spec already requires.

**Living Minds**

- Its components (`Mind`, `Reservoir`, `KnownEntities`, `Episodes` and the rest) are ordinary components, and its nine systems are ordinary scheduled systems.
- **Split the 3.8 KB mind.** Whole, it would fit only about 4 per 16 KB chunk. The hot part (drives, moods, traits and the latent state, about 640 B) stays in chunks, about 25 per chunk; the cold part (place feelings, reservoir weights, episodes) goes sparse.
- **Tiers are LOD bands.** Near, Mid and Far map to the High, Medium and Low bands, so the scheduler runs them at their rates. Because each chunk holds one band, a tier's hot columns gather into one contiguous tensor per tick.
- **Sleeping minds:** an NPC far from the player can sleep until a signal wakes it, such as arriving gossip or a scheduled impulse.
- **Relationships:** the 32 relationship slots can become `(Trusts, npc)` pairs with data in the relation index.
- **`WorldHost`:** the engine implements the Living Minds `WorldHost` trait on top of ECS queries.

## Performance targets and benchmark plan

Scale is unknown (E3), so targets are relative to the best existing ECS on the same machine, measured at 10K, 100K and 1M entities on every platform. Each benchmark report states where the design stops scaling.

| Scenario | What it stresses | Proposed target |
| --- | --- | --- |
| Simple insert | Spawning entities with a few components | Match or beat bevy\_ecs on the same machine |
| Simple iteration | Read and write two components | Match or beat bevy\_ecs |
| Fragmented iteration | Many archetypes, few entities each | Match or beat bevy\_ecs |
| Add and remove | Structural churn | Beat bevy\_ecs on table-stored components, thanks to enable bits and coalescing |
| Scheduling overhead | Hundreds of small systems per frame | Match or beat bevy\_ecs |
| Relation-heavy | 100K entities with 10 pairs each, wildcard queries | Within 10% of flecs, through its Rust bindings |
| Snapshot | Snapshot cost with 1% of chunks changed | Grows with changed chunks, not entity count |
| Agent query | A DSL query over 100K entities | Fits inside the agent's per-frame budget |
| Warm restart | Snapshot, restart, restore at 100K entities | Under 2 s on desktop |

- **No scenario may be more than 10% slower than bevy\_ecs**, even where it isn't the target.
- **Absolute budget:** ECS overhead (scheduler, commands, change detection) of 0.5 ms or less per frame at 100K entities on desktop, proposed.
- **Comparison set:** bevy\_ecs, hecs and flecs through its Rust bindings ([flecs\_ecs](https://docs.rs/crate/flecs_ecs/0.2.0/source/tests/docs/relationships.rs)), run on the same hardware.
- **Platforms:** desktop, Steam Deck-class handheld and WASM, both single-threaded and threaded.
- **CI gate:** any change that slows a scenario by more than 5% fails until justified.
- **Realistic scenes too:** a Living Minds village and a particle-heavy action scene, so wins on micro-benchmarks have to show up in a game.

## Migration from the current ECS

The new ECS is built and proven on its own first, then the engine is ported module by module, and the old ECS is deleted once nothing references it (E1). I haven't seen the current code, so step 1 is an inventory.

1. **Inventory.** The agent lists every component, system, query pattern and engine module that touches the current ECS, and how each is used.
2. **Map.** Each item gets its new-ECS equivalent: reflected component definitions, systems with declared access, and relations where the old code used entity references.
3. **Port in dependency order:** transforms and hierarchy, then rendering extraction, physics, gameplay, and finally tools and editor.
4. **Parity tests per module:** the same scene and inputs, run on both, must give the same results within tolerance, using deterministic mode on the new side.
5. **Convert data.** A one-time converter rewrites saved scenes and prefabs into the new format.
6. **Delete the old ECS.** CI then forbids importing it.

No long-lived dual-running bridge: syncing two worlds every frame costs more than porting. A short-lived, read-only bridge is allowed only if a module can't be ported in one step.

## Build order with QA showcases

The core is built and proven before any feature that depends on it, and the engine is ported only once the new ECS has passed its own gates.

Diagram, "Each phase ends at a gate, a showcase demo and your sign-off" (in sequence, not drawn to time):

| Phase | Builds | Gate |
| --- | --- | --- |
| 0 · Core storage | Chunks, sparse sets, enable bits, shared and chunk components; command buffers with coalescing; Miri and fuzz tests | Insert, iterate, add/remove within targets vs bevy_ecs |
| 1 · Queries and scheduler | Typed and DSL queries, query cache, parallel executor; LOD bands, phases, deterministic mode, WASM executor | Scales with cores; repeat runs match in deterministic mode |
| 2 · Change detection and relationships | Change ticks, observers, reactive queries, signals; relation pairs, traits, traversal, ChildOf and IsA | Relation-heavy benchmark within 10% of flecs; cleanup correct |
| 3 · Reflection and snapshots | Schema derive, migrations, formats, trait templates; copy-on-write snapshots, diffs, rewind buffer | Snapshot cost tracks changed chunks; saves round-trip |
| 4 · Agent API | MCP server, query and inspect operations, watch; transactions, dry-run diffs, undo journal, scopes | Agent finishes scripted tasks with no frame over budget |
| 5 · Hot reload | Tier 1 code patching that keeps parallel access; tier 2 layout migration, tier 3 warm restart | Data survives every tier; warm restart under 2 s at 100K |
| 6 · Engine port | Inventory, then port modules in dependency order; renderer dirty extraction, Living Minds hosting | Engine runs on the new ECS; old ECS deleted |
| 7 · Scale and platform proof | 10K, 100K and 1M benchmark tiers on every platform; realistic scenes; limits written into the report | Targets met or limits stated; you sign off |

**End-of-phase protocol for the agent** (the same one the Living Minds spec uses):

1. Run the phase's automated checks. All must pass.
2. Build and run the phase's showcase scene and record it, with the profiler overlay on. Deterministic mode means most ECS demos can be replayed exactly; scenes with Living Minds NPCs need at least 3 recorded runs instead.
3. Write a QA report: what was built, each check and its result, links to the recordings, known issues, and any gate criterion not met.
4. Stop and wait for your sign-off. The next phase does not start until you approve.
5. If you reject it, fix the issues and repeat from step 1.

| Phase | Showcase demo | Automated checks |
| --- | --- | --- |
| 0 · Core storage | **Swarm.** 100K entities spawn, move and despawn on screen, with live chunk-occupancy and frame-time overlays. | Benchmark scenarios against bevy\_ecs; Miri clean; fuzzed command sequences pass |
| 1 · Queries and scheduler | **Same frame twice.** The schedule graph drawn with its parallel lanes; deterministic mode run twice gives identical world hashes; the same scene runs in a browser; a 100K crowd shifts LOD bands as the camera moves, with per-band tick rates on screen. | Speedup as cores increase; seeded conflicts caught by ambiguity detection; repeat-run determinism test; per-band tick rates honored |
| 2 · Change detection and relationships | **Family tree.** A hierarchy and a many-to-many social web; despawning a parent shows each cleanup policy; a reactive query fires as entities come into range; sleeping entities wake on delayed signals. | Relation-heavy benchmark; cleanup-policy tests; observer-ordering tests |
| 3 · Reflection and snapshots | **Rewind.** Scrub the last seconds of a busy scene backward and forward, then diff two snapshots and spawn 10K entities from a trait template. | Snapshot cost against fraction changed; save round-trip; migration tests |
| 4 · Agent API | **Agent at the wheel.** A coding agent finds entities by query, previews an edit, commits it with your approval and undoes it, while the frame rate holds. | Scripted agent task suite; per-frame budget logs; permission tests |
| 5 · Hot reload | **Change the game while it runs.** Edit a system, add a field to a component, then force a warm restart, without losing the scene. | Data preserved at each tier; timing at each tier |
| 6 · Engine port | **Old scenes, new engine.** Existing engine scenes on the new ECS, shown beside recordings from the old one. | Parity tests per module; CI blocks imports of the old ECS |
| 7 · Scale and platform proof | **Every target, every tier.** The benchmark scenes at 10K, 100K and 1M entities on desktop, handheld and web, plus the limits report. | Full benchmark suite and regression gate |

## Risks and open questions

The largest risk is scope: an ECS with all of these features is a major subsystem, so it ships in gated phases and each must pass before the next starts.

| Risk | Mitigation |
| --- | --- |
| Scope grows faster than it ships | Eight gated phases; each ends with a showcase and your sign-off |
| Memory-safety bugs in the unsafe storage core (type-erased columns, raw chunk memory) | Miri on the core test suite, fuzzed command sequences, and loom tests for the executor and command buffers |
| An adaptive storage switch corrupts data | Switch only at load or hot reload, with round-trip invariant tests on every switch |
| Code hot reload breaks across platforms and toolchains | Tier 3 warm restart always works; tiers 1 and 2 are development conveniences |
| A runaway or mistaken agent damages a session | Dev builds only, loopback, scopes, your approval for writes, budgets, and undo |
| Benchmarks reward micro-wins that games never see | Realistic scenes in the suite, and a 10% floor on every scenario |
| Non-fragmenting relations slow some queries | Per-relation opt-in to fragmenting storage; a relation-heavy benchmark |
| Deterministic mode decays while unused | CI runs a repeat-run determinism test on every change |

Open questions for you:

- [ ] Can I read the current ECS code? Share the repo name; it sets the migration inventory.
- [ ] Is there an editor UI where write approvals should appear, or should they go through the agent's chat?
- [ ] Does the engine already have a job system or thread pool, or should the ECS own it?
- [ ] What frame rate does each platform target: 60, 120, or other?
- [ ] Which Rust edition and minimum Rust version, and what policy on `unsafe`?
- [ ] Must save files load across engine versions? It sets how strict migrations must be.
- [ ] Which hot-reload tier matters most to you first?

## Sources

- [bevy\_ecs 0.19.0](https://docs.rs/crate/bevy_ecs/0.19.0), docs.rs
- [Bevy migration guide 0.15 to 0.16](https://bevy.org/learn/migration-guides/0-15-to-0-16/), bevy.org
- [bevy\_remote](https://docs.rs/crate/bevy_remote/latest), docs.rs
- [bevy\_brp\_mcp](https://docs.rs/crate/bevy_brp_mcp/0.22.3), docs.rs
- [bevy\_hotpatching\_experiments README](https://docs.rs/crate/bevy_hotpatching_experiments/latest/source/readme.md), docs.rs
- [Flecs relationship pairs](https://deepwiki.com/SanderMertens/flecs/4.1-relationship-pairs), DeepWiki
- [Flecs Explorer](https://github.com/flecs-hub/explorer), GitHub
- [flecs\_ecs Rust bindings](https://docs.rs/crate/flecs_ecs/0.2.0/source/tests/docs/relationships.rs), docs.rs
- [EnTT](https://github.com/skypjack/EnTT), GitHub
- [Unity Entities: EntityArchetype.ChunkCapacity](https://docs.unity3d.com/Packages/com.unity.entities@1.3/api/Unity.Entities.EntityArchetype.ChunkCapacity.html), Unity docs
- [Mass Entity basic concepts](https://dev.epicgames.com/documentation/unreal-engine/overview-of-mass-entity-in-unreal-engine), Epic Games
- [Mass Gameplay overview](https://dev.epicgames.com/documentation/en-us/unreal-engine/overview-of-mass-gameplay-in-unreal-engine), Epic Games
- [FMassProcessingPhaseManager](https://dev.epicgames.com/documentation/unreal-engine/API/Runtime/MassEntity/FMassProcessingPhaseManager), Epic Games API docs
- [FRelationTypeTraits](https://dev.epicgames.com/documentation/en-us/unreal-engine/API/Runtime/MassEntity/FRelationTypeTraits), Epic Games API docs
- [Mass Entity data types](https://x157.github.io/UE5/Mass/DataTypes), X157 Dev Notes
- [Mass(Entity) roadmap/vision thread](https://forums.unrealengine.com/t/mass-entity-roadmap-vision-and-more-questions/2527030/3), Epic Developer Community Forums, April 2025
