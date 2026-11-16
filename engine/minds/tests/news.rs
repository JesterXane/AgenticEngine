//! Living Minds Phase 1 step 2d, build 8, third part: news of what someone did passes in talk.
//! An event kind may say what it is told as (`told_as`) and what a hearer comes to think of
//! the one it is about (`heard`). `socialize` notes who chatted, and `tell_news` has each of
//! the two tell the other what is most on its mind that the other has not heard: the hearer
//! remembers the tale, and thinks better or worse of its subject by its belief in the teller,
//! the teller's slant and its own bend. And with that, standing is plain data
//! (`DECISIONS.md`, "organic events, build 8").

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::affordances::{AffordanceId, Affordances};
use engine_minds::data::{DataError, FeelingsSchema, WorldSchema};
use engine_minds::decisions::{DecisionSettings, Doer, Knowledge, score_knowing};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy};
use engine_minds::episodes::{Episode, EpisodeSettings, Episodes, remember_acts};
use engine_minds::events::{EventKindId, EventKinds};
use engine_minds::feelings::{Drives, GameTime};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::gossip::{ChattedAt, GossipSettings, GossipTally, socialize, tell_news};
use engine_minds::known::{EntityNumber, EntityNumbers, KnownEntities, WorldNumber};
use engine_minds::places::{PlaceFeelings, Whereabouts};
use engine_minds::relationships::{Regard, Relationships};
use engine_minds::senses::{Census, SENSES_SET, take_census};
use engine_minds::start::StartState;
use engine_minds::temperament::{Rate, Temper, Temperament, TraitId};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const HOME: RegionId = RegionId(0);

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(
        r#"{ "drives": [ { "name": "fed", "rate_per_second": 0 } ],
             "moods": [ { "name": "afraid", "rate_per_second": 0 } ], "traits": [] }"#,
    )
    .unwrap()
}

fn world_schema() -> WorldSchema {
    WorldSchema::parse(r#"{ "kinds": [ { "name": "villager", "max": 8 } ] }"#).unwrap()
}

fn geography() -> Geography {
    Geography::parse(
        r#"{ "regions": [ { "name": "home" }, { "name": "away" } ], "links": [],
             "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap()
}

/// What is told in the village and as what, the owner's numbers (Nov 14). What one did oneself
/// (`quarrelled`) is not told.
const KINDS: &str = r#"{ "events": [
    { "name": "saw_quarrel", "place_feeling": -0.1, "salience": 0.3, "told_as": "heard_quarrel" },
    { "name": "was_wronged", "place_feeling": -0.4, "salience": 0.7, "told_as": "heard_quarrel" },
    { "name": "quarrelled", "place_feeling": -0.2, "salience": 0.5 },
    { "name": "saw_kindness", "place_feeling": 0.05, "salience": 0.2,
      "told_as": "heard_kindness" },
    { "name": "heard_quarrel", "salience": 0.2, "told_as": "heard_quarrel",
      "heard": { "regard": { "trust": -0.04, "affection": -0.04 } } },
    { "name": "heard_kindness", "salience": 0.15, "told_as": "heard_kindness",
      "heard": { "regard": { "trust": 0.03, "affection": 0.02 } } }
] }"#;

const SAW_QUARREL: EventKindId = EventKindId(0);
const WAS_WRONGED: EventKindId = EventKindId(1);
const QUARRELLED: EventKindId = EventKindId(2);
const SAW_KINDNESS: EventKindId = EventKindId(3);
const HEARD_QUARREL: EventKindId = EventKindId(4);
const HEARD_KINDNESS: EventKindId = EventKindId(5);

fn kinds() -> EventKinds {
    EventKinds::parse(KINDS, &feelings()).unwrap_or_else(|errors| panic!("{errors:#?}"))
}

const PLAIN_GOSSIP: &str = r#"{
    "chats_per_hour": 3600000, "stranger_affection": 0.3, "stranger_trust": 0.3,
    "strength": 1, "noise": 0, "share_chance": 0, "calming": 0.2
}"#;

