//! Living Minds Phase 1 step 2d, build 6: moods catch. A mood may say how fast it catches
//! (`catches` in the feelings document), and `catch_moods` then draws each awake mind's mood
//! toward the average of those awake with it, each counted by how much it likes them
//! (`DECISIONS.md`, "organic events, build 6").

use std::f64::consts::LN_2;

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::catching::{MoodsCaught, catch_moods};
use engine_minds::data::{DataError, FeelingsSchema, MoodCatch};
use engine_minds::feelings::{Drives, GameTime, Moods, SettledAt};
use engine_minds::geography::RegionId;
use engine_minds::places::Whereabouts;
use engine_minds::relationships::{Regard, Relationships};
use engine_minds::temperament::{Rate, Temper, Temperament, TraitId, set_temperament};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const HOME: RegionId = RegionId(0);
const AWAY: RegionId = RegionId(1);
const AFRAID: usize = 0;
const CHEERFUL: usize = 1;
const SULLEN: usize = 2;

/// The village's catching, the owner's numbers (Nov 14): fear closes half the gap in 120
/// seconds and cheer in 180, and someone liked counts 1 + 2 x the liking. Nothing fades here,
/// so that what a test reads is the catching alone. `sullen` is the test's own, a mood that
/// doesn't catch.
const CATCHING: &str = r#"{
    "drives": [ { "name": "fed", "rate_per_second": 0 } ],
    "moods": [ { "name": "afraid", "rate_per_second": 0,
                 "catches": { "half_seconds": 120, "liking": 2 } },
               { "name": "cheerful", "rate_per_second": 0,
                 "catches": { "half_seconds": 180, "liking": 2 } },
               { "name": "sullen", "rate_per_second": 0 } ],
    "traits": []
}"#;

/// The same, with the village's fading: fear's half-life is 120 seconds.
const FADING: &str = r#"{
    "drives": [ { "name": "fed", "half_life_seconds": 180 } ],
    "moods": [ { "name": "afraid", "half_life_seconds": 120,
                 "catches": { "half_seconds": 120, "liking": 2 } } ],
    "traits": []
}"#;

const PLAIN: &str = r#"{
    "drives": [ { "name": "fed", "rate_per_second": 0 } ],
    "moods": [ { "name": "afraid", "rate_per_second": 0 } ],
    "traits": []
}"#;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1.0e-3
}

fn has(errors: &[DataError], path: &str) -> bool {
    errors
        .iter()
        .any(|error| error.document == "feelings" && error.path == path)
}

// --- the feelings document ---

#[test]
fn a_mood_may_say_how_it_catches() {
    let schema = FeelingsSchema::parse(CATCHING).unwrap();
    assert_eq!(
        schema.mood_catch(AFRAID),
        MoodCatch {
            rate_per_second: LN_2 / 120.0,
            liking: 2.0
        }
    );
    assert_eq!(schema.mood_catch(CHEERFUL).rate_per_second, LN_2 / 180.0);
    assert_eq!(schema.mood_catch(SULLEN), MoodCatch::NONE);
    assert_eq!(schema.mood_catch(7), MoodCatch::NONE);
    assert!(schema.moods_catch());
    assert!(!FeelingsSchema::parse(PLAIN).unwrap().moods_catch());
}

#[test]
fn liking_may_be_left_out_and_then_everyone_counts_the_same() {
    let schema = FeelingsSchema::parse(
        r#"{ "drives": [], "traits": [],
             "moods": [ { "name": "afraid", "rate_per_second": 0,
                          "catches": { "half_seconds": 60 } } ] }"#,
    )
    .unwrap();
    assert_eq!(
        schema.mood_catch(AFRAID),
        MoodCatch {
            rate_per_second: LN_2 / 60.0,
            liking: 0.0
        }
    );
}

