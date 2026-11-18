//! Walking (the walkable village, map build 4; decided Nov 15, `DECISIONS.md`, "map build 3,
//! where a mind stands": villagers walk 2 tiles a game second).
//!
//! In a world on a map (the census has a [`Ground`](crate::standing::Ground)) a mind with a
//! [`Standing`] and a [`Walking`] walks each leg of a journey: [`walk`] finds a path on the map's
//! open cells to the nearest open cell of the leg's next place, and moves the mind along it at
//! the ground's pace, facing the way it goes. When it gets there its region is the next place
//! and the leg is done. If there is no way the leg fails and the mind stays where it is.
//! [`finish_on_time`](crate::decisions::finish_on_time) leaves a walker's legs to this.
//!
//! Where a walker is along its way follows from the time since the leg began, so a mind held
//! by an act being done to it (whose leg's start is put off while it is held) stands still.

use engine_core::math::sqrt;
use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::query::Query;
use engine_ecs::schedule::{Res, ResMut};

use crate::affordances::Affordances;
use crate::decisions::{Doing, Intent, Outcome};
use crate::feelings::GameTime;
use crate::geography::RegionId;
use crate::places::Whereabouts;
use crate::senses::Census;
use crate::standing::{DoorOf, Ground, Standing};

/// A walker's way on the current leg: the place it is walking to and the points it passes, from
/// where it stood when it set off. A component, which minds on a map have; empty when not
/// walking.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Walking {
    to: Option<RegionId>,
    way: Vec<(f32, f32)>,
    /// Whom it is walking up to, for an act; how far along the way it is; and the game time it
    /// last moved.
    up_to: Option<Entity>,
    travelled: f32,
    moved_at: f64,
    /// The game time it reached a closed door on its way and began opening it, if it is.
    opening: Option<f64>,
    /// The door between maps it is walking to, to go through, by its place among the links.
    crossing: Option<usize>,
}

impl Component for Walking {}

fn between(a: (f32, f32), b: (f32, f32)) -> f32 {
    let (across, down) = (b.0 - a.0, b.1 - a.1);
    sqrt(f64::from(across * across + down * down)) as f32
}

impl Walking {
    /// The points of the way, from where it set off.
    pub fn way(&self) -> &[(f32, f32)] {
        &self.way
    }

    /// How long the way is, in tiles.
    pub fn length(&self) -> f32 {
        Self::length_of(&self.way)
    }

    /// How long a way of these points is, in tiles.
    pub fn length_of(way: &[(f32, f32)]) -> f32 {
        way.windows(2).map(|pair| between(pair[0], pair[1])).sum()
    }

    /// The point `far` tiles along the way, and the direction of the stretch it is on. Past the
    /// end, the end.
    fn along(&self, far: f32) -> ((f32, f32), (f32, f32)) {
        let mut left = far.max(0.0);
        for pair in self.way.windows(2) {
            let stretch = between(pair[0], pair[1]);
            let direction = (pair[1].0 - pair[0].0, pair[1].1 - pair[0].1);
            if left <= stretch && stretch > 0.0 {
                let share = left / stretch;
                return (
                    (
                        pair[0].0 + direction.0 * share,
                        pair[0].1 + direction.1 * share,
                    ),
                    direction,
                );
            }
            left -= stretch;
        }
        let end = self.way.last().copied().unwrap_or((0.0, 0.0));
        (end, (0.0, 0.0))
    }

    fn clear(&mut self) {
        self.to = None;
        self.way.clear();
        self.up_to = None;
        self.travelled = 0.0;
        self.opening = None;
        self.crossing = None;
    }

    /// The first closed door on the way: how far along the way it is reached (the start of the
    /// step through it) and its building.
    fn closed_door(&self, ground: &Ground) -> Option<(f32, String)> {
        let cell = |spot: (f32, f32)| (spot.0.floor() as i64, spot.1.floor() as i64);
        let mut far = 0.0;
        for pair in self.way.windows(2) {
            let (a, b) = (cell(pair[0]), cell(pair[1]));
            if a != b
                && let Some(name) = ground.closed_door_between(a, b)
            {
                return Some((far, name.to_owned()));
            }
            far += between(pair[0], pair[1]);
        }
        None
    }
}

