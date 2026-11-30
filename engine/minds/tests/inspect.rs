//! Living Minds Phase 0 step 15: the mind inspector's headless half. `inspect` opens an NPC's
//! mind as plain data, as text lines and as JSON, and `survey_place_feelings` works out the
//! village's mean feeling about each region.

use engine_core::json;
use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::affordances::{AffordanceId, Affordances};
use engine_minds::beliefs::{BeliefRates, Beliefs};
use engine_minds::data::{FeelingsSchema, KindId, WorldSchema};
use engine_minds::decisions::{Candidate, Choice, DecisionSettings, Intent, chances, decide};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy};
use engine_minds::episodes::{Episode, EpisodeSettings, Episodes};
use engine_minds::events::{EventKindId, EventKinds};
use engine_minds::feelings::{Drives, GameTime, Moods, SettledAt, Traits};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::inspect::{INSPECTOR_SET, VillageFeelings, inspect, survey_place_feelings};
use engine_minds::known::{EntityNumbers, KnownEntities, WorldNumber};
use engine_minds::places::{PlaceFeelings, Whereabouts};
use engine_minds::relationships::{Regard, Relationships};
use engine_minds::senses::{Census, Kind, Percepts, SENSES_SET, Shown, perceive, take_census};
use engine_minds::start::StartState;
use engine_minds::tiers::MindTier;
use engine_minds::trace::ChoiceTrace;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const MARKET: RegionId = RegionId(0);
const MILL: RegionId = RegionId(1);
const FORD: RegionId = RegionId(2);
const STALL: KindId = KindId(1);
const EAT: AffordanceId = AffordanceId(0);
const WOLF_ATTACK: EventKindId = EventKindId(0);

fn geography() -> Geography {
    Geography::parse(
        r#"{
            "regions": [ { "name": "market" }, { "name": "mill" }, { "name": "ford" } ],
            "links": [ { "between": ["market", "mill"], "cost": 1 },
                       { "between": ["mill", "ford"], "cost": 1 } ],
            "place_feelings": { "rate_per_second": 0 }
        }"#,
    )
    .unwrap()
}

fn world_schema() -> WorldSchema {
    WorldSchema::parse(
        r#"{ "kinds": [ { "name": "villager", "max": 4 }, { "name": "stall", "max": 2 },
                        { "name": "beast", "max": 2 } ] }"#,
    )
    .unwrap()
}

/// The drive `fed` halves in a thousand game seconds; the mood and the trait don't fade.
fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(
        r#"{
            "drives": [ { "name": "fed", "half_life_seconds": 1000 } ],
            "moods": [ { "name": "afraid", "rate_per_second": 0 } ],
            "traits": ["bold"]
        }"#,
    )
    .unwrap()
}

fn numbers() -> EntityNumbers {
    let (geography, world) = (geography(), world_schema());
    let start = StartState::parse(
        r#"{ "entities": { "villager": ["ada", "bo"], "stall": ["bakery"], "beast": ["wolf"] },
             "homes": { "bakery": "market" } }"#,
        &world,
        &geography,
    )
    .unwrap();
    EntityNumbers::new(&geography, &world, &start)
}

fn affordances() -> Affordances {
    Affordances::parse(
        r#"{ "affordances": [
            { "action": "eat", "offered_by": "stall", "seconds": 300, "drives": { "fed": 0.6 } }
        ] }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap()
}

fn kinds() -> EventKinds {
    EventKinds::parse(
        r#"{ "events": [
            { "name": "wolf_attack", "place_feeling": -0.8, "salience": 0.9 }
        ] }"#,
        &feelings(),
    )
    .unwrap()
}

/// Episodes that don't fade, so a test can say what one's intensity is.
fn episodes() -> EpisodeSettings {
    EpisodeSettings {
        rate_per_second: 0.0,
        consolidation: 0.5,
    }
}

/// Temperatures so low the best choice is certain.
fn settings() -> DecisionSettings {
    DecisionSettings {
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
    }
}

/// A world with every document the inspector names things from.
fn world() -> World {
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(geography());
    world.insert_resource(numbers());
    world.insert_resource(feelings());
    world.insert_resource(affordances());
    world.insert_resource(kinds());
    world.insert_resource(episodes());
    world.insert_resource(settings());
    world.insert_resource(Census::default());
    world.insert_resource(Entropy::new(FixedEntropy::new(3), EntropySettings::default()).unwrap());
    world
}

fn set_time(world: &mut World, seconds: f64) {
    world.resource_mut::<GameTime>().unwrap().seconds = seconds;
}

fn named(name: &str) -> WorldNumber {
    WorldNumber(numbers().named(name).unwrap())
}

/// Ada, a villager in the market with nothing but a place and a name.
fn ada(world: &mut World) -> Entity {
    world.spawn((Whereabouts(MARKET), named("ada")))
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.01
}

