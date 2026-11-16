//! The walkable village, map build 8: the map view (`DECISIONS.md`, Nov 16, "map build 8, the
//! village on the map" and "the map view"). The ground in plain colours until the art, the
//! buildings with their walls, doors and roofs, and the view close in on the player, at 480 by
//! 270 art pixels, each four screen pixels. Checked through the scene, as the plan's tests are.

use engine_map::Map;
use engine_minds::senses::Census;
use engine_minds::standing::Standing;
use engine_render::scene::{DrawItem, Scene, Visual};
use minds_village::map_view::{
    DOORS_LAYER, GROUND_LAYER, MapView, ROOFS_LAYER, VIEW_TILES, WALLS_LAYER, ZOOM, ground_color,
    swatch_texture,
};
use minds_village::sim::Village;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEWPORT: (f64, f64) = (1920.0, 1080.0);

fn on_layer(scene: &Scene, layer: i32) -> Vec<DrawItem> {
    scene
        .frame(1.0, VIEWPORT)
        .world
        .items
        .into_iter()
        .filter(|item| item.layer == layer)
        .collect()
}

/// The village on its maps, and its map view drawn once.
fn drawn() -> (Village, Scene, MapView) {
    let village = Village::on_maps(1);
    let mut scene = Scene::new();
    let mut view = MapView::new(&village, &mut scene);
    view.sync(&village, &mut scene, 0.0);
    (village, scene, view)
}

fn player_standing(village: &Village) -> Standing {
    *village
        .world()
        .get::<Standing>(village.player())
        .expect("the player stands somewhere")
}

fn village_map(village: &Village) -> &Map {
    &village.maps()[0].1
}

/// Every small building: a house or a stall, walked into by its door on the village's map.
fn small_buildings(map: &Map) -> Vec<usize> {
    (0..map.things().len())
        .filter(|&index| {
            let thing = &map.things()[index];
            thing.inside.is_some() && thing.inside_map.is_none()
        })
        .collect()
}

/// Each kind of ground on the village's maps has a plain colour of its own until the art.
#[test]
fn every_ground_has_a_colour_of_its_own() {
    let names = [
        "grass", "field", "orchard", "path", "cobbles", "trees", "water", "ford", "bridge",
        "floor", "wall", "earth",
    ];
    let colours: Vec<[u8; 3]> = names
        .iter()
        .map(|name| ground_color(name).unwrap_or_else(|| panic!("{name} has no colour")))
        .collect();
    for first in 0..colours.len() {
        for second in first + 1..colours.len() {
            assert_ne!(
                colours[first], colours[second],
                "{} {}",
                names[first], names[second]
            );
        }
    }
    assert_eq!(ground_color("lava"), None);
    // Every ground on the five maps is one of them.
    let village = Village::on_maps(1);
    for (name, map) in village.maps() {
        for ground in map.grounds() {
            assert!(
                ground_color(&ground.name).is_some(),
                "{name}: {}",
                ground.name
            );
        }
    }
}

/// The view is close in on the player, four screen pixels an art pixel, centred on it and kept
/// within the map's edges, as `view_following` puts it.
#[test]
fn the_view_follows_the_player_four_times_over() {
    let (village, scene, view) = drawn();
    assert_eq!(ZOOM, 4.0);
    assert_eq!(VIEW_TILES, (15.0, 8.4375));
    let standing = player_standing(&village);
    let map = village_map(&village);
    let corner = engine_glue::view_following(standing.at(), VIEW_TILES, (map.cols(), map.rows()));
    let tile = f64::from(map.tile());
    let centre = (
        (f64::from(corner.0) + f64::from(VIEW_TILES.0) / 2.0) * tile,
        (f64::from(corner.1) + f64::from(VIEW_TILES.1) / 2.0) * tile,
    );
    let frame = scene.frame(1.0, VIEWPORT);
    assert_eq!(frame.view.zoom, ZOOM);
    assert!(
        (frame.view.center.0 - centre.0).abs() < 1.0e-3,
        "{:?} {centre:?}",
        frame.view.center
    );
    assert!(
        (frame.view.center.1 - centre.1).abs() < 1.0e-3,
        "{:?} {centre:?}",
        frame.view.center
    );
    assert_eq!(view.view().center, frame.view.center);
}

