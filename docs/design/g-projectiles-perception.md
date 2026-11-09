# Track G, wave 2: projectiles and hit tests (M9), perception and flocking (M13): design questions

**Status: Open.** Written Nov 9, 2026 for the owner to answer before either module is built (`CLAUDE.md` rule 2). Nothing here is decided. "My recommendation" and "my judgment" mark my own proposals. Facts about papers, games and libraries cite the page I opened, listed under Sources as [P1] to [P24]. Where I couldn't confirm something it says "not confirmed".

Context:
- The modules plan (`docs/design/game-modules-plan.md`, approved Nov 9): M9 goes in the physics crate and needs M8; M13 goes in the behavior crate and needs M11. Both are wave 2.
- The boundary test (approved Nov 9): a metroidvania could use each module unchanged, with only its settings passed in. Hunt tracking stays in the game.
- The motivating game, harvest-1621: a first-person 2.5D hunt in a diorama with a matchlock musket, a fowling piece (shot), a snaphance and a bow; projectile arcs (brief Q10); animals with sight and hearing (scent and wind still open); flocks of turkeys, ducks and geese and deer herds; tracks and signs; villagers walking in a kitchen.
- M5, the first-person view, is being designed in parallel by another session. I have not read its answers; every question below that touches the camera says so.

Rules that shape every answer (unchanged from wave 1, `docs/design/g-collision-behavior-paths.md`):
- **Pure step** and **deterministic gameplay math** (`SPEC.md`, principles 1 and 5): f64 with exactly rounded operations, std's `sqrt`, transcendentals only through `engine_core::math` (libm `=0.2.16`).
- **Replays:** each build reproduces its own replays; native and wasm may differ, shared goldens stay until they first diverge (`DECISIONS.md`, Nov 4).
- **Fit with the world** (M8-Q9, Decided Nov 9): engine types are fields in the game's entity struct, shared data is a resource, results come back as return values.
- **Tests:** written first; track G tests aren't run until 3b-GI is code complete, and since Nov 9 tests run only when the owner says so (`DECISIONS.md`, "Track G working rules" and "Running tests and commands").

---

## 1. What exists

