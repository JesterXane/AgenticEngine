# Track G, wave 2: on-screen controls (M2) and the first-person 2.5D view (M5): design questions

**Status: Open.** Written Nov 9, 2026, for the owner to answer before either module is built (`CLAUDE.md` rule 2). The modules come from `docs/design/game-modules-plan.md` (Decided Nov 9), wave 2. Nothing here is decided until the owner answers and the answer is recorded in `DECISIONS.md`.

How to read it:
- File citations are `path:line` in the working tree of Nov 9. Other sessions are editing some of these files now, so line numbers can drift.
- A fact about a browser, API, crate or another game cites a page in the Sources list as [S*n*]. "Not confirmed" means I couldn't open a page that says it.
- "My judgment" and "my recommendation" are my own design opinions. Derivations I did myself are labelled "my derivation".
- The motivating game is harvest-1621. From the brief [S25]:
  - The hunt is a "2.5D diorama first person; no true 3D track" (Q6). The brief's option (b) described it as "turns by panning across a wide scene".
  - Hunt movement is "free roam within a small area" (Q13).
  - Input is mouse and keyboard, gamepad and touch, with "gentle aim assist on pad and touch" (Q25).
  - Platforms are the web and phone browsers (Q24).
  - The animals are turkey, deer, ducks and geese, plus fishing.
- Both modules must pass the plan's boundary test: another game could use them unchanged, with only its settings passed in.
- Working rules (`DECISIONS.md`, 2026-11-09, "Track G working rules"): tests are written first but not run until 3b-GI is code complete, and those commits are marked untested. Track G shares the GI session's tree and branch, and each commit stages only its own files.

---

## M2 On-screen controls (touch)

Fixed by the answers: touch must fully play both rounds (plan, M2). Proposed home: `engine-ui`, "feeding `ActionMap` like any other source" (plan). Depends on M1.

### M2.1 What exists today

| Area | What the code does | Where |
| --- | --- | --- |
| Touch as a source | `Button::Touch` "matches any finger". There is no notion of where on screen, so a game binding Fire to `Touch` would fire for a thumb on a stick too. | `engine/platform/src/input/mod.rs:111-118`, `:418-430` |
| Action kinds | Buttons (held, presses, releases), axes clamped to [-1, 1], and sticks of length at most 1. Sources are keys, pads and pointers only. There is no virtual source and no delta (relative motion) kind. | `input/mod.rs:120-150`, `:441-495`, `:597-650` |
| Pointers | Every finger is listed per step by id, in logical pixels. Presses and releases are listed in order (`PointerPress`), so a tap shorter than a step still shows (M1, Nov 9). A finger is removed when lifted. | `input/mod.rs:244-262`, `:327`; `handle` at `:498` |
| Last device | `InputFrame::last_device()`: Keyboard, Mouse, Pen, Touch or Gamepad, set by presses, moves, the wheel or a stick past the dead zone. | `input/mod.rs:222-241`, `:334`, `:658` |
| Hashing | `InputFrame` hashes every list plus the device, so any new field changes the input goldens. | `input/mod.rs:370-385` |
| Host translation | winit touches get fresh ids. A finger leaving becomes `PointerGone`. | `engine/host/src/translate.rs:159-165`, `:260-267` |
| UI pointers | `engine-ui` tracks **one** press at a time. It activates on release inside and cancels a press that moves past `drag_cancel`. A touch sets `InputMode::Touch`. | `engine/ui/src/ui.rs:171`, `:688-760`, `:803` |
| UI layout | Anchors, stacks and grid in the viewport's safe rectangle; UI scale and text size settings. | `docs/spec/ui.md`; `engine/platform/src/viewport.rs:135` |
| Gamepad dead zones | Sutphin's scaled radial dead zone, `dead_zone_2d`, reusable for a virtual stick. | `input/mod.rs:396` |
| winit on the web | Calls `preventDefault` on `touchstart` when `prevent_default` is on, which is the default. It sets pointer capture on `pointerdown`. In 0.31.0-beta.4 it listens to `pointerdown/up/move/over/out` but not `pointercancel` (my grep of the source). | winit-web `src/web_sys/canvas.rs:258-265`, `src/lib.rs:235`, `src/web_sys/pointer.rs:43-195` (cargo registry) |
| Page template | `viewport-fit=cover`; no `touch-action` rule. | `examples/look-test/web/index.html:5-10` |

### M2.2 Research summary

| Topic | Finding | Source |
| --- | --- | --- |
| Movement stick | "opt to show a virtual thumbstick wherever the player lands their thumb instead of a static thumbstick position"; "When the thumbstick is at rest, the virtual control fades". | Apple HIG [S1] |
| Camera | "players expect to control movement using the left side of their screen, and control camera direction using the right side"; "opt to use direct touch to pan the camera instead of a virtual thumbstick". | [S1] |
| Sizes | Frequent controls "a minimum size of 44x44 pt", menus "28x28 pt". Android: at least "48dp x 48dp. Larger is even better." | [S1], [S2] |
| Placement | Avoid "the Home indicator or Dynamic Island"; frequent buttons near the thumb; secondary controls at the top. | [S1] |
| Fewer controls | Fortnite: joysticks "appear where the thumb lands"; "No more than 5–6 active controls should be visible at once"; "Bad mobile controls translate a gamepad layout to virtual buttons". | Epic [S4] |
| Gestures over buttons | "consider letting players tap objects to select them instead of adding a virtual selection button." | [S1] |
| Customising | Fortnite's HUD Layout Tool lets players "move icons or buttons"; "Changing the size of a button adjusts the size of the input surface area". | AbleGamers [S5] |
| Accessibility | Basic: "Allow controls to be remapped / reconfigured"; "Include an option to adjust the sensitivity of controls"; "Ensure interactive elements / virtual controls are large and well spaced". Intermediate: "Avoid / provide alternatives to requiring buttons to be held down". | GAG [S3] |
| Layouts as data | Xbox's Touch Adaptation Kit: layouts are "JSON representations of a touch control layout". There are several named layouts (for example menu and driving) plus state variables the game changes at run time. Controls sit in named containers ("left" wheel for movement, "right" for common actions, "upper" and "lower" rows), not at free coordinates. | Microsoft [S6], [S7] |
| Hiding when a pad connects | Apple says only "Automatically detect whether a controller is paired". No page I opened says to hide virtual controls on a pad; not confirmed as a platform rule. | [S1] |
| Multi-touch | Pointer events "support multiple simultaneous pointers"; state is kept per `pointerId`; the example treats `pointercancel`, `pointerout` and `pointerleave` like `pointerup`. | MDN [S9] |
| Browser gestures | `touch-action: none` disables "browser handling of all panning and zooming gestures". MDN warns it can block zoom for low-vision users. Baseline since September 2019. | MDN [S8] |
| Support | Pointer events: iOS Safari 13.2 onward, Chrome Android supported. `touch-action`: iOS Safari 13 onward. | caniuse [S10], [S11] |
| Edge swipes | A 2020 blog: "iOS Safari 13.4+ allows us to block back and forward navigation gestures" by `preventDefault` on touches within 20 px of an edge. A blog, not a platform document; whether it holds on iOS 26 is not confirmed. | [S14] |

### M2.3 Open questions

