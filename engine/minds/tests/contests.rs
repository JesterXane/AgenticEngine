//! Living Minds routines build 8c, the contest's engine (`DECISIONS.md`, Nov 19, "routines build
//! 8c, the contest" and "what counts as having the space"): a place's room is a number in the
//! world's data (`space`, in walkable tiles); a kind may say the `room` it needs, and any place
//! with that much may hold it. A kind with a `contest` section is decided as it ends: of its
//! entrants still there, the best suited by the section's weights on drives and traits wins
//! (ties to the first entrant); the winner's and losers' moods change, and everyone there at the
//! end comes to regard the winner a little better.

use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::affordances::AffordanceId;
use engine_minds::decisions::{Doing, Intent};
use engine_minds::entropy::FixedEntropy;
use engine_minds::feelings::{Drives, GameTime, Moods};
use engine_minds::gatherings::{Gatherings, attend_gatherings, keep_gatherings, settle_contests};
use engine_minds::geography::RegionId;
use engine_minds::places::Whereabouts;
use engine_minds::relationships::Relationships;
use engine_minds::setup::{Built, Documents, Loaded, WorldSettings};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const CONTEST: &str = r#"{ "events": [ { "name": "won_contest", "salience": 0.6 } ],
    "gatherings": {
        "between_days": 7, "ahead_days": 3, "invite": 6,
        "kinds": [ { "name": "contest", "part": "afternoon", "room": 50,
            "contest": { "enter": "enter_contest",
                "suited": { "drives": { "rested": 1, "fed": 1 }, "traits": { "bold": 1 } },
                "winner": { "moods": { "cheerful": 0.3 } },
                "losers": { "moods": { "cheerful": -0.1 } },
                "regard": { "trust": 0.03, "affection": 0.05 },
                "won": "won_contest" } } ] } }"#;

fn documents(events: &'static str) -> Documents<'static> {
    Documents {
        world: r#"{ "kinds": [ { "name": "villager", "max": 4 } ],
            "day": { "seconds": 3600, "year_days": 365,
                     "light": { "midsummer": 0.6667, "midwinter": 0.3333 } } }"#,
        geography: r#"{ "regions": [ { "name": "farm", "space": 10 },
                { "name": "green", "space": 120 }, { "name": "ford", "space": 50 },
                { "name": "lane" } ],
            "links": [ { "between": ["farm", "green"], "cost": 1 },
                       { "between": ["green", "ford"], "cost": 1 },
                       { "between": ["ford", "lane"], "cost": 1 } ],
            "place_feelings": { "half_life_seconds": 900 } }"#,
        feelings: r#"{
            "drives": [ { "name": "fed", "half_life_seconds": 1440 },
                        { "name": "rested", "half_life_seconds": 1920 } ],
            "moods": [ { "name": "cheerful", "half_life_seconds": 240 } ],
            "traits": ["bold"]
        }"#,
        personalities: r#"{ "classes": [ { "name": "villager",
            "traits": { "bold": [0.5, 0.5] },
            "drives": { "fed": [0.5, 0.5], "rested": [0.5, 0.5] } } ] }"#,
        affordances: r#"{ "affordances": [
            { "action": "enter_contest", "offered_by": "villager", "seconds": 600,
              "during": { "kind": "contest" } } ] }"#,
        events,
        gossip: r#"{ "chats_per_hour": 0, "stranger_affection": 0.3, "stranger_trust": 0.3,
            "strength": 0.7, "noise": 0.05, "share_chance": 0.6, "calming": 0.2 }"#,
        decisions: r#"{ "need": 1.4, "idle_score": 0.15, "idle_seconds": 6,
            "intent_temperature": 0.12, "target_temperature": 0.2, "place": 1, "travel": 0.15,
            "fear_detour": 8, "seconds_per_cost": 12 }"#,
        tiers: r#"{ "near_within": 10, "mid_within": 10, "near_max": 50, "mid_max": 200,
            "without_a_player": "near" }"#,
        episodes: r#"{ "half_life_seconds": 900, "consolidation": 0.5 }"#,
        start: r#"{ "entities": { "villager": ["alice", "agnes", "barnaby", "anne"] },
            "homes": { "alice": "green", "agnes": "green", "barnaby": "green", "anne": "farm" },
            "knows": { "villager": ["farm", "green", "ford", "lane"] } }"#,
    }
}

