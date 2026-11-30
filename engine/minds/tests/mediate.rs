//! Living Minds Phase 1 step 2d, build 5: making peace, a word with each. A witness to an act
//! also remembers who it was done to (`seen.as_to`), an appeal may be pulled by a memory
//! whoever it is about (`any_memories`), and with those the village's fifth act, mediate, is
//! plain data: a friend who saw a quarrel goes to each of the two, and the one spoken to is
//! drawn to make up (`DECISIONS.md`, "organic events, build 5").

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::affordances::{AffordanceId, Affordances};
use engine_minds::data::{DataError, FeelingsSchema, KindId, WorldSchema};
use engine_minds::decisions::{
    DecisionSettings, Doer, Doing, Intent, Knowledge, act, decide, finish_on_time, land_acts,
    onlook, score_knowing,
};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy};
use engine_minds::episodes::{Episode, EpisodeSettings, Episodes, remember, remember_acts};
use engine_minds::events::{EventKindId, EventKinds, witness};
use engine_minds::feelings::{Drives, GameTime, Moods, SettledAt};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::{EntityNumber, EntityNumbers, WorldNumber};
use engine_minds::places::{PlaceFeelings, Whereabouts};
use engine_minds::relationships::{Regard, Relationships};
use engine_minds::senses::{
    Census, Kind, Percepts, SENSES_SET, Shown, perceive, show_minds, take_census,
};
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const HOME: RegionId = RegionId(0);
const VILLAGER: KindId = KindId(0);
const FED: usize = 0;
const RESTED: usize = 1;
const COMPANY: usize = 3;
const AFRAID: usize = 0;
const CHEERFUL: usize = 1;

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(
        r#"{
            "drives": [ { "name": "fed", "rate_per_second": 0 },
                        { "name": "rested", "rate_per_second": 0 },
                        { "name": "busy", "rate_per_second": 0 },
                        { "name": "company", "rate_per_second": 0 } ],
            "moods": [ { "name": "afraid", "rate_per_second": 0 },
                       { "name": "cheerful", "rate_per_second": 0 } ],
            "traits": []
        }"#,
    )
    .unwrap()
}

fn world_schema() -> WorldSchema {
    WorldSchema::parse(r#"{ "kinds": [ { "name": "villager", "max": 6 } ] }"#).unwrap()
}

fn geography() -> Geography {
    Geography::parse(
        r#"{ "regions": [ { "name": "home" }, { "name": "away" } ], "links": [],
             "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap()
}

/// The memories making peace turns on. The strengths of the first three are the owner's; being
/// urged is the owner's 0.5; having had a word is mine.
const MEMORIES: &str = r#"{ "events": [
    { "name": "was_wronged", "place_feeling": -0.4, "salience": 0.7 },
    { "name": "quarrelled", "place_feeling": -0.2, "salience": 0.5 },
    { "name": "made_up", "place_feeling": 0.2, "salience": 0.4 },
    { "name": "saw_quarrel", "place_feeling": -0.1,
      "moods": { "cheerful": -0.05, "afraid": 0.03 }, "salience": 0.3 },
    { "name": "saw_set_on", "salience": 0.3 },
    { "name": "was_urged", "salience": 0.5 },
    { "name": "had_a_word", "salience": 0.5 }
] }"#;

const WAS_WRONGED: EventKindId = EventKindId(0);
const QUARRELLED: EventKindId = EventKindId(1);
const SAW_QUARREL: EventKindId = EventKindId(3);
const SAW_SET_ON: EventKindId = EventKindId(4);
const WAS_URGED: EventKindId = EventKindId(5);
const HAD_A_WORD: EventKindId = EventKindId(6);

fn kinds() -> EventKinds {
    EventKinds::parse(MEMORIES, &feelings()).unwrap()
}

