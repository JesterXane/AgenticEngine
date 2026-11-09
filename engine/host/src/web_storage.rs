//! Saves in the browser's localStorage: one key per game, `agentic-save:<namespace>`, holding
//! the same save text as a native file. Corrupt saves move to
//! `agentic-save:<namespace>.corrupt-<n>` (`DECISIONS.md`, "Window host").
//!
//! localStorage can be missing or blocked (for example by privacy settings) and throws when
//! full; every call reports those as errors, so the save store degrades instead of crashing.

use engine_platform::storage::Backend;
use wasm_bindgen::JsValue;

const PREFIX: &str = "agentic-save:";

#[derive(Debug, Default)]
pub struct LocalStorageBackend {}

impl LocalStorageBackend {
    pub fn new() -> Self {
        LocalStorageBackend {}
    }
}

fn key(namespace: &str) -> String {
    format!("{PREFIX}{namespace}")
}

fn describe(what: &str, error: JsValue) -> String {
    let detail = js_sys::Reflect::get(&error, &"message".into())
        .ok()
        .and_then(|m| m.as_string())
        .or_else(|| error.as_string())
        .unwrap_or_else(|| format!("{error:?}"));
    format!("localStorage {what}: {detail}")
}

/// The page's localStorage, looked up on each call: reading `window.localStorage` itself can
/// throw when storage is blocked.
fn storage() -> Result<web_sys::Storage, String> {
    let window = web_sys::window().ok_or("localStorage unavailable: no window")?;
    window
        .local_storage()
        .map_err(|e| describe("unavailable", e))?
        .ok_or_else(|| "localStorage unavailable".to_string())
}

impl Backend for LocalStorageBackend {
    fn load(&mut self, namespace: &str) -> Result<Option<String>, String> {
        storage()?
            .get_item(&key(namespace))
            .map_err(|e| describe("read failed", e))
    }

    fn store(&mut self, namespace: &str, text: &str) -> Result<(), String> {
        storage()?
            .set_item(&key(namespace), text)
            .map_err(|e| describe("write failed", e))
    }

    fn set_aside(&mut self, namespace: &str) -> Result<String, String> {
        let storage = storage()?;
        let from = key(namespace);
        let text = storage
            .get_item(&from)
            .map_err(|e| describe("read failed", e))?
            .ok_or_else(|| format!("nothing saved under {from}"))?;
        let mut n = 1u32;
        let name = loop {
            let name = format!("{from}.corrupt-{n}");
            let taken = storage
                .get_item(&name)
                .map_err(|e| describe("read failed", e))?
                .is_some();
            if !taken {
                break name;
            }
            n += 1;
        };
        storage
            .set_item(&name, &text)
            .map_err(|e| describe("write failed", e))?;
        storage
            .remove_item(&from)
            .map_err(|e| describe("remove failed", e))?;
        Ok(name)
    }

    fn list(&mut self) -> Result<Vec<String>, String> {
        let storage = storage()?;
        let count = storage.length().map_err(|e| describe("read failed", e))?;
        let mut names = Vec::new();
        for i in 0..count {
            let Some(key) = storage.key(i).map_err(|e| describe("read failed", e))? else {
                continue;
            };
            if let Some(namespace) = key.strip_prefix(PREFIX)
                && !engine_platform::storage::is_set_aside(namespace)
            {
                names.push(namespace.to_string());
            }
        }
        names.sort();
        Ok(names)
    }

    fn remove(&mut self, namespace: &str) -> Result<(), String> {
        storage()?
            .remove_item(&key(namespace))
            .map_err(|e| describe("remove failed", e))
    }
}
