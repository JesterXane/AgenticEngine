//! The walkable village, map build 8: the sounds the player hears (`DECISIONS.md`, Nov 17, "how
//! the map shows a quarrel heard through a door": "A sound mark at the door"). A loud act heard
//! from where the player stands, by the minds' own rule of how far a loud thing carries, is kept
//! for two game seconds with where on the player's map it is heard from: the spot itself in the
//! open, the building's doorway when walls are between, and the door between the maps for one on
//! another map.

use engine_map::{Side, Thing};
use engine_minds::events::{EventKinds, Happened};
use engine_minds::geography::RegionId;
use engine_minds::senses::Census;
use engine_minds::standing::Standing;
use minds_village::sim::{SOUND_SECONDS, Village};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// The village on its maps, stepped once so the census holds its grounds, with every door of
/// the village's map shut.
fn village() -> Village {
    let mut village = Village::on_maps(1);
    village.step();
    let names: Vec<String> = village.maps()[0]
        .1
        .things()
        .iter()
        .filter(|thing| thing.inside.is_some())
        .map(|thing| thing.name.clone())
        .collect();
    let census = village.world_mut().resource_mut::<Census>().unwrap();
    for name in &names {
        census.ground_of_mut(0).unwrap().set_door_open(name, false);
    }
    village
}

/// Stands the player at `at` on map 0.
fn stand_player(village: &mut Village, at: (f32, f32)) {
    let player = village.player();
    let mut standing = *village.world().get::<Standing>(player).unwrap();
    standing.cross(0, at);
    *village.world_mut().get_mut::<Standing>(player).unwrap() = standing;
}

/// A quarrel between the first two villagers, at `spot` on `map`, as `onlook` sends it.
fn quarrel(village: &mut Village, map: u8, spot: (f32, f32)) {
    let kinds = village.world().resource::<EventKinds>().unwrap();
    let saw_quarrel = kinds.kind("saw_quarrel").unwrap();
    let (one, other) = (village.villagers()[0].entity, village.villagers()[1].entity);
    village.world_mut().send_message(
        Happened::of_kind(saw_quarrel, RegionId(0))
            .apart_from(one, other)
            .at_spot_on(map, spot),
    );
}

/// The first house of the village's map.
fn house(village: &Village) -> Thing {
    village.maps()[0]
        .1
        .things()
        .iter()
        .find(|thing| thing.kind == "house")
        .unwrap()
        .clone()
}

/// The way out of a building's door: one tile out from its door cell.
fn outward(side: Side) -> (f32, f32) {
    match side {
        Side::North => (0.0, -1.0),
        Side::South => (0.0, 1.0),
        Side::West => (-1.0, 0.0),
        Side::East => (1.0, 0.0),
    }
}

/// The middle of a building's doorway: its door cell's middle, half a tile out.
fn doorway(house: &Thing) -> (f32, f32) {
    let (x, y) = house.door_cell().unwrap();
    let out = outward(house.inside.unwrap().side);
    (x as f32 + 0.5 + out.0 / 2.0, y as f32 + 0.5 + out.1 / 2.0)
}

/// The door cell's middle, and `tiles` out from it.
fn out_from_door(house: &Thing, tiles: f32) -> ((f32, f32), (f32, f32)) {
    let (x, y) = house.door_cell().unwrap();
    let inside = (x as f32 + 0.5, y as f32 + 0.5);
    let out = outward(house.inside.unwrap().side);
    (inside, (inside.0 + out.0 * tiles, inside.1 + out.1 * tiles))
}

/// A quarrel in a house behind its shut door is heard through the walls to 12 tiles, and marked
/// at the house's doorway; further off it is not heard.
#[test]
fn a_quarrel_behind_a_shut_door_is_marked_at_the_doorway() {
    let mut village = village();
    let house = house(&village);
    let (spot, near) = out_from_door(&house, 8.0);
    stand_player(&mut village, near);
    quarrel(&mut village, 0, spot);
    village.step();
    let sounds = village.sounds();
    assert_eq!(sounds.len(), 1, "{sounds:?}");
    assert_eq!(sounds[0].map, 0);
    assert_eq!(sounds[0].action, "quarrel");
    let at = doorway(&house);
    assert!(
        (sounds[0].at.0 - at.0).abs() < 1.0e-4 && (sounds[0].at.1 - at.1).abs() < 1.0e-4,
        "{:?} at {at:?}",
        sounds[0].at
    );
    let mut village = self::village();
    let (spot, far) = out_from_door(&house, 15.0);
    stand_player(&mut village, far);
    quarrel(&mut village, 0, spot);
    village.step();
    assert!(
        village.sounds().is_empty(),
        "15 tiles through walls is too far"
    );
}

