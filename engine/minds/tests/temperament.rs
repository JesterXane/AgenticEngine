//! Living Minds: an NPC's temperament, the multipliers its one personality trait puts on the
//! rates and strengths of its mind (`DECISIONS.md`, "Living Minds, a personality trait for each
//! NPC" and "Living Minds, what a personality trait may multiply: all twenty-six").
//!
//! This file covers the multipliers themselves and the four fade rates. How events, memories and
//! actions take them is in `tests/temperament_effects.rs`.

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::data::FeelingsSchema;
use engine_minds::episodes::{Episode, Episodes};
use engine_minds::feelings::{Drives, GameTime, Moods, SettledAt, settle_feelings};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::pace::{Pace, set_pace};
use engine_minds::places::PlaceFeelings;
use engine_minds::temperament::{RATES, Rate, Temper, Temperament, TraitId, set_temperament};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const MILL: RegionId = RegionId(1);

/// Everything in these tests halves in a hundred game seconds at the documents' rates.
const HALF_LIFE: f64 = 100.0;
const RATE: f64 = std::f64::consts::LN_2 / HALF_LIFE;

fn geography() -> Geography {
    Geography::parse(
        r#"{
            "regions": [ { "name": "market" }, { "name": "mill" } ],
            "links": [],
            "place_feelings": { "half_life_seconds": 100 }
        }"#,
    )
    .unwrap()
}

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(
        r#"{
            "drives": [ { "name": "fed", "half_life_seconds": 100 } ],
            "moods": [ { "name": "afraid", "half_life_seconds": 100 } ],
            "traits": []
        }"#,
    )
    .unwrap()
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.005
}

fn world() -> World {
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(geography());
    world.insert_resource(feelings());
    world
}

fn set_time(world: &mut World, seconds: f64) {
    world.resource_mut::<GameTime>().unwrap().seconds = seconds;
}

/// An NPC with every part that fades, each at 0.8 (the place feeling at -0.8).
fn whole_npc(world: &mut World) -> Entity {
    let geography = geography();
    let mut drives = Drives::default();
    drives.set(0, 0.8);
    let mut moods = Moods::default();
    moods.set(0, 0.8);
    let mut places = PlaceFeelings::default();
    places.set(MILL, -0.8, geography.at(0.0));
    let mut episodes = Episodes::default();
    episodes.admit(
        Episode {
            what: None,
            place: MILL,
            who: None,
            felt: -0.8,
            intensity: 0.8,
            when: 0.0,
        },
        0.0,
        RATE,
    );
    world.spawn((drives, moods, SettledAt(0.0), places, episodes))
}

/// What the NPC's four fading parts are at, at game time `now`: drive, mood, fear of the mill
/// and memory.
fn state(world: &mut World, npc: Entity, now: f64) -> [f32; 4] {
    set_time(world, now);
    let mut schedule = Schedule::new();
    schedule.add(settle_feelings.in_set(Part::Feelings.set_name()));
    schedule.build(world).unwrap();
    schedule.run(world);
    [
        world.get::<Drives>(npc).unwrap().get(0),
        world.get::<Moods>(npc).unwrap().get(0),
        -world
            .get::<PlaceFeelings>(npc)
            .unwrap()
            .feeling(MILL, geography().at(now)),
        world
            .get::<Episodes>(npc)
            .unwrap()
            .strongest_fright_at(MILL, now),
    ]
}

/// What is left of 0.8 after one half-life at a multiplier: 0.8 x 2^(-multiplier).
fn left(multiplier: f32) -> f32 {
    (0.8 * engine_core::math::exp(-std::f64::consts::LN_2 * f64::from(multiplier))) as f32
}

// --- the multipliers ---

