//! Solids: boxes and a solid-tile map, with a grid over the boxes. Boxes may be added, removed,
//! enabled or disabled and moved by handle at run time (track B1a).

use engine_core::vec::IVec2;

use crate::aabb::{Aabb, FAR, Span};
use crate::slope::{GroundLine, Ramp, SlopeTile};

/// A solid box's slot: its index in the list given to [`Solids::new`], or the slot
/// [`Solids::add_box`] gave it. A removed box's slot is reused, so queries name boxes by slot and
/// edits take a [`SolidHandle`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SolidId(pub u32);

/// A box's handle for run-time edits (track B1a; `DECISIONS.md`, 2026-11-17, "Track B beside
/// lanternfold's ECS port"): its slot and the slot's generation. Once the box is removed the
/// handle is stale, and using it is an error: a panic in debug builds, ignored in release.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SolidHandle {
    id: SolidId,
    generation: u32,
}

impl SolidHandle {
    /// The box's slot, as queries name it.
    pub fn id(self) -> SolidId {
        self.id
    }
}

/// A box slot's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Slot {
    generation: u32,
    live: bool,
    enabled: bool,
    /// Solid from above only (track B2a).
    one_way: bool,
    /// Its surface tags (track B5b).
    surface: Surface,
}

/// Which solid a query or a move met. Results sort in this order: tiles by row, then column (a
/// slope tile is a tile); then boxes by id; then ground lines by line, then segment; then the
/// outside of the tile map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SolidRef {
    Tile {
        row: i32,
        col: i32,
    },
    Box(SolidId),
    /// A segment of a ground line ([`Solids::with_lines`]), by the line's index and the segment's.
    Line {
        line: u32,
        segment: u32,
    },
    /// Outside the tile map's bounds, when [`TileMap::outside_solid`] is set.
    Outside,
}

/// The heights a solid fills, `[z0, z1)` in whole units above the plane (track G, M9 step 3,
/// the design's X-Q1). Only casts read it ([`Solids::cast`]): a low fence stops feet at every
/// height but stops a shot only below its top.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HeightSpan {
    pub z0: i32,
    pub z1: i32,
}

impl HeightSpan {
    /// Panics if `z1` is below `z0`. Equal ends make an empty span, which no cast meets.
    pub fn new(z0: i32, z1: i32) -> Self {
        assert!(z0 <= z1, "a height span needs z0 <= z1: {z0} to {z1}");
        HeightSpan { z0, z1 }
    }
}

/// A solid box on the layers in `layer` (a bit set).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SolidBox {
    pub aabb: Aabb,
    pub layer: u32,
    /// The heights it fills, for casts; `None` is every height. Queries and moves ignore it.
    pub height: Option<HeightSpan>,
}

/// A grid of solid or empty tiles, `tile` units each, with tile (0, 0) at `origin`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TileMap {
    origin: IVec2,
    tile: IVec2,
    cols: u32,
    rows: u32,
    solid: Vec<bool>,
    /// Each tile's slope, if it has one (a slope tile is not solid whole).
    slopes: Vec<Option<SlopeTile>>,
    /// Whether each solid tile is one-way (track B2a; see [`Solids::set_one_way`]).
    one_way: Vec<bool>,
    /// Each tile's surface tags (track B5b).
    surfaces: Vec<Surface>,
    /// Whether any tile has ever had surface tags set.
    tagged: bool,
    /// The layers every tile (and the outside) is on.
    pub layer: u32,
    /// Whether everything outside the map's bounds counts as solid.
    pub outside_solid: bool,
    /// The heights every tile (and the outside) fills, for casts; `None` is every height.
    pub height: Option<HeightSpan>,
}

impl TileMap {
    /// An empty map. Panics if a tile side is below 1.
    pub fn new(origin: IVec2, tile: IVec2, cols: u32, rows: u32, layer: u32) -> Self {
        assert!(
            tile.x >= 1 && tile.y >= 1,
            "tiles must be at least 1 unit: {tile:?}"
        );
        TileMap {
            origin,
            tile,
            cols,
            rows,
            solid: vec![false; cols as usize * rows as usize],
            slopes: vec![None; cols as usize * rows as usize],
            one_way: vec![false; cols as usize * rows as usize],
            surfaces: vec![Surface::NONE; cols as usize * rows as usize],
            tagged: false,
            layer,
            outside_solid: false,
            height: None,
        }
    }

