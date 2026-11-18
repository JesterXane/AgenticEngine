//! The player character (the walkable village, map build 6; decided Nov 15–16, `DECISIONS.md`:
//! "A character you walk around", "Walk, look, open minds", and the player's controls, pace,
//! doors and bumping).
//!
//! The game fills a [`PlayerControl`] from its keys and clicks: [`hold`](PlayerControl::hold)
//! for the keys held, [`click`](PlayerControl::click) for a cell clicked on the player's map, and
//! [`press_door`](PlayerControl::press_door) for E. [`move_player`] walks the player on the
//! minds' ground at the ground's pace (2 tiles a game second in the village, as a villager):
//!
//! - **By the keys,** directly, a step's worth each step, sliding along a wall it walks into
//!   (each way of the move is tried on its own). It doesn't step onto a cell another stands on.
//! - **By a click,** along the shortest way to the cell, going round those standing in it. A key
//!   held cancels a click-walk.
//! - **Doors.** Walking into a closed door opens it, and it stays open. E opens or shuts a door
//!   the player stands at, either side of it. Walking into a building whose inside is another
//!   map, at its door, goes through onto that map; walking out of an inside by its entrance goes
//!   back out.
//!
//! The player is in the named place under its feet, as a villager is. Opening a mind is the
//! game's, by a click on a villager (the showcase's panel).

use engine_core::math::sqrt;
use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::query::Query;
use engine_ecs::schedule::{Res, ResMut};

use crate::feelings::GameTime;
use crate::places::Whereabouts;
use crate::senses::Census;
use crate::standing::Standing;

/// What the game's keys and clicks ask of the player. A component.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerControl {
    /// The way the keys held point, or nothing.
    keys: (f32, f32),
    /// The way a click asked for, still to walk: the middles of its cells.
    way: Vec<(f32, f32)>,
    /// A cell clicked, its way still to be found.
    clicked: Option<(u32, u32)>,
    /// Whether E was pressed since the last step.
    door: bool,
    /// The game time it last moved.
    moved_at: Option<f64>,
}

impl Component for PlayerControl {}

impl PlayerControl {
    /// The keys held now: the way they point (any length; nothing for none). Holding any cancels
    /// a click-walk.
    pub fn hold(&mut self, keys: (f32, f32)) {
        self.keys = keys;
        if keys != (0.0, 0.0) {
            self.way.clear();
            self.clicked = None;
        }
    }

    /// A cell clicked on the player's map: walk there by the shortest way.
    pub fn click(&mut self, cell: (u32, u32)) {
        self.clicked = Some(cell);
        self.way.clear();
    }

    /// E pressed: open or shut a door the player stands at.
    pub fn press_door(&mut self) {
        self.door = true;
    }

    /// Whether it is walking to a clicked cell.
    pub fn walking_to_click(&self) -> bool {
        self.clicked.is_some() || !self.way.is_empty()
    }
}

/// A unit way, or nothing.
fn unit(way: (f32, f32)) -> Option<(f32, f32)> {
    let long = sqrt(f64::from(way.0 * way.0 + way.1 * way.1)) as f32;
    (long > 1.0e-6 && long.is_finite()).then(|| (way.0 / long, way.1 / long))
}

fn cell_of(at: (f32, f32)) -> (i64, i64) {
    (at.0.floor() as i64, at.1.floor() as i64)
}

/// What happens to the doors and the player this step, kept to do after reading the census.
enum Door {
    /// The door of a building on a map is opened, or set as given.
    Set(u8, String, bool),
}

/// A player.
type Walker<'a> = (
    Entity,
    &'a mut PlayerControl,
    &'a mut Standing,
    &'a mut Whereabouts,
);

