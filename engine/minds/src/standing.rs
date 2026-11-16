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

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use engine_core::math::{acos, sqrt};
use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::world::World;
use engine_map::{Map, Side};

use crate::data::KindId;
use crate::geography::{Geography, RegionId};
use crate::places::Whereabouts;
use crate::senses::{Census, Kind};

/// A cell's place when it belongs to none.
const NOWHERE: u8 = u8::MAX;

/// A building's doorway: its name, the cell inside, the cell outside, and whether it is open.
type Doorway = (String, (i64, i64), (i64, i64), bool);

/// A thin wall along a cell's east edge.
const EAST_WALL: u8 = 1;
/// A thin wall along a cell's south edge.
const SOUTH_WALL: u8 = 2;

/// How far apart the points tried along a line of sight are, in tiles.
const LOOK_STEP: f32 = 0.2;

/// Where something stands on the map, in tiles from the map's corner, and the way it faces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Standing {
    /// The map it is on, by its place among the world's maps: 0 for the first (map build 5).
    map: u8,
    at: (f32, f32),
    /// A unit long.
    facing: (f32, f32),
    /// Whether it is indoors, as the shelter step last found it (map build 8).
    indoors: bool,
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
        Standing::on(0, at, facing)
    }

    /// Standing on the world's map of this place among its maps (map build 5), at `at`, facing
    /// `facing`.
    pub fn on(map: u8, at: (f32, f32), facing: (f32, f32)) -> Standing {
        Standing {
            map,
            at,
            facing: unit(facing).unwrap_or((0.0, 1.0)),
            indoors: false,
        }
    }

    /// Whether it stands indoors, as the shelter step ([`crate::feelings::shelter`]) last found
    /// it: on a building's floor, or on an inside's map. A new standing is out of doors until
    /// then.
    pub fn indoors(&self) -> bool {
        self.indoors
    }

    /// Marks it indoors or not; the shelter step does, each step.
    pub fn set_indoors(&mut self, indoors: bool) {
        self.indoors = indoors;
    }

    /// The map it is on, by its place among the world's maps.
    pub fn map(&self) -> u8 {
        self.map
    }

    /// Goes through a door onto another map, to stand at `at` there, facing as it was.
    pub fn cross(&mut self, map: u8, at: (f32, f32)) {
        self.map = map;
        self.at = at;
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
    /// The solid things' rectangles, but for buildings with an inside: a corner cell and a size.
    solids: Vec<((u32, u32), (u32, u32))>,
    /// Each building's doorway: its name, the cell inside, the cell outside, and whether it is
    /// open (decided Nov 15, "what opens and shuts a door"): a closed one stops the eyes.
    doors: Vec<Doorway>,
    /// The thin walls along each cell's east and south edges ([`EAST_WALL`], [`SOUTH_WALL`]),
    /// from buildings with an inside (decided Nov 15, "thin walls along cell edges").
    walls: Vec<u8>,
    /// The region each cell belongs to, or [`NOWHERE`].
    place: Vec<u8>,
    /// Whether each cell is indoors: a building's floor, or any cell of an inside's map.
    indoors: Vec<bool>,
    eyes: Eyes,

    /// How fast minds walk on it, in tiles a game second; nothing until it is set.
    speed: f32,
    /// For each named place the map marks, how far every cell is from it on foot, in tenths of
    /// a tile (a straight step 10, a diagonal 14); `u32::MAX` where no way leads.
    walks: Vec<(u8, Vec<u32>)>,
    /// For each cell a door between maps is reached from, how far every cell is from it on
    /// foot, as `walks` (map build 5).
    to_cells: Vec<((u32, u32), Vec<u32>)>,
}