fn gossip(rumour: bool) -> GossipSettings {
    let text = if rumour {
        let plain = PLAIN_GOSSIP.trim_end().strip_suffix('}').unwrap();
        format!(r#"{plain}, "rumour": {{ "bend": 1, "slant": 1, "retold": 0.7 }} }}"#)
    } else {
        PLAIN_GOSSIP.to_string()
    };
    GossipSettings::parse(&text).unwrap_or_else(|errors| panic!("{errors:#?}"))
}

/// A regard is kept to 16 bits.
fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 2.0e-4
}

fn has(errors: &[DataError], path: &str) -> bool {
    errors
        .iter()
        .any(|error| error.document == "events" && error.path == path)
}

// --- the events document ---

#[test]
fn a_kind_may_say_what_it_is_told_as_and_what_a_hearer_thinks() {
    let kinds = kinds();
    assert_eq!(kinds.get(SAW_QUARREL).unwrap().told_as, Some(HEARD_QUARREL));
    assert_eq!(kinds.get(WAS_WRONGED).unwrap().told_as, Some(HEARD_QUARREL));
    assert_eq!(kinds.get(QUARRELLED).unwrap().told_as, None);
    // A tale is told on as itself.
    assert_eq!(
        kinds.get(HEARD_QUARREL).unwrap().told_as,
        Some(HEARD_QUARREL)
    );
    assert_eq!(
        kinds.get(HEARD_QUARREL).unwrap().heard,
        Regard {
            trust: -0.04,
            affection: -0.04,
            fear: 0.0
        }
    );
    assert_eq!(kinds.get(SAW_QUARREL).unwrap().heard, Regard::default());
}

#[test]
fn every_problem_in_how_a_kind_is_told_is_reported() {
    let errors = EventKinds::parse(
        r#"{ "events": [
            { "name": "a", "told_as": "nothing_there" },
            { "name": "b", "told_as": 3 },
            { "name": "c", "heard": true },
            { "name": "d", "heard": { "regard": { "trust": 5 }, "loudly": 1 } }
        ] }"#,
        &feelings(),
    )
    .unwrap_err();
    for path in [
        "events[0].told_as",
        "events[1].told_as",
        "events[2].heard",
        "events[3].heard.regard.trust",
        "events[3].heard.loudly",
    ] {
        assert!(has(&errors, path), "nothing at {path}: {errors:#?}");
    }
    assert_eq!(errors.len(), 5, "{errors:#?}");
}

// --- telling ---

/// Regions are numbers 0 and 1, so villagers are numbered from 2.
const ADA: EntityNumber = EntityNumber(2);
const EVE: EntityNumber = EntityNumber(6);