    /// A map from text rows, top row first, where `#` is solid. Panics if the rows differ in
    /// length.
    pub fn from_rows(origin: IVec2, tile: IVec2, rows: &[&str], layer: u32) -> Self {
        let cols = rows.first().map_or(0, |r| r.len());
        let mut map = TileMap::new(origin, tile, cols as u32, rows.len() as u32, layer);
        for (row, text) in rows.iter().enumerate() {
            assert_eq!(text.len(), cols, "tile rows must be the same length");
            for (col, c) in text.bytes().enumerate() {
                map.set(col as i32, row as i32, c == b'#');
            }
        }
        map
    }

    pub fn cols(&self) -> u32 {
        self.cols
    }

    pub fn rows(&self) -> u32 {
        self.rows
    }

    pub fn origin(&self) -> IVec2 {
        self.origin
    }

    pub fn tile(&self) -> IVec2 {
        self.tile
    }

    fn index(&self, col: i32, row: i32) -> Option<usize> {
        let inside = col >= 0 && row >= 0 && (col as u32) < self.cols && (row as u32) < self.rows;
        inside.then(|| row as usize * self.cols as usize + col as usize)
    }

    /// Sets one tile. Panics outside the map.
    pub fn set(&mut self, col: i32, row: i32, solid: bool) {
        let i = self
            .index(col, row)
            .unwrap_or_else(|| panic!("tile ({col}, {row}) is outside the map"));
        self.solid[i] = solid;
        self.slopes[i] = None;
        self.one_way[i] = false;
        self.surfaces[i] = Surface::NONE;
    }

    /// Makes one tile a slope tile (not solid whole). Panics outside the map.
    pub fn set_slope(&mut self, col: i32, row: i32, slope: SlopeTile) {
        let i = self
            .index(col, row)
            .unwrap_or_else(|| panic!("tile ({col}, {row}) is outside the map"));
        self.solid[i] = false;
        self.slopes[i] = Some(slope);
        self.one_way[i] = false;
        self.surfaces[i] = Surface::NONE;
    }

    /// Makes one solid tile one-way, or two-way again (track B2a; see [`Solids::set_one_way`]). Setting
    /// the tile again, or making it a slope, makes it two-way. Panics outside the map.
    pub fn set_one_way(&mut self, col: i32, row: i32, one_way: bool) {
        let i = self
            .index(col, row)
            .unwrap_or_else(|| panic!("tile ({col}, {row}) is outside the map"));
        self.one_way[i] = one_way;
    }

    /// Sets one tile's surface tags (track B5b; see [`Surface`]). Setting the tile again, or making it
    /// a slope, clears them. Panics outside the map.
    pub fn set_surface(&mut self, col: i32, row: i32, surface: Surface) {
        let i = self
            .index(col, row)
            .unwrap_or_else(|| panic!("tile ({col}, {row}) is outside the map"));
        self.surfaces[i] = surface;
        self.tagged |= surface != Surface::NONE;
    }

    /// One tile's surface tags; none outside the map.
    pub fn surface(&self, col: i32, row: i32) -> Surface {
        self.index(col, row)
            .map_or(Surface::NONE, |i| self.surfaces[i])
    }

    /// Whether a tile is a one-way solid tile.
    pub fn is_one_way(&self, col: i32, row: i32) -> bool {
        self.index(col, row)
            .is_some_and(|i| self.solid[i] && self.one_way[i])
    }

    /// A tile's slope, if it is a slope tile.
    pub fn slope(&self, col: i32, row: i32) -> Option<SlopeTile> {
        self.index(col, row).and_then(|i| self.slopes[i])
    }

    /// A slope tile's outline in world units, for drawing it (the debug overlay, track A step 2):
    /// its bottom left corner, its top at the left side, its top at the right side and its bottom
    /// right corner. A 45° tile repeats a corner where its top meets its bottom. None unless the
    /// tile is a slope tile.
    pub fn slope_outline(&self, col: i32, row: i32) -> Option<[(f64, f64); 4]> {
        let ramp = self.ramp(col as i64, row as i64)?;
        let (x0, x1, bottom) = (ramp.x0 as f64, ramp.x1 as f64, ramp.bottom as f64);
        let (ya, yb) = (ramp.ya2 as f64 / 2.0, ramp.yb2 as f64 / 2.0);
        Some([(x0, bottom), (x0, ya), (x1, yb), (x1, bottom)])
    }

