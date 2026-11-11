//! Living Minds Phase 0 step 4: the feelings part. Drives, moods and traits as three components,
//! closed-form fading, an NPC spawned from its class, and the `settle_feelings` system.

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::data::{FeelingsSchema, Personalities};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy};
use engine_minds::feelings::{
    Drives, GameTime, Moods, SettledAt, Traits, fade, fade_between, newborn, settle_feelings,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Six game hours.
const FED_HALF_LIFE: f64 = 21_600.0;
/// Ten game minutes.
const IRRITATED_HALF_LIFE: f64 = 600.0;

const FEELINGS: &str = r#"{
    "drives": [
        { "name": "fed", "half_life_seconds": 21600 },
        { "name": "safe", "rate_per_second": 0 }
    ],
    "moods": [
        { "name": "irritated", "half_life_seconds": 600 }
    ],
    "traits": ["patient", "fussy"]
}"#;

const PERSONALITIES: &str = r#"{
    "classes": [
        {
            "name": "diner",
            "traits": { "patient": [0.2, 0.9], "fussy": [0.0, 0.5] },
            "drives": { "fed": [0.1, 0.4], "safe": [1, 1] }
        },
        {
            "name": "elder",
            "traits": { "patient": [0.8, 0.8], "fussy": [0.25, 0.25] },
            "drives": { "fed": [0.5, 0.5], "safe": [1, 1] }
        }
    ]
}"#;

fn schema() -> FeelingsSchema {
    FeelingsSchema::parse(FEELINGS).unwrap()
}

fn personalities() -> Personalities {
    Personalities::parse(PERSONALITIES, &schema()).unwrap()
}

fn entropy(seed: u64) -> Entropy {
    Entropy::new(FixedEntropy::new(seed), EntropySettings::default()).unwrap()
}

fn close(a: f32, b: f32, within: f32) -> bool {
    (a - b).abs() <= within
}

/// A world with the feelings part's resources and its system, at game time 0.
fn feelings_world() -> (World, Schedule) {
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(schema());
    let mut schedule = Schedule::new();
    schedule.add(settle_feelings.in_set(Part::Feelings.set_name()));
    schedule.build(&mut world).unwrap();
    (world, schedule)
}

fn set_time(world: &mut World, seconds: f64) {
    world.resource_mut::<GameTime>().unwrap().seconds = seconds;
}

/// An NPC fully fed and safe, fully irritated, settled at game time 0.
fn spawn_full(world: &mut World) -> Entity {
    let mut drives = Drives::default();
    drives.set(0, 1.0);
    drives.set(1, 1.0);
    let mut moods = Moods::default();
    moods.set(0, 1.0);
    world.spawn((drives, moods, Traits::default(), SettledAt(0.0)))
}

fn fed(world: &World, npc: Entity) -> f32 {
    world.get::<Drives>(npc).unwrap().get(0)
}

fn irritated(world: &World, npc: Entity) -> f32 {
    world.get::<Moods>(npc).unwrap().get(0)
}

// --- fading, as plain functions ---

#[test]
fn a_value_halves_in_one_half_life() {
    let rate = std::f64::consts::LN_2 / FED_HALF_LIFE;
    assert!(close(fade(1.0, rate, FED_HALF_LIFE), 0.5, 1e-6));
    assert!(close(fade(0.8, rate, 2.0 * FED_HALF_LIFE), 0.2, 1e-6));
}

#[test]
fn a_rate_of_zero_never_fades() {
    assert_eq!(fade(0.7, 0.0, 1.0e9), 0.7);
}

#[test]
fn no_time_passing_changes_nothing() {
    assert_eq!(fade(0.7, 0.01, 0.0), 0.7);
}

/// A clock that went backwards is no reason to grow a value.
#[test]
fn time_running_backwards_changes_nothing() {
    assert_eq!(fade(0.7, 0.01, -60.0), 0.7);
}

