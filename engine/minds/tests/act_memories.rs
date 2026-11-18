//! Living Minds Phase 1 step 2d, build 3, first part: memories of acts. An act may say what
//! each of the two remembers of it (`remember.mine` and `remember.theirs`, each an event kind),
//! and which memories of the other it clears (`eases`). `land_acts` passes what was lived to
//! `remember`, which lays the memory down in that villager alone
//! (`DECISIONS.md`, "organic events, build 3").

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::affordances::{AffordanceId, Affordances};
use engine_minds::data::{DataError, FeelingsSchema, KindId, WorldSchema};
use engine_minds::decisions::{DecisionSettings, Intent, act, decide, finish_on_time, land_acts};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy};
use engine_minds::episodes::{Episode, EpisodeSettings, Episodes, remember, remember_acts};
use engine_minds::events::{EventKindId, EventKinds};
use engine_minds::feelings::{Drives, GameTime, Moods, SettledAt};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::{EntityNumber, EntityNumbers, WorldNumber};
use engine_minds::places::Whereabouts;
use engine_minds::relationships::Relationships;
use engine_minds::senses::{Census, Kind, Percepts, SENSES_SET, perceive, show_minds, take_census};
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const HOME: RegionId = RegionId(0);
const AWAY: RegionId = RegionId(1);
const VILLAGER: KindId = KindId(0);
const AFRAID: usize = 0;

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(
        r#"{
            "drives": [ { "name": "fed", "rate_per_second": 0 },
                        { "name": "company", "rate_per_second": 0 } ],
            "moods": [ { "name": "afraid", "rate_per_second": 0 },
                       { "name": "cheerful", "rate_per_second": 0 } ],
            "traits": []
        }"#,
    )
    .unwrap()
}

fn world_schema() -> WorldSchema {
    WorldSchema::parse(r#"{ "kinds": [ { "name": "villager", "max": 4 } ] }"#).unwrap()
}

fn geography() -> Geography {
    Geography::parse(
        r#"{ "regions": [ { "name": "home" }, { "name": "away" } ], "links": [],
             "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap()
}

/// What an act is remembered as. The strengths are the owner's (Nov 14); how each felt is mine.
const EVENTS: &str = r#"{ "events": [
    { "name": "comforted", "place_feeling": 0.3, "salience": 0.5 },
    { "name": "gave_comfort", "salience": 0.3 },
    { "name": "was_wronged", "place_feeling": -0.4, "salience": 0.7 },
    { "name": "quarrelled", "place_feeling": -0.2, "salience": 0.5 },
    { "name": "made_up", "place_feeling": 0.2, "salience": 0.4 },
    { "name": "wolf_attack", "place_feeling": -0.9, "salience": 0.9 }
] }"#;

const COMFORTED: EventKindId = EventKindId(0);
const GAVE_COMFORT: EventKindId = EventKindId(1);
const WAS_WRONGED: EventKindId = EventKindId(2);
const QUARRELLED: EventKindId = EventKindId(3);
const MADE_UP: EventKindId = EventKindId(4);
const WOLF_ATTACK: EventKindId = EventKindId(5);

fn kinds() -> EventKinds {
    EventKinds::parse(EVENTS, &feelings()).unwrap()
}

/// Comforting, pulled by the other's fear (twice as hard as in the village, so that fear alone
/// outscores idling here); and making up, which nobody is drawn to unasked.
const ACTS: &str = r#"{ "affordances": [
    { "action": "comfort", "offered_by": "villager", "seconds": 8,
      "to_them": { "moods": { "afraid": -0.3 } },
      "remember": { "mine": "gave_comfort", "theirs": "comforted" },
      "appeal": { "base": -0.6, "their_moods": { "afraid": 2.0 } } },
    { "action": "make_up", "offered_by": "villager", "seconds": 8,
      "to_them": { "moods": { "cheerful": 0.1 } },
      "remember": { "mine": "made_up", "theirs": "made_up" },
      "eases": ["was_wronged", "quarrelled"],
      "appeal": { "base": -5 } }
] }"#;

const COMFORT: AffordanceId = AffordanceId(0);
const MAKE_UP: AffordanceId = AffordanceId(1);

/// The acts read and linked to the event kinds they name.
fn linked(text: &str) -> Affordances {
    let mut acts = Affordances::parse(text, &world_schema(), &feelings())
        .unwrap_or_else(|errors| panic!("{errors:#?}"));
    acts.link(&kinds())
        .unwrap_or_else(|errors| panic!("{errors:#?}"));
    acts
}

