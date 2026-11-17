//! The walkable village, map build 8: the map's stills script (`DECISIONS.md`, Nov 16, "A new
//! script on the map"; Nov 17, the doorway still at the inn and "Any quarrel heard out of
//! sight"). Plays seed 1's village on its maps through the script and checks each still is what
//! its caption says. Native only: it plays well over thirty thousand steps.
#![cfg(not(target_arch = "wasm32"))]

use engine_minds::decisions::{Doing, Intent};
use engine_minds::senses::Census;
use engine_minds::standing::Standing;
use minds_village::map_script::{BY_THE_INN, INN_STEP, MAP_STAGES, keys, play_to};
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

#[test]
fn the_map_script_reaches_each_still_its_caption_describes() {
    assert_eq!(MAP_STAGES.len(), 8);
    for stage in &MAP_STAGES {
        assert!(!stage.caption.is_empty(), "{} has a caption", stage.name);
    }
    let mut showcase = Showcase::on_maps(1);
    let mut keys = keys();
    let inn = inn_map(showcase.village());

    // 1: walking north on the village's map, toward the inn.
    play_to(&mut showcase, &mut keys, 0);
    let village = showcase.village();
    assert!((village.seconds() - 76.0).abs() < 0.01);
    assert_eq!(player(village).map(), 0);
    assert_eq!(player(village).facing(), (0.0, -1.0));

    // 2: in the inn, on its own map, in the taproom.
    play_to(&mut showcase, &mut keys, 1);
    let village = showcase.village();
    assert_eq!(player(village).map(), inn);
    assert_eq!(
        village.place(village.player()).region,
        village.region("taproom")
    );

    // 3: Simon in the taproom's doorway behind the player, drawn, come to warm up.
    play_to(&mut showcase, &mut keys, 2);
    let village = showcase.village();
    let simon = standing_of(village, "simon");
    assert_eq!((simon.map(), simon.at()), (inn, (11.5, 12.5)));
    assert!(drawn(&showcase, "simon"));
    assert_eq!(acting(village, "simon").as_deref(), Some("warm_up"));

    // 4: Simon opened, warming up, his warmth 0.67 of full.
    play_to(&mut showcase, &mut keys, 3);
    assert_eq!(showcase.opened(), Some("simon"));
    let village = showcase.village();
    assert_eq!(acting(village, "simon").as_deref(), Some("warm_up"));
    let simon = village
        .villagers()
        .iter()
        .find(|villager| villager.name == "simon")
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
        .get::<engine_minds::feelings::Drives>(simon)
        .unwrap()
        .get(warmth);
    assert!((felt - 0.67).abs() < 0.005, "{felt}");

    // 5: outside, in front of the inn's door, which is shut.
    play_to(&mut showcase, &mut keys, 4);
    let village = showcase.village();
    let at = player(village).at();
    assert_eq!(
        (player(village).map(), (at.0 as u32, at.1 as u32)),
        (0, INN_STEP)
    );
    assert_eq!(inn_door_open(village), Some(false));

    // 6: three tiles out from the inn's door; the quarrel Winifred had with Hester inside is
    // heard from the inn's doorstep; neither is drawn; the door open again.
    play_to(&mut showcase, &mut keys, 5);
    let village = showcase.village();
    let at = player(village).at();
    assert_eq!(
        (player(village).map(), (at.0 as u32, at.1 as u32)),
        (0, BY_THE_INN)
    );
    let sounds = village.sounds();
    assert_eq!(sounds.len(), 1, "{sounds:?}");
    assert_eq!(sounds[0].action, "quarrel");
    assert_eq!((sounds[0].map, sounds[0].at), (0, (155.5, 32.5)));
    assert!(village.seconds() - sounds[0].seconds < 0.5);
    for name in ["winifred", "hester"] {
        assert_eq!(
            standing_of(village, name).map(),
            inn,
            "{name} is in the inn"
        );
        assert!(!drawn(&showcase, name), "{name} is out of sight");
    }
    assert_eq!(inn_door_open(village), Some(true));
    assert!(drawn(&showcase, "clement"));

    // 7: north of the market: Hester, Kit, Lettice and Thomas talking, Clement and Rose going.
    play_to(&mut showcase, &mut keys, 6);
    let village = showcase.village();
    for name in ["hester", "kit", "lettice", "thomas"] {
        assert_eq!(acting(village, name).as_deref(), Some("talk"), "{name}");
        assert!(drawn(&showcase, name), "{name}");
    }
    for name in ["clement", "rose"] {
        assert!(drawn(&showcase, name), "{name}");
    }

    // 8: the plan.
    play_to(&mut showcase, &mut keys, 7);
    assert!(!showcase.showing_map());
}
