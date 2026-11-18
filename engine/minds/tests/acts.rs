//! Living Minds Phase 1 step 2d, build 2: acts that reach the one they are done to. An
//! affordance may change the other villager's drives and moods (`to_them`) and how each of the
//! two regards the other (`regard`), and an appeal may be pulled by the doer's own unmet needs
//! (`needs`). `act` hands a finished act to `land_acts`, which lands it on both only if they are
//! still in the same region (`DECISIONS.md`, "organic events, build 2").

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::affordances::{AffordanceId, Affordances};
use engine_minds::data::{DataError, FeelingsSchema, KindId, WorldSchema};
use engine_minds::decisions::{
    DecisionSettings, Doer, Doing, Intent, act, decide, finish_on_time, land_acts, score,
    score_seeing,
};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy};
use engine_minds::feelings::{Drives, GameTime, Moods, SettledAt};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::EntityNumbers;
use engine_minds::places::Whereabouts;
use engine_minds::relationships::{Regard, Relationships};
use engine_minds::senses::{
    Census, Kind, Percepts, SENSES_SET, Shown, perceive, show_minds, take_census,
};
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const HOME: RegionId = RegionId(0);
const AWAY: RegionId = RegionId(1);
const VILLAGER: KindId = KindId(0);
const FIRST: AffordanceId = AffordanceId(0);
// The village's feelings, in its document's order.
const FED: usize = 0;
const RESTED: usize = 1;
const COMPANY: usize = 3;
const AFRAID: usize = 0;
const CHEERFUL: usize = 1;

/// The showcase village's drives, moods and traits, held still so a test's sums are exact.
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
    WorldSchema::parse(r#"{ "kinds": [ { "name": "villager", "max": 4 } ] }"#).unwrap()
}

fn geography() -> Geography {
    Geography::parse(
        r#"{ "regions": [ { "name": "home" }, { "name": "away" } ], "links": [],
             "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap()
}

/// The three acts with the numbers the owner took on Nov 14, as they will go into the village's
/// affordances document in build 10.
const VILLAGE_ACTS: &str = r#"{ "affordances": [
    { "action": "comfort", "offered_by": "villager", "seconds": 8,
      "drives": { "company": 0.2 }, "moods": { "cheerful": 0.05 },
      "to_them": { "moods": { "afraid": -0.3, "cheerful": 0.1 } },
      "regard": { "mine": { "affection": 0.02 },
                  "theirs": { "trust": 0.05, "affection": 0.05 } },
      "appeal": { "base": -0.6, "their_moods": { "afraid": 1.2 }, "affection": 0.4,
                  "moods": { "afraid": -0.5 } } },
    { "action": "share_food", "offered_by": "villager", "seconds": 10,
      "drives": { "fed": -0.25, "company": 0.2 },
      "to_them": { "drives": { "fed": 0.35 }, "moods": { "cheerful": 0.1 } },
      "regard": { "mine": { "affection": 0.03 },
                  "theirs": { "trust": 0.08, "affection": 0.08 } },
      "appeal": { "base": -0.7, "their_needs": { "fed": 1.2 }, "affection": 0.5 } },
    { "action": "quarrel", "offered_by": "villager", "seconds": 8,
      "moods": { "cheerful": -0.15 },
      "to_them": { "moods": { "cheerful": -0.2, "afraid": 0.05 } },
      "regard": { "mine": { "trust": -0.1, "affection": -0.1 },
                  "theirs": { "trust": -0.1, "affection": -0.1, "fear": 0.05 } },
      "appeal": { "base": -0.9, "needs": { "fed": 0.4, "rested": 0.4 },
                  "moods": { "afraid": 0.3, "cheerful": -0.4 },
                  "trust": -0.6, "affection": -0.8 } }
] }"#;

const COMFORT: AffordanceId = AffordanceId(0);
const SHARE_FOOD: AffordanceId = AffordanceId(1);
const QUARREL: AffordanceId = AffordanceId(2);