fn settings() -> DecisionSettings {
    DecisionSettings {
        need: 1.4,
        idle_score: 0.15,
        idle_seconds: 6.0,
        intent_temperature: 0.01,
        target_temperature: 0.01,
        place: 1.0,
        travel: 0.15,
        fear_detour: 8.0,
        seconds_per_cost: 12.0,
        joining_leaving: None,
        breaking_off: None,
        travel_per_tile: 0.0,
        keep_to_destination: false,
        turn_away_seconds: 0.0,
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1.0e-3
}

fn has(errors: &[DataError], path: &str) -> bool {
    errors
        .iter()
        .any(|error| error.document == "affordances" && error.path == path)
}

// --- the affordances document ---

#[test]
fn an_act_may_say_what_each_of_the_two_remembers() {
    let acts = linked(ACTS);
    let comfort = acts.get(COMFORT).unwrap();
    let mine = comfort.remember_mine.as_ref().unwrap();
    assert_eq!(mine.name, "gave_comfort");
    assert_eq!(mine.kind, Some(GAVE_COMFORT));
    let theirs = comfort.remember_theirs.as_ref().unwrap();
    assert_eq!(
        (theirs.name.as_str(), theirs.kind),
        ("comforted", Some(COMFORTED))
    );
    assert!(comfort.eases.is_empty());
    let make_up = acts.get(MAKE_UP).unwrap();
    let eased: Vec<_> = make_up.eases.iter().map(|named| named.kind).collect();
    assert_eq!(eased, [Some(WAS_WRONGED), Some(QUARRELLED)]);
    assert!(make_up.reaches_other());
}

#[test]
fn before_it_is_linked_an_act_names_its_memories_and_no_more() {
    let acts = Affordances::parse(ACTS, &world_schema(), &feelings()).unwrap();
    let comfort = acts.get(COMFORT).unwrap();
    assert_eq!(comfort.remember_mine.as_ref().unwrap().name, "gave_comfort");
    assert_eq!(comfort.remember_mine.as_ref().unwrap().kind, None);
}

#[test]
fn an_act_that_only_leaves_a_memory_still_reaches_the_other() {
    let acts = linked(
        r#"{ "affordances": [
            { "action": "nod", "offered_by": "villager", "seconds": 1,
              "remember": { "theirs": "comforted" } },
            { "action": "talk", "offered_by": "villager", "seconds": 6 }
        ] }"#,
    );
    assert!(acts.get(AffordanceId(0)).unwrap().reaches_other());
    assert!(acts.get(AffordanceId(0)).unwrap().remember_mine.is_none());
    assert!(!acts.get(AffordanceId(1)).unwrap().reaches_other());
}

#[test]
fn every_problem_in_what_an_act_remembers_is_reported() {
    let errors = Affordances::parse(
        r#"{ "affordances": [
            { "action": "act", "offered_by": "villager", "seconds": 8,
              "remember": { "mine": 3, "theirs": "", "ours": "x" },
              "eases": ["was_wronged", 7] },
            { "action": "other", "offered_by": "villager", "seconds": 8,
              "remember": "all of it", "eases": "everything" }
        ] }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap_err();
    for path in [
        "affordances[0].remember.mine",
        "affordances[0].remember.theirs",
        "affordances[0].remember.ours",
        "affordances[0].eases[1]",
        "affordances[1].remember",
        "affordances[1].eases",
    ] {
        assert!(has(&errors, path), "nothing at {path}: {errors:#?}");
    }
    assert_eq!(errors.len(), 6, "{errors:#?}");
}

#[test]
fn a_memory_no_event_kind_has_is_a_problem_when_linked() {
    let mut acts = Affordances::parse(
        r#"{ "affordances": [
            { "action": "act", "offered_by": "villager", "seconds": 8,
              "remember": { "mine": "gave_comfort", "theirs": "petted" },
              "eases": ["grudge", "quarrelled"] }
        ] }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap();
    let errors = acts.link(&kinds()).unwrap_err();
    assert_eq!(errors.len(), 2, "{errors:#?}");
    assert!(
        has(&errors, "affordances[0].remember.theirs"),
        "{errors:#?}"
    );
    assert!(has(&errors, "affordances[0].eases[0]"), "{errors:#?}");
    assert!(errors[0].message.contains("petted"), "{:?}", errors[0]);
}

// --- forgetting ---

fn episode(what: EventKindId, who: u32, intensity: f32) -> Episode {
    Episode {
        what: Some(what),
        place: HOME,
        who: Some(EntityNumber(who)),
        felt: 0.0,
        intensity,
        when: 0.0,
    }
}