/// The ground is drawn in its plain colours, only near the view: the cell under the player is
/// its ground's colour, and no more is drawn than the chunks the view touches.
#[test]
fn the_ground_is_drawn_in_its_colours_near_the_view() {
    let (village, scene, _) = drawn();
    let map = village_map(&village);
    let tiles = on_layer(&scene, GROUND_LAYER);
    // The view is 15 by about 8 cells, and touches at most three chunks across and two down,
    // eight cells a side, with a second sprite where lower ground shows under a cell.
    assert!(tiles.len() >= 120, "{}", tiles.len());
    assert!(tiles.len() <= 3 * 3 * 64 * 2, "{}", tiles.len());
    let (x, y) = player_standing(&village).at();
    let (cell_x, cell_y) = (x.floor() as u32, y.floor() as u32);
    let ground = &map.grounds()[usize::from(map.ground_at(cell_x, cell_y).unwrap())];
    let tile = f64::from(map.tile());
    // The last drawn there: the cell's own piece, over any lower ground under it.
    let under = tiles
        .iter()
        .rev()
        .find(|item| {
            let (ox, oy) = item.transform.apply((0.0, 0.0));
            (ox - f64::from(cell_x) * tile).abs() < 1.0e-6
                && (oy - f64::from(cell_y) * tile).abs() < 1.0e-6
        })
        .expect("a tile under the player");
    let Visual::Sprite(sprite) = &under.visual else {
        panic!("a tile is a sprite");
    };
    assert_eq!(
        sprite.texture,
        swatch_texture(&ground.name).unwrap(),
        "{}",
        ground.name
    );
}

/// A house's or a stall's walls are dark lines along its edges, one a cell's edge, with a gap
/// for its door.
#[test]
fn a_small_buildings_walls_run_round_it_but_its_door() {
    let (village, scene, _) = drawn();
    let map = village_map(&village);
    let edges: usize = small_buildings(map)
        .into_iter()
        .map(|index| {
            let (wide, tall) = map.things()[index].size;
            (2 * (wide + tall) - 1) as usize
        })
        .sum();
    assert_eq!(on_layer(&scene, WALLS_LAYER).len(), edges);
}

/// Every building has a roof. A small building's lifts while the player stands on its floor; the
/// four big ones, which open into scenes of their own, keep theirs.
#[test]
fn a_small_buildings_roof_lifts_while_the_player_is_inside() {
    let (mut village, mut scene, mut view) = drawn();
    let map = village_map(&village).clone();
    let small = small_buildings(&map);
    let big = map
        .things()
        .iter()
        .filter(|thing| thing.inside_map.is_some())
        .count();
    assert_eq!(big, 4);
    assert_eq!(on_layer(&scene, ROOFS_LAYER).len(), small.len() + big);
    // The player walks into the first house: stands on its floor, by its door.
    let house = &map.things()[small[0]];
    let (door_x, door_y) = house.door_cell().unwrap();
    let player = village.player();
    village
        .world_mut()
        .get_mut::<Standing>(player)
        .unwrap()
        .stand((door_x as f32 + 0.5, door_y as f32 + 0.5));
    view.sync(&village, &mut scene, 0.1);
    assert_eq!(
        on_layer(&scene, ROOFS_LAYER).len(),
        small.len() + big - 1,
        "{}",
        house.name
    );
}

