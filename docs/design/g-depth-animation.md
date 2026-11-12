# Track G: depth and sorting (M4), animation steps 1 and 5 (M6): design questions

**Status: Open.** Written Nov 9, 2026 for the owner to answer before either module is built (`CLAUDE.md` rule 2). Nothing here is decided until the owner answers and the answer is recorded in `DECISIONS.md`. The modules come from `docs/design/game-modules-plan.md` (approved Nov 9), wave 1. Labels: a fact about another engine, API or paper cites the page opened for it (Sources, at the end); "not confirmed" means I couldn't open a page that says it; "my judgment" and "my recommendation" are my own design opinions.

What the game needs (harvest-1621, from the plan): a first-person 2.5D diorama hunt with free roaming in a small area (the camera itself is M5, wave 2, built on M4); an angled three-quarter kitchen that needs a depth sort; animated sprite characters; hand-painted art lit by GI; web and phone browsers (WebGL2 baseline, WebGPU where present) at the 1080p60 phone floor. The modules must stay general: the boundary test is that the metroidvania could use them unchanged, with only settings passed in.

Working rules that apply (`DECISIONS.md`, 2026-11-09, "Track G working rules"): tests are written first but not run until 3b-GI is code complete, and those commits are marked untested; track G shares the GI session's working tree and branch, each commit staging only its own files.

---

## M4 Depth, Z and sorting

Roadmap: 3b-C step 4 (perspective parallax layers: a depth per layer group under a perspective view, art-directed factors kept), 3b-D step 1 (depth targets per layer group and an opaque depth-tested pass, with the sorting-policy prototype first), 3b-D step 2 (Z on nodes, sorting policy, depth-aware fog and blur). Research: `docs/research/aaa-2d-features.md` sections 4.11 A and B, and prototype 11 in section 5.4.

### M4.1 What exists today

