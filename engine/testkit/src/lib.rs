//! Test stand-ins and harnesses for engine and game tests.

#[cfg(not(target_arch = "wasm32"))]
pub mod asset;
pub mod audio;
pub mod clock;
pub mod gi_files;
pub mod gi_heights;
pub mod gi_layers;
pub mod gi_reference;
pub mod gi_scenes;
pub mod gi_sprites;
pub mod input;
pub mod pixels;
pub mod render;
pub mod replay;
pub mod storage;
