//! Living Minds routines build 8a, first step: gatherings in the data and on the calendar
//! (`DECISIONS.md`, Nov 18 and 19, the gathering's four rounds and "routines build 8a"). A
//! gathering is an event in the world with a time: the events document's `gatherings` section
//! names its kinds (each with its part of the day and its places) and the calendar's entries
//! (a day of the year, or every N days). Calendar gatherings are posted three game-days ahead,
//! run through their part of the day, and are gone when it ends.

use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::day::Day;
use engine_minds::entropy::FixedEntropy;
use engine_minds::feelings::GameTime;
use engine_minds::gatherings::{Gatherings, part_window};
use engine_minds::geography::RegionId;
use engine_minds::habits::{DayPart, day_part};
use engine_minds::setup::{Built, Documents, Loaded, WorldSettings, add_systems};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DAY: &str = r#""day": { "seconds": 3600, "year_days": 365,
                 "light": { "midsummer": 0.6667, "midwinter": 0.3333 } }"#;

const GATHERINGS: &str = r#""gatherings": {
    "between_days": 7, "ahead_days": 3, "invite": 6,
    "kinds": [
        { "name": "celebration", "part": "evening", "where": ["green", "trade"],
          "remember": "gathered" },
        { "name": "market_day", "part": "morning", "where": ["trade"] }
    ],
    "calendar": [
        { "kind": "celebration", "where": "green", "every_days": 2, "first_day": 1 },
        { "kind": "market_day", "where": "market", "day_of_year": 5 }
    ]
}"#;

fn documents(world: &'static str, events: &'static str) -> Documents<'static> {
    Documents {
        world,
        geography: r#"{ "regions": [ { "name": "farm" }, { "name": "green" },
                { "name": "market", "tags": ["trade"] } ],
            "links": [ { "between": ["farm", "green"], "cost": 1 },
                       { "between": ["green", "market"], "cost": 1 } ],
            "place_feelings": { "half_life_seconds": 900 } }"#,
        feelings: r#"{
            "drives": [ { "name": "company", "half_life_seconds": 1200 } ],
            "moods": [ { "name": "cheerful", "half_life_seconds": 120 } ],
            "traits": ["sociable"]
        }"#,
        personalities: r#"{ "classes": [ { "name": "villager",
            "traits": { "sociable": [0.5, 0.5] }, "drives": { "company": [0.9, 0.9] } } ] }"#,
        affordances: r#"{ "affordances": [] }"#,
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
            "homes": { "alice": "farm", "agnes": "farm", "barnaby": "green", "anne": "market" },
            "knows": { "villager": ["farm", "green", "market"] } }"#,
    }
}

fn world_with_day() -> &'static str {
    Box::leak(
        format!(r#"{{ "kinds": [ {{ "name": "villager", "max": 4 }} ], {DAY} }}"#).into_boxed_str(),
    )
}

fn events_with(gatherings: &str) -> &'static str {
    Box::leak(
        format!(r#"{{ "events": [ {{ "name": "gathered", "moods": {{ "cheerful": 0.2 }}, "salience": 0.5 }} ], {gatherings} }}"#)
            .into_boxed_str(),
    )
}

fn errors_of(world: &'static str, events: &'static str) -> Vec<String> {
    match Loaded::parse(&documents(world, events)) {
        Ok(_) => Vec::new(),
        Err(errors) => errors
            .iter()
            .map(|error| format!("{} {}: {}", error.document, error.path, error.message))
            .collect(),
    }
}

