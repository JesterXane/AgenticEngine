//! ECS Phase 6's parity test (`DECISIONS.md`, "ECS Phase 6, the engine port"): the ported game,
//! from the same scripted playthrough, reaches what the old fat-struct world reached at every step,
//! within 1e-6 (the recording's printed precision). The old world's run was recorded once at commit
//! 797425d, the last where it builds, into `fixtures/old-world-trace.txt`.

mod common;

use common::frames;
use sample_game::Sim;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const OLD: &str = include_str!("fixtures/old-world-trace.txt");
const TOLERANCE: f64 = 1e-6;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= TOLERANCE
}

#[test]
fn the_ecs_game_matches_the_old_worlds_recording_at_every_step() {
    let mut sim = Sim::new();
    let frames = frames();
    let old: Vec<&str> = OLD.lines().filter(|l| !l.starts_with('#')).collect();
    assert_eq!(old.len(), frames.len(), "one recorded line a step");
    for (frame, line) in frames.iter().zip(&old) {
        sim.step(frame);
        let f: Vec<&str> = line.split_whitespace().collect();
        let step = f[0];
        let p = sim.player();
        let scene = sim
            .top_scene()
            .map_or("none".to_owned(), |sc| format!("{sc:?}"));
        assert_eq!(scene, f[1], "step {step}: scene");
        let want = |i: usize| f[i].parse::<f64>().unwrap();
        for (got, i, what) in [
            (p.pos.0, 2, "x"),
            (p.pos.1, 3, "y"),
            (p.vel.0, 4, "vx"),
            (p.vel.1, 5, "vy"),
        ] {
            assert!(
                close(got, want(i)),
                "step {step}: player {what} {got} against {}",
                f[i]
            );
        }
        assert_eq!(p.on_ground.to_string(), f[6], "step {step}: on the ground");
        assert_eq!(sim.score().to_string(), f[7], "step {step}: score");
        assert_eq!(sim.lives().to_string(), f[8], "step {step}: lives");
        assert_eq!(
            sim.sparks().len().to_string(),
            f[9],
            "step {step}: sparks left"
        );
        let enemies: Vec<f64> = sim.enemies().iter().map(|(_, at)| at.0).collect();
        let old_enemies: Vec<f64> = f[10].split(';').map(|x| x.parse().unwrap()).collect();
        assert_eq!(enemies.len(), old_enemies.len(), "step {step}: enemies");
        for (got, want) in enemies.iter().zip(&old_enemies) {
            assert!(
                close(*got, *want),
                "step {step}: an enemy at {got} against {want}"
            );
        }
    }
}
