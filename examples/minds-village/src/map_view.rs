//! The walkable village, map build 8: the map view (`DECISIONS.md`, Nov 16, "map build 8, the
//! village on the map" and "the map view"). The map the player stands on, close in on the
//! player: 480 by 270 art pixels, each four screen pixels, 15 tiles across and a little over 8
//! down, kept within the map's edges (`engine_glue::maps::view_following`).
//!
//! - **The ground** is a tile layer of each map, in a plain colour a kind of ground until the art
//!   (build 7), drawn only near the view.
//! - **Buildings.** A house or a stall has a floor, thin dark walls along its edges with a gap
//!   for its door, and a roof that lifts while the player stands on its floor. The four big
//!   buildings, whose insides are maps of their own, are roofed blocks. A closed door is drawn
//!   across its doorway; an open one is not.
//! - **Other things** (the furniture of the insides) are plain blocks in a colour a kind.
//!
//! Only the map the player stands on is drawn. Every colour here is the builder's placeholder
//! (`DECISIONS.md`, "the map view": "Mine, not asked").

use engine_glue::{map_tiles, view_following};
use engine_map::{Map, Side};
use engine_minds::senses::Census;
use engine_minds::standing::Standing;
use engine_render::color::Color;
use engine_render::flipbook::FrameImage;
use engine_render::image::Image;
use engine_render::scene::{NodeId, Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::tiles::{TileArt, TileKind, TileLayer};
use engine_render::transform::Transform;

use crate::sim::Village;

/// The map view's layers of the world pass, back to front, above the plan's.
pub const GROUND_LAYER: i32 = 20;
pub const THINGS_LAYER: i32 = 21;
pub const WALLS_LAYER: i32 = 22;
pub const DOORS_LAYER: i32 = 23;
pub const ROOFS_LAYER: i32 = 24;

/// How many tiles the view shows, across and down: 480 by 270 art pixels of 32-pixel tiles
/// (`DECISIONS.md`, Nov 15, "Keep 480 by 270: 15 by 8 tiles").
pub const VIEW_TILES: (f32, f32) = (15.0, 8.4375);

/// Screen pixels an art pixel: four, at 1,920 by 1,080.
pub const ZOOM: f64 = 4.0;

/// The first plain colour's texture; the rest follow in order, grounds first.
pub const FIRST_SWATCH: u32 = 200;

/// Each kind of ground's plain colour, until the art (mine).
const GROUNDS: [(&str, [u8; 3]); 12] = [
    ("grass", [0x6b, 0x78, 0x3d]),
    ("field", [0xd7, 0x9b, 0x5c]),
    ("orchard", [0x9e, 0xa9, 0x5a]),
    ("path", [0xc7, 0xb6, 0x9f]),
    ("cobbles", [0xa0, 0x92, 0x81]),
    ("trees", [0x37, 0x42, 0x22]),
    ("water", [0x3a, 0x5a, 0x78]),
    ("ford", [0x6a, 0x8a, 0x9a]),
    ("bridge", [0x80, 0x6f, 0x5e]),
    ("floor", [0xe6, 0xd3, 0xb6]),
    ("wall", [0x3f, 0x2b, 0x22]),
    ("earth", [0x5b, 0x4f, 0x43]),
];

/// The other plain colours: walls, doors, roofs and the insides' things (mine).
const OTHERS: [(&str, [u8; 3]); 10] = [
    ("ink", [0x22, 0x13, 0x0f]),
    ("door", [0xbe, 0x71, 0x3b]),
    ("house roof", [0x97, 0x4a, 0x24]),
    ("stall roof", [0xf1, 0xca, 0x76]),
    ("big roof", [0x6e, 0x2c, 0x15]),
    ("bed", [0xf5, 0xef, 0xdb]),
    ("seat", [0xc7, 0xb7, 0x9f]),
    ("table", [0x80, 0x70, 0x5e]),
    ("barrel", [0x96, 0x4a, 0x24]),
    ("hearth", [0x22, 0x14, 0x0f]),
];

/// Texels a swatch's texture is across and down.
const SWATCH: u32 = 2;

/// A kind of ground's plain colour until the art, or none for a kind the village hasn't.
pub fn ground_color(name: &str) -> Option<[u8; 3]> {
    GROUNDS
        .iter()
        .find(|(ground, _)| *ground == name)
        .map(|(_, colour)| *colour)
}

/// The texture of a ground's, or another named thing's, plain colour.
pub fn swatch_texture(name: &str) -> Option<TextureId> {
    GROUNDS
        .iter()
        .chain(OTHERS.iter())
        .position(|(listed, _)| *listed == name)
        .map(|index| TextureId(FIRST_SWATCH + index as u32))
}

/// Every plain colour's texture, a small square of it, with its texture's number.
pub fn swatch_images() -> Vec<(TextureId, Image)> {
    GROUNDS
        .iter()
        .chain(OTHERS.iter())
        .enumerate()
        .map(|(index, (_, colour))| {
            let rgba = [colour[0], colour[1], colour[2], 255].repeat((SWATCH * SWATCH) as usize);
            let image = Image::new((SWATCH, SWATCH), rgba).expect("a swatch has its pixels");
            (TextureId(FIRST_SWATCH + index as u32), image)
        })
        .collect()
}

/// The whole of a swatch's texture.
const WHOLE: Rect = Rect {
    x: 0.0,
    y: 0.0,
    width: SWATCH as f64,
    height: SWATCH as f64,
};

/// A block of one plain colour, `size` world units, anchored at its top left.
fn block(name: &str, size: (f64, f64)) -> Visual {
    Visual::Sprite(Sprite {
        texture: swatch_texture(name).expect("a named swatch"),
        source: WHOLE,
        size,
        anchor: (0.0, 0.0),
        tint: Color::WHITE,
    })
}

/// The colour a thing on an inside is drawn in, by its kind.
fn thing_swatch(kind: &str) -> &'static str {
    match kind {
        "bed" => "bed",
        "seat" => "seat",
        "barrel" | "tub" => "barrel",
        "hearth" | "anvil" | "bellows" => "hearth",
        _ => "table",
    }
}

