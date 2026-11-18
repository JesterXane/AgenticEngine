//! Living Minds Phase 1 step 2d, build 4: others see an act. An act may say how it is seen
//! (`seen`): the event kind a witness takes its mood, place feeling and memory from, the change
//! to a witness's regard for the doer, how much more a friend of the one it was done to takes
//! (`sides`), and what excuses the doer (`excused_by`). `land_acts` sends it on and `onlook`
//! lands it on everyone awake in the place but the two (`DECISIONS.md`, "organic events, build
//! 4").

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::affordances::{AffordanceId, Affordances};
use engine_minds::data::{DataError, FeelingsSchema, KindId, WorldSchema};
use engine_minds::decisions::{
    DecisionSettings, Intent, act, decide, finish_on_time, land_acts, onlook,
};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy};
use engine_minds::episodes::{Episode, EpisodeSettings, Episodes, remember, remember_acts};
use engine_minds::events::{EventKindId, EventKinds, Happened, hear, witness};
use engine_minds::feelings::{Drives, GameTime, Moods, SettledAt};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::{EntityNumber, EntityNumbers, WorldNumber};
use engine_minds::places::{PlaceFeelings, Whereabouts};
use engine_minds::relationships::{Regard, Relationships};
use engine_minds::senses::{Census, Kind, Percepts, SENSES_SET, perceive, show_minds, take_census};
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const HOME: RegionId = RegionId(0);
const AWAY: RegionId = RegionId(1);
const VILLAGER: KindId = KindId(0);
const FED: usize = 0;
const RESTED: usize = 1;
const AFRAID: usize = 0;
const CHEERFUL: usize = 1;

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(
        r#"{
            "drives": [ { "name": "fed", "rate_per_second": 0 },
                        { "name": "rested", "rate_per_second": 0 } ],
            "moods": [ { "name": "afraid", "rate_per_second": 0 },
                       { "name": "cheerful", "rate_per_second": 0 } ],
            "traits": []
        }"#,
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

/// What a witness takes from seeing each act: the owner's numbers (Nov 14).
const VILLAGE_SIGHTS: &str = r#"{ "events": [
    { "name": "saw_quarrel", "place_feeling": -0.1,
      "moods": { "cheerful": -0.05, "afraid": 0.03 }, "salience": 0.3 },
    { "name": "saw_kindness", "place_feeling": 0.05, "moods": { "cheerful": 0.03 },
      "salience": 0.2 },
    { "name": "saw_making_up", "place_feeling": 0.05, "salience": 0.2 }
] }"#;

const SAW_QUARREL: EventKindId = EventKindId(0);
const SAW_KINDNESS: EventKindId = EventKindId(1);

fn kinds() -> EventKinds {
    EventKinds::parse(VILLAGE_SIGHTS, &feelings()).unwrap()
}

/// A quarrel and a kindness as they are seen in the village. The appeals are the test's own,
/// so that it is certain who does what to whom: the quarrel goes to the one the doer is fond
/// of, and the comfort to the one who is afraid.
const ACTS: &str = r#"{ "affordances": [
    { "action": "quarrel", "offered_by": "villager", "seconds": 8,
      "to_them": { "moods": { "cheerful": -0.2 } },
      "regard": { "mine": { "trust": -0.1, "affection": -0.1 },
                  "theirs": { "trust": -0.1, "affection": -0.1 } },
      "seen": { "as": "saw_quarrel", "regard": { "trust": -0.04, "affection": -0.04 },
                "sides": 2,
                "excused_by": { "needs": { "fed": 0.4, "rested": 0.4 },
                                "moods": { "afraid": 0.4 }, "most": 0.8 } },
      "appeal": { "base": QUARREL_BASE, "affection": 3 } },
    { "action": "comfort", "offered_by": "villager", "seconds": 8,
      "to_them": { "moods": { "afraid": -0.3 } },
      "seen": { "as": "saw_kindness", "regard": { "trust": 0.03, "affection": 0.02 },
                "sides": 2 },
      "appeal": { "base": COMFORT_BASE, "their_moods": { "afraid": 3 } } }
] }"#;

const QUARREL: AffordanceId = AffordanceId(0);
const COMFORT: AffordanceId = AffordanceId(1);