/// Gate 0's check: closed-form decay matches stepped decay. One step across an hour lands where
/// 3,600 one-second steps and 216,000 sixtieth-second steps do, to within a thousandth.
#[test]
fn closed_form_fading_matches_stepped_fading() {
    let rate = std::f64::consts::LN_2 / IRRITATED_HALF_LIFE;
    let in_one_step = fade(1.0, rate, 3_600.0);

    let mut by_seconds = 1.0;
    for _ in 0..3_600 {
        by_seconds = fade(by_seconds, rate, 1.0);
    }
    let mut by_frames = 1.0;
    for _ in 0..216_000 {
        by_frames = fade(by_frames, rate, 1.0 / 60.0);
    }

    assert!(
        close(in_one_step, by_seconds, 1e-3),
        "{in_one_step} {by_seconds}"
    );
    assert!(
        close(in_one_step, by_frames, 1e-3),
        "{in_one_step} {by_frames}"
    );
    // An hour is six half-lives: 1/64.
    assert!(close(in_one_step, 1.0 / 64.0, 1e-6), "{in_one_step}");
}

// --- the three components ---

/// The spec's 128 bytes: 8 drives, 8 moods and 16 traits as `f32`, plus the settle time.
#[test]
fn the_components_are_the_specs_sizes() {
    assert_eq!(size_of::<Drives>(), 32);
    assert_eq!(size_of::<Moods>(), 32);
    assert_eq!(size_of::<Traits>(), 64);
    assert_eq!(size_of::<SettledAt>(), 8);
}

#[test]
fn feelings_start_at_zero() {
    assert_eq!(Drives::default().values(), &[0.0; 8]);
    assert_eq!(Moods::default().values(), &[0.0; 8]);
    assert_eq!(Traits::default().values(), &[0.0; 16]);
}

#[test]
fn a_feeling_stays_between_zero_and_one() {
    let mut drives = Drives::default();
    drives.set(0, 1.7);
    assert_eq!(drives.get(0), 1.0);
    drives.add(0, -3.0);
    assert_eq!(drives.get(0), 0.0);
    drives.add(0, 0.25);
    drives.add(0, 0.5);
    assert_eq!(drives.get(0), 0.75);

    let mut moods = Moods::default();
    moods.add(3, 0.6);
    moods.add(3, 0.6);
    assert_eq!(moods.get(3), 1.0);
    moods.set(3, -0.2);
    assert_eq!(moods.get(3), 0.0);

    let mut traits = Traits::default();
    traits.set(15, 2.0);
    assert_eq!(traits.get(15), 1.0);
}

/// A value that isn't a number becomes 0 rather than spreading through every later sum.
#[test]
fn a_feeling_set_to_nan_becomes_zero() {
    let mut moods = Moods::default();
    moods.set(0, f32::NAN);
    assert_eq!(moods.get(0), 0.0);
    moods.set(0, 0.5);
    moods.add(0, f32::NAN);
    assert_eq!(moods.get(0), 0.0);
}

// --- an NPC spawned from its class ---

#[test]
fn a_newborn_draws_its_traits_and_drives_from_its_class() {
    let personalities = personalities();
    let diner = personalities.class("diner").unwrap();
    let mut entropy = entropy(1);
    for _ in 0..200 {
        let (_, traits, drives, moods, settled) = newborn(diner, &mut entropy, 42.0);
        assert!((0.2..=0.9).contains(&traits.get(0)), "{}", traits.get(0));
        assert!((0.0..=0.5).contains(&traits.get(1)), "{}", traits.get(1));
        assert!((0.1..=0.4).contains(&drives.get(0)), "{}", drives.get(0));
        assert_eq!(drives.get(1), 1.0);
        assert_eq!(moods.values(), &[0.0; 8], "no mood is felt yet");
        assert_eq!(settled, SettledAt(42.0));
        // Slots the game didn't name stay at zero.
        assert_eq!(traits.values()[2..], [0.0; 14]);
        assert_eq!(drives.values()[2..], [0.0; 6]);
    }
}

#[test]
fn a_range_of_one_value_gives_exactly_that_value() {
    let personalities = personalities();
    let elder = personalities.class("elder").unwrap();
    let mut entropy = entropy(1);
    let (_, traits, drives, _, _) = newborn(elder, &mut entropy, 0.0);
    assert_eq!(traits.get(0), 0.8);
    assert_eq!(traits.get(1), 0.25);
    assert_eq!(drives.get(0), 0.5);
}

