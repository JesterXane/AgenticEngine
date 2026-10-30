//! Window host: a native window or a browser canvas that runs the fixed-step loop and feeds
//! input to a game.

mod app;
mod clock;
mod game;
mod runner;
pub mod translate;
#[cfg(target_arch = "wasm32")]
mod web_storage;

pub use app::run;
pub use clock::HostClock;
pub use game::{Config, Game};
pub use runner::Runner;
#[cfg(target_arch = "wasm32")]
pub use web_storage::LocalStorageBackend;