#[test]
fn the_events_document_reads_its_gatherings() {
    let loaded = Loaded::parse(&documents(world_with_day(), events_with(GATHERINGS)))
        .unwrap_or_else(|errors| panic!("{errors:#?}"));
    let settings = loaded.events.gatherings().expect("a gatherings section");
    assert_eq!(settings.between_days, 7.0);
    assert_eq!(settings.ahead_days, 3.0);
    assert_eq!(settings.invite, 6);
    let gatherings = &loaded.gatherings;
    let kinds = gatherings.kinds();
    assert_eq!(kinds.len(), 2);
    assert_eq!(kinds[0].name, "celebration");
    assert_eq!(kinds[0].part, DayPart::Evening);
    // A place is a region by name, or every region with that tag.
    assert_eq!(kinds[0].regions, vec![RegionId(1), RegionId(2)]);
    assert_eq!(kinds[0].remember, loaded.events.kind("gathered"));
    assert_eq!(kinds[1].part, DayPart::Morning);
    assert_eq!(kinds[1].regions, vec![RegionId(2)]);
    assert_eq!(kinds[1].remember, None);
    // Without the section a world has no gatherings, and nothing is wrong.
    let plain = Loaded::parse(&documents(world_with_day(), r#"{ "events": [] }"#)).unwrap();
    assert!(plain.events.gatherings().is_none());
    assert!(plain.gatherings.kinds().is_empty());
}

#[test]
fn a_gatherings_section_with_problems_is_refused() {
    let world = world_with_day();
    let refused = |section: &str, wanted: &str| {
        let errors = errors_of(world, events_with(section));
        assert!(
            errors.iter().any(|error| error.contains(wanted)),
            "{wanted} in {errors:#?}"
        );
    };
    let kind = r#"{ "name": "celebration", "part": "evening", "where": ["green"] }"#;
    let with_kind = |rest: &str| -> String {
        format!(
            r#""gatherings": {{ "between_days": 7, "ahead_days": 3, "invite": 6, "kinds": [ {kind} ]{rest} }}"#
        )
    };
    refused(
        &with_kind(r#", "often": 1"#),
        "events gatherings.often: is an unknown key",
    );
    refused(
        r#""gatherings": { "ahead_days": 3, "invite": 6, "kinds": [] }"#,
        "events gatherings.between_days: is missing",
    );
    refused(
        r#""gatherings": { "between_days": 0, "ahead_days": 3, "invite": 6, "kinds": [] }"#,
        "events gatherings.between_days: has to be",
    );
    refused(
        r#""gatherings": { "between_days": 7, "ahead_days": 3, "invite": 1.5, "kinds": [] }"#,
        "events gatherings.invite: has to be",
    );
    refused(
        r#""gatherings": { "between_days": 7, "ahead_days": 3, "invite": 6, "kinds": [
            { "name": "celebration", "part": "dusk", "where": ["green"] } ] }"#,
        "events gatherings.kinds[0].part: has to be one of",
    );
    refused(
        r#""gatherings": { "between_days": 7, "ahead_days": 3, "invite": 6, "kinds": [
            { "name": "celebration", "part": "evening", "where": ["pond"] } ] }"#,
        "events gatherings.kinds[0].where[0]: no region is named or tagged `pond`",
    );
    refused(
        r#""gatherings": { "between_days": 7, "ahead_days": 3, "invite": 6, "kinds": [
            { "name": "celebration", "part": "evening", "where": ["green"], "remember": "fun" } ] }"#,
        "events gatherings.kinds[0].remember: \"fun\" isn't an event kind",
    );
    refused(
        r#""gatherings": { "between_days": 7, "ahead_days": 3, "invite": 6, "kinds": [
            { "name": "a", "part": "evening", "where": ["green"] },
            { "name": "a", "part": "evening", "where": ["green"] } ] }"#,
        "events gatherings.kinds[1].name: \"a\" is already used",
    );
    refused(
        &with_kind(r#", "calendar": [ { "kind": "parade", "where": "green", "every_days": 2 } ]"#),
        "events gatherings.calendar[0].kind: \"parade\" isn't a kind of gathering",
    );
    refused(
        &with_kind(
            r#", "calendar": [ { "kind": "celebration", "where": "market", "every_days": 2 } ]"#,
        ),
        "events gatherings.calendar[0].where: `market` isn't one of the kind's places",
    );
    refused(
        &with_kind(r#", "calendar": [ { "kind": "celebration", "where": "green" } ]"#),
        "events gatherings.calendar[0]: needs day_of_year or every_days",
    );
    refused(
        &with_kind(
            r#", "calendar": [ { "kind": "celebration", "where": "green", "every_days": 2, "day_of_year": 4 } ]"#,
        ),
        "events gatherings.calendar[0]: has both day_of_year and every_days",
    );
    refused(
        &with_kind(
            r#", "calendar": [ { "kind": "celebration", "where": "green", "day_of_year": 365 } ]"#,
        ),
        "events gatherings.calendar[0].day_of_year: has to be a whole number from 0 to 364",
    );
    refused(
        &with_kind(
            r#", "calendar": [ { "kind": "celebration", "where": "green", "day_of_year": 3, "first_day": 1 } ]"#,
        ),
        "events gatherings.calendar[0].first_day: is only for every_days",
    );
    // A gathering keeps the day's time, so a world without a day has none.
    let errors = errors_of(
        r#"{ "kinds": [ { "name": "villager", "max": 4 } ] }"#,
        events_with(GATHERINGS),
    );
    assert!(
        errors
            .iter()
            .any(|error| error.contains("events gatherings: needs the world document's day")),
        "{errors:#?}"
    );
}

/// A part of the day's window on a game-day is where `day_part` says it is.
#[test]
fn a_parts_window_is_where_the_light_puts_it() {
    let day = Day {
        seconds: 3600.0,
        year_days: 365.0,
        midsummer: 0.6667,
        midwinter: 0.3333,
    };
    // Day 0 is the spring equinox: half light. Noon is at 900 s, dusk at 1,800, midnight 2,700.
    // Within 2 s: by noon the year has moved on a quarter of a day, and the days lengthen.
    let near = |a: f64, b: f64| (a - b).abs() < 2.0;
    let (from, to) = part_window(&day, 0, DayPart::Evening);
    assert!(near(from, 1800.0) && near(to, 2700.0), "{from} {to}");
    let (from, to) = part_window(&day, 0, DayPart::Morning);
    assert!(near(from, 0.0) && near(to, 900.0), "{from} {to}");
    for game_day in [0, 40, 91, 200, 300] {
        for part in [
            DayPart::Morning,
            DayPart::Afternoon,
            DayPart::Evening,
            DayPart::Night,
        ] {
            let (from, to) = part_window(&day, game_day, part);
            assert!(from < to, "{game_day} {part:?}");
            for share in [0.02, 0.5, 0.98] {
                let at = from + share * (to - from);
                assert_eq!(day_part(&day.at(at)), part, "{game_day} {part:?} {share}");
            }
        }
    }
}

fn built() -> (World, Schedule) {
    let Built { mut world, .. } =
        Loaded::parse(&documents(world_with_day(), events_with(GATHERINGS)))
            .unwrap_or_else(|errors| panic!("{errors:#?}"))
            .build(FixedEntropy::new(1), &WorldSettings::default())
            .unwrap();
    let mut schedule = Schedule::new();
    add_systems(&mut schedule);
    schedule.build(&mut world).unwrap();
    (world, schedule)
}

fn run_to(world: &mut World, schedule: &mut Schedule, seconds: f64) {
    world.resource_mut::<GameTime>().unwrap().seconds = seconds;
    schedule.run(world);
}

/// The calendar's celebration every second day from day 1, on the green in the evening: it is
/// posted three game-days ahead, runs through the evening, and is gone after, with the next
/// one posted.
#[test]
fn a_calendar_gathering_is_posted_ahead_runs_its_evening_and_ends() {
    let (mut world, mut schedule) = built();
    let day = Day {
        seconds: 3600.0,
        year_days: 365.0,
        midsummer: 0.6667,
        midwinter: 0.3333,
    };
    run_to(&mut world, &mut schedule, 10.0);
    let evening_1 = part_window(&day, 1, DayPart::Evening);
    {
        let gatherings = world.resource::<Gatherings>().unwrap();
        // Day 1's evening starts within three days; day 3's not yet (a gathering is posted
        // when its start is three days off).
        let celebrations: Vec<_> = gatherings
            .planned()
            .iter()
            .filter(|gathering| gathering.kind == 0)
            .map(|gathering| (gathering.starts, gathering.ends))
            .collect();
        assert_eq!(celebrations, vec![evening_1]);
        let first = &gatherings.planned()[0];
        assert_eq!(first.region, RegionId(1));
        assert!(first.public);
        assert_eq!(first.host, None);
        assert_eq!(gatherings.running(10.0).count(), 0);
        assert_eq!(gatherings.last_ended(), None);
    }
    let during = (evening_1.0 + evening_1.1) / 2.0;
    run_to(&mut world, &mut schedule, during);
    {
        let gatherings = world.resource::<Gatherings>().unwrap();
        let running: Vec<_> = gatherings.running(during).collect();
        assert_eq!(running.len(), 1);
        assert_eq!(running[0].starts, evening_1.0);
        assert_eq!(gatherings.at(RegionId(1), during).count(), 1);
        assert_eq!(gatherings.at(RegionId(2), during).count(), 0);
    }
    let after = evening_1.1 + 1.0;
    run_to(&mut world, &mut schedule, after);
    let gatherings = world.resource::<Gatherings>().unwrap();
    assert_eq!(gatherings.running(after).count(), 0);
    assert_eq!(gatherings.last_ended(), Some(evening_1.1));
    assert!(
        gatherings
            .planned()
            .iter()
            .all(|gathering| gathering.starts > evening_1.1)
    );
    // Day 3's evening is posted by now, and day 5's not yet.
    let starts: Vec<f64> = gatherings
        .planned()
        .iter()
        .filter(|gathering| gathering.kind == 0)
        .map(|gathering| gathering.starts)
        .collect();
    assert_eq!(starts, vec![part_window(&day, 3, DayPart::Evening).0]);
}

/// A day of the year comes round once a year: the market day on day 5, and again on day 370.
#[test]
fn a_day_of_the_year_comes_round_each_year() {
    let (mut world, mut schedule) = built();
    let day = Day {
        seconds: 3600.0,
        year_days: 365.0,
        midsummer: 0.6667,
        midwinter: 0.3333,
    };
    let market_days = |world: &World| -> Vec<f64> {
        world
            .resource::<Gatherings>()
            .unwrap()
            .planned()
            .iter()
            .filter(|gathering| gathering.kind == 1)
            .map(|gathering| gathering.starts)
            .collect()
    };
    run_to(&mut world, &mut schedule, 10.0);
    assert!(market_days(&world).is_empty());
    run_to(&mut world, &mut schedule, 2.5 * 3600.0);
    assert_eq!(
        market_days(&world),
        vec![part_window(&day, 5, DayPart::Morning).0]
    );
    run_to(&mut world, &mut schedule, 6.0 * 3600.0);
    assert!(market_days(&world).is_empty());
    run_to(&mut world, &mut schedule, 368.0 * 3600.0);
    assert_eq!(
        market_days(&world),
        vec![part_window(&day, 370, DayPart::Morning).0]
    );
}

// Step 2: knowing of gatherings, word of them and invitations (Nov 19, "option 1, but other
// privat events option 3", "Each tells what it knows", "Those it likes most, up to a number").

use engine_ecs::entity::Entity;
use engine_minds::gatherings::{KNOWN, KnownGatherings, keep_gatherings, tell_gatherings};
use engine_minds::gossip::GossipTally;

/// The hamlet's world with its four villagers by name, and a schedule of the two systems that
/// keep gatherings and pass word of them.
fn hamlet_of_four() -> (World, Schedule, [Entity; 4]) {
    let Built { mut world, minds } =
        Loaded::parse(&documents(world_with_day(), events_with(GATHERINGS)))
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
    schedule.add(keep_gatherings);
    schedule.add(tell_gatherings.after("keep_gatherings"));
    schedule.build(&mut world).unwrap();
    (world, schedule, people)
}

fn known(world: &World, who: Entity) -> Vec<(u32, bool)> {
    world
        .get::<KnownGatherings>(who)
        .unwrap()
        .iter()
        .map(|knowing| (knowing.id, knowing.invited))
        .collect()
}

/// "Calendar known": everyone knows a calendar gathering once it is posted, and forgets it once
/// it is over.
#[test]
fn everyone_knows_the_calendars_gatherings() {
    let (mut world, mut schedule, people) = hamlet_of_four();
    run_to(&mut world, &mut schedule, 10.0);
    let posted = world.resource::<Gatherings>().unwrap().planned()[0].id;
    for who in people {
        assert_eq!(known(&world, who), vec![(posted, false)]);
    }
    run_to(&mut world, &mut schedule, 2.0 * 3600.0);
    for who in people {
        assert!(!known(&world, who).iter().any(|(id, _)| *id == posted));
    }
}

/// A mind knows up to four coming gatherings; told of a fifth, it forgets the one furthest off
/// if the new one is sooner, and otherwise does not take it in.
#[test]
fn a_mind_knows_up_to_four_coming_gatherings() {
    assert_eq!(KNOWN, 4);
    let mut known = KnownGatherings::default();
    for id in 0..4u32 {
        assert!(known.learn(id, 1000.0 * f64::from(id + 1), false));
    }
    assert!(!known.learn(9, 9000.0, false));
    assert!(known.learn(8, 500.0, false));
    let ids: Vec<u32> = known.iter().map(|knowing| knowing.id).collect();
    assert_eq!(ids.len(), 4);
    assert!(ids.contains(&8) && !ids.contains(&3), "{ids:?}");
    // Told again with an invitation, it is now invited.
    assert!(known.learn(8, 500.0, true));
    assert!(known.get(8).unwrap().invited);
    assert!(!known.learn(8, 500.0, false));
    assert!(known.get(8).unwrap().invited);
}

/// A public gathering a villager hosts passes by word: from the host to whoever it chats with,
/// and from them on.
#[test]
fn word_of_a_public_gathering_passes_in_chats() {
    let (mut world, mut schedule, [alice, agnes, barnaby, anne]) = hamlet_of_four();
    let id = world.resource_mut::<Gatherings>().unwrap().schedule(
        0,
        RegionId(1),
        alice,
        true,
        (20_000.0, 21_000.0),
        Vec::new(),
    );
    let starts = 20_000.0;
    world
        .get_mut::<KnownGatherings>(alice)
        .unwrap()
        .learn(id, starts, false);
    world
        .resource_mut::<GossipTally>()
        .unwrap()
        .record(alice, agnes);
    run_to(&mut world, &mut schedule, 10.0);
    assert!(known(&world, agnes).contains(&(id, false)));
    assert!(!known(&world, barnaby).iter().any(|(held, _)| *held == id));
    world
        .resource_mut::<GossipTally>()
        .unwrap()
        .record(barnaby, agnes);
    run_to(&mut world, &mut schedule, 20.0);
    assert!(known(&world, barnaby).contains(&(id, false)));
    assert!(!known(&world, anne).iter().any(|(held, _)| *held == id));
}

/// A private one goes by invitation only: the host invites those on its list as it chats with
/// them, nobody else hears of it from the host, and the invited don't pass it on.
#[test]
fn a_private_gathering_goes_by_invitation_only() {
    let (mut world, mut schedule, [alice, agnes, barnaby, anne]) = hamlet_of_four();
    let id = world.resource_mut::<Gatherings>().unwrap().schedule(
        0,
        RegionId(1),
        alice,
        false,
        (20_000.0, 21_000.0),
        vec![barnaby],
    );
    world
        .get_mut::<KnownGatherings>(alice)
        .unwrap()
        .learn(id, 20_000.0, false);
    let chat = |world: &mut World, a: Entity, b: Entity| {
        world.resource_mut::<GossipTally>().unwrap().record(a, b);
    };
    chat(&mut world, alice, agnes);
    run_to(&mut world, &mut schedule, 10.0);
    assert!(!known(&world, agnes).iter().any(|(held, _)| *held == id));
    chat(&mut world, barnaby, alice);
    run_to(&mut world, &mut schedule, 20.0);
    assert!(known(&world, barnaby).contains(&(id, true)));
    chat(&mut world, barnaby, anne);
    run_to(&mut world, &mut schedule, 30.0);
    assert!(!known(&world, anne).iter().any(|(held, _)| *held == id));
}

// Step 3: a villager plans one (Nov 19, "An act it chooses", "Cheerful, needs met, wants
// company", "One a game-week", "Some days ahead", "The host chooses", "Those it likes most, up
// to a number").

use engine_minds::decisions::{Doing, Intent, Outcome, act};
use engine_minds::feelings::Moods;
use engine_minds::gatherings::plan_gatherings;
use engine_minds::places::PlaceFeelings;
use engine_minds::relationships::{Regard, Relationships};
use engine_minds::senses::Census;

const PLANNING_FEELINGS: &str = r#"{
    "drives": [ { "name": "company", "half_life_seconds": 1200 } ],
    "moods": [ { "name": "cheerful", "half_life_seconds": 120 },
               { "name": "private", "half_life_seconds": 180 } ],
    "traits": ["sociable"]
}"#;

