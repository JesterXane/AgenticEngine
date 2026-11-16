//! Where a mind stands, and what its eyes can see (the walkable village, map build 3; decided
//! Nov 15, `DECISIONS.md`, "map build 3, where a mind stands"; `docs/design/minds-village-map.md`).
//!
//! - A [`Standing`] is a position on a game's map, in tiles, and the way its owner faces. A
//!   component. A world built without a map has none, and its minds go by regions as before.
//! - A [`Ground`] is the map as the minds read it. A resource. It says which named place a spot
//!   belongs to, which is one of the geography's regions **or none**: open country is no place.
//!   It says where a mind can walk. And it says what a mind's eyes can see from where it stands.
//! - [`Eyes`] are how wide and how far every mind sees: a cone ahead out to a reach, and a
//!   small distance all round. What can't be seen through blocks them: a solid thing, and a
//!   ground such as trees that says so. Water and what isn't solid do not.
//!
//! Nothing here moves a mind or changes what it perceives yet: those come next, and read this.

use engine_behavior::path::{Graph, NavGrid, StepCosts, WALL, astar};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

use engine_core::math::{acos, sqrt};
use engine_ecs::component::Component;
use engine_map::Map;

use crate::geography::{Geography, RegionId};

/// A cell's place when it belongs to none.
const NOWHERE: u8 = u8::MAX;

/// How far apart the points tried along a line of sight are, in tiles.
const LOOK_STEP: f32 = 0.2;

/// Where something stands on the map, in tiles from the map's corner, and the way it faces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Standing {
    at: (f32, f32),
    /// A unit long.
    facing: (f32, f32),
}

impl Component for Standing {}

/// A direction a unit long, or nothing for one with no length.
fn unit(way: (f32, f32)) -> Option<(f32, f32)> {
    let length = sqrt(f64::from(way.0 * way.0 + way.1 * way.1)) as f32;
    (length.is_finite() && length > 1.0e-6).then(|| (way.0 / length, way.1 / length))
}

impl Standing {
    /// Standing at `at`, facing `facing`; south if that is no direction at all.
    pub fn new(at: (f32, f32), facing: (f32, f32)) -> Standing {
        Standing {
            at,
            facing: unit(facing).unwrap_or((0.0, 1.0)),
        }
    }

    /// Where it stands, in tiles.
    pub fn at(&self) -> (f32, f32) {
        self.at
    }

    /// The way it faces, a unit long.
    pub fn facing(&self) -> (f32, f32) {
        self.facing
    }

    /// Moves it to a spot.
    pub fn stand(&mut self, at: (f32, f32)) {
        self.at = at;
    }

    /// Turns it to face a way. A way with no length leaves it facing as it was.
    pub fn face(&mut self, way: (f32, f32)) {
        if let Some(way) = unit(way) {
            self.facing = way;
        }
    }
}

/// How every mind's eyes see: `degrees` of cone ahead out to `reach` tiles, and anything within
/// `near` tiles whichever way it faces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eyes {
    pub degrees: f32,
    pub reach: f32,
    pub near: f32,
}

/// A game's map as the minds read it. A resource, in a world that has a map.
#[derive(Clone, Debug, PartialEq)]
pub struct Ground {
    cols: u32,
    rows: u32,
    /// Whether each cell can be walked on.
    open: Vec<bool>,
    /// Whether each cell blocks the eyes: its ground can't be seen through, or a solid thing
    /// stands on it.
    opaque: Vec<bool>,
    /// The solid things' rectangles: a corner cell and a size.
    solids: Vec<((u32, u32), (u32, u32))>,
    /// The region each cell belongs to, or [`NOWHERE`].
    place: Vec<u8>,
    eyes: Eyes,
    /// The grid paths are found on: every open cell costs the same (decided Nov 15).
    nav: NavGrid,
    /// How fast minds walk on it, in tiles a game second; nothing until it is set.
    speed: f32,
    /// For each named place the map marks, how far every cell is from it on foot, in tenths of
    /// a tile (a straight step 10, a diagonal 14); `u32::MAX` where no way leads.
    walks: Vec<(u8, Vec<u32>)>,
}

