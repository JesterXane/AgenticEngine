//! Living Minds Phase 0 step 11, part 2: tiers. The tiers document, the `tier` system that makes
//! each NPC Near, Mid or Far by its route cost from the nearest player, a Far mind's sleep and its
//! one waking step a minute, and events that wake.

use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::lod::Band;
use engine_ecs::query::Query;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::data::{DataError, FeelingsSchema, WorldSchema};
use engine_minds::events::{EventKindId, EventKinds, Happened, witness};
use engine_minds::feelings::{GameTime, Moods};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::known::EntityNumbers;
use engine_minds::places::Whereabouts;
use engine_minds::senses::{Census, Player, SENSES_SET, take_census};
use engine_minds::start::StartState;
use engine_minds::tiers::{
    Importance, MindTier, Tier, TierSettings, TierTable, install_tiers, mind_rates, tier,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const A: RegionId = RegionId(0);
const B: RegionId = RegionId(1);
const C: RegionId = RegionId(2);
const D: RegionId = RegionId(3);
const ISLAND: RegionId = RegionId(4);

/// A road of four regions, a cost of 1 between each, and an island nothing links to.
fn geography() -> Geography {
    Geography::parse(
        r#"{
            "regions": [ { "name": "a" }, { "name": "b" }, { "name": "c" }, { "name": "d" }, { "name": "island" } ],
            "links": [
                { "between": ["a", "b"], "cost": 1 },
                { "between": ["b", "c"], "cost": 1 },
                { "between": ["c", "d"], "cost": 1 }
            ],
            "place_feelings": { "rate_per_second": 0 }
        }"#,
    )
    .unwrap()
}

const TIERS: &str = r#"{
    "near_within": 0,
    "mid_within": 1,
    "near_max": 50,
    "mid_max": 200,
    "without_a_player": "far"
}"#;

fn settings() -> TierSettings {
    TierSettings::parse(TIERS).unwrap()
}

fn has(errors: &[DataError], path: &str, part_of_message: &str) -> bool {
    errors
        .iter()
        .any(|error| error.path == path && error.message.contains(part_of_message))
}

fn report(errors: &[DataError]) -> Vec<String> {
    errors
        .iter()
        .map(|error| format!("{}: {}", error.path, error.message))
        .collect()
}

// --- the tiers document ---

#[test]
fn the_tiers_document_gives_five_values() {
    let tiers = settings();
    assert_eq!(tiers.near_within, 0.0);
    assert_eq!(tiers.mid_within, 1.0);
    assert_eq!(tiers.near_max, 50);
    assert_eq!(tiers.mid_max, 200);
    assert_eq!(tiers.without_a_player, Tier::Far);
}

#[test]
fn every_tiers_value_is_required() {
    let errors = TierSettings::parse("{}").unwrap_err();
    for key in [
        "near_within",
        "mid_within",
        "near_max",
        "mid_max",
        "without_a_player",
    ] {
        assert!(has(&errors, key, "missing"), "{key}: {errors:?}");
    }
    assert_eq!(errors.len(), 5, "{:#?}", report(&errors));
    assert!(errors.iter().all(|error| error.document == "tiers"));
}

#[test]
fn every_tiers_value_has_to_be_usable() {
    let errors = TierSettings::parse(
        r#"{
            "near_within": -1,
            "mid_within": "far",
            "near_max": 2.5,
            "mid_max": -3,
            "without_a_player": "asleep",
            "far_within": 9
        }"#,
    )
    .unwrap_err();
    assert!(has(&errors, "near_within", "0 or more"), "{errors:?}");
    assert!(has(&errors, "mid_within", "0 or more"), "{errors:?}");
    assert!(has(&errors, "near_max", "whole number"), "{errors:?}");
    assert!(has(&errors, "mid_max", "whole number"), "{errors:?}");
    assert!(
        has(&errors, "without_a_player", "near, mid or far"),
        "{errors:?}"
    );
    assert!(has(&errors, "far_within", "unknown"), "{errors:?}");
    assert_eq!(errors.len(), 6, "{:#?}", report(&errors));
}