fn parsed(text: &str) -> Affordances {
    Affordances::parse(text, &world_schema(), &feelings())
        .unwrap_or_else(|errors| panic!("{errors:#?}"))
}

/// One act as the affordances document, with an appeal that makes a villager certain to do it.
fn one_act(body: &str) -> String {
    format!(
        r#"{{ "affordances": [ {{ "action": "act", "offered_by": "villager", "seconds": 8,
            {body}, "appeal": {{ "base": 1 }} }} ] }}"#
    )
}

/// The village's own weight for needs and its score for idling, at temperatures so low the best
/// choice is certain.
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
fn an_act_may_change_the_one_it_is_done_to() {
    let acts = parsed(VILLAGE_ACTS);
    let comfort = acts.get(COMFORT).unwrap();
    assert_eq!(comfort.to_them_moods[AFRAID], -0.3);
    assert_eq!(comfort.to_them_moods[CHEERFUL], 0.1);
    assert_eq!(comfort.to_them_drives, [0.0; 8]);
    let share = acts.get(SHARE_FOOD).unwrap();
    assert_eq!(share.to_them_drives[FED], 0.35);
    // What it costs its doer is the affordance's own change, as before.
    assert_eq!(share.drives[FED], -0.25);
    for id in [COMFORT, SHARE_FOOD, QUARREL] {
        assert!(acts.get(id).unwrap().reaches_other(), "{id:?}");
    }
}

#[test]
fn an_act_may_change_how_the_two_regard_each_other() {
    let acts = parsed(VILLAGE_ACTS);
    let comfort = acts.get(COMFORT).unwrap();
    assert_eq!(
        comfort.regard_mine,
        Regard {
            trust: 0.0,
            affection: 0.02,
            fear: 0.0
        }
    );
    assert_eq!(
        comfort.regard_theirs,
        Regard {
            trust: 0.05,
            affection: 0.05,
            fear: 0.0
        }
    );
    let quarrel = acts.get(QUARREL).unwrap();
    assert_eq!(quarrel.regard_mine.trust, -0.1);
    assert_eq!(quarrel.regard_theirs.fear, 0.05);
}

#[test]
fn an_affordance_that_says_neither_reaches_nobody() {
    let plain = parsed(
        r#"{ "affordances": [
            { "action": "talk", "offered_by": "villager", "seconds": 6,
              "drives": { "company": 0.4 }, "appeal": { "affection": 0.3 } }
        ] }"#,
    );
    let talk = plain.get(FIRST).unwrap();
    assert!(!talk.reaches_other());
    assert_eq!(talk.regard_mine, Regard::default());
    assert_eq!(talk.regard_theirs, Regard::default());
    assert_eq!(talk.appeal.needs, [0.0; 8]);
}

#[test]
fn every_problem_in_what_an_act_does_to_the_other_is_reported() {
    let errors = Affordances::parse(
        r#"{ "affordances": [
            { "action": "act", "offered_by": "villager", "seconds": 8,
              "to_them": { "drives": { "afraid": 0.1, "fed": 2 }, "moods": { "fed": 0.1 },
                           "traits": {} },
              "regard": { "mine": { "trust": 3, "liking": 0.1 }, "theirs": 0.5, "ours": {} },
              "appeal": { "needs": { "cheerful": 1, "fed": "much" } } },
            { "action": "other", "offered_by": "villager", "seconds": 8, "to_them": 4 }
        ] }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap_err();
    for path in [
        "affordances[0].to_them.drives.afraid",
        "affordances[0].to_them.drives.fed",
        "affordances[0].to_them.moods.fed",
        "affordances[0].to_them.traits",
        "affordances[0].regard.mine.trust",
        "affordances[0].regard.mine.liking",
        "affordances[0].regard.theirs",
        "affordances[0].regard.ours",
        "affordances[0].appeal.needs.cheerful",
        "affordances[0].appeal.needs.fed",
        "affordances[1].to_them",
    ] {
        assert!(has(&errors, path), "nothing at {path}: {errors:#?}");
    }
    assert_eq!(errors.len(), 11, "{errors:#?}");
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

