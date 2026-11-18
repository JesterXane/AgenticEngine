//! The walkable village, map build 8: the map view (`DECISIONS.md`, Nov 16, "map build 8, the
//! village on the map" and "the map view"). The map the player stands on, close in on the
//! player: 480 by 270 art pixels, each four screen pixels, 15 tiles across and a little over 8
//! down, kept within the map's edges (`engine_glue::maps::view_following`).
//!
//! - **The ground** is a tile layer of each map, in a plain colour a kind of ground until the art
//!   (build 7), drawn only near the view.
//! - **Buildings.** A house or a stall has a floor, thin dark walls along its edges with a gap
//!   for its door, and a roof that lifts while the player stands on its floor or its door is
//!   open. The four big buildings, whose insides are maps of their own, are roofed blocks. A
//!   closed door is drawn across its doorway; an open one is not.
//! - **An inside's entrance** is a gap in its wall, the floor carried through, with its building's
//!   door drawn across it while that door is shut (decided Nov 17, "Draw it, as outside").
//! - **Other things** (the furniture of the insides) are plain blocks in a colour a kind.
//!
//! - **Figures.** Each villager on the player's map stands as its figure, its feet at its place,
//!   facing its way and walking in frames while it moves (map build 7), tinted by its fear of the
//!   mill as on the plan, with a hard ellipse of shadow at its feet; one under a roof that is on
//!   is hidden. The player is the traveller, drawn the same way. Every figure is reduced to the
//!   map's pixels. They are drawn back to front down the map.
//!
//! - **Markings.** A line in its kind's colour for each act between two villagers it can show,
//!   over a dark casing, as thick on the screen as the plan's; the plan's ring round the opened
//!   villager; each named place's cells washed by the heatmap's feeling about it; and a ring in its
//!   act's colour, growing and fading for two game seconds, where the player heard a loud act
//!   from (decided Nov 17, "A sound mark at the door").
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
use engine_render::sort::LayerSort;
use engine_render::tiles::{TileArt, TileKind, TileLayer};
use engine_render::transform::Transform;

pub use crate::figures::SHEETS_ACROSS;
use crate::figures::{
    Facing, PIXEL_SIZE, WALK_FRAMES, draw_traveller, facing_of, shadow_ellipse, to_pixels,
    walk_frame,
};
use crate::plan::{FIGURE, MAP, VIEWPORT};
use crate::show::{
    ACT_CASING, ACT_LINE, ActLine, MAX_ACT_LINES, SOLID, act_color, casing_color, dot_color,
    ring_edge_sprite, ring_sprite, solid,
};
use crate::sim::{SOUND_SECONDS, Sleeping, Sound, Village};
use engine_minds::geography::RegionId;
use engine_minds_overlay::heat::heat_color;

/// The map view's layers of the world pass, back to front, above the plan's.
pub const GROUND_LAYER: i32 = 20;
pub const THINGS_LAYER: i32 = 21;
pub const WALLS_LAYER: i32 = 22;
pub const DOORS_LAYER: i32 = 23;
pub const ROOFS_LAYER: i32 = 24;
pub const WASH_LAYER: i32 = 25;
pub const SHADOWS_LAYER: i32 = 26;
pub const FIGURES_LAYER: i32 = 27;
pub const CASINGS_LAYER: i32 = 28;
pub const ACTS_LAYER: i32 = 29;
pub const RING_EDGE_LAYER: i32 = 30;
pub const RING_LAYER: i32 = 31;
pub const SOUND_EDGE_LAYER: i32 = 32;
pub const SOUND_LAYER: i32 = 33;

/// The most sounds marked at once; more than this many heard together are not drawn.
pub const MAX_SOUNDS: usize = 8;

/// How wide a sound's ring is when it is heard and when it has faded, in world units (mine):
/// from a little over a tile to over two.
const SOUND_RING: (f64, f64) = (40.0, 72.0);

/// What the view marks on the map besides what stands there (`DECISIONS.md`, Nov 16, "Act
/// lines", "Fear colour on each villager", "Ring on the opened villager", "Place washes").
#[derive(Clone, Copy, Debug, Default)]
pub struct Marks<'a> {
    /// The acts between villagers going on now.
    pub acts: &'a [ActLine],
    /// The opened villager, by its place in the village's list.
    pub open: Option<usize>,
    /// How each named place is felt about, as the heatmap shows it.
    pub heat: &'a [(RegionId, f32)],
    /// The loud acts the player heard (decided Nov 17, "A sound mark at the door").
    pub sounds: &'a [Sound],
}

/// The number of the texture that holds the traveller's sheet, the player's figure, reduced to
/// pixels (map build 7).
pub const TRAVELLER_TEXTURE: u32 = 7;
/// The number of the texture that holds the villagers' sheets reduced to pixels, a sheet each in
/// the people document's order (map build 7, "Four facings and a walk", "A build per villager").
pub const VILLAGERS_TEXTURE: u32 = 8;
/// The number of the texture that holds a figure's shadow, a hard ellipse (map build 7).
pub const FIGURE_SHADOW_TEXTURE: u32 = 9;

/// Where a frame of the traveller is in its sheet: a pixel figure's size, a row a facing and a
/// column a frame of the walk.
pub fn traveller_cell(facing: Facing, step: usize) -> Rect {
    let (width, height) = (f64::from(PIXEL_SIZE.0), f64::from(PIXEL_SIZE.1));
    Rect {
        x: width * (step % WALK_FRAMES) as f64,
        y: height * f64::from(facing.row()),
        width,
        height,
    }
}

