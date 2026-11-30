# Physics (`engine/physics`, crate `engine-physics`)

Layer 5 of the architecture in `SPEC.md`. Track G, M8 collision and movement. Design questions and sources: `docs/design/g-collision-behavior-paths.md` (M8-Q1 to Q11).

## Decided

**Decided** (Nov 9): `DECISIONS.md`, "Track G, M8 collision, M11 behavior and M12 pathfinding". The modules are written test-first. Their tests first ran on 2026-11-12 and 2026-11-13 (the Tests list below).

- **Model:** Thorson's solids and actors ("Celeste & TowerFall Physics", [S1] in the design doc), on one 2D plane whose axes the game names. Static solids only. Moving solids, riding, squish and the platformer layer come after the game.
- **`Aabb { pos, size }`** (i32, `IVec2`): overlap when they share area, so touching edges don't count (Meat Grinder's `overlaps`). A zero-size box overlaps a box it lies strictly inside. The sums use i64, so they never overflow.
- **`Solids`** is the game's resource: `SolidBox { aabb, layer }`s, plus an optional `TileMap` (`new`, `from_rows` with `#` for solid, `set`, `is_solid`, `tile_box`, `bounds`, a `layer`, and `outside_solid`).
    - `query(aabb, mask)` returns every solid on a layer in `mask` that the box overlaps.
    - Results are sorted as `SolidRef`s: tiles by row, then column; then boxes by id (their index); then `Outside`.
    - Outside the map is four half-planes, used only when `outside_solid` is set.
    - **Static grid:** a dense uniform grid over the boxes' bounds (CSR arrays). The cell size changes speed only, never results.
- **`Actor { pos, size, remainder, layer, mask }`** is a field of the game's entity struct.
    - `move_x(amount, &solids)` and `move_y` add `amount` to the f64 remainder and move its whole part, by `floor`, so the remainder stays in [0, 1).
    - **Swept per axis:** each solid's overlapping shifts form an interval, and the move stops before the first. With `Touch::Ignored` this must equal Thorson's unit-by-unit move, which the tests use as the reference; the default, `Touch::Hits`, adds the touch rule below.
    - Returns `Option<Hit { solid }>`, naming the smallest `SolidRef` met at the stopping unit.
    - The remainder is left as it is on a hit, as in [S1].
    - **Touch** (2026-11-15, `DECISIONS.md`, "Track G, the animals' jitter"): `move_x_with(amount, &solids, touch)` and `move_y_with` take `Touch::Hits` (the default, which is `move_x` and `move_y`, by the owner's answer of 2026-11-15) or `Touch::Ignored` (Thorson's move). With `Hits`, a move of no whole unit toward a solid the box already touches is a hit on it, and the box stays. Thorson's move tests only the whole units it moves, so a box pressing into a wall by part of a unit a step met it only on the steps its remainder rolled over a unit: with the remainder zeroed on each hit, as games do, 3 steps in 12 at 0.3 a step on a right or far wall, every step on a left or near one, because the remainder is kept in [0, 1). harvest-1621's animals lost speed and wobbled against the field's edge on one side and not the other.
- **`ActorGrid`** is the dynamic grid, rebuilt each step with `clear` then `insert(handle, aabb, layer)`.
    - It keeps Meat Grinder's flat `head` and `next` arrays (`engine/gore/solver.js`, `collideParticles`) over bounds the game gives. Actors outside the bounds sit in the edge cells.
    - `query(aabb, mask)` returns handles sorted and once each. Actors don't block each other.