#[test]
fn every_problem_in_how_a_mood_catches_is_reported() {
    let errors = FeelingsSchema::parse(
        r#"{ "drives": [ { "name": "fed", "rate_per_second": 0,
                           "catches": { "half_seconds": 60 } } ],
             "moods": [ { "name": "afraid", "rate_per_second": 0,
                          "catches": { "half_seconds": 0, "liking": -1, "loudly": true } },
                        { "name": "cheerful", "rate_per_second": 0, "catches": 120 },
                        { "name": "sullen", "rate_per_second": 0, "catches": { "liking": 1 } } ],
             "traits": [] }"#,
    )
    .unwrap_err();
    for path in [
        "drives[0].catches",
        "moods[0].catches.half_seconds",
        "moods[0].catches.liking",
        "moods[0].catches.loudly",
        "moods[1].catches",
        "moods[2].catches.half_seconds",
    ] {
        assert!(has(&errors, path), "nothing at {path}: {errors:#?}");
    }
    assert_eq!(errors.len(), 6, "{errors:#?}");
}

// --- the system ---

fn world(feelings: &str) -> (World, Schedule) {
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(FeelingsSchema::parse(feelings).unwrap());
    world.insert_resource(MoodsCaught::default());
    let mut schedule = Schedule::new();
    schedule.add(catch_moods.in_set(Part::Feelings.set_name()));
    schedule
        .build(&mut world)
        .unwrap_or_else(|problems| panic!("{problems:?}"));
    (world, schedule)
}

/// A mind in a region, this afraid and this cheerful, last settled at the start.
fn mind(world: &mut World, region: RegionId, afraid: f32, cheerful: f32) -> Entity {
    let mut moods = Moods::default();
    moods.set(AFRAID, afraid);
    moods.set(CHEERFUL, cheerful);
    let mut drives = Drives::default();
    drives.set(0, 1.0);
    let entity = world.spawn((Whereabouts(region), moods, drives, SettledAt(0.0)));
    world.insert(entity, Relationships::default());
    entity
}

fn likes(world: &mut World, of: Entity, toward: Entity, affection: f32) {
    world.get_mut::<Relationships>(of).unwrap().set(
        toward,
        Regard {
            trust: 0.0,
            affection,
            fear: 0.0,
        },
    );
}

fn afraid(world: &World, mind: Entity) -> f32 {
    world.get::<Moods>(mind).unwrap().get(AFRAID)
}

fn cheerful(world: &World, mind: Entity) -> f32 {
    world.get::<Moods>(mind).unwrap().get(CHEERFUL)
}

/// Runs the schedule once with the clock at each of these times.
fn at(world: &mut World, schedule: &mut Schedule, times: &[f64]) {
    for &seconds in times {
        world.resource_mut::<GameTime>().unwrap().seconds = seconds;
        schedule.run(world);
    }
}

#[test]
fn a_calm_newcomer_catches_a_crowds_fear_and_calms_it_a_little() {
    let (mut world, mut schedule) = world(CATCHING);
    let crowd: Vec<Entity> = (0..5).map(|_| mind(&mut world, HOME, 0.6, 0.0)).collect();
    let newcomer = mind(&mut world, HOME, 0.0, 0.0);
    // The first run only notes the time; 120 seconds on, each has closed half its gap.
    at(&mut world, &mut schedule, &[0.0]);
    assert_eq!(afraid(&world, newcomer), 0.0);
    at(&mut world, &mut schedule, &[120.0]);
    // The newcomer toward the five's 0.6; each of the five toward the other five's 0.48.
    assert!(
        close(afraid(&world, newcomer), 0.3),
        "{}",
        afraid(&world, newcomer)
    );
    for &one in &crowd {
        assert!(close(afraid(&world, one), 0.54), "{}", afraid(&world, one));
    }
}

#[test]
fn between_two_the_gap_closes_and_what_they_feel_together_is_kept() {
    let (mut world, mut schedule) = world(CATCHING);
    let ada = mind(&mut world, HOME, 0.6, 0.0);
    let bob = mind(&mut world, HOME, 0.0, 0.0);
    // In steps of a second: each moves toward the other, so the gap halves every 60 seconds.
    let seconds: Vec<f64> = (0..=120).map(f64::from).collect();
    at(&mut world, &mut schedule, &seconds);
    let (hers, his) = (afraid(&world, ada), afraid(&world, bob));
    assert!(
        (hers - 0.375).abs() < 2.0e-3 && (his - 0.225).abs() < 2.0e-3,
        "{hers} {his}"
    );
    assert!(
        close(hers + his, 0.6),
        "catching alone neither adds fear nor takes it away"
    );
}

