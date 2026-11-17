//! The tile layer (the walkable village, map build 1; `DECISIONS.md`, 2026-11-15, "map build 1,
//! the tile layer"; `docs/design/minds-village-map.md`): a grid that says what each cell is,
//! drawn from each ground kind's pieces.
//!
//! - **The grid says what, the layer picks which.** A [`TileGrid`] holds a ground kind a cell
//!   (grass, path, water). A [`TileKind`] has a rank and sixteen pieces, one for each way its
//!   four sides can continue or stop. A side continues where the neighbour is the same kind or
//!   ranks at least as high ([`sides`]); the map's edge continues, and an empty cell does not.
//!   Where a cell stops against lower ground, that ground is drawn whole under it ([`under`]),
//!   so a piece's art is the kind itself with its stopped sides cut away to nothing.
//! - **Only what is in view is drawn.** [`TileLayer::sync`] keeps sprite nodes for the chunks
//!   of [`CHUNK`] by [`CHUNK`] cells that a view touches, and lets the others go.
//! - **A piece can move.** A [`TileArt`] with several frames shows them in turn, each for its
//!   `seconds`, by the time `sync` is given.
//!
//! A layer is sprites on one scene layer, drawn with the atlas its images are in: for crisp
//! pixel art that atlas is sampled nearest (`docs/spec/render.md`, "Atlases").

use std::collections::BTreeMap;

use crate::color::Color;
use crate::flipbook::FrameImage;
use crate::scene::{NodeId, Pass, Rect, Scene, Visual};
use crate::transform::Transform;

/// A cell with nothing in it.
pub const EMPTY: u8 = 255;

/// How many cells a chunk is along each side.
pub const CHUNK: u32 = 8;

/// The side toward smaller y.
pub const NORTH: u8 = 1;
/// The side toward larger x.
pub const EAST: u8 = 2;
/// The side toward larger y.
pub const SOUTH: u8 = 4;
/// The side toward smaller x.
pub const WEST: u8 = 8;

/// One piece of a ground kind's art: its frames, each shown for `seconds`. A still piece has
/// one frame, and its `seconds` is not read.
#[derive(Clone, Debug, PartialEq)]
pub struct TileArt {
    pub frames: Vec<FrameImage>,
    pub seconds: f64,
}

/// A ground kind: where it ranks among the others, and its pieces. Sixteen pieces are indexed
/// by which sides continue ([`NORTH`] | [`EAST`] | [`SOUTH`] | [`WEST`]); a kind with one piece
/// uses it whatever its neighbours. A kind may hold several sets of sixteen, its variants (32,
/// 48, ... pieces, set `v`'s piece `p` at `16 v + p`): each cell is drawn from the set
/// [`variant`] picks for its place (the walkable village, map build 7; `DECISIONS.md`, Nov 17,
/// "Variants scattered").
#[derive(Clone, Debug, PartialEq)]
pub struct TileKind {
    pub rank: u8,
    pub pieces: Vec<TileArt>,
}

/// Which of `count` variants the cell at `x`, `y` is drawn from: a fixed hash of its place, so a
/// grid always looks the same, the sets spread over it. 0 for a count of 0 or 1.
pub fn variant(x: u32, y: u32, count: u32) -> u32 {
    if count < 2 {
        return 0;
    }
    let mut h = x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77).rotate_left(13);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^= h >> 16;
    h % count
}

/// What each cell is: a kind's index, or [`EMPTY`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TileGrid {
    cols: u32,
    rows: u32,
    cells: Vec<u8>,
}

impl TileGrid {
    /// A grid of `cols` by `rows` cells, each `fill`.
    pub fn new(cols: u32, rows: u32, fill: u8) -> TileGrid {
        TileGrid {
            cols,
            rows,
            cells: vec![fill; cols as usize * rows as usize],
        }
    }

    pub fn cols(&self) -> u32 {
        self.cols
    }

    pub fn rows(&self) -> u32 {
        self.rows
    }

    /// What the cell is, or nothing off the grid.
    pub fn get(&self, x: u32, y: u32) -> Option<u8> {
        (x < self.cols && y < self.rows).then(|| self.cells[(y * self.cols + x) as usize])
    }

