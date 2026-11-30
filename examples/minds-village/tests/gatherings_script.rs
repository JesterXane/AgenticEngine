//! Build 8's demo stills script (`DECISIONS.md`, Nov 19, "build 8's demo document"; Nov 30,
//! "Contest set by hand", "The green, then the chapel", "All in the plan view"): plays seed 1's
//! village on its maps through it and checks each still is what its caption says. Native only:
//! it plays about twenty-five thousand steps at 120 times speed.
#![cfg(not(target_arch = "wasm32"))]

use engine_ecs::entity::Entity;
use engine_minds::affordances::Affordances;
use engine_minds::decisions::{Doing, Intent};
use engine_minds::gatherings::{Gatherings, KnownGatherings};
use engine_minds::places::Whereabouts;
use minds_village::gatherings_script::{GATHERINGS_STAGES, play_to};
use minds_village::map_script::keys;
use minds_village::show::Showcase;
use minds_village::sim::Village;

/// The panel's rows, as the last sync set them.
fn panel(showcase: &mut Showcase) -> Vec<String> {
    showcase
        .sync()
        .set
        .iter()
        .map(|(_, spec)| spec.string.clone())
        .collect()
}

fn has(rows: &[String], start: &str) -> bool {
    rows.iter().any(|row| row.starts_with(start))
}

fn named(village: &Village, entities: &[Entity]) -> Vec<String> {
    entities
        .iter()
        .map(|entity| {
            village
                .villagers()
                .iter()
                .find(|villager| villager.entity == *entity)
                .unwrap()
                .name
                .clone()
        })
        .collect()
}

/// Those in a place, in the village's order.
fn there(village: &Village, place: &str) -> Vec<String> {
    let region = village.region(place);
    village
        .villagers()
        .iter()
        .filter(|villager| {
            village
                .world()
                .get::<Whereabouts>(villager.entity)
                .unwrap()
                .0
                == region
        })
        .map(|villager| villager.name.clone())
        .collect()
}

/// Those doing an act, by its action, in the village's order.
fn doing(village: &Village, action: &str) -> Vec<String> {
    let affordances = village.world().resource::<Affordances>().unwrap();
    village
        .villagers()
        .iter()
        .filter(|villager| {
            matches!(
                village.world().get::<Intent>(villager.entity).unwrap().doing(),
                Doing::Acting { affordance, .. }
                    if affordances.get(affordance).unwrap().action == action
            )
        })
        .map(|villager| villager.name.clone())
        .collect()
}

