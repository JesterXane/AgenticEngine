# AAA-quality 2D and 2.5D features: the owner's research brief

Given by the owner on Nov 1, 2026, word for word below. The owner added: "No assumptions and no
guessing. Use another agent to do this research and provide recommendation compared to my
current roadmap on what should be injected or built upon to make this produce immaculate games.
Give me what would work well, what would not, and what I could re-design to make it better
compared to other engines."

---

# Task: Research the features needed for AAA-quality 2D and 2.5D games in this engine

I'm building a custom game engine in Rust. I want it to produce 2D and 2.5D games at AAA visual quality, and to do better than general-purpose engines (Unity, Unreal, Godot) on quality and performance for this kind of game.

This task is research and fit analysis only. Do not change engine code or the roadmap. The output is a research report I'll use to decide what goes on the roadmap.

## Ground rules: no assumptions, no guessing

- Every statement about this engine must come from code you have opened. Cite the file path (and lines where useful).
- If something can't be determined from the code or a source, don't fill the gap with a likely answer. Add it to a "Questions for me" list.
- Every claim about other engines, shipped games or techniques needs a source link: official docs for the current version, a GDC/SIGGRAPH talk, a paper, or a developer's own blog or postmortem. Forum opinions and secondhand summaries don't count.
- "The docs don't mention X" is not the same as "the engine can't do X". Write whichever one you can actually support.
- For every Rust crate, check the version in Cargo.lock and confirm its API on docs.rs for that version.
- No invented numbers. Costs and effort are either measured, cited, or labelled as estimates with the reasoning shown.
- Label each claim in the report: Verified (code or source cited), Measured (you ran it), or Unconfirmed (needs my input, a source, or a prototype).

## Phase 1: Engine discovery

If `docs/design/2d-gi.md` or an earlier engine findings report exists, read it first. Then re-check its findings against the current code instead of trusting them.

Report, with file citations:
1. The graphics backend, shading language, render pass/graph structure, render target formats, color space and blending.
2. The sprite, tilemap, layer and camera systems, including coordinate units and any pixel snapping.
3. The particle, animation, physics, audio, UI/text, asset pipeline, and tooling or editor systems: what exists, what is missing, and how each is structured.
4. Platform targets and the GPU features available on each: compute, storage textures, float render targets, texture arrays or bindless, timestamp queries.
5. The existing profiling, benchmarking, testing and CI setup.

Then ask me anything the code can't answer. At minimum:
- target platforms and hardware;
- target resolution and frame rate;
- the art styles the engine must support (pixel art, hand-painted, vector, 3D-rendered sprites, a mix);
- which genres I'm aiming at;
- team size and timeline.

**Checkpoint:** stop here. Show me the findings and questions, and wait for my answers.

## Phase 2: Define "AAA-quality 2D/2.5D" from evidence

- Identify shipped 2D and 2.5D games widely recognized for their visuals. Only include a game if you can find a primary technical source about how it was made (a talk, a developer blog or a postmortem).
- From those sources, list the techniques actually used, grouped into:
  - lighting;
  - materials;
  - VFX;
  - animation;
  - camera;
  - post-processing;
  - UI and text;
  - audio;
  - tools and pipeline;
  - performance.
- Turn the findings into a checklist of observable quality traits, each with a way to test or measure it. Examples: stable frame times, no edge fringing on sprites, lighting that reacts to every light source.

## Phase 3: Competitor audit

From the official documentation for the current versions of Unity (2D renderer), Unreal (Paper 2D and the 3D renderer as used for 2.5D) and Godot (2D renderer), build a table of their 2D/2.5D capabilities in each category from Phase 2.

Mark each cell as one of:
- documented;
- not documented;
- available only through third-party packages (name them, with links).

From that table, identify the gaps where a specialized 2D/2.5D engine could plausibly do better. Say what evidence supports each gap.

## Phase 4: Evaluate candidate features

Evaluate these candidates. They are proposals to test, not decisions. Add any others that Phases 2 and 3 turn up.

1. **HDR color pipeline.** Linear-space lighting, premultiplied alpha, downsample/upsample bloom, a modern tonemapper (for example AgX), 3D LUT color grading.
2. **2D G-buffer (deferred sprites).** Sprites write albedo, normal, height, emission and roughness, and lighting resolves once per pixel.
3. **Sprite material maps lit by GI.** Normal, height and emission maps lit from the GI's directional radiance, plus height-based self-shadowing and contact shadows. Check whether cascade 0's 4 directions are enough.
4. **Shared distance field effects.** Reuse the GI distance field for soft shadows, ambient occlusion, glows and outlines, and particle collision.
5. **Emissive GPU particles that light the scene through GI,** with cost that stays flat as emitter count grows.
6. **Participating media in the GI ray march.** Partial transmittance for smoke, colored glass, fog and light shafts.
7. **2D reflections and refraction.** Water and glossy surfaces.
8. **Pixel-art-correct camera.** Integer upscaling, sub-pixel smooth scrolling, sharp-bilinear filtering, rotation quality. Only relevant if I confirm pixel art is a target style.
9. **MSDF text** for UI that stays sharp at any scale.
10. **Frame pacing.** A fixed timestep with render interpolation, plus GPU timing regression checks in CI.

For each feature, report:
- **What it is**, and the evidence that it improves quality (cite the Phase 2 sources).
- **Where it fits:** the exact engine modules, files and render passes it touches or plugs into, cited from Phase 1. If no suitable place exists, say what would have to be built first.
- **Dependencies:** which other features or engine work it needs, and which features need it.
- **Cost model:** what its GPU, CPU and memory cost scales with, and how you would measure it.
- **Risks and unknowns,** including whether it needs a prototype before it can be committed to.
- **Effort,** labelled as an estimate, with the reasoning.
- **How it beats the competitor audit,** or "parity only" if it doesn't.

## Phase 5: Recommendations

- Draw the dependency graph and identify the shared foundations: work that unlocks several features at once.
- Rank the features by:
  - visual impact (with evidence);
  - performance cost;
  - dependencies;
  - risk;
  - effort.

  Show the reasoning for each rank. Don't use bare scores.
- Propose a roadmap order in phases. Each phase must ship something testable, with acceptance criteria drawn from the Phase 2 checklist.
- List the prototypes to build before committing to anything marked Unconfirmed.

## Output

- `docs/research/aaa-2d-features.md`, or a location I confirm. It contains:
  - the engine findings;
  - the definition of AAA quality and its checklist;
  - the competitor table;
  - the feature evaluations;
  - the dependency graph;
  - the recommended order;
  - the prototype list;
  - every source used.
- A short summary for me: the top recommendations, everything still Unconfirmed, and all open questions.
- Do not edit the roadmap. I'll decide what goes on it after reading the report.
