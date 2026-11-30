//! Living Minds Phase 1 step 2d, build 3, second part: reasons. An act's appeal may be pulled
//! by what its doer remembers of the other (`memories`) and by the other being better off
//! (`they_exceed`), so a remembered wrong, a favour owed and envy are each a reason to act, and
//! make up has its own (`DECISIONS.md`, "organic events, build 3").

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::affordances::{AffordanceId, Affordances};
use engine_minds::data::{DataError, FeelingsSchema, KindId, WorldSchema};
use engine_minds::decisions::{
    DecisionSettings, Doer, Doing, Intent, Knowledge, act, decide, finish_on_time, land_acts,
    score_knowing, score_seeing,
};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy};
use engine_minds::episodes::{Episode, EpisodeSettings, Episodes, remember, remember_acts};
use engine_minds::events::{EventKindId, EventKinds};
use engine_minds::feelings::{Drives, GameTime, Moods, SettledAt};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::{EntityNumber, EntityNumbers, WorldNumber};
use engine_minds::places::Whereabouts;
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

/// The showcase village's drives and moods, held still so a test's sums are exact.
fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(
        r#"{
            "drives": [ { "name": "fed", "rate_per_second": 0 },
                        { "name": "rested", "rate_per_second": 0 },
                        { "name": "busy", "rate_per_second": 0 },
                        { "name": "company", "rate_per_second": 0 } ],
            "moods": [ { "name": "afraid", "rate_per_second": 0 },
                       { "name": "cheerful", "rate_per_second": 0 } ],
            "traits": ["bold", "sociable"]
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

/// What the village's acts are remembered as: the owner's strengths (Nov 14), and how each
/// felt, which is mine.
const VILLAGE_MEMORIES: &str = r#"{ "events": [
    { "name": "comforted", "place_feeling": 0.3, "salience": 0.5 },
    { "name": "gave_comfort", "salience": 0.3 },
    { "name": "was_fed", "place_feeling": 0.4, "salience": 0.6 },
    { "name": "gave_food", "salience": 0.4 },
    { "name": "was_wronged", "place_feeling": -0.4, "salience": 0.7 },
    { "name": "quarrelled", "place_feeling": -0.2, "salience": 0.5 },
    { "name": "made_up", "place_feeling": 0.2, "salience": 0.4 }
] }"#;

const COMFORTED: EventKindId = EventKindId(0);
const WAS_FED: EventKindId = EventKindId(2);
const GAVE_FOOD: EventKindId = EventKindId(3);
const WAS_WRONGED: EventKindId = EventKindId(4);
const QUARRELLED: EventKindId = EventKindId(5);
const MADE_UP: EventKindId = EventKindId(6);

fn kinds() -> EventKinds {
    EventKinds::parse(VILLAGE_MEMORIES, &feelings()).unwrap()
}

