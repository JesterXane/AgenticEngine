//! Living Minds Phase 1: the one an act is begun on stays to hear it (decided Nov 15,
//! `DECISIONS.md`, "acts on someone leaving"). An act may say it holds the one it is done to
//! (`holds` in the affordances document). While such an act is being done to a villager, the
//! villager does not set off, and one already walking stops until the act is done.

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::affordances::{AffordanceId, Affordances};
use engine_minds::data::{DataError, FeelingsSchema, KindId, WorldSchema};
use engine_minds::decisions::{
    DecisionSettings, Doing, Holding, Intent, act, decide, finish_on_time, hold, land_acts,
    show_doings,
};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy};
use engine_minds::feelings::{Drives, GameTime, Moods, SettledAt, Traits};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::{EntityNumber, EntityNumbers, KnownEntities, WorldNumber};
use engine_minds::places::Whereabouts;
use engine_minds::relationships::Relationships;
use engine_minds::senses::{Census, Kind, Percepts, SENSES_SET, perceive, show_minds, take_census};
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const HOME: RegionId = RegionId(0);
const AWAY: RegionId = RegionId(1);
const VILLAGER: KindId = KindId(0);
const WORD: AffordanceId = AffordanceId(0);
const CHEERFUL: usize = 1;

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(
        r#"{ "drives": [ { "name": "fed", "rate_per_second": 0 } ],
             "moods": [ { "name": "afraid", "rate_per_second": 0 },
                        { "name": "cheerful", "rate_per_second": 0 } ],
             "traits": ["bold"] }"#,
    )
    .unwrap()
}

fn world_schema() -> WorldSchema {
    WorldSchema::parse(r#"{ "kinds": [ { "name": "villager", "max": 8 } ] }"#).unwrap()
}

fn geography() -> Geography {
    Geography::parse(
        r#"{ "regions": [ { "name": "home" }, { "name": "away" } ],
             "links": [ { "between": ["home", "away"], "cost": 1 } ],
             "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap()
}

/// One act between two, eight seconds long, that cheers the one it is done to: a word. Its
/// appeal is so low that nobody chooses it; the tests put villagers in the middle of it.
fn a_word(holds: &str) -> String {
    format!(
        r#"{{ "affordances": [ {{ "action": "word", "offered_by": "villager", "seconds": 8,
            "to_them": {{ "moods": {{ "cheerful": 0.25 }} }}{holds},
            "appeal": {{ "base": -5 }} }} ] }}"#
    )
}

const HOLDS: &str = r#", "holds": true"#;

fn parsed(text: &str) -> Result<Affordances, Vec<DataError>> {
    Affordances::parse(text, &world_schema(), &feelings())
}

fn has(errors: &[DataError], path: &str) -> bool {
    errors
        .iter()
        .any(|error| error.document == "affordances" && error.path == path)
}

// --- the document ---

