//! Window host: a native window or a browser canvas that runs the fixed-step loop and feeds
//! input to a game.

mod app;
pub mod audio;
pub mod audio_load;
#[cfg(not(target_arch = "wasm32"))]
pub mod audio_native;
mod clock;
#[cfg(feature = "debug-view")]
mod debug_keys;
mod display;
mod game;
mod gi_store;
pub mod gpu_choice;
#[cfg(not(target_arch = "wasm32"))]
pub mod hdr_output;
pub mod hidden_input;
pub mod loader;
pub mod mouse_look;
pub mod pack;
#[cfg(not(target_arch = "wasm32"))]
pub mod pack_files;
pub mod quality;
mod runner;
pub mod text_entry;
pub mod translate;
pub mod unsupported;
#[cfg(target_arch = "wasm32")]
pub mod web_fetch;
#[cfg(target_arch = "wasm32")]
mod web_input;
#[cfg(target_arch = "wasm32")]
mod web_storage;
pub mod web_threads;

pub use app::{CANVAS_STYLE, run};
pub use audio::{AudioInfo, AudioSetup};
pub use clock::{HostClock, HostWallClock};
pub use game::{Config, Game, Graphics, GraphicsConfig, HdrSignal};
pub use runner::Runner;
#[cfg(target_arch = "wasm32")]
pub use web_storage::LocalStorageBackend;