    /// The ramp a slope tile makes.
    pub(crate) fn ramp(&self, col: i64, row: i64) -> Option<Ramp> {
        self.slope(col as i32, row as i32)
            .map(|slope| slope.ramp(&self.tile_span(col, row)))
    }

    /// Whether a tile in the map is solid; tiles outside the map read as empty here (see
    /// [`TileMap::outside_solid`]).
    pub fn is_solid(&self, col: i32, row: i32) -> bool {
        self.index(col, row).is_some_and(|i| self.solid[i])
    }

    /// The box one tile covers.
    pub fn tile_box(&self, col: i32, row: i32) -> Aabb {
        Aabb::new(
            IVec2::new(
                self.origin.x + col * self.tile.x,
                self.origin.y + row * self.tile.y,
            ),
            self.tile,
        )
    }

    /// The box the whole map covers.
    pub fn bounds(&self) -> Aabb {
        Aabb::new(
            self.origin,
            IVec2::new(
                self.cols as i32 * self.tile.x,
                self.rows as i32 * self.tile.y,
            ),
        )
    }

    /// The tiles a span overlaps, clamped to the map: `(col0, col1, row0, row1)`, inclusive,
    /// empty when `col0 > col1` or `row0 > row1`.
    fn covered(&self, s: &Span) -> (i64, i64, i64, i64) {
        let (ox, oy) = (self.origin.x as i64, self.origin.y as i64);
        let (tw, th) = (self.tile.x as i64, self.tile.y as i64);
        // Tile c overlaps [x0, x1) when ox + c*tw < x1 and x0 < ox + (c + 1)*tw.
        let c0 = (s.x0 - ox).div_euclid(tw).max(0);
        let c1 = ceil_div(s.x1 - ox, tw).min(self.cols as i64) - 1;
        let r0 = (s.y0 - oy).div_euclid(th).max(0);
        let r1 = ceil_div(s.y1 - oy, th).min(self.rows as i64) - 1;
        (c0, c1, r0, r1)
    }

    pub(crate) fn tile_span(&self, col: i64, row: i64) -> Span {
        let x0 = self.origin.x as i64 + col * self.tile.x as i64;
        let y0 = self.origin.y as i64 + row * self.tile.y as i64;
        Span {
            x0,
            y0,
            x1: x0 + self.tile.x as i64,
            y1: y0 + self.tile.y as i64,
        }
    }

    /// The outside of the map as four half-planes (they overlap at the corners).
    pub(crate) fn outside(&self) -> [Span; 4] {
        let b = Span::of(&self.bounds());
        [
            Span {
                x0: -FAR,
                y0: -FAR,
                x1: b.x0,
                y1: FAR,
            },
            Span {
                x0: b.x1,
                y0: -FAR,
                x1: FAR,
                y1: FAR,
            },
            Span {
                x0: -FAR,
                y0: -FAR,
                x1: FAR,
                y1: b.y0,
            },
            Span {
                x0: -FAR,
                y0: b.y1,
                x1: FAR,
                y1: FAR,
            },
        ]
    }
}

fn ceil_div(a: i64, b: i64) -> i64 {
    -((-a).div_euclid(b))
}

/// A dense uniform grid over the live, enabled boxes' bounds. Each box is listed in every cell its
/// closed extent touches (so zero-size boxes are found too), in id order. Boxes go in and out one
/// at a time (track B1a); a box outside the grid's bounds grows the grid, rebuilt over every box
/// it holds, so every box listed always lies within it (casts walk only its cells).
#[derive(Clone, Debug)]
pub(crate) struct StaticGrid {
    pub(crate) x0: i64,
    pub(crate) y0: i64,
    pub(crate) cell: i64,
    pub(crate) cols: i64,
    pub(crate) rows: i64,
    /// Each cell's box ids, ascending.
    cells: Vec<Vec<u32>>,
    /// The bounds it covers, if it holds anything.
    bounds: Option<Span>,
}

