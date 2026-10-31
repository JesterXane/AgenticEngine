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
    sim.state.sounds.drain();
    (sim, map)
}

#[test]
fn the_player_starts_in_play_standing_on_the_floor() {
    let (sim, _) = setup();
    assert_eq!(sim.state.scenes.top(), Some(&Sc::Play));
    let p = sim.state.player();
    assert!(p.on_ground);
    assert_eq!(
        p.pos.1 + PLAYER_SIZE.1,
        11.0 * TILE,
        "feet on the floor's top"
    );
    assert_eq!(sim.state.lives, 3);
}

#[test]
fn holding_right_runs_at_run_speed() {
    let (mut sim, mut map) = setup();
    let x0 = sim.state.player().pos.0;
    step(&mut sim, &mut map, &[down(Key::ArrowRight)]);
    idle(&mut sim, &mut map, 9);
    let moved = sim.state.player().pos.0 - x0;
    assert!((moved - 10.0 * RUN_SPEED * STEP).abs() < 1e-9, "{moved}");
}

#[test]
fn jumping_needs_the_ground_and_makes_a_sound() {
    let (mut sim, mut map) = setup();
    step(&mut sim, &mut map, &[down(Key::Space)]);
    assert!(sim.state.player().vel.1 < 0.0);
    assert!(!sim.state.player().on_ground);
    assert_eq!(sim.state.sounds.drain(), [Sound::Jump]);
    step(&mut sim, &mut map, &[up(Key::Space)]);
    step(&mut sim, &mut map, &[down(Key::Space)]);
    assert_eq!(sim.state.sounds.drain(), [], "no jumping in the air");
}

#[test]
fn touching_a_spark_collects_it() {
    let (mut sim, mut map) = setup();
    let (spark, spark_pos) = sim.state.sparks()[0];
    sim.state.player_mut().pos = spark_pos;
    step(&mut sim, &mut map, &[]);
    assert_eq!(sim.state.score, 1);
    assert!(!sim.state.world.contains(spark));
    assert_eq!(sim.state.sounds.drain(), [Sound::Spark]);
}

#[test]
fn touching_an_enemy_costs_a_life_with_a_hit_stop_then_a_moment_of_safety() {
    let (mut sim, mut map) = setup();
    let enemy = sim.state.enemies()[0].1;
    sim.state.player_mut().pos = enemy;
    step(&mut sim, &mut map, &[]);
    assert_eq!(sim.state.lives, 2);
    assert!(sim.state.clock.in_hit_stop());
    assert_eq!(sim.state.sounds.drain(), [Sound::Hit]);
    let enemy = sim.state.enemies()[0].1;
    sim.state.player_mut().pos = enemy;
    step(&mut sim, &mut map, &[]);
    assert_eq!(sim.state.lives, 2, "safe right after a hit");
}

#[test]
fn the_last_life_lost_ends_the_game() {
    let (mut sim, mut map) = setup();
    sim.state.lives = 1;
    let enemy = sim.state.enemies()[0].1;
    sim.state.player_mut().pos = enemy;
    step(&mut sim, &mut map, &[]);
    assert_eq!(sim.state.scenes.top(), Some(&Sc::Over));
    assert_eq!(sim.state.sounds.drain(), [Sound::Hit, Sound::Over]);
}

#[test]
fn pause_freezes_play_and_unpausing_doesnt_pause_again() {
    let (mut sim, mut map) = setup();
    step(
        &mut sim,
        &mut map,
        &[down(Key::ArrowRight), down(Key::Escape)],
    );
    assert_eq!(sim.state.scenes.top(), Some(&Sc::Paused));
    let x = sim.state.player().pos.0;
    step(&mut sim, &mut map, &[up(Key::Escape)]);
    idle(&mut sim, &mut map, 10);
    assert_eq!(sim.state.player().pos.0, x, "frozen while paused");
    step(&mut sim, &mut map, &[down(Key::Escape)]);
    assert_eq!(
        sim.state.scenes.top(),
        Some(&Sc::Play),
        "the unpause press isn't also a pause"
    );
    assert!(
        sim.state.player().pos.0 > x,
        "and play ran in the same step"
    );
    assert_eq!(sim.state.sounds.drain(), [Sound::Pause, Sound::Unpause]);
}

#[test]
fn reaching_the_exit_wins() {
    let (mut sim, mut map) = setup();
    let exit = sim.state.level.exit();
    sim.state.player_mut().pos = exit;
    step(&mut sim, &mut map, &[]);
    assert_eq!(sim.state.scenes.top(), Some(&Sc::Win));
    assert_eq!(sim.state.sounds.drain(), [Sound::Win]);
    let x = sim.state.player().pos.0;
    idle(&mut sim, &mut map, 5);
    assert_eq!(sim.state.player().pos.0, x, "play has stopped");
}

#[test]
fn the_camera_follows_the_player() {
    let (mut sim, mut map) = setup();
    let start = sim.state.camera.position().0;
    step(&mut sim, &mut map, &[down(Key::ArrowRight)]);
    idle(&mut sim, &mut map, 120);
    assert!(sim.state.camera.position().0 > start);
}

#[test]
fn the_schedules_declarations_check_out() {
    // Building the sim builds and checks every scene's schedule; the plan lists them.
    let plan = Sim::new().plan();
    assert!(plan.contains("play:\n"), "{plan}");
    assert!(plan.contains("receives collects"), "{plan}");
}
