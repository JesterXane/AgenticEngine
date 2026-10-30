//! Storage stand-ins for save-store tests: an in-memory backend whose contents tests can read
//! and seed, and a backend that fails on demand (blocked storage, a full disk or quota).

use engine_platform::storage::Backend;
use std::collections::BTreeMap;

/// Saves kept in maps. `saves` holds each namespace's text; `set_aside` holds corrupt saves
/// moved out of the way, by their new names.
#[derive(Clone, Debug, Default)]
pub struct MemoryBackend {
    pub saves: BTreeMap<String, String>,
    pub set_aside: BTreeMap<String, String>,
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
}

impl Backend for MemoryBackend {
    fn load(&mut self, namespace: &str) -> Result<Option<String>, String> {
        Ok(self.saves.get(namespace).cloned())
    }

    fn store(&mut self, namespace: &str, text: &str) -> Result<(), String> {
        self.saves.insert(namespace.into(), text.into());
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
}

/// A [`MemoryBackend`] whose calls fail where the flags say.
#[derive(Clone, Debug)]
pub struct FailingBackend {
    pub fail_load: bool,
    pub fail_store: bool,
    pub fail_set_aside: bool,
    pub inner: MemoryBackend,
}

impl FailingBackend {
    /// Every call fails, like blocked storage.
    pub fn everything() -> Self {
        FailingBackend {
            fail_load: true,
            fail_store: true,
            fail_set_aside: true,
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
}

impl Backend for FailingBackend {
    fn load(&mut self, namespace: &str) -> Result<Option<String>, String> {
        if self.fail_load {
            return Err("storage unavailable".into());
        }
        self.inner.load(namespace)
    }

    fn store(&mut self, namespace: &str, text: &str) -> Result<(), String> {
        if self.fail_store {
            return Err("storage full".into());
        }
        self.inner.store(namespace, text)
    }

    fn set_aside(&mut self, namespace: &str) -> Result<String, String> {
        if self.fail_set_aside {
            return Err("cannot rename".into());
        }
        self.inner.set_aside(namespace)
    }
}