/// The village's quarrel as it is seen, its make up, and mediate, with the owner's numbers
/// (Nov 14). The pull against having had a word already is mine, so a peacemaker doesn't nag.
const ACTS: &str = r#"{ "affordances": [
    { "action": "quarrel", "offered_by": "villager", "seconds": 8,
      "moods": { "cheerful": -0.15 },
      "to_them": { "moods": { "cheerful": -0.2, "afraid": 0.05 } },
      "regard": { "mine": { "trust": -0.1, "affection": -0.1 },
                  "theirs": { "trust": -0.1, "affection": -0.1, "fear": 0.05 } },
      "remember": { "mine": "quarrelled", "theirs": "was_wronged" },
      "seen": { "as": "saw_quarrel", "as_to": "saw_set_on",
                "regard": { "trust": -0.04, "affection": -0.04 }, "sides": 2,
                "excused_by": { "needs": { "fed": 0.4, "rested": 0.4 },
                                "moods": { "afraid": 0.4 }, "most": 0.8 } },
      "appeal": { "base": QUARREL_BASE } },
    { "action": "make_up", "offered_by": "villager", "seconds": 8,
      "moods": { "cheerful": 0.1 },
      "to_them": { "moods": { "cheerful": 0.1 } },
      "regard": { "mine": { "trust": 0.06, "affection": 0.08 },
                  "theirs": { "trust": 0.06, "affection": 0.08 } },
      "remember": { "mine": "made_up", "theirs": "made_up" },
      "eases": ["was_wronged", "quarrelled"],
      "appeal": { "base": -0.5, "affection": 0.6,
                  "moods": { "cheerful": 0.3, "afraid": -0.3 },
                  "needs": { "fed": -0.3, "rested": -0.3 },
                  "memories": { "quarrelled": 0.9, "was_wronged": 0.5 },
                  "any_memories": { "was_urged": 0.5 } } },
    { "action": "mediate", "offered_by": "villager", "seconds": 8,
      "drives": { "company": 0.2 },
      "to_them": { "moods": { "cheerful": 0.1, "afraid": -0.1 } },
      "regard": { "theirs": { "trust": 0.03 } },
      "remember": { "mine": "had_a_word", "theirs": "was_urged" },
      "appeal": { "base": -0.6, "affection": 0.6, "moods": { "afraid": -0.3 },
                  "memories": { "saw_quarrel": 0.8, "saw_set_on": 0.8, "had_a_word": -1.2 } } }
] }"#;

const QUARREL: AffordanceId = AffordanceId(0);
const MAKE_UP: AffordanceId = AffordanceId(1);
const MEDIATE: AffordanceId = AffordanceId(2);

/// The acts, with the quarrel never chosen unless a test says it is certain.
fn acts(quarrelling: bool) -> Affordances {
    let text = ACTS.replace("QUARREL_BASE", if quarrelling { "5" } else { "-5" });
    let mut acts = Affordances::parse(&text, &world_schema(), &feelings())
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

fn drives(company: f32) -> Drives {
    let mut drives = Drives::default();
    drives.set(FED, 1.0);
    drives.set(RESTED, 1.0);
    drives.set(2, 1.0);
    drives.set(COMPANY, company);
    drives
}

fn moods(afraid: f32, cheerful: f32) -> Moods {
    let mut moods = Moods::default();
    moods.set(AFRAID, afraid);
    moods.set(CHEERFUL, cheerful);
    moods
}

// --- the affordances document ---

#[test]
fn a_sight_may_also_name_who_it_was_done_to() {
    let acts = acts(false);
    let seen = acts.get(QUARREL).unwrap().seen.as_ref().unwrap();
    assert_eq!(seen.kind.as_ref().unwrap().kind, Some(SAW_QUARREL));
    let to = seen
        .kind_to
        .as_ref()
        .expect("who was set on is remembered too");
    assert_eq!(
        (to.name.as_str(), to.kind),
        ("saw_set_on", Some(SAW_SET_ON))
    );
}

#[test]
fn an_appeal_may_be_pulled_by_a_memory_whoever_it_is_about() {
    let acts = acts(false);
    let make_up = acts.get(MAKE_UP).unwrap();
    let pulls: Vec<_> = make_up
        .appeal_any_memories
        .iter()
        .map(|(named, pull)| (named.name.as_str(), named.kind, *pull))
        .collect();
    assert_eq!(pulls, [("was_urged", Some(WAS_URGED), 0.5)]);
    assert!(acts.get(MEDIATE).unwrap().appeal_any_memories.is_empty());
    assert!(acts.reads_memories());
}

#[test]
fn a_document_that_reads_only_memories_of_anyone_still_reads_memories() {
    let mut only = Affordances::parse(
        r#"{ "affordances": [
            { "action": "brood", "offered_by": "villager", "seconds": 6,
              "appeal": { "any_memories": { "was_wronged": 1 } } }
        ] }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap();
    only.link(&kinds()).unwrap();
    assert!(only.reads_memories());
}

