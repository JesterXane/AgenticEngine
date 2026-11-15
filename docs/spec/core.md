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
- **Transcendentals:** `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `exp`, `exp2`, `expm1`, `ln`, `log2`, `log10`, `pow` and `cbrt` wrap the `libm` crate, pinned at `=0.2.16`; a version bump is a golden change. `sqrt` is std's, which is correctly rounded.
- **Fast approximations:** `fast_cos_sin` and `fast_atan2` port Box2D v3's approximations (MIT). Tested error bounds: 1.62e-3, and 2.77e-5 rad.
- **Why:** measured here, std's own transcendentals differ between native and Wasm, so `clippy.toml` bans them in every crate, which keeps replays and goldens stable across machines, architectures and compiler upgrades. Web and native no longer have to match each other (`DECISIONS.md`, "Web and native no longer have to match"), but this rule stays. `xtask`'s `lint_ban` test proves every listed path fires, because clippy silently ignores a path that doesn't resolve.
- **Tests:** `tests/math_functions.rs`: libm-exact, error bounds, and 17 golden hashes. `cbrt` (added Nov 10 for track G's OKLab, `DECISIONS.md`, "Track G wave 2, M15 the asset pipeline", Q25) has its own two tests: libm-exact and exact on small whole cubes, and a golden hash recorded from the native build. The WebAssembly run of that hash was made on 2026-11-12 with the file's other tests, and matches. `expm1` (added Nov 11 for track G's M9, whose linear drag needs `(1 - e^(-x)) / x`; `DECISIONS.md`, "Track G wave 2: M2, M5, M6 rest, M7, M9 and M13", M9-Q4 C) has two tests written the same way: libm-exact and accurate near zero, and a golden hash. Both first ran on 2026-11-12 (`DECISIONS.md`, 2026-11-12, "Track G, integration and the modules' first test runs"); the golden, `0x9a64ce921ff38411`, was recorded natively then and matches on Wasm. The whole file, 12 tests, passed natively and on WebAssembly in Node. `clippy.toml`'s ban on std's `exp_m1` now names the wrapper.

## Gameplay hash (`hash`)

**Decided** (Oct 30):
- **`mix`:** SplitMix64's finalizer (public domain, Vigna).
- **Combining inputs:** `pack(x, y)` puts x low and y high. `hash1`, `hash2` and `hash3` nest inputs around the mixed seed, in JCGT 2020's form `mix(input + mix(rest))`.
- **Helpers:** `to_u32` takes the high bits; `to_unit_f64` takes the top 53 bits × 2^-53.
- **Zero:** all-zero inputs with seed 0 hash to 0. `mix` is a bijection, so this is one output like any other.
- **Tests:** `tests/hash.rs`.

## JSON (`json`)

**Decided** (Nov 10): `DECISIONS.md`, "Track G resumes after the ECS merge" (Shared JSON). The general half of the ECS's JSON module moved here unchanged, so the asset pipeline and the ECS read JSON with one parser and no serde.
- **`Json`:** `Null`, `Bool`, `Number`, `Str`, `Array` and `Object`. A number keeps its text, so integers stay exact and a value writes back as it was read. An object keeps its members in written order, repeated keys included.
- **Reading:** `parse(text)` takes exactly one value surrounded by whitespace. Arrays and objects may nest 128 deep (129 levels counting the outermost).
- **Errors:** `SyntaxError { line, column, message }`, both counted from 1, the column in characters.
- **Access:** `get(key)` (the first member with that key), `as_str`, `as_u64` (a number or a decimal string), `as_bool`, `as_array`, `as_object`, and `kind()` for error text.
- **Writing:** `to_text()` is compact. `quote(text)` and `write_str(out, text)` write a JSON string, escaping `"`, `\`, newline, return, tab and the other characters below U+0020.
- **In the ECS:** `engine_ecs::json` re-exports `Json` and `quote`. Its own `parse` wraps this one and returns its `JsonError`, so the ECS's callers didn't change.
- **My details within the owner's choice:** the split of the error type (`SyntaxError` here; `JsonError::Syntax` stays in the ECS because its other variant holds a reflection error), and `write_str` becoming public.
- **Known gap, not fixed by the move:** `\u` takes any four characters Rust's `u32::from_str_radix` accepts, so `\u+041` reads as `A`. JSON's grammar gives four hex digits there (RFC 8259, section 7; not opened for this change, so not confirmed).
- **Tests:** `tests/json.rs`. Run natively on Nov 10, at the owner's word: 16 pass, after one fix to the test file itself, where two escaped character codes had been saved as the characters they stand for. The ECS's `tests/json.rs` still covers the re-exported reader; it and the agent API's tests are owed a rerun after the move.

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