impl StaticGrid {
    fn new<'a>(boxes: impl Iterator<Item = (u32, &'a SolidBox)> + Clone, cell: i32) -> Self {
        let cell = cell as i64;
        let bounds = boxes
            .clone()
            .map(|(_, b)| Span::of(&b.aabb))
            .reduce(|a, b| a.union(&b));
        let mut grid = StaticGrid {
            x0: 0,
            y0: 0,
            cell,
            cols: 0,
            rows: 0,
            cells: Vec::new(),
            bounds,
        };
        let Some(bounds) = bounds else {
            return grid;
        };
        grid.x0 = bounds.x0;
        grid.y0 = bounds.y0;
        grid.cols = (bounds.x1 - bounds.x0).div_euclid(cell) + 1;
        grid.rows = (bounds.y1 - bounds.y0).div_euclid(cell) + 1;
        grid.cells = vec![Vec::new(); (grid.cols * grid.rows) as usize];
        for (id, b) in boxes {
            grid.put(id, &Span::of(&b.aabb));
        }
        grid
    }

    /// Whether `s` lies within the grid's bounds.
    fn covers(&self, s: &Span) -> bool {
        self.bounds
            .is_some_and(|b| b.x0 <= s.x0 && b.y0 <= s.y0 && s.x1 <= b.x1 && s.y1 <= b.y1)
    }

    /// Lists `id` in every cell `s` touches, keeping each cell ascending. `s` lies within the grid.
    fn put(&mut self, id: u32, s: &Span) {
        let (x0, y0, cell, cols, rows) = (self.x0, self.y0, self.cell, self.cols, self.rows);
        let cells = &mut self.cells;
        for_cells_in(x0, y0, cell, cols, rows, s, |i| {
            if let Err(at) = cells[i].binary_search(&id) {
                cells[i].insert(at, id);
            }
        });
    }

    /// Takes `id` out of every cell `s` touches.
    fn take(&mut self, id: u32, s: &Span) {
        let (x0, y0, cell, cols, rows) = (self.x0, self.y0, self.cell, self.cols, self.rows);
        let cells = &mut self.cells;
        for_cells_in(x0, y0, cell, cols, rows, s, |i| {
            if let Ok(at) = cells[i].binary_search(&id) {
                cells[i].remove(at);
            }
        });
    }

    fn for_cells(&self, s: &Span, f: impl FnMut(usize)) {
        for_cells_in(self.x0, self.y0, self.cell, self.cols, self.rows, s, f);
    }

    /// The ids listed in one cell, which must be inside the grid.
    pub(crate) fn cell_items(&self, col: i64, row: i64) -> &[u32] {
        &self.cells[(row * self.cols + col) as usize]
    }

    /// The ids in every cell `s` touches, with repeats.
    fn candidates(&self, s: &Span, out: &mut Vec<u32>) {
        self.for_cells(s, |i| out.extend_from_slice(&self.cells[i]));
    }
}

/// Calls `f` for each cell index the closed extent of `s` touches, clamped to the grid.
fn for_cells_in(
    x0: i64,
    y0: i64,
    cell: i64,
    cols: i64,
    rows: i64,
    s: &Span,
    mut f: impl FnMut(usize),
) {
    if cols == 0 || rows == 0 {
        return;
    }
    let clamp_x = |v: i64| (v - x0).div_euclid(cell).clamp(0, cols - 1);
    let clamp_y = |v: i64| (v - y0).div_euclid(cell).clamp(0, rows - 1);
    for cy in clamp_y(s.y0)..=clamp_y(s.y1) {
        for cx in clamp_x(s.x0)..=clamp_x(s.x1) {
            f((cy * cols + cx) as usize);
        }
    }
}

/// Every static solid in a level: the game keeps one as a resource.
#[derive(Clone, Debug)]
pub struct Solids {
    /// Every box slot's box, removed and disabled ones too (see [`Solids::live_boxes`]).
    pub(crate) boxes: Vec<SolidBox>,
    slots: Vec<Slot>,
    pub(crate) tiles: Option<TileMap>,
    pub(crate) grid: StaticGrid,
    pub(crate) lines: Vec<GroundLine>,
    /// The grid's cell size.
    cell: i32,
    /// Whether any box has ever had surface tags set (track B5b): a quick no for the controller.
    tagged: bool,
}