| Area | What the code does | Where |
| --- | --- | --- |
| Draw order | Decided Oct 31 ("Render API"): by integer layer, ties in tree order (depth-first, parent before children, insertion order). | `DECISIONS.md` row "Render API (Phase 3a step 1)"; `engine/render/src/scene.rs:10-12` |
| How it's built | `pass_frame` walks the tree depth-first into `items`, then `items.sort_by_key(\|item\| item.layer)`. Rust documents `sort_by_key` as stable ("preserving initial order of equal elements"), which is what keeps tree order inside a layer. | `scene.rs:600-666`, the sort at `:655` |
| Z | None. `Node` has a layer, a 2D `Transform` (translation, rotation, scale) and nothing toward the viewer. `GiNode::height` exists, but only for GI's height-aware domains. | `scene.rs:192-207`; `engine/render/src/transform.rs`; `engine/render/src/gi/mod.rs:543` |
| View | `View { center, zoom }`; `matrix` is a 2D affine (zoom, then center at the viewport's middle). No rotation, no perspective. | `scene.rs:107-139` |
| Parallax | `LayerGroup { layers, scale, parallax, zoom, blur, bloom, ambient_occlusion }`. `view()` multiplies the camera's center by `parallax` and its zoom by `zoom`: orthographic and art-directed (decided Oct 31). | `engine/render/src/groups.rs:39-85` |
| Splitting | `split` gives each group its own `Frame` with its view (and its views at both steps, for motion blur); layers outside every group become implicit groups. | `groups.rs:162-231` |
| Depth buffer | Every pipeline is compiled with `depth_stencil: None`; no pass has a depth attachment. | `engine/render/src/renderer.rs:5223`; `present.rs:221` |
| Instances | `Instance` is 144 bytes of f32: affine, UVs, tint, fog, fog ramp, light, sway, motion. Sprites use 10 vertex attributes, meshes 11 (3 per vertex, 8 per instance). wgpu 30.0.1's WebGL2 limits: 16 vertex attributes and a 255-byte stride. So there is room for a Z attribute on WebGL2. | `engine/render/src/batch.rs:40-66`; `renderer.rs:5680-5740` |
| Batching | Consecutive sprites on one page form one instanced draw. Anything else breaks the batch, and the decided order is never changed. A sort that interleaves pages adds draws. | `docs/spec/render.md`, "Batching"; `batch.rs:679` |
| Fog | Per layer, by world height in the layer's own space, applied per instance in the sprite, mesh and text shaders. Nothing depends on depth. | `engine/render/src/fog.rs:1-60`; `docs/spec/render.md`, "Blur and fog" |
| Blur | Per group (a Gaussian over the group's target). This is the only depth of field today. | `groups.rs:7-10`, `:233-265` |
| Motion | The per-vertex step motion comes from the previous and current affines through each group's views at both steps. | `engine/render/src/motion.rs:71-86`; `groups.rs:181-182` |
| Order-dependent consumers | The coverage report walks items front to back in draw order. Halos draw just before their node ("over whatever was drawn before"). GI's inject pass blends albedo "over" in batch order. Emission (add) and transmittance (multiply) don't depend on order, apart from float rounding. | `docs/spec/render.md`, "Coverage"; `docs/spec/gi.md`, M8; `renderer.rs:2116`, `:6547` |

**How GI meets layer groups today** (`docs/spec/gi.md`):
- Each group a `GiDomain` names gets its own domain, made from the group's own 2D view (`renderer.rs:7957`).
- Light crosses groups only by injection: `inject`, or `inject_at` with a gap in world units the game sets, mapped between groups through their affine views by `gi_across` (`gi/internal.rs:13-27`; M11).
- Height-aware domains (M10), "for top-down and isometric games", treat `GiNode::height` as height toward the viewer.

Two facts matter for M4:
1. **GI assumes affine views.** `gi_across` inverts a 2×3 affine, and `domain` takes a `View` with a center and a zoom (`gi/internal.rs:48-74`). Any projection that isn't affine per group breaks both.
2. **The domain's size follows the view's zoom continuously.** The texel rounds the zoom to a power of two, but the size is `ceil(2 · half / texel) + 1`, with `half` from `view.zoom` (`gi/internal.rs:55-63`). Today a group's zoom is the camera's zoom times a constant, so this only bites while the camera zooms. A zoom derived from depth under a moving (dollying) camera changes every frame. `docs/spec/gi.md` ("Domains and GI batching") says a changed size drops the targets and the bounce history. My reading of the code, not measured: dollying through depth, which M5 needs, would rebuild GI's bounce every frame unless the domain's size is held.

**The geometry of a depth per group** (standard pinhole projection; the derivation is mine). Take a camera at distance D in front of the playfield plane (depth 0) and a layer at depth d behind it. The layer appears at scale s = D / (D + d), and it scrolls by s times the camera's motion. Today's group view gives `zoom·zf·p − zoom·zf·parallax·c`.
- **Perspective** (art at its world size, so far things look smaller) is `zf = s` with `parallax = 1`. That is the same as today's zoom factor s with parallax s, applied to a group's world.
- **Art-directed parallax** (art keeps its painted size and only scrolls slower) is `zf = 1`, `parallax = s`. This is what the M1 layered reference used: "parallax = 64 / (64 + depth)" (`DECISIONS.md`, "3b-GI M1 step 2d").
- **What perspective adds** beyond what groups can already express:
  1. Factors that come from the camera, so a dolly (changing D) rescales each depth by a different amount, where today's zoom scales every group alike.
  2. Z per node inside a group (M4-Q4).

### M4.2 Open questions

**M4-Q1. How does a group's depth relate to its art-directed factors (3b-C step 4)?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Depth replaces factors | A group sets either a depth (factors computed from the camera) or factors (as today), not both. | Simplest. Loses per-layer tuning on a depth group, which the research calls "often preferred to physically correct parallax" (4.11 A, citing Ori). |
| B. Depth times factors | A group with a depth gets (parallax, zoom) from the camera each frame, multiplied by its own factors (default 1). | Keeps "art-directed factors kept" (the roadmap's words) literally. One more thing to explain. |
| C. Depth sets scroll only | Depth gives parallax = s. Art keeps its painted size and zoom stays a factor. | Matches the M1 reference and painted backdrops. Not true perspective: a dolly can't shrink far layers. |

**My recommendation: B.** Factors default to 1, so a depth group is true perspective. A painted backdrop sets `zoom = 1/s` to keep its painted size, or uses C's behaviour through B.

**M4-Q2. What camera parameter drives perspective?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. `View::distance` | D from the camera to depth 0 in world units. Zoom stays a field-of-view zoom, as today. Moving D is a dolly. | Small change. Gives M5 the dolly it needs. The engine `Camera` grows one field later (3b-C's "camera API" step). |
| B. A 3D camera position plus a field-of-view angle | The camera has (x, y, z) and a vertical FOV. | The most general, and closest to M5. A bigger API break: `View`, `Camera` and every test that builds a `View`. |
| C. Fixed D per scene | Factors are computed once from depths and never change. | Equivalent to today plus a helper; no dolly. M5 couldn't move through depth. |

**My recommendation: A.** A `View` without a distance behaves exactly as today, so no golden changes. Groups whose depth puts them at or behind the camera (D + d ≤ a near limit) are not drawn.

**M4-Q3. Where does Z live on nodes (3b-D step 2)?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. `Scene::set_z(handle, z)` | A per-node Z that adds down the tree like a transform and is blended between steps like one. Default 0. | Leaves `Transform` and its many callers alone. Children of a character share its depth. |
| B. Z in `Transform` | translation becomes (x, y, z). | One place for position. Ripples through `Transform`, `Affine`, `Lerp` and every test that builds one. |
| C. Z per layer only | Layers become depth slots. | No new state, but no continuous depth, so the kitchen can't sort a walking chef. |

**My recommendation: A.**

**M4-Q4. Does a node's Z project (scale and shift) inside its group, or only order it?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Order and depth test only | Every node in a group projects with the group's depth. Z only sorts or depth-tests. | Cheapest. GI is unchanged, since the group stays one plane. The hunt's trees at many depths would each need their own group, and each GI group's domain "adds most of one domain's cost" (`docs/spec/gi.md`, M11: 1 group about 31–37 ms, 3 groups 55–61 on the Arc at Medium 1080p). |
| B. Billboard projection | Opt-in per group. A sprite at Z draws at scale D / (D + d_group + z), shifted toward the vanishing point, still facing the camera. Each item's map stays a 2D affine, so `Instance` and the shaders are unchanged. | Lets one group hold a field of trees and animals at depth, which is what M5's free roaming needs. GI still treats the group as one plane: nodes inject where they appear on screen, but light between them ignores their Z (my judgment of the consequence). |
| C. Full projective cards | Ground planes and tilted cards need a non-affine (homography) map per item. | A new instance layout and new shader maths. It breaks `gi_across` and `domain`, which assume affine views (M4.1). This belongs with M5's own questions. |

**My recommendation: B, opt-in per group, with C left to M5.**

**M4-Q5. The sorting policy: which one(s), and is it chosen from the prototype?** (The plan's open item; 3b-D step 1 says the prototype comes first.)

| Option | What | Trade-off, sources |
| --- | --- | --- |
| A. Painter's sort by key | Within a layer: a sort key (M4-Q6), then tree order. Everything stays premultiplied and blended; no depth buffer. | Godot's `y_sort_enabled` ("child CanvasItem nodes with a higher Y position are rendered in front"; nodes sort "only if they are on the same z_index"). Unity sorts within a sorting layer and order "by calculating their distance from the camera", or along a custom Transparency Sort Axis: (0, 1, 0) "useful for top-down games", (1, 1, 0) for isometric. It keeps soft painted edges exact. It can't order objects that interpenetrate or overlap in a cycle. |
| B. Depth buffer plus sorted translucency | Opaque and cutout cores write depth; translucent items sort back to front with the depth test on and depth writes off. | The standard pattern for solid then transparent geometry (not confirmed from a primary source: the Khronos wiki page refused the fetch). Bevy's 2D core pipeline has binned `Opaque2d` and `AlphaMask2d` phases beside a sorted `Transparent2d`, where items are ordered by view-space Z. Gains nothing for glows and fog, which are translucent (research 4.11 B). Costs a depth target per group (M4-Q9). |
| C. Weighted blended OIT | Replaces "over" with a commutative weighted sum; one pass, no sort. | McGuire and Bavoil, JCGT 2013. Its co-author: "The primary limitation of the technique is that the depth weight has to be tuned for the content." Approximate occlusion on soft painted overlaps; my judgment is that it's wrong for the hand-painted bar. |
| D. A now, B opt-in later | A is the default policy and needed anyway (B's translucent pass sorts by the same key). B becomes a per-group option after the prototype. | Two paths to test. Only B needs new GPU state. |

**My recommendation: D.** Run the prototype first, as the roadmap says, on two scenes: a kitchen-like three-quarter room and a hunt-like depth field. Measure wrong overlaps, draws, GPU time and memory for A and B. The owner picks B's fate from the results, and A is built either way.

**M4-Q6. What is the sort key?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. An axis | Each layer group (or layer) has a sort axis, and key = axis · the node's sort point (Unity's custom axis). | One setting covers top-down, three-quarter and isometric. No per-node work. |
| B. Explicit Z only | The game computes Z from y itself (M4-Q3). | Fully general, but every game repeats the same code. |
| C. Z if set, else the axis | Both: Z wins where a node sets it. | Covers jumps (Z apart from feet) and plain walking. |

**My recommendation: C.**

**The sort point, as a sub-question:**
- Godot sorts by the node's Y position and gives tiles a `y_sort_origin` ("Vertical point of the tile used for determining y-sorted order").
- Unity sorts by a sprite's Center by default, or its Pivot.

My recommendation: the node's origin. The game already places a sprite's anchor at its feet, so no new field is needed.

**M4-Q7. What sorts as a unit?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Every item | Each drawn item sorts on its own key. | A character made of parts (bones come in 3c-A step 2) can interleave with a counter. |
| B. Sort roots | A node marked as a sort root sorts its whole subtree at its own key, and the subtree keeps tree order inside. | Unity's Sorting Group: "Unity treats all Renderers that belong to the same Sorting Group as a single layer", with one distance for the group from its root. Godot's y-sort applies to "this and child CanvasItem nodes". |

**My recommendation: B,** with every root node a sort root by default when the layer sorts.

**M4-Q8. Long objects that one sort point can't order (a long counter, a table the chef walks around).**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Split the art | Split into pieces, each with its own sort point. | No engine work. Puts a rule on art and the asset pipeline (M15). |
| B. Segment keys | A node sorts as a line segment on the floor, not a point (my idea; no engine source found). | Handles walk-around furniture. Not a total order in general, so it needs a tie rule and tests for cycles. |
| C. Depth buffer | Use M4-Q5 B per pixel for such props, drawn as opaque cutouts. | Exact for opaque cores. Soft edges remain order-dependent. |

**My recommendation: A now,** with a scene-lint check later that flags a sorted node whose box spans another's sort point (my judgment). Revisit B or C after the kitchen prototype.

**M4-Q9. Depth targets (if B is built): format, MSAA and lifetime.**

Wgpu 30.0.1's `Depth16Unorm`, `Depth24Plus` and `Depth32Float` need no device feature.

| Option | What | Trade-off |
| --- | --- | --- |
| A. `Depth24Plus`, shared, discarded | One depth target per size and sample count, shared by groups (they draw one after another, as MSAA colour targets are shared today), stored as discard after each pass. | Least memory. Nothing can read depth later, so depth-aware effects use per-instance Z (M4-Q11). |
| B. Kept per group, readable | `Depth32Float` per group, kept for later passes. | Allows per-pixel depth fog and DoF. WebGPU has no resolve target on a depth attachment (MDN lists none), so an MSAA group needs its own depth resolve. That is more memory. |
| C. `Depth16Unorm` | As A, at half the bytes. | Saves memory on phones. Precision is enough for a few hundred sort slots (not confirmed; would be measured in the prototype). |

My estimates, assuming 4 bytes a texel for `Depth24Plus` (wgpu guarantees only "at least 24 bit"): 8.3 MB at 1080p, and 33 MB with 4× MSAA. ROADMAP records the Medium tier at 342.1 MB of the phone's 350 MB GPU share (`ROADMAP.md:97`), so per-group depth won't fit there.

**My recommendation: A, or C if the prototype shows 16 bits suffices.**

**M4-Q10. Alpha in an opaque depth pass.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Alpha test | Discard below a threshold and write depth. Drawn again, depth-tested, in the sorted pass for the soft fringe. | Two draws per cutout. |
| B. Alpha to coverage | With 4× MSAA, wgpu's `alpha_to_coverage_enabled` "produces another sample mask per pixel based on the alpha output value". | One draw, 4 coverage levels. At 1 sample it is effectively a test (my reading). |
| C. Sprites stay translucent | Only nodes the game marks opaque (props, future 3D) write depth. Painted sprites always go through the sorted pass. | Keeps hand-painted edges exact. B's benefit then applies only where marked. |

**My recommendation: C, plus B on marked nodes in 4-sample groups.**

**M4-Q11. Depth-aware fog.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Per instance by Z | Batching computes each instance's fog from its depth (group depth + Z), as it computes per-layer fog today, in the existing fog fields. | Works on WebGL2 and needs no depth read. Constant across one sprite. |
| B. Per pixel from a depth buffer | A post pass reads the depth. | Needs M4-Q9 B's readable depth. Native first. |
| C. Keep per-layer fog | Depth fog is the existing fog ranges over depth-ordered layers. | No work. No continuous fog for a walking animal. |

**My recommendation: A.** A `Fog` gains depth endpoints beside its heights, and the amount is the larger of the two (my judgment; the owner may prefer their product).

**M4-Q12. Depth-aware blur.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Per group, from depth | A group's blur radius comes from its depth and a focus distance (a thin-lens-style curve; my judgment), on the existing Gaussian. | No new pass. Steps between groups. |
| B. Per-pixel depth of field | A circle of confusion per pixel from depth, native first. | Real DoF. Needs readable depth (M4-Q9 B) and a new gather pass. |
| C. Depth bands | Nodes go into sub-targets by Z band, each blurred. | More targets and passes, so memory on phones. |

**My recommendation: A now, B left to a later native-only step.**

**M4-Q13. GI across groups with depths: is the injection gap derived from depth?** `inject_at(from, to, strength, gap)` takes the gap from the game today (M11).

| Option | What | Trade-off |
| --- | --- | --- |
| A. Derived | When both groups have depths, the gap defaults to their depth difference in world units. The game can still pass one. | One source of truth. Light across a gap then matches the scene's geometry. |
| B. Game-set only | As today. | No coupling between GI and the new depth; two numbers to keep in sync. |

**My recommendation: A.**

**M4-Q14. GI under a dolly and per-node Z: what must hold?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Hold the domain size | Fix the domain size per group across a dolly, from the group's largest zoom in the scene or a cap, and let only the texel change at power-of-two steps. | Bounce history survives camera motion through depth (M4.1, fact 2). Some texels are wasted when zoomed out. It touches GI files, so it is the GI session's change or needs its agreement. |
| B. Accept rebuilds | Leave `domain` as it is. | Light pulses while dollying (my reading of the code, not measured). |
| C. Defer to M5 | M4 builds only static depths, and M5 asks this. | Keeps M4 small. Only defers the risk. |

**My recommendation: C for M4,** with a test written now that pins today's behaviour so M5 sees it.

**The kitchen's GI, as a sub-question:**
- A. A plain 2D domain, so counters occlude in the screen plane as walls do.
- B. A height-aware domain (M10), with sorted nodes' `GiNode::height` set. Screen y in a three-quarter view mixes floor depth and height, which M10's top-down model doesn't separate (my judgment).

My recommendation: decide from a render of both in the prototype's kitchen scene.

**M4-Q15. Do 3b-D steps 3 to 10 (glTF, skinning, 3D materials, TAA) wait?** (From the plan.)

| Option | What | Trade-off |
| --- | --- | --- |
| A. Wait | They come after the Nov 26 game, since its art is hand-painted sprites. | Saves 12 to 30 hours for 11 C alone (research 4.11 C) and 5 to 10 for TAA (4.12). |
| B. Build them now | | The first game doesn't use them. |
| C. Prototype only | Run the 3D-character look prototype (research 5.4, prototype 3) and stop. | Informs later work at a few hours' cost. |

**My recommendation: A.** This is the owner's scope call (`DECISIONS.md`, "Roadmap placement", put 3b-D inside the six months).

**M4-Q16. Where does the sort happen?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. In `Scene::pass_frame` | Items reach `Frame` already in final order. | The recording backend, coverage report, lint, halos and GI batching all see one order, and it is testable headless. A depth pass that wants front-to-back opaque order reverses its own list. |
| B. In the renderer | | The `Frame` keeps the decided order and only GPU drawing changes. Coverage and lint would disagree with the picture. |

**My recommendation: A.** One rule follows from it: GI's inject keeps back-to-front order, since albedo blends "over" (M4.1).

### M4.3 Dependencies implied (owner approval needed)

- **No new crate or build step** in any option above. Depth formats and alpha to coverage are in wgpu 30.0.1, already a dependency.
- **The GI files.** M4-Q13 and M4-Q14 A touch `gi/mod.rs` and `gi/internal.rs`, which the 3b-GI session is editing now. They need its agreement and should land after 3b-GI is code complete (my judgment).
- **`engine-core::Camera`** gains a distance for M4-Q2 A (3b-C's "camera API" step), with the camera's goldens unchanged (see Risks).
- **M5 (wave 2)** inherits M4-Q4 C and M4-Q14.
- **Pixel art and perspective conflict:** the research says "pixel art stays orthographic" (4.11 A). Depth groups in a pixel-art game would be refused or documented (a question for 3b-C step 1, not here).

### M4.4 Proposed steps (each one change, tests written first)

Headless tests run with `cargo test`. GPU goldens are exact on WARP and lavapipe (`tests/gpu.rs`) and SwiftShader (`tests/browser_look.rs`). The recording backend's `describe` lines check order. Under track G's rule, tests are written first and run once 3b-GI is code complete. Goldens are recorded after the demo-checklist review (rule 9).

| Step | Change | Tests |
| --- | --- | --- |
| 1. Depth per group (3b-C 4a) | `LayerGroup::depth: Option<f64>`, `View::distance: Option<f64>`. With both set, the group's view is (center · s · parallax, zoom · s · zoom factor) at both steps. | `tests/groups.rs`: depth 0 equals factors 1; s = D/(D+d) exactly; factors multiply; groups at or behind the camera refused or skipped; previous and current views; a group without depth is unchanged. GPU: a perspective diorama golden (three depth groups and a playfield), checked against predicted positions. |
| 2. Camera distance and dolly (3b-C 4b) | `Camera` carries a distance and `View::from_camera` passes it. | `tests/camera.rs` and `tests/camera_modes.rs`: both 600-step goldens unchanged; a new dolly test. Replay golden on native and Wasm. |
| 3. Sorting prototype | A throwaway example crate measuring A against B (and the kitchen's GI options) on a kitchen-like and a hunt-like scene. | Not shipped. Its report goes to the owner for M4-Q5 and M4-Q14. |
| 4. Z and sort keys (3b-D 2a) | `set_z`, sort axis per group or layer, sort roots, in `pass_frame`. | `tests/scene.rs`: order by key then tree order; sort roots keep their subtree together; ties stable; Z blended between steps; layers without a sort setting unchanged. `tests/coverage.rs`: the report follows the new order. `tests/gi.rs`: GI batching follows it. GPU: a three-quarter room golden with figures in front of and behind a counter. |
| 5. Billboard Z (3b-D 2b; if M4-Q4 B) | A projected group scales and shifts nodes by depth in batching. | `tests/batch.rs`: affines for z in front of and behind; motion from the projected affines. GPU golden. |
| 6. Depth fog (3b-D 2c) | `Fog` depth endpoints, computed per instance. | `tests/fog.rs`: amounts by depth, the larger of height and depth, none on the screen pass. GPU golden. |
| 7. Group blur from depth (3b-D 2d) | A focus distance per scene; radius from each group's depth. | `tests/groups.rs`: radius curve, focus at 0 blur. GPU golden. |
| 8. Depth pass (3b-D 1; only if the prototype keeps B) | A shared depth target and an opaque pass for nodes marked opaque; alpha to coverage at 4 samples. | GPU: marked props occlude regardless of order; unmarked art draws as before. `tests/gpu_memory.rs`: the depth target counted, the Medium tier still within budget. SwiftShader WebGL2 golden. |

Then the demo document (rule 9), native and web.

### M4.5 Risk to existing goldens and to GI

- **Goldens:** every change is opt-in. A group without depth, a view without distance and a layer without a sort axis draw exactly as today, so no pixel golden or replay hash should move.
- **The instance layout:** if Z or depth ever goes into `Instance`, `tests/batch.rs`'s byte-layout tests change. These are test constants and must be updated openly in the commit (rule 5). Billboard Z (step 5) avoids that by baking depth into the affine.
- **Batch count:** a y-sorted layer interleaves atlas pages, so draws rise. My judgment: keep a sorted layer's characters and props on one page where possible, and report draws in the prototype.
- **GI:** order-dependent albedo and halos follow the new order, so a sorted GI scene's albedo can differ from the same scene unsorted. That is expected, and GI tests on unsorted scenes are unaffected. A projection that isn't affine (M4-Q4 C) would break `gi_across` and `domain`. The dolly risk is M4-Q14.

### M4.6 The sorting prototype's results (step 3, Nov 12)

`cargo run -p sort-prototype --release` (`examples/sort-prototype`; `DECISIONS.md`, "Node's exit crash, and M4's sorting prototype"): a throwaway crate with its own wgpu pipelines. Each method's image is compared pixel by pixel with a CPU reference that sorts every fragment by its exact depth. A pixel is wrong when a channel is more than 24 levels off, out of 230,400 pixels at 640×360. Images and difference maps are in `target/sort-prototype/`.

| Scene | A: painter's sort by foot | A-split: long objects in 32-pixel strips | B: depth buffer plus sorted translucency |
| --- | --- | --- | --- |
| Kitchen, pots keyed by their own feet | 1,608 (0.70%): pots vanish under the island's top; the bench covers the cooks beside it | 744 (0.32%): the pots | 5 (0.00%): rim pixels where the bench's and cooks' soft edges meet |
| Kitchen, each counter and its pots a sort root | 864 (0.38%): the bench | **0** | 5 |
| Hunt (trees, bushes, deer, 60 grass tufts, hunters, a fog band) | 0 | 0 | 0 |

- **Correctness:** upright cards keyed by their feet are exact (the hunt). The kitchen's errors come from two cases. One is things resting on a receding surface (pots on a counter), which sort roots fix by authoring, as decided for M4. The other is long objects whose depth changes along their length (the bench), which splitting in the art fixes, as decided. With both, painter's sort matched the reference exactly. B needs neither, and leaves a few soft-edge pixels.
- **Draws** (one per run of pieces on the same atlas page): B adds its opaque pass's pages, 2 to 3 more than A. A y-sorted layer interleaves pages: the hunt tiled 9 times and 8 copies deep took 155 draws for 5,472 pieces, which bears out M4.5's batch-count risk.
- **GPU time** at 1920×1080, on the RTX 5070 Ti only (phones not measured): every method is under 0.07 ms. With 8 copies of overdraw, B is the slowest at 0.062 to 0.069 ms, against 0.038 to 0.045 ms for A and A-split. Its cutout pass discards fragments (which stops early depth rejection) and it draws twice.
- **Memory**, for one shared 1080p target: Depth24Plus or Depth32Float is 8.3 MB, and 33.2 MB at 4 samples; Depth16Unorm is 4.1 MB, or 16.6 MB at 4 samples. That is against a Medium budget holding 342.1 of 350 MB (M6-Q24).
- **Found on the way:** `gpu::format_bytes`, and so `texture_bytes` and `Renderer::gpu_memory`, counts Depth24Plus as 0 bytes, since it has no fixed copy size. A depth target would go uncounted.
- **Depth precision:** with Depth16Unorm in place of Depth32Float, B gave the same wrong pixels (5, 5 and 0); neighbouring floor rows sit about 130 steps apart at 16 bits.
- **The kitchen's GI** (a plain 2D domain against a height-aware one) is rendered through the engine by `cargo run -p sort-prototype --bin kitchen-gi --release`; the owner chose height-aware. M4-Q14 is M5's, as decided.

**My recommendation for M4-Q5: keep A, and don't build B (step 8) for harvest-1621.** A, with sort roots for things resting on surfaces and long objects split in the art, matched the reference exactly in both scenes. B's gain is not having to author those cases, at 8 to 33 MB the Medium tier lacks and more GPU time under overdraw. B stays the route for 3D characters after the game (3b-D steps 3 to 10).

---

## M6 Animation, steps 1 and 5

Roadmap 3c-A: step 1 (flipbook clips on sprite nodes with frame events) and step 5 (a state machine with blends between clips). Research section 4.16. Step 5 is shared later by 3b-D step 6 (3D clips on the same state machine).

### M6.1 What exists today

| Area | What the code does | Where |
| --- | --- | --- |
| Tracks | `Track<T>`: keys of (time, value, ease); `sample` holds the ends; keys at one time make a jump. | `engine/core/src/timeline.rs:78-127` |
| Events | `EventTrack<E>`: (time, event) in time order, ties kept. | `timeline.rs:135-157` |
| Playhead | `once()` or `looping(length)`; `advance(dt)`. `crossed(&events)` returns events in (previous, now], the first advance including 0, so one long step fires everything it skips, in order. A loop fires each event once per pass. Only exactly rounded operations, so every target gets the same values; `StateHash` implemented. | `timeline.rs:164-271` (`crossed` at `:225`) |
| Clock | `ScaledClock`: base scale (slow motion, 0 pauses) and queued hit-stops. `advance(real_dt)` returns scaled seconds, split exactly at each stop's end. | `engine/core/src/scaled_clock.rs:1-120` |
| Easing | `Ease`: 33 named functions plus `Bezier`, as data, `StateHash`. | `engine/core/src/ease.rs:269-345` |
| Step | `FixedStep` keeps integer time: an hour of 60 Hz frames is exactly 216,000 steps. | `docs/spec/platform.md`, "Fixed step" |
| World | A fat-struct `World<E>` with generational handles and slot-order iteration. | `engine/core/src/world.rs:1-30` |
| Sprites | `Sprite { texture, source, size, anchor, tint }`; `set_visual` swaps it with no blending. Frames in between draw the current step's visual (only transforms interpolate). | `engine/render/src/scene.rs:55-64`, `:328-330` |
| Atlas | Each image gets its own cell with a border 2^mip-levels wide, "so no mip level mixes neighbouring images". Packed atlases carry the same layout and per-image masks. | `engine/render/src/atlas.rs:1-40`; `docs/spec/render.md`, "Packed atlases" |
| Render state | Decided Oct 31: "Render state stays outside the simulation hash." | `DECISIONS.md` row "Render API" |
| Missing | Clips, frame playback, states and transitions: none exist (research 4.16, "sprites have no frame animation, no bones and no state machine"). | |

### M6.2 Open questions

**M6-Q1. Where does animation state live?**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Simulation | A deterministic player in `engine-core`, kept in the game's entity struct, stepped by a system and hashed. A render-sync helper in `engine-render` writes the current frame into the sprite node. | Frame events can drive gameplay: a hit frame, a footstep, a musket's flash. Replays cover them. Fits "render state outside the hash", since the hashed part is gameplay state. |
| B. Render scene | Nodes play clips by scene time. | No game code, but outside the hash, so events can't safely drive gameplay. Godot offers both process modes, physics or idle frames (`AnimationMixer.callback_mode_process`). Unity's Animator has "Animate Physics", "in lock-step with the physics system". |
| C. Both | A in core, plus B as a convenience for purely visual loops (flags, fire). | Two paths to test. |

**My recommendation: A.** Purely visual loops use the same player in a render-sync system.

**M6-Q2. The time base.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Scaled seconds | f64 scaled seconds from the game's `ScaledClock`, through `Playhead`. | Reuses decided, tested code. Hit-stops and slow motion apply for free. Each target reproduces itself exactly (`timeline.rs` uses only exactly rounded operations). |
| B. Whole simulation steps | Each frame is held N steps. | Exact and simple. Slow motion at 0.3 can't be represented, and clips are tied to the step rate. |
| C. Integer ticks | e.g. microseconds accumulated from scaled dt. | Exact sums, but rounding enters at each conversion. A second time system beside `Playhead`. |

**My recommendation: A.**

**M6-Q3. Frame timing in a clip.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Per-frame durations in seconds | Each frame has its own duration. | Aseprite sets durations per frame. Direct, and what an artist hand-times. |
| B. One frame rate per clip | | Simplest. Loses held frames (a held anticipation pose). |
| C. Relative durations × clip fps | Godot's `SpriteFrames`: absolute = relative / (fps · \|speed\|). | Retimes a whole clip with one number. Two numbers per frame to explain. |

**My recommendation: A, plus a per-player speed scale** (as Godot's `speed_scale`).

**M6-Q4. What a frame refers to.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. An image per frame | Each frame is its own atlas image (`TextureId`), with its own size and anchor. | Each frame gets its own mip border, so no bleeding. Trimmed frames align by anchor. The 1,000-frame byte report (3c-A step 7) counts images. |
| B. A sheet with rectangles | One sheet image, frames as `Sprite::source` rectangles. | Matches how sheets are drawn. Frames inside one image share no border, so mip levels mix neighbouring frames (`atlas.rs:4-6`; my reading of the consequence). |

**My recommendation: A.** The core player stores a generic frame payload (`engine-core` can't name `TextureId`), and the render helper maps it to a `Sprite`.

**M6-Q5. Play modes.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Once and loop | What `Playhead` has today. | No new code. |
| B. Add ping-pong and reverse | Aseprite's tags have "Forward, Reverse, or Ping-pong". Godot plays in reverse at negative speed. | Small additions. `crossed` must fire events on the way back too (a test). |
| C. B plus loop counts and hold-on-last | | Covers "play 3 times, then hold". |

**My recommendation: B.** Hold-on-last is just `once`.

**M6-Q6. Frame events.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. On frames | An event fires when its frame is entered, through `EventTrack` at frame start times, so `crossed`'s decided semantics hold: a long step fires every skipped event in order, once per loop pass. | What artists mark. Godot emits `frame_changed`, `animation_looped` and `animation_finished` as signals. |
| B. At any time in a clip | | More general, but between frames it has no visual meaning in a flipbook. |
| C. Both | | More to test. |

**My recommendation: A, plus built-in "looped" and "finished" events.**

**M6-Q7. Events from a clip that is being left (step 5).**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Destination only | Once a transition starts, only the destination's events fire. | Spine's `eventThreshold` "Defaults to 0, so event timelines are not applied while this animation is being mixed out". |
| B. Until a threshold | The source keeps firing until a share of the blend (Spine's threshold above 0). | Catches a footstep at the start of a blend, at the cost of one more setting per transition. |

**My recommendation: A,** with B's threshold as an optional setting only if a clip needs it.

**M6-Q8. What "blend" means for flipbooks.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Discrete switch at a sync point | Godot's `BLEND_MODE_DISCRETE` is "Useful for frame-by-frame 2D animations". Its transitions switch immediately, in sync (seeking to the old position) or at the end. | No ghosting, one draw. A "blend" is only timing. |
| B. Cross-dissolve | Draw both frames with complementary alpha for the duration. | A visible double image on premultiplied, painted art, and two draws a character (my judgment). |
| C. Weights computed, used where they fit | The machine always computes blend weights (Unity's transition duration and offset, Godot's `xfade_time`). Flipbooks use them discretely (A), and continuous channels use them as weights: bones (3c-A step 2) and 3D clips (3b-D step 6). | One machine for all of 3c-A and 3b-D. Unity notes blended motions "must be of similar nature and timing", so sync points need normalized time. |

**My recommendation: C,** with cross-dissolve not built unless a clip needs it.

**M6-Q9. The state machine's form.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. A data graph | States (clip, speed, mode) and transitions with conditions on parameters (bool, number, trigger), exit time in normalized time, duration (seconds or normalized: Unity's Fixed Duration), offset, switch mode and priority. Unity's Animator and Godot's `AnimationNodeStateMachineTransition` both have these. | Authorable as data by agents. The largest step. |
| B. Code-driven player | The game calls `play(clip, transition)` or `queue(clip)`: Spine's `setAnimation` "replaces the current animation and any queued animations", `addAnimation` "schedules the animation to play after the current", with mix durations per pair or a default. | Small, deterministic, easy to test. Game code holds the logic. |
| C. B first, then A over it | | Two steps, each one change. A's graph drives B's player. |

**My recommendation: C.**

**M6-Q10. A transition interrupted by another.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. No interruption | A transition always finishes first. | Simple. Input feels late (my judgment). |
| B. Restart from the current pose | A new transition starts from wherever the blend is. | Responsive. For flipbooks it is trivial: the current frame. |
| C. Unity's interruption sources | Interruption sources and ordered interruption. | Most control, most to test. |

**My recommendation: B.**

**M6-Q11. Layers or tracks.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. One track per player | | Enough for flipbooks. |
| B. Several tracks | Spine's tracks are applied "lowest first", each mixing over those below by its alpha. | Needed for an upper body aiming while legs walk, which needs bones (3c-A step 2). |

**My recommendation: A now,** with the player's API leaving room for B.

**M6-Q12. The authoring format in these steps.**

| Option | What | Trade-off |
| --- | --- | --- |
| A. Rust values only | Clips and graphs as Rust values the game builds. | No parser, no dependency. |
| B. Our line format | Like `pack-atlas`'s manifest. | Agents can write it. A parser and its tests. |
| C. Aseprite JSON import | | Uses artists' tags and durations. Needs a JSON parser, a dependency (rule 4), and touches 3e's pipeline choices. |

**My recommendation: A, with B or C asked with M15.**

### M6.3 Dependencies implied (owner approval needed)

- **No new crate in A-options.** C of M6-Q12 needs a JSON parser (rule 4).
- **Where the code goes:** player and graph in `engine-core` (a new module; its name is the owner's call), and the sprite helper in `engine-render`, as the plan proposes.
- **Changes to `Playhead`** (ping-pong and reverse, M6-Q5) touch decided code. `tests/timeline.rs`'s 600-step golden must stay unchanged, which shows existing behaviour didn't move.
- **3b-D step 6** reuses step 5's machine, so M6-Q8 C fixes part of its design early.
- **Step 6 (ink figures)** is outside these steps. Whether a hand-painted game needs it stays the plan's open item.

### M6.4 Proposed steps (each one change, tests written first)

| Step | Change | Tests |
| --- | --- | --- |
| 1a. Clips and the player | `Clip<F>` (frames with durations, mode) and `Player` over `Playhead`, in `engine-core`. | `cargo test`, native and Wasm: frame at each boundary (a frame starts at its time); loop wrap; ping-pong turns and reverse; zero or negative durations refused; one long step lands where many small ones do; speed scale; hit-stop and pause through `ScaledClock`; `StateHash`; a new 600-step replay golden. `tests/timeline.rs`'s golden unchanged. |
| 1b. Frame events | Events on frames, plus looped and finished. | Every event fires once, in order, on a long step; at time 0; once per loop pass; on the way back in ping-pong; none while paused; replay golden including events. |
| 1c. Sprite helper | `engine-render` sets a node's sprite (image, size, anchor) from the current frame. | `tests/scene.rs` with the recording backend: `describe` lines show the frame per step; an interpolated frame shows the current step's frame. GPU: a flipbook golden at four times, exact on WARP, lavapipe and SwiftShader. |
| 5a. Transition player | `play` and `queue` with a transition (duration, switch mode, offset), weights out, events per M6-Q7. | Weights 0 to 1 over the duration; immediate, sync and at-end switch points; offset; interruption per M6-Q10; destination-only events; replay golden. |
| 5b. State graph | States, parameters, conditions, exit time, priority, evaluated in a fixed order. | Each transition rule alone; ties by priority then order; exit time on loops (below 1 every loop, above 1 once, as Unity states); a 600-step golden of a character graph (idle, walk, attack with a hit event). |

Then the demo document (rule 9): a flipbook character on screen, native and web, events shown firing.

### M6.5 Risk to existing goldens and to GI

- **Goldens:** M6 adds code and changes nothing that draws, so existing pixel goldens can't move. The only shared code is `Playhead`, guarded by its 600-step golden.
- **GI:** a frame change changes a sprite's art, so its GI occlusion and emission change with it, as they do for any `set_visual`. A flickering emissive frame (a fire flipbook) changes the domain's light power. Beyond 1% that starts GI's 16-frame settle (`docs/spec/gi.md`, "Upper levels every other frame"), so an emissive loop keeps GI marching every level each frame, at full cost. My judgment: worth a measurement in 1c's demo, and a question for M7's particles-as-emitters.
- **Small glowing shapes:** a sprite that becomes a disc is one "showing the whole of an image loaded through `load_atlas`" (`docs/spec/gi.md`), so M6-Q4 A keeps flipbook glows eligible, where B's part-of-an-image rectangles would not be.

---

## Sources

Opened Nov 9, 2026.

- Godot 4.7, CanvasItem (`y_sort_enabled`, `z_index`, tree order): https://docs.godotengine.org/en/stable/classes/class_canvasitem.html
- Godot 4.7, TileData (`y_sort_origin`): https://docs.godotengine.org/en/stable/classes/class_tiledata.html
- Godot 4.7, Parallax2D (`scroll_scale`): https://docs.godotengine.org/en/stable/classes/class_parallax2d.html
- Godot 4.7, SpriteFrames (relative durations, fps): https://docs.godotengine.org/en/stable/classes/class_spriteframes.html
- Godot 4.7, AnimatedSprite2D (signals, `speed_scale`): https://docs.godotengine.org/en/stable/classes/class_animatedsprite2d.html
- Godot 4.7, 2D sprite animation tutorial: https://docs.godotengine.org/en/stable/tutorials/2d/2d_sprite_animation.html
- Godot 4.7, AnimationNodeStateMachine: https://docs.godotengine.org/en/stable/classes/class_animationnodestatemachine.html
- Godot 4.7, AnimationNodeStateMachineTransition: https://docs.godotengine.org/en/stable/classes/class_animationnodestatemachinetransition.html
- Godot 4.7, AnimationNodeBlendSpace1D (`BLEND_MODE_DISCRETE`): https://docs.godotengine.org/en/stable/classes/class_animationnodeblendspace1d.html
- Godot 4.7, AnimationMixer (`callback_mode_process`, `advance`): https://docs.godotengine.org/en/stable/classes/class_animationmixer.html
- Godot 4.7, AnimationPlayer (blend times): https://docs.godotengine.org/en/stable/classes/class_animationplayer.html
- Unity 6.6, 2D renderer sorting (Order in Layer, custom axis): https://docs.unity.com/en-us/engine/current/manual/unity2d/sprite/sort-sprites/2d-renderer-sorting
- Unity 2023.2, 2D Sorting (priority order, Sort Point): https://docs.unity3d.com/2023.2/Documentation/Manual/2DSorting.html
- Unity 2022.3, Sorting Group: https://docs.unity3d.com/2022.3/Documentation/Manual/class-SortingGroup.html
- Unity 6.6, Animation transitions (exit time, fixed duration, offset, interruption): https://docs.unity.com/en-us/engine/current/manual/animation-section/animation-mecanim/animation-animator-controller/animation-state-machines/class-transition
- Unity 2023.2, Blend Trees: https://docs.unity3d.com/2023.2/Documentation/Manual/class-BlendTree.html
- Unity 2023.2, Animator component (update modes): https://docs.unity3d.com/2023.2/Documentation/Manual/class-Animator.html
- Unity 2023.2, Animation events: https://docs.unity3d.com/2023.2/Documentation/Manual/script-AnimationWindowEvent.html
- Spine, Applying animations (tracks, setAnimation, addAnimation, mixing): http://esotericsoftware.com/spine-applying-animations
- Spine plugin API, TrackEntry `eventThreshold`: https://spineplugin.readthedocs.io/en/latest/api_reference/skeleton/trackEntry/eventThreshold.html
- Aseprite, Tags: https://www.aseprite.org/docs/tags/
- Aseprite, Frame duration: https://www.aseprite.org/docs/frame-duration/
- Bevy 0.20.1, `core_2d` (Opaque2d, AlphaMask2d, Transparent2d): https://docs.rs/bevy/latest/bevy/core_pipeline/core_2d/index.html
- Bevy 0.20.1, Transparent2d: https://docs.rs/bevy/latest/bevy/core_pipeline/core_2d/struct.Transparent2d.html
- wgpu 30.0.1, Limits (WebGL2 vertex attributes and stride): https://docs.rs/wgpu/latest/wgpu/struct.Limits.html
- wgpu 30.0.1, MultisampleState (`alpha_to_coverage_enabled`): https://docs.rs/wgpu/latest/wgpu/struct.MultisampleState.html
- wgpu 30.0.1, TextureFormat (depth formats): https://docs.rs/wgpu/latest/wgpu/enum.TextureFormat.html
- MDN, `GPUCommandEncoder.beginRenderPass` (no depth `resolveTarget`): https://developer.mozilla.org/en-US/docs/Web/API/GPUCommandEncoder/beginRenderPass
- Rust std, `slice::sort_by_key` (stable): https://doc.rust-lang.org/std/primitive.slice.html
- Matt Pettineo on McGuire and Bavoil's "Weighted Blended Order-Independent Transparency" (JCGT 2013), with McGuire's comment: https://therealmjp.github.io/posts/weighted-blended-oit
- Glenn Fiedler, "Fix Your Timestep!": https://gafferongames.com/post/fix_your_timestep/ (background on fixed steps and interpolation; the engine's own `FixedStep` is the decided design)

Tried and not used: the Khronos OpenGL wiki's "Transparency Sorting" (HTTP 403), so the opaque-then-sorted-translucent pattern above is marked not confirmed from a primary source; the W3C WebGPU spec (too long to reach the depth attachment section; MDN used instead); Spine's API reference page (too long to reach TrackEntry; the plugin page used instead).
