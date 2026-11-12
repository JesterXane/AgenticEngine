//! The audio graph exported to a Web Audio worklet module (track G, M3).
//!
//! Design: `docs/design/game-modules-plan.md` and the track G decisions in `DECISIONS.md`
//! (2026-11-09, "Track G, M3 audio part A": a second small wasm module running inside an
//! AudioWorklet, with no shared memory and no wasm-bindgen, proved first by research
//! prototype 10 on a real iPhone).
//!
//! **This crate is still empty, on purpose.** What a worklet module needs from the graph is
//! built and tested in `engine-audio`, where it runs headless:
//! - `Consumer::take_batch` (game side) and `Graph::receive` (worklet side): one frame's
//!   commands, with the sample records of PCM and music writes, as one byte message;
//! - `Graph::fill_report` with `Report::write_bytes` (worklet side) and `Report::read_bytes`
//!   (game side): the report back, as one byte message;
//! - `Graph::render`, which already fills the 128-frame blocks a worklet is asked for.
//!
//! What is missing before the exports here can be written honestly (`docs/spec/audio.md`,
//! "The worklet side"):
//! 1. **Prototype 10's result** (`prototypes/p10-audio-worklet`): whether a wasm module
//!    compiled on the main thread and posted to the worklet runs on the iPhone, or whether
//!    the decided fallback (cpal's main-thread output) is taken instead.
//! 2. **How the game's `AudioConfig` reaches this module.** The graph is built from the
//!    config (buses, snapshots, patches, music players), and this module is in another
//!    memory. The config has no byte form yet, and nothing has decided whether it gets one or
//!    whether each game builds its own worklet module with its config compiled in.
//! 3. **The build step and the script:** the second wasm build in xtask and the hand-written
//!    `worklet.js` were approved with part A but wait for the prototype, as does the web
//!    unlock glue in `engine-host`.
//!
//! Nothing here stands in for those: no exports, no placeholder graph.
