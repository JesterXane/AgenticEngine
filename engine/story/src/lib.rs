//! Track L (`DECISIONS.md`, 2026-11-19, "Track L, the tutorial page" and "Track L step 1, the page
//! as data"): the pictured tutorial page, a pop-up card in the screen pass showing one of the game's
//! own figures doing a move, with the move's button. Cutscenes come later beside it.
//!
//! The system's spec is `docs/spec/story.md`.

pub mod glyph;
pub mod page;

pub use page::{FOLD_TIME, FigureSpec, Figures, GlyphSpec, Page, PageDoc};
