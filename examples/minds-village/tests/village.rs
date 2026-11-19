//! Living Minds Phase 0 step 17: "Fear at the mill", the showcase's village, with no drawing.
//! Each test is one thing the spec says the showcase shows: a wolf attack at the mill frightens
//! those who see it, the fear spreads to others as they gossip, paths bend round the mill, and
//! the fear fades under fast-forward.

use engine_minds::catalogue::Catalogue;
use engine_minds::data::FeelingsSchema;
use engine_minds::episodes::Episodes;
use engine_minds::feelings::Moods;
use engine_minds::pace::Pace;
use engine_minds::places::PlaceFeelings;
use engine_minds::temperament::{Rate, Temperament};
use minds_village::sim::{Figure, Place, STEP_HZ, Village, Villager};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Runs the village for a while of game time, at its present speed.
fn run(village: &mut Village, game_seconds: f64) {
    let steps = game_seconds * f64::from(STEP_HZ) / f64::from(village.speed());
    for _ in 0..steps.round() as u64 {
        village.step();
    }
}

/// How many villagers fear the mill at all.
fn afraid_of_the_mill(village: &Village) -> usize {
    let mill = village.region("mill");
    village
        .villagers()
        .iter()
        .filter(|villager| village.feeling(villager.entity, mill) < -0.05)
        .count()
}

/// How many villagers fear the mill as the showcase's status line counts it since Nov 14: a
/// feeling of -0.25 or worse. A quarrel seen at the mill sours it by 0.1, which is not fear.
fn fearing_the_mill(village: &Village) -> usize {
    let mill = village.region("mill");
    village
        .villagers()
        .iter()
        .filter(|villager| village.feeling(villager.entity, mill) <= -0.25)
        .count()
}

/// The village a few game minutes in, with everyone about their day.
fn settled() -> Village {
    let mut village = Village::new(1);
    run(&mut village, 240.0);
    village
}

// --- the village ---

#[test]
fn the_village_is_fifty_named_villagers_in_thirteen_regions() {
    let village = Village::new(1);
    assert_eq!(village.villagers().len(), 50);
    // Nine, and since Nov 16 the four insides: the taproom, the kitchen, the hall, the workshop.
    assert_eq!(village.regions().len(), 13);
    assert_eq!(village.villagers()[0].name, "alice");
    for name in ["market", "mill", "farm", "green", "ford", "wood"] {
        assert!(
            village.regions().iter().any(|region| region == name),
            "{name}"
        );
    }
    // Everyone starts at home, and knows the mill.
    let alice = &village.villagers()[0];
    assert_eq!(village.place(alice.entity).region, village.region("farm"));
    assert_eq!(village.feeling(alice.entity, village.region("mill")), 0.0);
}

/// The showcase shows every mind, so none may be asleep off in a far tier.
#[test]
fn every_villager_is_awake() {
    let mut village = Village::new(1);
    run(&mut village, 5.0);
    let summary = village.summary();
    assert_eq!(summary.near, 50, "{summary:?}");
    assert_eq!(summary.asleep, 0, "{summary:?}");
}

/// Farm folk eat at the market and market folk work at the farm, and the short way between
/// them is through the mill.
#[test]
fn villagers_go_about_their_day_through_the_mill() {
    let mut village = settled();
    // Housemates talk at home a good deal since routines build 3 (Nov 18), so wait, at most a
    // game minute, for the first to set off.
    until_someone_walks(&mut village);
    let summary = village.summary();
    assert!(summary.acting > 0 && summary.going > 0, "{summary:?}");
    assert!(
        village.arrivals(village.region("mill")) >= 10,
        "{}",
        village.arrivals(village.region("mill"))
    );
    assert!(village.arrivals(village.region("market")) >= 10);
    assert_eq!(
        afraid_of_the_mill(&village),
        0,
        "nothing has happened there yet"
    );
}

/// Steps until someone is on its way and walking a link, at most a game minute (seed 1: 6 game
/// seconds after the village has settled).
fn until_someone_walks(village: &mut Village) {
    for _ in 0..60 * STEP_HZ {
        let walking = village
            .villagers()
            .iter()
            .any(|villager| village.place(villager.entity).toward.is_some());
        if village.summary().going > 0 && walking {
            return;
        }
        village.step();
    }
    panic!("nobody set off in a game minute");
}

/// A walker is shown part of the way along its link.
#[test]
fn a_walker_is_part_of_the_way_along() {
    let mut village = settled();
    until_someone_walks(&mut village);
    let walking: Vec<Place> = village
        .villagers()
        .iter()
        .map(|villager| village.place(villager.entity))
        .filter(|place| place.toward.is_some())
        .collect();
    assert!(!walking.is_empty());
    for place in &walking {
        let (next, progress) = place.toward.unwrap();
        assert_ne!(next, place.region);
        assert!((0.0..=1.0).contains(&progress), "{progress}");
    }
}

// --- the wolf attack ---

