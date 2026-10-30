# Research summary

Condensed from the Claude Doc "Agentic Indie Engine: AI-Built Stylized 2D/2.5D Games, Blueprint from Meat Grinder" (https://claude.ai/artifact/LYi2Ca6FxsTfThd6jrfVTU), Oct 30, 2026. The doc has the full tables, every citation and the reasoning. Everything here is a sourced fact or measurement unless marked *(judgment)*. Web pages were opened on Oct 30, 2026; browser versions come from MDN browser-compat-data and caniuse as read that day.

## Measurements (Node 22.15.1, the owner's machine)

| What | Result |
| --- | --- |
| Meat Grinder master test suite | 1,118 tests, all pass, about 109 s |
| Working-tree suite (gore-engine plus uncommitted) | 1,873 tests; all pass except `physics-death.test.js`, which needed 900 s alone (11 pass) |
| `engine/gore` tests | 102 pass in 4.4 s with `node --test "engine/gore/tests/*.test.js"`; the README's `node --test engine/gore/tests/` fails with MODULE_NOT_FOUND on Node 22.15.1 |
| Game simulation speed, headless, one core | 175,000 to 370,000 steps a second (player as a ghost, no rendering) |
| Full-state snapshot (`structuredClone`) | about 0.09 ms |
| Same seed and inputs, two runs | identical state hashes at 12 of 12 checkpoints (one machine, one engine) |
| State size as JSON during play | about 0.9 to 1.2 KB; about 108 KB mid-death; gore pool typed arrays 77 KB |
| Particle pool (1,024) | step with all flying about 0.015 ms; emit 1.5 µs filling, 3.3 µs full (linear slot scan) |
| Soft-body solve, one body | coarse 2,126 particles, 11 substeps: 12.6 ms per frame; medium 5,562 particles, 24 substeps: 78.5 ms |
| Entity layouts (per entity per update) | differently shaped objects about 74 to 77 ns; one-shape fat-struct objects 2.4 to 6.9 ns; fat-struct typed arrays 5.2 to 5.6 ns (64 to 16,384 entities) |
| Float32 spacing | 0.03125 px at 500,000 px; 0.5 px at 5,000,000 px (`Math.fround`) |
| Master's shipped size | `index.html`, `style.css`, `src/`: 432 KB raw; about 126 KB gzipped as one file at level 9 |

## Meat Grinder findings

- Game logic runs in Node with no browser; randomness is injected; sound leaves the sim as an event queue. These make extraction feasible.
- Blockers: a global `CONFIG` import in 27 of 36 master modules (64 of 75 in the working tree); 145 hazard-name literals across 12 master files (206 in the working tree); single-floor physics; hand-rolled timelines; scattered hash copies; generic helpers private inside `render.js` (2,831 lines on master, 6,262 at the branch tip).
- On the branch, `engine/gore/` is a 4,258-line 2D XPBD soft-body, ragdoll and MLS-MPM liquid engine that imports nothing from the game.
- Compatibility risks found: nothing sets `navigator.audioSession` (WebKit bug 237322: iOS mutes web audio with the silent switch by default; not tested on a device); `structuredClone` runs every frame in the uncommitted physics host and needs iOS 15.4+; no WebGL context-loss handling anywhere; `ctx.letterSpacing` only works from Safari 18.4 (Meat Grinder already accepts unspaced text there).

## Quality bar

- Hollow Knight: Unity; "traditional animation created in Photoshop and saved as simple PNGs"; lighting with "soft transparent shapes"; "simple shader types" (Unity case study). Core team of three plus intern artists and composer (MCV, 2018).
- Ori and the Blind Forest: Unity; "over 7,000 hand-painted graphics" (Xbox Wire, 2015); characters were 3D models rendered to sprites (Airborn Studios); in-house "Ubershader", "GPU simulated water, motion blur", continuous world at 60 fps "without any loading screens" (Korol, MCV, 2014); about 20 people at the end (CGMagazine, 2020).
- No developer source confirms bloom, depth of field, color grading or fog in either game.
- *(judgment)* Engine features are within reach; painted-quality art in volume is the real gap.

## Versus Unity and Godot (official docs, Oct 30, 2026)

Not built into either: simulated-perfect-play proof that generated content is beatable; palette enforcement as a failing test; drawing tested without a GPU or browser; hand-drawn line boil; 2D soft bodies that tear, cut, fracture and bleed, plus 2D liquid (Godot has SoftBody3D only); NPC training without Python (Unity ML-Agents and Godot RL Agents train in Python); an old-browser test harness. Partly: formant voices and synthesized sound in a default web build (Godot can in Stream mode, with more latency); whole-game deterministic replay (Unity's DOTS physics is deterministic). Not unique: video capture (Godot Movie Maker, Unity Recorder) and text project files.

## Porting

- Godot 4.7 web: procedural audio and AudioEffects unsupported in the default Sample mode; Stream mode "allows the full suite of Godot's audio features" with "increased latency (especially when thread support is disabled)"; C# projects "cannot be exported to the web".
- Unity: `OnAudioFilterRead` "is not supported on the Web platform".
- Rust can call Canvas 2D and Web Audio directly through wasm-bindgen; the rustwasm GitHub org was archived in 2025.
- *(judgment)* Stay in JavaScript for web games; wrap with Tauri or Capacitor for stores.

## Key browser support (Safari and iOS first versions)

| Feature | Safari / iOS |
| --- | --- |
| WebGL2, instancing, float color buffers | 15 |
| WebGPU | 26 |
| OffscreenCanvas 2D / WebGL | 16.4 / 17 |
| `ctx.filter` (canvas blur) | 18 behind a flag only |
| `structuredClone` | 15.4 |
| Module workers | 15 |
| `requestIdleCallback` | not shipped |
| `navigator.audioSession` | 16.4 |
| Unprefixed `AudioContext`, `StereoPannerNode`, `AudioWorklet` | 14.1 |
| Ogg Opus and Vorbis | 18.4 (MP3 since 3.1) |
| `ctx.letterSpacing` | 18.4 |
| Gamepad API / haptics | 10.1 (iOS 10.3) / desktop 16.4 only |
| Fullscreen | 16.4, iPad only, not iPhone |
| WebTransport | 26.4 |
| `CompressionStream` | 16.4 |

## Rules and limits that shape the design

- ECMAScript makes `Math.sin`, `cos`, `atan2`, `exp`, `pow` and `**` "implementation-approximated"; `+ - * /`, `sqrt`, `floor`, `imul` are exact. Gameplay in Meat Grinder uses approximated functions (corpse swing, saw, spawning, `**` in grinder sizing).
- itch.io: all HTML5 games share one storage origin (admin statement; game frames load from `html-classic.itch.zone`); storage is partitioned by top-level site in Chrome 115+ and Firefox 103+; Safari makes third-party storage "ephemeral" and deletes script-writable storage after seven days of use without interaction.
- Local storage: about 5 MiB per origin; throws `QuotaExceededError` when full.
- WCAG 2.2: targets at least 24×24 CSS px (AA), 44×44 (AAA); no more than three flashes a second.
- Claude Code: keep CLAUDE.md "under 200 lines" ("longer files… reduce adherence"); path-scoped rules load only for matching files; hooks give "deterministic control".
- Copyright Office (Jan 2025): "Copyright does not extend to purely AI-generated material"; prompts alone are not enough; human selection, arrangement and modification can be protected. Steam separates pre-generated and live-generated AI content; itch.io asks for AI tags including a Code category.
- Generative AI raises individual quality but lowers collective diversity (Doshi and Hauser, Science Advances, 2024); Anthropic names the cause "distributional convergence".

## Reference techniques by system

- **Entities:** fat struct ("one big Entity struct", Schoellgen 2025; Fleury 2021); systems are "queries + a function" (Flecs); generational handles (RustConf 2018 keynote).
- **NPC learning:** Evolution Strategies (Salimans et al. 2017) need only forward passes and a score; ML-Agents' design: observations, actions, reward, policy.
- **Camera:** Itay Keren, "Scroll Back" (2015): camera-window, platform-snapping, dual-forward-focus, cue-focus, region anchors and more; frame-rate-independent smoothing `lerp(a, b, 1 - pow(s, dt))` (Driscoll 2016; Celeste source).
- **Physics:** Celeste and TowerFall solids and actors with integer positions (Thorson); XPBD (Macklin et al. 2016); small substeps beat more iterations (Small Steps, 2019); Box2D needed its own trig for cross-platform determinism.
- **Rendering:** Loop-Blinn curves; stencil-then-cover; Valve distance fields (2007); bloom (LearnOpenGL); layered depth of field (GPU Gems ch. 23); lookup-table color grading (GPU Gems 2 ch. 24); handle WebGL context loss.
- **Audio:** look-ahead scheduling ("A Tale of Two Clocks"); vertical and horizontal adaptive music (Wwise, FMOD); sfxr's parameter model.
- **Animation:** procedural with few keyframes (Rosen, GDC 2014); FABRIK; 12 principles (Thomas and Johnston).
- **Input and UI:** bind by `event.code`; scaled radial dead zones (Sutphin 2013); Apple's game-controls guidance; Xbox XAG 107 and 112; screens as a pushdown stack (Nystrom).
- **Saves:** Factorio-style ordered migrations; export and import because browser storage can vanish.
- **Level editing:** Tiled object layers, LDtk entities; Noel Berry writes custom editors "to have my game data tie directly into the editor".

## Seeded random generators (researched Oct 30, 2026)

Pages opened Oct 30, 2026. Speeds measured on the owner's machine (Node 22.15.1, 10 million calls per run, median of 7, two orderings); a PCG32 reference check reproduced pcg-c's demo output for seed 42, sequence 54.

| Generator | State | Period | Tests | Weakness | Speed (ns/call) |
| --- | --- | --- | --- | --- | --- |
| LCG 1664525 / 1013904223 (Meat Grinder) | 32 bits | 2^32 | "No uniform RNG can pass Crush or BigCrush with only 32 bits of internal state" ([pcg-random.org](https://www.pcg-random.org/statistical-tests.html)) | Low b bits form their own modulo-2^b LCG ([Wikipedia](https://en.wikipedia.org/wiki/Linear_congruential_generator)) | 11.6 to 15.5 |
| mulberry32 | 32 bits | 2^32 | gjrand passes at full period ([tommyettinger](https://gist.github.com/tommyettinger/46a874533244883189143505d203312c)) | Cannot produce about 1/3 of uint32 values (same page) | 6.2 to 6.5 |
| sfc32 | 128 bits | at least 2^32, average about 2^127 | PractRand past 1 TB; TestU01 BigCrush passes ([PractRand results](https://pracrand.sourceforge.net/Tests_results.txt)) | "Slightly weaker bit-mixing than JSF" ([pcg-random.org](https://www.pcg-random.org/posts/some-prng-implementations.html)) | 7.1 |
| xoshiro128** | 128 bits | 2^128 − 1 | "Passes all tests we are aware of" ([authors](https://prng.di.unimi.it/xoshiro128starstar.c)) | All-zero state forbidden | 7.1 to 7.2 |
| PCG32 | 128 bits (64-bit state + increment) | 2^64 per stream | PractRand 32 TB, no anomalies ([pcg-random.org](https://www.pcg-random.org/posts/pcg-passes-practrand.html)) | Needs 64-bit multiply: BigInt in JS | about 250 (BigInt) |

Seeding: expand one 32-bit seed into four words with a mixer such as splitmix32 or MurmurHash3's fmix32 ([bryc](https://github.com/bryc/code/blob/master/jshash/PRNGs.md)); sfc32's author discards 12 outputs after seeding (same page). *(judgment)* sfc32 or xoshiro128** fit best; all candidates use 32-bit integer operations only, so the choice carries to any language.
