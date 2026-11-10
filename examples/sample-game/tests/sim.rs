//! The sample game's rules, step by step.

use engine_platform::input::{ActionMap, InputEvent, InputFrame, Key};
use sample_game::{Action, PLAYER_SIZE, RUN_SPEED, STEP, Sc, Sim, Sound, TILE};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Steps `sim` once with these key events applied first.
fn step(sim: &mut Sim, map: &mut ActionMap<Action>, events: &[InputEvent]) {
    for &event in events {
        map.handle(event);
    }
    let frame: InputFrame<Action> = map.take_step();
    sim.step(&frame);
}

fn idle(sim: &mut Sim, map: &mut ActionMap<Action>, steps: usize) {
    for _ in 0..steps {
        step(sim, map, &[]);
    }
}

fn down(key: Key) -> InputEvent {
    InputEvent::KeyDown { key, repeat: false }
}

fn up(key: Key) -> InputEvent {
    InputEvent::KeyUp { key }
}

fn setup() -> (Sim, ActionMap<Action>) {
    let mut sim = Sim::new();
    let mut map = Sim::bindings();
    idle(&mut sim, &mut map, 30);
    sim.drain_sounds();
    (sim, map)
}

#[test]
fn the_player_starts_in_play_standing_on_the_floor() {
    let (mut sim, _) = setup();
    assert_eq!(sim.top_scene(), Some(Sc::Play));
    let p = sim.player();
    assert!(p.on_ground);
    assert_eq!(
        p.pos.1 + PLAYER_SIZE.1,
        11.0 * TILE,
        "feet on the floor's top"
    );
    assert_eq!(sim.lives(), 3);
}

#[test]
fn holding_right_runs_at_run_speed() {
    let (mut sim, mut map) = setup();
    let x0 = sim.player().pos.0;
    step(&mut sim, &mut map, &[down(Key::ArrowRight)]);
    idle(&mut sim, &mut map, 9);
    let moved = sim.player().pos.0 - x0;
    assert!((moved - 10.0 * RUN_SPEED * STEP).abs() < 1e-9, "{moved}");
}

#[test]
fn jumping_needs_the_ground_and_makes_a_sound() {
    let (mut sim, mut map) = setup();
    step(&mut sim, &mut map, &[down(Key::Space)]);
    assert!(sim.player().vel.1 < 0.0);
    assert!(!sim.player().on_ground);
    assert_eq!(sim.drain_sounds(), [Sound::Jump]);
    step(&mut sim, &mut map, &[up(Key::Space)]);
    step(&mut sim, &mut map, &[down(Key::Space)]);
    assert_eq!(sim.drain_sounds(), [], "no jumping in the air");
}

#[test]
fn touching_a_spark_collects_it() {
    let (mut sim, mut map) = setup();
    let (spark, spark_pos) = sim.sparks()[0];
    sim.set_player_pos(spark_pos);
    step(&mut sim, &mut map, &[]);
    assert_eq!(sim.score(), 1);
    assert!(!sim.contains(spark));
    assert_eq!(sim.drain_sounds(), [Sound::Spark]);
}

#[test]
fn touching_an_enemy_costs_a_life_with_a_hit_stop_then_a_moment_of_safety() {
    let (mut sim, mut map) = setup();
    let enemy = sim.enemies()[0].1;
    sim.set_player_pos(enemy);
    step(&mut sim, &mut map, &[]);
    assert_eq!(sim.lives(), 2);
    assert!(sim.in_hit_stop());
    assert_eq!(sim.drain_sounds(), [Sound::Hit]);
    let enemy = sim.enemies()[0].1;
    sim.set_player_pos(enemy);
    step(&mut sim, &mut map, &[]);
    assert_eq!(sim.lives(), 2, "safe right after a hit");
}

#[test]
fn the_last_life_lost_ends_the_game() {
    let (mut sim, mut map) = setup();
    sim.set_lives(1);
    let enemy = sim.enemies()[0].1;
    sim.set_player_pos(enemy);
    step(&mut sim, &mut map, &[]);
    assert_eq!(sim.top_scene(), Some(Sc::Over));
    assert_eq!(sim.drain_sounds(), [Sound::Hit, Sound::Over]);
}

#[test]
fn pause_freezes_play_and_unpausing_doesnt_pause_again() {
    let (mut sim, mut map) = setup();
    step(
        &mut sim,
        &mut map,
        &[down(Key::ArrowRight), down(Key::Escape)],
    );
    assert_eq!(sim.top_scene(), Some(Sc::Paused));
    let x = sim.player().pos.0;
    step(&mut sim, &mut map, &[up(Key::Escape)]);
    idle(&mut sim, &mut map, 10);
    assert_eq!(sim.player().pos.0, x, "frozen while paused");
    step(&mut sim, &mut map, &[down(Key::Escape)]);
    assert_eq!(
        sim.top_scene(),
        Some(Sc::Play),
        "the unpause press isn't also a pause"
    );
    assert!(
        sim.player().pos.0 > x,
        "and play ran in the same step"
    );
    assert_eq!(sim.drain_sounds(), [Sound::Pause, Sound::Unpause]);
}

#[test]
fn reaching_the_exit_wins() {
    let (mut sim, mut map) = setup();
    let exit = sim.level().exit();
    sim.set_player_pos(exit);
    step(&mut sim, &mut map, &[]);
    assert_eq!(sim.top_scene(), Some(Sc::Win));
    assert_eq!(sim.drain_sounds(), [Sound::Win]);
    let x = sim.player().pos.0;
    idle(&mut sim, &mut map, 5);
    assert_eq!(sim.player().pos.0, x, "play has stopped");
}

#[test]
fn the_camera_follows_the_player() {
    let (mut sim, mut map) = setup();
    let start = sim.camera().position().0;
    step(&mut sim, &mut map, &[down(Key::ArrowRight)]);
    idle(&mut sim, &mut map, 120);
    assert!(sim.camera().position().0 > start);
}

#[test]
fn every_scene_s_systems_build_and_the_plan_lists_them() {
    // Building the sim builds every scene's phases, which checks their access; the plan lists them.
    let plan = Sim::new().plan();
    assert!(plan.contains("play:\n"), "{plan}");
    assert!(plan.contains("\"collect\""), "{plan}");
    assert!(plan.contains("paused:\n"), "{plan}");
}
