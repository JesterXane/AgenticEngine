//! Secondary motion (`DECISIONS.md`, 2026-11-15, "the wanderer rebuilt as a rigged body with
//! simulated clothing"): springy bone chains that follow a pose with inertia, for cloth panels,
//! hoods, capes, hair, tails and anything hanging (a lantern on its handle).
//!
//! A [`Chain`] is a run of bones, each a child of the one before, and a tip in the last bone's
//! frame. It keeps a point in the world for each joint after the first (each later bone's origin,
//! then the tip) and steps them by Verlet integration: their own motion carried on (less
//! `damping`), gravity and wind, and a pull toward where the animation puts them (`stiffness`).
//! Then, `iterations` times, each segment is set back to its animated length out from the chain's
//! root (pinned where the animation has it), and each point pushed out of the [`Collider`]s
//! (circles on bones: the body the cloth hangs over). Last, each bone is turned so it points at
//! the next point, worked in its parent's frame (so a mirrored rig is simulated the same), within
//! `limit` of its animated rotation.
//!
//! Run a chain after the clip (and any IK) has posed the rig, once a fixed step, with the rig's
//! root map; [`Chain::reset`] (or the first step) starts it at rest on the pose, for a cut.

use crate::math::{atan2, sqrt};
use crate::skeleton::{Pose, Skeleton};
use crate::transform::Affine;
use std::f64::consts::{PI, TAU};

/// How a chain moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// The share of the way to its animated place each point is pulled a step (0: none, hangs
    /// free; 1: follows the animation exactly).
    pub stiffness: f64,
    /// The share of its own motion each point loses a step (0: none; 1: all).
    pub damping: f64,
    /// Acceleration on every point, world units a second squared (down is positive y).
    pub gravity: (f64, f64),
    /// How much of the wind's acceleration reaches the points (0 for none).
    pub wind: f64,
    /// Constraint passes a step (at least 1).
    pub iterations: u32,
    /// How far each bone may turn from its animated rotation (radians), or none for no limit.
    pub limit: Option<f64>,
}

impl Default for Settings {
    /// Cloth: a light pull toward the pose, some damping, gravity at 2000 a second squared, the
    /// wind at full, four passes, bones within a right angle of their pose.
    fn default() -> Self {
        Settings {
            stiffness: 0.08,
            damping: 0.12,
            gravity: (0.0, 2000.0),
            wind: 1.0,
            iterations: 4,
            limit: Some(PI * 0.5),
        }
    }
}

/// A circle on a bone that a chain's points are kept out of: its centre in the bone's frame and
/// its radius in the bone's units (scaled with it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Collider {
    pub bone: usize,
    pub center: (f64, f64),
    pub radius: f64,
}

/// A springy chain of bones, with its simulated points.
#[derive(Clone, Debug, PartialEq)]
pub struct Chain {
    bones: Vec<usize>,
    tip: (f64, f64),
    settings: Settings,
    colliders: Vec<Collider>,
    /// The joints after the first (each later bone's origin, then the tip), now and a step ago;
    /// empty until the first step.
    points: Vec<(f64, f64)>,
    previous: Vec<(f64, f64)>,
}

fn sub(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    (a.0 - b.0, a.1 - b.1)
}

fn length(v: (f64, f64)) -> f64 {
    sqrt(v.0 * v.0 + v.1 * v.1)
}

/// `m`'s inverse, if it has one.
fn inverse(m: Affine) -> Option<Affine> {
    let [a, b, c, d, e, f] = m.m;
    let det = a * d - b * c;
    if det.abs() < 1e-12 || !det.is_finite() {
        return None;
    }
    let (ia, ib, ic, id) = (d / det, -b / det, -c / det, a / det);
    Some(Affine {
        m: [ia, ib, ic, id, -(ia * e + ic * f), -(ib * e + id * f)],
    })
}

/// The scale `m` gives lengths (the square root of its determinant's size).
fn scale_of(m: Affine) -> f64 {
    let [a, b, c, d, _, _] = m.m;
    sqrt((a * d - b * c).abs())
}

/// An angle brought into −π to π.
fn wrap(angle: f64) -> f64 {
    (angle + PI).rem_euclid(TAU) - PI
}

