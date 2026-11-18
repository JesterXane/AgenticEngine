//! The walkable village, map build 8: the map view (`DECISIONS.md`, Nov 16, "map build 8, the
//! village on the map" and "the map view"). The ground in plain colours until the art, the
//! buildings with their walls, doors and roofs, and the view close in on the player, at 480 by
//! 270 art pixels, each four screen pixels. Checked through the scene, as the plan's tests are.

use engine_map::Map;
use engine_minds::senses::Census;
use engine_minds::standing::Standing;
use engine_render::scene::{DrawItem, Scene, Visual};
use minds_village::map_view::{
    DOORS_LAYER, GROUND_LAYER, MapView, Marks, ROOFS_LAYER, VIEW_TILES, WALLS_LAYER, ZOOM,
    ground_color,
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
    view.sync(&village, &mut scene, 0.0, &Marks::default());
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

/// The view puts the player in the middle of the open area left of the buttons and panel (Nov 18,
/// "Centre on the open area"): 1,340 screen pixels, 10.47 tiles, across and the whole height
/// down, kept within the map's edges. The map stops at the buttons (Nov 18, "Map stops at the
/// buttons"), so the open area is the whole view and reaches the map's right edge. A map narrower
/// than the open area sits in its middle.
#[test]
fn the_player_is_centred_in_the_open_area() {
    use minds_village::map_view::{OPEN_TILES, view_corner};
    assert_eq!(OPEN_TILES, 10.46875);
    // In the middle of the village: the player at the open area's middle.
    let corner = view_corner((128.0, 96.0), (256, 192));
    assert_eq!(corner, (128.0 - 10.46875 / 2.0, 96.0 - 8.4375 / 2.0));
    let screen_x = (128.0 - corner.0) * 32.0 * ZOOM as f32;
    assert_eq!(screen_x, 670.0, "half of 1,340");
    // At either edge the open area stops at the map.
    assert_eq!(view_corner((1.0, 96.0), (256, 192)).0, 0.0);
    assert_eq!(view_corner((255.0, 96.0), (256, 192)).0, 256.0 - 10.46875);
    // A small inside sits in the middle of the open area.
    assert_eq!(
        view_corner((3.0, 3.0), (8, 6)),
        ((8.0 - 10.46875) / 2.0, (6.0 - 8.4375) / 2.0)
    );
}

/// The view is close in on the player, four screen pixels an art pixel, its corner where
/// `view_corner` puts it.
#[test]
fn the_view_follows_the_player_four_times_over() {
    let (village, scene, view) = drawn();
    assert_eq!(ZOOM, 4.0);
    assert_eq!(VIEW_TILES, (15.0, 8.4375));
    let standing = player_standing(&village);
    let map = village_map(&village);
    let corner = minds_village::map_view::view_corner(standing.at(), (map.cols(), map.rows()));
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

/// The ground is drawn from its art, only near the view: the cell under the player is one of its
/// ground's pieces (map build 7; its plain colour before), and no more is drawn than the chunks the
/// view touches.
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
    // Any of its variants' pieces (decided Nov 17, "Variants scattered").
    let pieces: Vec<_> = (0..64u8)
        .filter_map(|at| {
            minds_village::map_view::ground_tile_texture(
                &ground.name,
                u32::from(at / 16),
                0,
                at % 16,
            )
        })
        .collect();
    assert!(pieces.contains(&sprite.texture), "{}", ground.name);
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
    view.sync(&village, &mut scene, 0.1, &Marks::default());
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
    view.sync(&village, &mut scene, 0.1, &Marks::default());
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
    view.sync(&village, &mut scene, 0.1, &Marks::default());
    let inn = &village.maps()[usize::from(inn_map)].1;
    // Its own grounds' pieces, in any frame (map build 7: every ground has its pixel art).
    let inn_swatches: Vec<_> = inn
        .grounds()
        .iter()
        .flat_map(|ground| {
            (0..16).flat_map(move |at| {
                let (variant, frame) = (at / 4, at % 4);
                (0..16).filter_map(move |piece| {
                    minds_village::map_view::ground_tile_texture(
                        &ground.name,
                        variant,
                        frame,
                        piece,
                    )
                })
            })
        })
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
use minds_village::figures::{Facing, PIXEL_SIZE, facing_of, walk_frame};
use minds_village::map_view::{
    FIGURE_SHADOW_TEXTURE, FIGURES_LAYER, SHADOWS_LAYER, TRAVELLER_TEXTURE, VILLAGERS_TEXTURE,
    traveller_cell, villager_cell, villager_sheet,
};
use minds_village::plan::FIGURE;
use minds_village::show::dot_color;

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
/// place, a villager in its pixel figure's frame for the way it faces (map build 7) tinted by its
/// fear of the mill as on the plan, each with a hard ellipse of shadow at its feet. Those on
/// another map are not drawn.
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
            .filter(|item| sprite_of(item).texture.0 == VILLAGERS_TEXTURE)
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
            villager_cell(
                villager_sheet(&villager.name).expect("every villager has a sheet"),
                facing_of(standing.facing()),
                walk_frame(None)
            ),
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
        assert_eq!(sprite_of(shadow).texture.0, FIGURE_SHADOW_TEXTURE);
        assert_eq!(
            sprite_of(shadow).anchor,
            (0.5, 0.5),
            "its middle at the feet"
        );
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
    view.sync(&village, &mut scene, 0.1, &Marks::default());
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
    view.sync(&village, &mut scene, 0.1, &Marks::default());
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
    view.sync(&village, &mut scene, 0.2, &Marks::default());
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
        view.sync(&village, &mut scene, seconds, &Marks::default());
        let walking = seconds - 0.2;
        assert_eq!(
            source(&scene).source,
            traveller_cell(Facing::West, walk_frame(Some(walking))),
            "step {step}"
        );
    }
    // Stopped: the passing frame, still facing west.
    view.sync(&village, &mut scene, 0.5, &Marks::default());
    assert_eq!(source(&scene).source, traveller_cell(Facing::West, 1));
}

