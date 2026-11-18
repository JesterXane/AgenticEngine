//! Living Minds: each NPC's pace (`DECISIONS.md`, "Living Minds, each NPC's pace"). The owner's
//! requirement: age, health and mental status change how fast an NPC's fear, memories and moods
//! change. The game sets four multipliers on the fade rates, for drives, moods, feelings about
//! places and memories, and may change them during play.

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::affordances::Affordances;
use engine_minds::data::{FeelingsSchema, KindId, WorldSchema};
use engine_minds::decisions::{DecisionSettings, Doing, Intent, Outcome, act, decide};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy};
use engine_minds::episodes::{Episode, Episodes};
use engine_minds::events::{EventKinds, Happened, witness};
use engine_minds::feelings::{Drives, GameTime, Moods, SettledAt, settle_feelings};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::inspect::inspect;
use engine_minds::known::{EntityNumbers, KnownEntities, WorldNumber};
use engine_minds::pace::{Pace, set_pace};
use engine_minds::places::{PlaceFeelings, Whereabouts};
use engine_minds::senses::{Census, Kind, Percepts, SENSES_SET, perceive, take_census};
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const MARKET: RegionId = RegionId(0);
const MILL: RegionId = RegionId(1);
const STALL: KindId = KindId(1);

/// Everything in these tests halves in a hundred game seconds at the documents' rates.
const HALF_LIFE: f64 = 100.0;
const RATE: f64 = std::f64::consts::LN_2 / HALF_LIFE;

/// What is left after one half-life at half pace: 2^(-1/2).
const HALF_PACE_LEFT: f32 = std::f32::consts::FRAC_1_SQRT_2;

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

