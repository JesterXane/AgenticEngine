//! Living Minds routines build 8d, the parade's engine (`DECISIONS.md`, Nov 19, "routines build
//! 8d, the parade"): a kind's `parade` section gives how many stops its route has, the act that
//! marches and what marchers remember. Planning one sets the route: the host's best-liked
//! places with room for it, in the order of the shortest walk round them, ending where it
//! started. The parade is at each stop in turn for an even share of its time, and those marching
//! at a stop when it moves on are set on their way to the next.

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::affordances::AffordanceId;
use engine_minds::decisions::{Doing, Intent, Outcome, act};
use engine_minds::entropy::FixedEntropy;
use engine_minds::episodes::Episodes;
use engine_minds::feelings::GameTime;
use engine_minds::gatherings::{
    Gatherings, attend_gatherings, keep_gatherings, lead_parades, plan_gatherings,
};
use engine_minds::geography::{Geography, RegionId};
use engine_minds::places::{PlaceFeelings, Whereabouts};
use engine_minds::setup::{Built, Documents, Loaded, WorldSettings};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const EVENTS: &str = r#"{ "events": [ { "name": "watched_parade", "salience": 0.4 },
        { "name": "marched", "salience": 0.6 } ],
    "gatherings": {
        "between_days": 7, "ahead_days": 3, "invite": 6,
        "kinds": [ { "name": "parade", "part": "afternoon", "room": 50,
            "remember": "watched_parade",
            "parade": { "stops": 3, "march": "march", "marched": "marched" } } ] } }"#;

fn documents(events: &'static str) -> Documents<'static> {
    Documents {
        world: r#"{ "kinds": [ { "name": "villager", "max": 4 } ],
            "day": { "seconds": 3600, "year_days": 365,
                     "light": { "midsummer": 0.6667, "midwinter": 0.3333 } } }"#,
        // A ring: farm, green, ford, lane and back to the farm, with the wood off the green and
        // the yard, too small, off the farm.
        geography: r#"{ "regions": [ { "name": "farm", "space": 100 },
                { "name": "green", "space": 100 }, { "name": "ford", "space": 100 },
                { "name": "lane", "space": 100 }, { "name": "wood", "space": 100 },
                { "name": "yard", "space": 10 } ],
            "links": [ { "between": ["farm", "green"], "cost": 1 },
                       { "between": ["green", "ford"], "cost": 1 },
                       { "between": ["ford", "lane"], "cost": 1 },
                       { "between": ["lane", "farm"], "cost": 1 },
                       { "between": ["green", "wood"], "cost": 4 },
                       { "between": ["farm", "yard"], "cost": 1 } ],
            "place_feelings": { "half_life_seconds": 900 } }"#,
        feelings: r#"{
            "drives": [ { "name": "fed", "half_life_seconds": 1440 } ],
            "moods": [ { "name": "cheerful", "half_life_seconds": 240 } ],
            "traits": ["bold"]
        }"#,
        personalities: r#"{ "classes": [ { "name": "villager",
            "traits": { "bold": [0.5, 0.5] }, "drives": { "fed": [0.9, 0.9] } } ] }"#,
        affordances: r#"{ "affordances": [
            { "action": "march", "offered_by": "villager", "seconds": 600,
              "during": { "kind": "parade" } },
            { "action": "plan_parade", "offered_by": "villager", "seconds": 10,
              "gathering": { "kind": "parade" }, "appeal": { "base": -5 } } ] }"#,
        events,
        gossip: r#"{ "chats_per_hour": 0, "stranger_affection": 0.3, "stranger_trust": 0.3,
            "strength": 0.7, "noise": 0.05, "share_chance": 0.6, "calming": 0.2 }"#,
        decisions: r#"{ "need": 1.4, "idle_score": 0.15, "idle_seconds": 6,
            "intent_temperature": 0.12, "target_temperature": 0.2, "place": 1, "travel": 0.15,
            "fear_detour": 8, "seconds_per_cost": 12 }"#,
        tiers: r#"{ "near_within": 10, "mid_within": 10, "near_max": 50, "mid_max": 200,
            "without_a_player": "near" }"#,
        episodes: r#"{ "half_life_seconds": 900, "consolidation": 0.5 }"#,
        start: r#"{ "entities": { "villager": ["alice", "agnes", "barnaby"] },
            "homes": { "alice": "green", "agnes": "green", "barnaby": "green" },
            "knows": { "villager": ["farm", "green", "ford", "lane", "wood", "yard"] } }"#,
    }
}

const MARCH: AffordanceId = AffordanceId(0);
const PLAN: AffordanceId = AffordanceId(1);

