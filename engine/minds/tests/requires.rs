//! Living Minds Phase 1 step 2d, build 10, first part: an act can require a memory. An
//! affordance may list memories of the one it is done to (`requires.memories`), and it is
//! possible only if the doer holds one of them. Making up needs a quarrel to make up for, and
//! a word of peace needs a quarrel seen (`DECISIONS.md`, "organic events, build 10").

use engine_ecs::entity::Entity;
use engine_ecs::world::World;
use engine_minds::affordances::{AffordanceId, Affordances};
use engine_minds::data::{DataError, FeelingsSchema, KindId, WorldSchema};
use engine_minds::decisions::{
    Choice, DecisionSettings, Doer, Knowledge, nearby, nearby_knowing, nearby_seeing,
};
use engine_minds::events::{EventKindId, EventKinds};
use engine_minds::feelings::{Drives, Moods};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::{EntityNumber, EntityNumbers, KnownEntities};
use engine_minds::places::Whereabouts;
use engine_minds::relationships::{Regard, Relationships};
use engine_minds::routes::{Surroundings, Traveller, journeys};
use engine_minds::senses::{Percept, Percepts};
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const HOME: RegionId = RegionId(0);
const AWAY: RegionId = RegionId(1);
const VILLAGER: KindId = KindId(0);

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(
        r#"{ "drives": [ { "name": "fed", "rate_per_second": 0 } ],
             "moods": [ { "name": "afraid", "rate_per_second": 0 },
                        { "name": "cheerful", "rate_per_second": 0 } ],
             "traits": [] }"#,
    )
    .unwrap()
}

fn world_schema() -> WorldSchema {
    WorldSchema::parse(r#"{ "kinds": [ { "name": "villager", "max": 4 } ] }"#).unwrap()
}

fn geography() -> Geography {
    Geography::parse(
        r#"{ "regions": [ { "name": "home" }, { "name": "away" } ],
             "links": [ { "between": ["home", "away"], "cost": 1 } ],
             "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap()
}

/// Bess lives at home and Hugh away: regions are numbers 0 and 1, Bess 2 and Hugh 3.
fn numbers() -> EntityNumbers {
    let (geography, schema) = (geography(), world_schema());
    let start = StartState::parse(
        r#"{ "entities": { "villager": ["bess", "hugh"] },
             "homes": { "bess": "home", "hugh": "away" } }"#,
        &schema,
        &geography,
    )
    .unwrap();
    EntityNumbers::new(&geography, &schema, &start)
}

const HUGH: EntityNumber = EntityNumber(3);

const KINDS: &str = r#"{ "events": [
    { "name": "quarrelled", "salience": 0.5 },
    { "name": "was_wronged", "salience": 0.7 },
    { "name": "saw_quarrel", "salience": 0.3 }
] }"#;

const QUARRELLED: EventKindId = EventKindId(0);
const WAS_WRONGED: EventKindId = EventKindId(1);
const SAW_QUARREL: EventKindId = EventKindId(2);

fn kinds() -> EventKinds {
    EventKinds::parse(KINDS, &feelings()).unwrap()
}

/// The village's make up, which now needs a quarrel to make up for, beside a talk that needs
/// nothing.
const ACTS: &str = r#"{ "affordances": [
    { "action": "make_up", "offered_by": "villager", "seconds": 8,
      "requires": { "memories": ["quarrelled", "was_wronged"] },
      "appeal": { "base": -0.5, "affection": 0.6,
                  "moods": { "cheerful": 0.3, "afraid": -0.3 },
                  "memories": { "quarrelled": 0.9, "was_wronged": 0.5 } } },
    { "action": "talk", "offered_by": "villager", "seconds": 6,
      "appeal": { "affection": 0.3 } }
] }"#;

const MAKE_UP: AffordanceId = AffordanceId(0);
const TALK: AffordanceId = AffordanceId(1);

fn acts() -> Affordances {
    let mut acts = Affordances::parse(ACTS, &world_schema(), &feelings())
        .unwrap_or_else(|errors| panic!("{errors:#?}"));
    acts.link(&kinds())
        .unwrap_or_else(|errors| panic!("{errors:#?}"));
    acts
}