/// The village's four acts in full, with the numbers the owner took on Nov 14, as they will go
/// into its affordances document in build 10.
const VILLAGE_ACTS: &str = r#"{ "affordances": [
    { "action": "comfort", "offered_by": "villager", "seconds": 8,
      "drives": { "company": 0.2 }, "moods": { "cheerful": 0.05 },
      "to_them": { "moods": { "afraid": -0.3, "cheerful": 0.1 } },
      "regard": { "mine": { "affection": 0.02 },
                  "theirs": { "trust": 0.05, "affection": 0.05 } },
      "remember": { "mine": "gave_comfort", "theirs": "comforted" },
      "appeal": { "base": -0.6, "their_moods": { "afraid": 1.2 }, "affection": 0.4,
                  "moods": { "afraid": -0.5 },
                  "memories": { "comforted": 0.4, "was_fed": 0.3, "gave_comfort": -0.2 } } },
    { "action": "share_food", "offered_by": "villager", "seconds": 10,
      "drives": { "fed": -0.25, "company": 0.2 },
      "to_them": { "drives": { "fed": 0.35 }, "moods": { "cheerful": 0.1 } },
      "regard": { "mine": { "affection": 0.03 },
                  "theirs": { "trust": 0.08, "affection": 0.08 } },
      "remember": { "mine": "gave_food", "theirs": "was_fed" },
      "appeal": { "base": -0.7, "their_needs": { "fed": 1.2 }, "affection": 0.5,
                  "memories": { "was_fed": 0.5, "comforted": 0.3, "gave_food": -0.4 } } },
    { "action": "quarrel", "offered_by": "villager", "seconds": 8,
      "moods": { "cheerful": -0.15 },
      "to_them": { "moods": { "cheerful": -0.2, "afraid": 0.05 } },
      "regard": { "mine": { "trust": -0.1, "affection": -0.1 },
                  "theirs": { "trust": -0.1, "affection": -0.1, "fear": 0.05 } },
      "remember": { "mine": "quarrelled", "theirs": "was_wronged" },
      "appeal": { "base": -0.9, "needs": { "fed": 0.4, "rested": 0.4 },
                  "moods": { "afraid": 0.3, "cheerful": -0.4 },
                  "trust": -0.6, "affection": -0.8,
                  "memories": { "was_wronged": 0.9, "quarrelled": 0.3 },
                  "they_exceed": { "drives": { "fed": 0.4, "rested": 0.2 },
                                   "moods": { "cheerful": 0.3 } } } },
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
                  "memories": { "quarrelled": 0.9, "was_wronged": 0.5 } } }
] }"#;

const COMFORT: AffordanceId = AffordanceId(0);
const SHARE_FOOD: AffordanceId = AffordanceId(1);
const QUARREL: AffordanceId = AffordanceId(2);
const MAKE_UP: AffordanceId = AffordanceId(3);

fn linked(text: &str) -> Affordances {
    let mut acts = Affordances::parse(text, &world_schema(), &feelings())
        .unwrap_or_else(|errors| panic!("{errors:#?}"));
    acts.link(&kinds())
        .unwrap_or_else(|errors| panic!("{errors:#?}"));
    acts
}

/// The village's own weights, at temperatures so low the best choice is certain.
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

/// A villager's drives: fed, rested and company at these levels, busy fully met.
fn drives(fed: f32, rested: f32, company: f32) -> Drives {
    let mut drives = Drives::default();
    drives.set(FED, fed);
    drives.set(RESTED, rested);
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

/// What a villager this fed, rested and cheerful shows; it is calm.
fn shown(fed: f32, rested: f32, cheerful: f32) -> Shown {
    let mut shown = Shown::NOTHING;
    shown.drives[FED] = fed;
    shown.drives[RESTED] = rested;
    shown.moods[CHEERFUL] = cheerful;
    shown
}

fn doer<'a>(drives: &'a Drives, moods: &'a Moods, relationships: &'a Relationships) -> Doer<'a> {
    Doer {
        drives: Some(drives),
        moods: Some(moods),
        traits: None,
        relationships: Some(relationships),
    }
}

/// What is known of someone seen like this and remembered for these.
fn knowing(shown: Shown, memories: &[(EventKindId, f32)]) -> Knowledge {
    Knowledge {
        door_open: None,
        target_doing: None,
        target_stock: None,
        shown: Some(shown),
        memories: memories.to_vec(),
        anyone: memories.to_vec(),
        shares: Vec::new(),
    }
}

// --- the affordances document ---

#[test]
fn an_appeal_may_be_pulled_by_memories_of_the_other() {
    let acts = linked(VILLAGE_ACTS);
    let quarrel = acts.get(QUARREL).unwrap();
    let pulls: Vec<_> = quarrel
        .appeal_memories
        .iter()
        .map(|(named, pull)| (named.name.as_str(), named.kind, *pull))
        .collect();
    assert_eq!(
        pulls,
        [
            ("was_wronged", Some(WAS_WRONGED), 0.9),
            ("quarrelled", Some(QUARRELLED), 0.3)
        ]
    );
    assert!(acts.reads_memories());
    assert!(acts.get(COMFORT).unwrap().appeal_memories.len() == 3);
}