/// A closed door is drawn across its doorway; an open one is not.
#[test]
fn a_closed_door_is_drawn_and_an_open_one_is_not() {
    let (mut village, mut scene, mut view) = drawn();
    let map = village_map(&village).clone();
    let closed = |village: &Village| {
        let census = village.world().resource::<Census>().unwrap();
        let ground = census.ground_of(0).unwrap();
        map.things()
            .iter()
            .filter(|thing| thing.inside.is_some())
            .filter(|thing| ground.door_open(&thing.name) == Some(false))
            .count()
    };
    assert_eq!(on_layer(&scene, DOORS_LAYER).len(), closed(&village));
    // Every door shut, then one opened.
    let names: Vec<String> = map
        .things()
        .iter()
        .filter(|thing| thing.inside.is_some())
        .map(|thing| thing.name.clone())
        .collect();
    {
        let census = village.world_mut().resource_mut::<Census>().unwrap();
        let ground = census.ground_of_mut(0).unwrap();
        for name in &names {
            ground.set_door_open(name, false);
        }
        ground.set_door_open(&names[0], true);
    }
    view.sync(&village, &mut scene, 0.1);
    assert_eq!(closed(&village), names.len() - 1);
    assert_eq!(on_layer(&scene, DOORS_LAYER).len(), names.len() - 1);
}

/// Inside the inn the view shows the inn's own map, in its own colours, and nothing of the
/// village's ground.
#[test]
fn inside_a_big_building_the_view_shows_its_own_map() {
    let (mut village, mut scene, mut view) = drawn();
    let (inn_map, entrance) = {
        let census = village.world().resource::<Census>().unwrap();
        let link = census
            .links()
            .iter()
            .find(|link| link.building == "inn")
            .expect("the inn's door");
        link.inside
    };
    let player = village.player();
    village
        .world_mut()
        .get_mut::<Standing>(player)
        .unwrap()
        .cross(inn_map, (entrance.0 as f32 + 0.5, entrance.1 as f32 + 0.5));
    view.sync(&village, &mut scene, 0.1);
    let inn = &village.maps()[usize::from(inn_map)].1;
    let inn_swatches: Vec<_> = inn
        .grounds()
        .iter()
        .map(|ground| swatch_texture(&ground.name).unwrap())
        .collect();
    let tiles = on_layer(&scene, GROUND_LAYER);
    assert!(!tiles.is_empty());
    for item in &tiles {
        let Visual::Sprite(sprite) = &item.visual else {
            panic!("a tile is a sprite");
        };
        assert!(
            inn_swatches.contains(&sprite.texture),
            "{:?}",
            sprite.texture
        );
    }
    // The village's buildings aren't drawn inside: no walls, roofs or doors of theirs.
    assert!(on_layer(&scene, WALLS_LAYER).is_empty());
    assert!(on_layer(&scene, ROOFS_LAYER).is_empty());
}

// --- the figures (the walkable village, map build 8, fifth part) ---

use engine_render::scene::Rect;
use minds_village::figures::{FIGURE_SIZE, Facing, facing_of, walk_frame};
use minds_village::map_view::{FIGURES_LAYER, SHADOWS_LAYER, TRAVELLER_TEXTURE, traveller_cell};
use minds_village::plan::FIGURE;
use minds_village::show::{FIGURES_TEXTURE, SHADOWS_TEXTURE, dot_color, figure_cell};

/// Where a figure's feet are drawn, in world units: its standing's place, a tile a cell.
fn feet(village: &Village, standing: Standing) -> (f64, f64) {
    let tile = f64::from(village.maps()[usize::from(standing.map())].1.tile());
    (
        f64::from(standing.at().0) * tile,
        f64::from(standing.at().1) * tile,
    )
}

fn sprite_of(item: &DrawItem) -> engine_render::scene::Sprite {
    match &item.visual {
        Visual::Sprite(sprite) => *sprite,
        other => panic!("a figure is a sprite, not {other:?}"),
    }
}

fn origin(item: &DrawItem) -> (f64, f64) {
    item.transform.apply((0.0, 0.0))
}

