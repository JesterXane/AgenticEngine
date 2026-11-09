//! The cost grid: one `u8` per cell, 1 to 254 to enter it and [`WALL`] for never.

use core::fmt;

use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::Vec2;

use super::Graph;

/// The cost of a cell that can't be entered.
pub const WALL: u8 = 255;

/// What a straight and a diagonal step cost before the entered cell's cost multiplies them.
/// The octile heuristic stays consistent while `straight <= diagonal <= 2 * straight`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepCosts {
    pub straight: u32,
    pub diagonal: u32,
}

impl Default for StepCosts {
    /// 10 and 14, about 1 and the square root of 2.
    fn default() -> Self {
        StepCosts {
            straight: 10,
            diagonal: 14,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GridError {
    /// `costs` doesn't hold `width * height` cells.
    WrongLength { expected: u64, got: u64 },
    /// A cell cost of 0; costs run from 1 to 254, with 255 for walls.
    ZeroCost { cell: u32 },
    /// Step costs outside `1 <= straight <= diagonal <= 2 * straight`.
    BadStepCosts,
    /// A text row of a different length, or a character other than `#`, `.` or `1` to `9`.
    BadRow { row: u32 },
}

impl fmt::Display for GridError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GridError::WrongLength { expected, got } => {
                write!(f, "the grid needs {expected} costs, got {got}")
            }
            GridError::ZeroCost { cell } => write!(f, "cell {cell} costs 0; costs start at 1"),
            GridError::BadStepCosts => {
                write!(
                    f,
                    "step costs must keep 1 <= straight <= diagonal <= 2 * straight"
                )
            }
            GridError::BadRow { row } => write!(
                f,
                "row {row} is the wrong length or has an unknown character"
            ),
        }
    }
}

/// A rectangle of cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl CellRect {
    pub fn contains(&self, x: u32, y: u32) -> bool {
        x >= self.x && y >= self.y && x - self.x < self.w && y - self.y < self.h
    }
}

impl StateHash for CellRect {
    fn hash_state(&self, hasher: &mut StateHasher) {
        [self.x, self.y, self.w, self.h].hash_state(hasher);
    }
}

/// A placed obstacle's handle, for removing it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StampId(pub u32);

/// A grid of cell costs, row by row, with cost stamps over its base costs. Outside the grid
/// counts as wall.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavGrid {
    width: u32,
    height: u32,
    steps: StepCosts,
    base: Vec<u8>,
    /// Each stamp ever placed, `None` once removed. A cell takes the latest live stamp over it.
    stamps: Vec<Option<(CellRect, u8)>>,
    /// The costs searches see: the base with the stamps applied.
    cost: Vec<u8>,
    revision: u32,
    /// `(revision, cells)` for each change, oldest first.
    changes: Vec<(u32, CellRect)>,
}

impl NavGrid {
    pub fn new(
        width: u32,
        height: u32,
        costs: Vec<u8>,
        steps: StepCosts,
    ) -> Result<Self, GridError> {
        let expected = width as u64 * height as u64;
        if costs.len() as u64 != expected {
            return Err(GridError::WrongLength {
                expected,
                got: costs.len() as u64,
            });
        }
        if let Some(cell) = costs.iter().position(|&c| c == 0) {
            return Err(GridError::ZeroCost { cell: cell as u32 });
        }
        if !(steps.straight >= 1
            && steps.straight <= steps.diagonal
            && steps.diagonal <= 2 * steps.straight)
        {
            return Err(GridError::BadStepCosts);
        }
        Ok(NavGrid {
            width,
            height,
            steps,
            cost: costs.clone(),
            base: costs,
            stamps: Vec::new(),
            revision: 0,
            changes: Vec::new(),
        })
    }