fn shown(afraid: f32, fed: f32) -> Shown {
    let mut shown = Shown::NOTHING;
    shown.moods[AFRAID] = afraid;
    shown.drives[FED] = fed;
    shown
}

#[test]
fn an_appeal_may_be_pulled_by_the_doers_own_unmet_needs() {
    let acts = parsed(VILLAGE_ACTS);
    let quarrel = acts.get(QUARREL).unwrap();
    assert_eq!(quarrel.appeal.needs[FED], 0.4);
    assert_eq!(quarrel.appeal.needs[RESTED], 0.4);
    let strangers = Relationships::default();
    let calm = moods(0.0, 0.0);
    let with = |fed: f32, rested: f32| {
        let drives = drives(fed, rested, 1.0);
        score(
            quarrel,
            &doer(&drives, &calm, &strangers),
            None,
            &settings(),
        )
    };
    // Fed and rested: only the base. Starving: 0.4 more. Starving and exhausted: 0.8 more.
    assert!(close(with(1.0, 1.0), -0.9));
    assert!(close(with(0.0, 1.0), -0.5));
    assert!(close(with(0.0, 0.0), -0.1));
    assert!(close(with(0.5, 0.5), -0.5));
}

#[test]
fn the_villages_acts_score_as_they_were_proposed() {
    let acts = parsed(VILLAGE_ACTS);
    let stranger = Relationships::default();
    // A friend: affection 0.7.
    let friend = World::new().spawn((Whereabouts(HOME),));
    let mut friendly = Relationships::default();
    friendly.set(
        friend,
        Regard {
            trust: 0.7,
            affection: 0.7,
            fear: 0.0,
        },
    );
    let calm = moods(0.0, 0.0);
    let half_company = drives(1.0, 1.0, 0.5);

    // Comforting a friend who is 0.6 afraid: -0.6 + 1.2 x 0.6 + 0.4 x 0.7 + 1.4 x 0.2 x 0.5.
    let comfort = acts.get(COMFORT).unwrap();
    let to_friend = score_seeing(
        comfort,
        &doer(&half_company, &calm, &friendly),
        Some(friend),
        Some(&shown(0.6, 1.0)),
        &settings(),
    );
    assert!(close(to_friend, 0.54), "{to_friend}");
    // A stranger that afraid still outscores idling's 0.15; a calm one does not.
    let to_stranger = |afraid: f32| {
        score_seeing(
            comfort,
            &doer(&half_company, &calm, &stranger),
            Some(friend),
            Some(&shown(afraid, 1.0)),
            &settings(),
        )
    };
    assert!(close(to_stranger(0.6), 0.26));
    assert!(to_stranger(0.0) < settings().idle_score);
    // And a comforter who is afraid itself is held back.
    let frightened = moods(0.8, 0.0);
    let from_fear = score_seeing(
        comfort,
        &doer(&half_company, &frightened, &friendly),
        Some(friend),
        Some(&shown(0.6, 1.0)),
        &settings(),
    );
    assert!(close(from_fear, 0.54 - 0.4), "{from_fear}");

    // Sharing food with a starving friend when fed: -0.7 + 1.2 + 0.35, and company's 0.14.
    let share = acts.get(SHARE_FOOD).unwrap();
    let fed_giver = score_seeing(
        share,
        &doer(&half_company, &calm, &friendly),
        Some(friend),
        Some(&shown(0.0, 0.0)),
        &settings(),
    );
    assert!(close(fed_giver, 0.99), "{fed_giver}");
    // A giver who is hungry too is held back by what it costs: 1.4 x -0.25 x 0.8 less.
    let hungry = drives(0.2, 1.0, 0.5);
    let hungry_giver = score_seeing(
        share,
        &doer(&hungry, &calm, &friendly),
        Some(friend),
        Some(&shown(0.0, 0.0)),
        &settings(),
    );
    assert!(close(hungry_giver, 0.99 - 0.28), "{hungry_giver}");

    // A quarrel is rare for now: starving, exhausted and afraid beside a stranger it only
    // matches idling, and with a friend it is far below.
    let quarrel = acts.get(QUARREL).unwrap();
    let wretched = drives(0.0, 0.0, 1.0);
    let scared = moods(0.8, 0.0);
    let at_stranger = score(
        quarrel,
        &doer(&wretched, &scared, &stranger),
        Some(friend),
        &settings(),
    );
    assert!(close(at_stranger, 0.14), "{at_stranger}");
    let at_friend = score(
        quarrel,
        &doer(&wretched, &scared, &friendly),
        Some(friend),
        &settings(),
    );
    assert!(close(at_friend, 0.14 - 0.42 - 0.56), "{at_friend}");
}

