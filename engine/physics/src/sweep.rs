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

/// When a moving sphere first shares volume with `target`, as a fraction of the move in
/// `[0, 1]`: [`sweep_box`] for a mover that is a sphere of radius `radius` (`DECISIONS.md`,
/// 2026-11-12, "Track G, choices revisited in the M9, M3 and M13 demos", M9 item 6). The
/// arguments and the rules (touching doesn't count, a start inside gives `+0.0`, a first
/// shared volume exactly as the move ends is left to the next move) are `sweep_box`'s. A radius
/// of zero is `sweep_box`'s point, bit for bit.
///
/// The centre is tested against the box grown by the sphere, which is the box with its faces
/// pushed out by `radius` and its edges and corners rounded (their Minkowski sum). That shape is
/// the union of 23 simple pieces, each one open and convex, so each one meets the move's line in
/// one open span of time: the box pushed out along one axis (three of them), a cylinder round
/// each edge (twelve), and a ball round each corner (eight). Every point within `radius` of the
/// box lies in one of them, and every point in one of them is within `radius` of the box. The
/// first time the move is in any piece is the answer. Only additions, multiplications,
/// divisions and `sqrt` are used, which are correctly rounded on every target.
pub fn sweep_sphere(
    from: Vec3,
    to: Vec3,
    radius: f64,
    target: &Box3,
    target_motion: Vec3,
) -> Option<f64> {
    debug_assert!(
        radius >= 0.0,
        "a sphere needs a radius of zero or more: {radius}"
    );
    if radius == 0.0 {
        return sweep_box(from, to, Vec3::ZERO, target, target_motion);
    }
    // The grown shape lies inside the box grown as a cube: a cube that misses, misses.
    let cube = Vec3::new(radius, radius, radius);
    sweep_box(from, to, cube, target, target_motion)?;

    let p = [from.x, from.y, from.z];
    let relative = to - from - target_motion;
    let d = [relative.x, relative.y, relative.z];
    let lo = [target.min.x, target.min.y, target.min.z];
    let hi = [target.max.x, target.max.y, target.max.z];
    let mut first: Option<f64> = None;
    let mut offer = |span: Span| {
        if span.enter < span.exit && span.enter < 1.0 && span.exit > 0.0 {
            // A plain `else` keeps the answer +0.0 for every start inside.
            let t = if span.enter > 0.0 { span.enter } else { 0.0 };
            if first.is_none_or(|f| t < f) {
                first = Some(t);
            }
        }
    };
    // Each axis' own open span between the box's faces.
    let inside = |k: usize| Span::slab(p[k], d[k], lo[k], hi[k]);
    for k in 0..3 {
        // The box pushed out along axis k.
        let (i, j) = ((k + 1) % 3, (k + 2) % 3);
        let pushed = Span::slab(p[k], d[k], lo[k] - radius, hi[k] + radius);
        offer(pushed.and(inside(i)).and(inside(j)));
        // The four edges along axis k. A box reaching to infinity (a cast's outside of a map,
        // or a solid of every height) has no edges or corners out there.
        for ci in [lo[i], hi[i]].into_iter().filter(|c| c.is_finite()) {
            for cj in [lo[j], hi[j]].into_iter().filter(|c| c.is_finite()) {
                let round = Span::ball(&[p[i] - ci, p[j] - cj], &[d[i], d[j]], radius);
                offer(round.and(inside(k)));
            }
        }
    }
    // The eight corners.
    for cx in [lo[0], hi[0]].into_iter().filter(|c| c.is_finite()) {
        for cy in [lo[1], hi[1]].into_iter().filter(|c| c.is_finite()) {
            for cz in [lo[2], hi[2]].into_iter().filter(|c| c.is_finite()) {
                let m = [p[0] - cx, p[1] - cy, p[2] - cz];
                offer(Span::ball(&m, &d, radius));
            }
        }
    }
    first
}

/// The open span of times `(enter, exit)` during which a moving point is inside some open
/// shape; empty unless `enter < exit`.
#[derive(Clone, Copy)]
struct Span {
    enter: f64,
    exit: f64,
}

impl Span {
    const ALWAYS: Span = Span {
        enter: f64::NEG_INFINITY,
        exit: f64::INFINITY,
    };
    const NEVER: Span = Span {
        enter: f64::INFINITY,
        exit: f64::NEG_INFINITY,
    };

    /// While `p + t d` is strictly between `lo` and `hi`. An axis of no motion is tested on
    /// its own, as in [`sweep_box`], so no `0 * infinity` arises.
    fn slab(p: f64, d: f64, lo: f64, hi: f64) -> Span {
        if d == 0.0 {
            return if lo < p && p < hi {
                Span::ALWAYS
            } else {
                Span::NEVER
            };
        }
        let (a, b) = ((lo - p) / d, (hi - p) / d);
        if d > 0.0 {
            Span { enter: a, exit: b }
        } else {
            Span { enter: b, exit: a }
        }
    }

    /// While `|m + t d| < r`, in two or three dimensions: the roots of `a t^2 + 2 b t + c`,
    /// with `a = d.d`, `b = m.d` and `c = m.m - r^2`. A line that only touches the ball (no
    /// room between the roots) is never inside.
    fn ball(m: &[f64], d: &[f64], r: f64) -> Span {
        let (mut a, mut b, mut mm) = (0.0, 0.0, 0.0);
        for (&m, &d) in m.iter().zip(d) {
            a += d * d;
            b += m * d;
            mm += m * m;
        }
        let c = mm - r * r;
        if a == 0.0 {
            return if c < 0.0 { Span::ALWAYS } else { Span::NEVER };
        }
        let room = b * b - a * c;
        if room <= 0.0 {
            return Span::NEVER;
        }
        // The root that adds like signs comes from `a`, the other from `c` (both are exact
        // in real arithmetic; this pair keeps the small root from cancelling).
        let q = -(b + room.sqrt().copysign(b));
        let (t1, t2) = (q / a, c / q);
        Span {
            enter: t1.min(t2),
            exit: t1.max(t2),
        }
    }

    fn and(self, other: Span) -> Span {
        Span {
            enter: self.enter.max(other.enter),
            exit: self.exit.min(other.exit),
        }
    }
}
