//! Casts against the static solids (track G, M9 step 3; `DECISIONS.md`, "Track G wave 2: M2,
//! M5, M6 rest, M7, M9 and M13": solids gain an optional height span and a segment cast).
//!
//! A cast asks which solid a straight move meets first. Shots, sight rays and aiming all use
//! it, each with its own layer mask, so one set of solids says what blocks walking, what blocks
//! shots and what blocks sight.
//!
//! The broadphase walks the grids along the move instead of testing every solid, the idea of
//! Amanatides and Woo's voxel traversal ("A Fast Voxel Traversal Algorithm for Ray Tracing",
//! Eurographics 1987; the design document, [P11], saw it only through a search summary, and I
//! did not open it either). The walk here is my own and is not their stepping scheme: it goes
//! line by line of cells along the move's longer axis and takes every cell the mover could
//! touch in that line, with a little slack, so rounding can add a cell but never lose one.
//! Every candidate then gets the exact test ([`sweep_box`]), so the walk changes speed only.

use engine_core::vec::{Vec2, Vec3};

use crate::aabb::Span;
use crate::solids::{HeightSpan, SolidId, SolidRef, Solids};
use crate::sweep::{Box3, sweep_box, sweep_sphere};

/// What a cast met first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CastHit {
    /// The solid met; when several are met at the same time, the smallest (see [`SolidRef`]).
    pub solid: SolidRef,
    /// Where along the move, as a fraction in `[0, 1]`. Zero when the move starts inside it.
    pub t: f64,
}

impl Solids {
    /// The first solid on a layer in `mask` that a point meets going straight from `from` to
    /// `to`. In both, x and y are the plane's axes and z is height.
    ///
    /// Touching doesn't count, as everywhere in M8. A solid's height span is `[z0, z1)`: a
    /// point moving level at exactly `z0` is inside it, and at exactly `z1` it is above it.
    pub fn cast(&self, from: Vec3, to: Vec3, mask: u32) -> Option<CastHit> {
        self.cast_box(from, to, Vec3::ZERO, mask)
    }

    /// [`Solids::cast`] for a box of half size `half` centred on the moving point.
    pub fn cast_box(&self, from: Vec3, to: Vec3, half: Vec3, mask: u32) -> Option<CastHit> {
        debug_assert!(
            finite(from) && finite(to) && finite(half),
            "a cast must be finite: {from:?} to {to:?}, half {half:?}"
        );
        self.cast_with(from, to, half.xy(), half.z == 0.0, mask, |shape| {
            sweep_box(from, to, half, shape, Vec3::ZERO)
        })
    }

    /// [`Solids::cast`] for a sphere of radius `radius` centred on the moving point: the
    /// projectile's test against the solids (`DECISIONS.md`, 2026-11-12, "Track G, choices
    /// revisited in the M9, M3 and M13 demos", M9 item 6). Radius zero is [`Solids::cast`] bit
    /// for bit, `[z0, z1)` rule included. A sphere with a radius is blocked while any of it
    /// reaches into a span: moving level, while its centre is strictly within `radius` of
    /// `[z0, z1]`, so at either end of the span it is blocked, and a radius clear of either
    /// end it only touches.
    pub fn cast_sphere(&self, from: Vec3, to: Vec3, radius: f64, mask: u32) -> Option<CastHit> {
        debug_assert!(
            finite(from) && finite(to) && radius.is_finite() && radius >= 0.0,
            "a cast must be finite: {from:?} to {to:?}, radius {radius}"
        );
        self.cast_with(
            from,
            to,
            Vec2::new(radius, radius),
            radius == 0.0,
            mask,
            |shape| sweep_sphere(from, to, radius, shape, Vec3::ZERO),
        )
    }