    /// Sets a cell. False off the grid.
    pub fn set(&mut self, x: u32, y: u32, kind: u8) -> bool {
        if x >= self.cols || y >= self.rows {
            return false;
        }
        self.cells[(y * self.cols + x) as usize] = kind;
        true
    }
}

/// The rank of a cell's kind, if it has one in `ranks`.
fn rank_at(grid: &TileGrid, ranks: &[u8], x: i64, y: i64) -> Option<Option<u8>> {
    if x < 0 || y < 0 {
        return None;
    }
    grid.get(x as u32, y as u32)
        .map(|kind| ranks.get(usize::from(kind)).copied())
}

const NEIGHBOURS: [(u8, i64, i64); 4] =
    [(NORTH, 0, -1), (EAST, 1, 0), (SOUTH, 0, 1), (WEST, -1, 0)];

/// Which sides of the cell continue: those whose neighbour is the same kind or ranks at least
/// as high, and those at the map's edge. `ranks` is each kind's rank by its index. An empty
/// cell has none.
pub fn sides(grid: &TileGrid, ranks: &[u8], x: u32, y: u32) -> u8 {
    let Some(Some(own)) = rank_at(grid, ranks, i64::from(x), i64::from(y)) else {
        return 0;
    };
    let mut continues = 0;
    for (side, across, down) in NEIGHBOURS {
        match rank_at(grid, ranks, i64::from(x) + across, i64::from(y) + down) {
            // Off the map: more of the same.
            None => continues |= side,
            Some(Some(theirs)) if theirs >= own => continues |= side,
            // Lower ground, or nothing.
            Some(_) => {}
        }
    }
    continues
}

/// The kind drawn whole under the cell's own piece: the lowest-ranked of its four neighbours,
/// where that ranks below the cell. Nothing for a cell with no lower neighbour.
pub fn under(grid: &TileGrid, ranks: &[u8], x: u32, y: u32) -> Option<u8> {
    let own = rank_at(grid, ranks, i64::from(x), i64::from(y))??;
    let mut lowest: Option<(u8, u8)> = None;
    for (_, across, down) in NEIGHBOURS {
        let (nx, ny) = (i64::from(x) + across, i64::from(y) + down);
        let Some(Some(theirs)) = rank_at(grid, ranks, nx, ny) else {
            continue;
        };
        if theirs < own && lowest.is_none_or(|(rank, _)| theirs < rank) {
            let kind = grid
                .get(nx as u32, ny as u32)
                .expect("the neighbour is on the grid");
            lowest = Some((theirs, kind));
        }
    }
    lowest.map(|(_, kind)| kind)
}

/// A sprite of a piece that moves: its node, its kind and piece, and the frame it shows.
#[derive(Clone, Copy, Debug)]
struct Moving {
    node: NodeId,
    kind: u8,
    piece: usize,
    frame: usize,
}

/// A chunk's sprites, while it is in view.
#[derive(Debug, Default)]
struct Shown {
    nodes: Vec<NodeId>,
    moving: Vec<Moving>,
}

/// A grid of ground drawn on one layer of a scene's world pass.
#[derive(Debug)]
pub struct TileLayer {
    grid: TileGrid,
    kinds: Vec<TileKind>,
    ranks: Vec<u8>,
    tile: f64,
    origin: (f64, f64),
    layer: i32,
    /// The chunks drawn now, by chunk column and row.
    shown: BTreeMap<(u32, u32), Shown>,
    /// Drawn chunks with a changed cell in or beside them, to draw afresh.
    stale: Vec<(u32, u32)>,
}