/// The twenty-six things a trait may multiply, as the owner ticked them, each with a name of
/// its own for the catalogue.
#[test]
fn there_are_twenty_six_rates_and_gullible_each_with_its_own_name() {
    // The owner's twenty-six of Nov 12, gullible, added Nov 14, restlessness, Nov 15, and sleep's
    // three, Nov 18.
    assert_eq!(RATES, 31);
    assert_eq!(Rate::ALL.len(), 31);
    let mut names: Vec<&str> = Rate::ALL.iter().map(|rate| rate.name()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), 31, "each name once");
    for (index, rate) in Rate::ALL.iter().enumerate() {
        assert_eq!(rate.index(), index, "{}", rate.name());
        assert_eq!(Rate::named(rate.name()), Some(*rate));
    }
    assert_eq!(Rate::named("no_such_rate"), None);
    // The list as it was shown to the owner, in its order.
    assert_eq!(
        Rate::ALL.map(Rate::name),
        [
            "drives_fade",
            "moods_fade",
            "places_fade",
            "memories_fade",
            "fright",
            "comfort",
            "mood_swing",
            "vividness",
            "residue",
            "talkativeness",
            "alarm",
            "reassurance",
            "holding_on",
            "stranger_trust",
            "stranger_warmth",
            "swayed",
            "news",
            "mishearing",
            "urgency",
            "idleness",
            "impulsiveness",
            "place_pull",
            "travel_reluctance",
            "road_caution",
            "satisfaction",
            "action_mood",
            "gullible",
            "restlessness",
            "sleep_build",
            "sleep_drain",
            "lateness",
        ]
    );
}

/// A temper changes nothing until a multiplier is set: every one is 1.
#[test]
fn a_neutral_temper_is_one_for_everything() {
    let neutral = Temper::default();
    assert_eq!(neutral, Temper::NEUTRAL);
    for rate in Rate::ALL {
        assert_eq!(neutral.get(rate), 1.0, "{}", rate.name());
    }
    let temper = Temper::NEUTRAL
        .with(Rate::Fright, 0.5)
        .with(Rate::Talkativeness, 1.5);
    assert_eq!(temper.get(Rate::Fright), 0.5);
    assert_eq!(temper.get(Rate::Talkativeness), 1.5);
    assert_eq!(temper.get(Rate::Comfort), 1.0);
}

/// A multiplier is never below nothing, and one that isn't a finite number is taken as 1.
#[test]
fn a_multiplier_is_never_below_nothing() {
    let temper = Temper::NEUTRAL
        .with(Rate::Fright, -2.0)
        .with(Rate::Comfort, f32::NAN)
        .with(Rate::Alarm, f32::INFINITY);
    assert_eq!(temper.get(Rate::Fright), 0.0);
    assert_eq!(temper.get(Rate::Comfort), 1.0);
    assert_eq!(temper.get(Rate::Alarm), 1.0);
}

// --- the four fade rates ---

/// A temperament's four fade multipliers reach the four fading parts, each its own.
#[test]
fn a_temperament_multiplies_the_four_fade_rates() {
    let cases = [
        (Rate::DrivesFade, [2.0, 1.0, 1.0, 1.0]),
        (Rate::MoodsFade, [1.0, 2.0, 1.0, 1.0]),
        (Rate::PlacesFade, [1.0, 1.0, 2.0, 1.0]),
        (Rate::MemoriesFade, [1.0, 1.0, 1.0, 2.0]),
    ];
    for (rate, multipliers) in cases {
        let mut world = world();
        let npc = whole_npc(&mut world);
        let temperament = Temperament::new(TraitId(7), Temper::NEUTRAL.with(rate, 2.0));
        assert!(set_temperament(&mut world, npc, temperament));
        assert_eq!(world.get::<Temperament>(npc), Some(&temperament));
        let now = state(&mut world, npc, HALF_LIFE);
        for (found, multiplier) in now.iter().zip(multipliers) {
            assert!(close(*found, left(multiplier)), "{}: {now:?}", rate.name());
        }
    }
}

