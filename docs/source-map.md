# Source map: what to port from Meat Grinder

Where each proposed engine module comes from. Paths:
- **M:** master, `C:\Users\jgodowns\Desktop\MeatGrinder-reuse-research` (commit `fefc334`, Oct 25 2026).
- **B:** gore-engine branch tip `f9bc1ca` in `C:\Users\jgodowns\Desktop\MeatGrinder`.
- **W:** uncommitted work in that same folder (as of Oct 30 2026); line numbers there are working-tree lines.

Verdicts from the research: **Lift** = reusable almost as is; **Extract** = generic technique tangled with game content, pull out the generic part and pass settings in. Line references were checked on Oct 30, 2026; re-check before porting, since the branch is still changing.

## Platform

| Engine module | Source | Verdict | Notes |
| --- | --- | --- | --- |
| Fixed-step loop, FPS counter | M `src/loop.js` (36 lines) | Lift | Already takes settings as arguments |
| Canvas fit | M `src/display.js` | Lift | Pass width, height and max scale in |
| Font wait | M `src/fonts.js` | Lift | Never rejects; times out |
| Clipboard share | M `src/share.js` | Lift | |
| Storage | M `src/save.js` | Lift | Generalize the fixed keys; add versions and slots; B adds lighting, sites and an unprefixed `intro_seen` key (`save.js:139`) |
| Input | M `src/input.js` | Extract | Keep press counting, blur release, gesture blocking; becomes an action map |
| Debug overrides | M `src/testmode.js` | Extract | Make it schema-driven |
| Quality tiers | B `src/quality.js` (49 lines) | Extract | Picker plus frame-time governor |
| HUD hit-testing | M `src/hud.js` | Extract | Corner layout and padded hits |
| Browser wiring template | M `src/main.js` (88 lines) | Template | Canvas, input, audio unlock, auto-pause, loop, persistence |

## Core

| Engine module | Source | Verdict | Notes |
| --- | --- | --- | --- |
| Deterministic hash | M `src/zones.js:138-141` | Extract | `Math.sin`-based today; replace with an integer hash. B has 7 copies across modules |
| Seeded PRNG | Copied into 25 test files on M (e.g. `tests/collision.test.js:15-18`) | Extract | Centralize |
| Event queue | M `src/game.js:197-205` (sound queue) | Extract | Queue plus drain |
| Timelines | M `src/death.js` beat functions (e.g. `grinderBeats` 68-75), edge events (`death.js:1095`); B `src/intro.js` | Extract | Plus the hit-stop dual clock, `death.js:1143-1158` |
| Fat-struct world layout | M `src/gore.js` typed-array pool; W `engine/gore/solver.js` | Pattern | Both already fixed-capacity typed-array columns |

## Rendering

| Engine module | Source | Verdict |
| --- | --- | --- |
| Depth projection | M `src/depth.js` | Extract |
| Parallax rows and variety | M `src/zones.js:158-178` (`row()`, gap/flip/size/pick) | Extract |
| Blobs and splashes | M `src/blob.js`; `traceBlob`, `drawSplash` in M `src/render.js:124-170` | Extract |
| Opacity fade proxy | M `src/render.js:400-413` (`faded`) | Lift |
| Poster lettering | M `src/render.js:2713-2734` (`posterStack`) | Extract |
| Chains | M `src/render.js:1264-1291` (`drawChain`) | Extract |
| Ink figures | M `src/figure.js:45-98` (primitives) | Extract |
| Forward kinematics | M `src/runner.js:128-158` | Extract |
| Two-bone IK | M `src/death.js:168-181` (`reachArm`) | Lift |
| Film finish | M `src/finish.js` | Extract |
| Light helpers | M `src/light.js` | Extract |
| Lighting (CPU and WebGL2) | B `src/lighting.js`, `src/gpu-light.js` | Extract |
| Hand-drawn pen | B `src/hand.js` (`handPen`, line 144) | Extract |
| Cut-paper font | B `src/letters.js` | Extract |
| Lens splatter | B `src/lens.js` | Extract |

## Juice and FX

| Engine module | Source | Verdict |
| --- | --- | --- |
| Shake, flash, film damage | M `src/death.js:1256-1281` | Extract |
| Particle pool | M `src/gore.js` (131 lines); B `src/gore.js` (584 lines: sliding, sticking, drips, splash rings) | Extract |
| Mist | B `src/mist.js` | Extract |
| Puddles | B `src/pool.js` | Extract |
| Rigid-body heap | B `src/heap.js` | Extract |
| Lightning | B `src/storm.js` | Extract |
| Title-card motion | M `src/zones.js:114-130` (`cardLook`) | Extract |

## Physics

| Engine module | Source | Verdict | Notes |
| --- | --- | --- | --- |
| Jump kernel | M `src/game.js:888-946` | Extract | Coyote 0.1 s, buffer 0.1 s, hold 0.2 s (`config.js:200-205`) |
| Hitbox with shrink, overlap | M `src/game.js:549-563` | Lift | |
| Rotated-box bounds | M `src/corpse.js:28-37` | Lift | |
| Soft bodies, tearing, liquid | W `engine/gore/` (4,258 lines, 102 tests) | Lift | Imports nothing from the game; README test command needs the glob form |
| Worker host with interpolation | W `src/flesh-host.js:67-79, 102-157, 177-185` | Pattern | Imports `game.js` today; uses `structuredClone` (iOS 15.4+) |

## Audio

| Engine module | Source | Verdict |
| --- | --- | --- |
| Buses, unlock, silent failure | M `src/audio.js:83-135` | Extract |
| Synth primitives | M `src/audio.js:137-178, 533-593` | Extract |
| Formant voice | M `src/audio.js:668-686` (`mouth`, `VOWELS`) | Extract |
| Positional sound | M `src/audio.js:30-37, 593` | Extract |
| Held loops | M `src/audio.js:606-664` | Extract |
| Look-ahead sequencer | M `src/audio.js:722-738` | Extract |
| File playback with crossfade | B `src/audio.js` (`fetchFile`, `loadVocal`) | Extract |

## Runner genre pack and agent tooling

| Engine module | Source | Verdict |
| --- | --- | --- |
| Stepped speed curve | M `src/speed.js` | Extract |
| Weighted spawning | M `src/spawning.js` | Extract |
| Difficulty director | M `src/combos.js` | Extract |
| Pair survivability scoring | M `src/pair-score.js`, `tools/score-pairs.mjs`, `tools/pair-inputs.mjs` | Extract (method) |
| Perfect-play search | M `tests/helpers/perfect-play.js` | Extract (method) |
| Recording 2D context | M `tests/helpers/recording-context.js` | Lift |
| Fake AudioContext | M `tests/audio.test.js:12-42` | Extract to a helper |
| Old-Safari environment | B `tests/helpers/old-safari.js` | Lift; add `structuredClone` |
| Headless Chrome harness | B `tools/media/browser.mjs` (119 lines) | Lift |
| Video capture | B `tools/media/record.html`, `ivf.js`, `ffmpeg.mjs`, `trailer.mjs` | Extract |
| Gameplay bot | B `tools/media/bot.js` | Pattern |