impl TileLayer {
    /// A layer of `grid` drawn from `kinds`, each cell `tile` world units square, with the
    /// grid's first cell at `origin`, on scene layer `layer`. Refused if a kind has neither one
    /// piece nor sixteen, a piece has no frame, a piece with several frames has no length, a
    /// cell names a kind there isn't, or `tile` isn't above nought.
    pub fn new(
        grid: TileGrid,
        kinds: Vec<TileKind>,
        tile: f64,
        origin: (f64, f64),
        layer: i32,
    ) -> Result<TileLayer, String> {
        if tile.is_nan() || tile <= 0.0 {
            return Err(format!("a tile is {tile} units, and has to be above 0"));
        }
        if kinds.len() >= usize::from(EMPTY) {
            return Err(format!(
                "{} kinds, and a cell counts to {}",
                kinds.len(),
                EMPTY - 1
            ));
        }
        for (index, kind) in kinds.iter().enumerate() {
            if kind.pieces.len() != 1 && (kind.pieces.is_empty() || kind.pieces.len() % 16 != 0) {
                return Err(format!(
                    "kind {index} has {} pieces, and a kind has 1, or 16 a set of variants",
                    kind.pieces.len()
                ));
            }
            for (piece, art) in kind.pieces.iter().enumerate() {
                if art.frames.is_empty() {
                    return Err(format!("kind {index}'s piece {piece} has no frame"));
                }
                if art.frames.len() > 1 && (art.seconds.is_nan() || art.seconds <= 0.0) {
                    return Err(format!(
                        "kind {index}'s piece {piece} has {} frames of {} seconds each",
                        art.frames.len(),
                        art.seconds
                    ));
                }
            }
        }
        if let Some(stray) = grid
            .cells
            .iter()
            .find(|&&kind| kind != EMPTY && usize::from(kind) >= kinds.len())
        {
            return Err(format!(
                "a cell is kind {stray}, and there are {} kinds",
                kinds.len()
            ));
        }
        let ranks = kinds.iter().map(|kind| kind.rank).collect();
        Ok(TileLayer {
            grid,
            kinds,
            ranks,
            tile,
            origin,
            layer,
            shown: BTreeMap::new(),
            stale: Vec::new(),
        })
    }

    /// What each cell is.
    pub fn grid(&self) -> &TileGrid {
        &self.grid
    }

    /// How many sprites the layer has in the scene now.
    pub fn shown(&self) -> usize {
        self.shown.values().map(|chunk| chunk.nodes.len()).sum()
    }

    /// Changes what a cell is. It and its neighbours are drawn afresh at the next
    /// [`sync`](TileLayer::sync). False, and nothing changed, for a cell off the grid or a kind
    /// the layer doesn't have.
    pub fn set(&mut self, x: u32, y: u32, kind: u8) -> bool {
        if kind != EMPTY && usize::from(kind) >= self.kinds.len() {
            return false;
        }
        if !self.grid.set(x, y, kind) {
            return false;
        }
        // The cell's chunk, and a neighbour's where the cell is on the chunk's edge.
        for (across, down) in [(0i64, 0i64), (0, -1), (1, 0), (0, 1), (-1, 0)] {
            let (nx, ny) = (i64::from(x) + across, i64::from(y) + down);
            if nx < 0
                || ny < 0
                || nx >= i64::from(self.grid.cols)
                || ny >= i64::from(self.grid.rows)
            {
                continue;
            }
            let chunk = (nx as u32 / CHUNK, ny as u32 / CHUNK);
            if self.shown.contains_key(&chunk) && !self.stale.contains(&chunk) {
                self.stale.push(chunk);
            }
        }
        true
    }

    /// The frame a piece shows at `seconds`.
    fn frame_at(art: &TileArt, seconds: f64) -> usize {
        if art.frames.len() < 2 || !seconds.is_finite() || seconds <= 0.0 {
            return 0;
        }
        ((seconds / art.seconds).floor() as u64 % art.frames.len() as u64) as usize
    }

