//! Save slots (track G, M14; `DECISIONS.md`, "Track G, M1 UI, M14 save slots ..."):
//!
//! - **Storage:** each slot is its own namespace, `<game>.slot-<n>` (manual) or
//!   `<game>.auto-<n>` (auto), plus a small metadata namespace `<namespace>.meta`, so the slot
//!   menu reads only metadata and a damaged slot loses only itself. Data is written before
//!   metadata, so a listed slot always has its data.
//! - **Counts:** passed in by the game ([`SlotConfig`]). Auto saves roll: an empty auto slot
//!   first, then a damaged one, then the one saved longest ago (by save order, not the wall
//!   clock, which the player can change).
//! - **Metadata:** fixed engine fields (saved-at wall time from the host, playtime, game build,
//!   save version, save order) plus the game's own bytes, and an optional thumbnail (off by
//!   default: `None`).
//! - **Safety:** every namespace keeps its last good copy ([`SaveStore::open_keeping_last_good`])
//!   and is written in save format 2, with its checksum line.
//! - **Auto-save timing:** the game marks an auto-save in its step ([`Slots::mark_auto_save`])
//!   and the host flushes it after presenting ([`Slots::flush_pending`], from
//!   `Game::after_present`).

use super::store::{Backend, Migration, Opened, SaveError, SaveStore, last_good_namespace};
use super::text::{parse_text, valid_namespace};
use crate::timing::WallClock;
use std::collections::BTreeMap;

/// The web's budget for every slot together, with metadata and last good copies: 1 MiB
/// (`DECISIONS.md`, Nov 9). Going over it is reported ([`Slots::over_budget`]), not refused.
pub const WEB_BUDGET: usize = 1 << 20;

/// The metadata namespaces' own format version.
const META_VERSION: u32 = 1;

/// A slot, numbered from 1 within its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Slot {
    Manual(u32),
    Auto(u32),
}

/// What the game passes in: its namespace prefix, how many slots of each kind, its save
/// version and migrations (as for [`SaveStore::open`]), and its build, recorded in metadata.
#[derive(Clone, Debug)]
pub struct SlotConfig {
    pub game: String,
    pub manual: u32,
    pub auto: u32,
    pub version: u32,
    pub migrations: Vec<Migration>,
    pub build: String,
}

/// What the game gives at each save: its playtime, its own short summary bytes (for example
/// "Day 4, the kitchen"), and an optional thumbnail (for example PNG bytes).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SaveInfo {
    pub playtime_ms: u64,
    pub game: Vec<u8>,
    pub thumbnail: Option<Vec<u8>>,
}

