//! Containment (\[P2\] in the design document: Craig Reynolds, "Steering Behaviors For Autonomous
//! Characters", <https://www.red3d.com/cwr/steer/gdc99/>): "motion which is restricted to remain
//! within a certain region". The paper's recipe: "first predict our character's future
//! position", and if it is inside the region no correction is needed; "otherwise we steer
//! towards the allowed region", for example by projecting "the future position to the obstacle
//! surface". Added for the animals' jitter (`DECISIONS.md`, 2026-11-15, "Track G, the animals'
//! jitter"), where nothing kept animals off the field's edge but its solid walls.

use engine_core::vec::Vec2;

use super::vehicle::Vehicle;

/// An area to stay inside: a simple polygon (its corners in order, either way round, not
/// crossing itself) and how far ahead, in seconds, the vehicle's place is predicted.
#[derive(Clone, Debug, PartialEq)]
pub struct Containment {
    pub corners: Vec<Vec2>,
    pub seconds: f64,
}

impl Containment {
    /// The rectangle with opposite corners `a` and `b` (in either order), its corners from the
    /// smallest x and y round toward larger x first.
    pub fn rectangle(a: Vec2, b: Vec2, seconds: f64) -> Self {
        let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
        let (y0, y1) = (a.y.min(b.y), a.y.max(b.y));
        Containment {
            corners: vec![
                Vec2::new(x0, y0),
                Vec2::new(x1, y0),
                Vec2::new(x1, y1),
                Vec2::new(x0, y1),
            ],
            seconds,
        }
    }
}

/// The point nearest `p` on the segment from `a` to `b`.
fn nearest_on_segment(p: Vec2, a: Vec2, b: Vec2) -> Vec2 {
    let ab = b - a;
    let length_squared = ab.length_squared();
    if length_squared <= 0.0 {
        return a;
    }
    let t = ((p - a).dot(ab) / length_squared).clamp(0.0, 1.0);
    a + ab * t
}

/// Whether `p` is strictly inside the polygon, by the crossing count of a ray toward +x.
fn inside(p: Vec2, corners: &[Vec2]) -> bool {
    let mut inside = false;
    let mut j = corners.len() - 1;
    for i in 0..corners.len() {
        let (a, b) = (corners[i], corners[j]);
        if (a.y > p.y) != (b.y > p.y) {
            let x = a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x);
            if p.x < x {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

/// Containment steering for a vehicle at `pos` (\[P2\]): its place `area.seconds` from now at
/// its present velocity is predicted, and if that is inside the area or on its edge there is
/// nothing to correct. Otherwise it steers by half the offset from that place to the nearest
/// point of the area's edge, over `area.seconds`: half the change of velocity that would bring
/// the predicted place back onto the edge. So only the part of the velocity that runs out of
/// the area is turned back, it eases as the vehicle closes on the edge, and it is nothing on
/// it. A vehicle already outside is steered back the same way. Zero for an area of fewer than
/// three corners, or a look-ahead that isn't above 0.
///
/// Why half: in the budget a lower behaviour pushing straight out gets what this one leaves,
/// so the whole correction, which cancels the outward velocity in one step, made the two flip
/// the velocity's sign every step; half of it settles without flipping. Like any behaviour in
/// the budget it asks, and a lower one may still push outward with what is left: against a
/// push straight out with all of a budget of `b` a step, it settles `b × seconds` past the
/// edge, where the two balance. A game keeps solid walls for a hard edge; this keeps its
/// animals from pressing into them.
pub fn contain(pos: Vec2, vehicle: &Vehicle, area: &Containment) -> Vec2 {
    let corners = &area.corners;
    if corners.len() < 3 || area.seconds.is_nan() || area.seconds <= 0.0 {
        return Vec2::ZERO;
    }
    let ahead = pos + vehicle.velocity * area.seconds;
    let mut nearest = corners[0];
    let mut best = f64::INFINITY;
    let mut j = corners.len() - 1;
    for i in 0..corners.len() {
        let q = nearest_on_segment(ahead, corners[j], corners[i]);
        let d = (q - ahead).length_squared();
        if d < best {
            best = d;
            nearest = q;
        }
        j = i;
    }
    if best == 0.0 || inside(ahead, corners) {
        return Vec2::ZERO;
    }
    (nearest - ahead) / area.seconds * 0.5
}
