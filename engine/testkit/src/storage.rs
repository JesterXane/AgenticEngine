//! Storage stand-ins for save-store tests: an in-memory backend whose contents tests can read
//! and seed, and a backend that fails on demand (blocked storage, a full disk or quota, or a
//! write that fails partway through a save).

use engine_platform::storage::Backend;
use std::collections::BTreeMap;

/// Saves kept in maps. `saves` holds each namespace's text; `set_aside` holds corrupt saves
/// moved out of the way, by their new names; `writes` logs each store and remove in order
/// (`"store <namespace>"`, `"remove <namespace>"`), so tests can check what was written first.
#[derive(Clone, Debug, Default)]
pub struct MemoryBackend {
    pub saves: BTreeMap<String, String>,
    pub set_aside: BTreeMap<String, String>,
    pub writes: Vec<String>,
}

impl MemoryBackend {
    pub fn new() -> Self {
        Self::default()
    }

    /// A backend that already holds `text` for `namespace`.
    pub fn with(namespace: &str, text: &str) -> Self {
        let mut backend = Self::new();
        backend.saves.insert(namespace.into(), text.into());
        backend
    }

    /// The total length of every live save's text, in bytes.
    pub fn bytes(&self) -> usize {
        self.saves.values().map(String::len).sum()
    }
}

impl Backend for MemoryBackend {
    fn load(&mut self, namespace: &str) -> Result<Option<String>, String> {
        Ok(self.saves.get(namespace).cloned())
    }

    fn store(&mut self, namespace: &str, text: &str) -> Result<(), String> {
        self.saves.insert(namespace.into(), text.into());
        self.writes.push(format!("store {namespace}"));
        Ok(())
    }

    fn set_aside(&mut self, namespace: &str) -> Result<String, String> {
        let text = self
            .saves
            .remove(namespace)
            .ok_or_else(|| format!("no save for {namespace}"))?;
        let name = (1..)
            .map(|n| format!("{namespace}.corrupt-{n}.save"))
            .find(|name| !self.set_aside.contains_key(name))
            .unwrap();
        self.set_aside.insert(name.clone(), text);
        Ok(name)
    }

    fn list(&mut self) -> Result<Vec<String>, String> {
        Ok(self.saves.keys().cloned().collect())
    }

    fn remove(&mut self, namespace: &str) -> Result<(), String> {
        self.saves.remove(namespace);
        self.writes.push(format!("remove {namespace}"));
        Ok(())
    }
}

/// A [`MemoryBackend`] whose calls fail where the flags say. `list` fails with `fail_load`
/// and `remove` with `fail_store`. With `stores_left` set, that many stores succeed and every
/// later one fails, like storage filling up partway through a save.
#[derive(Clone, Debug)]
pub struct FailingBackend {
    pub fail_load: bool,
    pub fail_store: bool,
    pub fail_set_aside: bool,
    pub stores_left: Option<u32>,
    pub inner: MemoryBackend,
}

impl FailingBackend {
    /// Every call fails, like blocked storage.
    pub fn everything() -> Self {
        FailingBackend {
            fail_load: true,
            fail_store: true,
            fail_set_aside: true,
            stores_left: None,
            inner: MemoryBackend::new(),
        }
    }

    /// Reads work but writes fail, like full storage.
    pub fn writes() -> Self {
        FailingBackend {
            fail_load: false,
            ..Self::everything()
        }
    }

    /// Everything works for `stores` stores, then every store fails.
    pub fn after_stores(stores: u32) -> Self {
        Self::wrapping(MemoryBackend::new(), stores)
    }

    /// `inner`'s saves, working for `stores` stores, then every store fails.
    pub fn wrapping(inner: MemoryBackend, stores: u32) -> Self {
        FailingBackend {
            fail_load: false,
            fail_store: false,
            fail_set_aside: false,
            stores_left: Some(stores),
            inner,
        }
    }
}

impl Backend for FailingBackend {
    fn load(&mut self, namespace: &str) -> Result<Option<String>, String> {
        if self.fail_load {
            return Err("storage unavailable".into());
        }
        self.inner.load(namespace)
    }

    fn store(&mut self, namespace: &str, text: &str) -> Result<(), String> {
        if self.fail_store || self.stores_left == Some(0) {
            return Err("storage full".into());
        }
        if let Some(left) = &mut self.stores_left {
            *left -= 1;
        }
        self.inner.store(namespace, text)
    }

    fn set_aside(&mut self, namespace: &str) -> Result<String, String> {
        if self.fail_set_aside {
            return Err("cannot rename".into());
        }
        self.inner.set_aside(namespace)
    }

    fn list(&mut self) -> Result<Vec<String>, String> {
        if self.fail_load {
            return Err("storage unavailable".into());
        }
        self.inner.list()
    }

    fn remove(&mut self, namespace: &str) -> Result<(), String> {
        if self.fail_store {
            return Err("storage full".into());
        }
        self.inner.remove(namespace)
    }
}