#[test]
fn the_gatherings_script_reaches_each_still_its_caption_describes() {
    assert_eq!(GATHERINGS_STAGES.len(), 8);
    let mut showcase = Showcase::on_maps(1);
    let mut keys = keys();

    // 1: Ralph planning the market, Luke a parade; one market planned.
    play_to(&mut showcase, &mut keys, 0);
    assert!(!showcase.showing_map());
    assert_eq!(showcase.opened(), Some("ralph"));
    assert!(has(&panel(&mut showcase), "doing: plan_market with ralph"));
    assert_eq!(doing(showcase.village(), "plan_parade"), ["luke"]);
    for _ in 0..12 {
        showcase.step_alone();
    }
    let gatherings = showcase.village().world().resource::<Gatherings>().unwrap();
    assert_eq!(
        gatherings.planned().len(),
        1,
        "Luke's parade came to nothing"
    );
    assert_eq!(
        gatherings.kinds()[gatherings.planned()[0].kind].name,
        "market"
    );

    // 2: Mabel knows of it; four do.
    let mut showcase = Showcase::on_maps(1);
    let mut keys = minds_village::map_script::keys();
    play_to(&mut showcase, &mut keys, 0);
    play_to(&mut showcase, &mut keys, 1);
    assert_eq!(showcase.opened(), Some("mabel"));
    let rows = panel(&mut showcase);
    assert!(has(&rows, "doing: eat with bakery, since 82.0 s (reported failed)"));
    assert!(rows.contains(&"gatherings: market at market, 10783 to 11700 s".to_owned()));
    let village = showcase.village();
    let knowing = village
        .villagers()
        .iter()
        .filter(|villager| {
            village
                .world()
                .get::<KnownGatherings>(villager.entity)
                .unwrap()
                .knows(0)
        })
        .count();
    assert_eq!(knowing, 4);

    // 3: the market, 26 there, five stalls, Peter and Rose buying, Peter from Nan.
    play_to(&mut showcase, &mut keys, 2);
    assert_eq!(showcase.opened(), Some("peter"));
    assert!(has(&panel(&mut showcase), "doing: buy_from with nan"));
    let village = showcase.village();
    assert_eq!(there(village, "market").len(), 26);
    assert_eq!(
        doing(village, "keep_stall"),
        ["joan", "kit", "martha", "nan", "ralph"]
    );
    assert_eq!(doing(village, "buy_from"), ["peter", "rose"]);

    // 4: the plan, nobody open.
    play_to(&mut showcase, &mut keys, 3);
    assert!(!showcase.showing_map());
    assert_eq!(showcase.opened(), None);
    assert_eq!(there(showcase.village(), "market").len(), 27);

    // 5: the calendar's celebration, 34 on the green.
    play_to(&mut showcase, &mut keys, 4);
    let village = showcase.village();
    let gatherings = village.world().resource::<Gatherings>().unwrap();
    let running: Vec<_> = gatherings.running(village.seconds()).collect();
    assert_eq!(running.len(), 1);
    assert_eq!(gatherings.kinds()[running[0].kind].name, "celebration");
    assert_eq!(running[0].host, None);
    assert_eq!(running[0].region, village.region("green"));
    assert_eq!(there(village, "green").len(), 34);

    // 6: Ned's parade on the green; Ned, Cicely and Winifred marching.
    play_to(&mut showcase, &mut keys, 5);
    assert_eq!(showcase.opened(), Some("ned"));
    let rows = panel(&mut showcase);
    assert!(has(&rows, "doing: march with ned"));
    assert!(rows.contains(&"gatherings: parade at green, 47700 to 48668 s, hosting".to_owned()));
    let village = showcase.village();
    let gatherings = village.world().resource::<Gatherings>().unwrap();
    let parade = gatherings
        .planned()
        .iter()
        .find(|gathering| gatherings.kinds()[gathering.kind].name == "parade")
        .unwrap();
    assert_eq!(named(village, &[parade.host.unwrap()]), ["ned"]);
    let route: Vec<_> = ["green", "ford", "wood", "chapel", "green"]
        .iter()
        .map(|place| village.region(place))
        .collect();
    assert_eq!(parade.route, route);
    assert_eq!(doing(village, "march"), ["cicely", "ned", "winifred"]);
    assert_eq!(there(village, "green").len(), 11);

    // 7: at the chapel, 16 there, Ned marching and Winifred there.
    play_to(&mut showcase, &mut keys, 6);
    assert_eq!(showcase.opened(), Some("ned"));
    assert!(has(&panel(&mut showcase), "doing: march with ned"));
    let at_the_chapel = there(showcase.village(), "chapel");
    assert_eq!(at_the_chapel.len(), 16);
    for name in ["ned", "winifred"] {
        assert!(at_the_chapel.iter().any(|held| held == name), "{name}");
    }

    // 8: the contest set by hand; Barnaby wins.
    play_to(&mut showcase, &mut keys, 7);
    assert_eq!(showcase.opened(), Some("barnaby"));
    assert!(
        panel(&mut showcase)
            .iter()
            .any(|row| row.contains("won_contest"))
    );
    let village = showcase.village();
    let result = village
        .world()
        .resource::<Gatherings>()
        .unwrap()
        .results()
        .last()
        .cloned()
        .unwrap();
    assert_eq!(
        named(village, &result.entrants),
        ["patience", "barnaby", "wat"]
    );
    assert_eq!(named(village, &[result.winner.unwrap()]), ["barnaby"]);
    assert_eq!(
        there(village, "green").len(),
        19,
        "on the green as it ended"
    );
}