    /// A grid from text rows, top first: `#` is a wall, `.` costs 1, and `1` to `9` cost that.
    pub fn from_rows(rows: &[&str], steps: StepCosts) -> Result<Self, GridError> {
        let width = rows.first().map_or(0, |r| r.len());
        let mut costs = Vec::with_capacity(width * rows.len());
        for (y, row) in rows.iter().enumerate() {
            if row.len() != width {
                return Err(GridError::BadRow { row: y as u32 });
            }
            for c in row.bytes() {
                costs.push(match c {
                    b'#' => WALL,
                    b'.' => 1,
                    b'1'..=b'9' => c - b'0',
                    _ => return Err(GridError::BadRow { row: y as u32 }),
                });
            }
        }
        NavGrid::new(width as u32, rows.len() as u32, costs, steps)
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn steps(&self) -> StepCosts {
        self.steps
    }

    /// The node index of a cell: `y * width + x`.
    pub fn index(&self, x: u32, y: u32) -> u32 {
        y * self.width + x
    }

    /// The cell of a node index.
    pub fn cell(&self, index: u32) -> (u32, u32) {
        (index % self.width, index / self.width)
    }

    /// The cost of entering a cell, with stamps; [`WALL`] outside the grid.
    pub fn cost(&self, x: i64, y: i64) -> u8 {
        if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 {
            return WALL;
        }
        self.cost[(y as u64 * self.width as u64 + x as u64) as usize]
    }

    pub fn passable_at(&self, x: i64, y: i64) -> bool {
        self.cost(x, y) != WALL
    }

    /// The costs searches see, row by row.
    pub fn costs(&self) -> &[u8] {
        &self.cost
    }

    /// The centre of a cell in world units, for a grid whose cell (0, 0) starts at `origin`
    /// and whose cells are `cell` units wide.
    pub fn center(&self, index: u32, origin: Vec2, cell: f64) -> Vec2 {
        let (x, y) = self.cell(index);
        origin + Vec2::new((x as f64 + 0.5) * cell, (y as f64 + 0.5) * cell)
    }

    /// The same grid with every cell within `clearance` cells (square distance) of a wall, or
    /// of the outside, made a wall: the grid for agents that much bigger than one cell. The
    /// result has no stamps; its base is these costs.
    pub fn inflated(&self, clearance: u32) -> NavGrid {
        let mut grid = NavGrid {
            width: self.width,
            height: self.height,
            steps: self.steps,
            base: self.cost.clone(),
            stamps: Vec::new(),
            cost: self.cost.clone(),
            revision: 0,
            changes: Vec::new(),
        };
        grid.inflate_region(
            self,
            clearance,
            CellRect {
                x: 0,
                y: 0,
                w: self.width,
                h: self.height,
            },
        );
        grid
    }

    /// Recomputes `region` of this inflated grid from `source`.
    fn inflate_region(&mut self, source: &NavGrid, clearance: u32, region: CellRect) {
        let r = clearance as i64;
        for y in region.y..region.y + region.h {
            for x in region.x..region.x + region.w {
                let (xi, yi) = (x as i64, y as i64);
                let blocked = (yi - r..=yi + r)
                    .any(|sy| (xi - r..=xi + r).any(|sx| !source.passable_at(sx, sy)));
                let i = self.index(x, y) as usize;
                let c = if blocked { WALL } else { source.cost(xi, yi) };
                self.base[i] = c;
                self.cost[i] = c;
            }
        }
    }

    /// Places an obstacle (or any cost, such as a slow patch) over `rect`, clipped to the grid.
    /// Panics on a cost of 0.
    pub fn stamp(&mut self, rect: CellRect, cost: u8) -> StampId {
        assert!(cost >= 1, "a stamp's cost must be at least 1");
        let rect = self.clip(rect);
        self.stamps.push(Some((rect, cost)));
        self.refresh(rect);
        StampId(self.stamps.len() as u32 - 1)
    }

    /// Removes a stamp, restoring what was under it exactly. Returns whether it was live.
    pub fn unstamp(&mut self, id: StampId) -> bool {
        let Some(slot) = self.stamps.get_mut(id.0 as usize) else {
            return false;
        };
        let Some((rect, _)) = slot.take() else {
            return false;
        };
        self.refresh(rect);
        true
    }

    fn clip(&self, r: CellRect) -> CellRect {
        let x = r.x.min(self.width);
        let y = r.y.min(self.height);
        CellRect {
            x,
            y,
            w: r.w.min(self.width - x),
            h: r.h.min(self.height - y),
        }
    }

    fn refresh(&mut self, rect: CellRect) {
        for y in rect.y..rect.y + rect.h {
            for x in rect.x..rect.x + rect.w {
                let i = self.index(x, y) as usize;
                let mut c = self.base[i];
                for (r, cost) in self.stamps.iter().flatten() {
                    if r.contains(x, y) {
                        c = *cost;
                    }
                }
                self.cost[i] = c;
            }
        }
        self.revision += 1;
        self.changes.push((self.revision, rect));
    }

    /// Goes up by one with every stamp placed or removed.
    pub fn revision(&self) -> u32 {
        self.revision
    }

    /// Whether any change after `revision` touched one of `nodes`: a path planned at
    /// `revision` through them should be planned again.
    pub fn changed_since(&self, revision: u32, nodes: &[u32]) -> bool {
        self.changes
            .iter()
            .filter(|(rev, _)| *rev > revision)
            .any(|(_, rect)| {
                nodes.iter().any(|&n| {
                    let (x, y) = self.cell(n);
                    rect.contains(x, y)
                })
            })
    }
}

impl Graph for NavGrid {
    fn node_count(&self) -> u32 {
        self.width * self.height
    }

