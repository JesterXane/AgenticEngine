//! The automatic GI level a machine settled on (`DECISIONS.md`, "GI follows the machine"), kept per GPU
//! so the short first-run measurement happens once. A store that fails only means measuring again.

use engine_platform::storage::Backend;

/// The key for this GPU: another GPU measures again.
pub fn namespace(device: &str) -> String {
    let name: String = device
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    format!("gi-level-{name}")
}

/// The stored level, if there's a readable one.
pub fn load(backend: &mut impl Backend, device: &str) -> Option<usize> {
    backend
        .load(&namespace(device))
        .ok()
        .flatten()
        .and_then(|text| text.trim().parse().ok())
}

/// Stores a level, for the next run.
pub fn store(backend: &mut impl Backend, device: &str, level: usize) {
    let _ = backend.store(&namespace(device), &level.to_string());
}

/// Where this machine keeps engine settings natively, if it says.
#[cfg(not(target_arch = "wasm32"))]
pub fn native_dir() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::Path::new(&home).join(".local/share"))
        })?;
    Some(base.join("AgenticEngine"))
}

// Native only: it saves through the file backend, which the web build doesn't have.
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use engine_platform::storage::FileBackend;

    #[test]
    fn a_level_comes_back_for_its_own_gpu_only() {
        let dir = std::env::temp_dir().join(format!("gi-store-{}", std::process::id()));
        let mut backend = FileBackend::new(&dir);
        assert_eq!(load(&mut backend, "Some GPU"), None);
        store(&mut backend, "Some GPU", 5);
        assert_eq!(load(&mut backend, "Some GPU"), Some(5));
        assert_eq!(load(&mut backend, "Another GPU"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_name_becomes_a_safe_key() {
        assert_eq!(namespace("Intel(R) Arc(TM)"), "gi-level-intel-r--arc-tm-");
    }

    #[test]
    fn an_unreadable_level_measures_again() {
        let dir = std::env::temp_dir().join(format!("gi-store-bad-{}", std::process::id()));
        let mut backend = FileBackend::new(&dir);
        backend.store(&namespace("GPU"), "not a level").unwrap();
        assert_eq!(load(&mut backend, "GPU"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