fn world(rumour: bool, telling: bool) -> (World, Schedule) {
    let (geography, schema) = (geography(), world_schema());
    let start = StartState::parse(r#"{ "entities": {} }"#, &schema, &geography).unwrap();
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(kinds());
    world.insert_resource(gossip(rumour));
    world.insert_resource(
        EpisodeSettings::parse(r#"{ "rate_per_second": 0, "consolidation": 0.5 }"#).unwrap(),
    );
    world.insert_resource(EntityNumbers::new(&geography, &schema, &start));
    world.insert_resource(geography);
    world.insert_resource(Census::default());
    world.insert_resource(GossipTally::default());
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    if telling {
        schedule.add(
            tell_news
                .in_set(Part::Gossip.set_name())
                .after("take_census"),
        );
        schedule.add(
            remember_acts
                .in_set(Part::Episodes.set_name())
                .after("tell_news"),
        );
    } else {
        schedule.add(
            remember_acts
                .in_set(Part::Episodes.set_name())
                .after("take_census"),
        );
    }
    schedule
        .build(&mut world)
        .unwrap_or_else(|problems| panic!("{problems:?}"));
    (world, schedule)
}

fn villager(world: &mut World, number: EntityNumber) -> Entity {
    let entity = world.spawn((
        Whereabouts(HOME),
        WorldNumber(number),
        Episodes::default(),
        PlaceFeelings::default(),
    ));
    world.insert(entity, Relationships::default());
    entity
}

/// Ada, of whom tales are told; Cat, who has something to tell; Dan, who hears it from Cat and
/// trusts her 0.5; and Eve and Fay, who hear it later.
struct Village {
    world: World,
    schedule: Schedule,
    ada: Entity,
    cat: Entity,
    dan: Entity,
    eve: Entity,
    fay: Entity,
}

fn village_with(rumour: bool, telling: bool) -> Village {
    let (mut world, schedule) = world(rumour, telling);
    let ada = villager(&mut world, ADA);
    let _bob = villager(&mut world, EntityNumber(3));
    let cat = villager(&mut world, EntityNumber(4));
    let dan = villager(&mut world, EntityNumber(5));
    let eve = villager(&mut world, EVE);
    let fay = villager(&mut world, EntityNumber(7));
    let mut village = Village {
        world,
        schedule,
        ada,
        cat,
        dan,
        eve,
        fay,
    };
    village.thinks(dan, cat, (0.5, 0.0, 0.0));
    village
}

fn village() -> Village {
    village_with(true, true)
}

impl Village {
    fn thinks(&mut self, who: Entity, of: Entity, (trust, affection, fear): (f32, f32, f32)) {
        self.world.get_mut::<Relationships>(who).unwrap().set(
            of,
            Regard {
                trust,
                affection,
                fear,
            },
        );
    }

    fn regard(&self, who: Entity, of: Entity) -> Option<Regard> {
        self.world.get::<Relationships>(who).unwrap().toward(of)
    }

    fn recalls(&mut self, who: Entity, what: EventKindId, about: EntityNumber, intensity: f32) {
        self.world.get_mut::<Episodes>(who).unwrap().admit(
            Episode {
                what: Some(what),
                place: HOME,
                who: Some(about),
                felt: 0.0,
                intensity,
                when: 0.0,
            },
            0.0,
            0.0,
        );
    }

    fn is(&mut self, who: Entity, rate: Rate, value: f32) {
        let temper = Temper::NEUTRAL.with(rate, value);
        self.world.insert(who, Temperament::new(TraitId(0), temper));
    }

    /// Two chat, and each tells the other what it will.
    fn chat(&mut self, one: Entity, other: Entity) {
        self.world
            .resource_mut::<GossipTally>()
            .unwrap()
            .record(one, other);
        self.schedule.run(&mut self.world);
    }

    /// What someone remembers: each memory's kind, whom it is about and how strong.
    fn memories(&self, who: Entity) -> Vec<(EventKindId, EntityNumber, f32)> {
        self.world
            .get::<Episodes>(who)
            .unwrap()
            .iter()
            .map(|held| (held.what.unwrap(), held.who.unwrap(), held.intensity))
            .collect()
    }

    fn remembers(&self, who: Entity, what: EventKindId, about: EntityNumber) -> Option<f32> {
        self.memories(who)
            .into_iter()
            .find(|&(kind, subject, _)| kind == what && subject == about)
            .map(|(_, _, intensity)| intensity)
    }
}

#[test]
fn a_witness_tells_and_the_hearer_remembers_it_as_hearsay() {
    let mut village = village();
    let (ada, cat, dan) = (village.ada, village.cat, village.dan);
    village.recalls(cat, SAW_QUARREL, ADA, 0.3);
    // Dan thinks evenly of Ada: as fond as afraid, so his own leaning bends nothing.
    village.thinks(dan, ada, (0.5, 0.5, 0.5));
    village.chat(cat, dan);
    // Hearing is fainter than seeing: the tale's own 0.2.
    let heard = village
        .remembers(dan, HEARD_QUARREL, ADA)
        .expect("dan heard of it");
    assert!(close(heard, 0.2), "{heard}");
    // And he thinks less of Ada by what seeing it costs unexcused, x his trust in Cat.
    let ada_to_dan = village.regard(dan, ada).unwrap();
    assert!(
        close(ada_to_dan.trust, 0.48) && close(ada_to_dan.affection, 0.48),
        "{ada_to_dan:?}"
    );
    // Cat, who told it, hears nothing back: Dan had nothing to tell.
    assert_eq!(village.memories(cat).len(), 1);
}

#[test]
fn someone_untrusted_is_still_believed_a_little() {
    let mut village = village();
    let (ada, cat, eve) = (village.ada, village.cat, village.eve);
    village.recalls(cat, SAW_QUARREL, ADA, 0.3);
    village.thinks(eve, ada, (0.5, 0.5, 0.5));
    // Eve has no trust in Cat: the least anyone is believed, 0.3.
    village.chat(cat, eve);
    assert!(close(
        village.regard(eve, ada).unwrap().trust,
        0.5 - 0.04 * 0.3
    ));
}

#[test]
fn the_teller_slants_it_by_what_it_thinks_of_them() {
    // A teller who fears Ada tells a quarrel of hers at 1.5; one fond of her at 0.3.
    for (cat_thinks, taken) in [((0.0, 0.0, 0.5), 1.5), ((0.5, 0.7, 0.0), 0.3)] {
        let mut village = village();
        let (ada, cat, dan) = (village.ada, village.cat, village.dan);
        village.recalls(cat, SAW_QUARREL, ADA, 0.3);
        village.thinks(cat, ada, cat_thinks);
        village.thinks(dan, ada, (0.5, 0.5, 0.5));
        village.chat(cat, dan);
        let trust = village.regard(dan, ada).unwrap().trust;
        assert!(
            close(trust, 0.5 - 0.04 * 0.5 * taken),
            "{cat_thinks:?}: {trust}"
        );
    }
}

#[test]
fn the_hearer_bends_it_by_what_it_already_thought() {
    // Someone fond of Ada takes a quarrel of hers at 0.3; someone afraid of her at 1.5.
    for (dan_thinks, taken) in [((0.5, 0.7, 0.0), 0.3), ((0.5, 0.0, 0.5), 1.5)] {
        let mut village = village();
        let (ada, cat, dan) = (village.ada, village.cat, village.dan);
        village.recalls(cat, SAW_QUARREL, ADA, 0.3);
        village.thinks(dan, ada, dan_thinks);
        village.chat(cat, dan);
        let trust = village.regard(dan, ada).unwrap().trust;
        assert!(
            close(trust, 0.5 - 0.04 * 0.5 * taken),
            "{dan_thinks:?}: {trust}"
        );
    }
}

#[test]
fn good_news_travels_the_same_way() {
    let mut village = village();
    let (ada, cat, dan) = (village.ada, village.cat, village.dan);
    village.recalls(cat, SAW_KINDNESS, ADA, 0.2);
    village.thinks(dan, ada, (0.5, 0.5, 0.5));
    village.chat(cat, dan);
    let heard = village
        .remembers(dan, HEARD_KINDNESS, ADA)
        .expect("dan heard of it");
    assert!(close(heard, 0.15), "{heard}");
    let thinks = village.regard(dan, ada).unwrap();
    assert!(
        close(thinks.trust, 0.515) && close(thinks.affection, 0.51),
        "{thinks:?}"
    );
}

#[test]
fn a_tale_is_fainter_each_time_it_is_retold() {
    let mut village = village();
    let (ada, cat, dan, eve, fay) = (
        village.ada,
        village.cat,
        village.dan,
        village.eve,
        village.fay,
    );
    village.recalls(cat, SAW_QUARREL, ADA, 0.3);
    for hearer in [eve, fay] {
        village.thinks(hearer, ada, (0.5, 0.5, 0.5));
    }
    village.thinks(eve, dan, (1.0, 0.0, 0.0));
    village.thinks(fay, eve, (1.0, 0.0, 0.0));
    village.chat(cat, dan);
    village.chat(dan, eve);
    village.chat(eve, fay);
    // Seen at 0.3; heard at 0.2; retold at 0.7 of the teller's own memory each time.
    assert!(close(
        village.remembers(dan, HEARD_QUARREL, ADA).unwrap(),
        0.2
    ));
    assert!(close(
        village.remembers(eve, HEARD_QUARREL, ADA).unwrap(),
        0.14
    ));
    assert!(close(
        village.remembers(fay, HEARD_QUARREL, ADA).unwrap(),
        0.098
    ));
    // And what it does to a hearer's regard is fainter with it: 0.7 of the whole for Eve, who
    // trusts Dan wholly. Fay takes 0.49 of it from Eve, who by now is 0.028 less fond of Ada
    // than afraid of her and so tells it that much harder.
    assert!(close(
        village.regard(eve, ada).unwrap().trust,
        0.5 - 0.04 * 0.7
    ));
    assert!(close(
        village.regard(fay, ada).unwrap().trust,
        0.5 - 0.04 * 0.49 * 1.028
    ));
}

#[test]
fn a_teller_tells_what_is_most_on_its_mind_one_thing_a_chat() {
    let mut village = village();
    let (cat, dan) = (village.cat, village.dan);
    village.recalls(cat, SAW_KINDNESS, ADA, 0.2);
    village.recalls(cat, WAS_WRONGED, EVE, 0.7);
    village.chat(cat, dan);
    // The wrong done her, which is the stronger memory, and only that.
    let heard = village.memories(dan);
    assert_eq!(heard.len(), 1, "{heard:?}");
    assert_eq!((heard[0].0, heard[0].1), (HEARD_QUARREL, EVE));
    // Next time, the next thing.
    village.chat(cat, dan);
    assert!(village.remembers(dan, HEARD_KINDNESS, ADA).is_some());
    // And then she has nothing he has not heard.
    village.chat(cat, dan);
    assert_eq!(village.memories(dan).len(), 2);
}

#[test]
fn nobody_is_told_what_they_saw_or_what_is_about_themselves() {
    let mut village = village();
    let (ada, cat, dan) = (village.ada, village.cat, village.dan);
    village.recalls(cat, SAW_QUARREL, ADA, 0.3);
    // Dan saw it too.
    village.recalls(dan, SAW_QUARREL, ADA, 0.3);
    village.chat(cat, dan);
    assert_eq!(village.remembers(dan, HEARD_QUARREL, ADA), None);
    assert_eq!(village.remembers(cat, HEARD_QUARREL, ADA), None);
    // And nobody tells Ada of Ada.
    village.chat(cat, ada);
    assert!(village.memories(ada).is_empty());
}

#[test]
fn what_one_did_oneself_is_not_told() {
    let mut village = village();
    let (ada, dan) = (village.ada, village.dan);
    // Ada remembers quarrelling with Eve, which no document says is told.
    village.recalls(ada, QUARRELLED, EVE, 0.5);
    village.chat(ada, dan);
    assert!(village.memories(dan).is_empty());
}

#[test]
fn everyone_remembers_a_tale_of_a_stranger_but_only_the_gullible_think_the_better_for_it() {
    // Dan has never dealt with Ada. He hears of a kindness of hers.
    let mut ordinary = village();
    let (ada, cat, dan) = (ordinary.ada, ordinary.cat, ordinary.dan);
    ordinary.recalls(cat, SAW_KINDNESS, ADA, 0.2);
    ordinary.chat(cat, dan);
    assert!(ordinary.remembers(dan, HEARD_KINDNESS, ADA).is_some());
    assert_eq!(ordinary.regard(dan, ada), None);
    // The most gullible Dan takes all of what his trust in Cat carries.
    let mut gullible = village();
    let (ada, cat, dan) = (gullible.ada, gullible.cat, gullible.dan);
    gullible.is(dan, Rate::Gullible, 2.0);
    gullible.recalls(cat, SAW_KINDNESS, ADA, 0.2);
    gullible.chat(cat, dan);
    let thinks = gullible.regard(dan, ada).expect("a first opinion");
    assert!(
        close(thinks.trust, 0.015) && close(thinks.affection, 0.01),
        "{thinks:?}"
    );
    // And one halfway there, half of it.
    let mut halfway = village();
    let (ada, cat, dan) = (halfway.ada, halfway.cat, halfway.dan);
    halfway.is(dan, Rate::Gullible, 1.5);
    halfway.recalls(cat, SAW_KINDNESS, ADA, 0.2);
    halfway.chat(cat, dan);
    assert!(close(halfway.regard(dan, ada).unwrap().trust, 0.0075));
}

#[test]
fn without_the_rumour_section_or_without_the_system_nothing_is_told() {
    for (rumour, telling) in [(false, true), (true, false)] {
        let mut village = village_with(rumour, telling);
        let (ada, cat, dan) = (village.ada, village.cat, village.dan);
        village.recalls(cat, SAW_QUARREL, ADA, 0.3);
        village.thinks(dan, ada, (0.5, 0.5, 0.5));
        village.chat(cat, dan);
        assert!(village.memories(dan).is_empty(), "{rumour} {telling}");
        assert!(close(village.regard(dan, ada).unwrap().trust, 0.5));
    }
}

// --- who chatted ---

#[test]
fn socialize_notes_who_chatted_this_step_and_only_this_step() {
    let (geography, schema) = (geography(), world_schema());
    let start = StartState::parse(r#"{ "entities": {} }"#, &schema, &geography).unwrap();
    let numbers = EntityNumbers::new(&geography, &schema, &start);
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(gossip(false));
    world.insert_resource(numbers.clone());
    world.insert_resource(geography);
    world.insert_resource(Census::default());
    world.insert_resource(GossipTally::default());
    world.insert_resource(Entropy::new(FixedEntropy::new(3), EntropySettings::default()).unwrap());
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(
        socialize
            .in_set(Part::Gossip.set_name())
            .after("take_census"),
    );
    schedule.build(&mut world).unwrap();
    let gossiper = |world: &mut World| {
        let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
        world.spawn((
            Whereabouts(HOME),
            ChattedAt(0.0),
            stream,
            PlaceFeelings::default(),
            KnownEntities::new(&numbers),
        ))
    };
    let (one, other) = (gossiper(&mut world), gossiper(&mut world));
    // A second on, at a thousand chats a second, both start one.
    world.resource_mut::<GameTime>().unwrap().seconds = 1.0;
    schedule.run(&mut world);
    let tally = world.resource::<GossipTally>().unwrap();
    assert_eq!(tally.met(), [(one, other), (other, one)]);
    assert_eq!(tally.chats, 2);
    // The clock stands still, nobody chats, and the note is of this step.
    schedule.run(&mut world);
    let tally = world.resource::<GossipTally>().unwrap();
    assert!(tally.met().is_empty());
    assert_eq!(tally.chats, 2);
}

// --- standing ---

#[test]
fn kindness_goes_to_those_known_to_be_kind() {
    // The village's standing pulls on comfort, the owner's numbers: +1.0 for a kindness of
    // theirs seen or heard of, -0.8 for a quarrel, each x how strong the memory is.
    let mut acts = Affordances::parse(
        r#"{ "affordances": [
            { "action": "comfort", "offered_by": "villager", "seconds": 8,
              "appeal": { "base": -0.6,
                          "memories": { "saw_kindness": 1.0, "heard_kindness": 1.0,
                                        "saw_quarrel": -0.8, "heard_quarrel": -0.8 } } }
        ] }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap();
    acts.link(&kinds()).unwrap();
    let comfort = acts.get(AffordanceId(0)).unwrap();
    let other = World::new().spawn((Whereabouts(HOME),));
    let content = Drives::default();
    let doer = Doer {
        drives: Some(&content),
        moods: None,
        traits: None,
        relationships: None,
    };
    let settings = DecisionSettings::parse(
        r#"{ "need": 1.4, "idle_score": 0.15, "idle_seconds": 6, "intent_temperature": 0.12,
             "target_temperature": 0.1, "place": 1, "travel": 0.15, "fear_detour": 8,
             "seconds_per_cost": 12 }"#,
    )
    .unwrap();
    let knowing = |memories: &[(EventKindId, f32)]| {
        let known = Knowledge {
            door_open: None,
            memories: memories.to_vec(),
            ..Knowledge::default()
        };
        score_knowing(comfort, &doer, Some(other), &known, &settings)
    };
    assert!(close(knowing(&[]), -0.6));
    // Heard to have been kind, at a tale's 0.15; seen to be, at 0.2.
    assert!(close(knowing(&[(HEARD_KINDNESS, 0.15)]), -0.45));
    assert!(close(knowing(&[(SAW_KINDNESS, 0.2)]), -0.4));
    // Heard to have quarrelled, at 0.2.
    assert!(close(knowing(&[(HEARD_QUARREL, 0.2)]), -0.76));
    // Both, of the same villager.
    assert!(close(
        knowing(&[(HEARD_KINDNESS, 0.15), (HEARD_QUARREL, 0.2)]),
        -0.61
    ));
}