#[test]
fn mid_can_not_reach_less_far_than_near() {
    let errors = TierSettings::parse(
        r#"{ "near_within": 3, "mid_within": 1, "near_max": 1, "mid_max": 1, "without_a_player": "mid" }"#,
    )
    .unwrap_err();
    assert!(
        has(&errors, "mid_within", "at least near_within"),
        "{errors:?}"
    );
    assert_eq!(errors.len(), 1, "{:#?}", report(&errors));
}

/// The decided rates: Near minds ten times a second, Mid minds once. Far minds have no band and
/// sleep.
#[test]
fn the_mind_rates_are_the_ones_decided() {
    let rates = mind_rates();
    assert_eq!((rates.high, rates.medium, rates.low), (10, 1, 0));
}

// --- the tier system ---

/// How many steps a mind has been awake for, counted by a system of the test's own.
struct AwakeSteps(u32);
impl Component for AwakeSteps {}

fn count_awake_steps(mut minds: Query<&mut AwakeSteps>) {
    minds.for_each(|steps| steps.0 += 1);
}

/// A world with the census and the tier system. `count_awake_steps` runs after the tier system's
/// commands have applied, so it counts a mind in the step it is woken.
fn world(tiers: TierSettings) -> (World, Schedule) {
    let mut world = World::new();
    world.insert_resource(tiers);
    world.insert_resource(geography());
    world.insert_resource(Census::default());
    world.insert_resource(TierTable::default());
    install_tiers(&mut world);
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(tier.in_set(SENSES_SET).after("take_census"));
    schedule.add(count_awake_steps.after("tier"));
    schedule.build(&mut world).unwrap();
    (world, schedule)
}

fn npc(world: &mut World, region: RegionId) -> Entity {
    world.spawn((Whereabouts(region), MindTier::default(), AwakeSteps(0)))
}

fn player(world: &mut World, region: RegionId) -> Entity {
    world.spawn((Whereabouts(region), Player))
}

fn tier_of(world: &World, npc: Entity) -> Option<Tier> {
    world.get::<MindTier>(npc).unwrap().tier()
}

fn band_of(world: &World, npc: Entity) -> Option<Band> {
    world.const_shared::<Band>(npc).copied()
}

fn awake_steps(world: &World, npc: Entity) -> u32 {
    world.get::<AwakeSteps>(npc).unwrap().0
}

fn run(world: &mut World, schedule: &mut Schedule, steps: u32) {
    for _ in 0..steps {
        schedule.run(world);
    }
}

#[test]
fn a_new_mind_has_no_tier_until_the_system_runs() {
    assert_eq!(MindTier::default().tier(), None);
}

/// Near in the player's region, Mid within a cost of 1, Far beyond. A Near mind is in the High
/// band, a Mid mind in the Medium band, and a Far mind has no band and sleeps.
#[test]
fn a_mind_is_near_mid_or_far_by_its_route_cost_from_the_player() {
    let (mut world, mut schedule) = world(settings());
    player(&mut world, A);
    let (here, next, further, furthest) = (
        npc(&mut world, A),
        npc(&mut world, B),
        npc(&mut world, C),
        npc(&mut world, D),
    );
    run(&mut world, &mut schedule, 2);

    assert_eq!(tier_of(&world, here), Some(Tier::Near));
    assert_eq!(tier_of(&world, next), Some(Tier::Mid));
    assert_eq!(tier_of(&world, further), Some(Tier::Far));
    assert_eq!(tier_of(&world, furthest), Some(Tier::Far));

    assert_eq!(band_of(&world, here), Some(Band::High));
    assert_eq!(band_of(&world, next), Some(Band::Medium));
    assert_eq!(band_of(&world, further), None);
    assert!(!world.is_asleep(here) && !world.is_asleep(next));
    assert!(world.is_asleep(further) && world.is_asleep(furthest));
}

