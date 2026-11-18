# Behavior (`engine/behavior`, crate `engine-behavior`)

Layer 7 of the architecture in `SPEC.md`. Track G: M11 behavior, M12 pathfinding in its `path` module, and M13 perception and flocking, which is being built (its section below says how far). Design questions and sources: `docs/design/g-collision-behavior-paths.md` (M11-Q1 to Q10, M12-Q1 to Q10) and `docs/design/g-projectiles-perception.md` (M13-Q1 to Q14, sources [P1] to [P24]).

**Decided** (Nov 9): `DECISIONS.md`, "Track G, M8 collision, M11 behavior and M12 pathfinding". The modules are written test-first. Their tests first ran on 2026-11-13 (each section's Tests line says what ran).

## Behavior trees (M11)

**Decided:**
- **Authoring:** `Node<A, C, K>` is a plain Rust value. Its leaves are the game's own action (`A`), condition (`C`) and utility input (`K`) types, and it has no closures. Builder functions: `action`, `condition`, `sequence`, `sequence_with_memory`, `selector`, `selector_with_memory`, `utility` with `option(..).weight(..).consider(input, curve).running_bonus(..)`, `random`, `invert`, `succeed`, `repeat`, `cooldown` and `timeout`.
- **`Tree::build`** flattens the tree depth-first and returns every `BuildError` at once:
    - an empty composite;
    - a utility option without considerations;
    - an unreachable child (after a selector child that can't fail, after a sequence child that can't succeed, or an option or random child of weight 0);
    - a count of 0;
    - a bad weight or bonus;
    - a bad piecewise curve.
- **`plan()`** prints one indented line per node.
- **Ticking:** one shared `Tree` per kind, and one `BrainState` per entity in the game's struct. `tick(&mut brain, &ctx, Dice)` runs from the root every step.
    - `Context` answers conditions and inputs read-only. There is no blackboard.
- **Intents:** a running action becomes the intent (`tree.intent(&brain)`), and the game writes it to the entity. The game's systems carry it out and call `brain.report(Success | Failure)`. The tree reads that report on the next tick.
    - `intent_is_new()` says whether it just started.
    - A report for an intent the tree no longer reaches is dropped.
- **Utility:** each score is the weight × the product of the curves, times `1 + running_bonus` for the running option.
    - Inputs and curve outputs are clamped to [0, 1]. Curves are `Curve::Ease(Ease)` or `Curve::Piecewise` points.
    - The best positive score runs, and ties go to the earlier option. With every score at 0, the node fails.
    - `utility_scores` shows the scores.
- **Randomness:** `random` draws `hash3(entity, step, node index, seed)` from `Dice`, and keeps its choice while that child runs.
- **Trace:** `tick_traced` appends "tick N", then one line per node visited (indented, with its status), plus scores, random choices, cooldowns and timeouts. It never changes the brain.
- **`StateHash`:** `BrainState` and `Status`.

**Decided** (Nov 9, `DECISIONS.md`, "Track G wave 1, the builders' questions": the builder's own judgments, accepted as built), the exact node rules:
- **Memory:** without memory, a sequence or selector starts from its first child every step. So `selector` is the reactive selector: a higher-priority child that succeeds or runs aborts a lower one. With memory, it resumes at the running child.
- **Aborts:** any node that was running but isn't reached in a step is aborted. Its running memory is cleared, except a cooldown's ready time.
- **Restarts:** an action reached again after its report was read starts again, fresh.
- **Repeat N:** loops within the step while the child succeeds at once (as conditions do), and fails on the first failure.
- **Cooldown N:** after the child finishes either way, it fails for N steps.
- **Timeout N:** fails, aborting the child, on the step when it has run N steps.
- **Random:** picks one child (it doesn't fall through to the others on failure).
- **The running bonus** multiplies, so a vetoed option stays vetoed.
- Steps are the brain's own tick count.

Tests: `tests/build.rs`, `tick.rs`, `utility.rs`, `random.rs`, `decorators.rs`, `trace.rs`, and `replay.rs` (60 animals, 600 steps). `replay.rs`'s golden was recorded at the ECS Phase 6 gate (Nov 10), natively and on Wasm, and the code it runs hasn't changed since. The other files first ran on 2026-11-13 (`DECISIONS.md`, 2026-11-13, "Track G, the game's build plan and what comes before its step 1", item 2), natively and on WebAssembly in Node: `build.rs` 10, `tick.rs` 15, `utility.rs` 9, `random.rs` 5, `decorators.rs` 9 and `trace.rs` 3, all passed.

## Pathfinding (`path`, M12)

**Decided:**
- **`Graph`** is the generic interface: `node_count`, `neighbors` in a fixed order, a consistent `heuristic` and `passable`. `NavGrid` is the first implementation.
- **`NavGrid`:** `u8` costs, where 1 to 254 is the cost to enter a cell and `WALL` (255) means never. Outside the grid is wall. `StepCosts` defaults to 10 and 14, and must keep `straight <= diagonal <= 2 × straight`.
    - 8 neighbours, with no corner cutting.
    - A step costs straight or diagonal × the entered cell's cost.
    - The heuristic is octile.
- **`astar(graph, start, goal, node_cap)`** (or `astar_with` a given `OpenList`) returns `Path { nodes, cost }`, or `Unreachable`, `TooFar` (cap reached) or `OutOfRange`.
    - Queue keys order by (f, h, node), so any correct queue gives the same path.
- **`smooth`** pulls the string greedily with `line_of_sight`. That is an exact integer grid walk, and a corner crossed exactly needs both side cells open.
- **Size classes:** `SizeClasses` keeps a base grid plus one grid per clearance. Each is inflated by square distance, with outside counting as wall.
- **Stamps:** `stamp(rect, cost) -> StampId` and `unstamp`. The latest live stamp over a cell wins, and removing a stamp restores the costs byte for byte.
    - `revision()` and `changed_since(revision, nodes)` tell a game which paths to plan again.
    - `SizeClasses` re-inflates only around a stamp.
- **`Follower`:** turns waypoints into `Steer::Move(desired velocity)`, `Arrived`, or `Repath` after `blocked_steps` steps without `min_progress`.
    - A step makes progress when it brings the distance to the waypoint more than `min_progress` below the nearest the agent has been, and that nearest distance is updated every step. So an agent creeping by less than `min_progress` a step counts as blocked, and backing away never counts as progress. (Fixed 2026-11-13 on the first run of `tests/follow.rs`: the nearest distance was updated only on a step of progress, so small steps added up to progress and a creeping agent never asked for a repath, which `slow_progress_counts_as_blocked` caught. `path_replay.rs` and M13's `avoid.rs`, which use the follower, still pass with their goldens unchanged.)

**Decided** (Nov 9, "Track G wave 1, the builders' questions": the builder's own judgments, accepted as built):
- A step's cost uses the entered cell's cost, and a cell cost of 0 is refused.
- Smoothing ignores cell costs, so it may cut across costlier cells.
- The change log is never trimmed.

Tests: `tests/path_grid.rs`, `astar.rs` (equals Dijkstra on 5,000 seeded grids; two queues agree; a fixed grid's path golden, `0x684def3547cf0b0b`, recorded natively on 2026-11-13 and matching on Wasm, its cost also checked against Dijkstra), `smooth.rs`, `stamps.rs`, `follow.rs`, and `path_replay.rs` (31 walkers and a door shut at step 300, 900 steps; its golden was recorded at the ECS Phase 6 gate, Nov 10). They first ran on 2026-11-13 (same row as above), natively and on WebAssembly in Node: `path_grid.rs` 8, `astar.rs` 8 (once its golden was recorded), `smooth.rs` 6, `stamps.rs` 7 and `follow.rs` 7 (after the follower fix above), all passed; `path_replay.rs` 3 passed with its golden unchanged.

## The platformer graph (`path::PlatformGraph`, track I step 1)

**Decided** (`DECISIONS.md`, 2026-11-18, "Track I step 1, the navigation graph" and "Track I step 1, links and costs"):
- **A creature's profile:** `MoveProfile::read(text)` reads its file's `[movement]` table with `engine_agent::doc`, the combat files' reader, and leaves the file's other tables alone.
    - The keys: `walk`, `jump_height`, `jump_speed`, `gravity` and `max_fall` (in units and seconds), `size = [w, h]`, and `kinds`, from `walk`, `jump`, `fly`, `cling` and `burrow`.
    - All are required. An unknown key or kind is an error naming it and its line.
- **Nodes are surface spans** (`Span { kind, a, b, zone }`):
    - floors: the solids' tops (live boxes, solid tiles, slope-tile tops, walkable ground-line segments);
    - for a creature that clings: wall faces and ceilings;
    - for one that flies or burrows: one node per authored zone, from `NavZones { fly, burrow }`, each a list of `(name, TriggerShape)`.
- **Links join spans the profile can cross; each costs the whole milliseconds its move takes,** middle to middle, at least 1:
    - **Walk:** floors whose ends meet.
    - **Jump:** along the real arc, rising to `jump_height`, across at `jump_speed`, down at `gravity` up to `max_fall`, with the creature's box swept against the solids. The first floor the arc comes down on is where it lands; a hit on the way means no link.
    - **Fall:** the same arc with no rise, from where the creature's box has walked clear of a floor's end.
    - **Fly and burrow:** a zone and each floor it overlaps, both ways, at walk speed; also zones of one kind that overlap.
    - **Cling:** a wall and each floor, ceiling or wall it meets end to end, both ways, at walk speed.
- **Search:** it is a `Graph`, so it is searched with `astar`. Its heuristic is the straight line between middles at the profile's top speed, rounded down.
- `Link` keeps `leave` and `arrive` (a jump's take-off and landing) for I2's follower.

**My own judgments, as built** (not asked; each is easy to change):
- A floor is cut wherever a solid fills any of the creature's height above it. A wall face or ceiling is cut wherever a solid fills the creature's width or height beside it. Floors at one height that touch are merged.
- Every layer counts as solid.
- Ends within 1 unit meet.
- Jump take-offs are tried every 8 units along a floor and at both its ends, in both directions. The cheapest arc per pair of floors is kept.
- The arc is checked at least every 2 units moved, and gives up after 10 seconds or below the room's lowest solid.
- Cling links run both ways, so a climber can climb down as well as up.

**Known limits:**
- Sloped floors are not cut by headroom.
- A ground line can't block an arc in the air; an arc can only land on one.

Tests: `tests/platform.rs` (13), run natively and on WebAssembly in Node on 2026-11-18, all passing. They cover: the profile and its errors; floors, headroom and merging; walking onto a ramp; a gap jumped only by a jump long enough, and not when a ceiling is in the arc's way; a ledge reached only by a jump high enough; falls only going down; fly and burrow zones; cling up a wall's face; floors from tiles; a link's cost in milliseconds; and the same graph on every build.

## Planning and following on the platformer graph (track I step 2)

**Decided** (`DECISIONS.md`, 2026-11-18, "Track I step 2, planning and following"):
- **`graph.span_under(feet)`** finds the span under a point:
    - First choice: a floor whose surface is at the feet or below them, within the creature's height. Its ends are widened by half the creature's width, since the creature stands on a floor until its box is clear of it. The nearest such floor wins.
    - Otherwise: the nearest wall, ceiling or zone within that height.
- **`graph.plan(from, to, node_cap)`** returns a `PlatformPath` or an error (`NoStart`, `NoGoal`, `Search(PathError)`):
    - It runs A* between the spans under the two points.
    - Each step becomes a `Leg` (kind, spans, `leave`, `arrive`), using the cheapest link between the two spans.
    - The path ends with a last stretch to the exact goal.
- **`PlatformFollower::step(graph, feet, grounded)`** returns an `Intent`: `Run(dir)`, `Jump(dir)`, `Air(dir)`, `Climb(point)`, `Fly(point)`, `Burrow(point)`, `Arrived` or `Repath`. The game's controller turns the intent into motion.
    - **Repath** comes in three cases: on landing on a span other than the leg's, after `blocked_steps` steps without `min_progress` toward the current point (the grid follower's rule), or when the graph's `fingerprint()` differs from the one the path was planned on.
- **The proof:** in `tests/platform_follow.rs`, an engine-physics `Actor` driven by the intents (with the profile's speeds and gravity, at 60 steps a second) crosses a gap and jumps up to a ledge in 256 steps.
    - Its positions' replay golden is `0x3727a261c0b29bf0`. It was recorded natively on 2026-11-18 and matches on WebAssembly in Node.

**My own judgments, as built:**
- **Walk legs:** the follower moves on at the meeting point or once on the next span.
- **Jump legs:** it jumps when grounded within `point_radius` of the take-off.
- **Fall legs:** it runs off the end.
- **Cling legs:** it runs along a floor to the wall's foot, then climbs.
- **Fly and burrow legs:** it heads for each leg's arrival point.
- **Landing:** it is checked only after the creature has left the ground, so a jump asked for but not yet taken holds as `Air`.
- **Golden scope:** the golden covers the test's own controller, not a game's.

**Added in track I step 3,** for the glue's flee: `graph.reachable(start, limit)` lists every span reachable within `limit` milliseconds, with its cheapest cost, by Dijkstra.

Tests: `tests/platform_follow.rs` (7), run natively and on WebAssembly in Node on 2026-11-18, all passing. They cover: a path's ends and its errors; the intents of a jump leg; a repath on an off-plan landing, on no progress, and on a rebuilt graph; the actor's run with its golden; and `reachable`, whose costs match A*'s.
## Perception and flocking (`sense`, M13)

**Decided** (Nov 9): `DECISIONS.md`, "Track G wave 2: M2, M5, M6 rest, M7, M9 and M13", the M13 part, which accepted every recommendation of `docs/design/g-projectiles-perception.md`. Scent and wind were added on Nov 10 ("Track G, the model test's content, M15's tests, and three of the game's open points"), and how they work was answered on Nov 11 ("Track G, M13 wind and scent, and M13 as built"), which also accepted the "Mine, not asked" choices of steps 7 to 14 as built, to be revisited in the demo. State lives in the game's entities as plain values, and becomes ECS components through a glue crate ("Track G resumes after the ECS merge", Nov 10), so nothing here uses the ECS.

The steps are the design document's (7 to 14). Each is written test-first. M13's tests first ran on 2026-11-12 at the owner's word (`DECISIONS.md`, 2026-11-12, "Track G, integration and the modules' first test runs"), natively and on WebAssembly in Node: `sight.rs` 16, `occlusion.rs` 18, `hearing.rs` 10, `scent.rs` 11, `awareness.rs` 15, `steer.rs` 25, `flock.rs` 17, `alarm.rs` 8, `avoid.rs` 9 and `hunt_replay.rs` 7, all passed; the only failure was the hunt replay's placeholder golden, then recorded. The wind helper's `wind.rs` is in engine-physics (14 passed).

### Sight (step 7, M13-Q2 and Q12)

- **`SightSettings { zones }`** is an animal kind's sight: a list of `SightZone { range, half_angle, rate }`. The decided shape is a short all-round circle, a main cone and a long narrow cone, which is three zones.
    - `range` is in world units, and a target exactly at the range is inside.
    - `half_angle` is in radians from the facing direction. `PI` or more is all round.
    - `rate` is awareness gained per second from a fully visible target whose factors are 1.
- **`see(&Eye { pos, facing }, &Target { pos, movement, posture, visible })`** returns `Option<Sighting { rate, distance, direction, zone }>`.
    - The rate is the zone's rate × `movement` × `posture` × `visible`. The game supplies the two factors per target; `visible` is the fraction of the target that scenery leaves showing.
    - `Target::plain(pos)` has all three at 1.
    - `reach()` is the longest range, so a game can skip targets beyond it.
- **`Stagger { every, seed }`** spreads a sense's checks over the steps: `due(entity, step)` is true when `step mod every` equals `hash1(entity, seed) mod every`. `elapsed(dt)` is the time one check stands for (`every × dt`), which a rate is applied over. `every` is a setting per sense.

**Mine, not asked** (implementation choices inside the decision):
- Zones are a list, not three named fields, so a kind with one cone or with four zones needs no other type.
- Where zones overlap, the highest rate counts, and equal rates name the earlier zone.
- A cone is tested by comparing the cosine of the angle (a dot product) with `engine_core::math::cos(half_angle)`, so no inverse trig is used.
- The facing may be any length. With a zero facing only all-round zones see.
- A target on the eye is inside every zone that reaches it, at distance 0 with a zero direction.
- `visible` is clamped to 1 from above. A factor or fraction that is 0, negative or NaN gives no sighting, and a sighting's rate is always above 0.
- `Stagger`'s `every` of 0 means every step, as 1 does.

Tests: `tests/sight.rs`.

### Occlusion rays (step 7, second half, M13-Q3 C)

Built on Nov 11 after M9 was merged, on its `Vec3`, height spans and the solids' cast.

- **`visible_fraction(&solids, &rays, eye, target, &Stature { base, height })`** casts three rays from the eye (a `Vec3`: the plane position and the eye's height) to the target's feet, middle and head, straight above `target` on the plane. A ray arrives when no solid on a layer in the rays' mask meets it. The answer is the share that arrive: 0, a third, two thirds or 1.
    - A solid blocks only at the heights of its height span, so a low fence hides legs, and a solid with no span hides everything behind it.
    - `Stature::base` is the height of the target's feet, 0 on the ground and more for a bird in the air (M13-Q13 A: the game or M6 drives that height).
- **`SightRays { mask, half }`** says what the rays are cast against and how thick they are. **Decided** (Nov 11, `DECISIONS.md`, "Track G, the modules' second passes"): sight rays get a small thickness, the size a setting, so a ray cannot slip between two solids that touch. Each ray is cast as a very thin box (`Solids::cast_box`). M9's rule that touching doesn't count is unchanged: a ray with no thickness that ran exactly along the face two wall tiles share would touch both and meet neither.
    - `SightRays::new(mask)` uses the default thickness, `DEFAULT_RAY_HALF`.
- **`SightSettings::see_among(&eye, eye_height, &target, &stature, &solids, &rays)`** is `see` with scenery: it checks the zones first, so no ray is cast at a target the eye couldn't see in the open, then multiplies the target's `visible` by the fraction. Three rays per check is M13-Q12 A's cap on rays.

**Mine, not asked:**
- **The default thickness is a sixty-fourth of a world unit to each side** (`DEFAULT_RAY_HALF = 1.0 / 64.0`). Solids sit on whole units, so two that don't touch are at least a unit apart, and a ray this thin still passes down the middle of the narrowest gap. A ray nearer than that to one side of a gap is blocked.
- **The thickness is on the plane only.** A ray has no thickness upward, so whether it clears a fence's top is judged on the line itself, as before the change. No expectation of the fence test changed.
- The three points are at the feet, half way up and the top of the head, in one vertical line above the target's plane position. The target's width plays no part.
- `Stature` (a base and a height) is how the game says where those points are.
- A target standing inside a sight-blocking solid is hidden, and an eye inside one sees nothing; both fall out of the cast, whose rays hit a solid they start or end in.
- Two solids that meet only at a corner are closed too, since a thin ray along one's edge overlaps it.
- `see_among` keeps the game's own `visible` and multiplies it, so a game can still dim a target for a reason of its own.

Tests: `tests/occlusion.rs` (run 2026-11-12, 18 passed): the fence of known height at four heights, crouching, layers, no height span, a bird in the air, a thicket, tile walls, `see_among`; and for the thickness: an eye and a target both on the seam between two walls, with a bare line as the control, a seam between two tiles, two walls meeting at a corner, a real gap, and heights judged as before.

### Hearing (step 8, M13-Q5 A)

- **`Noise<K> { pos, loudness, source }`** is a sound animals can hear. The game sends noises on an `Events<Noise<K>>` queue. They are simulation events, apart from audio, which leaves the simulation through the outbox.
    - `loudness` is the intensity one world unit from the source, in the game's own scale.
    - `intensity_at(point)` is the loudness over the squared straight-line distance: 1/r², which is 6.02 dB less for each doubling ([P21]).
    - `Noise` has `StateHash` (place, loudness, source), so a queue of them can be hashed.
- **`HearingSettings { threshold, gain, max_noises }`** is an animal kind's hearing.
    - `hear_one(at, &noise)` returns `Option<Heard { source, pos, level, distance, direction, stimulus }>`: heard when the intensity at the listener is at or above `threshold`. `level` is the intensity over the threshold, so it is 1 or more.
    - `hear(at, me, noises)` returns every noise heard, loudest first, cut to `max_noises` (M13-Q12 A's cap), leaving out the listener's own.
    - `range(loudness)` is how far away a noise of that loudness is heard.
- **`decibels(ratio)`** is `10 · log10(ratio)`, for tuning and tests. Hearing itself uses no logarithm.

**Mine, not asked:**
- A noise names its source (`K`, any copyable key), so an animal can leave out its own noise and remember who made one. The design wrote `Noise { pos, loudness }`.
- Within one world unit of the source the intensity is the loudness itself, so it never grows without bound.
- The awareness a heard noise adds (`stimulus`) is `gain × level`: in proportion to the intensity heard. `gain` is what a noise exactly at the threshold adds.
- Equal levels keep the order the noises were sent in.
- A threshold that isn't above 0 hears nothing, and a noise whose loudness isn't above 0 is never heard.

**Not built: muffling by walls** (M13-Q5 B, a flag for later) and path distance (C).

Tests: `tests/hearing.rs`.

### Scent (step 8, second half, M13-Q1)

**Decided** (Nov 11): `DECISIONS.md`, "Track G, M13 wind and scent, and M13 as built". An animal smells a source inside a cone pointing downwind from it, longer and narrower in stronger wind. In still air it is a short circle all round. A smell tells the animal the source's position, as hearing does. The game sets a scent factor per source. The wind is a vector: the engine's helper gives one for any step (`engine_physics::WindSettings`, `docs/spec/physics.md`, "Wind"), or a game passes its own.

- **`ScentSettings { still_radius, carry, narrow_half_angle, narrow_speed, rate }`** is an animal kind's sense of smell.
    - `reach(wind speed)` is `still_radius + carry × wind speed`: how far downwind a scent reaches.
    - `half_angle(wind speed)` is `PI` (all round) in still air, narrowing to `narrow_half_angle` at `narrow_speed` and beyond.
    - `smell(at, source, factor, wind)` returns `Option<Smell { rate, pos, distance, direction }>`: smelt when the animal is nearer to the source than the reach and within the half-angle of straight downwind from it. `pos` is the source's position.
- **`Awareness::smell(source, &smell, elapsed, step, &settings)`** adds the smell's rate over `elapsed` seconds and remembers the source's position, as `see` does a sighting.
- Scent ignores scenery and the target's movement and posture.

**Mine, not asked** (the decision gave the shape in words; these are the numbers behind it):
- **Longer:** the reach grows in a straight line with wind speed, by `carry` units per unit of speed.
- **Narrower:** the half-angle runs in a straight line from `PI` in still air to `narrow_half_angle` at `narrow_speed`, and stays there in stronger wind. So the still-air circle and the cone are one shape that changes smoothly with the wind.
- **Strength:** `rate × factor`, fading in a straight line with distance to nothing at the reach. Inside the cone the angle makes no difference.
- **The factor scales the strength only,** not the reach or the width. A factor that isn't above 0 is never smelt.
- **In any wind, nothing is smelt upwind of the cone,** however near. The short circle is for still air only, as decided; it shrinks away as the cone narrows.
- An animal exactly on the source is inside any cone. The far end of the reach is outside.
- A `narrow_speed` of 0 narrows the cone fully in any wind at all.
- Scent is a rate over time, like sight, and may be staggered with `Stagger` in the same way.

Tests: `tests/scent.rs` (run 2026-11-12, 11 passed): the still-air circle; downwind and upwind; reach against wind speed; width against wind speed; the fade; the factor; the source's position and the memory it leaves; settings at their ends; and a long run under the wind helper.

### Awareness and memory (step 9, M13-Q4 C)

- **`Awareness<K>`** is one animal's meter and memory, kept in the game's entity. `K` names a source: any copyable, ordered key.
    - `level()` is the meter, 0 to 1.
    - `alert(&settings)` is `Alert::Calm`, `Wary` or `Alarmed`. A level equal to a threshold has reached it. Entering a state is by its threshold; leaving it needs the hysteresis band (below).
    - `sense(stimulus, step)` adds to the meter, which is full at 1.
    - `see(source, pos, &sighting, elapsed, step, &settings)` adds the sighting's rate × `elapsed` seconds and remembers the place. `hear(&heard, step, &settings)` adds the noise's stimulus at once and remembers where it was made.
    - `settle(dt, step, &settings)` ends a step: the level decays, and old memories are dropped. It also notes the state, which the band holds on to, and the step the state became alarmed: `alarmed_since()` is that step for as long as the animal stays alarmed, and `None` once a settle finds it no longer alarmed (added 2026-11-12 for fresh-alarm contagion, below).
    - `memory(source)`, `memories()` (sorted by source), `latest()` and `freshness(step, &settings)`.
    - It has `StateHash`: the level, the step of the last stimulus, the state the last settle found, the step it became alarmed, and the memories.
- **`AwarenessSettings { wary, alarmed, hysteresis, decay, hold_steps, memory_slots, forget_steps }`.** `decay` is awareness lost per second, and 0 never decays, as Blacklist's guards don't ([P5]).
- **Hysteresis on the thresholds** (`DECISIONS.md`, 2026-11-13, "Track G, M13's choices revisited in its demo, and three choices built Nov 12", item 2). An animal leaves a state only once its level falls `hysteresis` below that state's threshold: alarmed lasts down to `alarmed − hysteresis`, wary down to `wary − hysteresis`, both inclusive. Entering is unchanged. So a level hovering at a threshold no longer flickers between states, and a dip just under alarmed and back is one alarm: `alarmed_since` keeps its step, so contagion's `spreads` doesn't start a new window and `call` doesn't call again. The size of the band was not decided: it is a per-kind setting, and `AwarenessSettings::DEFAULT_HYSTERESIS` is 0.15 (below). A band not above 0 (or NaN) is no band. It must be smaller than `wary`, or a wary animal never calms.
- **`Memory { source, pos, step }`** is the last known position and the step, with `age(step)`.
- **In M11's trees:** the game's `Context` answers conditions from `alert` and inputs from `level` and `freshness`, both already 0 to 1. There is no blackboard.

**Mine, not asked:**
- **The decay is a straight line** (`decay` per second, down to 0), and it starts only after `hold_steps` steps with no stimulus. The hold keeps a staggered sense from decaying between its checks. The design said only "rising by stimulus strength and decaying".
- **The band's default, 0.15, is mine.** The owner decided "some way below" without a size. My reasoning, from the hunt replay (its awareness: wary 0.3, alarmed 0.75, decay 0.15 a second) run with bands of 0, 0.05, 0.1, 0.125, 0.15, 0.2 and 0.25:
    - As built, the animals that dropped out of alarmed and came back had dipped only 0.025 to 0.06 below 0.75. A band of 0.05 still left returns after dips of 0.07 (8-step watch spells); from 0.1 up no return followed a dip of less than 0.1. 0.15 is well clear of that wobble: a return now needs a rise of more than 0.15, a real new stimulus such as a heard call or shot, or a quarter second in the close sight zone.
    - At the replay's decay, each 0.05 of band adds a third of a second to each way out, so 0.15 adds one second: a full meter leaves alarmed 2.7 seconds after the hold ends instead of 1.7, and is calm after 5.7 instead of 4.7. That stays bounded after contagion's one second, and the herd test below still settles well inside its 20 seconds. 0.2 and 0.25 add 1.3 and 1.7 seconds for little more.
    - It is half the replay's `wary` (0.3), so calm stays reachable with room.
- **One band for both thresholds**, not one each: the decision named a band below "that state's threshold", and one number is simpler to tune. A second setting is easy to add if a kind needs it.
- **The state is held from the last settle.** `alert` rises with the level at once (a stimulus between settles shows straight away, as before), and the band only keeps a state the last settle found; a state falls only at a settle.
- **Memory slots:** when all are taken, the newest memories are kept, and among memories of the same step the smaller source wins. So the order a step's reports arrive in doesn't change which sources are kept.
- A source has one memory. A report older than what is held doesn't replace it; one of the same step does.
- `freshness` is 1 on the step of the latest memory and falls in a straight line to 0 at `forget_steps`.
- A stimulus that isn't above 0 does nothing and doesn't restart the hold.

Tests: `tests/awareness.rs`. Hysteresis added `a_level_hovering_at_a_threshold_no_longer_flickers` (a level dipping a thirty-second under alarmed or wary and back every other step keeps its state and its alarm's step; without the band it flickers every step), `leaving_a_state_needs_the_level_to_fall_the_band_below_its_threshold` (the exact levels each state is left at, and that entering is unchanged) and `the_band_has_a_default` (and that a band not above 0 is none), and the hash test covers the held state. The older tests use a band of 0, so they still test the thresholds alone. `tests/alarm.rs` added `an_alarm_hovering_at_its_threshold_calls_and_spreads_once`. Run 2026-11-13 natively and on WebAssembly in Node: `awareness.rs` 19, `alarm.rs` 12, `scent.rs` 11 and `hunt_replay.rs` 7, all passed once the replay's golden was re-recorded.

### Vehicle, steering and the priority budget (`steer`, step 10, M13-Q7 C and Q9 A)

Source: Craig Reynolds, "Steering Behaviors For Autonomous Characters", GDC 1999, https://www.red3d.com/cwr/steer/gdc99/ ([P2]). The page was opened again on Nov 11 while building; the quoted lines below are from it.

- **`Vehicle { velocity, heading, max_force, max_speed }`** is [P2]'s simple vehicle model, kept in the game's entity. It holds no position: `steer(steering, dt)` returns the new velocity, and the game moves the animal by it through M8's `move_x` and `move_y`.
    - [P2]'s step is `steering_force = truncate(steering_direction, max_force)`, `acceleration = steering_force / mass`, `velocity = truncate(velocity + acceleration, max_speed)`.
    - `side()` is the heading turned a quarter turn from x toward y. `budget(dt)` is an empty `Budget` of `max_force × dt`. It has `StateHash`.
- **Steering behaviours** each return a steering vector, [P2]'s `steering = desired_velocity - velocity`:
    - `seek(pos, &vehicle, target)` and `flee(pos, &vehicle, threat)`;
    - `pursue(pos, &vehicle, quarry, quarry_velocity, c)` and `evade(..)`, which seek or flee the predicted position `predict(from, pos, velocity, c)`, after [P2]'s estimator `T = D·c`;
    - `arrive(pos, &vehicle, target, slowing_distance)`, with [P2]'s `ramped_speed = max_speed * (distance / slowing_distance)`, clipped to `max_speed`;
    - `wander(&mut Wander, &vehicle, &WanderSettings { distance, radius, jitter }, dice)`: a point kept on a circle ahead of the vehicle and displaced a little each step;
    - `avoid_obstacles(pos, &vehicle, radius, seconds, &[Obstacle { center, radius }], swerve)`: a corridor ahead as wide as the vehicle and `speed × seconds` long, steering sideways away from the obstacle met first;
    - `match_velocity(&vehicle, desired)`, for the path follower's `Steer::Move(velocity)`.
- **`Budget`** combines them by priority (M13-Q7 C, which the design marked as its own judgment and not from a source): `add(steering)` takes what it asks for from the budget until none is left, so a lower behaviour never cancels a higher one. The decided order of the `add` calls is avoid, separate, flee, flock, follow the path. `total()` goes to `Vehicle::steer`.
- **`truncate(v, max)`** shortens a vector that is longer than `max`.

**Mine, not asked:**
- **Units:** [P2] counts in frames. Here a steering vector is a change of velocity, `max_force` is the most the velocity may change per second, and the mass is 1, so one step may change the velocity by at most `max_force × dt`. The same steering gives the same motion at any step size.
- **The vehicle keeps a `heading`,** the unit direction it last moved in, held while it is stopped. The design listed velocity, `max_force` and `max_speed`. Sight needs a facing when an animal stands still.
- **Flee on top of the threat** runs along the heading.
- **Wander's randomness** is `hash3(entity, step, axis, seed)` from M11's `Dice`, with a salt so it never repeats a tree's draws. Its circle is in world axes, and it uses no trigonometry.
- **Obstacles are circles the game passes in,** as [P2]'s are spheres. M8's solid boxes are not turned into obstacles: M12's paths and M8's moves handle scenery. An obstacle exactly on the heading is passed on the `side()` side. The sideways steering asks for top speed, which the budget cuts to what the vehicle can do.
- **`Budget::add`** keeps a steering's direction when it can only give part of its length.

**Not built:** [P2]'s other behaviours (offset pursuit, path and wall following, flow fields and the rest; containment came with the jitter fixes, 2026-11-15, below). The design named eleven; separation, cohesion and alignment are step 11's and unaligned collision avoidance is step 13's.

Tests: `tests/steer.rs`.

### Neighbours, flocks and herds (`steer`, step 11, M13-Q6 D and Q14 A)

Sources, each opened again on Nov 11 while building: Craig Reynolds, "Boids", https://www.red3d.com/cwr/boids/ ([P1]); his steering paper ([P2], above); Ballerini et al., "Interaction ruling animal collective behavior depends on topological rather than metric distance", PNAS 2008, https://pmc.ncbi.nlm.nih.gov/articles/PMC2234121 ([P19]).

- **`engine-behavior` now depends on `engine-physics`** (M13-Q14 A), for the actor grid.
- **`nearest(&grid, mask, me, pos, radius, k, lookup)`** returns the `k` nearest actors within `radius`, as `Neighbor { key, boid, distance }`, nearest first, with equal distances in key order, without `me`. These are topological neighbours: [P19] found each starling "interacts on average with a fixed number of neighbors (six to seven)", and that this keeps a flock together under attack.
    - The `ActorGrid<K>` narrows the search. The distance is measured to the position `lookup(key)` gives, which is a `Boid { pos, velocity, heading }`.
    - `STARLING_NEIGHBORS` is 7, the decided default for flocks.
    - Insertion order and cell size don't change the result. The tests compare it with brute force.
- **`flock(pos, &vehicle, &neighbors, &FlockSettings)`** returns `Flocking { separation, alignment, cohesion }`, each already weighted, for the budget: `separation` first, then `together()` (alignment plus cohesion) as the "flock" entry.
    - Separation ([P2]): for each neighbour, the offset from it to the member, normalised and weighted by 1/distance, summed. [P2] says of the weighting: "1/r is just a setting that has worked well, not a fundamental value."
    - Alignment ([P1]: "steer towards the average heading of local flockmates"): the neighbours' average velocity minus the member's own.
    - Cohesion ([P1]: "steer to move toward the average position of local flockmates"): the offset from the member to the neighbours' average position.
    - `FlockSettings { radius, neighbors, personal_space, separation, alignment, cohesion, separation_fades }`, with `nearest(..)` as a shortcut using its radius and count. `separation_fades` (2026-11-15, the jitter fixes below) weights each push `1/distance - 1/personal_space` instead.
- **`follow_leader(pos, &vehicle, &leader, &LeaderSettings { behind, slowing_distance, clear_ahead, clear_half_width, gain })`** is [P2]'s leader following for herds: arrive at a point behind the leader, and step sideways out of a strip ahead of it. The game says which animal leads, and adds separation from `flock`.

**Mine, not asked:**
- **`personal_space`:** separation counts only neighbours nearer than this. Without it, separation would never be zero, and under the priority budget it would always take budget from alignment and cohesion.
- **Cohesion is the plain offset times a weight,** not a seek at full speed, so it eases off as the member nears the centre.
- **No view angle on the neighbourhood.** [P1]'s has a distance and an angle; the decision was "the k nearest within the radius".
- **The search box** is the circle's bounding box plus one unit on every side, so a box holding a position exactly on the circle's edge is found. A distance equal to the radius is within it.
- **`Boid` carries a heading** as well as a velocity, so a leader that has stopped still has a "behind".
- **The leader's strip:** a follower in it steers sideways at top speed toward the side it is on, and to the leader's `side()` when exactly on its line. A leader with no heading is followed to where it stands.
- A neighbour on the very same spot adds no separation, having no direction to push in.

**Not built: birds' height** (M13-Q13 A). Flocking is on the floor plane and a bird's height is a curve the game or M6 drives, so there is nothing for this crate to hold.

Tests: `tests/flock.rs`.

### Alarm and double buffering (`sense`, step 12, M13-Q10 D and Q11 A)

Source for the visual half, opened again on Nov 11: Rosenthal et al., "Revealing the hidden networks of interaction in mobile animal groups allows prediction of complex behavioral contagion", PNAS 2015, https://pmc.ncbi.nlm.nih.gov/articles/PMC4403201 ([P18]). In fish schools a startle spreads by sight ("fish being unlikely to respond if the initiator is occluded from view, regardless of their proximity"), best predicted by "the logarithm of the metric distance to visible neighbors" and the initiator's rank by "the angular area subtended on the retina".

- **`AlarmSettings { call_loudness, contagion, spread_steps, call_gap_steps }`** is an animal kind's alarm.
    - `call(before, after, pos, source)` returns the alarm call, a `Noise`, only on the step an animal's state becomes alarmed. The game sends it on the noise queue, so it is heard like any other noise.
    - `catch(&sight, &eye, mate, size, visible)` returns the awareness per second gained from seeing an alarmed animal: `contagion` × its apparent size (`size / distance`, at most 1) × `visible`, and 0 unless the eye sees the place by its sight zones.
    - **Contagion from fresh alarms only** (`DECISIONS.md`, 2026-11-12, "Track G, choices revisited in the M9, M3 and M13 demos", M13 item). `spreads(&meter, step)` is true for the `spread_steps` steps from the one an animal became alarmed on (`Awareness::alarmed_since`), and the game shows that to the others in place of "alarmed", so they `catch` only from a fresh alarm. Past them the animal stays alarmed (and keeps fleeing) but passes nothing on, so a herd startles together and then settles once the cause is gone. Before this, an alarmed neighbour added 1.7 to 7.0 a second against a 0.15 a second decay in the hunt replay, and an alarmed herd never calmed. `spread_steps` 0 never spreads by sight. `AlarmSettings::DEFAULT_SPREAD_STEPS` is 60.
- **At most one alarm call per group within a few seconds** (`DECISIONS.md`, 2026-11-13, "Track G, M13's choices revisited in its demo, and three choices built Nov 12", item 3). **`GroupCalls<G, K>`** holds each group's last call. During a step each animal whose `call` gives a call offers it: `offer(group, call, step, &settings)`. After every animal has stepped, `take(step)` returns the calls to send, at most one a group in group order, and starts each one's gap; the game sends them on the noise queue. A group that called fewer than `call_gap_steps` steps ago is `quiet(group, step, &settings)`, and its members' offers are dropped. `last_call(group)` is the step of its last call. It has `StateHash`. `AlarmSettings::DEFAULT_CALL_GAP_STEPS` is 180. A silent kind (`call_loudness` not above 0) has no call to offer, so deer stay silent.
- **Double buffering** (M13-Q11 A): every animal reads what the others showed and sounded on the step before, and the game flips both buffers once at the end of a step. So an alarm moves one hop a step, and the order the animals are updated in can't change the result.
    - **`NoiseQueue<K>`:** `send(noise)` makes a noise, `iter()` gives the noises made on the step before, and `flip()` ends the step. It has `StateHash`.
    - **`Snapshot<K, T>`:** `record(key, value)` writes what an animal shows, `get(key)` and `iter()` read what was shown at the end of the step before, and `flip()` ends the step. `T` is the game's: a `Boid` for `nearest`'s lookup, an alarmed flag, a size. It has `StateHash` when `K` and `T` do.

**Mine, not asked:**
- **`spread_steps` and its default of 60 steps (one second at a 60-a-second step) are mine.** The owner decided "a short while" without a length, and the design document gives no number. A tuning value in steps matches `hold_steps` and `forget_steps`. My reasoning for a second: at the hunt replay's contagion (1.0 to 2.0 a second at full apparent size) a single neighbour filling the view raises a calm animal by 1.0 to 2.0 in a second, enough to pass the alarmed threshold of 0.75, so a herd still startles together; and a second is short beside the decay, which takes 1.7 seconds at 0.15 a second to bring a full meter below 0.75 and about 5 seconds to bring it below wary, so the herd calms soon after. An animal that is still alarmed past its window does not spread again until it leaves alarmed (below the threshold less the hysteresis band, since 2026-11-13) and is alarmed anew.
- **The alarm's clock starts at the settle** that finds the level alarmed. A stimulus sensed after a step's settle (the hunt replay's hits) is noted on the next step's.
- **The call is made once,** on the step the state becomes alarmed, not for as long as the animal stays alarmed. An animal that calms down and is alarmed again calls again, unless its group is quiet (above). A kind with `call_loudness` not above 0 is silent.
- **What a group is, the game decides,** and passes its key (`G`, any copyable, ordered key). The engine has no flock or herd id of its own: a flock is the actors on a kind's layer that `nearest` finds near each other, and the game keeps any group it has. In the hunt replay a group is a kind, since each kind there is one flock or herd (`Hunt::group_calls`, keyed by the kind). Not chosen: a group as an animal's own neighbours (an animal staying quiet if it heard a neighbour call lately), because animals startled on the same step can't hear each other until the next, so a flock startled at once by the shot would still call 30 times.
- **The call gap, `call_gap_steps`, and its default of 180 steps (three seconds at a 60-a-second step) are mine.** The owner decided "within a few seconds" without a number. In the hunt replay (with the band's default of 0.15) gaps of one, two and three seconds gave the same six calls, and five seconds the same; three seconds is "a few" at its plainest, and it is longer than a fully alarmed animal takes to leave alarmed at the replay's decay (2.7 seconds after the hold), so a flock doesn't call again while its first alarm is still running. The gap counts from the step of the call, and the group may call again `call_gap_steps` steps later.
- **The call kept is the smallest source's** among a group's offers on one step, and the gaps change only at `take`, so the order the animals are visited in can't change which calls are made, as double buffering promises. Gaps are per kind (the caller's settings); a group mixing kinds uses each caller's own.
- **An animal that becomes alarmed while its group is quiet never calls for that alarm,** even once the gap ends: it calls only on the step its state becomes alarmed, as before.
- **The contagion formula** is my own, on the two things [P18] found to matter (distance and apparent size, through sight). It is not the paper's fitted model, which used the logarithm of distance and a rank.
- **A sight zone's own rate does not scale contagion.** The zones only decide whether the alarmed animal is seen.
- **Seeing an alarmed animal adds to the meter but leaves no memory,** since the alarmed animal is not the threat. Hearing its call does leave one, as any noise does.
- **`NoiseQueue::flip` orders the noises by source** (a stable sort), and `Snapshot::flip` by key, so update order leaves no trace. A key should record once a step (checked in debug builds).
- **The two buffers are engine types.** The design said "double-buffered" without saying who holds the buffers. In an ECS game they would be resources.

Tests: `tests/alarm.rs`. Fresh-alarm contagion added `an_animal_spreads_alarm_only_for_a_while_after_it_became_alarmed`, `a_herd_alarmed_by_one_fright_startles_together_and_then_settles` (nine animals huddled in sight of each other, one fright: all alarmed within two seconds, then all calm and grazing by the hunt replay's tree within twenty), and a control, `a_herd_that_spreads_alarm_for_as_long_as_it_lasts_never_settles`; `tests/awareness.rs` added `settling_notes_the_step_the_meter_became_alarmed` and covers the new field in its hash test. Run 2026-11-12 natively and on WebAssembly in Node: `alarm.rs` 11, `awareness.rs` 16, `hunt_replay.rs` 7, `scent.rs` 11 and `sight.rs` 16, all passed. Group calls added `a_group_calls_once_in_its_gap_and_again_after_it` (one call per group on a step, the smallest source's; none inside the gap; one again after it), `which_member_calls_does_not_depend_on_the_order_of_the_offers`, `a_silent_kind_offers_no_call_and_the_gap_has_a_default` and `the_group_calls_hash_covers_the_last_calls_and_the_offers`; `tests/hunt_replay.rs` added `each_flock_calls_at_most_once_in_its_gap_and_deer_never_call`. Run 2026-11-13 natively and on WebAssembly in Node: `alarm.rs` 16, `awareness.rs` 19, `scent.rs` 11 and `hunt_replay.rs` 8, all passed once the replay's golden was re-recorded.

### Local avoidance (`steer`, step 13, M13-Q8 A)

- **`avoid_collisions(pos, &vehicle, &others, clearance, seconds, swerve)`** is [P2]'s unaligned collision avoidance. From the two velocities as they are now, it works out when each neighbour makes its nearest approach. A neighbour is a threat when that time is ahead, within `seconds`, and the two would then be closer than `clearance`. The soonest threat is steered away from at top speed. Zero when nothing threatens.
    - [P2]: the character "determines (based on current velocities) when and where the two will make their nearest approach", then "will steer laterally to turn away from the potential collision" and "also accelerate forward or decelerate backwards".
- **With the path follower:** the budget takes `avoid_collisions` first, then `flock(..).separation`, then `match_velocity(&vehicle, velocity)` for the follower's `Steer::Move(velocity)`. The follower reads only the walker's position, so it still returns `Repath` when a walker stops making progress.
- **ORCA is not built** (M13-Q8 C: later, if renders show walkers jostling; a port would need the owner's approval).

**Mine, not asked:**
- **One direction for both of [P2]'s moves:** the steering points from where the neighbour would be to where the vehicle would be at the nearest approach. Its sideways part turns away; its forward or backward part speeds up to pass in front or slows to pass behind.
- **A dead-on meeting** (a nearest approach under a billionth of the clearance) is dodged to the vehicle's own `side()`, so two walkers meeting head on go opposite ways.
- `clearance` is one number for all neighbours (the two radii plus any margin), since a `Neighbor` carries no size. A nearest approach exactly at the clearance is not a threat.
- Equal times go to the earlier neighbour in the list, which `nearest` sorts by distance, then key.

Tests: `tests/avoid.rs`. Its door test has two walkers swap sides through a doorway in a `NavGrid`, with a control run without avoidance; its shut-door test moves an M8 `Actor` against solid tiles until the follower asks for a new path.

### The hunt replay (step 14)

`tests/hunt_replay.rs`: 30 turkeys and 6 geese in flocks and 12 deer behind a lead doe, on a 2000 by 1500 field with eight trees, a hedge and a rail fence, under the wind helper's wind, with a hunter on a scripted loop who fires a musket, a fowling piece and a bow. 1,200 steps, hashed every 60. The animals and the shots are components in an ECS world, as in the other replays; the keys the engine sees are entity indices.

- **Every animal** sees the hunter (staggered, past the scenery by three rays), smells him downwind (staggered), hears footsteps, shots and alarm calls, keeps its meter and memory, catches alarm from its neighbours, picks graze, watch or flee with an M11 tree, steers through the budget, and is moved by M8 as an actor that solids stop.
- **The shots are M9 projectiles** (rewritten Nov 11 after M9 was merged): a ball, twelve pellets from a `Spread` and an arrow with drag that passes through one animal. They fly in the same wind, are stopped by the ground and the trees, and hit the animals' hurt cards. A hit animal is wounded and its meter filled.
- **Layers** show what the height spans and masks are for: the hedge stops sight only, the rail fence feet only, the trees everything, and the ground slab shots only.
- **Its golden** (21 checkpoint hashes) was recorded natively on its first run, 2026-11-12, and matches on Wasm. It was re-recorded the same day when alarm began to spread only from fresh alarms: every checkpoint moved, the first (step 0) because the awareness hash now covers the step an animal became alarmed, the rest because neighbours catch alarm only in the second after it begins. The new values match on Wasm. It was re-recorded again on 2026-11-13 when the thresholds gained hysteresis: every checkpoint moved, the first (step 0) because the awareness hash now covers the held state, the rest because animals leave alarmed and wary later. The new values match on Wasm. And a third time the same day when each flock began to call at most once in three seconds: every checkpoint moved, the first because the hunt's hash now covers its group calls, the rest because far fewer calls are heard. The new values match on Wasm.
- **Calls:** each animal's call is offered for its group, a group being its kind (one flock or herd each), and the step's calls are sent after every animal has stepped (`GroupCalls`, above). Deer are silent.
- **How hysteresis and group calls changed it** (measured 2026-11-13 by a throwaway count over the 1,200 steps, not kept in the test). "Watch spells" are runs of steps an animal spends watching between two flights:

    | | Calls at the step-300 shot | Calls in all | Watch spells between flights (turkeys, deer, geese) | Shortest of them (steps) |
    | --- | --- | --- | --- | --- |
    | As built before 2026-11-13 | 36 | 82 | 35, 30, 11 | 20, 14, 19 |
    | Hysteresis only (band 0.15) | 36 | 80 | 35, 13, 9 | 2, 29, 50 |
    | Group calls only (gap 3 s) | 2 | 6 | 43, 29, 12 | 14, 10, 28 |
    | Both, as built | 2 | 6 | 34, 13, 12 | 25, 54, 52 |

    Before, the shortest returns to flight followed dips of only 0.025 to 0.055 under the alarmed threshold (with group calls only, 10 to 21 steps after dips of 0.025 to 0.045). With both, a return to flight needs the level to climb back by more than the band, and the shortest watch between two flights is 25 steps. With hysteresis alone, the remaining short spells were ended by a wave of calls as the turkeys re-alarmed each other (29 calls in steps 602 to 608); group calls end those. The M13 demo's figures (8- to 14-step spells, 36 calls at the shot, 44 in all) were measured on a build before fresh-alarm contagion (commit `c94af9b`); with that commit, the replay as built gave 82 calls and the spells in the first row.
- It also checks that visiting the animals in reverse order gives the same hashes, which is what double buffering promises; that the hunter is smelt at least once and hidden by scenery at least once; that all 14 projectiles are launched, end, and that every wound is in the hit log; and that no animal leaves the field, enters a solid or outruns its kind.
- **Still not in it:** M5's camera (hurt cards face a direction the test makes up) and M6's poses (no frame overrides).

### The animals' jitter fixes (2026-11-15)

**Decided** (`DECISIONS.md`, 2026-11-15, "Track G, the animals' jitter"): harvest-1621's playtest found its animals jittering, a step-by-step motion log traced it, and the engine-side root causes are fixed in the engine for every game. Each fix is a setting a game turns on: with it off (the value every existing caller now passes), the behaviour and every replay golden are as before. Branch `track-g/jitter`.

- **Separation fades at the edge of personal space** (`FlockSettings::separation_fades`). On, each neighbour's push is weighted `1/distance - 1/personal_space`, which is nothing on the edge, instead of `1/distance`, which is `1/personal_space` just inside it and nothing on it. Off, a member on the edge was pushed off and let go every step.
- **The heading can hold at low speed and turn at a bounded rate** (`HeadingSettings { min_speed, turn_rate }`, `Vehicle::steer_with(steering, dt, &settings)`). The heading follows the new velocity only at `min_speed` or faster, and turns toward it at most `turn_rate × dt`, the short way round; a velocity straight behind turns it toward `side()`. The velocity is the same whatever the settings. `HeadingSettings::FREE` (0 and infinity, also the `Default`) is `Vehicle::steer`, which now calls it. Before, the heading followed any velocity that wasn't zero, so a vehicle braking to a stop or nudged a hair while standing swung round, and sight and a game's facing with it.
- **A follower can take arrival at a gain below 1** (`LeaderSettings::gain`; 1 is as before). Arrival asks for the whole change back to its desired velocity, so taken in full it cancels the wander a herd member added the step before and takes the budget, and the step after asks for almost nothing: wander got all or nothing by turns. Measured in `tests/flock.rs`'s set-up (a follower 80 behind a doe walking at 40, the hunt replay's force of 600 and wander of 30, 24 and 0.3, five seconds after a second to settle): at a gain of 1 the share of the budget left for wander swung by more than half on 148 of 300 steps, between 0.007 and 0.997; at 0.75, 0.5 and 0.25 on none, staying between 0.48 and 0.54. The step aside out of the leader's way is not scaled. Herd members keep both following and wandering (the owner's choice, harvest-1621's `DECISIONS.md`, 2026-11-15, "The animals' jitter", answer 2).
- **Avoidance can swerve just hard enough** (`Swerve::{Full, Eased}`, `Full` the default): `avoid_collisions(.., swerve)` and `avoid_obstacles(.., swerve)` take it as a new last argument, and `LeaderSettings::swerve` sets it for `follow_leader`'s step out of the leader's way. `Full` is top speed, as before: under the budget it takes all of it the moment a threat appears and none the moment it goes, so an animal on the edge of a threat jerked aside and back. `Eased` steps aside by what is still to clear over the time left, at most top speed:
    - collisions: how much nearer than `clearance` the two would come, over the time to the nearest approach;
    - obstacles: how far the corridor's centre line is from clearing the obstacle (`radius + obstacle radius - |lateral|`), over the time the corridor takes to meet it at the present speed; top speed once it is already met;
    - the leader's strip: how far the follower is from the strip's edge, over the time the leader, coming on at its speed along its heading, takes to reach it. A leader that isn't coming on (no speed along its heading) is followed, not stepped aside from.

  Each is nothing at the edge of its threat and grows smoothly inside it; the directions are the full swerve's.
- **Containment** (`contain(pos, &vehicle, &Containment { corners, seconds })`, `Containment::rectangle(a, b, seconds)`), [P2]'s "motion which is restricted to remain within a certain region": "first predict our character's future position"; inside, nothing; "otherwise we steer towards the allowed region", here by projecting "the future position to the obstacle surface" (page opened again 2026-11-15). The area is a simple polygon, its corners in order either way round; a point on its edge is inside. The steering is half the offset from the predicted place to the nearest point of the edge, over `seconds`, so only the part of the velocity running out is turned back, it eases as the vehicle closes on the edge, and it is nothing on it; a vehicle already outside is steered back the same way. Zero with fewer than three corners or a look-ahead not above 0. Before, nothing but the field's solid walls kept animals in, and they pressed into them.

**Mine, not asked:**
- **How the swerve is eased** (the jitter brief asked only that it be scaled): "just enough to clear in the time left" makes it zero at a threat's edge, as the faded separation is, so it doesn't step on and off, and it still reaches top speed for a threat close ahead. Not chosen: a fixed share of top speed, which would still jump at the edge. [P2] gives the direction of obstacle avoidance ("negating the (lateral) side-up projection of the obstacle's center") but no formula for its size, saying behaviours "will typically be clipped to max_force by the vehicle model" (page opened again 2026-11-15). The eased leader's strip treats a still leader as no threat, which the full one does not.
- **Containment's half correction.** With the whole correction (the change that puts the predicted place back on the edge in one step), a lower behaviour pushing straight out with what the budget leaves made the velocity flip sign every step: measured in `tests/steer.rs`'s wall run (top force 100, a sixtieth of a second a step, look-ahead half a second, seeking past the edge), it settled 0.42 past the edge stepping 0.014 back and forth. With half, it settles 0.83 past (the budget times the look-ahead), never stepping back; unpushed, it comes up to the edge and never passes it. Against a push straight out it settles at most the budget a step times `seconds` past the edge, so a game keeps solid walls for a hard edge.
- **Containment is a function over a polygon,** not M8 solids, so a game can keep animals in a region with no walls (a pen, a field's grazing part). In the glue it comes first in the budget (below).
- **One `Swerve` on the kind for both avoidances** in the glue (`SenseKind::swerve`), and its own on `LeaderSettings`.
- **The new argument** is a breaking change to `avoid_collisions` and `avoid_obstacles`; every caller in the workspace passes `Swerve::Full`.
- **The heading settings are not in `Vehicle`,** so its hash and the saves that hold it are unchanged; a game keeps them per kind (the glue's `SenseKind::heading`). The turn uses `engine_core::math`'s `cos` and `sin`, so it is the same on every target.
- **Each fix is opt-in,** a setting whose off value keeps the old behaviour, so no existing golden moves; the brief asked for that where the owner hadn't said otherwise.
- **The fade's form** is the one the jitter brief suggested, `weight × (1/distance - 1/personal_space)`: the same `1/r` near a neighbour, falling to nothing at the edge. [P2] says of its weighting that "1/r is just a setting that has worked well, not a fundamental value" (page opened again 2026-11-15).

Tests (written before the code): `tests/flock.rs` added `plain_separation_stops_dead_at_the_edge_of_personal_space` (the cause, as a control) and `fading_separation_falls_to_nothing_at_the_edge_of_personal_space`. `tests/steer.rs` added `the_plain_heading_follows_even_a_tiny_velocity` (the cause), `free_heading_settings_step_exactly_as_the_plain_step`, `below_its_min_speed_the_heading_holds`, `a_turn_rate_turns_the_heading_at_most_that_fast` and `a_turn_rate_of_nothing_never_turns_the_heading`. `tests/flock.rs` added `a_gain_scales_arrival_but_not_the_step_aside`, `a_follower_taking_arrival_in_full_wanders_every_other_step` (the cause) and `with_a_gain_below_one_a_follower_wanders_a_little_every_step`. For the swerve: `tests/steer.rs` added `a_full_swerve_jumps_from_nothing_to_top_speed_at_the_corridors_edge` (the cause), `an_eased_swerve_clears_the_obstacle_by_the_time_it_is_met` and `an_eased_swerve_falls_to_nothing_at_the_corridors_edge`; `tests/avoid.rs` added `a_full_swerve_jumps_from_nothing_to_top_speed_at_the_clearance` (the cause) and `an_eased_swerve_clears_the_walker_by_the_nearest_approach`; `tests/flock.rs` added `an_eased_step_aside_clears_the_strip_by_the_time_the_leader_comes`. For containment, `tests/steer.rs` added `a_rectangle_is_its_four_corners`, `inside_and_staying_inside_there_is_nothing_to_correct`, `heading_out_it_steers_back_by_how_far_out_it_would_be`, `outside_it_steers_back_toward_the_area`, `any_simple_polygon_either_way_round_will_do`, `an_area_without_three_corners_or_a_look_ahead_contains_nothing`, `a_contained_vehicle_comes_up_to_the_edge_and_stays_inside` (with a control that runs off the field without it) and `pushed_straight_out_it_settles_just_past_the_edge_without_flipping` (with a control that flips at the whole correction). These were written with the code, before any run, rather than strictly before it.

Run 2026-11-15 at the owner's word (`DECISIONS.md`, 2026-11-15, "Track G, the animals' jitter"), every test file of the crate (M11, M12 and M13), natively and on WebAssembly in Node, after the last fix: all passed, the same counts on both (`steer.rs` 41, `flock.rs` 23, `avoid.rs` 11, `hunt_replay.rs` 8, `replay.rs` 3, `path_replay.rs` 3, and the rest as before). No golden moved: the hunt, M11 and path replays match their recorded hashes on both targets.

### What M13 has not built, and why

- **The demo** (step 15): debug views of cones and alarms need real renders, so it waits until tests may run, and it is the coordinating session's.
- **The glue crate:** wrapper components and ready-made systems for the ECS are **Open** ("Track G resumes after the ECS merge"). Until then a game calls these functions from its own systems, as the replay does.
- **Living Minds:** `docs/spec/minds.md` holds 12 of a percept's 32 values for M13's distance, direction, awareness and loudness, and says sight and hearing "come once, from track G's perception module". What M13 offers for them: `Sighting { distance, direction, rate }`, `Heard { distance, direction, level }` and `Awareness::level()`. Which values go in which of the 12 places, and whether `engine-minds` may depend on `engine-behavior`, are not decided, and nothing under `engine/minds*` was changed.

## Open

- **Flow fields:** decided for later (Dijkstra maps, "away" fields). Not built.
- **Local avoidance** for moving obstacles is built in M13's steering (step 13, above), alongside the follower's repath.
- **Demos** (M11 step 8, M12 step 8): debug views, native and web. They need real renders, so they wait until tests may run.
