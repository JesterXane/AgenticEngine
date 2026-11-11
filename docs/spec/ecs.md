# ECS (`engine/ecs`, crate `engine-ecs`)

The engine's entity system, from the owner's plan (`docs/design/ecs.md`). **Decided** Nov 4 (`DECISIONS.md`, the "ECS" rows). Built in eight phases on branch `ecs`; this file says what exists so far. Anything labeled "my judgment" is an implementation choice the plan leaves open.

**Crate rules:** no window or GPU code. `unsafe` is denied across the crate and allowed only in the modules listed in `tests/unsafe_policy.rs`, each block with a SAFETY comment above it.

## Entities (`entity`, Phase 0 step 1)

- **`Entity`:** a `Copy` 64-bit handle, a 32-bit slot index plus a 32-bit generation. `to_bits` and `from_bits` convert it to one number (index low, generation high). Handles sort by index, then generation, which is the order commands are applied in deterministic mode.
- **`Location`:** the 8-byte record of an entity's archetype, chunk and row, packed as 20, 28 and 16 bits (my judgment). So one world holds at most 2^20 − 1 archetypes, each with at most 2^28 chunks of at most 2^16 rows. `Location::new` panics past those limits. `Location::UNPLACED` is the location of a handle with no row yet.
- **`Entities`:** the slots' generations, their locations and the free list.
    - `alloc` returns a new handle, reusing the most recently freed slot first (a stack, as `engine_core::world` does).
    - `free` bumps the slot's generation. A freed or stale handle then reads as gone, even after its slot is reused, and freeing it again does nothing.
    - `contains`, `location` and `set_location` take handles. `location` returns `None` for a stale handle, and `set_location` panics on one.
    - A slot whose generation reaches `u32::MAX` is retired rather than wrapped, so a new handle never equals an old one (my judgment, kept from `engine_core::world`).

Tests: `tests/entity.rs`, `tests/unsafe_policy.rs`.

## Components (`component`, `bundle`, Phase 0 step 2)

