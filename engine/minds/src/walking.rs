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
    }
}

/// A mind that walks.
type Walker<'a> = (
    &'a mut Intent,
    &'a mut Standing,
    &'a mut Walking,
    &'a mut Whereabouts,
);

/// Walks every walker along the leg it is on (see the module's notes).
///
/// A game adds it to a step phase, in the decisions set, after `hold` and before
/// `finish_on_time`, and **without tick rates**: where a walker stands is wanted every step. It
/// needs the [`GameTime`] and [`Census`] resources. In a world with no map it does nothing.
pub fn walk(time: Res<GameTime>, census: Res<Census>, mut minds: Query<Walker<'_>>) {
    let Some(ground) = census.ground() else {
        return;
    };
    let now = time.seconds;
    if !now.is_finite() || ground.speed() <= 0.0 {
        return;
    }
    minds.for_each(|(intent, standing, walking, whereabouts)| {
        let Doing::Going { next, since, .. } = intent.doing() else {
            walking.clear();
            return;
        };
        if intent.outcome().is_some() {
            return;
        }
        // A new leg: find its way, or fail it.
        if walking.to != Some(next) || walking.way.is_empty() {
            match ground.path_to(standing.at(), next) {
                Some(way) => {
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
