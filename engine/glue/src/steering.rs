//! M13 part 2 (`docs/design/g-ecs-glue.md`, section 5, "M13 perception, flocking, wind and
//! scent"): what an animal senses, how it steers from what the game asks of it, and what it shows
//! the others.
//!
//! Each animal reads only its own state, the crowd grid built at the step's start and the buffers
//! of the step before, so the order rows are visited in changes nothing (M13-Q11 A).

use engine_behavior::Dice;
use engine_behavior::path::Steer;
use engine_behavior::sense::{Eye, Stature, Target, visible_fraction};
use engine_behavior::steer::{
    Boid, Obstacle as Circle, Vehicle, Wander, avoid_collisions, avoid_obstacles, contain, flee,
    flock, follow_leader, match_velocity, wander,
};
use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::{Vec2, Vec3};
use engine_ecs::query::Query;
use engine_ecs::schedule::{Res, ResMut};
use engine_ecs::{Component, Reflect};

use crate::awareness::{AlertBefore, Aware, Heard, SenseKinds, Showing, Shown, Staggers, WindNow};
use crate::bodies::{Body, Crowd, Scenery, Velocity};
use crate::clock::{FixedDt, StepNow};
use crate::keys::{Key, Keys, Kind};
use crate::paths::PathSteer;

/// Something others can sense: the hunter, or a metroidvania's player. Where it is comes from
/// its [`Body`]'s middle, and who it is from its [`Key`]. The game writes these each step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sensed {
    /// How it stands, for sight rays.
    pub stature: Stature,
    /// Its scent factor (1 is ordinary).
    pub scent: f64,
    /// How much it moves, 0 to 1, as M13's [`Target::movement`].
    pub movement: f64,
    /// How it holds itself (1 standing), as [`Target::posture`].
    pub posture: f64,
    /// How much of it shows before the scenery, as [`Target::visible`].
    pub visible: f64,
}

/// An animal's Reynolds vehicle. Its hash is the vehicle's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Steering(pub Vehicle);

