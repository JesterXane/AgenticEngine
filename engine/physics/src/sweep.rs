//! A straight move against a box (track G, M9 step 2; `DECISIONS.md`, "Track G wave 2: M2, M5,
//! M6 rest, M7, M9 and M13": box projectiles; relative motion for moving targets).
//!
//! The mover is a box given by its centre and half size; the target is a [`Box3`]. Growing the
//! target by the mover's half size turns the question into a point against a bigger box, and
//! taking the target's own motion off the mover's turns a moving target into a still one. What
//! is left is a segment against a box, answered slab by slab. An axis the segment doesn't move
//! along is tested on its own, so no `0 * infinity` arises.
//!
//! Sources, as read for the design document (`docs/design/g-projectiles-perception.md`, [P8]
//! and [P9]; not reopened for this step): the slab method and its `0 * infinity` case, Tavian
//! Barnes, "Fast, Branchless Ray/Bounding Box Intersections",
//! <https://tavianator.com/2011/ray_box.html>; growing the still box by the moving one, noonat,
//! "intersect", <https://noonat.github.io/intersect/>.

use engine_core::vec::Vec3;

/// An axis-aligned box in f64, from its smallest corner `min` to its largest `max`. As with
/// M8's [`crate::Aabb`], two boxes overlap only when they share volume: touching doesn't count,
/// and a box with no thickness on some axis can still be hit by a mover that has some.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Box3 {
    pub min: Vec3,
    pub max: Vec3,
}

impl Box3 {
    /// Panics unless `min <= max` on every axis (so a NaN is refused too).
    pub fn new(min: Vec3, max: Vec3) -> Self {
        assert!(
            min.x <= max.x && min.y <= max.y && min.z <= max.z,
            "a Box3 needs min <= max on every axis: {min:?} to {max:?}"
        );
        Box3 { min, max }
    }
}

/// When a moving box first shares volume with `target`, as a fraction of the move in `[0, 1]`.
///
/// - The mover's centre goes from `from` to `to` in a straight line; `half` is its half size on
///   each axis (zero for a point).
/// - `target` is where the target is when the move starts, and `target_motion` how far it
///   travels, also in a straight line, by the time the move ends.
///
/// The answer is 0 when they share volume from the start. There is none when they only touch,
/// or when the first shared volume would come exactly as the move ends.
pub fn sweep_box(
    from: Vec3,
    to: Vec3,
    half: Vec3,
    target: &Box3,
    target_motion: Vec3,
) -> Option<f64> {
    let relative = to - from - target_motion;
    let lo = target.min - half;
    let hi = target.max + half;
    let axes = [
        (from.x, relative.x, lo.x, hi.x),
        (from.y, relative.y, lo.y, hi.y),
        (from.z, relative.z, lo.z, hi.z),
    ];
    // The mover's centre is strictly inside the grown box for times in the open span
    // (enter, exit).
    let mut enter = f64::NEG_INFINITY;
    let mut exit = f64::INFINITY;
    for (p, d, lo, hi) in axes {
        if d == 0.0 {
            if !(lo < p && p < hi) {
                return None;
            }
            continue;
        }
        let (a, b) = ((lo - p) / d, (hi - p) / d);
        let (first, last) = if d > 0.0 { (a, b) } else { (b, a) };
        if first > enter {
            enter = first;
        }
        if last < exit {
            exit = last;
        }
    }
    if enter < exit && enter < 1.0 && exit > 0.0 {
        // A plain `else` keeps the answer +0.0 for every start inside or on a face.
        Some(if enter > 0.0 { enter } else { 0.0 })
    } else {
        None
    }
}