/// Where a villager's frame is in the villagers' texture: its figure's sheet, then the frame as
/// in the traveller's.
pub fn villager_cell(sheet: usize, facing: Facing, step: usize) -> Rect {
    let cell = traveller_cell(facing, step);
    let (across, down) = (
        (sheet as u32 % SHEETS_ACROSS) as f64,
        (sheet as u32 / SHEETS_ACROSS) as f64,
    );
    Rect {
        x: cell.x + f64::from(PIXEL_SIZE.0) * WALK_FRAMES as f64 * across,
        y: cell.y + f64::from(PIXEL_SIZE.1) * 4.0 * down,
        ..cell
    }
}

/// Which sheet of the villagers' texture is the villager named `name`: its place in the people
/// document (`sim::people`), each villager drawn with a build of its own (Nov 18, "A build per
/// villager").
pub fn villager_sheet(name: &str) -> Option<usize> {
    crate::sim::people()
        .iter()
        .position(|(named, _)| named == name)
}

/// The villagers' sheet, made by `minds-village-tiles` (`figures::villagers_sheet`).
const VILLAGERS_SHEET: &[u8] = include_bytes!("../assets/figures/villagers.png");

/// The figures' textures on the map: the traveller's sheet, drawn with its recipe's seed and
/// reduced to pixels, the villagers' committed sheet, and the shadow.
pub fn figure_images() -> Result<Vec<(TextureId, Image)>, String> {
    let palette = crate::figures::figure_palette()?;
    let traveller = to_pixels(&draw_traveller(crate::show::traveller_seed()), &palette);
    Ok(vec![
        (TextureId(TRAVELLER_TEXTURE), traveller),
        (
            TextureId(VILLAGERS_TEXTURE),
            Image::decode_png(VILLAGERS_SHEET)?,
        ),
        (TextureId(FIGURE_SHADOW_TEXTURE), shadow_ellipse()),
    ])
}

/// A figure's shadow: the ellipse, its middle at the feet.
fn shadow_visual() -> Visual {
    let (width, height) = shadow_ellipse().size();
    Visual::Sprite(Sprite {
        texture: TextureId(FIGURE_SHADOW_TEXTURE),
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: f64::from(width),
            height: f64::from(height),
        },
        size: (f64::from(width), f64::from(height)),
        anchor: (0.5, 0.5),
        tint: Color::WHITE,
    })
}

/// How many tiles the view shows, across and down: 480 by 270 art pixels of 32-pixel tiles
/// (`DECISIONS.md`, Nov 15, "Keep 480 by 270: 15 by 8 tiles").
pub const VIEW_TILES: (f32, f32) = (15.0, 8.4375);

/// Screen pixels an art pixel: four, at 1,920 by 1,080.
pub const ZOOM: f64 = 4.0;

/// How many tiles across the open area shows: the screen left of the dark column behind the
/// buttons and panel, 1,340 screen pixels, where the player is kept in the middle (Nov 18, "Centre
/// on the open area", "Map stops at the buttons").
pub const OPEN_TILES: f32 = ((MAP.x + MAP.width) / (32.0 * ZOOM)) as f32;

/// Where the view's top-left corner goes, in tiles, for someone at `at` on a map of `map` cells:
/// the open area across and the whole view down follow them as `view_following` does, so they stand
/// in the open area's middle, and the open area stays within the map.
pub fn view_corner(at: (f32, f32), map: (u32, u32)) -> (f32, f32) {
    view_following(at, (OPEN_TILES, VIEW_TILES.1), map)
}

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

/// The first texture of the grounds' pixel-art pieces (map build 7): a ground's sheet takes 256
/// numbers, 64 a variant, 16 a frame.
pub const FIRST_GROUND_TILE: u32 = 300;

/// How long a moving ground shows each frame, in game seconds (mine).
const GROUND_FRAME_SECONDS: f64 = 0.4;

/// The grounds with a sheet of pixel art, made by `minds-village-tiles` from the owner's keeps
/// (map build 7; `crate::tile_art`); the rest are drawn in their plain colour until theirs come.
const GROUND_SHEETS: [(&str, &[u8]); 12] = [
    ("grass", include_bytes!("../assets/tiles/grass.png")),
    ("field", include_bytes!("../assets/tiles/field.png")),
    ("orchard", include_bytes!("../assets/tiles/orchard.png")),
    ("path", include_bytes!("../assets/tiles/path.png")),
    ("cobbles", include_bytes!("../assets/tiles/cobbles.png")),
    ("trees", include_bytes!("../assets/tiles/trees.png")),
    ("water", include_bytes!("../assets/tiles/water.png")),
    ("ford", include_bytes!("../assets/tiles/ford.png")),
    ("bridge", include_bytes!("../assets/tiles/bridge.png")),
    ("floor", include_bytes!("../assets/tiles/floor.png")),
    ("wall", include_bytes!("../assets/tiles/wall.png")),
    ("earth", include_bytes!("../assets/tiles/earth.png")),
];

/// The texture of a ground's piece `piece` (by which sides continue) of variant `variant` in
/// frame `frame`, if the ground has a sheet.
pub fn ground_tile_texture(ground: &str, variant: u32, frame: u32, piece: u8) -> Option<TextureId> {
    let index = GROUND_SHEETS.iter().position(|(name, _)| *name == ground)?;
    (variant < VARIANTS && frame < 4 && piece < 16).then(|| {
        TextureId(
            FIRST_GROUND_TILE + index as u32 * 256 + variant * 64 + frame * 16 + u32::from(piece),
        )
    })
}

/// A ground's variants (decided Nov 17, "Variants scattered").
const VARIANTS: u32 = crate::tile_art::VARIANTS;

/// How many frames a ground's sheet holds a variant; none for a ground without one.
fn ground_frames(ground: &str) -> Option<u32> {
    let (_, bytes) = GROUND_SHEETS.iter().find(|(name, _)| *name == ground)?;
    Image::decode_png(bytes)
        .ok()
        .map(|sheet| sheet.size().1 / TILE_PIXELS / VARIANTS)
}