#[test]
fn a_mind_no_links_lead_from_is_far() {
    let (mut world, mut schedule) = world(settings());
    player(&mut world, A);
    let stranded = npc(&mut world, ISLAND);
    run(&mut world, &mut schedule, 2);
    assert_eq!(tier_of(&world, stranded), Some(Tier::Far));
}

#[test]
fn tiers_follow_the_player() {
    let (mut world, mut schedule) = world(settings());
    let hero = player(&mut world, A);
    let (at_a, at_d) = (npc(&mut world, A), npc(&mut world, D));
    run(&mut world, &mut schedule, 2);
    assert_eq!(tier_of(&world, at_a), Some(Tier::Near));
    assert!(world.is_asleep(at_d));

    world.get_mut::<Whereabouts>(hero).unwrap().0 = D;
    run(&mut world, &mut schedule, 2);
    assert_eq!(tier_of(&world, at_d), Some(Tier::Near));
    assert_eq!(band_of(&world, at_d), Some(Band::High));
    assert!(!world.is_asleep(at_d), "a mind that becomes Near is woken");
    assert_eq!(tier_of(&world, at_a), Some(Tier::Far));
    assert_eq!(band_of(&world, at_a), None);
    assert!(world.is_asleep(at_a));
}

/// With two players, a mind counts its cost from the nearer one.
#[test]
fn distance_is_from_the_nearest_player() {
    let (mut world, mut schedule) = world(settings());
    player(&mut world, A);
    player(&mut world, D);
    let (at_b, at_c) = (npc(&mut world, B), npc(&mut world, C));
    run(&mut world, &mut schedule, 2);
    assert_eq!(tier_of(&world, at_b), Some(Tier::Mid));
    assert_eq!(tier_of(&world, at_c), Some(Tier::Mid));
}

/// The score is the cost divided by importance, as the ECS's own LOD score is.
#[test]
fn importance_brings_a_mind_nearer() {
    let (mut world, mut schedule) = world(settings());
    player(&mut world, A);
    let plain = npc(&mut world, C);
    let important = world.spawn((
        Whereabouts(C),
        MindTier::default(),
        AwakeSteps(0),
        Importance(2.0),
    ));
    let worthless = world.spawn((
        Whereabouts(A),
        MindTier::default(),
        AwakeSteps(0),
        Importance(0.0),
    ));
    run(&mut world, &mut schedule, 2);
    assert_eq!(tier_of(&world, plain), Some(Tier::Far), "a cost of 2");
    assert_eq!(
        tier_of(&world, important),
        Some(Tier::Mid),
        "2 / 2 is within 1"
    );
    assert_eq!(
        tier_of(&world, worthless),
        Some(Tier::Far),
        "no importance at all"
    );
}

/// Past a tier's most, the furthest drop a tier; among equals, the later entity drops.
#[test]
fn a_tier_holds_only_so_many() {
    let mut few = settings();
    few.near_max = 2;
    few.mid_max = 1;
    let (mut world, mut schedule) = world(few);
    player(&mut world, A);
    let crowd: Vec<Entity> = (0..5).map(|_| npc(&mut world, A)).collect();
    run(&mut world, &mut schedule, 2);
    let tiers: Vec<Option<Tier>> = crowd.iter().map(|&npc| tier_of(&world, npc)).collect();
    assert_eq!(
        tiers,
        [
            Some(Tier::Near),
            Some(Tier::Near),
            Some(Tier::Mid),
            Some(Tier::Far),
            Some(Tier::Far)
        ]
    );
}

/// The headless harness has no player: the tiers document says what tier everyone takes.
#[test]
fn without_a_player_every_mind_takes_the_tier_the_document_gives() {
    for (name, expected) in [("near", Tier::Near), ("mid", Tier::Mid), ("far", Tier::Far)] {
        let document = TIERS.replace("\"far\"", &format!("\"{name}\""));
        let (mut world, mut schedule) = world(TierSettings::parse(&document).unwrap());
        let (at_a, at_d) = (npc(&mut world, A), npc(&mut world, D));
        run(&mut world, &mut schedule, 2);
        assert_eq!(tier_of(&world, at_a), Some(expected), "{name}");
        assert_eq!(tier_of(&world, at_d), Some(expected), "{name}");
    }
}