impl Solids {
    /// Builds the grid over `boxes` with cells `cell` units wide. The cell size changes speed
    /// only, never results. Panics if `cell` is below 1.
    pub fn new(boxes: Vec<SolidBox>, tiles: Option<TileMap>, cell: i32) -> Self {
        assert!(cell >= 1, "the grid cell must be at least 1 unit: {cell}");
        let grid = StaticGrid::new(boxes.iter().enumerate().map(|(i, b)| (i as u32, b)), cell);
        let slot = Slot {
            generation: 0,
            live: true,
            enabled: true,
            one_way: false,
            surface: Surface::NONE,
        };
        Solids {
            slots: vec![slot; boxes.len()],
            boxes,
            tiles,
            grid,
            lines: Vec::new(),
            cell,
            tagged: false,
        }
    }

    /// The live boxes the grid holds: live and enabled, by slot.
    fn gridded(&self) -> impl Iterator<Item = (u32, &SolidBox)> + Clone {
        self.boxes
            .iter()
            .zip(&self.slots)
            .enumerate()
            .filter(|(_, (_, s))| s.live && s.enabled)
            .map(|(i, (b, _))| (i as u32, b))
    }

    /// Lists slot `id` in the grid, growing the grid first if its box lies outside it.
    fn grid_put(&mut self, id: u32) {
        let span = Span::of(&self.boxes[id as usize].aabb);
        if self.grid.covers(&span) {
            self.grid.put(id, &span);
        } else {
            self.grid = StaticGrid::new(self.gridded(), self.cell);
        }
    }

    fn grid_take(&mut self, id: u32) {
        let span = Span::of(&self.boxes[id as usize].aabb);
        self.grid.take(id, &span);
    }

    /// Whether `handle` names a live box; an error otherwise (a panic in debug builds).
    fn check(&self, handle: SolidHandle) -> bool {
        let ok = self.is_live(handle);
        debug_assert!(ok, "a stale solid handle: {handle:?}");
        ok
    }

    /// Adds `solid` in the lowest free slot (or a new one), enabled, and gives its handle.
    pub fn add_box(&mut self, solid: SolidBox) -> SolidHandle {
        let free = self.slots.iter().position(|s| !s.live);
        let id = match free {
            Some(i) => {
                self.boxes[i] = solid;
                let slot = &mut self.slots[i];
                slot.generation = slot.generation.wrapping_add(1);
                slot.live = true;
                slot.enabled = true;
                slot.one_way = false;
                slot.surface = Surface::NONE;
                i as u32
            }
            None => {
                self.boxes.push(solid);
                self.slots.push(Slot {
                    generation: 0,
                    live: true,
                    enabled: true,
                    one_way: false,
                    surface: Surface::NONE,
                });
                self.boxes.len() as u32 - 1
            }
        };
        self.grid_put(id);
        SolidHandle {
            id: SolidId(id),
            generation: self.slots[id as usize].generation,
        }
    }

    /// Removes a box; its handle is stale from here on and its slot free for the next add.
    pub fn remove_box(&mut self, handle: SolidHandle) {
        if !self.check(handle) {
            return;
        }
        let i = handle.id.0 as usize;
        if self.slots[i].enabled {
            self.grid_take(handle.id.0);
        }
        self.slots[i].live = false;
    }

    /// Turns a box on or off: off, it keeps its handle and slot but blocks nothing.
    pub fn set_enabled(&mut self, handle: SolidHandle, enabled: bool) {
        if !self.check(handle) {
            return;
        }
        let i = handle.id.0 as usize;
        if self.slots[i].enabled == enabled {
            return;
        }
        if enabled {
            self.slots[i].enabled = true;
            self.grid_put(handle.id.0);
        } else {
            self.grid_take(handle.id.0);
            self.slots[i].enabled = false;
        }
    }

    /// Places a box at `aabb`, as a teleport: nothing it meets on the way is pushed or carried.
    pub fn move_box(&mut self, handle: SolidHandle, aabb: Aabb) {
        if !self.check(handle) {
            return;
        }
        let i = handle.id.0 as usize;
        let gridded = self.slots[i].enabled;
        if gridded {
            self.grid_take(handle.id.0);
        }
        self.boxes[i].aabb = aabb;
        if gridded {
            self.grid_put(handle.id.0);
        }
    }