/// A ground tile's side in art pixels, as the sheets are cut.
const TILE_PIXELS: u32 = crate::tile_art::TILE;

/// Every ground piece's texture, cut from the sheets, with its texture's number.
pub fn ground_tile_images() -> Vec<(TextureId, Image)> {
    let mut images = Vec::new();
    for (ground, bytes) in GROUND_SHEETS {
        let sheet = Image::decode_png(bytes).expect("a ground's sheet is a PNG");
        let (width, height) = sheet.size();
        let frames = height / TILE_PIXELS / VARIANTS;
        for sheet_row in 0..height / TILE_PIXELS {
            let (variant, frame) = (sheet_row / frames, sheet_row % frames);
            for piece in 0..16u8 {
                let mut rgba = Vec::with_capacity((TILE_PIXELS * TILE_PIXELS * 4) as usize);
                for y in 0..TILE_PIXELS {
                    let row = sheet_row * TILE_PIXELS + y;
                    let from = ((row * width + u32::from(piece) * TILE_PIXELS) * 4) as usize;
                    rgba.extend_from_slice(&sheet.rgba()[from..from + (TILE_PIXELS * 4) as usize]);
                }
                let image =
                    Image::new((TILE_PIXELS, TILE_PIXELS), rgba).expect("a piece has its pixels");
                let id =
                    ground_tile_texture(ground, variant, frame, piece).expect("a sheet's piece");
                images.push((id, image));
            }
        }
    }
    images
}

/// The first texture of the buildings' roof pictures (map build 7): 256 numbers a map, one a
/// thing on it, after the grounds' twelve sheets.
pub const FIRST_ROOF: u32 = FIRST_GROUND_TILE + 12 * 256 + 28;

/// Each roof material's sheet (decided Nov 17, "A texture per material").
const ROOF_SHEETS: [(&str, &[u8]); 3] = [
    ("thatch", include_bytes!("../assets/tiles/roof-thatch.png")),
    (
        "shingles",
        include_bytes!("../assets/tiles/roof-shingles.png"),
    ),
    ("canvas", include_bytes!("../assets/tiles/roof-canvas.png")),
];

/// What a building's roof is made of: striped canvas on a stall, timber shingles on one of the
/// four big buildings whose insides are maps of their own, thatch on a house.
pub fn roof_material(thing: &engine_map::Thing) -> &'static str {
    if thing.kind == "stall" {
        "canvas"
    } else if thing.inside_map.is_some() {
        "shingles"
    } else {
        "thatch"
    }
}

/// The texture of the roof of thing `thing` on the village's map `map` (by their places in their
/// lists).
pub fn roof_texture(map: usize, thing: usize) -> TextureId {
    TextureId(FIRST_ROOF + map as u32 * 256 + thing as u32)
}

/// Every building's roof picture, made from its material's sheet, with its texture's number.
pub fn roof_images() -> Vec<(TextureId, Image)> {
    let palette = crate::tile_art::palette_for(include_str!("../art/bible.toml"), "roof")
        .expect("the bible has a palette");
    let sheets: Vec<(&str, Image)> = ROOF_SHEETS
        .iter()
        .map(|(name, bytes)| {
            (
                *name,
                Image::decode_png(bytes).expect("a roof's sheet is a PNG"),
            )
        })
        .collect();
    let mut images = Vec::new();
    for (map_index, (_, map)) in crate::sim::maps().iter().enumerate() {
        for (index, thing) in map.things().iter().enumerate() {
            if thing.inside.is_none() {
                continue;
            }
            let material = roof_material(thing);
            let (_, sheet) = sheets
                .iter()
                .find(|(name, _)| *name == material)
                .expect("every material has a sheet");
            let picture = crate::tile_art::roof_picture(sheet, &palette, thing.at, thing.size);
            images.push((roof_texture(map_index, index), picture));
        }
    }
    images
}

/// The first texture of the furniture's sprites (map build 7), after the roofs' five maps.
pub const FIRST_THING: u32 = FIRST_ROOF + 5 * 256;

/// Each piece of furniture's sprite, by its kind and its footprint in cells (decided Nov 17,
/// "Generated per kind"; made by `minds-village-tiles` from the owner's keeps).
const THING_SPRITES: [(&str, (u32, u32), &[u8]); 14] = [
    (
        "anvil",
        (1, 1),
        include_bytes!("../assets/things/anvil-1x1.png"),
    ),
    (
        "barrel",
        (1, 1),
        include_bytes!("../assets/things/barrel-1x1.png"),
    ),
    (
        "bed",
        (2, 1),
        include_bytes!("../assets/things/bed-2x1.png"),
    ),
    (
        "bellows",
        (1, 1),
        include_bytes!("../assets/things/bellows-1x1.png"),
    ),
    (
        "counter",
        (1, 5),
        include_bytes!("../assets/things/counter-1x5.png"),
    ),
    (
        "hearth",
        (1, 2),
        include_bytes!("../assets/things/hearth-1x2.png"),
    ),
    (
        "hearth",
        (2, 2),
        include_bytes!("../assets/things/hearth-2x2.png"),
    ),
    (
        "hearth",
        (4, 1),
        include_bytes!("../assets/things/hearth-4x1.png"),
    ),
    (
        "seat",
        (1, 1),
        include_bytes!("../assets/things/seat-1x1.png"),
    ),
    (
        "table",
        (2, 2),
        include_bytes!("../assets/things/table-2x2.png"),
    ),
    (
        "table",
        (3, 2),
        include_bytes!("../assets/things/table-3x2.png"),
    ),
    (
        "table",
        (6, 2),
        include_bytes!("../assets/things/table-6x2.png"),
    ),
    (
        "tub",
        (1, 1),
        include_bytes!("../assets/things/tub-1x1.png"),
    ),
    (
        "workbench",
        (1, 3),
        include_bytes!("../assets/things/workbench-1x3.png"),
    ),
];

