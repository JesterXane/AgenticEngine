//! The save store: one game namespace's keys and raw-byte values, kept in memory and written
//! to a [`Backend`] only on [`SaveStore::flush`].
//!
//! Opening never fails, so the game always keeps going (SPEC.md, "degrade, never crash"):
//! - nothing saved: a new, empty store;
//! - an older version: the migrations run in order, and the upgrade is saved on the next flush;
//! - a newer version, or a migration that fails: an empty, read-only store, so the save is
//!   never overwritten;
//! - unreadable text: the save is set aside (kept under a new name) and the store starts fresh;
//!   if it cannot be set aside, the store is read-only instead;
//! - storage that cannot be read: an empty store that keeps trying to save on each flush.

use super::text::{SaveText, parse_text, valid_namespace, write_text};
use std::collections::BTreeMap;

/// Upgrades the values of one version to the next.
pub type Migration = fn(&mut BTreeMap<String, Vec<u8>>) -> Result<(), String>;

/// Where save text lives: a file per namespace, browser storage, or a test stand-in.
pub trait Backend {
    /// The saved text for `namespace`, or `None` if nothing is saved.
    fn load(&mut self, namespace: &str) -> Result<Option<String>, String>;
    /// Replaces the saved text for `namespace`.
    fn store(&mut self, namespace: &str, text: &str) -> Result<(), String>;
    /// Moves a corrupt save out of the way, keeping it, and returns its new name.
    fn set_aside(&mut self, namespace: &str) -> Result<String, String>;
}

/// What opening found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opened {
    New,
    Loaded,
    Migrated {
        from: u32,
    },
    Newer {
        found: u32,
    },
    MigrationFailed {
        from: u32,
        error: String,
    },
    Corrupt {
        error: String,
        set_aside_as: Option<String>,
    },
    Unavailable {
        error: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveError {
    /// The store protects a save it could not safely load.
    ReadOnly,
    /// The backend failed; changes stay in memory for the next flush.
    Backend(String),
    /// The imported text was rejected; nothing changed.
    Import(String),
}

pub struct SaveStore<B> {
    backend: B,
    namespace: String,
    version: u32,
    migrations: Vec<Migration>,
    values: BTreeMap<String, Vec<u8>>,
    dirty: bool,
    read_only: bool,
}

impl<B: Backend> SaveStore<B> {
    /// Opens `namespace` at `version` (1 or more). `migrations[i]` upgrades version `i + 1` to
    /// `i + 2`, so there must be `version - 1` of them.
    pub fn open(
        backend: B,
        namespace: &str,
        version: u32,
        migrations: &[Migration],
    ) -> (Self, Opened) {
        assert!(
            valid_namespace(namespace),
            "invalid namespace {namespace:?}"
        );
        assert!(version >= 1, "version must be at least 1");
        assert_eq!(
            migrations.len() as u64,
            version as u64 - 1,
            "a store at version {version} needs {} migrations",
            version - 1
        );
        let mut store = SaveStore {
            backend,
            namespace: namespace.to_string(),
            version,
            migrations: migrations.to_vec(),
            values: BTreeMap::new(),
            dirty: false,
            read_only: false,
        };
        let opened = store.load();
        (store, opened)
    }

    fn load(&mut self) -> Opened {
        let text = match self.backend.load(&self.namespace) {
            Ok(Some(text)) => text,
            Ok(None) => return Opened::New,
            Err(error) => return Opened::Unavailable { error },
        };
        match self.read(&text) {
            Ok((values, from)) => {
                self.values = values;
                if from < self.version {
                    self.dirty = true;
                    Opened::Migrated { from }
                } else {
                    Opened::Loaded
                }
            }
            Err(Rejected::Newer(found)) => {
                self.read_only = true;
                Opened::Newer { found }
            }
            Err(Rejected::Migration { from, error }) => {
                self.read_only = true;
                Opened::MigrationFailed { from, error }
            }
            Err(Rejected::Corrupt(error)) => match self.backend.set_aside(&self.namespace) {
                Ok(name) => Opened::Corrupt {
                    error,
                    set_aside_as: Some(name),
                },
                Err(_) => {
                    self.read_only = true;
                    Opened::Corrupt {
                        error,
                        set_aside_as: None,
                    }
                }
            },
        }
    }

    /// Parses `text` for this namespace and brings it up to the current version.
    fn read(&self, text: &str) -> Result<(BTreeMap<String, Vec<u8>>, u32), Rejected> {
        let SaveText {
            namespace,
            version,
            mut values,
        } = parse_text(text).map_err(Rejected::Corrupt)?;
        if namespace != self.namespace {
            return Err(Rejected::Corrupt(format!(
                "save is for {namespace:?}, not {:?}",
                self.namespace
            )));
        }
        if version == 0 {
            return Err(Rejected::Corrupt("version 0: versions start at 1".into()));
        }
        if version > self.version {
            return Err(Rejected::Newer(version));
        }
        for migration in &self.migrations[version as usize - 1..] {
            migration(&mut values).map_err(|error| Rejected::Migration {
                from: version,
                error,
            })?;
        }
        Ok((values, version))
    }

    pub fn get(&self, key: &str) -> Option<&[u8]> {
        self.values.get(key).map(Vec::as_slice)
    }

    pub fn set(&mut self, key: &str, value: &[u8]) -> Result<(), SaveError> {
        self.writable()?;
        if self.get(key) != Some(value) {
            self.values.insert(key.to_string(), value.to_vec());
            self.dirty = true;
        }
        Ok(())
    }

    pub fn remove(&mut self, key: &str) -> Result<(), SaveError> {
        self.writable()?;
        if self.values.remove(key).is_some() {
            self.dirty = true;
        }
        Ok(())
    }

    /// Every key, sorted.
    pub fn keys(&self) -> Vec<&str> {
        self.values.keys().map(String::as_str).collect()
    }

    /// True when there are changes not yet written.
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// True when the store protects a save it could not safely load.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Writes the changes. Does nothing when there are none or the store is read-only; on
    /// failure the changes stay in memory for the next flush.
    pub fn flush(&mut self) -> Result<(), SaveError> {
        if !self.dirty || self.read_only {
            return Ok(());
        }
        let text = self.export();
        self.backend
            .store(&self.namespace, &text)
            .map_err(SaveError::Backend)?;
        self.dirty = false;
        Ok(())
    }

    /// The save as text, for the player to keep as a backup.
    pub fn export(&self) -> String {
        write_text(&self.namespace, self.version, &self.values)
    }

    /// Replaces every value with a backup made by [`SaveStore::export`], migrating it if it is
    /// older. Rejected text changes nothing.
    pub fn import(&mut self, text: &str) -> Result<(), SaveError> {
        self.writable()?;
        let (values, _) = self.read(text).map_err(|rejected| {
            SaveError::Import(match rejected {
                Rejected::Corrupt(error) => error,
                Rejected::Newer(found) => format!(
                    "backup is version {found}, newer than this game's {}",
                    self.version
                ),
                Rejected::Migration { from, error } => {
                    format!("cannot upgrade version {from}: {error}")
                }
            })
        })?;
        self.values = values;
        self.dirty = true;
        Ok(())
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    fn writable(&self) -> Result<(), SaveError> {
        if self.read_only {
            Err(SaveError::ReadOnly)
        } else {
            Ok(())
        }
    }
}

enum Rejected {
    Corrupt(String),
    Newer(u32),
    Migration { from: u32, error: String },
}