**M2-Q1. How do on-screen controls feed `ActionMap`, and where does the logic live?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Virtual sources at event time | A `TouchControls` filter takes host events before `ActionMap`. It claims fingers that land in its zones and emits virtual events: a control down or up, a stick value, a look delta. `ActionMap` gains `Button::Virtual(id)`, `StickSource::Virtual(id)` and a delta source (M2-Q4). Logic in `engine-platform::input`, drawing in `engine-ui`. | The plan's "like any other source": a game binds Fire to a key, a pad button and a virtual button alike, and the `InputFrame` (what replays hash) carries the result. New source kinds change the input goldens. Splits M2 across two crates. |
| B. A UI-layer reader | `engine-ui` reads each `InputFrame`'s pointers in the step and returns a `TouchFrame` that the game merges with its actions. | No change to `ActionMap`. The game merges two inputs by hand, so the bindings and the remap screen don't see touch. It goes against the plan's wording. |
| C. A virtual gamepad | The filter emits `PadButtonDown` and `PadAxisMoved` for a reserved pad index. | No new source kinds. `last_device` would report Gamepad for a thumb, so prompts and M2-Q8's hiding go wrong. Dead zones get applied twice. |

**My recommendation: A.** M1's UI keeps one press at a time (`ui.rs:171`), and on-screen controls need several fingers at once, so they shouldn't be M1 widgets. The plan's home (`engine-ui`) becomes "logic in platform, drawing in UI". That is a change to the plan, and it is the owner's call.

**M2-Q2. The movement stick: fixed or floating?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Fixed | The base sits at a set place; a touch inside its radius drives it. | Players can find it by feel without looking (my judgment). Apple prefers the floating stick [S1]. |
| B. Floating | The base appears where the thumb lands inside a left-side zone, and stays there until the thumb lifts. | Apple's and Epic's choice [S1][S4]. The zone can be large. |
| C. Floating, following | As B, but the base is dragged along once the thumb goes past the radius. | No dead feel at the edge. Reversing direction needs a longer move back (my judgment). |

**My recommendation: B by default, with A and C as per-control settings** that the player can pick (M2-Q7). Stick values go through `dead_zone_2d`, with the radius in points (M2-Q9).

**M2-Q3. Looking: drag, a look stick, or both?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Direct drag | Any finger landing in the look zone (the right side, outside buttons) turns the view by how far it moves. | Apple's advice [S1]. Precise for aim. Turning around takes repeated swipes. |
| B. A virtual look stick | A rate: a held offset turns at a speed. | Easy to hold a turn. Imprecise for aim (my judgment). |
| C. Drag plus edge rate | Drag, and a finger held near the zone's outer edge keeps turning. | Covers both. One more setting. |

**My recommendation: A,** with sensitivity as a game setting [S3]. C can be added later if playtests want it.

**M2-Q4. How does relative motion (drag look, and mouse look for M5) reach the step?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. A delta action kind | `bind_delta(action, DeltaSource)`, with sources a touch zone's drag and locked mouse motion. Deltas sum per step like the wheel, in logical pixels. `InputFrame::delta(action)`. | One action for "look" across touch and mouse, so the remap screen covers both. A new list in `InputFrame` changes its hash. |
| B. Normalise into a stick | Drag distance divided by a radius, as a stick value. | No new kind. Loses speed and size of motion, which drag aim needs (my judgment). |
| C. Leave it to the game | The game reads `pointers()` and differences them itself. | No engine work. Every game repeats it, and mouse lock still needs host work. |

**My recommendation: A.** The pad's right stick stays a stick, and the game turns stick values into degrees per second and deltas into degrees with its own settings (M5-Q1).

**M2-Q5. Button layouts from data: what form?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Rust values now | A `TouchLayout` of controls, each with an anchor on the safe rectangle, an offset and a size in points, and an action. Several named layouts the game switches between ("walk", "aim", "menu"). | Matches M1 ("styled in code now, from data once M15 lands") and M6 ("Rust values"). Agents edit code. |
| B. Named slots | As the Touch Adaptation Kit: controls go into fixed slots (left wheel, right wheel, upper and lower rows) [S7]. | Hard to make a bad layout. Less freedom for a game with unusual needs. |
| C. A data file now | Our TOML subset (M15). | Agents can write it without code. M15's parser is "read by tools and tests only" (`DECISIONS.md`, M15), so reading it in the game at run time is a new decision. |

**My recommendation: A, with named layouts.** Slots (B) could come back later as a helper that produces A's values.

**M2-Q6. Who owns a finger, and how do buttons behave?**

Sub-questions, each with my recommendation:

| Sub-question | Options | My recommendation |
| --- | --- | --- |
| Who gets a new touch | (a) an open UI screen, then controls, then the look zone, then the world; (b) controls first. | (a). A finger stays with whatever claimed it until it lifts. |
| Does a claimed finger still match `Button::Touch`? | (a) no; (b) yes. | (a). Otherwise a thumb on the stick fires a game's Touch binding (`input/mod.rs:425`). |
| When does a button press? | (a) on touch-down; (b) on release, like UI. | (a) for game buttons, so a shot isn't delayed. UI keeps release. |
| Sliding onto a button | (a) a finger that slides onto a button presses it; (b) not. | (b) by default, (a) as a per-button setting. |
| Hold actions | (a) hold; (b) toggle; (c) both, as a per-button setting. | (c). GAG asks for alternatives to holding [S3]. |
| Taps in the look zone | (a) a short, still touch in the look zone is a tap event with its position; (b) none. | (a), with a threshold like `drag_cancel`. This gives Apple's "tap objects to select them" [S1] and a tap-to-aim option for M10. What a tap does is the game's choice. |

**M2-Q7. Is the layout customisable by the player?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. No | The game's layouts only. | Least work. Fails GAG's "remapped / reconfigured" at the basic level [S3]. |
| B. Move, resize, opacity, left-handed mirror | An engine edit screen (M1 widgets) where the player drags controls, resizes them (the hit area too, as Fortnite does [S5]), sets opacity, mirrors, and resets. Saved as bytes the game stores, like `UiSettings`. | Covers the accessibility asks. One more screen and its tests. |
| C. B plus choosing which action a button does | | Overlaps the game's own binding screen. |

**My recommendation: B.** Action remapping stays with the game's bindings.

**M2-Q8. When are the controls hidden?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. By last device | Hidden while `last_device` is Gamepad, Keyboard or Mouse; shown again on the next touch. | Uses the M1 signal. There is no platform rule to cite (M2.2). |
| B. A plus fading at rest | The stick fades when not held [S1]; buttons dim after some seconds without touch. | Less clutter over the painted scene. |
| C. B plus game contexts | The game turns controls on and off by state (aiming, reloading, a menu open), like TAK's state variables [S6]. | Needed anyway when a UI screen opens. |

**My recommendation: C.** Sub-question: does the touch that brings hidden controls back also act? My recommendation is yes, since a floating stick needs it, unlike M1's first navigation press, which only shows the focus.