#[test]
fn a_place_has_room_and_a_kind_needs_it() {
    let loaded = Loaded::parse(&documents(CONTEST)).unwrap_or_else(|errors| panic!("{errors:#?}"));
    let regions = loaded.geography.regions();
    assert_eq!(regions[0].space, Some(10));
    assert_eq!(regions[3].space, None);
    // Any place with 50 tiles or more: the green and the ford, not the farm or the lane.
    let kind = &loaded.gatherings.kinds()[0];
    assert_eq!(kind.regions, vec![RegionId(1), RegionId(2)]);
    let contest = kind.contest.as_ref().expect("a contest section");
    assert_eq!(contest.enter, Some(AffordanceId(0)));
    assert_eq!(contest.suited.drives, {
        let mut weights = [0.0; engine_minds::data::MAX_DRIVES];
        weights[0] = 1.0;
        weights[1] = 1.0;
        weights
    });
    assert_eq!(contest.regard.affection, 0.05);
    assert_eq!(contest.won, loaded.events.kind("won_contest"));
    let refused = |events: String, wanted: &str| {
        let errors: Vec<String> = Loaded::parse(&documents(Box::leak(events.into_boxed_str())))
            .err()
            .unwrap_or_default()
            .iter()
            .map(|error| format!("{} {}: {}", error.document, error.path, error.message))
            .collect();
        assert!(
            errors.iter().any(|error| error.contains(wanted)),
            "{wanted} in {errors:#?}"
        );
    };
    refused(
        CONTEST.replace(r#", "room": 50"#, ""),
        "events gatherings.kinds[0]: needs where or room",
    );
    refused(
        CONTEST.replace(r#""enter": "enter_contest""#, r#""enter": "wrestle""#),
        "events gatherings.kinds[0].contest.enter: no affordance does `wrestle`",
    );
    refused(
        CONTEST.replace(r#""room": 50"#, r#""room": 500"#),
        "events gatherings.kinds[0]: no place has room for 500",
    );
}

fn contest_hamlet() -> (World, Schedule, [Entity; 4]) {
    let Built { mut world, minds } = Loaded::parse(&documents(CONTEST))
        .unwrap_or_else(|errors| panic!("{errors:#?}"))
        .build(FixedEntropy::new(1), &WorldSettings::default())
        .unwrap();
    let named = |name: &str| minds.iter().find(|mind| mind.name == name).unwrap().entity;
    let people = [
        named("alice"),
        named("agnes"),
        named("barnaby"),
        named("anne"),
    ];
    let mut schedule = Schedule::new();
    schedule.add(engine_minds::senses::take_census);
    schedule.add(settle_contests.after("take_census"));
    schedule.add(keep_gatherings.after("settle_contests"));
    schedule.add(attend_gatherings.after("keep_gatherings"));
    schedule.build(&mut world).unwrap();
    (world, schedule, people)
}

fn run_to(world: &mut World, schedule: &mut Schedule, seconds: f64) {
    world.resource_mut::<GameTime>().unwrap().seconds = seconds;
    schedule.run(world);
}

/// Alice and Agnes enter a contest on the green and Barnaby watches; Anne is at the farm. Agnes,
/// better rested and fed, wins: she cheers, Alice loses a little cheer, and Alice and Barnaby
/// regard Agnes better; Anne, not there, doesn't.
#[test]
fn the_best_suited_entrant_wins_as_it_ends() {
    let (mut world, mut schedule, [alice, agnes, barnaby, anne]) = contest_hamlet();
    let id = world.resource_mut::<Gatherings>().unwrap().schedule(
        0,
        RegionId(1),
        barnaby,
        true,
        (10.0, 100.0),
        Vec::new(),
    );
    for (who, level) in [(alice, 0.4), (agnes, 0.9)] {
        let drives = world.get_mut::<Drives>(who).unwrap();
        drives.set(0, level);
        drives.set(1, level);
        *world.get_mut::<Intent>(who).unwrap() = Intent::new(Doing::Acting {
            affordance: AffordanceId(0),
            target: who,
            since: 5.0,
        });
    }
    for who in [alice, agnes, barnaby, anne] {
        world.get_mut::<Moods>(who).unwrap().set(0, 0.5);
    }
    let regard = |world: &World, who: Entity| {
        world
            .get::<Relationships>(who)
            .unwrap()
            .toward(agnes)
            .unwrap_or_default()
    };
    let (alice_before, barnaby_before) = (regard(&world, alice), regard(&world, barnaby));
    run_to(&mut world, &mut schedule, 20.0);
    run_to(&mut world, &mut schedule, 60.0);
    run_to(&mut world, &mut schedule, 100.0);
    let gatherings = world.resource::<Gatherings>().unwrap();
    let result = gatherings
        .results()
        .iter()
        .find(|result| result.id == id)
        .expect("decided");
    assert_eq!(result.winner, Some(agnes));
    assert_eq!(result.entrants, vec![alice, agnes]);
    assert!(gatherings.get(id).is_none(), "over");
    // Cheer fades a little in 100 seconds; the winner's rose by 0.3, the loser's fell by 0.1.
    let cheer = |who: Entity| world.get::<Moods>(who).unwrap().get(0);
    assert!(
        cheer(agnes) > cheer(barnaby) + 0.2,
        "{} {}",
        cheer(agnes),
        cheer(barnaby)
    );
    assert!(
        cheer(alice) < cheer(barnaby) - 0.05,
        "{} {}",
        cheer(alice),
        cheer(barnaby)
    );
    for (who, before) in [(alice, alice_before), (barnaby, barnaby_before)] {
        let now = regard(&world, who);
        assert!((now.affection - before.affection - 0.05).abs() < 1.0e-4);
        assert!((now.trust - before.trust - 0.03).abs() < 1.0e-4);
    }
    assert_eq!(regard(&world, anne), Default::default());
    let _ = world.get::<Whereabouts>(anne);
}

/// An entrant that has left by the end can't win, and a contest nobody entered has no winner.
#[test]
fn only_entrants_still_there_can_win() {
    let (mut world, mut schedule, [alice, agnes, barnaby, _]) = contest_hamlet();
    let id = world.resource_mut::<Gatherings>().unwrap().schedule(
        0,
        RegionId(1),
        barnaby,
        true,
        (10.0, 100.0),
        Vec::new(),
    );
    for who in [alice, agnes] {
        *world.get_mut::<Intent>(who).unwrap() = Intent::new(Doing::Acting {
            affordance: AffordanceId(0),
            target: who,
            since: 5.0,
        });
    }
    world.get_mut::<Drives>(agnes).unwrap().set(0, 1.0);
    run_to(&mut world, &mut schedule, 20.0);
    // Agnes, the better suited, goes to the farm before the end.
    world.get_mut::<Whereabouts>(agnes).unwrap().0 = RegionId(0);
    run_to(&mut world, &mut schedule, 100.0);
    let winner = world
        .resource::<Gatherings>()
        .unwrap()
        .results()
        .iter()
        .find(|result| result.id == id)
        .unwrap()
        .winner;
    assert_eq!(winner, Some(alice));
    let empty = world.resource_mut::<Gatherings>().unwrap().schedule(
        0,
        RegionId(2),
        barnaby,
        true,
        (110.0, 200.0),
        Vec::new(),
    );
    run_to(&mut world, &mut schedule, 150.0);
    run_to(&mut world, &mut schedule, 200.0);
    let result = world
        .resource::<Gatherings>()
        .unwrap()
        .results()
        .iter()
        .find(|result| result.id == empty)
        .cloned()
        .unwrap();
    assert_eq!(result.winner, None);
    assert!(result.entrants.is_empty());
}