/// The texture of a kind of thing's sprite at a footprint, if it has one.
pub fn thing_texture(kind: &str, size: (u32, u32)) -> Option<TextureId> {
    THING_SPRITES
        .iter()
        .position(|(listed, cells, _)| *listed == kind && *cells == size)
        .map(|index| TextureId(FIRST_THING + index as u32))
}

/// Every piece of furniture's sprite, with its texture's number.
pub fn thing_images() -> Vec<(TextureId, Image)> {
    THING_SPRITES
        .iter()
        .enumerate()
        .map(|(index, (_, _, bytes))| {
            let image = Image::decode_png(bytes).expect("a thing's sprite is a PNG");
            (TextureId(FIRST_THING + index as u32), image)
        })
        .collect()
}

/// A building's roof: its picture across its footprint, `size` world units.
fn roof_sprite(texture: TextureId, cells: (u32, u32), size: (f64, f64)) -> Visual {
    let texels = crate::tile_art::TILE;
    Visual::Sprite(Sprite {
        texture,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: f64::from(cells.0 * texels),
            height: f64::from(cells.1 * texels),
        },
        size,
        anchor: (0.0, 0.0),
        tint: Color::WHITE,
    })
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

/// How thick a wall or a door is drawn, in world units (decided Nov 17, "Thicker pixel walls";
/// the thickness mine).
const WALL: f64 = 4.0;

/// The texture of a wall running across: a column of its pixels, the light top edge first.
pub const WALL_ACROSS: TextureId = TextureId(290);

/// The texture of a wall running down: a row of its pixels, the light left edge first.
pub const WALL_DOWN: TextureId = TextureId(291);

/// A wall's body, the bible's dark bark, and its light top edge, the bible's fawn (mine).
const WALL_BODY: [u8; 3] = [0x3f, 0x2b, 0x22];
const WALL_EDGE: [u8; 3] = [0xc7, 0xb6, 0x9f];

/// The two wall textures: a pixel of the light edge, then the body to the wall's thickness.
pub fn wall_images() -> Vec<(TextureId, Image)> {
    let thick = WALL as u32;
    let rgba: Vec<u8> = (0..thick)
        .flat_map(|i| {
            let [r, g, b] = if i == 0 { WALL_EDGE } else { WALL_BODY };
            [r, g, b, 255]
        })
        .collect();
    vec![
        (
            WALL_ACROSS,
            Image::new((1, thick), rgba.clone()).expect("a wall's pixels"),
        ),
        (
            WALL_DOWN,
            Image::new((thick, 1), rgba).expect("a wall's pixels"),
        ),
    ]
}

/// A wall along one side of a cell, `size` world units: lit along its top if it runs across, its
/// left if it runs down.
fn wall(side: Side, size: (f64, f64)) -> Visual {
    let (texture, texels) = match side {
        Side::North | Side::South => (WALL_ACROSS, (1.0, WALL)),
        Side::East | Side::West => (WALL_DOWN, (WALL, 1.0)),
    };
    Visual::Sprite(Sprite {
        texture,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: texels.0,
            height: texels.1,
        },
        size,
        anchor: (0.0, 0.0),
        tint: Color::WHITE,
    })
}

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
type Roof = (NodeId, (u32, u32), (u32, u32), String);

/// What the view drew of one map.
struct Drawn {
    /// The node everything of this map but its ground hangs from.
    root: NodeId,
    tiles: TileLayer,
    /// Each small building's roof, its footprint, and the building's name.
    roofs: Vec<Roof>,
    /// Each door, by its building's name.
    doors: Vec<(NodeId, String)>,
    /// On an inside's map, the door across its entrance and the building it is the inside of
    /// (decided Nov 17, "Draw it, as outside").
    entrance: Option<(NodeId, String)>,
    /// The place washes: a run of a row's cells of one named place each, with its place.
    washes: Vec<(NodeId, RegionId, (f64, f64))>,
}

/// A figure's sprite, its feet at the node's place.
fn figure_visual(texture: u32, source: Rect, tint: Color) -> Visual {
    Visual::Sprite(Sprite {
        texture: TextureId(texture),
        source,
        size: FIGURE,
        anchor: (0.5, 1.0),
        tint,
    })
}

/// The map view: the map the player stands on, close in on the player.
pub struct MapView {
    maps: Vec<Drawn>,
    /// The map shown now.
    shown: Option<u8>,
    view: View,
    /// The node the figures and their shadows hang from.
    figures_root: NodeId,
    /// Each villager's figure and shadow, in the village's order.
    villagers: Vec<(NodeId, NodeId)>,
    /// The player's figure and shadow.
    player: (NodeId, NodeId),
    /// Each villager's sheet in the villagers' texture, in the village's order.
    sheets: Vec<usize>,
    /// Where each villager stood at the last sync, and since when it has been walking.
    villagers_were: Vec<Option<(u8, (f32, f32))>>,
    villagers_walking: Vec<Option<f64>>,
    /// Where the player stood at the last sync, and since when it has been walking.
    player_was: Option<(u8, (f32, f32))>,
    walking_since: Option<f64>,
    /// The lines for acts, each with its casing, hidden while it has no act.
    lines: Vec<(NodeId, NodeId)>,
    /// The ring round the opened villager, and its dark edge.
    ring: (NodeId, NodeId),
    /// A ring for each sound heard, and its dark edge, hidden while it has none.
    sounds: Vec<(NodeId, NodeId)>,
    /// Where each villager's figure was drawn at the last sync, its feet, if it was.
    seen: Vec<Option<(f64, f64)>>,
    /// The villagers drawn lying down at the last sync, asleep in the open (routines build 4).
    lying: Vec<usize>,
}

