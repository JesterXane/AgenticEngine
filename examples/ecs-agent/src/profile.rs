//! `cargo run -p ecs-agent --bin ecs-agent-profile --release`: times each part of the agent requests
//! that touch the whole world, on the showcase's market at tick 180 (`DECISIONS.md`, "ECS Phase 4 gate
//! miss"). Each line is a median of 7 runs, in milliseconds.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    use ecs_agent::AgentScene;
    use engine_ecs::json::parse;
    use engine_ecs::snapshot::{SnapshotConfig, Snapshots};
    use std::time::Instant;

    let mut scene = AgentScene::new();
    while scene.tick() < 180 {
        scene.advance();
    }
    let world = scene.market().world();
    let edits = parse(&ecs_agent::sim::edits()).unwrap();
    let time = |label: &str, run: &mut dyn FnMut()| {
        let mut runs: Vec<f64> = (0..7)
            .map(|_| {
                let began = Instant::now();
                run();
                began.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        runs.sort_by(f64::total_cmp);
        println!("{label}: {:.2} ms", runs[3]);
    };
    println!("entities: {}", world.len());
    time("snapshot base (capture)", &mut || {
        let mut s = Snapshots::new(SnapshotConfig::default());
        s.take(world);
    });
    let mut base = Snapshots::new(SnapshotConfig::default());
    base.take(world);
    time(
        "restore into a fresh world (write save + load)",
        &mut || {
            let mut fresh = ecs_rewind::sim::fresh_world();
            base.restore(0, &mut fresh).unwrap();
        },
    );
    time("save (bytes)", &mut || {
        let _ = world.save().unwrap();
    });
    let mut two = Snapshots::new(SnapshotConfig::default());
    two.take(world);
    two.take(world);
    time("diff of base and an empty delta", &mut || {
        let _ = two.diff(0, 1, world).unwrap();
    });
    time("tx.preview (whole)", &mut || {
        let _ = world.preview_edits(&edits).unwrap();
    });
    let everyone: Vec<_> = (0..2000u64)
        .map(engine_ecs::entity::Entity::from_bits)
        .collect();
    time("rows_json, 2000 walkers, one call", &mut || {
        let _ = world
            .rows_json(&everyone, &["Purse.coins".to_owned()])
            .unwrap();
    });
    time("rows_json, 2000 walkers, one call each", &mut || {
        for e in &everyone {
            let _ = world.rows_json(&[*e], &["Purse.coins".to_owned()]).unwrap();
        }
    });
    time("query Purse (DSL parse + entities)", &mut || {
        let q = engine_ecs::dsl::DslQuery::parse(world, "Purse").unwrap();
        let _ = q.entities(world);
    });
}