/// The act of planning a celebration. Private when the host's want of privacy outweighs its
/// liking for company: `base` −0.3, the private mood +1, the sociable trait −1.
fn planning_affordances(base: f32) -> &'static str {
    Box::leak(
        format!(
            r#"{{ "affordances": [
        {{ "action": "plan_celebration", "offered_by": "villager", "seconds": 10,
          "gathering": {{ "kind": "celebration",
                          "private": {{ "base": -0.3, "moods": {{ "private": 1 }},
                                       "traits": {{ "sociable": -1 }} }} }},
          "appeal": {{ "base": {base}, "moods": {{ "cheerful": 1 }} }} }}
    ] }}"#
        )
        .into_boxed_str(),
    )
}

fn planning_documents(base: f32) -> Documents<'static> {
    let mut documents = documents(world_with_day(), events_with(GATHERINGS));
    documents.feelings = PLANNING_FEELINGS;
    documents.affordances = planning_affordances(base);
    documents
}

#[test]
fn an_act_of_planning_names_its_kind_and_when_it_is_private() {
    let loaded =
        Loaded::parse(&planning_documents(-1.0)).unwrap_or_else(|errors| panic!("{errors:#?}"));
    let plan = &loaded.affordances.all()[0];
    let planning = plan.gathering.as_ref().expect("a gathering section");
    assert_eq!(planning.kind, Some(0));
    assert_eq!(planning.private.base, -0.3);
    assert_eq!(planning.private.moods[1], 1.0);
    assert_eq!(planning.private.traits[0], -1.0);
    // Offered by `decide` alone.
    assert!(!plan.possible(&Default::default()));
    let refused = |documents: Documents<'static>, wanted: &str| {
        let errors: Vec<String> = Loaded::parse(&documents)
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
    let mut parade = planning_documents(-1.0);
    parade.affordances = Box::leak(
        parade
            .affordances
            .replace(r#""kind": "celebration""#, r#""kind": "parade""#)
            .into_boxed_str(),
    );
    refused(
        parade,
        "affordances affordances[0].gathering.kind: no kind of gathering is named `parade`",
    );
    let mut nowhere = planning_documents(-1.0);
    nowhere.events = r#"{ "events": [] }"#;
    refused(
        nowhere,
        "affordances affordances[0].gathering: needs the events document's gatherings section",
    );
}

/// The hamlet for planning, its four villagers by name, and a schedule that ends acts and then
/// sets and keeps gatherings.
fn planning_hamlet(base: f32) -> (World, Schedule, [Entity; 4]) {
    let Built { mut world, minds } = Loaded::parse(&planning_documents(base))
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
    schedule.add(act);
    schedule.add(plan_gatherings.after("act"));
    schedule.add(keep_gatherings.after("plan_gatherings"));
    schedule.build(&mut world).unwrap();
    (world, schedule, people)
}

/// Has `who` finish planning at `now`.
fn plans(world: &mut World, schedule: &mut Schedule, who: Entity, now: f64) {
    let plan = engine_minds::affordances::AffordanceId(0);
    let mut intent = Intent::new(Doing::Acting {
        affordance: plan,
        target: who,
        since: now - 10.0,
    });
    intent.report(Outcome::Done);
    *world.get_mut::<Intent>(who).unwrap() = intent;
    run_to(world, schedule, now);
}

fn liking(world: &mut World, who: Entity, of: Entity, affection: f32) {
    world.get_mut::<Relationships>(who).unwrap().set(
        of,
        Regard {
            trust: 0.5,
            affection,
            fear: 0.0,
        },
    );
}

/// Planning sets a celebration three game-days ahead in its evening, at the place of the kind's
/// the host likes most; private when its want of privacy says so, inviting those it likes most;
/// and the host knows of it.
#[test]
fn a_villager_plans_a_gathering_three_days_ahead_where_it_likes() {
    let (mut world, mut schedule, [alice, agnes, barnaby, anne]) = planning_hamlet(-1.0);
    // Early, before its want of privacy fades: the mood halves in 180 seconds.
    let now = 10.0;
    {
        let at = world
            .resource::<engine_minds::geography::Geography>()
            .unwrap()
            .at(now);
        let feelings = world.get_mut::<PlaceFeelings>(alice).unwrap();
        feelings.set(RegionId(1), 0.1, at);
        feelings.set(RegionId(2), 0.5, at);
    }
    // Wanting privacy, sociable 0.5: −0.3 + 0.96 − 0.5 = 0.16, so private.
    world.get_mut::<Moods>(alice).unwrap().set(1, 1.0);
    liking(&mut world, alice, agnes, 0.6);
    liking(&mut world, alice, barnaby, 0.3);
    liking(&mut world, alice, anne, -0.2);
    plans(&mut world, &mut schedule, alice, now);
    let gatherings = world.resource::<Gatherings>().unwrap();
    let planned: Vec<_> = gatherings
        .planned()
        .iter()
        .filter(|gathering| gathering.host.is_some())
        .collect();
    assert_eq!(planned.len(), 1);
    let planned = planned[0];
    assert_eq!(planned.host, Some(alice));
    assert_eq!(planned.kind, 0);
    assert_eq!(planned.region, RegionId(2));
    let day = Day {
        seconds: 3600.0,
        year_days: 365.0,
        midsummer: 0.6667,
        midwinter: 0.3333,
    };
    assert_eq!(
        (planned.starts, planned.ends),
        part_window(&day, 3, DayPart::Evening)
    );
    assert!(!planned.public);
    // Those it likes, the most liked first; not one it dislikes.
    assert_eq!(planned.invitees, vec![agnes, barnaby]);
    let id = planned.id;
    assert!(world.get::<KnownGatherings>(alice).unwrap().knows(id));
    assert!(!world.get::<KnownGatherings>(agnes).unwrap().knows(id));
    assert_eq!(
        world.get::<Intent>(alice).unwrap().doing(),
        Doing::Undecided
    );
}

#[test]
fn a_host_with_no_want_of_privacy_plans_a_public_one() {
    let (mut world, mut schedule, [alice, agnes, ..]) = planning_hamlet(-1.0);
    world.get_mut::<Moods>(alice).unwrap().set(1, 0.0);
    liking(&mut world, alice, agnes, 0.6);
    plans(&mut world, &mut schedule, alice, 1000.0);
    let gatherings = world.resource::<Gatherings>().unwrap();
    let planned = gatherings
        .planned()
        .iter()
        .find(|gathering| gathering.host == Some(alice))
        .unwrap();
    assert!(planned.public);
    assert!(planned.invitees.is_empty());
}

/// One a game-week: while one a villager set is planned nobody sets another, and after the last
/// gathering ends nobody sets one for seven game-days. The census says whether planning is
/// open, for `decide`.
#[test]
fn villagers_plan_one_a_game_week() {
    let (mut world, mut schedule, [alice, agnes, ..]) = planning_hamlet(-1.0);
    run_to(&mut world, &mut schedule, 10.0);
    assert!(world.resource::<Census>().unwrap().planning_open());
    plans(&mut world, &mut schedule, alice, 1000.0);
    assert!(!world.resource::<Census>().unwrap().planning_open());
    plans(&mut world, &mut schedule, agnes, 1100.0);
    let hosted = |world: &World| {
        world
            .resource::<Gatherings>()
            .unwrap()
            .planned()
            .iter()
            .filter(|gathering| gathering.host.is_some())
            .count()
    };
    assert_eq!(hosted(&world), 1);
    let ends = world
        .resource::<Gatherings>()
        .unwrap()
        .planned()
        .iter()
        .find(|gathering| gathering.host == Some(alice))
        .unwrap()
        .ends;
    // Over, but within the week after the last gathering ended.
    run_to(&mut world, &mut schedule, ends + 1.0);
    assert!(!world.resource::<Census>().unwrap().planning_open());
    let last = world
        .resource::<Gatherings>()
        .unwrap()
        .last_ended()
        .unwrap();
    assert!(last >= ends);
    run_to(&mut world, &mut schedule, last + 7.0 * 3600.0 - 1.0);
    assert!(!world.resource::<Census>().unwrap().planning_open());
    run_to(&mut world, &mut schedule, last + 7.0 * 3600.0 + 1.0);
    let open = world
        .resource::<Gatherings>()
        .unwrap()
        .planning_open(last + 7.0 * 3600.0 + 1.0);
    assert_eq!(world.resource::<Census>().unwrap().planning_open(), open);
}

/// `decide` offers planning, to the planner itself, only while planning is open: with its
/// appeal far above anything else, the hamlet plans one gathering, and only one.
#[test]
fn decide_offers_planning_while_it_is_open() {
    let Built { mut world, .. } = Loaded::parse(&planning_documents(50.0))
        .unwrap_or_else(|errors| panic!("{errors:#?}"))
        .build(FixedEntropy::new(1), &WorldSettings::default())
        .unwrap();
    let mut schedule = Schedule::new();
    add_systems(&mut schedule);
    schedule.build(&mut world).unwrap();
    for step in 1..=240u32 {
        run_to(&mut world, &mut schedule, f64::from(step) / 4.0);
    }
    let hosted = world
        .resource::<Gatherings>()
        .unwrap()
        .planned()
        .iter()
        .filter(|gathering| gathering.host.is_some())
        .count();
    assert_eq!(hosted, 1);
}

// Step 4: going, and being there (Nov 19, "A pull while it runs"; Nov 18, "Cheer, company,
// regard, a memory").

use engine_minds::episodes::Episodes;
use engine_minds::feelings::Drives;
use engine_minds::gatherings::attend_gatherings;
use engine_minds::places::Whereabouts;

const ATTENDING_GATHERINGS: &str = r#""gatherings": {
    "between_days": 7, "ahead_days": 3, "invite": 6,
    "kinds": [
        { "name": "celebration", "part": "evening", "where": ["green", "trade"],
          "remember": "gathered",
          "pull": { "base": 0.2, "moods": { "cheerful": 0.5 }, "traits": { "sociable": 0.4 },
                    "host": 0.6, "invited": 0.3, "memories": 0.5 },
          "there": { "drives": { "company": 0.01 }, "moods": { "cheerful": 0.004 },
                     "affection": 0.001 } }
    ]
}"#;