- **`Component`:** `impl Component for T {}` on any `Send + Sync + 'static` type. The derive comes with Phase 3.
- **Tags:** a zero-sized component is a tag, in its archetype's signature with no column. `get` reads it back; `get_mut` returns `None`. A zero-sized type that needs dropping is refused, since it has no storage to drop.
- **`Components`:** gives each type a `ComponentId`, in registration order, per world. `World::register` adds one ahead of its first use and returns an error if it can never be stored; `spawn` registers too, but panics on that error.
- **Size rules:** a component over 1,024 bytes adds a line to `World::lints()` (the plan's proposal, confirmed Nov 4). One too big for a single row in a chunk is `EcsError::ComponentTooLarge`. Components that fit alone but not together panic when their archetype is first made.
- **`Bundle`:** what `spawn` takes: one component, `()`, or a tuple of up to 12. Naming a component twice panics. Each bundle type's archetype and column plan is computed once.

## Chunks (`storage`, `archetype`, Phase 0 step 2)

- **`storage`** is the only module that may hold `unsafe`. Everything it exports is safe to call and checks what it must: a column read checks the type, a new row joins its chunk only once every column is written, and a visit naming a column twice panics. `cargo xtask miri-ecs` runs the crate's tests under Miri on `nightly-2026-11-01`, at the end of each phase and in the full suite.
- **Layout of a block** (`ChunkLayout`): a 64-byte header, one 8-byte change tick per column (zero until Phase 2 uses them), the entity array, then each column on a 64-byte boundary, or its type's alignment if larger. An archetype has at most 128 columns (my judgment).
- **Capacity** is the most rows that fit, found by placing the columns. The plan's formula, (16,384 − 64) ÷ (8 + sizes), leaves out ticks and padding, so it is an upper limit: its 582-row example really holds fewer (`tests/chunk_layout.rs` checks the range).
- **Chunk size:** `WorldConfig::chunk_bytes`, default 16,384. A power of two from 4 KiB to 256 KiB (my judgment: this keeps every row number inside a `Location`). `World::with_config` refuses anything else. Step 8 measures the choice.
- **Rows:** `0..len` are live. Despawn uses swap-remove, so the last row fills the gap (`DECISIONS.md`, "ECS row order"). The swap happens first and the length drops before any value is dropped, so a panicking `Drop` leaks instead of dropping twice.
- **`Archetype`:** one exact set of components and its chunks, in creation order. New rows fill the newest chunk with room. A chunk that empties stays attached, ready to fill again (my judgment: freeing it would cost an allocation on the next spawn).

## World (`world`, Phase 0 step 2)

- `spawn`, `despawn`, `contains`, `len`, `location`, `get` and `get_mut`. A stale handle reads as gone everywhere, and `despawn` on one returns false.
- `chunk_stats()` lists each chunk's fill, for overlays and tests.

Tests: `tests/chunk_layout.rs`, `tests/world.rs`.

## Moves (Phase 0 step 3)

- **`insert(entity, value)`** moves the row to the archetype with that component. If the entity already has it, the value is replaced in place and nothing moves. A stale handle returns false and drops `value`.
- **`remove::<T>(entity)`** moves the row to the archetype without it and returns the value, or `None` if the handle is stale or the entity has none.
- **Edges:** each archetype records the archetype reached by adding or removing each component, indexed directly by component id. A transition and its reverse are worked out once (`transitions_computed()`). Reaching one component set by different routes gives the same archetype.
- **Order inside a move** (`Chunk::move_row`): copy shared columns to a new row in the target chunk, write the new value, make that row live, then swap the old row out of its chunk. Values the target has no column for stay just past the old chunk's length in a `Doomed`, dropped only after the world has updated every location, so a panicking `Drop` can't leave a location wrong.
- **Where it can't be tested yet:** with one component per call, no move drops a value during the move. Coalesced commands (step 7) will, and step 7 tests a panicking `Drop` there.

Tests: `tests/moves.rs`.

## Enable bits (Phase 0 step 4)

- **`Component::ENABLEABLE`** (default false) gives the component one bit per row in every chunk of its archetypes, tags included, since the plan's own examples (stunned, visible, selected) are mostly tags.
- **`set_enabled::<T>(entity, on)`** flips the bit. The row doesn't move, no transition is worked out and the value stays. A stale handle or a missing component returns false. A `T` not marked `ENABLEABLE` panics.
- **`is_enabled::<T>(entity)`** returns `None` if the handle is stale or the entity has none, and `Some(true)` for a component not marked `ENABLEABLE`.
- **New values start on.** A row keeps its bits when swap-remove moves it and when it moves between archetypes that both have the component.
- **`get` ignores the bit** and reads the value whether on or off (my judgment: the bit is for queries to skip rows, and the data stays there).
- **Queries skip a row whose component is off** (see Queries below), and `Has<T>` and `Disabled<T>` ask about the bit directly.
- **Cost:** each enableable component takes `ceil(rows / 64)` 8-byte words per chunk, which comes out of row capacity.

## Chunk components (Phase 0 step 4)

- **`ChunkComponent`:** `impl ChunkComponent for T {}` on a `Default + Send + Sync + 'static` type. Every new chunk starts with `T::default()`.
- **Asking for one:** include `PerChunk::<T>::new()` in a bundle. It is part of the archetype's signature but has no column. A type can be both a row component and a chunk component, and the two are separate.
- **Reading:** `chunk_component::<T>(entity)`, `chunk_component_mut::<T>(entity)`, and in a query's chunk view `per_chunk::<T>()` and `per_chunk_mut::<T>()`, which let a system test the value before touching any row.
- **Lifetime:** the value stays with its chunk. A row moving away leaves it behind, and the row's new chunk has its own. A chunk that empties keeps its value until it fills again (my judgment, following the rule that an emptied chunk stays attached). Dropped when the chunk is destroyed.
- **Refused:** a zero-sized chunk component, which would hold nothing (`EcsError::ZeroSizedChunkComponent`).

Tests: `tests/enable.rs`.

## Shared components (`shared`, Phase 0 step 5)

**Decided** Nov 4 (`DECISIONS.md`, "ECS shared components").

- **`SharedComponent`:** `impl SharedComponent for T {}` on an `Eq + Hash + Send + Sync + 'static` type.
- **`Shared::new(value)`** in a bundle gives an entity a shared value. Each row holds a 4-byte reference in a column, and equal values handed in are stored once.
- **Reading and changing:**
    - `shared::<T>(entity)` reads the value.
    - `update_shared::<T>(entity, |value| ...)` edits it for everyone sharing it. If that makes it equal another value, the two stay separate and can diverge again. New values are matched against the edited contents.
    - `set_shared(entity, value)` repoints only that entity, or gives it a shared value if it had none. Repointing moves nothing.
    - `remove_shared::<T>(entity)` takes the reference off, moving the row.
- **Lifetime:** values stay until the world drops, even with no entity using them. `shared_value_count::<T>()` makes growth visible, and past 1,024 distinct values of one type `lints()` warns once.

## Const-shared components (Phase 0 step 5)

- **`ConstShared::new(value)`** in a bundle also groups chunks by the value: every row in a chunk has it, so the value costs no column and a visit reads it once per chunk.
- **Groups:** an archetype's chunks are divided into groups, each with a key listing its const-shared values. Group 0, with the empty key, is the only group of an ungrouped archetype. Each group fills its own chunks, and a gap in one group's chunk is refilled only by that group's rows. Phase 1's LOD bands can use the same grouping.
- **Reading and changing:**
    - `const_shared::<T>(entity)` reads the value.
    - In a query's chunk view, `const_shared::<T>()` gives the value once per chunk.
    - `set_const_shared(entity, value)` moves the row to a chunk of rows with the same values, in the same archetype if it already has the component. Setting the value it already has moves nothing.
    - `remove_const_shared::<T>(entity)` takes it off, moving the row.
- **Moves keep it:** a row moving to another archetype joins the group with the values it keeps. Several const kinds group by all their values together.
- **Separate from `Shared`:** const values have their own store, so editing an equal `Shared` value can't change them (`const_value_count::<T>()`). A type can be used both ways at once.
- **Cost:** each distinct value holds at least one chunk per archetype using it, and these stay until the world drops, so a game minting new const values keeps growing.

Tests: `tests/shared.rs`.

## Sparse sets (`sparse`, Phase 0 step 6)

- **`Component::STORAGE`:** `Storage::Chunked` (the default) or `Storage::Sparse`, which suits a component added and removed often.
- **How it's stored:** a dense array of values and entities, plus an index from entity slot to dense position in pages of 4,096 slots (my judgment), so a set touching few slots allocates few pages. No `unsafe`.
- **Same calls:** `spawn`, `insert`, `remove`, `get`, `get_mut` and `despawn` all work with no change at the call site. A sparse component stays out of the archetype's signature, so adding or removing it never moves the row and never works out a transition.
- **Limits lifted:** a sparse component has no size limit and no over-1 KB lint, since moving the cold part to sparse is the lint's own advice.
- **Visiting:** `for_each_sparse::<T>(|entity, value| ...)` goes through the dense array, in deterministic order. It isn't insertion order, since removal is by swap-remove. `sparse_len::<T>()` counts them. Queries join sparse components with chunks, which is slower per row, so this visit suits a component few entities have.
- **Refused:** sparse and `ENABLEABLE` together (`EcsError::SparseEnableable`), since enable bits live in chunks. `is_enabled` is always `Some(true)` for a sparse value that exists.
- **Cost:** every despawn checks every sparse type, so a despawn grows with how many sparse types exist.

Tests: `tests/sparse.rs`.

## Commands (`commands`, Phase 0 step 7)

**Decided** Nov 4 (`DECISIONS.md`, "ECS buffered spawn").

- **`CommandBuffer`:** records `spawn`, `insert` (a value, `Shared`, `ConstShared` or `PerChunk`), `remove`, `remove_shared`, `remove_const_shared`, `remove_per_chunk` and `despawn`. It is `Send`, and each worker can hold its own with no locks.
- **`Pending`:** what `spawn` returns, usable as a target in that buffer only; another buffer panics. `world.apply(&mut buffer)` returns an `Applied`, and `applied.entity(pending)` gives the real `Entity`, or `None` if the same buffers also despawned it.
- **Coalescing:** every command for a target folds into its final state, so an entity moves at most once (`row_moves()` counts moves).
    - A later change to a component replaces an earlier one, and the earlier value is dropped.
    - Changes that cancel out move nothing.
    - A despawn wins over every other command for that target, before or after.
    - A new entity is placed once, directly in its final archetype.
- **Order:** targets apply in the order they were first named, and entities are numbered in the order they were recorded. `apply_all(&mut [&mut a, &mut b])` treats several buffers as one, in the order given. Deterministic mode's "sorted by system order, then entity" arrives with Phase 1's scheduler.
- **A stale handle** in a command does nothing, and its value is dropped.
- **Values** are boxed per command (my judgment: safe and simple until step 8's benchmarks say otherwise).

## Bulk spawn and churn (Phase 0 step 7)

- **`spawn_batch(iterator)`** makes many entities of one bundle type, looking its plan up once. Chunks fill in order.
- **`churn::<T>()`** counts a component's adds and removes on entities that already existed, including through commands and for sparse components. Spawning, despawning and replacing a value don't count (my judgment: only these cost a chunked component a move). Rates and sparse recommendations come with Phase 1's profiler.

## Seeded fuzzing (Phase 0 step 7)

`tests/fuzz_commands.rs` drives a world with PCG32-chosen spawns, despawns, moves, toggles, sparse and shared changes and command bursts, checking every entity against a plain model every 50 steps, along with a live-value count that catches a value dropped twice or never. It runs 24 seeds of 6,000 steps natively and on Wasm, and 3 seeds of 300 steps under Miri. A failure names its seed and step, so it replays exactly. A second test checks that one seed gives one layout.

Tests: `tests/commands.rs`, `tests/fuzz_commands.rs`.

## Benchmarks (`benches/ecs-compare`, Phase 0 step 8)

**Decided** Nov 4 (`DECISIONS.md`, "ECS benchmarks").

- **`cargo xtask bench-ecs`** times `engine-ecs` against `bevy_ecs =0.20.1` and `hecs =0.11.2` on the same machine. The crate is its own workspace, listed under `exclude`, so those libraries never reach a game or the full suite. Flags: `--rounds <n>` (default 101), `--save`, `--check`, `--device <name>`, `--chunks`.
- **Method:** each round times every ECS once, starting from a different one each round. Iteration gets an untimed warm pass. Commands run a warm-up cycle first, so buffers have the capacity a game's would by its second frame. A scenario's ratio to `bevy_ecs` is the median of each round's own ratio, so a slow stretch of the machine hits both sides. The target compares that ratio.
- **Targets:** "Match" passes at 1.10x or below, reading the plan's "match or beat" together with its 10% floor (my reading). "Beat" passes below 1.00x. The add-and-remove target is split in three: plain add and remove must match, while enable bits and coalesced commands must beat, since those are what the plan credits.
- **Clock resolution:** Windows' clock ticks every 100 ns, and a 520-row pass took only 400 to 500 ns, so iteration samples repeat passes until they touch at least 100,000 rows (`passes_for`).
- **Baselines:** `--save` writes `benches/ecs-compare/baselines/<device>.txt`, and `--check` fails a scenario more than 5% slower than it. Timings on one laptop vary, so run it at phase gates, not on every commit. **Known limit (Nov 4):** `fragmented` ranged from 0.525 to 0.802 ns between process runs on one machine while `bevy_ecs` held at about 1.64, so the 5% check tripped on it in 2 of 4 runs even though the scenario stayed at 0.32 to 0.47x `bevy_ecs`. The cause is not confirmed (a guess: where each run's allocator places the 26 small chunks). The owner chose to report it without failing until Phase 1 (`DECISIONS.md`, "ECS Gate 0").
- **What the numbers don't yet show:** `bevy_ecs` keeps change-detection ticks on `&mut` access and this ECS doesn't until Phase 2, so the iterate and add-remove leads will narrow. The comparison is on one Windows laptop, single-threaded, with other work on the machine.

## Speed work the benchmarks led to (Phase 0 step 8)

Measured rather than assumed. A first run missed four scenarios, with commands at 5.25x.

- **`#[inline]`** on small hot functions, so a game calling them from another crate needn't turn on link-time optimization. This sped up nearly every scenario.
- **`fast_hash`:** a multiply-and-rotate hash for internal lookups by small keys, in place of the default hash.
- **Commands hold no boxes:** one boxed value cost 68 ns here, so values wait in one `Vec` per value type inside the buffer.
- **Fold tables:** a flat per-slot table replaces hashing for existing entities, kept in the world so a frame reuses the last one's capacity. The last transition worked out is cached, since a run of entities usually changes the same way.
- **Moves:** one walk pairs the two sorted column lists, and only values that must survive are swapped.
- **Bulk spawn** fills one chunk at a time.

Tests: `benches/ecs-compare/src/lib.rs` (medians, targets, paired ratios, baselines), `tests/fast_hash.rs`.

## Swarm (`examples/ecs-swarm`, Phase 0 step 9)

Phase 0's showcase: 100,000 entities spawn, move and despawn on screen, with chunk occupancy and frame times beside them. Run it with `cargo run -p ecs-swarm --bin ecs-swarm-window --release`; Space pauses. `--bin ecs-swarm-shots` writes a still per stage.

- **Script:** spawn to 100,000 in about 100 steps, hold, drain to 30,000, stay low, regrow, then repeat from the drain. Regrowing reuses the chunks draining emptied.
- **Each storage class has a job:** columns for `Position`, `Velocity` and `Life`; enable bits for the `Glow` tag; a sparse set for `Burst`; shared `Stats`, retuned with one write through an anchor entity; const-shared `Flock`, which groups chunks; the chunk component `Turn`, which lets most chunks skip aging their rows; and commands for expiry and replacement.
- **One ECS call it added:** `chunk_const_shared::<T>(archetype, chunk)`, a chunk's const value even while it's empty.
- **Render state stays out of the simulation:** dot nodes are pooled and take rows in order, so they teleport each step.
- **Known limit, measured Nov 4:** at 100,000 entities the ECS step takes about 1 ms and the scene sync about 4 ms, but `Renderer::render` takes about 70 ms of CPU for 100,000 scene nodes on the development laptop, so the window runs well below 60 fps. That's the renderer's per-node cost, which the plan's Phase 6 dirty-chunk extraction is aimed at. MSAA is off here: it cost about 55 to 72 ms of GPU time against about 2.5 ms without, and soft dots gain nothing from it.

Tests: `examples/ecs-swarm/tests/swarm.rs` (the script and each storage class, headless), `tests/draw.rs` (the scene, the numbers shown, and a real render on WARP).

## Queries (`query`, Phase 1 step 1)

**Decided** Nov 4 (`DECISIONS.md`, "ECS Phase 1 plan" and "ECS aliasing checks").

- **`QueryState::<D, F>::new(&mut world)`** builds a query and registers its components. It keeps a list of matching archetypes, testing each new archetype once (`archetypes_tested()`, `matched_archetypes()`), so a query made before an archetype still finds it.
- **Terms (`D`):** `&T`, `&mut T`, `Option<term>`, `Entity`, `Has<T>`, or a tuple of up to 8.
- **Filters (`F`):** `With<T>`, `Without<T>`, `Disabled<T>`, or a tuple of up to 8. `()` is the default.
- **Visiting:**
    - `for_each(&mut world, |row| ...)` visits each qualifying row.
    - `for_each_chunk(&mut world, |mut chunk| ...)` visits each non-empty chunk, in archetype and creation order. `chunk.iter_mut()` gives its qualifying rows.
- **A chunk view** also gives `len()`, `entities()`, `column::<T>()`, `column_mut::<T>()`, `const_shared::<T>()`, `per_chunk::<T>()` and `per_chunk_mut::<T>()`. Its columns and entities include rows a filter would skip.
- **Enable bits:** a row whose component is off counts as not having it, so `&T`, `&mut T` and `With<T>` skip it and `Without<T>` keeps it (my reading of the plan's "queries skip disabled rows"). `Disabled<T>` selects those rows, and `Has<T>` reports on-or-not without filtering. To read an off value, use `World::get`.
- **Sparse components** join by entity, row by row. A row without the value doesn't qualify, unless the term is optional.
- **Aliasing is checked when a query is built:** a term writing a component that another term also reads or writes panics, naming the component. Two reads of one component are fine. This amends the plan's "checked at compile time".
- **One world:** a query used on a world other than the one it was built for panics, since component ids are per world.
- **`plan()`** gives the query's `QueryPlan`: what it reads and writes, for the scheduler in step 3, and what archetypes and rows must satisfy.
- **Soundness:** the unsafe row access is in `storage/fetch.rs`. Sparse reads and writes take separate paths and never reference the whole value array, so rows can be held together. Miri found undefined behavior in the first version of this, and `tests/query.rs` holds a test for it.
- **Speed:** rows cost no more than raw slices did: iterating 10,000 rows stayed at about 0.61 ns per row. The row iterator's checks compile away for a component that isn't sparse or enableable.

Phase 0's `for_each_chunk`, `for_each_chunk_masked`, `for_each_chunk_const`, `for_each_chunk_with` and `for_each_chunk_component` stand-ins are gone. `for_each_sparse` stays.

Tests: `tests/query.rs`.

## Query DSL (`dsl`, Phase 1 step 2)

**Decided** Nov 4 (`DECISIONS.md`, "ECS query DSL in Phase 1"). The markers other than `!` are my judgment.

`DslQuery::parse(&world, "Position, Velocity, !Frozen")` compiles text to the same `QueryPlan` a typed query makes, so equal terms give equal plans in any order (`docs/design/ecs.md`, G7).

| Text | Means | Typed equivalent |
| --- | --- | --- |
| `Position` | reads it | `&Position` |
| `mut Position` | writes it | `&mut Position` |
| `?Position` | reads it if there | `Option<&Position>` |
| `?mut Position` | writes it if there | `Option<&mut Position>` |
| `with Frozen` | must have it | `With<Frozen>` |
| `!Frozen` | must lack it | `Without<Frozen>` |
| `off Stunned` | must have it off | `Disabled<Stunned>` |

- **Names:** a component's short name, or its full path if two share one. The shared kinds are `Shared<Team>`, `ConstShared<Team>` and `PerChunk<Bounds>`.
- **Answers:** `entities(&world)` and `count(&world)`, or `try_entities` and `try_count`, which return an error on another world. Field values come with Phase 3's reflection.
- **Read-only and uncached:** parsing and answering take `&World` and change nothing. Each answer tests every archetype, so a query finds archetypes made after it.
- **Errors, each naming the text and column:** `Empty`, `EmptyTerm`, `BadTerm`, `UnknownComponent`, `AmbiguousName` (listing the paths), `Aliased`, `Contradiction`, `NotEnableable`, `AnotherWorld`, and `NotYet` for relation, added and changed terms, which say they arrive in Phase 2.
- **`describe(&world)`** reads a plan back in words.
- **Refused where a typed query isn't:** a query no row could satisfy, such as `Position, !Position`, is an error here, since an agent's typo should say so rather than quietly match nothing. A typed query with the same terms builds and matches nothing.

Tests: `tests/dsl.rs`.

## Systems and schedules (`schedule`, Phase 1 step 3)

**Decided** Nov 4 (`DECISIONS.md`, "ECS aliasing checks" and "ECS systems"). A system is a plain function, and its parameters say what it touches: `Query<D, F>`, `Res<T>`, `ResMut<T>` and `Commands`, up to eight of them.

```rust
fn movement(mut q: Query<(&mut Position, &Velocity), Without<Frozen>>, time: Res<Time>) { /* ... */ }

let mut schedule = Schedule::new();
schedule.add(input);
schedule.add(movement.after("input").run_if(|paused: Res<Paused>| !paused.0));
schedule.build(&mut world)?;
schedule.run(&mut world);
```

- **Building** reads every system's access before anything runs, and returns every problem at once as `ScheduleError`: `Conflict` (naming the system and data), `MissingResource`, `UnknownLabel` (listing what exists), `DuplicateName`, `Cycle` (naming only the systems in it) and `ConditionWrites`.
- **Names:** a system is named after its function, and `.named("x")` renames it. A closure needs one to be ordered against. Sets share the names' form, and a set and a system can't share a name.
- **Order:** `.after(label)`, `.before(label)` and `.in_set(set)`. Among systems ready to run, the earliest added goes first (my judgment).
- **Run conditions:** `.run_if(condition)`, a function returning `bool` with its own parameters, which may only read. Its reads count toward the system's access. It may read what its own system writes, since it finishes first. All of a system's conditions run each time, and all have to hold.
- **Resources:** `World::insert_resource`, `resource`, `resource_mut` and `remove_resource`. Any `Send + Sync + 'static` type can be one. Removing one a built schedule needs panics at the next run, naming it.
- **Commands:** `Commands` has every method of `CommandBuffer`. Buffers apply as one batch, in system order, so an entity still moves once per batch.
- **Sync points** (the plan's "only where a later system needs the result"): one goes ahead of a system ordered, directly or not, after a system that recorded commands since the last one. What commands will do can't be known ahead of time, so an explicit order is how a system says it needs the result (my judgment). Every run also applies commands when it ends. `sync_points()` counts those between systems.
- **Exclusive systems:** `add_exclusive(name, |world: &mut World| ...)` gets the whole world at a sync point, and can be ordered and named against.
- **`describe(&world)`** gives the built order with each system's access and sync points, for an agent to read.
- **`Schedule` is tied to its world:** running on another panics. `add` means another `build` is needed, and `run` panics until then.

**Queries as parameters.** `Query` has `for_each`, `for_each_chunk`, `get_mut(entity)`, and `get(entity)` when its terms only read. Two queries in one system are allowed to write one component only if a filter keeps them in different archetypes (`With<T>` beside `Without<T>` on a plain `T`). Enable bits and sparse sets don't count, since a chunk view reaches a whole column.

**How it stays sound.** Systems get the world by shared reference, so step 5 can run them side by side. Values are reached through what that reference doesn't cover: chunks' blocks, and `SyncCell`s holding sparse values and resources. `SystemParam` is sealed, since `fetch` sees the world during a run. Only the build's access checks keep these from overlapping, so a `ChunkView` panics, naming the component, if asked for a column or per-chunk value its query didn't declare.

**Per-chunk access.** `ChunkRef<T>` and `ChunkMut<T>` sit with the filters: `Query<&Health, ChunkMut<Bounds>>`. They declare access and change no matching, so `per_chunk` still returns `None` for a chunk without one.

Set-wide orders and conditions aren't built: a set is a name for its members.

Tests: `tests/system.rs`, and `undeclared` in `tests/query.rs`.

## Ambiguity and phases (`schedule`, Phase 1 step 4)

**Decided** Nov 4 (`DECISIONS.md`, "ECS ambiguity detection" and "ECS phases").

**Ambiguity.** Two systems in one schedule with no order between them, directly or through others, whose access clashes fail the build with `ScheduleError::Ambiguity`, naming both and everything they fight over. Every such pair is reported.

- **A clash** is a write beside a read or write of one component, per-chunk value or resource, including what run conditions read. Two reads aren't one. Queries kept in different archetypes by a filter don't clash, which only a plain component can do; enable bits and sparse sets tell rows apart, not archetypes.
- **Opting out, per pair:** `a.ambiguous_with("b")`, from either side, accepts either order. Against a set, it covers each pair with its members. The pair still runs in the built order and never at once, and `describe` lists it as `either order: a, b over Log`.
- **Commands aren't a clash** (my judgment): they apply in system order at a sync point, so the result is settled, and no data is reached while the systems run.
- **Exclusive systems** clash with any other exclusive system, and with any system that has a query, a resource or commands, reported over `the whole world`. A system with no parameters has no quarrel with one (my judgment).
- **A bad name holds the check back:** an unknown or repeated name leaves orders out, which would report ambiguities that aren't there, so those errors come first.

**Phases.** `Phases` holds one `Schedule` for each of the plan's six: `Phase::Input`, `PrePhysics`, `Physics`, `PostPhysics`, `Presentation` and `FrameEnd`.

```rust
let mut phases = Phases::new();
phases.add(Phase::Physics, integrate);
phases.add(Phase::Presentation, sync_scene);
phases.build(&mut world)?;

phases.run_step(&mut world);  // from a game's `step`: input through post-physics
phases.run_frame(&mut world); // each frame: presentation, frame end
```

- **The host's loop stays the only clock.** `engine-ecs` has no window code and no accumulator.
- **Each phase has its own graph,** so there's no ambiguity between phases, one function can run in two, and an order can't name a system in another phase (`UnknownLabel`). Commands apply by the end of the phase that recorded them.
- **Errors:** `build` reports every problem in every phase, as `PhaseError { phase, error }`, naming the phase.
- **`describe(&world)`** gives every phase in order.

Tests: `tests/phases.rs`.

## The parallel executor (`executor`, Phase 1 step 5)

**Decided** Nov 4 (`DECISIONS.md`, "ECS thread pool" and "ECS executor").

**Threads.** `WorldConfig { threads: Threads::PerCore | Threads::Exactly(n), .. }`, counting the thread that calls in. `Exactly(0)` is refused. `world.threads()` reads it. A world starts its pool the first time something runs in parallel, so a world that never does costs no threads, and dropping the world joins them. One thread starts nothing and runs the built order. On Wasm it's one thread until step 8.

**Systems.** `Schedule::run` splits at sync points and exclusive systems. Between them, systems with no order between them run at once, on any worker. Any two that fight over data have a path between them, since the build refuses them otherwise, and a pair that opted out gets an order in its built place. A stage is a run of the built order, so a path between two of its systems stays inside it.

**Chunks.** `Query::par_for_each_chunk(|mut chunk| ...)` and `QueryState::par_for_each_chunk(&mut world, ...)` run a chunk visit across the workers. The closure is `Fn + Sync`, so the compiler refuses a `ResMut` in it. A visit splits into at most eight tasks per worker (my judgment, for step 10 to measure).

**Commands from chunks.** `Query::par_for_each_chunk_with(&mut commands, |mut chunk, buffer| ...)` gives each chunk its own `CommandBuffer`, with no locks. They apply after the system's own commands, in the order a plain visit reaches their chunks, so the result is the same on any thread count, with no sorting. This amends the plan's per-worker buffers. A buffer allocates nothing until used, and keeps its memory for the next run.

**Panics.** A panic in a task or system carries on from the caller of `run` or the visit, after the tasks already running finish. Tasks not yet started in that job are skipped. The pool and world stay usable.

**Work stealing.** Each worker has a Chase-Lev deque (`executor/deque.rs`), and whoever calls in is worker 0, helping run tasks while it waits. An idle worker looks for work with a growing wait, about 100 us in all, then sleeps until woken. Work wakes one worker, and a worker that steals from a deque with more in it wakes the next. **Work too small to share isn't:** a stage runs on the calling thread, in order, unless one of its systems last took at least 100 us or they took at least 1 ms in total, and a chunk visit does unless it last cost at least 100 us of thread time, summed across its tasks. Both go back to sharing once they grow. That can't change a result, since a stage's systems don't fight over data. Those numbers are my judgment, from `cargo xtask bench-ecs --scheduling`. In a new process, starting a thread was measured at a 2.9 ms median and up to 50 ms on Windows (100 runs alone, 1,600 under load, Intel Core Ultra 7 155H), so a world's first parallel visit can run mostly on the caller. No lost wakeup appeared in those runs.

- **The memory orders** are Figure 1 of Lê, Pop, Cohen and Zappa Nardelli, PPoPP 2013 (https://fzn.fr/readings/ppopp13.pdf), read from the PDF. Two differences, both noted in the file: Rust has no `consume`, so that load is acquire, and indices are signed, since the figure's `size_t` would wrap on an empty deque.
- **Old arrays** stay until the deque is dropped, never reused, as the paper's proof assumes.
- **`resize`** isn't in the figure. Its store releases, which the paper's proof relies on.

**How it's checked.**

- **`tests/executor.rs`:** real threads, including 400,000 items raced by an owner and seven thieves, each coming back exactly once.
- **`tests/parallel.rs`:** systems side by side, overlap checks, and one result on 1, 2, 4 and 8 threads.
- **`tests/loom_executor.rs`, with `cargo xtask loom-ecs`:** each interleaving of small models, at up to 3 preemptions for the pool. Loom's docs say it can't model every reordering relaxed orderings allow (https://docs.rs/loom/0.7.2/loom/), so the orders rest on the paper's proof, and loom checks the logic. Loom builds only under `--cfg loom`.
- **Loom's limit on SeqCst:** its `match_load_to_stores` (loom 0.7.2, `src/rt/atomic.rs`) lets a SeqCst load return an older store unless both stores are SeqCst, and an atomic's initial value isn't. It reported a lost wakeup that way, so `Pool::new` makes them SeqCst under loom.
- **Miri** runs over all of this at the phase's gate.

`loom-ecs` and `miri-ecs` run at each phase's gate and in the full suite, not in `check-ecs`.

## Deterministic mode and the world hash (`hash`, Phase 1 step 6)

**Decided** Nov 4 and 5 (`DECISIONS.md`, "ECS deterministic mode" and "ECS determinism, step 6"). The guarantee holds for one binary on one platform (`docs/design/ecs.md`).

**Every world is repeatable.** The same inputs give the same state on any thread count, flag or no flag: chunk buffers merge in chunk order, and a system's commands apply in its built place. Nothing iterates a hash map.

**The flag.** `WorldConfig { deterministic: true, .. }`, off by default, applies each sync point's commands by system, then entity. A system's spawns follow its entities in the order recorded, since they have no entity yet, and a target two systems touch goes with the first. Parallel stays on. With it off, commands apply by system, then chunk, then as recorded. The sort moves rows, not values: `sorting_changes_where_rows_go_and_not_what_they_hold` compares both on random commands. `World::apply_all` counts each buffer as a system. The cost is a sort per sync point, only when on.

**The hash.** `world.state_hash()` goes in storage order: archetypes, chunks and rows, then sparse sets and resources in the order registered. It always covers the step count, each row's entity and each chunk's length, so row order changes it. Beyond that, a game opts in:

| Call | Adds |
| --- | --- |
| `register_hashed::<T>()` | each row's value and enable bit, a tag's presence, or a sparse set's values |
| `register_hashed_shared::<T>()` | each row's `Shared<T>` value |
| `register_hashed_const_shared::<T>()` | each row's `ConstShared<T>` value |
| `register_hashed_per_chunk::<T>()` | each chunk's `PerChunk<T>` value |
| `register_hashed_resource::<T>()` | a resource, and whether it's set |

All take a type with the engine's `StateHash`, so floats go by their bits. Registering twice changes nothing. Registration order is part of the result, since a component's number is.

**The lint.** Once anything is opted in, `world.lints()` names each component and resource that isn't.

**Repeat runs.** `tests/determinism.rs` runs a busy schedule with commands, chunks and sparse values on 1, 2, 3, 4, 8 and 16 threads, twice each, with the flag off and on, against golden hashes. Swarm keeps its own hash and golden for now.

Tests: `tests/determinism.rs`.

## LOD bands (`lod`, Phase 1 step 7)

**Decided** Nov 5 (`DECISIONS.md`, "ECS LOD bands"; `docs/design/ecs.md`, G9).

**Bands.** A row's band is a `ConstShared<Band>`: `Band::High`, `Medium`, `Low` or `Off`. Chunks are grouped by it, so each chunk holds one band, and `world.set_const_shared(e, Band::Low)` or `commands.insert(e, ConstShared::new(Band::Low))` moves the row to a sibling chunk of the same archetype. A row with no band always ticks.

**Rates.** `system.tick_rates(Rates::hz(30, 10, 1))` gives High, Medium and Low, and Off never ticks. A rate of zero means never.

- **A build turns rates into whole steps,** with `WorldConfig { step_hz }`, 60 by default, which a game sets to the host's rate. `BadRate` refuses one that doesn't divide evenly or tops the step rate, and `RatesInFramePhase` refuses rates in presentation or frame end.
- **What's skipped:** a rated system's chunk visits skip chunks that aren't due, and `for_each`, `for_each_chunk` and both parallel forms all do. The system itself runs every step and can reach any row with `get` or `get_mut`, and its run conditions see every row (my judgment).
- **A system with no rates** runs on every chunk, Off included.
- **The step count:** `world.step()` goes up once per `Phases::run_step` or `Schedule::run`, not per phase, and not for `run_frame`. It's in the world hash, since it says which chunks are due.

**Spreading.** Each chunk ticks on its own step, by its place among its band's chunks in that archetype: `(step + place) % period == 0`. A band's work is even from step to step, with no spike. `chunk.elapsed_steps()` gives the steps a visit covers, the period, or one for a system with no rates or a row with no band. `chunk.band()` reads the band. A row that just changed band can be up to a period out on its first tick in its new chunk.

**The shared LOD system.** `update_bands` is a plain system a game adds to a phase, or replaces. A game writes each row's `LodInput { distance, visible, importance }`, and `LodSettings`, a resource, holds the rest:

| Field | Default | Meaning |
| --- | --- | --- |
| `limits` | 50, 200, 800 | the highest score in High, Medium and Low; past the last is Off |
| `max_counts` | 500, 5,000, no limit | past one, the highest scores drop to the next band |
| `invisible_drop` | 1 | how many bands a row not visible drops |
| `margin` | 10% | how far past a limit a score goes to change band |

Score = distance / importance, and an importance of zero or below, or a NaN, comes out as Off. Ties at a maximum go by entity, so the result doesn't depend on row order. A row that stays in its band doesn't move. It looks at every row, and sorts them when a maximum is exceeded, so a game should use a run condition if it needn't run each step (step 10 measures the cost). The defaults and formula are my proposal, the owner's choice.

Tests: `tests/lod.rs`.

## The web (Phase 1 step 8)

**Decided** Nov 5 (`DECISIONS.md`, "ECS on the web, step 8"; sources in `docs/research/ecs-wasm-threads.md`). `cargo xtask web-ecs` builds both builds of Swarm, checks both against the Safari 26 gate, and runs them in the pinned Chrome.

**Two builds of one source.** The stable build has one thread, as native `Threads::Exactly(1)` does, and every other check uses it. The threaded build uses the pinned `nightly-2026-11-01` with `-Zbuild-std`, atomics and a 1 GiB shared memory maximum. `engine/host/web/ecs-loader.js` loads the threaded build if the page is cross-origin isolated, and falls back to the single-thread one if it isn't, or if anything goes wrong loading it.

**Serving it.** A page needs `Cross-Origin-Opener-Policy: same-origin` and `Cross-Origin-Embedder-Policy: require-corp` for threads. Without them it still runs, on one thread. A build folder holds `index.html`, `ecs-loader.js`, `ecs-worker.js`, `single/` and `threaded/`. itch.io packaging isn't done for this yet.

**Threads.** A game calls `engine_host::web_threads::install()` before making a world, which does nothing outside the threaded build. Workers are browser workers, started from script through `executor::set_thread_starter`. `Threads::PerCore` gets `navigator.hardwareConcurrency`, up to 16 (my judgment, since each stack sits in the shared memory). `world.start_threads()` starts them early, and `world.threads_started()` says how many have begun: they need the event loop to run first, and until then work runs on those there are.

**The main thread is worker 0 and never blocks,** since `Atomics.wait` throws there. The pool's locks spin on this target, and only workers sleep. Rust's allocator spins too, by its source (`std/src/sys/alloc/wasm.rs`, `nightly-2026-11-01`). A pool doesn't wait for its threads when dropped. **What a game must not do on the main thread in this build:** take its own `std::sync::Mutex` that a worker could be holding, since a contended lock would trap. This isn't checked.

**Panics** abort on this target, so a pool can't catch them. A worker's script calls `ecs_worker_failed`, through the shared memory, and the main thread's wait panics rather than spinning forever. The page then has a failed game, as it would with one thread.

**wgpu** stays on the main thread. The threaded build compiles with wgpu on atomics, and rendering in it is checked in step 11's showcase.

**Measured in Chrome 156 on Nov 5:** the check's 20,000 rows reach one hash on the threaded build's 16 threads, the single-thread build, and the fallback. **Not confirmed:** Safari and iOS running the threaded build, and the largest shared maximum iOS 26 accepts. If a device refuses it, the page falls back.

Tests: `tests/thread_check.rs` in `ecs-swarm`, `started_elsewhere` in `engine-ecs`'s `tests/executor.rs`, and `cargo xtask web-ecs`.

## The profiler and adaptive storage (`profile`, Phase 1 step 9)

**Decided** Nov 5 (`DECISIONS.md`, "ECS profiler"; `docs/design/ecs.md`, G1).

`WorldConfig { profile: true, .. }` collects per-system numbers. Off by default, a system pays one branch. `schedule.profile(&world)` or `phases.profile(&world)` gives a `Profile`, which reads as text with `to_string()`. `reset_profile(&mut world)` starts a new window.

- **Per system** (`SystemProfile`): runs, skipped (a condition turned it down), last and total time, when its last run began and which worker ran it (which place it on a timeline), chunks and rows its queries visited, commands recorded including from chunk visits, and its phase. Time can include helping with other work while its chunks finish, and on the web it comes from `performance.now`, which `engine_host::web_threads::install()` gives it.
- **Applying commands:** `sync_ns`, across sync points and ends of runs.
- **Occupancy:** chunks holding rows, chunks kept empty, rows, capacity, and `fill()`.
- **Churn** (`ComponentChurn`), always counted: adds, removes, rows holding it now, and rows visited by systems' queries naming it. Row components only: the shared kinds and per-chunk values have no storage to choose. Lifetime counters stay in `world.churn::<T>()`.

Only queries in systems count as visits, and profiling changes no result: `profiling_changes_no_result`.

**Recommendations (`StorageRecommendation`)** only suggest, with the measurement attached. Nothing switches, and a switch applies at load or hot reload, never mid-frame. The window's time comes from `world.step()` and the step rate, so it needs no clock.

| From | To | When |
| --- | --- | --- |
| chunks | `Storage::Sparse` | at least 1 change per row per second |
| a sparse set | `Storage::Chunked` | at least 100 rows visited per change |

Both need 5 simulated seconds and 64 rows. Those starting numbers are my judgment (`StorageThresholds`, set with `world.set_storage_thresholds`), and step 10 measures the costs behind them. A sparse component with no profiling on sees no visits, so it isn't flagged. The rate goes by the rows holding a component right now, so one at no rows at that moment isn't flagged, which is a known limit.

Tests: `tests/profile.rs`.

## Phase 1's measurements (`benches/ecs-compare/src/scheduling.rs`, Phase 1 step 10)

`cargo xtask bench-ecs --scheduling` measures these on the machine it runs on, and fails if scheduling is over 10% slower than `bevy_ecs` or the budget is missed. `bevy_ecs` gains its `multi_threaded` feature, in the bench crate only, so executors compare on all cores.

Measured on an Intel Core Ultra 7 155H, 22 logical cores of three kinds, Windows, Nov 5, median of 101 rounds. Machine load varies between runs:

| Measure | engine-ecs | `bevy_ecs` |
| --- | --- | --- |
| 200 small systems, one thread, ns per system | 30.5 | 65.0 |
| The same on all cores, flat out, ns per system | 114.0 | 775.5 |
| The same, one frame per 16 ms, one thread, us per frame (p99) | 86.5 (317) | 98.2 (331) |
| The same on all cores, us per frame (p99) | 127.3 (1,854) | 261.7 (1,085) |

**The budget,** 0.5 ms per frame at 100,000 entities, a hard Gate 1 check: 20 systems visiting every chunk across the step and frame phases, with 1% of rows changing archetype, at one frame per 16 ms. That frame is my judgment of a busy one, and leaves out what systems do with their rows. One thread: 0.212 ms, p99 0.465 ms. All cores: 0.221 ms, p99 0.522 ms. The check is on the median. p99s ran 0.5 to 1.4 ms across runs on this code.

**Speedup** on 100,000 rows at about 5 us each: 2.00x on 2 threads, 5.77x on 8, 10.69x on 16 and 11.72x on 22, on cores that aren't all equal. Another run on near-identical code reached 14.95x on 22. At about 1 ns a row, a pass takes about 0.1 ms and threads give about 4x at best, falling off past 8, so sharing is close to break-even there.

**What G1's thresholds weigh,** ns: a chunked read 0.6, a sparse read 3.8, a move 38, a sparse change 10, in the final run. For rows read once a step at 60 Hz, sparse breaks even at 4.6 to 7.0 changes per row per second, or 9 to 13 visits per change, across runs. The starting thresholds are 1 and 100, which the owner decides on at Gate 1.

**`update_bands`** over 100,000 rows takes about 6 ms a run with the default maximum counts, since it sorts them. A game has to run it far less than every step.

## The showcase: Same frame twice (`examples/ecs-crowd`, Phase 1 step 11)

The plan's Phase 1 showcase (`docs/design/ecs.md`, "Build order"). A crowd of 100,000 rows wanders a field while a camera moves through it, and the bands follow the camera. Swarm stays as Phase 0's showcase, with its golden.

- `cargo run -p ecs-crowd --bin ecs-crowd-window --release`: the crowd in a window. Space pauses it.
- `cargo run -p ecs-crowd --bin ecs-crowd-shots --release -- <folder>`: real renders at four stages, then the same frame reached on one thread and on every core, compared pixel by pixel. It fails if they differ.
- `cargo xtask web-crowd <folder>`: both web builds of it in the pinned Chrome, with their hashes compared, saving what each canvas draws with the crowd held at step 240 (`?stop=240` on the page), so both show one frame.

**What's on screen:** a dot per row colored by band; the camera, a line of marks the way it faces, and each band's limit, as outlined marks; each band's rows with its declared and measured rate, and the band changes since the start; the last step's systems in lanes, one per thread with the main thread on top, placed by when they ran; and the world hash, thread count, chunk occupancy and timings. "First start to last end" is the lanes' span, and "summed" is the systems' times added up.

- **Lanes:** a box is at least 8 pixels wide, and boxes in one lane keep their order without covering each other, so a short system shows at the cost of exact placement. A lane is at most 24 pixels tall.
- **Rings:** a row changes band 10% past a limit, and bands are worked out four times a second, so band edges sit near the rings, not on them. The key says so.

These follow the independent review of its renders (`DECISIONS.md`, "ECS Phase 1 showcase fixes").

**The schedule** uses all of Phase 1: phases, ordered and side-by-side systems, a run condition, rates per band and the shared LOD system. `update_bands` runs four times a second, since each pass looks at every row.

**Its math** is `engine_core::math`, so native and both web builds reach one hash: `WEB_CHECK_GOLDEN` in `tests/crowd.rs`, which `cargo xtask web-crowd` prints from the browser.

**What's left out of its hash:** `Tally` and `DotList`, which are made for display, as `lints()` says.

Tests: `tests/crowd.rs` in `ecs-crowd`.

## Change ticks (`storage`, `query`, Phase 2 step 1)

**Decided** Nov 6 (`DECISIONS.md`, "ECS Phase 2 plan" and "ECS change ticks, step 1"; `docs/design/ecs.md`, "Change detection, events and observers").

**Ticks.** A world hands out change ticks in order, and `world.change_tick()` reads the last. A system's run gets the next tick as it's reached in its schedule's built order, before its stage starts, so ticks are the same on any thread count. A batch of commands at a sync point takes one fresh tick, and so does each change made through the world. A tick is a `u64`, so it never wraps.

**What a chunk keeps.** Every row component, tags included, has a changed and an added tick per chunk, 16 bytes beside the header. A component with `const TRACK: Track = Track::Entity;` also has the pair per row, 16 bytes a row. A sparse component always has it, beside each value. The world hash leaves ticks out.

**What counts as a change.**

- **Taking write access:** a query's `&mut T` reaching a chunk, `ChunkView::column_mut`, `World::get_mut`, `World::resource_mut` and `ResMut`. A tracked row is marked when it's reached.
- **Setting a value:** spawning, inserting (which replaces a value it has), and a row gaining a component, which is an addition too.
- **Moving a row** keeps its own ticks: what it brings is merged into its new chunk's ticks, so a recent change is still seen there, and what's new to it was added at the move.
- **Not changes:** turning a component on or off, editing a shared value, and removals.

**Asking.** `Changed<T>` and `Added<T>` are filters: `Query<(Entity, &Health), Changed<Health>>`. They pass rows whose component changed or was added after the visitor's last run, and a system doesn't see its own changes. For a component tracked per chunk, that's every row of a chunk where any changed, and a visit skips the other chunks without looking at a row. A tracked or sparse component is checked row by row. A filter reads ticks, not values, so `&mut T` beside `Changed<T>` is allowed, while a schedule still orders it against other writers of `T`. A `QueryState` used outside a schedule keeps its own last run, and each visit is a run.

**Resources.** `Res<T>::is_changed()` and `ResMut<T>::is_changed()` say whether it changed since the system last ran: inserted, or taken to change.

**The query language.** `changed Position` and `added Velocity` compile to the same plan as the typed filters. A text query keeps no state, so `entities_since(&world, tick)` and `count_since(&world, tick)` answer against a tick the caller kept, and `entities` refuses them with `DslError::NeedsTick`.

Tests: `tests/change.rs`, and the tick layout in `tests/chunk_layout.rs`.

## Messages and removal tracking (`message`, Phase 2 step 2)

**Decided** Nov 6 (`DECISIONS.md`, "ECS messages and removals, step 2").

**Messages.** Any `Send + Sync + 'static` value. A system sends with `MessageWriter<T>`, into a buffer of its own, and reads with `MessageReader<T>`, whose `read()` gives what it hasn't read, oldest first, each once.

- **Sending never clashes:** buffers hand over at the next sync point, after commands, in built order, so the order is the same on any thread count. A sender needs a sync point before a system ordered after it, as a command recorder does.
- **Readable after the sync point:** a reader ordered after the sender reads it that run; one ordered before reads it on its next run.
- **Kept until every reader has read it:** a reader registers when its schedule builds, starts at the end, and holds back what it hasn't read. With no readers, a message is dropped. `schedule.release(&mut world)` (or `phases.release`) unregisters a schedule's readers, and building again replaces them.
- **Outside a schedule:** `world.send_message(m)` sends now; `world.add_message_reader::<T>()` gives a `ReaderId` for `world.read_messages::<T>(id, |m| ...)`, removed with `world.remove_message_reader(id)`. `world.pending_messages::<T>()` counts what's kept.

**Removals.** `Removed<T>` lists entities that lost `T` since the reader last read, by removal, a command, or despawn, sparse components included. `Despawned` lists despawned entities. Both follow the same rules as messages. A removal is recorded only for a component something reads, so a game that never reads them pays nothing: `world.pending_removals::<T>()` stays 0.

Tests: `tests/message.rs`.

## Hooks (`hook`, Phase 2 step 3)

**Decided** Nov 6 (`DECISIONS.md`, "ECS hooks, step 3").

A component declares hooks as a constant: `const HOOKS: Hooks = Hooks { on_add: Some(|world, entity| { ... }), ..Hooks::NONE };`. Each is a plain `fn(&mut HookWorld, Entity)`.

| Change | Fires |
| --- | --- |
| Gaining it (spawn, insert, command) | `on_add`, then `on_insert`, after the value is in place |
| Replacing its value | `on_replace` with the old value, then `on_insert` with the new |
| Losing it (remove, command, despawn) | `on_replace`, then `on_remove`, while the value is still there |

- **Every path:** commands and direct world calls alike.
- **Several at once** (a spawn, a despawn, a batch of changes to one entity): every component's first hook, then every component's second, in component-id order.
- **What a hook can do:** `HookWorld` reads and changes components (`get`, `get_mut`) and resources, and records structural changes through `commands()`. Nothing moves under a hook.
- **A hook's commands** apply in the same flush: after the batch of commands, or the direct call, that fired it, firing hooks in turn. After 16 rounds that keep recording, the world panics naming the hooks in the chain.
- **Cost when unused:** a world with no hooked component checks one flag.

Tests: `tests/hooks.rs`.

## Observers (`observer`, Phase 2 step 4)

**Decided** Nov 6 (`DECISIONS.md`, "ECS observers, step 4").

An observer is a system with a `Trigger<E>` parameter, added to the world: `world.observe(on_death)`, or `world.observe_entities(on_open, &[door])` to watch only some entities. It returns an `ObserverId` for `world.remove_observer`.

- **Events:** the four component changes, `OnAdd<T>`, `OnInsert<T>`, `OnReplace<T>` and `OnRemove<T>`, fired wherever hooks fire and after the hook; or a game's own type with `impl Event for Door {}`, fired by `world.trigger(e)` and `world.trigger_at(e, entity)`, or a command buffer's `trigger` and `trigger_at`, which fire after the buffer's entity changes.
- **`Trigger<E>`** gives `event()` and `entity()`: the entity it was fired at, if any. An event fired at an entity reaches observers watching it and those watching every entity.
- **Order:** registration order, with only what `.after` and `.before` name (against other observers of that event) moved. `run_if` is honored. A name no observer of the event has, or a cycle, panics.
- **Running:** one at a time, with the world held shared, on a fresh tick. Its other parameters are any system's: `Query`, `Res`, `ResMut`, `Commands`, messages.
- **Its commands** apply in the same flush as hooks' commands, after what fired it, firing hooks and observers in turn, under the same limit of 16 rounds. Messages it sends hand over as it finishes.
- **Cost when unused:** a component change checks one counter.

Tests: `tests/observer.rs`.

## Reactive queries (`observer`, Phase 2 step 5)

**Decided** Nov 6 (`DECISIONS.md`, "ECS reactive queries, step 5").

A reactive query is an observer of an entity entering or leaving a query's match: `Trigger<Enters<(With<Enemy>, With<InRange>)>>` or `Trigger<Leaves<...>>`. Its filters are a query's presence filters (`With`, `Without`, `Disabled`, sparse or not); `Changed` and `Added` are refused, since entering has no "since".

- **However it happens:** gaining or losing a component, by a direct call or a command; spawning into a match or despawning out of one; turning an enableable component on or off.
- **When:** leaving fires before the change, while the entity still matches and can be read, as `OnRemove` does; entering fires after it, as `OnAdd` does. A change that leaves the match as it was fires nothing.
- **Cost when unused:** a change checks whether any reactive query is registered; each registered one is tested against the entity's components before and after.

Tests: `tests/reactive.rs`.

## Signals and sleep (`signal`, Phase 2 step 6)

**Decided** Nov 7 (`DECISIONS.md`, "ECS signals and sleep, step 6"; `docs/design/ecs.md`, G10).

**Sleep.** `world.sleep(entity)` gives an entity `Asleep`, a built-in enableable marker: the first time moves it once, after that it flips a bit, and `world.wake(entity)` turns it off. `world.is_asleep(entity)` asks. Every query, typed or text, skips entities with `Asleep` on unless one of its terms names `Asleep`, so `With<Asleep>` reaches only sleepers; a query's single-entity lookup skips them too. A sleeper costs a bit test per visit. Reactive queries are about what an entity has, so sleeping doesn't enter or leave them.

**Signals.** `world.signal(entity, payload)` wakes an entity and fires `Signal<P>` at it, reaching observers of that entity or of every entity; `trigger.event().payload` is the payload. `world.signal_after(entity, payload, seconds)` sends one later:

- **The delay** becomes whole steps at the world's step rate, rounded up, with one within a billionth of a step of a whole number taken as that number (a tenth of a second at 60 Hz is 6 steps). Zero sends it now; NaN panics.
- **It arrives** when the step `world.step() + steps` begins, before that step's input phase (`Phases::run_step`, or `Schedule::run`), so the step's systems see the entity awake. Signals due together arrive in the order sent. One whose entity was despawned meanwhile is dropped.
- **Where they wait:** a hashed timer wheel of 256 slots by step.
- **From a system:** a command buffer's `sleep`, `signal` and `signal_after`, which act after the buffer's entity changes.

Tests: `tests/signal.rs`.

## The relation index (`relation`, Phase 2 step 7)

**Decided** Nov 7 (`DECISIONS.md`, "ECS relation index, step 7"; `docs/design/ecs.md`, "Relationships and hierarchies", G3).

A relation is a type: `struct Likes; impl Relation for Likes { type Data = f32; }`, with `type Data = ();` for none. A pair (Likes, bob) on ada carries one `f32`.

- **Storage:** an index per relation: each source's targets with their data, and each target's sources, in the order the pairs were made. Adding a pair never moves an entity, and a thousand targets make no archetypes.
- **The world:** `relate::<R>(source, target, data)` makes a pair or replaces its data; `unrelate` removes it and returns the data; `has_pair`, `pair`, `pair_mut`; `targets::<R>(source)` with data, and `sources::<R>(target)`. A command buffer's `relate` and `unrelate` act after its entity changes.
- **Typed queries:** the term `Pairs<R>` gives a row's targets with their data and skips rows with none (`Option<Pairs<R>>` keeps them); `With<Pairs<R>>` and `Without<Pairs<R>>` filter on (R, *). Pairs are read-only through queries for now. `query.with_target::<R>(bob).for_each(...)` visits the rows of bob's sources, in the order the pairs were made.
- **The query language:** `(Likes, *)`, `(*, 12v0)`, `(Likes, 12v0)` and `!(Likes, *)`. An entity is written as it prints, index then generation. `(Likes, *)` compiles to the same plan as `With<Pairs<Likes>>`. `$` variables come with traversal.
- **Despawning** removes every pair the entity is in, either side, until step 8's cleanup policies.
- **Not yet:** pairs fire no hooks or observers, and aren't in the world hash.

Tests: `tests/relation.rs`.

## Relation traits and cleanup (`relation`, Phase 2 step 8)

**Decided** Nov 7 (`DECISIONS.md`, "ECS relation traits and cleanup, step 8").

Traits are constants on `Relation`:

| Trait | Effect |
| --- | --- |
| `EXCLUSIVE` | At most one target: relating a new one removes the old pair |
| `SYMMETRIC` | Relating (A, B) also relates (B, A) with a copy of the data from `fn reverse`, which a symmetric relation implements (usually `data.clone()`); unrelating either removes both, and each side's data changes alone |
| `TRANSITIVE` | Specific-target lookups follow chains: `(R, c)` in text, `with_target::<R>(c)` (breadth first), and `world.reaches::<R>(a, c)`; `pair`, `targets` and `sources` stay direct |
| `ACYCLIC` | A pair that would close a cycle, a self-pair included, is refused |
| `CLEANUP` | When a target is despawned: `RemovePair` (the default), `DespawnSources` (each after it, with its own cleanup, in the order the pairs were made), or `Refuse` while any pair points at it |

**Refusals** are errors from `world.try_relate` and `world.try_despawn` (`RelationError::Cycle` with the chain, `Refused` with the sources, `Stale`). `relate` and `despawn` keep their signatures and panic with the same message; a refused command panics at its sync point, naming the system that recorded it.

Tests: `tests/relation_traits.rs`.

## Fragmenting relations, ChildOf and traversal (`relation`, Phase 2 step 9)

**Decided** Nov 7 (`DECISIONS.md`, "ECS fragmenting relations, ChildOf and traversal, step 9").

- **Fragmenting** (`const FRAGMENTING: bool` on `Relation`): each pair also puts a zero-size mark for its target in the source's archetype signature, so one target's sources share archetypes. The data stays in the relation index. Marks fire no hooks and leave reactive queries alone. A pair's mark comes and goes with the pair: relating, unrelating, an exclusive relation's replacement, a symmetric pair's mirror, and a target's despawn under `Cleanup::RemovePair`.
- **`ChildOf`** is built in: exclusive, acyclic, fragmenting, and despawning a parent despawns its children. `world.parent(e)` and `world.children(e)` read it.
- **`Up<R, &T>`** reads `T` from the row if it has one, else from the nearest ancestor through R's first target. A row with none up its chain doesn't qualify; `Option<Up<..>>` keeps it. It declares a read of `T`, and a read *beyond* the matched archetypes (`reads_beyond` in the plan), so the scheduler finds a clash with a writer of `T` that archetype signatures alone would keep apart.
- **`for_each_cascade::<R>`** on `QueryState` and `Query` visits roots first, then by depth, in chunk order within a depth.
- **Ending:** following first targets stops after as many steps as there are live entities, so a relation that allows cycles still ends.
- **The query language** finds a fragmenting, non-transitive relation's specific target by archetype where its mark exists, with the pair term still deciding. A variable is a pair's target, `(ChildOf, $p)`, with conditions as terms of their own (`$p: Ship`, `$p: !Sunk`, `$p: off Docked`). A row qualifies if one target meets every pair naming the variable and every condition. A variable finds direct targets, even for a transitive relation. A forbidden pair can't bind one, and a condition on an unbound variable is `DslError::UnboundVariable`.

**Known limits (my judgment, for step 11's benchmarks to weigh):** a mark's component id stays registered after its target is gone. `Up` reads the row's own value by lookup rather than from a column. `with_target` keeps the index's pair order rather than using marks.

Tests: `tests/hierarchy.rs`, and `tests/dsl.rs` for the unbound variable.

## IsA prefabs (`relation`, `component`, Phase 2 step 10)

**Decided** Nov 7 (`DECISIONS.md`, "ECS IsA prefabs, step 10").

- **`Prefab`** marks a template. Every query, typed or text, skips archetypes with it unless a term names `Prefab`.
- **`IsA`** points an instance at its prefab: exclusive, acyclic and transitive. Despawning a prefab is refused while it has instances.
- **`const INSTANCE: Instance` on `Component`** sets what instancing does with the component:
  - `Copy` (the default): the instance gets its own copy from `fn instance_copy`, which a copied component implements. Without it, instancing panics naming the type.
  - `Inherit`: read through, nothing stored.
  - `Skip`: left behind. `Prefab`, `Asleep` and the engine's internal components are skipped.
- **`world.instantiate(prefab)`** spawns the instance and copies each `Copy` component found up the IsA chain, the nearest first. It relates `(IsA, prefab)`, then instances each `ChildOf` child of the prefab as a child of the instance.
- **Inherited reads:** `&T`, `Option<&T>`, `Has<T>`, `With<T>`, query text and `world.get::<T>` see an `Inherit` component's value from the nearest prefab that owns it; `Without<T>` excludes it.
  - For such a component, `&T` requires nothing of an archetype. It records `row_inherit` in the plan, and a read beyond the matched archetypes, which the scheduler compares with writers.
  - `&mut T` reaches only owned values; `world.override_component::<T>(e)` copies the inherited value onto the instance first.
  - Owning a component, on or off, stops the search up the chain.

**Known limits (my judgment, for step 11's benchmarks to weigh):**
- A query over an inheriting component tests every archetype, since `IsA` doesn't fragment.
- An inherited read walks the chain row by row.
- `instantiate` moves the new row once per copied component.

Tests: `tests/prefab.rs`.

## Relation-heavy benchmark (`benches/ecs-compare`, `--relations`, Phase 2 step 11)

**Decided** Nov 7 (`DECISIONS.md`, "ECS relation benchmarks, step 11").

`cargo xtask bench-ecs --relations` times engine-ecs against `flecs_ecs` `=0.2.2` (native only, `flecs_base` and `flecs_alerts`). Both engines keep their defaults, and both queries are cached.

- **Setup:** 100K sources, each with 10 `Likes` pairs, in two shapes:
  - `spread`: targets drawn from 1,000 entities by a fixed seed (`pick_targets`, SplitMix64);
  - `shared`: the same 10 targets for every source.
- **Gated** (within 10% of Flecs, each shape): a `(Likes, *)` visit reaching every pair.
- **Reported:**
  - the most-liked target's sources;
  - building all pairs on a fresh world (at most 11 rounds);
  - 1% of sources swapping a target and back (`spread` only, since in `shared` every source likes every target).
- **Pairing:** each round times both engines, the first rotating, and a ratio is the median of each round's own ratio.
- **Check:** before timing, each engine's visit is checked to reach all 1M pairs.

Tests: `benches/ecs-compare/src/lib.rs` (the target picker).

**The index's forward lists** (`DECISIONS.md`, "ECS relation gate miss, step 11") are a `storage::Lists`.
- **Lookup:** each source's list is found by entity index in an array, with no hashing.
- **Arena:** every list lies in one arena in the order made. A full list grows in place if it's last, else moves to the end; past half the arena in holes, the arena is compacted, keeping order.
- **A new generation** at an index that still has a list panics, since despawning forgets an entity's pairs.
- **Tests:** `tests/lists.rs`.

**A fragmenting relation with zero-sized data** (`DECISIONS.md`, "ECS fragmenting visit for the shared gate, step 11"):
- **Visit:** every source in an archetype has the same targets, so `Pairs<R>` reads the chunk's first row's list once and gives it to every row of the chunk, in the order that row made its pairs. `world.targets` keeps each source's own order.
- **Chunk reader:** `ChunkView::pairs::<R>()` gives the same list beside `entities()`, so a visit can loop once per target over the chunk's rows. It returns `None` for any other relation, whose rows can differ. A chunk whose rows have no pairs gives an empty list.
- **Benchmark:** the shared shape is gated with our side's `Likes` FRAGMENTING, visited through `for_each_chunk` and the chunk reader, and checked at setup to sum the same pairs as a row-by-row visit. The spread shape stays on the default.
- **Tests:** `tests/hierarchy.rs`.

## Phase 2 showcase: Family tree (`examples/ecs-family`)

**Decided** Nov 7 to 9 (`DECISIONS.md`, "ECS Phase 2 showcase, Family tree", "ECS Family tree fixes", "ECS Phase 2 demo, how the village shows them" and "ECS Family tree, review of the extended village").

**The scene:** a village of 48 villagers in four lineages, on a fixed 900-step timeline at 60 Hz.
- **`sim.rs`** holds the village headless. It runs every Phase 2 feature through the ECS:
  - `ChildOf` lineages;
  - `Friends`, symmetric;
  - `Owes`, refusing;
  - a reactive query on a sparse `InSquare` with arrival and departure observers;
  - `Asleep` at dusk, which the walk systems then skip;
  - a dawn bell sent as `signal_after` to each family in turn;
  - four family `IsA` prefabs holding an inherited `Crest`; every villager is an instance, and at step 500 Coldridge's prefab gets a new crest;
  - `Home`'s `on_add` and `on_remove` hooks counting homes taken and freed;
  - the log sent as `LogLine` messages and kept by a log system;
  - departures counted by `Removed<InSquare>`;
  - `Changed<Position>` (`Position` is tracked per row, and the walk is planned then written, so only movers change) and `Added<InSquare>` counted after the square's marks apply;
  - surnames held by lineage heads and read through `Up<ChildOf, &Surname>`;
  - a `for_each_cascade::<ChildOf>` visit, whose order lays out the lineage lines parents first;
  - the text query `Name, (Owes, $l), $l: InSquare`.
- **Hashing:** a stage's hash folds every villager's pairs and sleep into the world's hash, since relations aren't components.
- **`draw.rs`** draws three panels from pools of nodes:
  - **the tree chart:** lineage lines and debts. Each debt is routed by `debt_paths`, a cheapest path on a 3-unit grid, clear of other villagers' dots, names and earlier debts.
  - **the web:** every villager on a ring, with friendships as chords.
  - **the village map.**
  Each villager's colour is the crest they read through their prefab, each column's title the surname `Up` read, and the counters name each feature with its count.
  Review rounds against `docs/demo-checklist.md` shaped it, and two more the extended village (`DECISIONS.md`, "ECS Family tree fixes" and "ECS Family tree, review of the extended village").

**How to run it:**
- `cargo run -p ecs-family --bin ecs-family-window --release` plays it in a window; Space pauses.
- `--bin ecs-family-shots` writes the seven stills.
- `cargo xtask web-family <folder>` builds both web builds. It checks they reach each stage's hash, then screenshots every stage from each.

**Engine change:** `Renderer::set_overlay_margin` sets the timing overlay's margin from the frame's edge. The default stays 4; this scene sets 20.

Tests: `examples/ecs-family/tests/family.rs` (the timeline) and `tests/draw.rs` (layout and frames), native and Wasm; `engine/render/tests/overlay_margin.rs`; and `xtask`'s stage-list check.

## Reflection and schema (`reflect`, Phase 3 step 1)

**Decided** Nov 9 (`DECISIONS.md`, "ECS Phase 3 plan" and "ECS reflection, step 1").

- **`Reflect`:** a type gives its `Schema` and converts to and from a `Value`. A struct also reaches its fields by name: `field::<u16>("current")`, `field_mut`. The wrong type finds nothing.
- **`Value`:** bool, int, uint, float, string, entity, list (`Vec`, arrays, tuples), map (entries in key order), option, struct (named fields in declared order), and enum (variant and fields). `Value::order` is a total order (by kind, then content; floats by `total_cmp`). Maps are written in it, so their output doesn't depend on how they were filled.
- **Reading a value:** reading a `Value` as a type checks it whole. An integer that doesn't fit is refused, not wrapped. A float takes an integer; an integer takes no float. An error names its path: `Health.max: missing`, `current: expected an unsigned integer, found a string`.
- **`Schema`:** a name, docs, a version and a `Shape`:
  - the primitives, with their bit widths;
  - `String` and `Entity`;
  - `Option`, list, array with its length, tuple and map;
  - a struct's fields, and an enum's variants (unit, tuple or struct).
- **Fields:** each carries docs and `Hints`: unit, range, step, slider, colour space, angle unit, hidden, read-only and multiline. Hints describe a field; nothing here enforces them.
- **Reflected types:** `bool`, all the integers (`isize` and `usize` as 64 bits, refused if a value doesn't fit), `f32`, `f64`, `String`, `Entity`, `Option`, `Vec`, arrays, tuples up to six, `HashMap` and `BTreeMap`.
- **Components:**
  - `Component::REFLECT` is `None`, which means opaque, unless set. By hand it's `Some(Reflection::of::<Self>())` beside an `impl Reflect`; step 2's derive will set it.
  - The world finds a reflected component by short name or full type path: `schema(name)`, `value(entity, name)`, `set_value(entity, name, value)`.
  - `set_value` reads the whole value before changing anything, then inserts it as a game would, so hooks fire and it counts as a change.
  - `reflected()` and `opaque()` list a game's registered components; relation marks and the engine's own components are left out.

Tests: `tests/reflect.rs`, native and Wasm.

## The derive (`engine-ecs-derive`, Phase 3 step 2)

**Decided** Nov 9 (`DECISIONS.md`, "ECS derive, step 2").

- **`#[derive(Component)]`** reads `#[component(...)]`:
  - keys: `storage = "chunked"` or `"sparse"`; `track = "chunk"` or `"entity"`; `instance = "copy"`, `"inherit"` or `"skip"`; `enableable`; `opaque`; and `on_add`, `on_insert`, `on_replace` or `on_remove` set to a path to a `fn(&mut HookWorld, Entity)`;
  - `REFLECT` is set to the type's reflection unless the type is `opaque`, so a reflected component needs `#[derive(Reflect)]` too;
  - with `instance = "copy"`, the default, it writes `instance_copy` as `self.clone()`;
  - `storage = "auto"` is refused until adaptive storage exists.
- **`#[derive(Reflect)]`** works on structs (named, tuple and unit), enums, and generic types, where each type parameter gains a `Reflect` bound.
  - **Schema:** its name is the type's, its version comes from `#[component(version = N)]` (1 if none), and its docs from the doc comment.
  - **Fields:** a tuple struct's fields are named `"0"`, `"1"` and so on. A field's docs come from its doc comment and its hints from `#[schema(...)]`: `range = lo..=hi` (integer or float, either may be negative), `unit = "hp"`, `step = n`, `slider`, `color = "srgb"` or `"linear"`, `angle = "degrees"` or `"radians"`, `hidden`, `read_only` and `multiline`.
  - **Skipping:** `#[reflect(skip)]` leaves a field out of the schema and the value, and reading a value fills it with `Default::default()`.
- **Paths:** the generated code names `::engine_ecs`; the ECS crate names itself so with `extern crate self as engine_ecs`. Both derives are re-exported as `engine_ecs::{Component, Reflect}`.
- **Dependencies:** `syn =2.0.119`, `quote =1.0.47`, `proc-macro2 =1.0.107`, the versions already in `Cargo.lock`.
- **Checks:** `cargo xtask check-ecs` formats and lints the derive crate with the ECS crate; its code runs in the ECS crate's tests.

Tests: `tests/derive.rs`, native and Wasm.

## Stable ids (`reflect`, `world`, Phase 3 step 3)

**Decided** Nov 9 (`DECISIONS.md`, "ECS stable ids, step 3").

- **Stable type ids:** a `Schema` has a `path`, by default `module_path!()` plus the type's name. `#[component(id = "game::Health")]` fixes it, so moving or renaming the code keeps it.
  - `Schema::stable_id()` hashes the path with 64-bit FNV-1a (`fnv1a_64`; RFC 9923, "The FNV Non-Cryptographic Hash Algorithm", Table 1 and section 2). The version isn't part of the id, so a type keeps its id across versions.
  - The tests check the published vectors from `test_fnv.c` in github.com/lcn2/fnv.
  - Registering a second reflected component with the same id is refused with `EcsError::DuplicateStableId`, naming both types and the path.
  - `world.component_by_stable_id(id)` finds the registered component.
- **Stable entity ids:** `StableId(u128)` is an opt-in component.
  - **Storage:** it's sparse; an instance of a prefab never copies it; and it reflects as 32 hex digits.
  - **The map:** its hooks keep a map from id to entity. Inserting one files the entity, replacing it refiles, and removing it or despawning unfiles. An id another entity already holds panics, naming both.
  - **API:** `world.give_stable_id(e)` returns the entity's id, drawing one if it has none: four 32-bit draws from a `Pcg32` seeded by `WorldConfig::seed` (default 0) on a stream of its own, redrawn if another entity holds it. `world.stable_id(e)` and `world.find_stable(id)` look ids up.

Tests: `tests/stable.rs`, native and Wasm, except the duplicate-id panic, which is native only, as the crate's other refusal tests are.

## JSON (`json`, Phase 3 step 4, first part)

**Decided** Nov 9 (`DECISIONS.md`, "ECS formats, step 4").

- **Codec:** the crate's own writer and reader, driven by a value's `Shape`, so there's no serde. `json::write(&value)` and `json::read::<T>(text)` take a reflected type; `to_json(value, shape)` and `from_json(text, shape)` take a value.
- **The general half lives in `engine-core`** (Nov 10; `DECISIONS.md`, "Track G resumes after the ECS merge"): the `Json` value, its parser and string quoting are `engine_core::json` (`docs/spec/core.md`, "JSON"). This module re-exports `Json` and `quote`, and its `parse` wraps the core parser to return `JsonError`.
- **Forms:** serde_json's usual ones.
  - A struct is an object with its fields in declared order.
  - A tuple struct with one field is that field, one with more is an array, and a unit struct is `null`.
  - A unit variant is `"Calm"`; a variant with data is `{"Angry": 3}` (one field), `{"Torn": [3, true]}` or `{"Lost": {"since": 12}}`.
  - An option is `null` or its value.
  - A map with string keys is an object; any other map is an array of `[key, value]` pairs.
  - An entity is its handle, `"12v0"`.
- **Numbers:**
  - Integers beyond ±2^53 are written as decimal strings.
  - NaN, inf and -inf are written as the strings `"NaN"`, `"inf"` and `"-inf"`.
  - A float is written as the shortest text that reads back as itself: an `f32` as the `f32` it is, and with an exponent from 1e16 up or below 1e-5.
  - The reader takes a number or a string for any of these.
- **Reading:**
  - A struct's fields may come in any order, but every field must be there and an unknown one is refused.
  - Maps are put in key order.
  - Nesting stops at 128 levels.
  - A syntax error gives its line and column, and a value error its path.
- **Entities:**
  - `world.entity_json(e)` writes `{"entity": "12v0", "stable_id": "...", "components": {...}, "opaque": [...]}`. `stable_id` appears only if the entity has one. Components are the ones it owns, by short name, in registration order. `opaque` names its unreflected components.
  - `world.set_entity_json(e, text)` sets each component under `"components"` as `set_value` would. Every one is read and checked first, so a bad one changes nothing.

Tests: `tests/json.rs`, native and Wasm.

## JSON Schema (`json`, Phase 3 step 4, second part)

**Decided** Nov 9 (`DECISIONS.md`, "ECS formats, step 4").

- **Calls:** `json::schema(&schema)`, `json::schema_of::<T>()` and `world.json_schema(name)` write a type's JSON Schema, draft 2020-12.
- **Top level:** `$schema` (`https://json-schema.org/draft/2020-12/schema`, JSON Schema Validation 2020-12, section 5), `title`, `description` from the docs, `x-path` and `x-version`, then the shape.
- **Shapes:**
  - Each shape's schema matches the JSON the writer produces.
  - An integer is bounded by its width, and one wider than 53 bits may also be a decimal string. A float may also be `"NaN"`, `"inf"` or `"-inf"`.
  - An entity is a string matching `^[0-9]+v[0-9]+$`. An option is `anyOf` its value or `null`.
  - A tuple is a closed array, using `prefixItems` with `items: false` (2020-12 release notes, "Changes to items and additionalItems").
  - A string-keyed map is an object of `additionalProperties`; any other map is an array of pairs.
  - A struct is an object: every field required, with `additionalProperties: false`. A tuple struct and a unit struct follow their JSON forms.
  - An enum is `oneOf` its variants' forms: `const` for a unit variant, and a one-key object otherwise.
- **Hints:**
  - A range becomes `minimum` and `maximum` on the numbers it bounds. It's carried through options, lists and arrays, since those keywords only constrain numbers (Validation 2020-12, section 6.2).
  - The other hints are `x-unit`, `x-step`, `x-slider`, `x-color`, `x-angle`, `x-hidden`, `x-readOnly` (with the standard `readOnly`) and `x-multiline`. Validators treat unknown keywords as annotations (JSON Schema Core 2020-12, section 6.5).
- **Not checked:** the output hasn't been run through an independent JSON Schema validator, which would be a new dependency.
- **Sources:** confirmed on the json-schema.org 2020-12 pages: the `$schema` URI, `prefixItems` and `items`, `minimum` and `maximum`, the meta-data keywords, unknown keywords as annotations, and `const`, `enum`, `required`, `minItems`, `maxItems` and `pattern`. `anyOf`, `oneOf` and `additionalProperties` appear in the core spec's section headings, but their definitions weren't read.

Tests: `tests/json_schema.rs`, native and Wasm.

## The binary format (`binary`, Phase 3 step 4, third part)

**Decided** Nov 9 (`DECISIONS.md`, "ECS formats, step 4").

- **Self-describing:**
  - `Writer::schema` records a component's stable id, version, path and shape. `Reader::schema` reads it back as a `SchemaRecord`.
  - A stored shape is a `StoredShape`, which owns its names, since they come from bytes. Old data decodes by it, without the old type, so a migration can take it from there.
- **Values:** `Writer::value` and `Reader::value` encode a value from its shape, little-endian:
  - bool, one byte;
  - an integer, its width, two's complement;
  - a float, its IEEE bits;
  - a string, a `u32` byte count then UTF-8;
  - an entity, its handle's `u64` bits;
  - an option, a tag byte then the value;
  - a list or map, a `u32` count then items, or each key then its value;
  - an array or tuple, its items;
  - a struct, its fields in schema order;
  - an enum, a `u32` variant index, then its fields.
- **Columns:** `Writer::column` and `Reader::column` hold one chunk's column: a count, then each value.
- **Damaged bytes:** the reader returns a `DecodeError` naming the byte where it found the problem, and never panics.
  - A count the remaining bytes can't hold is refused before anything is allocated for it. Every item is taken to be at least a byte.
  - Shapes and values nest at most 128 levels.
  - A seeded test feeds the reader 3,000 random byte strings.

Tests: `tests/binary.rs`, native and Wasm.

## Migrations (`reflect`, Phase 3 step 5)

**Decided** Nov 9 (`DECISIONS.md`, "ECS migrations, step 5").

- **A migration step:** `Migration { from, run }`, where `run` is `fn(Value) -> Result<Value, ReflectError>`, turns version `from`'s value into version `from + 1`'s. No old Rust types are kept.
- **Declaring:** on the type, with `#[component(version = 3, migrate(from = 1, with = health_v1), migrate(from = 2, with = health_v2))]`. The derive writes `Reflect::migrations()`.
- **Strict at registration:** a reflected component above version 1 needs exactly one step from each earlier version. A missing step is refused (`EcsError::MissingMigration`, naming it). So is a step from version 0, from the current version or above, or a second step from one version (`EcsError::StrayMigration`).
- **Running:**
  - `reflect::migrate::<T>(value, from)` and `world.migrate(name, value, from)` chain the steps up to the current version.
  - Data from a later version is refused: "Health was saved at version 4, newer than this build's 3".
  - A failing step names itself: "Health, migrating from version 1: hp: missing".
- **Helpers** on a struct value: `rename_field`, `add_field`, `remove_field` and `map_field`. Each errors clearly if the field is missing, or for `add_field`, if it's already there.
- **With the binary format:** old binary data decodes by its stored schema, then migrates; `tests/migrate.rs` reads a version 1 column into today's type.

Tests: `tests/migrate.rs`, native and Wasm. Earlier tests' version 2 fixtures gained a no-op step from version 1, as the strict policy requires.

## Saves (`save`, Phase 3 step 6, first part)

**Decided** Nov 9 (`DECISIONS.md`, "ECS saves, step 6").

- **Saving:** `world.save()` gives the world as bytes in the binary format. The same world always gives the same bytes. The layout:
  1. `AESV`, the save layout's version (1), the change tick and the stable-id generator's state;
  2. a table of every stored type's schema record, marked component or resource;
  3. every live entity's handle, in storage order;
  4. each chunk's reflected components, a column at a time, each with its enable bits;
  5. each reflected sparse component's holders and values;
  6. each reflected resource.
- **What's left out:** opaque components and unregistered resources. An entity with only opaque components is still saved, as an empty entity.
- **Resources:** `world.register_reflected_resource::<R>()` declares a resource type as reflected.
- **Loading:** `world.load(bytes)` builds the save in a world with no entities. Otherwise it's refused (`LoadError::NotFresh`).
  - **Types:** the world must register every saved component and resource type. An unknown one refuses the load, naming its stable path (`LoadError::UnknownType`). The engine's own `StableId` is registered by the load itself.
  - **Silent:** hooks, observers and reactive queries don't fire.
  - **Versions:** values saved at an older version are migrated; a newer one is refused.
  - **Entities:** every entity gets a new handle, and every entity a value names is remapped. One that wasn't saved becomes `Entity::DANGLING`, a handle that's never live.
  - **State:** the stable-id map is rebuilt, the change tick is raised to the saved one, and the stable-id generator carries on where it was.
  - **Bad bytes:** damaged or foreign bytes are refused (`LoadError::NotASave`, `UnsupportedFormat`, `Decode`).
  - **On an error,** the world is left partly loaded; drop it.
- **Still to come in step 6:** relations, the shared kinds, sleep and pending signals, and change ticks.

Tests: `tests/save.rs`, native and Wasm.

## Saved relations (`save`, `relation`, Phase 3 step 6, second part)

**Decided** Nov 9 (`DECISIONS.md`, "ECS saves, step 6").

- **Opting in:** `Relation::REFLECT` is `None` by default, which keeps a relation out of saves. A relation opts in with `Some(RelationReflection::of::<Friends>("game::Friends"))`, which needs its data to be `Reflect`. `()` reflects as an empty tuple, so a dataless relation opts in the same way. The path is the relation's stable path, hashed like a type's.
- **Built-ins:** `ChildOf` (`engine_ecs::ChildOf`) and `IsA` (`engine_ecs::IsA`) are reflected. So is the `Prefab` marker (`engine_ecs::Prefab`), so saves keep hierarchies and prefabs.
- **Saving:** a save stores each reflected relation with pairs in its type table, as its path and its data's schema record. Its pairs follow the sparse section: source and target by their place in the entity table, then the data.
- **Loading:**
  - Pairs are made after the components, so fragmenting marks land as usual.
  - An existing pair, such as the mirror of a symmetric one, gets its saved data set directly, so each side keeps its own copy.
  - A loading world registers its relations with `world.register_relation::<R>()`. An unregistered one refuses the load, naming its path. The load registers the built-ins itself.
- **Bytes:** a save is the same bytes for the same world. A loaded world may store its entities in another order, since relating fragmenting pairs makes archetypes in another order. Its save can then differ in bytes while holding the same world.

Tests: `tests/save_relations.rs`, native and Wasm.

## Saved special kinds (`save`, `reflect`, Phase 3 step 6, third part)

**Decided** Nov 9 (`DECISIONS.md`, "ECS saves, step 6").

- **Opting in:**
  - A shared component type opts in with `const REFLECT = Some(SharedReflection::of::<Team>())` on `SharedComponent`, which covers it as `Shared<T>` and as `ConstShared<T>`.
  - A chunk component type opts in with `Some(ChunkReflection::of::<Bounds>())` on `ChunkComponent`.
  - Both need the type to be `Reflect`, and both default to `None`, which keeps the type out of saves.
- **Stable ids:** each kind's id hashes the kind's name and the value type's path, such as `Shared<game::Team>`, so one type's kinds don't collide. Every `Reflection` now carries its stable id, and saves record it with `Writer::schema_as`.
- **Saving and loading:** the kinds go through the same per-chunk columns as other components.
  - A `Shared` value is set back with `set_shared`, so equal values are stored once again.
  - A `ConstShared` value is set back with `set_const_shared`, which regroups the rows' chunks.
  - A `PerChunk` value is set on the chunk each row lands in, after the chunk component is added if the row's new chunk lacks it.
  - If rows from two saved chunks land in one chunk, the last one loaded sets its value.
- **Registering for a load:** `world.register_shared::<T>()`, `register_const_shared::<T>()` and `register_per_chunk::<T>()`.

Tests: `tests/save_kinds.rs`, native and Wasm.

## Saved sleep and signals (`save`, `signal`, Phase 3 step 6, fourth part)

**Decided** Nov 9 (`DECISIONS.md`, "ECS saves, step 6").

- **Sleep:** `Asleep` is reflected (`engine_ecs::Asleep`), so it's saved in its chunk's column, and its enable bit says whether the entity is asleep now. A load registers it itself.
- **The step:** a save's header now carries the world's step, so delays count from the same place after loading.
- **Pending signals:**
  - A pending signal now keeps its entity and its payload, boxed with the payload's type, beside a typed delivery function. It was a closure, which a save couldn't read.
  - `world.register_reflected_signal::<P>()` declares a payload type as reflected.
  - A save writes each pending signal by its due step, then its send order: its payload type, due step, entity handle and payload. Saving with a pending payload of an unregistered type is refused (`SaveError::UnreflectedSignal`), naming the type.
  - Loading queues each signal again for the same step, with its entity remapped. A signal for an entity the save didn't hold does nothing when it's due.

Tests: `tests/save_signals.rs`, native and Wasm.

## Saved change ticks (`save`, Phase 3 step 6, fifth part)

**Decided** Nov 9 (`DECISIONS.md`, "ECS saves, step 6").

- **What's saved:**
  - each component column's chunk ticks (changed and added);
  - each row's ticks, for a component tracked per row;
  - each sparse value's ticks.
- **Loading:** once every row has landed, the saved ticks are written over the ones loading stamped. A chunk that gathered rows from several saved chunks takes the latest of their ticks. Ticks are written with `Chunk::set_ticks`, `Chunk::set_row_ticks` and `SparseSets::set_ticks_erased`, crate-only setters in `storage/` and `sparse`.
- **The world's change tick** is raised to the saved one, never lowered. Ticks that loading stamps and nothing restores, such as fragmenting relations' marks, then stay behind it.
- **Result:** `changed T` and `added T` asked since a tick from before the save answer as they would have. A fresh schedule's systems still see everything as changed on their first run, as on any new world.
- **Not saved:** resources' change ticks. A loaded resource reads as changed at the load.

Tests: `tests/save_ticks.rs`, native and Wasm.

## Delta snapshots (`snapshot`, Phase 3 step 7)

**Decided** Nov 9 (`DECISIONS.md`, "ECS snapshots, step 7"). This replaces the plan's copy-on-write chunks, since copying a chunk's bytes is unsound for components that own heap memory.

- **Taking them:** `Snapshots::new(SnapshotConfig { base_every })` (default 60). `take(&world)` adds the next snapshot: a base every `base_every`, and otherwise a delta of what changed since the last one.
- **What's held:** decoded values.
  - **Chunks:** a chunk whose column ticks or structural mark moved is held whole: its entities' handles, and each reflected column's values, enable bits, chunk ticks and row ticks. A chunk that emptied is held with no rows.
  - **Other parts:** a sparse set, relation or resource that changed is held whole.
  - **Signals:** every pending signal with a reflected payload is held in every snapshot. One whose payload type isn't registered is left out, since taking a snapshot can't fail.
- **Structural marks:**
  - One counter shared by every chunk, sparse set and relation store hands out marks: `storage::next_version` (an atomic add) and `current_version`.
  - A chunk takes one when it's made and whenever its row count changes. A sparse set takes one when a value is added or removed. A relation store takes one when a pair is made, removed or forgotten, or its data handed out to change.
  - A delta compares them, and column ticks, with what the last snapshot recorded.
- **Reading a snapshot:** `is_base`, `chunk_count`, `row_count` (what it cost, roughly), `types` (sparse components, relations and resources it holds) and `step`.
- **Still to come:** restoring and diffing are step 8, and the atomic add's cost is measured with step 12's benchmarks.

Tests: `tests/snapshot.rs`, native and Wasm.

## Restoring snapshots (`snapshot`, `save`, Phase 3 step 8, first part)

**Decided** Nov 9 (`DECISIONS.md`, "ECS snapshots, step 7").

- **Restoring:** `snapshots.restore(index, &mut world)` builds the world as it was at a snapshot, in a world with no entities that registers the same types.
  - **Merging:** the base before it and every delta up to it are laid over each other. A later chunk, sparse set, relation or resource replaces the earlier one, and the signals are the snapshot's own.
  - **Loading:** the merge is written in the save layout and loaded silently, as a save is.
  - **Refusals:** a world with entities (`LoadError::NotFresh`), and an index beyond the list (`LoadError::NoSnapshot`).
- **One writer:** `World::save` is now a base capture written by the same writer, `save::write_save`. The writer takes each type's schema from a registry world: for a save, the saving world; for a restore, the fresh one. An unregistered type is refused by its stable id.
- **Built-ins:** the engine's own types are registered by loading and restoring alike, through `World::register_builtins`.

Tests: `tests/restore.rs`, native and Wasm.

## Snapshot diff (`snapshot_diff`, Phase 3 step 8, second part)

**Decided** Nov 9 (`DECISIONS.md`, "ECS snapshot diff, step 8").

- **Calling it:** `snapshots.diff(from, to, &registry)` gives JSON for agents. `registry` names each type and gives its schema; it's the world the snapshots came from, or one that registers its types.
- **Shape:** `{"from", "to", "spawned", "despawned", "changed", "relations": {"added", "removed", "changed"}, "resources", "signals": {"sent", "delivered"}}`.
- **Naming:** an entity is named by its stable id when either snapshot gives one, and otherwise by its handle.
- **Entities:**
  - `spawned` gives each new entity with its components.
  - `despawned` gives names.
  - `changed` gives `{"entity", "component", "fields": [{"path", "from", "to"}]}`, listing only the fields that differ. Paths descend into structs (`stats.max`), lists, arrays and tuples (`tags[1]`). A value that changed shape, such as a list of another length, another enum variant or an option set or cleared, is given whole at its path. A component added or removed is `"added"` or `"removed"` with its whole value.
- **Relations:** each entry names its relation (`"relation": "game::Owes"`), its source and its target, with `data` when added and `from` and `to` when changed.
- **Resources:** `{"resource", "fields"}`, or added or removed whole.
- **Signals:** `sent` holds the pending signals only in the later snapshot, and `delivered` those only in the earlier one: `{"signal", "entity", "due", "payload"}`.
- **Order:** every list is sorted, so the same diff is the same text.

Tests: `tests/diff.rs`, native and Wasm.

## Rewind ring (`rewind`, Phase 3 step 9, `rewind` feature)

**Decided** Nov 9 (`DECISIONS.md`, "ECS rewind, step 9"). It's built only with the `rewind` cargo feature, off by default. `cargo xtask check-ecs` tests with it on and lints both with it on (native) and off (Wasm).

- **Making one:** `Rewind::new(RewindConfig { every, seconds, base_every }, world.step_hz())`. The default is every step, 5 seconds and a base every 60, which holds 300 at 60 Hz (`capacity`).
- **Recording:** call `record(&world)` once a fixed step. It takes a snapshot when the step is a multiple of `every` and isn't held yet, and says whether it took one.
- **When it's full:** the oldest snapshot is folded into the next, which becomes a base. Nothing is retaken from the world.
- **Base cadence:** it counts the snapshots since the last base, not places in the list, so folding and resuming keep it.
- **Scrubbing:** `view(index, &mut fresh)` restores a snapshot and keeps them all.
- **Resuming:** `resume(index, &mut fresh)` restores one, drops every snapshot after it, and records on from the restored world. The next snapshot is then a base, since a restored world lays its chunks out afresh.
- **Reading it:** `len`, `get`, `step_at`, and `diff(from, to, &registry)`, the JSON diff of two snapshots in the ring.
- **Refusals:** a bad index or a busy world is refused as by `Snapshots::restore`, and the ring is left as it was.

Tests: `tests/rewind.rs` (`required-features = ["rewind"]`), native and Wasm.

## Traits and templates (`template`, Phase 3 step 10, first part)

**Decided** Nov 9 (`DECISIONS.md`, "ECS templates, step 10").

- **Loading:** `world.load_traits_json(text)` and `world.load_templates_json(text)` each take a JSON list of named entries, `{"trait", "components", "systems"}` and `{"template", "parent", "traits", "overrides"}`. Keys other than those are refused, and so is a key given twice. Loading a name that exists replaces it, and every template recompiles. A load that leaves anything invalid changes nothing.
- **Defaults:** a trait's component defaults are whole values, checked as `set_value` checks them. Components are named as entity JSON names them, short or full. A shared, const-shared or per-chunk component is refused (`TemplateError::Kind`).
- **Compiling:**
  - **Traits:** a template gets its parent's traits first, then its own. A trait reached twice is taken once.
  - **Conflicts:** two traits giving the same component are refused (`Conflict`, naming both).
  - **Overrides:** applied root first, so a child's win. Each names a field by path: `Health.max`, `Bag.items[2]`, or a whole component (`Radius`). An override of a component no trait gives is refused (`NotGiven`). So are an unknown parent or trait, and a cycle (`Cycle`, listing its templates).
- **Reading:** `traits_json()` and `templates_json()` give every entry in name order, in the form they load from, so they round-trip. `template_json(name)` gives a compiled template: its traits and every component's value. `trait_names()` and `template_names()` list the names.

Tests: `tests/template.rs`, native and Wasm.

## Bulk spawns from templates (`template`, Phase 3 step 10, second part)

**Decided** Nov 9 (`DECISIONS.md`, "ECS templates, step 10").

- **Spawning:** `world.spawn_template(name, count)` makes `count` entities in the template's one archetype, a chunk at a time. Each row's components are written straight from the compiled values; sparse ones are filed beside them. Hooks, observers and reactive queries see the entities as they see any batch spawn.
- **Per-entity edits:** `world.spawn_template_with(name, count, |i, row| row.set(Pos(..)))` runs the edit before each row is begun, so a panicking edit leaves no half-written row. `TemplateRow::set` replaces the template's value with a typed one. Setting a component the template doesn't give panics, naming both.
- **Plans:** the archetype and column plan are found once per template, at its first spawn after a load, and dropped whenever traits or templates load. Entities spawned earlier keep their values.
- **Refusals:** an unknown name gives `TemplateError::UnknownTemplate` and spawns nothing.
- **How rows are written:** `Reflection` gains `row: Option<RowWriting>`, which writes a checked `Value` or a boxed typed value through the safe `BundleWriter`. Special kinds have none.

Tests: `tests/template_spawn.rs`, native and Wasm (the panic test natively only).

## Trait systems (`schedule`, Phase 3 step 10, third part)

**Decided** Nov 9 (`DECISIONS.md`, "ECS templates, step 10").

- **Naming:** `phases.name_system("avoid", Phase::PrePhysics, avoid)` names a system and its phase for traits' JSON to list. It keeps that name, so orders can name it.
- **Adding:** `Phases::build` first adds each named system that some loaded trait lists, to its phase, once, however many traits and templates list it. A named system no trait lists doesn't run. A trait loaded after a build adds its systems at the next build.
- **Refusals:** a trait listing a name nothing named fails the build with `ScheduleError::UnknownTraitSystem { trait_name, system, known }`, reported with `Phase::Input` since it has no phase.
- **Staying:** a system stays added even if the traits listing it are later replaced.

Tests: `tests/template_systems.rs`, native and Wasm.

## Reflection lint (`lint`, Phase 3 step 11)

**Decided** Nov 9 (`DECISIONS.md`, "ECS reflection lint, step 11").

- **Running it:** `world.reflection_lint()` returns a `ReflectionLint` of `findings` plus `opaque_on_purpose`. `to_text()` gives a readable list for the console, and `to_json()` gives `{"findings": [{"kind", "name", "field"?, "bytes"?, "why"}], "opaque_on_purpose": [...]}` for agents. Nothing fails on its own.
- **Findings**, by kind and each kind in registration order:
  - opaque components;
  - each `#[reflect(skip)]` field, as `field`, or `Variant.field` in an enum (`Reflect::skipped_fields`, which the derive writes);
  - resources present but not registered with `register_reflected_resource`;
  - registered relations with no `REFLECT`;
  - pending signal payloads not registered with `register_reflected_signal`;
  - row components over 1 KB (`LARGE_COMPONENT`).
- **Deliberate opt-outs:** a component marked `#[component(opaque)]` sets `Component::OPAQUE_ON_PURPOSE`. It's listed under `opaque_on_purpose`, not flagged.
- **Left out:** the engine's own types and relation marks.

Tests: `tests/lint.rs`, native and Wasm.

## Snapshot benchmarks (`benches/ecs-compare`, `--snapshots`, Phase 3 step 12)

**Decided** Nov 9 (`DECISIONS.md`, "ECS snapshot benchmarks, step 12").

- **Running it:** `cargo xtask bench-ecs --snapshots` runs `benches/ecs-compare/src/snapshots.rs`, engine-only, with at most 21 rounds; save, load and restore get 11.
- **The world:** 100,000 entities over three archetypes with reflected `Position`, `Velocity` and `Health`.
- **Gated, from 100,000 entities:** a delta with 1% of entities changed costs under 5% of a base, and 0% under 1%. At 10,000 they are reported only, since 1% there touches a whole chunk per archetype (owner, Nov 10).
  - The changed entities are a run at the start of each archetype, so 1% of entities touches about 1% of chunks.
  - Each delta follows a fresh, untimed base, so deltas don't pile up in memory.
- **Reported:**
  - deltas at 10, 50 and 100%, and the base;
  - save and load, with bytes per entity;
  - restoring 59 deltas after a base, each 1% changed;
  - spawning 10,000 from a template against `spawn_batch`.
- **Insert cost:** step 7's version counter is checked by rerunning the existing scenarios with `cargo xtask bench-ecs --check` against the saved baseline.

## The Rewind showcase (`examples/ecs-rewind`, Phase 3 step 13)

**Decided** Nov 9 (`DECISIONS.md`, "ECS Phase 3 showcase, Rewind, step 13").

- **The scene:** a market of 2,000 walkers from the Villager, Merchant and Guard templates, which inherit from Villager and override fields, over 10,000 still goods from one `spawn_template` call.
- **The timeline:** it scrubs the rewind ring back 3 seconds and forward again, diffs two of its snapshots, and resumes from 3 seconds back into a different future. Then it saves and loads, migrates a version-1 `Purse` save and runs the lint.
- **Running it:**
  - `cargo run -p ecs-rewind --bin ecs-rewind-window --release` for a window;
  - `cargo run -p ecs-rewind --bin ecs-rewind-shots --release [<folder>]` for the stills;
  - `cargo xtask web-rewind <folder>` for both web builds, checking their hashes agree and drawing each stage.
- **Keys:** left and right scrub, space resumes, T spawns a burst, S saves and L loads.
- **Tests:** `examples/ecs-rewind/tests/market.rs` (each stage's feature, panels fitting, determinism, stage goldens) and `tests/draw.rs` (layout).

## Agent service (`engine-ecs-agent`, Phase 4 step 1)

**Decided** Nov 9 (`DECISIONS.md`, "ECS Phase 4 plan" and "ECS agent service, Phase 4 steps 1 and 2").

- **The crate:** `engine-ecs-agent`, which depends only on `engine-ecs` and `engine-platform`. Its operations are transport-free, and the MCP server (step 9) is native-only.
- **Sending:** a transport sends requests through a `Handle`, from any thread, and each `send` gives a `Ticket` (`try_take`, `wait`). Requests wait in the service's inbox.
- **Serving:** the host calls `Service::serve(&mut world, &clock)` once a frame, after its fixed steps and before drawing. Requests are served in arrival order, each with the world to itself. Each starts only while the frame's budget (`AgentConfig::budget_ns`, default 2 ms) is left, and at least one is served every frame.
- **Jobs:** an op made with `Op::later` starts a `Job` instead of answering at once. After each frame's requests, running jobs advance, oldest first, with what's left of the budget; the first gets a piece at least, so a busy inbox can't starve it. Other requests go on being served meanwhile, so answers can arrive out of order, each matched by its request (`DECISIONS.md`, "ECS Gate 4 signed off"). `tx.preview` is one, and a session's commit is asked about once its dry run's job is done.
- **Reports:** each frame's `ServeReport` (served, waiting, used and over-budget nanoseconds) is kept for the last 600 frames, for the budget logs.
- **Limits:** `Limits::default()` is 1 MiB in, 4 MiB out, and pages of 100 rows, at most 1,000. Requests and responses over the limit are refused (`RequestTooLarge`, `ResponseTooLarge`).
- **Errors:** an unknown op and unparsable params are errors (`UnknownOp` with the known names, `BadParams`), never panics.
- **Operations:** `Service::register(name, Op::new(|context, params| ...))`. An op gets an `OpContext` (the world and the limits) and the params as parsed `Json`, and returns JSON text.
- **The ECS's JSON reader is public:** `engine_ecs::json::{Json, parse, quote}`, with `get`, `as_str`, `as_u64`, `as_bool`, `as_array`, `as_object`, `to_text` and `kind`. Since Nov 10 `Json` and `quote` are re-exports of `engine_core::json`.
- **Checks:** `cargo xtask check-ecs` formats, lints and tests `engine-ecs-agent` natively with the ECS crates.

Tests: `engine/ecs-agent/tests/service.rs`; `engine/ecs/tests/json.rs` for the public reader.

## Read operations (`inspect`, `engine-ecs-agent`, Phase 4 step 2)

**Decided** Nov 9 (`DECISIONS.md`, "ECS agent service, Phase 4 steps 1 and 2").

- **The world's views** (`engine_ecs::inspect`), each JSON text:
  - `schema_list_json()`: every component, resource and relation a game registered, with whether it's reflected. Components also give their kind and whether they're sparse.
  - `schema_json(name)`: one component's, reflected resource's or reflected relation's data JSON Schema.
  - `entity_get_json(entity)`: `entity_json` plus `"relations": {"out", "in"}` for its reflected relationships.
  - `query_json(dsl, fields, offset, limit)`: `{"total", "next", "rows"}`, where `next` is the next page's offset as text, or null. Fields are picked by the paths templates use, under their components (`{"Pos": {"x": 7}, "Bag": {"items[2]": 7}}`).
  - `parse_entity(text)`: reads `12v0`, or a 32-digit stable id.
  - Errors: `InspectError::Query` and `InspectError::Field`.
- **The agent's ops** (`register_reads`):
  - `schema.list`;
  - `schema.get {name}`;
  - `entity.get {entity}`;
  - `world.query {query, fields?, page?, cursor?}`. Pages default to `Limits::page_default` and are clamped to `page_max`.
- **Systems** join the schema list with `systems.graph` in step 4, since the schedule isn't in the world.

Tests: `engine/ecs/tests/inspect.rs`, `engine/ecs-agent/tests/reads.rs`.

## world.watch (`engine-ecs-agent`, Phase 4 step 3)

**Decided** Nov 9 (`DECISIONS.md`, "ECS world.watch, Phase 4 step 3").

- **Opening one:** `world.watch {query, fields?}` returns `{"watch", "total", "rows"}`, with the first page of current rows.
- **Polling:** `world.watch.poll {watch}` returns `{"watch", "changed", "entered", "left"}` since that watch's last poll. `world.watch.stop {watch}` ends it.
- **Finding changes:** change ticks narrow a poll to candidates, the query with a `changed` term for each component the fields name. A candidate is reported as changed only if its row differs from the one the watch kept, since ticks are per chunk unless a component tracks rows. With no fields, every member's row is compared.
- **Limits:** a watch unpolled for `AgentConfig::watch_idle_ns` (60 s) is dropped at the next serve. At most `max_watches` (16) are open at once, and the next is refused with the open ids.
- **Shared state:** `OpContext` now carries the service's config, its `AgentState` (open watches, and later steps' state) and `now_ns`, when the frame's serving began.
- **Rows:** the ECS gains `rows_json(entities, fields)`, which leaves out dead entities.

Tests: `engine/ecs-agent/tests/watch.rs`; `engine/ecs/tests/inspect.rs` for `rows_json`.

## systems.graph and profile.capture (`engine-ecs-agent`, Phase 4 step 4)

**Decided** Nov 9 (`DECISIONS.md`, "ECS Phase 4 plan" step 4).

- **The graph:** `Phases::graph_json(&world)`, and `Schedule::graph_json` for one schedule, give each phase's built steps in order: `{"phases": [{"phase", "built", "steps", "either_order"}]}`.
  - Each system step gives its name and kind (system or exclusive), its reads and writes by name (components, then resources), whether it records commands, and its runs and last and total nanoseconds.
  - A sync point is `{"sync": true}`. `either_order` lists, in words, pairs that touch the same data and opted out of an order.
- **The profile:** `Profile::to_json()` gives the window's steps, sync time, each system's numbers, chunk occupancy with its fill, each component's churn, and storage recommendations.
- **The ops:** `systems.graph` and `profile.capture` read the host's phases. A host passes them with `Service::serve_phases(&mut world, &phases, &clock)`. Through `serve`, without phases, the two ops fail and say why.

Tests: `engine/ecs-agent/tests/reads.rs`.

## Agent snapshots (`engine-ecs-agent`, Phase 4 step 5)

**Decided** Nov 10 (`DECISIONS.md`, "ECS agent snapshots and transactions, Phase 4 steps 5 and 6").

- **The ops:**
  - `snapshot.take` returns `{"snapshot", "step"}`, with the snapshot's index.
  - `snapshot.diff {from, to}` gives `Snapshots::diff`'s JSON.
  - `snapshot.clear` drops them all and returns `{"dropped"}`.
- **The cap:** an agent holds up to `AgentConfig::max_snapshots` (64); the next take is refused until cleared. Each is a delta on the one before, with a base every 60.

Tests: `engine/ecs-agent/tests/snapshots.rs`.

## Transactions (`edit`, `engine-ecs-agent`, Phase 4 step 6)

**Decided** Nov 10 (`DECISIONS.md`, "ECS agent snapshots and transactions, Phase 4 steps 5 and 6").

- **Edits** (`engine_ecs::edit`): `world.apply_edits(&edits, &resolve)` applies a JSON list of edits in order and returns an `EditRecord`. The edits are `set`, `insert`, `set_field`, `remove`, `spawn`, `spawn_template`, `despawn`, `relate`, `unrelate` and `set_resource`.
  - **Naming entities:** by handle or stable id, through `resolve`, or as `$0`, `$1` for entities this transaction spawned.
  - **Refusals:** `set` and `remove` need the component there. A refused edit rolls back the ones before it (`EditError::Refused`), and a malformed one is `EditError::Bad`, naming its index.
  - **The record:** each component, resource and pair touched, with its value before and after; what was spawned; and what was despawned, with its reflected components and pairs either way.
- **Undo:** `world.undo_edits(&record)` first checks that every touched value still equals its after-image and that every spawned entity lives. Otherwise it refuses with `EditError::Conflict`, naming the first difference. Then it restores values newest first, removes what was added, despawns what was spawned, and respawns despawned entities under new handles with their pairs, returning (old, new).
- **The dry run:** `world.preview_edits(&edits)` restores a snapshot of the live world into `empty_copy()`, a world with the same registries and no entities, applies the edits there, and returns the diff.
  - **In pieces:** `world.start_preview(&edits)` captures the world and starts the copy; `PreviewJob::advance(keep_going)` loads it a chunk at least per call, through the same resumable loader `World::load` uses, then applies the edits and diffs. `preview_edits` is a job run to the end. A job answers for the world as it was when asked: handles by their place among the live entities then, stable ids through the copy.
  - **Handles:** a fresh restore makes the nth live entity in storage order the copy's index n, so live names map in and out. Entities the edits spawned are named `new <handle>`.
  - **What runs there:** hooks run in the copy; observers don't, since the copy has none.
- **The agent's ops:**
  - `tx.preview {edits}`;
  - `tx.commit {edits, who?}`, applied at this sync point, returning `{"tx", "spawned", "despawned"}`;
  - `tx.undo`, which reverts the newest commit not yet undone and returns `{"undone", "despawned", "reverted", "restored"}`: the entities it spawned, now gone, the number of values put back, and despawned entities' new handles;
  - `tx.journal`, every entry newest first, or `tx.journal {tx}`, one entry with its diff.
  - The journal keeps 100 commits (`JOURNAL_KEPT`), each with who sent it, its edits, its diff and its record.

Tests: `engine/ecs/tests/edit.rs`, `engine/ecs-agent/tests/tx.rs`.

## Sessions, scopes and approvals (`engine-ecs-agent`, Phase 4 step 7)

**Decided** Nov 10 (`DECISIONS.md`, "ECS agent access, Phase 4 step 7").

- **The token:** `Service::token()` is this run's random 32-hex-digit token. `write_token_file()` writes it to `<temp>/agenticengine-agent-<pid>.token`, mode 0600 on Unix, for an agent's MCP config. Printing it is the host's job.
- **Sessions:** `Handle::open_session(token, who)` returns a `SessionId`, or refuses a wrong token, and `send_as(session, op, params)` queues as that session. `Handle::send` stays the host's own trusted channel, which never waits for approval.
- **Scopes:** an `Op` needs `Scope::Read` by default, set with `.scope(..)`. `tx.commit` and `tx.undo` need `Write`; `time.pause` and `time.step` (step 8) need `Control`.
  - A session's read is served at once.
  - A write waits for approval unless the session holds a standing allow.
  - Control waits until it's first approved, then holds.
- **The approvals list:** `Service::approvals()` and `Handle::approvals()` give it. Each `Approval` has an id, session, who, op, scope, a one-line summary and, for a commit, the dry run's diff. The game window draws it as a prompt, and the transport can put it to the chat.
- **Answering:** `approve(id, allow_session)` sends the request back to be served at the next frame. `allow_session` grants a standing allow for writes, and a control approval always holds for the session. `deny(id)` refuses the request.
- **Ending a session:** `revoke(session)` ends a standing allow. `close_session(session)` refuses the session's waiting requests, and its later ones.
- **Timeouts:** an approval unanswered for `approval_timeout_ns` (120 s) is refused as timed out.
- **Who sent it:** `OpContext::who` is the session's name, or "host", and `tx.commit` journals it.

Tests: `engine/ecs-agent/tests/access.rs`.

## time.pause and time.step (`engine-ecs-agent`, Phase 4 step 8)

**Decided** Nov 9 (`DECISIONS.md`, "ECS Phase 4 plan" step 8), with step 7's control scope.

- **The ops:** both are `Scope::Control`, so a session's first one asks for approval, which then holds. Both answer `{"paused", "steps_owed"}`.
  - `time.pause` pauses play, and `time.pause {"paused": false}` resumes it, dropping owed steps.
  - `time.step {count?}` owes the host `count` single steps, 1 by default, and is refused unless play is paused.
- **The host's side:** the service holds the state and the host honours it. Each frame the host checks `Service::is_paused()`; while paused, it runs a fixed step only when `take_step()` returns true. `time()` gives the state for the agent panel.

Tests: `engine/ecs-agent/tests/time.rs`.

## The MCP server (`engine-ecs-agent`, Phase 4 step 9)

**Decided** Nov 10 (`DECISIONS.md`, "ECS MCP transport, Phase 4 step 9").

- **Starting it:** `McpServer::start(&service, McpConfig::default())` serves on `127.0.0.1:7447/mcp` (`DEFAULT_PORT`), native only. Each service operation is a tool, with its description and argument schema from `tools.rs`.
  - `McpServer::write_token_file(&service)` writes `{"url", "token"}` to `<temp>/agenticengine-agent-<pid>.json`.
  - An error from `start`, such as a port in use, leaves the game running without the server.
- **Guards:** every request needs `Authorization: Bearer <token>` (401 otherwise). A non-local `Origin` gets 403, GET gets 405, and a POST without `Content-Length` gets 411. Each connection carries one request and one `application/json` answer.
- **2026-07-28 clients:** the version comes from `_meta` or `MCP-Protocol-Version`, and the two must agree (400, `-32020`).
  - `server/discover` gives the supported versions, the tools capability, instructions and serverInfo.
  - `tools/list` and `tools/call` carry `resultType`.
  - Each client name gets its own agent session.
- **Legacy clients (2025-11-25, 2025-06-18):**
  - `initialize` opens an agent session and mints an `MCP-Session-Id`. An unsupported version is answered with 2025-11-25.
  - Later requests need the session id: 400 without it, 404 for an unknown one. `notifications/initialized` gets 202, `ping` gets `{}`, and DELETE ends the session.
- **Tool results:** a result is text content, plus `structuredContent` when it's an object, with `isError` false. An operation's failure is `isError: true`, and an unknown tool is JSON-RPC `-32602`.
- **Chat approvals:** a 2026-07-28 client declaring elicitation whose `tools/call` needs approval gets `resultType: "input_required"` with an `elicitation/create` form (approve, allow this session, or deny) and a signed `requestState`.
  - The client's retry with `inputResponses` answers the approval, unless the game window answered first, and gets the result.
  - A forged `requestState` is refused.
  - Other clients' writes wait on the game window.

Tests: `engine/ecs-agent/tests/mcp.rs`, over loopback HTTP.

## The agent task suite and budget log (`engine-ecs-agent`, Phase 4 step 10)

**Decided** Nov 10 (`DECISIONS.md`, "ECS Phase 4 gate, task suite and showcase, steps 10 and 11").

- **The suite** (`engine/ecs-agent/tests/suite.rs`) runs real MCP clients over loopback against a scene that steps and serves each frame, as a game does. A scripted person approves from the game window when told to.
  - **Find and inspect:** `schema.list`; `world.query` with fields, paging and a cursor; `entity.get`; `systems.graph`; `profile.capture`.
  - **Preview, commit and undo:** `tx.preview` leaves the world as it was. A commit is approved once by chat elicitation and once by the game window, and `tx.undo` follows each. The journal names both clients.
  - **Watch and time:** `world.watch` reports the moving scene. `time.pause` holds it, `time.step 3` moves it, and play resumes.
  - **Refusals:** a bad token is refused, and an unanswered write times out. Denied writes, revoked allows and closed sessions are covered in-process by `tests/access.rs`.
- **The budget log:** `Service::budget_log_csv()` gives the kept frames' reports as `frame,served,waiting,used_ns,over_budget_ns`. Frame times against the 16.7 ms gate are measured in the showcase.

## Agent at the wheel (`examples/ecs-agent`, Phase 4 step 11)

**Decided** Nov 10 (`DECISIONS.md`, "ECS Phase 4 gate, task suite and showcase, steps 10 and 11").

- **The scene:** Phase 3's market plays live while a scripted agent, a session of the agent service, works through it on a 660-tick timeline:
  - it inspects with `schema.list`, `world.query`, `systems.graph` and `world.watch`;
  - it previews an edit: three villagers stride faster, and 50 guards come from their template;
  - it commits the edit once the scripted person approves, then polls the watch;
  - it undoes the commit, again once approved;
  - it pauses play (control, approved once), steps 3, resumes, and reads the journal.
- **The stills:** six stages: inspect, preview, approval, committed, undone, and paused and stepped.
- **Running it:**
  - `cargo run -p ecs-agent --bin ecs-agent-window --release` runs the window, with the MCP server on 127.0.0.1:7447 for a real agent. The URL and token go to the console and the token file.
  - `cargo run -p ecs-agent --bin ecs-agent-shots --release [<folder>]` renders the stills.
  - `cargo xtask web-agent <folder>` runs both web builds, which have no server.
- **Keys:** Y approves the waiting request, N denies it, and A approves it with a standing allow.
- **The panel:** the request log and the newest answer, the approval prompt, and the agent's serving time each frame against its 2 ms budget.
- **Changes to Rewind:** `ecs-rewind` gains `Market::world_and_phases`, `refresh_view` and a public `spawn_goods`. Its page entry points sit behind a default `page` feature, which `ecs-agent` turns off.
- **Tests:** `examples/ecs-agent/tests/scene.rs`. The stage goldens stay zero until reviewed.

## Warm restart (`engine-reload`, Phase 5 step 1)

**Decided** Nov 10 (`DECISIONS.md`, "ECS Phase 5, hot reload" and "ECS Phase 5 plan").

- **The crate:** `engine-reload` holds hot reload's three tiers, native only. Tier 3 is `engine_reload::warm`.
- **Saving:** `prepare(&world)` saves the world to `<temp>/agenticengine-restart-<pid>.save`. A game keeps camera and editor state as reflected resources, so the save holds them.
- **Relaunching:** `relaunch(exe, args, file)` starts the newly built binary with `--restore <file>` (`RESTORE_FLAG`), and the caller exits.
- **Restoring:** the new process finds the file with `restore_arg(std::env::args())` and loads it with `restore(&mut world, file)` into a fresh world that registers its types, before its first step. The file is removed once loaded, and kept when it doesn't load.
- **Errors:** `RestoreError` is `Save`, `Read`, `Load` or `Launch`.
- **Checks:** `check-ecs` formats, lints and tests `engine-reload` natively with the ECS crates.

Tests: `engine/reload/tests/warm.rs`. Relaunching a process is exercised by the showcase, not the tests. The 2 s target at 100K entities is measured with the showcase.

## Layout migration on load (`reflect`, `save`, Phase 5 step 2)

**Decided** Nov 10 (`DECISIONS.md`, "ECS Phase 5 plan").

- **Fitting:** after its migrations, a loaded value is fitted to its type's current shape by field name. This covers saves and warm restarts alike.
  - Fields the type no longer has are dropped.
  - Fields it gained take their value from the type's declared `Default`. A type declares it with `#[reflect(default)]`, which needs `impl Default`; the derive then writes `Reflect::default_value`.
  - A gained field with no default is refused as `ReflectError::Missing`, naming it, such as `PosNoDefault.w`.
  - A field whose type changed is refused by `from_value`, naming it.
- **What it covers:** fitting runs for components, sparse components and resources. Relation data and signal payloads keep strict shapes.
- **Version bumps:** a schema change with a version bump still needs its registered migration, as in Phase 3.

Tests: `engine/ecs/tests/layout.rs`.

## Systems from a dylib (`engine-reload`, Phase 5 step 3)

**Decided** Nov 10 (`DECISIONS.md`, "ECS tier 1, systems from a dylib, Phase 5 step 3").

- **What lives where:** the game's component and resource types live in a crate the host links and never reloads. Its systems live in a `cdylib`.
- **The dylib's side:** `engine_reload::export_systems!(register)` exports `agentic_build_id` and `agentic_register`. `register` adds ordinary typed systems with `Registrar::system(name, phase, system)`, so they keep their access sets and run in parallel.
- **Loading:** `GameLibrary::new(path)` names the built library, `changed()` says whether the file is newer than the one loaded (the host polls it each second), and `load(&mut world, &mut phases)` (re)loads. In order, `load`:
  1. copies the file to a fresh temp name;
  2. opens the copy, and refuses it unless its `build_id()` (a hash of the world type's `TypeId`) matches the host's;
  3. removes the old library's systems with `Phases::remove`, closes the old library, and registers the new systems;
  4. rebuilds the phases.
- **On an error:** before the swap (`Copy`, `Open`, `NoSymbol`, or `BuildMismatch`, which a warm restart picks up), the old library and its systems stay. On a `Build` error the swap has happened: the new systems are registered and the phases stay unbuilt until a fixed library loads.
- **Unloading:** `unload` takes the systems out and closes the library. A `GameLibrary` dropped with systems still registered stays open until the process ends rather than leave them pointing at unloaded code.
- **`unsafe`:** the crate denies it except in `os`, which holds the OS loader: `LoadLibraryW`, `GetProcAddress` and `FreeLibrary`, or `dlopen`, `dlsym` and `dlclose`.
- **The ECS's side:** `Schedule::remove(world, name)` and `Phases::remove(world, name)` take a system out, releasing what it registered.

Tests: `engine/reload/tests/dylib.rs`; `engine/ecs/tests/phases.rs` for removal. A reload with a built library is exercised by the showcase.

## Change the game while it runs (`examples/ecs-hotreload`, Phase 5 step 4)

**Decided** Nov 10 (`DECISIONS.md`, "ECS Phase 5 showcase, Change the game while it runs").

- **The scene:** Phase 3's market, with its systems from a library: `examples/ecs-hotreload/systems`, a cdylib built twice by `cargo xtask hotreload-libs` into `target/ecs-hotreload/v1` and `v2`. v1 is the market's own `wander` and `trade`, now public in `ecs-rewind`. In v2, walkers turn twice as often and merchants are paid double, through `ecs_rewind::sim::trade_with`.
- **The timeline:**
  - **Start:** the scene takes the market's built-in systems out and loads v1.
  - **Tick 180, tier 1:** v2 is copied over the watched file and reloaded.
  - **Tick 300, tier 3:** the world is saved through `engine_reload::warm` to a file, dropped, and restored into a fresh world (`Market::restart_into`), and the library's systems go back in.
  - **Tick 420, tier 2:** the save is loaded into a side world where `Stride` gained `boost` (`StrideNext`, same id), which takes its `Default`.
  - **The stills:** 120, 240, 360 and 480.
- **The window:** the systems crate's file is polled each second and reloaded when rebuilt, and R saves the world and relaunches the game with `--restore`.
- **The web:** tier 1 is desktop-only, so the market's own systems run and the panel says so. The warm restart goes through bytes in the page.
- **Running it:**
  - `cargo xtask hotreload-libs` builds both libraries;
  - `cargo run -p ecs-hotreload --bin ecs-hotreload-shots --release` renders the stills;
  - `cargo run -p ecs-hotreload --bin ecs-hotreload-window --release` runs the window;
  - `cargo xtask web-hotreload <folder>` runs the web builds.
- **Tests:** `examples/ecs-hotreload/tests/scene.rs` runs without the libraries. The stage goldens stay zero until reviewed.

## GPU nodes (`gpu_node`, Living Minds Phase 0 step 13)

**Decided** Nov 11 (`DECISIONS.md`, "Living Minds GPU nodes, step 13"; `docs/design/ecs.md`, "GPU nodes"). This is the scheduling half of GPU work. The crate still holds no window or GPU code.

- **`GpuNodes<D>`** is a resource: a queue of jobs for a device of type `D`, which this crate never names. The host decides what `D` is: a renderer's device and queue, a tensor library's device, or a stand-in in a test.
- **A system queues a job** with `nodes.submit(estimate_ms, |device: &mut D| ...)`, taking the queue as `ResMut<GpuNodes<D>>`. The estimate is what the job is expected to cost in milliseconds.
- **The host runs the queue** after the frame's render passes: `nodes.run_frame(&mut device)`, which returns a `FrameReport { ran, waiting, estimated_ms }`.
    - Jobs run strictly in the order queued, while their estimates fit the budget (`GpuNodes::new(budget_ms)`, `set_budget_ms`). The rest wait for the next frame.
    - The first job of a frame runs whatever its estimate, so one that could never fit doesn't block the queue.
    - A job never jumps past a bigger one ahead of it.
- **A result is a message.** A job returns a value of any `Send + Sync + 'static` type, and `deliver_gpu_results::<D>(&mut world)`, which the host calls at the start of a frame, sends each as a message of that type, in the order the jobs ran. A system reads it with `MessageReader<R>` the frame after the job ran, so no system waits on the GPU.
- **What is waiting:** `waiting()` and `oldest_wait_frames()`. A later governor reads these to decide when to move work back to the CPU.
- **A job that panics** is dropped and the panic carries on to the host, as a system's does. The jobs behind it still wait, and the queue goes on working.

**My judgment, not asked:**
- **An estimate or budget that is negative or not a number** counts as zero. A budget of zero runs one job a frame.
- **Nothing is measured.** The queue goes by estimates only; timing a job is the host's to do. The first-launch device benchmark that supplies estimates is Living Minds step 14.
- **The host makes two calls a frame,** `deliver_gpu_results` at the start and `run_frame` after rendering. The scheduler doesn't call them itself, since it has no device.

**Not built:** the governor that moves work to the CPU; GPU-resident columns; a job's measured time fed back into its estimate.

Tests: `tests/gpu_node.rs`, with a stand-in device. A real GPU job through a node is `engine/minds-nn/tests/gpu_node.rs`.
