# Track G wave 2: animation, the rest (M6), and particles and juice (M7): design questions

**Status: Open.** Written Nov 9, 2026 for the owner to answer before either module is built (`CLAUDE.md` rule 2). Nothing here is decided until the owner answers and the answer is recorded in `DECISIONS.md`. The modules come from `docs/design/game-modules-plan.md` (approved Nov 9), wave 2: "the rest of M6" and "M7 Particles"; "particles as GI emitters" is wave 3, but its questions are asked here because they shape M7's drawing path. Question numbers continue wave 1's (`docs/design/g-depth-animation.md`, M6-Q1 to Q12).

Labels: a fact about another engine, API or paper cites the page opened for it (Sources, at the end); "not confirmed" means no opened page says it; "my judgment" and "my recommendation" are my own design opinions. Code references are to the working tree on Nov 9 (other sessions are editing it, so line numbers may drift).

**What the game needs** (harvest-1621, from the plan and the brief's answers as the plan records them): animated chefs, villagers, two playable characters and animals; aiming a bow or musket; cooking fire, smoke, steam, splashes, feathers and a cartoon puff when an animal is hit; hand-painted 2.5D lit by GI; web and phone browsers at the 1080p60 phone floor. The modules must pass the boundary test: the metroidvania could use them unchanged, with only settings passed in.

**Working rules that apply** (`DECISIONS.md`, 2026-11-09): tests are written with the code and first, but run only when the owner says so ("Running tests and commands"); commits are marked untested; track G shares the GI session's tree and branch, each commit staging only its own files.

---

## M6 Animation, the rest (3c-A steps 2, 3, 4, 7; step 5b; step 6)

**Cut-out rigs** built from M15's cut parts are in `engine-cutout` (Nov 16, `DECISIONS.md`, "Track G, the engine's cut-out rig: the details"): a rig read from its rig file and its parts' logs into an M6 skeleton, slots and skin; swapped parts as slot attachments; and a figure seen from several rigged views, with a clip blend and a view cross-fade. The spec is `docs/spec/agent.md`, "The cut-out rig".

### M6.6 What exists today

| Area | What the code does | Where |
| --- | --- | --- |
| Scene hierarchy | Nodes have an optional parent in the same pass and a local transform; drawn transform = parent's × own. Draw order: layer, then tree order. | `engine/render/src/scene.rs:1-14`, `add` at `:327` |
| Interpolation | `begin_step` copies current to previous; `frame(alpha)` blends each node's **local** transform; `Transform::lerp` blends translation and scale linearly, rotation the short way. | `scene.rs:548`, `:805`; `engine/render/src/transform.rs:85-102` |
| Transform types | `Transform { translation, rotation, scale }` and `Affine` live in `engine-render`; `engine-core` has only `Vec2`. | `transform.rs:10`, `:43`; `engine/core/src/vec.rs:15` |
| Visibility, Z, sort roots | `set_visible` hides a subtree; Z adds down the tree; a sort root sorts its whole subtree at its key and "keeps tree order inside". | `scene.rs:511`, `:477`, `:494`; `docs/spec/render.md`, "Z and sorting" |
| Flipbooks (built, untested) | `Clip`, `Player` (one track, `play`, `queue`, `weight` 0 to 1 over a transition), `flipbook::show`. | `engine/core/src/animation.rs:69`, `:298`, `:351`, `:389`, `:406`; `engine/render/src/flipbook.rs:45` |
| State graph | Not built: "The data state graph comes later." | `docs/spec/core.md`, "Animation" |
| Keyed tracks | `Track<T>` (time, value, ease) and `Playhead::sample`. | `engine/core/src/timeline.rs:78`, `:107`, `:257` |
| Deterministic math | `sin`, `cos`, `atan2`, `acos` through pinned `libm` ("the same bits on every target"); `sqrt` from std, correctly rounded; `fast_atan2`. | `engine/core/src/math.rs:1-11`, `:46`, `:81`, `:129` |
| Atlas cells | Each image's cell has a border 2^mip-levels wide "on every side" (16 texels at the default 4 levels). | `engine/render/src/atlas.rs:4-7`, `:26` |
| Memory accounting | `texture_bytes`: blocks × block size × layers, every mip. | `engine/render/src/gpu.rs:472-485` |
| Phone budget test | Look diorama at Medium + output + swapchain + a 64 MiB GI reserve ≤ 350 MB; ROADMAP records 342.1 MB. GI's phone budget is now 72 MiB at Medium 1080p. | `examples/look-test/tests/look_budget.rs:64-120`; `ROADMAP.md`, 3b-P; `docs/spec/gi.md`, "Memory budgets" |
| Meat Grinder IK | `reachArm`: two-bone reach, elbow up, "Out of reach, the arm points at it". | `MeatGrinder-reuse-research/src/death.js:166-181` |
| Meat Grinder ink figures | Canvas paths drawn per joint in outline, fill and shade inks. | `MeatGrinder-reuse-research/src/figure.js:1-44` |

### M6.7 Open questions

**M6-Q13. The data state graph (step 5b), decided "later": build it now?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Now, in wave 2 | States, parameters, conditions, exit time, priority, over the built player (wave 1's 5b). | Agents could author character logic as data. Without a data format yet (M15's TOML-subset parser), it is Rust values either way. |
| B. Later, as decided | After rigs, when M15's format or 3b-D step 6 (3D clips) gives it a second user. | No wasted step before Nov 26. Game code holds idle, walk, flee logic meanwhile. |
| C. Not for harvest-1621 | Off the game's path entirely. | Same as B for this game, but drops the roadmap item's timing. |

**My recommendation: B.** The code-driven player covers a chef's or a turkey's few states; the graph pays off once it is authored as data.

**M6-Q14. Is the ink-figure step (6) needed?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Not for harvest-1621; keep it on the roadmap | | `SPEC.md` lists "vector or ink" among the art styles to reach AAA quality, so a later game may need it. Meat Grinder's figures are canvas paths per joint (`figure.js`), which would ride on step 2's bones. |
| B. Build it now | | A step and a demo spent on a style the game doesn't use. |
| C. Drop it from 3c-A | | Loses the vector variant for future games. |

**My recommendation: A.**

**M6-Q15. Where the rig's pose lives.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Simulation | Skeleton data (shared) and a pose (per entity, hashed) in `engine-core`; a render-sync helper writes scene nodes. | Same as M6-Q1 (decided A): gameplay can read a musket's muzzle or a bow's nock after IK, and replays cover it. Spine splits the same way: stateless "Setup Pose Data" shared by many instances, instance objects holding "the current animated pose". |
| B. Render scene only | Bones are scene nodes, clips write them. | No core types, but IK and muzzle points sit outside the hash, so gameplay can't use them (against roadmap step 4's "so gameplay may use it"). |