fn attending_documents(pull_base: &str) -> Documents<'static> {
    let mut documents = documents(
        world_with_day(),
        events_with(Box::leak(
            ATTENDING_GATHERINGS
                .replace(r#""base": 0.2"#, &format!(r#""base": {pull_base}"#))
                .into_boxed_str(),
        )),
    );
    documents.feelings = PLANNING_FEELINGS;
    documents
}

#[test]
fn a_kind_says_how_it_pulls_and_what_being_there_does() {
    let loaded =
        Loaded::parse(&attending_documents("0.2")).unwrap_or_else(|errors| panic!("{errors:#?}"));
    let kind = &loaded.gatherings.kinds()[0];
    assert_eq!(kind.pull.base, 0.2);
    assert_eq!(kind.pull.moods[0], 0.5);
    assert_eq!(kind.pull.traits[0], 0.4);
    assert_eq!(kind.pull.host, 0.6);
    assert_eq!(kind.pull.invited, 0.3);
    assert_eq!(kind.pull.memories, 0.5);
    assert_eq!(kind.there.drives[0], 0.01);
    assert_eq!(kind.there.moods[0], 0.004);
    assert_eq!(kind.there.affection, 0.001);
    // Left out, a kind pulls nobody and does nothing to those there.
    let plain = Loaded::parse(&planning_documents(-1.0)).unwrap();
    assert_eq!(plain.gatherings.kinds()[0].pull.base, 0.0);
    assert_eq!(plain.gatherings.kinds()[0].there.affection, 0.0);
    let mut wrong = attending_documents("0.2");
    wrong.events = Box::leak(
        wrong
            .events
            .replace(r#""host": 0.6"#, r#""hots": 0.6"#)
            .into_boxed_str(),
    );
    let errors = Loaded::parse(&wrong).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|error| error.path == "gatherings.kinds[0].pull.hots"),
        "{errors:#?}"
    );
}