#[test]
fn every_problem_in_the_new_parts_is_reported() {
    let errors = Affordances::parse(
        r#"{ "affordances": [
            { "action": "act", "offered_by": "villager", "seconds": 8,
              "seen": { "as_to": 4 },
              "appeal": { "any_memories": { "was_urged": "yes" } } },
            { "action": "other", "offered_by": "villager", "seconds": 8,
              "appeal": { "any_memories": [] } }
        ] }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap_err();
    for path in [
        "affordances[0].seen.as_to",
        "affordances[0].appeal.any_memories.was_urged",
        "affordances[1].appeal.any_memories",
    ] {
        assert!(has(&errors, path), "nothing at {path}: {errors:#?}");
    }
    assert_eq!(errors.len(), 3, "{errors:#?}");
    // And names no event kind has, when linked.
    let mut acts = Affordances::parse(
        r#"{ "affordances": [
            { "action": "act", "offered_by": "villager", "seconds": 8,
              "seen": { "as_to": "saw_a_ghost" },
              "appeal": { "any_memories": { "was_haunted": 1 } } }
        ] }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap();
    let errors = acts.link(&kinds()).unwrap_err();
    assert!(has(&errors, "affordances[0].seen.as_to"), "{errors:#?}");
    assert!(
        has(&errors, "affordances[0].appeal.any_memories.was_haunted"),
        "{errors:#?}"
    );
    assert_eq!(errors.len(), 2, "{errors:#?}");
}

// --- the score ---

fn doer<'a>(drives: &'a Drives, moods: &'a Moods, relationships: &'a Relationships) -> Doer<'a> {
    Doer {
        drives: Some(drives),
        moods: Some(moods),
        traits: None,
        relationships: Some(relationships),
    }
}

/// What is known of a calm, content villager remembered for these, by a doer who also holds
/// these memories of anyone.
fn knowing(memories: &[(EventKindId, f32)], anyone: &[(EventKindId, f32)]) -> Knowledge {
    Knowledge {
        door_open: None,
        target_doing: None,
        target_stock: None,
        shown: Some(Shown::NOTHING),
        memories: memories.to_vec(),
        anyone: anyone.to_vec(),
        shares: Vec::new(),
    }
}

/// A doer 0.4 fond of the one in question.
fn cooled(other: Entity) -> Relationships {
    let mut held = Relationships::default();
    held.set(
        other,
        Regard {
            trust: 0.4,
            affection: 0.4,
            fear: 0.0,
        },
    );
    held
}