#[test]
fn two_newborns_of_one_class_differ() {
    let personalities = personalities();
    let diner = personalities.class("diner").unwrap();
    let mut entropy = entropy(1);
    let (stream_a, traits_a, ..) = newborn(diner, &mut entropy, 0.0);
    let (stream_b, traits_b, ..) = newborn(diner, &mut entropy, 0.0);
    assert_ne!(stream_a.number(), stream_b.number());
    assert_ne!(traits_a, traits_b);
}

#[test]
fn the_same_fixed_entropy_gives_the_same_newborn() {
    let personalities = personalities();
    let diner = personalities.class("diner").unwrap();
    let (mut a, mut b) = (entropy(9), entropy(9));
    assert_eq!(newborn(diner, &mut a, 0.0), newborn(diner, &mut b, 0.0));
}

/// The stream a newborn carries has moved past what its traits and drives drew, so its next draw
/// isn't one of those again: one word for each of the 2 traits and 2 drives.
#[test]
fn a_newborns_stream_carries_on_after_its_own_draws() {
    let personalities = personalities();
    let diner = personalities.class("diner").unwrap();
    let mut entropy = entropy(1);
    let (stream, ..) = newborn(diner, &mut entropy, 0.0);
    assert_eq!(stream.position(), 4);
}

// --- the settle system ---

/// How close a settled value is to the closed form: each value fades in whole periods of its
/// own, a period changing it by a hundred-thousandth, so it is at most one period behind.
const SETTLED: f32 = 2e-5;

#[test]
fn settling_fades_each_drive_and_mood_at_its_own_rate() {
    let (mut world, mut schedule) = feelings_world();
    let npc = spawn_full(&mut world);

    set_time(&mut world, IRRITATED_HALF_LIFE);
    schedule.run(&mut world);

    assert!(close(irritated(&world, npc), 0.5, SETTLED));
    let fed_left = fade(
        1.0,
        std::f64::consts::LN_2 / FED_HALF_LIFE,
        IRRITATED_HALF_LIFE,
    );
    assert!(close(fed(&world, npc), fed_left, SETTLED));
    assert_eq!(
        world.get::<Drives>(npc).unwrap().get(1),
        1.0,
        "safe never fades"
    );
    assert_eq!(
        world.get::<SettledAt>(npc),
        Some(&SettledAt(IRRITATED_HALF_LIFE))
    );
}

#[test]
fn settling_twice_at_one_time_changes_nothing_more() {
    let (mut world, mut schedule) = feelings_world();
    let npc = spawn_full(&mut world);
    set_time(&mut world, 300.0);
    schedule.run(&mut world);
    let once = (fed(&world, npc), irritated(&world, npc));
    schedule.run(&mut world);
    assert_eq!((fed(&world, npc), irritated(&world, npc)), once);
}

#[test]
fn traits_do_not_fade() {
    let (mut world, mut schedule) = feelings_world();
    let npc = spawn_full(&mut world);
    world.get_mut::<Traits>(npc).unwrap().set(0, 0.6);
    set_time(&mut world, 1.0e7);
    schedule.run(&mut world);
    assert_eq!(world.get::<Traits>(npc).unwrap().get(0), 0.6);
}

/// The spec's time skip: a mind settled once after an hour is where one settled every second is.
#[test]
fn one_settle_after_a_long_gap_matches_settling_all_along() {
    let (mut world, mut schedule) = feelings_world();
    let steady = spawn_full(&mut world);
    for second in 1..=3_600 {
        set_time(&mut world, f64::from(second));
        schedule.run(&mut world);
    }

    let (mut skipped_world, mut skipped_schedule) = feelings_world();
    let skipped = spawn_full(&mut skipped_world);
    set_time(&mut skipped_world, 3_600.0);
    skipped_schedule.run(&mut skipped_world);

    assert!(close(
        fed(&world, steady),
        fed(&skipped_world, skipped),
        1e-3
    ));
    assert!(close(
        irritated(&world, steady),
        irritated(&skipped_world, skipped),
        1e-3
    ));
}

/// A Far mind sleeps. Nothing touches it while it does, and it catches up when it wakes.
#[test]
fn a_sleeping_npc_catches_up_when_it_wakes() {
    let (mut world, mut schedule) = feelings_world();
    let sleeper = spawn_full(&mut world);
    let awake = spawn_full(&mut world);
    world.sleep(sleeper);

    set_time(&mut world, IRRITATED_HALF_LIFE);
    schedule.run(&mut world);
    assert_eq!(irritated(&world, sleeper), 1.0);
    assert!(close(irritated(&world, awake), 0.5, SETTLED));

    world.wake(sleeper);
    set_time(&mut world, 2.0 * IRRITATED_HALF_LIFE);
    schedule.run(&mut world);
    assert!(close(irritated(&world, sleeper), 0.25, SETTLED));
    assert!(close(irritated(&world, awake), 0.25, SETTLED));
}