#[test]
fn each_mood_catches_at_its_own_speed_and_one_that_does_not_catch_stays() {
    let (mut world, mut schedule) = world(CATCHING);
    let glad = mind(&mut world, HOME, 0.0, 0.8);
    let glum = mind(&mut world, HOME, 0.0, 0.0);
    world.get_mut::<Moods>(glad).unwrap().set(SULLEN, 0.5);
    at(&mut world, &mut schedule, &[0.0, 180.0]);
    // Cheer closes half the gap in 180 seconds.
    assert!(close(cheerful(&world, glum), 0.4) && close(cheerful(&world, glad), 0.4));
    assert_eq!(world.get::<Moods>(glad).unwrap().get(SULLEN), 0.5);
    assert_eq!(world.get::<Moods>(glum).unwrap().get(SULLEN), 0.0);
}

#[test]
fn someone_liked_counts_for_more() {
    let (mut world, mut schedule) = world(CATCHING);
    let ada = mind(&mut world, HOME, 0.0, 0.0);
    let friend = mind(&mut world, HOME, 0.8, 0.0);
    let stranger = mind(&mut world, HOME, 0.0, 0.0);
    let onlooker = mind(&mut world, HOME, 0.0, 0.0);
    likes(&mut world, ada, friend, 0.7);
    at(&mut world, &mut schedule, &[0.0, 120.0]);
    // Ada: the friend at 2.4 and two strangers at 1 each, 2.4 x 0.8 / 4.4, and half of that.
    assert!(
        close(afraid(&world, ada), 0.2182),
        "{}",
        afraid(&world, ada)
    );
    // One who likes nobody in particular: 0.8 / 3, and half of that.
    assert!(
        close(afraid(&world, onlooker), 0.1333),
        "{}",
        afraid(&world, onlooker)
    );
    let _ = stranger;
}

#[test]
fn liking_someone_who_is_elsewhere_or_asleep_counts_for_nothing() {
    let (mut world, mut schedule) = world(CATCHING);
    let ada = mind(&mut world, HOME, 0.0, 0.0);
    let here = mind(&mut world, HOME, 0.4, 0.0);
    let gone = mind(&mut world, AWAY, 1.0, 0.0);
    let abed = mind(&mut world, HOME, 1.0, 0.0);
    likes(&mut world, ada, gone, 1.0);
    likes(&mut world, ada, abed, 1.0);
    world.sleep(abed);
    at(&mut world, &mut schedule, &[0.0, 120.0]);
    assert!(close(afraid(&world, ada), 0.2), "{}", afraid(&world, ada));
    let _ = here;
}

#[test]
fn a_trait_that_swings_moods_more_catches_faster() {
    let (mut world, mut schedule) = world(CATCHING);
    let steady = mind(&mut world, HOME, 0.0, 0.0);
    let swayed = mind(&mut world, HOME, 0.0, 0.0);
    let stolid = mind(&mut world, HOME, 0.0, 0.0);
    // The three are apart from each other and each beside someone frightened, who is unmoved
    // by anything (a mood swing of 0).
    for (index, &one) in [steady, swayed, stolid].iter().enumerate() {
        let region = RegionId(index as u8);
        world.get_mut::<Whereabouts>(one).unwrap().0 = region;
        let frightened = mind(&mut world, region, 0.8, 0.0);
        let unmoved = Temper::NEUTRAL.with(Rate::MoodSwing, 0.0);
        assert!(set_temperament(
            &mut world,
            frightened,
            Temperament::new(TraitId(0), unmoved)
        ));
    }
    for (one, swing) in [(swayed, 2.0), (stolid, 0.5)] {
        let temper = Temper::NEUTRAL.with(Rate::MoodSwing, swing);
        assert!(set_temperament(
            &mut world,
            one,
            Temperament::new(TraitId(0), temper)
        ));
    }
    at(&mut world, &mut schedule, &[0.0, 120.0]);
    // Half the gap; three quarters of it at twice the speed; and 1 - 1/sqrt(2) at half.
    assert!(
        close(afraid(&world, steady), 0.4),
        "{}",
        afraid(&world, steady)
    );
    assert!(
        close(afraid(&world, swayed), 0.6),
        "{}",
        afraid(&world, swayed)
    );
    assert!(
        close(afraid(&world, stolid), 0.2343),
        "{}",
        afraid(&world, stolid)
    );
}