// --- who and where ---

#[test]
fn a_missing_entity_has_no_view() {
    let mut world = world();
    let gone = ada(&mut world);
    world.despawn(gone);
    assert!(inspect(&world, gone).is_none());
}

#[test]
fn the_view_says_who_the_npc_is_and_where() {
    let mut world = world();
    let ada = ada(&mut world);
    let view = inspect(&world, ada).unwrap();
    assert_eq!(view.entity, ada);
    assert_eq!(view.name, "ada");
    assert_eq!(view.region.as_deref(), Some("market"));
    assert_eq!(view.tier, None, "the tier system hasn't run");
    assert!(!view.asleep);
}

/// An entity the game's data doesn't name goes by its handle.
#[test]
fn an_unnamed_entity_goes_by_its_handle() {
    let mut world = world();
    let stranger = world.spawn(Whereabouts(MILL));
    let view = inspect(&world, stranger).unwrap();
    assert_eq!(view.name, format!("entity {stranger}"));
    assert_eq!(view.region.as_deref(), Some("mill"));
}

/// A part an NPC doesn't have is simply absent from its view.
#[test]
fn a_view_has_only_the_parts_the_npc_has() {
    let mut world = world();
    let ada = ada(&mut world);
    let view = inspect(&world, ada).unwrap();
    assert!(view.drives.is_empty() && view.moods.is_empty() && view.traits.is_empty());
    assert!(view.places.is_empty() && view.relationships.is_empty());
    assert!(view.episodes.is_empty() && view.choices.is_empty() && view.perceives.is_empty());
    assert_eq!(view.doing, None);
    assert_eq!(view.known, None);
}

// --- feelings ---

/// The view is as of now: a drive last settled a half-life ago shows at half, and the component
/// itself is left as it was.
#[test]
fn feelings_are_shown_as_of_now() {
    let mut world = world();
    let ada = ada(&mut world);
    let mut drives = Drives::default();
    drives.set(0, 0.8);
    let mut moods = Moods::default();
    moods.set(0, 0.3);
    let mut traits = Traits::default();
    traits.set(0, 0.7);
    world.insert(ada, drives);
    world.insert(ada, moods);
    world.insert(ada, traits);
    world.insert(ada, SettledAt(0.0));
    set_time(&mut world, 1_000.0);

    let view = inspect(&world, ada).unwrap();
    assert_eq!(view.now, 1_000.0);
    assert_eq!(view.drives.len(), 1);
    assert_eq!(view.drives[0].0, "fed");
    assert!(close(view.drives[0].1, 0.4), "{}", view.drives[0].1);
    assert_eq!(view.moods, [("afraid".to_owned(), 0.3)]);
    assert_eq!(view.traits, [("bold".to_owned(), 0.7)]);
    assert_eq!(world.get::<Drives>(ada).unwrap().get(0), 0.8, "only read");
    assert_eq!(world.get::<SettledAt>(ada).unwrap().0, 0.0);
}

// --- places ---

#[test]
fn the_view_lists_the_regions_the_npc_knows_with_its_feelings() {
    let mut world = world();
    let ada = ada(&mut world);
    let numbers = numbers();
    let mut known = KnownEntities::new(&numbers);
    known.learn(numbers.of_region(MARKET).unwrap());
    known.learn(numbers.of_region(MILL).unwrap());
    known.learn(numbers.named("bakery").unwrap());
    let mut places = PlaceFeelings::default();
    places.set(MILL, -0.6, geography().at(0.0));
    world.insert(ada, known);
    world.insert(ada, places);

    let view = inspect(&world, ada).unwrap();
    assert_eq!(
        view.places.len(),
        2,
        "not the ford, which it has never heard of"
    );
    assert_eq!(view.places[0].region, MARKET);
    assert_eq!(view.places[0].name, "market");
    assert_eq!(view.places[0].feeling, 0.0);
    assert_eq!(view.places[1].region, MILL);
    assert!(close(view.places[1].feeling, -0.6));
    // Two regions and the bakery, of three regions and eight named or nameable entities.
    assert_eq!(view.known, Some((3, numbers.count() as usize)));
}

/// With no record of what it knows, a view lists the regions it has a feeling about.
#[test]
fn without_known_entities_the_view_lists_the_regions_it_feels_about() {
    let mut world = world();
    let ada = ada(&mut world);
    let mut places = PlaceFeelings::default();
    places.set(FORD, 0.5, geography().at(0.0));
    world.insert(ada, places);
    let view = inspect(&world, ada).unwrap();
    assert_eq!(view.places.len(), 1);
    assert_eq!(view.places[0].name, "ford");
    assert!(close(view.places[0].feeling, 0.5));
}

// --- relationships and episodes ---

