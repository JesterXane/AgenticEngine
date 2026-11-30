//! Track Q's play tool (`DECISIONS.md`, 2026-11-30, "Track D+Q step 5, the play tool"): scripted
//! runs of a game, headless, with frames saved, contact sheets and an event log. The system's spec
//! is `docs/spec/play.md`.

pub mod run;
pub mod script;

pub use run::{LogLine, Playable, run};
pub use script::{Input, Script, Shot, Trigger};
