# Track G, wave 3: aim assist (M10): design questions

**Status: Open.** Written Nov 12, 2026, for the owner to answer before M10 is built (`CLAUDE.md` rule 2). The module comes from `docs/design/game-modules-plan.md` (Decided Nov 9), wave 3: "M10 Aim assist (needs M5 and M9)". Nothing here is decided until the owner answers and the answer is recorded in `DECISIONS.md`.

How to read it:
- File citations are `path:line` on `phase-1-rust` at commit 32a5285. Other sessions edit some of these files, so line numbers can drift.
- A fact about another game or a guideline cites a page in the Sources list as [A*n*]. "Not confirmed" means I couldn't open a page that says it. Several sources are fan wikis or press write-ups, not the developers; the table says which.
- "My judgment", "my recommendation" and "my derivation" are mine. None of them is a decision.
- **Fixed** (plan, M10; brief Q25; harvest-1621 `DECISIONS.md`, 2026-11-09, "Hunt view"): "gentle aim assist on pad and touch", none on mouse. harvest-1621's `SPEC.md` says it the same way: "Aim assist: gentle, on gamepad and touch only."
- **Still open in the plan:** M10's home, engine or game ("Open under the boundary test"), and "slow-down, magnetism, or both; strength from settings".
- The motivating game is harvest-1621 (`SPEC.md` there): a cozy first-person hunt in a 2.5D diorama, with turkey, deer, ducks and geese; colonist guns (matchlock musket, fowling piece, snaphance) and the Wampanoag bow. "The audience is families and kids." On a hit "a cartoon puff turns the animal into an ingredient". There are no time, bag or ammunition limits. It ships on the web and phone browsers, played with mouse and keyboard, pad, or touch. Wind is in, shifts, is shown to the player, and "a wind shift moves an arrow already in flight" (harvest-1621 `DECISIONS.md`, 2026-11-10 and 2026-11-11).
- The boundary test (plan, approved Nov 9): another game, such as the metroidvania, could use the module unchanged, with only its settings passed in.

---

## 1. What exists today

| Area | What the code does | Where |
| --- | --- | --- |
| The eye | `EyePose { position, yaw, pitch, fov }`, hashed. Floor-plan axes: x right, y forward, z up; yaw 0 looks along +y and positive turns right; pitch positive looks up. `forward()`, `right()`, and `aim()`, the ray through the screen's middle: forward on the floor, rising `tan pitch` per unit. | `engine/core/src/first_person.rs:98-170` |
| Look | `Look { mouse, stick, invert_y, yaw_limits, pitch_limit }`. `Look::apply(pose, delta, stick, dt)` adds `delta · mouse + stick · stick · dt`, then holds yaw and pitch inside their limits. It takes one delta and one stick: whatever sources fed them are already summed. `Look` is a setting and isn't hashed. | `engine/core/src/first_person.rs:172-248` |
| The look's replay golden | A scripted walk and look, `POSE_GOLDEN`, is still 0: written, not yet recorded (M5's tests are written and not run). | `engine/core/tests/first_person.rs:378-385` |
| Projection and screen rays | `view_from_pose` turns a pose into a `View`. `View::project(point, viewport)` gives the screen point and view depth; `View::ray(screen, viewport)` is its inverse. Both use the drawn maths (yaw, y-shear, roll) through engine trig. They live in `engine-render`, in the render's axes (x right, y down, depth forward). | `engine/render/src/first_person.rs:330`, `:346`, `:384`, `:408` |
| Engine maths | `sin`, `cos`, `tan`, `atan2`, `exp`, `expm1` go through pinned libm, so results replay; std's trig is banned by clippy. | `engine/core/src/math.rs`; `docs/spec/core.md`, "Math functions" |
| Arcs | `Trajectory`: a closed form with linear drag `mu` toward the air's velocity. `p(t) = p0 + v0 t phi1(mu t) + (g + mu air) t^2 phi2(mu t)`. Any time can be asked for, in any order. | `engine/physics/src/trajectory.rs:1-110` |
| Projectiles | `ProjectileKind { gravity, drag, half, pierce, solid_mask, target_mask }`. `Projectile::launch(kind, origin, velocity, wind)`. "Every shot flies": there is no hitscan, the musket ball is a projectile too (`DECISIONS.md`, 2026-11-09, wave 2). When the wind changes, a projectile with drag starts a new arc from where it is (`DECISIONS.md`, 2026-11-11, M9). | `engine/physics/src/projectile.rs:24`, `:76`, `:103-113` |
| Targets | `HurtCard { anchor, previous, right, half_depth }`, a card facing the camera, with zones (`Zone { name, min, max, multiplier, priority }`) in across-and-up units from the anchor. `previous` is the anchor at the step's start, so a card's velocity over a step is `(anchor - previous) / dt`. One hit per target per projectile, in the first zone met. | `engine/physics/src/hurt.rs:23-33`, `:143-180` |
| Spread | `Spread::direction(forward, right, up, shot, pellet, seed)` and `aim_axes(forward)`: pellets are offsets around an aim axis, hashed, no random state. | `engine/physics/src/spread.rs:114`, `:132` |
| Wind | `WindSettings::at(step, seed)` and `vector(step, seed)`: one wind for the field from the step number, no stored state, so the wind of any step, past or to come, can be read. | `engine/physics/src/wind.rs:107`, `:150` |
| Casts | `Solids::cast`: which solid a straight move meets first, with height spans. "Shots, sight rays and aiming all use" it. | `engine/physics/src/cast.rs:1-22`; `engine/physics/src/solids.rs:25` |
| Input frame | `InputFrame` holds buttons, axes, sticks, deltas, taps, pointers and `last_device()`, and is hashed (last device included). `Device` is `Keyboard`, `Mouse`, `Pen`, `Touch` or `Gamepad`. The last device changes on a key press, a pointer move or press, the locked mouse moving, a pad button, or a stick past the dead zone. | `engine/platform/src/input/mod.rs:282`, `:334-418`, `:458-475`, `:940-955` |
| Look sources | A delta action can be bound to `DeltaSource::MouseMotion` (mouse look, pointer locked) or `DeltaSource::Virtual(id)` (a touch look zone). Both are relative motion in logical pixels, summed per step if bound to the same action. Pad look is a stick through the radial dead zone. | `engine/platform/src/input/mod.rs:143-174` |
| Touch | M2's look zones report each move as a delta, and a short still touch as a tap with its position. Claimed fingers send `DeviceUsed { Touch }`, so the last device stays touch. M2's design named "a tap-to-aim option for M10" as a use of taps. | `engine/platform/src/input/touch.rs:1-35`; `docs/design/g-controls-fpview.md`, M2-Q6 |
| Crates | `engine-core` depends on libm only. `engine-physics` and `engine-platform` each depend on `engine-core`, and not on each other. `engine-render` holds `View::project`. | each crate's `Cargo.toml` |
| Aim assist | Nothing. No code, spec or `DECISIONS.md` row beyond the fixed answer. | searched `engine/`, `docs/spec/`, `DECISIONS.md` |