/// Those at the mill when the wolf comes fear it at once. Those elsewhere have heard nothing.
#[test]
fn a_wolf_attack_frightens_those_at_the_mill() {
    let mut village = settled();
    let mill = village.region("mill");
    let there: Vec<_> = village
        .villagers()
        .iter()
        .filter(|villager| village.place(villager.entity).region == mill)
        .map(|villager| villager.entity)
        .collect();
    assert!(!there.is_empty(), "someone is at the mill");
    // How afraid each was before the wolf: since Nov 18 a few of seed 1's witnesses already
    // felt a little fear (Winifred the most, 0.01), and fear makes a fright land harder.
    let afraid_before: Vec<f32> = there
        .iter()
        .map(|&witness| village.world().get::<Moods>(witness).unwrap().get(0))
        .collect();
    village.wolf_attack();
    village.step();

    // The attack lowers the feeling about the mill by 0.9, times what each witness's own
    // personality trait does to fright (a fearless villager takes half of it, a fearful one all
    // there is to take), times what its moods do (the owner's choice, Nov 13): the afraid take
    // more, and the cheerful take less. The wolf leaves cheer as it was, so it is read after the
    // step; fear is read from before it.
    let schema = village.world().resource::<FeelingsSchema>().unwrap();
    let cheerful = schema.mood("cheerful").unwrap();
    assert_eq!(schema.mood("afraid"), Some(0));
    assert_eq!(cheerful, 1);
    let mut dulled = 0;
    for (&witness, &afraid) in there.iter().zip(&afraid_before) {
        let fright = village
            .world()
            .get::<Temperament>(witness)
            .unwrap()
            .get(Rate::Fright);
        let cheer = village.world().get::<Moods>(witness).unwrap().get(cheerful);
        let cheer_alone = schema.event_scale(&[0.0, cheer], true);
        assert!(
            (cheer_alone - (1.0 - 0.5 * cheer)).abs() < 1e-6,
            "{cheer_alone}"
        );
        if cheer_alone < 0.95 {
            dulled += 1;
        }
        let mood = schema.event_scale(&[afraid, cheer], true);
        let expected = (-0.9 * fright * mood).max(-1.0);
        assert!(
            (village.feeling(witness, mill) - expected).abs() < 0.001,
            "{} against {expected}",
            village.feeling(witness, mill)
        );
    }
    assert!(dulled > 0, "nobody at the mill was cheerful");
    assert_eq!(
        afraid_of_the_mill(&village),
        there.len(),
        "only those who saw it"
    );
    assert_eq!(village.attacks(), 1);
}

/// Over the next game minutes the fear reaches villagers who were nowhere near, as those who saw
/// it talk.
#[test]
fn fear_of_the_mill_spreads_by_gossip() {
    let mut village = settled();
    village.wolf_attack();
    village.step();
    let witnesses = afraid_of_the_mill(&village);
    // Ten game minutes: villagers talk mostly with their housemates since routines build 3
    // (Nov 18), so the news goes round slower than in the five this first allowed.
    run(&mut village, 600.0);
    let afraid = afraid_of_the_mill(&village);
    assert!(
        afraid >= witnesses + 8,
        "{afraid} afraid, of whom {witnesses} saw it"
    );
    assert!(village.summary().chats > 0);
    // The village's mean feeling about the mill, which the heatmap shows, is fear.
    // Gossip blends feelings, so fear thins as it spreads: all fifty mildly afraid, where seven
    // were terrified.
    assert!(village.village_feeling(village.region("mill")).unwrap() < -0.05);
}

/// Before the attack the short way between farm and market is through the mill. After it, the
/// frightened go round by the ford.
#[test]
fn paths_bend_round_the_mill() {
    let mut village = settled();
    let (mill, ford) = (village.region("mill"), village.region("ford"));
    let (mill_before, ford_before) = (village.arrivals(mill), village.arrivals(ford));
    // Windows of sixteen game minutes: with the slower needs of routines build 2 (Nov 18)
    // villagers make fewer trips than in the four minutes this first watched.
    run(&mut village, 960.0);
    let through_mill = village.arrivals(mill) - mill_before;
    let by_ford = village.arrivals(ford) - ford_before;
    assert!(
        through_mill > 4 * by_ford.max(1),
        "{through_mill} by the mill, {by_ford} by the ford"
    );

    village.wolf_attack();
    // Give the news a few minutes to get about.
    run(&mut village, 240.0);
    let (mill_before, ford_before) = (village.arrivals(mill), village.arrivals(ford));
    run(&mut village, 960.0);
    let through_mill_after = village.arrivals(mill) - mill_before;
    let by_ford_after = village.arrivals(ford) - ford_before;
    assert!(
        through_mill_after * 2 < through_mill,
        "{through_mill_after} by the mill after, {through_mill} before"
    );
    assert!(
        by_ford_after > by_ford + 5,
        "{by_ford_after} by the ford after, {by_ford} before"
    );
}

