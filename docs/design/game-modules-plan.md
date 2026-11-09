# Engine modules for the first game: plan

**Status: Decided** (written Nov 9, 2026; the owner approved it as proposed the same day: the modules, their proposed homes, the boundary test and the three-wave order). The owner asked for a plan of the general engine modules the Thanksgiving game needs, "without hard coding for just this specific game", to run in other sessions while 3b-GI continues (`DECISIONS.md`, 2026-11-09). The game's answers are in the brief: [Thanksgiving Game: Pre-production Design Brief](https://claude.ai/artifact/N9wiNUHVd1bgW6t4RfKUin).

**Decided** (Nov 9): these modules form a new roadmap track, "G, first-game modules", running beside 3b-GI (`ROADMAP.md`).

Still **Open**: each module's own design questions, listed under it, asked in the session that builds it. M10's home (engine or game) is one of them.

Every session that builds a module follows `CLAUDE.md`:
1. Read `SPEC.md`, `DECISIONS.md` and this file first.
2. Ask the module's open questions before building anything.
3. Build test-first.
4. Get approval for each new dependency.
5. Make a demo document when the module is finished (rule 9).

## The boundary

**Decided** (Nov 9): the game lives in its own repo and depends on the engine. Game-specific systems stay in the game: orders, stations, population, trade, hunt tracking, the farm and decor. Only general modules go in the engine.

The test for "general" (approved Nov 9): a second game of another genre, such as the metroidvania, could use the module unchanged, with only its settings passed in (`SPEC.md`, principle 3).

## What the game needs, and what exists

From the owner's answers (Nov 9) and the repo at commit 11e446a:

| Need (from the answers) | Exists today | Module below |
| --- | --- | --- |
| Menus, HUD, order cards, settings, save slots UI, text size and UI scale | Screen pass and text only; no widgets, focus or layout | M1 UI |
| Touch, mouse and keyboard, and gamepad, with gentle aim assist on pad and touch | Action map with touch, pads, pointers (`docs/spec/platform.md`); no on-screen controls | M2 On-screen controls, M10 Aim assist |
| Music and sound effects on web and phone browsers | Nothing (3d not started) | M3 Audio |
| Free roaming in a small 2.5D diorama in first person | Layer groups with parallax; no perspective, Z or depth test | M4 Depth, M5 First-person 2.5D view |
| Angled 2.5D kitchen (three-quarter view) | Draw order is by integer layer, then tree order (`engine/render/src/scene.rs`, line 10); no automatic depth sort | M4 Depth |
| Characters, animals, chefs animated | None (3c-A not started) | M6 Animation |
| Fire, smoke, steam, splashes, feathers | None (3c not started) | M7 Particles and juice |
| Chef bumping counters, roaming without walking through scenery | None (Phase 4) | M8 Collision |
| Arrows and shot in arcs hitting animals at depth | None | M9 Projectiles and hit tests |
| Animal senses, flocks and herds, villagers walking to tables | None (Phase 4) | M11 Behavior, M12 Pathfinding, M13 Perception and flocking |
| Auto-save each day plus save slots | Storage with versions and migrations (`engine-platform`) | M14 Save slots |
| Hand-painted art at the bar-test level, mixed code-drawn and model-generated | Renderer and GI; no agent pipeline (3e not started) | M15 Agent asset pipeline |
| Web loading on phones | `cargo xtask package-itch`; no loading or progress screen found in `engine/host/src` | M16 Asset loading |

Not needed (owner, Nov 9): netcode, split-screen, per-player input, Steamworks, voices (3d part D), any language other than English.

## Modules

Each module lists what the answers fix, its proposed home, what it depends on, its roadmap link, and its open design questions. The homes and the order were approved Nov 9; the questions are **Open**.

### M1 UI layer
- **Fixed by the answers:** menus and HUD on web and phones; mouse, touch and gamepad navigation; text size and UI scale (Q29).
- **Proposed home:** a new crate `engine-ui`. It is not one of `SPEC.md`'s eight layers, so adding it is a decision.
- **Depends on:** render (screen pass, text) and platform (input, viewport).
- **Roadmap:** none.
- **Open:**
    - Is it retained or immediate mode?
    - Which layout model: anchors, stacks, or flex-like?
    - Focus navigation rules for pads.
    - Safe areas and notches on phones.
    - Where the UI scale setting lives.
    - Is it styled from data (a UI part of the style bible)?
    - How is it tested: recorded draw commands plus pixel goldens?

