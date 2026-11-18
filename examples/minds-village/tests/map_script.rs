//! The walkable village, map build 8: the map's stills script (`DECISIONS.md`, Nov 16, "A new
//! script on the map"; Nov 17, the doorway still at the inn and "Any quarrel heard out of
//! sight"). Plays seed 1's village on its maps through the script and checks each still is what
//! its caption says. Native only: it plays well over thirty thousand steps.
#![cfg(not(target_arch = "wasm32"))]

use engine_minds::decisions::{Doing, Intent};
use engine_minds::senses::Census;
use engine_minds::standing::Standing;
use minds_village::map_script::{INN_STEP, MAP_STAGES, keys, play_to};
use minds_village::show::Showcase;
use minds_village::sim::Village;

/// Where a named villager stands: its map and its place on it.
fn standing_of(village: &Village, name: &str) -> Standing {
    let villager = village
        .villagers()
        .iter()
        .find(|villager| villager.name == name)
        .unwrap_or_else(|| panic!("{name}"));
    *village.world().get::<Standing>(villager.entity).unwrap()
}

/// The action a named villager is doing, if it is acting.
fn acting(village: &Village, name: &str) -> Option<String> {
    let villager = village
        .villagers()
        .iter()
        .find(|villager| villager.name == name)
        .unwrap();
    let affordances = village
        .world()
        .resource::<engine_minds::affordances::Affordances>()
        .unwrap();
    match village.world().get::<Intent>(villager.entity)?.doing() {
        Doing::Acting { affordance, .. } => affordances.get(affordance).map(|a| a.action.clone()),
        _ => None,
    }
}

/// Whether a named villager's figure is drawn.
fn drawn(showcase: &Showcase, name: &str) -> bool {
    let at = showcase
        .village()
        .villagers()
        .iter()
        .position(|villager| villager.name == name)
        .unwrap();
    showcase
        .map_view()
        .unwrap()
        .figures_shown()
        .iter()
        .any(|(index, _)| *index == at)
}

fn player(village: &Village) -> Standing {
    *village.world().get::<Standing>(village.player()).unwrap()
}

fn inn_door_open(village: &Village) -> Option<bool> {
    village
        .world()
        .resource::<Census>()
        .unwrap()
        .ground_of(0)
        .unwrap()
        .door_open("inn")
}

/// The map of the inn's inside, by its place among the village's maps.
fn inn_map(village: &Village) -> u8 {
    village
        .maps()
        .iter()
        .position(|(name, _)| *name == "inn")
        .unwrap() as u8
}

/// Seven stills on the slower needs of routines build 2 (Nov 18; the quarrel heard out of sight
/// is dropped until homes put villagers indoors, "Drop it until homes").
#[test]
fn the_map_script_reaches_each_still_its_caption_describes() {
    assert_eq!(MAP_STAGES.len(), 7);
    for stage in &MAP_STAGES {
        assert!(!stage.caption.is_empty(), "{} has a caption", stage.name);
    }
    let mut showcase = Showcase::on_maps(1);
    let mut keys = keys();
    let inn = inn_map(showcase.village());
    let near = |seconds: f64, wanted: f64| (seconds - wanted).abs() < 0.2;

    // 1: walking north on the village's map, toward the inn, at 1:16.
    play_to(&mut showcase, &mut keys, 0);
    let village = showcase.village();
    assert!((village.seconds() - 76.0).abs() < 0.01);
    assert_eq!(player(village).map(), 0);
    assert_eq!(player(village).facing(), (0.0, -1.0));

    // 2: in the inn, on its own map, in the taproom, at 2:23, with John just in behind.
    play_to(&mut showcase, &mut keys, 1);
    let village = showcase.village();
    assert!(near(village.seconds(), 143.6), "{}", village.seconds());
    assert_eq!(player(village).map(), inn);
    assert_eq!(
        village.place(village.player()).region,
        village.region("taproom")
    );
    assert_eq!(standing_of(village, "john").map(), inn);

    // 3: Hester just inside the doorway, below the player, drawn, at 2:46.
    play_to(&mut showcase, &mut keys, 2);
    let village = showcase.village();
    assert!(near(village.seconds(), 166.5), "{}", village.seconds());
    let hester = standing_of(village, "hester");
    assert_eq!((hester.map(), hester.at()), (inn, (11.5, 12.5)));
    assert!(hester.at().1 > player(village).at().1, "below the player");
    assert!(drawn(&showcase, "hester"));

    // 4: Hester opened at 2:48, warming up at the hearth, her warmth 0.61 of full.
    play_to(&mut showcase, &mut keys, 3);
    assert_eq!(showcase.opened(), Some("hester"));
    let village = showcase.village();
    assert!(near(village.seconds(), 168.1), "{}", village.seconds());
    assert_eq!(acting(village, "hester").as_deref(), Some("warm_up"));
    let hester = village
        .villagers()
        .iter()
        .find(|villager| villager.name == "hester")
        .unwrap()
        .entity;
    let warmth = village
        .world()
        .resource::<engine_minds::data::FeelingsSchema>()
        .unwrap()
        .drives()
        .iter()
        .position(|drive| drive.name == "warmth")
        .unwrap();
    let felt = village
        .world()
        .get::<engine_minds::feelings::Drives>(hester)
        .unwrap()
        .get(warmth);
    assert!((felt - 0.61).abs() < 0.005, "{felt}");

    // 5: outside, in front of the inn's door, which is shut, at 2:53.
    play_to(&mut showcase, &mut keys, 4);
    let village = showcase.village();
    assert!(near(village.seconds(), 173.5), "{}", village.seconds());
    let at = player(village).at();
    assert_eq!(
        (player(village).map(), (at.0 as u32, at.1 as u32)),
        (0, INN_STEP)
    );
    assert_eq!(inn_door_open(village), Some(false));

    // 6: north of the market at 13:56: eight talking, Bridget and Francis passing, all drawn.
    play_to(&mut showcase, &mut keys, 5);
    let village = showcase.village();
    assert!(near(village.seconds(), 836.1), "{}", village.seconds());
    for name in [
        "dorothy", "faith", "isaac", "john", "kit", "lettice", "luke", "oliver",
    ] {
        assert_eq!(acting(village, name).as_deref(), Some("talk"), "{name}");
        assert!(drawn(&showcase, name), "{name}");
    }
    for name in ["bridget", "francis"] {
        assert!(drawn(&showcase, name), "{name}");
        assert_eq!(acting(village, name), None, "{name} is on the move");
    }

    // 7: the plan.
    play_to(&mut showcase, &mut keys, 6);
    assert!(!showcase.showing_map());
}