/// How far each cell is on foot from the nearest of `sources`, in tenths of a tile: a straight
/// step 10, a diagonal 14 and never across a corner, over open cells only.
fn distances(open: &[bool], cols: usize, sources: &[usize]) -> Vec<u32> {
    let mut far = vec![u32::MAX; open.len()];
    let mut queue = BinaryHeap::new();
    for &source in sources {
        far[source] = 0;
        queue.push(Reverse((0_u32, source)));
    }
    let rows = open.len() / cols.max(1);
    while let Some(Reverse((reached, cell))) = queue.pop() {
        if reached > far[cell] {
            continue;
        }
        let (x, y) = ((cell % cols) as i64, (cell / cols) as i64);
        for (dx, dy) in [
            (1, 0),
            (-1, 0),
            (0, 1),
            (0, -1),
            (1, 1),
            (1, -1),
            (-1, 1),
            (-1, -1),
        ] {
            let (nx, ny) = (x + dx, y + dy);
            if nx < 0 || ny < 0 || nx >= cols as i64 || ny >= rows as i64 {
                continue;
            }
            let next = ny as usize * cols + nx as usize;
            if !open[next] {
                continue;
            }
            let diagonal = dx != 0 && dy != 0;
            if diagonal
                && !(open[y as usize * cols + nx as usize] && open[ny as usize * cols + x as usize])
            {
                continue;
            }
            let step = if diagonal { 14 } else { 10 };
            let through = reached + step;
            if through < far[next] {
                far[next] = through;
                queue.push(Reverse((through, next)));
            }
        }
    }
    far
}

impl Ground {
    /// The ground of `map`, its named places matched to `geography`'s regions by name, seen
    /// with `eyes`. Refused if the map marks a place the geography has no region for, or the
    /// eyes' width isn't above 0 and at most 360 degrees, or their reach or nearness isn't a
    /// distance.
    pub fn from_map(map: &Map, geography: &Geography, eyes: Eyes) -> Result<Ground, String> {
        if !(eyes.degrees > 0.0 && eyes.degrees <= 360.0) {
            return Err(format!(
                "eyes of {} degrees, and they see from above 0 to 360",
                eyes.degrees
            ));
        }
        if !(eyes.reach >= 0.0
            && eyes.reach.is_finite()
            && eyes.near >= 0.0
            && eyes.near.is_finite())
        {
            return Err(format!(
                "eyes that reach {} tiles and see {} all round, and both are distances",
                eyes.reach, eyes.near
            ));
        }
        let mut regions = Vec::with_capacity(map.areas().len());
        for area in map.areas() {
            let region = geography.region(&area.name).ok_or_else(|| {
                format!(
                    "the map marks a place called {:?}, which the geography has no region for",
                    area.name
                )
            })?;
            regions.push(region.0);
        }
        let count = map.cols() as usize * map.rows() as usize;
        let (mut open, mut opaque, mut place) = (
            Vec::with_capacity(count),
            Vec::with_capacity(count),
            Vec::with_capacity(count),
        );
        for y in 0..map.rows() {
            for x in 0..map.cols() {
                open.push(map.walkable(x, y));
                opaque.push(map.blocks_sight(x, y));
                place.push(
                    map.area_at(x, y)
                        .map_or(NOWHERE, |area| regions[usize::from(area)]),
                );
            }
        }
        let solids = map
            .things()
            .iter()
            .filter(|thing| thing.solid)
            .map(|thing| (thing.at, thing.size))
            .collect();
        let mut ground = Ground {
            cols: map.cols(),
            rows: map.rows(),
            open,
            opaque,
            solids,
            place,
            eyes,
            nav: {
                let costs = (0..map.rows())
                    .flat_map(|y| (0..map.cols()).map(move |x| (x, y)))
                    .map(|(x, y)| if map.walkable(x, y) { 1 } else { WALL })
                    .collect();
                NavGrid::new(map.cols(), map.rows(), costs, StepCosts::default())
                    .expect("a map has a cell for every cost, and none is 0")
            },
            speed: 0.0,
            walks: Vec::new(),
        };
        // How far every cell is from each named place on foot.
        let mut places: Vec<u8> = ground
            .place
            .iter()
            .copied()
            .filter(|&place| place != NOWHERE)
            .collect();
        places.sort_unstable();
        places.dedup();
        let cols = ground.cols as usize;
        ground.walks = places
            .into_iter()
            .map(|place| {
                let sources: Vec<usize> = (0..ground.open.len())
                    .filter(|&cell| ground.open[cell] && ground.place[cell] == place)
                    .collect();
                (place, distances(&ground.open, cols, &sources))
            })
            .collect();
        Ok(ground)
    }