fn world_schema() -> WorldSchema {
    WorldSchema::parse(
        r#"{ "kinds": [ { "name": "npc", "max": 4 }, { "name": "stall", "max": 2 } ] }"#,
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

fn numbers() -> EntityNumbers {
    let (geography, world) = (geography(), world_schema());
    let start = StartState::parse(
        r#"{ "entities": { "stall": ["bakery"] }, "homes": { "bakery": "market" } }"#,
        &world,
        &geography,
    )
    .unwrap();
    EntityNumbers::new(&geography, &world, &start)
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.005
}

/// A world with the clock and the documents fading needs.
fn world() -> World {
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(geography());
    world.insert_resource(feelings());
    world.insert_resource(numbers());
    world
}

fn set_time(world: &mut World, seconds: f64) {
    world.resource_mut::<GameTime>().unwrap().seconds = seconds;
}

fn drives(fed: f32) -> Drives {
    let mut drives = Drives::default();
    drives.set(0, fed);
    drives
}

fn moods(afraid: f32) -> Moods {
    let mut moods = Moods::default();
    moods.set(0, afraid);
    moods
}

fn fed(world: &World, npc: Entity) -> f32 {
    world.get::<Drives>(npc).unwrap().get(0)
}

fn afraid(world: &World, npc: Entity) -> f32 {
    world.get::<Moods>(npc).unwrap().get(0)
}

// --- the component ---

/// A steady pace is the documents' rates, and it is what an NPC has by default.
#[test]
fn a_steady_pace_is_one_for_everything() {
    let steady = Pace::default();
    assert_eq!(steady, Pace::STEADY);
    assert_eq!(
        (
            steady.drives(),
            steady.moods(),
            steady.places(),
            steady.memories()
        ),
        (1.0, 1.0, 1.0, 1.0)
    );
    let pace = Pace::new(2.0, 0.5, 0.25, 0.0);
    assert_eq!(
        (pace.drives(), pace.moods(), pace.places(), pace.memories()),
        (2.0, 0.5, 0.25, 0.0)
    );
}

/// A pace can't run time backwards, and one that isn't a number is taken as steady.
#[test]
fn a_pace_is_never_below_nothing() {
    let pace = Pace::new(-1.0, f32::NAN, f32::INFINITY, 0.5);
    assert_eq!(pace.drives(), 0.0);
    assert_eq!(pace.moods(), 1.0);
    assert_eq!(pace.places(), 1.0);
    assert_eq!(pace.memories(), 0.5);
}

// --- drives and moods ---

/// Three NPCs through one half-life: one steady, one whose moods fade at half pace, one whose
/// drives never fade. Each multiplier reaches only its own kind of feeling.
#[test]
fn drives_and_moods_fade_at_the_npcs_own_pace() {
    let mut world = world();
    let steady = world.spawn((drives(0.8), moods(0.8), SettledAt(0.0)));
    let slow_moods = world.spawn((
        drives(0.8),
        moods(0.8),
        SettledAt(0.0),
        Pace::new(1.0, 0.5, 1.0, 1.0),
    ));
    let no_hunger = world.spawn((
        drives(0.8),
        moods(0.8),
        SettledAt(0.0),
        Pace::new(0.0, 1.0, 1.0, 1.0),
    ));
    let mut schedule = Schedule::new();
    schedule.add(settle_feelings.in_set(Part::Feelings.set_name()));
    schedule.build(&mut world).unwrap();
    set_time(&mut world, HALF_LIFE);
    schedule.run(&mut world);

    assert!(close(fed(&world, steady), 0.4) && close(afraid(&world, steady), 0.4));
    assert!(close(fed(&world, slow_moods), 0.4), "its drives are steady");
    assert!(
        close(afraid(&world, slow_moods), 0.8 * HALF_PACE_LEFT),
        "{}",
        afraid(&world, slow_moods)
    );
    assert_eq!(fed(&world, no_hunger), 0.8, "a pace of nothing never fades");
    assert!(close(afraid(&world, no_hunger), 0.4));
}

// --- feelings about places ---

#[test]
fn a_feeling_about_a_place_fades_at_the_npcs_own_pace() {
    let geography = geography();
    let mut steady = PlaceFeelings::default();
    steady.set(MILL, -0.8, geography.at(0.0));
    let mut slow = PlaceFeelings::default();
    slow.set_pace(0.5, geography.at(0.0));
    slow.set(MILL, -0.8, geography.at(0.0));
    assert_eq!(slow.pace(), 0.5);

    let later = geography.at(HALF_LIFE);
    assert!(close(steady.feeling(MILL, later), -0.4));
    assert!(
        close(slow.feeling(MILL, later), -0.8 * HALF_PACE_LEFT),
        "{}",
        slow.feeling(MILL, later)
    );
}

/// A pace changed part of the way through: what had faded at the old pace stays faded, and only
/// the time after fades at the new one.
#[test]
fn changing_a_places_pace_keeps_what_had_already_faded() {
    let geography = geography();
    let mut places = PlaceFeelings::default();
    places.set(MILL, -0.8, geography.at(0.0));
    // One half-life at the steady pace, then never again.
    places.set_pace(0.0, geography.at(HALF_LIFE));
    assert!(close(places.feeling(MILL, geography.at(HALF_LIFE)), -0.4));
    assert!(
        close(places.feeling(MILL, geography.at(10.0 * HALF_LIFE)), -0.4),
        "held there"
    );
    // And on again at double pace: two half-lives in one.
    places.set_pace(2.0, geography.at(10.0 * HALF_LIFE));
    assert!(close(
        places.feeling(MILL, geography.at(11.0 * HALF_LIFE)),
        -0.1
    ));
}

/// The pace is 8 bytes more on a component that was 528.
#[test]
fn place_feelings_are_536_bytes_with_their_pace() {
    assert_eq!(std::mem::size_of::<PlaceFeelings>(), 536);
}

// --- memories ---

fn fright(intensity: f32) -> Episode {
    Episode {
        what: None,
        place: MILL,
        who: None,
        felt: -0.8,
        intensity,
        when: 0.0,
    }
}

#[test]
fn a_memory_fades_at_the_npcs_own_pace() {
    let mut steady = Episodes::default();
    steady.admit(fright(0.8), 0.0, RATE);
    let mut slow = Episodes::default();
    slow.set_pace(0.5, 0.0);
    slow.admit(fright(0.8), 0.0, RATE);
    assert_eq!(slow.pace(), 0.5);
    assert!(close(steady.strongest_fright_at(MILL, HALF_LIFE), 0.4));
    assert!(close(
        slow.strongest_fright_at(MILL, HALF_LIFE),
        0.8 * HALF_PACE_LEFT
    ));
    // What the inspector lists is as of now, at the pace.
    let listed = slow.as_of(HALF_LIFE);
    assert_eq!(listed.len(), 1);
    assert!(close(listed[0].intensity, 0.8 * HALF_PACE_LEFT));
}

#[test]
fn changing_a_memorys_pace_keeps_what_had_already_faded() {
    let mut episodes = Episodes::default();
    episodes.admit(fright(0.8), 0.0, RATE);
    episodes.set_pace(0.0, HALF_LIFE);
    assert!(close(episodes.strongest_fright_at(MILL, HALF_LIFE), 0.4));
    assert!(
        close(episodes.strongest_fright_at(MILL, 10.0 * HALF_LIFE), 0.4),
        "held there"
    );
    episodes.set_pace(2.0, 10.0 * HALF_LIFE);
    assert!(close(
        episodes.strongest_fright_at(MILL, 11.0 * HALF_LIFE),
        0.1
    ));
}

/// The pace fits in the 136 bytes the component already was.
#[test]
fn episodes_are_still_136_bytes_with_their_pace() {
    assert_eq!(std::mem::size_of::<Episodes>(), 136);
}

// --- changing an NPC's pace during play ---

/// An NPC with every part that fades.
fn whole_npc(world: &mut World) -> Entity {
    let geography = geography();
    let mut places = PlaceFeelings::default();
    places.set(MILL, -0.8, geography.at(0.0));
    let mut episodes = Episodes::default();
    episodes.admit(fright(0.8), 0.0, RATE);
    world.spawn((drives(0.8), moods(0.8), SettledAt(0.0), places, episodes))
}

/// The one call a game makes. It brings the NPC's drives, moods, place feelings and memories up
/// to the present at the old pace, then applies the new one: here a villager who was well for
/// one half-life, and then so ill that nothing fades.
#[test]
fn setting_a_pace_settles_at_the_old_one_first() {
    let mut world = world();
    let npc = whole_npc(&mut world);
    set_time(&mut world, HALF_LIFE);
    assert!(set_pace(&mut world, npc, Pace::new(0.0, 0.0, 0.0, 0.0)));
    assert_eq!(
        world.get::<Pace>(npc).copied(),
        Some(Pace::new(0.0, 0.0, 0.0, 0.0))
    );
    assert_eq!(world.get::<SettledAt>(npc).unwrap().0, HALF_LIFE);

    // Long after, everything is where the first half-life left it.
    let much_later = 50.0 * HALF_LIFE;
    set_time(&mut world, much_later);
    let mut schedule = Schedule::new();
    schedule.add(settle_feelings.in_set(Part::Feelings.set_name()));
    schedule.build(&mut world).unwrap();
    schedule.run(&mut world);
    assert!(close(fed(&world, npc), 0.4), "{}", fed(&world, npc));
    assert!(close(afraid(&world, npc), 0.4), "{}", afraid(&world, npc));
    let places = world.get::<PlaceFeelings>(npc).unwrap();
    assert!(close(
        places.feeling(MILL, geography().at(much_later)),
        -0.4
    ));
    let episodes = world.get::<Episodes>(npc).unwrap();
    assert!(close(episodes.strongest_fright_at(MILL, much_later), 0.4));
}

/// It recovers: the pace goes back to steady, and fading picks up from where it was held.
#[test]
fn a_pace_can_change_again() {
    let mut world = world();
    let npc = whole_npc(&mut world);
    set_time(&mut world, HALF_LIFE);
    set_pace(&mut world, npc, Pace::new(0.0, 0.0, 0.0, 0.0));
    set_time(&mut world, 5.0 * HALF_LIFE);
    set_pace(&mut world, npc, Pace::STEADY);
    set_time(&mut world, 6.0 * HALF_LIFE);
    let view = inspect(&world, npc).unwrap();
    // Two half-lives of fading in all: the first and the last.
    assert!(close(view.drives[0].1, 0.2), "{}", view.drives[0].1);
    assert!(close(view.moods[0].1, 0.2), "{}", view.moods[0].1);
    let places = world.get::<PlaceFeelings>(npc).unwrap();
    assert!(close(
        places.feeling(MILL, geography().at(6.0 * HALF_LIFE)),
        -0.2
    ));
}

#[test]
fn setting_a_pace_needs_only_the_npc_to_be_there() {
    let mut world = world();
    // An NPC with no part that fades still gets its pace.
    let bare = world.spawn(Whereabouts(MARKET));
    assert!(set_pace(&mut world, bare, Pace::new(1.0, 2.0, 1.0, 1.0)));
    assert_eq!(world.get::<Pace>(bare).unwrap().moods(), 2.0);

    let gone = world.spawn(Whereabouts(MARKET));
    world.despawn(gone);
    assert!(!set_pace(&mut world, gone, Pace::STEADY));
}

// --- what the inspector shows ---

/// The view's "as of now" is at the NPC's own pace.
#[test]
fn the_inspector_shows_feelings_at_the_npcs_pace() {
    let mut world = world();
    let npc = whole_npc(&mut world);
    world.insert(npc, KnownEntities::new(&numbers()));
    set_pace(&mut world, npc, Pace::new(0.5, 0.5, 0.5, 0.5));
    set_time(&mut world, HALF_LIFE);
    let view = inspect(&world, npc).unwrap();
    assert!(
        close(view.drives[0].1, 0.8 * HALF_PACE_LEFT),
        "{}",
        view.drives[0].1
    );
    assert!(close(view.moods[0].1, 0.8 * HALF_PACE_LEFT));
    assert!(close(view.episodes[0].intensity, 0.8 * HALF_PACE_LEFT));
    assert!(
        view.lines().iter().any(|line| line.starts_with("pace: ")),
        "{:?}",
        view.lines()
    );
}

// --- the systems that change a mood or a drive ---

fn kinds() -> EventKinds {
    EventKinds::parse(
        r#"{ "events": [ { "name": "howl", "moods": { "afraid": 0.1 } } ] }"#,
        &feelings(),
    )
    .unwrap()
}

/// `witness` settles a mood to the present before an event changes it. It settles at the NPC's
/// pace: an NPC whose moods never fade has all of its old fear and the new on top.
#[test]
fn witnessing_settles_moods_at_the_npcs_pace() {
    let mut world = world();
    let howl = kinds().kind("howl").unwrap();
    world.insert_resource(kinds());
    world.insert_resource(Census::default());
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(witness.in_set(SENSES_SET).after("take_census"));
    schedule.build(&mut world).unwrap();
    let steady = world.spawn((Whereabouts(MILL), moods(0.8), SettledAt(0.0)));
    let held = world.spawn((
        Whereabouts(MILL),
        moods(0.8),
        SettledAt(0.0),
        Pace::new(1.0, 0.0, 1.0, 1.0),
    ));
    set_time(&mut world, HALF_LIFE);
    world.send_message(Happened::of_kind(howl, MILL));
    schedule.run(&mut world);
    assert!(
        close(afraid(&world, steady), 0.5),
        "{}",
        afraid(&world, steady)
    );
    assert!(close(afraid(&world, held), 0.9), "{}", afraid(&world, held));
}

fn affordances() -> Affordances {
    Affordances::parse(
        r#"{ "affordances": [
            { "action": "eat", "offered_by": "stall", "seconds": 30, "drives": { "fed": 0.3 } }
        ] }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap()
}

/// `act` settles a drive to the present before an action's effect is added, at the NPC's pace.
#[test]
fn acting_settles_drives_at_the_npcs_pace() {
    let mut world = world();
    world.insert_resource(affordances());
    world.insert_resource(Census::default());
    world.insert_resource(DecisionSettings {
        need: 1.0,
        idle_score: 0.0,
        idle_seconds: 60.0,
        intent_temperature: 0.01,
        target_temperature: 0.01,
        place: 1.0,
        travel: 0.1,
        fear_detour: 3.0,
        seconds_per_cost: 100.0,
        joining_leaving: None,
        breaking_off: None,
        travel_per_tile: 0.0,
        keep_to_destination: false,
        turn_away_seconds: 0.0,
    });
    world.insert_resource(Entropy::new(FixedEntropy::new(3), EntropySettings::default()).unwrap());
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(perceive.in_set(SENSES_SET).after("take_census"));
    schedule.add(act.in_set(Part::Decisions.set_name()).after("perceive"));
    schedule.add(decide.in_set(Part::Decisions.set_name()).after("act"));
    schedule.build(&mut world).unwrap();
    world.spawn((
        Whereabouts(MARKET),
        Kind(STALL),
        WorldNumber(numbers().named("bakery").unwrap()),
    ));
    let mut diner = |pace: Option<Pace>| {
        let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
        let npc = world.spawn((
            Intent::default(),
            stream,
            Whereabouts(MARKET),
            Percepts::default(),
            drives(0.4),
            SettledAt(0.0),
        ));
        if let Some(pace) = pace {
            world.insert(npc, pace);
        }
        npc
    };
    let steady = diner(None);
    let never_hungrier = diner(Some(Pace::new(0.0, 1.0, 1.0, 1.0)));
    // Both choose to eat at the bakery.
    schedule.run(&mut world);
    for npc in [steady, never_hungrier] {
        assert!(matches!(
            world.get::<Intent>(npc).unwrap().doing(),
            Doing::Acting { .. }
        ));
        world.get_mut::<Intent>(npc).unwrap().report(Outcome::Done);
    }
    // The meal is done a half-life later.
    set_time(&mut world, HALF_LIFE);
    schedule.run(&mut world);
    assert!(
        close(fed(&world, steady), 0.2 + 0.3),
        "{}",
        fed(&world, steady)
    );
    assert!(
        close(fed(&world, never_hungrier), 0.4 + 0.3),
        "{}",
        fed(&world, never_hungrier)
    );
}

/// A part can only be brought up to the present with its document and the clock in the world.
/// Without them the pace is refused and nothing changes, so nothing is ever faded at the wrong
/// rate.
#[test]
fn a_pace_is_refused_when_a_part_it_has_cannot_be_settled() {
    // No geography, and the NPC has feelings about places.
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(feelings());
    let npc = world.spawn((drives(0.8), SettledAt(0.0), PlaceFeelings::default()));
    assert!(!set_pace(&mut world, npc, Pace::new(2.0, 2.0, 2.0, 2.0)));
    assert!(world.get::<Pace>(npc).is_none());
    assert_eq!(world.get::<PlaceFeelings>(npc).unwrap().pace(), 1.0);

    // No clock, and the NPC has memories.
    let mut world = World::new();
    let npc = world.spawn(Episodes::default());
    assert!(!set_pace(&mut world, npc, Pace::new(2.0, 2.0, 2.0, 2.0)));
    assert_eq!(world.get::<Episodes>(npc).unwrap().pace(), 1.0);

    // Nothing that fades needs nothing.
    let bare = world.spawn(Whereabouts(MARKET));
    assert!(set_pace(&mut world, bare, Pace::new(2.0, 2.0, 2.0, 2.0)));
}
