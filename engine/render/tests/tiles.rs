//! The tile layer (the walkable village, map build 1; `DECISIONS.md`, 2026-11-15, "map build 1,
//! the tile layer"): a grid that says what each cell is, drawn from each ground kind's pieces.
//! The layer picks a cell's piece from its neighbours, draws only the chunks in view, and
//! steps the frames of pieces that move.

use engine_render::backend::RenderBackend;
use engine_render::flipbook::FrameImage;
use engine_render::scene::{Rect, Scene, TextureId, View};
use engine_render::tiles::{
    CHUNK, EAST, EMPTY, NORTH, SOUTH, TileArt, TileGrid, TileKind, TileLayer, WEST, sides, under,
};
use engine_testkit::render::{RecordingBackend, describe};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const TILE: f64 = 32.0;
const LAYER: i32 = 3;
const GRASS: u8 = 0;
const PATH: u8 = 1;
const WATER: u8 = 2;

fn image(texture: u32) -> FrameImage {
    FrameImage {
        texture: TextureId(texture),
        texels: (32.0, 32.0),
        size: (TILE, TILE),
        anchor: (0.0, 0.0),
    }
}

/// A still piece drawn from texture `texture`.
fn still(texture: u32) -> TileArt {
    TileArt {
        frames: vec![image(texture)],
        seconds: 0.0,
    }
}

/// A ground kind with sixteen still pieces: piece `p` of kind `k` is texture `100 k + p`.
fn kind(index: u8, rank: u8) -> TileKind {
    TileKind {
        rank,
        pieces: (0..16)
            .map(|piece| still(u32::from(index) * 100 + piece))
            .collect(),
    }
}

/// Grass lowest, a path over it, and water over both, whose pieces each have two frames half a
/// second long: texture `200 + p` and then `1200 + p`.
fn kinds() -> Vec<TileKind> {
    let water = TileKind {
        rank: 2,
        pieces: (0..16)
            .map(|piece| TileArt {
                frames: vec![image(200 + piece), image(1200 + piece)],
                seconds: 0.5,
            })
            .collect(),
    };
    vec![kind(GRASS, 0), kind(PATH, 1), water]
}

fn ranks() -> Vec<u8> {
    kinds().iter().map(|kind| kind.rank).collect()
}

/// A grid from rows of letters: `g` grass, `p` path, `w` water, `.` nothing.
fn grid(rows: &[&str]) -> TileGrid {
    let mut grid = TileGrid::new(rows[0].len() as u32, rows.len() as u32, EMPTY);
    for (y, row) in rows.iter().enumerate() {
        for (x, letter) in row.chars().enumerate() {
            let kind = match letter {
                'g' => GRASS,
                'p' => PATH,
                'w' => WATER,
                _ => EMPTY,
            };
            grid.set(x as u32, y as u32, kind);
        }
    }
    grid
}

/// A scene whose view puts world units on viewport pixels one for one, so a sprite is drawn
/// where its cell is.
fn scene() -> Scene {
    let mut scene = Scene::new();
    scene.teleport_view(View::new((240.0, 135.0), 1.0));
    scene
}

/// Every sprite the scene draws on the layer: its texture and where it is.
fn drawn(scene: &Scene) -> Vec<(u32, (f64, f64))> {
    let mut backend = RecordingBackend::default();
    backend.submit(&scene.frame(1.0, (480.0, 270.0)));
    let prefix = format!("world layer {LAYER}: sprite texture ");
    describe(&backend.frames.pop().unwrap())
        .iter()
        .filter_map(|line| line.strip_prefix(&prefix))
        .map(|rest| {
            let (texture, place) = rest.split_once(" at (").expect("a place");
            let place = place.split(')').next().unwrap();
            let (x, y) = place.split_once(", ").unwrap();
            (
                texture.parse().unwrap(),
                (x.parse().unwrap(), y.parse().unwrap()),
            )
        })
        .collect()
}

/// A view over cells `x..x + cols` and `y..y + rows` of a layer whose origin is nought.
fn over(x: u32, y: u32, cols: u32, rows: u32) -> Rect {
    Rect {
        x: f64::from(x) * TILE,
        y: f64::from(y) * TILE,
        width: f64::from(cols) * TILE,
        height: f64::from(rows) * TILE,
    }
}