## World and scheduler (removed)

**Removed Nov 10** (ECS Phase 6, `DECISIONS.md`, "ECS Phase 6, the engine port"). The fat-struct `World<E>`, its `Handle`, and the `Schedule` of `fn(&mut S, &I)` systems are deleted. Games use the ECS (`engine-ecs`, `docs/spec/ecs.md`) and its `Phases`, the renderer names its nodes with `engine_render::scene::NodeId`, and `cargo xtask check` fails on any source that names `engine_core::world` or `engine_core::schedule` again.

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

## Trauma shake (`shake`)

`DECISIONS.md`, "3c step 1, the clocks and shake"; after Squirrel Eiserloh's GDC 2016 talk "Juicing Your Cameras With Math" (from memory, not confirmed against the talk).

- **`Shake::new(settings, seed)`:** trauma 0 at time 0. `ShakeSettings { max_offset, max_roll, frequency, decay, scale }`, every field finite and 0 or more (`check()`). The defaults (12 units, 0.08 rad, 15 cells a second, decay 1 a second, scale 1) are my judgment.
- **Trauma:** `add_trauma(amount)` adds, clamped at 1. `advance(real_dt)` takes real seconds, so a hit-stop still shudders, and lowers trauma by `decay` a second to 0.
- **`sample()`:** `ShakeSample { offset, roll }`. With `amount() = scale × trauma²`, the offset is `max_offset × amount × noise` and the roll `max_roll × amount × noise`, one smooth noise channel each, from its own seed, at `time × frequency`. `ShakeSample::NONE` when the amount is 0.
- **`value_noise(t, seed)`:** -1 to 1, hashed values at whole `t` joined by Perlin's quintic fade.
- **Use:** `View::from_camera(&camera).shaken(shake.sample())` in engine-render adds the offset to the center (as the camera's `offset` would) and the roll to the rotation.
- Implements `StateHash`.

Tests: `tests/shake.rs`.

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
- **`Vec3`** (f64, public `x`, `y` and `z`; **Decided** Nov 9, `DECISIONS.md`, "Track G wave 2: M2, M5, M6 rest, M7, M9 and M13", M9-Q2 A; built Nov 11 as M9's step 0). It follows `Vec2`'s rules: the same operators, `dot`, `length_squared`, `length` and `normalized_or_zero`, plus a right-handed `cross`, `from_plane(Vec2, z)` and `xy()`, and conversion to and from `(f64, f64, f64)`. Its `StateHash` is x, then y, then z. The type names no axis as "up"; engine-physics uses x and y for M8's plane and z for height.
    - Mine, not asked: `cross`, `from_plane` and `xy` (the design asked only for "a new `Vec3` under `Vec2`'s rules").
- **Tests:** `tests/vec.rs`. Std's trig is banned by `clippy.toml` here as everywhere. The `Vec3` tests were written first and first ran on 2026-11-12: 16 passed natively and on WebAssembly in Node.

## First-person helpers (`first_person`, track G M5)

**Decided** (Nov 9): `DECISIONS.md`, "Track G wave 2: M2, M5, M6 rest, M7, M9 and M13" (M5-Q1 A: the eye pose, projection and helpers, the game doing the walking; M5-Q8: N direction views, the count the game's). Design: `docs/design/g-controls-fpview.md`, M5. The drawing side is `engine-render`'s `first_person` (`docs/spec/render.md`, "First-person view"). The tests were written first and first ran on 2026-11-12 (natively and on WebAssembly in Node: 21 passed once the walk-and-look golden was recorded).

- **Axes:** the floor plan's x right, y forward (the render's depth) and z up (the render's y points down, so up is its −y), as engine-physics uses them. A heading or yaw of 0 points along +y; positive turns toward +x, clockwise seen from above.
- **Direction views** (step 3): `direction_view(heading, view_yaw, count, mirror)` is `direction_view_at(heading − view_yaw − π, count, mirror)`, a `DirectionView { index, mirrored }`. View 0 faces the eye and the views go round clockwise in even steps, each covering the angles nearest it; an angle on an edge goes to the next view clockwise. With `mirror`, views past `count / 2` are drawn as `count − i` flipped; with one view, it flips when the node faces the other way across the screen (past a half turn). No views, or an angle that isn't finite, is view 0 as painted. The eye's yaw decides, not the bearing to the node, since plane-aligned billboards all face the view plane.
- **Mine, not asked (step 3):** view 0 facing the eye and the clockwise order; edges going to the next view clockwise; one view's mirroring by side, its painted view facing the way a quarter turn clockwise does (screen left); flipping drawn by the game (a negative x scale on the node, as the test does).
- **The eye pose** (step 4, M5-Q1 A, Q6 B): `EyePose { position: Vec3, yaw, pitch, fov }` (`EyePose::new(position)`: level, looking along +y, `DEFAULT_FOV`), on the floor plan's axes; z is the eye's height, set by the game each step. The game moves it (with M8's collision); nothing here walks. `check`: position and yaw finite, pitch inside a quarter turn, field of view above 0 and below a half turn. `forward()` is `(sin yaw, cos yaw)`, `right()` is forward × up, `(cos yaw, −sin yaw)` (M9's hit cards take that forward and right, x right, y forward, z up: the same axes), and `aim()` is the middle of the screen's ray, `(forward, tan pitch)`, one unit along the floor. `StateHash`: position, yaw, pitch, then field of view. `floor_to_render` and `render_to_floor` swap between these axes and the render's (`(x, −z, y)` and back).
- **Constants** (M5-Q5 B, Q11): `DEFAULT_FOV` 50°, `MIN_FOV` 40° and `MAX_FOV` 70° (the player setting's range, which the game passes in, saves and holds to), `DEFAULT_PITCH_LIMIT` 20°.
- **Look** (step 4, M5-Q1 A, Q2 B): `Look { mouse, stick, invert_y, yaw_limits, pitch_limit }` (`Look::new(mouse, stick)`: not inverted, any yaw, ±20°; `check`: rates finite, pitch limit 0 to below a quarter turn, yaw limits finite and in order). `apply(&mut pose, delta, stick, dt)` turns by `delta` (`InputFrame::delta`, logical pixels, y down) times `mouse` plus `stick` (y up negative, as the engine's sticks are) times `stick` times `dt`: right turns right and up looks up, unless `invert_y`. The pitch is held within the limit; the yaw inside `yaw_limits`, or without them wrapped into (−π, π]. Input that isn't finite leaves the pose alone.
- **Mine, not asked (step 4):** the pose on the floor plan's axes (as engine-physics uses them) rather than the render's; one `Look` for mouse, drag and stick, with one sensitivity for the mouse and drag deltas; the yaw wrapped when unlimited; non-finite input ignored as a whole; no default sensitivities (the game always passes them); the field of view's range as constants for the game's setting, not enforced by `check`.

Tests: `tests/first_person.rs` (view 0 facing the eye, before and after both turn; the views going round; each view's span and wrapping; edges; mirroring with eight and four views; one view's mirroring; no views and bad angles; step 4: the decided defaults; forward and right, right as forward × up; the aim; the axes' swap; the pose's and the look's checks; mouse and stick turning, inverted; the pitch limit; the yaw arc and wrapping; bad input; the pose's hash; a 600-step walk-and-look golden, `POSE_GOLDEN` = `0xf89f3c0999a54d02`, recorded natively on 2026-11-12 and matching on Wasm, and the same twice). In `engine-render`, `tests/first_person.rs` has a four-view flipbook picked by heading, mirrored on the far side, and the pose's view, rays and projection.

## Aim assist (`aim_assist`, track G M10)

**Decided** (Nov 12): `DECISIONS.md`, 2026-11-12, "Track G, M10 aim assist". Design: `docs/design/g-aim-assist.md`, whose proposed steps these are. Split by job (M10-Q1 B): the look side (the choice, slowdown, magnetism, lock-on) is here, beside `Look` and `EyePose`; shot bending is `engine-physics`' `aim_bend` (`docs/spec/physics.md`, "M10: shot bending"). `Look::apply` and `EyePose` are unchanged. The tests were written first and first ran on 2026-11-12, natively and on WebAssembly in Node: `aim_assist.rs` 22 passed after one fix to the test (its window check assumed the forward distance where the spec and code use the target's own distance), `aim_look.rs` 26 passed.

### Step 1: candidates and the choice (M10-Q3 A, Q4 C, Q8 b)

- **`AimCandidate<K> { key, point, radius, velocity, priority, visible }`**, passed by the game each step (`AimCandidate::new(key, point, radius)`: still, priority 0, visible). `point` is where assist aims (an animal's card anchor plus a height the game sets); `radius` the target's own size; `velocity` in units per second; `visible` filled by the caller (step 2's `mark_hidden` in `engine-physics`). Only what the game passes can be chosen.
- **`AimWindow { margin, min_angle, range, fade, sticky, tie }`**, one per kind of weapon. The window's half angle is `max(min_angle, atan2(radius + margin, distance))`, its inner edge `atan2(radius, distance)`: a fixed size in the world, never under the floor (Q4 C). Full strength to `range`, fading in a straight line to nothing at `range + fade` (`fade` 0 ends it at the range, which is still in). `tie` is the tie band in radians (below). `check`: all finite and not negative, the floor under a quarter turn.
- **`choose_target(&pose, &candidates, &window, &mut state) -> Option<AimTarget<K>>`**: of the visible candidates strictly inside their windows and ranges, the one at the smallest angle from `EyePose::aim()`; the current target counts as `sticky` radians nearer. Every candidate scoring within `tie` of the smallest score counts as tied, and of those the higher priority wins, then the smaller score, then the smaller key, whatever order the candidates come in; a band of 0 ties only equal scores (the owner's answer 2, `DECISIONS.md`, 2026-11-12, "Track G, M10 aim assist as built"). A candidate at the eye is never chosen.
- **`AimTarget<K>`** is what the game may show (Q10 B): `key`, `point`, `velocity`, `distance`, `angle`, `offset` (the yaw and pitch turn that would centre it, yaw the short way round), `inner`, `outer`, `closeness` (1 inside the inner edge, 0 at the outer, straight between in angle), `reach` (the range fade), `held`; `weight()` is `closeness × reach`.
- **`AssistState<K> { target, held, last_class }`** (Q8 b), kept and hashed by the game: the current target, how many steps before this one it has been held (saturating), and the class of the most recent look input that steered (for shot bending, Q6 B). `StateHash`: whether there is a target, the key if so, `held`, then `last_class`. `choose_target` sets `target` and `held` and clears them when nothing is chosen; it leaves `last_class` alone.
- **`AssistClass`**: `None`, `Pad`, `Touch`, `Mouse` (Q6 B and the mouse answer), hashed as one byte 0 to 3.

Mine, not asked (step 1):
- The window's edge is strict (exactly on it is out) and the range's end is in; the ramp and the fade are straight lines in angle and in distance.
- Stickiness is a bonus in radians on the current target's angle; the tie band measured from the smallest score (so the tied set does not depend on order), and within it priority before angle.
- The offset is measured from the eye's position to the point, the pitch as an elevation angle (which `EyePose::aim()`'s `tan pitch` rise matches).
- A hidden or out-of-range current target is let go at once.
- `AssistClass::Mouse` as its own class: the owner's mouse answer needs a class that can be off by default.

Tests: `tests/aim_assist.rs` (step 1: the new candidate; dead ahead at full closeness; the window's edges and ramp; shrinking with distance and its floor; the range fade; the smallest angle; ties by priority then key; hidden ones; at the eye or behind; no candidates clears the state; order doesn't matter, 200 seeded cases; stickiness holds and lets go; `held`; the offset, across the half turn; the state's hash; the window's check; the tie band: priority wins inside it, the smaller angle outside it, the smaller angle then the key at equal priority, a band of 0 ties only exact angles, order still doesn't matter with a band, and its check).

### Step 3: slowdown (M10-Q4, Q6 B)

- **`LookSource { class, delta, stick, moving }`**: one source's look input for the step, in `Look::apply`'s units, before the sources are added (`LookSource::delta(class, delta)`, `LookSource::stick(class, stick)`). `moving` says the same device's move input is non-zero. `steering()`: any look input, or moving.
- **`ClassTuning { slowdown, away, magnetism, pull, bending }`**: the game's tuned strength of each kind for one class (Q2: each kind its own strength, 0 off); `ClassTuning::OFF` is all zero.
- **`slow(&look, source, dt, target, &tuning, strength) -> LookSource`**: near the target the source's input is scaled by `1 − slowdown × strength × weight × let-go`, capped at a full stop. `weight` is the target's closeness times its reach, so it eases in across the window (Q4 b). The let-go is 1 while the input's turn (worked out as `Look::apply` does, inversion included) points toward or across the target, falling in a straight line in the cosine to `away` when it points straight away (Q4 b). Only pads are slowed; touch, the mouse and `None` never are (Q6: touch gets no slowdown; the mouse with its assist on gets what touch gets, answer 1, `DECISIONS.md`, 2026-11-12, "Track G, M10 aim assist as built").
- **Bit for bit:** with no target, strength 0, slowdown 0, a still input, or a class without slowdown, the source comes back exactly as given.

Mine, not asked (step 3): the let-go's straight line in the cosine of the angle between the input's turn and the offset; slowdown scaling the source's own units (so `Look::apply` is unchanged).

Tests: `tests/aim_look.rs` (step 3: the sources; `OFF`; no target untouched; the full slowdown on the target, for a stick and a delta; easing in by closeness, strength and reach; letting go away, across and between; inversion; strength 0, `None`, touch, the mouse off and on, and no slowdown untouched bit for bit; a still input).

### Step 4: magnetism and the assisted look (M10-Q2, Q4 b, Q6 B, Q8)

- **`AssistStrength { pad, touch, mouse }`**: the player's 0-to-1 strength per class (Q7 B); `new(pad, touch)` leaves the mouse at 0, off (the mouse answer); `of(class)`, `None` always 0.
- **`AssistSettings { pad, touch, mouse, strength, ramp_in }`**: the game's `ClassTuning` per class, the player's strengths, and a ramp-in over `ramp_in` steps after a target is chosen (Q8 b's "how long it is held"): the strength is multiplied by `min(1, (held + 1) / ramp_in)`, 0 meaning at once. `AssistSettings::OFF`; `tuning(class)` (`None` is `ClassTuning::OFF`); `strength_for(class, held)`.
- **`magnetism(&pose, &target, input, &tuning, strength, dt) -> Vec2`**: a turn in radians (x yaw, y pitch). Adhesion: `magnetism` times the target's own turn across the view this step (the headings to `point` and to `point − velocity × dt`, from the eye). Pull: `min(1, pull × dt)` of the offset. Both are scaled by `strength` and the target's weight. Each component toward the target is held so that, with the input's own turn, the view never passes it; a component away from it (following its motion) is left alone.
- **`assist_look(&look, &mut pose, &sources, dt, target, &settings, &mut state) -> Vec2`**: each source is slowed by its class (step 3); the sources' deltas and sticks are added in the order given; while any source steers (look input, or `moving`, Q4 b), magnetism is worked out by the class of the steering source turning most, and added to the summed input in the look's own units (stick if the look has a stick rate, else delta, inversion undone); then the unchanged `Look::apply` turns the pose, so the yaw and pitch limits still hold. That class becomes `state.last_class`, kept when nothing steers. It returns the turn magnetism added, for a debug overlay.
- **Bit for bit:** with every strength or tuning 0, with sources of class `None`, or the mouse with its assist off, the pose is exactly what `Look::apply` gives the sources' sums, and the turn added is zero. With nothing steering, the view never moves by itself.

Mine, not asked (step 4): adhesion measured from the eye's position this step (the eye's own movement is not taken out); the pull as a share of the offset per second; "never past" held against the target's offset now, not where it will be; one class's magnetism per step (the source turning most, the first of equals), not a sum over sources (kept by the owner, answer 4, `DECISIONS.md`, 2026-11-12, "Track G, M10 aim assist as built"); magnetism added in stick units so `Look::apply` is reused for the limits; the ramp-in in a straight line over steps, applied to every kind.

Tests: `tests/aim_look.rs` (step 4: the strengths' and settings' defaults, the mouse off; the pull toward a still target, never past it, with and past the input; following a moving target; no input, no turn; moving counts as steering; assist off, strength 0, `None` and the mouse off match no assist bit for bit, inverted and limited looks, two starting poses; the last class; the ramp-in; tracking a crossing deer better than without; the limits hold; magnetism through an inverted look and a delta-only look).

### Step 7: settings, classes and lock-on (M10-Q2 D, Q6, Q7 B, the mouse answer)

- **The player's choices** are `AssistStrength { pad, touch, mouse, lock_on }`: a 0-to-1 strength each for pad and touch (Q7 B), the mouse at 0 unless the player turns it on (the mouse answer, which widens the Nov 9 "none on mouse"; off by default; turned on, the mouse gets what touch gets, magnetism and bending without slowdown, answer 1 of "Track G, M10 aim assist as built"), and lock-on, off by default. harvest-1621's menu words (Off, Gentle, Strong) are the game's, mapped onto these numbers (Q7: "harvest-1621's menu offers Off, Gentle and Strong"); the engine has no preset type.
- **Lock-on** (Q2: "lock-on (snap) only as an accessibility option"): with `lock_on` set and `AssistSettings::lock_rate` above 0, `assist_look` turns the view straight toward the chosen target at up to `lock_rate` radians per second, with or without input, never past it, in place of magnetism. The rate cap follows The Finals' cap on snapping (design [A10]). The game gates it (for example only while an aim button is held) by the target it passes, and does tap-to-aim (Q6's recommendation, inside lock-on) by passing the tapped candidate as the target.
- **`AssistSettings::bend_cone(class, weapon, &target)`**: the weapon's bend cone times the class's `bending`, the player's strength (with the ramp-in) and the target's range fade; `None` and the mouse off give 0. The class passed is `AssistState::last_class` (Q6 B: bending uses the class of the most recent steering input). The result goes to `engine-physics`' `bend_shot`.
- **`AssistSettings::check`**: each class's slowdown, away, magnetism and bending 0 to 1, pull finite and not negative; strengths 0 to 1; the lock rate finite and not negative.

Lock-on as built (for every class, the mouse and `None` included; adding to the input; in place of magnetism; gated by the target the game passes) was kept by the owner (answer 3, `DECISIONS.md`, 2026-11-12, "Track G, M10 aim assist as built"). Mine, not asked (step 7): the bend cone is not narrowed by closeness (the cone is already the window bending works in), but is by the range fade and the ramp-in; no preset type in the engine.

Tests: `tests/aim_look.rs` (step 7: lock-on off by default, a still view stays still; lock-on turns onto a target at the capped rate, straight and never past, and ends on it; it needs a target and a rate; it takes the place of magnetism and keeps the input, slowed; the bend cone's product, closeness not counting, `None` and the mouse off 0, the mouse on, the ramp-in; the settings' checks). The class `None` and the mouse off matching no assist bit for bit is step 4's test.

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

## Transforms (`transform`, 3c-A step 2a)

`Transform` (translation, rotation, scale) and `Affine` (`then_local`, `apply`), moved here from `engine-render` so skeletons share them (`DECISIONS.md`, track G "M6 rest", Q16 A). Their rules are in `docs/spec/render.md`, "Transforms". Tests: `engine/core/tests/transform.rs` (composition, the short way round), run Nov 12 at 3c-A's gate (passing).

**A flip turns over at once** (2026-11-15, `DECISIONS.md`, "Track G, the animals' jitter"): in `Transform::lerp`, a scale whose sign changes between the two transforms (each axis on its own) takes the second's at once, for any `t` above 0, instead of blending through 0, which drew a card turned over between two steps edge on in the frames between (harvest-1621's motion log). Translation and rotation still blend, and a scale of 0 at either end still blends, so a node can still grow in. This is the default, not a setting: it changes only blends across a sign change. Bone-clip blends and IK mixes (`Transform::lerp` too) of a mirrored and an unmirrored pose now snap the same way. Mine, not asked: at once, rather than at the half-way point, as harvest-1621's workaround did it (its card "turns over at once, from where it stood"; the owner confirmed the game's fixes). Tests (written before the code): `a_scale_that_changes_sign_turns_over_at_once` and `a_scale_that_keeps_its_sign_or_starts_from_nothing_still_blends`. Ran 2026-11-15 natively: `transform.rs` 4, `bone_clip.rs`, `ik.rs` and `scene.rs`, all passed. `transform.rs` gained the WebAssembly test attribute in this change and ran there too: 4 passed (before, it ran no tests on WebAssembly; `bone_clip.rs` and `ik.rs` still don't). No replay golden blends a flip; the render crate's tests (not run here) were searched for negative scales: `batch.rs` draws them at a frame alpha of 1, and `first_person.rs` and bar-test teleport their mirrored nodes, so none blends across a flip.

## Skeletons (`skeleton`, 3c-A step 2b)

`DECISIONS.md`, track G "M6 rest" (the pose lives in the simulation; rigs are Rust values); design `docs/design/g-animation-particles.md`, M6.9.

- **`Skeleton::new(bones)`** checks a list of `Bone { name, parent, setup, length }`: each parent before its child, names unique, setups finite, lengths at least 0. `bone(name)` finds one; `chain(i)` is a bone and its ancestors, nearest first.
- **`Pose { local }`:** each bone's local transform in the skeleton's order (`setup_pose()`; `check_pose` wants one finite transform a bone); `StateHash` hashes them in order.
- **`world(pose, root)`:** each bone's world transform, its parent's (the root's for a root bone) then its own local one (`Affine::then_local`), parents first, so it equals the scene's composition of the same nodes. `end(world, i)` is where a bone ends: its length along its x axis.
- `Affine` and `Transform` gain `StateHash` (their numbers in order).
- Tests (`engine/core/tests/skeleton.rs`, run Nov 12 at 3c-A's gate, passing): the checks, composition against `then_local` chains, the pose hash, and a 600-step replay hashing the same twice.

## Bone clips (`bone_clip`, 3c-A step 2c)

`DECISIONS.md`, track G "M6 rest" (clips key rotation, translation and scale per bone; one track blended by the player's weight); design M6-Q18.

- **`BoneClip { tracks }`**, each `BoneTrack { bone, rotation, translation, scale }` an optional `Track` a channel (`check(skeleton)`: bones in range, one track a bone). `pose_at(skeleton, time)` is the setup pose with each keyed channel sampled (the tracks' eases as the timeline's).
- **Timing and events** come from the flipbook `Clip` sharing the bone clip's `ClipId` (its mode, frames as event carriers), played by the existing `Player`: events fire from the destination only. `Clip::pass_time` and `Player::pass_time` give the time within the running pass (held at a once clip's end, wrapped for a loop).
- **`animate(skeleton, clips, bone_clips, player, left)`:** the playing clip's pose at the pass time, blended from `left` (the pose at the switch, which the game keeps) by `player.weight()`, through **`blend(from, to, weight)`**: `Transform::lerp` a bone, translation and scale linearly and rotation the short way, exactly `from` at 0 and `to` at 1.
- **My details:** bone clips are for once and loop clips (ping-pong and reverse sample their pass time as it runs, unmirrored); key values between keys interpolate as written (rotation keys are not wrapped), only blends turn the short way; slot keys (attachments, tint, alpha) come with slots in step 3.
- Tests (`engine/core/tests/bone_clip.rs`, run Nov 12 at 3c-A's gate, passing): checks, sampling with each ease, blends at 0, 0.5 and 1 and across ±π, the player driving the pose with only the destination firing, and a 600-step replay.

## Slots (`slots`, 3c-A step 3b)

`DECISIONS.md`, track G "M6 rest" (clips key attachments, tint and alpha; attachments plus skins) and "3c-A step 3, slot draw order"; design M6-Q18 B and M6-Q20 B.

- **`Slot { name, bone, setup, color }`** (`Slot::new`; `check_slots`: bones in range, names unique, colours finite and at least 0): shows one named attachment at a time (or none), tinted by its colour (red, green, blue and alpha multipliers). Names are placeholders a skin resolves (in `engine-render`). The list's order is the draw order, back to front.
- **`SlotPose { slots }`** of `SlotState { attachment, color }` (`setup_slots`; `StateHash`).
- **`SlotClip { tracks }`** of `SlotTrack { slot, attachment, color, alpha }`: attachment keys `(time, name)` held from each key to the next (in time order), red, green and blue tracks, an alpha track; unkeyed channels keep the setup's (`check`: slots in range, one track a slot). `pose_at(slots, time)`.
- **`blend_slots(from, to, weight)`:** colours mixed linearly; the destination's attachment from the switch (weight above 0), as flipbooks do (my detail); exactly `from` at 0 and `to` at 1. **`animate_slots(slots, clips, slot_clips, player, left)`** as `animate` does for bones.
- Tests (`engine/core/tests/slots.rs`, run Nov 12 at 3c-A's gate, passing): checks, stepped attachments and eased colour, blends, and the player driving slots.

## IK (`ik`, 3c-A step 4)

`DECISIONS.md`, track G "M6 rest" (aim and two-bone first, then FABRIK and CCD, with bend direction, mix and angle limits, on exactly rounded ops); design M6-Q21 to Q23.

- **`solve(skeleton, pose, root, constraints)`** runs the constraints in the order given, each against the world pose the ones before it left. Joint positions use `+ − × ÷` and `sqrt` only; angles come at the end through `math::atan2`. A constraint's `mix` (0 to 1) blends its result into the pose's local rotations the short way round (`Transform::lerp`); 0 leaves the pose bit for bit.
- **`Aim { bone, target, mix }`** (step 4a) points a bone's x axis at a world target.
- **`TwoBone { upper, lower, target, bend, mix }`** (step 4a) puts the end of `lower` (a child of `upper`) on the target. The elbow is where circles of the two reaches meet, on the `Bend::Positive` or `Bend::Negative` side of the line to the target (positive: the side a clockwise quarter turn of the line's direction points to). Out of reach, or folded past the shorter bone, both bones point straight at the target (Meat Grinder's `reachArm` rule).
- **`Fabrik(Chain { bones, target, mix, tolerance, iterations, limits })`** (step 4b; Aristidou and Lasenby's FABRIK): `bones` from the root out, each a child of the one before; the tip (the last bone's end) is drawn to the target by backward passes from the target and forward passes from the root, until within `tolerance` or after `iterations` passes. Out of reach, the chain lies straight on the line to the target (the paper's rule). Each `limits` entry bounds its bone's rotation from its parent's x axis (min to max radians): the forward pass keeps each segment inside its arc, the arc's ends turned once through the engine's `cos` and `sin` and directions compared by cross products, so the iterations use `+ − × ÷` and `sqrt` only (my detail). At the end each bone is turned, root first, to its segment (`atan2`), mixed in by `mix`. Segment lengths and the root never change.
- **`Ccd(Chain)`** (step 4c): the same chain, limits, tolerance and cap. Each pass turns about every joint from the last back to the root so the tip lines up with the target, each turn's cosine and sine from the dot and cross of the two directions over their lengths; a joint's limit then turns its segment back inside its arc (the later segments turn with it, so their joints keep their angles). Bones are turned to their segments at the end and mixed in, as FABRIK's.
- **`pose_now(skeleton, clips, bone_clips, player, left, constraints, root)`** (step 4d) gives the pose a rig shows now and its world transforms, which is what gameplay reads (a muzzle, a hand). It runs the playing clip's pose blended from `left` (`bone_clip::animate`), then the constraints in order (`solve`), then the world pose under `root`. Syncing that pose into the rig (`engine-render`'s `rig::sync`) draws attachments where the world pose puts them.
- **My details:** bones have uniform positive scale and no shear (a flip mirrors the bend); the bend is in world terms; a forearm whose origin isn't on its upper bone's x axis is allowed for.
- Tests (`engine/core/tests/ik.rs`, run Nov 12 at 3c-A's gate, passing): reachable targets met within 1e-9 with the joint kept, out of reach pointing straight, the bend's side, mix 0 bit for bit and 0.5 halfway, aim under a turned parent, constraints in order reproducing themselves; FABRIK meeting a reachable target with lengths and root kept, stretching straight out of reach, and keeping its joint limits; FABRIK and CCD both reaching a set of reachable targets; CCD keeping its limits and leaving the chain alone with no passes; a musket aimed while walking pointing at its target on all 600 steps and replaying bit for bit. In `engine-render`'s `tests/rig.rs`, the drawn muzzle sits where the world pose puts it.

## Secondary motion (`secondary`, Nov 15)

`DECISIONS.md`, 2026-11-15, "the wanderer rebuilt as a rigged body with simulated clothing": springy bone chains for cloth, hoods, capes, hair, tails and hanging things, run after the clip and IK each fixed step.

- **`Chain::new(skeleton, bones, tip, Settings)`**: bones each a child of the one before, a tip in the last bone's frame; `with_colliders` adds circles on bones the points are kept out of.
- **`Chain::step(skeleton, pose, root, dt, wind)`**: Verlet points at each joint after the first and the tip: carried motion less `damping`, gravity and `wind` × the wind setting, a `stiffness` pull toward the animated joints; `iterations` passes restoring the animated segment lengths from the pinned root and pushing points out of colliders; then each bone turned toward its next point in its parent's frame (so a mirrored rig moves the same in the world), within `limit` of its animated rotation.
- **`Chain::reset`** starts it at rest on the next pose, for a cut.
- `Settings::default()` is cloth: stiffness 0.08, damping 0.12, gravity 2000 down, wind 1, 4 passes, within a right angle.

## The beat grid (3d step 3, Nov 12)

`engine/core/src/beat_grid.rs`; `DECISIONS.md`, "3d's remaining parts, the design questions" (Q4: beats predicted from the grid); checklist trait 30.

- **Why in the simulation:** gameplay that reacts to music must replay, so the simulation never waits on the audio thread for beats; it computes them from the piece's tempo and when its music started, in simulation seconds. The audio thread follows the same grid: the music director (`engine-audio`, `Director`) starts the music its conductor's lead (0.1 s by default) after the step that asked, so a game makes its grid with `start` = that step's time + the lead. They disagree only if the audio underruns, which the audio report counts.
- **`BeatGrid { bpm, beats_per_bar, start }`** (`BeatGrid::new` refuses a tempo or start that isn't finite, a tempo of 0 or less and an empty bar). Beat `n` is at `start + n · 60 / bpm`, computed afresh each time so nothing accumulates. `beat(n)` gives a `Beat { index, bar, in_bar, at }`.
- **`in_step(step, dt)`** yields the beats in `[step·dt, (step+1)·dt)`, so every beat falls in exactly one step; `between(from, to)` does the same for any span; `nearest(t)` gives the nearest beat and how early (negative) or late `t` is, for judging an input against the music (a tie goes to the earlier beat).
- **Across section changes** the grid holds when changes land on a beat, bar or section end and sections start on beats; a change landing "now", or an entry off the grid, shifts the music against it, and the game then starts a new grid at the landing.
- **Tests:** `engine/core/tests/beat_grid.rs` (written, not run): refusing bad grids, bars and downbeats, every beat in exactly one step over two minutes at 128 bpm and 60 Hz, a beat on a step's edge, `nearest`, and a toy simulation whose downbeat events are the same on every run (trait 30).
