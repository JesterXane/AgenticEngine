//! Living Minds Phase 1 step 2d, build 7: joining in. An act may say it can be joined
//! (`joining` in the affordances document), and the decisions document may say leaving a place
//! is (`joining_leaving`). `show_doings` counts what the minds awake in each place are doing,
//! and a villager choosing is drawn to an act, or to set off, by how far the share of the
//! others doing so is past its own point (`DECISIONS.md`, "organic events, build 7").

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::affordances::{AffordanceId, Affordances, Joining};
use engine_minds::data::{DataError, FeelingsSchema, KindId, MAX_TRAITS, WorldSchema};
use engine_minds::decisions::{
    DecisionSettings, Doer, Doing, Intent, Knowledge, decide, score_knowing, show_doings,
};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy};
use engine_minds::feelings::{Drives, GameTime, Traits};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::{EntityNumber, EntityNumbers, KnownEntities, WorldNumber};
use engine_minds::places::Whereabouts;
use engine_minds::senses::{Census, Doings, Kind, Percepts, SENSES_SET, perceive, take_census};
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const HOME: RegionId = RegionId(0);
const AWAY: RegionId = RegionId(1);
const VILLAGER: KindId = KindId(0);
const BOLD: usize = 0;
const SOCIABLE: usize = 1;

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(
        r#"{ "drives": [ { "name": "fed", "rate_per_second": 0 } ],
             "moods": [ { "name": "afraid", "rate_per_second": 0 } ],
             "traits": ["bold", "sociable"] }"#,
    )
    .unwrap()
}

fn world_schema() -> WorldSchema {
    WorldSchema::parse(
        r#"{ "kinds": [ { "name": "villager", "max": 8 }, { "name": "field", "max": 1 },
                        { "name": "forge", "max": 1 } ] }"#,
    )
    .unwrap()
}

fn geography() -> Geography {
    Geography::parse(
        r#"{ "regions": [ { "name": "home" }, { "name": "away" } ],
             "links": [ { "between": ["home", "away"], "cost": 1 } ],
             "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap()
}

/// What can be joined in the village, the owner's numbers (Nov 14): a quarrel and a talk. The
/// appeals are the test's own: a quarrel a little short of worth it, and a talk never chosen.
const ACTS: &str = r#"{ "affordances": [
    { "action": "quarrel", "offered_by": "villager", "seconds": 8,
      "appeal": { "base": -0.1 },
      "joining": { "pull": 1.0, "point": 0.5, "traits": { "bold": -0.4 } } },
    { "action": "talk", "offered_by": "villager", "seconds": 6,
      "appeal": { "base": -5 },
      "joining": { "pull": 0.4, "point": 0.5, "traits": { "sociable": -0.4 } } },
    { "action": "work", "offered_by": "field", "seconds": 30 },
    { "action": "work", "offered_by": "forge", "seconds": 30 }
] }"#;

const QUARREL: AffordanceId = AffordanceId(0);
const TALK: AffordanceId = AffordanceId(1);
const WORK: AffordanceId = AffordanceId(2);
const WORK_AT_THE_FORGE: AffordanceId = AffordanceId(3);

const NOTHING_JOINED: &str = r#"{ "affordances": [
    { "action": "quarrel", "offered_by": "villager", "seconds": 8 }
] }"#;

fn acts(text: &str) -> Affordances {
    Affordances::parse(text, &world_schema(), &feelings())
        .unwrap_or_else(|errors| panic!("{errors:#?}"))
}

/// The village's leaving, the owner's numbers, with the tests' other settings. The intent is
/// drawn almost without chance, so that what a test sees is the score.
const PLAIN_DECISIONS: &str = r#"{
    "need": 1.4, "idle_score": 0.15, "idle_seconds": 6,
    "intent_temperature": 0.005, "target_temperature": 0.01,
    "place": 1, "travel": 0.15, "fear_detour": 8, "seconds_per_cost": 12
}"#;

const LEAVING_IS_JOINED: &str =
    r#""joining_leaving": { "pull": 0.6, "point": 0.3, "traits": { "bold": 0.3 } }"#;

/// The decisions document with this section added.
fn decisions(section: &str) -> String {
    let plain = PLAIN_DECISIONS.trim_end().strip_suffix('}').unwrap();
    format!("{plain}, {section} }}")
}