#[test]
fn a_parade_kind_says_its_stops_march_and_memory() {
    let loaded = Loaded::parse(&documents(EVENTS)).unwrap_or_else(|errors| panic!("{errors:#?}"));
    let parade = loaded.gatherings.kinds()[0]
        .parade
        .expect("a parade section");
    assert_eq!(parade.stops, 3);
    assert_eq!(parade.march, Some(MARCH));
    assert_eq!(parade.marched, loaded.events.kind("marched"));
    let errors = Loaded::parse(&documents(Box::leak(
        EVENTS
            .replace(r#""march": "march""#, r#""march": "dance""#)
            .into_boxed_str(),
    )))
    .unwrap_err();
    assert!(
        errors
            .iter()
            .any(|error| error.path == "gatherings.kinds[0].parade.march"
                && error.message == "no affordance does `dance`"),
        "{errors:#?}"
    );
}

fn hamlet() -> (World, [Entity; 3]) {
    let Built { world, minds } = Loaded::parse(&documents(EVENTS))
        .unwrap_or_else(|errors| panic!("{errors:#?}"))
        .build(FixedEntropy::new(1), &WorldSettings::default())
        .unwrap();
    let named = |name: &str| minds.iter().find(|mind| mind.name == name).unwrap().entity;
    (world, [named("alice"), named("agnes"), named("barnaby")])
}

fn run_to(world: &mut World, schedule: &mut Schedule, seconds: f64) {
    world.resource_mut::<GameTime>().unwrap().seconds = seconds;
    schedule.run(world);
}

/// Alice plans one, liking the green most, then the wood, the lane and the yard, and the farm
/// least: her route is the three best liked with room (the yard has none), the green first,
/// in the shortest walk round them, back to the green.
#[test]
fn a_hosts_route_is_its_best_liked_places_in_walking_order() {
    let (mut world, [alice, ..]) = hamlet();
    let mut schedule = Schedule::new();
    schedule.add(act);
    schedule.add(plan_gatherings.after("act"));
    schedule.add(keep_gatherings.after("plan_gatherings"));
    schedule.build(&mut world).unwrap();
    let at = world.resource::<Geography>().unwrap().at(10.0);
    {
        let feelings = world.get_mut::<PlaceFeelings>(alice).unwrap();
        for (region, feeling) in [(1, 0.9), (4, 0.8), (3, 0.7), (5, 0.75), (0, 0.1)] {
            feelings.set(RegionId(region), feeling, at);
        }
    }
    let mut intent = Intent::new(Doing::Acting {
        affordance: PLAN,
        target: alice,
        since: 0.0,
    });
    intent.report(Outcome::Done);
    *world.get_mut::<Intent>(alice).unwrap() = intent;
    run_to(&mut world, &mut schedule, 10.0);
    let gatherings = world.resource::<Gatherings>().unwrap();
    let planned = &gatherings.planned()[0];
    // Green, wood, lane: green to wood is 4, wood to lane by the green, ford is 6, lane to green
    // is 2 either way; the other order is the same walk backwards, so the first is kept.
    assert_eq!(
        planned.route,
        vec![RegionId(1), RegionId(4), RegionId(3), RegionId(1)]
    );
    assert_eq!(planned.region, RegionId(1));
}

/// The parade is at each stop for an even share of its time.
#[test]
fn a_parade_moves_through_its_stops_in_even_shares() {
    let (mut world, [alice, ..]) = hamlet();
    let mut schedule = Schedule::new();
    schedule.add(keep_gatherings);
    schedule.build(&mut world).unwrap();
    let id = {
        let gatherings = world.resource_mut::<Gatherings>().unwrap();
        let id = gatherings.schedule(0, RegionId(1), alice, true, (0.0, 300.0), Vec::new());
        gatherings.set_route(id, vec![RegionId(1), RegionId(2), RegionId(3)]);
        id
    };
    for (now, stop) in [(50.0, 1), (150.0, 2), (250.0, 3)] {
        run_to(&mut world, &mut schedule, now);
        let region = world
            .resource::<Gatherings>()
            .unwrap()
            .get(id)
            .unwrap()
            .region;
        assert_eq!(region, RegionId(stop), "at {now}");
    }
}

/// When the parade moves on, those marching at the stop it leaves set off for the next; one
/// watching there does not. A marcher remembers marching, once, and everyone there watching.
#[test]
fn marchers_move_on_with_the_parade() {
    let (mut world, [alice, agnes, barnaby]) = hamlet();
    let mut schedule = Schedule::new();
    schedule.add(engine_minds::senses::take_census);
    schedule.add(keep_gatherings.after("take_census"));
    schedule.add(lead_parades.after("keep_gatherings"));
    schedule.add(attend_gatherings.after("lead_parades"));
    schedule.add(engine_minds::episodes::remember_acts.after("attend_gatherings"));
    schedule.build(&mut world).unwrap();
    let id = {
        let gatherings = world.resource_mut::<Gatherings>().unwrap();
        let id = gatherings.schedule(0, RegionId(1), barnaby, true, (0.0, 300.0), Vec::new());
        gatherings.set_route(id, vec![RegionId(1), RegionId(2)]);
        id
    };
    for who in [alice, agnes] {
        *world.get_mut::<Intent>(who).unwrap() = Intent::new(Doing::Acting {
            affordance: MARCH,
            target: who,
            since: 0.0,
        });
    }
    // Agnes leaves the march before it moves on.
    run_to(&mut world, &mut schedule, 20.0);
    *world.get_mut::<Intent>(agnes).unwrap() = Intent::default();
    run_to(&mut world, &mut schedule, 100.0);
    run_to(&mut world, &mut schedule, 160.0);
    assert!(matches!(
        world.get::<Intent>(alice).unwrap().doing(),
        Doing::Going { to, .. } if to == RegionId(2)
    ));
    assert_eq!(
        world.get::<Intent>(agnes).unwrap().doing(),
        Doing::Undecided
    );
    assert_eq!(
        world.get::<Intent>(barnaby).unwrap().doing(),
        Doing::Undecided
    );
    assert_eq!(world.get::<Whereabouts>(barnaby).unwrap().0, RegionId(1));
    let kinds = world
        .resource::<engine_minds::events::EventKinds>()
        .unwrap();
    let (marched, watched) = (kinds.kind("marched"), kinds.kind("watched_parade"));
    let held = |world: &World, who: Entity, what| {
        world
            .get::<Episodes>(who)
            .unwrap()
            .as_of(160.0)
            .iter()
            .filter(|held| held.what == what)
            .count()
    };
    assert_eq!(held(&world, alice, marched), 1);
    assert_eq!(held(&world, agnes, marched), 1);
    assert_eq!(held(&world, barnaby, marched), 0);
    for who in [alice, agnes, barnaby] {
        assert_eq!(held(&world, who, watched), 1);
    }
    let _ = id;
}

/// A parade pulls a mind only while it is at the mind's place or the next place over ("Watch
/// where they are, or one hop", Nov 19): from the ford, next to the green, Alice goes to watch;
/// from the yard, two places off, Agnes stays.
#[test]
fn a_parade_pulls_only_from_one_place_off() {
    let events: &'static str = Box::leak(
        EVENTS
            .replace(
                r#""remember": "watched_parade","#,
                r#""remember": "watched_parade", "pull": { "base": 50 },"#,
            )
            .into_boxed_str(),
    );
    let Built { mut world, minds } = Loaded::parse(&documents(events))
        .unwrap_or_else(|errors| panic!("{errors:#?}"))
        .build(FixedEntropy::new(1), &WorldSettings::default())
        .unwrap();
    let named = |name: &str| minds.iter().find(|mind| mind.name == name).unwrap().entity;
    let (alice, agnes, barnaby) = (named("alice"), named("agnes"), named("barnaby"));
    let mut schedule = Schedule::new();
    engine_minds::setup::add_systems(&mut schedule);
    schedule.build(&mut world).unwrap();
    let id = {
        let gatherings = world.resource_mut::<Gatherings>().unwrap();
        let id = gatherings.schedule(0, RegionId(1), barnaby, true, (0.0, 3000.0), Vec::new());
        gatherings.set_route(id, vec![RegionId(1)]);
        id
    };
    world.get_mut::<Whereabouts>(alice).unwrap().0 = RegionId(2);
    world.get_mut::<Whereabouts>(agnes).unwrap().0 = RegionId(5);
    for who in [alice, agnes] {
        world
            .get_mut::<engine_minds::gatherings::KnownGatherings>(who)
            .unwrap()
            .learn(id, 0.0, false);
    }
    for step in 1..=400u32 {
        run_to(&mut world, &mut schedule, f64::from(step) / 4.0);
    }
    assert_eq!(world.get::<Whereabouts>(alice).unwrap().0, RegionId(1));
    assert_eq!(world.get::<Whereabouts>(agnes).unwrap().0, RegionId(5));
}

