# Decisions

Every design decision the owner makes is recorded here with its date. Anything not listed under "Decided" needs the owner's answer before it is built (CLAUDE.md rule 2).

## Decided

| Date | Decision |
| --- | --- |
| 2026-10-30 | **Goal:** an agentic engine for AI-assisted indie game development; AI agents build the games and generate their assets, with the owner's creative direction going into asset generation so the results don't feel generic or AI-generated. |
| 2026-10-30 | **Focus:** stylized 2D and 2.5D games, over-the-top fun. |
| 2026-10-30 | **Quality bar:** assets and games at the level of Hollow Knight and Ori and the Blind Forest; those games should be not only doable but surpassable in this engine. |
| 2026-10-30 | **Differentiation:** the engine should have things Unity and Godot don't, giving a reason to use it over them. |
| 2026-10-30 | **Entity system:** fat-struct based and systems-based, not entity-based. |
| 2026-10-30 | **Repo:** `C:\Users\jgodowns\Desktop\AgenticEngine`, a new local git repository separate from Meat Grinder; no remote for now. |
| 2026-10-30 | **Assets:** code-generated assets and model-generated assets (raster images, generated or recorded audio) are both allowed. |
| 2026-10-30 | **Working rules carried over from Meat Grinder:** TDD with tests in every change; never make design decisions without asking; one change per request. |
| 2026-10-30 | **Libraries and build steps:** Meat Grinder's "no libraries, no build step" rule is not carried over; each dependency or build step needs the owner's approval first. |
| 2026-10-30 | **Principles and architecture:** the seven principles and the eight-layer architecture in `SPEC.md` are confirmed as written (open question 1). |
| 2026-10-30 | **Minimum iOS:** iOS Safari 15.0. Below 15.4 there is no `structuredClone` or `Array.prototype.at`, so both need fallbacks and tests (open question 3). |
| 2026-10-30 | **Store builds:** in scope for the first game, alongside the HTML5 browser build; the owner named Steam (open question 3). |
| 2026-10-30 | **Roadmap order:** the phases in `ROADMAP.md` stay in the order written (open question 10). |
| 2026-10-30 | **Folder layout:** one Cargo workspace with one crate per layer under `engine/<layer>/` (each crate's tests in its own `tests/` folder) and genre packs as crates under `packs/<genre>/`. Revised the same day from mirrored `tests/<layer>/` folders after the choice of Rust. |
| 2026-10-30 | **Test kit is public:** the test stand-ins ship as the crate `engine/testkit/`, documented and tested, for games and agents to use. |
| 2026-10-30 | **Test rules:** `CLAUDE.md` rule 5 now uses `cargo test`, a recording render backend, a recording audio sink, offscreen pixel checks (native and headless Chrome) and a native-versus-Wasm replay hash test. |
| 2026-10-30 | **Toolchain:** install rustup with stable Rust (pinned by `rust-toolchain.toml`), the `wasm32-unknown-unknown` target, `wasm-bindgen-cli` and binaryen's `wasm-opt`. Each crate dependency still needs approval. |
| 2026-10-30 | **Seeded random generator:** PCG32 (XSH-RR, 64-bit state plus a stream id). |
| 2026-10-30 | **Phase 1 plan:** the eight steps, the items moved to other phases and the gate in `ROADMAP.md`, as re-planned for Rust. |
| 2026-10-30 | **Test tooling:** `wasm-bindgen-test` approved as a dev-dependency, to run tests as WebAssembly in Node. One command runs the whole suite as a `cargo xtask` crate in the repo. |
| 2026-10-30 | **Replay-hash harness (Phase 1 step 2):** state is hashed through an engine-owned `StateHash` trait that writes fixed-width little-endian values, floats by bit pattern, and has no `usize` impl (Rust's `Hash` is documented as not portable across platforms). A replay returns a hash every N steps, so a failure names the first differing checkpoint. Goldens are constants in test code, and changing one needs a commit-message line saying what behavior changed and why. |
| 2026-10-30 | **State hash:** XXH3-64, implemented in the engine from xxHash's published spec (no crate) and tested against the official test vectors. Every NaN hashes as one canonical pattern. `StateHash` and the hasher live in `engine-core`; the replay runner and golden assertions live in `engine-testkit`. Research: `research_notes/State hash choice/state_hash.md`. |
| 2026-10-30 | **Platform layer:** winit for windows, keyboard, pointer and the web canvas; gilrs for gamepads; on Steam builds, Valve's Steam Input API (through steamworks-rs) for controller glyphs, gyro and Deck support. Research: `research_notes/Platform layer choice/platform_layer.md`. The winit version (0.30 stable or 0.31 beta), the gilrs Windows backend, and each crate are approved when Phase 1 steps 6 and 8 first need them. |
| 2026-10-30 | **ARM determinism:** tested later through hosted CI, once the repo has a remote. Until then golden hashes are checked on x64 and Wasm only; ARM is an open risk. |
| 2026-10-30 | ~~**package.json:** a minimal one with no dependencies.~~ Superseded the same day by the choice of Rust. |
| 2026-10-30 | **Language and graphics:** Rust, with wgpu for rendering. Native builds for Steam; WebAssembly with a WebGL2 baseline for browsers. Chosen from the ranked study in `reports/Engine language and platform choice.md` (open question 2). |
| 2026-10-30 | **Consoles:** not a near-term target; Steam and web come first. |
| 2026-10-30 | **Visual parity:** one WebGL2-level baseline on every platform; Steam builds may add native-only effects (for example GPU-compute particles, larger textures) as an upgrade tier. |
| 2026-10-30 | **Determinism scope:** the web (WebAssembly) and Steam (native x64 and ARM) builds must produce bit-identical simulation replays from the same inputs. This answers open question 9. |

## Open

Proposed answers come from the research document; none is decided.

| # | Question | Proposed in the research |
| --- | --- | --- |
| 2 | Each crate dependency (wgpu, wasm-bindgen, steamworks-rs, audio and others) as it is first needed | `reports/Engine language and platform choice.md` |
| 3 | Store builds: which stores besides Steam; which wrapper (Electron, NW.js, Tauri); where the wrapper work goes in `ROADMAP.md` | Tauri or Capacitor, later |
| 4 | Image and audio models: which services; how generated files are stored and versioned; whether a palette rule applies to raster assets | Provenance log per asset (see `SPEC.md`) |
| 5 | Painted-quality art: how much comes from code that paints at load time versus image models | Both allowed; the bar test decides |
| 6 | Should Meat Grinder later import this engine, or stay a reference only | Not decided |
| 7 | Which genre is the first game built on the engine | Not decided |
| 8 | Engine license | Not discussed |
| 11 | Web baseline: single-threaded, no SIMD, no Wasm exceptions; whether to ship a second enhanced build for Safari 15.2+ or 16.4+ | Report, decision 3 |
| 12 | iOS memory and download budgets (for example 300 MB total, 5 MB first load) | Report, decision 6 |
| 13 | Steam Linux: native steamrt4 build, Windows under Proton, or both | Report, decision 7 |
| 14 | Audio: own DSP graph or FMOD | Report, decision 8 |