#[test]
fn being_urged_pulls_toward_making_up_whoever_urged() {
    let acts = acts(false);
    let make_up = acts.get(MAKE_UP).unwrap();
    let other = World::new().spawn((Whereabouts(HOME),));
    let (content, calm, held) = (drives(1.0), moods(0.0, 0.0), cooled(other));
    let me = doer(&content, &calm, &held);
    let with = |memories: &[(EventKindId, f32)], anyone: &[(EventKindId, f32)]| {
        score_knowing(
            make_up,
            &me,
            Some(other),
            &knowing(memories, anyone),
            &settings(),
        )
    };
    // The one set on, 0.4 fond: -0.5 + 0.5 x 0.7 + 0.6 x 0.4, under idling's 0.15.
    let unprompted = with(&[(WAS_WRONGED, 0.7)], &[(WAS_WRONGED, 0.7)]);
    assert!(close(unprompted, 0.09), "{unprompted}");
    // With a word from a friend, 0.5 x 0.5 more: over it.
    let urged = with(
        &[(WAS_WRONGED, 0.7)],
        &[(WAS_WRONGED, 0.7), (WAS_URGED, 0.5)],
    );
    assert!(close(urged, 0.34), "{urged}");
    // The urge counts whoever it is about, and fades with the memory.
    assert!(close(
        with(&[(WAS_WRONGED, 0.7)], &[(WAS_URGED, 0.2)]),
        0.19
    ));
    // Urged, but with nobody to make up with: nothing to do. -0.5 + 0.24 + 0.25.
    assert!(close(with(&[], &[(WAS_URGED, 0.5)]), -0.01));
}

#[test]
fn mediate_scores_as_it_was_proposed() {
    let acts = acts(false);
    let mediate = acts.get(MEDIATE).unwrap();
    let other = World::new().spawn((Whereabouts(HOME),));
    let mut fond = Relationships::default();
    fond.set(
        other,
        Regard {
            trust: 0.7,
            affection: 0.7,
            fear: 0.0,
        },
    );
    let calm = moods(0.0, 0.0);
    let (content, lonely) = (drives(1.0), drives(0.5));
    let with = |drives: &Drives, relationships: &Relationships, memories: &[(EventKindId, f32)]| {
        score_knowing(
            mediate,
            &doer(drives, &calm, relationships),
            Some(other),
            &knowing(memories, memories),
            &settings(),
        )
    };
    // A friend who saw them begin a quarrel: -0.6 + 0.8 x 0.3 + 0.6 x 0.7.
    assert!(close(with(&content, &fond, &[(SAW_QUARREL, 0.3)]), 0.06));
    // A little lonely as well, since a word is company: 1.4 x 0.2 x 0.5 more.
    assert!(close(with(&lonely, &fond, &[(SAW_QUARREL, 0.3)]), 0.20));
    // The same for the one who was set on.
    assert!(close(with(&lonely, &fond, &[(SAW_SET_ON, 0.3)]), 0.20));
    // A stranger to them doesn't, and nor does a friend who saw nothing.
    let strangers = Relationships::default();
    assert!(with(&lonely, &strangers, &[(SAW_QUARREL, 0.3)]) < 0.0);
    assert!(with(&lonely, &fond, &[]) < 0.0);
    // Having had a word already holds a peacemaker back: 1.2 x 0.5 less.
    assert!(close(
        with(&lonely, &fond, &[(SAW_QUARREL, 0.3), (HAD_A_WORD, 0.5)]),
        0.20 - 0.6
    ));
}

// --- in a world ---

/// Regions are numbers 0 and 1, so villagers are numbered from 2.
const ADA: EntityNumber = EntityNumber(2);
const BOB: EntityNumber = EntityNumber(3);
const CAT: EntityNumber = EntityNumber(4);