    /// How many cells across.
    pub fn cols(&self) -> u32 {
        self.cols
    }

    /// How many cells down.
    pub fn rows(&self) -> u32 {
        self.rows
    }

    /// How far a walk is from a spot to the nearest open cell of a named place, in tiles, as a
    /// field worked out once when the ground was made (a straight step 1, a diagonal 1.4): 0
    /// inside it, and nothing if no way leads there or the place isn't marked. For weighing a
    /// trip (decided Nov 15, `DECISIONS.md`, "what a trip costs on a map").
    pub fn walk_to(&self, from: (f32, f32), place: RegionId) -> Option<f32> {
        let cell = self.cell(from)?;
        let (_, field) = self.walks.iter().find(|(held, _)| *held == place.0)?;
        let far = field[cell];
        (far != u32::MAX).then(|| far as f32 / 10.0)
    }

    /// How fast minds walk on it, in tiles a game second.
    pub fn speed(&self) -> f32 {
        self.speed
    }

    /// Sets how fast minds walk on it. Refused, and unchanged, for a pace that isn't above 0 and
    /// finite.
    pub fn set_speed(&mut self, tiles_per_second: f32) -> Result<(), String> {
        if !(tiles_per_second > 0.0 && tiles_per_second.is_finite()) {
            return Err(format!(
                "a pace of {tiles_per_second} tiles a second, and it has to be above 0"
            ));
        }
        self.speed = tiles_per_second;
        Ok(())
    }

    /// The cells something standing at `spot` takes up: the solid thing's whole rectangle when
    /// the spot is inside one, and otherwise the spot's own cell. A corner cell and a size.
    pub fn footprint(&self, spot: (f32, f32)) -> ((u32, u32), (u32, u32)) {
        self.solids
            .iter()
            .find(|((x, y), (wide, tall))| {
                spot.0 >= *x as f32
                    && spot.1 >= *y as f32
                    && spot.0 < (x + wide) as f32
                    && spot.1 < (y + tall) as f32
            })
            .copied()
            .unwrap_or(((spot.0.max(0.0) as u32, spot.1.max(0.0) as u32), (1, 1)))
    }

    /// Whether a cell is beside a footprint: touching it at a side or a corner, and not in it.
    fn beside(cell: (i64, i64), footprint: ((u32, u32), (u32, u32))) -> bool {
        let ((x, y), (wide, tall)) = footprint;
        let (left, top) = (i64::from(x), i64::from(y));
        let (right, bottom) = (left + i64::from(wide) - 1, top + i64::from(tall) - 1);
        let inside = cell.0 >= left && cell.0 <= right && cell.1 >= top && cell.1 <= bottom;
        let near =
            cell.0 >= left - 1 && cell.0 <= right + 1 && cell.1 >= top - 1 && cell.1 <= bottom + 1;
        near && !inside
    }

    /// Whether one standing at `from` is within a step of a footprint: its cell is beside it.
    pub fn within_reach(&self, from: (f32, f32), footprint: ((u32, u32), (u32, u32))) -> bool {
        Self::beside((from.0.floor() as i64, from.1.floor() as i64), footprint)
    }

    /// The way from a spot to the nearest open cell beside a footprint that isn't `taken`, as
    /// [`path_to`] gives it; just the spot when it is beside it already. Nothing if no such cell
    /// can be reached.
    ///
    /// [`path_to`]: Ground::path_to
    pub fn path_beside(
        &self,
        from: (f32, f32),
        footprint: ((u32, u32), (u32, u32)),
        taken: &[(u32, u32)],
    ) -> Option<Vec<(f32, f32)>> {
        if self.within_reach(from, footprint) {
            return Some(vec![from]);
        }
        self.path_where(from, taken, |cell| Self::beside(cell, footprint))
    }