/// The game's pace and the trait's multiplier are multiplied together: half pace and a trait
/// that doubles the rate is the document's rate again.
#[test]
fn the_trait_and_the_games_pace_multiply() {
    let mut world = world();
    let npc = whole_npc(&mut world);
    let doubling = Temper::NEUTRAL
        .with(Rate::DrivesFade, 2.0)
        .with(Rate::MoodsFade, 2.0)
        .with(Rate::PlacesFade, 2.0)
        .with(Rate::MemoriesFade, 2.0);
    set_temperament(&mut world, npc, Temperament::new(TraitId(0), doubling));
    set_pace(&mut world, npc, Pace::new(0.5, 0.5, 0.5, 0.5));
    // The pace the game set reads as the game set it.
    let pace = *world.get::<Pace>(npc).unwrap();
    assert_eq!(
        (pace.drives(), pace.moods(), pace.places(), pace.memories()),
        (0.5, 0.5, 0.5, 0.5)
    );
    let now = state(&mut world, npc, HALF_LIFE);
    for found in now {
        assert!(close(found, left(1.0)), "{now:?}");
    }

    // The other order comes to the same.
    let mut world = self::world();
    let npc = whole_npc(&mut world);
    set_pace(&mut world, npc, Pace::new(0.5, 0.5, 0.5, 0.5));
    set_temperament(&mut world, npc, Temperament::new(TraitId(0), doubling));
    let now = state(&mut world, npc, HALF_LIFE);
    for found in now {
        assert!(close(found, left(1.0)), "{now:?}");
    }
}

/// A temperament given during play keeps what had already faded, as a pace does.
#[test]
fn a_temperament_given_later_keeps_what_had_already_faded() {
    let mut world = world();
    let npc = whole_npc(&mut world);
    set_time(&mut world, HALF_LIFE);
    let never = Temper::NEUTRAL
        .with(Rate::DrivesFade, 0.0)
        .with(Rate::MoodsFade, 0.0)
        .with(Rate::PlacesFade, 0.0)
        .with(Rate::MemoriesFade, 0.0);
    assert!(set_temperament(
        &mut world,
        npc,
        Temperament::new(TraitId(3), never)
    ));
    // One half-life at the documents' rates, then held.
    let now = state(&mut world, npc, 20.0 * HALF_LIFE);
    for found in now {
        assert!(close(found, 0.4), "{now:?}");
    }
}

/// A pace set after a temperament doesn't lose the temperament, and the other way about.
#[test]
fn setting_one_keeps_the_other() {
    let mut world = world();
    let npc = whole_npc(&mut world);
    let slow_moods = Temperament::new(TraitId(1), Temper::NEUTRAL.with(Rate::MoodsFade, 0.5));
    set_temperament(&mut world, npc, slow_moods);
    set_pace(&mut world, npc, Pace::new(1.0, 1.0, 0.5, 1.0));
    set_pace(&mut world, npc, Pace::new(1.0, 1.0, 1.0, 0.5));
    assert_eq!(world.get::<Temperament>(npc), Some(&slow_moods));
    let now = state(&mut world, npc, HALF_LIFE);
    assert!(close(now[0], left(1.0)), "{now:?}");
    assert!(close(now[1], left(0.5)), "the trait's: {now:?}");
    assert!(
        close(now[2], left(1.0)),
        "the first pace was replaced: {now:?}"
    );
    assert!(close(now[3], left(0.5)), "the game's: {now:?}");
}

/// Like a pace, a temperament is refused, with nothing changed, when a part the NPC has can't be
/// brought up to the present.
#[test]
fn a_temperament_is_refused_when_a_part_cannot_be_settled() {
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    let npc = world.spawn(PlaceFeelings::default());
    let temperament = Temperament::new(TraitId(1), Temper::NEUTRAL.with(Rate::PlacesFade, 2.0));
    assert!(!set_temperament(&mut world, npc, temperament));
    assert!(world.get::<Temperament>(npc).is_none());
    assert_eq!(world.get::<PlaceFeelings>(npc).unwrap().pace(), 1.0);

    let gone = world.spawn(Drives::default());
    world.despawn(gone);
    assert!(!set_temperament(&mut world, gone, temperament));
}

/// 128 bytes: the trait's number and its thirty-one multipliers (108 with twenty-six, until
/// gullible was added Nov 14; 112 with twenty-seven, until restlessness was added Nov 15; 116
/// with twenty-eight, until sleep's three were added Nov 18).
#[test]
fn a_temperament_is_128_bytes() {
    assert_eq!(std::mem::size_of::<Temperament>(), 128);
}