impl Ground {
    /// The ground of `map`, its named places matched to `geography`'s regions by name, seen
    /// with `eyes`. Refused if the map marks a place the geography has no region for, or the
    /// eyes' width isn't above 0 and at most 360 degrees, or their reach or nearness isn't a
    /// distance.
    /// Whether a spot is indoors (decided Nov 16, "All outdoors"): on a building's floor, or on
    /// an inside's map. Off the ground it is out of doors.
    pub fn indoors(&self, at: (f32, f32)) -> bool {
        let (x, y) = (at.0.floor(), at.1.floor());
        if x < 0.0 || y < 0.0 || x >= self.cols as f32 || y >= self.rows as f32 {
            return false;
        }
        self.indoors[y as usize * self.cols as usize + x as usize]
    }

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
        // Indoors: every cell of an inside's map, and each building's floor on another map.
        let mut indoors = vec![map.entrance().is_some(); count];
        for thing in map.things().iter().filter(|thing| thing.inside.is_some()) {
            for y in thing.at.1..(thing.at.1 + thing.size.1).min(map.rows()) {
                for x in thing.at.0..(thing.at.0 + thing.size.0).min(map.cols()) {
                    indoors[y as usize * map.cols() as usize + x as usize] = true;
                }
            }
        }
        let solids = map
            .things()
            .iter()
            .filter(|thing| thing.solid && thing.inside.is_none())
            .map(|thing| (thing.at, thing.size))
            .collect();
        let walls = (0..map.rows())
            .flat_map(|y| (0..map.cols()).map(move |x| (x, y)))
            .map(|(x, y)| {
                let mut walls = 0;
                if map.wall_between((x, y), (x + 1, y)) {
                    walls |= EAST_WALL;
                }
                if map.wall_between((x, y), (x, y + 1)) {
                    walls |= SOUTH_WALL;
                }
                walls
            })
            .collect();
        let mut ground = Ground {
            cols: map.cols(),
            rows: map.rows(),
            open,
            opaque,
            solids,
            walls,
            indoors,
            doors: map
                .things()
                .iter()
                .filter_map(|thing| {
                    let door = thing.inside?;
                    let (x, y) = thing.door_cell()?;
                    let inner = (i64::from(x), i64::from(y));
                    let outer = match door.side {
                        Side::North => (inner.0, inner.1 - 1),
                        Side::East => (inner.0 + 1, inner.1),
                        Side::South => (inner.0, inner.1 + 1),
                        Side::West => (inner.0 - 1, inner.1),
                    };
                    Some((thing.name.clone(), inner, outer, door.open))
                })
                .collect(),
            place,
            eyes,
            speed: 0.0,
            walks: Vec::new(),
            to_cells: Vec::new(),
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
        ground.walks = places
            .into_iter()
            .map(|place| {
                let sources: Vec<usize> = (0..ground.open.len())
                    .filter(|&cell| ground.open[cell] && ground.place[cell] == place)
                    .collect();
                (place, ground.distances(&sources))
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

    /// Whether one standing at `from` is within a step of a footprint: its cell is beside it,
    /// and no wall stands between (map build 5; mine): across a side, no wall on it; across a
    /// corner, a way round it with no wall. A closed door doesn't put one out of reach.
    pub fn within_reach(&self, from: (f32, f32), footprint: ((u32, u32), (u32, u32))) -> bool {
        self.touches((from.0.floor() as i64, from.1.floor() as i64), footprint)
    }

    /// Whether a cell is beside a footprint with no wall between it and some cell of it.
    fn touches(&self, cell: (i64, i64), footprint: ((u32, u32), (u32, u32))) -> bool {
        if !Self::beside(cell, footprint) {
            return false;
        }
        let ((x, y), (wide, tall)) = footprint;
        let (left, top) = (i64::from(x), i64::from(y));
        let (right, bottom) = (left + i64::from(wide) - 1, top + i64::from(tall) - 1);
        let on_map = |(x, y): (i64, i64)| {
            x >= 0 && y >= 0 && x < i64::from(self.cols) && y < i64::from(self.rows)
        };
        // Its nearest cell of the footprint.
        let near = (cell.0.clamp(left, right), cell.1.clamp(top, bottom));
        if !on_map(cell) || !on_map(near) {
            return false;
        }
        if near.0 == cell.0 || near.1 == cell.1 {
            return !self.walled(cell, near);
        }
        let by_x = (near.0, cell.1);
        let by_y = (cell.0, near.1);
        !(self.walled(cell, by_x) || self.walled(by_x, near))
            || !(self.walled(cell, by_y) || self.walled(by_y, near))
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
        self.path_where(from, taken, |cell| self.touches(cell, footprint))
    }

    /// The way from a spot to the nearest open cell of a named place that isn't `taken`: the
    /// spot, then the middle of each cell on a shortest path over open cells that goes round the
    /// taken ones (stepping diagonally but never across a corner), ending in the middle of that
    /// cell; the first in reading order among the nearest. Nothing if the spot isn't on open
    /// ground, the place has no free open cell, or there is no way.
    ///
    /// The way from a spot to one cell, as [`path_to`](Ground::path_to) gives it, going round
    /// the `taken` cells; nothing if it is taken or can't be reached.
    pub fn path_to_cell(
        &self,
        from: (f32, f32),
        to: (u32, u32),
        taken: &[(u32, u32)],
    ) -> Option<Vec<(f32, f32)>> {
        self.path_where(from, taken, |(x, y)| {
            (x, y) == (i64::from(to.0), i64::from(to.1))
        })
    }

    /// How far a walk is from a spot to a cell a door between maps is reached from, in tiles,
    /// from a field worked out when the doors were linked; nothing for another cell or where no
    /// way leads.
    pub fn walk_to_cell(&self, from: (f32, f32), to: (u32, u32)) -> Option<f32> {
        let at = self.cell(from)?;
        let (_, field) = self.to_cells.iter().find(|(cell, _)| *cell == to)?;
        let far = field[at];
        (far != u32::MAX).then(|| far as f32 / 10.0)
    }

    /// Works out the field of how far every cell is from `to` on foot, for
    /// [`walk_to_cell`](Ground::walk_to_cell).
    fn learn_cell(&mut self, to: (u32, u32)) {
        if to.0 >= self.cols
            || to.1 >= self.rows
            || self.to_cells.iter().any(|(cell, _)| *cell == to)
        {
            return;
        }
        let field = self.distances(&[to.1 as usize * self.cols as usize + to.0 as usize]);
        self.to_cells.push((to, field));
    }

    /// Whether this map has any open cell of a named place.
    pub fn has_place(&self, place: RegionId) -> bool {
        self.walks.iter().any(|(held, _)| *held == place.0)
    }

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

    /// Each building's doorway: the building's name, and the middle of the doorway's inside
    /// cell.
    pub fn doorways(&self) -> impl Iterator<Item = (&str, (f32, f32))> + '_ {
        self.doors.iter().map(|(name, inner, _, _)| {
            (name.as_str(), (inner.0 as f32 + 0.5, inner.1 as f32 + 0.5))
        })
    }

    /// Whether the door of the building of this name is open; nothing for a name with no door.
    pub fn door_open(&self, building: &str) -> Option<bool> {
        self.doors
            .iter()
            .find(|(name, ..)| name == building)
            .map(|&(_, _, _, open)| open)
    }

    /// Opens or closes the door of the building of this name. False, and nothing changed, for a
    /// name with no door.
    pub fn set_door_open(&mut self, building: &str, open: bool) -> bool {
        match self.doors.iter_mut().find(|(name, ..)| name == building) {
            Some(door) => {
                door.3 = open;
                true
            }
            None => false,
        }
    }

    /// Whether a step between two cells side by side can be taken: the one stepped to is on the
    /// map and can be walked, and no wall stands between. A closed door doesn't stop it (it is
    /// opened on the way).
    pub fn step_open(&self, a: (i64, i64), b: (i64, i64)) -> bool {
        b.0 >= 0 && b.1 >= 0 && self.walkable(b.0 as u32, b.1 as u32) && !self.walled(a, b)
    }

    /// The cells either side of a building's doorway: the one inside and the one outside.
    pub fn doorway_cells(&self, building: &str) -> Option<((i64, i64), (i64, i64))> {
        self.doors
            .iter()
            .find(|(name, ..)| name == building)
            .map(|&(_, inner, outer, _)| (inner, outer))
    }

    /// The buildings whose doorway a cell is on, either side of the door.
    pub fn doors_at(&self, cell: (i64, i64)) -> Vec<&str> {
        self.doors
            .iter()
            .filter(|(_, inner, outer, _)| *inner == cell || *outer == cell)
            .map(|(name, ..)| name.as_str())
            .collect()
    }

    /// The building whose closed door a step between two cells side by side goes through, if
    /// it does.
    pub fn closed_door_between(&self, a: (i64, i64), b: (i64, i64)) -> Option<&str> {
        self.doors
            .iter()
            .find(|(_, inner, outer, open)| {
                !open && ((*inner, *outer) == (a, b) || (*inner, *outer) == (b, a))
            })
            .map(|(name, ..)| name.as_str())
    }

    /// Whether the eyes are stopped between two cells side by side: a thin wall, or a closed
    /// door.
    fn shut(&self, a: (i64, i64), b: (i64, i64)) -> bool {
        self.walled(a, b)
            || self.doors.iter().any(|&(_, inner, outer, open)| {
                !open && ((inner, outer) == (a, b) || (inner, outer) == (b, a))
            })
    }

    /// Whether a thin wall stands between two cells side by side, given as column and row.
    fn walled(&self, a: (i64, i64), b: (i64, i64)) -> bool {
        let cols = i64::from(self.cols);
        let at = |x: i64, y: i64| self.walls[(y * cols + x) as usize];
        match (b.0 - a.0, b.1 - a.1) {
            (1, 0) => at(a.0, a.1) & EAST_WALL != 0,
            (-1, 0) => at(b.0, b.1) & EAST_WALL != 0,
            (0, 1) => at(a.0, a.1) & SOUTH_WALL != 0,
            (0, -1) => at(b.0, b.1) & SOUTH_WALL != 0,
            _ => false,
        }
    }

    /// The steps from `cell`: each cell a step leads to, with the step's cost in tenths of a
    /// tile (a straight step 10, a diagonal 14), over open cells and never across a corner.
    /// Every walk on the ground goes by these.
    fn steps(&self, cell: usize, out: &mut Vec<(usize, u32)>) {
        out.clear();
        let cols = self.cols as i64;
        let (x, y) = ((cell as i64) % cols, (cell as i64) / cols);
        let open = |x: i64, y: i64| {
            x >= 0
                && y >= 0
                && x < cols
                && y < i64::from(self.rows)
                && self.open[(y * cols + x) as usize]
        };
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
            if !open(nx, ny) {
                continue;
            }
            let diagonal = dx != 0 && dy != 0;
            if diagonal && !(open(nx, y) && open(x, ny)) {
                continue;
            }
            // Not through a wall, nor past a wall's end on a diagonal.
            let walled = if diagonal {
                self.walled((x, y), (nx, y))
                    || self.walled((x, y), (x, ny))
                    || self.walled((nx, y), (nx, ny))
                    || self.walled((x, ny), (nx, ny))
            } else {
                self.walled((x, y), (nx, ny))
            };
            if walled {
                continue;
            }
            out.push(((ny * cols + nx) as usize, if diagonal { 14 } else { 10 }));
        }
    }

    /// How far each cell is on foot from the nearest of `sources`, in tenths of a tile;
    /// `u32::MAX` where no way leads.
    fn distances(&self, sources: &[usize]) -> Vec<u32> {
        let mut far = vec![u32::MAX; self.open.len()];
        let mut queue = BinaryHeap::new();
        for &source in sources {
            far[source] = 0;
            queue.push(Reverse((0_u32, source)));
        }
        let mut next = Vec::new();
        while let Some(Reverse((reached, cell))) = queue.pop() {
            if reached > far[cell] {
                continue;
            }
            self.steps(cell, &mut next);
            for &(to, step) in &next {
                let through = reached + step;
                if through < far[to] {
                    far[to] = through;
                    queue.push(Reverse((through, to)));
                }
            }
        }
        far
    }

    /// The way from a spot to the open cell, not taken, for which `goal` holds that is nearest
    /// on foot (decided Nov 15, `DECISIONS.md`, "map build 5, insides": "nearest on foot"), the
    /// first in reading order among the nearest: one search from where the walker stands, over
    /// the cells not taken, ending at the first such cell it reaches.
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
        let mut blocked: Vec<usize> = taken
            .iter()
            .filter(|&&(x, y)| x < self.cols && y < self.rows)
            .map(|&(x, y)| y as usize * cols + x as usize)
            .filter(|&cell| cell != start)
            .collect();
        blocked.sort_unstable();
        blocked.dedup();
        let is_goal = |cell: usize| {
            goal(((cell % cols) as i64, (cell / cols) as i64))
                && blocked.binary_search(&cell).is_err()
        };
        let mut far = vec![u32::MAX; self.open.len()];
        let mut came = vec![usize::MAX; self.open.len()];
        let mut queue = BinaryHeap::new();
        far[start] = 0;
        queue.push(Reverse((0_u32, start)));
        let mut next = Vec::new();
        let mut end = None;
        while let Some(Reverse((reached, cell))) = queue.pop() {
            if reached > far[cell] {
                continue;
            }
            if is_goal(cell) {
                end = Some(cell);
                break;
            }
            self.steps(cell, &mut next);
            for &(to, step) in &next {
                if blocked.binary_search(&to).is_ok() {
                    continue;
                }
                let through = reached + step;
                if through < far[to] {
                    far[to] = through;
                    came[to] = cell;
                    queue.push(Reverse((through, to)));
                }
            }
        }
        let end = end?;
        let middle = |cell: usize| ((cell % cols) as f32 + 0.5, (cell / cols) as f32 + 0.5);
        let mut cells = vec![end];
        while let Some(&last) = cells.last() {
            if last == start {
                break;
            }
            cells.push(came[last]);
        }
        cells.reverse();
        let mut way = vec![from];
        way.extend(cells.iter().skip(1).map(|&cell| middle(cell)));
        if cells.len() == 1 {
            way.push(middle(start));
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
        let steps = (far / LOOK_STEP).ceil().max(1.0) as u32;
        let cols = self.cols as usize;
        let place = |cell: usize| ((cell % cols) as i64, (cell / cols) as i64);
        let mut before = first;
        for step in 1..=steps {
            let along = step as f32 / steps as f32;
            let spot = (from.0 + across * along, from.1 + down * along);
            let Some(cell) = self.cell(spot) else {
                before = None;
                continue;
            };
            if step < steps && self.opaque[cell] && Some(cell) != first && Some(cell) != last {
                return false;
            }
            if let Some(was) = before
                && was != cell
            {
                let (a, b) = (place(was), place(cell));
                let blocked = if a.0 != b.0 && a.1 != b.1 {
                    let by_x = self.shut(a, (b.0, a.1)) || self.shut((b.0, a.1), b);
                    let by_y = self.shut(a, (a.0, b.1)) || self.shut((a.0, b.1), b);
                    by_x && by_y
                } else {
                    self.shut(a, b)
                };
                if blocked {
                    return false;
                }
            }
            before = Some(cell);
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
        self.in_view(who, what) && self.clear_between(who.at, what)
    }

    /// Whether a spot is within `who`'s eyes, as far as their width, reach and nearness go,
    /// whatever stands between: for a look through a door between maps.
    pub fn in_view(&self, who: &Standing, what: (f32, f32)) -> bool {
        let (across, down) = (what.0 - who.at.0, what.1 - who.at.1);
        let far = sqrt(f64::from(across * across + down * down)) as f32;
        if far <= self.eyes.near {
            true
        } else if far <= self.eyes.reach {
            // The angle between the way it faces and the way to the spot.
            let along = (across * who.facing.0 + down * who.facing.1) / far;
            let turn = acos(f64::from(along.clamp(-1.0, 1.0))).to_degrees() as f32;
            turn <= self.eyes.degrees / 2.0
        } else {
            false
        }
    }

    /// Whether `who` can see a thing that covers `size` cells from the cell `at`: its nearest
    /// point is in view. A solid thing's middle is behind its own wall; its near side is what
    /// is seen.
    pub fn sees_thing(&self, who: &Standing, at: (u32, u32), size: (u32, u32)) -> bool {
        self.sees_spot(who, Self::nearest(who, at, size))
    }
}

/// The building whose door an entity is. A component, given by [`spawn_doors`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DoorOf(pub String);

impl Component for DoorOf {}

/// Gives each doorway on the census's grounds a door (map build 5;
/// `docs/design/minds-village-map.md`, "Map build 5, the rest", step 2): an entity of `kind`,
/// standing in the middle of the doorway's inside cell, facing out, in the named place marked
/// there, knowing which building's door it is ([`DoorOf`]). A doorway in no named place is given
/// none. Nothing without a ground. The doors, in the ground's order of buildings.
pub fn spawn_doors(world: &mut World, kind: KindId) -> Vec<Entity> {
    let Some(census) = world.resource::<Census>() else {
        return Vec::new();
    };
    // Each door: its map, its building, where it stands, which way is out, and its place.
    type Door = (u8, String, (f32, f32), (f32, f32), RegionId);
    let doors: Vec<Door> = census
        .grounds()
        .iter()
        .enumerate()
        .flat_map(|(map, ground)| {
            ground
                .doors
                .iter()
                .filter_map(move |(name, inner, outer, _)| {
                    let at = (inner.0 as f32 + 0.5, inner.1 as f32 + 0.5);
                    let out = ((outer.0 - inner.0) as f32, (outer.1 - inner.1) as f32);
                    let place = ground.place_at(at)?;
                    Some((map as u8, name.clone(), at, out, place))
                })
        })
        .collect();
    doors
        .into_iter()
        .map(|(map, name, at, out, place)| {
            world.spawn((
                Whereabouts(place),
                Kind(kind),
                Standing::on(map, at, out),
                DoorOf(name),
            ))
        })
        .collect()
}

/// A door between two maps (map build 5): the building whose inside is the other map, the cell
/// in front of its door on the map it stands on, and the cell just inside on its inside's map,
/// each with its map's place among the world's maps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub building: String,
    pub outside: (u8, (u32, u32)),
    pub inside: (u8, (u32, u32)),
    /// The side the building's door is in, on the map outside, and the side the inside's
    /// entrance is gone out by: the ways out on each map.
    pub sides: (Side, Side),
}

/// The grounds of a world's maps, given by name in their order, and the doors between them
/// (decided Nov 15, `DECISIONS.md`, "map build 5, insides": an inside on "a map document of its
/// own"): each building whose inside is a map of its own is linked to that map's entrance.
/// Refused if a building's inside names a map not given, that map has no entrance, or a ground
/// can't be made ([`Ground::from_map`]).
pub fn link_maps(
    maps: &[(&str, &Map)],
    geography: &Geography,
    eyes: Eyes,
) -> Result<(Vec<Ground>, Vec<Link>), String> {
    let mut grounds = Vec::with_capacity(maps.len());
    for (name, map) in maps {
        grounds
            .push(Ground::from_map(map, geography, eyes).map_err(|why| format!("{name}: {why}"))?);
    }
    let mut links = Vec::new();
    for (here, (name, map)) in maps.iter().enumerate() {
        for thing in map.things() {
            let Some(inside) = thing.inside_map.as_deref() else {
                continue;
            };
            let Some(there) = maps.iter().position(|(other, _)| *other == inside) else {
                return Err(format!(
                    "{name}: {} has its inside on the map {inside:?}, which isn't given",
                    thing.name
                ));
            };
            let Some(entrance) = maps[there].1.entrance() else {
                return Err(format!(
                    "{inside}: is the inside of {} on {name}, and has no entrance",
                    thing.name
                ));
            };
            let (Some(door), Some((x, y))) = (thing.inside, thing.door_cell()) else {
                continue;
            };
            let (x, y) = (i64::from(x), i64::from(y));
            let (ox, oy) = match door.side {
                Side::North => (x, y - 1),
                Side::East => (x + 1, y),
                Side::South => (x, y + 1),
                Side::West => (x - 1, y),
            };
            if ox < 0 || oy < 0 {
                return Err(format!("{name}: {}'s door opens off the map", thing.name));
            }
            let outside = (ox as u32, oy as u32);
            grounds[here].learn_cell(outside);
            grounds[there].learn_cell(entrance.at);
            links.push(Link {
                building: thing.name.clone(),
                outside: (here as u8, outside),
                inside: (there as u8, entrance.at),
                sides: (door.side, entrance.side),
            });
        }
    }
    Ok((grounds, links))
}