    /// The way from a spot to the nearest open cell of a named place that isn't `taken`: the
    /// spot, then the middle of each cell on a shortest path over open cells that goes round the
    /// taken ones (stepping diagonally but never across a corner), ending in the middle of that
    /// cell; the first in reading order among the nearest. Nothing if the spot isn't on open
    /// ground, the place has no free open cell, or there is no way.
    ///
    /// `taken` are the cells others stand on or are bound for (decided Nov 15, villagers step
    /// round one another and don't stop on an occupied cell).
    pub fn path_to(
        &self,
        from: (f32, f32),
        place: RegionId,
        taken: &[(u32, u32)],
    ) -> Option<Vec<(f32, f32)>> {
        let cols = self.cols as usize;
        self.path_where(from, taken, |(x, y)| {
            self.place[y as usize * cols + x as usize] == place.0
        })
    }

    /// The way from a spot to the nearest open cell, not taken, for which `goal` holds.
    fn path_where(
        &self,
        from: (f32, f32),
        taken: &[(u32, u32)],
        goal: impl Fn((i64, i64)) -> bool,
    ) -> Option<Vec<(f32, f32)>> {
        let start = self.cell(from)?;
        if !self.open[start] {
            return None;
        }
        let cols = self.cols as usize;
        let mut blocked: Vec<u32> = taken
            .iter()
            .filter(|&&(x, y)| x < self.cols && y < self.rows)
            .map(|&(x, y)| y * self.cols + x)
            .filter(|&node| node as usize != start)
            .collect();
        blocked.sort_unstable();
        blocked.dedup();
        let (fx, fy) = ((start % cols) as i64, (start / cols) as i64);
        let mut best: Option<(i64, usize)> = None;
        for cell in 0..self.open.len() {
            let (x, y) = ((cell % cols) as i64, (cell / cols) as i64);
            if !self.open[cell] || !goal((x, y)) || blocked.binary_search(&(cell as u32)).is_ok() {
                continue;
            }
            let far = (x - fx) * (x - fx) + (y - fy) * (y - fy);
            if best.is_none_or(|(least, _)| far < least) {
                best = Some((far, cell));
            }
        }
        let (_, end) = best?;
        let around = Around {
            nav: &self.nav,
            blocked: &blocked,
        };
        let found = astar(&around, start as u32, end as u32, self.cols * self.rows).ok()?;
        let middle = |node: u32| {
            let (x, y) = self.nav.cell(node);
            (x as f32 + 0.5, y as f32 + 0.5)
        };
        let mut way = vec![from];
        way.extend(found.nodes.iter().skip(1).map(|&node| middle(node)));
        if found.nodes.len() == 1 {
            way.push(middle(found.nodes[0]));
        }
        Some(way)
    }

    /// How the minds' eyes see.
    pub fn eyes(&self) -> Eyes {
        self.eyes
    }

    /// The cell a spot is in, if it is on the map.
    fn cell(&self, at: (f32, f32)) -> Option<usize> {
        if !(at.0 >= 0.0 && at.1 >= 0.0) || at.0 >= self.cols as f32 || at.1 >= self.rows as f32 {
            return None;
        }
        Some(at.1 as usize * self.cols as usize + at.0 as usize)
    }

    /// The middle of a named place's open ground: the middle of its open cell nearest the mean
    /// of its open cells' middles, the first in reading order among the nearest. Nothing for a
    /// place with no open cell.
    pub fn middle_of(&self, place: RegionId) -> Option<(f32, f32)> {
        let cols = self.cols as usize;
        let middle = |cell: usize| ((cell % cols) as f64 + 0.5, (cell / cols) as f64 + 0.5);
        let cells: Vec<usize> = (0..self.open.len())
            .filter(|&cell| self.open[cell] && self.place[cell] == place.0)
            .collect();
        if cells.is_empty() {
            return None;
        }
        let count = cells.len() as f64;
        let (sum_x, sum_y) = cells.iter().fold((0.0, 0.0), |(x, y), &cell| {
            let (mx, my) = middle(cell);
            (x + mx, y + my)
        });
        let (mean_x, mean_y) = (sum_x / count, sum_y / count);
        let mut best: Option<(f64, usize)> = None;
        for &cell in &cells {
            let (mx, my) = middle(cell);
            let far = (mx - mean_x) * (mx - mean_x) + (my - mean_y) * (my - mean_y);
            if best.is_none_or(|(least, _)| far < least) {
                best = Some((far, cell));
            }
        }
        best.map(|(_, cell)| {
            let (x, y) = middle(cell);
            (x as f32, y as f32)
        })
    }