/// How far a walker gets by `far` tiles along its way, given the closed doors on it: it stops
/// at the first one until it has opened it (decided Nov 15, "what opens and shuts a door", as
/// read: going somewhere includes opening the door on the way). `reached` is the game time it
/// would reach the door. Gives how far it is, and the door to open now, if its opening is done;
/// and how long it has stood opening, to put off what it is doing by.
fn through_doors(
    walking: &mut Walking,
    ground: &Ground,
    far: f32,
    reached: impl Fn(f32) -> f64,
    now: f64,
    opening_seconds: f64,
) -> (f32, Option<String>) {
    let Some((at, building)) = walking.closed_door(ground) else {
        // Not opening a door on the way; one between maps is opened where it is reached.
        if walking.crossing.is_none() {
            walking.opening = None;
        }
        return (far, None);
    };
    if far < at {
        return (far, None);
    }
    let began = *walking.opening.get_or_insert_with(|| reached(at).min(now));
    if now - began >= opening_seconds {
        walking.opening = None;
        return (at, Some(building));
    }
    (at, None)
}

/// A mind that walks.
type Walker<'a> = (
    Entity,
    &'a mut Intent,
    &'a mut Standing,
    &'a mut Walking,
    &'a mut Whereabouts,
    // Where one with no home sleeps out (routines build 4).
    Option<&'a crate::sleep::Sleep>,
);

