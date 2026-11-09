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
//!
//! A store opened with [`SaveStore::open_keeping_last_good`] also keeps the last good copy
//! (`DECISIONS.md`, "Track G, M1 UI, M14 save slots ..."): each flush first writes the save
//! being replaced to `<namespace>.last-good`, then the new one. A save that is unreadable
//! (damaged, or cut short by a failed write) is set aside as usual, and the last good copy is
//! loaded in its place ([`Opened::Recovered`]).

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
    /// Every namespace with a save, sorted. Saves set aside as corrupt are not listed.
    fn list(&mut self) -> Result<Vec<String>, String>;
    /// Deletes the save for `namespace`. Nothing saved there is not an error.
    fn remove(&mut self, namespace: &str) -> Result<(), String>;
}

/// A borrowed backend, so several stores (a game's save slots) can take turns with one.
impl<B: Backend + ?Sized> Backend for &mut B {
    fn load(&mut self, namespace: &str) -> Result<Option<String>, String> {
        (**self).load(namespace)
    }
    fn store(&mut self, namespace: &str, text: &str) -> Result<(), String> {
        (**self).store(namespace, text)
    }
    fn set_aside(&mut self, namespace: &str) -> Result<String, String> {
        (**self).set_aside(namespace)
    }
    fn list(&mut self) -> Result<Vec<String>, String> {
        (**self).list()
    }
    fn remove(&mut self, namespace: &str) -> Result<(), String> {
        (**self).remove(namespace)
    }
}

/// Whether `name` is a save set aside as corrupt: `<namespace>.corrupt-<n>`. Backends leave
/// these out of [`Backend::list`].
pub fn is_set_aside(name: &str) -> bool {
    match name.rsplit_once(".corrupt-") {
        Some((namespace, n)) => {
            !namespace.is_empty() && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())
        }
        None => false,
    }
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
    /// The save was unreadable (`error`), and the last good copy was loaded instead; it is
    /// saved again on the next flush. The unreadable save was set aside as `set_aside_as`; if
    /// it could not be, the store is read-only, so it is never overwritten.
    Recovered {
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
    keep_last_good: bool,
    /// The readable save text now in the backend, which a flush keeps as the last good copy.
    saved: Option<String>,
}

/// The namespace holding `namespace`'s last good copy.
pub fn last_good_namespace(namespace: &str) -> String {
    format!("{namespace}.last-good")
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
        Self::open_with(backend, namespace, version, migrations, false)
    }

    /// [`SaveStore::open`], keeping the last good copy beside the save (twice the space).
    pub fn open_keeping_last_good(
        backend: B,
        namespace: &str,
        version: u32,
        migrations: &[Migration],
    ) -> (Self, Opened) {
        Self::open_with(backend, namespace, version, migrations, true)
    }

    fn open_with(
        backend: B,
        namespace: &str,
        version: u32,
        migrations: &[Migration],
        keep_last_good: bool,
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
            keep_last_good,
            saved: None,
        };
        let opened = store.load();
        (store, opened)
    }

    /// After an unreadable save was set aside (or not, `set_aside_as` `None`): the last good
    /// copy, if there is a readable one at this version or older.
    fn recover(&mut self, error: &str, set_aside_as: &Option<String>) -> Option<Opened> {
        if !self.keep_last_good {
            return None;
        }
        let text = self
            .backend
            .load(&last_good_namespace(&self.namespace))
            .ok()
            .flatten()?;
        let (values, _) = self.read(&text).ok()?;
        self.values = values;
        self.dirty = true;
        self.saved = Some(text);
        self.read_only = set_aside_as.is_none();
        Some(Opened::Recovered {
            error: error.to_string(),
            set_aside_as: set_aside_as.clone(),
        })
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
                self.saved = Some(text);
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
            Err(Rejected::Corrupt(error)) => {
                let set_aside_as = self.backend.set_aside(&self.namespace).ok();
                if let Some(recovered) = self.recover(&error, &set_aside_as) {
                    return recovered;
                }
                self.read_only = set_aside_as.is_none();
                Opened::Corrupt {
                    error,
                    set_aside_as,
                }
            }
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
        if self.keep_last_good
            && let Some(old) = &self.saved
        {
            self.backend
                .store(&last_good_namespace(&self.namespace), old)
                .map_err(SaveError::Backend)?;
        }
        self.backend
            .store(&self.namespace, &text)
            .map_err(SaveError::Backend)?;
        self.saved = Some(text);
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
