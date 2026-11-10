//! The swarm in a window: `cargo run -p ecs-swarm --bin ecs-swarm-window --release`. Space pauses it.

fn main() {
    if let Err(error) = engine_host::run(ecs_swarm::host::SwarmGame::default()) {
        eprintln!("ecs-swarm: {error}");
        std::process::exit(1);
    }
}
