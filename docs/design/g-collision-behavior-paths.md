# Track G, wave 1: collision (M8), behavior (M11) and pathfinding (M12): design questions

**Status: Open.** Written Nov 9, 2026 for the owner to answer before any of these modules is built (`CLAUDE.md` rule 2). Nothing here is decided. "My recommendation" and "my judgment" mark my own proposals. Facts about other engines, papers and crates cite the page I opened, listed under Sources as [S1] to [S24]. Where I couldn't confirm something it says "not confirmed".

Context:
- The modules plan, `docs/design/game-modules-plan.md`, approved Nov 9: M8 goes in "a new physics crate, as Phase 4's layer 5 plans"; M11 and M12 go in "a new behavior crate, as layer 7 plans".
- The boundary test (approved Nov 9): a metroidvania could use each module unchanged, with only its settings passed in.
- The motivating game is harvest-1621:
    - a first-person 2.5D hunt where the player roams a small area without walking through scenery;
    - animals with senses, flocks and herds (M13, wave 2, built on M11);
    - an angled three-quarter kitchen where one chef moves between counters;
    - villagers who walk to tables.

Rules that shape every answer:
- **Pure step:** `step(world, dt, input)` runs at a fixed rate with injected randomness (`SPEC.md`, principle 1).
- **Fat-struct world:** one struct per entity in a growable `World<E>`, and systems that declare their reads and writes (`SPEC.md`, principle 2; `DECISIONS.md`, "Phase 2 plan", "World", "Scheduler").
- **Settings are passed in** (principle 3).
- **Deterministic gameplay math** (principle 5):
    - f64 with exactly rounded operations;
    - std's `sqrt`;
    - transcendentals only through `engine_core::math` (libm `=0.2.16`), with std's trig banned by clippy (`docs/spec/core.md`, "Math functions").
- **Replays:** each build reproduces its own replays exactly. Native and wasm may differ, and the shared goldens stay until they first diverge (`DECISIONS.md`, "Web and native no longer have to match", Nov 4; `CLAUDE.md` rule 5).
- **Track G tests:** written first but not run until 3b-GI is code complete. Commits are marked untested and each stages only its own files (`DECISIONS.md`, "Track G working rules", Nov 9).
- **Folder layout:** one crate per layer under `engine/<layer>/` (`DECISIONS.md`, "Folder layout", Oct 30).

---

## M8 Collision and movement (SPEC layer 5, Physics)

### 1. What exists, and what Meat Grinder offers

**In this repo:**

| Piece | Where | Notes |
| --- | --- | --- |
| Box-versus-tile movement, one axis at a time, stopping flush at a tile edge | `examples/sample-game/src/lib.rs`, `move_axis` 455-488 and `physics` 490-499 | Game code. The sample game kept physics out of the engine on purpose ("physics is Phase 4", `DECISIONS.md`, "Sample game") |
| Tile solidity, with outside the level counting as solid | same file, `Level::solid` 243-249, `covered` 252-257, `any_solid` 259-263 | f64 positions, `floor` and `ceil` to tiles |
| Box overlap where touching edges don't count | same file, `Entity::overlaps` 178-183 | The same rule as Meat Grinder's `overlaps` |
| Deterministic math, hash, PCG32 and `StateHash` | `engine/core/src/math.rs`, `hash.rs`, `rng.rs`, `state_hash.rs` | Gameplay math is ready |
| Rectangles | `camera::Bounds` (`engine/core/src/camera.rs:134`), `viewport::Rect` (platform), `scene::Rect` (render) | No vector type, collider, AABB or spatial structure in `engine-core`. Positions are `(f64, f64)` tuples |

Nothing in the engine detects or resolves collisions today.

**In Meat Grinder (read only).** M is master, `MeatGrinder-reuse-research`. W is the gore-engine working copy, whose `engine/` folder is untracked, so its line numbers are working-tree lines checked Nov 9.

| What | Where | Verdict for M8 (my judgment) |
| --- | --- | --- |
| Hitbox shrink and overlap, touching edges not counting | M `src/game.js:549-563` | Lift the overlap rule and the shrink as a setting (source-map: "Lift") |
| Rotated-box bounds | M `src/corpse.js:28-37` | Useful later for M9's rotated hurtboxes |
| Jump kernel: coyote, buffer and hold, exact for constant gravity | M `src/game.js:888-946`, with `onSolidFloor` 879-886 | Only if the platformer layer comes now (M8-Q7) |
| Hashed uniform grid broadphase: flat `head`/`next` arrays, cells of the largest diameter, 3x3 neighbor scan, pair `j > i` | W `engine/gore/solver.js:811-842`; contact 844-862 | The technique for M8's dynamic grid. It hashes cell coordinates by XOR of `Math.imul` with two large constants into a power-of-two table |
| Kinematic convex colliders the game moves, pushing particles out through the nearest edge | W `engine/gore/solver.js:864-909`; header of W `engine/gore/actors.js:1-37` | A soft-body technique; not needed for solids and actors |
| Floor with friction | W `engine/gore/solver.js:739-809` | Gore-specific |