/// Three components, so a game can give an NPC moods without drives, or drives without moods.
#[test]
fn an_npc_with_only_some_feelings_still_settles() {
    let (mut world, mut schedule) = feelings_world();
    let mut moods = Moods::default();
    moods.set(0, 1.0);
    let moody = world.spawn((moods, SettledAt(0.0)));
    let mut drives = Drives::default();
    drives.set(0, 1.0);
    let driven = world.spawn((drives, SettledAt(0.0)));

    set_time(&mut world, IRRITATED_HALF_LIFE);
    schedule.run(&mut world);

    assert!(close(irritated(&world, moody), 0.5, SETTLED));
    assert!(fed(&world, driven) < 1.0);
    assert!(world.get::<Drives>(moody).is_none());
    assert!(world.get::<Moods>(driven).is_none());
}

/// If the game's clock goes back, nothing grows, and fading carries on from the new time.
#[test]
fn a_clock_set_back_fades_nothing_and_restarts_from_there() {
    let (mut world, mut schedule) = feelings_world();
    let npc = spawn_full(&mut world);
    set_time(&mut world, 1_000.0);
    schedule.run(&mut world);
    let at_a_thousand = irritated(&world, npc);

    set_time(&mut world, 400.0);
    schedule.run(&mut world);
    assert_eq!(irritated(&world, npc), at_a_thousand);
    assert_eq!(world.get::<SettledAt>(npc), Some(&SettledAt(400.0)));

    set_time(&mut world, 400.0 + IRRITATED_HALF_LIFE);
    schedule.run(&mut world);
    assert!(close(irritated(&world, npc), at_a_thousand / 2.0, SETTLED));
}

/// What the part needs is said by name when a schedule is built without it.
#[test]
fn a_schedule_without_the_parts_resources_says_which_are_missing() {
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(settle_feelings.in_set(Part::Feelings.set_name()));
    let problems = format!("{:?}", schedule.build(&mut world).unwrap_err());
    assert!(problems.contains("GameTime"), "{problems}");
    assert!(problems.contains("FeelingsSchema"), "{problems}");
}

/// A whole NPC from its class, spawned into a world and settled by the system.
#[test]
fn a_newborn_lives_in_a_world() {
    let (mut world, mut schedule) = feelings_world();
    let personalities = personalities();
    let mut entropy = entropy(3);
    let npc = world.spawn(newborn(
        personalities.class("diner").unwrap(),
        &mut entropy,
        0.0,
    ));
    let fed_at_birth = fed(&world, npc);

    set_time(&mut world, FED_HALF_LIFE);
    schedule.run(&mut world);
    assert!(close(fed(&world, npc), fed_at_birth / 2.0, SETTLED));
}

/// A game bug shouldn't poison every NPC: nothing is settled against a clock that isn't a number.
#[test]
fn a_clock_that_is_not_a_number_changes_nothing() {
    let (mut world, mut schedule) = feelings_world();
    let npc = spawn_full(&mut world);
    set_time(&mut world, f64::NAN);
    schedule.run(&mut world);
    assert_eq!(irritated(&world, npc), 1.0);
    assert_eq!(world.get::<SettledAt>(npc), Some(&SettledAt(0.0)));

    set_time(&mut world, IRRITATED_HALF_LIFE);
    schedule.run(&mut world);
    assert!(close(irritated(&world, npc), 0.5, SETTLED));
}

// --- slow fading under fast steps ---

/// Thirty game days.
const SLOW_HALF_LIFE: f64 = 2_592_000.0;

/// A world whose one drive fades with a thirty-day half-life and whose one mood with ten minutes.
fn slow_world() -> (World, Schedule) {
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(
        FeelingsSchema::parse(
            r#"{
                "drives": [ { "name": "safe", "half_life_seconds": 2592000 } ],
                "moods": [ { "name": "irritated", "half_life_seconds": 600 } ],
                "traits": []
            }"#,
        )
        .unwrap(),
    );
    let mut schedule = Schedule::new();
    schedule.add(settle_feelings.in_set(Part::Feelings.set_name()));
    schedule.build(&mut world).unwrap();
    (world, schedule)
}

