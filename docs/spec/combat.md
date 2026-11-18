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

## The combat core (step 2, `shapes` and `vitals`)

`DECISIONS.md`, 2026-11-18, "Track H step 2, the combat core" and "Track H step 2: knock-back,
hit-stop and the file keys".

- **`HitEffect { damage, impulse, push, stun, hitstop }`**, all 0 by default. `damage` is in
  quarter lanterns; `impulse = [away, up]` sets velocity at once (the wanderer's hurt hop);
  `push = [speed, drag]` drives the target away while it's stunned, slowing by the drag (the
  beetle's stun push); `stun` is seconds; `hitstop = [seconds, scale]` is the whole world's, on
  the game's `ScaledClock`.
- **The file:** `[defaults]` gives a creature's hits these keys, and each `[[hit]]` or frame hit
  may override any of them (a hurt shape takes none: an error). `[target]` gives the figure as a
  target its `health` (quarters, 1 or more) and `safe` (seconds), both needed; `target()` reads
  it, none without. `Posed::effect` is a hit's effect, none for a hurt.
- **`Vitals::new(spec)`:** whole, not safe, not stunned. `take(effect, from, at)` lands a hit from
  a hitter at x `from` on the target at x `at`, giving an `Outcome { damage, impulse, hitstop,
  died }`, or none when ignored. `step(dt)` counts down and returns how far the push moves the
  target along x. `health()`, `dead()`, `safe()`, `stunned()`; `safe_left()`, `stun_left()` and `push()` (signed) for drawing (track H step 5).
- **At 0 health** the kit reports the death once and the game decides what follows.
- **The builder's own (not asked):** the safe time starts only when a hit does damage, and while it
  runs every hit is ignored; damage takes no more than the health left; the dead take no more
  hits; "away" is +x when the target is at or right of the hitter, as lanternfold's stun has it;
  the push runs while the target is stunned, a step at a time exactly as lanternfold's
  `Stun::step`, and stops with the stun.

Tests: `tests/vitals.rs` (quarters taken and the impulse and hit-stop handed back; away from the
hitter both ways; every hit ignored through the safe time; a hit without damage starting none; the
stun's push step by step against lanternfold's, and the other way; health stopping at 0 and a death
reported once) and `tests/shapes.rs` (a hit's effect from the defaults with its own keys over
them, a frame hit's too; the target table; no defaults, no effect; a hurt with damage refused; a
negative damage refused).

## Area effects (step 3, `areas`)

`DECISIONS.md`, 2026-11-18, "Track H step 3, area effects".

- **`Area::new(name, centre, reach, time, mask, effect)`:** a ring from `centre` growing from 0 to
  `reach` over `time` seconds, as a shock wave, carrying a hit's mask and `HitEffect`. `step(dt)`;
  `radius()`; `done()` once at its reach; `name()`, `centre()`, `effect()`.
- **`reaches(shape)`:** a hurt shape on a layer in its mask that the disc so far shares area with,
  so a shape is reached once the ring's edge gets to its nearest point; filled, nothing inside
  skipped.
- **The builder's own (not asked):** the ring grows linearly; a time of 0 is full at once; the disc
  tested is the radius rounded to whole world units, by `TriggerShape::intersects`; it holds its
  reach once there; who it has hit is the caller's to keep.

Tests: `tests/areas.rs` (growing to its reach and done; no time, full at once; reached by the
edge at the nearest point, on a layer in its mask, beyond its reach not, a hit shape not; its name,
point and effect).

## Creature responses (step 4, `shapes` and `vitals`)

`DECISIONS.md`, 2026-11-18, "Track H step 4, creature responses". "Drawn to light" is not here: it
comes later, with behaviour, reading track O's light query.

- **`Responses`**, from the file's `[responses]` (`CombatShapes::responses()`; the defaults
  without one; unknown keys and wrong types refused): `only_hurt_while_stunned` and
  `harmless_while_stunned` (true or false, false by default), `stunned_by` (names; none given:
  any stun applies; an empty list: none does) and `immune_to` (names).
- **`Vitals::with_responses(spec, responses)`** enforces them; `Vitals::new` answers plainly.
  `take_hit(name, effect, from, at)` gives a hit or area its name: one in `immune_to` is ignored;
  damage lands only while stunned for a creature only hurt while stunned; stun and push apply only
  when `stunned_by` allows the name. `take` is `take_hit` with no name. `harmless()`: stunned and
  harmless while stunned, so its own hits and areas don't land (the glue enforces it).
- **The builder's own (not asked):** "while stunned" for damage means stunned when the hit
  arrives, so a hit's own stun doesn't count for its own damage; an absent `stunned_by` and an
  empty one differ (any; none); an unnamed hit is in no list.

Tests: `tests/vitals.rs` (immune by name; only the named hits stunning, and an empty list stunning
none; hurt only once stunned, its own stun not counting; harmless only while stunned; an unnamed
hit in no list) and `tests/shapes.rs` (the table read; the defaults without one; an unknown key, a
non-boolean flag and a name list that isn't an array refused).
