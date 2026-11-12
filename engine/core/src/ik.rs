//! Inverse kinematics (3c-A step 4; `DECISIONS.md`, track G "M6 rest": aim and two-bone first,
//! then FABRIK and CCD, with bend direction, mix and angle limits, on exactly rounded ops; design
//! `docs/design/g-animation-particles.md`, M6-Q21 to Q23).
//!
//! Constraints adjust a pose (the clip's, usually) in the order the game lists them, each against
//! the world pose as the constraints before it left it. Joint positions come from `+ − × ÷` and
//! `sqrt` only (two-bone by circle intersection); angles at the end through the engine's
//! [`math::atan2`], so each target reproduces itself on every platform. A constraint's `mix` (0 to
//! 1) blends its result into the pose, the short way round; 0 leaves the pose bit for bit.
//!
//! My details: bones are assumed to have uniform positive scale and no shear (a flip mirrors the
//! bend); the bend is in world terms; a forearm whose origin isn't on its upper bone's x axis is
//! allowed for.

use crate::math;
use crate::skeleton::{Pose, Skeleton};
use crate::transform::{Affine, Transform};

/// Which side of the line from shoulder to target the elbow goes: positive is the side the line's
/// direction turns to by a positive (clockwise on screen) quarter turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bend {
    Positive,
    Negative,
}

/// Points `bone`'s x axis at `target` (in the world the root maps into).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aim {
    pub bone: usize,
    pub target: (f64, f64),
    pub mix: f64,
}

/// Places the end of `lower` (a child of `upper`) at `target`, bending as `bend` says; out of
/// reach, the two point straight at it (Meat Grinder's `reachArm` rule).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TwoBone {
    pub upper: usize,
    pub lower: usize,
    pub target: (f64, f64),
    pub bend: Bend,
    pub mix: f64,
}

/// One constraint, run in the order given.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Constraint {
    Aim(Aim),
    TwoBone(TwoBone),
}

fn origin(m: &Affine) -> (f64, f64) {
    (m.m[4], m.m[5])
}

/// The world angle of a map's x axis.
fn angle_of(m: &Affine) -> f64 {
    math::atan2(m.m[1], m.m[0])
}

fn length(v: (f64, f64)) -> f64 {
    (v.0 * v.0 + v.1 * v.1).sqrt()
}

/// Turns `bone` so its x axis points at world angle `angle`, mixed into its local rotation by
/// `mix`, the short way round.
fn point(
    skeleton: &Skeleton,
    pose: &mut Pose,
    root: Affine,
    world: &[Affine],
    bone: usize,
    angle: f64,
    mix: f64,
) {
    let parent = skeleton.bones()[bone].parent.map_or(root, |p| world[p]);
    let old = pose.local[bone];
    let wanted = Transform {
        rotation: angle - angle_of(&parent),
        ..old
    };
    pose.local[bone] = Transform::lerp(&old, &wanted, mix);
}

/// Runs `constraints` on `pose` in order, its bones under `root`.
pub fn solve(skeleton: &Skeleton, pose: &mut Pose, root: Affine, constraints: &[Constraint]) {
    for c in constraints {
        match *c {
            Constraint::Aim(a) => {
                if a.mix <= 0.0 {
                    continue;
                }
                let world = skeleton.world(pose, root);
                let o = origin(&world[a.bone]);
                let angle = math::atan2(a.target.1 - o.1, a.target.0 - o.0);
                point(skeleton, pose, root, &world, a.bone, angle, a.mix);
            }
            Constraint::TwoBone(t) => {
                if t.mix <= 0.0 {
                    continue;
                }
                two_bone(skeleton, pose, root, &t);
            }
        }
    }
}

fn two_bone(skeleton: &Skeleton, pose: &mut Pose, root: Affine, t: &TwoBone) {
    let world = skeleton.world(pose, root);
    let o = origin(&world[t.upper]);
    let joint = origin(&world[t.lower]);
    // The upper bone's reach to the joint, and the angle from its x axis to the joint.
    let l1 = length((joint.0 - o.0, joint.1 - o.1));
    let offset = math::atan2(joint.1 - o.1, joint.0 - o.0) - angle_of(&world[t.upper]);
    let tip = skeleton.end(&world, t.lower);
    let l2 = length((tip.0 - joint.0, tip.1 - joint.1));
    let to = (t.target.0 - o.0, t.target.1 - o.1);
    let d = length(to);
    let u = if d > 0.0 {
        (to.0 / d, to.1 / d)
    } else {
        (1.0, 0.0)
    };
    // The elbow: on the line when out of reach (or folded past the shorter bone), else where the
    // two circles meet, on the bend's side.
    let elbow = if d >= l1 + l2 || d <= (l1 - l2).abs() || d == 0.0 {
        (o.0 + u.0 * l1, o.1 + u.1 * l1)
    } else {
        let a = (l1 * l1 - l2 * l2 + d * d) / (2.0 * d);
        let h = (l1 * l1 - a * a).max(0.0).sqrt();
        let side = match t.bend {
            Bend::Positive => 1.0,
            Bend::Negative => -1.0,
        };
        let perp = (-u.1, u.0);
        (
            o.0 + u.0 * a + side * h * perp.0,
            o.1 + u.1 * a + side * h * perp.1,
        )
    };
    let upper_angle = math::atan2(elbow.1 - o.1, elbow.0 - o.0) - offset;
    point(skeleton, pose, root, &world, t.upper, upper_angle, t.mix);
    // The lower bone from where its joint now is.
    let world = skeleton.world(pose, root);
    let joint = origin(&world[t.lower]);
    let lower_angle = math::atan2(t.target.1 - joint.1, t.target.0 - joint.0);
    point(skeleton, pose, root, &world, t.lower, lower_angle, t.mix);
}
