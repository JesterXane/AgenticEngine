# 3b-GI handoff, Nov 10, 2026

Saved at the owner's request before moving the 3b-GI session to the GPU dev box. It sits next to `../2026-11-10-track-g/` (the Thanksgiving game and track G handoff). That folder's `memory/` copies are still current for this session too; nothing here replaces them.

Read `CLAUDE.md`, `SPEC.md` and `DECISIONS.md` first, as always. This note only says where 3b-GI stands, what's next, and what didn't travel with the repo.

## Update, Nov 10 evening, on the GPU box (RTX 5070 Ti)

This section supersedes the state described below where they differ.

- **All four techniques are built, each untested:**
  - particles;
  - water (3a96f25 to ebe0f67);
  - gloss and glint sprites (e801cc2 to f80ea1d);
  - occluded light shafts (0808eb7 to f0572c1).

  Each has its owner's choices in `DECISIONS.md` and a spec in `docs/spec/`.
- **The demo document** (same link) is at **version 5**. It covers:
  - the techniques and their close-ups;
  - re-rendered stills and light views, and a re-rendered 39 s video;
  - GI costs measured on the RTX 5070 Ti.
- **Reviews:** three independent reviews against `docs/demo-checklist.md` ran.
  - The owner chose to fix every placement and layering problem and record the rest (`DECISIONS.md`, "Glassworks version 5 review fixes").
  - The fixes are in c2cd94d, dad5eb1 and 6d6a2d5. The art-only findings are under the document's Known limits.
  - A third review followed; its placement fixes are in 6d6a2d5, and its art-only findings are under Known limits.
  - No fourth review has run.
- **ffmpeg 9.0.2** is installed with winget. It isn't on PATH for the shells. Its binary is at `%LOCALAPPDATA%\Microsoft\WinGet\Packages\Gyan.FFmpeg_Microsoft.Winget.Source_8wekyb3d8bbwe\ffmpeg-9.0.2-full_build\bin\ffmpeg.exe`.
- **Encoding:** use `-crf 19 -preset slow`. It keeps the video near 10 MB, under the artifact's 15 MB file limit; crf 16 made 16.8 MB.
- **Frames tool:** it renders about 0.56 s a frame, so run it in pieces of at most 800 frames.
- **GPU timings:** ComfyUI may share the GPU, so check `nvidia-smi` before quoting GI timings.
- **Tests owed, added since the list below:**
  - `engine/render/tests/water.rs`, `glint.rs` and `shafts.rs`;
  - the gloss tests in `light.rs`, and the 152-byte instance in `batch.rs`;
  - six more `gpu.rs` tests;
  - the glassworks level tests for water, glints, shafts, the raft and stone, and the hall's brick.
- **A likely failure:** `the_playfield_wall_stands_over_the_hall_and_the_colour_room_only` predates the furnace room's own brick wall (WALL_LAYER) and will probably fail.
- **Not done:** the web build's renders. The web shots tool hasn't been retried here.

## Branch and state

- **Branch:** `phase-1-rust`. The last commit when this was written was `752720d` ("Record the owner's water reflection decisions").
- **No git remote.** The repo has to be copied across, for example as a folder or with `git bundle create agentic.bundle --all`.
- **Uncommitted, and not this session's to commit:**
  - `engine/render/src/sort.rs` holds a cargo-fmt reflow made in track G's file. The owner decides whether to keep it; a `git checkout` to restore it was denied.
  - `engine_plan_docs/` is untracked.
- **Never committed:** `still_references/`, the owner's reference stills from both games. They are copyrighted and stay out of git, so copy the folder separately if it's needed on the new machine.

## Where 3b-GI stands

The proof level is **the drowned glassworks** (`examples/glassworks`). Its quality bar is Hollow Knight and Ori. The level's current demo document is [the glassworks demo](https://claude.ai/artifact/RsBDC7q9AxNi7UpnLYEjrw) (version 4), which is linked in `ROADMAP.md`.

The owner's last direction: compare the reference stills with the engine, and add anything they show that the engine lacks. Techniques the engine already had went into the level (bbcc097). The owner chose to build all four missing techniques now, in this order, with **each one's design questions asked when it starts**:

| # | Technique | State |
|---|---|---|
| 1 | Particles | Steps 1 and 2 committed, and the level uses them. Untested. |
| 2 | Water reflections and refraction | Decided and recorded (`DECISIONS.md`, 2026-11-10 "Water reflections and refraction"). No code yet. |
| 3 | Specular glints | Not started; design questions first. |
| 4 | Occluded light shafts | Not started; design questions first. |

After those: re-render, update the demo document, and re-review it against `docs/demo-checklist.md` with an independent agent.

### Particles (`DECISIONS.md`, "Particles"; `docs/spec/particles.md`)

- **Step 1, 7b6adc0:** the closed-form model, in `engine/render/src/particles.rs`.
- **Step 2, 286c394:**
  - `Visual::Particles(Emitter)`;
  - one 200-byte `ParticleInstance` per emitter;
  - `PARTICLE_SHADER`, which evaluates each slot in the vertex shader on every backend;
  - the `Particles`, `VelParticles`, `CountParticles` and `GiParticles(t)` kinds;
  - glowing particles injected into GI at a minimum of 3 GI texels (`PARTICLE_GI_MIN`).