impl Chain {
    /// A chain over `bones` (each a child of the one before) ending at `tip` in the last bone's
    /// frame. Refused: no bones, a bone `skeleton` hasn't, or a bone that isn't its predecessor's
    /// child.
    pub fn new(
        skeleton: &Skeleton,
        bones: Vec<usize>,
        tip: (f64, f64),
        settings: Settings,
    ) -> Result<Chain, String> {
        if bones.is_empty() {
            return Err("a chain needs a bone".into());
        }
        let all = skeleton.bones();
        for (i, &bone) in bones.iter().enumerate() {
            if bone >= all.len() {
                return Err(format!("the skeleton has no bone {bone}"));
            }
            if i > 0 && all[bone].parent != Some(bones[i - 1]) {
                return Err(format!(
                    "bone {bone} isn't a child of bone {}, the one before it in the chain",
                    bones[i - 1]
                ));
            }
        }
        if !(0.0..=1.0).contains(&settings.stiffness) || !(0.0..=1.0).contains(&settings.damping) {
            return Err("a chain's stiffness and damping are 0 to 1".into());
        }
        Ok(Chain {
            bones,
            tip,
            settings,
            colliders: Vec::new(),
            points: Vec::new(),
            previous: Vec::new(),
        })
    }

    /// This chain kept out of `colliders`.
    pub fn with_colliders(mut self, colliders: Vec<Collider>) -> Chain {
        self.colliders = colliders;
        self
    }

    /// The bones it moves, root first.
    pub fn bones(&self) -> &[usize] {
        &self.bones
    }

    /// Its simulated joints (each later bone's origin, then the tip), world units; empty before
    /// the first step.
    pub fn points(&self) -> &[(f64, f64)] {
        &self.points
    }

    /// Starts it again at rest on the next step's pose (for a cut: a teleport, a restart).
    pub fn reset(&mut self) {
        self.points.clear();
        self.previous.clear();
    }

    /// Where the animation puts its joints: its root's origin, each later bone's origin, the tip.
    fn animated(&self, world: &[Affine]) -> Vec<(f64, f64)> {
        let mut at: Vec<(f64, f64)> = self
            .bones
            .iter()
            .map(|&b| world[b].apply((0.0, 0.0)))
            .collect();
        let last = *self.bones.last().expect("a chain has a bone");
        at.push(world[last].apply(self.tip));
        at
    }

    /// One step of `dt` seconds: the chain's points moved under `wind` (an acceleration, world
    /// units a second squared), then its bones in `pose` turned to follow them. `root` maps the
    /// skeleton into the world.
    pub fn step(
        &mut self,
        skeleton: &Skeleton,
        pose: &mut Pose,
        root: Affine,
        dt: f64,
        wind: (f64, f64),
    ) {
        let world = skeleton.world(pose, root);
        let target = self.animated(&world);
        let lengths: Vec<f64> = target.windows(2).map(|w| length(sub(w[1], w[0]))).collect();
        if self.points.len() != target.len() - 1 {
            self.points = target[1..].to_vec();
            self.previous = self.points.clone();
        }
        let s = self.settings;
        let push = (
            (s.gravity.0 + wind.0 * s.wind) * dt * dt,
            (s.gravity.1 + wind.1 * s.wind) * dt * dt,
        );
        for (i, (p, q)) in self.points.iter_mut().zip(&mut self.previous).enumerate() {
            let carried = (
                (p.0 - q.0) * (1.0 - s.damping),
                (p.1 - q.1) * (1.0 - s.damping),
            );
            *q = *p;
            let goal = target[i + 1];
            let moved = (p.0 + carried.0 + push.0, p.1 + carried.1 + push.1);
            *p = (
                moved.0 + (goal.0 - moved.0) * s.stiffness,
                moved.1 + (goal.1 - moved.1) * s.stiffness,
            );
        }
        let colliders: Vec<((f64, f64), f64)> = self
            .colliders
            .iter()
            .map(|c| {
                let m = world[c.bone];
                (m.apply(c.center), c.radius * scale_of(m))
            })
            .collect();
        for _ in 0..s.iterations.max(1) {
            let mut from = target[0];
            for (i, p) in self.points.iter_mut().enumerate() {
                for &(center, radius) in &colliders {
                    let away = sub(*p, center);
                    let d = length(away);
                    if d < radius && d > 1e-9 {
                        *p = (
                            center.0 + away.0 / d * radius,
                            center.1 + away.1 / d * radius,
                        );
                    }
                }
                let along = sub(*p, from);
                let d = length(along);
                let want = lengths[i];
                *p = if d > 1e-9 {
                    (from.0 + along.0 / d * want, from.1 + along.1 / d * want)
                } else {
                    target[i + 1]
                };
                from = *p;
            }
        }
        self.write_back(skeleton, pose, root);
    }

