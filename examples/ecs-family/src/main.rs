//! `cargo run -p ecs-family --bin ecs-family-window --release`: the village in a window.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), String> {
    engine_host::run(ecs_family::host::FamilyGame::default())
}
