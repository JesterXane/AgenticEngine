//! Track C step 4 in the ECS (`DECISIONS.md`, 2026-11-18, "Track C step 4, the tuning file
//! reloading"): desktop dev builds only, behind `dev-reload`. [`reload_tunings`] polls each kind's
//! tuning file and swaps a good save into [`ControllerKinds`]; a bad one keeps the last good
//! tuning, and its error is logged once and kept in [`TuningFiles::errors`].

use std::time::Instant;

use engine_ecs::schedule::ResMut;
use engine_platformer::TuningFile;

use crate::controllers::ControllerKinds;
use crate::keys::Kind;

/// The tuning files being watched, each for its kind's row, and the errors their saves have had.
/// The game's, and not saved.
#[derive(Clone, Debug, Default)]
pub struct TuningFiles {
    pub files: Vec<(Kind, TuningFile)>,
    /// Every bad save's error, oldest first.
    pub errors: Vec<String>,
}

impl TuningFiles {
    pub fn new(files: Vec<(Kind, TuningFile)>) -> TuningFiles {
        TuningFiles {
            files,
            errors: Vec::new(),
        }
    }
}

/// For the start of `Phase::Input`: each tuning file polled (no more often than its own interval);
/// a good save replaces its kind's tuning, a bad one is logged and kept in [`TuningFiles::errors`].
pub fn reload_tunings(mut kinds: ResMut<ControllerKinds>, mut files: ResMut<TuningFiles>) {
    let now = Instant::now();
    let TuningFiles { files, errors } = &mut *files;
    for (kind, file) in files.iter_mut() {
        match file.poll(now) {
            Some(Ok(t)) => {
                if let Some(row) = kinds.0.get_mut(kind.0 as usize) {
                    *row = t;
                }
            }
            Some(Err(e)) => {
                eprintln!("tuning not reloaded, the last good one kept: {e}");
                errors.push(e);
            }
            None => {}
        }
    }
}
