//! `cargo run -p ecs-scale --bin ecs-scale-bench --release [-- --only <village|churn|pooled>]`: times
//! each realistic scene at 10K, 100K and 1M, with work on and off, and prints the lines the limits
//! report reads (`DECISIONS.md`, "ECS Phase 7 steps 6, 7 and 9").

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    use ecs_scale::measure::{FRAME_BUDGET_MS, OVERHEAD_BUDGET_MS, time_scene};
    use ecs_scale::{SIZES, Scene};
    let args: Vec<String> = std::env::args().skip(1).collect();
    let only = args
        .iter()
        .position(|a| a == "--only")
        .and_then(|at| args.get(at + 1))
        .cloned();
    println!("scene | size | frame median ms | p99 ms | ecs overhead median ms | p99 ms");
    for scene in Scene::ALL {
        let short = match scene {
            Scene::Village => "village",
            Scene::ParticlesChurn => "churn",
            Scene::ParticlesPooled => "pooled",
        };
        if only.as_deref().is_some_and(|o| o != short) {
            continue;
        }
        for size in SIZES {
            eprintln!("{} at {size}", scene.name());
            println!("{}", time_scene(scene, size).line());
        }
    }
    println!(
        "budgets: a frame {FRAME_BUDGET_MS:.1} ms; the ECS's own share {OVERHEAD_BUDGET_MS} ms"
    );
}