    /// The 8 neighbours in a fixed order (east, west, south, north, then the diagonals), each
    /// costing its step times the entered cell's cost. A diagonal is left out when either cell
    /// beside it is a wall, so corners are never cut.
    fn neighbors(&self, node: u32, out: &mut Vec<(u32, u32)>) {
        const DIRS: [(i64, i64); 8] = [
            (1, 0),
            (-1, 0),
            (0, 1),
            (0, -1),
            (1, 1),
            (-1, 1),
            (1, -1),
            (-1, -1),
        ];
        let (x, y) = self.cell(node);
        let (x, y) = (x as i64, y as i64);
        for (dx, dy) in DIRS {
            let (nx, ny) = (x + dx, y + dy);
            let c = self.cost(nx, ny);
            if c == WALL {
                continue;
            }
            let diagonal = dx != 0 && dy != 0;
            if diagonal && (!self.passable_at(x + dx, y) || !self.passable_at(x, y + dy)) {
                continue;
            }
            let step = if diagonal {
                self.steps.diagonal
            } else {
                self.steps.straight
            };
            out.push((self.index(nx as u32, ny as u32), step * c as u32));
        }
    }

    /// Octile distance: diagonal steps for the shorter side, straight for the rest.
    fn heuristic(&self, from: u32, to: u32) -> u32 {
        let (ax, ay) = self.cell(from);
        let (bx, by) = self.cell(to);
        let dx = ax.abs_diff(bx);
        let dy = ay.abs_diff(by);
        let (short, long) = (dx.min(dy), dx.max(dy));
        self.steps.diagonal * short + self.steps.straight * (long - short)
    }

    fn passable(&self, node: u32) -> bool {
        node < self.node_count() && self.cost[node as usize] != WALL
    }
}

impl StateHash for NavGrid {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.width.hash_state(hasher);
        self.height.hash_state(hasher);
        self.steps.straight.hash_state(hasher);
        self.steps.diagonal.hash_state(hasher);
        self.base.hash_state(hasher);
        (self.stamps.len() as u64).hash_state(hasher);
        for stamp in &self.stamps {
            stamp.is_some().hash_state(hasher);
            if let Some((rect, cost)) = stamp {
                rect.hash_state(hasher);
                cost.hash_state(hasher);
            }
        }
        self.revision.hash_state(hasher);
    }
}

/// A base grid and one inflated grid per agent size class, kept in step as stamps change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SizeClasses {
    base: NavGrid,
    clearances: Vec<u32>,
    grids: Vec<NavGrid>,
}

impl SizeClasses {
    /// One class per clearance, in cells (0 for agents that fit in one cell).
    pub fn new(base: NavGrid, clearances: &[u32]) -> Self {
        let grids = clearances.iter().map(|&c| base.inflated(c)).collect();
        SizeClasses {
            base,
            clearances: clearances.to_vec(),
            grids,
        }
    }

    pub fn base(&self) -> &NavGrid {
        &self.base
    }

    /// The grid that size class `class` searches.
    pub fn grid(&self, class: usize) -> &NavGrid {
        &self.grids[class]
    }

    /// Stamps the base grid and updates each class around the stamp.
    pub fn stamp(&mut self, rect: CellRect, cost: u8) -> StampId {
        let id = self.base.stamp(rect, cost);
        self.refresh(rect);
        id
    }

    /// Removes a stamp from the base grid and updates each class around it.
    pub fn unstamp(&mut self, id: StampId) -> bool {
        let rect = match self.base.stamps.get(id.0 as usize) {
            Some(Some((rect, _))) => *rect,
            _ => return false,
        };
        self.base.unstamp(id);
        self.refresh(rect);
        true
    }

    fn refresh(&mut self, rect: CellRect) {
        let (w, h) = (self.base.width, self.base.height);
        for (grid, &c) in self.grids.iter_mut().zip(&self.clearances) {
            let x = rect.x.saturating_sub(c);
            let y = rect.y.saturating_sub(c);
            let region = CellRect {
                x,
                y,
                w: (rect.x + rect.w).saturating_add(c).min(w) - x,
                h: (rect.y + rect.h).saturating_add(c).min(h) - y,
            };
            grid.inflate_region(&self.base, c, region);
            grid.revision += 1;
            grid.changes.push((grid.revision, region));
        }
    }
}