**Decided** (Nov 9, `DECISIONS.md`, "Track G wave 1, the builders' questions": the builder's own judgments, accepted as built):
- Layers and masks are `u32` bit sets.
- Ties at the stopping unit name the smallest `SolidRef`.
- The outside of a tile map is four half-planes.
- Moves are clamped so `pos + size` stays inside i32.
- `move_*` debug-asserts a finite amount.

**Hitbox shrink** (Decided Nov 9, same row: the game gives it in whole units per side):
- `Aabb::shrunk(per_side)` moves each side in by the amount for its axis, so the box stays centred, as Meat Grinder's `hitbox` (`src/game.js:549-557`) does with a fraction.
- The game applies it where it needs hitboxes, for example before `ActorGrid::insert`. Moves still use the full box.
- An amount that is negative, or more than half the size on its axis, panics (confirmed by the owner, Nov 9). Exactly half leaves a zero-size box at the centre.

Tests:
- `tests/aabb.rs`: the overlap truth table, the i32 ends, the `StateHash` bytes, the shrink.
- `tests/solids.rs`: equals brute force on 10,000 seeded cases; no change with cell size; the sort order; the outside.
- `tests/moves.rs`: equals the unit-by-unit reference on 2,000 seeded cases × 10 moves; never ends inside a solid; the 0.25 remainder; flush stops; masks; tile and outside hits; sliding. For touch (written before the code): `Touch::Hits` equals a touching reference (Thorson's, plus the touch rule) on 2,000 seeded cases × 10 moves, more than 100 of them hits only touch makes; the plain move is `Touch::Hits`, and `Hits` is the default; Thorson's move (`Ignored`) into a right or far wall by part of a unit hits only as it rolls over, and a left or near one every step (the cause); with `Hits` every side every step, the remainder left to the game; moving away, along, by nothing, or past a masked-out wall is no hit. Ran 2026-11-15 natively and on WebAssembly in Node: `aabb.rs` 13, `solids.rs` 7, `moves.rs` 15, `actor_grid.rs` 5, `replay.rs` 2, `projectile_replay.rs` 3 and `aim_assist_replay.rs` 4, all passed on both, their goldens unchanged.
- **Touch is the default** (the owner's answer, 2026-11-15, to the question this branch raised). It moved the kitchen replay's golden (`tests/replay.rs`, and the glue's copy in `kitchen_replay.rs`), re-recorded natively and matched on WebAssembly: step 0 is unchanged and every checkpoint from step 60 on moved, because its wanderers turn round on a hit and now bounce off a wall they press into a step or more sooner. The projectile and aim-assist replays, the M13 and glue hunt replays, the boundary, diner and steering parity tests did not move. `an_actor_inside_a_solid_cant_move_into_it` now says a move under one unit inside a solid is a hit by default, and none with `Touch::Ignored`. Ran 2026-11-15, after the change, natively and on WebAssembly in Node: the same files and counts as above, plus `projectile.rs` 15, all passed.
- `tests/actor_grid.rs`: equals brute force; sorted; no despawned handle.
- `aabb.rs` (13) and `actor_grid.rs` (5) first ran on 2026-11-13 (`DECISIONS.md`, 2026-11-13, "Track G, the game's build plan and what comes before its step 1", item 2), natively and on WebAssembly in Node: all passed. `solids.rs`, `moves.rs` and `replay.rs` ran on 2026-11-12 (below), and M8's code hasn't changed since.
- `tests/replay.rs`: a kitchen, one chef and 40 wanderers, 600 steps. Its golden was recorded at the ECS Phase 6 gate; on 2026-11-12, after M9 step 3 changed the file, it still held (natively and on WebAssembly in Node, 2 passed).

## Slopes (`slope`)

**Decided** (Nov 16 and 17, `DECISIONS.md`, "Track G, M8: slopes", the owner's answers, asked for lanternfold). y grows downward here: "below" is larger y.

- **Ground lines:** `GroundLine::new(points, layer)`, points left to right (each x greater than the last; at least two). Everything **under** the line between its first and last x is solid: a floor from above and a wall from the sides, with no sloped ceilings. `Solids::new(..).with_lines(lines)` adds them; `Solids::lines()` reads them.
- **Slope tiles:** `TileMap::set_slope(col, row, SlopeTile)` makes a tile fill below a slope across it (`set` clears it): `Rise45` and `Fall45`, and the two halves of a **1-in-2** slope (26.6°: `Rise2Low` then `Rise2High` rising, `Fall2High` then `Fall2Low` falling), which meet the tile grid exactly. "Rise" climbs toward +x. The owner first chose 22.5° and changed it to 1 in 2 on hearing a 22.5° tile never meets the grid.
- **Walkable up to 30°** (`walkable(dir)`: `3 dy² <= dx²`, exact). **No change of speed** up or down.
- **References:** a slope tile is a `SolidRef::Tile`; a line's segment is `SolidRef::Line { line, segment }`, sorting after boxes and before the outside. `Solids::slope(solid)` gives a sloped solid's top direction (x positive), or `None` for a whole tile, box or the outside.
- **Exact:** a slope's top runs between whole-unit points (a 1-in-2 tile's middle is a half unit), and overlap is tested by cross-multiplying in i128. A box overlaps a slope when the slope's top at either end of their shared x run is above the box's bottom edge (the least top over a straight run is at an end). Queries and swept moves (`move_x`, `move_y`) see slopes, so a move never ends inside one; the sweep tests a slope unit by unit over the move.
- **`Actor::walk_x(amount, &solids)`** (my design): `move_x` keeping to walkable slopes. A unit blocked only by walkable slopes (a flat line counts) is climbed one unit up when that space is free; on the ground, a unit that leaves nothing under the box but a walkable slope one unit lower steps down onto it. Boxes, whole tiles and steeper slopes stop it as walls. A box rests on the highest point under its width, so on a slope it can stand up to the slope's rise across its width above the slope's middle; a game draws its figure settled onto the ground under its middle, as lanternfold does.
- **`Actor::ground(&solids)`** (my design): `Ground { solids, steep }`, the solids one unit below, and when every one is steeper than 30°, the way down it (`y` positive). **Steeper slides down; the actor can jump off** (the owner's answer): the game slides the actor along `steep`, gathering speed to a top speed it sets, and lets it jump; it can't walk up.
- **Not built:** casts (`Solids::cast`, M9) and height spans ignore slopes; ground lines aren't in the static grid (a game has a few, scanned whole).

Tests: `tests/slopes.rs` (7): 30° exactly; a 1-in-2 slope walked up to a ledge one tile higher with no hit, at a flat walk's speed; a 45° tile stops a walk and is slid down toward its low side; a valley ground line (1 in 3 down, 1 in 2 up) walked with the feet on it every unit; a 60° rise in a line stops a walk, and the line is solid deep below; lines sort after boxes; 1,000 seeded actors with ten random walks and moves each, among every slope tile and a ground line, never end inside a solid. Ran 2026-11-17 natively: 7 passed; and after the change `aabb.rs` 13, `solids.rs` 7, `moves.rs` 15, `actor_grid.rs` 5, `replay.rs` 2 and `projectile_replay.rs` 3, all passed, their goldens unchanged. The three replays that name every `SolidRef` (`engine/behavior/tests/hunt_replay.rs`, `engine/glue/tests/hunt_replay.rs` and `projectile_replay.rs`) gain an arm for `Line` and compile; they were not run (no slopes in them).

**`TileMap::slope_outline(col, row)`** (track A step 2, for the debug overlay; `DECISIONS.md`, 2026-11-17, "Track A step 2"): a slope tile's outline in world units, its bottom left corner, its top at the left side, its top at the right side and its bottom right corner (a 45° tile repeats a corner); none for other tiles or outside the map. Test: `tests/slopes.rs`, a 45° and a 1-in-2 tile's outlines.

## Runtime solid boxes (track B1a)

Decided Nov 17 (`DECISIONS.md`, "Track B beside lanternfold's ECS port" and "Track B and lanternfold's ECS port: the plans"): folds, doors and lifts change the level, so boxes change without rebuilding `Solids`.

- **Handles:** `Solids::add_box(SolidBox) -> SolidHandle` places a box, enabled, in the lowest free slot or a new one. A `SolidHandle` is the box's slot (`id()`, the `SolidId` queries name it by) and the slot's generation. `remove_box`, `set_enabled` and `move_box` take a handle; once a box is removed its handle is **stale**, and using it is an error: a panic in debug builds (`debug_assert!`), nothing done in release. `is_live`, `is_enabled`, `box_of(handle)` and `handle(SolidId)` (the live box in a slot; boxes given to `new` have handles too, generation 0).
- **Slots and ids:** `SolidId` stays the box's slot index, so queries, moves, casts and the replays that hash `SolidRef::Box(id).0` are unchanged. A removed box's slot is reused by the next add, lowest first, with its generation raised. `boxes()` lists every slot's box, removed and disabled ones too; `live_boxes()` gives the boxes that block (live and enabled) by slot, and the debug overlay's `engine_glue::debug_shapes` uses it.
- **Disabled boxes** keep their handle and slot but block nothing: they leave the grid until enabled again.
- **Moving** places a box at its new box, as a teleport: nothing it meets is pushed or carried (that is B3's moving solids).
- **The grid:** each cell lists its box ids in ascending order, as the grid built by `new` does, so results don't depend on the order of edits. A box put outside the grid's bounds (or into a `Solids` with no boxes) grows the grid, rebuilt over every box it holds, so every box listed lies within it and casts, which walk only the grid's cells, still find it.
- **The builder's own (not asked):** the handle type beside `SolidId` rather than replacing it (the replays' goldens stay); lowest-slot reuse; disabled boxes left out of the overlay; moves as teleports.

Tests: `tests/runtime_solids.rs` (an added box found and a removed one not; a disabled box keeping its handle; a moved box found only where it is; handles for `new`'s boxes; lowest-slot reuse with a new generation; a stale handle panicking in debug builds; a box far outside the grid and in empty solids; only live, enabled boxes listed; 2,000 seeded edits answering 20 probes' queries and actor moves as a full rebuild over the same boxes, every 25 edits; the same edits giving the same ids), and `engine/glue/tests/debug_view.rs` (removed and disabled boxes not drawn).

## Runtime tiles (track B1b)

Decided Nov 17 (`DECISIONS.md`, "Track B beside lanternfold's ECS port": boxes and tiles change at run time, ground lines stay fixed). `Solids::set_tile(col, row, solid)` and `Solids::set_slope_tile(col, row, slope)` change the tile map in place, as `TileMap::set` and `set_slope` do (a tile set solid or empty stops being a slope tile). The tile map has no grid (tiles are found by column and row), so nothing else is rebuilt, and `tiles()` and the debug overlay see the change at once. **The builder's own (not asked):** setting a tile outside the map panics, as `TileMap::set` does, and so does setting a tile in solids built without a tile map.

Tests: `tests/runtime_tiles.rs` (a tile set blocking and cleared letting through; a 1-in-2 slope set at run time walked up onto the tiles; a tile outside the map and solids without a map as errors; 500 seeded edits answering queries and walks as solids built with the edited map, every 10 edits).

## Trigger shapes (track B4a, `trigger`)

Decided Nov 17 (`DECISIONS.md`, "Track B4a, trigger shapes"; boxes, circles and polygons from "Track B beside lanternfold's ECS port"): the areas triggers will report actors entering and leaving (B4b).

- **`TriggerShape`:** `Box(Aabb)`, `Circle(Circle)` or `Polygon(ConvexPolygon)`, in whole world units. `Circle::new(centre, radius)` is an error for a negative radius (a radius of 0 holds nothing). `ConvexPolygon::new(corners)` takes corners in either winding and is an error unless there are at least 3, not all in a line, every turn goes the same way (corners in a line along a side are allowed) and the outline goes round once (the edges' x and y directions each change sign at most twice, which a star drawn in one stroke fails).
- **`overlaps(&Aabb)`:** whether an actor's box shares area with the shape, exactly, in i128, as solids' boxes overlap: touching an edge or a circle's rim doesn't count, and a box of no size counts only strictly inside. A box: `Aabb::overlaps`. A circle: the box's nearest point to the centre lies strictly inside the rim. A polygon: on every separating axis (the box's two and each side's normal) the projections overlap by more than a point.
- **`bounds()`:** the smallest box holding the shape, held to what an `Aabb` can hold.
- **Shape against shape** (track H step 1; `DECISIONS.md`, 2026-11-18, "Track H step 1: the shape file, layer names and overlap"): `TriggerShape::intersects(&other)`, by the same rule, exact in i128. A box against anything is that shape's `overlaps`. Circles meet when their centres are nearer than their radii summed. Polygons meet unless a side's normal of either separates them (projections meeting at a point count as separated). A circle meets a polygon when its centre is strictly inside (on the same strict side of every side of some length) or a side is nearer than its radius (the squared distance compared exactly, to the side's nearest point or its end). For combat's hit and hurt shapes.
- **The builder's own (not asked):** the radius of 0 allowed (holding nothing); the go-round-once test by sign changes; bounds clamped to `i32`.

Tests: `tests/shape_overlap.rs` (shape against shape: boxes, circles, polygons and circles against polygons, each both ways round, touching and points of no size included) and `tests/trigger_shapes.rs` (a box sharing area, touching and a point inside and on its edge; a circle reached by a box's nearest point, touching its rim, corners at 98 and 128 squared, a box around it, points inside and on the rim; a radius of 0 and a negative one; a triangle in both windings against boxes inside, across, touching at a corner and along a side, far off and around it, and points inside and on a side; too few corners, corners in a line, a chevron and a one-stroke star rejected, corners in a line along a side allowed; each shape's bounds; coordinates near `i32::MAX` without overflow).

## The trigger set (track B4b, `trigger`)

Decided Nov 17 (`DECISIONS.md`, "Track B4b, the trigger set"): room exits, lost pages, tutorial spots and the boss's start report who comes and goes.

- **`Triggers`:** `add(Trigger { shape, mask }) -> TriggerHandle` in the lowest free slot (or a new one); `remove`, `set_enabled` and `set_shape` (moving it) take the handle. Handles are generational like `SolidHandle`: a removed trigger's handle is stale, an error (a panic in debug builds, nothing done in release). `is_live`, `is_enabled`, `get(handle)` and `live()` (the live, enabled triggers by slot). `TriggerId` is the slot, as events name it.
- **`step(&[TriggerActor])`:** the game gives this step's actors, each a `u64` key, a box and its layers. An actor is inside a live, enabled trigger when its layer meets the trigger's `mask` and its box shares area with the shape (`TriggerShape::overlaps`). The events: **enter** on the first step inside, **stay** on each step after, **exit** on the first step outside; also an exit for everyone inside a trigger that was removed or disabled since the last step, and for an actor no longer given. Every enter is matched by an exit.
- **Order:** sorted by trigger, then actor key, then exit before enter before stay, so a reused slot's old trigger exits before its new one enters, and the actors' order doesn't matter.
- **The builder's own (not asked):** generational handles and lowest-slot reuse as for solid boxes; exits owed by a removed or disabled trigger kept until the next step; a key given twice in one step a panic; every trigger tested against every actor (no grid: a room holds a handful of each; one can be added when measured).

Tests: `tests/triggers.rs` (enter, stay and exit, touching the far edge outside; masks against layers; the sorted order whatever the actors' order; exits on removing, disabling and moving, once; a reused slot's exit before its enter; an actor no longer given exiting; a disabled trigger seeing no one; a stale handle and a key given twice as errors; 3,000 random steps of adds, removes, toggles and actors, every enter matched by an exit and every stay entered).

## M9: projectiles and hit tests

Track G, M9. Design questions and sources: `docs/design/g-projectiles-perception.md` (X-Q1, X-Q2, M9-Q1 to Q12).

**Decided** (Nov 9): `DECISIONS.md`, "Track G wave 2: M2, M5, M6 rest, M7, M9 and M13", its "Shared and M9" part. **Decided** (Nov 10, "Track G resumes after the ECS merge"): M9's per-entity state stays plain types here, and becomes ECS components through wrapper components in a glue crate that is not built yet; this crate stays free of the ECS.

Built Nov 11, test-first, one design step per commit. **M9's tests were first run on 2026-11-12** at the owner's word (`DECISIONS.md`, 2026-11-12, "Track G, integration and the modules' first test runs"), natively and on WebAssembly in Node: all passed; the only failures were the placeholder goldens, which were then recorded. M8's `moves.rs` (10), `replay.rs` (2) and `solids.rs` (7), which M9 touched, passed too.

**Axes and units:** x and y are M8's plane, z is height above it (X-Q1's "height span `[z0, z1)`"). Lengths are M8's units as f64, which holds every i32 exactly; times are seconds.

### Step 0: `Vec3` and `math::expm1` (in engine-core)

See `docs/spec/core.md`, "Vectors" and "Math functions". The coordinating session allowed these two additions to engine-core from M9's worktree.

### Step 1: `Trajectory`, the closed-form arc (M9-Q3 B, M9-Q4 C)

- **`Trajectory { origin, velocity, accel, drag, air }`**: the state at launch. `new` is drag-free; `with_drag` adds linear drag `mu` (per second) toward the air's velocity, and panics on a negative or non-finite `mu`.
- **`position(t)`** and **`velocity_at(t)`** come from the closed form at any time, in any order, so nothing accumulates over steps.
    - Drag-free: `origin + velocity t + accel t² / 2`, exactly those operations.
    - `mu = 0` takes the drag-free branch, so it is the parabola bit for bit whatever `air` holds.
    - With drag: `p = p0 + v0 t φ1(x) + (a + mu air) t² φ2(x)` and `v = v0 e^(-x) + (a + mu air) t φ1(x)`, where `x = mu t`, `φ1 = (1 - e^(-x)) / x` and `φ2 = (x - 1 + e^(-x)) / x²`. This is the Stokes-drag solution (Wikipedia, "Projectile motion", https://en.wikipedia.org/wiki/Projectile_motion, read Nov 11) rearranged so that no term grows as `mu` shrinks.
- **`restarted(t, air)`** gives a new trajectory starting from the state at `t` in different air. It is how a change of wind is applied (step 6), since the closed form holds only while the wind is constant.
- `StateHash`: origin, velocity, accel, drag, air.

Mine, not asked:
- The rearranged form above (the design gave the textbook form).
- `φ1` uses `math::expm1`, as the design said. `φ2` uses a ten-term power series when `mu t < 1/16`, and `(1 - φ1) / x` otherwise. The design did not cover this term: `expm1` fixes `φ1` only, and the direct `φ2` loses about `log10(2 / (mu t))` digits, so for a very small `mu t` the gravity term would be wrong or vanish.
- Gravity is whatever `accel` the game passes; the type has no "down".
- A panic on a negative or non-finite `mu`.

Tests, `tests/trajectory.rs` (run 2026-11-12, natively and on WebAssembly in Node: 17 passed once its golden was recorded):
- the drag-free arc and `mu = 0` equal the parabola bit for bit;
- the highest point, its time and the range equal the textbook formulas to 1e-12 on four launches;
- a time gives the same position however it is reached;
- linear drag equals the Stokes formulas to 1e-10, and a wind is the still-air arc carried along;
- the series reference from `mu t` = 1e-12 to 2, to 1e-13; vanishing drag approaches the parabola down to `mu` = 1e-300;
- terminal velocity; velocity is the slope of position and obeys the drag law; restarts;
- the `StateHash` bytes; a golden of 100 seeded launches (recorded 2026-11-12: `0x3c946725f9d13ab2`, the same on Wasm).

### Step 2: `sweep_box`, a straight move against a box (M9-Q5 B, M9-Q6 B)

- **`Box3 { min, max }`** is an f64 box; `new` panics unless `min <= max` on every axis.
- **`sweep_box(from, to, half, &target, target_motion) -> Option<f64>`**: the mover is a box of half size `half` whose centre goes straight from `from` to `to`; the target starts at `target` and travels `target_motion` in a straight line meanwhile. The answer is the fraction of the move, in `[0, 1]`, at which they first share volume.
    - The target is grown by `half` (a point against a bigger box), and the target's motion is taken off the mover's (a still target). The rest is the slab test, with an axis of no motion tested on its own.
    - **Touching doesn't count**, as in M8: sliding along a face, passing through an edge or a corner, and reaching a face exactly as the move ends are all misses. The next step's move then starts on that face going in, and hits at 0.
    - Sharing volume from the start gives 0 (always `+0.0`).
    - Two things with no thickness on the same axis never share volume, so a flat target needs a mover with some size, or the other way round.

Mine, not asked:
- A hit exactly at the end of the move is left to the next move (it falls out of "touching doesn't count").
- `half` is per axis (a `Vec3`); the projectile itself uses one number for all three (step 6).

Tests, `tests/sweep.rs` (run 2026-11-12, natively and on WebAssembly in Node: 13 passed):
- hand cases with exact answers: faces, misses, a bigger mover, parallel rays, starts on a face, ends on a face, an edge, starts inside, standing still, no thickness, moving targets, a fast target that jumps over a still point;
- equal to interval halving, to 1e-9, on 10,000 seeded cases, with at least 500 hits and 500 misses;
- the same times every run.

**`sweep_sphere(from, to, radius, &target, target_motion) -> Option<f64>`** (added 2026-11-12 for the owner's answer that the projectile becomes a sphere: `DECISIONS.md`, 2026-11-12, "Track G, choices revisited in the M9, M3 and M13 demos", M9 item 6): `sweep_box` for a mover that is a sphere, with the same arguments and rules (touching doesn't count, a start inside gives `+0.0`, sharing volume first exactly as the move ends is left to the next move).
- **Method (exact):** the centre is tested against the Minkowski sum of the box and the sphere: the box with its faces pushed out by `radius` and its edges and corners rounded. That shape is the union of 23 open convex pieces: the box pushed out along one axis (3), a cylinder round each edge, as long as the edge (12), and a ball round each corner (8). Each piece meets the move's line in one open span of time (slabs for the boxes, the roots of a quadratic for the cylinders and balls), and the answer is the earliest start among the spans that overlap the move. A cube of half size `radius` that misses is tested first, since the rounded shape lies inside it.
- **Radius zero is the point test bit for bit:** it calls `sweep_box` with no size.
- A sphere is never hit where the same-size cube misses, nor sooner. Through a face they are hit at the same time; at an edge or a corner the sphere is hit later, or not at all.
- **Determinism:** only `+ - * /`, `sqrt`, `min`, `max` and `copysign`, all exact or correctly rounded on every target. The quadratic's roots are taken as `q / a` and `c / q` with `q = -(b + sign(b) sqrt(b² - ac))`, so the smaller root doesn't cancel.

Mine, not asked:
- The 23-piece union (the brief allowed it, or a slab test on the grown box plus edge and corner tests), and the cube test first as a quick reject.
- A line that only touches a cylinder or ball (no room between the quadratic's roots) is a miss, as touching is everywhere.

Tests, also in `tests/sweep.rs` (written before `sweep_sphere`, when the file failed to compile without it; run 2026-11-12, natively and on WebAssembly in Node: all 23 tests of the file passed):
- through a face the sphere and the cube are hit at the same time; past a box's edge and past its corner the cube is hit and the sphere is not; into an edge and a corner the sphere is hit at `(2 - 1/√2) / 8` and `(2 - 1/√3) / 8` where the cube is hit at `1/8`; a line just inside and just outside a radius from an edge;
- radius zero equals `sweep_box`'s point on the hand cases, and bit for bit on 5,000 seeded cases;
- a flat target is hit by a sphere and not by a point; a fast sphere doesn't tunnel through a thin wall, nor a fast thin target past a still sphere; starts inside and overlapping;
- equal, to 1e-7, to a reference by another method on 10,000 seeded cases (the distance to the box is convex in time: ternary search for its lowest point, then bisection for the entry), with at least 500 hits and 500 misses; the cases too close to grazing for the reference are skipped, and must be fewer than 100;
- never hit where or before its cube is not, on 10,000 seeded cases, at least 100 of which tell the two apart; the same times every run.

### Step 3: height spans and `Solids::cast` (X-Q1 B)

- **`HeightSpan { z0, z1 }`**: the heights a solid fills, `[z0, z1)` in whole units; `new` panics when `z1 < z0`, and equal ends make an empty span that nothing meets.
- **`SolidBox` gains `height: Option<HeightSpan>`**, and **`TileMap` gains a public `height`** for all its tiles and its outside. `None` is every height, as before. **Only casts read heights**: `query`, `collides` and actors' moves are unchanged, so a low fence still stops feet. M8's tests changed only by saying `height: None` in each `SolidBox`; their expected results and goldens are untouched.
- **`Solids::cast(from, to, mask) -> Option<CastHit { solid, t }>`**: the first solid on a layer in `mask` that a point meets going straight from `from` to `to`, with `t` the fraction of the move. **`cast_box(from, to, half, mask)`** does the same for a box of half size `half`.
    - Each candidate gets step 2's `sweep_box`, so touching doesn't count and a start inside a solid gives `t = 0`.
    - Solids met at the same `t` name the smallest `SolidRef` (tiles, then boxes, then the outside), M8's rule.
    - The layer mask is how one set of solids says what blocks walking, shots and sight (X-Q1 A is kept inside B).
    - The outside of a tile map is its four half-planes, with the map's layer and height.
    - **Broadphase:** the tile map and the static grid are walked along the move, line by line of cells on the move's longer axis, taking every cell the mover could touch plus a little slack. The cell size changes speed only, never results.
- **A floor:** nothing stops a cast at the ground. A game that wants shots to land puts a solid on a shot-only layer under the floor (for example a box with the height span `[-1, 0)`), which actors' masks leave out.

Mine, not asked:
- The cast takes `from` and `to` rather than a segment type, and there is a `cast_box` beside the design's point cast.
- **The bottom of a height span is inside it for a level point:** a point with no height moving level at exactly `z0` is blocked, which is what `[z0, z1)` says and what a sight ray along the ground at height 0 needs against walls that start at 0. At exactly `z1` it passes over. A mover with height resting exactly on the top, or pressed exactly under the bottom, only touches.
- The map's `height` covers its outside too.
- The walk is my own conservative one, not Amanatides and Woo's stepping (which the design named as the technique; neither the design nor I opened that paper). Rounding can add a cell to it but cannot lose one; the tests check it against every solid tested one by one.
- `debug_assert` that a cast is finite.

Tests, `tests/cast.rs` (run 2026-11-12, natively and on WebAssembly in Node: 14 passed):
- hand cases with exact answers: no height span, over and under a span, both ends of `[z0, z1)`, an empty span, masks, starts inside and on a face, tiles, the outside, ties, a mover with size;
- equal to brute force **bit for bit** on 10,000 seeded cases (four cell sizes, moves on whole units, level moves, moves of no length, movers with size), with at least 500 hits and 500 misses;
- no change across five cell sizes on 500 worlds × 20 moves;
- 2,000 long casts across a 60 by 40 tile map and 200 boxes equal brute force.

**`Solids::cast_sphere(from, to, radius, mask)`** (added 2026-11-12, for the sphere projectile): the same cast for a sphere, each candidate tested with `sweep_sphere`, the grid walk padded by `radius` on the plane. `cast_box` stays, unchanged, for M13's sight rays (which are flat boxes). Both share one walk.
- **Height spans and radius zero:** a sphere of radius 0 is `cast` bit for bit, so a level ray at a wall's bottom `z0` is blocked and at its top `z1` passes over.
- **With a radius,** a sphere is blocked while any of it reaches into the span: moving level, while its centre is strictly within `radius` of `[z0, z1]`. At either end of the span it is blocked (half of it is in the wall); exactly a radius below `z0` or above `z1` it only touches and passes; nearer than that it meets the wall's rounded edge, a little later than its centre reaching the wall's face would.

Mine, not asked:
- A box that reaches to infinity (the outside of a map, a solid of every height) has no rounded edges or corners at infinity; `sweep_sphere` skips them.

Tests, also in `tests/cast.rs` (written before `cast_sphere`, when the file failed to compile without it; run 2026-11-12, natively and on WebAssembly in Node: all 20 tests of the file passed): radius zero at both ends of a span; a radius at both ends, a radius clear and a little nearer, with exact times; the head-on hit, the wall's end and top where the cube's corner catches sooner, and the top corner of its end, which catches a cube and not a sphere; a fast sphere through a one-unit wall in a 400-unit cast; equal to brute force bit for bit on 10,000 seeded cases (and to `cast` at radius zero); no change across five cell sizes on 300 worlds × 20 moves. `tests/sweep.rs` gains a sphere against a half-space and an endless post.

### Step 4: hurt cards, zones and the order of hits (M9-Q1 C, M9-Q7 C, M9-Q10 A and C)

- **`Zone { name, min, max, multiplier, priority }`**: a named box on a target's card, in (across, up) units from the card's anchor, with the damage multiplier the game reads and a priority.
- **`HurtShape`**: the zones of one kind of target, as Rust values. `new(zones)`; `with_frame(clip, frame, zone, min, max)` gives one zone a different box while that frame of that clip shows (M6's `ClipId`, and the frame index `Player::frame` returns); `zones()`, `zone_named(name)`, `zone_box(zone, pose)`. A zone is named in results by its index.
- **`HurtCard { anchor, previous, right, half_depth }`**: where a target's card is during one step. It is a thin slab through the anchor: across along `right` (a unit vector on the plane), up along +z, `half_depth` thick either side along the way it faces. It moves straight from `previous` to `anchor` during the step (M9-Q6 B).
    - `HurtCard::facing(anchor, previous, forward, half_depth)` faces a camera looking along `forward` on the plane. Every card faces the same way (M5's plane-aligned billboards). `card_right(forward)` is the camera's right, `(forward.y, -forward.x)` normalised.
    - `HurtCard::world_box(anchor, previous, half_depth)` is the fallback without billboards (M9-Q1 B): across along +x, thickness along y, so the target is a box along the world's axes.
    - `sweep(shape, pose, from, to, radius) -> Option<ZoneHit { zone, t }>`: the first zone a projectile of radius `radius` meets (a sphere since 2026-11-12). The move is turned into the card's axes, a turn that keeps a sphere a sphere, and each zone gets step 2's `sweep_sphere`. Zones met at the same time: highest priority, then first in the list.
- **`contacts(&Chord, &Solids, targets, pierce, passed) -> Contacts { list, stopped }`**: everything one straight move meets, in order. `Chord { from, to, half, solid_mask, target_mask }` is a step's piece of a flight; a target is `HurtTarget { key, layer, card, shape, pose }`.
    - **Order:** by time; at the same time a solid before a target; targets at the same time by key (M9-Q10 A). Each target is met once, in its best zone.
    - **Stopping:** a solid always stops the move. The projectile passes through `pierce` targets and the next one stops it (M9-Q10 C). Nothing after the stop is listed, nor is a target met at the same time as the solid that stops the move.
    - `passed` lists the targets it went through on earlier steps, which are left out.
    - The order the targets are given in doesn't change the result. The game may give every target or only those a broadphase found (step 6 has the helpers).

Mine, not asked:
- **The camera is a plain vector.** M5 is not built, so nothing reads a camera type; the game passes the camera's forward direction on the plane.
- **Which way is "right":** with x to the right, y forward and z up, `forward cross up`. A game whose plane runs the other way passes its own `right`. This should be checked against M5's axes when M5 is built.
- **A frame override replaces one zone's box**, not the whole zone list, so a zone keeps its index, name, multiplier and priority on every frame. An override can't remove a zone.
- Zone names are `&'static str`.
- **One hit per target per move**, in the best zone; a target's other zones are not listed.
- A higher `priority` number wins.
- **The projectile is a sphere** of radius `half` (the owner's answer of 2026-11-12, `DECISIONS.md`, "Track G, choices revisited in the M9, M3 and M13 demos", M9 item 6, replacing my cube of Nov 11): the same number as the cube's half size, tested against zones (`sweep_sphere`) and solids (`cast_sphere`). The field is still named `half` in `ProjectileKind` and `Chord`, because renaming it would touch M10's and M13's code and tests outside this change. Through a zone's face a sphere is hit when the cube was; near a zone's edge or corner it is hit later or not at all. Where it enters two zones at the same instant (a shared face, as where the deer's head overlaps its body), priority decides, as before.
- The `passed` list (the design gave a pierce count but not how a pierced target avoids being hit again on the next step).
- A card of no thickness is hit only by a projectile with size (it follows from "touching doesn't count").
- Panics: a zone box with `min` above `max`, an override for a zone the shape lacks, a zero or non-finite `forward`.

Tests, `tests/hurt.rs` (run 2026-11-12, natively and on WebAssembly in Node: 19 passed; after the sphere, 22 passed on both):
- zone names and boxes, frame overrides, the two panics;
- `card_right` for four cameras; the world box;
- exact hand cases on a deer card: each zone, misses over the back and under the belly, edges, overlapping zones by priority and by order, a zone entered sooner from the side, a lowered head on its frame, a pellet with size, a card with no thickness, a camera turned a quarter, a card edge on;
- a running target is hit where it is when the shot arrives, and missed if tested only at either end;
- 4,000 seeded cases: a turned and moved scene gives the same zone, and the same time to 1e-9, as the scene unturned;
- `contacts`: order by time, pierce counts 0, 1, 2 and 9, input order, masks, `passed`, a solid and a target at the same time, three targets at the same time by key, one contact per target, poses.
- the sphere (written before the cards became spheres; two of them failed on the cube): **changed:** a pellet of radius 0.25 passing 0.2 beyond the body's end now meets its rounded edge at `15.35 / 31` (the cube met the face at `15.25 / 31`), and head on it still meets the face at `15.25 / 31`; **new:** a sphere slips past the head's corner 0.28 away that a cube of the same size clips, and a larger one meets the corner's ball at `15.4 / 31`; a sphere entering the head and the body at once, through the corner they share, hits the head by priority; a sphere at 2,000 units a step is stopped by a card 0.02 thick.

### Step 5: `Spread`, shot spread (M9-Q8)

- **`Spread`** is a setting: a pattern, the cone's radius at distance 1 (the tangent of its half angle), and whether pellet 0 flies straight down the aim.
    - `Spread::table(offsets, radius)`: a fixed pattern, one pellet per offset, each in units of the cone's radius.
    - `Spread::disc(pellets, exponent, radius)`: hashed offsets over the unit disc. The angle is even and the distance from the centre is `u^exponent`: 0.5 fills the disc evenly, and a larger exponent crowds the centre (the share inside a fraction `r` of the radius is `r^(1 / exponent)`).
    - `with_centre_pellet()`: pellet 0 goes down the aim. A table gains a pellet; a disc keeps its count.
- **`offset(shot, pellet, seed)`** is the pellet's offset in the unit disc. Disc offsets come from `hash3(shot, pellet, 0, seed)` (distance) and `hash3(shot, pellet, 1, seed)` (angle), so there is no random-number state: the game numbers its shots and passes its seed.
- **`direction(forward, right, up, shot, pellet, seed)`** is `forward + right x + up y` for the offset scaled by the radius, normalised. No trigonometry goes into a direction; the disc's angle uses `engine_core::math`'s `cos` and `sin`, and its distance `math::pow`.
- **`aim_axes(forward) -> (right, up)`**: right is level (`forward cross z`, as `card_right`), up is `right cross forward`. Aiming straight up or down uses +x for right.

Mine, not asked:
- The exponent is applied to the distance (`u^exponent`), with 0.5 as the even disc; the design said "a disc with a centre-weight exponent" without the form.
- Which hash inputs give the distance and the angle.
- The pellet count rules for the centre pellet.
- `aim_axes` (the design built directions from a forward, right and up without saying where right and up come from; M5 would give the camera's).
- Not built: rotating a table by a hashed angle per shot (mentioned in the design's option C, not in the accepted recommendation), and any rule for when the centre pellet applies (Team Fortress 2's has one; here the game turns the flag on or off).
- Panics: a negative or non-finite radius, an exponent not above zero, a pellet index past the count.

Tests, `tests/spread.rs` (run 2026-11-12, natively and on WebAssembly in Node: 11 passed):
- a table's offsets exactly, for any shot and seed; the centre pellet on a table and on a disc;
- the same pellets for the same shot and seed, others for another shot or seed;
- over 100,000 pellets: a quarter inside half the radius for the even disc, halves and quarters by side, 19% in the outer ring, and the shares for exponents 1 and 2, each to within 0.01;
- directions on 3-4-5 triangles, a zero radius, every pellet inside the cone and some near its edge;
- `aim_axes` on four aims and as unit vectors at right angles; the three panics.

### Step 6: `Projectile`, the step (M9-Q9 A, M9-Q10, M9-Q11 A, X-Q2 A)

- **`ProjectileKind { gravity, drag, half, pierce, solid_mask, target_mask }`**: one kind's settings (a ball, a pellet, an arrow), owned by the game and passed to `launch` and to every `step`.
- **`Projectile<K> { trajectory, arc_start, time, pierce_left, passed, stopped }`**: a flight in progress, as plain state with a `StateHash` (for `K: StateHash`). `K` is the game's key for projectiles and targets, as `ActorGrid<K>`.
    - It lives in the game's entities. Since the ECS merge that means a wrapper component in the glue crate, which is not built; nothing here depends on the ECS.
- **`Projectile::launch(&kind, origin, velocity, wind)`**, `position()`, `velocity()`.
- **`step(me, &kind, dt, wind, &solids, targets) -> Vec<ProjectileHit<K>>`**: flies `dt` seconds and returns what it hit, in step 4's order: the targets it passed through, then whatever stopped it.
    - **Every shot flies** (M9-Q9 A): there is no hitscan.
    - The move tested is the chord between the arc's points at the step's start and end. Each step's chord starts exactly where the last one ended, so nothing slips between steps.
    - **`ProjectileHit { projectile, what, point, time, stopped }`**: the projectile's key (`me`), the solid or the target and zone, the projectile's centre at the hit, the flight time in seconds since launch, and whether this hit stopped it.
    - Hits are **return values** (M9-Q10 A). The game may send them on its own `Events` queue; the engine sends nothing.
    - A target passed through costs one of `pierce_left` and joins `passed`. A stop sets `stopped` and leaves `time` at the hit; a stopped projectile's `step` does nothing, and the game removes it when it likes.
    - **Wind** is a vector on the plane that the game passes each step (X-Q2 A). It acts only through drag. While it stays the same the projectile keeps one closed-form arc from launch; when it changes, a projectile with drag starts a new arc from where it is (`Trajectory::restarted`), and `arc_start` records when.
- **`chord(&kind, dt, wind)`** is the move the next `step` will test, for a broadphase.
- **Broadphase helpers:** `Chord::footprint()` and `HurtCard::footprint(&shape)` are whole-unit boxes on the plane, rounded outward. A game with many targets inserts each card's footprint in an `ActorGrid`, queries it with the chord's footprint and passes `step` only the targets found; the result is the same as passing them all.
- **Not built, by decision:** the matchlock's delay and misfire are game code (M9-Q12 A).

Mine, not asked:
- **A change of wind restarts the arc.** The two decisions, "closed-form arcs" and "wind is a vector the game passes" each step, meet here; freezing the wind at launch would ignore the vector after the first step.
- The flight time is kept as an f64 sum of the `dt`s given, so a game on a scaled clock can pass a different `dt` each step.
- `ProjectileHit::stopped`, and that a stopped projectile stays in place until the game removes it.
- `kind` is passed to every step rather than copied into the projectile (gravity and drag are copied into the trajectory at launch).
- The projectile's shape also applies against solids (`cast_sphere` since 2026-11-12, `cast_box` before), not only against zones.
- The footprint helpers, with a chord reaching 1.5 times its radius (kept from the cube, which turned to any card reached at most √2 times; a sphere needs 1 time, and the extra changes only which targets are tested), and coordinates kept within a billion units.
- **No lifetime or range:** a projectile that meets nothing flies on until the game removes it.

Tests (run 2026-11-12, natively and on WebAssembly in Node: `projectile.rs` 14 passed, `projectile_replay.rs` 3 passed once its golden was recorded; after the sphere, 2026-11-12, `projectile.rs` 15 passed and `projectile_replay.rs` 3 passed with its golden unchanged, on both targets):
- `tests/projectile.rs`: the launch state; a free flight equals its arc bit for bit and chords chain exactly; the same place for three step sizes; a wall stop with exact time; a wall exactly at a step's end is hit once, at the start of the next; a target stop; piercing a thick target without hitting it again; two targets and a wall in one step; steady wind keeps one arc and a change starts a new one; no wind effect without drag; a lobbed ball lands on a shot-only floor that a walker crosses; the `StateHash` fields; footprints overlap whenever a chord hits a card, on 20,000 seeded cases; footprints on hand cases; the sphere (written before the projectile became one, and failing on the cube): a ball passes 1.06 from a low wall's corner edge, is stopped 0.71 from it at the exact point, and a ball at 1,000 units a step is stopped by a card 0.02 thick.
- `tests/projectile_replay.rs`: a musket, a fowling piece and a bow fired in turn at 12 deer and 20 turkeys among trees, boulders and a fence, under a swinging camera and a changing wind, 600 steps, hashed every 60, with animals and shots as entities of an ECS world. Each step every shot is stepped both through an `ActorGrid` of footprints and against every target, and the two must agree. Its eleven checkpoint hashes were recorded on 2026-11-12 and match on Wasm. **The sphere did not move them:** a temporary probe (removed before the commit) compared the cube and the sphere at every contact of the run, 976 against solids and 280 against cards (each counted twice, through the grid and against every target), and none differed in time or in what was hit: every contact in this scene comes through a face, where the two agree exactly.

### Not built in M9

- **The glue crate's wrapper components** for `Projectile` (and for the game's hurt cards): Open in `DECISIONS.md`, "Track G resumes after the ECS merge".
- **Anything that reads M5's camera** (`View::ray`, `View::project`): M5 is not built. Cards take the camera's forward direction as a vector, and the game builds the shot's ray.
- **Hitscan** (M9-Q9 C was kept only as a later setting), **quadratic drag**, **a wind field** (X-Q2 C; the wind model, X-Q2 B, is "Wind" below), **painted zone masks** (M9-Q7 B) and **zones read from data files**.
- **The demo** (design step 15, with M13): it needs runs and real renders.

## Wind (`wind`)

**Decided** (Nov 11): `DECISIONS.md`, "Track G, M13 wind and scent, and M13 as built". An engine helper computes one wind for the whole field from settings, a seed and the step number, with no stored state. It holds a direction for a while with a small drift, then swings to a new one over a few seconds. Every number is a setting. There are no gusts. Consumers still get a vector (Nov 9). It lives in this crate because projectiles (here) and M13's scent (`engine-behavior`, which depends on this crate) both read it; that placing was the coordinating session's, not a design decision. Written test-first; **its tests have not been run.**

- **`WindSettings { prevailing, spread, min_speed, max_speed, min_hold, max_hold, swing, drift, drift_period }`** is how a place's wind behaves. The game owns it.
    - `prevailing` is the direction the wind blows toward, an angle in radians from +x toward +y. `spread` is how far either side of it a hold may sit.
    - `min_speed` and `max_speed` are in world units per second. Each hold draws one speed between them, and the speed changes only with a swing.
    - `min_hold`, `max_hold` and `swing` are in simulation steps.
    - `drift` is the most the small drift turns the wind, in radians; `drift_period` is how many steps it takes from one of its points to the next.
- **`at(step, seed)`** returns `Wind { velocity, direction, speed, angle, swinging }`. `velocity` is the air's velocity on the plane, which is what `Projectile::launch` and `step` take as `wind` and what scent is carried along. `vector(step, seed)` returns the velocity alone.
    - It costs a few hashes and one cosine and sine whatever the step, so a HUD can read the wind for any step, past or to come.
    - The randomness is `hash3`, as `Spread`'s is. The angle goes through `engine_core::math`.
- **A change of wind and a projectile:** during a swing or a drift the vector changes every step, so a projectile with drag starts a new closed-form arc each of those steps (`Trajectory::restarted`, decided in "Track G, M9 projectiles as built"). With `drift` at 0 the wind is exactly constant through a hold, and such a projectile keeps one arc for the whole hold.

**Mine, not asked** (how the decided behaviour is computed):
- **Cycles.** Time runs in cycles of `swing + (min_hold + max_hold) / 2` steps. In each cycle the wind waits a hashed number of steps, from 0 to `(max_hold - min_hold) / 2`, then swings to that cycle's hold. So a hold lasts from `min_hold` to `max_hold` steps, and the cycle a step falls in is found by one division. The cost of this: a long hold tends to be followed by a shorter one, and hold lengths cluster toward the middle of their range.
- **A hold's direction** is `prevailing` plus an even draw within `spread` either side. A swing turns through the angles between the two holds, never the other way round the compass, so with a `spread` of `PI` it never crosses the direction opposite `prevailing`. Two holds in a row can be close together, which makes a small swing.
- **The swing is eased** at both ends (smoothstep), in direction and in speed together.
- **The drift** is hashed points from −1 to 1 every `drift_period` steps, eased between and scaled by `drift`. It turns the direction only, and it carries on through swings.
- `Wind::angle` is not wrapped. Still air (a speed of 0) keeps a direction.
- A `swing` of 0 changes the wind at once. A `drift` or `drift_period` of 0 is no drift. Holds and swing all 0 give a new wind every step.
- Ranges given backwards (`min` above `max`) are a `debug_assert`.

Tests, `tests/wind.rs` (run 2026-11-12, natively and on WebAssembly in Node: 14 passed): the same wind for the same step and seed, in any order of asking, out to the end of the step counter; the vector is the speed along the angle; a hold is exactly constant without drift and stays within the settings; hold lengths within their range and varied, swings exactly their length; a swing turns one way without jumping, in both directions over a run; the vector never jumps; the drift stays within its limit, moves slowly and leaves speeds and timing alone; directions and speeds vary between holds; a constant wind; still air; a swing of no steps; settings that leave no time.

## M10: aim assist, cover and shot bending

Track G, M10. **Decided** (Nov 12): `DECISIONS.md`, 2026-11-12, "Track G, M10 aim assist". Design: `docs/design/g-aim-assist.md`. Split by job (M10-Q1 B): the look side (the choice of target, slowdown, magnetism, lock-on) is `engine_core::aim_assist` (`docs/spec/core.md`, "Aim assist"); the parts that need the solids or the arcs are here. **The tests are written first and have not been run.**

### Step 2: cover (`aim_cover`, Q3)

- **`mark_hidden(&solids, eye, &mut candidates, mask)`** casts a point from the eye to each visible candidate's aim point (`Solids::cast`) and marks it hidden when a solid on a layer in `mask` blocks it. The game passes the shot's solid mask, so assist never pulls toward an animal the shot can't reach. A candidate already hidden stays hidden.
- Mine, not asked: the cast is a point, not a box of the projectile's size, and it goes to the aim point only (a target whose aim point is hidden but whose edge shows counts as hidden).

Tests (run 2026-11-12, natively and on WebAssembly in Node: 4 passed): `tests/aim_cover.rs` (a tree hides a deer behind it and not one beside it; a low fence under the line doesn't hide, a tall one does; only solids on the mask hide; already hidden stays hidden and nothing else changes).

### Step 5: shot bending, straight (`aim_bend`, Q2)

- **`BendTarget { point, velocity }`** (`BendTarget::still(point)`): what a shot may bend toward. The game passes the chosen target's aim point and velocity (`engine_core::aim_assist::AimTarget`'s).
- **`bend_shot(&kind, origin, velocity, wind, &target, cone) -> Bend { velocity, bent, flight }`**: the launch of the same speed that meets the target, used only if it is within `cone` radians of the player's launch `velocity`; otherwise, or with a cone of 0 or less, or no speed, the shot is exactly the one given (`bent` false, `flight` none). `flight` is the time at which the bent shot meets the target. `cone` is the weapon's cone already scaled for the class and the player (step 7).
- **Before spread:** the game takes the bent velocity's direction as the aim for `aim_axes` and `Spread`, so pellets spread round the bent aim.
- Step 5 aimed straight at the point, which is exact for a shot nothing pulls or slows; step 6 replaced that with the arc solve.

Mine, not asked (step 5): the cone measured between the solved launch and the player's launch; the speed kept (a bow's or a gun's launch speed is the game's); a target at the muzzle is never bent toward.

Tests (run 2026-11-12, natively and on WebAssembly in Node: the file's 15 passed): `tests/aim_bend.rs` (step 5: a still target; inside the cone it turns onto the target at the same speed with its flight time; outside the cone, a cone of 0, a negative or NaN cone, unchanged bit for bit; a target behind or at the muzzle, and a shot of no speed; never more than the cone, 2,000 seeded cases; pellets spread round the bent aim; a bent bolt hits a deer through `Projectile::step` that the unbent one misses).

### Step 6: shot bending on arcs (Q5, the owner's answer, not the recommendation)

- **The solve:** a bent shot's launch is solved so its arc meets the target allowing for **drop, drag, wind and lead**, and is used only within the bend cone; **always the low arc** (`DECISIONS.md`, 2026-11-12, Q5; the recommendation had left wind out). The wind is the one `bend_shot` is given, the firing step's, held steady over the flight; a wind shift in flight can still make the shot miss (M9's decided restart). Lead is from the target's velocity: `card_velocity(&card, dt)` is a card's `(anchor − previous) / dt` (0 for no time).
- **How** (my derivation, written in the design's Q5 and in `aim_bend.rs`): M9's closed form is linear in the launch velocity, `p(t) = origin + v0 s(t) + q(t)`, with `s(t) = t phi1(mu t)` and `q(t)` the flight of a launch at rest, both read from `Trajectory` itself so the solve and the flight agree. For a flight time `t` the launch that is at `P(t) = point + velocity t` is `v0(t) = (P(t) − origin − q(t)) / s(t)`; the solve finds the first `t` at which `|v0(t)|` is the launch speed. `|v0|` grows without bound as `t` shrinks, so the low arc is the first of `SOLVE_SAMPLES` (64) even samples up to `SOLVE_REACH` (4) times the straight time at which it is at or under the speed, narrowed by `SOLVE_HALVINGS` (60) halvings. Fixed counts, never "until close enough". No sample under the speed is out of reach: unchanged.
- `Bend::flight` is the solved flight time; the launch's speed matches the player's to rounding.

Mine, not asked (step 6): the counts 64 and 60 and the reach of 4 times the straight time (a shot that would need longer counts as out of reach; a low arc hidden between two samples near the edge of reach is missed); the flight's upper end of the last halving taken as the answer.

Tests (run 2026-11-12, with step 5's): `tests/aim_bend.rs` (step 6: a dropping arrow meets a still target, aiming above it, at its speed; drag and a steady wind allowed for, and in still air the same launch misses; a running target led; always the low arc, checked against the drag-free closed form, and an aim near the high arc unchanged; out of reach unchanged, without and with drag; the same every time; a card's velocity; a bent arrow hits a running deer in the wind through `Projectile::step` where the straight aim misses). Step 5's tests stand: with no pull the solve is the straight aim.

### Step 8: the replay (Q9)

- `tests/aim_assist_replay.rs` (run 2026-11-12, natively and on WebAssembly in Node: 4 passed once its golden was recorded): a scripted pad hunt of 600 steps at 60 Hz. Three deer cross a field among four trees in a shifting, drifting wind (`WindSettings`); the player sweeps the right stick, sometimes still, sometimes moving; an arrow (drag 0.25) is loosed along the aim every 75 steps. Each step the deer are candidates, `mark_hidden` casts for cover, `choose_target` picks, `assist_look` turns the eye, and each arrow is bent with `bend_cone` and `bend_shot` and flown with `Projectile::step` against the deer's cards. The eye, the assist state and every arrow are hashed every 60 steps, and every hit as it happens.
- **`HUNT_GOLDEN` is `0x5a2881ac1af594ee`**, recorded natively on 2026-11-12; the WebAssembly build matches (they share it until they first diverge, `DECISIONS.md`, Nov 4). The same twice; different from the hunt without assist; and with every strength 0, or every tuning off, the hunt matches a hunt with no assist code at all (`Look::apply` on the stick, shots as aimed), bit for bit.
- The settings in the test (`gentle()`) are my starting numbers for the test, not tuned values; tuning is the owner's, in the demo.

### Step 9: the tuning scene (`examples/aim-tuning`, Q9)

- **Built, not run** (the owner plays it; its builder ran nothing). `cargo run -p aim-tuning --release` natively; the web build is the crate as a `cdylib` with `web/index.html`, made like the other web demos (no `xtask` step was added for it). Four deer cross a field among nine trees in a shifting wind; look with the mouse (pointer lock), a pad's right stick, a touch drag on the right of the screen, or the arrow keys (class `None`); walk with WASD, the left stick or a floating touch stick; loose arrows with the left button, Space, the right trigger or a touch button. Keys 1, 2, 3 (or Select) pick Off, Gentle, Strong; M turns mouse assist on and off (its own flag, `Hunt::mouse_assist`, kept through preset changes: a preset sets the mouse's strength to its pad strength while the flag is on, 0 for Off, and never turns it off; fixed 2026-11-12 after M10's demo review found Off turned it off for good; tests `mouse_assist_stays_on_through_the_presets` in `tests/hunt.rs` and `the_mouse_square_shows_mouse_assist_on_even_at_off` in `tests/overlay.rs`, written first, passing natively and on WebAssembly in Node); L (or West) lock-on; O (or North) the overlay.
- **The overlay:** the chosen deer lighter and the reticle red while a target is chosen (Q10 B); the window's outer edge (fainter as its weight falls) and inner edge; hidden deer marked; the bend cone round the reticle; magnetism's turn as dots; bent arrows yellow; the preset (a square each for Off, Gentle and Strong, only the chosen one lit; fixed 2026-11-12 after M10's demo review found it lit `i < level`, so Strong lit two and the third never lit), mouse and lock-on as squares. Test: `examples/aim-tuning/tests/overlay.rs`, written first and seen failing, then passing natively and on WebAssembly in Node. Reading the three squares as "one per preset" is mine: the scene's comments said only "three squares for the preset", and the coordinating session's brief said to light exactly the chosen preset's square when unclear. Shots, bends and hits are logged every ten seconds.
- **The touch controls are drawn** (found by M10's demo: they worked but nothing showed them). The scene draws them as M2 specifies (`docs/spec/ui.md`, "On-screen touch controls"): an `engine_ui::touch::TouchDraw` synced once a step, after the step's input and the scene's `begin_step`, on screen-pass layer `TOUCH_LAYER` (2^20, above the few hundred layers the scene's own shapes number up from 0). This adds `engine-ui` (a path dependency in the workspace) to the example, and so one line to `Cargo.lock`. Mine, not asked: the look, a white ring for the stick's base, a white disc at half its width for the knob, a dark disc for the fire button (red-orange while pressed) with a small white dot as its icon; the ring and disc are 64-texel images made in code (`draw::round_image`), as the scene's white square is. Test: `examples/aim-tuning/tests/touch.rs` (the stick's base and knob, the button's panel and icon are the topmost screen-pass items, where `TouchControls::drawn()` places them), written first and seen failing without the sync, then passing on 2026-11-12 natively and on WebAssembly in Node.
- Its numbers (the presets' strengths, each class's tuning, the window, the bend cone, the ramp-in and the lock rate) are my starting points to tune, not decided. The mouse, when turned on, gets touch's tuning (decided, answer 1).
- The scene is drawn as flat shapes in the screen pass through `View::project`, not with the first-person billboards and ground: it is for judging feel. Trees, deer and arrows are drawn far first, each on the next layer, sorted together by view depth (a tree's or deer's foot, an arrow's centre; equal depths keep trees, deer, arrows in that order). Before 2026-11-12 arrows were drawn after all the trees and deer, so one behind a trunk showed in front of it (found in M10's demo review); test `examples/aim-tuning/tests/depth.rs`, written first and seen failing, then passing natively and on WebAssembly in Node. Its art, GI and the rule-9 demo document are not built.
- Tests (run 2026-11-12, natively and on WebAssembly in Node: 6 passed): `examples/aim-tuning/tests/hunt.rs` (starts Gentle with the mouse and lock-on off; presets; a still player's view never moves; with assist off the look is `Look::apply` on the summed input bit for bit; an arrow flies and is removed; a scripted two-minute pad hunt is the same twice).

### Not built in M10

- **The owner's tuning run** on a pad and a phone, and the numbers it keeps.
- **The demo document** (rule 9), natively and on the web, through `docs/demo-checklist.md` and an independent review: the coordinating session's.

## Open

- **Demo** (design step 7): a debug view of boxes, grid and contacts, native and web. It needs runs and real renders, so it waits until tests may run.
- **M9's demo** (its design's step 15): debug views of arcs and cards, native and web; the same wait.

## One-way solids (track B2a)

**Decided** (`DECISIONS.md`, 2026-11-30, "Track B2, B3 and B5" and "the plan"): boxes and tiles, not ground lines.

- `Solids::set_one_way(handle, bool)` and `TileMap::set_one_way(col, row, bool)` mark a solid one-way. `is_one_way` reads the mark back.
  - A box added in a reused slot is two-way.
  - Setting a tile again, or making it a slope, clears the mark.
- **In a move,** a one-way solid stops only a downward move whose feet start at or above its top. Moving up, sideways, or down from below its top, the mover passes through.
- **In a query,** a one-way solid counts only where the queried box's lowest row is the solid's top row. So `collides` one unit down sees it as ground, and a body passing up through it isn't inside a wall.
- `Actor::drop_through`, false from `Actor::new`, makes an actor's moves ignore one-way solids. It is not part of the actor's state hash. The controller sets it while dropping (B2b).

**Mine, not asked:** the mark set by handle or tile rather than as a `SolidBox` field (which would break every box literal), the top-row rule for queries, and keeping `drop_through` out of the hash.

Tests: `tests/one_way.rs`, 6:
- a fall stops on top;
- up and sideways pass, and so does a fall from below the top;
- a dropping actor falls through;
- one-way tiles;
- a reused slot is two-way;
- a replay of a jump onto the ledge and a drop to the floor, against its golden.

## Moving solids (track B3a)

**Decided** (`DECISIONS.md`, 2026-11-30, "Track B2, B3 and B5" and "the plan"): riders are carried by position delta, and a squish is a callback for the game to decide.

`Solids::move_solid(handle, by, actors) -> Vec<Squish>` follows Thorson's model. The box moves by whole units, along x and then along y, and blocks nothing while it moves. For each actor, in the order given:
- **Pushed:** an actor the box's new place overlaps is pushed clear, through its own collision. If a solid stops the push, a `Squish { actor, solid }` is returned and the actor is left overlapping, for the game to decide.
- **Carried:** an actor standing on the box (its feet on the top, across it, colliding with its layer) is a rider. It is carried the same amount, through its own collision. A rider stopped by a wall stays against it and is not squished.
- **One-way boxes** carry riders and lift what was above their top, but push nothing sideways or down.
- A disabled box moves alone. A stale handle moves nothing (a panic in debug builds).

**Mine, not asked:**
- x before y, and actors in the order given;
- the one-way rule;
- a fractional move left to the caller.

Tests: `tests/moving.rs`, 6:
- a rider is carried;
- an actor in the way is pushed, and others are left;
- one pushed into a wall is squished;
- a rider carried into a wall stays against it;
- a one-way box carries but doesn't push sideways;
- a replay of a lift with a rider pushing a floating actor, against its golden.

## Surface tags (track B5b)

**Decided** (`DECISIONS.md`, 2026-11-30, "Track B2, B3 and B5" and "the plan").

`Surface` is a bit set with `NO_CLING`, `SLIPPERY` and `HAZARD`, combined with `|`.
- **Setting tags:** `Solids::set_surface(handle, tags)` for a box, `TileMap::set_surface(col, row, tags)` for a tile.
  - A box added in a reused slot has no tags.
  - Setting a tile again, or making it a slope, clears its tags.
- **Reading tags:** `Solids::surface_at(SolidRef)` reads them for whatever a query or move met.
- **Helpers:** `Solids::aabb_of(SolidRef)` gives a box's or a whole tile's box. `Solids::has_surfaces()` lets the controller skip all of this when nothing was ever tagged.

**Mine, not asked:** the bit set, setting tags by handle and tile, and the never-tagged shortcut.

Tests: `tests/surfaces.rs`, 2: a box's tags, and a tile's.
