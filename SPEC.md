# AgenticEngine: Spec

Status markers used throughout:
- **Decided**: the owner chose it (date and wording in `DECISIONS.md`).
- **Proposed**: recommended by the research document, not yet confirmed. Ask before building on it.
- **Open**: no answer yet. Ask.

Research behind this spec: the Claude Doc "Agentic Indie Engine: AI-Built Stylized 2D/2.5D Games, Blueprint from Meat Grinder" (https://claude.ai/artifact/LYi2Ca6FxsTfThd6jrfVTU), written Oct 30, 2026. `docs/research.md` summarizes it for sessions that can't open the doc.

## Goal

**Decided (in brief):** an agentic engine for AI-assisted indie game development. AI agents build the games and generate their assets under the owner's creative direction, so the results look authored, not generic. Focus: stylized 2D and 2.5D, over-the-top fun.

**Decided** (Nov 1): **2.5D** means all four of: perspective parallax layers; real Z with depth testing; 3D characters in 2D worlds; a rotating camera. (None exists yet.) **Art styles** that must reach AAA quality: pixel art, hand-painted, vector or ink, and 3D-rendered sprites. The AAA features serve metroidvania / platformer and top-down action RPG first. The first game is planned for about 6 months at 10 to 20 hours a week, built by AI agents under the owner's direction (`DECISIONS.md`, "AAA 2D/2.5D research checkpoint").

**Quality bar (Decided as the target):** asset and game quality at the level of Hollow Knight and Ori and the Blind Forest, reachable and surpassable. The research found both games got their look from hand-made art in volume (Hollow Knight: Photoshop PNGs and "soft transparent shapes" for light; Ori: over 7,000 hand-painted graphics), not engine features. See "Bar test" below.

**Built from Meat Grinder (reference only):** Meat Grinder is the owner's shipped browser game whose code, tests and tools this engine ports from. Module-by-module origins are in `docs/source-map.md`.

## Assets

**Decided:** both routes are allowed.
1. **Code assets:** art drawn in code (vector paths, ink figures, painterly textures rendered at load), procedural animation, synthesized sound. Meat Grinder's whole look and sound were made this way.
2. **Model-generated assets:** raster images and recorded or generated audio from AI models, plus audio files the owner adds.

**Proposed, for both routes** (see the doc's "AI-generated assets" section):
- A **style bible as data**, split by domain (palette and light, line and shape, characters, places, motion, sound, humor and tone, a "never do" list), written as checkable values, not adjectives.
- **Generate many, keep few:** agents produce variants; critics reject off-style ones; the owner selects and modifies the keepers.
- **Critics** run on every change: palette, contrast, silhouette readability, motion, sound level.
- A **provenance log per asset**: brief, model or recipe, seed, critic results, and what the owner selected or changed. Needed for store disclosure (itch.io and Steam both ask about AI content) and for copyright, which the U.S. Copyright Office says depends on human authorship (selection, arrangement, modification).

**Open:** which image and audio models or services; how model-generated files are stored and versioned; the palette rule for raster assets.

## Targets

**Decided** (Oct 30): browser games shipped as HTML5 (itch.io), playable on desktop and mobile browsers. Store builds, Steam among them, are in scope for the first game. **Decided** (Nov 1): the mobile browser minimum is **iOS 26** (it was iOS Safari 15.0 until Nov 1), so every supported iPhone has WebGPU; **native iOS and Android apps are shipping targets**, under the same phone floor.

**Decided** (Nov 1): Steam Deck is a required target and native macOS ships at launch. **Performance floor:** 1080p at 60 fps on the minimum phone, for the web build in a mobile browser and the native app, where WebGPU is available (a WebGL2-only browser may run below it); Steam desktop builds 1440p at 120 Hz or higher; Steam Deck 1280x800 at 90 fps on the OLED model and 60 fps on the LCD model. **Device tiers:** minimum phone iPhone 15, Android minimum Samsung Galaxy S24, desktop minimum RTX 3060 and maximum RTX 5090, with desktop given priority. **HDR display output** is required on Steam for Windows and macOS and on the Steam Deck OLED, the Deck unverified until the owner has one (the engine is SDR-only today).

**Open:** which stores besides Steam; the native mobile host or wrapper (the research suggested Tauri or Capacitor) and where that work sits in the roadmap; the tablet and macOS tiers (`DECISIONS.md`, questions 3, 22 and 23).

## Language and runtime

**Decided** (Oct 30): **Rust**, rendering through **wgpu**. Steam builds are native (Vulkan, Metal, D3D12). Browser builds are WebAssembly on a WebGL2 baseline, with WebGPU as an upgrade where present. Features are designed for native's full quality first, then the plan says what fits on web, which must still run the game (**Decided** Nov 4; `DECISIONS.md`, "Native comes first"). Each build reproduces its own simulation replays exactly; web and native may differ from each other, and native PC games should look better (**Decided** Nov 4, replacing bit-identical replays across builds; `DECISIONS.md`). Within the ECS, deterministic mode is a scheduler flag, off by default, guaranteed for the same binary on the same platform (`DECISIONS.md`, "Determinism retired engine-wide"). Consoles are not a near-term target. The study behind the choice, with sources, is `reports/Engine language and platform choice.md`. Meat Grinder's JavaScript becomes a reference for techniques; its code is not ported line for line.

**Decided** (Oct 30): the platform layer is winit (windows, keyboard, pointer, web canvas) plus gilrs (gamepads), with Valve's Steam Input API on Steam builds.

**Decided** (Nov 1): **WebGPU is a browser target**, not only an upgrade: features may require it in browsers that support it (the WebGL2 baseline stays for the rest). **Native-only features** may use compute (DX12, Metal, Vulkan). **Determinism (superseded Nov 4):** deterministic mode is an off-by-default scheduler flag guaranteed only for the same binary on the same platform (`docs/design/ecs.md`, G8). Visual effects (particles, GI, distance-field collisions) may differ slightly between GPUs, and GPU distance-field collisions are for visual-only particles. **Text:** Latin only for the first games.

**Open:** each crate (CLAUDE.md rule 4); the web baseline features; iOS memory and download budgets; native Linux or Proton; audio (own DSP or FMOD).

**Decided:** no blanket ban on libraries or build steps, but each one needs the owner's approval first (CLAUDE.md rule 4).

## Principles (Decided Oct 30; details marked Proposed still need confirming)

1. **The simulation is a pure step:** `step(world, dt, input)` at a fixed rate with injected randomness. This is what makes headless tests, replays, solvability checks and NPC training possible.
2. **Systems own behavior; entities are data.** **Decided** (Nov 4, superseding the Oct 30 fat-struct choice): the entity system is an archetype ECS, `engine-ecs` (`docs/design/ecs.md`, `docs/spec/ecs.md`). The fat-struct `World<E>` and fixed-order `Schedule` stay until the ECS plan's Phase 6 deletes them.
3. **Settings are passed in, never imported.** Engine modules take settings as arguments; games own their config.
4. **Juice is an engine layer:** hit-stop, shake, flash, particles, splats, slow motion, title cards are calls any game can make.
5. **Deterministic gameplay math** (the requirement was retired Nov 4; the clippy ban stays until a change needs otherwise, `DECISIONS.md`): gameplay uses only exactly specified operations (`+ - * /`, `Math.sqrt`, `Math.floor`, `Math.imul`); trig and hashing come from the engine's own deterministic module. The ECMAScript spec leaves `Math.sin`, `cos`, `atan2`, `exp`, `pow` and `**` implementation-approximated.
6. **Degrade, never crash:** blocked storage, no audio, no worker and old browsers each get a fallback and a test. **Decided** (Nov 1): no WebGL2 gets a tested failure screen, not a fallback renderer.
7. **Machine-checkable work:** every asset, level and system change can be judged by tests, critics or the solvability search, so agent output doesn't depend on a human playtest to be caught.

## Architecture (Decided Oct 30)

Eight layers. Full tables with source files are in the research doc's "Engine blueprint"; `docs/source-map.md` lists what to port.

1. **Platform:** fixed-step loop, canvas fit, action-based input (keys by `event.code`, pointer, gamepad), storage with namespaced keys and versions, font loading, quality tiers, debug overrides.
2. **Core:** fat-struct world, system scheduler with declared reads and writes, event queues, timelines and tweens, scene stack, camera, deterministic math.
3. **2D and 2.5D rendering:** WebGPU and WebGL2 renderer (in browsers WebGPU first, WebGL2 as the fallback, since 3b-P step 1; the Canvas 2D fallback was dropped Nov 1 for a tested failure screen); depth layers and sorting; ink figures and IK; hand-drawn pen; cut-paper font; lighting; post-processing (bloom, layered depth-of-field blur, motion blur, color grading); film finish.
4. **Juice and FX:** particle emitters, splats, puddles, liquid, screen effects, spectacle kit.
5. **Physics:** pixel-precise platformer movement (solids and actors), hitboxes and hurtboxes, broadphase grid, light rigid bodies, the XPBD soft-body engine (`engine/gore` from Meat Grinder) for ragdolls, tearing and liquid.
6. **Audio:** buses and mixer, synth primitives, formant voices, positional sound, held loops, look-ahead sequencer, adaptive music, file playback.
7. **Behavior:** decision systems (behavior trees, utility AI, planning), pathfinding, a neural-net brain system trained offline. **Decided** (Nov 10): the neural-net brain is Living Minds, whose parts a game can use separately (`DECISIONS.md`, "Living Minds joins track G").
8. **Agent layer:** style bible as data, asset recipes and model-asset pipeline, critics, contact sheets and screenshots, solvability checks, and a tool server agents can call.

Genre packs on top: runner (from Meat Grinder), platformer, RPG, simulation.

## Bar test (Decided Nov 13, `DECISIONS.md`, "3e found built; the bar test's shape")

An original scene (not a copy of any existing game) with a hero, an enemy and a large creature, at 1080p and 60 fps on a mid-range phone (that floor is **Decided**, Nov 1; the device is Open, and the bar test is measured on the dev box for now), made entirely through the agent pipeline, judged by the owner side by side with the reference games. The engine is not at the quality bar until this passes. It is a gate in `ROADMAP.md`. **Decided Nov 13:** a short playable vignette, side-on, in a new original world with its own style bible (moved from harvest-1621's woods the same day, which are first-person; `DECISIONS.md`, "The bar test moves to a new original world"); judged in play and in stills against frames the owner captures from their own copies of the reference games, kept on the dev box and out of every repo.

## What this repo is not

- Not Meat Grinder. Meat Grinder is not modified from here, and whether it later imports this engine is **Open**.
- Not a copy of any existing game. Reference games define a quality level only.