/// A saved slot's metadata. `saved_at_ms` is Unix time in milliseconds from the host's wall
/// clock; `sequence` orders saves across slots, newest highest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotMeta {
    pub saved_at_ms: u64,
    pub playtime_ms: u64,
    pub build: String,
    pub version: u32,
    pub sequence: u64,
    pub game: Vec<u8>,
    pub thumbnail: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SlotState {
    Empty,
    Saved(SlotMeta),
    /// Neither the metadata nor its last good copy can be read.
    Damaged {
        error: String,
    },
    /// Saved by a newer version of the game: shown, never overwritten.
    Newer {
        found: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotEntry {
    pub slot: Slot,
    pub state: SlotState,
}

/// A slot's values as loaded, and what opening found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedSlot {
    pub opened: Opened,
    pub values: BTreeMap<String, Vec<u8>>,
}

/// The data namespace of `slot`.
pub fn slot_namespace(game: &str, slot: Slot) -> String {
    match slot {
        Slot::Manual(n) => format!("{game}.slot-{n}"),
        Slot::Auto(n) => format!("{game}.auto-{n}"),
    }
}

/// The metadata namespace of `slot`.
pub fn meta_namespace(game: &str, slot: Slot) -> String {
    format!("{}.meta", slot_namespace(game, slot))
}

/// A game's save slots over one backend.
pub struct Slots<B> {
    backend: B,
    config: SlotConfig,
    clock: Box<dyn WallClock>,
    pending: Option<(BTreeMap<String, Vec<u8>>, SaveInfo)>,
}

impl<B: Backend> Slots<B> {
    /// `clock` gives the saved-at time: the host's wall clock, or a fake one in tests.
    pub fn new(backend: B, config: SlotConfig, clock: Box<dyn WallClock>) -> Self {
        assert!(
            valid_namespace(&config.game),
            "invalid game namespace {:?}",
            config.game
        );
        assert!(config.version >= 1, "version must be at least 1");
        assert_eq!(
            config.migrations.len() as u64,
            config.version as u64 - 1,
            "a save at version {} needs {} migrations",
            config.version,
            config.version - 1
        );
        Slots {
            backend,
            config,
            clock,
            pending: None,
        }
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    /// Every slot the game has, manual then auto, each in number order.
    pub fn slots(&self) -> Vec<Slot> {
        let manual = (1..=self.config.manual).map(Slot::Manual);
        manual
            .chain((1..=self.config.auto).map(Slot::Auto))
            .collect()
    }

    fn check(&self, slot: Slot) {
        let (n, count) = match slot {
            Slot::Manual(n) => (n, self.config.manual),
            Slot::Auto(n) => (n, self.config.auto),
        };
        assert!(
            (1..=count).contains(&n),
            "{slot:?} is not one of this game's slots ({} manual, {} auto)",
            self.config.manual,
            self.config.auto
        );
    }

    /// Every slot with what its metadata says. Reads only metadata, and never writes: damaged
    /// metadata falls back to its last good copy, or lists as damaged.
    pub fn list(&mut self) -> Vec<SlotEntry> {
        self.slots()
            .into_iter()
            .map(|slot| SlotEntry {
                slot,
                state: self.state(slot),
            })
            .collect()
    }

    fn state(&mut self, slot: Slot) -> SlotState {
        let namespace = meta_namespace(&self.config.game, slot);
        let main = self.backend.load(&namespace);
        let main = match main {
            Ok(None) => return SlotState::Empty,
            Ok(Some(text)) => read_meta(&namespace, &text),
            Err(error) => Err(error),
        };
        let meta =
            main.or_else(
                |error| match self.backend.load(&last_good_namespace(&namespace)) {
                    Ok(Some(text)) => read_meta(&namespace, &text).map_err(|_| error),
                    _ => Err(error),
                },
            );
        match meta {
            Ok(meta) if meta.version > self.config.version => SlotState::Newer {
                found: meta.version,
            },
            Ok(meta) => SlotState::Saved(meta),
            Err(error) => SlotState::Damaged { error },
        }
    }

    /// Opens a slot's data namespace, keeping its last good copy.
    fn open_data(&mut self, slot: Slot) -> (SaveStore<&mut B>, Opened) {
        let namespace = slot_namespace(&self.config.game, slot);
        SaveStore::open_keeping_last_good(
            &mut self.backend,
            &namespace,
            self.config.version,
            &self.config.migrations,
        )
    }

    /// A slot's values, migrated to the game's version. A damaged slot loads its last good
    /// copy ([`Opened::Recovered`]) where there is one.
    pub fn load(&mut self, slot: Slot) -> LoadedSlot {
        self.check(slot);
        let (store, opened) = self.open_data(slot);
        let values = store
            .keys()
            .into_iter()
            .map(|key| (key.to_string(), store.get(key).unwrap_or_default().to_vec()))
            .collect();
        LoadedSlot { opened, values }
    }

    /// Saves `values` (replacing every value) into `slot`: data first, then metadata. A slot
    /// saved by a newer game, or one that can't be safely replaced, is refused with
    /// [`SaveError::ReadOnly`].
    pub fn save(
        &mut self,
        slot: Slot,
        values: &BTreeMap<String, Vec<u8>>,
        info: SaveInfo,
    ) -> Result<(), SaveError> {
        self.check(slot);
        if let SlotState::Newer { .. } = self.state(slot) {
            return Err(SaveError::ReadOnly);
        }
        let sequence = self.next_sequence();
        let saved_at_ms = self.clock.unix_ms();
        let version = self.config.version;
        let build = self.config.build.clone();

        let (mut data, _) = self.open_data(slot);
        if data.is_read_only() {
            return Err(SaveError::ReadOnly);
        }
        let stale: Vec<String> = data
            .keys()
            .into_iter()
            .filter(|key| !values.contains_key(*key))
            .map(str::to_string)
            .collect();
        for key in stale {
            data.remove(&key)?;
        }
        for (key, value) in values {
            data.set(key, value)?;
        }
        data.flush()?;

        let namespace = meta_namespace(&self.config.game, slot);
        let (mut meta, _) =
            SaveStore::open_keeping_last_good(&mut self.backend, &namespace, META_VERSION, &[]);
        if meta.is_read_only() {
            return Err(SaveError::ReadOnly);
        }
        let text = |n: u64| n.to_string().into_bytes();
        meta.set("saved-at-ms", &text(saved_at_ms))?;
        meta.set("playtime-ms", &text(info.playtime_ms))?;
        meta.set("build", build.as_bytes())?;
        meta.set("version", &text(version as u64))?;
        meta.set("sequence", &text(sequence))?;
        meta.set("game", &info.game)?;
        match &info.thumbnail {
            Some(png) => meta.set("thumbnail", png)?,
            None => meta.remove("thumbnail")?,
        }
        meta.flush()
    }

    /// One more than the newest save's order across every slot.
    fn next_sequence(&mut self) -> u64 {
        self.list()
            .into_iter()
            .filter_map(|entry| match entry.state {
                SlotState::Saved(meta) => Some(meta.sequence),
                _ => None,
            })
            .max()
            .map_or(1, |newest| newest + 1)
    }

    /// The auto slot the next auto-save replaces: an empty one first, then a damaged one, then
    /// the one saved longest ago. Slots from a newer game are skipped.
    pub fn next_auto(&mut self) -> Option<Slot> {
        let autos: Vec<SlotEntry> = self
            .list()
            .into_iter()
            .filter(|entry| matches!(entry.slot, Slot::Auto(_)))
            .collect();
        let rank = |state: &SlotState| match state {
            SlotState::Empty => Some((0, 0)),
            SlotState::Damaged { .. } => Some((1, 0)),
            SlotState::Saved(meta) => Some((2, meta.sequence)),
            SlotState::Newer { .. } => None,
        };
        autos
            .iter()
            .filter_map(|entry| rank(&entry.state).map(|r| (r, entry.slot)))
            .min()
            .map(|(_, slot)| slot)
    }

    /// Saves into [`Slots::next_auto`] now, returning the slot used; [`SaveError::ReadOnly`]
    /// when there is no auto slot to use.
    pub fn auto_save(
        &mut self,
        values: &BTreeMap<String, Vec<u8>>,
        info: SaveInfo,
    ) -> Result<Slot, SaveError> {
        let slot = self.next_auto().ok_or(SaveError::ReadOnly)?;
        self.save(slot, values, info)?;
        Ok(slot)
    }

    /// Marks an auto-save to be written by the next [`Slots::flush_pending`], replacing any
    /// mark not yet written. Writes nothing, so a simulation step can call it.
    pub fn mark_auto_save(&mut self, values: BTreeMap<String, Vec<u8>>, info: SaveInfo) {
        self.pending = Some((values, info));
    }

    /// True while a marked auto-save waits to be written.
    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Writes a marked auto-save, if there is one: the host calls this after presenting. A
    /// failed write keeps the mark for the next call.
    pub fn flush_pending(&mut self) -> Option<Result<Slot, SaveError>> {
        let (values, info) = self.pending.take()?;
        let result = self.auto_save(&values, info.clone());
        if result.is_err() {
            self.pending = Some((values, info));
        }
        Some(result)
    }

    /// Deletes a slot: metadata first, so a listed slot always has its data, then the data and
    /// both last good copies.
    pub fn delete(&mut self, slot: Slot) -> Result<(), SaveError> {
        self.check(slot);
        let data = slot_namespace(&self.config.game, slot);
        let meta = meta_namespace(&self.config.game, slot);
        for namespace in [
            meta.clone(),
            last_good_namespace(&meta),
            data.clone(),
            last_good_namespace(&data),
        ] {
            self.backend
                .remove(&namespace)
                .map_err(SaveError::Backend)?;
        }
        Ok(())
    }

    /// The bytes every slot takes ([`Slots::bytes`]) when that is over `budget`, for the game
    /// to report; `None` within it. Saves over budget are still written.
    pub fn over_budget(&mut self, budget: usize) -> Option<usize> {
        let bytes = self.bytes();
        (bytes > budget).then_some(bytes)
    }

    /// The bytes of save text every slot takes, with metadata and last good copies: for
    /// checking a budget (on the web, all slots under 1 MiB, measured first). Unreadable
    /// namespaces count as empty.
    pub fn bytes(&mut self) -> usize {
        let mut total = 0;
        for slot in self.slots() {
            let data = slot_namespace(&self.config.game, slot);
            let meta = meta_namespace(&self.config.game, slot);
            for namespace in [
                last_good_namespace(&data),
                last_good_namespace(&meta),
                data,
                meta,
            ] {
                if let Ok(Some(text)) = self.backend.load(&namespace) {
                    total += text.len();
                }
            }
        }
        total
    }
}

fn read_meta(namespace: &str, text: &str) -> Result<SlotMeta, String> {
    let save = parse_text(text)?;
    if save.namespace != namespace {
        return Err(format!(
            "metadata is for {:?}, not {namespace:?}",
            save.namespace
        ));
    }
    if save.version != META_VERSION {
        return Err(format!("unknown metadata version {}", save.version));
    }
    let values = save.values;
    let bytes = |key: &str| {
        values
            .get(key)
            .cloned()
            .ok_or_else(|| format!("metadata has no {key:?}"))
    };
    let number = |key: &str| -> Result<u64, String> {
        let raw = bytes(key)?;
        std::str::from_utf8(&raw)
            .ok()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| format!("metadata {key:?} is not a number"))
    };
    let version = u32::try_from(number("version")?).map_err(|_| "metadata version too big")?;
    Ok(SlotMeta {
        saved_at_ms: number("saved-at-ms")?,
        playtime_ms: number("playtime-ms")?,
        build: String::from_utf8(bytes("build")?).map_err(|_| "metadata build is not UTF-8")?,
        version,
        sequence: number("sequence")?,
        game: bytes("game")?,
        thumbnail: values.get("thumbnail").cloned(),
    })
}
