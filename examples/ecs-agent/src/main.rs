//! `cargo run -p ecs-agent --bin ecs-agent-window --release`: the scene in a window, with the MCP
//! server on 127.0.0.1 for a real agent.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), String> {
    engine_host::run(ecs_agent::host::AgentGame::with_server())
}