/// Fast-forward eight game hours and the fear has faded.
#[test]
fn the_fear_fades_under_fast_forward() {
    let mut village = settled();
    village.wolf_attack();
    run(&mut village, 300.0);
    let mill = village.region("mill");
    let at_its_height = village.village_feeling(mill).unwrap();
    assert!(at_its_height < -0.05, "{at_its_height}");

    village.set_speed(120);
    assert_eq!(village.speed(), 120);
    let steps_before = village.steps();
    run(&mut village, 8.0 * 3600.0);
    // Eight game hours in four real minutes of steps.
    assert_eq!(
        village.steps() - steps_before,
        8 * 3600 * u64::from(STEP_HZ) / 120
    );
    // The wolf's fear is gone: nobody fears the mill. The village's mean feeling about it is
    // not at nothing, as it was before villagers did things to each other: they quarrel there,
    // and a quarrel seen sours a place a little. Measured since routines build 3 (Nov 18):
    // 0.03 eight hours on, against 0.27 at the wolf's height, so under a third of it; four hours
    // on a quarrel there had it at 0.15.
    let faded = village.village_feeling(mill).map_or(0.0, f32::abs);
    assert!(
        faded < at_its_height.abs() / 3.0,
        "{faded} four hours on, {at_its_height} at its height"
    );
    assert_eq!(fearing_the_mill(&village), 0);
}

// --- repeatable ---

/// The demo's stills are the same actions at fixed steps, so the same seed has to give the same
/// village each time.
#[test]
fn the_same_seed_and_the_same_actions_give_the_same_village() {
    let play = || {
        let mut village = Village::new(7);
        run(&mut village, 60.0);
        village.wolf_attack();
        run(&mut village, 120.0);
        let places: Vec<Place> = village
            .villagers()
            .iter()
            .map(|villager| village.place(villager.entity))
            .collect();
        (village.summary(), places)
    };
    assert_eq!(play(), play());
}

#[test]
fn a_different_seed_gives_a_different_village() {
    let chats = |seed: u64| {
        let mut village = Village::new(seed);
        run(&mut village, 240.0);
        (
            village.summary().chats,
            village.arrivals(village.region("market")),
        )
    };
    assert_ne!(chats(1), chats(2));
}

// --- each villager's pace (`DECISIONS.md`, "Living Minds showcase, its art and its pace") ---

fn named<'a>(village: &'a Village, name: &str) -> &'a Villager {
    village
        .villagers()
        .iter()
        .find(|villager| villager.name == name)
        .unwrap_or_else(|| panic!("no villager called {name}"))
}

/// The people document says which figure each villager is: six elders, eight children, and the
/// rest women and men.
#[test]
fn every_villager_is_a_man_a_woman_a_child_or_an_elder() {
    let village = Village::new(1);
    let count = |figure: Figure| {
        village
            .villagers()
            .iter()
            .filter(|villager| villager.figure == figure)
            .count()
    };
    assert_eq!(count(Figure::Elder), 6);
    assert_eq!(count(Figure::Child), 8);
    assert_eq!(count(Figure::Woman), 20);
    assert_eq!(count(Figure::Man), 16);
    assert_eq!(named(&village, "alice").figure, Figure::Elder);
    assert_eq!(named(&village, "kit").figure, Figure::Child);
}

/// The elders and the children start with a pace of their own, from the people document: an
/// elder's moods, fears of places and memories fade at half pace, a child's at double. Women and
/// men have none, and fade at the documents' rates.
#[test]
fn elders_and_children_start_with_a_pace_of_their_own() {
    let village = Village::new(1);
    for villager in village.villagers() {
        let pace = village.pace(villager.entity);
        let expected = match villager.figure {
            Figure::Elder => Pace::new(1.0, 0.5, 0.5, 0.5),
            Figure::Child => Pace::new(1.0, 2.0, 2.0, 2.0),
            Figure::Woman | Figure::Man => Pace::STEADY,
        };
        assert_eq!(pace, expected, "{}", villager.name);
        // The parts that keep their own multiplier have it too, times what the villager's
        // personality trait does to the same rate.
        let temperament = village.world().get::<Temperament>(villager.entity).unwrap();
        let places = village
            .world()
            .get::<PlaceFeelings>(villager.entity)
            .unwrap();
        let of_places = expected.places() * temperament.get(Rate::PlacesFade);
        assert!(
            (places.pace() - of_places).abs() < 1.0e-6,
            "{}",
            villager.name
        );
        let episodes = village.world().get::<Episodes>(villager.entity).unwrap();
        let of_memories = expected.memories() * temperament.get(Rate::MemoriesFade);
        assert!(
            (episodes.pace() - of_memories).abs() < 1.0e-6,
            "{}",
            villager.name
        );
        assert!(!village.is_ill(villager.entity));
    }
}

/// A villager who falls ill fades at half its own pace, in everything, and gets its own pace
/// back when it recovers.
#[test]
fn a_villager_who_falls_ill_fades_at_half_its_pace_until_it_recovers() {
    let mut village = settled();
    let (anne, alice) = (
        named(&village, "anne").entity,
        named(&village, "alice").entity,
    );
    village.set_ill(anne, true);
    village.set_ill(alice, true);
    assert!(village.is_ill(anne) && village.is_ill(alice));
    assert_eq!(village.pace(anne), Pace::new(0.5, 0.5, 0.5, 0.5));
    assert_eq!(
        village.pace(alice),
        Pace::new(0.5, 0.25, 0.25, 0.25),
        "an elder's"
    );
    // Falling ill twice is falling ill once.
    village.set_ill(anne, true);
    assert_eq!(village.pace(anne), Pace::new(0.5, 0.5, 0.5, 0.5));

    village.set_ill(anne, false);
    village.set_ill(alice, false);
    assert!(!village.is_ill(anne));
    assert_eq!(village.pace(anne), Pace::STEADY);
    assert_eq!(village.pace(alice), Pace::new(1.0, 0.5, 0.5, 0.5));
}

