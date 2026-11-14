//! Living Minds Phase 1 step 2d, build 9, second part: villagers act on what they believe.
//! `believe` has each awake mind look at those in sight, and `decide` then reads the mind's
//! belief of another where it used to read what the other shows: for an act done to them, for
//! envy, and for a journey to where they live (`DECISIONS.md`, "organic events, build 9").

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::affordances::{AffordanceId, Affordances};
use engine_minds::beliefs::{BeliefRates, Beliefs, believe};
use engine_minds::data::{FeelingsSchema, KindId, WorldSchema};
use engine_minds::decisions::{DecisionSettings, Doing, Intent, decide};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy};
use engine_minds::feelings::{Drives, GameTime, Moods};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::{EntityNumber, EntityNumbers, KnownEntities, WorldNumber};
use engine_minds::places::Whereabouts;
use engine_minds::senses::{
    Census, Kind, Percepts, SENSES_SET, Shown, perceive, show_minds, take_census,
};
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const HOME: RegionId = RegionId(0);
const AWAY: RegionId = RegionId(1);
const VILLAGER: KindId = KindId(0);
const FED: usize = 0;
const AFRAID: usize = 0;
const CHEERFUL: usize = 1;

/// Fear fades with the village's half-life of 120 seconds, and a first impression lingers 30.
fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(
        r#"{ "drives": [ { "name": "fed", "rate_per_second": 0 } ],
             "moods": [ { "name": "afraid", "half_life_seconds": 120 },
                        { "name": "cheerful", "rate_per_second": 0 } ],
             "traits": [],
             "beliefs": { "linger_half_seconds": 30 } }"#,
    )
    .unwrap()
}

fn rates() -> BeliefRates {
    feelings().belief_rates().unwrap()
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

const BESS: EntityNumber = EntityNumber(2);
const HUGH: EntityNumber = EntityNumber(3);

/// Comfort, drawn by the other's fear as in the village, and worth doing once that fear is
/// believed above 0.54. Envy as in the village, at a cost that shows.
const ACTS: &str = r#"{ "affordances": [
    { "action": "comfort", "offered_by": "villager", "seconds": 8,
      "to_them": { "moods": { "afraid": -0.3 } },
      "appeal": { "base": -0.5, "their_moods": { "afraid": 1.2 } } }
  ],
  "envy": { "mood": "cheerful", "cost": 0.5, "drives": { "fed": 1 } } }"#;

const COMFORT: AffordanceId = AffordanceId(0);

fn settings() -> DecisionSettings {
    DecisionSettings::parse(
        r#"{ "need": 1.4, "idle_score": 0.15, "idle_seconds": 6,
             "intent_temperature": 0.005, "target_temperature": 0.01,
             "place": 1, "travel": 0.15, "fear_detour": 8, "seconds_per_cost": 12 }"#,
    )
    .unwrap()
}

fn world() -> (World, Schedule) {
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(settings());
    world.insert_resource(
        Affordances::parse(ACTS, &world_schema(), &feelings())
            .unwrap_or_else(|errors| panic!("{errors:#?}")),
    );
    world.insert_resource(feelings());
    world.insert_resource(numbers());
    world.insert_resource(geography());
    world.insert_resource(Census::default());
    world.insert_resource(Entropy::new(FixedEntropy::new(1), EntropySettings::default()).unwrap());
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(show_minds.in_set(SENSES_SET).after("take_census"));
    schedule.add(perceive.in_set(SENSES_SET).after("show_minds"));
    schedule.add(believe.in_set(SENSES_SET).after("perceive"));
    schedule.add(decide.in_set(Part::Decisions.set_name()).after("believe"));
    schedule
        .build(&mut world)
        .unwrap_or_else(|problems| panic!("{problems:?}"));
    (world, schedule)
}

/// A villager, this afraid and this fed, half cheerful, that knows of both regions and of the
/// other villager, and idles until told otherwise.
fn villager(
    world: &mut World,
    number: EntityNumber,
    region: RegionId,
    afraid: f32,
    fed: f32,
    believing: bool,
) -> Entity {
    let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
    let mut moods = Moods::default();
    moods.set(AFRAID, afraid);
    moods.set(CHEERFUL, 0.5);
    let mut drives = Drives::default();
    drives.set(FED, fed);
    let mut known = KnownEntities::new(&numbers());
    for known_of in [0, 1, BESS.0, HUGH.0] {
        known.learn(EntityNumber(known_of));
    }
    let entity = world.spawn((
        Whereabouts(region),
        Kind(VILLAGER),
        WorldNumber(number),
        Percepts::default(),
        stream,
        moods,
        drives,
    ));
    world.insert(entity, known);
    world.insert(entity, Intent::new(Doing::Idle { until: 1.0e9 }));
    if believing {
        world.insert(entity, Beliefs::default());
    }
    entity
}

fn shown(afraid: f32, fed: f32) -> Shown {
    let mut shown = Shown::NOTHING;
    shown.moods[AFRAID] = afraid;
    shown.moods[CHEERFUL] = 0.5;
    shown.drives[FED] = fed;
    shown
}