The XPBD gore engine itself is Phase 4's port and is not part of M8.

### 2. Open questions

**M8-Q1. Which plane, and is height needed?** (This is the plan's first M8 question.)

| Option | What it means | Trade-offs |
| --- | --- | --- |
| A. One 2D collision plane whose axes the game names | The engine works in `(a, b)`. The hunt and kitchen map them to floor x and depth, and a metroidvania maps them to side-view x and y | Simplest. One code path serves both genres. Nothing can be stepped over or under |
| B. A 2D plane plus a height interval per collider | Colliders also carry `[z0, z1]`, and they only block when the intervals overlap | Low fences, tables you can't walk through but can shoot over, and arrows at depth (M9). More to test |
| C. Full 3D AABBs | Three axes everywhere | Nothing in either game needs it, and it costs the most |

My recommendation: **A now**, with the collider type leaving room for B's interval as an optional field. M9 (wave 2) decides whether projectiles need B.

**M8-Q2. The movement model.**

| Option | What it is | Trade-offs |
| --- | --- | --- |
| A. Thorson's solids and actors [S1] | Actors move and never end inside a solid. Solids move only by `Move` and always reach their target, carrying riders and pushing actors. A squish runs when an actor is pushed into another solid [S1] | Phase 4 already names "solids and actors", and the research summary cites it (`docs/research.md`). No forces, mass or rotation: exactly what both games need |
| B. A rigid-body solver: Rapier 2D, or our own | Impulses, mass and rotation | Far more than the brief needs. Rapier is cross-platform deterministic only with `enhanced-determinism` on, the same construction and insertion order, `simd8` off, and trig through nalgebra's traits [S5]. That last rule fits awkwardly with our libm rule (my judgment) |
| C. Overlap then push-out | Move freely, then push out of whatever overlaps | Tunnelling at speed, and the result depends on the order of resolution. Meat Grinder's colliders do this for particles (W `solver.js:864-909`), not for gameplay actors |

My recommendation: **A**.

**M8-Q3. Positions and numbers.** Thorson: "All collider positions, widths, and heights are integer numbers", with a float remainder that the move accumulates, so motion happens in whole units [S1].

| Option | Trade-offs |
| --- | --- |
| A. Integer positions in a unit the game sets, plus an f64 remainder per actor | Overlap tests are exact integer compares, and "never overlaps a solid" can be tested exhaustively. It is pixel-precise when the unit is a pixel (Phase 4's wording). The game picks finer units for a floor plane, for example 1/16 px (my judgment). The remainder needs only `+`, `-` and `floor`, which principle 5 allows |
| B. f64 positions with exact-float rules, as the sample game does | No conversion and no unit to choose. Contacts land on rounded edges (`floor(...) * TILE - size`), so "flush" holds only as far as rounding goes, and invariants are harder to state |
| C. Fixed point through the `fixed` crate (`fixed` 1.31.0, MIT OR Apache-2.0) | Exact. It has no `sin`, `cos`, `pow`, `log` or `exp`, and points to the separate `cordic` crate for those [S7]. That splits gameplay math in two against the decided f64 rule (`docs/spec/core.md`), and needs approval (rule 4) |

My recommendation: **A, with `i32` coordinates** (my judgment: ±2^31 units is enough at 1/16 px).

**M8-Q4. How a move is computed.** Thorson steps one pixel at a time and stops at the first solid [S1].

| Option | Trade-offs |
| --- | --- |
| A. Unit by unit, as Thorson does | Obviously right. The cost grows with speed divided by the unit, which matters with a fine unit |
| B. A swept move per axis: the nearest blocking edge among the broadphase candidates of the swept box | One query per axis. Unit stepping in tests is the reference it must match exactly |

My recommendation: **B, tested against A as the reference.** Moving x and then y gives sliding along walls, as the sample game does (`move_axis`).

**M8-Q5. Shapes and solids.**

| Option | Trade-offs |
| --- | --- |
| A. AABBs only, as in TowerFall and Celeste [S1] | Simplest and exact with integers. Round animals collide as boxes |
| B. A plus a solid-tile map, a grid of solid cells loaded from rows or an image | Levels and kitchens are mostly tiles. The sample game already treats outside as solid |
| C. B plus circles | Rounder feel for animals and villagers on a floor. Circle-versus-box needs `sqrt` (allowed) and loses pure-integer exactness unless distances are compared squared, which keeps it exact (my judgment) |
| D. Convex polygons and capsules (Parry-style [S6]) | General, much more code. `parry2d` 0.31.1 is Apache-2.0 and depends on glam [S6]. Whether an f64 variant exists is not confirmed |

My recommendation: **B.** Circles only if a render shows boxy movement reading wrong.

**M8-Q6. Do actors block each other?** Thorson's article doesn't say (not confirmed either way) [S1].

| Option | Trade-offs |
| --- | --- |
| A. No. Actors overlap, and the engine offers overlap queries with layer and mask filters | Matches solids and actors. Villagers would pass through each other unless steering separates them (M13 or the M12 follower) |
| B. Soft separation: overlapping actors are pushed apart a little each step, in handle order | Crowds look natural, but it is a second solver whose results depend on order |
| C. Actors are solids to each other | Hard blocking. Deadlocks in doorways |

My recommendation: **A.** Separation is steering, which belongs with flocking (M13).

**M8-Q7. Moving solids, riding and squish, and the platformer layer: now or after the game?** The plan asks whether Phase 4's platformer movement comes now.

| Option | Trade-offs |
| --- | --- |
| A. Static solids now; moving solids and the platformer kit (gravity, Meat Grinder's coyote, buffer and hold) after harvest-1621 | Smallest wave 1. harvest-1621 has no moving platforms that I know of; its brief wasn't opened here, so that is not confirmed |
| B. Static and moving solids now (carry, push, squish as an event [S1]); the platformer kit later | Moving solids are the hard part of [S1]. Doors or carts that push would need them |
| C. Everything now | Serves the metroidvania early, at the cost of the Nov 26 date |

My recommendation: **A**, with the moving-solid API sketched so it is added later without breaking anything.

**M8-Q8. The broadphase.**

| Option | Trade-offs |
| --- | --- |
| A. A uniform grid as a dense array over the level's bounds | `SPEC.md` names a "broadphase grid". O(1) cell lookup. Iteration order is easy to make fixed. Needs bounds, and memory grows with area. Small areas suit it |
| B. A spatial hash: a grid hashed into a fixed table | Unbounded worlds. Meat Grinder uses one (W `solver.js:811-842`). Teschner et al. proposed optimized spatial hashing for collision of deformable objects (VMV 2003; seen through its listing and abstract, full text not opened) [S2]. Hash collisions add false candidates |
| C. Sweep and prune | Sorts interval ends on axes and exploits temporal coherence with an insertion sort [S3]. Weak when many things line up on one axis (my judgment; [S3] doesn't say) |
| D. A dynamic AABB tree, as Box2D does | "A hierarchical AABB tree" kept balanced by rotations, good for ray casts and region queries [S4]. The most code, and its tree shape depends on insertion order |

My recommendation: **A**, as two grids:
- a static grid built once from the solids;
- a dynamic grid of actors rebuilt each step, using Meat Grinder's flat head and next arrays.

Query results come back sorted by handle, so neither the order of iteration nor the cell size can change the outcome. B can sit behind the same query API if a world outgrows its bounds.

**M8-Q9. How it fits the fat-struct world.**

| Option | Trade-offs |
| --- | --- |
| A. Engine types as fields in the game's entity struct, plus a solids resource | The entity struct holds `Actor { pos: [i32; 2], size, remainder, layer, mask }`. The game state holds `Solids` with its grid. Systems call `move_x` and `move_y`, which return what was hit. Fits principle 2: the engine owns no entities |
| B. A separate physics world keyed by `Handle` | Like Rapier. The game syncs two worlds, and despawns must be mirrored |
| C. Generic over a trait the entity implements | No fixed field layout. Generic code is harder for agents to read (my judgment) |

My recommendation: **A.** Hits come back as return values, and the game sends its own events.

**M8-Q10. Vector types.** `engine-core` has no 2D vector (section 1).

| Option | Trade-offs |
| --- | --- |
| A. Small own types in `engine-core` (`Vec2` f64, `IVec2` i32) with `StateHash` | No dependency. A step in core, before M8 |
| B. Keep tuples and arrays | No change, but more verbose |
| C. `glam` | A dependency to approve. It is f32-first (not confirmed for f64 here) |

My recommendation: **A**, shared by M8, M11, M12 and M13.

**M8-Q11. Crate name and home.**

| Option | Trade-offs |
| --- | --- |
| A. `engine-physics` at `engine/physics` | Matches layer 5's name, and the gore port joins it later |
| B. `engine-collision` now, gore as its own crate later | Smaller crates; layer 5 split in two |

My recommendation: **A**, as the plan proposes.

### 3. Dependencies implied

None if the recommendations are taken. Options needing approval (rule 4):

| Crate | Licence |
| --- | --- |
| `rapier2d` [S5] | not confirmed for rapier; Rapier's determinism page doesn't state one |
| `parry2d` 0.31.1 [S6] | Apache-2.0 |
| `fixed` 1.31.0 [S7] | MIT OR Apache-2.0 |
| `glam` | not opened |

### 4. Proposed steps

Each step is one change. Tests are written first and run once 3b-GI is code complete (Nov 9 rule). Goldens run native and wasm.

0. **`Vec2` and `IVec2` in `engine-core`**, only if M8-Q10 is A.
    - Tests: arithmetic, the `StateHash` bytes, and a lint check that no std trig is used.
1. **Crate `engine-physics` with `Aabb` (i32):** overlap where touching edges don't count, and the hitbox shrink as a setting. Also creates `docs/spec/physics.md` (rule 8).
    - Tests: an overlap truth table, including touching and zero size; the shrink cases from Meat Grinder's `hitbox`; the `StateHash` bytes.
2. **`Solids` (boxes and a tile map) with the static grid; `query(aabb, mask)`, sorted.**
    - Tests: query equals brute force on 10,000 seeded PCG32 cases; the result doesn't change with cell size; outside the bounds counts as solid when set.
3. **The actor's `move_x` and `move_y` with remainder (Thorson [S1], swept per M8-Q4).**
    - Tests: equals a unit-stepping reference on seeded random cases; never ends overlapping a solid; the remainder keeps fractions exactly (for example 0.25 per step); sliding along a wall; the hit report names the solid.
4. **Dynamic actor grid and actor overlap queries with layer and mask** (the base for M9's hitboxes and hurtboxes).
    - Tests: equals brute force; sorted; a despawned handle never returned.
5. **Replay golden:** a kitchen-like room, one chef and 40 wanderers driven by `Pcg32`, for 600 steps, hashed every 60, native and wasm.
6. **Moving solids, riding, push, squish**, if M8-Q7 is B or C.
    - Tests: Thorson's cases [S1]: carry, push beats carry, the solid not colliding with what it moves, squish emitted.
7. **Demo:** an example with a debug view of boxes, grid and contacts, natively and on the web; the demo checklist and an independent review; then the demo document (rule 9).

---

## M11 Behavior (SPEC layer 7)

### 1. What exists, and what Meat Grinder offers

- **In this repo:** nothing in the way of decisions.
    - Usable: `Schedule` (a brain tick is one system with declared reads and writes), `Events` and `Outbox` for what a decision triggers, `Track` and `Playhead` for timed acts, `Ease` (33 curves as data), `hash::hash3` for stateless randomness, and `Pcg32`.
    - The sample game's enemy patrol is a fixed back-and-forth (`examples/sample-game/src/lib.rs`, `patrol`, 501-513).
- **In Meat Grinder:** no decision system. A search over `src/`, `engine/gore/` and `tools/` for chase, steer, pathfind, wander, flee and behavior found only:
    - the difficulty director, `steerNext` (B `src/combos.js:46`), which is spawning, not agent AI;
    - the Butcher's pose, derived purely from game state (B `src/butcher.js:87`, `butcherPose`);
    - the gameplay bot (B `tools/media/bot.js:43`, `createPlanner`), which plans each jump by simulating copies of the deterministic game. That makes it a *pattern* for planning and for Phase 4's gate, "a trained NPC clears a test level", not code for M11.

### 2. Background (cited)

- **Behavior trees:**
    - Colledanchise and Ögren call them "a very efficient way of creating complex systems that are both modular and reactive" [S8].
    - Game AI Pro's overview: their strength is simplicity, behaviors can be "completely unaware of each other", and a child "could be run based on a utility system-type selector". Running from the root each time costs more than a finite-state machine [S9].
    - Champandard and Dunstan describe second-generation trees: tree structure shared between entities, per-instance task data kept apart, nodes laid out in one block, and an event-driven scheduler with a SUSPENDED status instead of traversing from the root every frame [S10].
- **Utility:**
    - It "measures, weighs, combines, rates, ranks" considerations and suits many competing continuous inputs (The Sims is the example).
    - It is "somewhat unpredictable" and "challenging to tune", so scripted moments need overrides [S9].
- **Both together:** Merrill adds a utility selector to an existing tree, because trees are "poor at modeling analog concepts such as uncertainty over multiple valid options" and their priority is static [S11].
- **Further reading listed by Game AI Pro but not opened here:** Dragon Age: Inquisition's utility scoring (Hanlon and Watts), Lewis on considerations, and Dill's dual utility [S12].
- **Rust crates (options only):**
    - `bonsai-bt` 0.14.0 (MIT): Sequence, Select, While, WhenAll and others; a string-keyed `HashMap` blackboard in its example; optional serde [S13].
    - `big-brain` 0.22.0 (Apache-2.0): utility AI built on Bevy's ECS, which this engine doesn't use [S14].

### 3. Open questions

**M11-Q1. The decision model.**

| Option | Trade-offs |
| --- | --- |
| A. Behavior trees only | Readable, debuggable, sequences come easily (walk to table, sit, eat, leave). Analog choices such as hunger against fear need duplicated branches [S11] |
| B. Utility only | Natural for animals weighing grazing, alertness and fleeing [S9]. Sequences are awkward, and tuning is hard [S9] |
| C. Behavior trees with a utility selector composite (Merrill [S11]) | Sequences where order matters and scores where it doesn't, in one structure |
| D. C plus planning (GOAP or HTN) | `SPEC.md` layer 7 lists planning. Neither game asks for it yet |

My recommendation: **C.** Planning and the neural-net brain wait (the plan already says the brain waits).

**M11-Q2. Authoring as data.**

| Option | Trade-offs |
| --- | --- |
| A. Rust values: a tree built from engine node enums by builder functions, with leaves naming the game's own action and condition enums | No loader or dependency. Agents edit Rust. Checked at `build()` like `Schedule` |
| B. A data file (RON or JSON through serde) | Hot reload and non-code editing. Adds serde and a format (rule 4) |
| C. Our own small text format | No dependency, but a parser to own |

My recommendation: **A now**, with node types kept plain (no closures) so B can be added later without changing them.

**M11-Q3. How leaves act.**

| Option | Trade-offs |
| --- | --- |
| A. Callbacks with `&mut` game state | Direct, but mutable borrows while iterating the world, and hidden writes the schedule can't declare |
| B. Intents: the tree picks a leaf, the leaf's game enum value is written to the entity as its intent, the game's own systems carry it out and set its status, and the tree reads that status next step | Systems own behavior and entities stay data (principle 2). Every write is declared. One step of latency on status |
| C. Trait objects per node | Flexible, hard to hash and to state-hash |

My recommendation: **B.** Conditions and utility inputs are read-only game functions over `(&E, &S)`.

**M11-Q4. Ticking and per-entity state.**

| Option | Trade-offs |
| --- | --- |
| A. Tick from the root every step, with running-node memory | Simplest. Reactive by construction. Costs more per tick [S9] |
| B. Event-driven, second generation [S10] | Cheaper with many agents. Harder to trace on a call stack [S10] |
| C. A at a lower rate per agent (every N steps, staggered by slot) | Cheap and still deterministic |

My recommendation: **A first**, with the shared-tree and per-instance-state split from [S10]:
- one immutable `Tree` shared by every animal of a kind;
- a small `BrainState` field in the fat struct.

C is a setting if the timing harness shows a need. B waits for a measurement.

**M11-Q5. A blackboard?**

| Option | Trade-offs |
| --- | --- |
| A. None: the game's entity and state structs are the blackboard | Typed, hashed by the game's `StateHash`, no strings |
| B. An engine key-value blackboard, as in `bonsai-bt`'s example [S13] | Generic, but stringly typed and a second state to hash |

My recommendation: **A.**

**M11-Q6. Randomness and ties.**

| Option | Trade-offs |
| --- | --- |
| A. A `Pcg32` stream per brain | Isolated per entity, with 16 bytes each |
| B. One shared stream in slot order | Adding one animal changes every later draw |
| C. Stateless: `hash3` of (seed, entity slot, step) and the node's index (`engine_core::hash`) | No state, isolated per entity, trivially replayable |

My recommendation: **C.** Equal utility scores break by child order, never by float noise.

**M11-Q7. Utility considerations and curves.**

| Option | Trade-offs |
| --- | --- |
| A. Inputs normalized to [0, 1], shaped by the engine's `Ease` functions or piecewise-linear tables, combined by product with a weight per option | Reuses tested curves. Product means any zero vetoes |
| B. A, combined by weighted sum | No veto, needs explicit gates |
| C. Dual utility (Dill [S12], not opened): a rank, then a weight | Designer-friendly priority tiers. How it works is not confirmed by me |

My recommendation: **A** (my judgment), with an optional per-option bonus for the running option, to stop dithering between two options (my judgment).

**M11-Q8. Node set for the first step.** My recommendation:
- **Composites:** sequence and selector, each with or without memory; a reactive selector that aborts a lower-priority running child; the utility selector; a weighted random selector.
- **Decorators:** invert, succeed, repeat N, cooldown and timeout in step counts (not seconds, so they stay exact).
- **Parallel** waits unless a game asks for it.

Options: this set (A), a larger set matching `bonsai-bt`'s list [S13] (B), or a minimal sequence and selector only (C).

**M11-Q9. Tracing for agents and debugging.** Options:
- A: a text trace per brain per step (path of nodes, statuses, scores), like `Schedule::plan()`;
- B: a ring buffer of the last N decisions;
- C: none.

My recommendation: **A**, available on demand and never part of the state hash.

**M11-Q10. Crate.** Options:
- A: `engine-behavior` at `engine/behavior` holding M11, M12 and M13 as modules, as the plan proposes;
- B: separate crates per module.

My recommendation: **A.** The session that starts first creates the crate. M12 adds a `path` module and needs nothing from M11.

### 4. Dependencies implied

None if the recommendations are taken. Options needing approval:

| Crate | Licence | Note |
| --- | --- | --- |
| `bonsai-bt` 0.14.0 [S13] | MIT | |
| `big-brain` 0.22.0 [S14] | Apache-2.0 | Needs Bevy, so in practice it doesn't fit |
| `serde` and a format | not opened | Only if M11-Q2 is B |

### 5. Proposed steps

Each step is test-first; tests run after 3b-GI is code complete.

1. **Crate and tree data:** node enums, a builder, and `build()` returning every error. Creates `docs/spec/behavior.md`.
    - Errors it catches: an empty composite, a utility selector without considerations, an unreachable child.
    - Tests: each error, and the `plan()` text.
2. **Ticking with `BrainState` and intents (M11-Q3 B).**
    - Tests: a truth table per composite across Success, Failure and Running over steps; the reactive abort; memory versus no memory; status read back one step later; `StateHash` of `BrainState`.
3. **Utility selector, considerations and curves.**
    - Tests: exact scores for known inputs; the veto by zero; ties by order; the running-option bonus; curves equal `Ease` outputs.
4. **Random nodes through `hash3`.**
    - Tests: the same seed gives the same choices; frequencies within bounds over 100,000 draws; adding an entity doesn't change another's draws.
5. **Decorators in step counts** (cooldown, timeout, repeat).
    - Tests: exact step boundaries.
6. **Trace.**
    - Tests: snapshot text; tracing on and off gives the same state hash.
7. **Replay golden:** 60 animals with a graze, alert and flee tree reacting to a scripted "player" point, 600 steps, native and wasm. Positions move by plain velocity, or through M8 if it is done.
8. **Demo:** a debug view of each brain's active node over the herd; the checklist, review and demo document (rule 9).

---

## M12 Pathfinding (SPEC layer 7)

### 1. What exists, and what Meat Grinder offers

- **In this repo:** nothing. The sample game's tile grid (`Level`, `examples/sample-game/src/lib.rs` 205-290) shows the shape of input a grid search would take.
- **In Meat Grinder:** no pathfinding. The search in M11 section 1 found none. The runner never needed it.

### 2. Background (cited)

- **Red Blob Games on choosing a search:**
    - BFS and Dijkstra give paths to or from all locations. For one destination, "Prefer A* in most cases" [S15].
    - A* is optimal when the heuristic "is never larger than the true distance" [S15].
    - The algorithms "work on non-grids too", including platformer states with jumps as edges [S15].
    - Fewer nodes make A* faster, and navigation meshes are "the walkable regions of the map" [S17].
- **Flow fields:** a BFS from the goal gives "the shortest path from every location", for every unit at once, instead of one A* per unit. With varying costs it becomes Dijkstra's [S18].
- **Flow field tiles (Supreme Commander 2, Emerson [S19]):**
    - cost fields of 8 bits, with 255 for walls;
    - integration and flow fields per 10x10 sector;
    - A* over portals between sectors;
    - "cost stamps" that mark sectors dirty when buildings are placed.
- **Ties:** on uniform grids many paths tie, and equal nodes may be ordered differently by different priority queues; changing neighbor order does not change A*'s result, only costs or the heuristic do [S16]. Path straightening by string pulling is suggested [S16].
- **Navigation meshes:**
    - Recast voxelizes triangle meshes into a navmesh, and Detour queries it. It has DetourCrowd and tile streaming, is written in C++ and is Zlib-licensed [S20].
    - Polyanya finds optimal any-angle paths on a navmesh online (Cui, Harabor and Grastien, IJCAI 2017; abstract only) [S21]. Its Rust port `polyanya` 0.18.0 is MIT OR Apache-2.0 and depends on glam [S22].
- **Rust crate:** `pathfinding` 4.16.0 (MIT OR Apache-2.0) has A*, BFS, Dijkstra and more over successor functions, and depends on indexmap, rustc-hash, num-traits and others [S23].
- **Local avoidance:** RVO2 implements ORCA for many agents in 2D crowds, under Apache-2.0 [S24].

### 3. Open questions

**M12-Q1. Representation.**

| Option | Trade-offs |
| --- | --- |
| A. A grid of cells, with costs | Matches tile levels and small areas. Easy to make from M8's solids. More nodes than a mesh [S17] |
| B. A navmesh of convex polygons | Few nodes, any-angle paths [S21]. Needs a mesh builder (a triangulator or Recast's voxel pipeline [S20]) and float geometry |
| C. A generic graph interface first, with a grid as the first implementation | A metroidvania's jump graph [S15] or a navmesh can plug in later without changing the search |

My recommendation: **C, with the grid first.**

**M12-Q2. Search.**

| Option | Trade-offs |
| --- | --- |
| A. A* per request | Best for one agent and one goal [S15]: the chef to a counter |
| B. Dijkstra maps or flow fields per goal set [S18] | One build serves every villager heading for a table, and "away from the hunter" fields for fleeing animals (my judgment). Memory per field |
| C. Both on the same graph | Covers both cases |

My recommendation: **C, A* first.**

**M12-Q3. Grid moves and costs.**

| Option | Trade-offs |
| --- | --- |
| A. 4 neighbors, integer costs | Exact and simple; staircase paths |
| B. 8 neighbors with no corner cutting; integer costs from settings (straight and diagonal, default 10 and 14, my judgment); octile heuristic | Exact integer arithmetic, so no float ties. Smoothing fixes the remaining zigzag [S16] |
| C. Any-angle search (Theta* or Polyanya-style) | The best paths, more code. [S16] mentions Theta* |

My recommendation: **B, plus string-pulling** (line-of-sight smoothing against the same grid).

**M12-Q4. Determinism of ties.** Whether std's `BinaryHeap` pops equal keys in a fixed order across versions is not confirmed.

| Option | Trade-offs |
| --- | --- |
| A. Every queue key is a total order: (f, then h, then cell index) | Any correct heap gives the same path. Testable |
| B. Rely on the heap's insertion behavior | Fragile [S16] |

My recommendation: **A.**

**M12-Q5. Dynamic obstacles.**

| Option | Trade-offs |
| --- | --- |
| A. Cost stamps (Emerson [S19]): placing or removing an obstacle writes costs and marks regions dirty; paths and fields through dirty regions rebuild | Doors, dropped carts and furniture. Exact and replayable |
| B. Moving agents ignored by search, handled by local avoidance (M13 separation, or ORCA [S24] later) and a wait-then-repath rule in the follower | The usual split. ORCA would be a dependency, or a port to approve |
| C. Time-expanded search (reservations) | Collision-free crowds. Expensive, and not needed in small spaces (my judgment) |

My recommendation: **A for placed obstacles and B for moving ones.** ORCA waits until a scene shows the need.

**M12-Q6. Agent size.** Options:
- A: one size;
- B: a few size classes, each a grid inflated by its clearance;
- C: a clearance value per cell (the distance to the nearest wall), checked against each agent's radius.

My recommendation: **B** (a chef and a turkey differ). C is an option if classes multiply.

**M12-Q7. Budget.** Options:
- A: complete each request immediately, with a node-expansion cap (fails as "too far");
- B: time-sliced requests across steps, counted in nodes so they stay deterministic;
- C: no cap.

My recommendation: **A** for small maps. B comes once the timing harness shows a spike.

**M12-Q8. Path following.**

| Option | Trade-offs |
| --- | --- |
| A. The engine gives a follower: waypoint progress, arrival radius and the desired velocity out; the game moves the actor with M8 | Reused by every game. Doesn't depend on M8 |
| B. The game follows paths itself | Less engine code; every game rewrites it |

My recommendation: **A.**

**M12-Q9. Input coupling and home.**

| Option | Trade-offs |
| --- | --- |
| A. M12 takes a plain grid of costs (`u8`, with 255 for walls, as Emerson's fields [S19]); a small converter from M8's solids lives in `engine-physics` or the game | The behavior crate doesn't depend on physics, so M8 and M12 can be built in parallel in wave 1 |
| B. M12 reads M8's `Solids` directly | Less glue; serializes the two sessions |

My recommendation: **A**, as the `path` module of `engine-behavior` (M11-Q10).

**M12-Q10. Own code or a crate?**

| Option | Trade-offs |
| --- | --- |
| A. Our own A*, Dijkstra and flow fields | Small, integer-exact, with no `usize` in state (`StateHash` has none, `docs/spec/core.md`) |
| B. `pathfinding` 4.16.0 [S23] | Mature and generic. Six runtime dependencies to approve [S23]. Tie order is not confirmed |
| C. `polyanya` [S22] for a later navmesh | Only with M12-Q1 B. Its float type is not confirmed (glam) |

My recommendation: **A.**

### 4. Dependencies implied

None if the recommendations are taken. Options needing approval:

| Crate | Licence |
| --- | --- |
| `pathfinding` [S23] | MIT OR Apache-2.0 |
| `polyanya` [S22] | MIT OR Apache-2.0 |
| an ORCA port [S24] | RVO2 is Apache-2.0 |
| Recast through bindings [S20] | Zlib, C++ |

### 5. Proposed steps

Each step is test-first; tests run after 3b-GI is code complete.

1. **`NavGrid`:** cells with costs, walls and bounds; size classes by inflation (M12-Q6). Adds the `path` section to `docs/spec/behavior.md`.
    - Tests: the inflation table; walls at the bounds; `StateHash`.
2. **A* (8 neighbors, no corner cutting, integer costs, total-order ties, node cap).**
    - Tests: the cost equals a brute-force Dijkstra on 5,000 seeded random grids; the path is valid (steps adjacent, no walls, no cut corners); unreachable gives `None`; the cap gives "too far"; a fixed golden path; the result doesn't change with heap implementation (two heaps compared).
3. **String-pulling smoothing.**
    - Tests: never crosses a wall at the given clearance; never longer than the raw path; the endpoints kept.
4. **Dijkstra maps and flow fields for a goal set**, including "away" fields.
    - Tests: each cell's value equals A* from that cell; following the field always descends to a goal; multiple goals.
5. **Cost stamps and dirty rebuilds.**
    - Tests: after a stamp, results equal a fresh build; a removed stamp restores the old field byte for byte.
6. **Path follower** (desired velocity, arrival, repath when blocked for N steps).
    - Tests: reaches the goal in a scripted run; a deterministic repath step.
7. **Replay golden:** 30 villagers to 6 tables through flow fields and one chef by A*, with a door stamped closed at step 300; 900 steps, native and wasm.
8. **Demo:** a debug view of the fields, the paths and the smoothing; the checklist, review and demo document (rule 9). Where M8 is done, the demo moves the actors through it.

---

## Sources

Opened Nov 9, 2026 unless marked.

- [S1] Maddy Thorson, "Celeste & TowerFall Physics", http://maddymakesgames.com/articles/celeste_and_towerfall_physics/
- [S2] Teschner, Heidelberger, Müller, Pomeranets, Gross, "Optimized Spatial Hashing for Collision Detection of Deformable Objects", VMV 2003, pp. 47-54. Seen through its DBLP listing (https://dblp.dagstuhl.de/rec/conf/vmv/TeschnerHMPG03.html) and a search summary; the PDF at https://cgweb.informatik.uni-freiburg.de/publications/2003_VMV_collisionDetectionHashing.pdf was not opened.
- [S3] Wikipedia, "Sweep and prune", https://en.wikipedia.org/wiki/Sweep_and_prune (it cites Ericson 2005, Baraff 1992, and Cohen et al. 1995)
- [S4] Box2D documentation, "Collision", https://box2d.org/documentation/md_collision.html
- [S5] Rapier, "Determinism", https://rapier.rs/docs/user_guides/rust/determinism/
- [S6] `parry2d` 0.31.1 docs, https://docs.rs/parry2d/latest/parry2d/
- [S7] `fixed` 1.31.0 docs, https://docs.rs/fixed/latest/fixed/
- [S8] Colledanchise and Ögren, *Behavior Trees in Robotics and AI: An Introduction* (2017, CRC 2018), https://arxiv.org/abs/1709.00084
- [S9] Dawe, Gargolinski, Dicken, Humphreys, Mark, "Behavior Selection Algorithms: An Overview", *Game AI Pro* ch. 4, http://www.gameaipro.com/GameAIPro/GameAIPro_Chapter04_Behavior_Selection_Algorithms.pdf
- [S10] Champandard and Dunstan, "The Behavior Tree Starter Kit", *Game AI Pro* ch. 6, http://www.gameaipro.com/GameAIPro/GameAIPro_Chapter06_The_Behavior_Tree_Starter_Kit.pdf
- [S11] Merrill, "Building Utility Decisions into Your Existing Behavior Tree", *Game AI Pro* ch. 10, http://www.gameaipro.com/GameAIPro/GameAIPro_Chapter10_Building_Utility_Decisions_into_Your_Existing_Behavior_Tree.pdf
- [S12] Game AI Pro index, http://www.gameaipro.com/ (chapter titles only: Dill's "Dual-Utility Reasoning", Lewis's "Choosing Effective Utility-Based Considerations", Hanlon and Watts on Dragon Age: Inquisition; not opened)
- [S13] `bonsai-bt` 0.14.0 docs, https://docs.rs/bonsai-bt/latest/bonsai_bt/
- [S14] `big-brain` 0.22.0 docs, https://docs.rs/big-brain/latest/big_brain/
- [S15] Amit Patel, "Introduction to the A* Algorithm", Red Blob Games, https://www.redblobgames.com/pathfinding/a-star/introduction.html
- [S16] Amit Patel, "Implementation of A*", Red Blob Games, https://www.redblobgames.com/pathfinding/a-star/implementation.html (first 100,000 characters read)
- [S17] Amit Patel, "Grid pathfinding optimizations", Red Blob Games, https://www.redblobgames.com/pathfinding/grids/algorithms.html
- [S18] Amit Patel, "Flow Field Pathfinding for Tower Defense", Red Blob Games, https://www.redblobgames.com/pathfinding/tower-defense/
- [S19] Elijah Emerson, "Crowd Pathfinding and Steering Using Flow Field Tiles", *Game AI Pro* ch. 23, http://www.gameaipro.com/GameAIPro/GameAIPro_Chapter23_Crowd_Pathfinding_and_Steering_Using_Flow_Field_Tiles.pdf
- [S20] Recast Navigation, https://github.com/recastnavigation/recastnavigation
- [S21] Cui, Harabor, Grastien, "Compromise-free Pathfinding on a Navigation Mesh", IJCAI 2017, https://www.ijcai.org/proceedings/2017/70 (abstract through a search summary; full paper not opened)
- [S22] `polyanya` 0.18.0 docs, https://docs.rs/polyanya/latest/polyanya/
- [S23] `pathfinding` 4.16.0 docs, https://docs.rs/pathfinding/latest/pathfinding/
- [S24] RVO2 Library, UNC GAMMA, https://gamma.cs.unc.edu/RVO2/

Repo and reference files cited:
- `SPEC.md`, `DECISIONS.md` (rows named inline), `docs/spec/core.md`, `docs/source-map.md`, `docs/research.md`, `docs/design/game-modules-plan.md`;
- `examples/sample-game/src/lib.rs`;
- Meat Grinder M (`MeatGrinder-reuse-research`: `src/game.js`, `src/corpse.js`) and W and B (`MeatGrinder`: `engine/gore/solver.js`, `engine/gore/actors.js`, `src/combos.js`, `src/butcher.js`, `tools/media/bot.js`), read only.
