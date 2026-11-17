//! Trigger shapes (track B4a; `DECISIONS.md`, 2026-11-17, "Track B4a, trigger shapes"): boxes,
//! circles and convex polygons in whole world units, tested exactly (in i128) against actors'
//! boxes. A box is inside a shape only where they share area, as solids' boxes overlap: touching an
//! edge or a circle's rim doesn't count, and a box of no size counts only strictly inside.

use engine_core::vec::IVec2;

use crate::aabb::{Aabb, Span};

/// A circle: an integer centre and a radius of 0 or more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Circle {
    centre: IVec2,
    radius: i32,
}

impl Circle {
    /// An error if `radius` is negative.
    pub fn new(centre: IVec2, radius: i32) -> Result<Circle, String> {
        if radius < 0 {
            return Err(format!("a circle's radius can't be negative: {radius}"));
        }
        Ok(Circle { centre, radius })
    }

    pub fn centre(&self) -> IVec2 {
        self.centre
    }

    pub fn radius(&self) -> i32 {
        self.radius
    }
}

/// A convex polygon: its corners in either winding, checked when made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConvexPolygon {
    corners: Vec<IVec2>,
}

fn cross(a: (i128, i128), b: (i128, i128)) -> i128 {
    a.0 * b.1 - a.1 * b.0
}

fn edge(p: IVec2, q: IVec2) -> (i128, i128) {
    (q.x as i128 - p.x as i128, q.y as i128 - p.y as i128)
}

/// How many times the sign of `values` changes going round once, zeros skipped.
fn sign_changes(values: impl Iterator<Item = i128>) -> usize {
    let signs: Vec<i128> = values.filter(|v| *v != 0).map(i128::signum).collect();
    (0..signs.len())
        .filter(|&i| signs[i] != signs[(i + 1) % signs.len()])
        .count()
}

impl ConvexPolygon {
    /// The polygon through `corners`, clockwise or counter-clockwise. An error unless there are at
    /// least 3, not all in a line, every turn goes the same way (corners in a line along a side
    /// are allowed) and the outline goes round once (a star drawn in one stroke turns one way but
    /// goes round twice).
    pub fn new(corners: Vec<IVec2>) -> Result<ConvexPolygon, String> {
        let n = corners.len();
        if n < 3 {
            return Err(format!("a polygon needs at least 3 corners, not {n}"));
        }
        let edges: Vec<(i128, i128)> = (0..n)
            .map(|i| edge(corners[i], corners[(i + 1) % n]))
            .collect();
        let turns: Vec<i128> = (0..n)
            .map(|i| cross(edges[i], edges[(i + 1) % n]))
            .collect();
        let left = turns.iter().any(|t| *t > 0);
        let right = turns.iter().any(|t| *t < 0);
        if !left && !right {
            return Err(format!(
                "a polygon's corners are all in a line: {corners:?}"
            ));
        }
        if left && right {
            return Err(format!("a polygon must be convex: {corners:?}"));
        }
        let round_once = sign_changes(edges.iter().map(|e| e.0)) <= 2
            && sign_changes(edges.iter().map(|e| e.1)) <= 2;
        if !round_once {
            return Err(format!(
                "a polygon's outline must go round once: {corners:?}"
            ));
        }
        Ok(ConvexPolygon { corners })
    }

    pub fn corners(&self) -> &[IVec2] {
        &self.corners
    }
}

/// A trigger's area.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TriggerShape {
    Box(Aabb),
    Circle(Circle),
    Polygon(ConvexPolygon),
}

/// The box from `min` to `max` (i64), held to what an [`Aabb`] can hold.
fn clamped_box(min: (i64, i64), max: (i64, i64)) -> Aabb {
    let fit = |v: i64| v.clamp(i32::MIN as i64, i32::MAX as i64);
    let (x0, y0) = (fit(min.0), fit(min.1));
    let size = |lo: i64, hi: i64| fit(fit(hi) - lo).max(0) as i32;
    Aabb::new(
        IVec2::new(x0 as i32, y0 as i32),
        IVec2::new(size(x0, max.0), size(y0, max.1)),
    )
}

impl TriggerShape {
    /// Whether `aabb` shares area with the shape.
    pub fn overlaps(&self, aabb: &Aabb) -> bool {
        match self {
            TriggerShape::Box(b) => b.overlaps(aabb),
            TriggerShape::Circle(c) => {
                // The box's nearest point to the centre lies strictly inside the rim.
                let s = Span::of(aabb);
                let (cx, cy) = (c.centre.x as i64, c.centre.y as i64);
                let dx = (cx - cx.clamp(s.x0, s.x1)) as i128;
                let dy = (cy - cy.clamp(s.y0, s.y1)) as i128;
                let r = c.radius as i128;
                dx * dx + dy * dy < r * r
            }
            TriggerShape::Polygon(p) => {
                // Separating axes: the box's two and each side's normal. They share area unless
                // some axis's projections meet at most at a point.
                let s = Span::of(aabb);
                let box_corners = [(s.x0, s.y0), (s.x1, s.y0), (s.x1, s.y1), (s.x0, s.y1)];
                let n = p.corners.len();
                let normals = (0..n)
                    .map(|i| {
                        let (ex, ey) = edge(p.corners[i], p.corners[(i + 1) % n]);
                        (-ey, ex)
                    })
                    .filter(|&(x, y)| x != 0 || y != 0)
                    .chain([(1, 0), (0, 1)]);
                let span = |axis: (i128, i128), points: &mut dyn Iterator<Item = (i64, i64)>| {
                    let (mut lo, mut hi) = (i128::MAX, i128::MIN);
                    for (x, y) in points {
                        let d = axis.0 * x as i128 + axis.1 * y as i128;
                        (lo, hi) = (lo.min(d), hi.max(d));
                    }
                    (lo, hi)
                };
                normals.into_iter().all(|axis| {
                    let (a0, a1) = span(axis, &mut box_corners.into_iter());
                    let mut corners = p.corners.iter().map(|c| (c.x as i64, c.y as i64));
                    let (b0, b1) = span(axis, &mut corners);
                    a0 < b1 && b0 < a1
                })
            }
        }
    }

    /// The smallest box holding the shape (held to what an [`Aabb`] can hold).
    pub fn bounds(&self) -> Aabb {
        match self {
            TriggerShape::Box(b) => *b,
            TriggerShape::Circle(c) => {
                let (x, y, r) = (c.centre.x as i64, c.centre.y as i64, c.radius as i64);
                clamped_box((x - r, y - r), (x + r, y + r))
            }
            TriggerShape::Polygon(p) => {
                let xs = p.corners.iter().map(|c| c.x as i64);
                let ys = p.corners.iter().map(|c| c.y as i64);
                let (x0, x1) = (xs.clone().min().unwrap_or(0), xs.max().unwrap_or(0));
                let (y0, y1) = (ys.clone().min().unwrap_or(0), ys.max().unwrap_or(0));
                clamped_box((x0, y0), (x1, y1))
            }
        }
    }
}
