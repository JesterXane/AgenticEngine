//! Saves.

pub mod base64;
#[cfg(not(target_arch = "wasm32"))]
mod file;
pub mod slots;
mod store;
pub mod text;

#[cfg(not(target_arch = "wasm32"))]
pub use file::FileBackend;
pub use store::{
    Backend, Migration, Opened, SaveError, SaveStore, is_set_aside, last_good_namespace,
};
