//! Agent layer: the style bible as data, later recipes, critics and provenance (track G, M15).
//!
//! Design: `docs/design/g-style-bible.md`, decided in `DECISIONS.md` (2026-11-09, "Track G, M15
//! style bible, wave 1"). Spec: `docs/spec/agent.md`.
//!
//! - [`doc`]: our own strict TOML-subset reader and writer, and the canonical form the content
//!   hash is taken over.
//! - [`bible`]: the bible's types, read from a file with [`bible::Bible::parse`].
//! - [`layers`]: global, then place, then asset class, then a per-asset override.
//! - [`check`]: the bible's own validity report, and the text checker for subjects, the never-do
//!   list and forbidden works.
//! - [`recipe`]: the brief for one asset as data, by a model or by code (wave 2; `DECISIONS.md`,
//!   2026-11-10, "Track G, M15 recipes").
//! - [`pipeline`]: a game's pipeline settings, today each asset class's GPU-time budget.
//! - [`job`]: a model recipe's variants as jobs for a runner, and the runner interface.
//! - [`comfy`]: what ComfyUI's HTTP API takes and answers, as text. No network here.
//! - [`provenance`]: an asset's append-only log, and the list of model files with their licences.
//! - [`sheet`]: a contact sheet's tiles, marks, tally and page. The server is xtask's.
//! - [`color`]: OKLab and the ΔEOK distance, for the critics.
//! - [`critic`]: the pixel critics: what an image measures, and which palette rules it breaks.
//!
//! Read by tools and tests only, never at runtime.

pub mod bible;
pub mod calibrate;
pub mod check;
pub mod color;
pub mod comfy;
pub mod critic;
pub mod disclosure;
pub mod doc;
pub mod flac;
pub mod job;
pub mod layers;
mod load;
pub mod loudness;
pub mod pipeline;
pub mod provenance;
pub mod recipe;
pub mod sheet;
pub mod similar;
pub mod wav;

use std::fmt;

/// An error reading a bible or its text, at a 1-based line of the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub line: usize,
    pub message: String,
}

impl Error {
    pub fn at(line: usize, message: impl Into<String>) -> Error {
        Error {
            line,
            message: message.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for Error {}