#[test]
fn the_view_lists_relationships_by_name() {
    let mut world = world();
    let ada = ada(&mut world);
    let bo = world.spawn((Whereabouts(MARKET), named("bo")));
    let stranger = world.spawn(Whereabouts(MARKET));
    let mut relationships = Relationships::default();
    relationships.set(
        bo,
        Regard {
            trust: 0.6,
            affection: 0.4,
            fear: 0.0,
        },
    );
    relationships.set(
        stranger,
        Regard {
            trust: 0.1,
            affection: 0.0,
            fear: 0.7,
        },
    );
    world.insert(ada, relationships);

    let view = inspect(&world, ada).unwrap();
    assert_eq!(view.relationships.len(), 2);
    assert_eq!(view.relationships[0].who, "bo");
    assert!(close(view.relationships[0].regard.trust, 0.6));
    assert_eq!(view.relationships[1].who, format!("entity {stranger}"));
    assert!(close(view.relationships[1].regard.fear, 0.7));
}

#[test]
fn the_view_lists_episodes_in_words() {
    let mut world = world();
    let ada = ada(&mut world);
    let mut held = Episodes::default();
    held.admit(
        Episode {
            what: Some(WOLF_ATTACK),
            place: MILL,
            who: Some(numbers().named("wolf").unwrap()),
            felt: -0.8,
            intensity: 0.9,
            when: 0.0,
        },
        0.0,
        0.0,
    );
    held.admit(
        Episode {
            what: None,
            place: MARKET,
            who: None,
            felt: 0.2,
            intensity: 0.3,
            when: 0.0,
        },
        0.0,
        0.0,
    );
    world.insert(ada, held);

    let view = inspect(&world, ada).unwrap();
    assert_eq!(view.episodes.len(), 2);
    let wolf = &view.episodes[0];
    assert_eq!(wolf.what, "wolf_attack");
    assert_eq!(wolf.place, "mill");
    assert_eq!(wolf.who.as_deref(), Some("wolf"));
    assert!(close(wolf.felt, -0.8) && close(wolf.intensity, 0.9));
    let other = &view.episodes[1];
    assert_eq!(other.what, "a one-off");
    assert_eq!(other.who, None);
}

// --- what it is doing, and its choices ---

/// Ada with everything `decide` reads, hungry, beside the bakery.
fn deciding_world() -> (World, Schedule, Entity, Entity) {
    let mut world = world();
    let bakery = world.spawn((Whereabouts(MARKET), Kind(STALL), named("bakery")));
    let mut drives = Drives::default();
    drives.set(0, 0.2);
    let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
    let ada = world.spawn((
        Whereabouts(MARKET),
        named("ada"),
        Intent::default(),
        stream,
        Percepts::default(),
        drives,
        SettledAt(0.0),
        KnownEntities::new(&numbers()),
        ChoiceTrace::default(),
        MindTier::default(),
    ));
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(perceive.in_set(SENSES_SET).after("take_census"));
    schedule.add(decide.in_set(Part::Decisions.set_name()).after("perceive"));
    schedule.build(&mut world).unwrap();
    (world, schedule, ada, bakery)
}

#[test]
fn the_view_says_what_the_npc_is_doing_and_perceives() {
    let (mut world, mut schedule, ada, _bakery) = deciding_world();
    assert_eq!(
        inspect(&world, ada).unwrap().doing.as_deref(),
        Some("undecided")
    );
    set_time(&mut world, 2.0);
    schedule.run(&mut world);

    let view = inspect(&world, ada).unwrap();
    assert_eq!(view.doing.as_deref(), Some("eat with bakery, since 2.0 s"));
    assert_eq!(view.perceives, ["bakery"]);
}

#[test]
fn the_view_lists_the_last_choices_with_their_chances() {
    let (mut world, mut schedule, ada, _bakery) = deciding_world();
    set_time(&mut world, 2.0);
    schedule.run(&mut world);

    let view = inspect(&world, ada).unwrap();
    assert_eq!(view.choices.len(), 1);
    let choice = &view.choices[0];
    assert_eq!(choice.when, 2.0);
    assert_eq!(choice.chose, "eat with bakery");
    assert!(choice.chance > 0.99, "{}", choice.chance);
    assert_eq!(choice.candidates, 2);
    assert_eq!(choice.likeliest.len(), 2);
    assert_eq!(choice.likeliest[0].0, "eat with bakery");
    assert_eq!(choice.likeliest[1].0, "idle");
}

