//! Maps (the walkable village, map build 2; `docs/spec/map.md`; `DECISIONS.md`, 2026-11-15,
//! "map build 2, the map as data"): a game's [`Map`] read into the parts that use it. The map
//! crate knows nothing of drawing, collision or paths; these three functions are where they
//! meet it.
//!
//! - [`map_tiles`] and [`map_ranks`]: the ground as the renderer's tile grid, and each ground's
//!   rank by its index, for a [`TileLayer`](engine_render::tiles::TileLayer) whose kinds are in
//!   the map's order of grounds.
//! - [`map_solids`]: collision, solid wherever the map can't be walked.
//! - [`map_nav`]: the grid paths are found on, every open cell costing the same.
//!
//! Each is made once from a map. A map that changes afterwards (the editor's) is read again.

use engine_behavior::path::{NavGrid, StepCosts, WALL};
use engine_core::vec::IVec2;
use engine_map::Map;
use engine_physics::{Solids, TileMap};
use engine_render::tiles::TileGrid;

/// The map's ground as a tile grid: each cell holds the index of its ground.
pub fn map_tiles(map: &Map) -> TileGrid {
    let mut grid = TileGrid::new(map.cols(), map.rows(), 0);
    for y in 0..map.rows() {
        for x in 0..map.cols() {
            if let Some(ground) = map.ground_at(x, y) {
                grid.set(x, y, ground);
            }
        }
    }
    grid
}

/// Each ground's rank, by its index: what the tile layer's [`sides`](engine_render::tiles::sides)
/// takes.
pub fn map_ranks(map: &Map) -> Vec<u8> {
    map.grounds().iter().map(|ground| ground.rank).collect()
}

/// The map as collision on `layer` (a bit set): a cell is solid where it can't be walked, for
/// its ground or for a solid thing on it. A cell is the map's tile across in world units, and
/// the map's first cell is at the origin.
pub fn map_solids(map: &Map, layer: u32) -> Solids {
    let tile = map.tile() as i32;
    let mut tiles = TileMap::new(
        IVec2 { x: 0, y: 0 },
        IVec2 { x: tile, y: tile },
        map.cols(),
        map.rows(),
        layer,
    );
    for y in 0..map.rows() {
        for x in 0..map.cols() {
            tiles.set(x as i32, y as i32, !map.walkable(x, y));
        }
    }
    Solids::new(Vec::new(), Some(tiles), tile)
}

/// The grid paths are found on: every cell that can be walked costs 1, since everything open
/// walks the same (decided Nov 15), and every other cell is a wall.
pub fn map_nav(map: &Map) -> NavGrid {
    let mut costs = Vec::with_capacity(map.cols() as usize * map.rows() as usize);
    for y in 0..map.rows() {
        for x in 0..map.cols() {
            costs.push(if map.walkable(x, y) { 1 } else { WALL });
        }
    }
    NavGrid::new(map.cols(), map.rows(), costs, StepCosts::default())
        .expect("a map has a cell for every cost, and no cost is 0")
}

/// Where a view of `view` tiles across and down that follows someone at `at` (in tiles) puts its
/// top-left corner, on a map of `map` cells: centred on them, and kept within the map's edges;
/// on a map smaller than the view, as an inside may be, the map centred in it instead (the
/// walkable village, map build 6; decided Nov 15, "Close in following the player character that
/// you are moving").
pub fn view_following(at: (f32, f32), view: (f32, f32), map: (u32, u32)) -> (f32, f32) {
    let along = |at: f32, view: f32, map: u32| {
        let map = map as f32;
        if map <= view {
            (map - view) / 2.0
        } else {
            (at - view / 2.0).clamp(0.0, map - view)
        }
    };
    (along(at.0, view.0, map.0), along(at.1, view.1, map.1))
}