/// The hamlet with a celebration on the green running from 100 to 3,000 seconds, hosted by
/// alice; the schedule keeps it and lands what being there does.
fn celebrating(pull_base: &str) -> (World, Schedule, [Entity; 4], u32) {
    let Built { mut world, minds } = Loaded::parse(&attending_documents(pull_base))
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
    let id = world.resource_mut::<Gatherings>().unwrap().schedule(
        0,
        RegionId(1),
        people[0],
        true,
        (100.0, 3000.0),
        Vec::new(),
    );
    let mut schedule = Schedule::new();
    schedule.add(engine_minds::senses::take_census);
    schedule.add(keep_gatherings.after("take_census"));
    schedule.add(attend_gatherings.after("keep_gatherings"));
    schedule.add(engine_minds::episodes::remember_acts.after("attend_gatherings"));
    schedule.build(&mut world).unwrap();
    (world, schedule, people, id)
}

/// Being there while it runs meets company, raises cheer and warms each one's affection for the
/// others there; those elsewhere, and those there before it starts, take nothing. Each there
/// remembers it, once.
#[test]
fn being_at_a_gathering_cheers_warms_and_is_remembered() {
    let (mut world, mut schedule, [alice, agnes, barnaby, anne], _) = celebrating("0.2");
    // Barnaby lives on the green; alice and agnes come; anne stays at the market.
    for who in [alice, agnes] {
        world.get_mut::<Whereabouts>(who).unwrap().0 = RegionId(1);
    }
    for who in [alice, agnes, barnaby, anne] {
        world.get_mut::<Drives>(who).unwrap().set(0, 0.2);
    }
    let gathered = world
        .resource::<engine_minds::events::EventKinds>()
        .unwrap()
        .kind("gathered")
        .unwrap();
    let remembers = |world: &World, who: Entity| {
        world
            .get::<Episodes>(who)
            .unwrap()
            .as_of(world.resource::<GameTime>().unwrap().seconds)
            .iter()
            .filter(|held| held.what == Some(gathered))
            .count()
    };
    run_to(&mut world, &mut schedule, 50.0);
    run_to(&mut world, &mut schedule, 99.0);
    // Not yet begun: nothing taken.
    assert!(world.get::<Drives>(barnaby).unwrap().get(0) < 0.2 + 1.0e-6);
    for step in 0..=20u32 {
        run_to(&mut world, &mut schedule, 100.0 + 10.0 * f64::from(step));
    }
    for who in [alice, agnes, barnaby] {
        let company = world.get::<Drives>(who).unwrap().get(0);
        // 0.01 a second for 200 seconds fills it, fading a little.
        assert!(company > 0.9, "{company}");
        assert_eq!(remembers(&world, who), 1);
    }
    assert!(world.get::<Drives>(anne).unwrap().get(0) <= 0.2 + 1.0e-6);
    assert_eq!(remembers(&world, anne), 0);
    let affection = |who: Entity, of: Entity| {
        world
            .get::<Relationships>(who)
            .unwrap()
            .toward(of)
            .map_or(0.0, |regard| regard.affection)
    };
    // From nothing, 200 seconds there at 0.001 a second add about 0.2.
    assert!(
        affection(alice, agnes) > 0.15,
        "{}",
        affection(alice, agnes)
    );
    assert!(affection(barnaby, alice) > 0.15);
    assert!(affection(anne, alice) < 0.01);
}

