//! The realistic scenes at a small size (`DECISIONS.md`, "ECS Phase 7 steps 6, 7 and 9").

use ecs_scale::measure::{frame, stats};
use ecs_scale::particles::{self, Form};
use ecs_scale::village::{self, HIDDEN, HOT, Weights, mind_core, tier_counts};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn a_mind_tick_is_the_specs_size() {
    // 1.55 MFLOP: two multiply-adds' worth of FLOPs per weight.
    let flops = 2 * 2 * HOT * HIDDEN;
    assert!((1_540_000..=1_560_000).contains(&flops), "{flops}");
    let weights = Weights {
        w1: vec![0.01; HOT * HIDDEN],
        w2: vec![0.01; HIDDEN * HOT],
    };
    let mut state = [0.5; HOT];
    mind_core(&weights, &mut state);
    assert!(state.iter().all(|s| s.is_finite()));
    assert!(state[0] != 0.5, "the tick changed the state");
}

#[test]
fn the_village_settles_into_the_specs_shares() {
    let (mut world, mut phases) = village::build(2_000, false);
    // The first tier pass is at the first step.
    for _ in 0..2 {
        frame(&mut world, &mut phases);
    }
    let [near, mid, far] = tier_counts(&mut world);
    assert_eq!(near + mid + far, 2_000);
    assert_eq!(near, 100, "5% Near");
    assert_eq!(mid, 400, "20% Mid");
    // Near and Mid minds tick; Far ones only on impulses.
    for _ in 0..60 {
        frame(&mut world, &mut phases);
    }
    let ticked = world
        .resource::<village::VillageStats>()
        .unwrap()
        .mind_ticks;
    // Over a second: Near at 10 Hz and Mid at 1 Hz.
    assert!(ticked >= 100 * 10 + 400, "{ticked}");
}

#[test]
fn churn_keeps_the_count_and_respawns_about_five_percent() {
    let (mut world, mut phases) = particles::build(1_000, Form::Churn, true);
    for _ in 0..40 {
        frame(&mut world, &mut phases);
    }
    assert_eq!(particles::live(&mut world), 1_000);
    let respawned = world.resource::<particles::Graveyard>().unwrap().respawned;
    // About 1/15 a frame on average (lives of 10 to 29 frames), over 40 frames.
    assert!((1_000..=5_000).contains(&respawned), "{respawned}");
}

#[test]
fn pooled_keeps_the_count_without_spawning() {
    let (mut world, mut phases) = particles::build(1_000, Form::Pooled, true);
    let before = world.len();
    for _ in 0..40 {
        frame(&mut world, &mut phases);
    }
    assert_eq!(world.len(), before, "nothing spawned or despawned");
    assert_eq!(particles::live(&mut world), 1_000);
}

#[test]
fn stats_take_the_middle_and_the_tail() {
    let samples: Vec<f64> = (1..=100).map(f64::from).collect();
    let s = stats(&samples);
    assert_eq!(s.median_ms, 51.0);
    assert_eq!(s.p99_ms, 99.0);
}