    /// The cast behind [`Solids::cast_box`] and [`Solids::cast_sphere`]: `pad` is how far the
    /// mover reaches on the plane, `flat` whether it has no height, and `sweep` the exact test
    /// of one solid's box.
    fn cast_with(
        &self,
        from: Vec3,
        to: Vec3,
        pad: Vec2,
        flat: bool,
        mask: u32,
        sweep: impl Fn(&Box3) -> Option<f64>,
    ) -> Option<CastHit> {
        // A mover with no height that moves level is inside a span whose bottom it lies on.
        let level = (from.z == to.z && flat).then_some(from.z);
        let shape = |s: &Span, height: Option<HeightSpan>| {
            let (z0, z1) = match height {
                Some(h) if level == Some(h.z0 as f64) => (f64::NEG_INFINITY, h.z1 as f64),
                Some(h) => (h.z0 as f64, h.z1 as f64),
                None => (f64::NEG_INFINITY, f64::INFINITY),
            };
            Box3 {
                min: Vec3::new(s.x0 as f64, s.y0 as f64, z0),
                max: Vec3::new(s.x1 as f64, s.y1 as f64, z1),
            }
        };
        let mut best: Option<CastHit> = None;
        let mut offer = |shape: Box3, solid: SolidRef| {
            if let Some(t) = sweep(&shape)
                && best.is_none_or(|b| t < b.t || (t == b.t && solid < b.solid))
            {
                best = Some(CastHit { solid, t });
            }
        };
        let (a, b) = (from.xy(), to.xy());

        if let Some(map) = self.tiles.as_ref().filter(|m| m.layer & mask != 0) {
            let cells = Cells {
                x0: map.origin().x as f64,
                y0: map.origin().y as f64,
                w: map.tile().x as f64,
                h: map.tile().y as f64,
                cols: map.cols() as i64,
                rows: map.rows() as i64,
            };
            cells.along(a, b, pad, |col, row| {
                if map.is_solid(col as i32, row as i32) {
                    offer(
                        shape(&map.tile_span(col, row), map.height),
                        SolidRef::Tile {
                            row: row as i32,
                            col: col as i32,
                        },
                    );
                }
            });
            if map.outside_solid {
                for side in map.outside() {
                    offer(shape(&side, map.height), SolidRef::Outside);
                }
            }
        }

        let grid = &self.grid;
        let cells = Cells {
            x0: grid.x0 as f64,
            y0: grid.y0 as f64,
            w: grid.cell as f64,
            h: grid.cell as f64,
            cols: grid.cols,
            rows: grid.rows,
        };
        let mut ids = Vec::new();
        cells.along(a, b, pad, |col, row| {
            ids.extend_from_slice(grid.cell_items(col, row));
        });
        ids.sort_unstable();
        ids.dedup();
        for id in ids {
            let solid = &self.boxes[id as usize];
            if solid.layer & mask != 0 {
                offer(
                    shape(&Span::of(&solid.aabb), solid.height),
                    SolidRef::Box(SolidId(id)),
                );
            }
        }
        best
    }
}

fn finite(v: Vec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

/// A grid of `cols` by `rows` cells, each `w` by `h`, with cell (0, 0) at `(x0, y0)`.
struct Cells {
    x0: f64,
    y0: f64,
    w: f64,
    h: f64,
    cols: i64,
    rows: i64,
}

impl Cells {
    /// Calls `f(col, row)` once for every cell that a box of half size `pad` could touch while
    /// its centre moves straight from `a` to `b`, and perhaps for a few neighbours more.
    fn along(&self, a: Vec2, b: Vec2, pad: Vec2, mut f: impl FnMut(i64, i64)) {
        if self.cols == 0 || self.rows == 0 {
            return;
        }
        // In cell units.
        let (ua, va) = ((a.x - self.x0) / self.w, (a.y - self.y0) / self.h);
        let (ub, vb) = ((b.x - self.x0) / self.w, (b.y - self.y0) / self.h);
        let (pu, pv) = (pad.x / self.w, pad.y / self.h);
        // Go line by line along the axis the move covers more cells on, so each line holds
        // only a few cells.
        if (ub - ua).abs() >= (vb - va).abs() {
            band([ua, va], [ub, vb], [pu, pv], [self.cols, self.rows], f);
        } else {
            band(
                [va, ua],
                [vb, ub],
                [pv, pu],
                [self.rows, self.cols],
                |row, col| f(col, row),
            );
        }
    }
}

/// The walk behind [`Cells::along`], with the move's longer axis first in each pair: for each
/// line of cells across that axis, the cells on the other axis that the mover could touch
/// while its centre is within reach of the line.
fn band(a: [f64; 2], b: [f64; 2], pad: [f64; 2], count: [i64; 2], mut f: impl FnMut(i64, i64)) {
    // Far more than the rounding in the sums below (about 1e-16 of the same size), and far
    // less than a cell near the origin; at the far ends of i32 it costs a few extra cells.
    let slack = 1.0e-9 * (1.0 + a[0].abs() + a[1].abs() + b[0].abs() + b[1].abs());
    let reach = [pad[0] + slack, pad[1] + slack];
    let cell = |x: f64| x.floor() as i64;
    let (du, dv) = (b[0] - a[0], b[1] - a[1]);
    let first = cell(a[0].min(b[0]) - reach[0]).max(0);
    let last = cell(a[0].max(b[0]) + reach[0]).min(count[0] - 1);
    for line in first..=last {
        // The other axis' values while the centre is within reach of this line.
        let (v0, v1) = if du == 0.0 {
            (a[1], b[1])
        } else {
            let t0 = ((line as f64 - reach[0] - a[0]) / du).clamp(0.0, 1.0);
            let t1 = ((line as f64 + 1.0 + reach[0] - a[0]) / du).clamp(0.0, 1.0);
            (a[1] + dv * t0, a[1] + dv * t1)
        };
        let lo = cell(v0.min(v1) - reach[1]).max(0);
        let hi = cell(v0.max(v1) + reach[1]).min(count[1] - 1);
        for across in lo..=hi {
            f(line, across);
        }
    }
}