/// A villager that knows of a gathering running elsewhere sets off for it, pulled harder by its
/// cheer, its sociability, its affection for the host, an invitation and memories of gatherings
/// past; one that doesn't know of it doesn't.
#[test]
fn a_running_gathering_pulls_those_who_know_of_it() {
    let (mut world, _, [alice, agnes, barnaby, anne], id) = celebrating("50");
    let mut schedule = Schedule::new();
    add_systems(&mut schedule);
    schedule.build(&mut world).unwrap();
    for who in [agnes, anne] {
        world.get_mut::<Whereabouts>(who).unwrap().0 = RegionId(2);
    }
    world
        .get_mut::<KnownGatherings>(agnes)
        .unwrap()
        .learn(id, 100.0, false);
    for step in 400..=1200u32 {
        run_to(&mut world, &mut schedule, f64::from(step) / 4.0);
    }
    assert_eq!(world.get::<Whereabouts>(agnes).unwrap().0, RegionId(1));
    assert_eq!(world.get::<Whereabouts>(anne).unwrap().0, RegionId(2));
    let _ = (alice, barnaby);
}

/// The pull: the kind's base, plus its weights on the mind's moods and traits, its affection
/// for the host, being invited, and how strong its memories of the kind are; never below 0.
#[test]
fn the_pull_of_a_gathering_adds_its_parts() {
    let loaded = Loaded::parse(&attending_documents("0.2")).unwrap();
    let pull = loaded.gatherings.kinds()[0].pull;
    let mut moods = Moods::default();
    moods.set(0, 0.5);
    let traits = engine_minds::feelings::Traits::default();
    let at = pull.of(Some(&moods), Some(&traits), 0.5, true, 0.4);
    assert!((at - (0.2 + 0.25 + 0.3 + 0.3 + 0.2)).abs() < 1.0e-6, "{at}");
    let mut cold = pull;
    cold.base = -5.0;
    assert_eq!(cold.of(None, None, 0.0, false, 0.0), 0.0);
}