/// Gives someone a belief of Hugh from a sighting at game time `when`, after which Hugh was
/// out of sight.
fn believes_of_hugh(world: &mut World, who: Entity, hugh: Shown, when: f64) {
    let beliefs = world.get_mut::<Beliefs>(who).unwrap();
    beliefs.see(&[(HUGH, hugh)], when, &rates());
    beliefs.see(&[], when, &rates());
}

/// Runs a step at this time with this villager choosing afresh, and says what it chose.
fn chooses(world: &mut World, schedule: &mut Schedule, who: Entity, seconds: f64) -> Doing {
    world.insert(who, Intent::default());
    world.resource_mut::<GameTime>().unwrap().seconds = seconds;
    schedule.run(world);
    world.get::<Intent>(who).unwrap().doing()
}

/// Runs a step at each whole second from `from` to `to`, with everyone idling.
fn looks(world: &mut World, schedule: &mut Schedule, from: u32, to: u32) {
    for second in from..=to {
        world.resource_mut::<GameTime>().unwrap().seconds = f64::from(second);
        schedule.run(world);
    }
}

fn comforting(doing: Doing) -> bool {
    matches!(doing, Doing::Acting { affordance, .. } if affordance == COMFORT)
}

// --- looking ---

#[test]
fn each_mind_comes_to_believe_those_in_sight_as_it_sees_them() {
    let (mut world, mut schedule) = world();
    let bess = villager(&mut world, BESS, HOME, 0.0, 1.0, true);
    let _hugh = villager(&mut world, HUGH, HOME, 0.6, 0.4, true);
    looks(&mut world, &mut schedule, 0, 0);
    let beliefs = world.get::<Beliefs>(bess).unwrap();
    let of_hugh = beliefs.of(HUGH, 0.0, &rates()).expect("bess has seen hugh");
    assert!(
        (of_hugh.moods[AFRAID] - 0.6).abs() < 0.003 && (of_hugh.drives[FED] - 0.4).abs() < 0.003
    );
    // Nobody holds a belief of themselves.
    assert_eq!(beliefs.of(BESS, 0.0, &rates()), None);
    assert_eq!(beliefs.len(), 1);
    // And the rates a belief is read with are where `decide` finds them.
    assert_eq!(world.resource::<Census>().unwrap().belief_rates(), rates());
}

#[test]
fn someone_out_of_sight_is_not_looked_at() {
    let (mut world, mut schedule) = world();
    let bess = villager(&mut world, BESS, HOME, 0.0, 1.0, true);
    let _hugh = villager(&mut world, HUGH, AWAY, 0.6, 0.4, true);
    looks(&mut world, &mut schedule, 0, 5);
    assert!(world.get::<Beliefs>(bess).unwrap().is_empty());
}

// --- acting on a belief ---

#[test]
fn someone_is_comforted_who_no_longer_needs_it() {
    // Bess saw Hugh badly frightened a moment ago. He is calm now, and here.
    let (mut world, mut schedule) = world();
    let bess = villager(&mut world, BESS, HOME, 0.0, 1.0, true);
    let _hugh = villager(&mut world, HUGH, HOME, 0.0, 1.0, true);
    believes_of_hugh(&mut world, bess, shown(0.8, 1.0), 0.0);
    assert!(comforting(chooses(&mut world, &mut schedule, bess, 0.0)));
}

#[test]
fn and_the_impression_wears_off_in_sight() {
    // The same, but she chooses only after two minutes of seeing him calm: four half-times,
    // and she believes him a sixteenth as afraid as she did.
    let (mut world, mut schedule) = world();
    let bess = villager(&mut world, BESS, HOME, 0.0, 1.0, true);
    let _hugh = villager(&mut world, HUGH, HOME, 0.0, 1.0, true);
    believes_of_hugh(&mut world, bess, shown(0.8, 1.0), 0.0);
    looks(&mut world, &mut schedule, 0, 119);
    let doing = chooses(&mut world, &mut schedule, bess, 120.0);
    assert!(matches!(doing, Doing::Idle { .. }), "{doing:?}");
}

#[test]
fn someone_frightened_is_not_comforted_until_it_is_believed() {
    // Bess saw Hugh calm a moment ago. He is badly frightened now, and here.
    let (mut world, mut schedule) = world();
    let bess = villager(&mut world, BESS, HOME, 0.0, 1.0, true);
    let _hugh = villager(&mut world, HUGH, HOME, 0.8, 1.0, true);
    believes_of_hugh(&mut world, bess, shown(0.0, 1.0), 0.0);
    let doing = chooses(&mut world, &mut schedule, bess, 0.0);
    assert!(matches!(doing, Doing::Idle { .. }), "{doing:?}");
    // A minute of seeing it, and she believes three quarters of it: 0.6, which is enough.
    world.insert(bess, Intent::new(Doing::Idle { until: 1.0e9 }));
    looks(&mut world, &mut schedule, 1, 59);
    assert!(comforting(chooses(&mut world, &mut schedule, bess, 60.0)));
}

