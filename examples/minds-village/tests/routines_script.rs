//! The routines demo's stills script (`DECISIONS.md`, Nov 18, "A demo script of its own"):
//! plays seed 1's village on its maps through it and checks each still is what its caption says.
//! Native only: it plays nearly two thousand steps at 120 times speed.
#![cfg(not(target_arch = "wasm32"))]

use engine_minds::homes::Home;
use engine_minds::known::{EntityNumbers, WorldNumber};
use minds_village::map_script::keys;
use minds_village::routines_script::{ROUTINES_STAGES, play_to};
use minds_village::show::Showcase;
use minds_village::sim::{Sleeping, Village};

fn entity(village: &Village, name: &str) -> engine_ecs::entity::Entity {
    village
        .villagers()
        .iter()
        .find(|villager| villager.name == name)
        .unwrap_or_else(|| panic!("{name}"))
        .entity
}

fn asleep(village: &Village) -> usize {
    village
        .villagers()
        .iter()
        .filter(|villager| village.sleeping(villager.entity).is_some())
        .count()
}

/// The doing line of the open villager's panel, as the last sync set it.
fn doing(showcase: &mut Showcase) -> String {
    showcase
        .sync()
        .set
        .iter()
        .map(|(_, spec)| spec.string.clone())
        .find(|line| line.starts_with("doing"))
        .unwrap_or_default()
}

#[test]
fn the_routines_script_reaches_each_still_its_caption_describes() {
    assert_eq!(ROUTINES_STAGES.len(), 7);
    for stage in &ROUTINES_STAGES {
        assert!(!stage.caption.is_empty(), "{} has a caption", stage.name);
    }
    let mut showcase = Showcase::on_maps(1);
    let mut keys = keys();
    let near = |seconds: f64, wanted: f64| (seconds - wanted).abs() < 0.5;

    // 1: the plan by day, at 20:00, everyone awake.
    play_to(&mut showcase, &mut keys, 0);
    assert!(!showcase.showing_map());
    assert!(near(showcase.village().seconds(), 1200.0));
    assert_eq!(asleep(showcase.village()), 0);

    // 2: the plan at night, at 50:00, 40 asleep (39 before the gatherings came, Nov 19,
    // "Restate it on the new timeline").
    play_to(&mut showcase, &mut keys, 1);
    assert!(!showcase.showing_map());
    assert!(near(showcase.village().seconds(), 3000.0));
    assert_eq!(asleep(showcase.village()), 40);

    // 3: before John's house, house 7: Judith of his household asleep in it, and not drawn
    // (John himself, since the market came, is up and on his way to it).
    play_to(&mut showcase, &mut keys, 2);
    assert!(showcase.showing_map());
    assert_eq!(showcase.opened(), Some("judith"));
    let village = showcase.village();
    let john = entity(village, "john");
    let judith = entity(village, "judith");
    assert_eq!(village.sleeping(judith), Some(Sleeping::InItsHouse));
    let house = village.world().get::<Home>(john).unwrap().0.unwrap();
    assert_eq!(village.world().get::<Home>(judith).unwrap().0, Some(house));
    let number = village.world().get::<WorldNumber>(house).unwrap().0;
    assert_eq!(
        village
            .world()
            .resource::<EntityNumbers>()
            .unwrap()
            .name(number),
        Some("house_7")
    );
    let at = village
        .villagers()
        .iter()
        .position(|villager| villager.name == "judith")
        .unwrap();
    assert!(doing(&mut showcase).starts_with("doing: sleeping in house_7, since 2380.0 s"));
    let shown = showcase.map_view().unwrap().figures_shown();
    assert!(
        !shown.iter().any(|(index, _)| *index == at),
        "judith is drawn"
    );

    // 4: Walter sleeping out, drawn lying.
    play_to(&mut showcase, &mut keys, 3);
    let village = showcase.village();
    let walter = entity(village, "walter");
    assert_eq!(village.sleeping(walter), Some(Sleeping::InTheOpen));
    let at = village
        .villagers()
        .iter()
        .position(|villager| villager.name == "walter")
        .unwrap();
    showcase.sync();
    assert!(showcase.map_view().unwrap().lying_shown().contains(&at));

    // 5: the plan; Thomas, Tabitha and Walter asleep at the mill, Bess and Oliver awake.
    play_to(&mut showcase, &mut keys, 4);
    assert!(!showcase.showing_map());
    let village = showcase.village();
    let mill = village.region("mill");
    let at_the_mill = |village: &Village| -> Vec<(String, bool)> {
        village
            .villagers()
            .iter()
            .filter(|villager| village.place(villager.entity).region == mill)
            .map(|villager| {
                (
                    villager.name.clone(),
                    village.sleeping(villager.entity).is_some(),
                )
            })
            .collect()
    };
    let named = |pairs: &[(&str, bool)]| -> Vec<(String, bool)> {
        pairs
            .iter()
            .map(|&(name, asleep)| (name.to_owned(), asleep))
            .collect()
    };
    assert_eq!(
        at_the_mill(village),
        named(&[
            ("bess", false),
            ("oliver", false),
            ("thomas", true),
            ("tabitha", true),
            ("walter", true)
        ])
    );

    // 6: the wolf; all five awake, five fear the mill.
    play_to(&mut showcase, &mut keys, 5);
    let village = showcase.village();
    assert_eq!(
        at_the_mill(village),
        named(&[
            ("bess", false),
            ("oliver", false),
            ("thomas", false),
            ("tabitha", false),
            ("walter", false)
        ])
    );
    assert!(
        showcase
            .status()
            .contains("5 of 50 fear the mill; 1 wolf attack")
    );

    // 7: the next morning, from the grocer's doorstep, Lettice eating at the bakery (John was
    // there before the gatherings came).
    play_to(&mut showcase, &mut keys, 6);
    assert!(showcase.showing_map());
    assert!(showcase.village().seconds() > 3600.0);
    assert_eq!(showcase.opened(), Some("lettice"));
    assert!(doing(&mut showcase).starts_with("doing: eat with bakery"));
}