fn layer(rows: &[&str]) -> TileLayer {
    TileLayer::new(grid(rows), kinds(), TILE, (0.0, 0.0), LAYER).unwrap()
}

// --- which piece ---

#[test]
fn a_cells_piece_is_picked_by_which_sides_continue() {
    let ranks = ranks();
    // Grass everywhere: every side continues, and the map's edge counts as more of the same.
    let lawn = grid(&["ggg", "ggg", "ggg"]);
    for (x, y) in [(1, 1), (0, 0), (2, 1)] {
        assert_eq!(sides(&lawn, &ranks, x, y), NORTH | EAST | SOUTH | WEST);
    }
    // A path running east to west through grass: it continues east and west, and stops
    // against the grass to the north and south, which ranks below it.
    let lane = grid(&["ggg", "ppp", "ggg"]);
    assert_eq!(sides(&lane, &ranks, 1, 1), EAST | WEST);
    assert_eq!(
        sides(&lane, &ranks, 0, 1),
        EAST | WEST,
        "the map's edge continues"
    );
    // The grass beside it is not edged: what ranks above it covers its side.
    assert_eq!(sides(&lane, &ranks, 1, 0), NORTH | EAST | SOUTH | WEST);
    // A lone path cell continues nowhere.
    let spot = grid(&["ggg", "gpg", "ggg"]);
    assert_eq!(sides(&spot, &ranks, 1, 1), 0);
    // Nothing is below everything: a cell stops against an empty neighbour.
    let shore = grid(&["g.", "gg"]);
    assert_eq!(sides(&shore, &ranks, 0, 0), NORTH | SOUTH | WEST);
}

#[test]
fn what_shows_under_an_edge_is_the_lowest_neighbour_below_it() {
    let ranks = ranks();
    let spot = grid(&["ggg", "gpg", "ggg"]);
    assert_eq!(under(&spot, &ranks, 1, 1), Some(GRASS));
    assert_eq!(
        under(&spot, &ranks, 0, 0),
        None,
        "nothing ranks below grass"
    );
    // Water between grass and path shows the grass, the lower of the two.
    let pond = grid(&["gwp"]);
    assert_eq!(under(&pond, &ranks, 1, 0), Some(GRASS));
    // A cell with no lower neighbour shows nothing under it, and nor does one beside nothing.
    assert_eq!(under(&grid(&["www"]), &ranks, 1, 0), None);
    assert_eq!(under(&grid(&["g."]), &ranks, 0, 0), None);
}

// --- drawing ---

#[test]
fn each_cell_is_drawn_at_its_place_with_its_piece() {
    let mut scene = scene();
    let mut layer = TileLayer::new(
        grid(&["ggg", "gpg", "ggg"]),
        kinds(),
        TILE,
        (10.0, 20.0),
        LAYER,
    )
    .unwrap();
    layer.sync(&mut scene, over(0, 0, 3, 3), 0.0);
    let drawn = drawn(&scene);
    // Nine cells, and the grass that shows under the path's edges.
    assert_eq!(drawn.len(), 10, "{drawn:?}");
    assert_eq!(layer.shown(), 10);
    // Grass with every side continuing is its piece 15, at the layer's origin plus the cell.
    assert!(drawn.contains(&(15, (10.0, 20.0))));
    assert!(drawn.contains(&(15, (74.0, 84.0))), "{drawn:?}");
    // The lone path cell is the path's piece 0, drawn after the whole grass under it.
    let under = drawn
        .iter()
        .position(|&sprite| sprite == (15, (42.0, 52.0)));
    let own = drawn
        .iter()
        .position(|&sprite| sprite == (100, (42.0, 52.0)));
    assert!(under.is_some() && own.is_some() && under < own, "{drawn:?}");
}

#[test]
fn nothing_is_drawn_for_an_empty_cell() {
    let mut scene = scene();
    let mut layer = layer(&["g.", ".."]);
    layer.sync(&mut scene, over(0, 0, 2, 2), 0.0);
    assert_eq!(drawn(&scene).len(), 1);
}

