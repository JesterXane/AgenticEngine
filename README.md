# AgenticEngine

An agentic engine for AI-assisted indie game development: AI agents build stylized, over-the-top 2D and 2.5D games and generate their assets under the owner's creative direction. Quality bar: Hollow Knight and Ori and the Blind Forest.

**Status:** Phase 1 started. Written in Rust with wgpu (native for Steam, WebAssembly for browsers). First code: PCG32 in `engine/core`. Meat Grinder, the owner's shipped browser game, is a reference for techniques.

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

Full research document: https://claude.ai/artifact/LYi2Ca6FxsTfThd6jrfVTU

## Tests

`cargo test` runs every crate's tests. `rust-toolchain.toml` pins Rust 1.99.1 and the `wasm32-unknown-unknown` target; `cargo build --target wasm32-unknown-unknown` checks the web build compiles.