fn settings() -> DecisionSettings {
    DecisionSettings::parse(
        r#"{ "need": 1.4, "idle_score": 0.15, "idle_seconds": 6, "intent_temperature": 0.12,
             "target_temperature": 0.2, "place": 1, "travel": 0.15, "fear_detour": 8,
             "seconds_per_cost": 12 }"#,
    )
    .unwrap()
}

fn has(errors: &[DataError], path: &str) -> bool {
    errors
        .iter()
        .any(|error| error.document == "affordances" && error.path == path)
}

// --- the affordances document ---

#[test]
fn an_act_may_require_a_memory_of_the_other() {
    let acts = acts();
    let required: Vec<_> = acts
        .get(MAKE_UP)
        .unwrap()
        .requires
        .iter()
        .map(|named| (named.name.as_str(), named.kind))
        .collect();
    assert_eq!(
        required,
        [
            ("quarrelled", Some(QUARRELLED)),
            ("was_wronged", Some(WAS_WRONGED))
        ]
    );
    assert!(acts.get(TALK).unwrap().requires.is_empty());
    // Which means memories have to be read to choose at all.
    assert!(acts.reads_memories());
}

#[test]
fn every_problem_in_what_an_act_requires_is_reported() {
    let errors = Affordances::parse(
        r#"{ "affordances": [
            { "action": "a", "offered_by": "villager", "seconds": 1, "requires": true },
            { "action": "b", "offered_by": "villager", "seconds": 1,
              "requires": { "memories": "quarrelled", "soon": true } },
            { "action": "c", "offered_by": "villager", "seconds": 1,
              "requires": { "memories": ["quarrelled", 3] } }
        ] }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap_err();
    for path in [
        "affordances[0].requires",
        "affordances[1].requires.memories",
        "affordances[1].requires.soon",
        "affordances[2].requires.memories[1]",
    ] {
        assert!(has(&errors, path), "nothing at {path}: {errors:#?}");
    }
    assert_eq!(errors.len(), 4, "{errors:#?}");
    // And a memory no event kind has, when linked.
    let mut acts = Affordances::parse(
        r#"{ "affordances": [
            { "action": "a", "offered_by": "villager", "seconds": 1,
              "requires": { "memories": ["quarrelled", "was_haunted"] } }
        ] }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap();
    let errors = acts.link(&kinds()).unwrap_err();
    assert!(
        has(&errors, "affordances[0].requires.memories[1]"),
        "{errors:#?}"
    );
    assert_eq!(errors.len(), 1, "{errors:#?}");
}

// --- what is possible ---

fn knowing(memories: &[(EventKindId, f32)]) -> Knowledge {
    Knowledge {
        door_open: None,
        memories: memories.to_vec(),
        anyone: memories.to_vec(),
        ..Knowledge::default()
    }
}

#[test]
fn an_act_is_possible_only_with_one_of_the_memories_it_requires() {
    let acts = acts();
    let make_up = acts.get(MAKE_UP).unwrap();
    assert!(!make_up.possible(&knowing(&[])));
    assert!(make_up.possible(&knowing(&[(QUARRELLED, 0.5)])));
    assert!(make_up.possible(&knowing(&[(WAS_WRONGED, 0.1)])));
    // Having seen a quarrel is not having had one.
    assert!(!make_up.possible(&knowing(&[(SAW_QUARREL, 0.3)])));
    // A memory faded to nothing is no memory.
    assert!(!make_up.possible(&knowing(&[(QUARRELLED, 0.0)])));
    // The memory has to be of the one the act is done to, not of anyone.
    let of_another = Knowledge {
        door_open: None,
        anyone: vec![(QUARRELLED, 0.5)],
        ..Knowledge::default()
    };
    assert!(!make_up.possible(&of_another));
    // An act that requires nothing is always possible.
    assert!(acts.get(TALK).unwrap().possible(&knowing(&[])));
}

/// A doer very fond of the other and cheerful, to whom making up would score 0.34 with nothing
/// to make up for: more than a talk, and more than doing nothing.
struct Fond {
    drives: Drives,
    moods: Moods,
    relationships: Relationships,
    other: Entity,
    percepts: Percepts,
}