#[test]
fn a_kind_with_one_piece_uses_it_whatever_its_neighbours() {
    let plain = TileKind {
        rank: 1,
        pieces: vec![still(900)],
    };
    let mut scene = scene();
    let mut layer = TileLayer::new(
        grid(&["gpg"]),
        vec![kind(GRASS, 0), plain],
        TILE,
        (0.0, 0.0),
        LAYER,
    )
    .unwrap();
    layer.sync(&mut scene, over(0, 0, 3, 1), 0.0);
    assert!(drawn(&scene).contains(&(900, (32.0, 0.0))));
}

// --- only what is in view ---

#[test]
fn only_the_chunks_in_view_are_drawn() {
    let side = CHUNK * 8;
    let rows: Vec<String> = (0..side).map(|_| "g".repeat(side as usize)).collect();
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    let mut scene = scene();
    let mut layer = layer(&rows);
    let chunk = (CHUNK * CHUNK) as usize;
    // A view inside the first chunk draws that chunk and no other.
    layer.sync(&mut scene, over(1, 1, 2, 2), 0.0);
    assert_eq!(layer.shown(), chunk);
    assert_eq!(drawn(&scene).len(), chunk);
    // A view across the corner where four chunks meet draws the four.
    layer.sync(&mut scene, over(CHUNK - 1, CHUNK - 1, 2, 2), 0.0);
    assert_eq!(layer.shown(), 4 * chunk);
    // Moved far away, the old chunks are let go and the new one drawn.
    layer.sync(&mut scene, over(CHUNK * 5 + 1, CHUNK * 5 + 1, 2, 2), 0.0);
    assert_eq!(layer.shown(), chunk);
    let drawn = drawn(&scene);
    assert_eq!(drawn.len(), chunk);
    let far = f64::from(CHUNK * 5) * TILE;
    assert!(
        drawn.iter().all(|&(_, (x, y))| x >= far && y >= far),
        "{drawn:?}"
    );
    // A view off the map draws nothing, and clearing lets everything go.
    layer.sync(&mut scene, over(side + 4, 0, 2, 2), 0.0);
    assert_eq!(layer.shown(), 0);
    layer.sync(&mut scene, over(0, 0, 2, 2), 0.0);
    layer.clear(&mut scene);
    assert_eq!((layer.shown(), drawn_count(&scene)), (0, 0));
}

fn drawn_count(scene: &Scene) -> usize {
    drawn(scene).len()
}

// --- changing a cell ---

#[test]
fn a_changed_cell_redraws_itself_and_its_neighbours() {
    let mut scene = scene();
    let mut layer = layer(&["ggg", "ppp", "ggg"]);
    layer.sync(&mut scene, over(0, 0, 3, 3), 0.0);
    // The middle of the lane continues east and west: piece 10.
    assert!(drawn(&scene).contains(&(100 + u32::from(EAST | WEST), (32.0, 32.0))));
    // Turn its east end to grass: the middle now continues west only.
    assert!(layer.set(2, 1, GRASS));
    assert_eq!(layer.grid().get(2, 1), Some(GRASS));
    layer.sync(&mut scene, over(0, 0, 3, 3), 0.0);
    let now = drawn(&scene);
    assert!(
        now.contains(&(100 + u32::from(WEST), (32.0, 32.0))),
        "{now:?}"
    );
    assert!(now.contains(&(15, (64.0, 32.0))), "the new grass: {now:?}");
    // A cell off the map, or a kind the layer doesn't have, changes nothing.
    assert!(!layer.set(9, 9, GRASS));
    assert!(!layer.set(0, 0, 7));
}

// --- pieces that move ---

#[test]
fn a_piece_with_frames_steps_through_them_in_time() {
    let mut scene = scene();
    let mut layer = layer(&["www", "ggg"]);
    let view = over(0, 0, 3, 2);
    // The water stops against the grass to its south, and the grass shows whole under it.
    let water = u32::from(NORTH | EAST | WEST);
    layer.sync(&mut scene, view, 0.0);
    assert!(drawn(&scene).contains(&(200 + water, (32.0, 0.0))));
    // Half a second a frame: the second frame from 0.5, the first again from 1.
    layer.sync(&mut scene, view, 0.6);
    let later = drawn(&scene);
    assert!(later.contains(&(1200 + water, (32.0, 0.0))), "{later:?}");
    assert!(
        later.contains(&(15, (32.0, 32.0))),
        "the grass is as it was"
    );
    layer.sync(&mut scene, view, 1.1);
    assert!(drawn(&scene).contains(&(200 + water, (32.0, 0.0))));
    // The same count of sprites throughout (three of water, the grass under each, and three of
    // grass): frames change in place.
    assert_eq!(layer.shown(), 9);
}

