# Physics (`engine/physics`, crate `engine-physics`)

Layer 5 of the architecture in `SPEC.md`. Track G, M8 collision and movement. Design questions and sources: `docs/design/g-collision-behavior-paths.md` (M8-Q1 to Q11).

## Decided

**Decided** (Nov 9): `DECISIONS.md`, "Track G, M8 collision, M11 behavior and M12 pathfinding". The modules are written test-first. Their tests haven't run yet: track G tests wait until 3b-GI is code complete ("Track G working rules").

- **Model:** Thorson's solids and actors ("Celeste & TowerFall Physics", [S1] in the design doc), on one 2D plane whose axes the game names. Static solids only. Moving solids, riding, squish and the platformer layer come after the game.
- **`Aabb { pos, size }`** (i32, `IVec2`): overlap when they share area, so touching edges don't count (Meat Grinder's `overlaps`). A zero-size box overlaps a box it lies strictly inside. The sums use i64, so they never overflow.
- **`Solids`** is the game's resource: `SolidBox { aabb, layer }`s, plus an optional `TileMap` (`new`, `from_rows` with `#` for solid, `set`, `is_solid`, `tile_box`, `bounds`, a `layer`, and `outside_solid`).
    - `query(aabb, mask)` returns every solid on a layer in `mask` that the box overlaps.
    - Results are sorted as `SolidRef`s: tiles by row, then column; then boxes by id (their index); then `Outside`.
    - Outside the map is four half-planes, used only when `outside_solid` is set.
    - **Static grid:** a dense uniform grid over the boxes' bounds (CSR arrays). The cell size changes speed only, never results.
- **`Actor { pos, size, remainder, layer, mask }`** is a field of the game's entity struct.
    - `move_x(amount, &solids)` and `move_y` add `amount` to the f64 remainder and move its whole part, by `floor`, so the remainder stays in [0, 1).
    - **Swept per axis:** each solid's overlapping shifts form an interval, and the move stops before the first. This must equal Thorson's unit-by-unit move, which the tests use as the reference.
    - Returns `Option<Hit { solid }>`, naming the smallest `SolidRef` met at the stopping unit.
    - The remainder is left as it is on a hit, as in [S1].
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
- An amount that is negative, or more than half the size on its axis, panics (the builder's judgment, not yet confirmed). Exactly half leaves a zero-size box at the centre.

Tests:
- `tests/aabb.rs`: the overlap truth table, the i32 ends, the `StateHash` bytes, the shrink.
- `tests/solids.rs`: equals brute force on 10,000 seeded cases; no change with cell size; the sort order; the outside.
- `tests/moves.rs`: equals the unit-by-unit reference on 2,000 seeded cases × 10 moves; never ends inside a solid; the 0.25 remainder; flush stops; masks; tile and outside hits; sliding.
- `tests/actor_grid.rs`: equals brute force; sorted; no despawned handle.
- `tests/replay.rs`: a kitchen, one chef and 40 wanderers, 600 steps. Its golden is not recorded yet.

## Open

- **Demo** (design step 7): a debug view of boxes, grid and contacts, native and web. It needs runs and real renders, so it waits until tests may run.