/// How thick a wall or a door is drawn, in world units.
const WALL: f64 = 3.0;

/// The rectangle along one edge of a cell, `tile` units square: its top left and size.
fn edge(cell: (u32, u32), side: Side, tile: f64) -> ((f64, f64), (f64, f64)) {
    let (x, y) = (f64::from(cell.0) * tile, f64::from(cell.1) * tile);
    let half = WALL / 2.0;
    match side {
        Side::North => ((x - half, y - half), (tile + WALL, WALL)),
        Side::South => ((x - half, y + tile - half), (tile + WALL, WALL)),
        Side::West => ((x - half, y - half), (WALL, tile + WALL)),
        Side::East => ((x + tile - half, y - half), (WALL, tile + WALL)),
    }
}

/// The cell beyond `cell` by `side`, if it is on a map.
fn beyond(cell: (u32, u32), side: Side) -> Option<(u32, u32)> {
    match side {
        Side::North => Some((cell.0, cell.1.checked_sub(1)?)),
        Side::South => Some((cell.0, cell.1 + 1)),
        Side::West => Some((cell.0.checked_sub(1)?, cell.1)),
        Side::East => Some((cell.0 + 1, cell.1)),
    }
}

/// A small building's roof: its node, and the corner and size of its footprint.
type Roof = (NodeId, (u32, u32), (u32, u32));

/// What the view drew of one map.
struct Drawn {
    /// The node everything of this map but its ground hangs from.
    root: NodeId,
    tiles: TileLayer,
    /// Each small building's roof, by its index among the map's things, and its footprint.
    roofs: Vec<Roof>,
    /// Each door, by its building's name.
    doors: Vec<(NodeId, String)>,
}

/// The map view: the map the player stands on, close in on the player.
pub struct MapView {
    maps: Vec<Drawn>,
    /// The map shown now.
    shown: Option<u8>,
    view: View,
}

impl MapView {
    /// The view of `village`'s maps, its nodes added to `scene` hidden until the first
    /// [`sync`](MapView::sync). A village with no maps has nothing to draw.
    pub fn new(village: &Village, scene: &mut Scene) -> MapView {
        let maps = village
            .maps()
            .iter()
            .map(|(_, map)| draw_map(map, scene))
            .collect();
        MapView {
            maps,
            shown: None,
            view: View::new((0.0, 0.0), ZOOM),
        }
    }

    /// Where it looks now.
    pub fn view(&self) -> View {
        self.view
    }

    /// Brings the view up to the village as it is now, `seconds` into the game: the map the
    /// player stands on, the view on the player, which doors are shut and which roof is lifted.
    pub fn sync(&mut self, village: &Village, scene: &mut Scene, seconds: f64) {
        let Some(standing) = village.world().get::<Standing>(village.player()).copied() else {
            return;
        };
        let on = standing.map();
        let Some((_, map)) = village.maps().get(usize::from(on)) else {
            return;
        };
        // Another map: the last one's ground and things go, and the view jumps.
        let moved = self.shown != Some(on);
        if moved {
            if let Some(last) = self
                .shown
                .and_then(|was| self.maps.get_mut(usize::from(was)))
            {
                last.tiles.clear(scene);
                scene.set_visible(last.root, false);
            }
            self.shown = Some(on);
        }
        let tile = f64::from(map.tile());
        let corner = view_following(standing.at(), VIEW_TILES, (map.cols(), map.rows()));
        let centre = (
            (f64::from(corner.0) + f64::from(VIEW_TILES.0) / 2.0) * tile,
            (f64::from(corner.1) + f64::from(VIEW_TILES.1) / 2.0) * tile,
        );
        self.view = View::new(centre, ZOOM);
        if moved {
            scene.teleport_view(self.view);
        } else {
            scene.set_view(self.view);
        }
        let Some(drawn) = self.maps.get_mut(usize::from(on)) else {
            return;
        };
        scene.set_visible(drawn.root, true);
        // The ground near the view, a tile's margin round it.
        let (across, down) = (
            f64::from(VIEW_TILES.0) * tile,
            f64::from(VIEW_TILES.1) * tile,
        );
        let near = Rect {
            x: centre.0 - across / 2.0 - tile,
            y: centre.1 - down / 2.0 - tile,
            width: across + 2.0 * tile,
            height: down + 2.0 * tile,
        };
        drawn.tiles.sync(scene, near, seconds);
        // A roof lifts while the player stands on its building's floor.
        let (x, y) = standing.at();
        let cell = (x.floor() as i64, y.floor() as i64);
        for &(roof, at, size) in &drawn.roofs {
            let under = cell.0 >= i64::from(at.0)
                && cell.1 >= i64::from(at.1)
                && cell.0 < i64::from(at.0 + size.0)
                && cell.1 < i64::from(at.1 + size.1);
            scene.set_visible(roof, !under);
        }
        // A door is drawn while it is shut.
        let ground = village
            .world()
            .resource::<Census>()
            .and_then(|census| census.ground_of(on));
        for (door, building) in &drawn.doors {
            let shut = ground.and_then(|ground| ground.door_open(building)) == Some(false);
            scene.set_visible(*door, shut);
        }
    }
}