**My recommendation: A.**

**M6-Q16. The 2D transform type `engine-core` uses for bones.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Move `Transform` and `Affine` into `engine-core`, re-exported from `engine-render` | One type everywhere. | No behaviour change and no call site changes if re-exported; touches a file the renderer's many users import, while the GI session is editing nearby (merge care). |
| B. A separate core bone transform | Converted in render-sync. | Leaves `engine-render` untouched; two near-identical types and a conversion to test. |
| C. Bones as angle and length only | | Fewest numbers; no per-bone scale (squash and stretch, flips). |

**My recommendation: A** (my judgment: the composition and lerp rules already tested in `engine-render` are what bones need).

**M6-Q17. How a rig maps to scene nodes.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Hierarchy | Each bone a `Group` node, each attachment a child sprite node; the rig root a sort root (M4). | The scene blends each local transform, so joints stay joined between steps. Draw order is tree order, and nothing in the scene reorders or reparents nodes. |
| B. Flat slots | One rig root (a sort root); slot nodes as its children in draw order; each given its bone's pose composed in core. Draw-order keys reorder children (needs a new `Scene` API). | Mirrors Spine: attachments go in slots, slots on bones, and "Slots control draw order" separately from the bone hierarchy. Between steps each slot's composed transform blends on its own, so a fast swing can open a gap at a joint (my estimate: a 30° turn per step on a 40-unit upper arm puts the elbow's chord about 1.4 units off its arc). |
| C. A, with draw-order changes by visibility | A, plus front and back copies of a part (an arm behind or before the body) shown one at a time by sprite swap (M6-Q20). | Keeps A's joints and needs no new scene API; each reorder must be authored as two attachments. |

**My recommendation: C.**

**M6-Q18. What a bone clip keys.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Rotation, translation, scale per bone, plus attachment keys per slot | Sampled through `Track<T>` with its eases; blended by the player's weight (M6-Q8 C, decided): translation and scale linearly, rotation the short way. | Covers cut-out animation; negative scale flips. |
| B. A plus tint and alpha per slot | Spine's slot colour "tints the image attachments it holds". | A blink or a blush without a frame; one more channel to blend. |
| C. B plus shear | | Rarely needed in cut-out art (my judgment). |

**My recommendation: B.**

**M6-Q19. Aiming while walking: a second track, or IK on one track?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. One track plus IK | The clip poses the body; aim and reach constraints (M6-Q21) override the arms with a mix weight. | No track work (M6-Q11 decided one track now). Spine's IK "Mix" "Blends between FK and IK", and Unity's 2D IK "Weight" does the same. |
| B. Tracks now | Spine-style tracks, each mixing over those below. | An upper-body clip over the legs; masks per bone to design and test. |

**My recommendation: A.**

**M6-Q20. Sprite swap.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. A slot holds a list of attachments, one shown | Clips key the index; the game can set it. | Spine: a slot can hold several attachments, "only one attachment can be visible at any given time". DragonBones (third-party runtime docs): a slot shows one display object, chosen by `displayIndex`. |
| B. A plus skins | Named sets of attachments per slot, combinable at run time. | Villager variety from a few rigs (my judgment). Spine skins: animations key placeholders, and "multiple skins are made visible at once to outfit the skeleton"; Unity's Sprite Library resolves a sprite by category and label, and swapped sprites "must have identical skeletons". |
| C. Nothing new | The game calls `set_visual` (exists). | No engine work; no keyed swaps, no variants as data. |

**My recommendation: B.**

**M6-Q21. Which IK solvers.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Aim (one bone) and two-bone only | Aim points a bone, such as a musket, at a target; two-bone places a hand. | Enough for bow and musket (my reading: the gun aims, then each hand reaches its grip). Spine's IK "can constrain one or two bones". |
| B. A plus FABRIK and CCD, as the roadmap lists | Chains for tails, necks, a turkey's head. | Aristidou and Lasenby: FABRIK is "approximately 10 times faster than the CCD method" in their tests and CCD "often produces motion with erratic discontinuities"; a tutorial notes CCD's end-effector bias but calls it "sufficient for small corrections". Unity 2D ships Limb, CCD and FABRIK solvers. |
| C. A plus FABRIK only | | Drops CCD, the weaker of the two in the paper's tests; departs from the Nov 1 roadmap step. |

**My recommendation: B, staged** (aim and two-bone first, for the weapons; then FABRIK; then CCD).

**M6-Q22. IK features.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Bend direction and mix | Spine's two-bone "Positive" bend and keyable mix. | Two-bone with a fixed bend never hyperextends. |
| B. A plus joint angle limits on chains | Per joint, a min and max relative angle. | The FABRIK paper says "Constraints can easily be incorporated"; Unity's 2D IK page says FABRIK is slower per iteration than CCD when rotation limits apply (paraphrase). |
| C. B plus softness and stretch | Spine's softness "slows the bones as they straighten"; stretch scales bones past their reach. | Nicer near full reach; two more settings to test. |

**My recommendation: B.**

**M6-Q23. How solvers compute and stop.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Exactly rounded inside, a tolerance and an iteration cap | Joint positions by `+ − × ÷` and `sqrt` only (FABRIK's algorithm is distances and points on lines: "avoids the use of rotational angles or matrices"; two-bone by circle intersection; CCD's turns from dot and cross over lengths), angles at the end through the engine's `atan2`. Stop under a tolerance or at a cap, both settings. | Each target reproduces itself, and native and Wasm likely match too (both use only correctly rounded operations and pinned libm; my judgment, not required since Nov 4). |
| B. A with a fixed iteration count only | | Fixed cost; wastes iterations on easy targets. |
| C. Angle-based CCD with `fast_atan2` | | Fast; rounding of the approximation enters every iteration. |

**My recommendation: A.** Constraints run in the order the game lists them (Spine's `updateWorldTransform` "applies any constraints" in its own order; here the list is the order).

**M6-Q24. The pack tool's byte report (step 7): measured against what?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. A report only | Bytes of N frames at a given size, per page format (ASTC, BC7, ETC2, PNG), mips and cell borders included, plus the download bytes. No pass or fail. | Honest now. My figures: BC7 is "16 bytes (128 bits)" per "4x4 texels", so 1 byte a texel (ASTC 4×4 the same, my reading); 1,000 frames at 256² in 288² cells with 4 mips is about 110 MB, at 128² about 34 MB, at 512² about 394 MB; uncompressed PNG uploads 4×; normal or six-way maps add two pages laid out like the colour page (up to 3×). |
| B. Pass or fail against a character-art share the owner sets | | A real gate, but the Medium budget test already holds 342.1 of 350 MB with a 64 MiB GI reserve, below GI's 72 MiB budget, so today's headroom is about nothing. |
| C. Against the whole scene's Medium total | A `look_budget`-style test with the game's atlases loaded. | The true check; needs the game's art. |

**My recommendation: A now, then B** once the owner sets the share and the game's frame size (this question also asks: **what frame size and frame count harvest-1621 plans**).

**M6-Q25. Rig authoring in these steps.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Rust values | As clips (M6-Q12 decided A). | No parser. |
| B. Our TOML subset (M15's parser) | | Agents write rigs as data; waits for M15's parser. |
| C. Import Spine or DragonBones JSON | | Uses artists' tools; a JSON parser (rule 4) and their formats' terms (Spine's runtime licence: not confirmed, not opened). |

**My recommendation: A, with B asked when M15's parser lands.**

### M6.8 Dependencies implied

- **No new crate or library** in the recommended options. Q25 C needs a JSON parser (rule 4).
- **M4** (decided): sort roots for rigs; Z for characters in the kitchen.
- **M9** (wave 2): hit zones may follow bones ("how hit zones are authored" is open there).
- **M15**: Q13 and Q25's data format.
- **Q16 A** edits `transform.rs`'s home; every existing golden must stay unchanged.

### M6.9 Proposed steps (each one change, tests written first)

| Step | Change | Tests (written first; run when the owner says) |
| --- | --- | --- |
| 2a. Core transform | Per Q16. | Existing `transform` tests unchanged and passing; every render golden unchanged. |
| 2b. Skeleton and pose | Bones (parent before child, setup local pose), composed world pose, `StateHash`. | Composition equals `Affine::then_local` chains; parent order refused when wrong; a 600-step replay golden. |
| 2c. Bone clips | Per Q18, blended by the player's weight. | Values at keys and between with each ease; weights 0, 0.5, 1; the short way round across ±π; events still destination-only; replay golden. |
| 2d. Rig to scene | Per Q17, render-sync helper. | Recording backend lines per step; at alpha 0.5 a joint's child origin lies on its parent's end; GPU golden of a rig at four times, WARP and lavapipe. |
| 3. Sprite swap | Per Q20. | Keyed swaps at frame times; skin combining order; unknown attachments refused; lines and a GPU golden. |
| 4a. Aim and two-bone IK | Per Q21 to Q23. | Reachable targets met within 1e-9; out of reach points straight at the target (Meat Grinder's `reachArm` rule); bend direction; mix 0 leaves the clip's pose bit for bit; each target reproduces itself. |
| 4b. FABRIK | | Bone lengths kept; root fixed; the paper's unreachable rule; tolerance and cap; limits. |
| 4c. CCD | | As 4b; FABRIK and CCD both reach a set of reachable targets. |
| 4d. IK in the pipeline | Clip, then constraints in order, then world pose. | A musket aimed while walking: replay golden; muzzle point read by gameplay matches the drawn gun. |
| 7. Byte report | Per Q24, in `pack-atlas`. | Bytes equal `texture_bytes` for each format on a fixture; borders and maps counted; download bytes. |

Then 3c-A's gate (a rigged and a flipbook character with replay goldens) and the demo document (rule 9), native and web.

### M6.10 Risks

- **Goldens:** steps add code; only Q16 A moves existing code, guarded by every existing golden.
- **GI:** a rig's parts are ordinary sprites, so they occlude and emit as any sprite does. A swapped emissive attachment changes GI's emitted power (see M7.5).
- **Phone memory:** Q24's figures say 1,000 frames do not fit Medium today at 256² or larger; that's a finding for the game's art plan, not a code risk.

---

## M7 Particles and juice (3c)

Roadmap 3c: particles, splats, shake, flash, slow motion, the spectacle kit; sprite smears and trails for WebGL2; particles as GI emitters with the flicker prototype (research prototype 2); GPU simulation on native compute; distance-field collision for visual-only particles. Checklist traits 3, 16, 17.

### M7.1 What exists today

| Area | What the code does | Where |
| --- | --- | --- |
| Particles | None: the only "emitter" in `engine/*/src` is GI's role. | search, Nov 9 |
| Slow motion, hit-stop | `ScaledClock`: base scale (0 pauses), queued hit-stops, exact splitting. | `engine/core/src/scaled_clock.rs:1-12`, `:58`, `:68`, `:85` |
| Shake hook | `Camera::offset`, "Added to the position last, unclamped (for shake)". `View` has center, zoom and distance, no rotation. | `engine/core/src/camera.rs:47`, `:476`; `scene.rs:114-119` |
| Additive glow | `Color::glow`: premultiplied with alpha 0, light added over what's beneath. | `engine/render/src/color.rs:65-69` |
| GI roles | A glow sprite emits its art on any GI layer but `none`; an emitter node its colour. | `engine/render/src/gi/internal.rs:896-943` |
| GI settle | `gi_light_power` = Σ emitting instances' colour × quad area + lights' colour; a change over 1% marches every level for 16 frames. "Moving a light or an ember keeps it; switching one changes it." | `internal.rs:121-170`; `renderer.rs:8187`, `:8354`, `:8898-8900` |
| Small glowing shapes | Up to 256 a domain become analytic discs, if a shape or a whole `load_atlas` image, radius ≤ 2 GI texels; "Packed pages' images ... aren't known, and stay as they were". | `docs/spec/gi.md`, "Small glowing shapes"; `internal.rs:216` |
| Point lights | Karis falloff, cone, height; K2 takes up to 2,047 a domain. | `engine/render/src/light.rs:33-60`; `gi.md`, P1 |
| Heat shimmer | `Visual::Distortion` with a drifting `Haze`. | `scene.rs:71-91`; `engine/render/src/distortion.rs:19` |
| Motion blur | Native and WebGPU only; WebGL2 ignores it ("sprite smears in 3c"). Items carry previous and current transforms. | `DECISIONS.md`, "Motion blur"; `scene.rs:159` |
| Compute | `Capabilities::compute` on WebGPU and native; "no engine compute API yet: it comes with its first real user". | `gpu.rs:37-38`, `:184-202`; `render.md`, "Tiers" |
| Instances | A sprite instance is 36 f32, 144 bytes. | `engine/render/src/batch.rs:46-66` |
| Cost tools | CPU coverage report, GPU overdraw view, `FrameCost`. | `engine/render/src/coverage.rs:1-10`; `render.md`, "Coverage and overdraw" |
| Noise, RNG, hash | Value noise in `pen` (render only); PCG streams; stateless SplitMix hashes. | `engine/render/src/pen.rs:154`; `engine/core/src/rng.rs:25`; `engine/core/src/hash.rs:1-12` |
| Meat Grinder | Gore pool: fixed typed arrays, "nothing is created during play", oldest splat then oldest drop recycled; drops stop dead as splats at their floor. Shake: a decaying pair of sines; flash: a decaying alpha. | `MeatGrinder-reuse-research/src/gore.js:1-131`; `MeatGrinder/src/gore.js:1-30` (sliding, sticking, splash rings); `death.js:1256-1272` |

### M7.2 Open questions

**M7-Q1. Where M7 lives.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. A new crate `engine-fx` | `SPEC.md`'s layer 4, "Juice and FX". Simulation, emitters, splats, presets; drawing through a small `engine-render` addition; shake beside the camera in `engine-core`. | A pure, headless crate; a new crate is the owner's call (`SPEC.md`, "Open: each crate"). |
| B. Simulation in `engine-core`, drawing in `engine-render` | As animation does. | No new crate; puts visual-only state in the gameplay crate. |
| C. All in `engine-render` | | Close to drawing; mixes simulation into the renderer crate. |

**My recommendation: A.**

**M7-Q2. Are particles in the simulation hash?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Visual only | Stepped on the fixed step in scaled time, seeded by the game, outside the hash. | `SPEC.md`: visual effects "may differ slightly between GPUs"; gameplay stays on the CPU. Each target still reproduces its own renders. |
| B. Hashed | Like the flipbook player. | Gameplay could read particles (Meat Grinder counts landed drips per tag); every effect change moves replay hashes. |
| C. A, with an opt-in hashed pool | For a game that reads its particles. | Two modes to test. |

**My recommendation: A.**

**M7-Q3. How particles reach the renderer.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. A scene node each | No new render code. | Thousands of `World` entries and draw items a frame; per-node interpolation. |
| B. Particle sets | A node whose visual is a set (positions, sizes, rotations, tints, frames), drawn as one batch of instances in its layer, interpolated between steps like a node. | One new batch source; GI batching, coverage, lint and sorting see it through the same item loop (my reading of `batch.rs`). |
| C. A now, B later | | Fast start; the first demo's cost isn't the real one. |

**My recommendation: B.**

**M7-Q4. CPU or GPU simulation, by tier.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. CPU everywhere for now | One path; GPU sim later on a measured need. | Godot: CPU particles have "lower performance when using large amounts of particles" but "may perform better on low-end systems"; Unreal: "For emitters with a small number of particles a CPU sim may be better suited", and "a simulation of 1 particle can potentially take up the same resources as one with 64". Unity's CPU system: "Thousands". |
| B. CPU on WebGL2, GPU compute on WebGPU and native | Compute exists on both since 3b-P step 2; Safari 26's WebGPU "adds compute shaders". | Most capacity; two simulations to keep alike (research 4.5: "doubles the particle code"), and it designs the engine's first compute API. The WebGPU particles sample runs 50,000 particles from a compute pass into instanced quads. |
| C. CPU on web, GPU on native only | As the roadmap words it. | Native's look improves; the web never gets it. |

**My recommendation: A for harvest-1621, then C** (native first, per the Nov 4 rule) as its own step once trait 17's measurement shows the need.

**M7-Q5. The emitter model.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. One settings struct | Rate and bursts, lifetime ranges, shape (point, circle, box, line), velocity cone, gravity, drag, size, colour and alpha over life as `Track`s with `Ease`, spin, a flipbook over life (M6's one image a frame), world or emitter space, speed scale. | Small, testable, Rust values (M15's format later). Godot and Niagara have the same knobs: `local_coords`, Niagara's "Local Space", `speed_scale` ("`0` can be used to pause"). |
| B. A module stack | An ordered list of operations per emitter, Niagara- or Unity-style. | Composable; more surface. |
| C. Sub-emitters on top of A | A particle's death or collision spawns another emitter. | Godot's `sub_emitter`; needed for a splash ring or a puff then feathers (my judgment). |

**My recommendation: A, with C.**

**M7-Q6. Randomness.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. A PCG stream per emitter | Seeded by the game (Niagara: "an emitter-based seed for the deterministic random number generator"; Godot `use_fixed_seed`). | Simple; values depend on spawn order. |
| B. A counter hash | Each value = hash(seed, particle serial, attribute), with `engine-core::hash`. | Order-free, and a GPU path can compute the same spawn values (my judgment). |

**My recommendation: B.**

**M7-Q7. Pools and caps.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Fixed capacity per emitter | Oldest recycled when full (Meat Grinder's pool). | No allocation in play; a burst can cut off its own oldest. |
| B. A plus a scene cap per quality tier | Spawns scaled down past the cap. | Niagara's scalability can "scale down the number of particles being spawned" per level and platform. |

**My recommendation: B.**

**M7-Q8. Particle counts within the phone floor.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Set caps now | | Fast, but guessed. |
| B. Measure, then the owner sets caps | Trait 17: 1, 10, 100, 1,000 emitters on each tier, with `FrameCost`, the overdraw view and GPU timers; provisional caps until then. | GI already costs 30–74 ms at Medium on the Arc (`DECISIONS.md`, "3b-GI's cost"), so there's no frame time to spare. My figures: 2,000 instances upload 288 KB a frame; 200 smoke quads of 128 px cover about 2.8 screens at 1080p × 0.75. |

**My recommendation: B.**

**M7-Q9. Sorting particles.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. A set sorts as one item | At its node's key (M4); inside, oldest or youngest in front. | Unity's sort modes include "Oldest in Front" and "Youngest in Front". Steam rising past a counter switches sides as a whole. |
| B. Per particle in sorted layers | | Correct in the three-quarter kitchen; breaks one batch into many. |

**My recommendation: A.**

**M7-Q10. How fire lights the scene (wave 3).**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Particles as glows into GI | Today's rule: glow sprites emit their art. | Flat in emitter count (research 4.5), but past 256 small shapes, or from packed pages, small embers "can show the pattern" GI's disc rule exists to avoid. |
| B. A few point lights per emitter | Lights follow chosen particles or the emitter, with intensity over life. | INSIDE: "point lights specifically for our particles" (research 4.5). Unity's Lights module: a ratio of particles, "Alpha Affects Intensity", and "Maximum Lights" to avoid "an enormous number of lights". Cheap and controllable. |
| C. Both | Embers glow, the fire's body casts a light. | Most like the reference; both costs. |
| D. Neither | Bloom only; GI ignores particles. | Fails trait 16 ("Effects light the scene"). |

**My recommendation: B for harvest-1621, decided after prototype 2** measures A and C on the glassworks.

**M7-Q11. GI's settle under flickering effects (wave 3; GI session's code).**

Any flicker over 1% (a fading ember, a spawn, a pulsing light) restarts GI's 16-frame full march, so a burning fire keeps every level marching and loses the "levels 3 and up every other frame" saving, measured at 18–28% of GI time at Medium (`DECISIONS.md`, "3b-GI's cost"). Wave 1 expected the same of emissive flipbooks; by the code, a frame change counts only when its quad size or tint changes, since the power is tint × area, not the art (`internal.rs:132-170`). Particles spawn, die and fade, so they do count.

| Option | What | Trade-off |
| --- | --- | --- |
| A. As today | | Correct bounce; full GI cost while any fire burns. |
| B. Declared means | An emitter or light marked flickering counts its declared mean power, so flicker doesn't resettle but lighting or putting out a fire does. | Keeps the saving; upper levels lag flicker by a frame (they already lag one frame). |
| C. Hysteresis | A change must hold for N frames, or exceed a wider threshold. | No new API; a slow fade may never trigger. |
| D. Measure first | Prototype 2 on the glassworks, then choose. | One measuring step. |

**My recommendation: D, expecting B.**

**M7-Q12. Particle collision.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Planes and floors | A floor per emitter or particle (Meat Grinder's `floor`), plus kill planes. | Deterministic, cheap; enough for splashes and feathers landing (my judgment). |
| B. Against M8's solids, on the CPU | | Matches what gameplay collides with; costs per particle per solid. |
| C. GPU distance field | Godot's 2D particles "can optionally collide with LightOccluder2D"; research 4.4 proposes GI's field. | Only with a GPU simulation (Q4). |

**My recommendation: A now, C with the GPU path.**

**M7-Q13. Splats.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Long-lived particles in a pool | Meat Grinder's splats; oldest recycled. | No new targets; a cap on marks. |
| B. Painted into a persistent target | | Unlimited marks; a 1080p RGBA8 target is 8.3 MB (computed) on a phone already at its budget. |

**My recommendation: A.**

**M7-Q14. Smears and trails for WebGL2.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Stretched particles | Stretch along velocity. | Unity's Stretched Billboard "Stretches particles proportionally to their speed". Particles only. |
| B. Ribbon trails | A trail per particle or per node (an arrow), with width and colour over the trail. | Unity's Trails module ("Minimum Vertex Distance", "Die With Particles"); Godot "particle trails using a mesh skinning system". Arrows and shot in flight. |
| C. Node smears | Any node drawn stretched between its previous and current transforms where motion blur is off. | Covers characters on WebGL2; a new draw path. |
| D. Authored smear frames | Drawn in flipbooks; no engine work. | Research: "A good smear can sell your motion" (the 80.lv source in research section 2.2). |

**My recommendation: A and B, plus D for characters.**

**M7-Q15. Screen shake.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Trauma | Hits add trauma 0 to 1, which decays; shake = trauma^p × the maximum, driven by smooth noise; translation now through `Camera::offset`, rotation once `View` has one. | Bevy's example, which follows Eiserloh's GDC 2016 talk: "Camera shakes don't feel punchy when they go up linearly, so we use an exponent of 2.0". The talk's own formulas: not confirmed (the Vault page lists only "camera shake"). |
| B. Decaying sines | Meat Grinder's `shakeOffset`. | Already shipped; less organic on repeated hits (my judgment). |
| C. A plus a player setting | A shake scale passed in by the game, 0 turning it off. | An accessibility setting the game owns (my judgment). |

**My recommendation: C**, in `engine-core` beside the camera, with noise there (today's noise is in `engine-render`).

**M7-Q16. Flash.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Screen flash | A screen-pass rectangle with alpha over time (Meat Grinder's `flashAlpha`). | No renderer change. |
| B. A node's hit flash | A per-node mix toward a colour. | The classic hit read; a new instance field (144 bytes today) and shader change, which may meet WebGL2's vertex-attribute limit (not checked). |
| C. Both | | |

**My recommendation: C**, B behind a check of the attribute count first.

**M7-Q17. Which clock effects run on.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. The game's scaled clock | Effects freeze in a hit-stop and slow in slow motion. | One clock. |
| B. A per emitter, real time as an option | | UI sparkles keep moving through a pause (my judgment). |

**My recommendation: B.**

**M7-Q18. What "the spectacle kit" is.** No document defines it (`SPEC.md` layer 4 names it; principle 4 adds "title cards").

| Option | What | Trade-off |
| --- | --- | --- |
| A. Presets | One call fires a named bundle: hit-stop, shake, flash, particle bursts, an audio event (M3). | harvest-1621's "cartoon puff when an animal is hit" is one preset. |
| B. Title cards | Meat Grinder's `cardLook` (source map). | "Day 3" cards (my judgment). |
| C. Both | | |
| D. Defer | | |

**My recommendation: A now, B later.**

### M7.3 Dependencies implied

- **A new crate** `engine-fx` (Q1 A); no new library in the recommended options.
- **The engine's first compute API** if Q4 B or C.
- **M3** (audio events for presets), **M4** (sorting sets), **M6** (flipbooks over life), **M9** (trails on projectiles; hit events trigger presets).
- **The GI session** owns `gi/` and `renderer.rs`: Q10 and Q11's work is wave 3 and needs that session's settle code.

### M7.4 Proposed steps (each one change, tests written first)

| Step | Change | Tests (written first; run when the owner says) |
| --- | --- | --- |
| 1. CPU particles | Emitters, pool, spawning, motion, curves over life, Q5 to Q7. | Spawn counts exact over steps (rate accumulator); one long step spawns as many small ones do; recycling order; dt 0 changes nothing; a hit-stop freezes; a per-target state-hash golden. |
| 2. Particle sets | Q3 B. | Recording-backend lines; instance counts; interpolation at alpha 0.5; coverage counts them; GPU goldens of fire, smoke and steam on WARP, lavapipe and SwiftShader. |
| 3. Shake, flash, clocks | Q15 to Q17. | Trauma decay exact; noise repeatable; scale 0 gives no motion; flash curve; a screen-flash golden. |
| 4. Stretch and trails | Q14. | Stretch length = speed × scale; trail vertex spacing and expiry; goldens on WebGL2 (SwiftShader). |
| 5. Splats and floors | Q12 A, Q13 A. | Landing makes a splat; recycling; golden. |
| 6. Presets | Q18. | One call fires each part, in order; replay golden of a hit. |
| 7. Counts | Q8 B. | Bench of 1 to 1,000 emitters per tier; a new phone-budget test with particle art loaded. |
| 8. Wave 3: GI | Prototype 2, then Q10 and Q11. | Settle frames with a steady flickering fire; trait 16's golden: a burst brightens a lit wall. |
| 9. Later: GPU path | Q4. | GPU against CPU within a tolerance on WARP and lavapipe; equal spawn values through Q6 B. |

Then the demo document (rule 9), native and web.

### M7.5 Risks

- **Goldens:** steps 1 to 7 add draw paths and leave existing scenes alone. Q16 B changes the sprite instance layout, which every pixel golden draws through; its zero must draw exactly as today.
- **GI cost:** without Q11, any fire on screen costs the full march at all times (18–28% more GI time at Medium). Embers on packed pages can't become discs and draw as blocky emission. A fire in one layer group lights another only through an M11 injection, at that injection's art strength, which games set low.
- **Phone memory:** particle art is small (a 16-frame 128² fire flipbook is about 0.55 MB in BC7 with borders and mips, computed). Instance buffers are under 1 MB. Persistent splat targets (Q13 B) and any GPU state are the risks, and the Medium test has no headroom (M6-Q24).
- **Overdraw:** soft smoke is fill-bound on phones; the coverage report and the overdraw view measure it in step 7.

---

## Sources

Opened Nov 9, 2026.

- Spine, Runtime architecture (setup pose data, instances): http://esotericsoftware.com/spine-runtime-architecture
- Spine, Basic concepts (bones, slots, attachments): http://esotericsoftware.com/spine-basic-concepts
- Spine, Skins: http://esotericsoftware.com/spine-skins
- Spine, IK constraints (one or two bones, bend, mix, softness, stretch): http://esotericsoftware.com/spine-ik-constraints
- Spine, Runtime skeletons (`updateWorldTransform`, attachments, skins): http://esotericsoftware.com/spine-runtime-skeletons
- DragonBones `Slot`, pixi-dragonbones-runtime (a third-party port's API reference): https://h1ve2.github.io/pixi-dragonbones-runtime/api/8.x/classes/Slot
- Unity 2D Animation 10.1, 2D IK (Limb, CCD, FABRIK, Weight): https://docs.unity3d.com/Packages/com.unity.2d.animation@10.1/manual/2DIK.html
- Unity 2D Animation 10.1, Sprite Swap: https://docs.unity3d.com/Packages/com.unity.2d.animation@10.1/manual/SpriteSwapIntro.html
- A. Aristidou, J. Lasenby, "FABRIK: A fast, iterative solver for the Inverse Kinematics problem", *Graphical Models* 73 (2011) 243–260 (PDF copy): https://perso.liris.cnrs.fr/alexandre.meyer/teaching/master_charanim/M2_3_video_IK_Procedurale/FABRIK.pdf. CCD's origin, Wang and Chen, IEEE Transactions on Robotics and Automation 7(4) (1991) 489–499, is cited there and was not opened.
- Vulkan tutorial, FABRIK (CCD comparison): https://docs.vulkan.org/tutorial/latest/Advanced_glTF/Procedural_Animation_IK/03_fabrik.html
- Godot, GPUParticles2D: https://docs.godotengine.org/en/stable/classes/class_gpuparticles2d.html
- Godot, 2D particle systems: https://docs.godotengine.org/en/stable/tutorials/2d/particle_systems_2d.html
- Unreal, Niagara emitter settings (Determinism, Random Seed, Local Space, Sim Target): https://dev.epicgames.com/documentation/en-us/unreal-engine/emitter-settings-reference-for-niagara-effects-in-unreal-engine
- Unreal, Niagara scalability and best practices: https://dev.epicgames.com/documentation/unreal-engine/scalability-and-best-practices-for-niagara
- Unity 6, Choosing your particle system: https://docs.unity.com/en-us/engine/current/manual/visual-effects/particle-systems/choosing-your-particle-system
- Unity 6000.0, Trails module: https://docs.unity.com/en-us/engine/6000.0/manual/visual-effects/particle-systems/particle-system-modules/part-sys-trails-module
- Unity 6000.0, Lights module: https://docs.unity.com/en-us/engine/6000.0/manual/visual-effects/particle-systems/particle-system-modules/part-sys-lights-module
- Unity 6000.0, Renderer module (Stretched Billboard, sort modes): https://docs.unity.com/en-us/engine/6000.0/manual/visual-effects/particle-systems/particle-system-modules/part-sys-renderer-module
- WebGPU samples, particles (`main.ts`): https://github.com/webgpu/webgpu-samples/blob/main/sample/particles/main.ts
- WebKit, "News from WWDC25: WebGPU, WebXR, and more": https://webkit.org/blog/16993/news-from-wwdc25-webgpu-webxr-and-more/
- GDC Vault, Squirrel Eiserloh, "Math for Game Programmers: Juicing Your Cameras With Math" (GDC 2016): https://www.gdcvault.com/play/1023557/Math-for-Game-Programmers-Juicing
- Bevy, 2D screen shake example: https://bevy.org/examples/camera/2d-screen-shake/
- Microsoft, BC7 format: https://learn.microsoft.com/en-us/windows/win32/direct3d11/bc7-format

Tried and not used: andreasaristidou.com (certificate error), ScienceDirect and academia.edu (HTTP 403), dblp (bot wall), docs.egret.com for DragonBones (connection refused, so DragonBones is cited from a third-party port), the W3C WGSL spec's accuracy section (too long to reach), the WebGPU samples landing page (no sample text).
