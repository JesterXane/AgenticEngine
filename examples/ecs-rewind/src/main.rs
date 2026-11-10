//! `cargo run -p ecs-rewind --bin ecs-rewind-window --release`: the market in a window.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), String> {
    engine_host::run(ecs_rewind::host::RewindGame::default())
}