**M2-Q9. Units for control sizes.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Logical pixels | The game's own units. | A game at 1080 logical rows on a small phone could ship tiny buttons. |
| B. Points, with a floor | Sizes in points (CSS pixels on the web). The host passes points per logical pixel from the device pixel ratio and `Viewport::display_scale`. A check refuses frequent controls under 44 pt [S1]. | Physical size is right on every screen. Needs the scale factor passed through the host (winit's scale factor; not yet read). |

**My recommendation: B,** times M1's UI scale.

**M2-Q10. The page and the browser's own gestures.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. `touch-action: none` on the canvas | Added to the page templates [S8]. winit already prevents default on `touchstart` (M2.1). | MDN recommends `touch-action` as well as `preventDefault` [S8]. It blocks page zoom, which a full-screen game doesn't use (my judgment). |
| B. A plus an edge guard | Also prevent default on touches near the left and right edges, as the 2020 blog does [S14]. | Might stop Safari's back swipe. Not confirmed on iOS 26. |
| C. Neither | | Pinch and pan gestures can pull the page. |

**My recommendation: A now, B only if the iPhone check shows back swipes.** One related risk: winit-web doesn't listen for `pointercancel` (M2.1). Whether a cancelled touch reaches the engine as `PointerLeft`, through the `pointerout` that may follow it, is not confirmed, so a stick could stick. My recommendation is a host test, plus `FocusLost` releasing everything as today.

**M2-Q11. How is it tested?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Logic, recorded draws, pixels, a device checklist | Headless: scripted `InputEvent`s (two thumbs, taps shorter than a step, a finger sliding off a zone, a cancelled touch, a pad press hiding the controls) checked against `InputFrame` actions, plus a replay golden. Recorded `describe` lines and exact goldens of each layout at 16:9 and 19.5:9 with safe-area insets. A written iPhone and S24 checklist. | The usual set (`docs/spec/testkit.md`). There is no browser touch injection in the repo today. |
| B. A plus a browser touch test | A wasm test dispatches synthetic touch `PointerEvent`s on the canvas through web-sys (my idea; not tried). | Covers winit-web's translation and the page CSS. New harness work. |

**My recommendation: A, with B if the host test in M2-Q10 is built.**

### M2.4 Dependencies implied

- **No new crate in the recommended options.** M2-Q4 A's mouse lock uses winit's `CursorGrabMode::Locked`, which on the web calls `requestPointerLock` with `unadjustedMovement` where supported (winit-web `src/lock.rs:42-61`). MDN: locked `movementX` and `movementY` keep reporting motion, and an "engagement gesture" must come before the lock succeeds [S12]. M2-Q9 B reads winit's scale factor. New web-sys features may be needed for B of M2-Q11.
- **Input goldens change** with A of M2-Q1 and M2-Q4: `InputFrame` gains lists. Each change is stated in its commit (rule 5), as M1's input change was.
- **The plan's home** changes from "`engine-ui`" to "platform logic, UI drawing" (M2-Q1).
- **M10** (wave 3) builds on M2-Q6's taps and the virtual stick values.
- **M5** shares M2-Q4's delta kind for mouse look.

### M2.5 Proposed steps (each one change, tests written first)

| Step | Change | Tests |
| --- | --- | --- |
| 1 | Virtual sources and the delta kind in `ActionMap`: `Button::Virtual`, `StickSource::Virtual`, `bind_delta`, `InputFrame::delta`. | `tests/input.rs`: virtual presses count like keys; the largest stick wins across virtual and pad; deltas sum and reset per step; focus loss releases virtual sources; the 600-step golden, changed and stated. Native and Wasm. |
| 2 | `TouchControls` logic: zones, floating, fixed and following sticks, buttons (down, hold, toggle, slide-on), look drag, taps, ownership by priority, layouts by name. | New `tests/touch.rs`: two thumbs at once; a tap shorter than a step; the stick at its radius, past it and in its dead zone; a claimed finger never matching `Button::Touch`; a cancelled finger releasing; a layout switch mid-touch; a replay golden. |
| 3 | Drawing in `engine-ui`: stick base and knob, buttons, fade, in the screen pass. | Recorded `describe` lines per state; pixel goldens of one layout at two aspect ratios with insets (WARP, lavapipe, SwiftShader). |
| 4 | Hiding: by last device, at rest, by game context. | Logic: a pad press hides, the next touch shows and acts; fading over steps; replay golden. |
| 5 | Sizes in points: the host passes points per logical pixel; the 44 pt check. | Headless mapping at several scales; the check refusing a small frequent control. |
| 6 | The edit screen and its saved bytes. | Drag, resize, mirror and reset logic; `to_bytes` and `from_bytes` round trip; pixel golden of the edit screen. |
| 7 | Page templates: `touch-action: none`; host handling of a lost touch. | Headless Chrome reads the canvas's computed `touch-action`; host test of a pointer leaving mid-press. iPhone and S24 checklist. |
| 8 | Demo document (rule 9), native and web, after `docs/demo-checklist.md` and an independent review. | — |

### M2.6 Risk to existing goldens

- **Input goldens:** step 1 changes the `InputFrame` hash, so the 600-step input golden and every replay golden that hashes input frames move. This is stated in the commit.
- **UI goldens:** none, since the controls draw only where a game adds them.
- **GI:** none; the screen pass is never lit (`docs/spec/render.md`).

---

## M5 First-person 2.5D view

Fixed by the answers: "first person in a 2.5D diorama with free roaming in a small area" (plan, M5; brief Q6, Q13 [S25]). Proposed home: `engine-core` (camera) and `engine-render` (view). Depends on M4. The planned rotating camera (3b-C step 5) is a rotation on `View` around the screen, not turning to look around (plan).

### M5.1 What exists today

| Area | What the code does | Where |
| --- | --- | --- |
| View | `View { center, zoom }` with `View::new` (being added in the working tree for M4). `matrix` is a 2D scale and shift. | `engine/render/src/scene.rs:111-145` |
| Camera distance (M4 step 2, in progress) | `Camera::distance: Option<f64>`, above 0 and finite, hashed only when set. Its test is written (`engine/core/tests/camera_dolly.rs`, untracked). | `engine/core/src/camera.rs:477-481`, `:622-626`, `:829-833` |
| Depth per group and billboard Z (M4 steps 1 and 5, tests written, code pending) | The tests expect `View::distance`, `LayerGroup::depth`, `LayerGroup::billboard` and `depth_scale`. A group draws at s = D / (D + d) and scrolls by s; groups at or behind the camera aren't drawn. A billboard node at Z draws at D / (D + d + z) about the view's center, as a 2D affine baked in `split`. | `engine/render/tests/depth.rs:1-10`, `:89-136`, `:205-260` (untracked) |
| GI under a dolly | A test pins today's behaviour: dollying a depth group keeps the texel but changes the domain size, and a changed size drops GI's targets and bounce history. | `engine/render/tests/gi_depth.rs:54-80`; `engine/render/src/gi/internal.rs:48-74`; `docs/spec/gi.md`, "Domains and GI batching" |
| GI's mapping between groups | `gi_across` inverts a 2×3 affine: "Views are scales and shifts, so this is too." | `gi/internal.rs:11-27` |
| GI on the web | Height-aware domains (M10) and light across groups (M11) are native only. On the web every domain is flat, and "a group's light stays in it". | `docs/spec/gi.md:133`, `:145` |
| GI cost | "each group's domain adds most of one domain's cost (A: 1 group about 31–37 ms, 3 groups 55–61)" on the Arc at Medium 1080p. | `docs/spec/gi.md`, M11 |
| Sorting | Painter's sort in `Scene::pass_frame`, keyed by Z if set, else `axis · origin`. | `engine/render/src/sort.rs:1-30` |
| Groups | `LayerGroup { layers, scale, parallax, zoom, blur, bloom, ambient_occlusion }`; `view()` is center × parallax and zoom × factor. | `engine/render/src/groups.rs:40-81` |
| Deterministic trig | `sin`, `cos`, `tan`, `atan2` through pinned libm; std's are banned by clippy. | `engine/core/src/math.rs:16-50`; `docs/spec/core.md`, "Math functions" |
| Collision | M8: one 2D plane whose axes the game names, so x and depth for the hunt. | `DECISIONS.md`, "Track G, M8 ..." |
| Mouse look | Nothing. The host never locks the pointer or reads raw motion. winit-web has both (`CursorGrabMode::Locked`, `DeviceEvent::PointerMotion`). Pointer lock isn't in iOS Safari or Chrome Android [S13], which doesn't matter for touch. | `engine/host/src/` (no match); winit-web `src/lock.rs:42-61`, `src/event_loop/runner.rs:344` |

### M5.2 The geometry (my derivation)

- **Focal length.** M4's group scale is zoom · D / (D + d), so a pinhole with focal length f = zoom · D logical pixels (my derivation). The vertical field of view is 2 · atan(H / 2f), with H the logical height.
- **A forward walk keeps f fixed.** M4's distance with zoom held is a dolly zoom: depth 0 keeps its size and everything else changes. A walk needs zoom = f / D each step. M4's form also can't let the camera pass depth 0, since D must stay above 0. So first person needs depths measured from the eye, not from the playfield (M5-Q4).
- **Turning (yaw θ).** A pure rotation moves every point on screen by an amount that doesn't depend on its depth: there is no parallax in a turn. Near the screen's centre the shift is f · tan θ for everything. Away from the centre the exact map is a projective one, nonlinear in screen x.
  - Billboards can be placed exactly: rotate each node's (x, depth) about the eye, then project. Each item's map stays a 2D scale and shift, so batching, `Instance` and `gi_across` still work.
  - A large flat card (a painted backdrop) under exact yaw becomes a trapezoid, which isn't affine. Panning it by f · tan θ is the approximation. This is the brief's "turns by panning across a wide scene" [S25].
- **Pitch by y-shearing.** Moving the horizon by f · tan φ is an off-axis projection with vertical lines kept vertical. Doom's engine pages call this "y-shearing", where "the image distorts the farther the view tilts" [S15]. It is still exact and invertible as a projection, so aim rays computed from it match what is drawn.
- **Field of view and aspect.** With `Fit::FixedHeight`, a fixed f in logical pixels keeps the vertical FOV and widens the horizontal one with the aspect. That is "Hor+" [S24]. For example, a 50° vertical FOV gives 79.3° across at 16:9 and 90.6° at 19.5:9 (my arithmetic).

### M5.3 Research summary

| Approach | How it works | Fit here |
| --- | --- | --- |
| Doom-style pseudo-3D | "that space is projected from a two-dimensional floor plan"; "it is not possible to properly look up and down"; y-shearing fakes pitch with distortion [S15]. Build is "generally considered to be a 2.5D engine" and populates the world with "simple flat objects called sprites" [S16]. Doom's eight sprite rotations with mirroring are not confirmed (doomwiki.org and zdoom.org refused). | Close to what harvest-1621 needs: a floor plan (M8's plane), upright sprites, little or no pitch. |
| Billboards | Plane-aligned ("cheating") billboards face "a plane perpendicular to the cameras viewing direction". Looking up or down makes them "bend forwards and backwards". Cylindrical billboards rotate about the up axis toward the camera's position, for "a user walking in the ground" among trees [S19][S20]. Wikipedia: a polygon "kept perpendicular to the line of sight" [S17]. | M4's affine billboards are plane-aligned. Cylindrical ones off-centre are foreshortened, which isn't affine. |
| Mode 7 | A layer's "scale each scanline" gives a "horizontal, texture-mapped surface that trades height for depth", one layer only [S18]. | A precedent for a perspective ground built from per-row affine maps (M5-Q7). |
| HD-2D | "retro Super NES-style character sprites and textures with polygonal environments" [S21]. Early builds "didn't add enough depth to the view" [S22]. Camera limits and tilt-shift: not confirmed (Unreal Engine's interview pages refused the fetch). | The look reference for sprites in a lit diorama. Its 3D environments are what the owner ruled out (no true 3D track). |
| Paper styles | Paper Mario's places "look as if they are made out of paper". Super Paper Mario "rotates the camera 90 degrees" to switch between 2D and 3D [S23]. | Supports flat cards as a deliberate look rather than a limitation (my judgment). |
| Field of view | Hor+ keeps the vertical FOV fixed. Consoles use "around 60 degrees", PCs "90 to 100". A narrow FOV up close "may lead to disorientation, dizziness, or nausea" [S24]. GAG: set "an appropriate default for the expected viewing environment" (basic) and "allow a means for it to be adjusted" (intermediate) [S3]. | M5-Q11. |
| Comfort | GAG: "Avoid VR simulation sickness triggers"; "Avoid (or provide option to disable) any difference between controller movement and camera movement"; "Avoid any sudden unexpected movement" [S3]. | M5-Q13. |

### M5.4 Open questions

**M5-Q1. What does M5 provide, and what stays with the game?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. View and helpers | An eye pose (position, yaw, pitch, FOV) hashed in the simulation, the projection on `View`, and pure helpers: forward and right vectors from yaw through engine math, plus look integration from deltas and sticks with sensitivity, invert and limits as settings. The game moves the eye with M8. | General, and passes the boundary test: any first-person 2.5D game uses it with its own settings. |
| B. A plus a walking controller | Speed, acceleration, eye height and head bob as engine settings. | Less game code. Movement feel is game design, and the metroidvania wouldn't use it (my judgment). |
| C. Projection only | The game keeps its own pose. | Smallest. Every game repeats the look maths and the hashing. |

**My recommendation: A.**

**M5-Q2. Turning: how far can the player turn?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. No yaw | Look straight into the diorama and strafe. | Simplest, and every map stays affine. Not much of a "first person" (my judgment). |
| B. A limited arc | Yaw clamped to a game-set arc (for example ±60°) facing into the diorama. | The brief's "panning across a wide scene" [S25]. Content only has to exist in front. A player roaming "freely" can't look back. |
| C. A full turn | Any yaw; a panorama backdrop that scrolls with yaw. | True roaming. Art all round, a 360° backdrop, and more sprites in view at once (a download and fill cost, M16). |

**My recommendation: B, with the API not limiting yaw** (the clamp is a setting), so C stays open. The arc for harvest-1621 is the owner's game call.

**M5-Q3. How is yaw drawn?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Uniform pan | Every group shifts by f · tan θ on screen. | Everything stays affine; GI and groups are unchanged. Wrong toward the screen's edges as the angle grows, for billboards too (M5.2). |
| B. Exact for billboards, pan for flat groups | Billboard groups rotate each node's (x, depth) about the eye before projecting; flat groups pan. | Sprites are exactly placed at any yaw, and items are still affine. A flat card that should foreshorten doesn't. Its error is small for far backdrops (my judgment). |
| C. Exact everywhere | A projective (3×3) map per item and new shader maths. | Exact cards. M4-Q4 C's cost: a new instance layout, and `gi_across` and `domain` break. |

**My recommendation: B.**

**M5-Q4. The camera's parameters on `View`.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Reuse M4's (center, zoom, distance) | The game converts its eye pose each step: zoom = f / D, and depths re-based so depth 0 stays in front. | No new fields. Re-basing every group's depth while walking is error-prone, and yaw and pitch need fields anyway. |
| B. An eye form on `View` | `View` gains an optional perspective: eye depth, focal length (from the FOV), yaw and pitch. Group depths are absolute, and scale = f / (depth − eye depth). M4's distance form is the case eye depth = −D, f = zoom · D. | One model for M4 and M5; walking past depth 0 works. Adds fields to `View`, with every literal already migrated to `View::new` by M4. |
| C. A separate type | `FirstPersonView` converted into per-group `View`s by a helper. | Keeps `View` small. Two view types for the renderer and tests. |

**My recommendation: B.** A `View` without a perspective draws exactly as today, and M4's distance tests must still pass, as the special case.

**M5-Q5. Pitch.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. None | | Ducks and geese overhead can't be aimed at above the frame. |
| B. Y-shear within a game-set range | The horizon moves by f · tan φ; everything stays affine. | Doom's and Build's approach, distorting at large angles [S15]. Plane billboards stay upright (no bending, unlike true pitch [S19]). |
| C. True pitch | Cards tilt in perspective. | Not affine (M5-Q3 C's costs). |

**My recommendation: B,** with a default limit of ±20° (my judgment; the owner may prefer otherwise).

**M5-Q6. Eye height.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Fixed | | Simplest. No crouch, no rise and fall over ground. |
| B. Game-set each step, blended | The game sets the eye's height (crouch, a gentle slope, a canoe on water), interpolated like the view. | General. No engine physics needed. |
| C. B plus engine jump and gravity | | Belongs with Phase 4's movement layer (my judgment). |

**My recommendation: B.**

**M5-Q7. The ground.** In first person the ground recedes to the horizon. Nothing in the renderer draws a receding plane today.

| Option | What | Trade-off |
| --- | --- | --- |
| A. Painted ground on each flat | Each depth group carries its own strip of ground, upright like a stage flat. | No new draw. Strips seen close up look like standing cards, and walking forward shows the gaps (my judgment). |
| B1. A projective ground draw | One new draw kind: a textured horizontal plane mapped per pixel with perspective, on WebGL2 and WebGPU. | Exact, and paths, shadows and puddles read in depth. A new pipeline, plus its own GI read (M5-Q12). |
| B2. Mode-7-style rows | The ground drawn as many thin screen rows, each an affine sprite exact at its middle [S18]. | Uses today's sprites without yaw. With yaw each row samples a rotated line of the ground texture, which `Instance`'s axis-aligned UV rectangle can't express (`docs/spec/render.md`, "Batching"). |
| C. A colour band plus scattered billboards | A painted gradient below the horizon, with tufts, stones and leaves as billboards at depth. | No new draw. No continuous ground detail such as paths or tracks. |

**My recommendation: B1, chosen after a prototype against C** on a hunt-like scene. B1 pairs with M5-Q12 B, since that GI domain lies in the ground's own plane.

**M5-Q8. Billboards: facing and directions.**

Facing:
- A. Plane-aligned, which M4's affine billboards already are [S19].
- B. Cylindrical, toward the eye [S20]. Off-centre sprites foreshorten, which isn't affine.

My recommendation: A.

Directions (how many views an animal has as it turns relative to the camera):

| Option | What | Trade-off |
| --- | --- | --- |
| 1 | One view, mirrored by heading (left or right) | Least art. A deer walking toward the player shows its side (my judgment). |
| 4 or 8 | Doom-style rotations, with mirroring to save some (Doom's 8 not confirmed, M5.3) | Reads well from any angle. Four to eight times the painted frames per clip, against M16's 50 MB budget and M15's pipeline. |
| N, the game's choice | An engine helper picks the view from the angle between a node's heading and the view direction, with mirroring; the count is per clip set. | General. The art count stays a game decision. |

**My recommendation: N, the game's choice.** How many views harvest-1621's animals get is an art-budget question for the owner.

**M5-Q9. Under yaw, what is "depth" for sorting, fog, blur and scale?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. View depth per frame | Each node's depth along the view direction, from the interpolated pose, computed in `pass_frame`. This extends M4's key with a "view depth" mode, and fog by Z (M4-Q11 A) uses the same value. | Correct at any yaw. The sort runs on interpolated values, as M4's does. |
| B. Node Z as now | | Wrong order once the player turns: a node beside the player sorts by world depth, not view depth. |

**My recommendation: A.**

**M5-Q10. Things near the eye.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Cull at a near limit | As M4 does for groups. | Sprites pop out. |
| B. Fade over a band, then cull | A game-set band (for example 0.5 to 1.5 units) fades a sprite out. | No pops, and huge near sprites (fill cost at the phone floor) are gone before they fill the screen. |
| C. Collision keeps the eye away | M8 radii stop the player near trunks. | Needed anyway. Doesn't cover animals walking past the player. |

**My recommendation: B plus C.** The coverage report already measures overdraw.

**M5-Q11. Field of view.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Fixed vertical (Hor+) | Falls out of `Fit::FixedHeight` (M5.2) [S24]. | Wider phones see more at the sides. |
| B. Fixed horizontal (Vert−) | | Wider phones see less vertically [S24]. |

Default and range: GAG asks for both a suitable default and an adjustable FOV [S3]. My recommendation is A, a 50° vertical default (79° across at 16:9, 91° at 19.5:9), and a player setting of 40° to 70°, passed in and saved by the game (my judgment, to tune on the phones). Changing the FOV rescales every group, which rebuilds GI, so the setting applies on leaving the menu.

**M5-Q12. GI in the first-person view.** This is the hardest question. Today each layer group is one plane of light (M5.1). In first person the planes face the player, so a near trunk "shadows" a far deer beside it on screen, and walking changes every group's scale.

| Option | What | Trade-off |
| --- | --- | --- |
| A. Per-plane domains, as today | Billboard groups at a few depth bands, each its own domain, with the domain size held across walking (M4-Q14 A, from the group's largest zoom in the area). | Least new GI work. Light between depths is wrong for billboards (screen-plane occlusion). Turning re-lays every projected item, so bounce lags while turning (my reading, not measured). Each domain costs most of one domain's time (M5.1), and on the web groups can't share light. |
| B. A floor-plan domain | One top-down GI domain over the small roaming area, fixed in the world (x, depth), height-aware natively (M10). Billboards read light at their foot position, rising with height up the sprite; the ground (M5-Q7 B1) reads it per pixel. | Physically sensible for a diorama: trunks shadow the ground behind them, lanterns light what is near them in depth, and the domain never moves or resizes when the player walks or turns, so bounce history survives. A new GI read path and batching into a top-down view. This is the GI session's code and lands after 3b-GI is code complete. On the web, flat floor GI, so trunks block at all heights. |
| C. No GI in the hunt | 3b lighting only: ambient ranges, sun, point lights. | No GI cost on phones. Breaks "lit by GI" (Q30) for half the game. |
| D. A now, B after a prototype | | Ships something early. Two GI paths to test. |

**My recommendation: B, decided after a prototype measures A and B** on the hunt-like scene, natively and in WebGL2. Cost note: one domain over a small, fixed area at the phone's Low preset is the cheapest GI layout the hunt can have (my judgment, not measured).

**M5-Q13. Motion blur while turning.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Full | Camera turns produce motion like any motion. | The whole screen smears on every swipe. GAG lists simulation-sickness triggers [S3]. |
| B. Object motion only | Motion measured with both steps through the current view, so the camera's own turn and walk add none. | Animals and arrows still blur; turns stay sharp. A small change in `motion.rs`'s inputs. |
| C. Off in first person | | Loses blur on fast arrows. |

**My recommendation: B,** as a scene setting.

**M5-Q14. Screen rays and projection for aiming (for M9 and M10).**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Engine functions | `View::project(point) -> (screen, view depth)` and `View::ray(screen point) -> ray`, using exactly the drawn maths (yaw for billboards, y-shear), in engine math so they replay. The simulation uses the step pose. | One source of truth for drawing, hit tests and aim assist. Drawn frames between steps are up to one step ahead of the step pose (my judgment: acceptable). |
| B. The game computes them | | Drift between what is drawn and what is hit. |

**My recommendation: A.**

**M5-Q15. How is it tested? (goldens per pose)**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Named poses | Headless: every item's affine against the formulas in M5.2 at named poses (start, walked forward, at each yaw limit, pitched up and down, beside a trunk, at the area's edge); M4's distance cases equal under the eye form. GPU: one golden per pose on WARP, lavapipe and SwiftShader, rendered after GI's settle frames. | Pins the picture at each pose. |
| B. A plus a walk | A 600-step scripted walk and turn: the pose's replay hash natively and in Wasm; GI's frame-to-frame light change along the walk below a bound (stability); the coverage report's worst overdraw along the walk. | Catches pulsing GI and near-camera fill, which single poses miss. A longer test. |
| C. Logic only | | Misses every visual fault. |

**My recommendation: B.** The poses' renders go through `docs/demo-checklist.md` and an independent review before their goldens are recorded (rule 9).

### M5.5 Dependencies implied

- **No new crate or build step** in the recommended options. B1's ground is a new pipeline in wgpu, already a dependency.
- **M4 first:** steps 1, 2 and 5 (depth, distance, billboard Z) are being built now. M5-Q4 B extends their `View` fields and must keep their tests passing.
- **The GI session:** M5-Q12 A's held size and B's floor domain touch `gi/mod.rs`, `gi/internal.rs` and the renderer's GI passes. They need its agreement and land after 3b-GI is code complete (my judgment, as in M4.3). When the domain size is held, the GI behaviour pinned by `tests/gi_depth.rs:54` changes on purpose, and that must be stated.
- **The host:** pointer lock and raw mouse motion for mouse look, through M2-Q4's delta kind.
- **M8:** the hunt's collision plane has axes x and depth; the eye moves on it.
- **M6 and M15/M16:** direction views (M5-Q8) multiply animal frames against the 50 MB download budget.
- **M9 and M10:** both depend on M5-Q14's ray and projection.

### M5.6 Proposed steps (each one change, tests written first)

| Step | Change | Tests |
| --- | --- | --- |
| 0. Prototype | A throwaway hunt-like scene: ground options C and B1, GI options A and B (GI parts only after 3b-GI code complete), measured natively and in WebGL2. | Not shipped. A report to the owner for M5-Q7 and M5-Q12. |
| 1. Eye form on `View` | Eye depth, focal length from FOV, yaw, pitch; group scales from absolute depths; flat groups pan and shear. | `tests/depth.rs` cases unchanged as the special case; walking past depth 0; Hor+ widths at two aspects; a view without perspective unchanged; previous and current views blended (yaw the short way round). |
| 2. Billboards under yaw | Exact per-node rotation and projection in `split`; the view-depth sort key and fog; near fade and cull. | `tests/depth.rs` and `tests/sorting.rs`: positions at each yaw against the formulas; order by view depth after a turn; fog by view depth; fade band; motion from the projected affines. GPU golden per pose. |
| 3. Direction views | The helper that picks a view and mirror from heading and view direction. | Bucket edges, mirroring, ties; a flipbook test with four views. |
| 4. Screen ray and projection, look helpers | `View::project`, `View::ray`, look integration with settings; the camera pose in `engine-core`, hashed. | Ray and projection invert each other; a ray through a billboard's centre hits it; a 600-step pose golden, native and Wasm. |
| 5. Mouse look in the host | Pointer lock on click and raw motion into M2's delta kind. | Host translation test; headless Chrome checks the lock request on a click (lock itself needs a real window). |
| 6. The ground (if M5-Q7 B1) | A projective ground draw. | Batch and recording tests; GPU goldens at the named poses; the horizon at the expected row. |
| 7. GI (per M5-Q12) | Held domain sizes (A) or the floor domain (B). | GI tests on WARP and lavapipe: the domain unchanged across a walk; stability along the walk; a trunk shadowing the ground behind it (B). |
| 8. Object-only motion blur | | `tests/motion.rs`: a turn gives zero motion for still nodes; a moving node keeps its motion. |
| 9. Demo document (rule 9) | Native and web, after the checklist and an independent review. | — |

### M5.7 Risk to existing goldens and to GI

- **Goldens:** every change is opt-in. A `View` without a perspective, a group without depth and a scene without the "view depth" key draw exactly as today, so no existing pixel golden or replay hash should move. The camera's goldens stay unchanged, as `camera_dolly.rs` shows for the distance.
- **Instances:** B1's ground is a new draw kind with its own instance type, so `Instance` and `tests/batch.rs`'s layout tests don't change. C options of M5-Q3 or M5-Q5 would change them.
- **GI:** M5-Q12 is the main risk.
  - Under option A, walking changes every depth group's zoom, and so its domain size, every frame unless held. Turning re-lays the projected items, so bounce lags.
  - Under option B, a new read path in GI's files, the 3b-GI session's area.
  - Under either, an FOV change rebuilds GI.
- **Performance at the phone floor:** GI measured 31–37 ms for one domain at Medium 1080p on the Arc (M5.1), already over a 16.7 ms frame. The hunt should run one domain at the phone's preset. Close billboards are a fill risk, which M5-Q10 bounds.
- **Web:** M10 heights and M11 injections are native only (M5.1). Web GI in the hunt is flat whichever option is chosen.

### M5.8 Prototype results (step 0, Nov 12)

`cargo run -p fp-prototype --release` (`examples/fp-prototype`): a throwaway crate, not shipped. It draws a hunt-like scene through the eye as built in steps 1 to 5 (`view_from_pose`, billboard bands, the view-depth sort, depth fog, the near band): a clearing in a November wood at dusk, 57 trees (pines and oaks), 260 grass tufts, 68 stones (8 round a campfire), a deer and a turkey, a far treeline card and a sky. Art is drawn in code. 1 world unit is 10 cm; the eye is 1.6 m up, 50° vertical field of view. Renders, a contact sheet and the report are in `target/fp-prototype/` (git-ignored); the web run's are in `target/fp-prototype/web/`.

**Options as built for the prototype:**
- **C:** a painted gradient band below the horizon (a parallax-0 group, so it pans and shears with the eye) plus the tufts and stones as billboards.
- **B1:** this crate's own pipeline: one full-screen pass. Each pixel's ray (the same pinhole and shear as `View::ray`) meets the ground y = 0. The hit samples a 1,024-unit ground map at 20 cm a texel (litter, a trail, a puddle, darker litter under each tree) and a tiling detail texture, mipmapped with 16× anisotropic filtering. Depth fog follows view depth. The engine's renderer always writes opaque pixels, so the prototype finds its coverage by drawing the same frame cleared white as well; the shipped draw would sit inside the world pass, behind the billboards.
- **A:** the engine's GI as it is. The billboards are in three bands (planes at 10, 30 and 60 m), each its own domain. Natively the near band's fire is injected into the other two across the gaps between their planes (M11, lights only). On the web there is no injection (native only).
- **B, emulated outside the GI code:** a second renderer draws a flat floor-plan scene (scene x = floor x, scene y = floor depth). Each trunk, stone and animal is a disc as tall as the thing (height-aware natively; flat on the web). The fire is an emitter and a point light 0.5 m up. Its settled surface light is read back once (`read_gi_surface`). Each billboard's tint is the light at its foot, on the side facing the eye, as light + ambient × sky. The B1 ground samples the same map per pixel. The domain covers 81 × 100 m: 811 × 1,006 texels of 10 cm at Medium and High, 406 × 504 of 20 cm at Low.
- With A, the B1 ground has no GI to read, so it takes a stand-in for a 3b point light (the same falloff, no shadows).

**Poses:** `standing` (the clearing's edge, along the trail); `walked` (6 m on, 5 m short of the fire); `turned30` (the start, 30° right); `close-tree` (2 m from an oak, 10° left); `look-down` (the start, 12° down). Every option is rendered at every pose at 1280×720, GI at High, after 24 settle frames: `<pose>-<option>.png`, and `contact-sheet.png` (options across: C-A, C-B, B1-A, B1-B; poses down in the order above).

**Measured on this machine (RTX 5070 Ti):**

Native (Dx12), GPU time a frame in ms from the renderer's timers (median of 40 settled frames, 3 rounds), standing pose. B is the floor plan's renderer plus the view's renderer without GI. B1 adds the ground pass, timed alone.

| Size | Preset | C-A | C-B | B1-A | B1-B | A's GI | B's GI | Ground pass | A while walking and turning | GI memory A / B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1920×1080 | Low | 4.06 | 1.17 | 4.14 | 1.24 | 3.76 | 0.86 | 0.07 | 5.26 | 77 / 20 MiB |
| 1920×1080 | Medium | 4.74 | 1.36 | 4.82 | 1.44 | 4.43 | 1.06 | 0.07 | 6.29 | 157 / 34 MiB |
| 1920×1080 | High | 14.14 | 3.26 | 14.21 | 3.34 | 13.83 | 2.95 | 0.07 | 20.24 | 298 / 72 MiB |
| 1280×720 | Low | 2.10 | 1.03 | 2.16 | 1.09 | 1.94 | 0.86 | 0.06 | 2.66 | 36 / 20 MiB |

WebGL2: Chrome for Testing 156 (the repo's pinned build), headless, on this GPU through ANGLE's Direct3D 11 (WebGL's renderer string: "ANGLE (NVIDIA, NVIDIA GeForce RTX 5070 Ti ... Direct3D11 ...)"), run by chromedriver. WebGL2 has no GPU timers, so these are wall-clock ms a frame: CPU and GPU together, 40 frames after 10, closed by a one-texel readback. B is flat and A has no injection, as the web build allows.

| Size | Preset | View alone, no GI | C-A | A while walking and turning | C-B | B's floor plan alone | Ground pass alone | B1-A | B1-B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1920×1080 | Low | 0.52 | 3.64 | 29.45 | 1.64 | 1.35 | 0.12 | 3.64 | 1.68 |
| 1920×1080 | Medium | 0.53 | 4.43 | 50.06 | 1.88 | 1.56 | 0.13 | 4.50 | 1.87 |
| 1280×720 | Low | 0.57 | 1.98 | 9.74 | 1.47 | 1.35 | 0.13 | 1.96 | 1.46 |

- **A's domains while walking:** the near band's domain changed size 25 times in a 30-frame, 6 m walk (`gi_depth.rs`'s pinned behaviour: a held size, M4-Q14 A, isn't built). Natively that costs about 1.3 to 1.4 times the standing frame. **On WebGL2 it costs 8 to 11 times: 29 to 50 ms a frame at 1080p**, since every size change remakes the targets.
- **A's light lag**, measured as the frame drawn right after a move against the same pose settled: 0.01 levels (turn) and 0.06 levels (walk) mean difference, with 0.05% of pixels or fewer more than 8 levels off. The predicted bounce lag (M5-Q12 A) doesn't show in this scene. Its cost while moving does.
- **B's cost doesn't depend on the screen size** (a fixed floor domain): 0.86 ms natively at Low at both sizes. A's grows with it. At every preset and size measured, B was cheaper than A: 1.3 times (WebGL2, 1280×720, Low) to 4.3 times (native, 1080p, High).
- **B1's ground pass** costs 0.06 to 0.07 ms natively and 0.12 to 0.13 ms on WebGL2. Against C, B1 adds no measurable cost.
- **Not measured:** phones (the iPhone and S24 checks), Safari, WebGPU, a software WebGL2 (SwiftShader), and B's real GPU read path (this B reads back once and tints sprites on the CPU; the readback is not timed). Heights in B's floor plan (`March`) were measured natively only.

**What each looks like, and what goes wrong (pose):**
- **C:** the ground is one smooth gradient. It doesn't move when you walk (`walked`); only the tufts and stones show motion, so walking reads as things sliding past over a still floor. It gets no light: the fire lights nothing below it (`walked`, `standing`). Looking down shows more of the same band (`look-down`). There is no trail, puddle or litter to place in depth.
- **B1:** the trail, the puddle and the dark litter under trees read in depth, recede to the horizon and move under you when walking (`walked`, `close-tree`: the puddle beside the trail). With B the ground shows the fire's pool of light and long shadows from the stones and trunks radiating from the fire (`standing`, `look-down`, `walked`). With A's stand-in light it gets the pool but no shadows (`walked`).
    - A grey haze strip at the horizon, where fogged ground meets the treeline: my fog colour doesn't match the sky's horizon colour. Art direction, not a fault of B1 (`standing`).
    - The ground map's 20 cm texels go soft under the eye; the detail texture carries the near ground (`look-down`).
- **A:** light is per band, in the screen plane.
    - The stones round the fire are dark except their top edges, because in the screen plane they surround the light (`walked`).
    - The tufts in front of the fire and the turkey are barely lit. The oak by the trail is lit by how far it is from the fire on screen, not by where it stands on the ground.
    - With injection (native), the far bands are washed fairly evenly with fire light at 30 m and 60 m (`walked`). Without it (web), the fire lights only the near band (`web/web-standing-C-A.png`).
    - Turning doesn't change the light visibly (0.01 levels).
- **B:** light comes from the floor plan. Things near the fire are lit and things behind trunks are not, the same from every pose. The tint is one value per sprite, so the sprite is lit evenly from top to bottom.
    - The stones next to the fire burn out to near white, since the light 1 m from the fire is above 1 and this LDR render clips it (`walked`, `standing`). A tone curve or a capped tint would fix it.
    - On the web, B is flat (heights are native only). The ring of stones then blocks the fire at every height, so only a fan of light escapes between them, and the stones cast no long shadows (`web/web-look-down-B1-B.png` against `look-down-B1-B.png`). That is M5.7's warning ("trunks block at all heights"), now seen.
- **All options:** at `close-tree` the oak's trunk fills a sixth of the screen and is blurred: its art has about 8 texels across the trunk, magnified about 20 times. The near band (0.4 m to 1 m) is far closer than this. Art density for things you can walk up to is an art-budget question (M16).

**Found in M5's built code:** nothing that the prototype showed to be wrong. Steps 1, 2 and 4 placed, sorted, fogged and projected every billboard as expected at every pose, and the ground pass's own projection, written from `View::ray`'s formulas, lines up with the billboards' feet on the ground. One thing outside M5: the renderer's output is always opaque whatever the clear colour, so anything drawn under the engine's image needs the engine to draw it (B1 must be a draw inside the world pass, as M5-Q7 B1 already says).

**My recommendation (mine, for the owner to decide):**
- **M5-Q7: B1.** It costs about 0.1 ms in both builds, and it is the only option where the ground carries the trail, light and shadow, and moves under you when you walk. C would only make sense if the hunt's art direction wants a flat painted floor.
- **M5-Q12: B.** It was cheaper at every size and preset measured (1.3 to 4.3 times), its cost doesn't grow with the screen, and its light stays put as you walk and turn. A, as built, costs 29 to 50 ms a frame on WebGL2 while you walk, until M4-Q14 A's held domain size is built, and its light is screen-plane light that doesn't match where things stand.
- B's open parts, below, are for the owner and the GI session.

**What the real B needs** (for the GI session; nothing in `engine/render/src/gi*` was changed):
1. **A domain over a world rectangle**, not over a layer group's view: a top-down domain whose "scene" is the floor plan, set from the game's area. Today a domain is always a group's view plus a margin. The prototype got one with a second renderer and a hidden floor-plan scene.
2. **A read from other groups:** billboard groups and the ground read that domain's surface light at a floor position (x, depth), on the GPU, per sprite or per pixel. Today a group reads only its own domain, in screen space.
3. **Light rising with height up a sprite** (M5-Q12 B's design): needs the height-aware probe data, or a column of reads. The prototype's tint is one value per sprite.
4. **Footprints for the floor plan:** each billboard needs a footprint and a height in the floor plan, either from the game or from the sprite. The prototype placed discs by hand.

---

## Sources

Opened Nov 9, 2026.

- [S1] Apple, Human Interface Guidelines, "Game controls" (read through its JSON data endpoint, https://developer.apple.com/tutorials/data/design/human-interface-guidelines/game-controls.json, since the HTML page renders by script): https://developer.apple.com/design/human-interface-guidelines/game-controls
- [S2] Android Developers, "Make apps more accessible" (touch target size): https://developer.android.com/guide/topics/ui/accessibility/apps
- [S3] Game Accessibility Guidelines, full list: https://gameaccessibilityguidelines.com/full-list/
- [S4] Epic Games, "Designing for Mobile in Fortnite": https://dev.epicgames.com/documentation/en-us/fortnite/designing-for-mobile-in-fortnite
- [S5] AbleGamers, Accessible Player Experiences, "Personal Interface": https://accessible.games/accessible-player-experiences/access-patterns/personal-interface/
- [S6] Microsoft, "Touch Adaptation Bundle": https://learn.microsoft.com/en-us/gaming/game-streaming/ux/touch-adaptation-kit/reference/touch-adaptation-bundle
- [S7] Microsoft, Touch Adaptation Kit layout "Content": https://learn.microsoft.com/en-us/gaming/gdk/docs/reference/system/touchadaptationkit/layout/game-streaming-touch-layout-content
- [S8] MDN, `touch-action`: https://developer.mozilla.org/en-US/docs/Web/CSS/touch-action
- [S9] MDN, "Multi-touch interaction" (pointer events): https://developer.mozilla.org/en-US/docs/Web/API/Pointer_events/Multi-touch_interaction
- [S10] caniuse, Pointer events: https://caniuse.com/pointer
- [S11] caniuse, CSS `touch-action`: https://caniuse.com/css-touch-action
- [S12] MDN, Pointer Lock API: https://developer.mozilla.org/en-US/docs/Web/API/Pointer_Lock_API
- [S13] caniuse, Pointer Lock: https://caniuse.com/pointerlock
- [S14] PQINA blog, "Blocking Navigation Gestures On iOS Safari" (June 10, 2020): https://pqina.nl/blog/blocking-navigation-gestures-on-ios-13-4
- [S15] Wikipedia, "Doom engine": https://en.wikipedia.org/wiki/Doom_engine
- [S16] Wikipedia, "Build (game engine)": https://en.wikipedia.org/wiki/Build_(game_engine)
- [S17] Wikipedia, "2.5D": https://en.wikipedia.org/wiki/2.5D
- [S18] Wikipedia, "Mode 7": https://en.wikipedia.org/wiki/Mode_7
- [S19] Lighthouse3d, billboarding, "Cheating - Faster but not so easy": https://www.lighthouse3d.com/opengl/billboarding/index.php?billCheat
- [S20] Lighthouse3d, billboarding, cylindrical: https://www.lighthouse3d.com/opengl/billboarding/index.php?billCyl
- [S21] Wikipedia, "Octopath Traveler": https://en.wikipedia.org/wiki/Octopath_Traveler
- [S22] Siliconera, "Project Octopath Traveler Developers Answer ... Troubles Developing HD-2D": https://www.siliconera.com/project-octopath-traveler-developers-answer-project-started-troubles-developing-hd-2d/
- [S23] Wikipedia, "Paper Mario": https://en.wikipedia.org/wiki/Paper_Mario
- [S24] Wikipedia, "Field of view in video games": https://en.wikipedia.org/wiki/Field_of_view_in_video_games
- [S25] "Thanksgiving Game: Pre-production Design Brief", Q6, Q13, Q24, Q25 and the decision log: https://claude.ai/artifact/N9wiNUHVd1bgW6t4RfKUin
- Local crate sources (cargo registry): winit-web 0.31.0-beta.4 (`src/lib.rs`, `src/lock.rs`, `src/web_sys/canvas.rs`, `src/web_sys/pointer.rs`, `src/event_loop/runner.rs`).

Tried and not used:
- doomwiki.org "Sprite" (HTTP 403), zdoom.org (connection reset) and a Doom wiki mirror (access denied), so Doom's sprite rotations are not confirmed.
- Unreal Engine's Octopath Traveler interviews (HTTP 403), so HD-2D's camera limits and depth of field are not confirmed.
- Nintendo Life's Octopath II article (no relevant detail).
- The Touch Adaptation Kit's joystick and touchpad control pages (HTTP 404).
- The Chrome DevTools Protocol Input page (redirect only).
