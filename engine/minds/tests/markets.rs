//! Living Minds routines build 8b, the market's engine (`DECISIONS.md`, Nov 19, "routines build
//! 8b, the market": "An act at the market", "Buy meets fed, sell meets busy"). Two general
//! pieces: an act offered only while a gathering of a kind runs where the villager is
//! (`during`), to the villager itself, its appeal raised for the host; and an act on someone
//! possible only while that one is doing a given act (`while_they`).

use engine_ecs::entity::Entity;
use engine_ecs::schedule::Schedule;
use engine_ecs::world::World;
use engine_minds::affordances::AffordanceId;
use engine_minds::decisions::{Doing, Intent, Knowledge};
use engine_minds::entropy::FixedEntropy;
use engine_minds::feelings::GameTime;
use engine_minds::gatherings::Gatherings;
use engine_minds::geography::RegionId;
use engine_minds::setup::{Built, Documents, Loaded, WorldSettings, add_systems};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn affordances(stall: f32, buy: f32) -> &'static str {
    Box::leak(
        format!(
            r#"{{ "affordances": [
        {{ "action": "keep_stall", "offered_by": "villager", "seconds": 120,
          "during": {{ "kind": "market", "host": 1.0 }},
          "drives": {{ "busy": 0.1 }}, "appeal": {{ "base": {stall} }} }},
        {{ "action": "buy_from", "offered_by": "villager", "seconds": 10,
          "while_they": "keep_stall",
          "drives": {{ "fed": 0.3 }}, "moods": {{ "cheerful": 0.05 }},
          "to_them": {{ "drives": {{ "busy": 0.2 }} }},
          "regard": {{ "theirs": {{ "affection": 0.02 }} }},
          "appeal": {{ "base": {buy} }} }}
    ] }}"#
        )
        .into_boxed_str(),
    )
}

fn documents(affordances: &'static str) -> Documents<'static> {
    Documents {
        world: r#"{ "kinds": [ { "name": "villager", "max": 4 } ],
            "day": { "seconds": 3600, "year_days": 365,
                     "light": { "midsummer": 0.6667, "midwinter": 0.3333 } } }"#,
        geography: r#"{ "regions": [ { "name": "farm" }, { "name": "market", "tags": ["trade"] } ],
            "links": [ { "between": ["farm", "market"], "cost": 1 } ],
            "place_feelings": { "half_life_seconds": 900 } }"#,
        feelings: r#"{
            "drives": [ { "name": "fed", "half_life_seconds": 1440 },
                        { "name": "busy", "half_life_seconds": 1600 } ],
            "moods": [ { "name": "cheerful", "half_life_seconds": 240 } ],
            "traits": ["sociable"]
        }"#,
        personalities: r#"{ "classes": [ { "name": "villager",
            "traits": { "sociable": [0.5, 0.5] },
            "drives": { "fed": [0.5, 0.5], "busy": [0.5, 0.5] } } ] }"#,
        affordances,
        events: r#"{ "events": [], "gatherings": {
            "between_days": 7, "ahead_days": 3, "invite": 6,
            "kinds": [ { "name": "market", "part": "morning", "where": ["trade"] } ] } }"#,
        gossip: r#"{ "chats_per_hour": 0, "stranger_affection": 0.3, "stranger_trust": 0.3,
            "strength": 0.7, "noise": 0.05, "share_chance": 0.6, "calming": 0.2 }"#,
        decisions: r#"{ "need": 1.4, "idle_score": 0.15, "idle_seconds": 6,
            "intent_temperature": 0.12, "target_temperature": 0.2, "place": 1, "travel": 0.15,
            "fear_detour": 8, "seconds_per_cost": 12 }"#,
        tiers: r#"{ "near_within": 10, "mid_within": 10, "near_max": 50, "mid_max": 200,
            "without_a_player": "near" }"#,
        episodes: r#"{ "half_life_seconds": 900, "consolidation": 0.5 }"#,
        start: r#"{ "entities": { "villager": ["alice", "agnes"] },
            "homes": { "alice": "market", "agnes": "market" },
            "knows": { "villager": ["farm", "market"] } }"#,
    }
}

const KEEP: AffordanceId = AffordanceId(0);
const BUY: AffordanceId = AffordanceId(1);