/// A journey and a target that is gone are still put in words.
#[test]
fn every_kind_of_choice_is_put_in_words() {
    let mut world = world();
    let ada = ada(&mut world);
    let gone = world.spawn((Whereabouts(MARKET), Kind(STALL)));
    world.despawn(gone);
    let candidates = [
        Candidate {
            choice: Choice::Go {
                to: FORD,
                next: MILL,
            },
            score: 0.5,
        },
        Candidate {
            choice: Choice::Do {
                affordance: EAT,
                target: gone,
            },
            score: 0.1,
        },
    ];
    let found = chances(&candidates, &affordances(), &settings());
    let mut trace = ChoiceTrace::default();
    trace.record(1.0, candidates[0].choice, &candidates, &found);
    world.insert(ada, trace);

    let view = inspect(&world, ada).unwrap();
    assert_eq!(view.choices[0].chose, "go to ford by mill");
    assert_eq!(
        view.choices[0].likeliest[1].0,
        format!("eat with entity {gone}")
    );
}

// --- as text and as JSON ---

/// What was chosen had some chance, however small: one that rounds to nothing is shown as
/// "under 1%", never as "0%". (The showcase's sixth still showed a villager's quarrel as a
/// choice of "0%"; its chance was 0.4%.) A candidate that wasn't chosen still rounds as before.
#[test]
fn a_choice_that_was_made_is_never_shown_at_nothing() {
    let (mut world, mut schedule, ada, _bakery) = deciding_world();
    set_time(&mut world, 2.0);
    schedule.run(&mut world);
    let mut view = inspect(&world, ada).unwrap();
    view.choices[0].chance = 0.0038605325;
    let text = view.lines().join("\n");
    assert!(
        text.contains("2.0 s: eat with bakery under 1% (of 2: eat with bakery 100%, idle 0%)"),
        "{text}"
    );
    let brief = view.brief();
    assert_eq!(
        brief.last().unwrap(),
        "last choice, at 2.0 s: eat with bakery under 1% (of 2)"
    );
    // Whatever rounds to a whole percentage is shown as ever.
    view.choices[0].chance = 0.006;
    assert!(
        view.brief()
            .last()
            .unwrap()
            .contains("eat with bakery 1% (of 2)")
    );
    view.choices[0].chance = 0.87;
    assert!(
        view.brief()
            .last()
            .unwrap()
            .contains("eat with bakery 87% (of 2)")
    );
}

#[test]
fn a_view_reads_as_lines_of_text() {
    let (mut world, mut schedule, ada, _bakery) = deciding_world();
    set_time(&mut world, 2.0);
    schedule.run(&mut world);
    let lines = inspect(&world, ada).unwrap().lines();
    let text = lines.join("\n");
    assert_eq!(lines[0], "ada, in market, no tier, awake");
    assert!(
        text.contains("doing: eat with bakery, since 2.0 s"),
        "{text}"
    );
    assert!(text.contains("drives: fed 0.20"), "{text}");
    assert!(text.contains("perceives: bakery"), "{text}");
    // Perceiving is how it came to know of the market it stands in and the bakery it sees.
    assert!(text.contains("knows: 2 of 11 (18%)"), "{text}");
    assert!(
        text.contains("2.0 s: eat with bakery 100% (of 2: eat with bakery 100%, idle 0%)"),
        "{text}"
    );
    assert!(
        lines.iter().all(|line| line.is_ascii()),
        "a baked font draws these"
    );
}

// --- beliefs ---

/// Ada, who saw Bo 0.6 afraid and 0.4 fed at ten seconds, and not since.
fn ada_who_saw_bo(world: &mut World) -> Entity {
    let ada = ada(world);
    let mut shown = Shown::NOTHING;
    shown.moods[0] = 0.6;
    shown.drives[0] = 0.4;
    let mut beliefs = Beliefs::default();
    beliefs.see(&[(named("bo").0, shown)], 10.0, &BeliefRates::STILL);
    beliefs.see(&[], 10.0, &BeliefRates::STILL);
    world.insert(ada, beliefs);
    ada
}

#[test]
fn the_view_lists_what_the_npc_believes_of_others() {
    let mut world = world();
    let ada = ada_who_saw_bo(&mut world);
    set_time(&mut world, 106.0);
    let view = inspect(&world, ada).unwrap();
    assert_eq!(view.beliefs.len(), 1);
    let of_bo = &view.beliefs[0];
    assert_eq!(of_bo.who, "bo");
    assert_eq!(of_bo.since, 96.0);
    assert_eq!(of_bo.moods.len(), 1);
    assert_eq!(of_bo.moods[0].0, "afraid");
    assert!(close(of_bo.moods[0].1, 0.6));
    assert_eq!(of_bo.needs[0].0, "fed");
    assert!(close(of_bo.needs[0].1, 0.4));
    // In words, and as JSON.
    let lines = view.lines();
    let at = lines.iter().position(|line| line == "beliefs:").unwrap();
    assert_eq!(lines[at + 1], "  bo, seen 96 s ago: afraid 0.60; fed 0.40");
    let parsed = json::parse(&view.to_json()).unwrap();
    let beliefs = parsed
        .get("beliefs")
        .and_then(|held| held.as_array())
        .unwrap();
    assert_eq!(beliefs.len(), 1);
    assert_eq!(
        beliefs[0].get("who").and_then(|who| who.as_str()),
        Some("bo")
    );
    assert_eq!(
        beliefs[0]
            .get("seen_seconds_ago")
            .and_then(|ago| ago.as_u64()),
        Some(96)
    );
}

