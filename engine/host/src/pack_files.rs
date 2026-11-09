//! Native builds fetch packs from files: the same `.pck` files the web build downloads, beside
//! the executable by default (track G, M16; `DECISIONS.md`: "Native builds use the same pack
//! files"). Reads are whole and immediate; the loader's retries cover a file briefly locked or
//! missing.

use crate::loader::{Command, Loader};
use std::path::{Path, PathBuf};

pub struct FileFetcher {
    dir: PathBuf,
}

impl FileFetcher {
    /// Packs in `dir`.
    pub fn new(dir: impl Into<PathBuf>) -> FileFetcher {
        FileFetcher { dir: dir.into() }
    }

    /// Packs beside the running executable, if its path is known.
    pub fn beside_executable() -> Option<FileFetcher> {
        let exe = std::env::current_exe().ok()?;
        Some(FileFetcher::new(exe.parent()?))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Carries out the loader's commands now, reporting each read back to it.
    pub fn run(&mut self, commands: Vec<Command>, loader: &mut Loader, now_ns: u64) {
        for command in commands {
            let Command::Fetch { file } = command;
            let path = self.dir.join(&file);
            match std::fs::read(&path) {
                Ok(bytes) => {
                    loader.fetch_progress(&file, bytes.len() as u64);
                    loader.fetch_done(&file, bytes, now_ns);
                }
                Err(error) => {
                    loader.fetch_failed(&file, &format!("{}: {error}", path.display()), now_ns)
                }
            }
        }
    }
}