// --- a Far mind's minute ---

/// A Far mind is awake for one whole step a minute: the step its signal wakes it at the start
/// of. It is put to sleep in the step it is made Far, before the systems after `tier` run.
#[test]
fn a_far_mind_wakes_for_one_step_a_minute() {
    let (mut world, mut schedule) = world(settings());
    player(&mut world, A);
    let far = npc(&mut world, D);
    run(&mut world, &mut schedule, 10);
    assert_eq!(
        awake_steps(&world, far),
        0,
        "asleep from the step it was made Far"
    );
    assert!(world.is_asleep(far));

    run(&mut world, &mut schedule, 3_600);
    assert_eq!(awake_steps(&world, far), 1, "a minute on, one waking step");
    assert!(world.is_asleep(far));

    run(&mut world, &mut schedule, 3_600);
    assert_eq!(awake_steps(&world, far), 2, "and another");
}

#[test]
fn a_near_or_mid_mind_is_awake_every_step() {
    let (mut world, mut schedule) = world(settings());
    player(&mut world, A);
    let (near, mid) = (npc(&mut world, A), npc(&mut world, B));
    run(&mut world, &mut schedule, 600);
    assert_eq!(awake_steps(&world, near), 600);
    assert_eq!(awake_steps(&world, mid), 600);
}

/// A mind that goes Far, Near and Far again within a minute has an old wake signal still on its
/// way. It must not end up waking twice a minute.
#[test]
fn an_old_wake_signal_does_not_double_a_far_minds_wakes() {
    let (mut world, mut schedule) = world(settings());
    let hero = player(&mut world, A);
    let mind = npc(&mut world, D);
    run(&mut world, &mut schedule, 10);
    world.get_mut::<Whereabouts>(hero).unwrap().0 = D;
    run(&mut world, &mut schedule, 10);
    assert_eq!(tier_of(&world, mind), Some(Tier::Near));
    world.get_mut::<Whereabouts>(hero).unwrap().0 = A;
    run(&mut world, &mut schedule, 10);
    assert!(world.is_asleep(mind));

    let before = awake_steps(&world, mind);
    run(&mut world, &mut schedule, 4 * 3_600);
    let wakes = awake_steps(&world, mind) - before;
    // Four minutes: four wakes of its own, and at most one more step for the old signal.
    assert!(
        (4..=5).contains(&wakes),
        "{wakes} waking steps in four minutes"
    );
}

// --- events that wake ---

fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(
        r#"{ "drives": [], "moods": [ { "name": "afraid", "rate_per_second": 0 } ], "traits": [] }"#,
    )
    .unwrap()
}

fn numbers() -> EntityNumbers {
    let geography = geography();
    let world = WorldSchema::parse(r#"{ "kinds": [ { "name": "npc", "max": 4 } ] }"#).unwrap();
    let start = StartState::parse(r#"{ "entities": {} }"#, &world, &geography).unwrap();
    EntityNumbers::new(&geography, &world, &start)
}

/// A wolf attack wakes; a bell doesn't.
fn kinds() -> EventKinds {
    EventKinds::parse(
        r#"{ "events": [
            { "name": "wolf_attack", "moods": { "afraid": 0.9 }, "wakes": true },
            { "name": "bell", "moods": { "afraid": 0.1 } }
        ] }"#,
        &feelings(),
    )
    .unwrap()
}

