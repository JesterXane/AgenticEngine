//! Living Minds Phase 1 step 2b: world events by chance. An event kind may say how often it
//! happens by chance, where and about whom; `chance_events` draws them from the world's entropy
//! (`DECISIONS.md`, "Living Minds Phase 1 step 2b").

use engine_ecs::message::MessageReader;
use engine_ecs::schedule::{IntoSystem, ResMut, Schedule};
use engine_ecs::world::World;
use engine_minds::chance::{ChanceEvents, chance_events, chance_within};
use engine_minds::data::{DataError, FeelingsSchema, WorldSchema};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy};
use engine_minds::events::{EventKinds, Happened};
use engine_minds::feelings::GameTime;
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::EntityNumbers;
use engine_minds::start::StartState;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const MARKET: RegionId = RegionId(0);
const MILL: RegionId = RegionId(1);
const FORD: RegionId = RegionId(2);
const WOOD: RegionId = RegionId(3);

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(
        r#"{ "drives": [ { "name": "fed", "half_life_seconds": 180 } ],
             "moods": [ { "name": "afraid", "half_life_seconds": 120 },
                        { "name": "cheerful", "half_life_seconds": 240 } ],
             "traits": ["bold"] }"#,
    )
    .unwrap()
}

fn geography() -> Geography {
    Geography::parse(
        r#"{
            "regions": [
                { "name": "market", "tags": ["trade"] },
                { "name": "mill", "tags": ["work", "river"] },
                { "name": "ford", "tags": ["river"] },
                { "name": "wood", "tags": ["wild"] },
                { "name": "farm", "tags": ["home"] }
            ],
            "links": [],
            "place_feelings": { "half_life_seconds": 900 }
        }"#,
    )
    .unwrap()
}

fn numbers(geography: &Geography) -> EntityNumbers {
    let schema = WorldSchema::parse(r#"{ "kinds": [ { "name": "beast", "max": 2 } ] }"#).unwrap();
    let start = StartState::parse(
        r#"{ "entities": { "beast": ["wolf"] } }"#,
        &schema,
        geography,
    )
    .unwrap();
    EntityNumbers::new(geography, &schema, &start)
}

const EVENTS: &str = r#"{ "events": [
    { "name": "wolf_attack", "place_feeling": -0.9, "moods": { "afraid": 0.9 },
      "chance": { "every_seconds": 10, "where": ["wild", "river"], "about": "wolf" } },
    { "name": "quarrel", "moods": { "afraid": 0.1 } },
    { "name": "fair", "place_feeling": 0.6, "moods": { "cheerful": 0.6 },
      "chance": { "every_seconds": 20, "where": ["market"] } }
] }"#;

fn kinds(text: &str) -> Result<EventKinds, Vec<DataError>> {
    EventKinds::parse(text, &feelings())
}

fn resolved(text: &str) -> Result<ChanceEvents, Vec<DataError>> {
    let geography = geography();
    ChanceEvents::resolve(&kinds(text).unwrap(), &geography, &numbers(&geography))
}