/// Every villager on the player's map, and the player, stands as its figure with its feet at its
/// place, a villager tinted by its fear of the mill as on the plan, each with a shadow under it.
/// Those on another map are not drawn.
#[test]
fn the_villagers_and_the_player_stand_as_their_figures_where_they_are() {
    let (village, scene, _) = drawn();
    let figures = on_layer(&scene, FIGURES_LAYER);
    let mill = village.region("mill");
    let mut shown = 0;
    for villager in village.villagers() {
        let standing = *village.world().get::<Standing>(villager.entity).unwrap();
        assert_eq!(standing.map(), 0, "nobody starts inside");
        let at = feet(&village, standing);
        let drawn: Vec<&DrawItem> = figures
            .iter()
            .filter(|item| {
                let (x, y) = origin(item);
                (x - at.0).abs() < 1.0e-6 && (y - at.1).abs() < 1.0e-6
            })
            .filter(|item| sprite_of(item).texture.0 == FIGURES_TEXTURE)
            .collect();
        // One who starts in a house (isabel, in house_5) is under its roof, and not drawn.
        let map = village_map(&village);
        let (cell_x, cell_y) = (
            standing.at().0.floor() as u32,
            standing.at().1.floor() as u32,
        );
        let roofed = small_buildings(map).into_iter().any(|index| {
            let thing = &map.things()[index];
            cell_x >= thing.at.0
                && cell_y >= thing.at.1
                && cell_x < thing.at.0 + thing.size.0
                && cell_y < thing.at.1 + thing.size.1
        });
        if roofed {
            assert!(drawn.is_empty(), "{} is under a roof", villager.name);
            continue;
        }
        assert_eq!(drawn.len(), 1, "{}", villager.name);
        let sprite = sprite_of(drawn[0]);
        assert_eq!(
            sprite.source,
            figure_cell(villager.figure),
            "{}",
            villager.name
        );
        assert_eq!(sprite.size, FIGURE);
        assert_eq!(sprite.anchor, (0.5, 1.0));
        let fear = (-village.feeling(villager.entity, mill)).max(0.0);
        assert_eq!(sprite.tint, dot_color(fear), "{}", villager.name);
        shown += 1;
    }
    // The player, as the traveller.
    let player = figures
        .iter()
        .filter(|item| sprite_of(item).texture.0 == TRAVELLER_TEXTURE)
        .collect::<Vec<_>>();
    assert_eq!(player.len(), 1);
    let at = feet(&village, player_standing(&village));
    assert!((origin(player[0]).0 - at.0).abs() < 1.0e-6);
    assert!((origin(player[0]).1 - at.1).abs() < 1.0e-6);
    assert_eq!(figures.len(), shown + 1);
    // A shadow under each, at its feet.
    let shadows = on_layer(&scene, SHADOWS_LAYER);
    assert_eq!(shadows.len(), figures.len());
    for shadow in &shadows {
        assert_eq!(sprite_of(shadow).texture.0, SHADOWS_TEXTURE);
        let (x, y) = origin(shadow);
        assert!(
            figures.iter().any(|item| origin(item) == (x, y)),
            "a shadow at {x}, {y} with no figure"
        );
    }
}

/// Those on another map aren't drawn: a villager carried into the inn leaves the village's view.
#[test]
fn a_villager_on_another_map_is_not_drawn() {
    let (mut village, mut scene, mut view) = drawn();
    let before = on_layer(&scene, FIGURES_LAYER).len();
    let entity = village.villagers()[0].entity;
    village
        .world_mut()
        .get_mut::<Standing>(entity)
        .unwrap()
        .cross(1, (2.5, 2.5));
    view.sync(&village, &mut scene, 0.1);
    assert_eq!(on_layer(&scene, FIGURES_LAYER).len(), before - 1);
}