#[test]
fn a_sleeper_neither_catches_nor_passes_a_mood_on() {
    let (mut world, mut schedule) = world(CATCHING);
    let awake = mind(&mut world, HOME, 0.0, 0.0);
    let frightened_asleep = mind(&mut world, HOME, 0.9, 0.0);
    let calm_asleep = mind(&mut world, HOME, 0.0, 0.0);
    let frightened = mind(&mut world, HOME, 0.4, 0.0);
    world.sleep(frightened_asleep);
    world.sleep(calm_asleep);
    at(&mut world, &mut schedule, &[0.0, 120.0]);
    // The two awake catch from each other alone.
    assert!(close(afraid(&world, awake), 0.2) && close(afraid(&world, frightened), 0.2));
    assert_eq!(afraid(&world, frightened_asleep), 0.9);
    assert_eq!(afraid(&world, calm_asleep), 0.0);
}

#[test]
fn someone_alone_in_a_place_catches_nothing() {
    let (mut world, mut schedule) = world(CATCHING);
    let alone = mind(&mut world, HOME, 0.0, 0.5);
    let elsewhere = mind(&mut world, AWAY, 0.9, 0.0);
    at(&mut world, &mut schedule, &[0.0, 120.0, 240.0]);
    assert_eq!(afraid(&world, alone), 0.0);
    assert_eq!(cheerful(&world, alone), 0.5);
    assert_eq!(afraid(&world, elsewhere), 0.9);
}

#[test]
fn a_mood_fades_up_to_now_before_it_catches() {
    let (mut world, mut schedule) = world(FADING);
    let ada = mind(&mut world, HOME, 0.6, 0.0);
    let bob = mind(&mut world, HOME, 0.0, 0.0);
    at(&mut world, &mut schedule, &[0.0, 120.0]);
    // Ada's 0.6 has faded to 0.3 by now, and each closes half the gap from there.
    assert!(close(afraid(&world, ada), 0.15), "{}", afraid(&world, ada));
    assert!(close(afraid(&world, bob), 0.15), "{}", afraid(&world, bob));
    // Both are settled to now, so nothing fades twice.
    assert_eq!(world.get::<SettledAt>(ada).unwrap().0, 120.0);
    assert_eq!(world.get::<SettledAt>(bob).unwrap().0, 120.0);
}

#[test]
fn time_that_stands_still_or_runs_back_catches_nothing() {
    let (mut world, mut schedule) = world(CATCHING);
    let ada = mind(&mut world, HOME, 0.6, 0.0);
    let bob = mind(&mut world, HOME, 0.0, 0.0);
    at(&mut world, &mut schedule, &[100.0, 100.0, 40.0, f64::NAN]);
    assert_eq!(afraid(&world, ada), 0.6);
    assert_eq!(afraid(&world, bob), 0.0);
    // And catching carries on from what the clock last read: 40, not the 100 before it.
    at(&mut world, &mut schedule, &[160.0]);
    assert!(close(afraid(&world, bob), 0.3), "{}", afraid(&world, bob));
}

#[test]
fn where_no_mood_catches_nothing_is_touched() {
    let (mut world, mut schedule) = world(PLAIN);
    let ada = mind(&mut world, HOME, 0.6, 0.0);
    let bob = mind(&mut world, HOME, 0.0, 0.0);
    at(&mut world, &mut schedule, &[0.0, 120.0]);
    assert_eq!(afraid(&world, ada), 0.6);
    assert_eq!(afraid(&world, bob), 0.0);
    // Not even settled: a game with no catching runs as it did before.
    assert_eq!(world.get::<SettledAt>(ada).unwrap().0, 0.0);
}