/// What an ill villager had already got over stays got over: falling ill changes only the time
/// after.
#[test]
fn falling_ill_keeps_what_had_already_faded() {
    let mut village = settled();
    village.wolf_attack();
    run(&mut village, 6.0);
    let mill = village.region("mill");
    let witness = village
        .villagers()
        .iter()
        .find(|villager| village.feeling(villager.entity, mill) < -0.5)
        .expect("somebody saw the wolf")
        .entity;
    let before = village.feeling(witness, mill);
    village.set_ill(witness, true);
    let after = village.feeling(witness, mill);
    assert!((before - after).abs() < 0.001, "{before} became {after}");
}

// --- each villager's personality trait (`DECISIONS.md`, "Living Minds, a personality trait
// for each NPC") ---

/// Every villager is given a trait from the engine's catalogue when the village is made: fifty
/// villagers, fifty different traits, none from the groups that are switched off.
#[test]
fn every_villager_has_a_trait_of_its_own() {
    let village = Village::new(1);
    let catalogue = village.world().resource::<Catalogue>().unwrap();
    let mut names = Vec::new();
    for villager in village.villagers() {
        let temperament = village
            .world()
            .get::<Temperament>(villager.entity)
            .unwrap_or_else(|| panic!("{} has no temperament", villager.name));
        let held = catalogue.get(temperament.which()).unwrap();
        assert!(
            held.group() != "insult" && held.group() != "sexual",
            "{} is {}",
            villager.name,
            held.name()
        );
        assert_eq!(village.trait_of(villager.entity), Some(held.name()));
        names.push(held.name().to_owned());
    }
    names.sort();
    names.dedup();
    assert_eq!(names.len(), 50, "no two villagers share a trait");
}