#[test]
fn a_believed_mood_is_shown_as_it_has_faded() {
    // The same, in a world whose fear has a half-life of 96 seconds and whose minds hold
    // beliefs: a half-life after the sighting, half as afraid.
    let mut world = world();
    world.insert_resource(
        FeelingsSchema::parse(
            r#"{ "drives": [ { "name": "fed", "half_life_seconds": 1000 } ],
                 "moods": [ { "name": "afraid", "half_life_seconds": 96 } ],
                 "traits": ["bold"],
                 "beliefs": { "linger_half_seconds": 30 } }"#,
        )
        .unwrap(),
    );
    let ada = ada_who_saw_bo(&mut world);
    set_time(&mut world, 106.0);
    let view = inspect(&world, ada).unwrap();
    assert!(close(view.beliefs[0].moods[0].1, 0.3));
    assert!(close(view.beliefs[0].needs[0].1, 0.4));
}

#[test]
fn a_mind_without_the_part_has_no_beliefs_to_list() {
    let mut world = world();
    let ada = ada(&mut world);
    let view = inspect(&world, ada).unwrap();
    assert!(view.beliefs.is_empty());
    assert!(!view.lines().iter().any(|line| line == "beliefs:"));
}

#[test]
fn a_view_reads_as_json() {
    let (mut world, mut schedule, ada, _bakery) = deciding_world();
    set_time(&mut world, 2.0);
    schedule.run(&mut world);
    let text = inspect(&world, ada).unwrap().to_json();
    let parsed = json::parse(&text).unwrap_or_else(|error| panic!("{error:?} in {text}"));
    assert_eq!(
        parsed.get("name").and_then(|name| name.as_str()),
        Some("ada")
    );
    assert_eq!(
        parsed.get("region").and_then(|region| region.as_str()),
        Some("market")
    );
    assert_eq!(
        parsed.get("asleep").and_then(|asleep| asleep.as_bool()),
        Some(false)
    );
    assert_eq!(
        parsed.get("doing").and_then(|doing| doing.as_str()),
        Some("eat with bakery, since 2.0 s")
    );
    let drives = parsed
        .get("drives")
        .and_then(|drives| drives.as_object())
        .unwrap();
    assert_eq!(drives[0].0, "fed");
    let choices = parsed
        .get("choices")
        .and_then(|choices| choices.as_array())
        .unwrap();
    assert_eq!(choices.len(), 1);
    assert_eq!(
        choices[0].get("chose").and_then(|chose| chose.as_str()),
        Some("eat with bakery")
    );
    for key in [
        "tier",
        "moods",
        "traits",
        "places",
        "relationships",
        "beliefs",
        "episodes",
        "perceives",
    ] {
        assert!(parsed.get(key).is_some(), "no {key} in {text}");
    }
}

// --- the village's mean ---

fn feeling_npc(world: &mut World, region: RegionId, feeling: f32) -> Entity {
    let mut places = PlaceFeelings::default();
    places.set(region, feeling, geography().at(0.0));
    world.spawn((Whereabouts(MARKET), places))
}

fn surveying(world: &mut World) -> Schedule {
    world.insert_resource(VillageFeelings::default());
    let mut schedule = Schedule::new();
    schedule.add(survey_place_feelings.in_set(INSPECTOR_SET));
    schedule.build(world).unwrap();
    schedule
}

/// Each region's mean is over every NPC that has place feelings, sleepers included, and one with
/// no feeling about the region counts as 0 (the owner's choice, Nov 13: the village's heat
/// should deepen as a fear spreads, where a mean over only those who have a feeling is deepest
/// when the fewest know). A region nobody has a feeling about has none.
#[test]
fn the_survey_gives_each_regions_mean_feeling_over_everyone() {
    let mut world = world();
    feeling_npc(&mut world, MILL, -0.8);
    feeling_npc(&mut world, MILL, -0.4);
    let sleeper = feeling_npc(&mut world, MILL, -0.6);
    feeling_npc(&mut world, MARKET, 0.5);
    world.sleep(sleeper);
    let mut schedule = surveying(&mut world);
    schedule.run(&mut world);

    let village = world.resource::<VillageFeelings>().unwrap();
    assert_eq!(village.surveyed(), 4);
    // Three of the four fear the mill; the fourth counts as 0.
    assert!(
        close(village.mean(MILL).unwrap(), -0.45),
        "{:?}",
        village.mean(MILL)
    );
    assert_eq!(village.feeling(MILL), 3, "the sleeper counts");
    assert!(
        close(village.mean(MARKET).unwrap(), 0.125),
        "{:?}",
        village.mean(MARKET)
    );
    assert_eq!(village.mean(FORD), None);
    assert_eq!(village.feeling(FORD), 0);
}

