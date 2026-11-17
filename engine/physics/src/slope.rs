//! Slopes (track G, M8; `DECISIONS.md`, 2026-11-16 and 2026-11-17, "Track G, M8: slopes"): ground
//! lines, solid below a line of points, and slope tiles in the tile map. y grows downward, so
//! "below" is larger y and a slope that rises toward +x has its top's y falling.
//!
//! - A **ground line** is solid everywhere under it, between its first and last x: a floor from
//!   above and a wall from the sides, with no sloped ceilings.
//! - A **slope tile** fills its tile below a slope across it: 45° rising or falling, or one half of
//!   a 1-in-2 slope (26.6°, two tiles to rise one), so slope tiles meet the grid exactly.
//! - Up to **30°** is walkable ([`walkable`]): [`crate::Actor::walk_x`] climbs and descends it at
//!   the same horizontal speed. Steeper is not walked up; standing on it, [`crate::Actor::ground`]
//!   gives its downhill direction and the game slides the actor down it, which can jump off.
//!
//! Every test is exact: a slope's top is a line between whole-unit (or, for a 1-in-2 tile's
//! middle, half-unit) points, compared by cross-multiplying in i64.

use engine_core::vec::IVec2;

use crate::aabb::Span;

/// A solid below a line of points, between the first and last point's x.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroundLine {
    points: Vec<IVec2>,
    /// The layers the line is on.
    pub layer: u32,
}

impl GroundLine {
    /// A line through `points`, left to right. Panics unless there are at least two and each x is
    /// greater than the one before.
    pub fn new(points: Vec<IVec2>, layer: u32) -> Self {
        assert!(points.len() >= 2, "a ground line needs at least two points");
        assert!(
            points.windows(2).all(|w| w[0].x < w[1].x),
            "a ground line's points must go left to right, each x greater than the last"
        );
        GroundLine { points, layer }
    }

    pub fn points(&self) -> &[IVec2] {
        &self.points
    }

    /// Its segments as ramps, solid all the way down.
    pub(crate) fn ramps(&self) -> impl Iterator<Item = (u32, Ramp)> + '_ {
        self.points.windows(2).enumerate().map(|(i, w)| {
            (
                i as u32,
                Ramp {
                    x0: w[0].x as i64,
                    x1: w[1].x as i64,
                    ya2: 2 * w[0].y as i64,
                    yb2: 2 * w[1].y as i64,
                    bottom: crate::aabb::FAR,
                },
            )
        })
    }
}

/// A slope tile's shape. "Rise" climbs toward +x (its top's y falls); "fall" descends toward +x.
/// The 1-in-2 slope takes two tiles: its low half then its high half when rising.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SlopeTile {
    /// 45°: from the tile's bottom left corner to its top right.
    Rise45,
    /// 45°: from the top left corner to the bottom right.
    Fall45,
    /// 1 in 2, its lower tile: from the bottom left to the right side's middle.
    Rise2Low,
    /// 1 in 2, its upper tile: from the left side's middle to the top right.
    Rise2High,
    /// 1 in 2 falling, its upper tile: from the top left to the right side's middle.
    Fall2High,
    /// 1 in 2 falling, its lower tile: from the left side's middle to the bottom right.
    Fall2Low,
}

impl SlopeTile {
    /// The top's y at the tile's left and right sides, in half units from the tile's top (0) to
    /// its bottom (2 × the tile's height).
    fn ends2(self, h: i64) -> (i64, i64) {
        match self {
            SlopeTile::Rise45 => (2 * h, 0),
            SlopeTile::Fall45 => (0, 2 * h),
            SlopeTile::Rise2Low => (2 * h, h),
            SlopeTile::Rise2High => (h, 0),
            SlopeTile::Fall2High => (0, h),
            SlopeTile::Fall2Low => (h, 2 * h),
        }
    }

    /// The ramp it makes in the tile `tile` (the tile's span).
    pub(crate) fn ramp(self, tile: &Span) -> Ramp {
        let (a, b) = self.ends2(tile.y1 - tile.y0);
        Ramp {
            x0: tile.x0,
            x1: tile.x1,
            ya2: 2 * tile.y0 + a,
            yb2: 2 * tile.y0 + b,
            bottom: tile.y1,
        }
    }
}

/// The region `x0 <= x < x1`, below a straight top from `(x0, ya2 / 2)` to `(x1, yb2 / 2)`, and
/// above `bottom`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Ramp {
    pub x0: i64,
    pub x1: i64,
    pub ya2: i64,
    pub yb2: i64,
    pub bottom: i64,
}

impl Ramp {
    /// Twice the top's y at `x`, times the ramp's width.
    fn top2w(&self, x: i64) -> i128 {
        self.ya2 as i128 * (self.x1 - x) as i128 + self.yb2 as i128 * (x - self.x0) as i128
    }

    /// Whether the box `s` shares area with the ramp.
    pub fn overlaps(&self, s: &Span) -> bool {
        let (a, b) = (s.x0.max(self.x0), s.x1.min(self.x1));
        if a >= b || s.y0 >= self.bottom {
            return false;
        }
        // Over the open run (a, b) the top's least y is at one end, so some point of the run has
        // its top above the box's bottom edge exactly when that end's does.
        let w = (self.x1 - self.x0) as i128;
        self.top2w(a).min(self.top2w(b)) < 2 * s.y1 as i128 * w
    }

    /// Its bounding span.
    pub fn span(&self) -> Span {
        Span {
            x0: self.x0,
            y0: self.ya2.min(self.yb2).div_euclid(2),
            x1: self.x1,
            y1: self.bottom,
        }
    }

    /// Its top's direction, left to right, in half units (x doubled to match).
    pub fn direction(&self) -> IVec2 {
        let dx = 2 * (self.x1 - self.x0);
        let dy = self.yb2 - self.ya2;
        let g = gcd(dx, dy.abs()).max(1);
        IVec2::new((dx / g) as i32, (dy / g) as i32)
    }

    /// The first `k` in `1..=n` at which `s`, moved `k * sign` along `axis`, overlaps it.
    pub fn first_overlap(&self, s: &Span, axis: usize, sign: i64, n: i64) -> Option<i64> {
        let swept = s.union(&s.shifted(axis, sign * n));
        if !swept.overlaps(&self.span()) {
            return None;
        }
        (1..=n).find(|&k| self.overlaps(&s.shifted(axis, sign * k)))
    }
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Whether a slope in direction `dir` (any length, either way) can be walked: at most 30°, so
/// `3 dy² <= dx²` (tan² 30° is 1/3), exactly.
pub fn walkable(dir: IVec2) -> bool {
    let (dx, dy) = (dir.x as i64, dir.y as i64);
    3 * dy * dy <= dx * dx
}