#[test]
fn someone_met_for_the_first_time_is_taken_as_seen() {
    let (mut world, mut schedule) = world();
    let bess = villager(&mut world, BESS, HOME, 0.0, 1.0, true);
    let _hugh = villager(&mut world, HUGH, HOME, 0.8, 1.0, true);
    assert!(comforting(chooses(&mut world, &mut schedule, bess, 0.0)));
}

#[test]
fn without_the_part_a_villager_acts_on_what_it_sees() {
    for (afraid, comforts) in [(0.8, true), (0.0, false)] {
        let (mut world, mut schedule) = world();
        let bess = villager(&mut world, BESS, HOME, 0.0, 1.0, false);
        let _hugh = villager(&mut world, HUGH, HOME, afraid, 1.0, false);
        let doing = chooses(&mut world, &mut schedule, bess, 0.0);
        assert_eq!(comforting(doing), comforts, "{afraid}: {doing:?}");
    }
}

// --- envy ---

#[test]
fn envy_is_of_what_the_other_is_believed_to_have() {
    // Bess is hungry (fed 0.2). So is Hugh, but she believes him well fed: she saw him so.
    let (mut world, mut schedule) = world();
    let bess = villager(&mut world, BESS, HOME, 0.0, 0.2, true);
    let _hugh = villager(&mut world, HUGH, HOME, 0.0, 0.2, true);
    believes_of_hugh(&mut world, bess, shown(0.0, 1.0), 0.0);
    chooses(&mut world, &mut schedule, bess, 0.0);
    // The gap she believes in is 0.8, and envy costs half of it in cheer.
    let cheer = world.get::<Moods>(bess).unwrap().get(CHEERFUL);
    assert!((cheer - 0.1).abs() < 0.005, "{cheer}");
    // Someone who sees him as he is has nothing to envy.
    let (mut world, mut schedule) = self::world();
    let bess = villager(&mut world, BESS, HOME, 0.0, 0.2, false);
    let _hugh = villager(&mut world, HUGH, HOME, 0.0, 0.2, false);
    chooses(&mut world, &mut schedule, bess, 0.0);
    assert_eq!(world.get::<Moods>(bess).unwrap().get(CHEERFUL), 0.5);
}

// --- going to someone ---

fn going_away(doing: Doing) -> bool {
    matches!(doing, Doing::Going { to: AWAY, .. })
}

#[test]
fn a_villager_goes_to_a_friend_it_believes_frightened() {
    // Hugh is at his home, away, and in fact calm. Bess believes him badly frightened.
    let (mut world, mut schedule) = world();
    let bess = villager(&mut world, BESS, HOME, 0.0, 1.0, true);
    let _hugh = villager(&mut world, HUGH, AWAY, 0.0, 1.0, true);
    believes_of_hugh(&mut world, bess, shown(0.8, 1.0), 0.0);
    // Comfort there would score 0.46; the road costs 0.15; doing nothing scores 0.15.
    let doing = chooses(&mut world, &mut schedule, bess, 0.0);
    assert!(going_away(doing), "{doing:?}");
}

#[test]
fn but_not_once_the_fright_it_believes_in_has_had_time_to_pass() {
    // The same belief, four minutes old: two half-lives of fear, so a quarter of it.
    let (mut world, mut schedule) = world();
    let bess = villager(&mut world, BESS, HOME, 0.0, 1.0, true);
    let _hugh = villager(&mut world, HUGH, AWAY, 0.0, 1.0, true);
    believes_of_hugh(&mut world, bess, shown(0.8, 1.0), 0.0);
    let doing = chooses(&mut world, &mut schedule, bess, 240.0);
    assert!(matches!(doing, Doing::Idle { .. }), "{doing:?}");
}

#[test]
fn nor_to_one_it_believes_calm_who_is_in_fact_frightened() {
    let (mut world, mut schedule) = world();
    let bess = villager(&mut world, BESS, HOME, 0.0, 1.0, true);
    let _hugh = villager(&mut world, HUGH, AWAY, 0.8, 1.0, true);
    believes_of_hugh(&mut world, bess, shown(0.0, 1.0), 0.0);
    let doing = chooses(&mut world, &mut schedule, bess, 0.0);
    assert!(matches!(doing, Doing::Idle { .. }), "{doing:?}");
    // Nor someone with no belief of him, nor someone without the part.
    for believing in [true, false] {
        let (mut world, mut schedule) = self::world();
        let bess = villager(&mut world, BESS, HOME, 0.0, 1.0, believing);
        let _hugh = villager(&mut world, HUGH, AWAY, 0.8, 1.0, believing);
        let doing = chooses(&mut world, &mut schedule, bess, 0.0);
        assert!(
            matches!(doing, Doing::Idle { .. }),
            "{believing}: {doing:?}"
        );
    }
}