// --- landing ---

/// A world with the whole loop: the timer, the census, what minds show, perceiving, `act`,
/// `land_acts` and `decide`.
fn world(acts: &str) -> (World, Schedule) {
    let (geography, schema) = (geography(), world_schema());
    let start = StartState::parse(r#"{ "entities": {} }"#, &schema, &geography).unwrap();
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(settings());
    world.insert_resource(parsed(acts));
    world.insert_resource(feelings());
    world.insert_resource(EntityNumbers::new(&geography, &schema, &start));
    world.insert_resource(geography);
    world.insert_resource(Census::default());
    world.insert_resource(Entropy::new(FixedEntropy::new(1), EntropySettings::default()).unwrap());
    let decisions = Part::Decisions.set_name();
    let mut schedule = Schedule::new();
    schedule.add(finish_on_time.in_set(decisions));
    schedule.add(take_census.in_set(SENSES_SET).after("finish_on_time"));
    schedule.add(show_minds.in_set(SENSES_SET).after("take_census"));
    schedule.add(perceive.in_set(SENSES_SET).after("show_minds"));
    schedule.add(act.in_set(decisions).after("perceive"));
    schedule.add(land_acts.in_set(decisions).after("act"));
    schedule.add(decide.in_set(decisions).after("land_acts"));
    schedule
        .build(&mut world)
        .unwrap_or_else(|problems| panic!("{problems:?}"));
    (world, schedule)
}

/// A villager at home with these drives and moods, regarding nobody yet.
fn villager(world: &mut World, drives: Drives, moods: Moods) -> Entity {
    let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
    let entity = world.spawn((
        Whereabouts(HOME),
        Kind(VILLAGER),
        Intent::default(),
        Percepts::default(),
        stream,
        moods,
        drives,
        SettledAt(0.0),
    ));
    world.insert(entity, Relationships::default());
    entity
}

/// Plays game seconds `from..=to`, a step a second.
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

fn drive(world: &World, npc: Entity, index: usize) -> f32 {
    world.get::<Drives>(npc).unwrap().get(index)
}

fn mood(world: &World, npc: Entity, index: usize) -> f32 {
    world.get::<Moods>(npc).unwrap().get(index)
}

fn regard(world: &World, of: Entity, toward: Entity) -> Regard {
    world
        .get::<Relationships>(of)
        .unwrap()
        .toward(toward)
        .unwrap_or_default()
}

/// Ada, calm and content, and Bob, 0.6 afraid, with the comfort act alone in the world.
fn comforting() -> (World, Schedule, Entity, Entity) {
    let (mut world, schedule) = world(
        r#"{ "affordances": [
            { "action": "comfort", "offered_by": "villager", "seconds": 8,
              "drives": { "company": 0.2 }, "moods": { "cheerful": 0.05 },
              "to_them": { "moods": { "afraid": -0.3, "cheerful": 0.1 } },
              "regard": { "mine": { "affection": 0.02 },
                          "theirs": { "trust": 0.05, "affection": 0.05 } },
              "appeal": { "base": -0.6, "their_moods": { "afraid": 1.2 }, "affection": 0.4,
                          "moods": { "afraid": -0.5 } } }
        ] }"#,
    );
    let ada = villager(&mut world, drives(1.0, 1.0, 0.5), moods(0.0, 0.0));
    let bob = villager(&mut world, drives(1.0, 1.0, 1.0), moods(0.6, 0.0));
    (world, schedule, ada, bob)
}

