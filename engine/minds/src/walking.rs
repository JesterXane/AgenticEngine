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
use engine_ecs::schedule::Res;

use crate::decisions::{Doing, Intent, Outcome};
use crate::feelings::GameTime;
use crate::geography::RegionId;
use crate::places::Whereabouts;
use crate::senses::Census;
use crate::standing::Standing;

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
    }
}

/// A mind that walks.
type Walker<'a> = (
    Entity,
    &'a mut Intent,
    &'a mut Standing,
    &'a mut Walking,
    &'a mut Whereabouts,
);

/// Walks every walker along the leg it is on (see the module's notes).
///
/// A game adds it to a step phase, in the decisions set, after `hold` and before
/// `finish_on_time`, and **without tick rates**: where a walker stands is wanted every step. It
/// needs the [`GameTime`] and [`Census`] resources, and reads where everyone stands from the census as
/// [`take_census`](crate::senses::take_census) last took it: in `setup::add_systems`, a step before. In a world with no map it does nothing.
pub fn walk(time: Res<GameTime>, census: Res<Census>, mut minds: Query<Walker<'_>>) {
    let Some(ground) = census.ground() else {
        return;
    };
    let now = time.seconds;
    if !now.is_finite() || ground.speed() <= 0.0 {
        return;
    }
    // The cells others stand on, and those walkers are bound for: no two stop on one cell, and
    // a way goes round those standing in it (decided Nov 15). Each mind is kept with its own, so
    // that it doesn't keep clear of itself.
    let cell = |spot: (f32, f32)| (spot.0.max(0.0) as u32, spot.1.max(0.0) as u32);
    let mut taken: Vec<(Entity, (u32, u32))> = census
        .all()
        .iter()
        .filter_map(|present| {
            census
                .standing_of(present.entity)
                .map(|stands| (present.entity, cell(stands.at())))
        })
        .collect();
    minds.for_each(|(entity, _, _, walking, _)| {
        if let Some(&end) = walking.way.last() {
            taken.push((entity, cell(end)));
        }
    });
    let others = |taken: &[(Entity, (u32, u32))], me: Entity| -> Vec<(u32, u32)> {
        taken
            .iter()
            .filter(|(who, _)| *who != me)
            .map(|&(_, at)| at)
            .collect()
    };
    minds.for_each(|(entity, intent, standing, walking, whereabouts)| {
        if intent.outcome().is_some() {
            return;
        }
        // An act on someone, or at something, that stands somewhere: walk up to it first.
        if let Doing::Acting { target, since, .. } = intent.doing() {
            let Some(theirs) = census.standing_of(target) else {
                walking.clear();
                return;
            };
            let footprint = ground.footprint(theirs.at());
            let mine = standing.at();
            let on_its_way = walking.up_to == Some(target) && !walking.way.is_empty();
            // Beside them, and not part-way along a way to the middle of a cell: the act goes on.
            if !on_its_way && ground.within_reach(mine, footprint) {
                standing.face((theirs.at().0 - mine.0, theirs.at().1 - mine.1));
                walking.clear();
                return;
            }
            if !on_its_way {
                let Some(way) = ground.path_beside(mine, footprint, &others(&taken, entity)) else {
                    walking.clear();
                    intent.report(Outcome::Failed);
                    return;
                };
                walking.clear();
                walking.up_to = Some(target);
                if let Some(&end) = way.last() {
                    taken.push((entity, cell(end)));
                }
                walking.way = way;
                // The act has not begun while it walks: from when it was chosen.
                walking.moved_at = since;
            }
            let passed = (now - walking.moved_at).max(0.0);
            walking.moved_at = now;
            intent.put_off(passed);
            walking.travelled =
                (walking.travelled + ground.speed() * passed as f32).min(walking.length());
            let (point, direction) = walking.along(walking.travelled);
            standing.stand(point);
            standing.face(direction);
            if let Some(place) = ground.place_at(point) {
                whereabouts.0 = place;
            }
            // There: facing them, the way done with, and the act's time runs from here.
            if walking.travelled >= walking.length() {
                standing.face((theirs.at().0 - point.0, theirs.at().1 - point.1));
                walking.clear();
            }
            return;
        }
        let Doing::Going { next, since, .. } = intent.doing() else {
            walking.clear();
            return;
        };
        // A new leg: find its way, or fail it.
        if walking.to != Some(next) || walking.way.is_empty() {
            match ground.path_to(standing.at(), next, &others(&taken, entity)) {
                Some(way) => {
                    if let Some(&end) = way.last() {
                        taken.push((entity, cell(end)));
                    }
                    walking.to = Some(next);
                    walking.way = way;
                }
                None => {
                    walking.clear();
                    intent.report(Outcome::Failed);
                    return;
                }
            }
        }
        let far = ground.speed() * (now - since).max(0.0) as f32;
        let (point, direction) = walking.along(far);
        standing.stand(point);
        standing.face(direction);
        if far >= walking.length() {
            whereabouts.0 = next;
            walking.clear();
            intent.report(Outcome::Done);
        }
    });
}