/// A quarrel in the open is marked where it is, to 20 tiles.
#[test]
fn a_quarrel_in_the_open_is_marked_where_it_is() {
    let mut village = village();
    let player = village
        .world()
        .get::<Standing>(village.player())
        .unwrap()
        .at();
    let ground_clear = |village: &Village, spot: (f32, f32)| {
        village
            .world()
            .resource::<Census>()
            .unwrap()
            .ground_of(0)
            .unwrap()
            .clear_between(player, spot)
    };
    // A spot in the open within 20 tiles and one beyond, both in a clear line from the player.
    let near = (1..=19)
        .rev()
        .flat_map(|tiles| {
            [
                (tiles as f32, 0.0),
                (-(tiles as f32), 0.0),
                (0.0, tiles as f32),
                (0.0, -(tiles as f32)),
            ]
        })
        .map(|(dx, dy)| (player.0 + dx, player.1 + dy))
        .find(|&spot| ground_clear(&village, spot))
        .expect("a clear line from the market");
    quarrel(&mut village, 0, near);
    village.step();
    let sounds = village.sounds();
    assert_eq!(sounds.len(), 1, "{sounds:?}");
    assert_eq!(sounds[0].at, near);
    // Beyond 20 tiles nothing is heard, clear or not.
    let mut village = self::village();
    quarrel(&mut village, 0, (player.0 + 21.0, player.1));
    village.step();
    assert!(village.sounds().is_empty());
}

/// A quarrel inside the inn, on its own map, is heard through its shut door and marked at the
/// door between the maps.
#[test]
fn a_quarrel_inside_the_inn_is_marked_at_its_door() {
    let mut village = village();
    let (index, inn) = village.maps()[0]
        .1
        .things()
        .iter()
        .enumerate()
        .find(|(_, thing)| thing.inside_map.as_deref() == Some("inn"))
        .map(|(index, thing)| (index, thing.clone()))
        .expect("the inn");
    let _ = index;
    let inn_map = village
        .maps()
        .iter()
        .position(|(name, _)| *name == "inn")
        .expect("the inn's map") as u8;
    let (_, near) = out_from_door(&inn, 3.0);
    stand_player(&mut village, near);
    // The inside's way in, a little into the room.
    let census = village.world().resource::<Census>().unwrap();
    let door = census
        .doorway(0, inn_map)
        .expect("a door from the village to the inn");
    let inside = census
        .doorway(inn_map, 0)
        .expect("a door from the inn to the village");
    quarrel(&mut village, inn_map, (inside.0, inside.1 - 2.0));
    village.step();
    let sounds = village.sounds();
    assert_eq!(sounds.len(), 1, "{sounds:?}");
    assert_eq!((sounds[0].map, sounds[0].at), (0, door));
}

/// A mark is kept for two game seconds from when the sound is made, then dropped.
#[test]
fn a_mark_lasts_two_game_seconds() {
    assert_eq!(SOUND_SECONDS, 2.0);
    let mut village = village();
    let house = house(&village);
    let (spot, near) = out_from_door(&house, 4.0);
    stand_player(&mut village, near);
    quarrel(&mut village, 0, spot);
    village.step();
    let made = village.sounds()[0].seconds;
    while village.seconds() < made + SOUND_SECONDS - 0.05 {
        village.step();
        assert_eq!(village.sounds().len(), 1, "at {}", village.seconds());
    }
    while village.seconds() <= made + SOUND_SECONDS + 0.05 {
        village.step();
    }
    assert!(village.sounds().is_empty());
}

/// Only an act is marked: the wolf's attack is loud, but no act.
#[test]
fn the_wolf_is_not_an_act_and_is_not_marked() {
    let mut village = village();
    let player = village
        .world()
        .get::<Standing>(village.player())
        .unwrap()
        .at();
    let kinds = village.world().resource::<EventKinds>().unwrap();
    let wolf = kinds.kind("wolf_attack").unwrap();
    village
        .world_mut()
        .send_message(Happened::of_kind(wolf, RegionId(0)).at_spot((player.0 + 1.0, player.1)));
    village.step();
    assert!(village.sounds().is_empty());
}

/// The plan village has no player on a map and hears nothing.
#[test]
fn the_plan_village_keeps_no_sounds() {
    let mut village = Village::new(1);
    village.step();
    assert!(village.sounds().is_empty());
}