#[test]
fn comfort_lands_on_both_when_it_is_done() {
    let (mut world, mut schedule, ada, bob) = comforting();
    play(&mut world, &mut schedule, 1, 1);
    assert_eq!(
        acting(&world, ada),
        Some((COMFORT, bob)),
        "ada sees bob afraid"
    );
    assert_eq!(acting(&world, bob), None);
    // Nothing lands while it is being done.
    play(&mut world, &mut schedule, 2, 8);
    assert!(close(mood(&world, bob, AFRAID), 0.6));
    assert!(close(drive(&world, ada, COMPANY), 0.5));
    // It takes 8 seconds from the first; two more steps see it finished and landed.
    play(&mut world, &mut schedule, 9, 10);
    // The one comforted.
    assert!(close(mood(&world, bob, AFRAID), 0.3));
    assert!(close(mood(&world, bob, CHEERFUL), 0.1));
    // The comforter.
    assert!(close(drive(&world, ada, COMPANY), 0.7));
    assert!(close(mood(&world, ada, CHEERFUL), 0.05));
    // And how each regards the other.
    let (hers, his) = (regard(&world, ada, bob), regard(&world, bob, ada));
    assert!(
        close(hers.affection, 0.02) && close(hers.trust, 0.0),
        "{hers:?}"
    );
    assert!(
        close(his.trust, 0.05) && close(his.affection, 0.05),
        "{his:?}"
    );
}

#[test]
fn an_act_comes_to_nothing_if_the_other_has_left() {
    let (mut world, mut schedule, ada, bob) = comforting();
    play(&mut world, &mut schedule, 1, 4);
    assert_eq!(acting(&world, ada), Some((COMFORT, bob)));
    // Bob walks off half way through.
    world.get_mut::<Whereabouts>(bob).unwrap().0 = AWAY;
    play(&mut world, &mut schedule, 5, 12);
    // Neither is changed, and neither's regard.
    assert!(close(mood(&world, bob, AFRAID), 0.6));
    assert!(close(mood(&world, bob, CHEERFUL), 0.0));
    assert!(close(drive(&world, ada, COMPANY), 0.5));
    assert!(close(mood(&world, ada, CHEERFUL), 0.0));
    assert_eq!(regard(&world, ada, bob), Regard::default());
    assert_eq!(regard(&world, bob, ada), Regard::default());
    // Ada has chosen again, and with nobody in sight she idles.
    assert!(matches!(
        world.get::<Intent>(ada).unwrap().doing(),
        Doing::Idle { .. }
    ));
}

#[test]
fn sharing_food_costs_the_giver_and_feeds_the_other() {
    let (mut world, mut schedule) = world(&one_act(
        r#""drives": { "fed": -0.25, "company": 0.2 },
           "to_them": { "drives": { "fed": 0.35 }, "moods": { "cheerful": 0.1 } },
           "regard": { "mine": { "affection": 0.03 },
                       "theirs": { "trust": 0.08, "affection": 0.08 } }"#,
    ));
    let ada = villager(&mut world, drives(1.0, 1.0, 0.5), moods(0.0, 0.0));
    let bob = villager(&mut world, drives(0.1, 1.0, 1.0), moods(0.0, 0.0));
    // Hold Bob still: he would do the act too, and the test is about Ada's.
    world.remove::<Intent>(bob);
    play(&mut world, &mut schedule, 1, 10);
    assert!(
        close(drive(&world, ada, FED), 0.75),
        "{}",
        drive(&world, ada, FED)
    );
    assert!(close(drive(&world, ada, COMPANY), 0.7));
    assert!(
        close(drive(&world, bob, FED), 0.45),
        "{}",
        drive(&world, bob, FED)
    );
    assert!(close(mood(&world, bob, CHEERFUL), 0.1));
    assert!(close(regard(&world, ada, bob).affection, 0.03));
    let his = regard(&world, bob, ada);
    assert!(
        close(his.trust, 0.08) && close(his.affection, 0.08),
        "{his:?}"
    );
}