    /// Adds a chunk's sprites to the scene.
    fn draw(&self, scene: &mut Scene, chunk: (u32, u32), seconds: f64) -> Shown {
        let mut shown = Shown::default();
        let (first_x, first_y) = (chunk.0 * CHUNK, chunk.1 * CHUNK);
        for y in first_y..(first_y + CHUNK).min(self.grid.rows) {
            for x in first_x..(first_x + CHUNK).min(self.grid.cols) {
                let Some(kind) = self.grid.get(x, y).filter(|&kind| kind != EMPTY) else {
                    continue;
                };
                let place = Transform::at(
                    self.origin.0 + f64::from(x) * self.tile,
                    self.origin.1 + f64::from(y) * self.tile,
                );
                let below = under(&self.grid, &self.ranks, x, y);
                let own = (kind, sides(&self.grid, &self.ranks, x, y));
                // The lower ground whole, then the cell's own piece over it.
                for (kind, continues) in below
                    .map(|kind| (kind, NORTH | EAST | SOUTH | WEST))
                    .into_iter()
                    .chain([own])
                {
                    let pieces = &self.kinds[usize::from(kind)].pieces;
                    let piece = if pieces.len() == 1 {
                        0
                    } else {
                        let set = variant(x, y, (pieces.len() / 16) as u32) as usize;
                        set * 16 + usize::from(continues)
                    };
                    let art = &pieces[piece];
                    let frame = Self::frame_at(art, seconds);
                    let node = scene.add(
                        Pass::World,
                        None,
                        self.layer,
                        Visual::Sprite(art.frames[frame].sprite(Color::WHITE)),
                        place,
                    );
                    shown.nodes.push(node);
                    if art.frames.len() > 1 {
                        shown.moving.push(Moving {
                            node,
                            kind,
                            piece,
                            frame,
                        });
                    }
                }
            }
        }
        shown
    }

    /// Brings the scene up to date with the layer: draws the chunks `view` touches (a rectangle
    /// in world units), lets go of the ones it no longer does, draws afresh what
    /// [`set`](TileLayer::set) changed, and steps the frames of pieces that move to `seconds`.
    pub fn sync(&mut self, scene: &mut Scene, view: Rect, seconds: f64) {
        // The chunks the view touches, clamped to the grid.
        let chunk_units = self.tile * f64::from(CHUNK);
        let (cols, rows) = (
            self.grid.cols.div_ceil(CHUNK),
            self.grid.rows.div_ceil(CHUNK),
        );
        let span = |low: f64, high: f64, origin: f64, count: u32| -> Option<(u32, u32)> {
            let first = ((low - origin) / chunk_units).floor();
            let last = ((high - origin) / chunk_units).ceil() - 1.0;
            if count == 0 || last < 0.0 || first >= f64::from(count) || last < first {
                return None;
            }
            Some((first.max(0.0) as u32, (last as u32).min(count - 1)))
        };
        let across = span(view.x, view.x + view.width, self.origin.0, cols);
        let down = span(view.y, view.y + view.height, self.origin.1, rows);
        let wanted: Vec<(u32, u32)> = match (across, down) {
            (Some((x0, x1)), Some((y0, y1))) => (y0..=y1)
                .flat_map(|y| (x0..=x1).map(move |x| (x, y)))
                .collect(),
            _ => Vec::new(),
        };
        // Let go of what is out of view or changed.
        let stale = std::mem::take(&mut self.stale);
        let gone: Vec<(u32, u32)> = self
            .shown
            .keys()
            .copied()
            .filter(|chunk| !wanted.contains(chunk) || stale.contains(chunk))
            .collect();
        for chunk in gone {
            for node in self
                .shown
                .remove(&chunk)
                .map_or(Vec::new(), |shown| shown.nodes)
            {
                scene.remove(node);
            }
        }
        // Step what moves, in the chunks that stay.
        for shown in self.shown.values_mut() {
            for moving in &mut shown.moving {
                let art = &self.kinds[usize::from(moving.kind)].pieces[moving.piece];
                let frame = Self::frame_at(art, seconds);
                if frame != moving.frame {
                    moving.frame = frame;
                    scene.set_visual(
                        moving.node,
                        Visual::Sprite(art.frames[frame].sprite(Color::WHITE)),
                    );
                }
            }
        }
        // Draw what has come into view.
        for chunk in wanted {
            if !self.shown.contains_key(&chunk) {
                let shown = self.draw(scene, chunk, seconds);
                self.shown.insert(chunk, shown);
            }
        }
    }

    /// Takes every sprite of the layer out of the scene.
    pub fn clear(&mut self, scene: &mut Scene) {
        for (_, shown) in std::mem::take(&mut self.shown) {
            for node in shown.nodes {
                scene.remove(node);
            }
        }
        self.stale.clear();
    }
}