    /// Turns each bone so it points at its next simulated joint, root first, within the limit.
    fn write_back(&self, skeleton: &Skeleton, pose: &mut Pose, root: Affine) {
        let all = skeleton.bones();
        for (k, &bone) in self.bones.iter().enumerate() {
            let world = skeleton.world(pose, root);
            let parent = all[bone].parent.map_or(root, |p| world[p]);
            let Some(into_parent) = inverse(parent) else {
                continue;
            };
            let local = pose.local[bone];
            // The bone's rest direction in its own frame: toward the next bone's origin, or the tip.
            let rest = match self.bones.get(k + 1) {
                Some(&next) => pose.local[next].translation,
                None => self.tip,
            };
            if length(rest) < 1e-9 {
                continue;
            }
            let origin = local.translation;
            let to = into_parent.apply(self.points[k]);
            let want = sub(to, origin);
            if length(want) < 1e-9 {
                continue;
            }
            // The bone's own scale can mirror its rest direction.
            let rest = (
                rest.0 * local.scale.0.signum(),
                rest.1 * local.scale.1.signum(),
            );
            let mut rotation = atan2(want.1, want.0) - atan2(rest.1, rest.0);
            let turn = wrap(rotation - local.rotation);
            rotation = match self.settings.limit {
                Some(limit) => local.rotation + turn.clamp(-limit, limit),
                None => local.rotation + turn,
            };
            pose.local[bone].rotation = rotation;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skeleton::Bone;
    use crate::transform::Transform;

    /// A rope of three bones hanging from a root, each 10 down from the last, its tip 10 below.
    fn rope() -> Skeleton {
        Skeleton::new(vec![
            Bone::new("root", None, Transform::IDENTITY, 0.0),
            Bone::new("a", Some(0), Transform::at(0.0, 0.0), 0.0),
            Bone::new("b", Some(1), Transform::at(0.0, 10.0), 0.0),
            Bone::new("c", Some(2), Transform::at(0.0, 10.0), 0.0),
        ])
        .unwrap()
    }

    fn chain(settings: Settings) -> Chain {
        Chain::new(&rope(), vec![1, 2, 3], (0.0, 10.0), settings).unwrap()
    }

    #[test]
    fn a_chain_is_refused_unless_its_bones_run_parent_to_child() {
        let skeleton = rope();
        assert!(Chain::new(&skeleton, vec![], (0.0, 1.0), Settings::default()).is_err());
        assert!(Chain::new(&skeleton, vec![1, 3], (0.0, 1.0), Settings::default()).is_err());
        assert!(Chain::new(&skeleton, vec![1, 9], (0.0, 1.0), Settings::default()).is_err());
        assert!(Chain::new(&skeleton, vec![1, 2, 3], (0.0, 1.0), Settings::default()).is_ok());
    }

    #[test]
    fn at_rest_hanging_down_it_stays_put() {
        let skeleton = rope();
        let mut c = chain(Settings::default());
        let mut pose = skeleton.setup_pose();
        for _ in 0..120 {
            c.step(
                &skeleton,
                &mut pose,
                Affine::IDENTITY,
                1.0 / 60.0,
                (0.0, 0.0),
            );
        }
        let tip = *c.points().last().unwrap();
        assert!(
            (tip.0).abs() < 1e-6 && (tip.1 - 30.0).abs() < 1e-6,
            "{tip:?}"
        );
        for bone in [1, 2, 3] {
            assert!(pose.local[bone].rotation.abs() < 1e-6);
        }
    }

    #[test]
    fn moving_the_root_sideways_makes_it_trail_then_settle() {
        let skeleton = rope();
        let mut c = chain(Settings {
            gravity: (0.0, 2000.0),
            ..Settings::default()
        });
        let mut pose = skeleton.setup_pose();
        let dt = 1.0 / 60.0;
        c.step(&skeleton, &mut pose, Affine::IDENTITY, dt, (0.0, 0.0));
        // The root moves right at 600 a second for a third of a second.
        let mut x = 0.0;
        let mut trailed = false;
        for _ in 0..20 {
            x += 600.0 * dt;
            let root = Transform::at(x, 0.0).matrix();
            c.step(&skeleton, &mut pose, root, dt, (0.0, 0.0));
            trailed |= c.points().last().unwrap().0 < x - 3.0;
        }
        assert!(trailed, "the tip lags behind the moving root");
        // Then it stops, and the chain swings back down under it.
        let root = Transform::at(x, 0.0).matrix();
        for _ in 0..600 {
            c.step(&skeleton, &mut pose, root, dt, (0.0, 0.0));
        }
        let tip = *c.points().last().unwrap();
        assert!(
            (tip.0 - x).abs() < 0.5 && (tip.1 - 30.0).abs() < 0.5,
            "{tip:?}"
        );
    }

    #[test]
    fn its_segments_keep_their_lengths() {
        let skeleton = rope();
        let mut c = chain(Settings {
            stiffness: 0.0,
            ..Settings::default()
        });
        let mut pose = skeleton.setup_pose();
        for i in 0..90 {
            let root = Transform::at(f64::from(i) * 7.0, 0.0).matrix();
            c.step(&skeleton, &mut pose, root, 1.0 / 60.0, (900.0, 0.0));
            let root_at = root.apply((0.0, 0.0));
            let mut from = root_at;
            for &p in c.points() {
                assert!((length(sub(p, from)) - 10.0).abs() < 1e-6);
                from = p;
            }
        }
    }

    #[test]
    fn wind_blows_it_aside_and_a_collider_keeps_it_out() {
        let skeleton = rope();
        let mut free = chain(Settings {
            limit: None,
            ..Settings::default()
        });
        let mut pose = skeleton.setup_pose();
        for _ in 0..300 {
            free.step(
                &skeleton,
                &mut pose,
                Affine::IDENTITY,
                1.0 / 60.0,
                (3000.0, 0.0),
            );
        }
        assert!(free.points().last().unwrap().0 > 5.0, "blown right");

        // A circle of 12 round a point 20 below and 8 to the right of the root: the blown rope
        // keeps out of it.
        let mut kept = chain(Settings {
            limit: None,
            ..Settings::default()
        })
        .with_colliders(vec![Collider {
            bone: 0,
            center: (8.0, 20.0),
            radius: 12.0,
        }]);
        let mut pose = skeleton.setup_pose();
        for _ in 0..300 {
            kept.step(
                &skeleton,
                &mut pose,
                Affine::IDENTITY,
                1.0 / 60.0,
                (3000.0, 0.0),
            );
        }
        for &p in kept.points() {
            assert!(
                length(sub(p, (8.0, 20.0))) >= 12.0 - 1e-3,
                "{p:?} is outside the circle"
            );
        }
    }

    #[test]
    fn a_mirrored_rig_swings_the_same_way_in_the_world() {
        let skeleton = rope();
        let dt = 1.0 / 60.0;
        let run = |flip: f64| {
            let mut c = chain(Settings::default());
            let mut pose = skeleton.setup_pose();
            let mut root = Transform::at(0.0, 0.0);
            root.scale = (flip, 1.0);
            c.step(&skeleton, &mut pose, root.matrix(), dt, (0.0, 0.0));
            for i in 1..=20 {
                root.translation.0 = f64::from(i) * 10.0;
                c.step(&skeleton, &mut pose, root.matrix(), dt, (0.0, 0.0));
            }
            *c.points().last().unwrap()
        };
        let (plain, mirrored) = (run(1.0), run(-1.0));
        assert!((plain.0 - mirrored.0).abs() < 1e-6 && (plain.1 - mirrored.1).abs() < 1e-6);
    }

    #[test]
    fn a_turn_is_held_within_the_limit() {
        let skeleton = rope();
        let mut c = chain(Settings {
            limit: Some(0.2),
            stiffness: 0.0,
            ..Settings::default()
        });
        let mut pose = skeleton.setup_pose();
        for _ in 0..200 {
            c.step(
                &skeleton,
                &mut pose,
                Affine::IDENTITY,
                1.0 / 60.0,
                (40000.0, 0.0),
            );
        }
        for bone in [1, 2, 3] {
            assert!(pose.local[bone].rotation.abs() <= 0.2 + 1e-9);
        }
    }

    #[test]
    fn a_reset_starts_it_at_rest_on_the_pose() {
        let skeleton = rope();
        let mut c = chain(Settings::default());
        let mut pose = skeleton.setup_pose();
        for i in 0..30 {
            let root = Transform::at(f64::from(i) * 15.0, 0.0).matrix();
            c.step(&skeleton, &mut pose, root, 1.0 / 60.0, (0.0, 0.0));
        }
        c.reset();
        let mut pose = skeleton.setup_pose();
        let root = Transform::at(1000.0, 0.0).matrix();
        c.step(&skeleton, &mut pose, root, 1.0 / 60.0, (0.0, 0.0));
        let tip = *c.points().last().unwrap();
        assert!(
            (tip.0 - 1000.0).abs() < 1e-6 && (tip.1 - 30.0).abs() < 1.0,
            "{tip:?}"
        );
    }
}