fn settings() -> DecisionSettings {
    DecisionSettings::parse_knowing(&decisions(LEAVING_IS_JOINED), &feelings())
        .unwrap_or_else(|errors| panic!("{errors:#?}"))
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1.0e-3
}

fn has(errors: &[DataError], document: &str, path: &str) -> bool {
    errors
        .iter()
        .any(|error| error.document == document && error.path == path)
}

fn bold(level: f32) -> Traits {
    let mut traits = Traits::default();
    traits.set(BOLD, level);
    traits
}

// --- the documents ---

#[test]
fn an_act_may_say_it_can_be_joined() {
    let acts = acts(ACTS);
    let mut by_trait = [0.0; MAX_TRAITS];
    by_trait[BOLD] = -0.4;
    assert_eq!(
        acts.get(QUARREL).unwrap().joining,
        Some(Joining {
            pull: 1.0,
            point: 0.5,
            traits: by_trait
        })
    );
    assert_eq!(
        acts.get(TALK).unwrap().joining.unwrap().traits[SOCIABLE],
        -0.4
    );
    assert!(acts.get(WORK).unwrap().joining.is_none());
    assert!(acts.reads_doings());
    assert!(!self::acts(NOTHING_JOINED).reads_doings());
}

#[test]
fn the_same_action_offered_by_two_kinds_is_counted_as_one_act() {
    let acts = acts(ACTS);
    assert_eq!(acts.get(QUARREL).unwrap().counted_as, QUARREL);
    assert_eq!(acts.get(WORK).unwrap().counted_as, WORK);
    assert_eq!(acts.get(WORK_AT_THE_FORGE).unwrap().counted_as, WORK);
}

#[test]
fn every_problem_in_how_an_act_is_joined_is_reported() {
    let errors = Affordances::parse(
        r#"{ "affordances": [
            { "action": "a", "offered_by": "villager", "seconds": 1, "joining": 3 },
            { "action": "b", "offered_by": "villager", "seconds": 1,
              "joining": { "pull": "hard", "point": 2, "traits": { "brave": 1 },
                           "loudly": true } },
            { "action": "c", "offered_by": "villager", "seconds": 1, "joining": {} }
        ] }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap_err();
    for path in [
        "affordances[0].joining",
        "affordances[1].joining.pull",
        "affordances[1].joining.point",
        "affordances[1].joining.traits.brave",
        "affordances[1].joining.loudly",
        "affordances[2].joining.pull",
        "affordances[2].joining.point",
    ] {
        assert!(
            has(&errors, "affordances", path),
            "nothing at {path}: {errors:#?}"
        );
    }
    assert_eq!(errors.len(), 7, "{errors:#?}");
}

#[test]
fn the_decisions_document_may_say_leaving_is_joined() {
    let leaving = settings().joining_leaving.expect("leaving is joined");
    assert_eq!(
        (leaving.pull, leaving.point, leaving.traits[BOLD]),
        (0.6, 0.3, 0.3)
    );
    // A villager's own point: the most timid of the village 0.33, the boldest 0.57.
    assert!(close(leaving.point_of(Some(&bold(0.1))), 0.33));
    assert!(close(leaving.point_of(Some(&bold(0.9))), 0.57));
    // A document that doesn't say reads as it always has, by either way of reading it.
    let plain = DecisionSettings::parse(PLAIN_DECISIONS).unwrap();
    assert_eq!(plain.joining_leaving, None);
    let known = DecisionSettings::parse_knowing(PLAIN_DECISIONS, &feelings()).unwrap();
    assert_eq!(known, plain);
    // And a villager's trait keeps it, whatever else the trait changes.
    assert_eq!(settings().tempered(None).joining_leaving, Some(leaving));
}