impl MapView {
    /// The view of `village`'s maps, its nodes added to `scene` hidden until the first
    /// [`sync`](MapView::sync). A village with no maps has nothing to draw.
    pub fn new(village: &Village, scene: &mut Scene) -> MapView {
        let maps = village
            .maps()
            .iter()
            .enumerate()
            .map(|(index, (name, map))| {
                // The building this map is the inside of, if it is one.
                let inside_of = village.maps().iter().find_map(|(_, outer)| {
                    outer
                        .things()
                        .iter()
                        .find(|thing| thing.inside_map.as_deref() == Some(*name))
                        .map(|thing| thing.name.as_str())
                });
                draw_map(map, index, inside_of, scene, |name| village.region(name))
            })
            .collect();
        let figures_root = scene.add(
            Pass::World,
            None,
            FIGURES_LAYER,
            Visual::Group,
            Transform::IDENTITY,
        );
        // Each figure sorts on its own, not as one unit under the root.
        scene.set_sort_root(figures_root, false);
        scene.set_visible(figures_root, false);
        let pair = |scene: &mut Scene, figure: Visual, shadow: Visual| {
            let shadow = scene.add(
                Pass::World,
                Some(figures_root),
                SHADOWS_LAYER,
                shadow,
                Transform::IDENTITY,
            );
            let figure = scene.add(
                Pass::World,
                Some(figures_root),
                FIGURES_LAYER,
                figure,
                Transform::IDENTITY,
            );
            (figure, shadow)
        };
        let villagers = village
            .villagers()
            .iter()
            .map(|villager| {
                pair(
                    scene,
                    figure_visual(
                        VILLAGERS_TEXTURE,
                        villager_cell(
                            villager_sheet(&villager.name).unwrap_or(0),
                            Facing::South,
                            walk_frame(None),
                        ),
                        Color::WHITE,
                    ),
                    shadow_visual(),
                )
            })
            .collect();
        let player = pair(
            scene,
            figure_visual(
                TRAVELLER_TEXTURE,
                traveller_cell(Facing::South, walk_frame(None)),
                Color::WHITE,
            ),
            shadow_visual(),
        );
        let mut under_figures = |layer: i32, visual: Visual| {
            let node = scene.add(
                Pass::World,
                Some(figures_root),
                layer,
                visual,
                Transform::IDENTITY,
            );
            scene.set_visible(node, false);
            node
        };
        let lines = (0..MAX_ACT_LINES)
            .map(|_| {
                (
                    under_figures(
                        ACTS_LAYER,
                        line_sprite(1.0, act_color(crate::show::ActKind::Other), 0.0),
                    ),
                    under_figures(
                        CASINGS_LAYER,
                        line_sprite(1.0, casing_color(), ACT_CASING / ZOOM),
                    ),
                )
            })
            .collect();
        let ring = (
            under_figures(RING_LAYER, ring_sprite()),
            under_figures(RING_EDGE_LAYER, ring_edge_sprite()),
        );
        let sounds = (0..MAX_SOUNDS)
            .map(|_| {
                (
                    under_figures(SOUND_LAYER, ring_sprite()),
                    under_figures(SOUND_EDGE_LAYER, ring_edge_sprite()),
                )
            })
            .collect();
        let mut sorts: Vec<LayerSort> = scene
            .sorting()
            .iter()
            .filter(|sort| !sort.layers.contains(&FIGURES_LAYER))
            .cloned()
            .collect();
        sorts.push(LayerSort {
            layers: FIGURES_LAYER..=FIGURES_LAYER,
            axis: (0.0, -1.0),
            view_depth: false,
        });
        scene
            .set_sorting(sorts)
            .expect("one sorted layer of figures");
        MapView {
            maps,
            shown: None,
            view: View::new((0.0, 0.0), ZOOM),
            figures_root,
            villagers,
            player,
            sheets: village
                .villagers()
                .iter()
                .map(|villager| villager_sheet(&villager.name).unwrap_or(0))
                .collect(),
            villagers_were: Vec::new(),
            villagers_walking: Vec::new(),
            player_was: None,
            walking_since: None,
            lines,
            ring,
            sounds,
            seen: Vec::new(),
            lying: Vec::new(),
        }
    }

    /// Where it looks now.
    pub fn view(&self) -> View {
        self.view
    }

    /// The villagers drawn at the last sync, by their place in the village's list, each with
    /// where its feet are, in world units.
    pub fn figures_shown(&self) -> Vec<(usize, (f64, f64))> {
        self.seen
            .iter()
            .enumerate()
            .filter_map(|(at, feet)| feet.map(|feet| (at, feet)))
            .collect()
    }

    /// The villagers drawn lying down at the last sync, by their place in the village's list:
    /// those asleep in the open (routines build 4, "Hidden in its house").
    pub fn lying_shown(&self) -> Vec<usize> {
        self.lying.clone()
    }

    /// The villager whose drawn figure covers `point`, in world units: the one in front, lowest
    /// down the map, where figures overlap.
    pub fn figure_at(&self, point: (f64, f64)) -> Option<usize> {
        self.figures_shown()
            .into_iter()
            .filter(|(_, feet)| {
                (point.0 - feet.0).abs() <= FIGURE.0 / 2.0
                    && point.1 <= feet.1
                    && point.1 >= feet.1 - FIGURE.1
            })
            .max_by(|a, b| a.1.1.total_cmp(&b.1.1))
            .map(|(at, _)| at)
    }

    /// Takes the map view off the screen: its ground cleared and everything of it hidden. The
    /// next [`sync`](MapView::sync) puts it back, the view jumping to the player.
    pub fn hide(&mut self, scene: &mut Scene) {
        if let Some(last) = self
            .shown
            .and_then(|was| self.maps.get_mut(usize::from(was)))
        {
            last.tiles.clear(scene);
            scene.set_visible(last.root, false);
        }
        scene.set_visible(self.figures_root, false);
        self.shown = None;
        self.player_was = None;
        self.walking_since = None;
    }