#[test]
fn an_act_may_say_it_holds_the_one_it_is_done_to() {
    let held = parsed(&a_word(HOLDS)).unwrap();
    assert!(held.get(WORD).unwrap().holds);
    assert!(held.holds());
    // A document that doesn't say reads as it always has: nobody is held.
    let plain = parsed(&a_word("")).unwrap();
    assert!(!plain.get(WORD).unwrap().holds);
    assert!(!plain.holds());
    let said_not = parsed(&a_word(r#", "holds": false"#)).unwrap();
    assert!(!said_not.holds());
}

#[test]
fn every_problem_in_holds_is_reported() {
    // Not true or false.
    let errors = parsed(&a_word(r#", "holds": 1"#)).unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert!(has(&errors, "affordances[0].holds"), "{errors:#?}");
    // On an act that reaches nobody there is nobody to hold.
    let alone = r#"{ "affordances": [ { "action": "rest", "offered_by": "villager", "seconds": 8,
        "drives": { "fed": 0.1 }, "holds": true } ] }"#;
    let errors = parsed(alone).unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert!(has(&errors, "affordances[0].holds"), "{errors:#?}");
    // Saying it does not hold is no problem there.
    let alone = alone.replace(r#""holds": true"#, r#""holds": false"#);
    assert!(parsed(&alone).is_ok());
}

// --- the world ---

/// The joining tests' decisions, with leaving joined so strongly that a villager who sees four
/// of five others on their way out is certain to follow: the journey scores -0.15 for the road
/// and 2 x (0.8 - 0.3) for the others, against 0.15 for doing nothing.
fn settings() -> DecisionSettings {
    DecisionSettings::parse_knowing(
        r#"{ "need": 1.4, "idle_score": 0.15, "idle_seconds": 6,
             "intent_temperature": 0.005, "target_temperature": 0.01,
             "place": 1, "travel": 0.15, "fear_detour": 8, "seconds_per_cost": 12,
             "joining_leaving": { "pull": 2, "point": 0.3 } }"#,
        &feelings(),
    )
    .unwrap_or_else(|errors| panic!("{errors:#?}"))
}

fn numbers() -> EntityNumbers {
    let (geography, schema) = (geography(), world_schema());
    let start = StartState::parse(r#"{ "entities": {} }"#, &schema, &geography).unwrap();
    EntityNumbers::new(&geography, &schema, &start)
}

fn world(acts: &str) -> (World, Schedule) {
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(settings());
    world.insert_resource(parsed(acts).unwrap_or_else(|errors| panic!("{errors:#?}")));
    world.insert_resource(feelings());
    world.insert_resource(numbers());
    world.insert_resource(geography());
    world.insert_resource(Census::default());
    world.insert_resource(Holding::default());
    world.insert_resource(Entropy::new(FixedEntropy::new(1), EntropySettings::default()).unwrap());
    let decisions = Part::Decisions.set_name();
    let mut schedule = Schedule::new();
    schedule.add(hold.in_set(decisions));
    schedule.add(finish_on_time.in_set(decisions).after("hold"));
    schedule.add(take_census.in_set(SENSES_SET).after("finish_on_time"));
    schedule.add(show_minds.in_set(SENSES_SET).after("take_census"));
    schedule.add(perceive.in_set(SENSES_SET).after("show_minds"));
    schedule.add(act.in_set(decisions).after("perceive"));
    schedule.add(land_acts.in_set(decisions).after("act"));
    schedule.add(show_doings.in_set(decisions).after("land_acts"));
    schedule.add(decide.in_set(decisions).after("show_doings"));
    schedule
        .build(&mut world)
        .unwrap_or_else(|problems| panic!("{problems:?}"));
    (world, schedule)
}

/// A villager at home doing this, who knows of both places. Regions are numbers 0 and 1, so
/// villagers are numbered from 2.
fn villager(world: &mut World, number: u32, doing: Doing) -> Entity {
    let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
    let mut known = KnownEntities::new(&numbers());
    known.learn(EntityNumber(0));
    known.learn(EntityNumber(1));
    let entity = world.spawn((
        Whereabouts(HOME),
        Kind(VILLAGER),
        WorldNumber(EntityNumber(number)),
        Percepts::default(),
        stream,
        Traits::default(),
        Drives::default(),
        SettledAt(0.0),
    ));
    world.insert(entity, Moods::default());
    world.insert(entity, Relationships::default());
    world.insert(entity, known);
    world.insert(entity, Intent::new(doing));
    entity
}

/// Plays game seconds `from..=to`, a step a second.
fn play(world: &mut World, schedule: &mut Schedule, from: u32, to: u32) {
    for second in from..=to {
        world.resource_mut::<GameTime>().unwrap().seconds = f64::from(second);
        schedule.run(world);
    }
}

fn doing(world: &World, npc: Entity) -> Doing {
    world.get::<Intent>(npc).unwrap().doing()
}

fn held(world: &World, npc: Entity) -> bool {
    world.get::<Intent>(npc).unwrap().held()
}

fn at(world: &World, npc: Entity) -> RegionId {
    world.get::<Whereabouts>(npc).unwrap().0
}

fn cheer(world: &World, npc: Entity) -> f32 {
    world.get::<Moods>(npc).unwrap().get(CHEERFUL)
}

fn word_with(target: Entity, since: f64) -> Doing {
    Doing::Acting {
        affordance: WORD,
        target,
        since,
    }
}

fn walking(since: f64) -> Doing {
    Doing::Going {
        to: AWAY,
        next: AWAY,
        since,
        seconds: 12.0,
    }
}

const IDLING: Doing = Doing::Idle { until: 1.0e9 };

/// Bob with nothing in hand, four villagers on their way out, and Ada in the middle of a word
/// with Bob. Returns the world after one step at game second 1, and Bob.
fn bob_among_leavers(acts: &str) -> (World, Entity) {
    let (mut world, mut schedule) = world(acts);
    let bob = villager(&mut world, 2, Doing::Undecided);
    for number in 3..7 {
        villager(&mut world, number, walking(0.0));
    }
    let ada = villager(&mut world, 7, IDLING);
    *world.get_mut::<Intent>(ada).unwrap() = Intent::new(word_with(bob, 0.0));
    play(&mut world, &mut schedule, 1, 1);
    (world, bob)
}

#[test]
fn someone_an_act_is_begun_on_does_not_set_off() {
    // As it always was: four of the five others are leaving, and Bob goes with them.
    let (world, bob) = bob_among_leavers(&a_word(""));
    assert!(!held(&world, bob));
    assert!(
        matches!(doing(&world, bob), Doing::Going { to: AWAY, .. }),
        "{:?}",
        doing(&world, bob)
    );
    // Ada's word holds him: he stays, and does nothing rather than go.
    let (world, bob) = bob_among_leavers(&a_word(HOLDS));
    assert!(held(&world, bob));
    assert!(
        matches!(doing(&world, bob), Doing::Idle { .. }),
        "{:?}",
        doing(&world, bob)
    );
}

/// Bob 12 seconds from away, having set off at 0, and Ada's eight-second word with him begun
/// at 0 too.
fn a_word_with_a_walker(acts: &str) -> (World, Schedule, Entity, Entity) {
    let (mut world, mut schedule) = world(acts);
    let bob = villager(&mut world, 2, walking(0.0));
    let ada = villager(&mut world, 3, word_with(bob, 0.0));
    // A step at the start, before any time has passed.
    play(&mut world, &mut schedule, 0, 0);
    (world, schedule, ada, bob)
}

#[test]
fn as_it_was_a_walker_walks_on_while_an_act_is_done_to_it() {
    let (mut world, mut schedule, ada, bob) = a_word_with_a_walker(&a_word(""));
    play(&mut world, &mut schedule, 1, 8);
    // Still at home when the word is done, so it lands: a walker counts where it left.
    assert_eq!(at(&world, bob), HOME);
    assert!((cheer(&world, bob) - 0.25).abs() < 1.0e-3);
    assert!(!held(&world, bob));
    // And he arrives when his twelve seconds are up.
    play(&mut world, &mut schedule, 9, 11);
    assert_eq!(at(&world, bob), HOME);
    play(&mut world, &mut schedule, 12, 12);
    assert_eq!(at(&world, bob), AWAY);
    let _ = ada;
}

#[test]
fn a_walker_an_act_is_begun_on_stops_until_it_is_done() {
    let (mut world, mut schedule, ada, bob) = a_word_with_a_walker(&a_word(HOLDS));
    play(&mut world, &mut schedule, 1, 7);
    assert!(held(&world, bob));
    assert!(matches!(doing(&world, ada), Doing::Acting { .. }));
    // The word is done at 8 and lands on him.
    play(&mut world, &mut schedule, 8, 8);
    assert!((cheer(&world, bob) - 0.25).abs() < 1.0e-3);
    assert_eq!(at(&world, bob), HOME);
    // He was held for the eight seconds, so his walk ends at 20 and not at 12.
    play(&mut world, &mut schedule, 9, 9);
    assert!(!held(&world, bob));
    play(&mut world, &mut schedule, 10, 19);
    assert_eq!(at(&world, bob), HOME);
    assert!(matches!(doing(&world, bob), Doing::Going { .. }));
    play(&mut world, &mut schedule, 20, 20);
    assert_eq!(at(&world, bob), AWAY);
}

#[test]
fn a_walker_is_held_until_the_last_act_on_it_is_done() {
    let (mut world, mut schedule, _ada, bob) = a_word_with_a_walker(&a_word(HOLDS));
    // Cicely begins a word with him at 4, which runs to 12.
    play(&mut world, &mut schedule, 1, 3);
    let cicely = villager(&mut world, 4, IDLING);
    *world.get_mut::<Intent>(cicely).unwrap() = Intent::new(word_with(bob, 4.0));
    play(&mut world, &mut schedule, 4, 12);
    // Both words have landed on him.
    assert!(
        (cheer(&world, bob) - 0.5).abs() < 1.0e-3,
        "{}",
        cheer(&world, bob)
    );
    assert_eq!(at(&world, bob), HOME);
    // Held for twelve seconds: his walk ends at 24.
    play(&mut world, &mut schedule, 13, 23);
    assert_eq!(at(&world, bob), HOME);
    play(&mut world, &mut schedule, 24, 24);
    assert_eq!(at(&world, bob), AWAY);
}

#[test]
fn where_no_act_holds_nobody_is_marked_and_no_time_is_kept() {
    let (mut world, mut schedule, _ada, bob) = a_word_with_a_walker(&a_word(""));
    play(&mut world, &mut schedule, 1, 5);
    assert!(!held(&world, bob));
    assert_eq!(*world.resource::<Holding>().unwrap(), Holding::default());
}