#[test]
fn during_and_while_they_are_read() {
    let loaded = Loaded::parse(&documents(affordances(0.0, 0.0)))
        .unwrap_or_else(|errors| panic!("{errors:#?}"));
    let keep = &loaded.affordances.all()[0];
    let during = keep.during.as_ref().expect("a during section");
    assert_eq!(during.kind, Some(0));
    assert_eq!(during.host, 1.0);
    let buy = &loaded.affordances.all()[1];
    assert_eq!(buy.while_they, Some(KEEP));
    // Both offered by `decide` alone or only on one keeping a stall.
    assert!(!keep.possible(&Knowledge::default()));
    assert!(!buy.possible(&Knowledge::default()));
    assert!(buy.possible(&Knowledge {
        target_doing: Some(KEEP),
        ..Knowledge::default()
    }));
    assert!(!buy.possible(&Knowledge {
        target_doing: Some(BUY),
        ..Knowledge::default()
    }));
    let refused = |text: String, wanted: &str| {
        let errors: Vec<String> = Loaded::parse(&documents(Box::leak(text.into_boxed_str())))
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
        affordances(0.0, 0.0).replace(r#""kind": "market""#, r#""kind": "fair""#),
        "affordances affordances[0].during.kind: no kind of gathering is named `fair`",
    );
    refused(
        affordances(0.0, 0.0).replace(r#""while_they": "keep_stall""#, r#""while_they": "sing""#),
        "affordances affordances[1].while_they: no affordance does `sing`",
    );
}

fn built(stall: f32, buy: f32) -> (World, Schedule, Entity, Entity) {
    let Built { mut world, minds } = Loaded::parse(&documents(affordances(stall, buy)))
        .unwrap_or_else(|errors| panic!("{errors:#?}"))
        .build(FixedEntropy::new(1), &WorldSettings::default())
        .unwrap();
    let named = |name: &str| minds.iter().find(|mind| mind.name == name).unwrap().entity;
    let (alice, agnes) = (named("alice"), named("agnes"));
    let mut schedule = Schedule::new();
    add_systems(&mut schedule);
    schedule.build(&mut world).unwrap();
    (world, schedule, alice, agnes)
}

fn steps(
    world: &mut World,
    schedule: &mut Schedule,
    from: u32,
    to: u32,
    mut each: impl FnMut(&World),
) {
    for step in from..=to {
        world.resource_mut::<GameTime>().unwrap().seconds = f64::from(step) / 4.0;
        schedule.run(world);
        each(world);
    }
}

fn doing(world: &World, who: Entity) -> Doing {
    world.get::<Intent>(who).unwrap().doing()
}

/// Keeping a stall is offered only while a market runs where the villager is: with nothing on,
/// nobody keeps one however much it appeals; with one running at the market, they do.
#[test]
fn a_stall_is_kept_only_while_a_market_runs_there() {
    let (mut world, mut schedule, alice, agnes) = built(50.0, -50.0);
    let mut kept = false;
    steps(&mut world, &mut schedule, 1, 200, |world| {
        for who in [alice, agnes] {
            kept |=
                matches!(doing(world, who), Doing::Acting { affordance, .. } if affordance == KEEP);
        }
    });
    assert!(!kept);
    world.resource_mut::<Gatherings>().unwrap().schedule(
        0,
        RegionId(1),
        alice,
        true,
        (60.0, 3000.0),
        Vec::new(),
    );
    steps(&mut world, &mut schedule, 201, 400, |world| {
        for who in [alice, agnes] {
            if let Doing::Acting {
                affordance, target, ..
            } = doing(world, who)
                && affordance == KEEP
            {
                assert_eq!(target, who, "a stall is kept by the keeper itself");
                kept = true;
            }
        }
    });
    assert!(kept);
}

/// Buying is done to one keeping a stall: with alice keeping one, agnes buys from her.
#[test]
fn a_villager_buys_from_one_keeping_a_stall() {
    let (mut world, mut schedule, alice, agnes) = built(-50.0, 50.0);
    world.resource_mut::<Gatherings>().unwrap().schedule(
        0,
        RegionId(1),
        alice,
        true,
        (0.0, 3000.0),
        Vec::new(),
    );
    *world.get_mut::<Intent>(alice).unwrap() = Intent::new(Doing::Acting {
        affordance: KEEP,
        target: alice,
        since: 0.0,
    });
    let mut bought = false;
    steps(&mut world, &mut schedule, 1, 200, |world| {
        if let Doing::Acting {
            affordance, target, ..
        } = doing(world, agnes)
            && affordance == BUY
        {
            assert_eq!(target, alice);
            bought = true;
        }
    });
    assert!(bought);
}
