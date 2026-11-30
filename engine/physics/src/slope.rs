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

    /// Its segments as ramps, solid all the way down: the full scan, the tests' reference for
    /// [`GroundLine::ramps_near`].
    #[cfg(test)]
    pub(crate) fn ramps(&self) -> impl Iterator<Item = (u32, Ramp)> + '_ {
        self.ramps_from(0)
    }

    fn ramp_of(a: IVec2, b: IVec2) -> Ramp {
        Ramp {
            x0: a.x as i64,
            x1: b.x as i64,
            ya2: 2 * a.y as i64,
            yb2: 2 * b.y as i64,
            bottom: crate::aabb::FAR,
        }
    }

    /// Its segments from `first` on, as ramps.
    fn ramps_from(&self, first: usize) -> impl Iterator<Item = (u32, Ramp)> + '_ {
        self.points[first.min(self.points.len() - 1)..]
            .windows(2)
            .enumerate()
            .map(move |(i, w)| ((first + i) as u32, Self::ramp_of(w[0], w[1])))
    }

    /// Its segments whose x range meets `x0` to `x1` (with a unit's slack), in order: found by
    /// a binary search of its points, which run left to right, so a long line costs a body only the
    /// few segments under it (track D, `DECISIONS.md`, 2026-11-30, "Track D, the checker's
    /// speed"). A segment outside the range can't meet a span or a sweep within it.
    pub(crate) fn ramps_near(&self, x0: i64, x1: i64) -> impl Iterator<Item = (u32, Ramp)> + '_ {
        let first = self
            .points
            .partition_point(|p| (p.x as i64) < x0 - 1)
            .saturating_sub(1);
        self.ramps_from(first)
            .take_while(move |(_, r)| r.x0 <= x1 + 1)
    }

    /// Segment `segment` as a ramp, if the line has it.
    pub(crate) fn ramp_at(&self, segment: usize) -> Option<Ramp> {
        let a = *self.points.get(segment)?;
        let b = *self.points.get(segment + 1)?;
        Some(Self::ramp_of(a, b))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aabb::Span;

    /// A long ground line like a room's floor traced every 8 units, with bumps.
    fn line() -> GroundLine {
        let points = (0..700)
            .map(|i| IVec2::new(i * 8 - 400, 900 - (i * 37) % 23))
            .collect();
        GroundLine::new(points, 1)
    }

    /// The track D speed-up (`DECISIONS.md`, 2026-11-30, "Track D, the checker's speed"): the
    /// segments `ramps_near` gives that a span meets, or a sweep of it hits, are exactly those
    /// the full scan finds, in the same order.
    #[test]
    fn segments_near_a_span_are_the_ones_the_full_scan_finds() {
        let g = line();
        for k in 0..400_i64 {
            let x0 = -600 + k * 17;
            let w = 20 + (k * 13) % 90;
            let y0 = 760 + (k * 7) % 150;
            let s = Span {
                x0,
                y0,
                x1: x0 + w,
                y1: y0 + 120,
            };
            let near: Vec<u32> = g
                .ramps_near(s.x0, s.x1)
                .filter(|(_, r)| r.overlaps(&s))
                .map(|(i, _)| i)
                .collect();
            let all: Vec<u32> = g
                .ramps()
                .filter(|(_, r)| r.overlaps(&s))
                .map(|(i, _)| i)
                .collect();
            assert_eq!(near, all, "span {k}");
            for (axis, n) in [(0, 40_i64), (1, 40)] {
                for sign in [-1, 1] {
                    let swept = s.union(&s.shifted(axis, sign * n));
                    let near: Vec<(u32, Option<i64>)> = g
                        .ramps_near(swept.x0, swept.x1)
                        .map(|(i, r)| (i, r.first_overlap(&s, axis, sign, n)))
                        .filter(|(_, o)| o.is_some())
                        .collect();
                    let all: Vec<(u32, Option<i64>)> = g
                        .ramps()
                        .map(|(i, r)| (i, r.first_overlap(&s, axis, sign, n)))
                        .filter(|(_, o)| o.is_some())
                        .collect();
                    assert_eq!(near, all, "sweep {k} axis {axis} sign {sign}");
                }
            }
            for i in [0_usize, 5, 698] {
                assert_eq!(g.ramp_at(i), g.ramps().nth(i).map(|(_, r)| r));
            }
            assert_eq!(g.ramp_at(699), None);
        }
    }
}