    /// Makes a box one-way, or two-way again (track B2a; `DECISIONS.md`, 2026-11-30, "Track B2, B3 and
    /// B5"): one-way, it stops a move only downward, and only when the mover's feet were at or above
    /// its top; a query counts it only where the box's lowest row is the solid's top row, so standing
    /// on it is ground and passing up through it is not a wall. A box added in a reused slot is two-way.
    pub fn set_one_way(&mut self, handle: SolidHandle, one_way: bool) {
        if self.check(handle) {
            self.slots[handle.id.0 as usize].one_way = one_way;
        }
    }

    /// The box a solid a query or move met fills: a box's or a whole tile's; none for slope tiles,
    /// ground lines and the outside (track B5b, for the controller's cling height).
    pub fn aabb_of(&self, solid: SolidRef) -> Option<Aabb> {
        match solid {
            SolidRef::Box(id) => self
                .slots
                .get(id.0 as usize)
                .filter(|s| s.live)
                .map(|_| self.boxes[id.0 as usize].aabb),
            SolidRef::Tile { row, col } => self
                .tiles
                .as_ref()
                .filter(|m| m.is_solid(col, row))
                .map(|m| m.tile_box(col, row)),
            _ => None,
        }
    }

    /// Sets a box's surface tags (track B5b; see [`Surface`]). A box added in a reused slot has none.
    pub fn set_surface(&mut self, handle: SolidHandle, surface: Surface) {
        if self.check(handle) {
            self.tagged |= surface != Surface::NONE;
            self.slots[handle.id.0 as usize].surface = surface;
        }
    }

    /// Whether any box or tile may have surface tags (track B5b): false means none has, so the
    /// controller can skip looking.
    pub fn has_surfaces(&self) -> bool {
        self.tagged || self.tiles.as_ref().is_some_and(|m| m.tagged)
    }

    /// The surface tags of a solid a query or move met: a box's or a tile's; none for ground lines
    /// and the outside.
    pub fn surface_at(&self, solid: SolidRef) -> Surface {
        match solid {
            SolidRef::Box(id) => self
                .slots
                .get(id.0 as usize)
                .filter(|s| s.live)
                .map_or(Surface::NONE, |s| s.surface),
            SolidRef::Tile { row, col } => self
                .tiles
                .as_ref()
                .map_or(Surface::NONE, |m| m.surface(col, row)),
            _ => Surface::NONE,
        }
    }

    /// Whether a solid a query or move met is a one-way box or tile (track B2b, for the controller's
    /// drop).
    pub fn is_one_way_at(&self, solid: SolidRef) -> bool {
        match solid {
            SolidRef::Box(id) => self
                .slots
                .get(id.0 as usize)
                .is_some_and(|s| s.live && s.one_way),
            SolidRef::Tile { row, col } => {
                self.tiles.as_ref().is_some_and(|m| m.is_one_way(col, row))
            }
            _ => false,
        }
    }

    /// Whether `handle` names a live one-way box.
    pub fn is_one_way(&self, handle: SolidHandle) -> bool {
        self.is_live(handle) && self.slots[handle.id.0 as usize].one_way
    }

    /// Whether `handle` names a box that hasn't been removed.
    pub fn is_live(&self, handle: SolidHandle) -> bool {
        self.slots
            .get(handle.id.0 as usize)
            .is_some_and(|s| s.live && s.generation == handle.generation)
    }

    /// Whether `handle` names a live, enabled box.
    pub fn is_enabled(&self, handle: SolidHandle) -> bool {
        self.is_live(handle) && self.slots[handle.id.0 as usize].enabled
    }

    /// The box `handle` names, if it is live.
    pub fn box_of(&self, handle: SolidHandle) -> Option<&SolidBox> {
        self.is_live(handle)
            .then(|| &self.boxes[handle.id.0 as usize])
    }

    /// The handle of the live box in slot `id`, if there is one.
    pub fn handle(&self, id: SolidId) -> Option<SolidHandle> {
        let slot = self.slots.get(id.0 as usize)?;
        slot.live.then_some(SolidHandle {
            id,
            generation: slot.generation,
        })
    }

    /// Sets one tile of the tile map solid or empty while the game runs (track B1b), as
    /// [`TileMap::set`] does: a slope tile there stops being one. Panics outside the map, or if
    /// these solids have no tile map.
    pub fn set_tile(&mut self, col: i32, row: i32, solid: bool) {
        self.tile_map_mut().set(col, row, solid);
    }