#[test]
fn an_appeal_may_be_pulled_by_the_other_being_better_off() {
    let acts = linked(VILLAGE_ACTS);
    let quarrel = acts.get(QUARREL).unwrap();
    assert_eq!(quarrel.appeal.they_exceed_drives[FED], 0.4);
    assert_eq!(quarrel.appeal.they_exceed_drives[RESTED], 0.2);
    assert_eq!(quarrel.appeal.they_exceed_moods[CHEERFUL], 0.3);
    assert_eq!(
        acts.get(COMFORT).unwrap().appeal.they_exceed_drives,
        [0.0; 8]
    );
}

#[test]
fn an_affordance_with_neither_reads_no_memory() {
    let plain = linked(
        r#"{ "affordances": [
            { "action": "talk", "offered_by": "villager", "seconds": 6,
              "appeal": { "affection": 0.3 } }
        ] }"#,
    );
    assert!(!plain.reads_memories());
    assert!(!plain.reads_others());
    // Reading the other's standing against one's own needs sight of it.
    let envious = linked(
        r#"{ "affordances": [
            { "action": "sulk", "offered_by": "villager", "seconds": 6,
              "appeal": { "they_exceed": { "moods": { "cheerful": 1 } } } }
        ] }"#,
    );
    assert!(envious.reads_others());
}

#[test]
fn every_problem_in_an_appeals_reasons_is_reported() {
    let errors = Affordances::parse(
        r#"{ "affordances": [
            { "action": "act", "offered_by": "villager", "seconds": 8,
              "appeal": { "memories": { "was_wronged": "much", "": 1 },
                          "they_exceed": { "drives": { "cheerful": 1 }, "moods": { "fed": 1 },
                                           "traits": {} } } },
            { "action": "other", "offered_by": "villager", "seconds": 8,
              "appeal": { "memories": 3, "they_exceed": 4 } }
        ] }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap_err();
    for path in [
        "affordances[0].appeal.memories.was_wronged",
        "affordances[0].appeal.memories.",
        "affordances[0].appeal.they_exceed.drives.cheerful",
        "affordances[0].appeal.they_exceed.moods.fed",
        "affordances[0].appeal.they_exceed.traits",
        "affordances[1].appeal.memories",
        "affordances[1].appeal.they_exceed",
    ] {
        assert!(has(&errors, path), "nothing at {path}: {errors:#?}");
    }
    assert_eq!(errors.len(), 7, "{errors:#?}");
}

#[test]
fn a_remembered_kind_no_event_has_is_a_problem_when_linked() {
    let mut acts = Affordances::parse(
        r#"{ "affordances": [
            { "action": "act", "offered_by": "villager", "seconds": 8,
              "appeal": { "memories": { "was_wronged": 0.9, "slighted": 0.5 } } }
        ] }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap();
    let errors = acts.link(&kinds()).unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert!(
        has(&errors, "affordances[0].appeal.memories.slighted"),
        "{errors:#?}"
    );
}

// --- the score ---

#[test]
fn a_memory_pulls_by_how_strong_it_now_is() {
    let acts = linked(VILLAGE_ACTS);
    let quarrel = acts.get(QUARREL).unwrap();
    let (content, calm, strangers) = (
        drives(1.0, 1.0, 1.0),
        moods(0.0, 0.0),
        Relationships::default(),
    );
    let me = doer(&content, &calm, &strangers);
    let with = |memories: &[(EventKindId, f32)]| {
        score_knowing(
            quarrel,
            &me,
            None,
            &knowing(shown(1.0, 1.0, 0.0), memories),
            &settings(),
        )
    };
    // No memory: the base. A fresh wrong: 0.9 x 0.7 more. Half faded: half of that.
    assert!(close(with(&[]), -0.9));
    assert!(close(with(&[(WAS_WRONGED, 0.7)]), -0.9 + 0.63));
    assert!(close(with(&[(WAS_WRONGED, 0.35)]), -0.9 + 0.315));
    // Two kinds add, and so do two memories of one kind (the same wrong in two places).
    assert!(close(
        with(&[(WAS_WRONGED, 0.7), (QUARRELLED, 0.5)]),
        -0.9 + 0.63 + 0.15
    ));
    assert!(close(
        with(&[(WAS_WRONGED, 0.7), (WAS_WRONGED, 0.2)]),
        -0.9 + 0.81
    ));
    // A memory the appeal doesn't name pulls nothing.
    assert!(close(with(&[(MADE_UP, 0.4), (COMFORTED, 0.5)]), -0.9));
}