| Piece | Where | Use for M9 / M13 |
| --- | --- | --- |
| `Vec2` (f64), `IVec2` (i32), exactly rounded ops, `StateHash` | `engine/core/src/vec.rs:15`, `:22`, `dot` `:34`, `length` `:43`, `normalized_or_zero` `:48` | Steering maths. **No `Vec3`**: a shot from the camera into the diorama is 3D |
| libm wrappers: `exp` `:51`, `ln` `:61`, `pow` `:76`, `sqrt` `:81`, `atan2` `:46`; `fast_cos_sin` `:96` | `engine/core/src/math.rs` | Drag (`exp`), Gaussian spread (`ln`). **No `expm1`** wrapper, though libm 0.2.16 has it [P24] |
| `hash3(x, y, z, seed)` `:34`, `to_unit_f64` `:44` | `engine/core/src/hash.rs` | Stateless pellet spread and wander, as M11's `random` does |
| `Events<T>` `:14`, `Outbox<T>` `:61` | `engine/core/src/events.rs` | Noise events inside the sim; sounds leave via the outbox, so hearing can't read audio |
| `Camera.distance` (the M4 dolly) | `engine/core/src/camera.rs:480` | The only depth on the camera today. Eye height, yaw and pitch are M5's |
| `Aabb { pos, size }` i32, `shrunk` `:41`, `overlaps` (touching doesn't count) `:56` | `engine/physics/src/aabb.rs:10` | Footprints and hurt zones in whole units |
| `Span::first_overlap` (exact swept interval per axis) | `engine/physics/src/aabb.rs:122` | The integer sweep M8 uses; M9's segment test is f64 and 3D, so it is new code |
| `Solids::query(aabb, mask)` sorted `:317`, `collides` `:354`; layers are `u32` bits | `engine/physics/src/solids.rs` | Scenery. **2D only, no height**, and no segment or ray query |
| `Actor`, `move_x` / `move_y` returning `Option<Hit>` | `engine/physics/src/actor.rs:18`, `:51`, `:60` | How flock members actually move after steering |
| `ActorGrid::insert` `:67`, `query(aabb, mask)` sorted by handle `:84` | `engine/physics/src/actor_grid.rs` | Broadphase for hurtboxes and for neighbour searches |
| `Context` `:46`, `Dice` `:54`, `Tree::tick` `:435` | `engine/behavior/src/tree.rs` | Perception feeds conditions and utility inputs; no blackboard |
| `line_of_sight(grid, from, to)`, exact integer grid walk, corner rule | `engine/behavior/src/path/smooth.rs:9` | A ready sight test on a `NavGrid`, 2D only |
| `NavGrid::passable_at` | `engine/behavior/src/path/grid.rs:191` | Path distance for sound (M13-Q5 C) |
| `Follower::update` → `Steer::Move(velocity)` | `engine/behavior/src/path/follow.rs:63` | The desired velocity steering blends with. Local avoidance was deferred here (`docs/spec/behavior.md`, Open) |

Nothing in the engine flies, perceives or flocks today.

**Meat Grinder (read only):** no projectiles, senses or flocking (a search of `src/` for projectile, bullet, flock, separation and hear found only gore and audio). Two things carry over:
- Gravity "exact for constant acceleration" per step, `y += vy·dt + ½·g·dt²` then `vy += g·dt` (`MeatGrinder-reuse-research/src/game.js:923-925`).
- The hitbox shrink (`src/game.js:549`), already ported as `Aabb::shrunk`.

---

## 2. Questions shared by M9 and M13

**X-Q1. What blocks shots and sight, and does scenery get height?** M8 kept "a height interval possible later" (M8-Q1, Decided Nov 9). A fence blocks walking but not shots or sight; a bush blocks sight but not shots or walking; a tree trunk blocks all three. Today every M8 solid blocks at every height.

| Option | What it means | Trade-offs |
| --- | --- | --- |
| A. M8 solids as they are, with layer bits choosing what blocks what (walk, shot, sight) | A shot or sight ray asks `Solids` with a mask | No type change. Nothing can be shot or seen over |
| B. A plus an optional height span `[z0, z1)` on `SolidBox` and on a `TileMap`; `None` means every height, as today | A low fence blocks feet, not shots aimed above it | One optional field in M8, existing behaviour unchanged. Shots, sight and M10 aim assist all use one 3D query |
| C. A separate `Occluders` resource of 3D boxes, apart from movement solids | Authored twice | Leaves M8 untouched; duplicates level data and its grid |
| D. Occlusion from the rendered art (GI's distance field) | | Not allowed: gameplay must be deterministic on the CPU; GPU results are for visuals only (`SPEC.md`, "Language and runtime", Nov 1) |

My recommendation: **B**, with a new `Solids::cast(segment3, mask)` returning the first solid along a segment. Its broadphase walks the static grid cell by cell, the voxel-traversal technique of Amanatides and Woo, which needs "two floating point comparisons and one floating point addition" per cell step (seen through a search summary and the paper's listing; the paper itself was not opened [P11]).

**X-Q2. Where does wind come from?** (Needed only if M9-Q4 or M13-Q1 takes wind.)

| Option | Trade-offs |
| --- | --- |
| A. The game passes a wind vector each step (gusts are the game's) | Principle 3. One value for the whole diorama |
| B. An engine wind model: a base vector plus hashed gusts over time | Reusable; another set of settings |
| C. A wind field over the area (a grid of vectors) | Wind around buildings; nothing in the brief asks for it (my judgment) |

My recommendation: **A**, as a horizontal `Vec2` on the floor plane, with B as a helper later if two games want it.

---

## 3. M9 Projectiles and hit tests (physics crate)

### Research summary

- **Closed form:** drag-free flight is `x = v₀t·cos θ`, `y = v₀t·sin θ − ½gt²`, a parabola [P7]. Linear (Stokes) drag also has a closed form, with `e^(−μt)` terms; quadratic drag "can not be easily solved analytically" and needs numerical integration [P7]. For small μ, `(1 − e^(−μt))/μ` loses digits; libm's `expm1` "stays accurate for small x" [P24].
- **Stepped:** explicit Euler is exact only "when the rate of change is constant over the timestep", so under gravity "there is error in the integrated position"; semi-implicit Euler is also order 1; Fiedler recommends semi-implicit Euler for most games [P6]. The per-step form Meat Grinder uses is exact for constant acceleration (`src/game.js:923`).
- **Ray against box:** the slab method clips the ray against each pair of planes; with reciprocal directions, IEEE infinities handle a zero component, but a ray starting exactly on a slab gives `0 · ∞ = NaN` and needs care [P8].
- **Swept shapes:** "inflate the static box by the moving box's size" and test the movement segment against it; a swept circle against a box needs rounded corners and a second test [P9]. Ericson's *Real-Time Collision Detection* covers ray or segment against sphere, box and cylinder (5.3.2, 5.3.3, 5.3.7), and dynamic tests including interval halving (5.5.1), moving sphere against AABB (5.5.7) and moving AABB against AABB (5.5.8) (table of contents only [P10]).
- **Shot spread in games:** Team Fortress 2's multi-pellet weapons "guarantee a pellet straight down the crosshair" if not fired in the last 0.25 s, and "when fixed weapon spread is enabled, shotguns use a fixed spread pattern" (the Scattergun's is 3×3) [P13]. Hitscan there means "infinitely-thin lines" with no flight [P13].
- **Real shot patterns:** measured as the share of pellets inside a 30-inch circle at 40 yards; a cylinder (unchoked) bore gives about 40% [P14]. Practical choke dates from 1874 onward [P14], so a 1621 fowling piece is unchoked (whether the game cares is the game's).
- **Sampling:** choosing radius and angle both uniform "gives a concentration of points in the center"; uniform needs `√r` [P15]. Gaussian pairs come from Box–Muller, or its polar form with no trig, accepting about π/4 of pairs [P16].
- **Hitboxes:** "a hurtbox is a hitbox used to detect incoming sources of damage"; the terms aren't standardised; animated objects get "hitboxes attached to each moving part" [P17].

### Questions

**M9-Q1. How does a shot from the camera hit an animal on the floor plane?** The animal is an M8 footprint on the plane `(a, b)`; the shot comes from the eye at a height, into depth.

| Option | What it is | Trade-offs |
| --- | --- | --- |
| A. Floor plane only | The shot is a 2D segment on the plane; height ignored | Simplest. Can't miss over a turkey's back or hit a flying goose; doesn't match what's drawn |
| B. World box: footprint × height interval | A hurtbox is a 3D box (the footprint plus `[h0, h1)`); zones are sub-boxes | Exact slab test [P8]. A deer drawn side-on but seen head-on has the wrong width unless the footprint changes with facing |
| C. Card: zones in the sprite's own plane | Each target has a thin slab at its depth, facing the camera as its billboard does, with zones in (across, up) units | Matches the drawn art at any facing. The card's facing depends on the camera, which is sim state, so it stays deterministic. Needs M5's answer on yaw: with no yaw, a card is just a constant-depth slab |
| D. Full 3D shapes per bone | Capsules or spheres on M6 bones | The most accurate, the most code; the art is painted sprites |

My recommendation: **C**, falling back to B's box when M5 has no billboards. Hit zones are 2D boxes on the card, so they are authored against the art (M9-Q7).

**M9-Q2. Number types for flight.**

| Option | Trade-offs |
| --- | --- |
| A. A new `Vec3` (f64) in `engine-core`, under `Vec2`'s rules; M8 units convert exactly (`i32` to `f64`) | One type for shots, sight rays and M10. A core change |
| B. `Vec2` on the plane plus an f64 height | No new type; every function takes two arguments |
| C. Integer units with a remainder, as M8 actors | Exact; a slab test on integers needs rationals |

My recommendation: **A**.

**M9-Q3. Integrating the arc.**

| Option | Trade-offs |
| --- | --- |
| A. Per step, exact for constant acceleration (`p += v·dt + ½a·dt²`, Meat Grinder's form) | Simple, stateful. Rounding accumulates over steps |
| B. Closed form from launch: `p(t) = p₀ + v₀t + ½at²` (or the linear-drag form [P7]), evaluated at each step's time | No accumulation; any query time (M10 can predict the arc, a debug view can draw it). The state is just launch point, velocity, time |
| C. Semi-implicit Euler [P6] | The usual game choice; position error of order `a·dt²` per step against the true arc |
| D. RK4 or substeps | Only needed for quadratic drag [P7] |

My recommendation: **B**.

**M9-Q4. Drag and wind.**

| Option | Trade-offs |
| --- | --- |
| A. None: pure parabolas | Readable, cheapest. Wind can't act |
| B. Wind as a constant sideways acceleration, no drag | Still a parabola. Physically odd: a musket ball drifts as much as an arrow (my judgment) |
| C. Linear drag toward the air's velocity, μ per projectile kind | Closed form [P7]. Wind drifts a light arrow more than a ball through μ. Needs a `math::expm1` wrapper [P24], and μ = 0 must give A's parabola exactly (a branch) |
| D. Quadratic drag, stepped | Truest; no closed form [P7], so M9-Q3 becomes D |

My recommendation: **C**, with μ = 0 the default so A is the common case.

**M9-Q5. Projectile shape against targets ("ray, swept sphere or swept box?", the plan's question).** Per step the path is a parabola; at 60 Hz the chord's sag is `a·dt²/8`, about 0.34 mm for 9.81 m/s² (my arithmetic), so a straight chord per step is enough.

| Option | Trade-offs |
| --- | --- |
| A. A point: the step's chord as a segment, slab-tested [P8] | Exact, cheap. Thin |
| B. A box: the segment against each zone inflated by the projectile's half size (Minkowski [P9]) | Exact for boxes, and A is the zero size. Generous corners can be tuned by the size |
| C. A sphere: segment against a rounded box (Ericson 5.5.7 [P10]) | Rounder; the corner case is a second test [P9] |

My recommendation: **B**, with an arrow's or pellet's half size as a setting (0 allowed).

**M9-Q6. Targets that move during the step.** A deer runs perhaps 10 m/s, 17 cm a step (my estimate); a turkey's head is smaller.

| Option | Trade-offs |
| --- | --- |
| A. Targets at their end-of-step positions | Order-dependent on whether projectiles run before or after movement |
| B. Relative motion: the target's step displacement subtracted from the segment (moving box against box, Ericson 5.5.8 [P10]) | Exact for straight motion in a step; the game passes each hurt card's previous and current position |
| C. Substeps | Costs more for little gain |

My recommendation: **B**.

**M9-Q7. Authoring hit zones.**

| Option | Trade-offs |
| --- | --- |
| A. Rust values per target kind: named zones as boxes in card units, with a damage multiplier and a priority | Consistent with M11's "Rust values now, data later" (Decided Nov 9). Easy to test |
| B. Painted on the art as a zone mask, turned into boxes by a tool | Matches the art exactly; a new tool, and M15's pipeline isn't there yet |
| C. A, with an optional per-frame override keyed by M6 clip frames | Zones follow animation ("hitboxes attached to each moving part" [P17]): a head lowered to graze |

My recommendation: **C** (A now, frame overrides through M6's frames).

**M9-Q8. Shot spread.**

| Option | Trade-offs |
| --- | --- |
| A. Random disc: each pellet's offset uniform in a cone, radius by `√u` [P15] | Even; real patterns are denser at the centre (not confirmed: [P14] doesn't say) |
| B. Gaussian (polar Box–Muller [P16], `ln` through libm), clamped to a maximum angle | Centre-heavy. Rejection loops need a fixed cap (my judgment) |
| C. Fixed pattern: a table of offsets, scaled by the cone (TF2's fixed spreads [P13]) | No luck, readable on screen; can be rotated by a hashed angle |
| D. C or A plus a guaranteed centre pellet (TF2's crosshair pellet [P13]) | Fair-feeling |

Common to all (my recommendation): offsets come from `hash3(shot, pellet, seed)`, as M11's random node does, so no RNG state; directions are built as `forward + right·x + up·y`, normalised, avoiding trig. My recommendation for the pattern: **the pattern is a setting holding either a table (C) or a disc with a centre-weight exponent (A generalised), plus D's centre pellet as a flag.**

**M9-Q9. Do all shots fly?** The owner chose projectile arcs (brief Q10).

| Option | Trade-offs |
| --- | --- |
| A. Every shot, pellet and arrow flies | One code path; ~50 pellets a shot are cheap against a few cards (my judgment) |
| B. Fast shots (balls, pellets) hitscan, arrows fly | Hitscan has no arc [P13], against Q10 |
| C. The engine supports both; the game chooses per kind | Hitscan is a flight with one infinite step |

My recommendation: **A**, with C's hitscan kept as a later setting.

**M9-Q10. Hits: order, piercing and how they come back.**

| Option | Trade-offs |
| --- | --- |
| A. Return values, sorted: each projectile's first contact by path time, ties by solid before target, then handle, then zone priority | M8's rule (hits as return values). Grazing a wall edge counts as the wall (my judgment) |
| B. The engine sends `Events<Hit>` | The plan's wording ("hit events on the event queues"); goes against M8-Q9 |
| C. A, plus a pierce count per kind | An arrow through a goose into a second, if the game wants it |

My recommendation: **A**, with C's pierce count (default 0). A hit carries the projectile, target handle, zone, world point and path time, so the game places M7's puff.

**M9-Q11. Where projectiles live.**

| Option | Trade-offs |
| --- | --- |
| A. A `Projectile` field in the game's entity struct; engine functions step it and cast it | M8-Q9's pattern |
| B. An engine `Projectiles` pool resource with a cap | Fewer entity spawns for pellets; a second store to hash |

My recommendation: **A**.

**M9-Q12. Matchlock delay, misfire and wet powder: engine or game?** The plan's judgment was game. A: game, as settings and its own timers. B: an engine "trigger" helper (delay, hashed misfire chance). My recommendation: **A**; B fails the boundary test only weakly, but nothing else needs it.

---

## 4. M13 Perception and flocking (behavior crate)

### Research summary

- **Boids:** separation ("steer to avoid crowding local flockmates"), alignment and cohesion; a neighbourhood is a distance and an angle from the direction of flight; the naive cost is O(n²), near O(n) with a spatial structure [P1].
- **Steering (Reynolds, GDC 1999):** three layers, action selection, steering and locomotion; a point-mass vehicle with `max_force` and `max_speed`, velocity truncated; seek, flee, pursuit, evasion, wander (on a sphere ahead), arrival, obstacle avoidance, separation, cohesion, alignment and unaligned collision avoidance; combined by weighted sum (components can cancel) or by priority ("the first nonzero"), with "prioritized dithering" [P2].
- **Topological neighbours:** starlings each interact with "a fixed number of neighbors (six to seven)", and this is "indispensable to maintain a flock's cohesion" under predation [P19].
- **Alarm contagion:** in fish schools, "visual contact is a strong predictor of response"; the strongest predictors were log metric distance and the initiator's angular area on the observer's retina [P18].
- **Local avoidance:** RVO2 implements ORCA in 2D with static obstacles, Apache-2.0, "no oscillatory behaviors" [P3]. ORCA reduces each agent's choice to "a low-dimensional linear program", thousands of agents in "a few milliseconds" [P4]. Determinism of RVO2's code: not confirmed.
- **Stealth perception (Splinter Cell: Blacklist):** view cones are "fundamentally flawed"; its shape "looks a lot more like a coffin"; the NPC raycasts "from its eyes to eight of the bones"; sound distance is path distance through a chokepoint network, not straight line; guards don't lower raised awareness; they share information [P5]. (Walsh's Game AI Pro 2 chapter 28 was downloaded, but its text could not be extracted, so nothing here comes from the chapter itself.)
- **Visibility:** a visible-area polygon from a point among walls by an angular sweep; plain raycasting is "a reasonable first step" [P22]. On grids, "if you allow diagonal steps, some algorithms will step through walls" [P12]; M12's `line_of_sight` already uses the strict corner rule.
- **Sound:** for a point source, intensity falls as 1/r², about 6.02 dB per doubling [P21]. Path distance on a grid is a BFS or Dijkstra distance field from the source [P23].
- **Scent and wind in a hunting game:** "Even wind direction can give your location away by warning animals of your scent" (a review of theHunter: Call of the Wild) [P20]; its exact rules are not confirmed.

### Questions

**M13-Q1. Is scent and wind in?** (The plan's first M13 question; brief Q10 didn't say.)

| Option | Trade-offs |
| --- | --- |
| A. Sight and hearing only | Smallest |
| B. Plus scent as a downwind plume: a source is smelt when the animal is within range and inside a cone around the wind's direction from the source | Analytic and cheap; needs X-Q2. Genre precedent [P20] |
| C. B plus decaying scent trails on a grid | Trails overlap with tracks and signs, which are hunt tracking and stay in the game (boundary, Nov 9) |

My recommendation: **the owner's call**; if in, **B**.

**M13-Q2. The shape of sight.**

| Option | Trade-offs |
| --- | --- |
| A. One cone: range and half-angle (Reynolds' neighbourhood [P1]) | Simplest |
| B. Zones: a short all-round circle, a main cone and a long narrow cone, each with its own detection rate | Closer to Blacklist's "coffin" [P5]; more settings |
| C. B with rates scaled by the target's movement and posture (crouched, still) | What hunting needs (my judgment); the game supplies the factors |

My recommendation: **C**, with the factors passed in per target.

**M13-Q3. Occlusion of sight by scenery at depth.** (The plan's question.)

| Option | Trade-offs |
| --- | --- |
| A. None | Animals see through trees |
| B. One ray, eye to target centre, against X-Q1's sight layer | Cheap. All or nothing at edges |
| C. Several rays to points on the target (head, middle, feet), visibility as the fraction seen | Blacklist's approach with eight bones [P5]; peeking over a fence shows part of the hunter |
| D. A visibility polygon per animal [P22] | Exact areas; costs a sweep per animal |

My recommendation: **C with three points**, through X-Q1's `cast`, which is 3D if X-Q1 is B.

**M13-Q4. Awareness.**

| Option | Trade-offs |
| --- | --- |
| A. Seen or not, each step | Twitchy |
| B. A meter per animal, rising by stimulus strength and decaying, with thresholds (calm, wary, alarmed) | Time to notice; settings tune fairness. Blacklist doesn't decay once raised [P5]: the decay is a setting |
| C. B plus a short memory per source: last known position and step | Animals look or flee toward where they last sensed you |

My recommendation: **C**. The meter and memory are read by M11 through `Context` (conditions and utility inputs), with no blackboard.

**M13-Q5. Hearing.** Sounds the animals hear are sim events (`Events<Noise { pos, loudness }>`), separate from audio, which leaves the sim through `Outbox`.

| Option | Trade-offs |
| --- | --- |
| A. Straight-line distance with 1/r² falloff (6 dB per doubling [P21]) against a hearing threshold per animal | Outdoors, few walls. Cheap |
| B. A plus a fixed loss for each sight-layer solid the line crosses | Muffled through a cabin wall |
| C. Path distance on M12's grid (a Dijkstra field from the noise, capped by range [P23]), as Blacklist does through chokepoints [P5] | Right indoors; a field per noise |

My recommendation: **A now**, B as a flag later; C only if the kitchen ever needs hearing.

**M13-Q6. The flocking model.** (The plan's question.)

| Option | Trade-offs |
| --- | --- |
| A. Boids with a metric neighbourhood (radius and angle) [P1] | The reference model. Cost grows with density |
| B. Boids with topological neighbours: the k nearest within the radius, ties by handle | Cohesion under scare [P19], and a fixed cost per member |
| C. Leader and followers: a herd follows one lead animal, with separation | Easy to direct (a doe leading deer); less emergent |
| D. B for flocks, C as an option for herds | Both behaviours, one steering kit |

My recommendation: **D**, with k = 7 as a default setting [P19].

**M13-Q7. Combining steering.**

| Option | Trade-offs |
| --- | --- |
| A. Weighted sum, truncated to `max_force` [P2] | Simple; components can cancel [P2] |
| B. Priority: first non-zero [P2] | Stable; ignores lower behaviours entirely |
| C. Priority budget: fill `max_force` in priority order (avoid, separate, flee, flock, follow path) | Avoidance never cancelled out; my judgment, not from an opened source |

My recommendation: **C**.

**M13-Q8. Local avoidance** (deferred from M12; `docs/spec/behavior.md`, Open).

| Option | Trade-offs |
| --- | --- |
| A. Separation plus Reynolds' unaligned collision avoidance (predictive) [P2] | Our own; enough for a few villagers (my judgment) |
| B. ORCA, ported from RVO2 [P3][P4] | Smooth, collision-free conditions [P4]. A port to approve (Apache-2.0); per-build determinism with a fixed neighbour order is my judgment, not confirmed |
| C. A now, B later if renders show villagers jostling | |

My recommendation: **C**.

**M13-Q9. Locomotion.**

| Option | Trade-offs |
| --- | --- |
| A. Reynolds' vehicle as an engine `Vehicle` field (velocity, `max_force`, `max_speed`) [P2], giving a velocity the game feeds to M8's `move_x` and `move_y` | Matches the follower's `Steer::Move`; the game keeps the movement |
| B. Steering returns a desired velocity only; no vehicle state | Turns are instant |

My recommendation: **A**.

**M13-Q10. Alarm through a flock or herd.**

| Option | Trade-offs |
| --- | --- |
| A. An alarmed animal makes an alarm noise (M13-Q5) | Reuses hearing; birds call |
| B. Visual contagion: neighbours that see an alarmed one raise their meter by distance and apparent size [P18] | Waves spread at a readable speed |
| C. Whole group at once by group id | Instant, not a wave |
| D. A and B | Calls and sight, both through existing senses |

My recommendation: **D**.

**M13-Q11. Order independence.**

| Option | Trade-offs |
| --- | --- |
| A. Double-buffered: every animal reads last step's perception and steering, writes this step's | Any order gives the same result; an alarm moves one hop a step |
| B. In place, in handle order | Deterministic, but a cascade can cross the whole flock in one step depending on handles |

My recommendation: **A**.

**M13-Q12. Cost caps.**

| Option | Trade-offs |
| --- | --- |
| A. Per-animal caps: k neighbours, rays per check, noises per step | Fixed cost per animal |
| B. Staggered checks: sight every N steps, phase `hash(handle) mod N` | Spreads cost; reaction delay up to N steps |
| C. A global budget with a round-robin queue | Total cost fixed; fairness depends on counts |

My recommendation: **A and B**, N as a setting per sense.

**M13-Q13. Flight.** Ducks and geese take off.

| Option | Trade-offs |
| --- | --- |
| A. Flocking on the floor plane; height is a per-bird curve the game or M6 drives | 2D steering throughout; M9's cards already have height |
| B. 3D boids on `Vec3` | Real murmurations; more code and tuning |

My recommendation: **A**.

**M13-Q14. Crate edges.** M12 was kept free of `engine-physics` so wave 1 could build in parallel (M12-Q9, Decided Nov 9). Sight needs X-Q1's `cast`, and neighbour search needs `ActorGrid`.

| Option | Trade-offs |
| --- | --- |
| A. `engine-behavior` depends on `engine-physics` | Layer 7 on layer 5 (`SPEC.md`'s order); the parallel-build reason is gone in wave 2 |
| B. A ray and neighbour trait in `engine-core`, implemented by `engine-physics` | No edge between the crates; more indirection |
| C. Perception on plain grids only, as M12 | No height; duplicates scenery |

My recommendation: **A**.

---

## 5. Dependencies

| Needs | State | Why |
| --- | --- | --- |
| M8 solids, actors, `ActorGrid` | Built, untested | Broadphase for cards; X-Q1 extends `Solids` |
| M11 trees, `Context`, `Dice` | Built, untested | Perception results feed conditions and utility |
| M12 `NavGrid`, `Follower` | Built, untested | Path to blend with steering; C options |
| M5 first-person view | **In design** (parallel) | Eye position, yaw and pitch for the shot's ray; whether sprites are billboards (M9-Q1 C) |
| M6 animation | Steps 1 and 5 built | Frame-keyed zones (M9-Q7 C) |
| M4 Z (`Scene::set_z`) | Built | Drawing arrows and pellets at depth (render side only) |
| M7 particles | Wave 2 | The puff on a hit |
| M10 aim assist | Wave 3 | Uses M9's cards and closed-form arcs |
| New crates or dependencies | **None** if the recommendations hold | `math::expm1` wraps the pinned libm; an ORCA port (M13-Q8 B) would need approval (rule 4) |

---

## 6. Steps (test first)

Each step is one change, its tests written before the code. Tests run only when the owner says so (Nov 9). Goldens are constants in test code, run native and wasm, shared until they diverge.

| # | Step | Tests (headless) |
| --- | --- | --- |
| 0 | `Vec3` in core (M9-Q2 A); `math::expm1` (M9-Q4 C) | Arithmetic and `StateHash` bytes; `expm1` equals libm bit for bit; a lint check that no std trig is used |
| 1 | `Trajectory` closed form, drag-free and linear drag | Apex and range equal [P7]'s formulas to 1e-12; μ = 0 equals the parabola exactly; the same t reached by different step sizes gives the same position bit for bit; golden of 100 seeded launches |
| 2 | Segment against box, padded (M9-Q5), with relative motion (M9-Q6) | Equals interval halving (Ericson 5.5.1 [P10]) as the reference on 10,000 seeded cases; parallel rays; starts on a face [P8]; touching doesn't count, as M8 |
| 3 | X-Q1: height spans on solids and `Solids::cast` | Equals brute force over every solid; no change with cell size; `None` height keeps M8's tests and goldens unchanged |
| 4 | Hurt cards and zones (M9-Q1, Q7); hit order (M9-Q10) | Ties resolve in the stated order; frame overrides; card facing from a given camera |
| 5 | Spread (M9-Q8) | Same pellets for the same (shot, seed); fixed tables exact; disc share inside half the radius ≈ 25% over 100,000 pellets; centre pellet |
| 6 | Projectile step and cast (M9-Q11) | Replay: musket, fowling piece and bow volleys at a seeded herd, 600 steps, hashed every 60 |
| 7 | Sight (M13-Q2, Q3) | Cone and zone edges; three-ray fractions behind a fence of known height; staggering by hash |
| 8 | Hearing (M13-Q5), scent if in (M13-Q1) | Threshold distances at 6 dB per doubling; downwind cone |
| 9 | Awareness and memory (M13-Q4) as `Context` inputs | Rise, decay, thresholds, memory age |
| 10 | Vehicle and steering primitives (M13-Q7, Q9) | Each of [P2]'s behaviours on hand cases; truncation; priority budget |
| 11 | Neighbours and flocking (M13-Q6) | k nearest equals brute force with handle ties; inserting in a shuffled order gives identical results |
| 12 | Alarm and double buffering (M13-Q10, Q11) | One hop a step; same result for any iteration order |
| 13 | Local avoidance (M13-Q8 A) with the `Follower` | Two walkers through a door never overlap; repath still fires |
| 14 | Hunt replay | 30 turkeys, 12 deer, 6 geese, a hunter on a scripted path firing, 1,200 steps, hashed every 60 |
| 15 | Demo (rule 9) | Debug views of arcs, cards, cones and alarms, native and web; waits until tests may run |

---

## 7. Risks

- **M5 not settled.** M9-Q1 C and M13-Q3 depend on yaw, eye height and billboards; a late M5 answer can flip M9-Q1 to B.
- **Order dependence.** Float sorts need total orders (path time, then handle); every neighbour list and hit list is sorted. M13-Q11 A removes iteration order from alarms.
- **Rounding at μ → 0 and at slab boundaries** [P8][P24]: covered by exact-branch and boundary tests.
- **Phone cost:** sight rays and neighbour searches on wasm at the 60 fps floor; caps (M13-Q12) are settings and need a measured budget.
- **Units:** M8's i32 units against f64 flight; conversions are exact but the game must pick a unit that keeps heights in i32.
- **Readability over realism:** real musket balls hardly arc across a small diorama (my judgment); the game may exaggerate gravity per kind, which the settings allow.
- **Schedule:** 16 steps here on top of the rest of wave 2, against the Nov 26 date (my judgment, not a count of hours).

---

## Sources

- [P1] Craig Reynolds, "Boids", https://www.red3d.com/cwr/boids/
- [P2] Craig Reynolds, "Steering Behaviors For Autonomous Characters" (GDC 1999), https://www.red3d.com/cwr/steer/gdc99/
- [P3] RVO2 Library, UNC GAMMA, https://gamma.cs.unc.edu/RVO2/
- [P4] ORCA, UNC GAMMA, https://gamma.cs.unc.edu/ORCA/ (cites van den Berg, Guy, Lin, Manocha, "Reciprocal n-body collision avoidance", ISRR, Springer 2011)
- [P5] Tommy Thompson, "Bringing Balance to Stealth AI in Splinter Cell: Blacklist", Game Developer, June 3, 2020, https://www.gamedeveloper.com/design/bringing-balance-to-stealth-ai-in-splinter-cell-blacklist. Martin Walsh's chapter, "Modeling Perception and Awareness in Tom Clancy's Splinter Cell Blacklist", *Game AI Pro 2* ch. 28 (http://www.gameaipro.com/GameAIPro2/), was downloaded, but its text couldn't be extracted: not confirmed from it
- [P6] Glenn Fiedler, "Integration Basics", Gaffer On Games, 2004, https://gafferongames.com/post/integration_basics/
- [P7] Wikipedia, "Projectile motion", https://en.wikipedia.org/wiki/Projectile_motion
- [P8] Tavian Barnes, "Fast, Branchless Ray/Bounding Box Intersections", 2011, https://tavianator.com/2011/ray_box.html
- [P9] noonat, "intersect" (2D collision tests), https://noonat.github.io/intersect/
- [P10] Christer Ericson, *Real-Time Collision Detection*, table of contents, https://realtimecollisiondetection.net/books/rtcd/toc/index.html (contents only; the sections were not read)
- [P11] Amanatides and Woo, "A Fast Voxel Traversal Algorithm for Ray Tracing", Eurographics 1987, https://diglib.eg.org/handle/10.2312/egtp19871000 (seen through a search summary; the listing returned 403 and the paper was not opened)
- [P12] Amit Patel, "Line drawing on a grid", Red Blob Games, 2014, https://www.redblobgames.com/grids/line-drawing/
- [P13] Team Fortress Wiki, "Hitscan", https://wiki.teamfortress.com/wiki/Hitscan
- [P14] Wikipedia, "Choke (firearms)", https://en.wikipedia.org/wiki/Choke_(firearms)
- [P15] Wolfram MathWorld, "Disk Point Picking", https://mathworld.wolfram.com/DiskPointPicking.html
- [P16] Wikipedia, "Box–Muller transform", https://en.wikipedia.org/wiki/Box%E2%80%93Muller_transform
- [P17] Wikipedia, "Hitbox", https://en.wikipedia.org/wiki/Hitbox
- [P18] Rosenthal, Twomey, Hartnett, Wu, Couzin, "Revealing the hidden networks of interaction in mobile animal groups allows prediction of complex behavioral contagion", PNAS 2015, https://pmc.ncbi.nlm.nih.gov/articles/PMC4403201
- [P19] Ballerini et al., "Interaction ruling animal collective behavior depends on topological rather than metric distance", PNAS 2008, https://pmc.ncbi.nlm.nih.gov/articles/PMC2234121
- [P20] Select Button, "theHunter: Call of the Wild Review", https://selectbutton.com/reviews/thehunter-the-call-of-the-wild-review
- [P21] Wikipedia, "Inverse-square law", https://en.wikipedia.org/wiki/Inverse-square_law
- [P22] Amit Patel, "2D Visibility", Red Blob Games, https://www.redblobgames.com/articles/visibility/
- [P23] Amit Patel, "Flow Field Pathfinding for Tower Defense", Red Blob Games, https://www.redblobgames.com/pathfinding/tower-defense/
- [P24] `libm` 0.2.16, `expm1`, https://docs.rs/libm/0.2.16/libm/fn.expm1.html