/// The panel lists the gatherings a mind knows of (build 8's demo, Nov 19, "One per kind, plus
/// word": "a panel showing it known"): kind, place and time, and whether it hosts it or was
/// invited; in the long form, the brief one and the JSON. A mind that knows of none has no row.
#[test]
fn the_panel_lists_the_gatherings_a_mind_knows_of() {
    use engine_minds::inspect::inspect;
    let (mut world, _, [alice, agnes, barnaby, _]) = hamlet_of_four();
    let id = world.resource_mut::<Gatherings>().unwrap().schedule(
        0,
        RegionId(1),
        alice,
        false,
        (20_000.0, 21_000.0),
        vec![agnes],
    );
    world
        .get_mut::<KnownGatherings>(alice)
        .unwrap()
        .learn(id, 20_000.0, false);
    world
        .get_mut::<KnownGatherings>(agnes)
        .unwrap()
        .learn(id, 20_000.0, true);
    let host = inspect(&world, alice).unwrap();
    let row = "gatherings: celebration at green, 20000 to 21000 s, hosting";
    assert!(
        host.lines().iter().any(|line| line == row),
        "{:#?}",
        host.lines()
    );
    // In the brief panel, just under what it is doing ("All in the plan view", Nov 30).
    let brief = host.brief();
    let doing = brief
        .iter()
        .position(|line| line.starts_with("doing"))
        .unwrap();
    assert_eq!(
        brief.get(doing + 1).map(String::as_str),
        Some(row),
        "{brief:#?}"
    );
    assert!(
        host.to_json()
            .contains("celebration at green, 20000 to 21000 s, hosting")
    );
    let guest = inspect(&world, agnes).unwrap();
    assert!(
        guest
            .lines()
            .iter()
            .any(|line| line == "gatherings: celebration at green, 20000 to 21000 s, invited"),
        "{:#?}",
        guest.lines()
    );
    let other = inspect(&world, barnaby).unwrap();
    assert!(
        !other
            .lines()
            .iter()
            .any(|line| line.starts_with("gatherings"))
    );
}