### M2 On-screen controls
- **Fixed:** touch must fully play both rounds (Q25).
- **Proposed home:** `engine-ui`, feeding `ActionMap` like any other source.
- **Depends on:** M1.
- **Open:**
    - Virtual stick: fixed or floating?
    - Look by drag?
    - Button layouts from data.
    - Is the layout remappable?
    - Hide it when a pad or mouse is used?

### M3 Audio (roadmap 3d, parts A, B in part, C, E)
- **Fixed:** music and sound effects, no voices (Q32); web and phone browsers (Q24).
- **Proposed home:** `engine-audio`, as `ROADMAP.md` 3d already plans.
- **Parts:**
    - A: mixer, buses, recording sink, web AudioWorklet path.
    - B: only what music loops need.
    - C: synth kit and file playback.
    - E: positional sound, so animals are heard by direction.
- **Open:** 3d's own questions (`ROADMAP.md`, 3d), plus:
    - how the iOS browser unlocks audio on the first touch;
    - which file format to decode on the web (dependency approval, rule 4);
    - whether music is adaptive later.

### M4 Depth, Z and sorting (roadmap 3b-C step 4, 3b-D steps 1 and 2)
- **Fixed:** both rounds are 2.5D (Q6, Q14).
- **Proposed home:** `engine-render`.
- **Steps:**
    - 3b-C step 4: perspective parallax layers.
    - 3b-D step 1: depth targets and an opaque depth-tested pass.
    - 3b-D step 2: Z on nodes and a sorting policy, which gives the kitchen a depth sort.
- **Depends on:** the layer groups (built).
- **Open:**
    - Must GI stay correct under depth testing and a perspective view? GI is per layer group today (`docs/spec/gi.md`).
    - Is the sorting policy chosen from 3b-D's prototype?
    - Do 3b-D steps 3 to 10 (glTF, skinning, 3D materials, TAA) wait, given that the art is hand-painted sprites? That is not decided.

### M5 First-person 2.5D view
- **Fixed:** first person in a 2.5D diorama with free roaming in a small area (Q6, Q13).
- **Proposed home:** `engine-core` (camera) and `engine-render` (view).
- **Depends on:** M4.
- **Roadmap:** not in any phase. The planned "rotating camera" (3b-C step 5) is a rotation on `View`, not turning to look around.
- **Open:**
    - Camera movement: in x and depth only, or with height?
    - Turning: yaw within a limited arc, a full turn, or none?
    - Pitch?
    - Sprites as billboards facing the camera?
    - How layer groups and GI work when the camera moves through depth.
    - Field of view.
    - How it is tested: pixel goldens per pose.

### M6 Animation (roadmap 3c-A)
- **Fixed:** animated chefs, villagers, two playable characters and animals.
- **Proposed home:** `engine-render` and `engine-core`, as 3c-A plans.
- **Steps likely needed:**
    1. flipbooks with frame events;
    2. bones with sprite attachments;
    3. sprite swap;
    4. deterministic IK, for aiming a bow or musket;
    5. a state machine with blends;
    6. the pack tool's byte report against the iOS budget.
- **Open:** 3c-A's questions. Is the ink-figure step (6) needed for a hand-painted game?

### M7 Particles and juice (roadmap 3c)
- **Fixed:** cooking fire, smoke, steam, water, feathers; hand-painted look lit by GI.
- **Proposed home:** as 3c plans.
- **Includes:**
    - CPU emitters for the web;
    - particles as GI emitters, for fire;
    - shake, flash, slow motion;
    - sprite smears for WebGL2.
- **Open:**
    - 3c's questions.
    - Which parts the phone-browser tier needs.
    - Particle counts within the phone floor.

### M8 Collision and movement (part of Phase 4)
- **Fixed:** roaming without passing through scenery; a chef moving between counters (Q13, Q14).
- **Proposed home:** a new physics crate, as Phase 4's layer 5 plans.
- **Includes:**
    - solids and actors on a floor plane;
    - a broadphase grid;
    - deterministic CPU math (`SPEC.md`, principle 5).
- **Open:**
    - Is collision on a 2D floor plane enough for both rounds, or is height needed?
    - Shapes: boxes, circles, or capsules?
    - Does Phase 4's platformer movement layer come now, or after this game?