#[test]
fn the_other_being_better_off_pulls_by_how_much() {
    let acts = linked(VILLAGE_ACTS);
    let quarrel = acts.get(QUARREL).unwrap();
    let strangers = Relationships::default();
    // Half fed, half rested, not cheerful: 0.2 and 0.2 for being out of sorts.
    let (worn, flat) = (drives(0.5, 0.5, 1.0), moods(0.0, 0.0));
    let me = doer(&worn, &flat, &strangers);
    let beside = |theirs: Shown| score_seeing(quarrel, &me, None, Some(&theirs), &settings());
    let out_of_sorts = -0.9 + 0.2 + 0.2;
    // Beside someone as worn and as flat: no envy.
    assert!(close(beside(shown(0.5, 0.5, 0.0)), out_of_sorts));
    // Beside someone fed, rested and cheerful: 0.4 x 0.5 + 0.2 x 0.5 + 0.3 x 0.8.
    assert!(close(
        beside(shown(1.0, 1.0, 0.8)),
        out_of_sorts + 0.2 + 0.1 + 0.24
    ));
    // Beside someone worse off: nothing. Envy never pulls the other way.
    assert!(close(beside(shown(0.1, 0.1, 0.0)), out_of_sorts));
    // And with nobody seen, nothing.
    assert!(close(
        score_seeing(quarrel, &me, None, None, &settings()),
        out_of_sorts
    ));
}