#[test]
fn a_quarrel_costs_both_their_cheer_and_their_regard() {
    let (mut world, mut schedule) = world(&one_act(
        r#""moods": { "cheerful": -0.15 },
           "to_them": { "moods": { "cheerful": -0.2, "afraid": 0.05 } },
           "regard": { "mine": { "trust": -0.1, "affection": -0.1 },
                       "theirs": { "trust": -0.1, "affection": -0.1, "fear": 0.05 } }"#,
    ));
    let ada = villager(&mut world, drives(1.0, 1.0, 1.0), moods(0.0, 0.5));
    let bob = villager(&mut world, drives(1.0, 1.0, 1.0), moods(0.0, 0.5));
    world.remove::<Intent>(bob);
    let friends = Regard {
        trust: 0.5,
        affection: 0.5,
        fear: 0.0,
    };
    world
        .get_mut::<Relationships>(ada)
        .unwrap()
        .set(bob, friends);
    world
        .get_mut::<Relationships>(bob)
        .unwrap()
        .set(ada, friends);
    play(&mut world, &mut schedule, 1, 10);
    assert!(close(mood(&world, ada, CHEERFUL), 0.35));
    assert!(close(mood(&world, bob, CHEERFUL), 0.3));
    assert!(close(mood(&world, bob, AFRAID), 0.05));
    let (hers, his) = (regard(&world, ada, bob), regard(&world, bob, ada));
    assert!(
        close(hers.trust, 0.4) && close(hers.affection, 0.4),
        "{hers:?}"
    );
    assert!(close(hers.fear, 0.0));
    assert!(
        close(his.trust, 0.4) && close(his.affection, 0.4),
        "{his:?}"
    );
    assert!(close(his.fear, 0.05));
}

#[test]
fn an_action_that_reaches_nobody_lands_as_it_always_did() {
    // Talking changes only the talker, and still does so if the other has walked off.
    let (mut world, mut schedule) = world(&one_act(r#""drives": { "company": 0.4 }"#));
    let ada = villager(&mut world, drives(1.0, 1.0, 0.5), moods(0.0, 0.0));
    let bob = villager(&mut world, drives(1.0, 1.0, 1.0), moods(0.0, 0.0));
    world.remove::<Intent>(bob);
    play(&mut world, &mut schedule, 1, 4);
    world.get_mut::<Whereabouts>(bob).unwrap().0 = AWAY;
    play(&mut world, &mut schedule, 5, 9);
    assert!(close(drive(&world, ada, COMPANY), 0.9));
    assert_eq!(regard(&world, ada, bob), Regard::default());
}

#[test]
fn without_the_system_that_lands_acts_an_act_changes_nobody() {
    // A schedule from before this build: the act finishes and nothing lands it.
    let (mut world, _) = comforting_world_only();
    let decisions = Part::Decisions.set_name();
    let mut schedule = Schedule::new();
    schedule.add(finish_on_time.in_set(decisions));
    schedule.add(take_census.in_set(SENSES_SET).after("finish_on_time"));
    schedule.add(show_minds.in_set(SENSES_SET).after("take_census"));
    schedule.add(perceive.in_set(SENSES_SET).after("show_minds"));
    schedule.add(act.in_set(decisions).after("perceive"));
    schedule.add(decide.in_set(decisions).after("act"));
    schedule.build(&mut world).unwrap();
    let ada = villager(&mut world, drives(1.0, 1.0, 0.5), moods(0.0, 0.0));
    let bob = villager(&mut world, drives(1.0, 1.0, 1.0), moods(0.6, 0.0));
    play(&mut world, &mut schedule, 1, 12);
    assert!(close(mood(&world, bob, AFRAID), 0.6));
    assert!(close(drive(&world, ada, COMPANY), 0.5));
}

fn comforting_world_only() -> (World, Schedule) {
    world(
        r#"{ "affordances": [
            { "action": "comfort", "offered_by": "villager", "seconds": 8,
              "drives": { "company": 0.2 },
              "to_them": { "moods": { "afraid": -0.3 } },
              "appeal": { "base": -0.6, "their_moods": { "afraid": 1.2 } } }
        ] }"#,
    )
}