    /// Brings the view up to the village as it is now, `seconds` into the game: the map the
    /// player stands on, the view on the player, which doors are shut and which roof is lifted.
    pub fn sync(&mut self, village: &Village, scene: &mut Scene, seconds: f64, marks: &Marks) {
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
        let corner = view_corner(standing.at(), (map.cols(), map.rows()));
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
        // A roof lifts while the player stands on its building's floor, or while its door is open
        // (decided Nov 17, "Lift the roof when open").
        let ground = village
            .world()
            .resource::<Census>()
            .and_then(|census| census.ground_of(on));
        let within = |at: (f32, f32), corner: (u32, u32), size: (u32, u32)| {
            let cell = (at.0.floor() as i64, at.1.floor() as i64);
            cell.0 >= i64::from(corner.0)
                && cell.1 >= i64::from(corner.1)
                && cell.0 < i64::from(corner.0 + size.0)
                && cell.1 < i64::from(corner.1 + size.1)
        };
        let mut roofed: Vec<((u32, u32), (u32, u32))> = Vec::new();
        for &(roof, at, size, ref building) in &drawn.roofs {
            let open = ground.and_then(|ground| ground.door_open(building)) == Some(true);
            let lifted = open || within(standing.at(), at, size);
            scene.set_visible(roof, !lifted);
            if !lifted {
                roofed.push((at, size));
            }
        }
        // A door is drawn while it is shut.
        for (door, building) in &drawn.doors {
            let shut = ground.and_then(|ground| ground.door_open(building)) == Some(false);
            scene.set_visible(*door, shut);
        }
        // An inside's entrance door, drawn while its building's door is shut.
        if let Some((door, building)) = &drawn.entrance {
            let census = village.world().resource::<Census>();
            let shut = census.and_then(|census| {
                let link = census
                    .links()
                    .iter()
                    .find(|link| link.building == *building)?;
                census.ground_of(link.outside.0)?.door_open(building)
            }) == Some(false);
            scene.set_visible(*door, shut);
        }
        // The place washes, by the heatmap's feeling about each place.
        for &(wash, region, size) in &drawn.washes {
            let feeling = marks
                .heat
                .iter()
                .find(|(listed, _)| *listed == region)
                .map(|(_, feeling)| *feeling);
            let colour = heat_color(feeling);
            if colour == Color::TRANSPARENT {
                scene.set_visible(wash, false);
                continue;
            }
            scene.set_visual(wash, wash_sprite(size, colour));
            scene.set_visible(wash, true);
        }
        // The figures: those on this map and not under a roof that is on.
        scene.set_visible(self.figures_root, true);
        let mill = village.region("mill");
        let place = |standing: &Standing| {
            (
                f64::from(standing.at().0) * tile,
                f64::from(standing.at().1) * tile,
            )
        };
        // Where each villager's figure is drawn, if it is, and who lies down.
        let mut seen_at: Vec<Option<(f64, f64)>> = vec![None; village.villagers().len()];
        let mut lying: Vec<usize> = Vec::new();
        self.villagers_were.resize(village.villagers().len(), None);
        self.villagers_walking
            .resize(village.villagers().len(), None);
        for (index, ((villager, &(figure, shadow)), seen_slot)) in village
            .villagers()
            .iter()
            .zip(&self.villagers)
            .zip(seen_at.iter_mut())
            .enumerate()
        {
            let Some(stands) = village.world().get::<Standing>(villager.entity).copied() else {
                scene.set_visible(figure, false);
                scene.set_visible(shadow, false);
                self.villagers_were[index] = None;
                self.villagers_walking[index] = None;
                continue;
            };
            // Walking while it moved since the last sync, as the player.
            let here = (stands.map(), stands.at());
            let walked = self.villagers_were[index].is_some_and(|was| was != here);
            self.villagers_were[index] = Some(here);
            if walked {
                self.villagers_walking[index].get_or_insert(seconds);
            } else {
                self.villagers_walking[index] = None;
            }
            let frame = walk_frame(self.villagers_walking[index].map(|since| seconds - since));
            // Asleep in its house it is in there, out of sight, until it wakes (routines build
            // 4, "Hidden in its house"); asleep in the open it lies down.
            let sleeping = village.sleeping(villager.entity);
            let seen = stands.map() == on
                && sleeping != Some(Sleeping::InItsHouse)
                && !roofed
                    .iter()
                    .any(|&(corner, size)| within(stands.at(), corner, size));
            scene.set_visible(figure, seen);
            scene.set_visible(shadow, seen);
            if !seen {
                continue;
            }
            let fear = (-village.feeling(villager.entity, mill)).max(0.0);
            scene.set_visual(
                figure,
                figure_visual(
                    VILLAGERS_TEXTURE,
                    villager_cell(self.sheets[index], facing_of(stands.facing()), frame),
                    dot_color(fear),
                ),
            );
            let (x, y) = place(&stands);
            *seen_slot = Some((x, y));
            let lies = sleeping == Some(Sleeping::InTheOpen);
            if lies {
                lying.push(index);
            }
            for node in [figure, shadow] {
                // The figure lies on its side, its feet where it stood; its shadow stays.
                let placed = if lies && node == figure {
                    Transform {
                        rotation: -std::f64::consts::FRAC_PI_2,
                        ..Transform::at(x, y)
                    }
                } else {
                    Transform::at(x, y)
                };
                if moved {
                    scene.teleport(node, placed);
                } else {
                    scene.set_transform(node, placed);
                }
            }
        }
        self.lying = lying;
        // The player: walking while it moved since the last sync.
        let here = (on, standing.at());
        let walked = self.player_was.is_some_and(|was| was != here);
        self.player_was = Some(here);
        if walked {
            self.walking_since.get_or_insert(seconds);
        } else {
            self.walking_since = None;
        }
        let frame = walk_frame(self.walking_since.map(|since| seconds - since));
        let (figure, shadow) = self.player;
        scene.set_visual(
            figure,
            figure_visual(
                TRAVELLER_TEXTURE,
                traveller_cell(facing_of(standing.facing()), frame),
                Color::WHITE,
            ),
        );
        let (x, y) = place(&standing);
        for node in [figure, shadow] {
            if moved {
                scene.teleport(node, Transform::at(x, y));
            } else {
                scene.set_transform(node, Transform::at(x, y));
            }
        }
        // A line for each act between two villagers both drawn, from the middle of one figure to
        // the middle of the other, put there at once.
        let middle = |at: (f64, f64)| (at.0, at.1 - FIGURE.1 / 2.0);
        let mut shown = marks.acts.iter().filter_map(|act| {
            let from = (*seen_at.get(act.from)?)?;
            let to = (*seen_at.get(act.to)?)?;
            Some((middle(from), middle(to), act.kind))
        });
        for &(line, casing) in &self.lines {
            let Some((from, to, kind)) = shown.next() else {
                scene.set_visible(line, false);
                scene.set_visible(casing, false);
                continue;
            };
            let (across, down) = (to.0 - from.0, to.1 - from.1);
            let length = engine_core::math::sqrt(across * across + down * down);
            let placed = Transform {
                translation: from,
                rotation: engine_core::math::atan2(down, across),
                ..Transform::IDENTITY
            };
            scene.set_visual(line, line_sprite(length, act_color(kind), 0.0));
            scene.set_visual(
                casing,
                line_sprite(length, casing_color(), ACT_CASING / ZOOM),
            );
            for node in [line, casing] {
                scene.teleport(node, placed);
                scene.set_visible(node, true);
            }
        }
        self.seen = seen_at.clone();
        // The ring round the opened villager's middle, if it is drawn.
        let ringed = marks
            .open
            .and_then(|open| seen_at.get(open).copied().flatten())
            .map(middle);
        for node in [self.ring.0, self.ring.1] {
            scene.set_visible(node, ringed.is_some());
            if let Some((x, y)) = ringed {
                scene.teleport(node, Transform::at(x, y));
            }
        }
        // Each sound heard on this map: a ring in its act's colour where it is heard from, over
        // a dark edge, growing and fading over the seconds it is kept (mine).
        let mut heard = marks.sounds.iter().filter(|sound| {
            let age = seconds - sound.seconds;
            sound.map == on && (0.0..SOUND_SECONDS).contains(&age)
        });
        for &(ring, edge) in &self.sounds {
            let Some(sound) = heard.next() else {
                scene.set_visible(ring, false);
                scene.set_visible(edge, false);
                continue;
            };
            let age = (seconds - sound.seconds) / SOUND_SECONDS;
            let across = SOUND_RING.0 + (SOUND_RING.1 - SOUND_RING.0) * age;
            let fade = (1.0 - 0.7 * age) as f32;
            let mut colour = act_color(crate::show::ActKind::of(&sound.action));
            colour.a *= fade;
            let mut dark = casing_color();
            dark.a *= fade;
            let place = (f64::from(sound.at.0) * tile, f64::from(sound.at.1) * tile);
            scene.set_visual(ring, sound_sprite(ring_sprite(), across, colour));
            scene.set_visual(edge, sound_sprite(ring_edge_sprite(), across + 6.0, dark));
            for node in [ring, edge] {
                scene.teleport(node, Transform::at(place.0, place.1));
                scene.set_visible(node, true);
            }
        }
    }
}