/// A world with the tier system and `witness`, and `count_awake_steps` after both.
fn world_with_events() -> (World, Schedule) {
    let mut world = World::new();
    world.insert_resource(settings());
    world.insert_resource(geography());
    world.insert_resource(Census::default());
    world.insert_resource(TierTable::default());
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(kinds());
    world.insert_resource(numbers());
    world.insert_resource(feelings());
    install_tiers(&mut world);
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(tier.in_set(SENSES_SET).after("take_census"));
    schedule.add(witness.in_set(SENSES_SET).after("tier"));
    schedule.add(count_awake_steps.after("witness"));
    schedule.build(&mut world).unwrap();
    (world, schedule)
}

fn feeling_npc(world: &mut World, region: RegionId) -> Entity {
    world.spawn((
        Whereabouts(region),
        MindTier::default(),
        AwakeSteps(0),
        Moods::default(),
    ))
}

fn afraid(world: &World, npc: Entity) -> f32 {
    world.get::<Moods>(npc).unwrap().get(0)
}

/// The spec's proposal, as the owner narrowed it: an event kind marked to wake reaches a sleeping
/// mind, which witnesses it and has the rest of that step awake, then sleeps again.
#[test]
fn an_event_marked_to_wake_reaches_a_sleeping_mind() {
    let (mut world, mut schedule) = world_with_events();
    player(&mut world, A);
    let sleeper = feeling_npc(&mut world, D);
    run(&mut world, &mut schedule, 10);
    assert!(world.is_asleep(sleeper));
    let before = awake_steps(&world, sleeper);

    world.send_message(Happened::of_kind(EventKindId(0), D));
    run(&mut world, &mut schedule, 1);
    assert!(
        (afraid(&world, sleeper) - 0.9).abs() < 1.0e-6,
        "it witnessed the attack"
    );
    assert_eq!(
        awake_steps(&world, sleeper),
        before + 1,
        "and was awake for the step"
    );

    run(&mut world, &mut schedule, 5);
    assert!(world.is_asleep(sleeper), "then it sleeps again");
    assert_eq!(awake_steps(&world, sleeper), before + 1);
}

#[test]
fn an_event_not_marked_to_wake_passes_a_sleeper_by() {
    let (mut world, mut schedule) = world_with_events();
    player(&mut world, A);
    let sleeper = feeling_npc(&mut world, D);
    run(&mut world, &mut schedule, 10);
    let before = awake_steps(&world, sleeper);

    world.send_message(Happened::of_kind(EventKindId(1), D));
    run(&mut world, &mut schedule, 5);
    assert_eq!(afraid(&world, sleeper), 0.0);
    assert_eq!(awake_steps(&world, sleeper), before);
    assert!(world.is_asleep(sleeper));
}

/// A waking event doesn't cost a Far mind its own minute: it still wakes once a minute after.
#[test]
fn a_waking_event_leaves_the_minute_wake_as_it_was() {
    let (mut world, mut schedule) = world_with_events();
    player(&mut world, A);
    let sleeper = feeling_npc(&mut world, D);
    run(&mut world, &mut schedule, 10);
    world.send_message(Happened::of_kind(EventKindId(0), D));
    run(&mut world, &mut schedule, 10);
    let before = awake_steps(&world, sleeper);
    run(&mut world, &mut schedule, 2 * 3_600);
    assert_eq!(awake_steps(&world, sleeper) - before, 2);
}

#[test]
fn an_awake_mind_witnesses_a_waking_event_as_any_other() {
    let (mut world, mut schedule) = world_with_events();
    player(&mut world, A);
    let near = feeling_npc(&mut world, A);
    run(&mut world, &mut schedule, 3);
    world.send_message(Happened::of_kind(EventKindId(0), A));
    run(&mut world, &mut schedule, 1);
    assert!((afraid(&world, near) - 0.9).abs() < 1.0e-6);
    assert!(!world.is_asleep(near));
}

#[test]
fn a_schedule_without_the_tier_systems_resources_says_which_are_missing() {
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(tier);
    let problems = format!("{:?}", schedule.build(&mut world).unwrap_err());
    for resource in ["TierSettings", "Geography", "Census", "TierTable"] {
        assert!(problems.contains(resource), "{resource}: {problems}");
    }
}
