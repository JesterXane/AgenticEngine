//! The walkable village, map build 8: the map's stills script (`DECISIONS.md`, Nov 16, "A new
//! script on the map"; Nov 17, the doorway still at the inn and "Any quarrel heard out of
//! sight"). Plays seed 1's village on its maps through the script and checks each still is what
//! its caption says (since Nov 18 three stills: "Keep 1, 2 and 7 only"). Native only.
#![cfg(not(target_arch = "wasm32"))]

use engine_minds::standing::Standing;
use minds_village::map_script::{MAP_STAGES, keys, play_to};
use minds_village::show::Showcase;
use minds_village::sim::Village;

fn player(village: &Village) -> Standing {
    *village.world().get::<Standing>(village.player()).unwrap()
}

/// The map of the inn's inside, by its place among the village's maps.
fn inn_map(village: &Village) -> u8 {
    village
        .maps()
        .iter()
        .position(|(name, _)| *name == "inn")
        .unwrap() as u8
}

/// Three stills since villagers eat and rest on the maps (Nov 18, "Keep 1, 2 and 7 only"): the
/// walk, entering the inn and the plan. Stills 3 to 6 are dropped until build 13 redoes the
/// stills.
#[test]
fn the_map_script_reaches_each_still_its_caption_describes() {
    assert_eq!(MAP_STAGES.len(), 3);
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
    // Seen from behind: the facing the still shows is north (a diagonal shows north).
    assert_eq!(
        minds_village::figures::facing_of(player(village).facing()),
        minds_village::figures::Facing::North
    );

    // 2: in the inn, on its own map, in the taproom, at 2:20.
    play_to(&mut showcase, &mut keys, 1);
    let village = showcase.village();
    assert!(near(village.seconds(), 140.5), "{}", village.seconds());
    assert_eq!(player(village).map(), inn);
    assert_eq!(
        village.place(village.player()).region,
        village.region("taproom")
    );

    // 7: the plan, the third still.
    play_to(&mut showcase, &mut keys, 2);
    assert!(!showcase.showing_map());
}

/// A script can set a gathering by hand (build 8's demo, Nov 30, "Contest set by hand"): of a
/// kind, at a place, hosted by a villager, starting so many game seconds on and lasting so long;
/// public, and its host knows of it.
#[test]
fn a_script_can_set_a_gathering_by_hand() {
    use engine_minds::gatherings::{Gatherings, KnownGatherings};
    use minds_village::map_script::{MapAct, perform};
    let mut showcase = Showcase::on_maps(1);
    let mut keys = keys();
    perform(
        &mut showcase,
        &mut keys,
        MapAct::SetGathering {
            kind: "contest",
            at: "green",
            host: "ned",
            starts_in: 600,
            lasts: 900,
        },
    );
    let village = showcase.village();
    let gatherings = village.world().resource::<Gatherings>().unwrap();
    let set = gatherings.planned().last().expect("set");
    let kind = &gatherings.kinds()[set.kind];
    assert_eq!(kind.name, "contest");
    assert_eq!(set.region, village.region("green"));
    let ned = village
        .villagers()
        .iter()
        .find(|villager| villager.name == "ned")
        .unwrap()
        .entity;
    assert_eq!(set.host, Some(ned));
    assert!(set.public);
    assert_eq!(set.starts, village.seconds() + 600.0);
    assert_eq!(set.ends, village.seconds() + 1500.0);
    assert!(
        village
            .world()
            .get::<KnownGatherings>(ned)
            .unwrap()
            .knows(set.id)
    );
}
