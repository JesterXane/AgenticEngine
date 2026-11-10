//! Warm restart, tier 3 (`DECISIONS.md`, "ECS Phase 5 plan" step 1). The old process saves the world
//! with [`prepare`] (a game keeps camera and editor state as reflected resources, so the save holds
//! them), starts the newly built binary with [`relaunch`], and exits; the new process finds the file
//! with [`restore_arg`] and loads it with [`restore`] before its first step.

use engine_ecs::save::LoadError;
use engine_ecs::world::World;
use std::path::{Path, PathBuf};

/// The flag a relaunched process is given, followed by the save's path.
pub const RESTORE_FLAG: &str = "--restore";

/// Why a restart couldn't save or restore.
#[derive(Debug)]
pub enum RestoreError {
    /// The world couldn't be saved, such as with an unreflected signal pending.
    Save { message: String },
    /// The file couldn't be written or read.
    Read {
        path: PathBuf,
        error: std::io::Error,
    },
    /// The save didn't load; the file is kept to look at.
    Load { path: PathBuf, error: LoadError },
    /// The new process couldn't be started.
    Launch { error: std::io::Error },
}

impl std::fmt::Display for RestoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RestoreError::Save { message } => write!(f, "the world couldn't be saved: {message}"),
            RestoreError::Read { path, error } => write!(f, "{}: {error}", path.display()),
            RestoreError::Load { path, error } => {
                write!(f, "{} didn't load: {error}", path.display())
            }
            RestoreError::Launch { error } => write!(f, "the new process didn't start: {error}"),
        }
    }
}

impl std::error::Error for RestoreError {}

/// Saves the world to a file in the temp folder for a restart; returns its path.
pub fn prepare(world: &World) -> Result<PathBuf, RestoreError> {
    let bytes = world.save().map_err(|e| RestoreError::Save {
        message: e.to_string(),
    })?;
    let path =
        std::env::temp_dir().join(format!("agenticengine-restart-{}.save", std::process::id()));
    std::fs::write(&path, bytes).map_err(|error| RestoreError::Read {
        path: path.clone(),
        error,
    })?;
    Ok(path)
}

/// Starts `exe` with `args` and the restore flag naming `file`. The caller then exits.
pub fn relaunch(
    exe: &Path,
    args: &[String],
    file: &Path,
) -> Result<std::process::Child, RestoreError> {
    std::process::Command::new(exe)
        .args(args)
        .arg(RESTORE_FLAG)
        .arg(file)
        .spawn()
        .map_err(|error| RestoreError::Launch { error })
}

/// The save a relaunched process was given, from its arguments.
pub fn restore_arg(mut args: impl Iterator<Item = String>) -> Option<PathBuf> {
    args.find(|a| a == RESTORE_FLAG)?;
    args.next().map(PathBuf::from)
}

/// Loads a restart's save into a fresh world that registers the game's types, then removes the file.
/// A file that doesn't load is kept, to look at.
pub fn restore(world: &mut World, file: &Path) -> Result<(), RestoreError> {
    let bytes = std::fs::read(file).map_err(|error| RestoreError::Read {
        path: file.to_owned(),
        error,
    })?;
    world.load(&bytes).map_err(|error| RestoreError::Load {
        path: file.to_owned(),
        error,
    })?;
    // The world is back; a file left behind is only clutter.
    let _ = std::fs::remove_file(file);
    Ok(())
}
