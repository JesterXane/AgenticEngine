//! Native save files: `<namespace>.save` in a directory the host passes in (settings are passed
//! in, never imported). Each store writes `<namespace>.save.tmp`, syncs it, and renames it over
//! the old file, so a crash mid-write leaves the previous save. `std::fs::rename` replaces an
//! existing target (its docs: "replacing the original file if `to` already exists"); whether
//! that replace is atomic on Windows is not confirmed. Native only: WebAssembly has no files.

use super::Backend;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::PathBuf;

pub struct FileBackend {
    dir: PathBuf,
}

impl FileBackend {
    /// Saves go in `dir`, which is created on the first store.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        FileBackend { dir: dir.into() }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
}

fn describe(what: &str, path: &std::path::Path, error: std::io::Error) -> String {
    format!("{what} {}: {error}", path.display())
}

impl Backend for FileBackend {
    fn load(&mut self, namespace: &str) -> Result<Option<String>, String> {
        let path = self.path(&format!("{namespace}.save"));
        match fs::read_to_string(&path) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(describe("cannot read", &path, e)),
        }
    }

    fn store(&mut self, namespace: &str, text: &str) -> Result<(), String> {
        fs::create_dir_all(&self.dir).map_err(|e| describe("cannot create", &self.dir, e))?;
        let temp = self.path(&format!("{namespace}.save.tmp"));
        let target = self.path(&format!("{namespace}.save"));
        let written = fs::File::create(&temp).and_then(|mut file| {
            file.write_all(text.as_bytes())?;
            file.sync_all()
        });
        if let Err(e) = written {
            let _ = fs::remove_file(&temp);
            return Err(describe("cannot write", &temp, e));
        }
        fs::rename(&temp, &target).map_err(|e| {
            let _ = fs::remove_file(&temp);
            describe("cannot replace", &target, e)
        })
    }

    fn set_aside(&mut self, namespace: &str) -> Result<String, String> {
        let from = self.path(&format!("{namespace}.save"));
        let name = (1u32..)
            .map(|n| format!("{namespace}.corrupt-{n}.save"))
            .find(|name| !self.path(name).exists())
            .unwrap();
        fs::rename(&from, self.path(&name)).map_err(|e| describe("cannot set aside", &from, e))?;
        Ok(name)
    }
}