- **In the level, 70083cf:** embers rising from the furnace (glowing, and they light the room through GI), dust motes in the hall, and drips streaking down in the cistern.
- **What the summary called "step 3" (the GI emission pass) is already part of step 2.** `GiParticles` and `PARTICLE_GI_FS` are in. What's left for particles is the run of their tests, and a check of embers in GI on the new GPU.

### Water: the owner's choices, and where building stopped

The owner chose:
- a screen-space mirror;
- a water node whose rectangle is the water and whose top edge is the mirror line;
- strength, a fade with depth, a tint and gloss blur;
- ripples in closed form;
- refraction through the existing distortion offsets;
- a mirror on every backend, with ripples and refraction dropping where float targets are missing;
- GI that mirrors its emission above each water line, below it, inside the domain before the cascades.

**My working plan.** These are my judgments and are **not decided**. Ask the owner before relying on any of them:
- **Placement.** The mirror pass runs after the water's layer group, the way the distortion resample does (`renderer.rs`, the scene composite loop around line 10500). So it reflects the water's group and those behind it, and the groups in front still draw over it.
- **Ripples.** They are offsets added to the group's existing offset buffer (`Rg16Float`), so refraction comes from the existing distort pass and the mirror reads the same offsets.
- **Steps.** (1) a `water` model module with tests; (2) `Visual::Water`, its batching and the mirror pass; (3) the GI emission mirror; (4) use it in the glassworks cistern and hall pool.
- **Open check.** Whether a scene target exists in 8-bit and on WebGL2 (the `finished` flag in `renderer.rs`). If it doesn't, "the mirror works on every backend" needs a new design question to the owner.

Building had only started reading the renderer's distortion code. No water code exists.

## Owner's working rules (this session)

The rules are in `CLAUDE.md` and in memory. In short:
- **Commands:** never use a background shell. Every command runs in the foreground, in pieces under 10 minutes.
- **Tests:** run none until the owner says so, and then only the relevant ones. "Proceed" doesn't count as permission to run tests.
- **Design:** ask before any design decision, then record it in `DECISIONS.md` with the date. Keep moving between steps; stop only for design questions.
- **Memory:** if the system stops a command for low memory, report it and don't restart.
- **Commits:**
  - mark each commit untested and say what ran;
  - keep `sort.rs` and `still_references/` out;
  - end messages with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Tests owed a run (on the owner's say-so)

- glassworks level tests (`examples/glassworks/tests/level.rs`)
- AO checks, including the large-radius smoothness test
- GI injection and light-power tests; `MeshData::area`
- GI GPU tests against the frame alternation
- the 5 WebGPU browser tests
- `engine/render/tests/particles.rs`
- `engine/render/tests/gpu.rs`, `particles_draw_where_their_closed_form_puts_them`

## Tools on the new machine

- **Rust:** Bash needs `export PATH="$HOME/.cargo/bin:$PATH"`. Lint with `CARGO_TARGET_DIR=target/m10-check cargo clippy -q ... -- -D warnings`, natively and with `--target wasm32-unknown-unknown`.
- **Shots:**
  1. Build with `cargo build -q --release -p glassworks --bin glassworks-shots`.
  2. Then run `./target/release/glassworks-shots.exe <folder> [medium|ultra|high] [occlusion|light|direction|field|none] [centre x]`. It renders the 4 held views and prints GI ms.
  3. `GLASSWORKS_PASSES=1` adds a per-pass breakdown.
- **Flythrough:** `glassworks-frames <folder> <from> <to> [medium]` renders 2,340 frames at 60 fps and 1920×1080. It needs ffmpeg to make the video; ffmpeg was installed with winget on the old machine, so reinstall it there.
- **Timings:**
  - The GI costs in the demo document were measured on the old machine's Intel Arc. With particles, High measured 57.6, 128.4, 115.2 and 59.6 ms median for the hall, colour room, furnace and cistern.
  - Measure again on the new GPU before quoting any cost.
- **Web shots:** the xtask web-shots tool couldn't reach chromedriver on the old machine (loopback blocked), and the owner said skip. Try it again there.

## Files here

- `transcript-3-gi-glassworks.md` is a readable export of this session, from Oct 30 to Nov 10, about 2.6 MB. It has:
  - 243 owner messages;
  - the assistant's replies;
  - the questions asked, with the owner's answers;
  - the 16 context summaries;
  - tool calls cut to one line each.

  Tool outputs, images and thinking are left out, and email addresses are redacted. To pick up quickly, start from the last `## CONTEXT SUMMARY` and read on from there.
- `memory/` is empty. The memory copies are in the track G folder (below).

## What isn't here

- **The raw session file.** `57f54b00-6c8e-4c24-9885-7d4fcdbf3eba.jsonl` (about 300 MB) stays under `~/.claude/projects/` on the old machine. `transcript-3-gi-glassworks.md` here is its readable export.
- **Memory notes:** use `../2026-11-10-track-g/memory/`. When this was written, every note there matched the live notes. Only its `MEMORY.md` index differs: it leaves out the note about an unrelated project.
