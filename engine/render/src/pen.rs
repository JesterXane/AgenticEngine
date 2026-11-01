//! The hand-drawn pen (`DECISIONS.md`, "Hand-drawn pen"), ported from Meat Grinder's
//! `src/hand.js`. A shape drawn with a [`Pen`] wobbles a little along every edge (smooth noise
//! along each point's normal, so no line is perfectly straight or round), and its strokes are laid
//! down as ink ribbons whose width swells and thins, tapering at the ends of open strokes. The
//! wobble boils: it is made anew [`Pen::boil`] times a second of scene time, each shape at its own
//! moment in the beat. Lengths are screen pixels; `scale` is screen pixels per shape unit.

use crate::color::Color;
use crate::shapes::{FillRule, Paint, Part, Path, Shape, Style, dash};
use engine_core::math;

/// How a shape is drawn by hand. [`Pen::DEFAULT`] is Meat Grinder's `hand` settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pen {
    /// The most a point moves, in pixels.
    pub wobble: f64,
    /// Pixels between the wobble's knots (closed paths fit a whole number round).
    pub wavelength: f64,
    /// Pixels between the points a path is cut into.
    pub step: f64,
    /// A short path's wobble is at most this share of its length.
    pub small: f64,
    /// Parts less than this many pixels round (twice their box's width plus height) are drawn
    /// exactly.
    pub min_path: f64,
    /// The most points a subpath is cut into.
    pub max_points: usize,
    /// Ink swells and thins by up to this share of its width.
    pub thickness: f64,
    /// An open stroke's width at its ends, as a share, and the pixels it tapers over.
    pub taper_end: f64,
    pub taper_length: f64,
    /// Strokes thinner than this many pixels stay strokes (wobbled), not ink.
    pub min_ink: f64,
    /// Times a second the wobble is made anew; 0 never.
    pub boil: f64,
    /// A shade just inside each filled outline, or none.
    pub edge: Option<EdgeShade>,
}

/// A darker band just inside each filled outline (Meat Grinder's `ao.edge`): `width` pixels at
/// 0.55 of `alpha` over one twice as wide at 0.45 of it, in `color`, on fills at least `min_path`
/// pixels round.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeShade {
    pub width: f64,
    pub alpha: f32,
    pub min_path: f64,
    pub color: Color,
}

impl EdgeShade {
    /// Meat Grinder's: 3 pixels, at most 0.28, on fills at least 40 pixels round.
    pub fn new(color: Color) -> EdgeShade {
        EdgeShade {
            width: 3.0,
            alpha: 0.28,
            min_path: 40.0,
            color,
        }
    }
}

impl Pen {
    pub const DEFAULT: Pen = Pen {
        wobble: 1.2,
        wavelength: 30.0,
        step: 10.0,
        small: 0.04,
        min_path: 24.0,
        max_points: 200,
        thickness: 0.35,
        taper_end: 0.35,
        taper_length: 10.0,
        min_ink: 1.6,
        boil: 8.0,
        edge: None,
    };

    /// Lengths positive (the wobble, thickness, taper and boil at least 0), the thickness and
    /// taper end at most 1, at least 2 points.
    pub fn check(&self) -> Result<(), String> {
        let at_least_0 = [
            ("wobble", self.wobble),
            ("small", self.small),
            ("min path", self.min_path),
            ("thickness", self.thickness),
            ("taper end", self.taper_end),
            ("min ink", self.min_ink),
            ("boil", self.boil),
        ];
        for (name, v) in at_least_0 {
            if !(v.is_finite() && v >= 0.0) {
                return Err(format!("the pen's {name} must be at least 0, not {v}"));
            }
        }
        let positive = [
            ("wavelength", self.wavelength),
            ("step", self.step),
            ("taper length", self.taper_length),
        ];
        for (name, v) in positive {
            if !(v.is_finite() && v > 0.0) {
                return Err(format!("the pen's {name} must be positive, not {v}"));
            }
        }
        if self.thickness > 1.0 || self.taper_end > 1.0 {
            return Err(format!(
                "the pen's thickness and taper end must be at most 1, not {} and {}",
                self.thickness, self.taper_end
            ));
        }
        if self.max_points < 2 {
            return Err(format!(
                "the pen needs at least 2 points, not {}",
                self.max_points
            ));
        }
        if let Some(e) = self.edge {
            let ok = e.width.is_finite()
                && e.width > 0.0
                && (0.0..=1.0).contains(&e.alpha)
                && e.min_path.is_finite()
                && e.min_path >= 0.0;
            if !ok {
                return Err(format!(
                    "an edge shade needs a positive width, an alpha from 0 to 1 and a min path \
                     of at least 0, not {e:?}"
                ));
            }
        }
        Ok(())
    }
}