#[test]
fn the_same_start_catches_the_same_way_every_time() {
    let play = || {
        let (mut world, mut schedule) = world(CATCHING);
        let minds: Vec<Entity> = (0..7)
            .map(|index| {
                mind(
                    &mut world,
                    HOME,
                    index as f32 / 8.0,
                    1.0 - index as f32 / 8.0,
                )
            })
            .collect();
        likes(&mut world, minds[0], minds[6], 0.9);
        likes(&mut world, minds[3], minds[1], 0.4);
        let seconds: Vec<f64> = (0..=600).map(|step| f64::from(step) / 6.0).collect();
        at(&mut world, &mut schedule, &seconds);
        minds
            .iter()
            .map(|&one| {
                (
                    afraid(&world, one).to_bits(),
                    cheerful(&world, one).to_bits(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(play(), play());
}

// --- on a map: those it can see (the walkable village; decided Nov 15, `DECISIONS.md`, "map
// builds 3 and 4": moods catch from those a mind can see) ---

use engine_minds::senses::{Percept, Percepts};
use engine_minds::standing::Standing;

/// A mind on a map: it stands somewhere, and perceives these others.
fn seer(world: &mut World, region: RegionId, afraid: f32, sees: &[Entity]) -> Entity {
    let entity = mind(world, region, afraid, 0.0);
    world.insert(entity, Standing::new((1.0, 1.0), (1.0, 0.0)));
    sight(world, entity, sees);
    entity
}

fn sight(world: &mut World, entity: Entity, sees: &[Entity]) {
    let percepts = Percepts::from_percepts(sees.iter().map(|&seen| Percept {
        entity: seen,
        number: None,
        kind: None,
        player: false,
    }));
    world.insert(entity, percepts);
}

#[test]
fn on_a_map_a_mind_catches_from_those_it_sees_and_not_from_its_region() {
    let (mut world, mut schedule) = world(CATCHING);
    // Bob is 0.8 afraid and Cid not at all, both with Ada in her region; she sees only Bob.
    let bob = seer(&mut world, HOME, 0.8, &[]);
    let cid = seer(&mut world, HOME, 0.0, &[]);
    let ada = seer(&mut world, HOME, 0.0, &[bob]);
    at(&mut world, &mut schedule, &[0.0, 120.0]);
    // Half of the way to Bob's 0.8, not half of the way to the region's 0.4.
    assert!(close(afraid(&world, ada), 0.4), "{}", afraid(&world, ada));
    // Bob sees nobody, and catches nothing; nor does Cid.
    assert!(close(afraid(&world, bob), 0.8));
    assert!(close(afraid(&world, cid), 0.0));
}

#[test]
fn on_a_map_a_mind_catches_from_one_it_sees_in_another_region() {
    let (mut world, mut schedule) = world(CATCHING);
    let dot = seer(&mut world, AWAY, 0.6, &[]);
    let eve = seer(&mut world, HOME, 0.0, &[dot]);
    at(&mut world, &mut schedule, &[0.0, 120.0]);
    assert!(close(afraid(&world, eve), 0.3), "{}", afraid(&world, eve));
}

#[test]
fn on_a_map_what_is_seen_and_is_no_waking_mind_counts_for_nothing() {
    let (mut world, mut schedule) = world(CATCHING);
    // A stall, with no moods, and nothing else in sight.
    let stall = world.spawn((Whereabouts(HOME),));
    let ada = seer(&mut world, HOME, 0.5, &[stall]);
    at(&mut world, &mut schedule, &[0.0, 120.0]);
    assert!(close(afraid(&world, ada), 0.5));
}

#[test]
fn on_a_map_one_it_likes_among_those_it_sees_counts_the_more() {
    let (mut world, mut schedule) = world(CATCHING);
    let bob = seer(&mut world, HOME, 1.0, &[]);
    let cid = seer(&mut world, HOME, 0.0, &[]);
    let ada = seer(&mut world, HOME, 0.0, &[bob, cid]);
    // Liking Bob at 0.5 counts him 1 + 2 x 0.5 = 2, Cid once: a target of 2 / 3.
    likes(&mut world, ada, bob, 0.5);
    at(&mut world, &mut schedule, &[0.0, 120.0]);
    assert!(
        close(afraid(&world, ada), 1.0 / 3.0),
        "{}",
        afraid(&world, ada)
    );
}
