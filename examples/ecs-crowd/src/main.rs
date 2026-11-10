//! `cargo run -p ecs-crowd --bin ecs-crowd-window --release`: the crowd in a window.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), String> {
    engine_host::run(ecs_crowd::host::CrowdGame::default())
}