/// Where a frame of the traveller is in its texture: a pixel figure's size (map build 7), a row
/// a facing and a column a frame.
#[test]
fn a_traveller_frame_is_its_cell_of_the_sheet() {
    let cell = traveller_cell(Facing::West, 3);
    assert_eq!(
        cell,
        Rect {
            x: f64::from(PIXEL_SIZE.0) * 3.0,
            y: f64::from(PIXEL_SIZE.1) * 2.0,
            width: f64::from(PIXEL_SIZE.0),
            height: f64::from(PIXEL_SIZE.1),
        }
    );
}

/// Where a villager's frame is in the villagers' texture: each villager has a sheet of its own
/// (Nov 18, "A build per villager"), in the people document's order, ten sheets a row, each laid
/// out as the traveller's.
#[test]
fn a_villager_frame_is_its_cell_of_the_villagers_sheet() {
    use minds_village::map_view::SHEETS_ACROSS;
    let (width, height) = (f64::from(PIXEL_SIZE.0), f64::from(PIXEL_SIZE.1));
    assert_eq!(SHEETS_ACROSS, 10);
    assert_eq!(
        villager_cell(12, Facing::North, 2),
        Rect {
            x: width * (4.0 * 2.0 + 2.0),
            y: height * (4.0 * 1.0 + 1.0),
            width,
            height,
        }
    );
    assert_eq!(villager_cell(0, Facing::South, 0).y, 0.0);
    // Every villager has its own sheet, in the people document's order.
    let people = minds_village::sim::people();
    assert_eq!(people.len(), 50);
    for (at, (name, _)) in people.iter().enumerate() {
        assert_eq!(villager_sheet(name), Some(at), "{name}");
    }
    assert_eq!(villager_sheet("nobody"), None);
}