/// One sixtieth of a second changes a thirty-day drive by less than an `f32` near 1 can hold, so
/// fading it a step at a time would never move it. An hour of 60 Hz steps has to land where one
/// closed-form step does.
#[test]
fn a_slow_drive_does_not_stall_when_settled_every_step() {
    let (mut world, mut schedule) = slow_world();
    let npc = spawn_full(&mut world);
    for step in 1..=216_000 {
        set_time(&mut world, f64::from(step) / 60.0);
        schedule.run(&mut world);
    }
    let rate = std::f64::consts::LN_2 / SLOW_HALF_LIFE;
    let expected = fade(1.0, rate, 3_600.0);
    assert!(expected < 0.9995, "an hour is enough to see: {expected}");
    let safe = world.get::<Drives>(npc).unwrap().get(0);
    assert!(close(safe, expected, SETTLED), "{safe} against {expected}");
}

/// The fast mood beside the slow drive still follows its own half-life closely.
#[test]
fn a_fast_mood_beside_a_slow_drive_keeps_pace() {
    let (mut world, mut schedule) = slow_world();
    let npc = spawn_full(&mut world);
    for step in 1..=36_000 {
        set_time(&mut world, f64::from(step) / 60.0);
        schedule.run(&mut world);
    }
    // Ten minutes: one half-life.
    assert!(
        close(irritated(&world, npc), 0.5, 1e-3),
        "{}",
        irritated(&world, npc)
    );
}

// --- fading on each value's own grid ---

#[test]
fn a_change_too_small_for_an_f32_waits_for_the_next_grid_line() {
    let rate = std::f64::consts::LN_2 / SLOW_HALF_LIFE;
    // A thirty-day drive's period is about 37 seconds.
    assert_eq!(fade_between(1.0, rate, 0.0, 1.0 / 60.0), 1.0);
    assert_eq!(fade_between(1.0, rate, 5.0, 30.0), 1.0);
    assert!(fade_between(1.0, rate, 5.0, 40.0) < 1.0);
}

/// Whatever pieces a stretch of time is settled in, the same grid lines are crossed.
#[test]
fn fading_in_pieces_lands_where_fading_once_does() {
    let rate = std::f64::consts::LN_2 / SLOW_HALF_LIFE;
    let once = fade_between(1.0, rate, 0.0, 86_400.0);
    let mut in_pieces = 1.0;
    let mut at = 0.0;
    // Uneven pieces: a frame, a second, a minute, over and over, for a game day.
    for piece in [1.0 / 60.0, 1.0, 60.0].into_iter().cycle() {
        let next = f64::min(at + piece, 86_400.0);
        in_pieces = fade_between(in_pieces, rate, at, next);
        at = next;
        if at >= 86_400.0 {
            break;
        }
    }
    assert!(close(once, in_pieces, 1e-6), "{once} {in_pieces}");
}

#[test]
fn a_fade_on_the_grid_is_within_one_period_of_the_closed_form() {
    for half_life in [5.0, IRRITATED_HALF_LIFE, FED_HALF_LIFE, SLOW_HALF_LIFE] {
        let rate = std::f64::consts::LN_2 / half_life;
        for seconds in [0.5 * half_life, half_life, 3.3 * half_life] {
            let on_the_grid = fade_between(1.0, rate, 0.0, seconds);
            let closed_form = fade(1.0, rate, seconds);
            assert!(
                close(on_the_grid, closed_form, 1.1e-5),
                "half-life {half_life}, {seconds} s: {on_the_grid} against {closed_form}"
            );
        }
    }
}

#[test]
fn a_grid_fade_ignores_time_running_backwards_and_a_rate_of_zero() {
    assert_eq!(fade_between(0.7, 0.01, 100.0, 40.0), 0.7);
    assert_eq!(fade_between(0.7, 0.01, 100.0, 100.0), 0.7);
    assert_eq!(fade_between(0.7, 0.0, 0.0, 1.0e9), 0.7);
    assert_eq!(fade_between(0.7, 0.01, 0.0, f64::NAN), 0.7);
}