/// ECMAScript's ToInt32: `x` truncated, wrapped into 32 bits. Meat Grinder's hash sums in
/// doubles before wrapping, so large seeds lose low bits as they do there.
fn to_int32(x: f64) -> i32 {
    let wrapped = x.trunc().rem_euclid(4_294_967_296.0);
    wrapped as u64 as u32 as i32
}

/// Meat Grinder's hash of three integers to [0, 1).
pub fn hash(a: i64, b: i64, c: i64) -> f64 {
    let sum = a as f64 * 374_761_393.0 + b as f64 * 668_265_263.0 + c as f64 * 2_147_483_647.0;
    let mut h = to_int32(sum);
    h = (h ^ ((h as u32) >> 13) as i32).wrapping_mul(1_274_126_177);
    h ^= ((h as u32) >> 16) as i32;
    h as u32 as f64 / 4_294_967_296.0
}

/// Smooth noise in [-1, 1] at `x`, knots one apart, from `seed`; looping every `period` knots
/// when it isn't 0. Cosine-eased between knots.
pub fn noise(seed: i64, x: f64, period: i64) -> f64 {
    let k = x.floor();
    let u = x - k;
    let k = k as i64;
    let at = |i: i64| {
        let i = if period != 0 { i.rem_euclid(period) } else { i };
        2.0 * hash(seed, i, 0) - 1.0
    };
    let s = (1.0 - math::cos(u * std::f64::consts::PI)) / 2.0;
    at(k) * (1.0 - s) + at(k + 1) * s
}

fn distance(a: (f64, f64), b: (f64, f64)) -> f64 {
    math::sqrt((b.0 - a.0) * (b.0 - a.0) + (b.1 - a.1) * (b.1 - a.1))
}

/// `points` cut into pieces at most `step` long (longer for a path past `max_points` steps):
/// each point with its length along, and the whole length.
fn resample(
    points: &[(f64, f64)],
    closed: bool,
    step: f64,
    max_points: usize,
) -> (Vec<(f64, f64, f64)>, f64) {
    let n = if closed {
        points.len()
    } else {
        points.len() - 1
    };
    let next = |i: usize| points[(i + 1) % points.len()];
    let total: f64 = (0..n).map(|i| distance(points[i], next(i))).sum();
    let step = step.max(total / max_points as f64);
    let mut out = Vec::new();
    let mut s = 0.0;
    for (i, &a) in points.iter().enumerate().take(n) {
        let b = next(i);
        let len = distance(a, b);
        let pieces = ((len / step).ceil() as usize).max(1);
        for k in 0..pieces {
            let t = k as f64 / pieces as f64;
            let along = s + len * k as f64 / pieces as f64;
            out.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, along));
        }
        s += len;
    }
    if !closed && let Some(&(x, y)) = points.last() {
        out.push((x, y, s));
    }
    (out, s)
}

/// Each point's unit normal (to the left, from the points either side).
fn normals(points: &[(f64, f64)], closed: bool) -> Vec<(f64, f64)> {
    let n = points.len();
    (0..n)
        .map(|i| {
            let a = points[if closed {
                (i + n - 1) % n
            } else {
                i.saturating_sub(1)
            }];
            let b = points[if closed {
                (i + 1) % n
            } else {
                (i + 1).min(n - 1)
            }];
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let d = math::sqrt(dx * dx + dy * dy);
            let d = if d == 0.0 { 1.0 } else { d };
            (-dy / d, dx / d)
        })
        .collect()
}

/// `points` wobbled: resampled, each point moved along its normal by smooth noise, at most
/// [`Pen::wobble`] pixels (less on short paths). A closed path wobbles round without a seam.
pub fn wobble(
    points: &[(f64, f64)],
    closed: bool,
    seed: i64,
    pen: &Pen,
    scale: f64,
) -> Vec<(f64, f64)> {
    if points.len() < 2 {
        return points.to_vec();
    }
    let (pts, length) = resample(points, closed, pen.step / scale, pen.max_points);
    let amp = pen.wobble.min(pen.small * length * scale) / scale;
    let wavelength = pen.wavelength / scale;
    let knots = if closed {
        ((length / wavelength).round() as i64).max(3)
    } else {
        0
    };
    let plain: Vec<(f64, f64)> = pts.iter().map(|&(x, y, _)| (x, y)).collect();
    let nm = normals(&plain, closed);
    pts.iter()
        .zip(nm)
        .map(|(&(x, y, s), (nx, ny))| {
            let t = if closed {
                s / length * knots as f64
            } else {
                s / wavelength
            };
            let o = amp * noise(seed, t, knots);
            (x + nx * o, y + ny * o)
        })
        .collect()
}