/// The acts with one of the two certain and the other never chosen.
fn acts(quarrelling: bool) -> String {
    let (quarrel, comfort) = if quarrelling {
        ("5", "-5")
    } else {
        ("-5", "5")
    };
    ACTS.replace("QUARREL_BASE", quarrel)
        .replace("COMFORT_BASE", comfort)
}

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
fn an_act_may_say_how_it_is_seen() {
    let acts = linked(&acts(true));
    let quarrel = acts.get(QUARREL).unwrap();
    let seen = quarrel.seen.as_ref().expect("the quarrel is seen");
    assert_eq!(seen.kind.as_ref().unwrap().kind, Some(SAW_QUARREL));
    assert_eq!(
        seen.regard,
        Regard {
            trust: -0.04,
            affection: -0.04,
            fear: 0.0
        }
    );
    assert_eq!(seen.sides, 2.0);
    assert_eq!(seen.excused_needs[FED], 0.4);
    assert_eq!(seen.excused_needs[RESTED], 0.4);
    assert_eq!(seen.excused_moods[AFRAID], 0.4);
    assert_eq!(seen.excused_most, 0.8);
    assert!(quarrel.reaches_other());
    // A kindness is seen too, and nothing excuses it.
    let comfort = acts.get(COMFORT).unwrap().seen.as_ref().unwrap();
    assert_eq!(comfort.kind.as_ref().unwrap().kind, Some(SAW_KINDNESS));
    assert_eq!(comfort.excused_most, 0.0);
    assert_eq!(comfort.excused_needs, [0.0; 8]);
}

#[test]
fn an_act_seen_only_for_what_it_does_to_regard_names_no_kind() {
    let acts = linked(
        r#"{ "affordances": [
            { "action": "snub", "offered_by": "villager", "seconds": 1,
              "seen": { "regard": { "affection": -0.01 } } },
            { "action": "talk", "offered_by": "villager", "seconds": 6 }
        ] }"#,
    );
    let snub = acts.get(AffordanceId(0)).unwrap();
    assert!(snub.seen.as_ref().unwrap().kind.is_none());
    assert_eq!(snub.seen.as_ref().unwrap().sides, 0.0);
    assert!(snub.reaches_other());
    assert!(acts.get(AffordanceId(1)).unwrap().seen.is_none());
}

#[test]
fn every_problem_in_how_an_act_is_seen_is_reported() {
    let errors = Affordances::parse(
        r#"{ "affordances": [
            { "action": "act", "offered_by": "villager", "seconds": 8,
              "seen": { "as": 3, "regard": { "trust": 5 }, "sides": -1,
                        "excused_by": { "needs": { "afraid": 1 }, "moods": { "fed": 1 },
                                        "most": 2, "least": 0 },
                        "loudly": true } },
            { "action": "other", "offered_by": "villager", "seconds": 8, "seen": true }
        ] }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap_err();
    for path in [
        "affordances[0].seen.as",
        "affordances[0].seen.regard.trust",
        "affordances[0].seen.sides",
        "affordances[0].seen.excused_by.needs.afraid",
        "affordances[0].seen.excused_by.moods.fed",
        "affordances[0].seen.excused_by.most",
        "affordances[0].seen.excused_by.least",
        "affordances[0].seen.loudly",
        "affordances[1].seen",
    ] {
        assert!(has(&errors, path), "nothing at {path}: {errors:#?}");
    }
    assert_eq!(errors.len(), 9, "{errors:#?}");
}

#[test]
fn a_sight_no_event_kind_has_is_a_problem_when_linked() {
    let mut acts = Affordances::parse(
        r#"{ "affordances": [
            { "action": "act", "offered_by": "villager", "seconds": 8,
              "seen": { "as": "saw_a_ghost" } }
        ] }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap();
    let errors = acts.link(&kinds()).unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert!(has(&errors, "affordances[0].seen.as"), "{errors:#?}");
}

// --- an event that leaves some out ---

