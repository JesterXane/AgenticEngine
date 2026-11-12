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

/// A chain of bones for FABRIK or CCD (step 4b, 4c): `bones` from the root out, each a child of
/// the one before; its tip (the last bone's end) is drawn to `target`. A joint's `limits` entry
/// bounds its bone's rotation from its parent's x axis (min to max radians; none: free). It stops
/// within `tolerance` of the target or after `iterations` passes.
#[derive(Clone, Debug, PartialEq)]
pub struct Chain {
    pub bones: Vec<usize>,
    pub target: (f64, f64),
    pub mix: f64,
    pub tolerance: f64,
    pub iterations: u32,
    pub limits: Vec<Option<(f64, f64)>>,
}

/// One constraint, run in the order given.
#[derive(Clone, Debug, PartialEq)]
pub enum Constraint {
    Aim(Aim),
    TwoBone(TwoBone),
    Fabrik(Chain),
    Ccd(Chain),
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
        match c {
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
                two_bone(skeleton, pose, root, t);
            }
            Constraint::Fabrik(chain) => {
                if chain.mix <= 0.0 || chain.bones.is_empty() {
                    continue;
                }
                fabrik(skeleton, pose, root, chain);
            }
            Constraint::Ccd(chain) => {
                if chain.mix <= 0.0 || chain.bones.is_empty() {
                    continue;
                }
                ccd(skeleton, pose, root, chain);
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

fn sub(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    (a.0 - b.0, a.1 - b.1)
}

fn cross(a: (f64, f64), b: (f64, f64)) -> f64 {
    a.0 * b.1 - a.1 * b.0
}

fn dot(a: (f64, f64), b: (f64, f64)) -> f64 {
    a.0 * b.0 + a.1 * b.1
}

/// `v` turned by an angle with cosine `c` and sine `s` (positive turns x toward y).
fn turn(v: (f64, f64), (c, s): (f64, f64)) -> (f64, f64) {
    (v.0 * c - v.1 * s, v.0 * s + v.1 * c)
}

/// `v` (a unit direction) kept inside the arc from `low` turned positively to `high` (units,
/// `span` radians apart), else moved to the nearer end.
fn clamp_to_arc(v: (f64, f64), low: (f64, f64), high: (f64, f64), span: f64) -> (f64, f64) {
    if span >= std::f64::consts::TAU {
        return v;
    }
    let inside = if span <= std::f64::consts::PI {
        cross(low, v) >= 0.0 && cross(v, high) >= 0.0
    } else {
        !(cross(high, v) > 0.0 && cross(v, low) > 0.0)
    };
    if inside {
        v
    } else if dot(v, low) >= dot(v, high) {
        low
    } else {
        high
    }
}

/// A chain's joint positions (each bone's origin, then the tip), the segment lengths, and each
/// bone's angle from its x axis to its segment (its next joint, or its end), with each bone's limit
/// turned into the cosines and sines its arc's ends need from the segment before (the first
/// bone's from its parent's x axis).
/// A limit's arc: the cosine and sine of each end's turn from the reference direction, and its
/// span in radians.
type Arc = ((f64, f64), (f64, f64), f64);

struct Joints {
    points: Vec<(f64, f64)>,
    lengths: Vec<f64>,
    offsets: Vec<f64>,
    /// Per bone: (low turn, high turn, span) from the reference direction, or none.
    arcs: Vec<Option<Arc>>,
    /// The first bone's parent's x axis, a unit direction.
    base: (f64, f64),
}

fn joints(skeleton: &Skeleton, world: &[Affine], root: Affine, chain: &Chain) -> Joints {
    let n = chain.bones.len();
    let mut points: Vec<(f64, f64)> = chain.bones.iter().map(|&b| origin(&world[b])).collect();
    points.push(skeleton.end(world, chain.bones[n - 1]));
    let lengths: Vec<f64> = (0..n)
        .map(|i| length(sub(points[i + 1], points[i])))
        .collect();
    let offsets: Vec<f64> = (0..n)
        .map(|i| {
            let seg = sub(points[i + 1], points[i]);
            math::atan2(seg.1, seg.0) - angle_of(&world[chain.bones[i]])
        })
        .collect();
    let parent = skeleton.bones()[chain.bones[0]]
        .parent
        .map_or(root, |p| world[p]);
    let px = (parent.m[0], parent.m[1]);
    let base = {
        let l = length(px);
        if l > 0.0 {
            (px.0 / l, px.1 / l)
        } else {
            (1.0, 0.0)
        }
    };
    // A segment's direction is its bone's x axis turned by its offset; its bone's x axis is the
    // parent's turned by the rotation. So segment i lies at (the reference) + (offset i − the
    // reference's offset) + rotation, the reference being segment i − 1 (offset i − 1), or the
    // parent's x axis (offset 0) for the first.
    let arcs = (0..n)
        .map(|i| {
            let (min, max) = chain.limits.get(i).copied().flatten()?;
            let shift = offsets[i] - if i == 0 { 0.0 } else { offsets[i - 1] };
            let cs = |a: f64| (math::cos(a), math::sin(a));
            Some((cs(shift + min), cs(shift + max), max - min))
        })
        .collect();
    Joints {
        points,
        lengths,
        offsets,
        arcs,
        base,
    }
}

fn unit(v: (f64, f64)) -> (f64, f64) {
    let l = length(v);
    if l > 0.0 {
        (v.0 / l, v.1 / l)
    } else {
        (1.0, 0.0)
    }
}

/// The forward pass from the root: each joint placed its segment's length from the one before,
/// its direction kept inside its limit.
fn forward(j: &mut Joints, root: (f64, f64)) {
    j.points[0] = root;
    for i in 0..j.lengths.len() {
        let mut dir = unit(sub(j.points[i + 1], j.points[i]));
        if let Some((low, high, span)) = j.arcs[i] {
            let reference = if i == 0 {
                j.base
            } else {
                unit(sub(j.points[i], j.points[i - 1]))
            };
            dir = clamp_to_arc(dir, turn(reference, low), turn(reference, high), span);
        }
        j.points[i + 1] = (
            j.points[i].0 + dir.0 * j.lengths[i],
            j.points[i].1 + dir.1 * j.lengths[i],
        );
    }
}

/// Turns each bone of the chain, root first, so its segment points at its joint's place.
fn place(skeleton: &Skeleton, pose: &mut Pose, root: Affine, chain: &Chain, j: &Joints) {
    for (i, &bone) in chain.bones.iter().enumerate() {
        let world = skeleton.world(pose, root);
        let from = origin(&world[bone]);
        let to = j.points[i + 1];
        let angle = math::atan2(to.1 - from.1, to.0 - from.0) - j.offsets[i];
        point(skeleton, pose, root, &world, bone, angle, chain.mix);
    }
}

fn fabrik(skeleton: &Skeleton, pose: &mut Pose, root: Affine, chain: &Chain) {
    let world = skeleton.world(pose, root);
    let mut j = joints(skeleton, &world, root, chain);
    let n = j.lengths.len();
    let start = j.points[0];
    let target = chain.target;
    let total: f64 = j.lengths.iter().sum();
    if length(sub(target, start)) >= total {
        // Out of reach: the chain lies straight on the line to the target.
        let u = unit(sub(target, start));
        for i in 0..n {
            j.points[i + 1] = (
                j.points[i].0 + u.0 * j.lengths[i],
                j.points[i].1 + u.1 * j.lengths[i],
            );
        }
        forward(&mut j, start);
    } else {
        for _ in 0..chain.iterations {
            if length(sub(j.points[n], target)) <= chain.tolerance {
                break;
            }
            // Backward from the target.
            j.points[n] = target;
            for i in (0..n).rev() {
                let dir = unit(sub(j.points[i], j.points[i + 1]));
                j.points[i] = (
                    j.points[i + 1].0 + dir.0 * j.lengths[i],
                    j.points[i + 1].1 + dir.1 * j.lengths[i],
                );
            }
            forward(&mut j, start);
        }
    }
    place(skeleton, pose, root, chain, &j);
}

/// Turns the joints after `i` about joint `i` by the turn with cosine and sine `cs`.
fn turn_after(j: &mut Joints, i: usize, cs: (f64, f64)) {
    let pivot = j.points[i];
    for k in i + 1..j.points.len() {
        let v = turn(sub(j.points[k], pivot), cs);
        j.points[k] = (pivot.0 + v.0, pivot.1 + v.1);
    }
}

/// The turn taking unit direction `from` to unit direction `to`: its cosine and sine.
fn turn_between(from: (f64, f64), to: (f64, f64)) -> (f64, f64) {
    (dot(from, to), cross(from, to))
}

fn ccd(skeleton: &Skeleton, pose: &mut Pose, root: Affine, chain: &Chain) {
    let world = skeleton.world(pose, root);
    let mut j = joints(skeleton, &world, root, chain);
    let n = j.lengths.len();
    let target = chain.target;
    for _ in 0..chain.iterations {
        if length(sub(j.points[n], target)) <= chain.tolerance {
            break;
        }
        // From the last joint back to the root: turn the tip toward the target about each.
        for i in (0..n).rev() {
            let to_tip = sub(j.points[n], j.points[i]);
            let to_target = sub(target, j.points[i]);
            let (a, b) = (length(to_tip), length(to_target));
            if a > 0.0 && b > 0.0 {
                let cs = (
                    dot(to_tip, to_target) / (a * b),
                    cross(to_tip, to_target) / (a * b),
                );
                turn_after(&mut j, i, cs);
            }
            // Its limit, against the segment before it (or the parent's x axis).
            if let Some((low, high, span)) = j.arcs[i] {
                let reference = if i == 0 {
                    j.base
                } else {
                    unit(sub(j.points[i], j.points[i - 1]))
                };
                let dir = unit(sub(j.points[i + 1], j.points[i]));
                let kept = clamp_to_arc(dir, turn(reference, low), turn(reference, high), span);
                if kept != dir {
                    turn_after(&mut j, i, turn_between(dir, kept));
                }
            }
        }
    }
    place(skeleton, pose, root, chain, &j);
}

/// The pose a rig shows now, and its world transforms (what gameplay reads: a muzzle, a hand):
/// the playing clip's pose blended from `left` ([`crate::bone_clip::animate`]), then `constraints`
/// in order ([`solve`]), then the world pose under `root` (step 4d).
pub fn pose_now<F, E>(
    skeleton: &Skeleton,
    clips: &[crate::animation::Clip<F, E>],
    bone_clips: &[crate::bone_clip::BoneClip],
    player: &crate::animation::Player,
    left: &Pose,
    constraints: &[Constraint],
    root: Affine,
) -> (Pose, Vec<Affine>) {
    let mut pose = crate::bone_clip::animate(skeleton, clips, bone_clips, player, left);
    solve(skeleton, &mut pose, root, constraints);
    let world = skeleton.world(&pose, root);
    (pose, world)
}