/// The ring `ring` made `across` world units wide and tall, tinted `tint`: a sound's ring or its
/// edge.
fn sound_sprite(ring: Visual, across: f64, tint: Color) -> Visual {
    match ring {
        Visual::Sprite(sprite) => Visual::Sprite(Sprite {
            size: (across, across),
            tint,
            ..sprite
        }),
        other => other,
    }
}

/// A wash over a run of cells, `size` world units, tinted `tint`.
fn wash_sprite(size: (f64, f64), tint: Color) -> Visual {
    Visual::Sprite(Sprite {
        texture: SOLID,
        source: solid(),
        size,
        anchor: (0.0, 0.0),
        tint,
    })
}

/// A line `length` long from the node's place, as thick on the screen as the plan's at
/// [`ZOOM`], grown by `casing` world units on every side for a casing.
fn line_sprite(length: f64, tint: Color, casing: f64) -> Visual {
    let size = (length + 2.0 * casing, ACT_LINE / ZOOM + 2.0 * casing);
    Visual::Sprite(Sprite {
        texture: SOLID,
        source: solid(),
        size,
        anchor: (casing / size.0, 0.5),
        tint,
    })
}

/// Where a point in world units is on the screen, in logical pixels, under `view` (level, as the
/// map view's always is).
pub fn to_screen(view: View, (x, y): (f64, f64)) -> (f64, f64) {
    (
        (x - view.center.0) * view.zoom + VIEWPORT.0 / 2.0,
        (y - view.center.1) * view.zoom + VIEWPORT.1 / 2.0,
    )
}

/// Where a point on the screen, in logical pixels, is in world units under `view`.
pub fn to_world(view: View, (x, y): (f64, f64)) -> (f64, f64) {
    (
        (x - VIEWPORT.0 / 2.0) / view.zoom + view.center.0,
        (y - VIEWPORT.1 / 2.0) / view.zoom + view.center.1,
    )
}