fn world(quarrelling: bool) -> (World, Schedule) {
    let (geography, schema) = (geography(), world_schema());
    let start = StartState::parse(r#"{ "entities": {} }"#, &schema, &geography).unwrap();
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(settings());
    world.insert_resource(acts(quarrelling));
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
    schedule.add(witness.in_set(SENSES_SET).after("show_minds"));
    schedule.add(remember.in_set(Part::Episodes.set_name()).after("witness"));
    schedule.add(perceive.in_set(SENSES_SET).after("remember"));
    schedule.add(act.in_set(decisions).after("perceive"));
    schedule.add(land_acts.in_set(decisions).after("act"));
    schedule.add(onlook.in_set(decisions).after("land_acts"));
    schedule.add(
        remember_acts
            .in_set(Part::Episodes.set_name())
            .after("onlook"),
    );
    schedule.add(decide.in_set(decisions).after("remember_acts"));
    schedule
        .build(&mut world)
        .unwrap_or_else(|problems| panic!("{problems:?}"));
    (world, schedule)
}

fn villager(
    world: &mut World,
    number: EntityNumber,
    drives: Drives,
    moods: Moods,
    chooses: bool,
) -> Entity {
    let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
    let entity = world.spawn((
        Whereabouts(HOME),
        Kind(VILLAGER),
        WorldNumber(number),
        Percepts::default(),
        stream,
        moods,
        drives,
        SettledAt(0.0),
        PlaceFeelings::default(),
    ));
    world.insert(entity, Relationships::default());
    world.insert(entity, Episodes::default());
    if chooses {
        world.insert(entity, Intent::default());
    }
    entity
}

fn regards(world: &mut World, of: Entity, toward: Entity, level: f32) {
    world.get_mut::<Relationships>(of).unwrap().set(
        toward,
        Regard {
            trust: level,
            affection: level,
            fear: 0.0,
        },
    );
}

fn recall(world: &mut World, npc: Entity, what: EventKindId, who: EntityNumber, intensity: f32) {
    world.get_mut::<Episodes>(npc).unwrap().admit(
        Episode {
            what: Some(what),
            place: HOME,
            who: Some(who),
            felt: 0.0,
            intensity,
            when: 0.0,
        },
        0.0,
        0.0,
    );
}

fn play(world: &mut World, schedule: &mut Schedule, from: u32, to: u32) {
    for second in from..=to {
        world.resource_mut::<GameTime>().unwrap().seconds = f64::from(second);
        schedule.run(world);
    }
}

fn acting(world: &World, npc: Entity) -> Option<(AffordanceId, Entity)> {
    match world.get::<Intent>(npc).unwrap().doing() {
        Doing::Acting {
            affordance, target, ..
        } => Some((affordance, target)),
        _ => None,
    }
}

fn remembered(world: &World, npc: Entity) -> Vec<(EventKindId, EntityNumber)> {
    let mut held: Vec<_> = world
        .get::<Episodes>(npc)
        .unwrap()
        .iter()
        .map(|held| (held.what.unwrap(), held.who.unwrap()))
        .collect();
    held.sort_unstable();
    held
}

#[test]
fn a_witness_remembers_who_began_it_and_who_it_was_done_to() {
    let (mut world, mut schedule) = world(true);
    let ada = villager(&mut world, ADA, drives(1.0), moods(0.0, 0.5), true);
    let bob = villager(&mut world, BOB, drives(1.0), moods(0.0, 0.5), false);
    let cat = villager(&mut world, CAT, drives(1.0), moods(0.0, 0.5), false);
    play(&mut world, &mut schedule, 1, 12);
    // Ada set on one of the two, and the other looked on.
    let (set_on, its_number, witness) = if remembered(&world, bob).contains(&(WAS_WRONGED, ADA)) {
        (bob, BOB, cat)
    } else {
        (cat, CAT, bob)
    };
    // The witness remembers her beginning it, and who it was done to.
    assert_eq!(
        remembered(&world, witness),
        [(SAW_QUARREL, ADA), (SAW_SET_ON, its_number)]
    );
    // The one set on remembers being wronged, and is not its own witness.
    assert_eq!(remembered(&world, set_on), [(WAS_WRONGED, ADA)]);
    assert_eq!(remembered(&world, ada), [(QUARRELLED, its_number)]);
}

/// Ada began a quarrel with Bob and Cat saw it. Cat is fond of both and lonely.
fn after_a_quarrel() -> (World, Schedule, [Entity; 3]) {
    let (mut world, schedule) = world(false);
    let ada = villager(&mut world, ADA, drives(1.0), moods(0.0, 0.0), false);
    let bob = villager(&mut world, BOB, drives(1.0), moods(0.2, 0.0), false);
    // Lonely enough (company 0.2) that a word with each of two outscores idling both times.
    let cat = villager(&mut world, CAT, drives(0.2), moods(0.0, 0.0), true);
    for (a, b) in [(cat, ada), (cat, bob)] {
        regards(&mut world, a, b, 0.7);
    }
    regards(&mut world, ada, bob, 0.4);
    regards(&mut world, bob, ada, 0.4);
    recall(&mut world, ada, QUARRELLED, BOB, 0.5);
    recall(&mut world, bob, WAS_WRONGED, ADA, 0.7);
    recall(&mut world, cat, SAW_QUARREL, ADA, 0.3);
    recall(&mut world, cat, SAW_SET_ON, BOB, 0.3);
    (world, schedule, [ada, bob, cat])
}

#[test]
fn a_friend_who_saw_it_has_a_word_with_each_in_turn() {
    let (mut world, mut schedule, [ada, bob, cat]) = after_a_quarrel();
    play(&mut world, &mut schedule, 1, 1);
    let (act, first) = acting(&world, cat).expect("cat goes to one of them");
    assert_eq!(act, MEDIATE);
    assert!(first == ada || first == bob);
    let second = if first == ada { bob } else { ada };
    // It lands: the one spoken to is cheered and calmed, trusts her a little, and is urged.
    play(&mut world, &mut schedule, 2, 11);
    let cheer = |world: &World, npc: Entity| world.get::<Moods>(npc).unwrap().get(CHEERFUL);
    assert!(close(cheer(&world, first), 0.1));
    assert!(close(cheer(&world, second), 0.0));
    let trust = world
        .get::<Relationships>(first)
        .unwrap()
        .toward(cat)
        .unwrap()
        .trust;
    assert!(close(trust, 0.03), "{trust}");
    assert!(remembered(&world, first).contains(&(WAS_URGED, CAT)));
    // Having had a word with the first, she goes to the other, and not back.
    assert_eq!(acting(&world, cat), Some((MEDIATE, second)));
    play(&mut world, &mut schedule, 12, 30);
    assert!(remembered(&world, second).contains(&(WAS_URGED, CAT)));
    assert!(
        close(cheer(&world, first), 0.1),
        "she had one word with each, not more"
    );
    assert_eq!(acting(&world, cat), None);
    // Bob was 0.2 afraid and is calmer for it.
    assert!(close(world.get::<Moods>(bob).unwrap().get(AFRAID), 0.1));
}

#[test]
fn the_one_set_on_makes_up_once_a_friend_has_had_a_word() {
    // Bob, set on by Ada and still 0.4 fond of her, does not make up of his own accord.
    let (mut world, mut schedule) = world(false);
    let ada = villager(&mut world, ADA, drives(1.0), moods(0.0, 0.0), false);
    let bob = villager(&mut world, BOB, drives(1.0), moods(0.0, 0.0), true);
    regards(&mut world, bob, ada, 0.4);
    regards(&mut world, ada, bob, 0.4);
    recall(&mut world, bob, WAS_WRONGED, ADA, 0.7);
    play(&mut world, &mut schedule, 1, 7);
    assert_eq!(acting(&world, bob), None);
    // A friend has a word, which he remembers as being urged, by someone who is not Ada.
    recall(&mut world, bob, WAS_URGED, CAT, 0.5);
    play(&mut world, &mut schedule, 8, 14);
    assert_eq!(acting(&world, bob), Some((MAKE_UP, ada)));
}