impl StateHash for Steering {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

/// An animal's wander state. Its hash is the wander's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wandering(pub Wander);

impl StateHash for Wandering {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

/// What the game asks of an animal's steering this step, from its intent: written by the game's
/// `think`, read by [`steer`].
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
#[component(opaque)]
pub struct Drive {
    /// The vehicle's top speed this step.
    pub top_speed: f64,
    /// Flee from this place.
    pub flee_from: Option<Vec2>,
    /// Follow this lead animal, as it was shown, instead of flocking.
    pub follow: Option<Key>,
    /// Wander (with a [`Wandering`]).
    pub wander: bool,
    /// Slow to a stop, last in the budget, so whatever comes before it (separation, the flock,
    /// a leader) still moves the animal.
    pub hold_still: bool,
    /// Stand: brake to a stop with the whole budget and take no other steering at all, so a
    /// grazing or watching animal stops dead and stays, whatever its flock, leader, path,
    /// wander, a threat or anything to avoid would ask. Wins over every other field. Off keeps
    /// the behaviour from before the jitter fixes (`DECISIONS.md`, 2026-11-15, "Track G, the
    /// animals' jitter"), where `hold_still` came last and its neighbours kept it shuffling.
    pub stand: bool,
}

/// The seed every per-entity dice roll uses: wander's here, and a game's trees'.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiceSeed(pub u64);

/// M11's [`Dice`] for `key` on `step`: the key stands where the entity's slot index was, so a
/// roll is the same after a load.
pub fn dice(key: Key, step: u32, seed: u64) -> Dice {
    Dice {
        seed,
        entity: key.0,
        step,
    }
}

/// The step's settings and buffers every sense reads.
type SenseWorld<'w> = (
    Res<'w, StepNow>,
    Res<'w, FixedDt>,
    Res<'w, WindNow>,
    Res<'w, Scenery>,
    Res<'w, Crowd>,
    Res<'w, Heard>,
    Res<'w, Showing>,
    Res<'w, SenseKinds>,
);

/// For `Phase::PrePhysics`, after `crowd`: each animal notes its alert as the step begins
/// ([`AlertBefore`]), then senses, from the middle of its body and facing its heading:
/// - every [`Sensed`] thing but itself, in key order: by sight past the scenery on its
///   [`Staggers::look`] steps, then by scent on the wind on its [`Staggers::sniff`] steps;
/// - the noises heard this step (made the step before), its own left out;
/// - alarm caught by sight from neighbours on its own layers that showed themselves alarmed,
///   each as wide as its body and as tall as its kind.
pub fn sense(
    (now, dt, wind, scenery, crowd, heard, showing, kinds): SenseWorld<'_>,
    (staggers, keys): (Res<Staggers>, Res<Keys>),
    mut sensed: Query<(&Key, &Body, &Sensed)>,
    mates: Query<(&Kind, &Body)>,
    mut animals: Query<(&Key, &Kind, &Body, &Steering, &mut Aware, &mut AlertBefore)>,
) {
    let (step, dt) = (now.0, dt.0);
    let mut targets: Vec<(Key, Vec2, Sensed)> = Vec::new();
    sensed.for_each(|(&key, body, s)| targets.push((key, body.middle(), *s)));
    targets.sort_by_key(|t| t.0);
    let solids = &scenery.0;
    animals.for_each(|(&me, &kind, body, steering, aware, before)| {
        let settings = kinds.get(kind);
        let aw = &settings.awareness;
        let meter = &mut aware.0;
        before.0 = meter.alert(aw);
        let pos = body.middle();
        let eye = Eye {
            pos,
            facing: steering.0.heading,
        };
        for (key, at, s) in &targets {
            if *key == me {
                continue;
            }
            let target = Target {
                pos: *at,
                movement: s.movement,
                posture: s.posture,
                visible: s.visible,
            };
            if staggers.look.due(me.0, step)
                && let Some(seen) = settings.sight.see_among(
                    &eye,
                    settings.eye_height,
                    &target,
                    &s.stature,
                    solids,
                    &settings.rays,
                )
            {
                meter.see(*key, *at, &seen, staggers.look.elapsed(dt), step, aw);
            }
            if staggers.sniff.due(me.0, step)
                && let Some(smell) = settings.scent.smell(pos, *at, s.scent, wind.0.velocity)
            {
                meter.smell(*key, &smell, staggers.sniff.elapsed(dt), step, aw);
            }
        }
        for noise in settings.hearing.hear(pos, Some(me), heard.0.iter()) {
            meter.hear(&noise, step, aw);
        }
        let eye_point = Vec3::from_plane(pos, settings.eye_height);
        let near = settings
            .flock
            .nearest(&crowd.0, body.0.layer, me, pos, |key| {
                showing.0.get(key).map(|s| s.boid)
            });
        for n in &near {
            if !showing.0.get(n.key).is_some_and(|s| s.alarmed) {
                continue;
            }
            let Some((mate_kind, mate_body)) = keys.entity(n.key).and_then(|e| mates.get(e)) else {
                continue;
            };
            let stature = &kinds.get(*mate_kind).stature;
            let visible = visible_fraction(solids, &settings.rays, eye_point, n.boid.pos, stature);
            let width = mate_body.0.size.x as f64;
            let rate = settings
                .alarm
                .catch(&settings.sight, &eye, n.boid.pos, width, visible);
            meter.sense(rate * dt, step);
        }
    });
}

/// Something steered animals curve round (`DECISIONS.md`, 2026-11-13, "Track G, ECS glue: steering
/// avoids obstacles"): a circle of `radius` at its [`Body`]'s middle, which [`steer`] gives
/// engine-behavior's `avoid_obstacles`. The game puts it on what animals should go round, such as
/// the hunter. Every steered animal avoids every obstacle but its own; an obstacle with no body
/// is left out. Saved, with the fixed id `engine_glue::Obstacle`.
#[derive(Component, Reflect, Clone, Copy, Debug, PartialEq)]
#[component(id = "engine_glue::Obstacle")]
pub struct Obstacle {
    pub radius: f64,
}

/// What [`steer`] reads and writes of each animal.
type Steered = (
    &'static Key,
    &'static Kind,
    &'static Body,
    &'static Drive,
    &'static mut Steering,
    Option<&'static mut Wandering>,
    Option<&'static PathSteer>,
    &'static mut Velocity,
);

/// For `Phase::PrePhysics`, after the game's `think`: each animal's steering from its
/// [`Drive`], in the decided budget order (`docs/spec/behavior.md`, steering, M13-Q7 C): stay
/// inside the kind's [`SenseKind::contain`](crate::SenseKind) area if it has one, avoid the
/// [`Obstacle`]s ahead (a corridor as wide as its body, the kind's `avoid_seconds` long), then
/// its neighbours, keep its distance, flee, then follow its lead animal or flock, then follow its
/// path (a [`PathSteer`] to move, matched as a velocity), then wander or hold still. An animal
/// whose [`Drive::stand`] is set only brakes, with its whole budget. The heading
/// follows the new velocity as the kind's [`SenseKind::heading`](crate::SenseKind) says. Its
/// [`Velocity`] is the vehicle's new velocity, for `move_bodies`.
pub fn steer(
    (now, dt, seed): (Res<StepNow>, Res<FixedDt>, Res<DiceSeed>),
    (crowd, showing, kinds): (Res<Crowd>, Res<Showing>, Res<SenseKinds>),
    mut animals: Query<Steered>,
    mut obstacles: Query<(&Key, &Body, &Obstacle)>,
) {
    let (step, dt) = (now.0, dt.0);
    let mut circles: Vec<(Key, Circle)> = Vec::new();
    obstacles.for_each(|(&key, body, obstacle)| {
        let center = body.middle();
        circles.push((
            key,
            Circle {
                center,
                radius: obstacle.radius,
            },
        ));
    });
    // By key, so which of two equally near obstacles is met first doesn't depend on row order.
    circles.sort_by_key(|c| c.0);
    animals.for_each(
        |(&me, &kind, body, drive, steering, wandering, path, velocity)| {
            let settings = kinds.get(kind);
            let car = &mut steering.0;
            let pos = body.middle();
            car.max_speed = drive.top_speed;
            if drive.stand {
                let mut budget = car.budget(dt);
                budget.add(match_velocity(car, Vec2::ZERO));
                velocity.0 = car.steer_with(budget.total(), dt, &settings.heading);
                return;
            }
            let near = settings
                .flock
                .nearest(&crowd.0, body.0.layer, me, pos, |key| {
                    showing.0.get(key).map(|s| s.boid)
                });
            let flocking = flock(pos, car, &near, &settings.flock);
            let mut budget = car.budget(dt);
            let around: Vec<Circle> = circles
                .iter()
                .filter(|(key, _)| *key != me)
                .map(|(_, circle)| *circle)
                .collect();
            if let Some(area) = &settings.contain {
                budget.add(contain(pos, car, area));
            }
            budget.add(avoid_obstacles(
                pos,
                car,
                body.0.size.x as f64 * 0.5,
                settings.avoid_seconds,
                &around,
                settings.swerve,
            ));
            budget.add(avoid_collisions(
                pos,
                car,
                &near,
                body.0.size.x as f64,
                settings.avoid_seconds,
                settings.swerve,
            ));
            budget.add(flocking.separation);
            if let Some(threat) = drive.flee_from {
                budget.add(flee(pos, car, threat));
            }
            match drive
                .follow
                .and_then(|lead| showing.0.get(lead).map(|s| s.boid))
            {
                Some(leader) => budget.add(follow_leader(pos, car, &leader, &settings.leader)),
                None => budget.add(flocking.together()),
            };
            if let Some(PathSteer(Steer::Move(desired))) = path {
                budget.add(match_velocity(car, *desired));
            }
            if drive.wander
                && let Some(state) = wandering
            {
                budget.add(wander(
                    &mut state.0,
                    car,
                    &settings.wander,
                    dice(me, step, seed.0),
                ));
            }
            if drive.hold_still {
                budget.add(match_velocity(car, Vec2::ZERO));
            }
            velocity.0 = car.steer_with(budget.total(), dt, &settings.heading);
        },
    );
}

/// For `Phase::PostPhysics`, after the moves and before `flip`: records what each animal shows
/// the others, its boid at its body's middle and whether it spreads alarm by sight
/// ([`engine_behavior::sense::AlarmSettings::spreads`]).
pub fn show(
    now: Res<StepNow>,
    kinds: Res<SenseKinds>,
    mut showing: ResMut<Showing>,
    mut animals: Query<(&Key, &Kind, &Body, &Steering, &Aware)>,
) {
    let step = now.0;
    animals.for_each(|(&key, &kind, body, steering, aware)| {
        let shown = Shown {
            boid: Boid::of(body.middle(), &steering.0),
            alarmed: kinds.get(kind).alarm.spreads(&aware.0, step),
        };
        showing.0.record(key, shown);
    });
}
