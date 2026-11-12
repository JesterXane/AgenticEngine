//! `cargo run -p minds-village --bin minds-village-window --release`: the showcase in a window.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), String> {
    engine_host::run(minds_village::host::VillageGame::default())
}
