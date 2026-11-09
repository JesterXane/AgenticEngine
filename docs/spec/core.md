# Core (`engine/core`, crate `engine-core`)

Layer 2 of the architecture in `SPEC.md`: fat-struct world, system scheduler, event queues, timelines and tweens, scene stack, camera, deterministic math.

## Random numbers (`rng`)

**Decided** (Oct 30): PCG32, XSH-RR output, 64-bit state plus a stream selector ([pcg-random.org](https://www.pcg-random.org/download.html)). Research and speed numbers are in `docs/research.md`, "Seeded random generators".

- `Pcg32::new(seed, stream)` matches pcg-c's `pcg32_srandom_r`; different streams never overlap.
- `next_u32`, `below(bound)` (unbiased, `pcg32_boundedrand_r`) and `advance(delta)` (jump in O(log delta); `delta.wrapping_neg()` goes back) match pcg-c.
- `to_parts` and `from_parts` save and restore the full state.
- Integer operations only, so every build, machine and compiler gives the same sequence.

Tests: `engine/core/tests/pcg32.rs` reruns pcg-c's `check-pcg32` harness and compares all five rounds with its published expected output (`tests/fixtures/check-pcg32.out`).

- **Decimals** (Decided Oct 30):
    - `next_f64` returns [0, 1) with 53 bits from two outputs (the first is the low half) times 2^-53, as Rust `rand` and NumPy do.
    - `next_f32` returns [0, 1) from the top 24 bits of one output.
    - `range_f64(a, b)` uses `unit_to_range`, which returns the largest f64 below `b` when rounding would give `b`.
    - All are exact and identical on every target (`tests/random_floats.rs`).

## Math functions (`math`)

**Decided** (Oct 30): f64 gameplay math.
- **Transcendentals:** `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `exp`, `exp2`, `ln`, `log2` and `log10` wrap the `libm` crate, pinned at `=0.2.16`; a version bump is a golden change. `sqrt` is std's, which is correctly rounded.
- **Fast approximations:** `fast_cos_sin` and `fast_atan2` port Box2D v3's approximations (MIT). Tested error bounds: 1.62e-3, and 2.77e-5 rad.
- **Why:** measured here, std's own transcendentals differ between native and Wasm, so `clippy.toml` bans them in every crate, which keeps replays and goldens stable across machines, architectures and compiler upgrades. Web and native no longer have to match each other (`DECISIONS.md`, "Web and native no longer have to match"), but this rule stays. `xtask`'s `lint_ban` test proves every listed path fires, because clippy silently ignores a path that doesn't resolve.
- **Tests:** `tests/math_functions.rs`: libm-exact, error bounds, and 17 golden hashes.

## Gameplay hash (`hash`)

**Decided** (Oct 30):
- **`mix`:** SplitMix64's finalizer (public domain, Vigna).
- **Combining inputs:** `pack(x, y)` puts x low and y high. `hash1`, `hash2` and `hash3` nest inputs around the mixed seed, in JCGT 2020's form `mix(input + mix(rest))`.
- **Helpers:** `to_u32` takes the high bits; `to_unit_f64` takes the top 53 bits × 2^-53.
- **Zero:** all-zero inputs with seed 0 hash to 0. `mix` is a bijection, so this is one output like any other.
- **Tests:** `tests/hash.rs`.

## Easing (`ease`) and cubic-bezier (`bezier`)

**Decided** (Oct 30):
- **`ease`:** all of Penner's families (quad, cubic, quart, quint, sine, expo, circ, elastic, back, bounce), each as `in_`, `out_` and `in_out_`, with his default parameters. Plus `linear`, `smoothstep` and `smootherstep`, for t in [0, 1], unclamped.
- **`ease` tests:** they check the functions against a transcription of Penner's own `(t, b, c, d)` code, plus mirror symmetry and a golden (`tests/ease.rs`).
- **`bezier::CubicBezier`:** ports WebKit's `UnitBezier` solver (BSD), with end gradients outside [0, 1].
- **`bezier` tests:** they check against Chromium's own expected values (`tests/bezier.rs`).

## State hashing (`state_hash`, `xxh3`)

**Decided** (Oct 30): state fingerprints use the engine's own `StateHash` trait, hashed with XXH3-64 written from xxHash's spec (`DECISIONS.md`; research in `research_notes/State hash choice/`).

- **Encoding:**
    - Integers: fixed-width little-endian.
    - `bool`: one byte.
    - Floats: by bit pattern, with every NaN canonicalized; `0.0` and `-0.0` stay distinct.
    - Arrays: no length prefix. Slices and `Vec`: a `u64` length first.
    - Tuples: fields in order.
    - `usize` and `isize`: no implementation; write them as `u64` or `i64`.
- **`StateHasher`:** collects the bytes, then hashes them in one pass. `state_hash(&value)` is the shortcut. `Pcg32` implements `StateHash` (state, then increment).
- **XXH3 API:** `xxh3_64` and `xxh3_64_with_seed`, integer-only with no SIMD.

Tests:
- `tests/xxh3.rs` checks all 8,322 XXH3-64 entries of xxHash's sanity vectors (`tests/fixtures/xxh3-64-sanity.txt`, BSD 2-Clause notice included).
- `tests/state_hash.rs` checks the encoding byte for byte.

## World (`world`)

**Decided** (Oct 30): Phase 2 step 1 (`DECISIONS.md`, "Phase 2 plan" and "World").

- **`World<E>`** holds the game's own entity struct `E`, one per slot, in a growable array (`new`, `with_capacity`).
- **`spawn(entity, flags) -> Handle`** and **`despawn(handle) -> Option<E>`**. Despawn is immediate, and the most recently freed slot is reused first (a stack). With none free, the array grows.
- **`Handle`:** a slot index plus the slot's generation, which goes up each time the slot is freed. `get`, `get_mut`, `flags`, `set_flags` and `contains` treat a stale handle as gone. A slot whose generation reaches `u32::MAX` is retired instead of wrapping, so a new handle never equals an old one (my judgment). Handles implement `StateHash`, so entities can store them.
- **Flags:** a `u64` per entity, named by the game's own constants, so kinds become flag combinations. Despawn clears them.
- **Iteration** is in slot order: `iter`, `iter_mut`, `iter_matching(mask)` and `iter_matching_mut(mask)`. An entity matches when every bit of `mask` is set, so mask 0 matches all. `handles()` lists live handles; collect them to despawn while looping.
- **`StateHash`** covers every slot's generation, flags and entity, then the free stack, since it decides future handles.

Tests: `tests/world.rs` (with a golden hash, native and Wasm) and a unit test for slot retirement.

## Scheduler (`schedule`)

**Decided** (Oct 30): Phase 2 step 2 (`DECISIONS.md`, "Scheduler").

- **Systems:** `System::new(name, f)` wraps `f: fn(&mut S, &I)`, where `S` is the game's own state struct and `I` the step's read-only input (an `InputFrame` for games). Declarations name what it touches: `.reads(&[..])`, `.writes(&[..])`, `.sends(&[queues])`, `.receives(&[queues])`.
- **`Schedule::builder()`** registers `.queue(name, |s| &mut s.field)` (an `Events<T>` in the state), `.outbox(name)` and `.given(&[resources])`, then takes `.system(..)` or `.systems(..)`. `.build()` returns `Err(Vec<ScheduleError>)` listing every problem, in this order:
    - duplicate system names, then duplicate queue names;
    - a queue name that isn't registered;
    - a queue received before any earlier system sent it (a system's own sends don't count), a queue never sent, or an outbox received by a system;
    - a queue never received (outboxes are exempt);
    - a resource read but neither written nor given, then a given resource that a system writes.
  Each error has a readable `Display` message. `Schedule::build(systems)` is shorthand for a schedule with no registrations.
- Reading a resource that is written later in the step is allowed, since it sees the previous step's value. Receiving a queue is not.
- **`run(&mut state, &input)`** runs every system once, in order, then clears the registered queues. `names()` lists the systems. `plan()` lists the registrations, then one line per system with its declarations, for agents and debugging.
- The declarations are names checked against each other; Rust can't check that a system's function keeps to them.

Tests: `tests/schedule.rs`.

## Event queues (`events`)

**Decided** (Oct 30): Phase 2 step 3 (`DECISIONS.md`, "Event queues").

- **`Events<T>`:** a queue inside the simulation. `send` adds an event. `iter` reads every event sent so far this step, in order, without consuming them, so several systems can receive. The schedule clears registered queues when the step ends. It implements `StateHash`.
- **`Outbox<T>`:** events leaving the simulation, such as sounds. The host calls `drain()` after each frame. It keeps only the latest `cap` events and drops the oldest (`Outbox::new(cap)`, at least 1; `Default` keeps 64, Meat Grinder's sound queue size). The schedule never clears it.

Tests: `tests/events.rs`, plus clearing and outbox behavior in `tests/schedule.rs`.

## Timelines and tweens (`timeline`, `scaled_clock`, `ease::Ease`)

**Decided** (Oct 30): Phase 2 step 4 (`DECISIONS.md`, "Timelines and tweens").

- **`Ease`:** every easing function as plain data: the 33 named functions (`Ease::FUNCTIONS`) plus `Bezier { x1, y1, x2, y2 }`, which builds the cubic-bezier solver on each `apply` (my judgment: no cache yet). It implements `StateHash`.
- **`Lerp`:** for `f64`, `f32`, `(f64, f64)` and `[f64; N]`; games implement it for their own types. `f64` uses `(1 - t) a + t b`, which hits both ends exactly.
- **`Track<T>`:** `Key { time, value, ease }`s in time order, at least one, with finite, non-decreasing times. The earlier key's ease shapes each segment. End values hold outside the keys, and keys at the same time make a jump. `Track::tween(from, to, start, duration, ease)` makes a two-key track.
- **`EventTrack<E>`:** `(time, event)`s in time order. Same-time events keep their order.
- **`Playhead`:** `once()` or `looping(length)`; `advance(dt)` with `dt` at least 0.
    - `crossed(&events)` returns the events in (previous, now], in time order, so one long step fires everything it skips. As in Meat Grinder's `passed(t)`, reaching an event's time fires it.
    - The first advance also includes time 0.
    - Looping wraps the local `time()` into [0, length) and fires each event once per pass. Events at or after the loop length never fire.
    - `sample(&track)` samples at the local time; `total()` is unwrapped time.
- **`ScaledClock`:** real and scaled time.
    - `set_scale(s)` sets the base scale: 1 normally, below 1 for slow motion, 0 to pause.
    - `hit_stop(duration, scale)` queues real seconds at a scale. Stops run back to back and replace the base scale while they last (my judgment).
    - `advance(real_dt)` returns the scaled seconds, splitting exactly at each stop's end, so many small steps agree with one big one.
    - `real_until(scaled)` gives the real seconds until scaled time reaches a value, or `None` if paused. It matches Meat Grinder's `realAfter` to within 1e-12.
- All of these implement `StateHash` and use only exactly rounded arithmetic.

Tests: `tests/ease_enum.rs`, `tests/timeline.rs` (with a 600-step golden covering the clock, a looping playhead, tracks with several eases including a bezier, and events, on native and Wasm) and `tests/scaled_clock.rs`.

## Scene stack (`scene`)

**Decided** (Oct 30): Phase 2 step 5 (`DECISIONS.md`, "Scene stack").

- **`Scene`** (the game's scene type, usually an enum):
    - `NAMES` lists every kind, and `name()` gives a scene's kind.
    - `updates_below()` and `draws_below()` say whether the scenes underneath keep updating and keep drawing. Both default to no.
- **`SceneStack<Sc>`** lives in the game's state, so systems can change it. The changes apply immediately.
    - `push` covers the old top.
    - `pop` uncovers the new top, and the popped scene goes to the exited outbox.
    - `replace` swaps the top. The scene below stays covered and is told nothing, which is my judgment. On an empty stack, `replace` pushes.
    - `top`, `len`, `scenes()` (bottom to top) and `inbox(position)` read it.
- **Running and drawing:** `active()` and `visible()` list the scenes that update and draw, bottom to top. Each stops at the first scene, from the top, that doesn't let the one below continue.
- **Lifecycle:** `Entered`, `Covered` and `Uncovered` wait in each scene's inbox. While a scene's schedule runs, `current()` and `current_events()` give it the scene and its events, once. Departed scenes queue in an outbox of the latest 64, which the game or host takes with `drain_exited()`.
- **`Director`:**
    - `Director::builder(|s| &mut s.scenes).scene(name, schedule)...build()` checks that every name in `NAMES` has exactly one schedule. It returns duplicate, unknown and missing names as `DirectorError`s.
    - `run(&mut state, &input)` runs the lowest active scene not yet run this step, then looks again, so each scene runs at most once per step, bottom to top, and a scene pushed or uncovered mid-step runs in the same step.
    - It panics after 64 scene runs in one step, which only a runaway chain of pushes reaches (my judgment).
    - `plan()` lists each scene's name and its schedule's plan (Phase 2 step 7).
    - Each schedule clears its own registered queues when it finishes.
- **`StateHash`** covers each scene and its undelivered events. It leaves out entry ids and the exited outbox, which is outside the simulation.

Tests: `tests/scene.rs`.

## Camera (`camera`)

**Decided** (Oct 30): Phase 2 step 6 (`DECISIONS.md`, "Camera"), from Itay Keren's "Scroll Back" (2015, https://www.gamedeveloper.com/design/scroll-back-the-theory-and-practice-of-cameras-in-side-scrollers). Technique names are his. All 22 are built, in two commits (6a and 6b).

- **`Camera::new(CameraRig, start)`**, then `update(dt, &targets, view)` each step. `view` is the viewport's logical size, and the first target is the lead.
- **`CameraRig`:** an `AxisRig` for x and for y, plus optional `Bounds`. Every setting is plain data, and the default is position-locking with no smoothing.
- **Per axis, in order:**
    1. **Focus:** the weighted mean of targets (*position-averaging*; one target is *position-locking*), plus `forward` (*static-forward-focus*), plus `dual_forward` times the lead's facing (*dual-forward-focus*). Facing 0 keeps the last side. With no weight, the goal holds.
    2. **Window** (`window`, a half-size, above 0):
        - *camera-window:* the goal moves only when the focus leaves `goal ± window`, just to the edge. `one_sided` (*one-sided camera-window*) limits which side pushes.
        - *speedup-push-zone:* inside a `push_zone`-wide band at an edge, with the lead moving that way, the goal moves at the lead's speed times how deep into the band the focus is.
        - *speedup-pull-zone:* after an edge push, while the lead keeps moving that way, the goal closes `1 − e^(−pull_rate·dt)` of its gap.
    3. **Snapping:** *platform-snapping* (`platform_snap`) moves the goal to the focus whenever the lead is grounded. *position-snapping* (`drift_rate`) closes `1 − e^(−drift_rate·dt)` every step.
    4. **Edges** (*edge-snapping*): the goal is clamped so the view, `view / (2·zoom)` each side, stays inside `bounds`. A world smaller than the view is centered.
    5. **Smoothing:**
        - *lerp-smoothing* (`Lerp { remaining_after_1s }`) closes `1 − remaining^dt` of the gap, computed as `exp2(dt·log2(remaining))` with libm.
        - *physics-smoothing* (`Spring { omega }`) is a critically damped spring, integrated exactly, so it eases in and out, never overshoots, and gives the same result for any step size.
        - The position is clamped to the edges again. If the clamp moves it, its speed drops to 0.
- **`zoom`** (default 1) and **`offset`** are set by the game. The offset is added last and unclamped, as the hook for shake in the juice layer: `view_center()`.
- **`distance`** (track G M4 step 2; `DECISIONS.md`, 2026-11-09, "Track G, ... M4 depth" and "Track G wave 1, the builders' questions"): how far the camera is in front of the playfield plane, in world units, for `engine-render`'s perspective layer groups; none (the default) is the flat view. The game sets it, and changing it is a dolly. It moves nothing else in the camera. `update` refuses one that isn't above 0 and finite. `StateHash` appends a marker byte and the distance only when it is set, so a camera without one hashes exactly as before (both goldens unchanged). Tests: `tests/camera_dolly.rs`, with a 600-step dolly golden to record.
- **Reading:** `position()`, `goal()` and `velocity()`. `StateHash` covers the changing state but not the rig.
- **Modes** (`camera.mode`, part 6b). A new mode only sets the goal, so the axis smoothing carries the camera there.
    - `Follow`: the pipeline above.
    - `AutoScroll { velocity }`: the goal moves on and targets are ignored (*auto-scroll*).
    - `Path { track, key }`: the goal is a `Track<(f64, f64)>` sampled at the lead's x or y (*camera-path*).
    - `Cinematic { track, playhead }`: plays on its own playhead and ignores the edges, then switches back to `Follow` once the playhead passes the track's end (*cinematic-paths*).
- **More focus** (6b), added in this order after the mean: the lead's velocity × `lookahead` (*projected-focus*), then forward and dual-forward, then the lead's `aim` × `aim_distance` (*target-focus*).
    - *cue-focus* (`camera.cues`): each cue pulls (weight above 0) or pushes (below 0) by `weight × (1 − d/radius)` of the gap. If the strengths' magnitudes sum past 1, they are scaled down to sum to 1.
    - *region-focus:* the focus moves the active region's `focus_weight` of the way to its anchor.
    - *gesture-focus* (`camera.gesture(track)`): an offset track played from time 0 until it ends.
- **Regions** (`rig.regions`, *region-based-anchors*):
    - The highest `priority` containing the lead is active, and ties go to the later one.
    - Its `bounds` (or the rig's) are the edges.
    - Changed edges blend linearly over the entered region's `blend_time`, or the left region's when leaving. To or from no edges they switch at once.
- **Zoom-to-fit** (`rig.zoom_fit`):
    - It frames every weighted target and each attractor cue within its radius of the lead, with a margin.
    - The zoom is clamped to `[min_zoom, max_zoom]` and lerp-smoothed.
- **My judgments**, where Keren gives only a one-line definition:
    - the exact push-zone, pull-zone, drift and cue formulas, and the cue cap;
    - the first target as the lead;
    - clamping the goal as well as the position;
    - cinematics ignoring edges;
    - linear edge blends;
    - the blend time used when leaving a region.

Tests:
- `tests/camera.rs` (6a, 19 tests). Its 600-step golden comes with a positions-only golden, which shows that 6b didn't move any 6a position.
- `tests/camera_modes.rs` (6b, 18 tests). Its 600-step golden uses every 6b technique. Both goldens are checked on native and Wasm.

## Vectors (`vec`)

**Decided** (Nov 9): `DECISIONS.md`, "Track G, M8 collision, M11 behavior and M12 pathfinding" (M8-Q10 A). Shared by collision, behavior, pathfinding and perception.

- **`Vec2`** (f64) and **`IVec2`** (i32), with public `x` and `y`.
- **Operations:** `+`, `-`, unary `-`, `*` by a scalar, `+=` and `-=`; `Vec2` also has `/` by a scalar, `dot`, `length_squared`, `length` (std's `sqrt`) and `normalized_or_zero`. `IVec2::as_vec2` is exact. Only exactly rounded operations, so results match on every target. Integer overflow follows Rust (a panic in debug, wrapping in release).
- **Conversions:** `Vec2` to and from `(f64, f64)`, `IVec2` to and from `[i32; 2]`.
- **`StateHash`:** x then y, as their own encodings. `IVec2` orders by x, then y.
- **Tests:** `tests/vec.rs`. Std's trig is banned by `clippy.toml` here as everywhere.

## Animation (`animation`)

**Decided** (Nov 9): `DECISIONS.md`, "Track G, M1 UI, M14 save slots, M16 loading, M4 depth and M6 animation" (M6).
- **Clips:** shared data in a slice the game keeps, indexed by `ClipId`. Each frame has its own duration (finite, above 0) and a generic image.
- **Modes:** `Once` holds the last frame; `Loop`; `PingPong` shows the end frames once per turn and loops; `ReverseOnce` plays backward once and holds the first frame; `ReverseLoop` plays backward again and again (`DECISIONS.md`, 2026-11-09, "Track G wave 1, the builders' questions"). A reverse pass is the frames last to first, so events fire as each is entered.
- **Player:** lives in the entity and is hashed. It runs on scaled seconds through `Playhead`, multiplied by a speed scale of 0 or more.
- **Events:** a frame's events fire when the frame is entered, over (previous, now]. The first advance after a start includes the start. `Looped` fires at each wrap, and `Finished` at a once clip's end. Only the destination clip fires events.
- **Switching:** `play` switches `Immediate`, `Sync` (normalized time) or `AtEnd` (the end of the current pass), and drops the queue. `queue` plays after the pass before it, without using its switch. `offset` is 0 to 1 of the destination's pass.
- **Weight:** goes from 0 to 1 over the duration from the switch. An interruption restarts it from 0.
- **Tracks:** one. The data state graph comes later.
- **Details** (Decided Nov 9, "Track G wave 1, the builders' questions": the builder's details accepted): ping-pong loops with its end frames once a turn; sync and offset are in normalized time, the offset 0 to 1, durations in seconds; `queue` doesn't use its transition's switch; seeking into the middle of a frame doesn't fire that frame's events; at-end from a loop fires `Looped` but not the next pass's first frame; the module is `engine_core::animation`.
- **Tests:** `tests/animation.rs` and `tests/animation_transitions.rs`.