/// One kind with this `chance`, as the events document.
fn with_chance(chance: &str) -> String {
    format!(r#"{{ "events": [ {{ "name": "wolf_attack", "chance": {chance} }} ] }}"#)
}

/// Every event sent, as a system saw it.
#[derive(Default)]
struct Seen(Vec<Happened>);

fn note(mut seen: ResMut<Seen>, mut happened: MessageReader<Happened>) {
    seen.0.extend(happened.read().copied());
}

/// A world that plays chance events from `text`, with `seed` as its entropy.
fn world(text: &str, seed: u64) -> (World, Schedule) {
    let mut world = World::new();
    let mut entropy = Entropy::new(FixedEntropy::new(seed), EntropySettings::default()).unwrap();
    let mut chance = resolved(text).unwrap();
    chance.draw_from(entropy.new_stream());
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(entropy);
    world.insert_resource(chance);
    world.insert_resource(Seen::default());
    // Since Nov 15 `chance_events` reads the census, for the ground of a world on a map.
    world.insert_resource(engine_minds::senses::Census::default());
    let mut schedule = Schedule::new();
    schedule.add(chance_events);
    schedule.add(note.after("chance_events"));
    schedule.build(&mut world).unwrap();
    (world, schedule)
}

/// Plays `steps` steps of `step` game seconds each, and one more so the last messages are read.
fn play(world: &mut World, schedule: &mut Schedule, steps: u32, step: f64) -> Vec<Happened> {
    for at in 1..=steps + 1 {
        world.resource_mut::<GameTime>().unwrap().seconds = f64::from(at.min(steps)) * step;
        schedule.run(world);
    }
    world.resource::<Seen>().unwrap().0.clone()
}

#[test]
fn an_event_kind_may_say_how_it_happens_by_chance() {
    let kinds = kinds(EVENTS).unwrap();
    let wolf = kinds.get(kinds.kind("wolf_attack").unwrap()).unwrap();
    let chance = wolf.chance.as_ref().expect("the wolf attack's chance");
    assert_eq!(chance.every_seconds, 10.0);
    assert_eq!(chance.places, ["wild", "river"]);
    assert_eq!(chance.about.as_deref(), Some("wolf"));
    let fair = kinds.get(kinds.kind("fair").unwrap()).unwrap();
    assert_eq!(fair.chance.as_ref().unwrap().about, None);
    // A kind that says nothing never happens by chance.
    let quarrel = kinds.get(kinds.kind("quarrel").unwrap()).unwrap();
    assert!(quarrel.chance.is_none());
}

#[test]
fn a_chance_needs_a_time_and_a_place() {
    let problem = |chance: &str, path: &str| {
        let errors = kinds(&with_chance(chance)).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|error| error.document == "events" && error.path == path),
            "{chance}: nothing at {path} in {errors:#?}"
        );
    };
    problem(r#"{ "where": ["wood"] }"#, "events[0].chance.every_seconds");
    problem(
        r#"{ "every_seconds": 0, "where": ["wood"] }"#,
        "events[0].chance.every_seconds",
    );
    problem(
        r#"{ "every_seconds": -5, "where": ["wood"] }"#,
        "events[0].chance.every_seconds",
    );
    problem(r#"{ "every_seconds": 10 }"#, "events[0].chance.where");
    problem(
        r#"{ "every_seconds": 10, "where": [] }"#,
        "events[0].chance.where",
    );
    problem(
        r#"{ "every_seconds": 10, "where": ["wood", 3] }"#,
        "events[0].chance.where[1]",
    );
    problem(
        r#"{ "every_seconds": 10, "where": ["wood"], "about": 7 }"#,
        "events[0].chance.about",
    );
    problem(
        r#"{ "every_seconds": 10, "where": ["wood"], "often": true }"#,
        "events[0].chance.often",
    );
    problem("7", "events[0].chance");
}

#[test]
fn places_are_regions_by_name_or_by_tag() {
    let chance = resolved(EVENTS).unwrap();
    let kinds = kinds(EVENTS).unwrap();
    assert_eq!(chance.kinds().len(), 2, "the quarrel has no chance");
    let wolf = &chance.kinds()[0];
    assert_eq!(wolf.kind, kinds.kind("wolf_attack").unwrap());
    assert_eq!(wolf.every_seconds, 10.0);
    // The wood is wild; the mill and the ford are on the river. In the geography's order.
    assert_eq!(wolf.regions, [MILL, FORD, WOOD]);
    let geography = geography();
    assert_eq!(wolf.about, numbers(&geography).named("wolf"));
    let fair = &chance.kinds()[1];
    assert_eq!(fair.regions, [MARKET]);
    assert_eq!(fair.about, None);
    assert!(!chance.is_empty());
}

#[test]
fn a_region_that_fits_twice_is_listed_once() {
    let chance = resolved(&with_chance(
        r#"{ "every_seconds": 10, "where": ["river", "mill", "work"] }"#,
    ))
    .unwrap();
    assert_eq!(chance.kinds()[0].regions, [MILL, FORD]);
}

#[test]
fn a_place_or_a_subject_nobody_knows_is_a_problem() {
    let errors = resolved(&with_chance(
        r#"{ "every_seconds": 10, "where": ["wood", "swamp"], "about": "bear" }"#,
    ))
    .unwrap_err();
    assert_eq!(errors.len(), 2, "{errors:#?}");
    assert!(errors.iter().all(|error| error.document == "events"));
    assert_eq!(errors[0].path, "events[0].chance.where[1]");
    assert!(errors[0].message.contains("swamp"), "{:?}", errors[0]);
    assert_eq!(errors[1].path, "events[0].chance.about");
    assert!(errors[1].message.contains("bear"), "{:?}", errors[1]);
}

#[test]
fn no_kind_with_a_chance_is_an_empty_set() {
    let chance = resolved(r#"{ "events": [ { "name": "quarrel" } ] }"#).unwrap();
    assert!(chance.is_empty());
    assert_eq!(chance.total(), 0);
}

#[test]
fn the_chance_within_a_step_follows_the_mean_gap() {
    assert_eq!(chance_within(0.0, 10.0), 0.0);
    // No time, or time run backwards, is no chance.
    assert_eq!(chance_within(-3.0, 10.0), 0.0);
    // A short step: about its share of the gap.
    assert!((chance_within(0.01, 10.0) - 0.001).abs() < 1e-6);
    // A whole gap: 1 - 1/e, not a certainty.
    assert!((chance_within(10.0, 10.0) - 0.632_120_56).abs() < 1e-6);
    // Never more than certain.
    assert!(chance_within(1e9, 10.0) <= 1.0);
    // Two half steps are as likely to see one as a whole step.
    let half = chance_within(0.5, 10.0);
    let whole = chance_within(1.0, 10.0);
    assert!((1.0 - (1.0 - half) * (1.0 - half) - whole).abs() < 1e-12);
}

#[test]
fn events_happen_about_as_often_as_their_gap_says() {
    let (mut world, mut schedule) = world(EVENTS, 1);
    // 6,000 game seconds in half-second steps.
    let seen = play(&mut world, &mut schedule, 12_000, 0.5);
    let kinds = kinds(EVENTS).unwrap();
    let (wolf, fair) = (kinds.kind("wolf_attack"), kinds.kind("fair"));
    let wolves = seen.iter().filter(|event| event.kind == wolf).count();
    let fairs = seen.iter().filter(|event| event.kind == fair).count();
    assert_eq!(wolves + fairs, seen.len(), "only the kinds with a chance");
    // One every 10 seconds is 600; one every 20 is 300. Each within four of its spread.
    assert!((500..700).contains(&wolves), "{wolves} wolf attacks");
    assert!((230..370).contains(&fairs), "{fairs} fairs");
    let chance = world.resource::<ChanceEvents>().unwrap();
    assert_eq!(chance.happened(wolf.unwrap()), wolves as u64);
    assert_eq!(chance.happened(fair.unwrap()), fairs as u64);
    assert_eq!(chance.total(), seen.len() as u64);
    assert_eq!(chance.happened(kinds.kind("quarrel").unwrap()), 0);
}

#[test]
fn an_event_happens_where_it_may_and_about_whom_it_says() {
    let (mut world, mut schedule) = world(EVENTS, 2);
    let seen = play(&mut world, &mut schedule, 12_000, 0.5);
    let kinds = kinds(EVENTS).unwrap();
    let geography = geography();
    let wolf = numbers(&geography).named("wolf");
    let mut at = [0u32; 5];
    for event in &seen {
        if event.kind == kinds.kind("wolf_attack") {
            assert!(
                [MILL, FORD, WOOD].contains(&event.region),
                "a wolf attack at {:?}",
                event.region
            );
            assert_eq!(event.about, wolf);
            at[usize::from(event.region.0)] += 1;
        } else {
            assert_eq!(event.region, MARKET, "a fair away from the market");
            assert_eq!(event.about, None);
        }
    }
    // Each place it may happen gets about a third of them.
    for region in [MILL, FORD, WOOD] {
        let here = at[usize::from(region.0)];
        assert!((130..270).contains(&here), "{here} at {region:?}");
    }
}

#[test]
fn a_seed_decides_what_happens() {
    let happenings = |seed: u64| {
        let (mut world, mut schedule) = world(EVENTS, seed);
        play(&mut world, &mut schedule, 2_000, 0.5)
    };
    assert_eq!(happenings(3), happenings(3));
    assert_ne!(happenings(3), happenings(4));
}

#[test]
fn the_step_size_does_not_change_how_often() {
    // The same 6,000 game seconds in steps of a sixth of a second and of two seconds.
    let count = |steps: u32, step: f64| {
        let (mut world, mut schedule) = world(EVENTS, 5);
        play(&mut world, &mut schedule, steps, step);
        world.resource::<ChanceEvents>().unwrap().total()
    };
    let fine = count(36_000, 1.0 / 6.0);
    // At most one of a kind a step, so a coarse step loses a few: 1 - e^-0.2 a step against 0.2.
    let coarse = count(3_000, 2.0);
    assert!((780..1020).contains(&fine), "{fine} at a sixth of a second");
    assert!((700..940).contains(&coarse), "{coarse} at two seconds");
}

#[test]
fn nothing_happens_while_time_stands_still_or_runs_back() {
    let (mut world, mut schedule) = world(EVENTS, 6);
    play(&mut world, &mut schedule, 2_000, 0.5);
    let so_far = world.resource::<ChanceEvents>().unwrap().total();
    assert!(so_far > 0);
    // The clock holds at 1,000 seconds, then reads earlier.
    for seconds in [1000.0, 1000.0, 400.0, 400.0] {
        world.resource_mut::<GameTime>().unwrap().seconds = seconds;
        schedule.run(&mut world);
    }
    assert_eq!(world.resource::<ChanceEvents>().unwrap().total(), so_far);
    // And carries on from where it now reads.
    for step in 1..=2_000 {
        world.resource_mut::<GameTime>().unwrap().seconds = 400.0 + f64::from(step) * 0.5;
        schedule.run(&mut world);
    }
    assert!(world.resource::<ChanceEvents>().unwrap().total() > so_far);
}

#[test]
fn without_a_stream_nothing_is_drawn() {
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(Entropy::new(FixedEntropy::new(1), EntropySettings::default()).unwrap());
    world.insert_resource(resolved(EVENTS).unwrap());
    world.insert_resource(Census::default());
    let mut schedule = Schedule::new();
    schedule.add(chance_events);
    schedule.build(&mut world).unwrap();
    for step in 1..=2_000 {
        world.resource_mut::<GameTime>().unwrap().seconds = f64::from(step);
        schedule.run(&mut world);
    }
    assert_eq!(world.resource::<ChanceEvents>().unwrap().total(), 0);
}

// --- on a map: where its subject stands (decided Nov 15, `DECISIONS.md`, "where a chance
// event happens": the wolf's attack where the wolf stands; one whose subject stands nowhere at
// the middle of the place's open ground) ---

use engine_map::Map;
use engine_minds::known::WorldNumber;
use engine_minds::places::Whereabouts;
use engine_minds::senses::{Census, SENSES_SET, take_census};
use engine_minds::standing::{Eyes, Ground, Standing};

/// Fifty-five cells by ten of grass: the market, mill, ford, wood and farm ten cells each from
/// the west, and five cells of open country at the east end.
fn strip() -> Ground {
    let area = format!(
        "{}{}{}{}{}{}",
        "k".repeat(10),
        "m".repeat(10),
        "f".repeat(10),
        "w".repeat(10),
        "h".repeat(10),
        ".".repeat(5)
    );
    let rows = |row: &str| {
        (0..10)
            .map(|_| format!("\"{row}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let map = Map::parse(&format!(
        r#"{{ "tile": 32,
             "grounds": [ {{ "name": "grass", "letter": "g", "walk": true, "rank": 0 }} ],
             "ground": [{}],
             "areas": [ {{ "name": "market", "letter": "k" }}, {{ "name": "mill", "letter": "m" }},
                        {{ "name": "ford", "letter": "f" }}, {{ "name": "wood", "letter": "w" }},
                        {{ "name": "farm", "letter": "h" }} ],
             "area": [{}] }}"#,
        rows(&"g".repeat(55)),
        rows(&area)
    ))
    .unwrap_or_else(|errors| panic!("{errors:#?}"));
    let eyes = Eyes {
        degrees: 120.0,
        reach: 12.0,
        near: 2.0,
    };
    Ground::from_map(&map, &geography(), eyes).unwrap()
}

/// The chance world on the strip, with the wolf standing at `wolf`.
fn world_on_map(seed: u64, wolf: (f32, f32)) -> (World, Schedule) {
    let mut world = World::new();
    let mut entropy = Entropy::new(FixedEntropy::new(seed), EntropySettings::default()).unwrap();
    let mut chance = resolved(EVENTS).unwrap();
    chance.draw_from(entropy.new_stream());
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(entropy);
    world.insert_resource(chance);
    world.insert_resource(Seen::default());
    world.insert_resource(Census::with_ground(strip()));
    let number = numbers(&geography()).named("wolf").unwrap();
    world.spawn((
        Whereabouts(WOOD),
        WorldNumber(number),
        Standing::new(wolf, (0.0, 1.0)),
    ));
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(chance_events.after("take_census"));
    schedule.add(note.after("chance_events"));
    schedule.build(&mut world).unwrap();
    (world, schedule)
}

#[test]
fn on_a_map_the_wolfs_attack_happens_where_the_wolf_stands_and_a_fair_at_the_markets_middle() {
    let (mut world, mut schedule) = world_on_map(2, (35.5, 5.5));
    let seen = play(&mut world, &mut schedule, 2_000, 0.5);
    let kinds = kinds(EVENTS).unwrap();
    let (mut attacks, mut fairs) = (0, 0);
    for event in &seen {
        if event.kind == kinds.kind("wolf_attack") {
            attacks += 1;
            assert_eq!(event.spot, Some((35.5, 5.5)));
            // In the place the wolf stands in, the wood.
            assert_eq!(event.region, WOOD);
        } else {
            fairs += 1;
            // The market's open ground is cells 0 to 9 both ways: the middle of the first of
            // the four cells nearest its centre.
            assert_eq!(event.spot, Some((4.5, 4.5)));
            assert_eq!(event.region, MARKET);
        }
    }
    assert!(
        attacks > 10 && fairs > 10,
        "{attacks} attacks, {fairs} fairs"
    );
}

#[test]
fn on_a_map_a_wolf_in_open_country_attacks_there_in_a_place_the_kind_allows() {
    let (mut world, mut schedule) = world_on_map(2, (52.5, 5.5));
    let seen = play(&mut world, &mut schedule, 2_000, 0.5);
    let kinds = kinds(EVENTS).unwrap();
    let attacks: Vec<&Happened> = seen
        .iter()
        .filter(|event| event.kind == kinds.kind("wolf_attack"))
        .collect();
    assert!(attacks.len() > 10);
    for event in attacks {
        assert_eq!(event.spot, Some((52.5, 5.5)));
        assert!(
            [MILL, FORD, WOOD].contains(&event.region),
            "{:?}",
            event.region
        );
    }
}

#[test]
fn off_a_map_a_chance_event_has_no_spot() {
    let (mut world, mut schedule) = world(EVENTS, 2);
    let seen = play(&mut world, &mut schedule, 2_000, 0.5);
    assert!(!seen.is_empty());
    assert!(seen.iter().all(|event| event.spot.is_none()));
}