/// The traits are drawn from each villager's own stream, so the same seed gives the same
/// villagers and another seed gives others.
#[test]
fn the_same_seed_gives_the_same_traits() {
    let traits = |seed: u64| {
        let village = Village::new(seed);
        village
            .villagers()
            .iter()
            .map(|villager| village.trait_of(villager.entity).unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(traits(1), traits(1));
    assert_ne!(traits(1), traits(2));
}

/// A villager's trait and its pace multiply: an elder's place feelings fade at half pace times
/// whatever its trait does to that rate.
#[test]
fn a_villagers_trait_and_its_pace_multiply() {
    let village = Village::new(1);
    for villager in village.villagers() {
        let temperament = village.world().get::<Temperament>(villager.entity).unwrap();
        let pace = village.pace(villager.entity);
        let places = village
            .world()
            .get::<PlaceFeelings>(villager.entity)
            .unwrap();
        let expected = pace.places() * temperament.get(Rate::PlacesFade);
        assert!(
            (places.pace() - expected).abs() < 1.0e-6,
            "{}: {} against {expected}",
            villager.name,
            places.pace()
        );
    }
}

// --- the village on its map (the walkable village, map build 8) ---

/// On its maps the village stands everyone somewhere and walks a step; how long that takes is
/// printed, to keep an eye on it.
#[test]
fn the_village_on_its_maps_stands_everyone_and_steps() {
    use engine_minds::player::PlayerControl;
    use engine_minds::standing::Standing;
    let started = std::time::Instant::now();
    let mut village = Village::on_maps(1);
    let built = started.elapsed();
    for villager in village.villagers() {
        assert!(
            village.world().get::<Standing>(villager.entity).is_some(),
            "{}",
            villager.name
        );
    }
    let started = std::time::Instant::now();
    for _ in 0..60 {
        village.step();
    }
    eprintln!(
        "TIMING built in {built:?}, 60 steps in {:?}",
        started.elapsed()
    );
    // The plan village has no map and no walking player.
    let plan = Village::new(1);
    let players = plan
        .villagers()
        .iter()
        .filter(|villager| plan.world().get::<PlayerControl>(villager.entity).is_some())
        .count();
    assert_eq!(players, 0);
}

/// Routines build 2, slower needs (`DECISIONS.md`, Nov 15, "Take these to start", and Nov 18,
/// "routines build 2"): every need fades 8 times slower than Phase 0's, in the plan's village and
/// on the maps alike, warmth too; and eating takes 60 game seconds, resting 120, working 450,
/// talking 30, and warming up at a hearth 60.
#[test]
fn the_needs_are_slower_and_the_acts_longer() {
    use engine_minds::affordances::Affordances;
    for (village, on_maps) in [(Village::new(1), false), (Village::on_maps(1), true)] {
        let schema = village.world().resource::<FeelingsSchema>().unwrap();
        let mut wanted = vec![
            ("fed", 1440.0),
            ("rested", 1920.0),
            ("busy", 1600.0),
            ("company", 1200.0),
        ];
        if on_maps {
            wanted.push(("warmth", 2400.0));
        }
        for (name, half_life) in wanted {
            let drive = schema
                .drives()
                .iter()
                .find(|drive| drive.name == name)
                .unwrap_or_else(|| panic!("{name}"));
            let measured = std::f64::consts::LN_2 / drive.rate_per_second;
            assert!(
                (measured - half_life).abs() < 1.0e-6,
                "{name} on maps {on_maps}: half-life {measured}, wanted {half_life}"
            );
        }
        let affordances = village.world().resource::<Affordances>().unwrap();
        let mut lengths = vec![
            ("eat", 60.0),
            ("rest", 120.0),
            ("work", 450.0),
            ("talk", 30.0),
        ];
        if on_maps {
            lengths.push(("warm_up", 60.0));
        }
        for (action, seconds) in lengths {
            let found: Vec<f64> = affordances
                .all()
                .iter()
                .filter(|a| a.action == action)
                .map(|a| a.seconds)
                .collect();
            assert!(!found.is_empty(), "{action}");
            assert!(
                found.iter().all(|&s| s == seconds),
                "{action} on maps {on_maps}: {found:?}, wanted {seconds}"
            );
        }
    }
}

/// Routines build 3 (`DECISIONS.md`, Nov 18, "Families, a few homeless"): in the plan's village
/// and on the maps alike, fifteen houses stand in their regions, 46 villagers live in them, two
/// to four to a house, and four have no home; housemates begin fond of each other.
#[test]
fn the_village_lives_in_its_fifteen_houses() {
    use engine_minds::homes::Home;
    use engine_minds::relationships::Relationships;
    for village in [Village::new(1), Village::on_maps(1)] {
        let world = village.world();
        let mut households: std::collections::BTreeMap<u32, Vec<String>> = Default::default();
        let mut homeless = Vec::new();
        for villager in village.villagers() {
            match world.get::<Home>(villager.entity) {
                Some(Home(Some(house))) => households
                    .entry(house.index())
                    .or_default()
                    .push(villager.name.clone()),
                Some(Home(None)) => homeless.push(villager.name.clone()),
                None => panic!("{} has no start state saying where it lives", villager.name),
            }
        }
        assert_eq!(households.len(), 15, "{households:?}");
        assert!(
            households
                .values()
                .all(|names| (2..=4).contains(&names.len())),
            "{households:?}"
        );
        homeless.sort();
        assert_eq!(homeless, ["giles", "grace", "ralph", "walter"]);
        // Housemates are fond of each other.
        let entity = |name: &str| {
            village
                .villagers()
                .iter()
                .find(|v| v.name == name)
                .unwrap()
                .entity
        };
        for (of, toward) in [("hugh", "agnes"), ("daniel", "edith"), ("peter", "rose")] {
            let regard = world
                .get::<Relationships>(entity(of))
                .unwrap()
                .toward(entity(toward))
                .unwrap_or_else(|| panic!("{of} toward {toward}"));
            assert!(
                regard.trust >= 0.5 && regard.affection >= 0.5,
                "{of} toward {toward}: {regard:?}"
            );
        }
    }
}

/// Routines build 4 (`DECISIONS.md`, Nov 18): in the plan's village and on the maps alike, the
/// first night (dark falls at 30 game minutes) puts most of the village to sleep, each sleeper at
/// its own house, the homeless by themselves at their usual place, or, too tired to get there,
/// where it stood.
#[test]
fn the_village_sleeps_at_home_on_its_first_night() {
    use engine_minds::decisions::{Doing, Intent};
    use engine_minds::homes::Home;
    use engine_minds::sleep::Sleep;
    for (label, mut village) in [("plan", Village::new(1)), ("map", Village::on_maps(1))] {
        village.set_speed(8);
        run(&mut village, 3000.0);
        let world = village.world();
        let mut asleep = 0;
        for villager in village.villagers() {
            let sleep = world.get::<Sleep>(villager.entity).unwrap();
            if !sleep.asleep() {
                continue;
            }
            asleep += 1;
            let Doing::Acting { target, .. } =
                world.get::<Intent>(villager.entity).unwrap().doing()
            else {
                panic!("{label}: {} asleep doing nothing", villager.name);
            };
            let bed = match world.get::<Home>(villager.entity).unwrap().0 {
                _ if sleep.dropped() => villager.entity,
                Some(house) => house,
                None => villager.entity,
            };
            assert_eq!(target, bed, "{label}: {}", villager.name);
        }
        assert!(asleep >= 25, "{label}: {asleep} of 50 asleep");
    }
}

/// A bug found Nov 18 (routines build 4): on the maps a household walking up beside one cell of
/// a small house's floor ran out of free cells, so the later ones' walks failed and they chose
/// sleep again every step, never getting to bed. A sleeper is hidden in its house and takes no
/// room, so nobody is ever stuck at a bed: in a sleep act at a house, with no way left to walk,
/// and not asleep, for more than three game seconds (a mind a long way from the player is
/// visited once a game second, so it may wait that long to be put to sleep).
#[test]
fn nobody_is_stuck_short_of_its_bed() {
    use engine_minds::decisions::{Doing, Intent};
    use engine_minds::sleep::Sleep;
    use engine_minds::walking::Walking;
    let mut village = Village::on_maps(1);
    village.set_speed(8);
    let sleep_act = village
        .world()
        .resource::<engine_minds::affordances::Affordances>()
        .unwrap()
        .sleep_act()
        .unwrap();
    let mut stuck = vec![0u32; village.villagers().len()];
    let steps = (3600.0 * f64::from(STEP_HZ) / 8.0) as u32;
    for _ in 0..steps {
        village.step();
        let world = village.world();
        for (index, villager) in village.villagers().iter().enumerate() {
            let in_bed = matches!(
                world.get::<Intent>(villager.entity).unwrap().doing(),
                Doing::Acting { affordance, target, .. }
                    if affordance == sleep_act && target != villager.entity
            );
            let still = world
                .get::<Walking>(villager.entity)
                .unwrap()
                .way()
                .is_empty();
            let asleep = world.get::<Sleep>(villager.entity).unwrap().asleep();
            stuck[index] = if in_bed && still && !asleep {
                stuck[index] + 1
            } else {
                0
            };
            // Steps of 8 / STEP_HZ game seconds each.
            let seconds = f64::from(stuck[index]) * 8.0 / f64::from(STEP_HZ);
            assert!(
                seconds <= 3.0,
                "{} is stuck short of its bed",
                villager.name
            );
        }
    }
}

/// A bug found Nov 18: on the maps nobody ate or rested. The stalls stand inside the bakery and
/// the grocer, out of sight, and a villager chose only among what it saw; since then it knows
/// where the things it knows of stand in its own region ("It knows where things are"). And the
/// resting hearths and the forge stood inside buildings that are solid on the village map; since
/// then they stand in their insides ("In their insides"). So over the first game hour on the
/// maps villagers eat, rest, and work at the forge: acts carried through to their end, a walk
/// that fails counting for nothing.
#[test]
fn on_the_maps_villagers_eat_rest_and_work_at_the_forge() {
    use engine_ecs::entity::Entity;
    use engine_minds::affordances::{AffordanceId, Affordances};
    use engine_minds::decisions::{Doing, Intent};
    use engine_minds::known::{EntityNumbers, WorldNumber};
    let mut village = Village::on_maps(1);
    village.set_speed(8);
    // What each villager is doing: the act, with what, and when it began, as last seen.
    let mut was: Vec<Option<(AffordanceId, Entity, f64)>> = vec![None; village.villagers().len()];
    let (mut meals, mut rests, mut at_the_forge) = (0, 0, 0);
    for _ in 0..(3600.0 * f64::from(STEP_HZ) / 8.0) as u32 {
        village.step();
        let now = village.seconds();
        let world = village.world();
        let affordances = world.resource::<Affordances>().unwrap();
        let numbers = world.resource::<EntityNumbers>().unwrap();
        for (index, villager) in village.villagers().iter().enumerate() {
            let doing = match world.get::<Intent>(villager.entity).unwrap().doing() {
                Doing::Acting {
                    affordance,
                    target,
                    since,
                } => Some((affordance, target, since)),
                _ => None,
            };
            // An act given up for another, or ended, after its whole time: done.
            if let Some((act, target, since)) = was[index]
                && doing.map(|(next, _, _)| next) != Some(act)
            {
                let done = affordances.get(act).unwrap();
                if now - since >= done.seconds - 0.5 {
                    let with = world
                        .get::<WorldNumber>(target)
                        .and_then(|number| numbers.name(number.0));
                    match (done.action.as_str(), with) {
                        ("eat", _) => meals += 1,
                        ("rest", _) => rests += 1,
                        ("work", Some("smithy_forge")) => at_the_forge += 1,
                        _ => {}
                    }
                }
            }
            was[index] = doing;
        }
    }
    assert!(
        meals >= 20 && rests >= 20 && at_the_forge >= 1,
        "in the first game hour: {meals} meals, {rests} rests, {at_the_forge} spells at the forge"
    );
}

/// Routines build 5 (`DECISIONS.md`, Nov 18, "Elders early, children early"): each villager's
/// sleep leans as its trait has it, and the elders and the children an hour (150 game seconds of
/// a 3,600-second day) earlier besides, as the people document says; in both villages.
#[test]
fn elders_and_children_lean_an_hour_early() {
    use engine_minds::catalogue::Catalogue;
    use engine_minds::sleep::Sleep;
    use engine_minds::temperament::{Rate, Temperament};
    for village in [Village::new(1), Village::on_maps(1)] {
        let world = village.world();
        let catalogue = world.resource::<Catalogue>().unwrap();
        for villager in village.villagers() {
            let lateness = world
                .get::<Temperament>(villager.entity)
                .map_or(1.0, |held| {
                    catalogue
                        .get(held.which())
                        .unwrap()
                        .temper()
                        .get(Rate::Lateness)
                });
            let by_trait = Sleep::new(0.0, None)
                .tempered(1.0, 1.0, lateness, 3600.0)
                .lean_seconds();
            let by_age = match villager.figure {
                Figure::Elder | Figure::Child => -150.0,
                _ => 0.0,
            };
            let lean = world.get::<Sleep>(villager.entity).unwrap().lean_seconds();
            assert!(
                (lean - (by_trait + by_age)).abs() < 1.0e-6,
                "{}: {lean}, by trait {by_trait}",
                villager.name
            );
        }
    }
}

/// Who is asleep in a village, by their place in its list.
fn asleep_now(village: &Village) -> Vec<usize> {
    village
        .villagers()
        .iter()
        .enumerate()
        .filter(|(_, villager)| village.sleeping(villager.entity).is_some())
        .map(|(at, _)| at)
        .collect()
}

/// Routines build 5, waking (`DECISIONS.md`, Nov 15, "Loud things wake those who hear them"): in
/// the plan's village an event that wakes wakes the sleepers of its region, and only them. The
/// wolf at the mill in the first night: those asleep at the mill wake within a game second;
/// those asleep elsewhere sleep on.
#[test]
fn the_wolf_wakes_those_asleep_at_the_mill() {
    let mut village = Village::new(1);
    village.set_speed(8);
    run(&mut village, 2700.0);
    let mill = village.region("mill");
    let before = asleep_now(&village);
    let at_the_mill: Vec<usize> = before
        .iter()
        .copied()
        .filter(|&at| village.place(village.villagers()[at].entity).region == mill)
        .collect();
    assert!(!at_the_mill.is_empty(), "nobody asleep at the mill");
    village.wolf_attack();
    run(&mut village, 1.0);
    let after = asleep_now(&village);
    for at in &before {
        let name = &village.villagers()[*at].name;
        if at_the_mill.contains(at) {
            assert!(
                !after.contains(at),
                "{name} slept through the wolf at the mill"
            );
        } else {
            assert!(after.contains(at), "{name} woke far from the mill");
        }
    }
}

/// On the maps a sleeper within hearing of a loud thing wakes (20 tiles in the open, 12 through
// walls), and one beyond it sleeps on: the wolf's attack in the first night, the wolf set down beside
/// a sleeper.
#[test]
fn on_the_maps_the_wolf_wakes_those_within_hearing() {
    use engine_minds::standing::Standing;
    let mut village = Village::on_maps(1);
    village.set_speed(8);
    run(&mut village, 2700.0);
    let before = asleep_now(&village);
    // The wolf stands beside the first sleeper, so someone is surely within hearing.
    let beside = *village
        .world()
        .get::<Standing>(village.villagers()[before[0]].entity)
        .unwrap();
    let wolf_entity = {
        let world = village.world();
        let number = world
            .resource::<engine_minds::known::EntityNumbers>()
            .unwrap()
            .named("wolf")
            .unwrap();
        world
            .resource::<engine_minds::senses::Census>()
            .unwrap()
            .entity_of(number)
            .unwrap()
    };
    *village
        .world_mut()
        .get_mut::<Standing>(wolf_entity)
        .unwrap() = beside;
    // Sent with its spot, where the wolf stands, as a chance event is: the showcase's own button
    // sends the attack with none, and then nobody hears it.
    let (kind, mill) = (
        village
            .world()
            .resource::<engine_minds::events::EventKinds>()
            .unwrap()
            .kind("wolf_attack")
            .unwrap(),
        village.region("mill"),
    );
    let wolf_number = village
        .world()
        .resource::<engine_minds::known::EntityNumbers>()
        .unwrap()
        .named("wolf")
        .unwrap();
    village.world_mut().send_message(
        engine_minds::events::Happened::of_kind(kind, mill)
            .about(wolf_number)
            .at_spot_on(beside.map(), beside.at()),
    );
    run(&mut village, 1.0);
    // It happens where the wolf stands (Nov 15, "Where its subject stands").
    let wolf = {
        let world = village.world();
        let number = world
            .resource::<engine_minds::known::EntityNumbers>()
            .unwrap()
            .named("wolf")
            .unwrap();
        let census = world.resource::<engine_minds::senses::Census>().unwrap();
        *world
            .get::<Standing>(census.entity_of(number).unwrap())
            .unwrap()
    };
    let after = asleep_now(&village);
    let (mut woke, mut slept_on) = (0, 0);
    for at in &before {
        let villager = &village.villagers()[*at];
        let stands = *village.world().get::<Standing>(villager.entity).unwrap();
        let far = if stands.map() == wolf.map() {
            let (across, down) = (stands.at().0 - wolf.at().0, stands.at().1 - wolf.at().1);
            (across * across + down * down).sqrt()
        } else {
            f32::INFINITY
        };
        if far <= 12.0 {
            assert!(
                !after.contains(at),
                "{} slept through it {far} tiles away",
                villager.name
            );
            woke += 1;
        }
        if far > 20.0 {
            assert!(
                after.contains(at),
                "{} woke {far} tiles away",
                villager.name
            );
            slept_on += 1;
        }
    }
    assert!(
        woke >= 1 && slept_on >= 1,
        "{woke} woke near it, {slept_on} slept on far off"
    );
}

/// A bug found Nov 18: a thing spread over a place's open ground could land on the cell by a door
/// between maps and block it for good (the almshouse's resting hearth stood in the hall's
/// doorway, so nobody could leave the hall). No thing starts on a door's cell, either side.
#[test]
fn no_thing_stands_in_a_doorway() {
    use engine_minds::senses::Census;
    use engine_minds::standing::Standing;
    let mut village = Village::on_maps(1);
    village.step();
    let world = village.world();
    let census = world.resource::<Census>().unwrap();
    let doorways: Vec<(u8, (u32, u32))> = census
        .links()
        .iter()
        .flat_map(|link| [link.outside, link.inside])
        .collect();
    let minds: Vec<_> = village
        .villagers()
        .iter()
        .map(|villager| villager.entity)
        .collect();
    for present in census.all() {
        if minds.contains(&present.entity) || present.entity == village.player() {
            continue;
        }
        let Some(stands) = world.get::<Standing>(present.entity) else {
            continue;
        };
        let cell = (stands.at().0 as u32, stands.at().1 as u32);
        assert!(
            !doorways.contains(&(stands.map(), cell)),
            "{:?} stands in a doorway at {cell:?} on map {}",
            present.number,
            stands.map()
        );
    }
}

/// Doorways are never blocked (`DECISIONS.md`, Nov 18, "Never blocked"): with a villager standing
/// on the inn's step, the traveller still walks onto it.
#[test]
fn a_villager_in_a_doorway_blocks_nobody() {
    use engine_minds::standing::Standing;
    use minds_village::map_script::{INN_STEP, keys};
    use minds_village::show::Showcase;
    let mut showcase = Showcase::on_maps(1);
    let mut keys = keys();
    showcase.step(&keys.take_step());
    let margery = showcase
        .village()
        .villagers()
        .iter()
        .find(|villager| villager.name == "margery")
        .unwrap()
        .entity;
    let on_the_step = (INN_STEP.0 as f32 + 0.5, INN_STEP.1 as f32 + 0.5);
    // She stands there throughout, put back each step, and is counted there before the traveller
    // sets off.
    let hold = |showcase: &mut Showcase| {
        showcase
            .village_mut()
            .world_mut()
            .get_mut::<Standing>(margery)
            .unwrap()
            .stand(on_the_step);
    };
    hold(&mut showcase);
    showcase.step(&keys.take_step());
    hold(&mut showcase);
    showcase.step(&keys.take_step());
    showcase.walk_to(INN_STEP);
    let player = |showcase: &Showcase| {
        *showcase
            .village()
            .world()
            .get::<Standing>(showcase.village().player())
            .unwrap()
    };
    let start = player(&showcase).at();
    for _ in 0..60 * 60 * 2 {
        hold(&mut showcase);
        showcase.step(&keys.take_step());
        let at = player(&showcase).at();
        if (at.0 as u32, at.1 as u32) == INN_STEP {
            return;
        }
    }
    panic!("the traveller never reached the inn's step from {start:?}");
}

/// When what a villager wants has no room, it turns away a while (`DECISIONS.md`, Nov 18, "Turn
/// away a while"): a failed walk puts that act with that thing out of its choices for half a game
/// minute, so walks don't fail over and over. Before, the village failed 9,172 walks to eat in
/// two game hours on the maps, each villager choosing the full stall again every step.
#[test]
fn on_the_maps_nobody_fails_the_same_walk_over_and_over() {
    use engine_minds::decisions::{Intent, Outcome};
    let mut village = Village::on_maps(1);
    village.set_speed(8);
    let mut was = vec![false; village.villagers().len()];
    let mut failed = 0;
    for _ in 0..(3600.0 * f64::from(STEP_HZ) / 8.0) as u32 {
        village.step();
        let world = village.world();
        for (index, villager) in village.villagers().iter().enumerate() {
            let now =
                world.get::<Intent>(villager.entity).unwrap().outcome() == Some(Outcome::Failed);
            if now && !was[index] {
                failed += 1;
            }
            was[index] = now;
        }
    }
    // At most one failure a villager every two game minutes, on average.
    assert!(
        failed <= 50 * 30,
        "{failed} walks failed in the first game hour"
    );
}

/// Routines build 6 (`DECISIONS.md`, Nov 18, "habits kept"): in both villages every villager
/// keeps habits of what it does, sixteen at most, and after three game-days the strongest of each
/// is a habit kept day after day.
#[test]
fn every_villager_keeps_habits() {
    use engine_minds::habits::Habits;
    for (label, mut village) in [("plan", Village::new(1)), ("map", Village::on_maps(1))] {
        village.set_speed(8);
        run(&mut village, 3.0 * 3600.0);
        let world = village.world();
        for villager in village.villagers() {
            let habits = world.get::<Habits>(villager.entity).unwrap();
            assert!(
                (1..=16).contains(&habits.len()),
                "{label}: {} keeps {}",
                villager.name,
                habits.len()
            );
            let strongest = habits
                .iter()
                .map(|habit| habit.strength)
                .fold(0.0, f32::max);
            assert!(strongest >= 0.15, "{label}: {}: {strongest}", villager.name);
        }
    }
}

/// No habits of doors (`DECISIONS.md`, Nov 18): opening and shutting a door is incidental to
/// going somewhere, so after a game-day on the maps no villager keeps a habit of a door.
#[test]
fn on_the_maps_no_villager_keeps_a_habit_of_a_door() {
    use engine_minds::affordances::Affordances;
    use engine_minds::habits::Habits;
    let mut village = Village::on_maps(1);
    village.set_speed(8);
    run(&mut village, 3600.0);
    let world = village.world();
    let affordances = world.resource::<Affordances>().unwrap();
    for villager in village.villagers() {
        for habit in world.get::<Habits>(villager.entity).unwrap().iter() {
            assert!(
                affordances.get(habit.act).unwrap().door.is_none(),
                "{} keeps a habit of {}",
                villager.name,
                affordances.get(habit.act).unwrap().action
            );
        }
    }
}