/// A fear that spreads deepens the village's mean: the same fright in more heads.
#[test]
fn the_villages_mean_deepens_as_more_npcs_share_a_fear() {
    let mut world = world();
    feeling_npc(&mut world, MILL, -0.8);
    let hearers: Vec<Entity> = (0..3)
        .map(|_| world.spawn((Whereabouts(MARKET), PlaceFeelings::default())))
        .collect();
    let mut schedule = surveying(&mut world);
    schedule.run(&mut world);
    let one_afraid = world.resource::<VillageFeelings>().unwrap().mean(MILL);
    assert!(close(one_afraid.unwrap(), -0.2), "{one_afraid:?}");

    for hearer in hearers {
        let at = geography().at(0.0);
        world
            .get_mut::<PlaceFeelings>(hearer)
            .unwrap()
            .set(MILL, -0.4, at);
    }
    schedule.run(&mut world);
    let all_afraid = world.resource::<VillageFeelings>().unwrap().mean(MILL);
    assert!(close(all_afraid.unwrap(), -0.5), "{all_afraid:?}");
}

/// An NPC with no place feelings at all isn't part of the village's mean.
#[test]
fn an_npc_without_place_feelings_is_not_surveyed() {
    let mut world = world();
    feeling_npc(&mut world, MILL, -0.8);
    world.spawn(Whereabouts(MARKET));
    let mut schedule = surveying(&mut world);
    schedule.run(&mut world);
    let village = world.resource::<VillageFeelings>().unwrap();
    assert_eq!(village.surveyed(), 1);
    assert!(close(village.mean(MILL).unwrap(), -0.8));
}

/// The survey is as of now: feelings that fade are read faded.
#[test]
fn the_survey_reads_feelings_as_of_now() {
    let mut world = world();
    let fading = Geography::parse(
        r#"{ "regions": [ { "name": "market" }, { "name": "mill" }, { "name": "ford" } ],
             "links": [], "place_feelings": { "half_life_seconds": 100 } }"#,
    )
    .unwrap();
    let mut places = PlaceFeelings::default();
    places.set(MILL, -0.8, fading.at(0.0));
    world.spawn((Whereabouts(MARKET), places));
    world.insert_resource(fading);
    let mut schedule = surveying(&mut world);
    set_time(&mut world, 100.0);
    schedule.run(&mut world);
    let village = world.resource::<VillageFeelings>().unwrap();
    assert!(
        close(village.mean(MILL).unwrap(), -0.4),
        "{:?}",
        village.mean(MILL)
    );
}

/// A player has no name in the game's data, and "entity 10v0" tells a reader nothing.
#[test]
fn a_perceived_player_is_called_a_player() {
    let (mut world, mut schedule, ada, _bakery) = deciding_world();
    world.spawn((Whereabouts(MARKET), engine_minds::senses::Player));
    schedule.run(&mut world);
    let view = inspect(&world, ada).unwrap();
    assert!(
        view.perceives.contains(&"a player".to_owned()),
        "{:?}",
        view.perceives
    );
    assert!(view.perceives.contains(&"bakery".to_owned()));
}

// --- a long view, in words ---

