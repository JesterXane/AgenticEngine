//! Saves.

pub mod base64;
#[cfg(not(target_arch = "wasm32"))]
mod file;
mod store;
pub mod text;

#[cfg(not(target_arch = "wasm32"))]
pub use file::FileBackend;
pub use store::{Backend, Migration, Opened, SaveError, SaveStore};
