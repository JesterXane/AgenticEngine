# AgenticEngine

An agentic engine for AI-assisted indie game development: AI agents build stylized, over-the-top 2D and 2.5D games and generate their assets under the owner's creative direction. Quality bar: Hollow Knight and Ori and the Blind Forest.

**Status:** Phases 1 and 2 built: core math and hashing, the fixed-step loop, input, saves, a window host for native and browser builds, then the systems-first core (world, scheduler, event queues, timelines, scene stack, camera) proven by a sample game. Phase 3 (rendering, look, juice, audio, agent pipeline) has its render foundation (3a) built and gated: the render scene graph, the GPU device with pixel goldens, sprites with atlases, vector shapes with MSAA, text (baked MSDF fonts, plus runtime shaping of any font behind the `runtime-text` feature), render scale and timing, the window surface, and the sample game drawn. Written in Rust with wgpu for rendering (native for Steam, WebAssembly for browsers). Meat Grinder, the owner's shipped browser game, is a reference for techniques.

## Files

| File | What it is |
| --- | --- |
| `CLAUDE.md` | Working rules for every AI session in this repo |
| `SPEC.md` | What the engine is, with each part marked Decided, Proposed or Open |
| `DECISIONS.md` | Every owner decision with its date, and the open questions |
| `ROADMAP.md` | Proposed build phases and gates, and how to start the first session |
| `docs/research.md` | Condensed research findings and measurements |
| `docs/source-map.md` | Which Meat Grinder file each engine module ports from |
| `docs/spec/` | One file per system, added when that system is built |
| `reports/`, `research_notes/` | The language and platform study (Oct 30, 2026) and its sourced notes |
| `Cargo.toml`, `engine/` | Rust workspace; one crate per layer |
| `examples/host-demo/` | Runs the window host and logs input: `cargo run -p host-demo` |
| `examples/sample-game/` | Phase 2's sample side-scroller on engine systems, drawn since Phase 3a with code-made tiles, shapes and a text HUD; headless tests, a replay golden and pixel goldens: `cargo run -p sample-game` |
| `xtask/` | Repo tasks (`cargo xtask check`) |

Full research document: https://claude.ai/artifact/LYi2Ca6FxsTfThd6jrfVTU

## Tests

`cargo xtask check` runs the full suite: formatting, clippy (native and Wasm), and every crate's tests natively and as WebAssembly (in Node, and the browser tests in headless Chrome), plus clippy and native tests of `engine-render` without its `runtime-text` feature. It ends with the **Safari 15.0 gate**, then builds the demo for the web and gates its final `.wasm` the same way. The gate: it builds the release Wasm test binaries, removes their `target_features` section, and validates each one with binaryen's `wasm-opt` (version 133 installed) against Safari 15.0's features. `xtask/src/safari.rs` explains why both steps are needed. `cargo test` runs native tests only. `rust-toolchain.toml` pins Rust 1.99.1 and the `wasm32-unknown-unknown` target.

- **Wasm tests** run through `wasm-bindgen-test-runner` (set in `.cargo/config.toml`). It must match the `wasm-bindgen` version in `Cargo.lock`; it is currently 0.2.130.
- **Headless Chrome:** browser tests use a pinned Chrome for Testing (version in `xtask/src/web.rs`), started with SwiftShader WebGL for pixel goldens.
- **Fonts:** `cargo xtask bake-font` bakes the default font (Noto Sans, `assets/fonts/`, SIL OFL 1.1) into an MSDF atlas and metrics file, which are committed. A test fails if they are stale. A game can bake its own font: `cargo xtask bake-font <font.ttf> <out-stem> [<chars.txt>]`.
- **Test tools:** run `cargo xtask fetch-tools` once. It downloads the pinned test-only tools into the git-ignored `tools/` folder and checks their SHA-256: WARP 1.0.20 and Mesa 26.1.3 lavapipe for native pixel goldens, and Chrome for Testing. Pixel tests fail with that instruction if the tools are missing.
- **The native window test** (`engine/host/tests/window.rs`) opens a real window, so it needs a desktop session.
- **Writing tests:** each test file that should also run as Wasm starts with `#[cfg(target_arch = "wasm32")] use wasm_bindgen_test::wasm_bindgen_test as test;`. Its crate needs `wasm-bindgen-test` as a wasm32-only dev-dependency.