/// Drawn once ("Drawn once, then only where they are", Nov 19): Alice watches the parade on the
/// green; when it moves on to the ford, next door, she does not follow it.
#[test]
fn a_watcher_is_not_drawn_after_a_parade_it_has_seen() {
    let events: &'static str = Box::leak(
        EVENTS
            .replace(
                r#""remember": "watched_parade","#,
                r#""remember": "watched_parade", "pull": { "base": 50 },"#,
            )
            .into_boxed_str(),
    );
    let mut written = documents(events);
    written.affordances = Box::leak(
        written
            .affordances
            .replace(
                r#""during": { "kind": "parade" } }"#,
                r#""during": { "kind": "parade" }, "appeal": { "base": -50 } }"#,
            )
            .into_boxed_str(),
    );
    let Built { mut world, minds } = Loaded::parse(&written)
        .unwrap_or_else(|errors| panic!("{errors:#?}"))
        .build(FixedEntropy::new(1), &WorldSettings::default())
        .unwrap();
    let named = |name: &str| minds.iter().find(|mind| mind.name == name).unwrap().entity;
    let (alice, barnaby) = (named("alice"), named("barnaby"));
    let mut schedule = Schedule::new();
    engine_minds::setup::add_systems(&mut schedule);
    schedule.build(&mut world).unwrap();
    let id = {
        let gatherings = world.resource_mut::<Gatherings>().unwrap();
        let id = gatherings.schedule(0, RegionId(1), barnaby, true, (0.0, 200.0), Vec::new());
        gatherings.set_route(id, vec![RegionId(1), RegionId(2)]);
        id
    };
    world
        .get_mut::<engine_minds::gatherings::KnownGatherings>(alice)
        .unwrap()
        .learn(id, 0.0, false);
    for step in 1..=600u32 {
        run_to(&mut world, &mut schedule, f64::from(step) / 4.0);
    }
    assert!(
        world
            .get::<engine_minds::gatherings::KnownGatherings>(alice)
            .unwrap()
            .been(id)
    );
    assert_eq!(world.get::<Whereabouts>(alice).unwrap().0, RegionId(1));
}