/// A mind that knows many people: in words the view lists the first six it holds a regard for
/// and the five beliefs longest unrefreshed, and counts the rest. As JSON it has them all.
#[test]
fn in_words_a_long_view_lists_a_few_and_counts_the_rest() {
    let mut world = world();
    let ada = ada(&mut world);
    let mut relationships = Relationships::default();
    let mut beliefs = Beliefs::default();
    for index in 0..9u32 {
        let other = world.spawn((Whereabouts(MARKET),));
        relationships.set(
            other,
            Regard {
                trust: 0.1 * (index + 1) as f32,
                affection: 0.0,
                fear: 0.0,
            },
        );
    }
    // Eight beliefs, of numbers 100 to 107, seen at 10, 20, ... 80 seconds.
    for index in 0..8u32 {
        let who = engine_minds::known::EntityNumber(100 + index);
        let when = f64::from(10 * (index + 1));
        beliefs.see(&[(who, Shown::NOTHING)], when, &BeliefRates::STILL);
        beliefs.see(&[], when, &BeliefRates::STILL);
    }
    world.insert(ada, relationships);
    world.insert(ada, beliefs);
    set_time(&mut world, 100.0);
    let view = inspect(&world, ada).unwrap();
    assert_eq!((view.relationships.len(), view.beliefs.len()), (9, 8));
    let lines = view.lines();
    let after = |title: &str| -> Vec<&String> {
        let at = lines.iter().position(|line| line == title).unwrap();
        lines[at + 1..]
            .iter()
            .take_while(|line| line.starts_with("  "))
            .collect()
    };
    let listed = after("relationships:");
    assert_eq!(listed.len(), 7, "{listed:#?}");
    assert!(listed[0].contains("trust 0.10") && listed[5].contains("trust 0.60"));
    assert_eq!(listed[6], "  and 3 more");
    let believed = after("beliefs:");
    assert_eq!(believed.len(), 6, "{believed:#?}");
    // The one seen longest ago first: number 100, 90 seconds ago; then 80, 70, 60 and 50.
    assert!(
        believed[0].starts_with("  number 100, seen 90 s ago"),
        "{}",
        believed[0]
    );
    assert!(
        believed[4].starts_with("  number 104, seen 50 s ago"),
        "{}",
        believed[4]
    );
    assert_eq!(believed[5], "  and 3 more");
    // Nothing is left out of the JSON.
    let parsed = json::parse(&view.to_json()).unwrap();
    let count = |key: &str| {
        parsed
            .get(key)
            .and_then(|held| held.as_array())
            .unwrap()
            .len()
    };
    assert_eq!((count("relationships"), count("beliefs")), (9, 8));
}

// --- the short form ---

/// Bess, as the showcase's panel has to show her: a child comforting someone, who has a regard
/// for five, holds five beliefs and eight memories, and perceives sixteen.
fn a_full_mind() -> engine_minds::inspect::MindView {
    use engine_minds::inspect::{
        BeliefView, ChoiceView, EpisodeView, MindView, PlaceView, RelationshipView,
    };
    let entity = World::new().spawn((Whereabouts(MARKET),));
    let named = |values: &[(&str, f32)]| -> Vec<(String, f32)> {
        values
            .iter()
            .map(|&(name, value)| (name.to_owned(), value))
            .collect()
    };
    let regard = |who: &str, trust: f32, affection: f32| RelationshipView {
        who: who.to_owned(),
        regard: Regard {
            trust,
            affection,
            fear: 0.0,
        },
    };
    let belief = |who: &str, since: f64, afraid: f32, fed: f32| BeliefView {
        who: who.to_owned(),
        since,
        moods: named(&[("afraid", afraid), ("cheerful", 0.02)]),
        needs: named(&[
            ("fed", fed),
            ("rested", 0.9),
            ("busy", 0.8),
            ("company", 0.7),
        ]),
    };
    MindView {
        entity,
        name: "bess".to_owned(),
        region: Some("market".to_owned()),
        tier: Some(engine_minds::tiers::Tier::Near),
        asleep: false,
        now: 253.0,
        pace: Some(engine_minds::pace::Pace::new(1.0, 2.0, 2.0, 2.0)),
        temperament: Some(("self-denying".to_owned(), "temperament".to_owned())),
        doing: Some("comfort with peter, since 250.5 s".to_owned()),
        outcome: None,
        drives: named(&[
            ("fed", 0.68),
            ("rested", 0.68),
            ("busy", 0.83),
            ("company", 0.99),
        ]),
        moods: named(&[("afraid", 0.02), ("cheerful", 0.37)]),
        traits: named(&[("bold", 0.2), ("sociable", 0.5)]),
        places: vec![
            PlaceView {
                region: MARKET,
                name: "market".to_owned(),
                feeling: 0.25,
            },
            PlaceView {
                region: MILL,
                name: "mill".to_owned(),
                feeling: -0.13,
            },
            PlaceView {
                region: FORD,
                name: "ford".to_owned(),
                feeling: 0.0,
            },
        ],
        relationships: vec![
            regard("edith", 0.21, 0.16),
            regard("bridget", 0.45, 0.44),
            regard("anne", 0.11, 0.09),
            regard("wat", 0.28, 0.24),
            regard("walter", 0.16, 0.11),
        ],
        beliefs: vec![
            belief("isaac", 6.0, 0.05, 0.93),
            belief("anne", 3.0, 0.04, 0.22),
            belief("peter", 3.0, 0.96, 0.43),
            belief("john", 3.0, 0.0, 0.95),
            belief("simon", 3.0, 0.3, 0.67),
        ],
        episodes: (0..8)
            .map(|index| EpisodeView {
                what: if index == 0 {
                    "heard_kindness"
                } else {
                    "saw_kindness"
                }
                .to_owned(),
                place: "market".to_owned(),
                who: Some(if index == 0 { "matthew" } else { "ellen" }.to_owned()),
                felt: 0.05,
                intensity: 0.2,
            })
            .collect(),
        known: Some((27, 76)),
        perceives: (0..16).map(|index| format!("villager{index}")).collect(),
        // Newest first, as the trace lists them.
        choices: vec![
            ChoiceView {
                when: 250.5,
                chose: "comfort with peter".to_owned(),
                chance: 0.87,
                likeliest: named(&[("comfort with peter", 0.87), ("talk with anne", 0.05)]),
                candidates: 30,
            },
            ChoiceView {
                when: 240.1,
                chose: "idle".to_owned(),
                chance: 0.5,
                likeliest: named(&[("idle", 0.5), ("talk with anne", 0.3)]),
                candidates: 12,
            },
        ],
        gatherings: Vec::new(),
    }
}

