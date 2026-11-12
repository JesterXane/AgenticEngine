//! Living Minds Phase 0 step 12: the episodes part. Eight salient memories per NPC, admitted by
//! their intensity, fading with time, and folding into feeling when a stronger one displaces them.

use engine_ecs::component::{Component, Storage};
use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::data::{DataError, FeelingsSchema, WorldSchema};
use engine_minds::episodes::{
    Admission, Episode, EpisodeSettings, Episodes, SLOTS, fold, intensity_at, remember,
};
use engine_minds::events::{EventKindId, EventKinds, Happened, witness};
use engine_minds::feelings::GameTime;
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::{EntityNumber, EntityNumbers, WorldNumber};
use engine_minds::places::{PlaceFeelings, PlaceTime, Whereabouts};
use engine_minds::relationships::Relationships;
use engine_minds::senses::{Census, SENSES_SET, take_census};
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const MILL: RegionId = RegionId(0);
const MARKET: RegionId = RegionId(1);

/// An episode's intensity halves in a thousand game seconds.
const HALF_LIFE: f64 = 1_000.0;
const RATE: f64 = std::f64::consts::LN_2 / HALF_LIFE;

const WOLF_ATTACK: EventKindId = EventKindId(0);
const FAIR: EventKindId = EventKindId(1);
const BELL: EventKindId = EventKindId(2);

/// The wolf is number 2: regions are 0 and 1.
const WOLF: EntityNumber = EntityNumber(2);

/// What 16 bits of intensity and 8 of feeling keep.
fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.01
}

fn geography() -> Geography {
    Geography::parse(
        r#"{
            "regions": [ { "name": "mill" }, { "name": "market" } ],
            "links": [],
            "place_feelings": { "rate_per_second": 0 }
        }"#,
    )
    .unwrap()
}

fn at(seconds: f64) -> PlaceTime {
    geography().at(seconds)
}

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(r#"{ "drives": [], "moods": [], "traits": [] }"#).unwrap()
}

fn numbers() -> EntityNumbers {
    let geography = geography();
    let world = WorldSchema::parse(r#"{ "kinds": [ { "name": "beast", "max": 4 } ] }"#).unwrap();
    let start = StartState::parse(
        r#"{ "entities": { "beast": ["wolf"] } }"#,
        &world,
        &geography,
    )
    .unwrap();
    EntityNumbers::new(&geography, &world, &start)
}

/// A wolf attack is vivid and frightening, a fair mildly memorable and pleasant, and a bell
/// isn't remembered at all.
fn kinds() -> EventKinds {
    EventKinds::parse(
        r#"{ "events": [
            { "name": "wolf_attack", "place_feeling": -0.8, "salience": 0.9, "wakes": true },
            { "name": "fair", "place_feeling": 0.4, "salience": 0.3 },
            { "name": "bell", "place_feeling": 0.1 }
        ] }"#,
        &feelings(),
    )
    .unwrap()
}

fn settings() -> EpisodeSettings {
    EpisodeSettings {
        rate_per_second: RATE,
        consolidation: 0.5,
    }
}

fn episode(
    what: u16,
    place: RegionId,
    who: Option<EntityNumber>,
    felt: f32,
    intensity: f32,
    when: f64,
) -> Episode {
    Episode {
        what: Some(EventKindId(what)),
        place,
        who,
        felt,
        intensity,
        when,
    }
}

fn has(errors: &[DataError], path: &str, part_of_message: &str) -> bool {
    errors
        .iter()
        .any(|error| error.path == path && error.message.contains(part_of_message))
}

// --- data ---