#[test]
fn memories_of_one_kind_about_one_person_can_be_forgotten() {
    let mut episodes = Episodes::default();
    episodes.admit(episode(WAS_WRONGED, 7, 0.7), 0.0, 0.0);
    episodes.admit(episode(WAS_WRONGED, 8, 0.6), 0.0, 0.0);
    episodes.admit(episode(QUARRELLED, 7, 0.5), 0.0, 0.0);
    assert!(episodes.forget_about(EntityNumber(7), WAS_WRONGED));
    assert_eq!(episodes.len(), 2);
    // The same wrong by someone else, and another memory of the same person, are kept.
    let kept: Vec<_> = episodes.iter().map(|held| (held.what, held.who)).collect();
    assert_eq!(
        kept,
        [
            (Some(WAS_WRONGED), Some(EntityNumber(8))),
            (Some(QUARRELLED), Some(EntityNumber(7)))
        ]
    );
    assert!(
        !episodes.forget_about(EntityNumber(7), WAS_WRONGED),
        "nothing left to forget"
    );
    // A freed slot is taken again.
    episodes.admit(episode(MADE_UP, 7, 0.4), 0.0, 0.0);
    assert_eq!(episodes.len(), 3);
}

// --- the systems ---

/// Regions are numbers 0 and 1, so the four villagers are 2 to 5.
const ADA: EntityNumber = EntityNumber(2);
const BOB: EntityNumber = EntityNumber(3);