// --- on a map: an act lands if the two are within a step (the walkable village, map build 4;
// decided Nov 15, `DECISIONS.md`, "map builds 3 and 4": a villager walks up to the one it acts
// on, and open country is no place) ---

use engine_map::Map;
use engine_minds::standing::{Eyes, Ground, Standing};

/// Ten cells by six of grass: home is the west half, away the east.
fn halves() -> Ground {
    let rows = |row: &str| {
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
        rows("gggggggggg"),
        rows("hhhhhaaaaa")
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

/// The comforting pair on the map, Ada at `hers` and Bob at `his`, facing each other.
fn comforting_on_map(hers: (f32, f32), his: (f32, f32)) -> (World, Schedule, Entity, Entity) {
    let (mut world, schedule, ada, bob) = comforting();
    world.insert_resource(Census::with_ground(halves()));
    world.insert(ada, Standing::new(hers, (his.0 - hers.0, his.1 - hers.1)));
    world.insert(bob, Standing::new(his, (hers.0 - his.0, hers.1 - his.1)));
    (world, schedule, ada, bob)
}

#[test]
fn on_a_map_an_act_lands_on_one_beside_it_in_another_place() {
    // Ada at the east edge of home, Bob a step east of her, in away.
    let (mut world, mut schedule, ada, bob) = comforting_on_map((4.5, 2.5), (5.5, 2.5));
    world.get_mut::<Whereabouts>(bob).unwrap().0 = AWAY;
    play(&mut world, &mut schedule, 1, 4);
    assert_eq!(acting(&world, ada), Some((COMFORT, bob)));
    play(&mut world, &mut schedule, 5, 12);
    // Comforted, though the two are in different places.
    assert!(
        close(mood(&world, bob, AFRAID), 0.3),
        "{}",
        mood(&world, bob, AFRAID)
    );
    assert!(close(drive(&world, ada, COMPANY), 0.7));
}

#[test]
fn on_a_map_an_act_comes_to_nothing_if_the_other_has_walked_off() {
    let (mut world, mut schedule, ada, bob) = comforting_on_map((1.5, 2.5), (2.5, 2.5));
    play(&mut world, &mut schedule, 1, 4);
    assert_eq!(acting(&world, ada), Some((COMFORT, bob)));
    // Bob walks three tiles off half way through, and is still at home.
    world.get_mut::<Standing>(bob).unwrap().stand((4.5, 4.5));
    play(&mut world, &mut schedule, 5, 12);
    assert!(
        close(mood(&world, bob, AFRAID), 0.6),
        "{}",
        mood(&world, bob, AFRAID)
    );
    assert!(close(drive(&world, ada, COMPANY), 0.5));
    assert_eq!(regard(&world, bob, ada), Regard::default());
}

/// On several maps (map build 5), an act reaches only one on the same map, however near their
/// numbers.
#[test]
fn on_a_map_an_act_comes_to_nothing_if_the_other_is_on_another_map() {
    let (mut world, mut schedule, ada, bob) = comforting_on_map((1.5, 2.5), (2.5, 2.5));
    play(&mut world, &mut schedule, 1, 4);
    assert_eq!(acting(&world, ada), Some((COMFORT, bob)));
    // Bob is put on the second map at the same spot half way through.
    world.insert(bob, Standing::on(1, (2.5, 2.5), (-1.0, 0.0)));
    play(&mut world, &mut schedule, 5, 12);
    assert!(
        close(mood(&world, bob, AFRAID), 0.6),
        "{}",
        mood(&world, bob, AFRAID)
    );
    assert!(close(drive(&world, ada, COMPANY), 0.5));
}