Two things follow from the code (my reading):
- **Mouse and touch look look the same to `Look`.** Both are deltas. Telling them apart needs the source, not the delta. `last_device` is not the same thing: a mouse player who presses W shows `Keyboard` as the last device (`mod.rs:940-955`). See M10-Q6.
- **Bending a shot can't be a hidden hit test.** Every shot flies on its arc (M9), so "bullet magnetism" here has to mean choosing the launch velocity. The arrow then flies honestly and visibly.

---

## 2. Research summary

Terms, as the sources use them. They don't agree on names; Halo's fan wiki even calls slowdown "magnetism" [A5].
- **Slowdown (friction):** turning is slower while the reticle is near a target.
- **Magnetism (adhesion, rotational assist, "pull"):** the view moves toward a target, or follows a moving one.
- **Shot bending (bullet magnetism, auto-aim):** the shot's direction changes at firing, toward a target near the reticle.
- **Snap or lock-on:** the view turns onto a target.

| What | How shipped games do it | Source and kind | Fit here |
| --- | --- | --- | --- |
| The parts | Insomniac's GDC 2013 talk on Resistance 3 covers "camera acceleration and deadzoning" and "magnetism, centering, and friction". The talk itself: not confirmed (only the Vault listing opened). In a 2012 talk the team built aiming "and finally" aim assistance, testing "if aim assist got in the way when enemies moved into the line of fire". | [A1] [A2], developer talk listings and press | The same parts as here. Its numbers and curves are not confirmed. |
| Bungie, Destiny | "Auto-aim, AKA bullet bending/bullet magnetism angle: if a target falls inside this cone, your projectile will aim at the target". It "applies equally to mouse and keyboard and controller". Friction "slows down your aim when a target is within this cone"; "This is only turned on for controller." Both angles are halved while airborne. | [A4], developer post (This Week at Bungie, May 5, 2022) | The split this game's fixed answer matches: friction for pads only. Bungie bends shots on mouse too; here mouse gets nothing. |
| Halo | Auto-aim "slightly modifies the direction of shots when they're fired", only when the reticle is close and the enemy is within the "red reticle range". Slowdown is controller-only. Spartan Assault and Spartan Strike snap aim for "controller and touch" when the stick is tilted toward an enemy "within a certain tolerance". From the game files (per a modding wiki issue): in Halo 1, "magnetism is only applied when either the movement or look sticks have non center values". | [A5] fan wiki; [A6] fan blog, unsourced; [A7] modding wiki issue | Assist only while the player is steering, and a range limit. Halo's exact angles are not confirmed. |
| Witchfire | "Stickiness" (controller only): "the crosshair slows down when passing over an enemy", starting at a large circle and full at a small one. "Bullet magnetism" for both inputs: "if you miss just a little, the bullet still hits the target"; the zones belong to the gun, not to enlarged enemy hitboxes. A smallest zone prefers critical areas. The assist grows with distance up to the weapon's effective range, "then quickly deteriorates". | [A3], developer blog (The Astronauts, Feb 2019) | The clearest shipped design for a ramp (outer to inner) and for distance. Its numbers are not given. |
| Overwatch | Old slowdown would "decrease your controller's sensitivity input" near targets. The new one: "if you are perfectly tracking a target aim assist will not activate", and it picks "the target you are already most accurately tracking". "Ease In" ramps strength "as you get closer to your targets" (0 full at once, 1 linear, 0.5 curved by default). In 2025, "Aim Assist Strength", "Window Size" (default 60% from Season 20) and Ease In; the setting split into "Projectile, Hitscan, and Melee" sliders. | [A8], official forum post; [A9], press from Blizzard's blog (Dec 8, 2025) | Target choice by what the player already tracks; a separate setting for projectiles. |
| The Finals | Patch 1.4.1 (Jan 2024): "Camera Magnetism will be reduced to 35% from 50%, making player aim less sticky"; "Zoom Snapping Angular Velocity now has a max cap, preventing unintended rapid 90-degree turns." | [A10], press quoting the patch notes | Strength as a percentage; snapping needs a turn-rate cap. |
| Fortnite mobile | On touch: "Aim assist only pulls when you're moving either your move stick or look stick." A 2019 change "applies different aim assist strengths based on that target's distance from the reticle" and "calculates targets in screen space". | [A11], developer posts collected by a tracker (2019) | Touch assist that needs input, and strength by distance from the reticle. |
| War Robots (mobile) | Auto-aim first chose the closest enemy in a central screen zone. The replacement scores each target on aim, distance, HP, cover and shots already fired, each factor 0 to 1 times a designer's weight, plus a "sticky" factor for the current target. Shipped as opt-in; "Only 18%" turned it on at first, about 80% of those kept it. | [A12], developer article (Game Developer, Dec 10, 2024) | Scored target selection with stickiness. |
| Call of Duty Mobile | "Aim Assist": "Turning this on will aid in aiming a weapon at an enemy when aiming down sights." Simple Fire Mode, and "limiting auto hip fire range" for it. | [A13], publisher blog (Oct 2019) | Touch assist as a plain on/off; auto-fire is a separate aid (the game's to choose). XAG [A14] describes Simple mode: "the gun will automatically fire when a player aims at their target". |
| Call of Duty, console | Four assist types; two "err on the side of stronger aiming slowdowns". | callofduty.com guide, not opened (timed out); search summary only | Not confirmed. |
| Lock-on as accessibility | The Last of Us Part II: "Lock-On Aim" Off, On, Auto-Target; "Targets the center of the enemy's body by default"; "Lock-On Strength" a 1 to 10 slider; the Motor and Vision presets set Auto-Target. "Arc-Throw Lock-on" for thrown bricks and bottles, with its own 1 to 10 strength. | [A15], developer blog (Naughty Dog) | The best source found for assist on arcing throws, and for strength as a slider plus presets. |
| Bow games | Horizon Forbidden West: players can "enable Aim Assist"; "Concentration" "temporarily slows down time when you aim your bow". How Horizon's bow assist works: not confirmed (only player reports found). | [A16], publisher blog | Slow time while aiming is another aid; a game choice, not M10's (my judgment). |
| Arcs and lead | An Overwatch Workshop thread: a straight-line lead's height "becomes inaccurate at ranges >20m or so" for arcing projectiles; the fix is to "find the travel time when the target and the projectile ... intersect". | [A17], player forum | Weak source. The maths is standard and is derived for M9's arcs in M10-Q5 (my derivation). |
| Guidelines | Game Accessibility Guidelines, intermediate: "Include assist modes such as auto-aim"; "They can be partial, for example requiring less accuracy for aiming". Xbox's XAG 107 (Input) doesn't mention aim assist; it asks for sensitivity adjustable by "at least 50% of the default" per analog input, and swipe sensitivity on touch. | [A18] [A14] | Assist as an option with levels; sensitivity is separate (M5's `Look`). |

What I couldn't find (not confirmed): the numbers any shipped game uses (cone angles, slowdown factors, ramp curves); anything from Respawn on Apex's assist (only player forums and press, not used); anything from a children's or family game on aim assist; Insomniac's Ratchet & Clank: Rift Apart accessibility page (HTTP 403).

---

## 3. Open questions

**M10-Q1. Where does it live?**

| Option | What | Trade-offs |
| --- | --- | --- |
| A. `engine-platform` input | Assist changes the stick and delta values as the `InputFrame` is built. | Input runs before the simulation and knows nothing of targets or the eye, so the game would have to push them into the input layer. Platform has no `Trajectory`, so no shot bending there. |
| B. Split: look side in `engine-core`, shot side in `engine-physics` | Core gains the target choice, slowdown and magnetism beside `Look` and `EyePose`, on plain values (points, sizes, velocities). Physics gains a launch helper beside `Projectile::launch` that bends the launch velocity, using `Trajectory`. The game passes the targets, the device class and the settings. | Each half sits next to the code it needs; no new crate and no new dependency between crates. Two places to read. Passes the boundary test for any first-person game (my judgment); a 2D game could use the target choice and bending with its own aim, but not the look half. |
| C. All in `engine-physics` | Physics already sees core's `EyePose` and `Look`. | One place. Look assist in a physics crate is an odd home (my judgment), and every game that wants look assist pulls in physics. |
| D. A new crate, `engine-aim` | Depends on core and physics. | Clean. A new crate is a design decision of its own (rule 4 in spirit). |
| E. The game | harvest-1621 writes its own. | Smallest engine. Fails "general" only if a second game wants it; the metroidvania probably aims too (my judgment, not confirmed). |

**My recommendation: B.** It needs nothing from `engine-render`: target choice works in angles from `EyePose::aim()`, which is the same as screen distance near the middle (M10-Q3).

**M10-Q2. Which kinds of assist?**

| Option | What | Trade-offs |
| --- | --- | --- |
| A. Slowdown only | Turning slows near a target. | The plan's "slow-down". Helps settle on a still animal. Doesn't help with a running deer, and does nothing for drop or wind. |
| B. Slowdown and magnetism | Plus: while the player steers, the view follows the target's motion (adhesion), and drifts a little toward it. | Helps track fleeing animals. Too strong, it takes over (The Finals cut it from 50% to 35% [A10]). |
| C. B plus shot bending | Plus: at firing, the launch velocity turns toward the target if the needed change is within a small cone of the player's aim. | Covers near misses, which is what reads as unfair to a child (my judgment). Every arrow still flies a real arc. Needs M10-Q5's answer for arcs. |
| D. C plus snap or lock-on | Plus: a turn onto a target, on a button or on a tap (M2's taps). | Strongest. Not "gentle" as a default; fits as an accessibility mode (M10-Q7). |

**My recommendation: C by default, with D's lock-on only as an accessibility option** (M10-Q7). Each kind has its own strength, and 0 turns it off.

**M10-Q3. How is a target chosen?**

The game passes candidates each step: a key, an aim point (or a box), a size, a velocity, a priority, and whether the shot may target it. Only what it passes can be chosen, so farm animals, villagers and decoys are left out by the game.

| Option | What | Trade-offs |
| --- | --- | --- |
| A. Nearest angle in a cone | The candidate with the smallest angle between `EyePose::aim()` and the direction to it, inside the cone. | Simple, cheap, easy to test. Ignores distance and what the game cares about. |
| B. A score | Angle, distance and the game's priority, each 0 to 1 times a weight, as War Robots [A12]. | Tunable. More settings to explain; a hidden weight can surprise players. |
| C. Screen distance | Through `View::project`. | Exact for what is drawn. Needs `engine-render` in the simulation, and the viewport size, which differs per device and would make replays depend on screen size. |

Parts that go with any option:

| Part | Options | My recommendation |
| --- | --- | --- |
| What to aim at | (a) the card's anchor plus a game-set height (the body's middle, as The Last of Us' "center of the enemy's body" [A15]); (b) a named zone of the target's `HurtShape`; (c) the nearest point of its box. | (a) by default, (b) as a setting. A kids' game doesn't need a "head" preference (my judgment). |
| Sticking with a target | (a) none, chosen fresh each step; (b) the current target keeps a bonus, as War Robots' "sticky" factor [A12] and Overwatch's "already most accurately tracking" [A8]. | (b). Without it, a flock of ducks makes the pull jump between birds. It needs state (M10-Q8). |
| Behind cover | (a) assist sees through trees; (b) the engine casts to each candidate against `Solids` (M9's cast) and drops hidden ones; (c) the game says which are visible. | (b), using M9's cast with the shot's solid mask, so assist never pulls toward an animal the arrow can't reach (my judgment). |
| Range | (a) none; (b) a range per weapon, as Halo's "red reticle range" [A5] and Witchfire's effective range [A3]. | (b), a setting per weapon kind. |

**My recommendation: A plus the game's priority as a tiebreak, with the parts as recommended.** B can come later if A feels wrong in the demo.

**M10-Q4. How does the strength scale with distance and with the player's input?**

| Option | What | Trade-offs |
| --- | --- | --- |
| A. A fixed angle | The cone is the same angle at every distance. | Simple. A far duck gets as much help as a near deer, so far shots get relatively easier. |
| B. A fixed size in the world | The window is the target's size plus a margin in metres, so its angle shrinks with distance. | Feels natural: far is harder, as without assist. Very far targets get almost nothing. |
| C. B with a floor and a range ramp | B, never smaller than a minimum angle, fading out past the weapon's range. | Close to Witchfire's [A3] and Destiny's range-bound assist [A4]. One more setting. |

And the player's input:

| Part | Options | My recommendation |
| --- | --- | --- |
| Magnetism without input | (a) the view follows a target even when the player doesn't steer; (b) only while the look or move input is non-zero, as Halo 1 [A7] and Fortnite mobile [A11]. | (b). A still view never moves by itself, which also fits GAG's "Avoid any sudden unexpected movement" (cited in M5's design). |
| Slowdown across the window | (a) all or nothing at the edge; (b) a ramp from the outer edge to an inner one (Witchfire [A3]; Overwatch's ease-in [A8]). | (b), a straight ramp (my judgment; a curve can come from tuning). |
| Steering away | (a) the same slowdown either way; (b) less slowdown when the input points away from the target. | (b), so a player who wants another animal isn't held (my judgment). Overwatch turns assist off while tracking is already perfect [A8]. |

**My recommendation: C, with the input parts as recommended.**

**M10-Q5. Arcs, drag and wind: where does assist aim?**

Arrows drop, slow and drift; balls drop less. For scale (my arithmetic with illustrative speeds, not the game's numbers): an arrow at 50 m/s takes about 0.4 s to go 20 m and drops about 0.8 m with no drag; a ball at 400 m/s drops about 1 cm. A deer running across at 10 m/s moves about 4 m in those 0.4 s.

My derivation for the solve: M9's closed form is linear in the launch velocity. For a flight time `t`, the launch velocity that reaches a point `P` is `v0 = (P - p0 - (g + mu air) t^2 phi2(mu t)) / (t phi1(mu t))`, exact with drag and steady wind. A moving target is `P = anchor + velocity · t`. The bow's launch speed is fixed, so the solve is one number, `t`, found by a fixed number of bisection steps. Two answers mean a low and a high arc; none means out of reach.

| Option | What | Trade-offs |
| --- | --- | --- |
| A. Where the target is | Look assist pulls toward the target; the shot leaves along the view. Drop, drag, wind and lead are the player's job. | Simplest; the arc stays a skill. Near misses from drop at range aren't helped, and a child sees arrows land short (my judgment). |
| B. Where the arrow will land: solve and bend | At firing, the launch velocity is solved to meet the target (drop, drag, wind at the moment of firing, lead from the card's velocity), and used only if it is within the bend cone of the player's aim. Otherwise the shot is unchanged. | Helps exactly the misses that feel unfair. The cone keeps it gentle: a big miss still misses. A wind shift in flight can still make it miss (decided: shifts move arrows in flight). |
| C. B without wind | The solve covers drop, drag and lead, not wind. | Keeps reading the wind a skill, which the game shows on purpose (HUD indicator, world cues). Pad and touch players get the same wind challenge as mouse players. |
| D. Show, don't bend | No bending; the game draws where the arrow would land (a predicted arc or a marker), which `Trajectory` can give for any time. | Honest and teaches the arc. A UI feature, and the game's choice; it helps mouse players too, which the fixed answer doesn't forbid since it isn't assist (my reading, for the owner to confirm). |

Two parts go with B or C:
- **Low or high arc:** my recommendation is the low arc always.
- **Look assist's point:** the view pulls toward the target itself, not the solved aim point. Otherwise the reticle would sit above and ahead of the animal, which reads as wrong (my judgment).

**My recommendation: C**, wind left to the player. Fall back to B if the demo shows children can't hit anything in strong wind. D can be added by the game either way.

**M10-Q6. Which device gets what, given "none on mouse"?**

| Option | What | Trade-offs |
| --- | --- | --- |
| A. By `last_device` | Mouse and keyboard: none; Touch and Pen: touch settings; Gamepad: pad settings. | No game work. Wrong in a common case: a mouse player pressing W shows `Keyboard` (`mod.rs:940-955`), so keyboard must count as mouse, and then a keyboard-only player (arrow keys as a look stick, as XAG 107's Grounded example [A14]) gets none either. |
| B. By look source | The game binds look per source (mouse motion, the touch look zone, the pad stick, keys) to separate actions, and gives each an assist class: none, touch or pad. Assist works on each source's input before they are added. Shot bending uses the class of the most recent steering input. | Exactly "none on mouse". The game chooses for keys and pens. No change to `InputFrame`. The game binds more actions. |
| C. By a control scheme in settings | The player picks "mouse and keyboard", "controller" or "touch". | Predictable. A player switching devices mid-hunt keeps the wrong one. |

Touch is not a pad. Touch look is a drag, direct like a mouse (`touch.rs:25`). Witchfire keeps slowdown off the mouse because it fights muscle memory [A3]; a drag may feel the same.

| Part | Options | My recommendation |
| --- | --- | --- |
| Touch's kinds | (a) the same as pad (slowdown, magnetism, bending); (b) magnetism and bending, no slowdown; (c) bending only. | (b), tried against (a) on a phone in the demo (my judgment). |
| Touch's strength | (a) the same as pad; (b) stronger, since a finger covers the target and drags are coarse. | (b) (my judgment). Warzone Mobile reportedly gives controllers more [press, not opened; not confirmed]. |
| Tap to aim | (a) none; (b) a tap on an animal (M2's taps) turns the view onto it over a short time, capped in turn rate (The Finals' cap [A10]). | (b) only inside the accessibility lock-on (M10-Q7), not by default. |
| A pad on a phone | Uses the pad class, whatever the platform. | As stated. |

**My recommendation: B.**

**M10-Q7. Strength settings and accessibility.**

| Option | What | Trade-offs |
| --- | --- | --- |
| A. Fixed by the game | Each class has one tuned strength; no player setting. | Simplest. GAG asks for assist as an option with levels [A18]. |
| B. One strength per class | A 0 to 1 multiplier for pad and for touch (0 is off), on top of the game's tuned numbers. | One slider per device; easy to explain. |
| C. Presets | Off, Gentle (the default), Strong, plus a lock-on mode, as The Last of Us Part II's Off, On, Auto-Target and a 1 to 10 strength [A15]. | Clear words for a family audience. Presets map onto B's numbers. |
| D. A slider per kind | Separate strength for slowdown, magnetism and bending, as Overwatch's several sliders [A9]. | Most control. Too many settings for this game (my judgment). |

Two parts the owner decides:
- **Lock-on mode** (D of M10-Q2): a turn onto the nearest target while aiming, capped in turn rate, for players who can't steer finely. Off by default.
- **Mouse.** The fixed answer is none on mouse. Should an accessibility setting let a mouse player turn assist on (off by default)? GAG treats assist as an access feature for anyone who needs it [A18]. It would widen the Nov 9 answer, so only the owner can say.

The engine side is numbers in a settings struct; the menu and saving them are the game's (M1, M14).

**My recommendation: B in the engine, C in harvest-1621's menu, with lock-on as an option.** On the mouse question I make no recommendation: it changes a fixed answer.

**M10-Q8. Determinism and state.**

Assist is a pure function of the step: the eye pose (the step pose, not the drawn, interpolated one), the step's input, the candidates, the settings, `dt`, and the wind at the firing step. The same inputs give the same output on a build every time.

| Part | Options | My recommendation |
| --- | --- | --- |
| Stored state | (a) none: everything recomputed each step; (b) a small state the game keeps and hashes: the current target's key and how long it has been held (for stickiness and a ramp-in over time). | (b). It is part of the simulation, like `EyePose`. Without it, stickiness (M10-Q3) can't exist. |
| Ties | Equal scores are broken by the candidates' keys, smallest first, whatever order they arrive in. | As stated. |
| Maths | Engine maths only (`engine_core::math`); the arc solve uses a fixed number of steps, never "until close enough". | As stated. |
| Lead | The card's velocity is `(anchor - previous) / dt` from the step's own card. | As stated; no history kept. |
| Where it runs | Look assist runs before `Look::apply`, changing the input it is given; `Look::apply` is unchanged. Bending runs when the shot is launched, before spread, so pellets spread around the bent aim. | As stated. |

**My recommendation: (b), with the rest as stated.**

**M10-Q9. How is it tested?**

| Option | What | Trade-offs |
| --- | --- | --- |
| A. Unit tests only | Each function on chosen inputs. | Fast, headless. Doesn't show the feel. |
| B. A plus integration and replay | A, plus: a bent arrow, stepped with M9's `Projectile::step`, actually hits the target's card; a scripted pad hunt of 600 steps against a moving target with a golden hash, native and Wasm, as M5's walk. | Proves the parts work together and replay. |
| C. B plus a feel check on devices | B, plus the owner plays a tuning scene on a pad and a phone, with a debug overlay drawing the windows, before the numbers are kept. | The only way to judge "gentle". Takes the owner's time. |

Tests that should hold whatever the answers (my list):
- Strength 0, and the mouse class, give output identical to no assist, bit for bit.
- No candidates gives identical output.
- With no input, magnetism never moves the view (M10-Q4).
- Bending never turns the shot by more than the cone; outside it, the shot is unchanged.
- For a drag-free arc, the solved launch meets a still target exactly (to rounding); with drag and steady wind, within a set tolerance.
- Out of reach, the shot is unchanged.
- Candidate order doesn't change the result.
- Yaw and pitch limits still hold after assist.

**My recommendation: C.** The demo document (rule 9) shows the overlay natively and on the web.

**M10-Q10. Does the player see the assist?**

| Option | What | Trade-offs |
| --- | --- | --- |
| A. Nothing shown | Assist is felt, not seen. | Simplest. Players can't tell assist from luck. |
| B. The engine reports, the game shows | The assist result says which target is chosen and whether it's in range; the game may tint the reticle, as Halo's red reticle [A5]. | Cheap. What is drawn is the game's. |

**My recommendation: B.**

---

## 4. Dependencies implied

- **No new crate or library** under the recommended options (M10-Q1 B). D would add a crate.
- **M5:** `EyePose` and `Look` in `engine-core`. Look assist goes before `Look::apply`, which stays as it is. The game passes per-source input (M10-Q6 B), so it may need to call `Look::apply` with the assisted sum.
- **M9:** `Trajectory`'s closed form for the solve, `Projectile::launch` for the bent shot, `HurtCard` anchors and `previous` for aim points and velocity, `Solids::cast` for cover, `aim_axes` and `Spread` after the bend.
- **M2:** separate look actions per source; taps for tap-to-aim, if lock-on is chosen.
- **M13 and the wind:** `WindSettings::vector(step, seed)` for the firing step's wind, if M10-Q5 B is chosen.
- **M1 and M14:** the settings menu and saving the player's strength (the game's).
- **The game:** the candidate list each step, the weapon kinds' ranges and cones, and the device classes.
- **Not confirmed yet:** M5's and M9's tests are written and not run (`DECISIONS.md`, 2026-11-11 and 2026-11-12). M10's tests would build on code whose own tests haven't run.

## 5. Proposed steps (each one change, tests written first)

| Step | Change | Tests |
| --- | --- | --- |
| 1. Candidates and the choice | `engine-core`: the candidate type, the cone and range, priority, stickiness state (hashed), cover as a flag the caller fills. | Cone and range edges; ties by key; order doesn't matter; stickiness holds and lets go; the state hashes. |
| 2. Cover | `engine-physics`: a helper that casts from the eye to each candidate with the shot's mask and marks hidden ones. | A tree between eye and deer hides it; a low fence under the line doesn't. |
| 3. Slowdown | `engine-core`: scales a source's look input by the ramp. | Outside the window, identical; full slowdown at the inner edge; ramp between; less when steering away; strength 0 and the mouse class identical, bit for bit. |
| 4. Magnetism | `engine-core`: adds a turn toward the target's motion while input is non-zero. | No input, no turn; tracks a crossing target better than without; never past the target; limits still hold. |
| 5. Shot bending, straight | `engine-physics`: turns the launch velocity toward the aim point within the cone, before spread. | Within the cone it turns; outside it is unchanged; spread is around the bent aim; a launched arrow hits the card through `Projectile::step`. |
| 6. Shot bending on arcs (per M10-Q5) | The solve for drop, drag, lead (and wind under B). | Drag-free exact hit on a still target; drag and steady wind within tolerance; moving target hit; out of reach unchanged; fixed step count. |
| 7. Settings and classes | Strength per class, presets as values, lock-on if chosen. | Class none is identical; presets map to their numbers; lock-on's turn rate is capped. |
| 8. Replay | A scripted pad hunt, 600 steps, with assist. | Golden hash, native and Wasm; the same every run. |
| 9. Demo document (rule 9) | A tuning scene with the debug overlay, played on a pad and a phone; native and web. | Through `docs/demo-checklist.md` and an independent review. |

## 6. Risk to existing goldens

- **None expected.** Every piece is new and opt-in. `Look::apply`, `EyePose`, `Projectile::launch`, `Trajectory`, `HurtCard` and `InputFrame` are unchanged under the recommended options, so their hashes and goldens don't move.
- **M5's walk golden** (`POSE_GOLDEN`) isn't recorded yet. It doesn't use assist and should stay as it is when it is recorded.
- **If M10-Q1 A were chosen,** assist inside the input layer would change the values `InputFrame` hashes, and every input replay with a pad or touch would need its golden re-recorded, stated in the commit (rule 5).
- **If stickiness state is added** (M10-Q8 b), it is the game's state, and only the game's own replay hashes include it.

---

## Sources

Opened Nov 12, 2026.

- [A1] GDC Vault, Nick Weihs (Insomniac Games), "Techniques for Building Aim Assist in Console Shooters", GDC 2013 (session listing only): https://gdcvault.com/play/1017942/Techniques-for-Building-Aim-Assist
- [A2] Game Developer, "GDC 2012: Nailing the core aiming controls of Resistance 3": https://gamedeveloper.com/design/gdc-2012-nailing-the-core-aiming-controls-of-i-resistance-3-i-
- [A3] The Astronauts, "Witchfire aim assist" (Feb 2019): https://www.theastronauts.com/2019/02/witchfire-aim-assist
- [A4] Bungie, This Week at Bungie, May 5, 2022, as collected by devtrackers.gg: https://devtrackers.gg/destiny2/p/4e289867-this-week-at-bungie-5-05-2022
- [A5] Halopedia (fan wiki), "Aim assist": https://www.halopedia.org/Aim_assist
- [A6] "Aim assist on Halo 1" (fan blog, Feb 7, 2020; names no source): https://goooooouwa.github.io/gaming/2020/02/07/aim-assist-on-halo-1.html
- [A7] Sigmmma/c20 (Halo modding wiki), issue 166, friction, adhesion and magnetism: https://www.github.com/Sigmmma/c20/issues/166
- [A8] Overwatch forums, "Console Aim Assist Updates" (official announcement): https://eu.forums.blizzard.com/en/overwatch/t/console-aim-assist-updates/8697
- [A9] Vice, "Blizzard is making Overwatch 2 easier for controller players" (Dec 8, 2025, from Blizzard's blog): https://www.vice.com/en/article/blizzard-is-making-overwatch-2-easier-for-controller-players/
- [A10] Pure Xbox, "The Finals Update 1.4.1 Arrives After 'In-Depth Review' Of Aim Assist Mechanics" (Jan 12, 2024, quoting the patch notes): https://purexbox.com/news/2024/01/the-finals-update-1-4-1-arrives-after-in-depth-review-of-aim-assist-mechanics
- [A11] devtrackers.gg, Fortnite, "Aim Assist" (Epic posts, 2019): https://devtrackers.gg/fortnite/p/31b56ae4-aim-assist
- [A12] Kirill Sharikov, "How to create a 'fair' auto-aiming system in a robot shooter", Game Developer (Dec 10, 2024): https://gamedeveloper.com/design/how-to-create-a-fair-auto-aiming-system-in-a-robot-shooter-
- [A13] Activision, "Getting a Grip on the Call of Duty: Mobile Controls" (Oct 2019): https://blog.activision.com/call-of-duty/2019-10/Getting-a-Grip-on-the-Call-of-Duty-Mobile-Controls
- [A14] Microsoft, Xbox Accessibility Guideline 107, Input: https://learn.microsoft.com/en-us/gaming/accessibility/xbox-accessibility-guidelines/107
- [A15] Naughty Dog, "The Last of Us Part II: Accessibility Features Detailed": https://www.naughtydog.com/blog/THE_LAST_OF_US_PART_II_ACCESSIBILITY_FEATURES_DETAILED
- [A16] PlayStation Blog, "Accessibility features in Horizon Forbidden West" (Feb 10, 2022): https://blog.playstation.com/2022/02/10/accessibility-features-in-horizon-forbidden-west/
- [A17] Overwatch forums, "How to make dummy bots aim arcing projectiles" (player thread): https://us.forums.blizzard.com/en/overwatch/t/how-to-make-dummy-bots-aim-arcing-projectiles/843897
- [A18] Game Accessibility Guidelines, "Include assist modes such as auto-aim and assisted steering": https://gameaccessibilityguidelines.com/include-assist-modes-such-as-auto-aim-and-assisted-steering/
- Local: harvest-1621 `SPEC.md` and `DECISIONS.md`; this repo's `DECISIONS.md` rows of 2026-11-09 (wave 2), 2026-11-11 (M2, M9, second passes) and 2026-11-12 (M5); the code cited in section 1.

Tried and not used:
- Insomniac Games support, "What Accessibility options does Ratchet & Clank: Rift Apart feature" (HTTP 403): https://support.insomniac.games/hc/en-us/articles/46716208107795-What-Accessibility-options-does-Ratchet-Clank-Rift-Apart-feature
- callofduty.com, Modern Warfare III controls guides (timed out, then connection reset), so Call of Duty's assist types are not confirmed.
- PC Gamer on The Finals' aim assist (only the headline came back); Pure Xbox [A10] used instead.
- MP1st on The Finals (a player's video analysis, not Embark's; not used).
- Apex Legends: only player forums and press found, nothing from Respawn; not used.
- Horizon Zero Dawn's bow assist: only Steam and Reddit player reports found; not used.
- Warzone Mobile's controller versus touch strength: press summary only, not opened; marked not confirmed where mentioned.