#[test]
fn the_episodes_document_gives_a_fade_rate_and_a_consolidation() {
    let by_half_life =
        EpisodeSettings::parse(r#"{ "half_life_seconds": 1000, "consolidation": 0.5 }"#).unwrap();
    assert!((by_half_life.rate_per_second - RATE).abs() < 1e-15);
    assert_eq!(by_half_life.consolidation, 0.5);
    let by_rate =
        EpisodeSettings::parse(r#"{ "rate_per_second": 0.002, "consolidation": 1 }"#).unwrap();
    assert_eq!(by_rate.rate_per_second, 0.002);
}

#[test]
fn every_problem_in_an_episodes_document_is_reported() {
    let errors = EpisodeSettings::parse("{}").unwrap_err();
    assert!(
        has(&errors, "", "half_life_seconds or rate_per_second"),
        "{errors:?}"
    );
    assert!(has(&errors, "consolidation", "missing"), "{errors:?}");
    assert!(errors.iter().all(|error| error.document == "episodes"));

    let errors = EpisodeSettings::parse(
        r#"{ "half_life_seconds": 10, "rate_per_second": 1, "consolidation": 1.5, "slots": 9 }"#,
    )
    .unwrap_err();
    assert!(has(&errors, "", "both"), "{errors:?}");
    assert!(has(&errors, "consolidation", "0 to 1"), "{errors:?}");
    assert!(has(&errors, "slots", "unknown"), "{errors:?}");
    assert_eq!(errors.len(), 3, "{errors:?}");
}

#[test]
fn an_event_kind_may_say_how_memorable_it_is() {
    let kinds = kinds();
    assert_eq!(kinds.get(WOLF_ATTACK).unwrap().effects.salience, 0.9);
    assert_eq!(
        kinds.get(BELL).unwrap().effects.salience,
        0.0,
        "left out, never remembered"
    );
    let errors = EventKinds::parse(
        r#"{ "events": [ { "name": "storm", "salience": 2 } ] }"#,
        &feelings(),
    )
    .unwrap_err();
    assert!(has(&errors, "events[0].salience", "0 to 1"), "{errors:?}");
}

// --- the component ---

/// The spec's 8 slots of 16 bytes, and 8 more for the fade rate the component remembers, so
/// gossip can ask it how strong a memory is now (`DECISIONS.md`, "Living Minds gossip, alarm
/// outruns calm and witnesses hold on"). It was the spec's 128 bytes until Nov 12.
#[test]
fn the_component_is_136_bytes_and_cold() {
    assert_eq!(SLOTS, 8);
    assert_eq!(size_of::<Episodes>(), 136);
    assert!(matches!(Episodes::STORAGE, Storage::Sparse));
    let episodes = Episodes::default();
    assert_eq!(episodes.len(), 0);
    assert!(episodes.is_empty());
}

#[test]
fn an_episode_keeps_what_where_who_how_it_felt_how_intense_and_when() {
    let mut episodes = Episodes::default();
    let admitted = episodes.admit(episode(0, MILL, Some(WOLF), -0.8, 0.9, 500.0), 500.0, RATE);
    assert_eq!(admitted, Admission::TookASlot);
    assert_eq!(episodes.len(), 1);
    let kept = episodes.iter().next().unwrap();
    assert_eq!(kept.what, Some(WOLF_ATTACK));
    assert_eq!(kept.place, MILL);
    assert_eq!(kept.who, Some(WOLF));
    assert!(close(kept.felt, -0.8), "{kept:?}");
    assert!(close(kept.intensity, 0.9), "{kept:?}");
    assert_eq!(kept.when, 500.0);
}

#[test]
fn an_episode_may_be_about_nobody_and_of_no_kind() {
    let mut episodes = Episodes::default();
    let one_off = Episode {
        what: None,
        place: MARKET,
        who: None,
        felt: 0.5,
        intensity: 0.4,
        when: 0.0,
    };
    episodes.admit(one_off, 0.0, RATE);
    let kept = episodes.iter().next().unwrap();
    assert_eq!((kept.what, kept.who), (None, None));
}

// --- intensity fades ---

#[test]
fn an_episodes_intensity_fades_in_closed_form() {
    let vivid = episode(0, MILL, None, -0.8, 0.8, 100.0);
    assert!(close(intensity_at(&vivid, 100.0, RATE), 0.8));
    assert!(close(intensity_at(&vivid, 100.0 + HALF_LIFE, RATE), 0.4));
    assert!(close(
        intensity_at(&vivid, 100.0 + 3.0 * HALF_LIFE, RATE),
        0.1
    ));
    assert!(
        close(intensity_at(&vivid, 50.0, RATE), 0.8),
        "no growing before it happened"
    );
    assert!(
        close(intensity_at(&vivid, 1.0e9, 0.0), 0.8),
        "a rate of 0 never fades"
    );
}

// --- admission ---

/// The same thing happening again renews the memory; it doesn't take a second slot.
#[test]
fn the_same_event_again_renews_its_episode() {
    let mut episodes = Episodes::default();
    episodes.admit(episode(0, MILL, Some(WOLF), -0.8, 0.9, 0.0), 0.0, RATE);
    // A half-life on, it has faded to 0.45. A fainter repeat leaves the intensity the higher.
    let again = episodes.admit(
        episode(0, MILL, Some(WOLF), -0.8, 0.3, HALF_LIFE),
        HALF_LIFE,
        RATE,
    );
    assert_eq!(again, Admission::Renewed);
    assert_eq!(episodes.len(), 1);
    let kept = episodes.iter().next().unwrap();
    assert!(close(kept.intensity, 0.45), "{kept:?}");
    assert_eq!(kept.when, HALF_LIFE);

    // A stronger repeat raises it.
    episodes.admit(
        episode(0, MILL, Some(WOLF), -0.8, 0.9, HALF_LIFE),
        HALF_LIFE,
        RATE,
    );
    assert!(close(episodes.iter().next().unwrap().intensity, 0.9));
    assert_eq!(episodes.len(), 1);
}

#[test]
fn a_different_what_where_or_who_is_a_different_episode() {
    let mut episodes = Episodes::default();
    episodes.admit(episode(0, MILL, Some(WOLF), -0.8, 0.9, 0.0), 0.0, RATE);
    episodes.admit(episode(1, MILL, Some(WOLF), -0.8, 0.9, 0.0), 0.0, RATE);
    episodes.admit(episode(0, MARKET, Some(WOLF), -0.8, 0.9, 0.0), 0.0, RATE);
    episodes.admit(episode(0, MILL, None, -0.8, 0.9, 0.0), 0.0, RATE);
    assert_eq!(episodes.len(), 4);
}

/// Eight episodes of rising intensity, each a different kind of event at the mill.
fn eight() -> Episodes {
    let mut episodes = Episodes::default();
    for kind in 0..8u16 {
        let intensity = 0.2 + 0.1 * f32::from(kind);
        let admitted = episodes.admit(episode(kind, MILL, None, -0.5, intensity, 0.0), 0.0, RATE);
        assert_eq!(admitted, Admission::TookASlot);
    }
    episodes
}

#[test]
fn eight_fit_and_a_ninth_more_intense_than_the_faintest_displaces_it() {
    let mut episodes = eight();
    assert_eq!(episodes.len(), 8);
    let admitted = episodes.admit(episode(20, MARKET, None, 0.3, 0.5, 0.0), 0.0, RATE);
    let Admission::Displaced(evicted) = admitted else {
        panic!("{admitted:?}");
    };
    assert_eq!(evicted.what, Some(EventKindId(0)), "the faintest, at 0.2");
    assert!(close(evicted.intensity, 0.2));
    assert_eq!(episodes.len(), 8);
    assert!(
        episodes
            .iter()
            .any(|kept| kept.what == Some(EventKindId(20)))
    );
    assert!(
        !episodes
            .iter()
            .any(|kept| kept.what == Some(EventKindId(0)))
    );
}

#[test]
fn a_ninth_no_more_intense_than_the_faintest_is_not_remembered() {
    let mut episodes = eight();
    let before = episodes.clone();
    assert_eq!(
        episodes.admit(episode(20, MARKET, None, 0.3, 0.2, 0.0), 0.0, RATE),
        Admission::NotRemembered
    );
    assert_eq!(
        episodes.admit(episode(21, MARKET, None, 0.3, 0.1, 0.0), 0.0, RATE),
        Admission::NotRemembered
    );
    assert_eq!(episodes, before);
}

/// Fading is what lets an old vivid memory give way: the evicted episode comes back at the
/// intensity it has now, which is what folds in.
#[test]
fn an_old_vivid_memory_gives_way_to_a_fresh_fainter_one() {
    let mut episodes = eight();
    // Three half-lives on, the intensities run from 0.025 to 0.1125.
    let later = 3.0 * HALF_LIFE;
    let admitted = episodes.admit(episode(20, MARKET, None, 0.3, 0.1, later), later, RATE);
    let Admission::Displaced(evicted) = admitted else {
        panic!("{admitted:?}");
    };
    assert_eq!(evicted.what, Some(EventKindId(0)));
    assert!(close(evicted.intensity, 0.025), "{evicted:?}");
}

// --- folding in ---

struct Marker;
impl Component for Marker {}

/// An evicted episode at the mill: frightening, about the wolf, at an intensity of 0.6 now.
fn evicted(felt: f32) -> Episode {
    episode(0, MILL, Some(WOLF), felt, 0.6, 0.0)
}

/// The details fade, the feeling stays: strength = intensity 0.6 x consolidation 0.5.
#[test]
fn an_evicted_episode_folds_into_the_feeling_about_its_place() {
    let mut places = PlaceFeelings::default();
    fold(
        &evicted(-0.8),
        &settings(),
        Some(&mut places),
        at(0.0),
        None,
        None,
    );
    // 0.3 x -0.8.
    assert!(close(places.feeling(MILL, at(0.0)), -0.24));
    assert_eq!(places.feeling(MARKET, at(0.0)), 0.0);
}

#[test]
fn a_frightening_episode_about_someone_folds_into_fear_of_them() {
    let mut world = World::new();
    let wolf = world.spawn(Marker);
    let mut relationships = Relationships::default();
    fold(
        &evicted(-0.8),
        &settings(),
        None,
        at(0.0),
        Some(&mut relationships),
        Some(wolf),
    );
    let regard = relationships.toward(wolf).unwrap();
    assert!(close(regard.fear, 0.24), "{regard:?}");
    assert_eq!((regard.trust, regard.affection), (0.0, 0.0));
}

#[test]
fn a_comforting_episode_about_someone_folds_into_affection_for_them() {
    let mut world = World::new();
    let friend = world.spawn(Marker);
    let mut relationships = Relationships::default();
    fold(
        &evicted(0.5),
        &settings(),
        None,
        at(0.0),
        Some(&mut relationships),
        Some(friend),
    );
    let regard = relationships.toward(friend).unwrap();
    // 0.3 x 0.5.
    assert!(close(regard.affection, 0.15), "{regard:?}");
    assert_eq!(regard.fear, 0.0);
}

#[test]
fn with_no_entity_standing_for_who_nothing_folds_into_relationships() {
    let mut relationships = Relationships::default();
    fold(
        &evicted(-0.8),
        &settings(),
        None,
        at(0.0),
        Some(&mut relationships),
        None,
    );
    assert!(relationships.is_empty());
}

#[test]
fn a_consolidation_of_zero_folds_nothing() {
    let mut places = PlaceFeelings::default();
    let nothing = EpisodeSettings {
        rate_per_second: RATE,
        consolidation: 0.0,
    };
    fold(
        &evicted(-0.8),
        &nothing,
        Some(&mut places),
        at(0.0),
        None,
        None,
    );
    assert_eq!(places.feeling(MILL, at(0.0)), 0.0);
}

// --- the remember system ---

fn world() -> (World, Schedule) {
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(kinds());
    world.insert_resource(geography());
    world.insert_resource(numbers());
    world.insert_resource(feelings());
    world.insert_resource(settings());
    world.insert_resource(Census::default());
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(witness.in_set(SENSES_SET).after("take_census"));
    schedule.add(remember.in_set(Part::Episodes.set_name()).after("witness"));
    schedule.build(&mut world).unwrap();
    (world, schedule)
}

fn npc(world: &mut World, region: RegionId) -> Entity {
    world.spawn((
        Whereabouts(region),
        Episodes::default(),
        PlaceFeelings::default(),
        Relationships::default(),
    ))
}

fn remembered(world: &World, npc: Entity) -> Vec<Episode> {
    world.get::<Episodes>(npc).unwrap().iter().collect()
}

#[test]
fn witnessing_a_memorable_event_makes_an_episode() {
    let (mut world, mut schedule) = world();
    let (witness_npc, elsewhere) = (npc(&mut world, MILL), npc(&mut world, MARKET));
    world.resource_mut::<GameTime>().unwrap().seconds = 250.0;
    world.send_message(Happened::of_kind(WOLF_ATTACK, MILL).about(WOLF));
    schedule.run(&mut world);

    let episodes = remembered(&world, witness_npc);
    assert_eq!(episodes.len(), 1);
    assert_eq!(episodes[0].what, Some(WOLF_ATTACK));
    assert_eq!(episodes[0].place, MILL);
    assert_eq!(episodes[0].who, Some(WOLF));
    assert!(close(episodes[0].felt, -0.8));
    assert!(close(episodes[0].intensity, 0.9));
    assert_eq!(episodes[0].when, 250.0);
    assert!(remembered(&world, elsewhere).is_empty(), "it wasn't there");
}

#[test]
fn an_event_with_no_salience_is_not_remembered() {
    let (mut world, mut schedule) = world();
    let ada = npc(&mut world, MILL);
    world.send_message(Happened::of_kind(BELL, MILL));
    schedule.run(&mut world);
    assert!(remembered(&world, ada).is_empty());
}

/// A sleeper remembers only what woke it.
#[test]
fn a_sleeper_remembers_only_an_event_that_wakes() {
    let (mut world, mut schedule) = world();
    let sleeper = npc(&mut world, MILL);
    world.sleep(sleeper);
    world.send_message(Happened::of_kind(FAIR, MILL));
    schedule.run(&mut world);
    assert!(remembered(&world, sleeper).is_empty());

    world.send_message(Happened::of_kind(WOLF_ATTACK, MILL));
    schedule.run(&mut world);
    assert_eq!(remembered(&world, sleeper).len(), 1);
}

/// The whole path: a mind full of faint memories of the market witnesses a wolf attack. The
/// faintest market memory is displaced and folds into its feeling about the market, and, being
/// about the wolf, into fear of the wolf.
#[test]
fn a_displaced_episode_folds_into_feeling() {
    let (mut world, mut schedule) = world();
    let wolf = world.spawn((Whereabouts(MARKET), WorldNumber(WOLF)));
    let ada = npc(&mut world, MILL);
    {
        let episodes = world.get_mut::<Episodes>(ada).unwrap();
        for kind in 10..18u16 {
            let intensity = if kind == 10 { 0.2 } else { 0.5 };
            episodes.admit(
                episode(kind, MARKET, Some(WOLF), -1.0, intensity, 0.0),
                0.0,
                RATE,
            );
        }
    }
    world.send_message(Happened::of_kind(WOLF_ATTACK, MILL).about(WOLF));
    schedule.run(&mut world);

    let episodes = remembered(&world, ada);
    assert_eq!(episodes.len(), 8);
    assert!(episodes.iter().any(|kept| kept.what == Some(WOLF_ATTACK)));
    assert!(
        !episodes
            .iter()
            .any(|kept| kept.what == Some(EventKindId(10)))
    );
    // The evicted one: intensity 0.2 x consolidation 0.5 x felt -1.
    let market = world
        .get::<PlaceFeelings>(ada)
        .unwrap()
        .feeling(MARKET, at(0.0));
    assert!(close(market, -0.1), "{market}");
    let fear = world
        .get::<Relationships>(ada)
        .unwrap()
        .toward(wolf)
        .unwrap()
        .fear;
    assert!(close(fear, 0.1), "{fear}");
}

#[test]
fn a_schedule_without_the_parts_resources_says_which_are_missing() {
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(remember);
    let problems = format!("{:?}", schedule.build(&mut world).unwrap_err());
    for resource in [
        "GameTime",
        "EventKinds",
        "Geography",
        "EpisodeSettings",
        "Census",
    ] {
        assert!(problems.contains(resource), "{resource}: {problems}");
    }
}

// --- how strong a memory of a place is now ---

/// Gossip asks a listener's episodes how strong its fright of a place still is. The component
/// remembers the fade rate it was last given, so it can say so on its own.
#[test]
fn the_strongest_fright_of_a_place_fades_at_the_rate_last_given() {
    let mut episodes = Episodes::default();
    assert_eq!(episodes.strongest_fright_at(MILL, 0.0), 0.0, "no memories");
    episodes.admit(episode(0, MILL, Some(WOLF), -0.8, 0.9, 0.0), 0.0, RATE);
    assert!(close(episodes.strongest_fright_at(MILL, 0.0), 0.9));
    // A half-life on, half as strong.
    assert!(close(episodes.strongest_fright_at(MILL, HALF_LIFE), 0.45));
    assert_eq!(
        episodes.strongest_fright_at(MARKET, 0.0),
        0.0,
        "another place"
    );
}

#[test]
fn only_a_frightening_memory_is_a_fright() {
    let mut episodes = Episodes::default();
    episodes.admit(episode(1, MARKET, None, 0.4, 0.8, 0.0), 0.0, RATE);
    assert_eq!(
        episodes.strongest_fright_at(MARKET, 0.0),
        0.0,
        "a fair is no fright"
    );
    episodes.admit(episode(0, MARKET, Some(WOLF), -0.5, 0.3, 0.0), 0.0, RATE);
    episodes.admit(episode(2, MARKET, None, -0.9, 0.6, 0.0), 0.0, RATE);
    assert!(
        close(episodes.strongest_fright_at(MARKET, 0.0), 0.6),
        "the stronger of the two"
    );
}