#[test]
fn an_event_can_pass_two_by() {
    let mut world = World::new();
    let geography = geography();
    let schema = world_schema();
    let start = StartState::parse(r#"{ "entities": {} }"#, &schema, &geography).unwrap();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(kinds());
    world.insert_resource(EntityNumbers::new(&geography, &schema, &start));
    world.insert_resource(geography);
    world.insert_resource(feelings());
    // Since hearing (Nov 15) `witness` reads the census, for the ground of a world on a map.
    world.insert_resource(engine_minds::senses::Census::default());
    let mut schedule = Schedule::new();
    schedule.add(witness.in_set(SENSES_SET));
    schedule.build(&mut world).unwrap();
    let spawn =
        |world: &mut World| world.spawn((Whereabouts(HOME), Moods::default(), SettledAt(0.0)));
    let (ada, bob, cat) = (spawn(&mut world), spawn(&mut world), spawn(&mut world));
    world.send_message(Happened::of_kind(SAW_QUARREL, HOME).apart_from(ada, bob));
    schedule.run(&mut world);
    let afraid = |npc: Entity| world.get::<Moods>(npc).unwrap().get(AFRAID);
    assert_eq!(afraid(ada), 0.0);
    assert_eq!(afraid(bob), 0.0);
    assert!(close(afraid(cat), 0.03));
}

// --- the systems ---

/// Regions are numbers 0 and 1, so villagers are numbered from 2.
const ADA: EntityNumber = EntityNumber(2);
const BOB: EntityNumber = EntityNumber(3);
const CAT: EntityNumber = EntityNumber(4);
const DAN: EntityNumber = EntityNumber(5);
const FAY: EntityNumber = EntityNumber(6);

fn world(acts: &str, onlooking: bool) -> (World, Schedule) {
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
    schedule.add(witness.in_set(SENSES_SET).after("show_minds"));
    schedule.add(hear.in_set(SENSES_SET).after("witness"));
    schedule.add(remember.in_set(Part::Episodes.set_name()).after("hear"));
    schedule.add(perceive.in_set(SENSES_SET).after("remember"));
    schedule.add(act.in_set(decisions).after("perceive"));
    schedule.add(land_acts.in_set(decisions).after("act"));
    let episodes = Part::Episodes.set_name();
    if onlooking {
        schedule.add(onlook.in_set(decisions).after("land_acts"));
        schedule.add(remember_acts.in_set(episodes).after("onlook"));
    } else {
        schedule.add(remember_acts.in_set(episodes).after("land_acts"));
    }
    schedule.add(decide.in_set(decisions).after("remember_acts"));
    schedule
        .build(&mut world)
        .unwrap_or_else(|problems| panic!("{problems:?}"));
    (world, schedule)
}

/// A villager in a region, this fed and rested and this afraid, half cheerful, regarding nobody.
/// `chooses` says whether it decides for itself; the bystanders don't.
fn villager(
    world: &mut World,
    number: EntityNumber,
    region: RegionId,
    (fed, rested, afraid): (f32, f32, f32),
    chooses: bool,
) -> Entity {
    let mut moods = Moods::default();
    moods.set(AFRAID, afraid);
    moods.set(CHEERFUL, 0.5);
    let mut drives = Drives::default();
    drives.set(FED, fed);
    drives.set(RESTED, rested);
    let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
    let entity = world.spawn((
        Whereabouts(region),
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

const WELL: (f32, f32, f32) = (1.0, 1.0, 0.0);

fn regards(world: &mut World, of: Entity, toward: Entity, trust: f32, affection: f32) {
    world.get_mut::<Relationships>(of).unwrap().set(
        toward,
        Regard {
            trust,
            affection,
            fear: 0.0,
        },
    );
}

fn regard(world: &World, of: Entity, toward: Entity) -> Regard {
    world
        .get::<Relationships>(of)
        .unwrap()
        .toward(toward)
        .unwrap_or_default()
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

/// Ada, who quarrels with Bob at home, with Cat and Dan looking on and Fay away. Each of the
/// three thinks 0.5 of Ada; Dan is Bob's friend.
fn a_quarrel_seen(ada_is: (f32, f32, f32), onlooking: bool) -> (World, Schedule, [Entity; 5]) {
    let (mut world, schedule) = world(&acts(true), onlooking);
    let ada = villager(&mut world, ADA, HOME, ada_is, true);
    let bob = villager(&mut world, BOB, HOME, WELL, false);
    let cat = villager(&mut world, CAT, HOME, WELL, false);
    let dan = villager(&mut world, DAN, HOME, WELL, false);
    let fay = villager(&mut world, FAY, AWAY, WELL, false);
    for onlooker in [cat, dan, fay] {
        regards(&mut world, onlooker, ada, 0.5, 0.5);
    }
    regards(&mut world, bob, ada, 0.5, 0.5);
    regards(&mut world, dan, bob, 0.7, 0.7);
    // What picks Bob out as the one Ada quarrels with (the test's own appeal).
    regards(&mut world, ada, bob, 1.0, 1.0);
    (world, schedule, [ada, bob, cat, dan, fay])
}

#[test]
fn those_who_see_a_quarrel_think_less_of_who_began_it_and_a_friend_of_the_other_most() {
    let (mut world, mut schedule, [ada, bob, cat, dan, fay]) = a_quarrel_seen(WELL, true);
    // Nothing is seen until it is done.
    play(&mut world, &mut schedule, 1, 8);
    assert!(close(regard(&world, cat, ada).trust, 0.5));
    play(&mut world, &mut schedule, 9, 11);
    // A stranger to Bob: the act's own change. Bob's friend at 0.7: 2.4 times it.
    let (cats, dans) = (regard(&world, cat, ada), regard(&world, dan, ada));
    assert!(
        close(cats.trust, 0.46) && close(cats.affection, 0.46),
        "{cats:?}"
    );
    assert!(
        close(dans.trust, 0.404) && close(dans.affection, 0.404),
        "{dans:?}"
    );
    // Fay was elsewhere and thinks as she did.
    assert!(close(regard(&world, fay, ada).trust, 0.5));
    // The one set on takes the act's own change, not a witness's.
    assert!(close(regard(&world, bob, ada).trust, 0.4));
    // Dan thinks no less of his friend for being set on.
    assert!(close(regard(&world, dan, bob).affection, 0.7));
}

#[test]
fn a_witness_takes_the_sights_mood_place_feeling_and_memory() {
    let (mut world, mut schedule, [ada, bob, cat, _, fay]) = a_quarrel_seen(WELL, true);
    play(&mut world, &mut schedule, 1, 12);
    let mood = |npc: Entity, index: usize| world.get::<Moods>(npc).unwrap().get(index);
    let home = |npc: Entity| {
        world
            .get::<PlaceFeelings>(npc)
            .unwrap()
            .feeling(HOME, geography().at(0.0))
    };
    // Cat saw it: a little less cheerful, a little afraid, and the place a little spoiled.
    assert!(close(mood(cat, CHEERFUL), 0.45));
    assert!(close(mood(cat, AFRAID), 0.03));
    assert!(close(home(cat), -0.1));
    let hers = memories(&world, cat);
    assert_eq!(hers.len(), 1, "{hers:?}");
    assert_eq!(hers[0].what, Some(SAW_QUARREL));
    assert_eq!(hers[0].who, Some(ADA), "she remembers who began it");
    assert!(close(hers[0].intensity, 0.3));
    // The two themselves take the act, and are not their own witnesses.
    assert!(
        close(mood(bob, CHEERFUL), 0.3),
        "the quarrel's own 0.2, and no more"
    );
    assert_eq!(mood(bob, AFRAID), 0.0);
    assert_eq!(home(ada), 0.0);
    assert_eq!(home(bob), 0.0);
    assert!(memories(&world, ada).is_empty() && memories(&world, bob).is_empty());
    // And Fay, elsewhere, saw nothing.
    assert!(close(mood(fay, CHEERFUL), 0.5));
    assert!(memories(&world, fay).is_empty());
}

#[test]
fn one_visibly_out_of_sorts_is_excused_by_those_looking_on() {
    // Ada is starving and exhausted: 0.4 + 0.4, the most a quarrel is excused.
    let (mut world, mut schedule, [ada, bob, cat, dan, _]) = a_quarrel_seen((0.0, 0.0, 0.0), true);
    play(&mut world, &mut schedule, 1, 11);
    // A fifth of what a quarrel by someone well costs: 0.008, and 2.4 times that for Dan.
    assert!(
        close(regard(&world, cat, ada).trust, 0.492),
        "{:?}",
        regard(&world, cat, ada)
    );
    assert!(
        close(regard(&world, dan, ada).trust, 0.4808),
        "{:?}",
        regard(&world, dan, ada)
    );
    // The one set on does not excuse it (the owner's choice).
    assert!(close(regard(&world, bob, ada).trust, 0.4));
    let _ = ada;
}

#[test]
fn being_partly_out_of_sorts_excuses_in_part() {
    // Half fed, rested, and 0.5 afraid: 0.2 + 0 + 0.2.
    let (mut world, mut schedule, [ada, _, cat, _, _]) = a_quarrel_seen((0.5, 1.0, 0.5), true);
    play(&mut world, &mut schedule, 1, 11);
    assert!(
        close(regard(&world, cat, ada).trust, 0.5 - 0.04 * 0.6),
        "{:?}",
        regard(&world, cat, ada)
    );
}

#[test]
fn a_kindness_seen_raises_the_doer_in_others_eyes() {
    let (mut world, mut schedule) = world(&acts(false), true);
    let ada = villager(&mut world, ADA, HOME, WELL, true);
    let bob = villager(&mut world, BOB, HOME, (1.0, 1.0, 0.6), false);
    let cat = villager(&mut world, CAT, HOME, WELL, false);
    let dan = villager(&mut world, DAN, HOME, WELL, false);
    regards(&mut world, dan, bob, 0.7, 0.7);
    play(&mut world, &mut schedule, 1, 12);
    // From a stranger's nothing: the act's own change, and 2.4 times it for Bob's friend.
    let (cats, dans) = (regard(&world, cat, ada), regard(&world, dan, ada));
    assert!(
        close(cats.trust, 0.03) && close(cats.affection, 0.02),
        "{cats:?}"
    );
    assert!(
        close(dans.trust, 0.072) && close(dans.affection, 0.048),
        "{dans:?}"
    );
    // And a memory of a kindness, naming her.
    let seen = memories(&world, cat);
    assert_eq!(seen.len(), 1);
    assert_eq!((seen[0].what, seen[0].who), (Some(SAW_KINDNESS), Some(ADA)));
    let _ = bob;
}

#[test]
fn an_act_that_comes_to_nothing_is_not_seen() {
    let (mut world, mut schedule, [ada, bob, cat, _, _]) = a_quarrel_seen(WELL, true);
    play(&mut world, &mut schedule, 1, 4);
    world.get_mut::<Whereabouts>(bob).unwrap().0 = AWAY;
    play(&mut world, &mut schedule, 5, 12);
    assert!(close(regard(&world, cat, ada).trust, 0.5));
    assert!(memories(&world, cat).is_empty());
}

#[test]
fn without_the_system_that_looks_on_nobody_sees_an_act() {
    let (mut world, mut schedule, [ada, bob, cat, dan, _]) = a_quarrel_seen(WELL, false);
    play(&mut world, &mut schedule, 1, 12);
    // The act itself still lands on the two.
    assert!(close(regard(&world, bob, ada).trust, 0.4));
    for onlooker in [cat, dan] {
        assert!(close(regard(&world, onlooker, ada).trust, 0.5));
        assert!(memories(&world, onlooker).is_empty());
    }
}

// --- on a map: those who see it (the walkable village; decided Nov 15, `DECISIONS.md`, "map
// build 3, where a mind stands": a mind knows only what its eyes see) ---

use engine_map::Map;
use engine_minds::standing::{Eyes, Ground, Standing};

/// Twenty cells by six of grass: home is the west half, away the east.
fn halves() -> Ground {
    let rows = |row: String| {
        (0..6)
            .map(|_| format!("\"{row}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let map = Map::parse(&format!(
        r#"{{ "tile": 32,
             "grounds": [ {{ "name": "grass", "letter": "g", "walk": true, "rank": 0 }} ],
             "ground": [{}],
             "areas": [ {{ "name": "home", "letter": "h" }}, {{ "name": "away", "letter": "a" }} ],
             "area": [{}] }}"#,
        rows("g".repeat(20)),
        rows(format!("{}{}", "h".repeat(10), "a".repeat(10)))
    ))
    .unwrap_or_else(|errors| panic!("{errors:#?}"));
    let eyes = Eyes {
        degrees: 120.0,
        reach: 12.0,
        near: 2.0,
    };
    let mut ground = Ground::from_map(&map, &geography(), eyes).unwrap();
    ground.set_speed(2.0).unwrap();
    ground
}

/// The quarrel on the map. Ada and Bob side by side at home. Cat at home, four tiles off with
/// her back to them; Dan at home too, behind Cat, looking away; Fay away, eight tiles east of
/// them, looking their way.
fn a_quarrel_on_a_map() -> (World, Schedule, [Entity; 5]) {
    let (mut world, schedule, everyone) = a_quarrel_seen(WELL, true);
    let [ada, bob, cat, dan, fay] = everyone;
    world.insert_resource(Census::with_ground(halves()));
    let east = (1.0, 0.0);
    let west = (-1.0, 0.0);
    world.insert(ada, Standing::new((3.5, 2.5), east));
    world.insert(bob, Standing::new((4.5, 2.5), west));
    world.insert(cat, Standing::new((0.5, 5.5), west));
    world.insert(dan, Standing::new((0.5, 0.5), (0.0, -1.0)));
    world.insert(fay, Standing::new((12.5, 2.5), west));
    (world, schedule, everyone)
}

#[test]
fn on_a_map_those_who_see_a_quarrel_take_it_wherever_they_are_and_nobody_else() {
    let (mut world, mut schedule, [ada, bob, cat, dan, fay]) = a_quarrel_on_a_map();
    play(&mut world, &mut schedule, 1, 12);
    // It happened between the two.
    assert!(close(regard(&world, bob, ada).trust, 0.4));
    // Fay, in the other place, saw it: she thinks less of Ada, and remembers it.
    let fays = regard(&world, fay, ada);
    assert!(close(fays.trust, 0.46), "{fays:?}");
    let hers = memories(&world, fay);
    assert_eq!(hers.len(), 1, "{hers:?}");
    assert_eq!(hers[0].what, Some(SAW_QUARREL));
    assert!(close(world.get::<Moods>(fay).unwrap().get(CHEERFUL), 0.45));
    // Cat and Dan, at home with them, had their backs turned: nothing changes for them.
    for unseeing in [cat, dan] {
        assert!(close(regard(&world, unseeing, ada).trust, 0.5));
        assert!(memories(&world, unseeing).is_empty());
        assert!(close(
            world.get::<Moods>(unseeing).unwrap().get(CHEERFUL),
            0.5
        ));
    }
}

/// Heard, not seen (decided Nov 15, `DECISIONS.md`, "what hearing does"): with the quarrel's sight
/// loud, those at home with their backs turned hear it, turn to it and take half its mood, and
/// think no less of Ada, whom they didn't see; Fay, who saw it, takes it whole.
#[test]
fn on_a_map_those_who_hear_a_loud_quarrel_turn_to_it_and_take_half_its_mood() {
    let (mut world, mut schedule, [ada, _, cat, dan, fay]) = a_quarrel_on_a_map();
    let loud = VILLAGE_SIGHTS.replace(
        r#""salience": 0.3 },"#,
        r#""salience": 0.3, "loud": { "tiles": 20, "through_walls": 12 } },"#,
    );
    world.insert_resource(EventKinds::parse(&loud, &feelings()).unwrap());
    play(&mut world, &mut schedule, 1, 12);
    let cheerful = |npc: Entity| world.get::<Moods>(npc).unwrap().get(CHEERFUL);
    for hearer in [cat, dan] {
        assert!(close(cheerful(hearer), 0.475), "{}", cheerful(hearer));
        assert!(close(regard(&world, hearer, ada).trust, 0.5));
        assert!(memories(&world, hearer).is_empty());
        // Facing where Ada stood.
        let standing = world.get::<Standing>(hearer).unwrap();
        let (at, (fx, fy)) = (standing.at(), standing.facing());
        let (wx, wy) = (3.5 - at.0, 2.5 - at.1);
        let along =
            (fx * wx + fy * wy) / engine_core::math::sqrt(f64::from(wx * wx + wy * wy)) as f32;
        assert!(along > 0.999, "{at:?} faces {fx}, {fy}");
    }
    assert!(close(cheerful(fay), 0.45), "{}", cheerful(fay));
}