#[test]
fn read_without_the_feelings_document_leaving_can_name_no_traits() {
    let errors = DecisionSettings::parse(&decisions(LEAVING_IS_JOINED)).unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert!(
        has(&errors, "decisions", "joining_leaving.traits"),
        "{errors:#?}"
    );
    // Without traits it reads either way.
    let traitless = decisions(r#""joining_leaving": { "pull": 0.6, "point": 0.3 }"#);
    let read = DecisionSettings::parse(&traitless).unwrap();
    assert_eq!(read.joining_leaving.unwrap().traits, [0.0; MAX_TRAITS]);
}

#[test]
fn every_problem_in_how_leaving_is_joined_is_reported() {
    let bad = decisions(
        r#""joining_leaving": { "pull": null, "point": -1, "traits": { "brave": 1 }, "soon": 1 }"#,
    );
    let errors = DecisionSettings::parse_knowing(&bad, &feelings()).unwrap_err();
    for path in [
        "joining_leaving.pull",
        "joining_leaving.point",
        "joining_leaving.traits.brave",
        "joining_leaving.soon",
    ] {
        assert!(
            has(&errors, "decisions", path),
            "nothing at {path}: {errors:#?}"
        );
    }
    assert_eq!(errors.len(), 4, "{errors:#?}");
}

// --- the pull ---

#[test]
fn the_pull_grows_with_how_far_the_share_is_past_a_villagers_own_point() {
    let quarrel = acts(ACTS).get(QUARREL).unwrap().joining.unwrap();
    let (third, two_thirds) = (1.0 / 3.0, 2.0 / 3.0);
    // The table shown with the choice: a hothead, a middling villager and a timid one.
    for (level, point, pulls) in [
        (0.9, 0.14, [0.193, 0.527, 0.86]),
        (0.5, 0.30, [0.033, 0.367, 0.70]),
        (0.1, 0.46, [0.0, 0.207, 0.54]),
    ] {
        let traits = bold(level);
        assert!(close(quarrel.point_of(Some(&traits)), point));
        for (share, pull) in [third, two_thirds, 1.0].into_iter().zip(pulls) {
            let got = quarrel.pull_at(share, Some(&traits));
            assert!(close(got, pull), "bold {level}, share {share}: {got}");
        }
    }
    // Below its point nothing, and never a push away.
    assert_eq!(quarrel.pull_at(0.0, Some(&bold(0.9))), 0.0);
    assert_eq!(quarrel.pull_at(0.1, Some(&bold(0.9))), 0.0);
    // Something with no traits has the act's own point.
    assert!(close(quarrel.point_of(None), 0.5));
    assert!(close(quarrel.pull_at(1.0, None), 0.5));
}

#[test]
fn a_point_stays_between_nobody_and_everybody() {
    let eager = Joining {
        pull: 1.0,
        point: 0.2,
        traits: [-1.0; MAX_TRAITS],
    };
    assert_eq!(eager.point_of(Some(&bold(0.9))), 0.0);
    let aloof = Joining {
        pull: 1.0,
        point: 0.8,
        traits: [1.0; MAX_TRAITS],
    };
    assert_eq!(aloof.point_of(Some(&bold(0.9))), 1.0);
    assert_eq!(aloof.pull_at(1.0, Some(&bold(0.9))), 0.0);
}

#[test]
fn an_acts_score_gains_the_pull_of_those_doing_it() {
    let acts = acts(ACTS);
    let quarrel = acts.get(QUARREL).unwrap();
    let other = World::new().spawn((Whereabouts(HOME),));
    let (content, hothead) = (Drives::default(), bold(0.9));
    let doer = Doer {
        drives: Some(&content),
        moods: None,
        traits: Some(&hothead),
        relationships: None,
    };
    let with = |shares: &[(AffordanceId, f32)]| {
        let known = Knowledge {
            door_open: None,
            shares: shares.to_vec(),
            ..Knowledge::default()
        };
        score_knowing(quarrel, &doer, Some(other), &known, &settings())
    };
    assert!(close(with(&[]), -0.1));
    assert!(close(with(&[(QUARREL, 2.0 / 3.0)]), -0.1 + 0.527));
    // Others talking is no reason to quarrel.
    assert!(close(with(&[(TALK, 1.0)]), -0.1));
}

// --- who is doing what ---

fn world(acts_text: &str, settings: DecisionSettings) -> (World, Schedule) {
    let (geography, schema) = (geography(), world_schema());
    let start = StartState::parse(r#"{ "entities": {} }"#, &schema, &geography).unwrap();
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(settings);
    world.insert_resource(acts(acts_text));
    world.insert_resource(EntityNumbers::new(&geography, &schema, &start));
    world.insert_resource(geography);
    world.insert_resource(Census::default());
    world.insert_resource(Entropy::new(FixedEntropy::new(1), EntropySettings::default()).unwrap());
    let decisions = Part::Decisions.set_name();
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(perceive.in_set(SENSES_SET).after("take_census"));
    schedule.add(show_doings.in_set(decisions).after("perceive"));
    schedule.add(decide.in_set(decisions).after("show_doings"));
    schedule
        .build(&mut world)
        .unwrap_or_else(|problems| panic!("{problems:?}"));
    (world, schedule)
}

fn numbers() -> EntityNumbers {
    let (geography, schema) = (geography(), world_schema());
    let start = StartState::parse(r#"{ "entities": {} }"#, &schema, &geography).unwrap();
    EntityNumbers::new(&geography, &schema, &start)
}

/// A villager in a region, this bold, doing this. Regions are numbers 0 and 1, so villagers
/// are numbered from 2. It knows of both regions.
fn villager(world: &mut World, number: u32, region: RegionId, level: f32, doing: Doing) -> Entity {
    let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
    let mut known = KnownEntities::new(&numbers());
    known.learn(EntityNumber(0));
    known.learn(EntityNumber(1));
    let entity = world.spawn((
        Whereabouts(region),
        Kind(VILLAGER),
        WorldNumber(EntityNumber(number)),
        Percepts::default(),
        stream,
        bold(level),
        Drives::default(),
    ));
    world.insert(entity, known);
    world.insert(entity, Intent::new(doing));
    entity
}

fn quarrelling(with: Entity) -> Doing {
    Doing::Acting {
        affordance: QUARREL,
        target: with,
        since: 0.0,
    }
}

fn working(at: AffordanceId, with: Entity) -> Doing {
    Doing::Acting {
        affordance: at,
        target: with,
        since: 0.0,
    }
}

const LEAVING: Doing = Doing::Going {
    to: AWAY,
    next: AWAY,
    since: 0.0,
    seconds: 12.0,
};

const IDLING: Doing = Doing::Idle { until: 1.0e9 };

#[test]
fn what_those_awake_in_each_place_are_doing_is_counted() {
    let (mut world, mut schedule) = world(ACTS, settings());
    let ada = villager(&mut world, 2, HOME, 0.5, IDLING);
    villager(&mut world, 3, HOME, 0.5, quarrelling(ada));
    villager(&mut world, 4, HOME, 0.5, quarrelling(ada));
    villager(&mut world, 5, HOME, 0.5, working(WORK, ada));
    villager(&mut world, 6, HOME, 0.5, working(WORK_AT_THE_FORGE, ada));
    villager(&mut world, 7, HOME, 0.5, LEAVING);
    let abed = villager(&mut world, 8, HOME, 0.5, quarrelling(ada));
    world.sleep(abed);
    villager(&mut world, 9, AWAY, 0.5, IDLING);
    schedule.run(&mut world);
    let census = world.resource::<Census>().unwrap();
    // Six awake at home; the sleeper is not among them, and work is one act wherever done.
    assert_eq!(
        census.doings(HOME),
        Some(&Doings {
            region: HOME,
            minds: 6,
            leaving: 1,
            acts: vec![(QUARREL, 2), (WORK, 2)],
        })
    );
    // To one of the six who is choosing, the other five: two quarrelling, one on its way out.
    assert!(close(census.share_doing(HOME, QUARREL), 0.4));
    assert!(close(census.share_doing(HOME, WORK), 0.4));
    assert_eq!(census.share_doing(HOME, TALK), 0.0);
    assert!(close(census.share_leaving(HOME), 0.2));
    // Someone alone has no others to join.
    assert_eq!(census.doings(AWAY).unwrap().minds, 1);
    assert_eq!(census.share_doing(AWAY, QUARREL), 0.0);
    assert_eq!(census.share_leaving(AWAY), 0.0);
}

#[test]
fn where_nothing_can_be_joined_nothing_is_counted() {
    let mut plain = settings();
    plain.joining_leaving = None;
    let (mut world, mut schedule) = world(NOTHING_JOINED, plain);
    let ada = villager(&mut world, 2, HOME, 0.5, IDLING);
    villager(&mut world, 3, HOME, 0.5, quarrelling(ada));
    schedule.run(&mut world);
    let census = world.resource::<Census>().unwrap();
    assert_eq!(census.doings(HOME), None);
    assert_eq!(census.share_doing(HOME, QUARREL), 0.0);
}

// --- in a world ---

fn doing(world: &World, npc: Entity) -> Doing {
    world.get::<Intent>(npc).unwrap().doing()
}

/// A hothead and a timid villager, both choosing, among `others` more of whom the first
/// `quarrelling_count` are quarrelling and the rest idle.
fn among(others: usize, quarrelling_count: usize) -> (World, Schedule, Entity, Entity) {
    let (mut world, schedule) = world(ACTS, settings());
    let hothead = villager(&mut world, 2, HOME, 0.9, Doing::Undecided);
    let timid = villager(&mut world, 3, HOME, 0.1, Doing::Undecided);
    for index in 0..others {
        let doing = if index < quarrelling_count {
            quarrelling(hothead)
        } else {
            IDLING
        };
        villager(&mut world, 4 + index as u32, HOME, 0.5, doing);
    }
    (world, schedule, hothead, timid)
}

fn is_quarrelling(world: &World, npc: Entity) -> bool {
    matches!(doing(world, npc), Doing::Acting { affordance, .. } if affordance == QUARREL)
}

#[test]
fn nobody_quarrels_for_no_reason_where_nobody_is_quarrelling() {
    let (mut world, mut schedule, hothead, timid) = among(4, 0);
    schedule.run(&mut world);
    assert!(matches!(doing(&world, hothead), Doing::Idle { .. }));
    assert!(matches!(doing(&world, timid), Doing::Idle { .. }));
}

#[test]
fn a_hothead_joins_a_quarrel_a_timid_villager_stays_out_of() {
    // Each of the two sees five others, three of them quarrelling: a share of 0.6. That is
    // 0.46 past the hothead's point and 0.14 past the timid one's, on a quarrel that scores
    // -0.1 against doing nothing's 0.15.
    let (mut world, mut schedule, hothead, timid) = among(4, 3);
    schedule.run(&mut world);
    assert!(
        is_quarrelling(&world, hothead),
        "{:?}",
        doing(&world, hothead)
    );
    assert!(
        matches!(doing(&world, timid), Doing::Idle { .. }),
        "{:?}",
        doing(&world, timid)
    );
}

#[test]
fn once_nearly_everyone_is_at_it_the_timid_join_too() {
    // Four of five others: 0.8, which is 0.34 past the timid one's point. The hothead, who
    // joins in the same step, is not yet counted.
    let (mut world, mut schedule, hothead, timid) = among(4, 4);
    schedule.run(&mut world);
    assert!(is_quarrelling(&world, hothead));
    assert!(is_quarrelling(&world, timid), "{:?}", doing(&world, timid));
}

#[test]
fn without_the_count_nobody_is_drawn_in() {
    let (geography, schema) = (geography(), world_schema());
    let start = StartState::parse(r#"{ "entities": {} }"#, &schema, &geography).unwrap();
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(settings());
    world.insert_resource(acts(ACTS));
    world.insert_resource(EntityNumbers::new(&geography, &schema, &start));
    world.insert_resource(geography);
    world.insert_resource(Census::default());
    world.insert_resource(Entropy::new(FixedEntropy::new(1), EntropySettings::default()).unwrap());
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(perceive.in_set(SENSES_SET).after("take_census"));
    schedule.add(decide.in_set(Part::Decisions.set_name()).after("perceive"));
    schedule.build(&mut world).unwrap();
    let hothead = villager(&mut world, 2, HOME, 0.9, Doing::Undecided);
    for number in 3..7 {
        villager(&mut world, number, HOME, 0.5, quarrelling(hothead));
    }
    schedule.run(&mut world);
    assert!(matches!(doing(&world, hothead), Doing::Idle { .. }));
}

/// What a villager this bold chooses when the four others with it are all doing this.
fn beside_four(settings: DecisionSettings, level: f32, others: Doing) -> Doing {
    let (mut world, mut schedule) = world(ACTS, settings);
    let chooser = villager(&mut world, 2, HOME, level, Doing::Undecided);
    for number in 4..8 {
        villager(&mut world, number, HOME, 0.5, others);
    }
    schedule.run(&mut world);
    doing(&world, chooser)
}

#[test]
fn a_timid_villager_leaves_with_the_others_and_a_bold_one_stays() {
    // Everyone else is on the way out: a share of 1. The journey itself scores -0.15, the cost
    // of the road, and doing nothing 0.15. The timid one's pull is 0.6 x (1 - 0.33), which
    // carries it; the bold one's is 0.6 x (1 - 0.57), which doesn't.
    let timid = beside_four(settings(), 0.1, LEAVING);
    assert!(matches!(timid, Doing::Going { to: AWAY, .. }), "{timid:?}");
    let stout = beside_four(settings(), 0.9, LEAVING);
    assert!(matches!(stout, Doing::Idle { .. }), "{stout:?}");
}

#[test]
fn nobody_leaves_for_no_reason_where_nobody_is_leaving() {
    let timid = beside_four(settings(), 0.1, IDLING);
    assert!(matches!(timid, Doing::Idle { .. }), "{timid:?}");
}

#[test]
fn where_leaving_is_not_joined_nobody_follows() {
    let mut plain = settings();
    plain.joining_leaving = None;
    let timid = beside_four(plain, 0.1, LEAVING);
    assert!(matches!(timid, Doing::Idle { .. }), "{timid:?}");
}

// --- on a map: those it can see (the walkable village; decided Nov 15, `DECISIONS.md`, "map
// builds 3 and 4": joining in counts those a mind can see) ---

use engine_minds::senses::Percept;
use engine_minds::standing::Standing;

/// The joining world without perceiving, so that a test says whom a mind sees.
fn world_by_sight(settings: DecisionSettings) -> (World, Schedule) {
    let (mut world, _) = world(ACTS, settings);
    let decisions = Part::Decisions.set_name();
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(show_doings.in_set(decisions).after("take_census"));
    schedule.add(decide.in_set(decisions).after("show_doings"));
    schedule
        .build(&mut world)
        .unwrap_or_else(|problems| panic!("{problems:?}"));
    (world, schedule)
}

/// Puts a villager on a map, seeing these others.
fn sees(world: &mut World, who: Entity, others: &[Entity]) {
    world.insert(who, Standing::new((1.0, 1.0), (1.0, 0.0)));
    let numbers: Vec<u32> = others
        .iter()
        .map(|&other| world.get::<WorldNumber>(other).unwrap().0.0)
        .collect();
    world.insert(
        who,
        Percepts::from_percepts(others.iter().zip(numbers).map(|(&entity, number)| Percept {
            entity,
            number: Some(EntityNumber(number)),
            kind: Some(VILLAGER),
            player: false,
        })),
    );
}

#[test]
fn on_a_map_a_timid_villager_leaves_with_those_it_sees_leaving_wherever_they_are() {
    let (mut world, mut schedule) = world_by_sight(settings());
    let chooser = villager(&mut world, 2, HOME, 0.1, Doing::Undecided);
    // Four on their way out, all in the other place, and all in its sight.
    let others: Vec<Entity> = (4..8)
        .map(|number| villager(&mut world, number, AWAY, 0.5, LEAVING))
        .collect();
    sees(&mut world, chooser, &others);
    schedule.run(&mut world);
    assert!(
        matches!(doing(&world, chooser), Doing::Going { to: AWAY, .. }),
        "{:?}",
        doing(&world, chooser)
    );
}

#[test]
fn on_a_map_those_it_does_not_see_leaving_do_not_draw_it() {
    let (mut world, mut schedule) = world_by_sight(settings());
    let chooser = villager(&mut world, 2, HOME, 0.1, Doing::Undecided);
    // Four on their way out beside it, in its own place, and none of them seen.
    for number in 4..8 {
        villager(&mut world, number, HOME, 0.5, LEAVING);
    }
    sees(&mut world, chooser, &[]);
    schedule.run(&mut world);
    assert!(
        matches!(doing(&world, chooser), Doing::Idle { .. }),
        "{:?}",
        doing(&world, chooser)
    );
}

#[test]
fn on_a_map_a_hothead_joins_a_quarrel_it_sees_in_another_place() {
    let (mut world, mut schedule) = world_by_sight(settings());
    let hothead = villager(&mut world, 2, HOME, 0.9, Doing::Undecided);
    // Five in the other place, three quarrelling with it and two idle: a share of 0.6 of those
    // it sees, which carries a hothead (as in the region's case above).
    let others: Vec<Entity> = (0..5)
        .map(|index| {
            let doing = if index < 3 {
                quarrelling(hothead)
            } else {
                IDLING
            };
            villager(&mut world, 4 + index, AWAY, 0.5, doing)
        })
        .collect();
    sees(&mut world, hothead, &others);
    schedule.run(&mut world);
    assert!(
        is_quarrelling(&world, hothead),
        "{:?}",
        doing(&world, hothead)
    );
}