/// Walks the player (see the module's notes). A game adds it to a step phase after
/// `take_census` (it reads where others stand from the census, as `walk` does) and **without tick
/// rates**. It needs the [`GameTime`] and [`Census`] resources; in a world with no map it does
/// nothing.
pub fn move_player(
    time: Res<GameTime>,
    mut census: ResMut<Census>,
    mut players: Query<Walker<'_>>,
) {
    let now = time.seconds;
    if !now.is_finite() || census.grounds().is_empty() {
        return;
    }
    let mut doors: Vec<Door> = Vec::new();
    let census_now = &*census;
    players.for_each(|(me, control, standing, whereabouts)| {
        let passed = control.moved_at.map_or(0.0, |was| (now - was).max(0.0)) as f32;
        control.moved_at = Some(now);
        let map = standing.map();
        let Some(ground) = census_now.ground_of(map) else {
            return;
        };
        // Others' cells on this map: the player doesn't step onto them.
        let taken: Vec<(i64, i64)> = census_now
            .all()
            .iter()
            .filter(|present| present.entity != me)
            .filter_map(|present| census_now.standing_of(present.entity))
            .filter(|stands| stands.map() == map)
            .map(|stands| cell_of(stands.at()))
            // Nobody in a doorway is in the way (decided Nov 18, "Never blocked").
            .filter(|&(x, y)| x < 0 || y < 0 || !census_now.in_doorway(map, (x as u32, y as u32)))
            .collect();
        // E: the door the player stands at, either side.
        if std::mem::take(&mut control.door) {
            let here = cell_of(standing.at());
            if let Some(name) = ground.doors_at(here).first() {
                let open = ground.door_open(name) == Some(true);
                doors.push(Door::Set(map, (*name).to_owned(), !open));
            } else if let Some(link) = census_now.links().iter().find(|link| {
                (link.outside.0 == map
                    && here == (i64::from(link.outside.1.0), i64::from(link.outside.1.1)))
                    || (link.inside.0 == map
                        && here == (i64::from(link.inside.1.0), i64::from(link.inside.1.1)))
            }) {
                let outside = census_now.ground_of(link.outside.0);
                let open =
                    outside.and_then(|ground| ground.door_open(&link.building)) == Some(true);
                doors.push(Door::Set(link.outside.0, link.building.clone(), !open));
            }
        }
        // A click: find its way, going round those standing in it.
        if let Some(cell) = control.clicked.take() {
            let avoid: Vec<(u32, u32)> = taken
                .iter()
                .filter(|(x, y)| *x >= 0 && *y >= 0)
                .map(|&(x, y)| (x as u32, y as u32))
                .collect();
            if let Some(way) = ground.path_to_cell(standing.at(), cell, &avoid) {
                control.way = way.into_iter().skip(1).collect();
            }
        }
        let speed = ground.speed();
        let mut left = speed * passed;
        // Which way to go this step, and how far.
        let way = if let Some(keys) = unit(control.keys) {
            Some(keys)
        } else {
            loop {
                let Some(&next) = control.way.first() else {
                    break None;
                };
                let (dx, dy) = (next.0 - standing.at().0, next.1 - standing.at().1);
                let far = sqrt(f64::from(dx * dx + dy * dy)) as f32;
                if far < 1.0e-4 {
                    control.way.remove(0);
                    continue;
                }
                // Not past the waypoint this step.
                left = left.min(far);
                break unit((dx, dy));
            }
        };
        let Some(dir) = way else {
            return;
        };
        standing.face(dir);
        // Each way of the move on its own, so the player slides along what stops it.
        for axis in [0, 1] {
            let step = if axis == 0 {
                dir.0 * left
            } else {
                dir.1 * left
            };
            if step == 0.0 {
                continue;
            }
            let at = standing.at();
            let to = if axis == 0 {
                (at.0 + step, at.1)
            } else {
                (at.0, at.1 + step)
            };
            let (from_cell, to_cell) = (cell_of(at), cell_of(to));
            if from_cell == to_cell {
                standing.stand(to);
                continue;
            }
            // Into a building whose inside is another map, at its door; or out of an inside by
            // its entrance.
            if let Some(link) = census_now.links().iter().find(|link| {
                let door = census_now
                    .ground_of(link.outside.0)
                    .and_then(|outside| outside.doorway_cells(&link.building));
                let going_in = link.outside.0 == map
                    && from_cell == (i64::from(link.outside.1.0), i64::from(link.outside.1.1))
                    && door.is_some_and(|(inner, _)| inner == to_cell);
                let entrance = (i64::from(link.inside.1.0), i64::from(link.inside.1.1));
                let going_out = link.inside.0 == map
                    && from_cell == entrance
                    && !ground.step_open(from_cell, to_cell)
                    && census_now
                        .ground_of(link.inside.0)
                        .is_some_and(|_| out_of(link.sides.1, entrance) == to_cell);
                going_in || going_out
            }) {
                let outside = census_now.ground_of(link.outside.0);
                if outside.and_then(|ground| ground.door_open(&link.building)) == Some(false) {
                    doors.push(Door::Set(link.outside.0, link.building.clone(), true));
                    return;
                }
                let (to_map, cell) = if link.outside.0 == map {
                    link.inside
                } else {
                    link.outside
                };
                let spot = (cell.0 as f32 + 0.5, cell.1 as f32 + 0.5);
                standing.cross(to_map, spot);
                if let Some(place) = census_now
                    .ground_of(to_map)
                    .and_then(|ground| ground.place_at(spot))
                {
                    whereabouts.0 = place;
                }
                control.way.clear();
                return;
            }
            if !ground.step_open(from_cell, to_cell) || taken.contains(&to_cell) {
                // Stopped at the edge of its cell.
                let edge = |at: f32, cell: i64, step: f32| {
                    if step > 0.0 {
                        (cell + 1) as f32 - 0.001
                    } else {
                        cell as f32 + 0.001
                    }
                    .clamp(
                        at.min(cell as f32 + 0.001),
                        at.max((cell + 1) as f32 - 0.001),
                    )
                };
                let stopped = if axis == 0 {
                    (edge(at.0, from_cell.0, step), at.1)
                } else {
                    (at.0, edge(at.1, from_cell.1, step))
                };
                standing.stand(stopped);
                continue;
            }
            // Walking into a closed door opens it, and it stays open.
            if let Some(name) = ground.closed_door_between(from_cell, to_cell) {
                doors.push(Door::Set(map, name.to_owned(), true));
            }
            standing.stand(to);
        }
        if let Some(place) = ground.place_at(standing.at()) {
            whereabouts.0 = place;
        }
    });
    for Door::Set(map, building, open) in doors {
        if let Some(ground) = census.ground_of_mut(map) {
            ground.set_door_open(&building, open);
        }
    }
}

/// The cell one goes out to from `cell` by `side`.
fn out_of(side: engine_map::Side, cell: (i64, i64)) -> (i64, i64) {
    match side {
        engine_map::Side::North => (cell.0, cell.1 - 1),
        engine_map::Side::East => (cell.0 + 1, cell.1),
        engine_map::Side::South => (cell.0, cell.1 + 1),
        engine_map::Side::West => (cell.0 - 1, cell.1),
    }
}