fn fond() -> Fond {
    let other = World::new().spawn((Whereabouts(HOME),));
    let mut moods = Moods::default();
    moods.set(1, 0.8);
    let mut relationships = Relationships::default();
    relationships.set(
        other,
        Regard {
            trust: 0.9,
            affection: 1.0,
            fear: 0.0,
        },
    );
    let percepts = Percepts::from_percepts([Percept {
        entity: other,
        number: Some(HUGH),
        kind: Some(VILLAGER),
        player: false,
    }]);
    Fond {
        drives: Drives::default(),
        moods,
        relationships,
        other,
        percepts,
    }
}

impl Fond {
    fn doer(&self) -> Doer<'_> {
        Doer {
            drives: Some(&self.drives),
            moods: Some(&self.moods),
            traits: None,
            relationships: Some(&self.relationships),
        }
    }
}

fn offers(candidates: &[engine_minds::decisions::Candidate], act: AffordanceId) -> bool {
    candidates.iter().any(
        |candidate| matches!(candidate.choice, Choice::Do { affordance, .. } if affordance == act),
    )
}

#[test]
fn two_fond_and_cheerful_villagers_do_not_make_up_out_of_nothing() {
    let (acts, fond) = (acts(), fond());
    let nothing = nearby_knowing(&fond.percepts, &acts, &fond.doer(), &settings(), &|_| {
        knowing(&[])
    });
    assert!(offers(&nothing, TALK));
    assert!(!offers(&nothing, MAKE_UP), "{nothing:?}");
    // With a quarrel between them, it is theirs to choose.
    let quarrelled = nearby_knowing(&fond.percepts, &acts, &fond.doer(), &settings(), &|_| {
        knowing(&[(QUARRELLED, 0.5)])
    });
    assert!(offers(&quarrelled, MAKE_UP));
    let _ = fond.other;
}

#[test]
fn read_without_memories_such_an_act_is_never_offered() {
    let (acts, fond) = (acts(), fond());
    let plain = nearby(&fond.percepts, &acts, &fond.doer(), &settings());
    assert!(offers(&plain, TALK) && !offers(&plain, MAKE_UP));
    let seeing = nearby_seeing(&fond.percepts, &acts, &fond.doer(), &settings(), &|_| None);
    assert!(offers(&seeing, TALK) && !offers(&seeing, MAKE_UP));
}

#[test]
fn nobody_sets_off_in_the_hope_of_an_act_that_requires_a_memory() {
    // Hugh lives away, and Bess is as fond of him as can be. A talk there is worth hoping for;
    // making up is not weighed for someone out of sight.
    let (geography, numbers, fond) = (geography(), numbers(), fond());
    let mut known = KnownEntities::new(&numbers);
    for number in [0, 1, HUGH.0] {
        known.learn(EntityNumber(number));
    }
    let hoped = |acts: &Affordances| {
        let surroundings = Surroundings {
            geography: &geography,
            numbers: &numbers,
            affordances: acts,
            time: geography.at(0.0),
        };
        let traveller = Traveller {
            here: HOME,
            known: &known,
            places: None,
            believed: None,
            walks: None,
            habit: None,
            open: None,
        };
        let entity_of = |number: EntityNumber| (number == HUGH).then_some(fond.other);
        let ways = journeys(
            &traveller,
            &fond.doer(),
            &surroundings,
            &entity_of,
            &settings(),
        );
        assert_eq!(ways.len(), 1);
        assert!(matches!(ways[0].choice, Choice::Go { to: AWAY, .. }));
        ways[0].score
    };
    // The talk's 0.3, less the road's 0.15.
    let with_both = hoped(&acts());
    assert!((with_both - 0.15).abs() < 1.0e-3, "{with_both}");
    // The same village without the requirement would hope for making up: 0.34, less the road.
    let mut unrequired = Affordances::parse(
        &ACTS.replace(
            r#""requires": { "memories": ["quarrelled", "was_wronged"] },"#,
            "",
        ),
        &world_schema(),
        &feelings(),
    )
    .unwrap();
    unrequired.link(&kinds()).unwrap();
    let without = hoped(&unrequired);
    assert!((without - 0.19).abs() < 1.0e-3, "{without}");
}