    /// The named place a spot is in: one of the geography's regions, or none in open country
    /// and off the map.
    pub fn place_at(&self, at: (f32, f32)) -> Option<RegionId> {
        self.cell(at)
            .map(|cell| self.place[cell])
            .filter(|&place| place != NOWHERE)
            .map(RegionId)
    }

    /// Whether a cell can be walked on. Off the map nothing can.
    pub fn walkable(&self, x: u32, y: u32) -> bool {
        x < self.cols && y < self.rows && self.open[y as usize * self.cols as usize + x as usize]
    }

    /// Whether nothing blocks the eyes between two spots. The cells the two spots are in don't
    /// count: a mind sees out of where it stands, and sees the thing it is looking at.
    pub fn clear_between(&self, from: (f32, f32), to: (f32, f32)) -> bool {
        let (across, down) = (to.0 - from.0, to.1 - from.1);
        let far = sqrt(f64::from(across * across + down * down)) as f32;
        let (first, last) = (self.cell(from), self.cell(to));
        let steps = (far / LOOK_STEP).ceil() as u32;
        for step in 1..steps {
            let along = step as f32 / steps as f32;
            let spot = (from.0 + across * along, from.1 + down * along);
            let Some(cell) = self.cell(spot) else {
                continue;
            };
            if self.opaque[cell] && Some(cell) != first && Some(cell) != last {
                return false;
            }
        }
        true
    }

    /// Whether `who` can see a spot: it is within the eyes' nearness, or within their reach and
    /// their cone ahead; and nothing blocks the way. A spot inside a solid thing is seen when
    /// the thing's near side is: its middle is behind its own wall.
    pub fn sees(&self, who: &Standing, what: (f32, f32)) -> bool {
        let inside = self.solids.iter().find(|((x, y), (wide, tall))| {
            what.0 >= *x as f32
                && what.1 >= *y as f32
                && what.0 < (x + wide) as f32
                && what.1 < (y + tall) as f32
        });
        let what = match inside {
            Some(&(at, size)) => Self::nearest(who, at, size),
            None => what,
        };
        self.sees_spot(who, what)
    }

    /// The point of a rectangle of cells nearest to where `who` stands.
    fn nearest(who: &Standing, at: (u32, u32), size: (u32, u32)) -> (f32, f32) {
        (
            who.at.0.clamp(at.0 as f32, (at.0 + size.0) as f32 - 0.001),
            who.at.1.clamp(at.1 as f32, (at.1 + size.1) as f32 - 0.001),
        )
    }

    fn sees_spot(&self, who: &Standing, what: (f32, f32)) -> bool {
        let (across, down) = (what.0 - who.at.0, what.1 - who.at.1);
        let far = sqrt(f64::from(across * across + down * down)) as f32;
        let in_view = if far <= self.eyes.near {
            true
        } else if far <= self.eyes.reach {
            // The angle between the way it faces and the way to the spot.
            let along = (across * who.facing.0 + down * who.facing.1) / far;
            let turn = acos(f64::from(along.clamp(-1.0, 1.0))).to_degrees() as f32;
            turn <= self.eyes.degrees / 2.0
        } else {
            false
        };
        in_view && self.clear_between(who.at, what)
    }

    /// Whether `who` can see a thing that covers `size` cells from the cell `at`: its nearest
    /// point is in view. A solid thing's middle is behind its own wall; its near side is what
    /// is seen.
    pub fn sees_thing(&self, who: &Standing, at: (u32, u32), size: (u32, u32)) -> bool {
        self.sees_spot(who, Self::nearest(who, at, size))
    }
}

/// The map's path grid with some cells kept clear of: those others stand on or are bound for.
struct Around<'a> {
    nav: &'a NavGrid,
    /// Sorted.
    blocked: &'a [u32],
}

impl Graph for Around<'_> {
    fn node_count(&self) -> u32 {
        self.nav.node_count()
    }

    fn neighbors(&self, node: u32, out: &mut Vec<(u32, u32)>) {
        let from = out.len();
        self.nav.neighbors(node, out);
        let mut keep = from;
        for at in from..out.len() {
            if self.blocked.binary_search(&out[at].0).is_err() {
                out[keep] = out[at];
                keep += 1;
            }
        }
        out.truncate(keep);
    }

    fn heuristic(&self, from: u32, to: u32) -> u32 {
        self.nav.heuristic(from, to)
    }

    fn passable(&self, node: u32) -> bool {
        self.nav.passable(node)
    }
}