### M9 Projectiles and hit tests
- **Fixed:** projectile arcs (Q10); muskets, fowling pieces, a snaphance and bows (Q8, picks); a cartoon puff on hit (Q7).
- **Proposed home:** the physics crate.
- **Includes:**
    - deterministic ballistic arcs;
    - shot spread;
    - hitboxes and hurtboxes against targets at depth (part of Phase 4);
    - hit events on the event queues.
- **Open:**
    - Ray, swept sphere or swept box?
    - Does wind affect arcs?
    - How hit zones are authored.
    - Is the matchlock's delay and misfire in the wet engine or game? (My judgment: game, as settings.)

### M10 Aim assist
- **Fixed:** gentle assist on pad and touch, none on mouse (answer, Nov 9).
- **Proposed home:** `engine-platform` input, or the game. **Open** under the boundary test.
- **Depends on:** M5 and M9.
- **Open:** slow-down, magnetism, or both; strength from settings.

### M11 Behavior (part of Phase 4)
- **Fixed:** animals with senses, flocks and herds; villagers as diners.
- **Proposed home:** a new behavior crate, as layer 7 plans.
- **Open:**
    - Behavior trees, utility AI, or both first?
    - Authored as data?
    - Deterministic for replays (principle 1).
    - The neural-net brain waits.

### M12 Pathfinding (part of Phase 4)
- **Fixed:** villagers walk to tables; animals move around a ground.
- **Proposed home:** the behavior crate.
- **Open:** grid or navmesh; A* or flow fields; dynamic obstacles.

### M13 Perception and flocking
- **Fixed:** animal senses (Q10: sight, sound, plus scent and wind if chosen); flocks and herds.
- **Proposed home:** the behavior crate.
- **Roadmap:** not named in any phase.
- **Open:**
    - Is scent and wind in? Q10's answer listed "animal senses" without saying.
    - Do sight cones respect occlusion by scenery at depth?
    - Which flocking model (boids-style or other), with sources to cite.

### M14 Save slots
- **Fixed:** auto-save each day plus manual slots (Q34).
- **Proposed home:** `engine-platform` storage.
- **Depends on:** storage (built).
- **Open:**
    - Slot metadata (time, a picture?).
    - Corrupt-save recovery.
    - Size limits in phone browsers.

### M15 Agent asset pipeline (roadmap 3e)
- **Fixed:** hand-painted art at the bar-test level, both code-drawn and model-generated, with the bar deciding per asset (Q30, Q31). Local models only (Nov 4).
- **Proposed home:** as 3e plans.
- **Includes:**
    - a style bible as data;
    - asset recipes;
    - the model-asset path;
    - critics;
    - contact sheets;
    - a provenance log, which itch.io's AI disclosure needs.
- **Open:**
    - 3e's questions.
    - The first style is still "chosen after that test" of local models (Nov 4).

### M16 Asset loading
- **Fixed:** web and phone browsers (Q24).
- **Proposed home:** `engine-host`.
- **Open:**
    - Preload everything, or load per scene?
    - What the progress screen shows.
    - What happens when a download fails.
    - Download budgets on iOS, decided Oct 30 ("Render foundation (Phase 3a)").

## Order (approved Nov 9)

Three waves by dependency. Modules within a wave can run in parallel sessions; 3b-GI continues throughout.

1. **Wave 1, no new dependencies between them:**
    - M1 UI;
    - M3 Audio part A;
    - M4 Depth;
    - M6 Animation steps 1 and 5;
    - M8 Collision;
    - M11 Behavior;
    - M12 Pathfinding;
    - M14 Save slots;
    - M15 style bible;
    - M16 Loading.
2. **Wave 2:**
    - M2 On-screen controls (needs M1);
    - M3 Audio parts C and E;
    - M5 First-person view (needs M4);
    - M7 Particles;
    - M9 Projectiles (needs M8);
    - M13 Perception and flocking (needs M11);
    - the rest of M6 and M15.
3. **Wave 3:**
    - M10 Aim assist (needs M5 and M9);
    - particles as GI emitters (needs M7 and GI);
    - then integration in the game's repo.

## Fit against Nov 26

`ROADMAP.md` records the measured pace as "a 3b-size step every 0.5 to 2.5 attended hours". On Nov 9 the owner chose no cuts and a Nov 26 public release.

My judgment: the 16 modules above add up to dozens of steps, each with its own design questions, a demo document and tests. That comes before any game content or art at the bar-test level. It is not backed by a count of steps.