/// Adds one map's buildings and things to the scene under a hidden root, and makes its tile
/// layer.
fn draw_map(
    map: &Map,
    map_index: usize,
    inside_of: Option<&str>,
    scene: &mut Scene,
    region: impl Fn(&str) -> RegionId,
) -> Drawn {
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
        .map(|ground| {
            // A ground with a sheet: its 16 pieces, each its frames (map build 7).
            if let Some(frames) = ground_frames(&ground.name) {
                return TileKind {
                    rank: ground.rank,
                    // Its variants' pieces, set by set (decided Nov 17, "Variants scattered").
                    pieces: (0..VARIANTS * 16)
                        .map(|at| (at / 16, (at % 16) as u8))
                        .map(|(variant, piece)| TileArt {
                            frames: (0..frames)
                                .map(|frame| FrameImage {
                                    texture: ground_tile_texture(
                                        &ground.name,
                                        variant,
                                        frame,
                                        piece,
                                    )
                                    .expect("a sheet's piece"),
                                    texels: (f64::from(TILE_PIXELS), f64::from(TILE_PIXELS)),
                                    size: (tile, tile),
                                    anchor: (0.0, 0.0),
                                })
                                .collect(),
                            seconds: GROUND_FRAME_SECONDS,
                        })
                        .collect(),
                };
            }
            TileKind {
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
            }
        })
        .collect();
    // An inside's entrance is a gap in its wall: the wall cell beyond it is drawn as the ground
    // just inside, so the floor runs through (Nov 18, "The floor through the gap").
    let mut grid = map_tiles(map);
    if let Some(way_in) = map.entrance().filter(|_| inside_of.is_some()) {
        if let (Some(gap), Some(inside)) = (
            beyond(way_in.at, way_in.side),
            map.ground_at(way_in.at.0, way_in.at.1),
        ) {
            grid.set(gap.0, gap.1, inside);
        }
    }
    let tiles = TileLayer::new(grid, kinds, tile, (0.0, 0.0), GROUND_LAYER)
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
    for (thing_index, thing) in map.things().iter().enumerate() {
        let roof = roof_sprite(
            roof_texture(map_index, thing_index),
            thing.size,
            (
                f64::from(thing.size.0) * tile,
                f64::from(thing.size.1) * tile,
            ),
        );
        let at = (f64::from(thing.at.0) * tile, f64::from(thing.at.1) * tile);
        let size = (
            f64::from(thing.size.0) * tile,
            f64::from(thing.size.1) * tile,
        );
        match (thing.inside, &thing.inside_map) {
            // A big building: a roofed block, its inside a map of its own.
            (Some(_), Some(_)) => {
                add(scene, ROOFS_LAYER, roof, at);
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
                                add(scene, WALLS_LAYER, wall(side, size), place);
                            }
                        }
                    }
                }
                // Its roof, in its material (decided Nov 17, "A texture per material").
                let roof = add(scene, ROOFS_LAYER, roof, at);
                roofs.push((roof, thing.at, thing.size, thing.name.clone()));
            }
            // A piece of furniture with a sprite: the sprite across its footprint (map build 7,
            // "Generated per kind").
            (None, _) if thing_texture(&thing.kind, thing.size).is_some() => {
                let texture = thing_texture(&thing.kind, thing.size).expect("a sprite");
                let texels = crate::tile_art::TILE;
                // Its shadow first, so it lies beneath: the figures' hard ellipse at its foot,
                // 90% of its width and 8 units tall (Nov 18, "Furniture shadows"; mine).
                let (width, height) = shadow_ellipse().size();
                add(
                    scene,
                    THINGS_LAYER,
                    Visual::Sprite(Sprite {
                        texture: TextureId(FIGURE_SHADOW_TEXTURE),
                        source: Rect {
                            x: 0.0,
                            y: 0.0,
                            width: f64::from(width),
                            height: f64::from(height),
                        },
                        size: (0.9 * size.0, 8.0),
                        anchor: (0.5, 0.5),
                        tint: Color::WHITE,
                    }),
                    (at.0 + size.0 / 2.0, at.1 + size.1 - 2.0),
                );
                add(
                    scene,
                    THINGS_LAYER,
                    Visual::Sprite(Sprite {
                        texture,
                        source: Rect {
                            x: 0.0,
                            y: 0.0,
                            width: f64::from(thing.size.0 * texels),
                            height: f64::from(thing.size.1 * texels),
                        },
                        size,
                        anchor: (0.0, 0.0),
                        tint: Color::WHITE,
                    }),
                    at,
                );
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
    // An inside's entrance: the building's door across it (its gap is in the tile layer, above),
    // drawn while that door is shut.
    let mut entrance = None;
    if let (Some(building), Some(way_in)) = (inside_of, map.entrance()) {
        let (place, size) = edge(way_in.at, way_in.side, tile);
        let node = add(scene, DOORS_LAYER, block("door", size), place);
        entrance = Some((node, building.to_owned()));
    }
    // The place washes: each row's runs of one named place's cells, hidden until felt about.
    let mut washes = Vec::new();
    for y in 0..map.rows() {
        let mut x = 0;
        while x < map.cols() {
            let Some(area) = map.area_at(x, y) else {
                x += 1;
                continue;
            };
            let start = x;
            while x < map.cols() && map.area_at(x, y) == Some(area) {
                x += 1;
            }
            let size = (f64::from(x - start) * tile, tile);
            let visual = wash_sprite(size, Color::TRANSPARENT);
            let node = add(
                scene,
                WASH_LAYER,
                visual,
                (f64::from(start) * tile, f64::from(y) * tile),
            );
            scene.set_visible(node, false);
            washes.push((node, region(&map.areas()[usize::from(area)].name), size));
        }
    }
    Drawn {
        root,
        tiles,
        roofs,
        doors,
        entrance,
        washes,
    }
}