#[test]
fn the_villages_reasons_score_as_they_were_proposed() {
    let acts = linked(VILLAGE_ACTS);
    let other = World::new().spawn((Whereabouts(HOME),));
    let strangers = Relationships::default();
    let mut cooled = Relationships::default();
    cooled.set(
        other,
        Regard {
            trust: 0.4,
            affection: 0.4,
            fear: 0.0,
        },
    );
    let calm = moods(0.0, 0.0);
    let content = drives(1.0, 1.0, 1.0);

    // A remembered wrong alone is not enough to quarrel when content: -0.9 + 0.63.
    let quarrel = acts.get(QUARREL).unwrap();
    let wronged = knowing(shown(1.0, 1.0, 0.0), &[(WAS_WRONGED, 0.7)]);
    let content_stranger = score_knowing(
        quarrel,
        &doer(&content, &calm, &strangers),
        Some(other),
        &wronged,
        &settings(),
    );
    assert!(close(content_stranger, -0.27), "{content_stranger}");
    assert!(content_stranger < settings().idle_score);
    // Hungry and tired as well (0.3 each), beside the one who did it, fed: it is.
    let worn = drives(0.3, 0.3, 1.0);
    let worn_stranger = score_knowing(
        quarrel,
        &doer(&worn, &calm, &strangers),
        Some(other),
        &wronged,
        &settings(),
    );
    // -0.27, 0.28 and 0.28 for being out of sorts, 0.28 and 0.14 for envy of the fed and rested.
    assert!(close(worn_stranger, 0.71), "{worn_stranger}");
    assert!(worn_stranger > settings().idle_score);

    // Making up, for the one who began it, calm and content, with regard cooled to 0.4:
    // -0.5 + 0.9 x 0.5 + 0.6 x 0.4.
    let make_up = acts.get(MAKE_UP).unwrap();
    let began = knowing(shown(1.0, 1.0, 0.0), &[(QUARRELLED, 0.5)]);
    let calm_beginner = score_knowing(
        make_up,
        &doer(&content, &calm, &cooled),
        Some(other),
        &began,
        &settings(),
    );
    assert!(close(calm_beginner, 0.19), "{calm_beginner}");
    assert!(calm_beginner > settings().idle_score);
    // With nothing to make up for, nobody does: -0.5 + 0.24.
    let nothing = knowing(shown(1.0, 1.0, 0.0), &[]);
    let unprompted = score_knowing(
        make_up,
        &doer(&content, &calm, &cooled),
        Some(other),
        &nothing,
        &settings(),
    );
    assert!(close(unprompted, -0.26), "{unprompted}");
    // Still hungry and tired, the beginner holds off: 0.3 x 0.7 less for each.
    let still_worn = score_knowing(
        make_up,
        &doer(&worn, &calm, &cooled),
        Some(other),
        &began,
        &settings(),
    );
    assert!(close(still_worn, 0.19 - 0.42), "{still_worn}");

    // A favour owed: sharing food with someone half fed who fed me, against a stranger as hungry.
    let share = acts.get(SHARE_FOOD).unwrap();
    let hungry_other = shown(0.5, 1.0, 0.0);
    let owed = score_knowing(
        share,
        &doer(&content, &calm, &strangers),
        Some(other),
        &knowing(hungry_other, &[(WAS_FED, 0.6)]),
        &settings(),
    );
    let unowed = score_knowing(
        share,
        &doer(&content, &calm, &strangers),
        Some(other),
        &knowing(hungry_other, &[]),
        &settings(),
    );
    assert!(close(unowed, -0.1), "{unowed}");
    assert!(close(owed, 0.2), "{owed}");
    // Having given and not been repaid cools the giver: 0.4 x 0.4 less.
    let unrepaid = score_knowing(
        share,
        &doer(&content, &calm, &strangers),
        Some(other),
        &knowing(hungry_other, &[(GAVE_FOOD, 0.4)]),
        &settings(),
    );
    assert!(close(unrepaid, -0.26), "{unrepaid}");
}

// --- deciding ---

/// Regions are numbers 0 and 1, so villagers are numbered from 2.
const ADA: EntityNumber = EntityNumber(2);
const BOB: EntityNumber = EntityNumber(3);
const CAT: EntityNumber = EntityNumber(4);