/// Walks every walker along the leg it is on (see the module's notes).
///
/// A game adds it to a step phase, in the decisions set, after `hold` and before
/// `finish_on_time`, and **without tick rates**: where a walker stands is wanted every step. It
/// needs the [`GameTime`] and [`Census`] resources, and reads where everyone stands from the census as
/// [`take_census`](crate::senses::take_census) last took it: in `setup::add_systems`, a step before. In a world with no map it does nothing.
///
/// A door ([`DoorOf`]) stands in its doorway but takes no cell: walkers go through it.
pub fn walk(
    time: Res<GameTime>,
    mut census: ResMut<Census>,
    affordances: Res<Affordances>,
    mut minds: Query<Walker<'_>>,
    mut doors: Query<(Entity, &DoorOf)>,
) {
    // How long opening a door takes: the first act that opens one, or no time at all.
    let opening_seconds = affordances
        .all()
        .iter()
        .find(|affordance| affordance.door == Some(true))
        .map_or(0.0, |affordance| affordance.seconds);
    // The doors opened on the way this step: the map each is on, and its building.
    let mut to_open: Vec<(u8, String)> = Vec::new();
    let census_now = &*census;
    if census_now.grounds().is_empty() {
        return;
    }
    let now = time.seconds;
    if !now.is_finite() {
        return;
    }
    // The cells others stand on, and those walkers are bound for: no two stop on one cell, and
    // a way goes round those standing in it (decided Nov 15). Each mind is kept with its own, so
    // that it doesn't keep clear of itself.
    // A door stands in its doorway and is no one in the way (a bug found Nov 17: with doors
    // taking their cells, nobody went in or out of a house).
    let mut door_entities: Vec<Entity> = Vec::new();
    doors.for_each(|(entity, _)| door_entities.push(entity));
    door_entities.sort_unstable();
    let cell = |spot: (f32, f32)| (spot.0.max(0.0) as u32, spot.1.max(0.0) as u32);
    // Kept by map: a cell on another map is no one's business here.
    let mut taken: Vec<(Entity, u8, (u32, u32))> = census_now
        .all()
        .iter()
        .filter(|present| door_entities.binary_search(&present.entity).is_err())
        // A sleeper is hidden in its house, or lies where it sleeps, and takes no room
        // (routines build 4).
        .filter(|present| !present.sleeping)
        .filter_map(|present| {
            census_now
                .standing_of(present.entity)
                .map(|stands| (present.entity, stands.map(), cell(stands.at())))
        })
        .collect();
    minds.for_each(|(entity, _, standing, walking, _, _)| {
        if let Some(&end) = walking.way.last() {
            taken.push((entity, standing.map(), cell(end)));
        }
    });
    // Nobody in a doorway is in anyone's way (decided Nov 18, "Never blocked").
    let others = |taken: &[(Entity, u8, (u32, u32))], me: Entity, map: u8| -> Vec<(u32, u32)> {
        taken
            .iter()
            .filter(|(who, on, at)| *who != me && *on == map && !census_now.in_doorway(map, *at))
            .map(|&(_, _, at)| at)
            .collect()
    };
    minds.for_each(|(entity, intent, standing, walking, whereabouts, sleep)| {
        if intent.outcome().is_some() {
            return;
        }
        // Walking goes on the walker's own map.
        let map = standing.map();
        let Some(ground) = census_now.ground_of(map) else {
            return;
        };
        if ground.speed() <= 0.0 {
            return;
        }
        // An act on someone, or at something, that stands somewhere: walk up to it first.
        if let Doing::Acting {
            affordance,
            target,
            since,
        } = intent.doing()
        {
            // Going to bed in its house (routines build 4): onto the house's own cell, which
            // any number of sleepers share.
            let to_bed = target != entity
                && affordances
                    .get(affordance)
                    .is_some_and(|act| act.sleep.is_some());
            // What it walks up to: the one it acts on, or, sleeping out with no home (routines
            // build 4), the middle of its place's open ground. Anything else it does by itself
            // it does where it stands, as does one that fell asleep where it stood.
            let aim = if target == entity {
                sleep
                    .filter(|sleep| !sleep.dropped())
                    .and_then(|sleep| sleep.out_at())
                    .filter(|&place| whereabouts.0 == place)
                    .and_then(|place| ground.middle_of(place))
            } else {
                // Someone on another map is not walked up to (yet).
                census_now
                    .standing_of(target)
                    .filter(|theirs| theirs.map() == map)
                    .map(|theirs| theirs.at())
            };
            let Some(aim) = aim else {
                walking.clear();
                return;
            };
            let footprint = ground.footprint(aim);
            let mine = standing.at();
            let on_its_way = walking.up_to == Some(target) && !walking.way.is_empty();
            // Beside them, and not part-way along a way to the middle of a cell: the act goes on.
            // Going to bed, on the house's cell.
            let there = if to_bed {
                cell(mine) == cell(aim)
            } else {
                ground.within_reach(mine, footprint)
            };
            if !on_its_way && there {
                if aim != mine {
                    standing.face((aim.0 - mine.0, aim.1 - mine.1));
                }
                walking.clear();
                return;
            }
            if !on_its_way {
                let way = if to_bed {
                    ground.path_to_cell(mine, cell(aim), &[])
                } else {
                    ground.path_beside(mine, footprint, &others(&taken, entity, map))
                };
                let Some(way) = way else {
                    walking.clear();
                    intent.report(Outcome::Failed);
                    return;
                };
                walking.clear();
                walking.up_to = Some(target);
                if let Some(&end) = way.last() {
                    taken.push((entity, map, cell(end)));
                }
                walking.way = way;
                // The act has not begun while it walks: from when it was chosen.
                walking.moved_at = since;
            }
            let passed = (now - walking.moved_at).max(0.0);
            walking.moved_at = now;
            intent.put_off(passed);
            let going = (walking.travelled + ground.speed() * passed as f32).min(walking.length());
            let (far, open) = through_doors(walking, ground, going, |_| now, now, opening_seconds);
            if let Some(building) = open {
                to_open.push((map, building));
            }
            walking.travelled = far;
            let (point, direction) = walking.along(walking.travelled);
            standing.stand(point);
            standing.face(direction);
            if let Some(place) = ground.place_at(point) {
                whereabouts.0 = place;
            }
            // There: facing them, the way done with, and the act's time runs from here.
            if walking.travelled >= walking.length() {
                if aim != point {
                    standing.face((aim.0 - point.0, aim.1 - point.1));
                }
                walking.clear();
            }
            return;
        }
        let Doing::Going { next, since, .. } = intent.doing() else {
            walking.clear();
            return;
        };
        // A new leg: find its way, or fail it. A place on another map is gone to by a door
        // between maps: walk to it, go through, and walk on there (map build 5).
        if walking.to != Some(next) || walking.way.is_empty() {
            let crossing = if ground.has_place(next) {
                None
            } else {
                match door_towards(census_now, map, next) {
                    Some(link) => Some(link),
                    None => {
                        walking.clear();
                        intent.report(Outcome::Failed);
                        return;
                    }
                }
            };
            let avoid = others(&taken, entity, map);
            let way = match crossing {
                None => ground.path_to(standing.at(), next, &avoid),
                Some(link) => {
                    let link = &census_now.links()[link];
                    let near = if link.outside.0 == map {
                        link.outside.1
                    } else {
                        link.inside.1
                    };
                    ground.path_to_cell(standing.at(), near, &avoid)
                }
            };
            match way {
                Some(way) => {
                    if let Some(&end) = way.last() {
                        taken.push((entity, map, cell(end)));
                    }
                    walking.to = Some(next);
                    walking.way = way;
                    walking.crossing = crossing;
                }
                None => {
                    walking.clear();
                    intent.report(Outcome::Failed);
                    return;
                }
            }
        }
        let speed = ground.speed();
        let walked = speed * (now - since).max(0.0) as f32;
        let (far, open) = through_doors(
            walking,
            ground,
            walked,
            |at| since + f64::from(at / speed),
            now,
            opening_seconds,
        );
        if let Some(building) = open {
            // The time it stood opening the door puts off the rest of its walk.
            intent.put_off(opening_seconds);
            to_open.push((map, building));
        }
        let (point, direction) = walking.along(far);
        standing.stand(point);
        standing.face(direction);
        if far >= walking.length()
            && let Some(index) = walking.crossing
        {
            // At the door between maps: open it if it is shut, taking the opening act's time,
            // then go through onto the other map and walk on from there.
            let link = &census_now.links()[index];
            let (outside_map, building) = (link.outside.0, link.building.as_str());
            let shut = census_now
                .ground_of(outside_map)
                .and_then(|ground| ground.door_open(building))
                == Some(false);
            if shut {
                let began = *walking.opening.get_or_insert(now);
                if now - began < opening_seconds {
                    return;
                }
                to_open.push((outside_map, building.to_owned()));
            }
            // Going in it faces on into the room, away from the entrance's way out; going out,
            // away from the door, the outside door's way out (a bug found Nov 17: it kept the way
            // it walked up to the door, and came in facing the wall).
            let (to_map, to_cell, facing) = if link.outside.0 == map {
                let out = way_of(link.sides.1);
                (link.inside.0, link.inside.1, (-out.0, -out.1))
            } else {
                (link.outside.0, link.outside.1, way_of(link.sides.0))
            };
            let spot = (to_cell.0 as f32 + 0.5, to_cell.1 as f32 + 0.5);
            standing.cross(to_map, spot);
            standing.face(facing);
            if let Some(place) = census_now
                .ground_of(to_map)
                .and_then(|ground| ground.place_at(spot))
            {
                whereabouts.0 = place;
            }
            // The walk on the other map starts from here and now.
            intent.put_off((now - since).max(0.0));
            walking.clear();
            walking.to = Some(next);
            if census_now
                .ground_of(to_map)
                .is_some_and(|ground| ground.place_at(spot) == Some(next))
            {
                whereabouts.0 = next;
                intent.report(Outcome::Done);
            }
            return;
        }
        if far >= walking.length() {
            whereabouts.0 = next;
            walking.clear();
            intent.report(Outcome::Done);
        }
    });
    // The doors opened on the way this step are open from now.
    for (map, building) in to_open {
        if let Some(ground) = census.ground_of_mut(map) {
            ground.set_door_open(&building, true);
        }
    }
}

/// The door between maps to go through first from map `map` towards a place that isn't on it,
/// by the census's route. Nothing if no door leads on.
fn door_towards(census: &Census, map: u8, place: RegionId) -> Option<usize> {
    census.route(map, place)?.first().copied()
}

/// The way a side faces out, one tile long.
fn way_of(side: engine_map::Side) -> (f32, f32) {
    match side {
        engine_map::Side::North => (0.0, -1.0),
        engine_map::Side::South => (0.0, 1.0),
        engine_map::Side::West => (-1.0, 0.0),
        engine_map::Side::East => (1.0, 0.0),
    }
}