    /// Makes one tile of the tile map a slope tile while the game runs (track B1b), as
    /// [`TileMap::set_slope`] does. Panics outside the map, or if these solids have no tile map.
    pub fn set_slope_tile(&mut self, col: i32, row: i32, slope: SlopeTile) {
        self.tile_map_mut().set_slope(col, row, slope);
    }

    fn tile_map_mut(&mut self) -> &mut TileMap {
        self.tiles
            .as_mut()
            .expect("these solids have no tile map to set tiles in")
    }

    /// The boxes that block: live and enabled, by slot, in slot order.
    pub fn live_boxes(&self) -> impl Iterator<Item = (SolidId, &SolidBox)> {
        self.gridded().map(|(i, b)| (SolidId(i), b))
    }

    /// These solids with `lines`, ground lines (see [`crate::GroundLine`]).
    pub fn with_lines(mut self, lines: Vec<GroundLine>) -> Self {
        self.lines = lines;
        self
    }

    pub fn lines(&self) -> &[GroundLine] {
        &self.lines
    }

    /// A sloped solid's top direction, left to right (`x` positive), as a whole-number vector;
    /// `None` for a solid that isn't a slope tile or a ground line's segment.
    pub fn slope(&self, solid: SolidRef) -> Option<IVec2> {
        self.ramp(solid).map(|r| r.direction())
    }

    pub(crate) fn ramp(&self, solid: SolidRef) -> Option<Ramp> {
        match solid {
            SolidRef::Tile { row, col } => self.tiles.as_ref()?.ramp(col as i64, row as i64),
            SolidRef::Line { line, segment } => {
                self.lines.get(line as usize)?.ramp_at(segment as usize)
            }
            _ => None,
        }
    }

    /// Every box slot's box by slot, removed and disabled ones too; [`Solids::live_boxes`] gives
    /// only those that block.
    pub fn boxes(&self) -> &[SolidBox] {
        &self.boxes
    }

    pub fn tiles(&self) -> Option<&TileMap> {
        self.tiles.as_ref()
    }

    /// Every solid on a layer in `mask` that `aabb` overlaps, sorted (see [`SolidRef`]).
    pub fn query(&self, aabb: &Aabb, mask: u32) -> Vec<SolidRef> {
        let s = Span::of(aabb);
        let mut out = Vec::new();
        let map = self.tiles.as_ref().filter(|m| m.layer & mask != 0);
        if let Some(map) = map {
            let (c0, c1, r0, r1) = map.covered(&s);
            for row in r0..=r1 {
                for col in c0..=c1 {
                    let solid = map.is_solid(col as i32, row as i32)
                        && (!map.is_one_way(col as i32, row as i32)
                            || on_top(&s, &map.tile_span(col, row)));
                    let hit = solid || map.ramp(col, row).is_some_and(|r| r.overlaps(&s));
                    if hit {
                        out.push(SolidRef::Tile {
                            row: row as i32,
                            col: col as i32,
                        });
                    }
                }
            }
        }
        let mut ids = Vec::new();
        self.grid.candidates(&s, &mut ids);
        ids.sort_unstable();
        ids.dedup();
        for id in ids {
            let b = &self.boxes[id as usize];
            let span = Span::of(&b.aabb);
            let counts = !self.slots[id as usize].one_way || on_top(&s, &span);
            if b.layer & mask != 0 && span.overlaps(&s) && counts {
                out.push(SolidRef::Box(SolidId(id)));
            }
        }
        for (line, ground) in self.lines.iter().enumerate() {
            if ground.layer & mask == 0 {
                continue;
            }
            for (segment, ramp) in ground.ramps_near(s.x0, s.x1) {
                if ramp.overlaps(&s) {
                    out.push(SolidRef::Line {
                        line: line as u32,
                        segment,
                    });
                }
            }
        }
        if let Some(map) = map
            && map.outside_solid
            && map.outside().iter().any(|o| o.overlaps(&s))
        {
            out.push(SolidRef::Outside);
        }
        out
    }

    /// Whether `aabb` overlaps any solid on a layer in `mask`.
    pub fn collides(&self, aabb: &Aabb, mask: u32) -> bool {
        !self.query(aabb, mask).is_empty()
    }