fn world() -> (World, Schedule) {
    let (geography, schema) = (geography(), world_schema());
    let start = StartState::parse(r#"{ "entities": {} }"#, &schema, &geography).unwrap();
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(settings());
    world.insert_resource(linked(VILLAGE_ACTS));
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

fn villager(world: &mut World, number: EntityNumber, drives: Drives, moods: Moods) -> Entity {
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

/// Lays a memory in a villager's mind as of game time 0.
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

#[test]
fn a_worn_villager_quarrels_with_the_one_who_wronged_it_and_not_with_another() {
    let (mut world, mut schedule) = world();
    let ada = villager(&mut world, ADA, drives(0.3, 0.3, 1.0), moods(0.0, 0.0));
    // Bob and Cat are alike, content and calm, and neither is deciding. Bob set on Ada.
    let bob = villager(&mut world, BOB, drives(1.0, 1.0, 1.0), moods(0.0, 0.0));
    let cat = villager(&mut world, CAT, drives(1.0, 1.0, 1.0), moods(0.0, 0.0));
    world.remove::<Intent>(bob);
    world.remove::<Intent>(cat);
    recall(&mut world, ada, WAS_WRONGED, BOB, 0.7);
    play(&mut world, &mut schedule, 1, 1);
    assert_eq!(acting(&world, ada), Some((QUARREL, bob)));
    let _ = cat;
}

#[test]
fn without_the_memory_the_same_villager_quarrels_with_nobody() {
    let (mut world, mut schedule) = world();
    // Worn, beside two who are content: envy and being out of sorts come to -0.9 + 0.56 + 0.42,
    // which is 0.08, under idling's 0.15.
    let ada = villager(&mut world, ADA, drives(0.3, 0.3, 1.0), moods(0.0, 0.0));
    for number in [BOB, CAT] {
        let other = villager(&mut world, number, drives(1.0, 1.0, 1.0), moods(0.0, 0.0));
        world.remove::<Intent>(other);
    }
    play(&mut world, &mut schedule, 1, 1);
    assert!(
        matches!(
            world.get::<Intent>(ada).unwrap().doing(),
            Doing::Idle { .. }
        ),
        "{:?}",
        world.get::<Intent>(ada).unwrap().doing()
    );
}

#[test]
fn the_one_who_began_a_quarrel_makes_up_and_then_has_no_more_reason_to() {
    let (mut world, mut schedule) = world();
    // Half cheerful, so making up scores 0.34 against idling's 0.15 and is certain.
    let ada = villager(&mut world, ADA, drives(1.0, 1.0, 1.0), moods(0.0, 0.5));
    let bob = villager(&mut world, BOB, drives(1.0, 1.0, 1.0), moods(0.0, 0.0));
    world.remove::<Intent>(bob);
    // They were friends, cooled by the quarrel Ada began.
    let cooled = Regard {
        trust: 0.4,
        affection: 0.4,
        fear: 0.0,
    };
    world
        .get_mut::<Relationships>(ada)
        .unwrap()
        .set(bob, cooled);
    world
        .get_mut::<Relationships>(bob)
        .unwrap()
        .set(ada, cooled);
    recall(&mut world, ada, QUARRELLED, BOB, 0.5);
    recall(&mut world, bob, WAS_WRONGED, ADA, 0.7);
    play(&mut world, &mut schedule, 1, 1);
    assert_eq!(acting(&world, ada), Some((MAKE_UP, bob)));
    // It lands: regard is part restored, and the quarrel is out of both minds.
    play(&mut world, &mut schedule, 2, 12);
    let hers = world
        .get::<Relationships>(ada)
        .unwrap()
        .toward(bob)
        .unwrap();
    let his = world
        .get::<Relationships>(bob)
        .unwrap()
        .toward(ada)
        .unwrap();
    assert!(
        close(hers.trust, 0.46) && close(hers.affection, 0.48),
        "{hers:?}"
    );
    assert!(
        close(his.trust, 0.46) && close(his.affection, 0.48),
        "{his:?}"
    );
    let remembered = |npc: Entity| -> Vec<_> {
        world
            .get::<Episodes>(npc)
            .unwrap()
            .iter()
            .map(|held| held.what.unwrap())
            .collect()
    };
    assert_eq!(remembered(ada), [MADE_UP]);
    assert_eq!(remembered(bob), [MADE_UP]);
    // With nothing left to make up for, she does not make up again.
    play(&mut world, &mut schedule, 13, 30);
    assert!(
        matches!(
            world.get::<Intent>(ada).unwrap().doing(),
            Doing::Idle { .. }
        ),
        "{:?}",
        world.get::<Intent>(ada).unwrap().doing()
    );
    assert!(close(
        world
            .get::<Relationships>(ada)
            .unwrap()
            .toward(bob)
            .unwrap()
            .trust,
        0.46
    ));
}

#[test]
fn a_fed_villager_feeds_the_one_who_fed_it_before_a_stranger_as_hungry() {
    let (mut world, mut schedule) = world();
    let ada = villager(&mut world, ADA, drives(1.0, 1.0, 1.0), moods(0.0, 0.0));
    let bob = villager(&mut world, BOB, drives(0.5, 1.0, 1.0), moods(0.0, 0.0));
    let cat = villager(&mut world, CAT, drives(0.5, 1.0, 1.0), moods(0.0, 0.0));
    world.remove::<Intent>(bob);
    world.remove::<Intent>(cat);
    // Cat fed Ada once.
    recall(&mut world, ada, WAS_FED, CAT, 0.6);
    play(&mut world, &mut schedule, 1, 1);
    assert_eq!(acting(&world, ada), Some((SHARE_FOOD, cat)));
    let _ = bob;
}
