# Combat (`engine/combat`, crate `engine-combat`)

Track H, the combat kit (`DECISIONS.md`, 2026-11-18, "Track H, the combat kit"): hit and hurt
shapes, health, damage, invulnerability, hit-stop, knock-back, stun and death, area effects and
creature responses, for lanternfold's creatures and any action RPG. The rules are plain types,
headless and testable without the ECS; `engine-glue` wraps them. Depends on `engine-core`,
`engine-physics` (the trigger shapes) and `engine-agent` (its TOML reader).

## Decided

- **Steps:** H1 hit and hurt shapes; H2 the combat core; H3 area effects; H4 creature responses
  from data; H5 lanternfold's beetle on the kit, with a second creature differing only in data.
- **Health is Zelda style:** each lantern is like a heart, and a hit can take part of one, all of
  one or more than one. Damage numbers are never shown; damage is reported as events.
- **Boss phases** are decided when a boss exists.

## Hit and hurt shapes (step 1, `shapes`)

`DECISIONS.md`, 2026-11-18, "Track H step 1, hit and hurt shapes" and "Track H step 1: the shape
file, layer names and overlap".

- **`Layers::new(names)`:** a game's layer list, each name a bit in order (1, 2, 4...), at most
  32, no name twice. `bit(name)` and `mask(names)` (an error names an unknown layer).
- **The shape file:** one TOML file per figure beside its art, read by
  `CombatShapes::read(text, &layers)`.
    - `[[hurt]]` and `[[hit]]` tables: a `name`; a `bone`, or none for the figure's root; a hurt's
      `layer` or a hit's `mask` (layer names); exactly one of `box = [x, y, w, h]`,
      `circle = [x, y, r]` or `polygon = [[x, y], ...]`; and optionally `clip` with
      `frames = [first, last]`, together, for the frames of that clip the shape is on.
    - `[[frame]]` tables: a `clip` and `index`, and `hit` and `hurt` arrays of inline tables (a
      name, a mask or layer, one shape), in the figure's space, on only on that frame.
    - Errors name the line: an unknown key, a missing name, layer or mask, an unknown layer, no
      shape or two, a negative size or radius, a polygon of fewer than 3 corners, a clip without
      frames or frames without a clip, frames out of order.
- **`pose(root, bone, playing)`:** the shapes on now as `Posed { name, role, shape }`, the shape a
  `TriggerShape` in whole world units. Bone shapes ride `bone(name)`'s place in the world (none
  named: `root`); the frame lists for `playing` (the clip and frame playing) ride `root`. An
  unknown bone is an error.
- **`meets(hit, hurt)`:** a hit meets a hurt where its mask holds the hurt's layer and they share
  area (`TriggerShape::intersects`, in `engine-physics`).
- **The builder's own (not asked):** shapes are numbers in their bone's or figure's units, posed in
  f64 and rounded to whole world units; a box turned or sheared becomes a polygon; a circle scales
  by the larger of its bone's axis scales; a polygon that rounding leaves no longer convex falls
  back to its bounds; posed shapes come in file order, bone shapes first.

Tests: `tests/shapes.rs` (layers as bits, unknown and repeated names, more than 32; the approved
sketch read and posed on its bones, the bite on only during its frames, a frame's own list; a
turned box as a polygon and a scaled circle; a hit meeting a hurt only on a layer in its mask and
where they share area; a bad file refused naming what and where; an unknown bone).