/// The short form is for a panel that has to fit a screen: a row a fact, the three it is
/// fondest of and the three it believes most stirred, every memory, and counts for the rest.
#[test]
fn the_short_form_fits_a_panel() {
    let view = a_full_mind();
    let brief = view.brief();
    assert_eq!(
        brief,
        [
            "bess, in market, near, awake",
            "doing: comfort with peter, since 250.5 s",
            "pace: drives x1.00, moods x2.00, places x2.00, memories x2.00",
            "trait: self-denying (temperament); bold 0.20, sociable 0.50",
            "drives: fed 0.68, rested 0.68, busy 0.83, company 0.99",
            "moods: afraid 0.02, cheerful 0.37",
            "places: market +0.25, mill -0.13",
            "relationships:",
            "  bridget: trust 0.45, affection 0.44, fear 0.00",
            "  wat: trust 0.28, affection 0.24, fear 0.00",
            "  edith: trust 0.21, affection 0.16, fear 0.00",
            "  and 2 more",
            "beliefs:",
            "  peter, seen 3 s ago: afraid 0.96; fed 0.43",
            "  simon, seen 3 s ago: afraid 0.30",
            "  isaac, seen 6 s ago: afraid 0.05",
            "  and 2 more",
            "episodes:",
            "  heard_kindness about matthew: felt +0.05, intensity 0.20",
            "  saw_kindness about ellen: felt +0.05, intensity 0.20",
            "  saw_kindness about ellen: felt +0.05, intensity 0.20",
            "  saw_kindness about ellen: felt +0.05, intensity 0.20",
            "  saw_kindness about ellen: felt +0.05, intensity 0.20",
            "  saw_kindness about ellen: felt +0.05, intensity 0.20",
            "  saw_kindness about ellen: felt +0.05, intensity 0.20",
            "  saw_kindness about ellen: felt +0.05, intensity 0.20",
            "knows: 27 of 76 (36%); perceives 16",
            "last choice, at 250.5 s: comfort with peter 87% (of 30)",
        ]
    );
    // Thirty rows of sixty-two characters fit the showcase's panel.
    assert!(brief.len() <= 30);
    assert!(brief.iter().all(|row| row.len() <= 62), "{brief:#?}");
    assert!(brief.iter().all(|row| row.is_ascii()));
    // The long form still has everything it had.
    assert!(view.lines().len() > brief.len());
}

/// What the short form does with a mind that has little: nothing is counted that isn't there.
#[test]
fn the_short_form_of_a_mind_with_little() {
    let mut world = world();
    let ada = ada(&mut world);
    let brief = inspect(&world, ada).unwrap().brief();
    assert_eq!(brief, ["ada, in market, no tier, awake"]);
    // Someone believed calm and in want of nothing, and a memory about nobody.
    let mut view = a_full_mind();
    view.relationships.truncate(3);
    view.beliefs.truncate(4);
    view.beliefs.remove(2);
    view.beliefs[0].moods[0].1 = 0.0;
    view.episodes.truncate(1);
    view.episodes[0].who = None;
    view.perceives.clear();
    view.temperament = None;
    view.choices.clear();
    let brief = view.brief();
    assert!(
        brief.contains(&"traits: bold 0.20, sociable 0.50".to_owned()),
        "{brief:#?}"
    );
    assert!(
        brief.contains(&"  john, seen 3 s ago: calm, in want of nothing".to_owned()),
        "{brief:#?}"
    );
    assert!(
        brief.contains(&"  anne, seen 3 s ago: fed 0.22".to_owned()),
        "{brief:#?}"
    );
    assert!(
        brief.contains(&"  heard_kindness: felt +0.05, intensity 0.20".to_owned()),
        "{brief:#?}"
    );
    assert!(
        brief.contains(&"knows: 27 of 76 (36%); perceives nobody".to_owned()),
        "{brief:#?}"
    );
    assert!(
        !brief.iter().any(|row| row.starts_with("  and ")),
        "{brief:#?}"
    );
    assert!(
        !brief.iter().any(|row| row.starts_with("last choice")),
        "{brief:#?}"
    );
}