// --- a layer that cannot be made ---

#[test]
fn a_layer_whose_parts_do_not_fit_is_refused() {
    let make = |grid: TileGrid, kinds: Vec<TileKind>, tile: f64| {
        TileLayer::new(grid, kinds, tile, (0.0, 0.0), LAYER)
    };
    // A kind has one piece or sixteen.
    let two = TileKind {
        rank: 0,
        pieces: vec![still(1), still(2)],
    };
    assert!(make(grid(&["g"]), vec![two], TILE).is_err());
    // A piece has at least one frame, and frames that move have a length.
    let none = TileKind {
        rank: 0,
        pieces: vec![TileArt {
            frames: Vec::new(),
            seconds: 0.0,
        }],
    };
    assert!(make(grid(&["g"]), vec![none], TILE).is_err());
    let stuck = TileKind {
        rank: 0,
        pieces: vec![TileArt {
            frames: vec![image(1), image(2)],
            seconds: 0.0,
        }],
    };
    assert!(make(grid(&["g"]), vec![stuck], TILE).is_err());
    // Every cell names a kind the layer has, or nothing.
    assert!(make(grid(&["gw"]), vec![kind(GRASS, 0)], TILE).is_err());
    // And a tile has a size.
    assert!(make(grid(&["g"]), kinds(), 0.0).is_err());
    assert!(make(grid(&["g"]), kinds(), TILE).is_ok());
}

// --- variants (the walkable village, map build 7; DECISIONS.md, Nov 17, "Variants scattered") ---

/// A kind may hold several sets of sixteen pieces, its variants: each cell is drawn from the set
/// `variant(x, y, count)` picks, a fixed hash of where it is, so the same grid always looks the
/// same and the sets are spread over it. 17 or 24 pieces are refused.
#[test]
fn a_kind_with_variants_draws_each_cell_from_the_set_its_place_picks() {
    use engine_render::tiles::variant;
    // Grass in two sets: set v's piece p is texture 500 v + p.
    let grass = TileKind {
        rank: 0,
        pieces: (0..32)
            .map(|piece| still(500 * (piece / 16) + piece % 16))
            .collect(),
    };
    let rows = ["gggggggg"; 8];
    let mut layer =
        TileLayer::new(grid(&rows), vec![grass.clone()], TILE, (0.0, 0.0), LAYER).unwrap();
    let mut scene = scene();
    layer.sync(&mut scene, over(0, 0, 8, 8), 0.0);
    let cells = drawn(&scene);
    assert_eq!(cells.len(), 64);
    let mut sets = [0; 2];
    for (texture, (x, y)) in &cells {
        let (cx, cy) = ((x / TILE) as u32, (y / TILE) as u32);
        let set = variant(cx, cy, 2);
        assert_eq!(*texture / 500, set, "cell {cx},{cy}");
        // Every side continues inside a field of grass but at the map's edge too.
        assert_eq!(*texture % 500, 15, "cell {cx},{cy}");
        sets[set as usize] += 1;
    }
    assert!(sets[0] > 10 && sets[1] > 10, "both sets are used: {sets:?}");
    // The same grid draws the same again.
    let mut again = TileLayer::new(grid(&rows), vec![grass], TILE, (0.0, 0.0), LAYER).unwrap();
    let mut other = scene_again();
    again.sync(&mut other, over(0, 0, 8, 8), 0.0);
    assert_eq!(drawn(&other), cells);
    // Four sets are spread too, and a variant is below the count.
    let picked: std::collections::BTreeSet<u32> = (0..8)
        .flat_map(|x| (0..8).map(move |y| variant(x, y, 4)))
        .collect();
    assert_eq!(picked.len(), 4);
    assert_eq!(variant(3, 5, 1), 0);
    // A kind's pieces are one, or sixteen a set.
    for count in [17, 24] {
        let odd = TileKind {
            rank: 0,
            pieces: (0..count).map(still).collect(),
        };
        assert!(TileLayer::new(grid(&["g"]), vec![odd], TILE, (0.0, 0.0), LAYER).is_err());
    }
}

fn scene_again() -> Scene {
    scene()
}