/// Marchers keep the pull ("Marchers keep the pull", Nov 30): with the village's weighing every
/// 5 seconds, Alice, marching on the green when the parade moves on to the ford, gets there
/// rather than turning back, though she has been at it.
#[test]
fn a_marcher_keeps_on_to_the_next_stop() {
    let events: &'static str = Box::leak(
        EVENTS
            .replace(
                r#""remember": "watched_parade","#,
                r#""remember": "watched_parade", "pull": { "base": 2 },"#,
            )
            .into_boxed_str(),
    );
    let mut written = documents(events);
    written.decisions = Box::leak(
        written
            .decisions
            .replace(
                r#""seconds_per_cost": 12 }"#,
                r#""seconds_per_cost": 12,
                   "breaking_off": { "every_seconds": 5, "carry_on": 1.2, "at_most": 1.1 } }"#,
            )
            .into_boxed_str(),
    );
    written.affordances = Box::leak(
        written
            .affordances
            .replace(
                r#""during": { "kind": "parade" } }"#,
                r#""during": { "kind": "parade" }, "appeal": { "base": -50 } }"#,
            )
            .into_boxed_str(),
    );
    let Built { mut world, minds } = Loaded::parse(&written)
        .unwrap_or_else(|errors| panic!("{errors:#?}"))
        .build(FixedEntropy::new(1), &WorldSettings::default())
        .unwrap();
    let named = |name: &str| minds.iter().find(|mind| mind.name == name).unwrap().entity;
    let (alice, barnaby) = (named("alice"), named("barnaby"));
    let mut schedule = Schedule::new();
    engine_minds::setup::add_systems(&mut schedule);
    schedule.build(&mut world).unwrap();
    let id = {
        let gatherings = world.resource_mut::<Gatherings>().unwrap();
        let id = gatherings.schedule(0, RegionId(1), barnaby, true, (0.0, 200.0), Vec::new());
        gatherings.set_route(id, vec![RegionId(1), RegionId(2)]);
        id
    };
    world
        .get_mut::<engine_minds::gatherings::KnownGatherings>(alice)
        .unwrap()
        .learn(id, 0.0, false);
    *world.get_mut::<Intent>(alice).unwrap() = Intent::new(Doing::Acting {
        affordance: MARCH,
        target: alice,
        since: 0.0,
    });
    for step in 1..=780u32 {
        run_to(&mut world, &mut schedule, f64::from(step) / 4.0);
    }
    assert_eq!(world.get::<Whereabouts>(alice).unwrap().0, RegionId(2));
}
