//! The tuning file, reloading while running (track C step 4; `DECISIONS.md`, 2026-11-18, "Track C
//! step 4, the tuning file reloading"): desktop dev builds only, behind `dev-reload`. A change is
//! noticed by the file's modified time, polled no more often than the interval given; a good
//! change gives the new tuning; a bad one keeps the last good tuning and reports its error once,
//! and the next save is tried again.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use crate::{Tuning, read_tuning};

/// A tuning file being watched.
#[derive(Clone, Debug)]
pub struct TuningFile {
    path: PathBuf,
    every: Duration,
    looked: Option<Instant>,
    modified: Option<SystemTime>,
    good: Tuning,
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn read(path: &Path) -> Result<Tuning, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    read_tuning(&text).map_err(|e| format!("{}: {e}", path.display()))
}

impl TuningFile {
    /// Reads the file at `path` and starts watching it, looking at most once each `every`.
    pub fn open(path: impl Into<PathBuf>, every: Duration) -> Result<(TuningFile, Tuning), String> {
        let path = path.into();
        let at = modified(&path);
        let good = read(&path)?;
        Ok((
            TuningFile {
                path,
                every,
                looked: None,
                modified: at,
                good,
            },
            good,
        ))
    }

    /// At `now`: if the interval has passed since the last look and the file's modified time has
    /// changed, the file read again: `Ok` with the new tuning (now the last good one), or `Err`
    /// naming what is wrong, the last good tuning kept. Otherwise `None`. Each change is reported
    /// once.
    pub fn poll(&mut self, now: Instant) -> Option<Result<Tuning, String>> {
        if self
            .looked
            .is_some_and(|then| now.saturating_duration_since(then) < self.every)
        {
            return None;
        }
        self.looked = Some(now);
        let at = modified(&self.path);
        if at == self.modified {
            return None;
        }
        self.modified = at;
        let got = read(&self.path);
        if let Ok(t) = &got {
            self.good = *t;
        }
        Some(got)
    }

    /// The last tuning that read without an error.
    pub fn last_good(&self) -> Tuning {
        self.good
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}
