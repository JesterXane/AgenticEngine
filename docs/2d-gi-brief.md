# 2D/2.5D global illumination: the owner's brief

Given by the owner on Nov 1, 2026, and kept here word for word as the brief for roadmap
sub-phase **3b-GI** (`ROADMAP.md`). The work starts when the roadmap reaches that sub-phase.

Notes added when it was filed:
- The reference prototype is at `docs/2d-lumen-prototype.html` (the brief names
  `docs/reference/2d-lumen-prototype.html`; there is no `docs/reference/` folder).
- `CLAUDE.md`'s rules apply as well: facts need sources, design gaps go to the owner, every
  change is built test-first, and new dependencies or build steps need approval.

---

# Task: Add a 2D/2.5D global illumination system to the engine roadmap

I'm building a custom game engine in Rust. I want to add a real-time 2D and 2.5D global illumination system inspired by Unreal Engine 5's Lumen. The goal is not to copy Lumen or anyone else's implementation. It is to design our own version for 2D and 2.5D games, with quality as the top priority and performance that matches or beats what other engines offer.

This task produces planning documents only: a design document and a roadmap entry. Do not change engine code in this task.

## Ground rules: no assumptions, no guessing

- Read before you write. Every statement about this engine must come from code you have actually opened. Cite the file path (and line numbers where useful) for each one.
- If something can't be determined from the code, don't fill the gap with a likely answer. Add it to a "Questions for me" list and stop at the checkpoints below until I answer.
- Don't invent APIs. For every crate you mention, check the version in Cargo.lock and confirm the API against that version's docs on docs.rs. If you can't confirm it, say so.
- Don't invent numbers. No performance figures, timings or comparisons unless they come from a measurement you ran or a source you cite. Estimates must be labelled as estimates, with the reasoning shown.
- Label each claim in the documents as Verified (code or source cited), Measured (benchmark you ran), or Unconfirmed (needs my input or a test).
- For claims about other engines or research, cite the source with a link. If you can't find a source, leave the claim out.

## Reference material

- `docs/reference/2d-lumen-prototype.html` is a working WebGL2 prototype of the technique. Read all of it. Treat it as a reference for the algorithm, not as code to port line by line. It contains:
  1. A scene pass that writes emission + occluder mask and albedo textures.
  2. Jump Flood Algorithm passes that build a 2D signed distance field.
  3. Radiance cascades: 5 levels, each with 4× the rays, half the probe density and a 4× longer distance band, merged from far to near.
  4. Bounce light, from sampling last frame's light buffer at ray hits.
  5. A display pass that upsamples the light, plus a standard point-light renderer for comparison.
- Its known weaknesses, which the engine version must solve, not inherit:
  - ringing around small bright lights;
  - light leaking through thin walls;
  - lighting only covers the visible area, so off-screen lights pop in;
  - walls get their lighting from a neighbor-sampling hack;
  - no handling for camera movement (risk of shimmer and crawling);
  - fixed resolutions;
  - no normal-map or height support for 2.5D.

## Phase 1: Understand the engine (stop and report when done)

Answer each of these from the code, with file citations. Mark anything you couldn't find as a question for me.

1. Graphics backend and API (crate, version, shading language), and the minimum feature level or platforms it targets.
2. How a frame is rendered today: render graph or pass structure, render target management, HDR or LDR, color space and tone mapping.
3. How 2D sprites, layers, cameras and coordinate systems work, including units, Y direction, and any pixel snapping.
4. Whether compute shaders, storage textures, float render targets and GPU timestamp queries are available on every target platform.
5. Any existing lighting, shadow or post-processing code, and how it is configured.
6. The ECS or scene structure: how a sprite could be marked as an emitter or an occluder, with color and albedo.
7. Existing benchmarking, profiling, testing and CI setup, especially anything that renders headless or compares images.
8. Where the roadmap lives and what format it uses. If there is no roadmap, ask me where to put it.

**Checkpoint:** stop here. Show me the findings and the questions list, and wait for my answers before Phase 2.

## Phase 2: Research (cite everything)

- Summarize the radiance cascades technique from its primary source (Alexander Sannikov's paper), including the known artifact fixes, such as the bilinear fix and the alternative merge strategies discussed since.
- Research how other engines and libraries handle 2D lighting and 2D GI today. For each one: what it does, its cost model, and its known limitations, all with sources.
- Turn that research into a concrete list of where existing solutions fall short. That list defines what "better" has to mean for us.

## Phase 3: Design document

Write `docs/design/2d-gi.md` (or the location I confirm) with these sections:

1. **Goals and non-goals**, in measurable terms.
2. **Quality bar.** Every item needs a pass/fail test:
   - no visible ringing at default settings;
   - no leaks through occluders at or above a minimum thickness, which you propose and justify;
   - temporally stable while the camera pans at sub-pixel speeds, with the GI grid anchored to world space;
   - no popping when lights enter from off-screen;
   - bounce lighting converges without blowing up;
   - correct color bleeding;
   - HDR and color space handled correctly from end to end.
3. **Performance bar.** GPU time and memory budgets per resolution on target hardware. Ask me which hardware and target frame rate if Phase 1 didn't settle it. Cost must stay flat as light count grows; prove it with a test plan covering 1 to 1,000 lights.
4. **Architecture.** Each pass with its inputs, outputs, formats, resolution and dispatch shape, and where it plugs into the existing frame from Phase 1.
5. **Options to evaluate, not assume.** For each option: the expected trade-off and how you would measure it.
   - Fragment vs compute passes.
   - Texture formats (for example RGBA16F vs packed formats).
   - Rebuilding the SDF every frame vs caching static occluders and updating only dirty regions.
   - Direction-first vs probe-first cascade layout.
   - Pre-averaged cascades.
   - Cascade 0 resolution.
   - Merge strategy.
   - An off-screen margin.
6. **2.5D features:**
   - normal-mapped sprites lit from directional radiance;
   - height-aware occlusion for top-down and isometric games;
   - per-layer or thin-volume GI for parallax side-scrollers.
7. **Public API.** How a game marks emitters, occluders and materials, plus quality presets and debug views (distance field, light only, cascade levels).
8. **Testing.**
   - A standard set of test scenes: closed box with one light, thin walls, many small lights, large area lights, dense occluders, fast camera pan.
   - Headless golden-image tests with tolerances.
   - GPU timestamp benchmarks run in CI where possible.
9. **Comparison method.** A fair way to compare quality and cost against other engines on the same test scenes. Ask me which engines to compare against.
10. **Risks and open questions.**

## Phase 4: Roadmap entry

Add the feature to the roadmap in the existing format, as milestones. Each milestone has:
- a deliverable;
- acceptance criteria tied to the quality and performance bars;
- dependencies on other engine work found in Phase 1.

Order the milestones so each one ships something testable. A suggested shape, to adjust to what the engine actually has:
1. SDF and debug view.
2. Base cascades.
3. Bounce.
4. Artifact fixes and temporal stability.
5. Performance pass with measurements.
6. 2.5D features.
7. Public API and documentation.

## Output

- `docs/design/2d-gi.md`, plus the roadmap edit.
- A short summary for me listing what is Verified, what is Unconfirmed, and every open question.

---

Owner's instruction with the brief: add it to the correct phase of the engine plan, finish the
step in progress, and begin it when the roadmap gets there.