fn world(acts: &str) -> (World, Schedule) {
    let (geography, schema) = (geography(), world_schema());
    let start = StartState::parse(r#"{ "entities": {} }"#, &schema, &geography).unwrap();
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(settings());
    world.insert_resource(linked(acts));
    world.insert_resource(feelings());
    world.insert_resource(kinds());
    world.insert_resource(
        EpisodeSettings::parse(r#"{ "rate_per_second": 0, "consolidation": 0.5 }"#).unwrap(),
    );
    world.insert_resource(EntityNumbers::new(&geography, &schema, &start));
    world.insert_resource(geography);
    world.insert_resource(Census::default());
    world.insert_resource(Entropy::new(FixedEntropy::new(1), EntropySettings::default()).unwrap());
    let decisions = Part::Decisions.set_name();
    let mut schedule = Schedule::new();
    schedule.add(finish_on_time.in_set(decisions));
    schedule.add(take_census.in_set(SENSES_SET).after("finish_on_time"));
    schedule.add(show_minds.in_set(SENSES_SET).after("take_census"));
    schedule.add(
        remember
            .in_set(Part::Episodes.set_name())
            .after("show_minds"),
    );
    schedule.add(perceive.in_set(SENSES_SET).after("remember"));
    schedule.add(act.in_set(decisions).after("perceive"));
    schedule.add(land_acts.in_set(decisions).after("act"));
    schedule.add(
        remember_acts
            .in_set(Part::Episodes.set_name())
            .after("land_acts"),
    );
    schedule.add(decide.in_set(decisions).after("remember_acts"));
    schedule
        .build(&mut world)
        .unwrap_or_else(|problems| panic!("{problems:?}"));
    (world, schedule)
}

/// A villager at home, this afraid, with a number of its own and no memories.
fn villager(world: &mut World, number: EntityNumber, afraid: f32) -> Entity {
    let mut moods = Moods::default();
    moods.set(AFRAID, afraid);
    let mut drives = Drives::default();
    drives.set(0, 1.0);
    drives.set(1, 1.0);
    let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
    let entity = world.spawn((
        Whereabouts(HOME),
        Kind(VILLAGER),
        WorldNumber(number),
        Intent::default(),
        Percepts::default(),
        stream,
        moods,
        drives,
        SettledAt(0.0),
    ));
    world.insert(entity, Relationships::default());
    world.insert(entity, Episodes::default());
    entity
}

fn play(world: &mut World, schedule: &mut Schedule, from: u32, to: u32) {
    for second in from..=to {
        world.resource_mut::<GameTime>().unwrap().seconds = f64::from(second);
        schedule.run(world);
    }
}

fn memories(world: &World, npc: Entity) -> Vec<Episode> {
    world.get::<Episodes>(npc).unwrap().iter().collect()
}

#[test]
fn each_of_the_two_remembers_the_act_as_it_was_for_them() {
    let (mut world, mut schedule) = world(ACTS);
    let ada = villager(&mut world, ADA, 0.0);
    let bob = villager(&mut world, BOB, 0.6);
    // A bystander at home sees it all and remembers nothing of it: that is build 4.
    let cat = villager(&mut world, EntityNumber(4), 0.0);
    world.remove::<Intent>(cat);
    // Nothing is remembered while it is being done.
    play(&mut world, &mut schedule, 1, 8);
    assert!(memories(&world, ada).is_empty() && memories(&world, bob).is_empty());
    play(&mut world, &mut schedule, 9, 11);

    let hers = memories(&world, ada);
    assert_eq!(hers.len(), 1, "{hers:?}");
    assert_eq!(hers[0].what, Some(GAVE_COMFORT));
    assert_eq!(hers[0].who, Some(BOB), "she remembers whom she comforted");
    assert_eq!(hers[0].place, HOME);
    assert!(close(hers[0].intensity, 0.3), "{hers:?}");

    let his = memories(&world, bob);
    assert_eq!(his.len(), 1, "{his:?}");
    assert_eq!(his[0].what, Some(COMFORTED));
    assert_eq!(his[0].who, Some(ADA), "he remembers who comforted him");
    assert!(close(his[0].intensity, 0.5), "{his:?}");
    assert!(close(his[0].felt, 0.3), "{his:?}");

    assert!(
        memories(&world, cat).is_empty(),
        "the bystander was not in it"
    );
}

#[test]
fn an_act_that_comes_to_nothing_is_not_remembered() {
    let (mut world, mut schedule) = world(ACTS);
    let ada = villager(&mut world, ADA, 0.0);
    let bob = villager(&mut world, BOB, 0.6);
    play(&mut world, &mut schedule, 1, 4);
    world.get_mut::<Whereabouts>(bob).unwrap().0 = AWAY;
    play(&mut world, &mut schedule, 5, 12);
    assert!(memories(&world, ada).is_empty());
    assert!(memories(&world, bob).is_empty());
}

#[test]
fn making_up_clears_both_villagers_memories_of_the_quarrel() {
    // Ada is certain to make up with Bob: it is the only act, and it pulls.
    let pulled = ACTS.replace(r#""appeal": { "base": -5 }"#, r#""appeal": { "base": 5 }"#);
    let (mut world, mut schedule) = world(&pulled);
    let ada = villager(&mut world, ADA, 0.0);
    let bob = villager(&mut world, BOB, 0.0);
    world.remove::<Intent>(bob);
    // Bob set on Ada; each remembers it, and each remembers a wolf besides.
    for held in [
        episode(WAS_WRONGED, BOB.0, 0.7),
        episode(WOLF_ATTACK, BOB.0, 0.9),
        episode(WAS_WRONGED, 5, 0.7),
    ] {
        world
            .get_mut::<Episodes>(ada)
            .unwrap()
            .admit(held, 0.0, 0.0);
    }
    for held in [
        episode(QUARRELLED, ADA.0, 0.5),
        episode(WOLF_ATTACK, ADA.0, 0.9),
    ] {
        world
            .get_mut::<Episodes>(bob)
            .unwrap()
            .admit(held, 0.0, 0.0);
    }
    play(&mut world, &mut schedule, 1, 11);
    let kinds_of = |npc: Entity| {
        let mut held: Vec<_> = memories(&world, npc)
            .iter()
            .map(|held| (held.what.unwrap(), held.who.unwrap()))
            .collect();
        held.sort_unstable();
        held
    };
    // The quarrel is gone from both; the wolf, and a wrong done by someone else, are not; and
    // each remembers making up.
    assert_eq!(
        kinds_of(ada),
        [
            (WAS_WRONGED, EntityNumber(5)),
            (MADE_UP, BOB),
            (WOLF_ATTACK, BOB)
        ]
    );
    assert_eq!(kinds_of(bob), [(MADE_UP, ADA), (WOLF_ATTACK, ADA)]);
}

#[test]
fn a_memory_of_an_act_competes_for_room_like_any_other() {
    // Eight stronger memories fill Bob's mind; being comforted is too faint to be kept.
    let (mut world, mut schedule) = world(ACTS);
    let ada = villager(&mut world, ADA, 0.0);
    let bob = villager(&mut world, BOB, 0.6);
    for who in 10..18 {
        world
            .get_mut::<Episodes>(bob)
            .unwrap()
            .admit(episode(WOLF_ATTACK, who, 0.9), 0.0, 0.0);
    }
    play(&mut world, &mut schedule, 1, 11);
    let his = memories(&world, bob);
    assert_eq!(his.len(), 8);
    assert!(
        his.iter().all(|held| held.what == Some(WOLF_ATTACK)),
        "{his:?}"
    );
    // Ada had room, and remembers.
    assert_eq!(memories(&world, ada).len(), 1);
}
