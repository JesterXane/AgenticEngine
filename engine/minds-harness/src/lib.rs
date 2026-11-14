//! Living Minds' divergence harness: many headless playthroughs of one world, and how far apart
//! they end up (track G).
//!
//! Decided Nov 13 (`DECISIONS.md`, "Living Minds Phase 1 plan" and "Living Minds Phase 1 step 1"):
//! - **A library beside `engine-minds`,** headless and without Burn, so later phases and a game
//!   can use it.
//! - **Runs are compared as distributions, never one by one:** no run of a shipped build can be
//!   played again (the spec's R2), so the harness plays many and measures the spread.
//!
//! So far: the [`runner`], which plays a batch of runs, and the [`world`] a run plays. The design
//! is the Living Minds spec, <https://claude.ai/artifact/W8QSgYd3GyWzWKi18WDSZr>, "Evaluation".
//! Details: `docs/spec/minds-harness.md`.

pub mod runner;
pub mod world;