/// A villager in a house is under its roof and not drawn, until the player goes in too.
#[test]
fn a_villager_under_a_roof_is_hidden_until_the_player_is_inside_too() {
    let (mut village, mut scene, mut view) = drawn();
    let map = village_map(&village).clone();
    let house = &map.things()[small_buildings(&map)[0]];
    let inside = (house.at.0 as f32 + 0.5, house.at.1 as f32 + 0.5);
    let entity = village.villagers()[0].entity;
    village
        .world_mut()
        .get_mut::<Standing>(entity)
        .unwrap()
        .stand(inside);
    view.sync(&village, &mut scene, 0.1);
    let at = feet(&village, *village.world().get::<Standing>(entity).unwrap());
    let shown = |scene: &Scene| {
        on_layer(scene, FIGURES_LAYER)
            .iter()
            .any(|item| origin(item) == at)
    };
    assert!(!shown(&scene), "hidden under {}'s roof", house.name);
    let (door_x, door_y) = house.door_cell().unwrap();
    let player = village.player();
    village
        .world_mut()
        .get_mut::<Standing>(player)
        .unwrap()
        .stand((door_x as f32 + 0.5, door_y as f32 + 0.5));
    view.sync(&village, &mut scene, 0.2);
    assert!(shown(&scene), "seen with the roof lifted");
}

/// The player is drawn as the traveller's frame for the way it faces: the passing frame while
/// it stands still, and the walk's frames, an eighth of a second each, while it walks.
#[test]
fn the_player_faces_its_way_and_walks_in_frames() {
    let (mut village, mut scene, mut view) = drawn();
    let source = |scene: &Scene| {
        let figures = on_layer(scene, FIGURES_LAYER);
        let player = figures
            .iter()
            .find(|item| sprite_of(item).texture.0 == TRAVELLER_TEXTURE)
            .expect("the player");
        sprite_of(player)
    };
    let standing = player_standing(&village);
    let still = source(&scene);
    assert_eq!(
        still.source,
        traveller_cell(facing_of(standing.facing()), walk_frame(None))
    );
    assert_eq!(still.size, FIGURE);
    assert_eq!(still.anchor, (0.5, 1.0));
    // Walking west a little each step: from the first step on it shows the walk.
    let player = village.player();
    for (step, seconds) in [(0, 0.2), (1, 0.3), (2, 0.4)] {
        {
            let stands = village.world_mut().get_mut::<Standing>(player).unwrap();
            let (x, y) = stands.at();
            stands.face((-1.0, 0.0));
            stands.stand((x - 0.2, y));
        }
        view.sync(&village, &mut scene, seconds);
        let walking = seconds - 0.2;
        assert_eq!(
            source(&scene).source,
            traveller_cell(Facing::West, walk_frame(Some(walking))),
            "step {step}"
        );
    }
    // Stopped: the passing frame, still facing west.
    view.sync(&village, &mut scene, 0.5);
    assert_eq!(source(&scene).source, traveller_cell(Facing::West, 1));
}

/// Where a frame of the traveller is in its texture: a figure's size, a row a facing and a
/// column a frame.
#[test]
fn a_traveller_frame_is_its_cell_of_the_sheet() {
    let cell = traveller_cell(Facing::West, 3);
    assert_eq!(
        cell,
        Rect {
            x: f64::from(FIGURE_SIZE.0) * 3.0,
            y: f64::from(FIGURE_SIZE.1) * 2.0,
            width: f64::from(FIGURE_SIZE.0),
            height: f64::from(FIGURE_SIZE.1),
        }
    );
}

/// Figures are drawn back to front down the map: their layer sorts by how far down each stands,
/// along (0, -1), since the biggest key draws first and the engine's y points down.
#[test]
fn the_figures_are_sorted_down_the_map() {
    let (_, scene, _) = drawn();
    let sorts = scene.sorting();
    assert!(
        sorts
            .iter()
            .any(|sort| sort.layers.contains(&FIGURES_LAYER) && sort.axis == (0.0, -1.0)),
        "{sorts:?}"
    );
}
