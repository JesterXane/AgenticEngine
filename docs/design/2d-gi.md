# 3b-GI design: 2D and 2.5D global illumination

The brief's Phase 3 (`docs/2d-gi-brief.md`, lines 67-101), with ROADMAP's 3b-GI step 3 additions: how GI fits each platform tier, the floors and the memory budgets (`ROADMAP.md:101`). Written Nov 1, 2026, on commit `6287816`. It builds on:
- the Phase 1 findings (`docs/design/2d-gi-phase1-findings.md`, cited as **F1** to **F8** for its answers);
- the Phase 2 research (`docs/design/2d-gi-research.md`, cited as **R** plus its section, for example R A.2).

**Status markers.** As in `SPEC.md`:
- **Decided** means the owner chose it (Nov 1 answers, relayed by the coordinator; they are recorded in the main checkout's `DECISIONS.md`, which this worktree can't see).
- **Proposed (owner to approve)** is everything else: a proposal, with alternatives and how each would be measured.
- **Measure** marks options the brief says to evaluate, not assume. They get a measurement plan, and at most a labelled judgment on which to measure first.
- **Judgment** is my own reasoning.
- **Estimate** marks a number computed from stated assumptions, not measured.

No engine code was written. No measurements were run on the engine. The memory estimates come from throwaway scripts outside the repo (`scratchpad/scripts/gi_memory.py` and `gi_memory_full.py` in the session's scratch folder).

## Decided: the owner's answers to the design questions (Nov 1, 2026)

1. **Frame share:** about 24% of each floor's frame (4.0 ms phones, 2.7 ms Deck OLED, 4.0 ms Deck LCD, 2.0 ms RTX 3060 at 1440p), and a GI on/off GPU ratio of at most 1.35 on the Intel Arc (section 3.1).
2. **Resolution, changed from the proposal:** presets and the occlusion-guarded upsample as proposed, Medium (GI scale 1/2, probe spacing 2) on phones and Deck, but **desktop High runs GI at full scale (GI scale 1)**. Memory and time at full scale are re-checked in sections 3.1, 3.4 and 10, with new questions at the end.
3. **Memory budgets:** 72 MiB phones, 48 MiB WebGL2 browsers, 96 MiB Deck, enforced by a test; no fixed budget on desktop (`DECISIONS.md`, "3b-GI M6, memory budgets and comparisons" and "3b-GI M7, directional light on sprites", Nov 5, replaces 64 MiB phones and 256 MiB desktop).
4. **Minimum occluder thickness:** 2 GI texels (section 2.1).
5. **Occluders:** as proposed (section 2.2).
6. **API:** per-layer GI ranges plus per-node `set_gi`; every light an emitter (section 7).
7. **Response time:** direct light in the same frame; total light within 5% of steady state within 15 frames (Q8).
8. **Across layer groups:** measure A, B and D first, then C; the owner chooses from the results (section 4.7).
9. **Falloff, changed from the proposal:** **preserve 3b's Karis falloff curve closely, at extra cost**, not just matching it at the core distance. The "how" is still proposed (section 4.6.1), with new questions at the end.
10. **Outside the domain:** the layer's ambient as sky (section 4.6).
11. **Quality-bar thresholds:** Q1 to Q10 as proposed (section 2).
12. **Correctness reference:** a headless CPU 2D path tracer (section 2).
13. **Milestones:** M1 to M12 and the gate, in order (section 12).
14. **Comparison installs:** all three on the RTX 5090 machine (`DECISIONS.md`, same row, Nov 5).
15. **Height before 3b-D:** a per-node `GiNode::height` (sections 6.2 and 7).

Follow-up answers (Nov 1, 2026):

16. **Desktop memory:** decided at M6: no fixed budget (`DECISIONS.md`, same row, Nov 5).
17. **Desktop time:** if M6 shows High at full scale missing 2.0 ms on an RTX 3060, full scale gives way and High falls back to GI scale 1/2. The 2.0 ms budget and the 24% share are kept (section 3.1).
18. **Flat cost binds direct light too.** K2 is built first and checked by the calibration test. K1 is only a capped fallback, for the strongest N lights, if K2 fails it (section 4.6.1, milestones M3 and M3b).
19. **Only point and spot lights keep 3b's Karis curve** (section 4.6.1).
20. **The calibration thresholds** are approved (section 4.6.1).

## 0. What the owner has decided (Nov 1)

| Topic | Decision |
| --- | --- |
| Timing | Research and design go ahead in parallel with the 3b-P gate. Cost numbers wait for the gate's device baselines. |
| WebGL2 | **Full GI on WebGL2**, so the design must work in fragment passes wherever it runs there. |
| 8-bit fallback | GI works there too. |
| Emitters | All of 3b's lights (point, spot, shape, ray) become GI emitters. |
| Across layer groups | This document lays out the options with costs; the owner chooses. |
| Desktop reference | This machine's Intel Arc integrated GPU for now; an RTX 3060-class recheck later. |
| Frame share, resolution, memory | GI's frame share, below-output-resolution GI and memory budget per tier are proposed here and approved by the owner. The mobile tier (MSAA, render scale) is decided separately. |
| Attachment model and occluders | The emitter, occluder and albedo attachment model, and what counts as an occluder, are proposed here with test scenes. |
| Goldens | Exact hashes per rasterizer. GI may use earlier frames, with tests rendering a fixed frame sequence. |
| Compute API | Designed within 3b-GI, as its own questions (section 11). |
| 2.5D | 3b-GI **ships all three**: directional lighting of sprites, height-aware occlusion, per-layer/thin-volume GI. Material maps: both six-way painted maps and normal plus height maps. |
| iPhone proof | Frame time with GI on against off at the floor, plus per-pass GPU time where timestamps exist. |
| Comparison | Unity, Unreal and Godot at current versions (no installs without asking), plus the open 2D radiance-cascade demos that run in a browser with nothing installed (Jason McGhee's posts, TypeGPU's examples), on the same scenes where they can be reproduced. |
| Deferred to 3b-C | Snapping, integer scales and rotation. |
| Not used | Meat Grinder's lighting. The RC Discord. Core Keeper and KYORA: kept out of the evidence. They are named as 2D RC games only by the Split RC paper (secondary, R B.5), not confirmed by their developers. |

Decided before Nov 1, and binding here:
- GI is given and built on radiance cascades over a 2D distance field (`ROADMAP.md:98`).
- Visual effects including GI may differ slightly between GPUs (`SPEC.md:48`).
- The floors and devices (`SPEC.md:38`).
- About 300 MB total on iOS (`DECISIONS.md`, "Render foundation (Phase 3a)").
- Candidates 3, 4 and 6 are GI milestones (`ROADMAP.md:102`).

## 1. Goals and non-goals

### Goals (measurable)

1. **Real-time diffuse GI for 2D and 2.5D scenes,** recomputed every frame. Light from every 3b light kind and from emissive art is occluded by occluders, bounces off lit surfaces and bleeds color. Each property has a pass/fail test in section 2.
2. **Cost flat in the number of lights.** The cascade passes take the same time within noise from 1 to 1,000 lights. Emitter injection grows with drawn emitters and is budgeted separately (section 3.3).
3. **Every shipped tier.** WebGL2 (fragment passes), WebGPU and native, plus the 8-bit fallback, each with its goldens. WebGL2 and the 8-bit path keep full GI (decided); presets may lower resolution (section 3.2).
4. **The floors** with GI on, at the frame share and memory budget the owner approves (sections 3.1 and 3.4).
5. **Fix the prototype's known weaknesses** (brief, lines 37-44), each by a named quality-bar test: ringing, thin-wall leaks, off-screen pop-in, the neighbor-sampling wall hack, camera-motion shimmer, fixed resolutions, and no normal or height support.
6. **2.5D:** sprites lit directionally from GI through six-way maps and normal plus height maps; height-aware occlusion; per-layer or thin-volume GI for parallax scenes (decided).
7. **Directly observable:** debug views for the distance field, light only, each cascade, and the occluder and emission inputs.

### Non-goals

1. **Specular and glossy GI.** RC output for diffuse uses few directions; HRC's output "only has 4 directions, which prevents it from being used for specular" (R A.3). Out of scope. Reflections are 3b-C step 6 (`ROADMAP.md:103`).
2. **Bit-identical GI across GPUs.** GI is a visual effect (`SPEC.md:48`); goldens are per rasterizer.
3. **3D GI** for 3D characters' own geometry. 3b-D's "3D materials lit by the 2D lights and GI" (`ROADMAP.md:106`) consumes this GI; it doesn't extend it.
4. **Pixel-art snapping, integer scales and camera rotation** (3b-C, decided). This design keeps the world-anchored grid compatible with them but doesn't test them.
5. **Re-deciding whether to build GI** (given).

## 2. Quality bar

Every item has a pass/fail test. All tests run headless on the pinned rasterizers (WARP, lavapipe, SwiftShader WebGL2, and WebGPU on the pinned Intel GPU), following the engine's practice (F7). The thresholds below are **Decided** (Nov 1, 2026, answer 11).

**A CPU reference for correctness (Decided Nov 1, 2026, answer 12).** A headless 2D path tracer in test code, deterministic, at the GI domain's resolution, converged with many samples. The same scene description feeds both it and the GPU. Accuracy tests compare the GPU result to it with a tolerance; goldens separately pin each rasterizer's exact output for regressions. **Judgment:** HRC's paper uses this method (path-traced references and RMSE, R A.3), and "there are no standard test scenes for 2D" (R A.7), so we need our own reference. An alternative is an analytic reference for simple scenes only, such as a single disc light in empty space. Measure: the reference's runtime per scene in `cargo test`, which must stay within the suite's time limits.

| # | Bar item (brief) | Test (thresholds decided Nov 1, 2026) |
| --- | --- | --- |
| Q1 | **No visible ringing at default settings** | *Ringing probe scene:* one small bright light (2x2 GI texels, intensity 8) in an empty closed box. Sample the fluence along 16 rays from the light. **Pass:** each profile is monotonically non-increasing (any rise at most 1/255 after tone mapping and sRGB encoding), and the relative error against the CPU reference is at most 5% outside 2 texels from the source. Osborne and Sannikov measured "slightly over 10%" for vanilla RC in this worst case (R A.2), so the test can tell vanilla from fixed. |
| Q2 | **No leaks through occluders at or above a minimum thickness** | *Thin-wall scene:* a light on one side of a straight wall, at thicknesses 0.5 to 4 GI texels in 0.25 steps, each at 16 sub-texel offsets and 3 angles (0°, 30°, 45°). **Pass:** for every thickness at or above the minimum (section 2.1), the mean fluence in a probe region behind the wall is at most 1% of the same region with the wall replaced by an infinitely thick block, and the far side's emission-free region renders at most 1/255 above the thick-wall image after tone mapping. Below the minimum the test reports and doesn't fail. |
| Q3 | **Temporally stable while the camera pans at sub-pixel speeds, grid anchored to world space** | *Pan scene:* a static lit scene with the camera panning at 0.1, 0.25, 0.5 and 1.0 logical px per frame for 240 frames, plus a fast pan at 32 px per frame. Read the GI irradiance buffer back and sample it at world-fixed points inside the view minus the margin. **Pass:** for a static scene, the irradiance at each world-fixed point is **bit-identical** across frames, except within one coarsest-probe spacing of the domain edge. **Judgment:** a world-anchored grid snapped to whole texels makes this possible: the camera moves the domain by whole texels, so every probe sees the same world. The final composited image may still differ at sub-pixel level from resampling. That is checked separately: frame-to-frame change at world-fixed points at most 2/255 after tone mapping. |
| Q4 | **No popping when lights enter from off-screen** | *Entry scene:* a light moving at constant speed from 2 view widths outside the view to its center, and the camera panning past a stationary light. Sample the brightness at the view edge nearest the light every frame. **Pass:** no frame-to-frame change exceeds 3x the median change over the run (a light approaching smoothly has no step). Repeated for each margin setting under evaluation (section 5.8). |
| Q5 | **Bounce converges without blowing up** | *Closed box* with walls of albedo 0.9 (and a 0.99 stress case) and one light; GI runs 600 frames from black. **Pass:** total fluence rises monotonically and settles within 1% of the CPU reference's multi-bounce result. It never exceeds the closed-form bound for that albedo. No texel is NaN or Inf (a NaN or Inf anywhere fails). |
| Q6 | **Correct color bleeding** | *Bleed box:* a white wall facing a saturated red wall, lit by a white light that doesn't reach the white wall directly. **Pass:** the white wall's bounce has red/green above 1 and within 10% of the CPU reference's ratio, and it vanishes (at most 1/255) when the red wall's albedo is set to grey of equal luminance. |
| Q7 | **HDR and color space correct end to end** | (a) Emitters of intensity 1, 4 and 16 give buffer values in exact proportion (within half-float precision) before tone mapping. (b) GI runs in linear premultiplied color (`DECISIONS.md`, "Render API") and the final pass is unchanged: with GI's contribution set to zero the frame equals the non-GI golden bit for bit. (c) **8-bit path:** the same scenes match the HDR result within the 8-bit fallback's tolerance (the existing HDR-against-8-bit bound is 3 sRGB levels, F2), and a banding check finds no step above 2/255 in a smooth gradient. (d) Once 3b-P step 6 lands, the HDR output golden includes a GI scene. |
| Q8 | **Response time** (added; owner asked for a target) | *Switch scene:* a light switched on, then off, in a room with mean albedo 0.8. **Target (Decided Nov 1, 2026, answer 7):** direct light appears and disappears in the **same frame** (0 frames). Total light (with bounce) is within 5% of its new steady state within **15 frames** (250 ms at 60 fps) for mean albedo up to 0.8. Measured in frames, so it holds at any frame rate. **Judgment:** with bounce fed from the previous frame (the prototype's method), bounce n arrives on frame n. The residual decays roughly as albedo^frames, and 0.8^15 ≈ 0.035. Lumen's lighting is documented to "fade rather than quickly turn on or off" (R B.3). |
| Q9 | **The neighbor-sampling wall hack is gone** (prototype weakness) | *Lit-wall scene:* walls lit from one side. **Pass:** wall texels get their light through the documented method in section 4.5, not by sampling neighbors. Their brightness matches the CPU reference's surface fluence within 10%, on lit and unlit sides. |
| Q10 | **No fixed resolution** (prototype weakness) | The same scenes at output sizes 1280x720, 1920x1080, 2560x1440 and an odd 1366x768, and at each GI preset. **Pass:** all quality tests above pass at every combination (goldens per combination only for the default). |

### 2.1 Minimum occluder thickness (Decided Nov 1, 2026: 2 GI texels)

**Decided: 2 GI texels** (answer 4). Converted to world units, that is 2 / (zoom × GI scale) world units: 4 logical pixels at GI scale 1/2 (Medium) and 2 logical pixels at GI scale 1 (desktop High), at zoom 1. The same art can therefore leak on the Medium preset and not on High. The leak test runs at each preset, and the debug view flags occluders thin for the active preset. The engine reports occluders thinner than this in a lint-style debug check rather than silently leaking.

Justification (**Judgment**, each step checkable):
1. **Coverage.** Occluders are rasterized into the occlusion input at GI resolution. Any segment 2 texels wide fully contains at least one whole texel wherever it sits, so a wall of 2 texels always produces at least one fully covered texel, at every sub-texel offset as the camera moves. A 1-texel wall can straddle two texels at 50% each and, with a coverage threshold, flicker in and out under motion (relevant to Q3).
2. **Marching.** The prototype's march advances by `max(d - 1.0, 0.5)` texels (`docs/2d-lumen-prototype.html`, the `march` function). With the step capped at half a texel near surfaces, the march can't step over a wall at least 1 texel thick. The proposal keeps a minimum step at most 0.5 texel.
3. **Merging.** Leaks through small occluders also come from the cascade merge, interpolating probes on both sides of a wall. The bilinear fix "also addresses potential issues related to light leaking through an occluder that is too small", and leaking signals that "the spacing of cascade 0 probes is too large" (R A.2). With cascade 0 probes at most 1 GI texel apart (section 5.6), a 2-texel wall puts at least one probe row inside the wall.
4. **The alternative not chosen was 1 GI texel.** It halves the minimum but fails the coverage argument under sub-texel motion. The thin-wall test (Q2) still measures and reports leak against thickness from 0.5 to 4 texels.

### 2.2 What counts as an occluder (Decided Nov 1, 2026, as proposed)

**Decided (answer 5):** by default, a node occludes where its art's coverage, times its tint's alpha, is at least **0.5**, on layers the game marks as occluding. This is the same threshold the scene lint uses for "opaque" edges (`Edges::from_image`, half alpha: `docs/spec/render.md:336`). Then:
- **Additive glows** (alpha 0, `Color::glow`) never occlude. They emit if the layer or node is marked emissive.
- **Soft edges** are decided per node: **binary** (threshold, the default) or **fractional**, where alpha becomes partial transmittance, which the RC interval merge supports through β (R A.1).
- **Tinted transmission (Decided Nov 2, 2026; the rule revised the same day):** a fractional node of coverage × alpha = a passes (1 − a) × mix(1, its straight color, a) per channel (art × tint, linear); it was (1 − a) × color, so glass casts a shadow in its own color; what it reflects is unchanged (art × tint unless `.albedo(...)` overrides it).
- **Lights and distortion nodes** never occlude.

Alternatives considered and not chosen (kept for the record):
- **(a) Binary threshold everywhere.** Cheapest; one bit; hard silhouettes.
- **(b) Alpha as transmittance everywhere.** Soft edges and glass work, but every half-transparent painted pixel dims light, which may darken soft painted art unexpectedly.
- **(c) Explicit occluder shapes** (like Unity's Shadow Caster 2D or Godot's polygons, R B.1 and B.2). Fully art-directed, but authored apart from the art: shortfall 3 in the research.
- **(d) A separate occlusion mask page per texture** (like the six-way map pages, `AtlasBuilder::add_lit`). Most control, more art per asset.

**Occluder test scenes (decided with the occluder rule):**
- **thin walls** (Q2);
- **soft-edged painted rock**, a disc whose alpha ramps from 1 to 0 over 12 px: binary and fractional modes each get a golden, and fractional must equal binary at its threshold within the merge's tolerance;
- **alpha-0 glow** over a wall: the glow lights the wall and casts no shadow;
- **semi-transparent glass** (alpha 0.5, tinted, 2 texels thick): binary gives a full shadow, fractional a tinted shadow of (0.5 × (0.5 + 0.5 × color))² per channel (transmittance is per length and follows the continuous tint rule; Decided Nov 2, 2026), within 5% of the CPU reference;
- **an occluder exactly at the threshold** (alpha 0.5 and 0.49): it flips, with no flicker under a slow pan.

## 3. Performance bar

Cost numbers wait for the 3b-P gate's device baselines (decided). Until then, the desktop reference is the Intel Arc integrated GPU (decided). The only committed baseline shows the 3b diorama already at **8.08 ms GPU median** at 2560x1440 on it (`bench/baselines/intel-r-arc-tm-graphics-vulkan-desktop.txt`, "scene diorama", "gpu 8.0784"). That is about the whole 8.3 ms budget of 1440p120, before GI. So on the stand-in, budgets are stated as a **ratio** (GI on against off) as well as in milliseconds. **Judgment:** the Intel Arc stands in for code paths, not for the RTX 3060 floor's absolute cost.

### 3.1 GI's share of the frame per floor device (Decided Nov 1, 2026)

Budgets are decided (answer 1). Presets are decided (answer 2), with desktop High at full scale.

| Floor device | Floor | Frame budget | GI budget (all GI passes, GPU) | Default GI preset |
| --- | --- | --- | --- | --- |
| iPhone 15 (WebGPU) | 1920x1080 at 60 | 16.7 ms | **4.0 ms** (24%) | Medium: GI scale 1/2, probe spacing 2 GI texels |
| Galaxy S24 (WebGPU) | 1920x1080 at 60 | 16.7 ms | **4.0 ms** | Medium |
| Steam Deck OLED | 1280x800 at 90 | 11.1 ms | **2.7 ms** (24%) | Medium |
| Steam Deck LCD | 1280x800 at 60 | 16.7 ms | **4.0 ms** | Medium |
| RTX 3060 (desktop floor) | 2560x1440 at 120 | 8.3 ms | **2.0 ms** (24%) | **High: GI scale 1 (full), probe spacing 1** (see the risk below) |
| Intel Arc (stand-in, now) | 2560x1440, measured | n/a | **GI on/off GPU ratio at most 1.35** on the diorama with GI, plus absolute ms recorded | High (full scale) |
| WebGL2-only browsers | below the floor allowed (`SPEC.md:38`) | n/a | No ms budget; must run, and pass the quality bar | Low: GI scale 1/4 |

**Why about 24% (the judgment behind the approved share):** 3b's look already fills most of a frame on the stand-in. GI replaces 3b's per-group light passes for the lights it absorbs (section 4.6), so part of its budget is reclaimed. A quarter of the frame leaves the rest for 3b, 3c's particles and the game.

**Desktop High at full scale is at risk on both budgets (Judgment, not measured).**
- Full scale has 4x the GI texels of half scale. With a 25% margin at 1440p, the domain is 3840x2160 (8.3 million texels) against 1920x1080 at half scale.
- The only cited timings for similar work are far above 2.0 ms at that size:
  - HRC took 7.67 ms at 1024² and 33.9 ms at 2048² on an RTX 3080 Laptop GPU (R A.3).
  - Radiant 2d took "about 30ms on a GTX3060, depending on required fidelity", resolution not stated (R A.1).
- These are different algorithms and implementations, so they don't settle it. They make 2.0 ms at 8.3 million texels on an RTX 3060 look unlikely without the cheaper options in section 5.
- Memory is the harder limit (section 3.4). Both are listed under section 10.

**What gives if full scale misses (Decided Nov 1, 2026, answers 16 and 17).** Desktop memory is decided at M6 from measured memory; 256 MiB and full-scale High stand until then. If M6 shows High at full scale missing 2.0 ms on an RTX 3060, full scale gives way: High falls back to GI scale 1/2, and the 2.0 ms budget and the 24% share are kept.

**iPhone proof (decided):** frame time with GI on against off at 1920x1080, plus per-pass GPU time where Safari exposes timestamps (not confirmed for Safari 26, F4).

### 3.2 Running below output resolution (Decided Nov 1, 2026, with a change)

**Decided (answer 2):** GI runs at a **GI scale** of the output, per preset: **Low 1/4, Medium 1/2 (probe spacing 2), High 1 (full scale, desktop)**. The item shaders read it with a bilinear upsample guarded against crossing occluders: samples whose GI texel is inside an occluder the receiving pixel isn't in are dropped. HRC's authors note output would "likely be interpolated ... onto a screen 2x or 4x the size (merging with rays traced to the probes to avoid light leaks)" (R A.3).

Alternatives not chosen:
- **(a)** Full resolution on every tier.
- **(b)** A fixed 1/2 everywhere, which was the proposal's desktop setting.
- **(c)** Tied to the dynamic render scale. That changes GI resolution as dynamic resolution moves, which breaks Q3's bit-identical test unless quantized.

**Still measured:** quality (RMSE against reference, Q1, Q2) and GPU time at 1/4, 1/2 and 1 on the Intel Arc and SwiftShader. Full scale on desktop must also fit 256 MiB and 2.0 ms, which the estimates in section 3.4 say it doesn't in its plain form. M6 measures both, and answers 16 and 17 say what gives (section 3.1).

### 3.3 Flat in light count: the 1 to 1,000 light test plan

- **Scene:** a room with dense occluders and N point lights at seeded random positions and colors, N = 1, 10, 100, 1,000. Plus the same N as shape lights, as emissive sprites, and as 1,000 moving lights (positions change every frame).
- **Measure:** per-pass GPU time (the bench harness, `cargo xtask bench`, 60 warm-up and 600 measured frames, medians of 3 runs, F7) on the Intel Arc and on WebGPU in Chrome; CPU frame time everywhere.
- **Pass (Proposed):**
  - the **cascade, merge and distance-field passes'** medians at N = 1,000 are within 5% or 0.1 ms (whichever is larger) of N = 1. That 0.1 ms is the harness's own noise floor (`DECISIONS.md`, "3b-P step 5, the regression margin").
  - The **emitter injection pass** (drawing emitters into the GI inputs) may grow with N, up to at most **0.5 ms at N = 1,000** on the Intel Arc.
  - CPU batching may grow with N; it is reported, not gated.
- **Why split:** drawing 1,000 emitters is 1,000 instances, like any sprite draw. "Flat" is a property of the cascades, which never see light count (R A.1: "scene-independent"). **Judgment:** a single total would hide where a regression happened.

### 3.4 GI memory budget per tier (Decided Nov 1, 2026)

**Estimates** for GI's own targets, from the scratch script. The domain is the view plus a 25% margin each side. Inputs are Rgba16Float emission, Rgba8 albedo and occlusion, an Rg16Float JFA ping-pong and an R16Float distance field. Cascade 0 has 4 directions per probe in Rgba16Float, with ping-pong cascade storage and equal storage per cascade (4x branching). Output is irradiance current and previous, plus 3 directional Rgba16Float targets where noted.

| Output | GI scale | Probe spacing | Pre-averaged | Directional | Cascades | Total |
| --- | --- | --- | --- | --- | --- | --- |
| 1080p | 1/2 | 1 | no | no | 71.2 MiB | 113.5 MiB |
| 1080p | 1/2 | 2 | no | no | 17.8 MiB | 60.1 MiB |
| 1080p | 1/2 | 1 | yes | no | 17.8 MiB | 60.1 MiB |
| 1080p | 1/2 | 2 | no | yes | 17.8 MiB | 86.8 MiB |
| 1080p | 1/4 | 1 | no | no | 17.8 MiB | 28.4 MiB |
| 800p | 1/2 | 1 | no | no | 35.2 MiB | 56.0 MiB |
| 1440p | 1/2 | 1 | no | no | 126.6 MiB | 201.7 MiB |
| 1440p | 1/2 | 1 | no | yes | 126.6 MiB | 249.2 MiB |
| 1440p | 1 | 1 | no | no | 506.2 MiB | 806.8 MiB |

**Full scale at 1440p (desktop High, decided), re-checked.** These are estimates from `gi_memory_full.py`, with the same assumptions. "Inputs" are emission, albedo and occlusion, JFA and the distance field; "outputs" are irradiance (current and previous) plus directional where marked.

| Margin | Probe spacing | Pre-averaged | Directional | Inputs | Cascades | Outputs | Total |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 25% | 1 | no | no | 174.0 | 506.2 | 126.6 | **806.8 MiB** |
| 25% | 1 | no | yes | 174.0 | 506.2 | 316.4 | **996.7 MiB** |
| 25% | 2 | yes | no | 174.0 | 31.6 | 126.6 | **332.2 MiB** |
| 25% | 2 | yes | yes | 174.0 | 31.6 | 316.4 | **522.1 MiB** |
| 10% | 1 | yes | no | 111.4 | 81.0 | 81.0 | **273.4 MiB** |
| 10% | 2 | yes | no | 111.4 | 20.2 | 81.0 | **212.6 MiB** |
| 10% | 2 | yes | yes | 111.4 | 20.2 | 202.5 | **334.1 MiB** |

**Budgets (Decided Nov 1, 2026, answer 3)**, measured by the renderer's own `FrameCost::memory` (bytes of every offscreen target kept, F7) with GI on minus off, and enforced by a test like the 3b gate's target-memory budget:

| Tier | GI memory budget | Fits (estimate) |
| --- | --- | --- |
| Phone (iPhone 15, S24), 1080p | **64 MiB** | Medium without directional (60.1); directional needs pre-averaging or 1/4 scale |
| WebGL2 browsers | **48 MiB** | Low (28.4) |
| Steam Deck, 800p | **96 MiB** | Medium (1/2, spacing 2): 29.7 MiB, or 42.9 MiB with directional (same assumptions, computed by hand from the script's formula) |
| Desktop, 1440p | **256 MiB** | **Not at full scale as tabled.** Every full-scale configuration with directional output exceeds 256 MiB (the smallest is 334.1). Without directional, only a 10% margin with probe spacing 2 and pre-averaging fits (212.6), and the inputs and outputs alone take 192 MiB of it. See the new questions. |

**Judgment:**
- The phone budget is tight on purpose. iOS's ~300 MB covers everything, and the 3b gate measured 151.6 MiB of targets at 1080p HDR even without MSAA or motion blur (`DECISIONS.md`, "3b gate budgets"; the mobile tier is decided separately). Pre-averaging (R A.4) is the cheapest way back under budget for directional GI, which makes it a first measurement on the phone tier.
- Each extra GI domain multiplies these figures: per-layer GI, section 6.3; across groups, section 4.7.
- Preserving 3b's falloff (section 4.6.1) adds memory depending on the option: K1 adds a direct-light target in the domain (8 bytes a texel, 8.9 MiB at Medium 1080p and 63.3 MiB at full-scale 1440p, estimates). That would take the phone Medium configuration from 60.1 to 69.0 MiB, over its 64 MiB budget. K2's light-table variant adds almost nothing.
- **Judgment:** the estimates assume Rgba16Float almost everywhere. Section 5.2's packed formats are the first lever if they hold quality.

## 4. Architecture

All passes here are **Proposed (owner to approve)**, with the options section 5 measures marked. The fragment path is the baseline, because WebGL2 needs it (decided). Section 5.1 covers a compute path.

### 4.1 Where GI plugs into today's frame

Today, per layer group: the light pass, then the item pass reading the light buffer at its pixel, then motion, blur and offsets; then the scene composite, bloom and the final pass (F2; `renderer.rs:4333-4686`). **Proposed:** a **GI stage** runs per **GI domain**, before the first group that reads it, inside the same encoder. The groups that read a domain bind its output in their item pass, beside the light buffer in bind group 2. WebGL2 allows 16 sampled textures per stage and 4 bind groups (`wgpu-types-30.0.1/src/limits.rs:584-607`), and the light bind group uses 4 textures today (F5), so there is room for GI's outputs without a new bind group. Item shaders become `rgb *= mix(1, ambient + light + gi, lit)`; mapped art uses the directional form (section 6.1). The screen pass (UI) never reads GI.

### 4.2 The GI domain and world anchoring

- **Domain:** a rectangle in its layer group's world space (each group has its own view, F3). It covers the view plus a margin (section 5.8) and is snapped so its origin is a whole multiple of the **coarsest** cascade's probe spacing. Probes of every cascade then sit at fixed world positions while the camera pans.
- **Texel size in world units:** 1 / (zoom × output pixels per logical pixel × GI scale), with the zoom **quantized to powers of two** for the GI's texel size, so zoom changes don't move the grid every frame. Between quantized steps, the item shaders read GI at the fractional scale. **Judgment:** needed for Q3; an alternative is re-anchoring every frame with temporal blending, measured by Q3 if the quantization proves visible.
- **History:** the previous frame's output is reused for bounce (section 4.5), shifted by the whole-texel camera move, which is exact. Newly exposed edge strips start from zero bounce.

### 4.3 Passes (fragment baseline)

Sizes are for one domain of W x H GI texels (W = output width × GI scale × (1 + 2 × margin)).

| # | Pass | Inputs | Outputs (format) | Resolution | Draw shape |
| --- | --- | --- | --- | --- | --- |
| P1 | **Inject**: emitters and occluders into GI inputs | The domain's draw items: sprites (coverage, color), meshes, text, all 3b lights as emitters (section 4.6) | Emission and emitter direction (Rgba16Float, plus Rgba16Float for spot direction and cone where any spot exists); albedo and occlusion (Rgba8Unorm: albedo RGB, occlusion or transmittance in A); height (R16Float) in 2.5D height mode | W x H | Instanced quads, as the item pass draws today. The only pass that scales with item count. |
| P2 | **JFA seed** | Occlusion | Seed coordinates (Rg16Float or Rg32Float, section 5.2) | W x H | Full-screen triangle |
| P3 | **JFA steps** | Seeds | Seeds (ping-pong) | W x H | log2(max(W, H)) full-screen passes (R A.5); fewer if cached (section 5.3) |
| P4 | **Distance** | Seeds | Signed distance (R16Float), in GI texels | W x H | Full-screen triangle |
| P5 | **Cascades**, from the top down | Emission, albedo and occlusion, distance, previous output (bounce), cascade i+1 | Cascade i radiance plus transmittance (Rgba16Float), probe-first or direction-first (section 5.4), ping-pong | Cascade 0: (W/s)(H/s) probes × 4 directions; equal storage per cascade at 4x branching | One full-screen pass per cascade, about log4(diagonal) passes (5 in the prototype); merge per section 5.7 |
| P6 | **Integrate**: irradiance from cascade 0 | Cascade 0 | Irradiance (Rgba16Float); directional terms (section 6.1) | W x H | Full-screen triangle |
| P7 | **Surface resolve** | Irradiance, occlusion, albedo | Lit-surface radiance for occluder texels (section 4.5); next frame's bounce source | W x H | Full-screen triangle |
| P8 | **Read** (in each group's item pass) | Irradiance and directional terms | Shaded pixels | Group target | Existing item draws |

Notes:
- P1 draws the same items as the item pass through the domain's view. Batching reuses `batch_passes` (F2) with a GI shading mode, so 3b's sorting, sway and transforms carry over.
- All passes fit WebGL2's 4 color attachments and 32 bytes per sample (`limits.rs:584-607`). P1 writes at most 3 targets (Rgba16Float 8 + Rgba16Float 8 + Rgba8 4 = 20 bytes).
- The engine's offscreen targets lack `STORAGE_BINDING` today (F2). The fragment path doesn't need it; a compute path does (section 11).

### 4.4 Tiers

| Tier | GI path | Formats | Limits that bind | Floor |
| --- | --- | --- | --- | --- |
| **WebGL2** (desktop browsers, Android without WebGPU) | Fragment passes P1-P8 (decided: full GI) | Rgba16Float where `EXT_color_buffer_float` renders (SwiftShader passes, F4); real browsers not confirmed, else the 8-bit encoding (section 5.2) | 4 attachments, 16 sampled textures, no storage, no compute (`limits.rs:584-607`; F4); no GPU timestamps | None (`SPEC.md:38`); Low preset by default, must run and pass the quality bar |
| **WebGPU** (iPhone 15 on iOS 26, S24 on Chrome, desktop browsers) | Same fragment passes. A compute path only where section 5.1 measures a gain | Rgba16Float; `Rg11b10Ufloat` only with its feature (F1) | Adapter limits (F1); Chrome timestamps rounded to 100 µs (F4); Safari timestamps not confirmed | 1080p60 on the phones (iPhone proof as decided) |
| **Native** (RTX 3060 to 5090, Deck, macOS, Windows) | Fragment baseline; compute allowed (`SPEC.md:48`) where measured faster | Rgba16Float, others probed | Adapter limits | 1440p120 desktop, 800p90 and 800p60 Deck. **Judgment** from the research's section 4.18: the Deck is the tightest native case. |
| **8-bit fallback** (devices failing `hdr_support`, F2) | Same passes (decided: GI works there) | Rgba16Float if renderable at 1 sample (the fallback can be caused by MSAA float or `Rg11b10Ufloat` alone, `renderer.rs:142-170`), else the 8-bit encoding | As its tier | As its tier |

### 4.5 Surfaces: replacing the wall hack

The prototype lights wall texels by sampling neighbors (brief). **Proposed:** RC fluence is defined in free space (R A.3: "tracks the fluence across space, rather than on surfaces"), so:
- Occluder texels take their **lit-surface radiance** in P7 from the irradiance of the free-space texels **along the outward distance-field gradient**, one texel outside the surface, where the field is defined.
- Their bounce emission for the next frame is that radiance times albedo (P7).
- **Measure:** Q9 against the CPU reference's surface fluence.

Alternative: probes placed at surfaces. That is more accurate and needs a second probe set; measure its cost if Q9 fails.

### 4.6 3b's lights as GI emitters (decided; how is Proposed)

| 3b light | As a GI emitter (Proposed) | Calibration test |
| --- | --- | --- |
| `PointLight` | **Decided Nov 1, 2026 (answer 9): its light follows 3b's Karis falloff curve closely** at every distance up to `radius`, at extra cost. How is Proposed: section 4.6.1 | Section 4.6.1's calibration test |
| Spot (`Cone`) | The same, with 3b's `cone_factor` applied; emitter direction and cosines evaluated when a ray reaches the light | Section 4.6.1; inside, edge and outside the cone within 5% |
| `Light::Sprite` (cookie) and `Light::Mesh` | Drawn into emission with their tint, as today into the light buffer | Pixel-for-pixel emission equals the 3b light buffer's input |
| `Light::Ray` | Its shaft shape drawn into emission (dust included) | As above |
| `PointLight.height` | Used by height-aware occlusion (section 6.2) and six-way shading (section 6.1) | Section 6 tests |
| Ambient ranges | **Decided Nov 1, 2026 (answer 10):** rays leaving the domain return the layer's ambient as sky radiance. The rejected alternative was black outside (TypeGPU's choice, "a black exterior", R A.6) | Q4 and an open-sky scene |

- **When GI is on for a group,** its point and shape lights gain occlusion and bounce, with point and spot lights keeping 3b's curve (section 4.6.1). Light rays drawn in the air (`Visual::Ray`) still draw additively as today.
- **When GI is off,** 3b's light path is unchanged and its goldens stay.

### 4.6.1 Preserving 3b's Karis falloff (Decided: preserve closely; how is Proposed)

**Why GI alone doesn't (Judgment, not confirmed from a source opened):** in 2D, light from a small emitter spreads over a circle's circumference, so free-space fluence falls roughly as 1/d. 3b's point lights use Karis's windowed inverse square over `core`, `saturate(1 - (d/r)^4)^2 / ((d/core)^2 + 1)` (`docs/spec/render.md:208`). That curve falls faster and ends exactly at `radius`. Shaping a plain emitter can't make positive 2D transport fall faster than its natural rate, so preserving the curve needs one of these:

| Option (Proposed) | How | Matches 3b's curve | Cost | Memory |
| --- | --- | --- | --- | --- |
| **K1. 3b direct term plus GI indirect** | Each point or spot light keeps 3b's analytic direct light, drawn as today as instanced quads over its radius (F5), times a **visibility** term: a short march from the pixel toward the light through the GI distance field (P4). The cascades don't carry these lights' emission (no double counting). Their light enters GI only as **bounce**, from the surfaces it lights (P7), so P7 needs their direct light inside the GI domain too: one extra direct-light target there. | Exactly 3b's formula, with shadows | Grows with **lights × covered pixels × march steps**. Not flat in light count, so goal 2 fails for direct light unless shadows are capped (for example the strongest N lights) | +8 bytes a GI texel: 8.9 MiB at Medium 1080p (pushing the phone to about 69.0 of 64 MiB), 63.3 MiB at full-scale 1440p |
| **K2. Distance-shaped emitters inside the cascades** | P1 marks each point-light texel with a light index (in the emission target's alpha) into a small **light table** texture (center, core, radius, cone). When a ray in P5 reaches such a texel, the radiance it returns is scaled by g(d) = Karis(d) / F(d), where d is the distance from the probe to the light's center and F is GI's own falloff for that emitter, calibrated once. Bounce then follows automatically. | Exact for cascade 0's intervals; approximate where upper cascades' intervals are interpolated (R A.1, A.2), so the error must be measured | Flat in light count (per-hit arithmetic and one table fetch); P1 unchanged in shape | A light table (1,000 lights × 16 bytes, under 0.1 MiB); no per-texel target |
| **K3. Control: a disc matched at `core` only** | The original proposal | Only at d = core | As base GI | None |

**Calibration test (thresholds Decided Nov 1, 2026, answer 20).** One point light in open space, then the same with an occluder, at core = 16, 64 and 256 world units and radius = 8 × core.
1. Sample the GI-lit floor at d / core = 0.25, 0.5, 1, 2, 4 and 8 along 8 directions, and compare with 3b's CPU `falloff` (`light.rs`, the reference the 3b shaders follow).
2. **Pass:** within 5% relative, or 1/255 after tone mapping, whichever is larger, at every sample; at most 1/255 beyond `radius`; spots within 5% inside, at the edge and outside the cone.
3. **With the occluder:** the shadowed region is at most 1% of the unoccluded value (as Q2).
4. Repeated in the 1-to-1,000-light test (section 3.3), where K1's growth is reported against K2's flatness.

**Order (Decided Nov 1, 2026, answer 18).** "Cost flat in the number of lights" (goal 2) binds the direct light from 3b's point and spot lights too.
- **K2 is built first** and checked by the calibration test, with K3 as the control.
- **K1 is built only if K2 fails it,** and then only as a **capped fallback for the strongest N lights**, so direct-light cost stays bounded. N and the rule for choosing the strongest are design questions for that milestone, if it happens.
- Both are measured on calibration error, GPU time at 1, 10, 100 and 1,000 lights, and memory.

**Scope (Decided Nov 1, 2026, answer 19):** only point and spot lights have a 3b falloff curve. Shape lights, light rays and emissive art keep GI's own transport, since their 3b look is a drawn shape rather than a curve.

### 4.7 Across layer groups (owner chooses; options with costs)

Each layer group sees the camera through its own parallax and zoom, and today a light lights only its own group (F3, F5). Cost multipliers are relative to one domain (section 3.4's memory, and one GI stage's time).

| Option | What lights what | Memory | GPU time | Risks |
| --- | --- | --- | --- | --- |
| **A. Independent per group** | A group's emitters light and its occluders shadow only that group (like 3b) | × groups with GI | × groups with GI | No light crosses layers; a playfield torch doesn't touch the background |
| **B. One shared domain** in the playfield's space; other groups read it through their own view mapping | Everything lights everything, in playfield coordinates | × 1 | × 1, plus a remapped read per group | Parallax groups are lit at the wrong place: a background at parallax 0.5 reads light from where the playfield is, not where it appears. **Judgment:** acceptable only for groups near parallax 1 |
| **C. Thin volume**: K group slices solved together, light passing between neighbor slices with an art-directed transmittance | Front layers shadow back ones, and light crosses layers | × K | × K, plus a coupling pass per pair | Most cost; parallax still means slices don't align in world space, so coupling happens in screen space |
| **D. Per group plus injection**: each group's domain is independent, but marked emitters also inject into other chosen groups' domains at a set strength | Torches light the background at its own place, no cross-layer shadows | × groups with GI | × groups, plus extra injection draws | Cross-layer shadows absent; art-directed |

**Measurement order (Decided Nov 1, 2026, answer 8):** the diorama with 1, 2 and 3 GI groups under A, B and D first, then C; the owner chooses from the results. GPU time and memory per option on the Intel Arc and SwiftShader; images side by side. **Judgment:** D gives the most look per cost for parallax side-scrollers, and B for single-plane top-down games. Option C is the "thin-volume" form the brief names (section 6.3), and the owner decided 3b-GI ships per-layer or thin-volume GI. The choice among the four is the owner's after these measurements.

## 5. Options to evaluate, not assume

Every option is measured on the same scene set (section 8) with the same metrics:
- GPU time per pass (Intel Arc native, Intel Arc WebGPU in Chrome, later the floor devices);
- memory (`FrameCost`);
- the quality tests Q1 to Q4 and RMSE against the CPU reference.

"First" picks are **Judgment**, saying only what to measure first.

### 5.1 Fragment against compute

- **Trade-off.** Fragment is required on WebGL2 (decided) and works everywhere. Compute can share rays between threads, which the pre-averaging measurements relied on through SIMD shuffles (R A.4), but needs the engine compute API (section 11) and storage targets. Two paths double shaders and goldens.
- **Measure.** P3 (JFA) and P5 (cascades) in both on the Intel Arc and WebGPU in Chrome, at GI scale 1/2. The compute path must beat fragment by at least 20% GPU time on a floor device to be kept (Proposed threshold).
- **First (Judgment):** fragment, since it is required anyway, then compute for P5 only.

### 5.2 Texture formats

- **Options.** Cascades in Rgba16Float (8 B), or `Rg11b10Ufloat` for radiance plus a separate R8 transmittance (4 + 1 B, and `Rg11b10Ufloat` rendering needs a feature, F1), or RGBA8 with a shared-scale encoding for the 8-bit fallback. JFA seeds in Rg16Float (exact for integer coordinates only up to a limit; IEEE half's exact-integer range is not confirmed from a source opened here) or Rg32Float or integer formats (WebGL2 renderability not confirmed).
- **Measure.** Memory; error against reference in dim and HDR scenes (TypeGPU notes half precision "limits accuracy in very dim and high-dynamic-range scenes", R A.6); a banding check; JFA correctness at the largest domain (an exact distance-transform comparison against the CPU's `glyphs::distance_field`, F5).
- **First (Judgment):** Rgba16Float everywhere, matching the prototype, then the packed alternatives on the phone tier, where memory binds.

### 5.3 Rebuilding the distance field every frame against caching

- **Options.** (a) Full JFA every frame. (b) Cache static occluders' field per domain, shift it with the camera by whole texels, recompute only newly exposed strips and dirty rectangles where nodes moved, and combine with a per-frame field of dynamic occluders by `min`.
- **Measure.** P2-P4 time at 1/4, 1/2 and 1 scale; the share of frames with large dirty areas in the diorama's camera cycle; correctness against a full rebuild (must be bit-identical for the cached part).
- **First (Judgment):** full rebuild; cache only if P2-P4 exceed 15% of GI's budget.

### 5.4 Direction-first against probe-first layout

- **Trade-off.** Direction-first allows hardware bilinear filtering in the merge, but GM Shaders' authors say it "is NOT actually faster" while "easier for debugging" (R A.4); the Chalmers thesis found it more cohesive to debug (R A.4).
- **Measure.** P5 time both ways with the same merge; the cascade debug view's readability (a judgment the owner makes from images).

### 5.5 Pre-averaged cascades

- **Trade-off.** "a whopping 75% reduction in both samples and memory storage" (R A.4), against losing per-ray data in upper cascades; the merge only needs the average anyway (R A.4, Split RC).
- **Measure.** Memory (the estimates show it halves the phone configuration's cascade cost, section 3.4), time, Q1 and RMSE.

### 5.6 Cascade 0 resolution

- **Options.** Probe spacing 1, 2 or 4 GI texels × GI scale 1/4, 1/2 or 1; interval length t0 (the prototype uses the diagonal over (4^5 - 1)/3, `allocate()`); directions 4 (prototype, 4x branching) or 2x branching (Sannikov's flatland). Radiant 2d found 4x "seemingly produced higher quality:cost ratio" (R A.1). Leaks signal too-wide cascade 0 spacing (R A.2), so Q2 is the binding test.
- **Measure.** The full grid of combinations on Q1, Q2 and RMSE, plus time and memory; report the cheapest combination passing all.

### 5.7 Merge strategy

- **Options** (R A.4b): vanilla bilinear; bilinear fix (4x rays below the top); nearest fix; nearest-interlaced; holographic (HRC, compute-only in the sources found, so a fragment version would be our own); plus interval overlap.
- **Measure.** Q1 (ringing), Q2 (leaks), the HRC paper's small-light case (R A.3), time and memory.
- **First (Judgment):** the bilinear fix, since its source shows it removing ringing and small-occluder leaks without a substitute artifact (R A.2), against vanilla as the control.

### 5.8 An off-screen margin

- **Options.** Margins of 0, 10%, 25% and 50% of the view on each side, plus how the outside behaves (black, or ambient as sky, section 4.6). Godot's 2D distance field defaults to 20% beyond the view on each side (R B.2).
- **Measure.** Q4 at each margin and memory (area grows as (1 + 2m)²: 1.44x at 10%, 2.25x at 25%, 4x at 50%).
- **First (Judgment):** 25%, the estimates' baseline.

## 6. 2.5D features (decided: all three ship)

### 6.1 Sprites lit by directional radiance: six-way maps and normal plus height maps

- **Today.** Mapped art is shaded by a pseudo-normal against four light targets: undirected, directional color with summed intensity, and six half-axis weights (`lit_mapped`, `renderer.rs:262-293`).
- **Proposed.** P6 also writes GI's **directional irradiance** in a form the same shader reads: either (a) **4 direction bins** from cascade 0 (the prototype's 4 directions), or (b) **first-order spherical harmonics** (4 coefficients per channel, 3 Rgba16Float targets), merged from the upper cascades. Six-way maps read the half-axis weights derived from it; normal maps evaluate Lambert against it.
  - **Height maps** give per-texel height above the sprite's plane, used for self-shadowing (a short march in the height map toward the light's dominant directions) and for the z component of the normal.
  - **Measure first:** the AAA research's prototype 1 ("render a sphere-normal test sprite under one moving light with 4 bins versus SH-L1 and compare against the six-way result", `docs/research/aaa-2d-features.md`, 4.3).
- **New art input (Proposed).** `AtlasBuilder::add_normal(id, image, normal_map, height_map: Option<Image>)` beside `add_lit` (six-way). Normal maps as linear `Rgba8Unorm` map pages like six-way pages.
- **Test scenes.** A sphere sprite with six-way maps and one with a normal map under (a) one moving point light, (b) two opposite lights, (c) a large area light. Twelve texels match a CPU reference within 4 levels, as the six-way scene's test does today (`docs/spec/render.md:231`).

### 6.2 Height-aware occlusion (top-down and isometric)

- **Inputs.** Occluders carry a **height** (world units toward the viewer); receivers and emitters carry one too (`PointLight.height` exists, F3). **Decided Nov 1, 2026 (answer 15):** until 3b-D adds Z, height is the per-node `GiNode::height` (section 7). The options below remain Proposed.
- **Options:**
  - **(a) Height-field march.** A ray from receiver height h_r toward an emitter or hit point at h_e is blocked by an occluder texel only if the occluder's height exceeds the ray's height there. It needs the ray's height along each interval, which works for the march but not exactly for merged intervals. Cascades merge along a 2D direction without a height, so it is approximate beyond cascade 0. **Judgment:** needs measurement against a 2.5D CPU reference.
  - **(b) Height slices.** K horizontal slices (for example 4), each a 2D domain that sees only occluders taller than the slice, with receivers reading the slice at their height. Exact per slice, × K cost.
  - **(c) Shadow-only.** Height affects only direct emitter shadows, through a separate height-field shadow test in the item shader for the 4 to 8 strongest lights. Not flat in light count, so it fails goal 2 unless capped.
- **Reference work.** Snyder's height-field GI uses multi-resolution pyramids, sampling occluders "from coarser levels of the pyramid the farther away they are" (R A.7). It is the closest published idea to (a), and 3D terrain, not sprites.
- **Measure.** A top-down scene (walls of heights 0.5, 1 and 2 against a light at height 1): visible-from-light regions against the CPU reference; cost and memory per option.

### 6.3 Per-layer and thin-volume GI for parallax side-scrollers

- **Proposed.** This is section 4.7's options applied to parallax: **per-layer** = options A or D; **thin volume** = option C.
- **Test scene.** The diorama's groups (background at parallax 0.5, playfield, foreground at 1.2): a torch in the playfield, fog layers between. The owner picks after section 4.7's measurements.

## 7. Public API (attachment model Decided Nov 1, 2026; names and details Proposed)

Four attachment points exist in the code (F6). **Decided (answer 6):** per-layer GI ranges plus per-node `set_gi` overrides, with every light an emitter. The exact names and fields below are still a proposal, settled when M2 and M12 build them. The alternatives are kept for the record.

```rust
// Renderer settings, set in Game::load like layer groups (F5): which groups get GI, and how.
renderer.set_gi(Gi {
    preset: GiPreset::Medium,          // Low (1/4) | Medium (1/2, spacing 2) | High (full scale) | Custom(GiQuality { scale, spacing, margin, ... })
    domains: vec![GiDomain::group(1..=3)], // which layer groups have GI (section 4.7's option decides cross-group fields)
    bounce: 1.0,                       // 0 = direct only
    sky: GiSky::Ambient,               // rays leaving the domain see the layer's ambient (decided)
})?;

// Scene, per layer range (like fog and lighting ranges, blended between steps):
scene.set_gi_layers(vec![GiLayers::occluding(1..=2), GiLayers::emissive_only(3..=3)])?;

// Scene, per node (like set_lit): overrides.
scene.set_gi(rock, GiNode::occluder(Occlusion::Binary { threshold: 0.5 }))?;
scene.set_gi(glass, GiNode::occluder(Occlusion::Transmittance).albedo(Color::linear(0.6, 0.8, 1.0, 1.0)))?;
scene.set_gi(lava, GiNode::emitter(Color::linear(4.0, 1.2, 0.2, 1.0)))?;     // emissive art
scene.set_gi(pillar, GiNode::occluder(Occlusion::Binary { threshold: 0.5 }).height(48.0))?; // 2.5D
scene.set_gi(ghost, GiNode::none())?;                                         // neither occludes nor emits
// Lights need nothing: every Visual::Light is an emitter when its group has GI (decided).
```

- **Albedo:** by default the art's color (straight, linear) times the tint; `.albedo(...)` overrides it.
- **Lit amount:** `set_lit(handle, 0)` keeps meaning "not lit", so the node ignores GI as a receiver, but it can still emit or occlude.
- **Art-side maps:** `AtlasBuilder::add_lit` (six-way, exists) and `add_normal` (section 6.1). An optional occlusion mask page follows if the owner picks occluder alternative (d).
- **Quality presets:** Low, Medium and High as in section 3.1, plus `Custom`. Presets are data the bench measures.
- **Debug views** (`Renderer::set_gi_debug(Some(GiDebug::...))`, like `set_overdraw_view`): `DistanceField`, `Occlusion`, `Emission`, `LightOnly` (GI irradiance without albedo), `Cascade(i)`, `Directional`, `Bounce` (previous-frame source), `ThinOccluders` (occluders under the minimum thickness, section 2.1).

**Alternatives not chosen:**
- **(i)** Per-node only, with no layer defaults. More calls, since every sprite needs one.
- **(ii)** New `Visual::Occluder(Shape)` nodes: art-independent, like Godot's polygons (R B.2).
- **(iii)** Per-texture material pages only: authored with the art, no per-placement control.
- **(iv)** Per-layer only: cheapest to use, and can't mark a single emissive sprite.

**Judgment (why it was proposed):** it needs the fewest calls for scenes whose layers mostly agree, and keeps per-node control.

## 8. Testing

### 8.1 Standard scenes (built by the look test, like the 3b scenes, with lint specs)

| Scene | Brief | Tests |
| --- | --- | --- |
| Closed box, one light | yes | Q5, Q7, golden |
| Thin walls | yes | Q2, golden |
| Many small lights (1 to 1,000) | yes | section 3.3, Q1 |
| Large area lights | yes | RMSE against reference, golden |
| Dense occluders | yes | RMSE, P2-P4 timing, golden |
| Fast camera pan | yes | Q3, Q4 |
| Ringing probe, bleed box, switch, lit wall, entry | added | Q1, Q6, Q8, Q9, Q4 |
| Occluder set (soft edge, glow, glass, threshold) | added | section 2.2 |
| Six-way and normal sphere sprites; top-down heights; parallax diorama | added | section 6 |
| The 3b diorama with GI | added | the gate's golden and budgets |

### 8.2 Goldens (decided: exact, per rasterizer)

Each scene renders a **fixed frame sequence** from a cleared GI history: frame 0, then N frames with fixed inputs, then the golden frame. N is 60 for bounce scenes (Proposed). The golden is the hash after the sequence, on WARP, lavapipe, SwiftShader (WebGL2) and the pinned WebGPU GPU, like every pixel golden today (F7). Accuracy against the CPU reference uses tolerances (section 2); goldens catch regressions. Sanity checks run before every golden, as the engine's practice requires.

### 8.3 Benchmarks

- `cargo xtask bench` gains the GI scenes, with per-pass labels for P1-P7. Compute passes need timestamp support added (section 11).
- Baselines are per device, as decided for 3b-P step 5.
- The iPhone proof is GI on against off (decided).
- CI does not exist yet (F7); everything runs locally through `cargo xtask check` and `cargo xtask bench`.

## 9. Comparison method

**Targets (decided):**
- Unity 6.6 (URP 2D lights and Shadow Caster 2D);
- Godot 4.7 (Light2D and LightOccluder2D);
- Unreal 5.8 (Lumen with an orthographic camera);
- the browser RC demos (Jason McGhee's posts, TypeGPU's examples) where a scene can be reproduced.
- The engines need installing, which needs the owner's approval first (decided). **Decided Nov 1, 2026 (answer 14):** installing them is asked again when M6 is reached. The browser demos run in Chrome with nothing installed.

**Proposed method:**
1. **Same scenes:** the section 8 scenes rebuilt in each (geometry and lights from one description; simple shapes so every engine can build them). Where an engine can't express something (no bounce in Unity or Godot, R B.1 and B.2), the comparison records "not supported" rather than approximating it.
2. **Same machine and resolution:** the Intel Arc at 1920x1080 and 2560x1440, vsync off, release builds, with each engine's version recorded.
3. **Quality:** RMSE against the CPU reference, plus Q1 (ringing), Q2 (leak), Q3 (stability) and Q4 (pop-in) where an engine can produce the frames; side-by-side images for the owner.
4. **Cost:** GPU frame time from each engine's own profiler where it has one (otherwise frame time), at 1, 10, 100 and 1,000 lights. Godot's 15-per-item and 256-per-frame light caps (R B.2) will show as dropped lights, and are recorded as such.
5. **Memory:** where an engine reports render-target memory.
6. **Fairness rules:** each engine at its documented best quality setting and at its default, both reported. No engine is tuned per scene unless all are. Browser demos are compared on quality and their own reported timing only, since they run at fixed resolutions.

## 10. Risks and open questions

1. **WebGL2 cost.** Full GI in fragment passes (decided) may be slow on weak WebGL2 devices; the floor doesn't apply there, but "must run" still has a lower bound. *Mitigation:* the Low preset; measure on SwiftShader and a real WebGL2 browser.
2. **Memory on phones.** Section 3.4's estimates are tight against 64 MiB with directional GI, and the mobile tier isn't decided. Falloff option K1 would push Medium over budget (section 4.6.1).
3. **Preserving 3b's falloff (decided) has no proven method.** K2's accuracy in upper cascades is unmeasured. If it fails the calibration test, the capped K1 fallback lights only the strongest N lights exactly, and the rest keep K2's error (section 4.6.1). Judgment: the 1/r behavior of 2D transport is not confirmed from a source opened.
3a. **Desktop High at full scale may fit neither budget (Judgment, from estimates and cited timings, not measured).** Memory: the plain full-scale configuration is about 807 MiB, or about 997 MiB with directional output, against 256 MiB. Only a 10% margin with probe spacing 2 and pre-averaging fits (212.6 MiB), and only without directional output (section 3.4). Time: 8.3 million GI texels in 2.0 ms on an RTX 3060 looks unlikely beside the cited 2D timings (section 3.1). What gives is decided (answers 16 and 17): memory is decided at M6 from measurements, and on missing 2.0 ms High falls back to GI scale 1/2.
4. **Half precision.** Precision loss in dim and HDR scenes and in JFA coordinates (R A.6; section 5.2).
5. **Bounce feedback.** Stability at high albedo, and the response-time target against noise (Q5, Q8).
6. **Directional representation.** Decided Nov 5, 2026 from prototype 1: every build reads cascade 1's 16 directions directly (`DECISIONS.md`, "3b-GI M7, reading cascade 1" and "one read for every build").
7. **Height-aware occlusion.** Merged intervals carry no height (section 6.2, option a): unproven.
8. **Cost per domain.** Every GI domain multiplies cost (section 4.7); parallax-heavy scenes may need option B or D.
9. **Merge artifacts.** Every published fix trades rays, memory or another artifact (R A.4b).
10. **HRC.** Compute-only in every source found (R A.6). A fragment version would be new work.
11. **Goldens.** Float differences per rasterizer are already handled per rasterizer; long feedback sequences may amplify driver differences on the pinned WebGPU GPU. Keep N small.
12. **Dependencies on other work.** 3b-P's device baselines (cost numbers), 3b-P step 6 (HDR output), 3c (particles as emitters), 3b-D (real Z for heights).

## 11. The engine compute API: its own design questions

The engine compute API is designed with its first real user (`DECISIONS.md`, "3b-P step 2"), and the owner decided it is designed within 3b-GI as its own questions. These are those questions; none is answered here.

1. **Is a compute path needed at all for GI?** Only if section 5.1 shows compute beating fragment by the threshold on a floor device. If not, the API waits for 3c's particles.
2. **Level:** a thin wrapper (pipelines, bind groups, dispatch) or a small pass description that the renderer schedules beside render passes in the same encoder?
3. **Resources:** how storage textures and buffers are made. Today's offscreen targets lack `STORAGE_BINDING` (F2). Add a usage flag to `Target` and `fit_offscreen`, or keep separate types?
4. **Formats:** which storage formats GI needs, and whether each is storage-capable on WebGPU and every native backend. `rgba16float` as a storage texture is not confirmed from a source opened here; the only tested storage format is `rgba8unorm` (F4).
5. **GPU timing:** compute passes need `ComputePassTimestampWrites`; `GpuTimer` handles render passes only (F4).
6. **Shared shader code:** how WGSL is shared between fragment and compute versions of the same pass, so both stay equal. They should be equal by golden: the same scene, the same hash on one rasterizer, or a stated tolerance.
7. **Testing:** readbacks exist (`read_buffer`, `read_rgba`; F4). Is a compute golden a texture hash like render goldens?
8. **Tier gating:** keyed to `Capabilities::compute` (F1), with the WebGL2 path always present (decided).
9. **Device loss:** the same rebuild path as render resources (F1).
10. **Particles:** does the API's shape also serve 3c's GPU particles, so it isn't designed twice?

## 12. Milestones for ROADMAP's 3b-GI step 4 (Decided Nov 1, 2026, in this order)

Each ships something testable, test-first, one change at a time, with its own design questions where it adds decisions. "Q" items are section 2's tests.

| # | Deliverable | Acceptance criteria | Depends on |
| --- | --- | --- | --- |
| M1 | **CPU reference and scene set:** the headless 2D reference tracer and the section 8 scene descriptions | Reference reproduces analytic cases (a disc light in open space) within 1%; runs within the suite's time limits | none |
| M2 | **GI inputs and distance field, with debug views:** P1-P4 in fragment passes; the minimal API (`set_gi`, `set_gi_layers`, `GiNode` occluders); `DistanceField`, `Occlusion` and `Emission` views | JFA field equals the CPU distance transform within 1 texel; goldens on all four rasterizers; occluder scenes' inputs as section 2.2 | M1 |
| M3 | **Base cascades:** P5-P6, vanilla merge, world-anchored domain, all 3b lights as emitters, with point and spot lights through **K2** (distance-shaped emitters and the light table, section 4.6.1) | Q3 bit-identical test; the Karis calibration test on K2 (section 4.6.1); 1 to 1,000 light flatness (section 3.3) on the Intel Arc, direct light included; goldens | M2 |
| M3b | **Only if K2 fails the calibration test:** the capped K1 fallback (3b's direct term with a distance-field shadow march) for the strongest N lights, with its own design questions (N, how "strongest" is chosen) | The calibration test passes for the capped lights; direct-light cost bounded by N and still flat beyond it in the 1-to-1,000 test | M3 |
| M4 | **Bounce and surfaces:** P7, history | Q5, Q6, Q8, Q9 | M3 |
| M5 | **Artifact fixes and temporal stability:** the merge-strategy and margin measurements (sections 5.7 and 5.8) with the owner's picks | Q1, Q2 at the approved minimum thickness, Q4 | M4 |
| M6 | **Performance pass:** sections 5.1-5.6 measured, presets fixed, the compute API (section 11) only if 5.1 justifies it; desktop High at full scale measured against 256 MiB (the desktop memory decision is made here) and 2.0 ms on an RTX 3060 (on a miss, High falls back to GI scale 1/2); the comparison installs asked again | Section 3.1 budgets (ratio on the Intel Arc now; ms on devices when the gate's baselines exist); section 3.4 memory test | M5 (and M3b if built); 3b-P gate baselines for device ms |
| M7 | **Sprite material maps lit by GI (candidate 3):** directional output, six-way and normal plus height maps | Prototype 1 result; section 6.1 tests | M4; prototype 1 |
| M8 | **Shared distance-field effects (candidate 4):** soft shadows, AO, glows and outlines from the GI field | Goldens; cost within the GI budget's remainder | M2 |
| M9 | **Participating media (candidate 6):** transmittance in the march; fog and rays migrated | Glass and fog scenes against reference; existing fog goldens unchanged when media are off | M5 |
| M10 | **Height-aware occlusion** | Section 6.2's scene against the 2.5D reference; owner's pick among 6.2 options | M5 |
| M11 | **Per-layer or thin-volume GI** | Section 4.7's measurements, then the owner's option built; parallax diorama golden | M5 |
| M12 | **Public API and docs:** the full API, `docs/spec/gi.md`, debug views complete | API examples compile in doc tests; spec written (`CLAUDE.md` rule 8) | M7-M11 |
| Gate | **3b-GI gate:** the diorama with GI on all four rasterizers; the quality bar Q1-Q10 green; the iPhone proof and device budgets measured once the gate devices are available; then the demo document (`CLAUDE.md` rule 9) | | all |

The 3D-character look prototype (research prototype 3) runs during 3b-GI for 3b-D (`ROADMAP.md:102`); it is outside these milestones.

## Sources used here beyond the research file

- Sannikov's ExileCon 2023 talk "Rendering Path of Exile 2": the video page is https://www.youtube.com/watch?v=TrHHTQqmAaM (from GGG's ExileCon 2023 playlist, https://www.youtube.com/playlist?list=PLt5SL2R19SuJYs_X6Heh_ZeMMgkB5BsSR; GGG's announcement "[2023] Rendering Path of Exile 2", mirrored at https://devtrackers.gg/pathofexile/p/e45d8539-rendering-path-of-exile-2). Its description: "A talk from Alexander Sannikov, a programmer at Grinding Gear Games. Recorded at ExileCon 2023". It links his Radiance Cascades article (a Google Drive file; the GitHub source was used in the research instead) and a Shadertoy (`mlscz8`, which returned HTTP 403). The page lists English captions, but fetching them returned an empty file twice, so **nothing from the talk's spoken content is used** (not confirmed). The paper's PoE2 statements (R A.1) remain the primary source.
- wgpu-types 30.0.1, `src/limits.rs:584-607` (the WebGL2 limits' documentation: 4 bind groups, 16 sampled textures per stage, 4 color attachments, 32 bytes per sample), read from the local cargo registry.
- `bench/baselines/intel-r-arc-tm-graphics-vulkan-desktop.txt` (the Intel Arc diorama baseline).


## Questions for the owner

None open. Both rounds of questions were answered on Nov 1, 2026 (see "Decided" at the top). Questions still to come belong to later milestones:
- the engine compute API's own questions (section 11);
- the merge strategy and margin picks (M5);
- the comparison installs (M6);
- the across-group option (section 4.7) and the height-aware occlusion option (section 6.2);
- the capped K1 fallback's N, only if M3b is needed.
