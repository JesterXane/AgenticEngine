//! `cargo run -p ecs-hotreload --bin ecs-hotreload-window --release`: the scene in a window. Build the
//! libraries first with `cargo xtask hotreload-libs`.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), String> {
    engine_host::run(ecs_hotreload::host::HotGame::from_args())
}