/// Adds one map's buildings and things to the scene under a hidden root, and makes its tile
/// layer.
fn draw_map(map: &Map, scene: &mut Scene) -> Drawn {
    let tile = f64::from(map.tile());
    let root = scene.add(
        Pass::World,
        None,
        THINGS_LAYER,
        Visual::Group,
        Transform::IDENTITY,
    );
    scene.set_visible(root, false);
    let kinds = map
        .grounds()
        .iter()
        .map(|ground| TileKind {
            rank: ground.rank,
            pieces: vec![TileArt {
                frames: vec![FrameImage {
                    texture: swatch_texture(&ground.name).unwrap_or(TextureId(FIRST_SWATCH)),
                    texels: (f64::from(SWATCH), f64::from(SWATCH)),
                    size: (tile, tile),
                    anchor: (0.0, 0.0),
                }],
                seconds: 1.0,
            }],
        })
        .collect();
    let tiles = TileLayer::new(map_tiles(map), kinds, tile, (0.0, 0.0), GROUND_LAYER)
        .expect("a map's grounds make a tile layer");
    let mut roofs = Vec::new();
    let mut doors = Vec::new();
    let add = |scene: &mut Scene, layer: i32, visual: Visual, at: (f64, f64)| {
        scene.add(
            Pass::World,
            Some(root),
            layer,
            visual,
            Transform::at(at.0, at.1),
        )
    };
    for thing in map.things() {
        let at = (f64::from(thing.at.0) * tile, f64::from(thing.at.1) * tile);
        let size = (
            f64::from(thing.size.0) * tile,
            f64::from(thing.size.1) * tile,
        );
        match (thing.inside, &thing.inside_map) {
            // A big building: a roofed block, its inside a map of its own.
            (Some(_), Some(_)) => {
                add(scene, ROOFS_LAYER, block("big roof", size), at);
            }
            // A house or a stall: a floor, walls round it but its door, and a roof.
            (Some(_), None) => {
                add(scene, THINGS_LAYER, block("floor", size), at);
                for dy in 0..thing.size.1 {
                    for dx in 0..thing.size.0 {
                        let cell = (thing.at.0 + dx, thing.at.1 + dy);
                        for side in [Side::North, Side::East, Side::South, Side::West] {
                            let Some(next) = beyond(cell, side) else {
                                continue;
                            };
                            let inside = next.0 >= thing.at.0
                                && next.1 >= thing.at.1
                                && next.0 < thing.at.0 + thing.size.0
                                && next.1 < thing.at.1 + thing.size.1;
                            if !inside && map.wall_between(cell, next) {
                                let (place, size) = edge(cell, side, tile);
                                add(scene, WALLS_LAYER, block("ink", size), place);
                            }
                        }
                    }
                }
                let roof_name = if thing.kind == "stall" {
                    "stall roof"
                } else {
                    "house roof"
                };
                let roof = add(scene, ROOFS_LAYER, block(roof_name, size), at);
                roofs.push((roof, thing.at, thing.size));
            }
            // Anything else that stands in the way: a plain block, inset a little.
            (None, _) if thing.solid => {
                let inset = 2.0;
                add(
                    scene,
                    THINGS_LAYER,
                    block(
                        thing_swatch(&thing.kind),
                        (size.0 - 2.0 * inset, size.1 - 2.0 * inset),
                    ),
                    (at.0 + inset, at.1 + inset),
                );
            }
            (None, _) => {}
        }
        // A building's door, across its doorway, drawn while it is shut.
        if let (Some(door), Some(cell)) = (thing.inside, thing.door_cell()) {
            let (place, size) = edge(cell, door.side, tile);
            let node = add(scene, DOORS_LAYER, block("door", size), place);
            doors.push((node, thing.name.clone()));
        }
    }
    Drawn {
        root,
        tiles,
        roofs,
        doors,
    }
}