/// The ink's width at each point of a stroke `width` wide: swelling and thinning by up to
/// [`Pen::thickness`], and for an open stroke tapering to [`Pen::taper_end`] at its ends.
pub fn widths(
    points: &[(f64, f64)],
    closed: bool,
    width: f64,
    seed: i64,
    pen: &Pen,
    scale: f64,
) -> Vec<f64> {
    let wavelength = pen.wavelength * 1.5 / scale;
    let mut s = 0.0;
    let along: Vec<f64> = (0..points.len())
        .map(|i| {
            if i > 0 {
                s += distance(points[i - 1], points[i]);
            }
            s
        })
        .collect();
    let length = if s == 0.0 { 1.0 } else { s };
    let knots = if closed {
        ((length / wavelength).round() as i64).max(3)
    } else {
        0
    };
    along
        .iter()
        .map(|&a| {
            let t = if closed {
                a / length * knots as f64
            } else {
                a / wavelength
            };
            let mut w = width * (1.0 + pen.thickness * noise(seed + 7919, t, knots));
            if !closed {
                let end = a.min(length - a) / (pen.taper_length / scale).min(length / 2.0);
                w *= pen.taper_end + (1.0 - pen.taper_end) * end.min(1.0);
            }
            w
        })
        .collect()
}

fn side(points: &[(f64, f64)], nm: &[(f64, f64)], w: &[f64], k: f64) -> Vec<(f64, f64)> {
    (0..points.len())
        .map(|i| {
            let (x, y) = points[i];
            (x + k * nm[i].0 * w[i] / 2.0, y + k * nm[i].1 * w[i] / 2.0)
        })
        .collect()
}

/// An open ink stroke along `points` as one polygon: down one side, back up the other.
pub fn ribbon(
    points: &[(f64, f64)],
    width: f64,
    seed: i64,
    pen: &Pen,
    scale: f64,
) -> Vec<(f64, f64)> {
    let nm = normals(points, false);
    let w = widths(points, false, width, seed, pen, scale);
    let mut out = side(points, &nm, &w, 1.0);
    out.extend(side(points, &nm, &w, -1.0).into_iter().rev());
    out
}

/// A closed ink stroke round `points`: its two edges, the second reversed, so filled together
/// (non-zero) they make a ring.
pub fn ribbon_ring(
    points: &[(f64, f64)],
    width: f64,
    seed: i64,
    pen: &Pen,
    scale: f64,
) -> [Vec<(f64, f64)>; 2] {
    let nm = normals(points, true);
    let w = widths(points, true, width, seed, pen, scale);
    let inner: Vec<(f64, f64)> = side(points, &nm, &w, -1.0).into_iter().rev().collect();
    [side(points, &nm, &w, 1.0), inner]
}

/// The boil's frame for shape `id` at scene `time`: the beat (`time` × `rate`) shifted by the
/// shape's own moment in it. Always 0 when `rate` is 0.
pub fn boil_frame(id: u32, time: f64, rate: f64) -> i64 {
    if rate == 0.0 {
        return 0;
    }
    (time * rate + hash(id as i64, 7, 0)).floor() as i64
}

/// The wobble's seed for shape `id` in boil frame `frame`.
pub fn pen_seed(id: u32, frame: i64) -> i64 {
    (hash(id as i64, frame, 3) * 1e9).floor() as i64
}

/// A path's own number, from its commands and points to a quarter unit, so parts drawn along
/// the same path wobble alike.
fn path_key(path: &Path) -> i64 {
    let mut key: i32 = 0;
    for v in path.points() {
        key = key.wrapping_mul(31).wrapping_add((v * 4.0).round() as i32);
    }
    key as i64
}

fn polygon(points: &[(f64, f64)]) -> Path {
    let pts: Vec<(f32, f32)> = points.iter().map(|&(x, y)| (x as f32, y as f32)).collect();
    Path::polygon(&pts)
}

fn polyline(points: &[(f64, f64)]) -> Path {
    let pts: Vec<(f32, f32)> = points.iter().map(|&(x, y)| (x as f32, y as f32)).collect();
    Path::polyline(&pts)
}

/// Twice the signed area: positive where the left normal points inward.
fn signed_area(points: &[(f64, f64)]) -> f64 {
    let n = points.len();
    (0..n)
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum()
}