/// A villager who moves is drawn walking: its facing's frames while it moves, an eighth of a
/// second each, and the passing frame once it stands still, still facing its way.
#[test]
fn a_villager_faces_its_way_and_walks_in_frames() {
    let (mut village, mut scene, mut view) = drawn();
    // The first villager drawn in the open.
    let figures = on_layer(&scene, FIGURES_LAYER);
    let (entity, figure, at) = village
        .villagers()
        .iter()
        .find_map(|villager| {
            let standing = *village.world().get::<Standing>(villager.entity).unwrap();
            let at = feet(&village, standing);
            figures.iter().any(|item| origin(item) == at).then_some((
                villager.entity,
                villager_sheet(&villager.name).unwrap(),
                at,
            ))
        })
        .expect("a villager in the open");
    let _ = at;
    let source = |scene: &Scene, village: &Village| {
        let standing = *village.world().get::<Standing>(entity).unwrap();
        let at = feet(village, standing);
        let figures = on_layer(scene, FIGURES_LAYER);
        let item = figures
            .iter()
            .find(|item| {
                let (x, y) = origin(item);
                (x - at.0).abs() < 1.0e-6 && (y - at.1).abs() < 1.0e-6
            })
            .expect("the villager");
        sprite_of(item).source
    };
    for (step, seconds) in [(0, 0.2), (1, 0.3), (2, 0.4)] {
        {
            let stands = village.world_mut().get_mut::<Standing>(entity).unwrap();
            let (x, y) = stands.at();
            stands.face((0.0, -1.0));
            stands.stand((x, y - 0.2));
        }
        view.sync(&village, &mut scene, seconds, &Marks::default());
        assert_eq!(
            source(&scene, &village),
            villager_cell(figure, Facing::North, walk_frame(Some(seconds - 0.2))),
            "step {step}"
        );
    }
    view.sync(&village, &mut scene, 0.5, &Marks::default());
    assert_eq!(
        source(&scene, &village),
        villager_cell(figure, Facing::North, 1)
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

// --- the markings (the walkable village, map build 8, sixth part) ---

use engine_minds::geography::RegionId;
use engine_minds_overlay::heat::heat_color;
use minds_village::map_view::{
    ACTS_LAYER, CASINGS_LAYER, RING_EDGE_LAYER, RING_LAYER, WASH_LAYER, ZOOM as MAP_ZOOM,
};
use minds_village::show::{ActKind, ActLine, act_color, casing_color};

/// Two villagers who stand on the village's map and under no roof, by their place in the list.
fn two_in_the_open(village: &Village) -> (usize, usize) {
    let map = village_map(village);
    let open: Vec<usize> = village
        .villagers()
        .iter()
        .enumerate()
        .filter(|(_, villager)| {
            let stands = village.world().get::<Standing>(villager.entity).unwrap();
            let (x, y) = (stands.at().0.floor() as u32, stands.at().1.floor() as u32);
            !small_buildings(map).into_iter().any(|index| {
                let thing = &map.things()[index];
                x >= thing.at.0
                    && y >= thing.at.1
                    && x < thing.at.0 + thing.size.0
                    && y < thing.at.1 + thing.size.1
            })
        })
        .map(|(at, _)| at)
        .collect();
    (open[0], open[1])
}

/// The middle of a villager's figure, where its lines and its ring are.
fn middle(village: &Village, at: usize) -> (f64, f64) {
    let standing = *village
        .world()
        .get::<Standing>(village.villagers()[at].entity)
        .unwrap();
    let (x, y) = feet(village, standing);
    (x, y - FIGURE.1 / 2.0)
}

/// An act between two villagers is a line in its kind's colour from the middle of the one doing
/// it to the middle of the other, over a dark casing, as thick on the screen as on the plan.
#[test]
fn an_act_between_two_villagers_is_a_line_between_them() {
    let (village, mut scene, mut view) = drawn();
    let (from, to) = two_in_the_open(&village);
    let acts = [ActLine {
        from,
        to,
        kind: ActKind::Quarrel,
    }];
    view.sync(
        &village,
        &mut scene,
        0.1,
        &Marks {
            acts: &acts,
            ..Marks::default()
        },
    );
    let lines = on_layer(&scene, ACTS_LAYER);
    let casings = on_layer(&scene, CASINGS_LAYER);
    assert_eq!(lines.len(), 1);
    assert_eq!(casings.len(), 1);
    let line = sprite_of(&lines[0]);
    assert_eq!(line.tint, act_color(ActKind::Quarrel));
    assert_eq!(sprite_of(&casings[0]).tint, casing_color());
    // Four screen pixels thick at zoom 4: one world unit.
    assert_eq!(line.size.1 * MAP_ZOOM, 4.0);
    let (a, b) = (middle(&village, from), middle(&village, to));
    let start = origin(&lines[0]);
    assert!(
        (start.0 - a.0).abs() < 1.0e-6 && (start.1 - a.1).abs() < 1.0e-6,
        "{start:?} {a:?}"
    );
    let end = lines[0].transform.apply((line.size.0, 0.0));
    assert!(
        (end.0 - b.0).abs() < 1.0e-3 && (end.1 - b.1).abs() < 1.0e-3,
        "{end:?} {b:?}"
    );
    // With no act, no line.
    view.sync(&village, &mut scene, 0.2, &Marks::default());
    assert!(on_layer(&scene, ACTS_LAYER).is_empty());
    assert!(on_layer(&scene, CASINGS_LAYER).is_empty());
}

/// The opened villager has the plan's ring round its middle, over a dark edge.
#[test]
fn the_opened_villager_has_a_ring() {
    let (village, mut scene, mut view) = drawn();
    assert!(on_layer(&scene, RING_LAYER).is_empty());
    let (open, _) = two_in_the_open(&village);
    view.sync(
        &village,
        &mut scene,
        0.1,
        &Marks {
            open: Some(open),
            ..Marks::default()
        },
    );
    let rings = on_layer(&scene, RING_LAYER);
    let edges = on_layer(&scene, RING_EDGE_LAYER);
    assert_eq!((rings.len(), edges.len()), (1, 1));
    let at = middle(&village, open);
    assert_eq!(origin(&rings[0]), at);
    assert_eq!(origin(&edges[0]), at);
}

/// The place washes: each named place's cells tinted by the heatmap's feeling about it, in the
/// overlay's colours; a place with no feeling isn't washed.
#[test]
fn a_place_is_washed_by_how_it_is_felt_about() {
    let (village, mut scene, mut view) = drawn();
    assert!(on_layer(&scene, WASH_LAYER).is_empty());
    let (mill, market) = (village.region("mill"), village.region("market"));
    let heat: [(RegionId, f32); 2] = [(mill, -0.8), (market, 0.4)];
    view.sync(
        &village,
        &mut scene,
        0.1,
        &Marks {
            heat: &heat,
            ..Marks::default()
        },
    );
    let washes = on_layer(&scene, WASH_LAYER);
    let map = village_map(&village);
    let tile = f64::from(map.tile());
    // The cells each wash covers, by its colour.
    let mut covered: Vec<(u32, u32, bool)> = Vec::new();
    for wash in &washes {
        let sprite = sprite_of(wash);
        let feared = sprite.tint == heat_color(Some(-0.8));
        assert!(
            feared || sprite.tint == heat_color(Some(0.4)),
            "{:?}",
            sprite.tint
        );
        let (x, y) = origin(wash);
        let (cell_x, cell_y) = ((x / tile).round() as u32, (y / tile).round() as u32);
        assert_eq!(sprite.size.1, tile);
        for along in 0..(sprite.size.0 / tile).round() as u32 {
            covered.push((cell_x + along, cell_y, feared));
        }
    }
    let mill_area = map.area_named("mill").unwrap();
    let market_area = map.area_named("market").unwrap();
    let mut expected: Vec<(u32, u32, bool)> = Vec::new();
    for y in 0..map.rows() {
        for x in 0..map.cols() {
            match map.area_at(x, y) {
                Some(area) if area == mill_area => expected.push((x, y, true)),
                Some(area) if area == market_area => expected.push((x, y, false)),
                _ => {}
            }
        }
    }
    covered.sort_unstable();
    expected.sort_unstable();
    assert_eq!(covered, expected);
}

/// A small building's roof lifts while its door is open, so whoever is inside shows from the yard
/// (decided Nov 17, "Lift the roof when open"); shut, the roof is on again and they are hidden.
#[test]
fn a_small_buildings_roof_lifts_while_its_door_is_open() {
    let (mut village, mut scene, mut view) = drawn();
    let map = village_map(&village).clone();
    let small = small_buildings(&map);
    let house = map.things()[small[0]].clone();
    let names: Vec<String> = small
        .iter()
        .map(|&index| map.things()[index].name.clone())
        .collect();
    let set_door = |village: &mut Village, open: bool| {
        let census = village.world_mut().resource_mut::<Census>().unwrap();
        let ground = census.ground_of_mut(0).unwrap();
        for name in &names {
            ground.set_door_open(name, false);
        }
        ground.set_door_open(&house.name, open);
    };
    let entity = village.villagers()[0].entity;
    village
        .world_mut()
        .get_mut::<Standing>(entity)
        .unwrap()
        .stand((house.at.0 as f32 + 0.5, house.at.1 as f32 + 0.5));
    // The player stays in the market, outside every house.
    set_door(&mut village, false);
    view.sync(&village, &mut scene, 0.1, &Marks::default());
    let at = feet(&village, *village.world().get::<Standing>(entity).unwrap());
    let shown = |scene: &Scene| {
        on_layer(scene, FIGURES_LAYER)
            .iter()
            .any(|item| origin(item) == at)
    };
    let roofs = on_layer(&scene, ROOFS_LAYER).len();
    assert!(!shown(&scene), "hidden under {}'s roof", house.name);
    set_door(&mut village, true);
    view.sync(&village, &mut scene, 0.2, &Marks::default());
    assert_eq!(
        on_layer(&scene, ROOFS_LAYER).len(),
        roofs - 1,
        "{}",
        house.name
    );
    assert!(shown(&scene), "seen with the door open");
    set_door(&mut village, false);
    view.sync(&village, &mut scene, 0.3, &Marks::default());
    assert_eq!(on_layer(&scene, ROOFS_LAYER).len(), roofs);
    assert!(!shown(&scene), "hidden again with the door shut");
}

// --- the sound mark (decided Nov 17, "A sound mark at the door") ---

use minds_village::map_view::{SOUND_EDGE_LAYER, SOUND_LAYER};
use minds_village::sim::{SOUND_SECONDS, Sound};

/// A loud act the player heard is a ring in the act's colour where it is heard from, over a dark
/// edge, growing and fading over its two seconds; one heard on another map isn't drawn, nor one
/// no longer kept.
#[test]
fn a_sound_heard_is_a_ring_where_it_is_heard_from() {
    let (village, mut scene, mut view) = drawn();
    assert!(on_layer(&scene, SOUND_LAYER).is_empty());
    let player = player_standing(&village).at();
    let at = (player.0 + 1.5, player.1 - 1.0);
    let sounds = [
        Sound {
            map: 0,
            at,
            action: "quarrel".into(),
            seconds: 0.0,
        },
        Sound {
            map: 1,
            at,
            action: "quarrel".into(),
            seconds: 0.0,
        },
    ];
    let heard = |seconds: f64, view: &mut MapView, scene: &mut Scene| {
        view.sync(
            &village,
            scene,
            seconds,
            &Marks {
                sounds: &sounds,
                ..Marks::default()
            },
        );
    };
    heard(0.2, &mut view, &mut scene);
    let rings = on_layer(&scene, SOUND_LAYER);
    let edges = on_layer(&scene, SOUND_EDGE_LAYER);
    assert_eq!((rings.len(), edges.len()), (1, 1));
    let tile = f64::from(village_map(&village).tile());
    let place = (f64::from(at.0) * tile, f64::from(at.1) * tile);
    assert_eq!(origin(&rings[0]), place);
    assert_eq!(origin(&edges[0]), place);
    let early = sprite_of(&rings[0]);
    let colour = act_color(ActKind::Quarrel);
    assert_eq!(
        (early.tint.r, early.tint.g, early.tint.b),
        (colour.r, colour.g, colour.b)
    );
    assert_eq!(sprite_of(&edges[0]).tint.r, casing_color().r);
    heard(SOUND_SECONDS - 0.2, &mut view, &mut scene);
    let late = sprite_of(&on_layer(&scene, SOUND_LAYER)[0]);
    assert!(late.size.0 > early.size.0, "it grows");
    assert!(late.tint.a < early.tint.a, "it fades");
    // Kept no longer: no ring.
    view.sync(&village, &mut scene, SOUND_SECONDS + 0.2, &Marks::default());
    assert!(on_layer(&scene, SOUND_LAYER).is_empty());
    assert!(on_layer(&scene, SOUND_EDGE_LAYER).is_empty());
}

// --- an inside's entrance (decided Nov 17, "Draw it, as outside") ---

/// On an inside's map the entrance is a gap in the wall, the floor carried through it, with the
/// door drawn across it while the building's door is shut, as the village's map draws a door.
#[test]
fn an_insides_entrance_is_a_gap_with_its_door_drawn_while_shut() {
    let (mut village, mut scene, mut view) = drawn();
    let inn = village
        .maps()
        .iter()
        .position(|(name, _)| *name == "inn")
        .unwrap() as u8;
    let entrance = village.maps()[usize::from(inn)].1.entrance().unwrap();
    assert_eq!(entrance.side, engine_map::Side::South);
    let tile = f64::from(village.maps()[usize::from(inn)].1.tile());
    let player = village.player();
    let mut standing = *village.world().get::<Standing>(player).unwrap();
    standing.cross(
        inn,
        (entrance.at.0 as f32 + 0.5, entrance.at.1 as f32 - 2.5),
    );
    *village.world_mut().get_mut::<Standing>(player).unwrap() = standing;
    let set_door = |village: &mut Village, open: bool| {
        let census = village.world_mut().resource_mut::<Census>().unwrap();
        census.ground_of_mut(0).unwrap().set_door_open("inn", open);
    };
    // The door lies along the entrance cell's south edge.
    let door_at = (
        f64::from(entrance.at.0) * tile - 1.0,
        f64::from(entrance.at.1 + 1) * tile - 1.0,
    );
    set_door(&mut village, false);
    view.sync(&village, &mut scene, 0.1, &Marks::default());
    let doors = on_layer(&scene, DOORS_LAYER);
    assert_eq!(doors.len(), 1, "the shut door across the entrance");
    let at = origin(&doors[0]);
    assert!(
        (at.0 - door_at.0).abs() < 2.0 && (at.1 - door_at.1).abs() < 2.0,
        "{at:?} {door_at:?}"
    );
    // The gap: the wall cell beyond the entrance is drawn as the inside's floor, its planks from
    // the floor's own pieces, with no plain block over it (Nov 18, "The floor through the gap").
    let gap = (
        f64::from(entrance.at.0) * tile,
        f64::from(entrance.at.1 + 1) * tile,
    );
    let floor: Vec<u32> = (0..4)
        .flat_map(|variant| {
            (0..16).map(move |piece| {
                minds_village::map_view::ground_tile_texture("floor", variant, 0, piece)
                    .unwrap()
                    .0
            })
        })
        .collect();
    let ground_at_gap: Vec<u32> = on_layer(&scene, minds_village::map_view::GROUND_LAYER)
        .iter()
        .filter(|item| origin(item) == gap)
        .map(|item| sprite_of(item).texture.0)
        .collect();
    assert!(!ground_at_gap.is_empty(), "the gap's ground is drawn");
    assert!(
        ground_at_gap.iter().all(|id| floor.contains(id)),
        "the gap is the floor's own pieces: {ground_at_gap:?}"
    );
    assert!(
        !on_layer(&scene, minds_village::map_view::THINGS_LAYER)
            .iter()
            .any(|item| origin(item) == gap),
        "no plain block over the gap"
    );
    set_door(&mut village, true);
    view.sync(&village, &mut scene, 0.2, &Marks::default());
    assert!(on_layer(&scene, DOORS_LAYER).is_empty(), "open: no door");
}

// --- the ground's pixel art (map build 7, "Generated, then pixelled") ---

/// A ground with a kept sheet is drawn from it: its 16 pieces, each a texture of its own cut from
/// the sheet; the textures the showcase loads include them; grass on the village's map is drawn
/// from its pieces, not its placeholder colour.
#[test]
fn a_ground_with_a_sheet_is_drawn_from_its_pieces() {
    use engine_render::image::Image;
    use engine_render::scene::Visual as Drawn;
    use minds_village::map_view::{ground_tile_images, ground_tile_texture};
    let images = ground_tile_images();
    // Grass is still: 16 pieces, one frame each, 32 pixels square.
    let grass: Vec<u32> = (0..16)
        .map(|piece| {
            ground_tile_texture("grass", 0, 0, piece)
                .expect("grass has a sheet")
                .0
        })
        .collect();
    for id in &grass {
        let (_, image) = images.iter().find(|(at, _)| at.0 == *id).expect("loaded");
        assert_eq!(image.size(), (32, 32));
    }
    let sheet = Image::decode_png(include_bytes!("../assets/tiles/grass.png")).unwrap();
    let (_, whole) = images.iter().find(|(at, _)| at.0 == grass[15]).unwrap();
    for y in 0..32u32 {
        let row =
            &sheet.rgba()[((y * 512 + 15 * 32) * 4) as usize..((y * 512 + 16 * 32) * 4) as usize];
        assert_eq!(
            &whole.rgba()[(y * 32 * 4) as usize..((y + 1) * 32 * 4) as usize],
            row
        );
    }
    assert_eq!(ground_tile_texture("lava", 0, 0, 0), None);
    // The village's grass cells are drawn from those pieces, with the player standing on grass.
    let (mut village, mut scene, mut view) = drawn();
    let map = village_map(&village).clone();
    let grass_index = map
        .grounds()
        .iter()
        .position(|ground| ground.name == "grass")
        .unwrap() as u8;
    let on_grass = (0..map.rows())
        .flat_map(|y| (0..map.cols()).map(move |x| (x, y)))
        .find(|&(x, y)| x > 10 && y > 10 && map.ground_at(x, y) == Some(grass_index))
        .unwrap();
    let player = village.player();
    village
        .world_mut()
        .get_mut::<Standing>(player)
        .unwrap()
        .stand((on_grass.0 as f32 + 0.5, on_grass.1 as f32 + 0.5));
    view.sync(&village, &mut scene, 0.1, &Marks::default());
    let textures: Vec<u32> = on_layer(&scene, GROUND_LAYER)
        .iter()
        .filter_map(|item| match &item.visual {
            Drawn::Sprite(sprite) => Some(sprite.texture.0),
            _ => None,
        })
        .collect();
    assert!(
        textures.iter().any(|id| grass.contains(id)),
        "grass is drawn from its art"
    );
    let loaded: Vec<u32> = minds_village::show::textures()
        .unwrap()
        .iter()
        .map(|(id, _)| id.0)
        .collect();
    assert!(grass.iter().all(|id| loaded.contains(id)));
}

/// Every ground on the village's five maps has its pixel art now (map build 7): none is left in
/// its placeholder colour; water and the ford move in four frames, the rest are still.
#[test]
fn every_ground_has_its_pixel_art() {
    use minds_village::map_view::ground_tile_texture;
    let village = Village::on_maps(1);
    for (name, map) in village.maps() {
        for ground in map.grounds() {
            assert!(
                ground_tile_texture(&ground.name, 0, 0, 15).is_some(),
                "{name}: {} has no sheet",
                ground.name
            );
            let moving = matches!(ground.name.as_str(), "water" | "ford");
            assert_eq!(
                ground_tile_texture(&ground.name, 0, 3, 15).is_some()
                    && minds_village::map_view::ground_tile_images()
                        .iter()
                        .any(|(id, _)| Some(*id) == ground_tile_texture(&ground.name, 0, 3, 15)),
                moving,
                "{}",
                ground.name
            );
        }
    }
}

/// The grass in view is drawn from more than one of its four variants, so its repeat is broken
/// up (decided Nov 17, "Variants scattered").
#[test]
fn the_grass_in_view_mixes_its_variants() {
    use minds_village::map_view::ground_tile_texture;
    let (mut village, mut scene, mut view) = drawn();
    let player = village.player();
    village
        .world_mut()
        .get_mut::<Standing>(player)
        .unwrap()
        .stand((122.5, 72.5));
    view.sync(&village, &mut scene, 0.1, &Marks::default());
    let mut used = std::collections::BTreeSet::new();
    for item in on_layer(&scene, GROUND_LAYER) {
        let Visual::Sprite(sprite) = &item.visual else {
            continue;
        };
        for variant in 0..4 {
            if (0..16).any(|piece| {
                ground_tile_texture("grass", variant, 0, piece) == Some(sprite.texture)
            }) {
                used.insert(variant);
            }
        }
    }
    assert!(used.len() >= 3, "{used:?}");
}

/// Each building's roof is drawn whole from its own picture, its footprint's size, made from its
/// material's sheet: thatch on the houses, striped canvas on the stalls, timber shingles on the
/// four big buildings (decided Nov 17, "A texture per material").
#[test]
fn each_roof_is_its_buildings_own_picture_in_its_material() {
    use minds_village::map_view::{roof_images, roof_material, roof_texture};
    let (village, scene, _) = drawn();
    let map = village_map(&village);
    let images: std::collections::HashMap<_, _> = roof_images().into_iter().collect();
    let roofs = on_layer(&scene, ROOFS_LAYER);
    let mut materials = std::collections::BTreeMap::new();
    for (index, thing) in map.things().iter().enumerate() {
        if thing.inside.is_none() {
            continue;
        }
        let texture = roof_texture(0, index);
        let image = images.get(&texture).expect("a roof picture");
        assert_eq!(
            image.size(),
            (thing.size.0 * 32, thing.size.1 * 32),
            "{}",
            thing.name
        );
        assert!(
            roofs.iter().any(|item| matches!(
                &item.visual,
                Visual::Sprite(sprite) if sprite.texture == texture
            )),
            "{}'s roof is drawn",
            thing.name
        );
        let want = if thing.kind == "stall" {
            "canvas"
        } else if thing.inside_map.is_some() {
            "shingles"
        } else {
            "thatch"
        };
        assert_eq!(roof_material(thing), want, "{}", thing.name);
        *materials.entry(want).or_insert(0) += 1;
    }
    assert_eq!(materials.get("shingles"), Some(&4));
    assert_eq!(materials.get("canvas"), Some(&2));
    assert!(materials.get("thatch").copied().unwrap_or(0) > 4);
}

/// A house's or stall's walls are 4 units thick, in the bible's dark bark with a light top edge
/// of its fawn, drawn in code: a wall running across lit along its top, one running down along
/// its left (decided Nov 17, "Thicker pixel walls"; the colours, thickness and light's side are
/// the builder's). A door across a doorway is as thick as the wall.
#[test]
fn a_wall_is_dark_bark_with_a_light_top_edge() {
    use minds_village::map_view::{WALL_ACROSS, WALL_DOWN, wall_images};
    use minds_village::tile_art::Palette;
    const BARK: [u8; 3] = [0x3f, 0x2b, 0x22];
    const FAWN: [u8; 3] = [0xc7, 0xb6, 0x9f];
    let palette = Palette::from_bible(include_str!("../art/bible.toml")).unwrap();
    for colour in [BARK, FAWN] {
        assert_eq!(
            palette.rgb(palette.nearest(colour)),
            colour,
            "a bible colour"
        );
    }
    let images: std::collections::HashMap<_, _> = wall_images().into_iter().collect();
    let pixel = |texture, x: u32, y: u32| {
        let image: &engine_render::image::Image = &images[&texture];
        let at = ((y * image.size().0 + x) * 4) as usize;
        [image.rgba()[at], image.rgba()[at + 1], image.rgba()[at + 2]]
    };
    assert_eq!(images[&WALL_ACROSS].size(), (1, 4));
    assert_eq!(images[&WALL_DOWN].size(), (4, 1));
    assert_eq!(pixel(WALL_ACROSS, 0, 0), FAWN);
    assert_eq!(pixel(WALL_DOWN, 0, 0), FAWN);
    for i in 1..4 {
        assert_eq!(pixel(WALL_ACROSS, 0, i), BARK);
        assert_eq!(pixel(WALL_DOWN, i, 0), BARK);
    }
    let (village, scene, _) = drawn();
    let _ = village;
    let mut kinds = std::collections::BTreeSet::new();
    for item in on_layer(&scene, WALLS_LAYER) {
        let Visual::Sprite(sprite) = &item.visual else {
            panic!("a wall is a sprite");
        };
        if sprite.texture == WALL_ACROSS {
            assert_eq!(sprite.size.1, 4.0);
            assert_eq!(sprite.size.0, 36.0);
        } else {
            assert_eq!(sprite.texture, WALL_DOWN);
            assert_eq!(sprite.size, (4.0, 36.0));
        }
        kinds.insert(sprite.texture.0);
    }
    assert_eq!(kinds.len(), 2);
    let doors = on_layer(&scene, DOORS_LAYER);
    assert!(!doors.is_empty());
    for item in doors {
        let Visual::Sprite(sprite) = &item.visual else {
            panic!("a door is a sprite");
        };
        assert_eq!(sprite.size.0.min(sprite.size.1), 4.0);
    }
}

/// Every piece of furniture on the maps has its kind's sprite at its footprint's size, made from
/// the owner's keep (decided Nov 17, "Generated per kind"; the keeps "Approve my picks"); inside
/// the inn each of its things is drawn as that sprite at its place, the whole of its footprint.
#[test]
fn each_piece_of_furniture_is_its_kinds_sprite() {
    use minds_village::map_view::{THINGS_LAYER, thing_images, thing_texture};
    let images: std::collections::HashMap<_, _> = thing_images().into_iter().collect();
    for (name, map) in minds_village::sim::maps() {
        for thing in map.things() {
            if thing.inside.is_some() || thing.kind == "field" {
                continue;
            }
            let texture = thing_texture(&thing.kind, thing.size)
                .unwrap_or_else(|| panic!("{name}'s {} has a sprite", thing.name));
            let image = images.get(&texture).expect("the sprite is loaded");
            assert_eq!(
                image.size(),
                (thing.size.0 * 32, thing.size.1 * 32),
                "{}",
                thing.name
            );
        }
    }
    assert_eq!(thing_texture("lava", (1, 1)), None);
    let (mut village, mut scene, mut view) = drawn();
    let (inn_map, entrance) = {
        let census = village.world().resource::<Census>().unwrap();
        census
            .links()
            .iter()
            .find(|link| link.building == "inn")
            .expect("the inn's door")
            .inside
    };
    let player = village.player();
    village
        .world_mut()
        .get_mut::<Standing>(player)
        .unwrap()
        .cross(inn_map, (entrance.0 as f32 + 0.5, entrance.1 as f32 + 0.5));
    view.sync(&village, &mut scene, 0.1, &Marks::default());
    let inn = village.maps()[usize::from(inn_map)].1.clone();
    let tile = f64::from(inn.tile());
    let drawn = on_layer(&scene, THINGS_LAYER);
    let mut things = 0;
    for thing in inn.things() {
        let texture = thing_texture(&thing.kind, thing.size).unwrap();
        let at = (f64::from(thing.at.0) * tile, f64::from(thing.at.1) * tile);
        let size = (
            f64::from(thing.size.0) * tile,
            f64::from(thing.size.1) * tile,
        );
        assert!(
            drawn.iter().any(|item| matches!(
                &item.visual,
                Visual::Sprite(sprite) if sprite.texture == texture && sprite.size == size
            ) && origin(item) == at),
            "{} at {at:?}",
            thing.name
        );
        things += 1;
    }
    assert!(things > 5);
}

/// Furniture has the figures' hard shadow (Nov 18, "Furniture shadows"): a flat ellipse of the
/// shadow's texture under each piece's foot, on the things' layer, drawn just before the piece so
/// it lies beneath, 90% of the piece's width.
#[test]
fn each_piece_of_furniture_has_a_shadow_at_its_foot() {
    use minds_village::map_view::{FIGURE_SHADOW_TEXTURE, THINGS_LAYER, thing_texture};
    let (mut village, mut scene, mut view) = drawn();
    let (inn_map, entrance) = {
        let census = village.world().resource::<Census>().unwrap();
        census
            .links()
            .iter()
            .find(|link| link.building == "inn")
            .expect("the inn's door")
            .inside
    };
    let player = village.player();
    village
        .world_mut()
        .get_mut::<Standing>(player)
        .unwrap()
        .cross(inn_map, (entrance.0 as f32 + 0.5, entrance.1 as f32 + 0.5));
    view.sync(&village, &mut scene, 0.1, &Marks::default());
    let inn = village.maps()[usize::from(inn_map)].1.clone();
    let tile = f64::from(inn.tile());
    let drawn = on_layer(&scene, THINGS_LAYER);
    for thing in inn.things() {
        let texture = thing_texture(&thing.kind, thing.size).unwrap();
        let at = (f64::from(thing.at.0) * tile, f64::from(thing.at.1) * tile);
        let piece = drawn
            .iter()
            .position(|item| {
                matches!(&item.visual, Visual::Sprite(s) if s.texture == texture)
                    && origin(item) == at
            })
            .unwrap_or_else(|| panic!("{} is drawn", thing.name));
        let shadow = &drawn[piece - 1];
        let Visual::Sprite(sprite) = &shadow.visual else {
            panic!("{}: a shadow sprite before it", thing.name);
        };
        assert_eq!(sprite.texture.0, FIGURE_SHADOW_TEXTURE, "{}", thing.name);
        let width = f64::from(thing.size.0) * tile;
        assert!(
            (sprite.size.0 - 0.9 * width).abs() < 1.0e-6,
            "{}",
            thing.name
        );
        assert_eq!(sprite.anchor, (0.5, 0.5));
        let foot = (at.0 + width / 2.0, at.1 + f64::from(thing.size.1) * tile);
        let (x, y) = origin(shadow);
        assert!(
            (x - foot.0).abs() < 1.0e-6 && (y - foot.1).abs() <= 4.0,
            "{}: shadow at {x}, {y}, foot at {foot:?}",
            thing.name
        );
    }
}
