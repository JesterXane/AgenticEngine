//! `cargo run -p ecs-scale --bin ecs-scale-window --release -- [village|churn|pooled] [size]`: one scene
//! in a window.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let scene = match args.first().map(String::as_str) {
        Some("churn") => ecs_scale::Scene::ParticlesChurn,
        Some("pooled") => ecs_scale::Scene::ParticlesPooled,
        _ => ecs_scale::Scene::Village,
    };
    let size = args.get(1).and_then(|n| n.parse().ok()).unwrap_or(100_000);
    engine_host::run(ecs_scale::host::ScaleGame::new(ecs_scale::show::Show::new(
        scene, size,
    )))
}