    /// The first unit `k` in `1..=n` at which `s`, moved `k * sign` along `axis`, overlaps a
    /// solid on a layer in `mask`, with the smallest such solid. A one-way solid counts only for a move
    /// down from at or above its top, and not at all with `drop_through`.
    pub(crate) fn first_block(
        &self,
        s: &Span,
        axis: usize,
        sign: i64,
        n: i64,
        mask: u32,
        drop_through: bool,
    ) -> Option<(i64, SolidRef)> {
        let swept = s.union(&s.shifted(axis, sign * n));
        let mut best: Option<(i64, SolidRef)> = None;
        let mut offer = |k: Option<i64>, solid: SolidRef| {
            if let Some(k) = k
                && best.is_none_or(|b| (k, solid) < b)
            {
                best = Some((k, solid));
            }
        };
        let map = self.tiles.as_ref().filter(|m| m.layer & mask != 0);
        if let Some(map) = map {
            let (c0, c1, r0, r1) = map.covered(&swept);
            for row in r0..=r1 {
                for col in c0..=c1 {
                    let at = SolidRef::Tile {
                        row: row as i32,
                        col: col as i32,
                    };
                    if map.is_solid(col as i32, row as i32) {
                        let tile = map.tile_span(col, row);
                        if !map.is_one_way(col as i32, row as i32)
                            || from_above(s, &tile, axis, sign, drop_through)
                        {
                            offer(s.first_overlap(&tile, axis, sign, n), at);
                        }
                    } else if let Some(ramp) = map.ramp(col, row) {
                        offer(ramp.first_overlap(s, axis, sign, n), at);
                    }
                }
            }
            if map.outside_solid {
                for o in map.outside() {
                    offer(s.first_overlap(&o, axis, sign, n), SolidRef::Outside);
                }
            }
        }
        let mut ids = Vec::new();
        self.grid.candidates(&swept, &mut ids);
        for id in ids {
            let b = &self.boxes[id as usize];
            let span = Span::of(&b.aabb);
            let blocks =
                !self.slots[id as usize].one_way || from_above(s, &span, axis, sign, drop_through);
            if b.layer & mask != 0 && blocks {
                offer(
                    s.first_overlap(&span, axis, sign, n),
                    SolidRef::Box(SolidId(id)),
                );
            }
        }
        for (line, ground) in self.lines.iter().enumerate() {
            if ground.layer & mask == 0 {
                continue;
            }
            for (segment, ramp) in ground.ramps_near(swept.x0, swept.x1) {
                offer(
                    ramp.first_overlap(s, axis, sign, n),
                    SolidRef::Line {
                        line: line as u32,
                        segment,
                    },
                );
            }
        }
        best
    }
}

/// Whether a query's span counts a one-way solid: its lowest row is the solid's top row (track
/// B2a), so standing on the solid (a query one unit down) is ground and nothing else meets it.
fn on_top(s: &Span, solid: &Span) -> bool {
    s.y1 - 1 == solid.y0
}

/// Whether a move meets a one-way solid: down, from feet at or above its top, not dropping through.
fn from_above(s: &Span, solid: &Span, axis: usize, sign: i64, drop_through: bool) -> bool {
    !drop_through && axis == 1 && sign > 0 && s.y1 <= solid.y0
}

/// A solid's surface tags (track B5b; `DECISIONS.md`, 2026-11-30, "Track B2, B3 and B5"), a bit
/// set: the controller reads them. Combine with `|`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Surface(pub u8);

impl Surface {
    pub const NONE: Surface = Surface(0);
    /// Can't be clung to.
    pub const NO_CLING: Surface = Surface(1);
    /// Ground that keeps only the tuning's `slippery_grip` of the ground acceleration.
    pub const SLIPPERY: Surface = Surface(2);
    /// Touching it gives the controller a `Hazard` event, for the game to hurt.
    pub const HAZARD: Surface = Surface(4);

    /// Whether every tag in `tags` is set.
    pub fn has(self, tags: Surface) -> bool {
        self.0 & tags.0 == tags.0
    }
}

impl std::ops::BitOr for Surface {
    type Output = Surface;
    fn bitor(self, other: Surface) -> Surface {
        Surface(self.0 | other.0)
    }
}
