//! Reading sound files: the engine's own FLAC and WAV readers (track G, M3 and M15).
//!
//! Decided in `DECISIONS.md`, 2026-11-11, "Track G, M3 audio parts C and E as built, and the
//! shipped format": a game's sound effects ship as their FLAC masters, read by the engine's own
//! reader, and the readers live in this crate so that the asset tools (`engine-agent`, `xtask`)
//! and a game both use them without the game linking the tools. They were written in
//! `engine-agent` for M15's level critic and moved here unchanged.
//!
//! - [`wav`]: RIFF WAVE files, and [`wav::Sound`], a sound's samples as channels from -1 to 1.
//! - [`flac`]: plain FLAC streams, from RFC 9639, with every check sum verified.
//! - [`cuts`]: syllables cut from a sung strip on its beat grid, kept as a cut list over the
//!   master and sliced at load (3d step 9).
//!
//! Both read a whole file from bytes already in memory. Neither depends on anything.

pub mod cuts;
pub mod flac;
pub mod wav;