/// `shape` as drawn by `pen` with `seed` at `scale` pixels a unit, and each new part's part in
/// `shape` (for its gradient row). Fills become wobbled polygons, each followed by its edge
/// shade's two rings; strokes at least [`Pen::min_ink`] wide become ink (an open subpath a
/// tapered ribbon, a closed one a ring; dashes cut after the wobble); thinner strokes stay
/// strokes along the wobbled path. Parts less than [`Pen::min_path`] pixels round are kept as
/// they are.
pub fn hand(shape: &Shape, pen: &Pen, seed: i64, scale: f64) -> (Shape, Vec<usize>) {
    let tolerance = crate::shapes::TOLERANCE_PX / scale as f32;
    let mut parts = Vec::new();
    let mut from = Vec::new();
    for (index, part) in shape.parts.iter().enumerate() {
        let lines: Vec<Vec<(f64, f64)>> = part
            .path
            .flatten(tolerance)
            .into_iter()
            .map(|l| {
                l.points
                    .iter()
                    .map(|&(x, y)| (x as f64, y as f64))
                    .collect()
            })
            .collect();
        let closed: Vec<bool> = part
            .path
            .flatten(tolerance)
            .iter()
            .map(|l| l.closed)
            .collect();
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for &(x, y) in lines.iter().flatten() {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        let round = 2.0 * ((x1 - x0) + (y1 - y0)) * scale;
        if lines.is_empty() || round < pen.min_path {
            parts.push(part.clone());
            from.push(index);
            continue;
        }
        let seed = (hash(seed, path_key(&part.path), 0) * 1e9).floor() as i64;
        let wobbled: Vec<(Vec<(f64, f64)>, bool)> = lines
            .iter()
            .zip(closed)
            .filter(|(pts, _)| pts.len() > 1)
            .enumerate()
            .map(|(i, (pts, closed))| (wobble(pts, closed, seed + i as i64, pen, scale), closed))
            .collect();
        match &part.style {
            Style::Fill(_) => {
                let mut path = Path::new();
                for (pts, _) in &wobbled {
                    path.extend(&polygon(pts));
                }
                parts.push(Part {
                    path,
                    style: part.style.clone(),
                    paint: part.paint.clone(),
                });
                from.push(index);
                if let Some(edge) = pen.edge.filter(|e| round >= e.min_path) {
                    for (width, share) in [(2.0 * edge.width, 0.45), (edge.width, 0.55)] {
                        let mut path = Path::new();
                        for (pts, _) in &wobbled {
                            let inward = if signed_area(pts) >= 0.0 { 1.0 } else { -1.0 };
                            let nm = normals(pts, true);
                            let inner: Vec<(f64, f64)> = pts
                                .iter()
                                .zip(&nm)
                                .map(|(&(x, y), &(nx, ny))| {
                                    let d = inward * width / scale;
                                    (x + nx * d, y + ny * d)
                                })
                                .rev()
                                .collect();
                            path.extend(&polygon(pts));
                            path.extend(&polygon(&inner));
                        }
                        let mut color = edge.color;
                        color.a *= edge.alpha * share;
                        parts.push(Part {
                            path,
                            style: Style::Fill(FillRule::NonZero),
                            paint: Paint::Solid(color),
                        });
                        from.push(index);
                    }
                }
            }
            Style::Stroke(stroke) => {
                let width = stroke.width as f64;
                if width * scale < pen.min_ink {
                    let mut path = Path::new();
                    for (pts, closed) in &wobbled {
                        path.extend(&if *closed { polygon(pts) } else { polyline(pts) });
                    }
                    parts.push(Part {
                        path,
                        style: part.style.clone(),
                        paint: part.paint.clone(),
                    });
                    from.push(index);
                    continue;
                }
                let mut path = Path::new();
                for (i, (pts, closed)) in wobbled.iter().enumerate() {
                    let seed = seed + i as i64;
                    match &stroke.dash {
                        Some(d) => {
                            let line = crate::shapes::Polyline {
                                points: pts.iter().map(|&(x, y)| (x as f32, y as f32)).collect(),
                                closed: *closed,
                            };
                            for piece in dash(&[line], d) {
                                let piece: Vec<(f64, f64)> =
                                    piece.iter().map(|&(x, y)| (x as f64, y as f64)).collect();
                                if piece.len() > 1 {
                                    path.extend(&polygon(&ribbon(&piece, width, seed, pen, scale)));
                                }
                            }
                        }
                        None if *closed => {
                            for edge in ribbon_ring(pts, width, seed, pen, scale) {
                                path.extend(&polygon(&edge));
                            }
                        }
                        None => {
                            path.extend(&polygon(&ribbon(pts, width, seed, pen, scale)));
                        }
                    }
                }
                parts.push(Part {
                    path,
                    style: Style::Fill(FillRule::NonZero),
                    paint: part.paint.clone(),
                });
                from.push(index);
            }
        }
    }
    (Shape { parts, pen: None }, from)
}
