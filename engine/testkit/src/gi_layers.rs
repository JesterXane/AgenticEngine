//! The layered GI reference for parallax side-scrollers (`DECISIONS.md`, "3b-GI M1 step 2d";
//! `docs/design/2d-gi.md`, 4.7 and 6.3): the true answer the per-layer and thin-volume options
//! (A to D) are measured against.
//!
//! Each layer is a slab of its thickness T centered at its depth (texels behind the playfield;
//! the viewer is toward lower depth), holding a texel grid like the 2D reference's: each texel
//! a box through the slab. Inside a slab, optical length is measured with depth scaled by 1/T,
//! so a texel box acts as a unit cube: crossed in-plane or face-on it passes (1 − α), and a
//! glow seen face-on adds its emission once. Otherwise transport is the 2D reference's: a
//! texel with opacity passes (1 − α)^ℓ and adds its emission times 1 − (1 − α)^ℓ; a glow adds
//! emission × ℓ. Lamps are spheres. Direct light only. Rays leaving the cards' extent in x or
//! y see the sky. The fluence is split by which layer's emitters (texels and lamps) it came
//! from.

use crate::gi_heights::Lamp;
use crate::gi_reference::{Emitters, GiScene, emitters};
use engine_core::math;
use std::f64::consts::{PI, TAU};

/// A layer: a slab `thickness` texels thick centered `depth` texels behind the playfield.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub depth: f64,
    pub thickness: f64,
    /// Emission and opacity per texel (albedo is unused: direct light only).
    pub grid: GiScene,
}

/// Layers sharing one texel grid's extent, lamps each belonging to a layer, and the sky.
#[derive(Clone, Debug, PartialEq)]
pub struct LayeredScene {
    pub size: (u32, u32),
    pub layers: Vec<Layer>,
    /// Each lamp with the layer it belongs to (for splitting the fluence by source); its
    /// center's z is a depth.
    pub lamps: Vec<(usize, Lamp)>,
    pub sky: [f64; 3],
}

/// The fluence at a point, by source: each layer's emitters, and the sky.
#[derive(Clone, Debug, PartialEq)]
pub struct Fluence {
    pub by_layer: Vec<[f64; 3]>,
    pub sky: [f64; 3],
}

impl Fluence {
    pub fn total(&self) -> [f64; 3] {
        let mut sum = self.sky;
        for l in &self.by_layer {
            for c in 0..3 {
                sum[c] += l[c];
            }
        }
        sum
    }
}

/// Which light a ray gathers (`DECISIONS.md`, "3b-GI M1, layer light shapes").
#[derive(Clone, Copy)]
enum Gather<'a> {
    /// The sky, and texels' emission outside light shapes (glows); each layer's light shapes.
    Grid(&'a [Emitters]),
    /// Only lamp k's light (a sample of its cone).
    Lamp(usize),
    /// Only light shape k of layer `layer` (a sample of its bounding cone).
    Shape(&'a [Emitters], usize, u32),
    /// What's in the way of a point `distance` off on an opaque light shape's face in layer
    /// `layer`, which shows `emission` there (a sample of the face).
    Face {
        layer: usize,
        emission: [f64; 3],
        distance: f64,
    },
}

/// A texel box's face: a corner, its two edges, its outward normal, and the texel across it
/// in the same layer (none for the faces parallel to the layer).
type Face = ([f64; 3], [f64; 3], [f64; 3], [f64; 3], Option<(i64, i64)>);

/// Adds an opaque light shape's light at `p` by area over its texel boxes' faces turned toward
/// `p` (`DECISIONS.md`, "3b-GI M1, layer light shapes"): on each face, m × m evenly spaced
/// points (m² about a quarter of `samples`, at least 4), each weighted by its solid angle,
/// cos θ · area / r², through what's in the way. Faces against an opaque texel of the same
/// layer are skipped: nothing reaches them.
fn faces(
    scene: &LayeredScene,
    layer: usize,
    shape: &[usize],
    p: [f64; 3],
    start: Option<usize>,
    samples: u32,
    out: &mut Fluence,
) {
    let l = &scene.layers[layer];
    let grid = &l.grid;
    let (w, h) = (grid.size.0 as i64, grid.size.1 as i64);
    let (z0, t) = (l.depth - l.thickness / 2.0, l.thickness);
    let m = ((samples as f64 / 4.0).sqrt().ceil() as u32).max(2);
    let opaque = |x: i64, y: i64| {
        x >= 0 && y >= 0 && x < w && y < h && grid.opacity[(y * w + x) as usize] == [1.0; 3]
    };
    for &i in shape {
        let (x, y) = ((i as i64 % w), (i as i64 / w));
        let (fx, fy) = (x as f64, y as f64);
        let emission = grid.emission[i].map(f64::from);
        let candidates: [Face; 6] = [
            (
                [fx, fy, z0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, -1.0],
                None,
            ),
            (
                [fx, fy, z0 + t],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
                None,
            ),
            (
                [fx, fy, z0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, t],
                [-1.0, 0.0, 0.0],
                Some((x - 1, y)),
            ),
            (
                [fx + 1.0, fy, z0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, t],
                [1.0, 0.0, 0.0],
                Some((x + 1, y)),
            ),
            (
                [fx, fy, z0],
                [1.0, 0.0, 0.0],
                [0.0, 0.0, t],
                [0.0, -1.0, 0.0],
                Some((x, y - 1)),
            ),
            (
                [fx, fy + 1.0, z0],
                [1.0, 0.0, 0.0],
                [0.0, 0.0, t],
                [0.0, 1.0, 0.0],
                Some((x, y + 1)),
            ),
        ];
        for (corner, u, v, n, across) in candidates {
            if across.is_some_and(|(ax, ay)| opaque(ax, ay)) {
                continue;
            }
            let facing: f64 = (0..3).map(|k| n[k] * (p[k] - corner[k])).sum();
            if facing <= 0.0 {
                continue;
            }
            let area = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt()
                * (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
                / (m * m) as f64;
            for a in 0..m {
                for b in 0..m {
                    let (sa, sb) = ((a as f64 + 0.5) / m as f64, (b as f64 + 0.5) / m as f64);
                    let q = [0, 1, 2].map(|k| corner[k] + u[k] * sa + v[k] * sb);
                    let to = [0, 1, 2].map(|k| p[k] - q[k]);
                    let r = (to[0] * to[0] + to[1] * to[1] + to[2] * to[2]).sqrt();
                    let cos = (n[0] * to[0] + n[1] * to[1] + n[2] * to[2]) / r;
                    let weight = cos * area / (r * r);
                    let d = to.map(|v| -v / r);
                    let mode = Gather::Face {
                        layer,
                        emission,
                        distance: r,
                    };
                    gather(scene, p, d, start, mode, weight, out);
                }
            }
        }
    }
}

/// The layer whose slab holds depth `z`, if any.
fn layer_at(scene: &LayeredScene, z: f64) -> Option<usize> {
    scene
        .layers
        .iter()
        .position(|l| (z - l.depth).abs() <= l.thickness / 2.0)
}

/// Where a ray from `o` along `d` leaves [0, max): its distance.
fn leave(o: f64, d: f64, max: f64) -> f64 {
    if d > 0.0 {
        (max - o) / d
    } else if d < 0.0 {
        -o / d
    } else {
        f64::INFINITY
    }
}

/// Adds `weight` times the light arriving at `p` from the unit direction `d` to `out`, by
/// source; the texel `p` starts in is skipped if it's inside layer `start`. With `lamp` none,
/// the layers' emission and the sky: a ray meeting a lamp brings nothing, as lamps' light is
/// integrated over their cones, though the lamp hides what's behind it. With `lamp` k, only
/// lamp k's light, through what's in the way (a sample of its cone).
fn gather(
    scene: &LayeredScene,
    p: [f64; 3],
    d: [f64; 3],
    start: Option<usize>,
    mode: Gather,
    weight: f64,
    out: &mut Fluence,
) {
    let t_out = leave(p[0], d[0], scene.size.0 as f64).min(leave(p[1], d[1], scene.size.1 as f64));
    let lamp = scene
        .lamps
        .iter()
        .enumerate()
        .filter_map(|(k, (layer, lamp))| hit(lamp, p, d).map(|t| (t, *layer, lamp.radiance, k)))
        .filter(|&(t, ..)| t < t_out)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if let Gather::Lamp(k) = mode
        && lamp.map(|l| l.3) != Some(k)
    {
        // Another lamp in front, or none met: this sample brings nothing.
        return;
    }
    let t_end = lamp.map_or(t_out, |(t, ..)| t);
    // A face sample stops just short of its face; a lamp before it hides it.
    let t_end = match mode {
        Gather::Face { distance, .. } if t_end < distance => return,
        Gather::Face { distance, .. } => distance * (1.0 - 1e-9),
        _ => t_end,
    };
    // The stretches of the ray inside each slab, nearest first.
    let mut segments: Vec<(f64, f64, usize)> = scene
        .layers
        .iter()
        .enumerate()
        .filter_map(|(i, l)| {
            let (z0, z1) = (l.depth - l.thickness / 2.0, l.depth + l.thickness / 2.0);
            let (a, b) = if d[2] == 0.0 {
                if p[2] < z0 || p[2] > z1 {
                    return None;
                }
                (0.0, f64::INFINITY)
            } else {
                let (ta, tb) = ((z0 - p[2]) / d[2], (z1 - p[2]) / d[2]);
                (ta.min(tb), ta.max(tb))
            };
            let (a, b) = (a.max(0.0), b.min(t_end));
            (a < b).then_some((a, b, i))
        })
        .collect();
    segments.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut transmit = [1.0f64; 3];
    for (a, b, i) in segments {
        let skip = start == Some(i) && a == 0.0;
        march(
            scene,
            i,
            p,
            d,
            (a, b),
            skip,
            mode,
            weight,
            &mut transmit,
            out,
        );
        if transmit.iter().all(|&t| t < 1e-9) {
            return;
        }
    }
    let (source, light) = match (mode, lamp) {
        (Gather::Lamp(_), Some((_, layer, radiance, _))) => (Some(layer), radiance),
        (Gather::Grid(_), None) => (None, scene.sky),
        (
            Gather::Face {
                layer, emission, ..
            },
            _,
        ) => (Some(layer), emission),
        _ => return,
    };
    let sum = match source {
        Some(layer) => &mut out.by_layer[layer],
        None => &mut out.sky,
    };
    for c in 0..3 {
        sum[c] += transmit[c] * light[c] * weight;
    }
}

/// The ray's stretch `span` inside layer `i`'s slab, texel by texel (Amanatides and Woo's
/// traversal in x and y), its first texel skipped if `skip`; texels' emission added if
/// `emit`, their transmittance always.
#[allow(clippy::too_many_arguments)]
fn march(
    scene: &LayeredScene,
    i: usize,
    p: [f64; 3],
    d: [f64; 3],
    (a, b): (f64, f64),
    skip: bool,
    mode: Gather,
    weight: f64,
    transmit: &mut [f64; 3],
    out: &mut Fluence,
) {
    let layer = &scene.layers[i];
    let grid = &layer.grid;
    let (w, h) = (grid.size.0 as i64, grid.size.1 as i64);
    let dz = d[2] / layer.thickness;
    // Optical length per unit of distance: depth scaled by 1 / T.
    let scale = (d[0] * d[0] + d[1] * d[1] + dz * dz).sqrt();
    let at = |t: f64, k: usize| p[k] + d[k] * t;
    let nudge = 1e-9;
    let (mut cx, mut cy) = (
        at(a + nudge, 0).floor() as i64,
        at(a + nudge, 1).floor() as i64,
    );
    let next = |c: i64, k: usize| {
        if d[k] > 0.0 {
            (c as f64 + 1.0 - p[k]) / d[k]
        } else if d[k] < 0.0 {
            (c as f64 - p[k]) / d[k]
        } else {
            f64::INFINITY
        }
    };
    let delta = |k: usize| {
        if d[k] == 0.0 {
            f64::INFINITY
        } else {
            (1.0 / d[k]).abs()
        }
    };
    let (mut t_x, mut t_y) = (next(cx, 0), next(cy, 1));
    let step = |k: usize| if d[k] > 0.0 { 1 } else { -1 };
    let mut t = a;
    let mut first = true;
    loop {
        if cx < 0 || cy < 0 || cx >= w || cy >= h {
            return;
        }
        let t_next = t_x.min(t_y).min(b);
        if !(first && skip) {
            let length = (t_next - t) * scale;
            let texel = (cy * w + cx) as usize;
            let alpha = grid.opacity[texel].map(f64::from);
            let emits = match mode {
                Gather::Grid(shapes) => shapes[i].id[texel].is_none(),
                Gather::Lamp(_) | Gather::Face { .. } => false,
                Gather::Shape(shapes, layer, k) => i == layer && shapes[i].id[texel] == Some(k),
            };
            let emission = if emits {
                grid.emission[texel].map(f64::from)
            } else {
                [0.0; 3]
            };
            let sum = &mut out.by_layer[i];
            if alpha.iter().any(|&a| a > 0.0) {
                for c in 0..3 {
                    let pass = math::pow(1.0 - alpha[c], length);
                    sum[c] += transmit[c] * emission[c] * (1.0 - pass) * weight;
                    transmit[c] *= pass;
                }
            } else {
                for c in 0..3 {
                    sum[c] += transmit[c] * emission[c] * length * weight;
                }
            }
        }
        first = false;
        if t_next >= b {
            return;
        }
        if t_x < t_y {
            cx += step(0);
            t_x += delta(0);
        } else {
            cy += step(1);
            t_y += delta(1);
        }
        t = t_next;
    }
}

/// The distance along the unit `d` from `p` to where it meets `lamp`, if it does (0 inside).
fn hit(lamp: &Lamp, p: [f64; 3], d: [f64; 3]) -> Option<f64> {
    let o = [0, 1, 2].map(|k| p[k] - lamp.center[k]);
    let b = o[0] * d[0] + o[1] * d[1] + o[2] * d[2];
    let c = o[0] * o[0] + o[1] * o[1] + o[2] * o[2] - lamp.radius * lamp.radius;
    let disc = b * b - c;
    if disc < 0.0 {
        return None;
    }
    let root = disc.sqrt();
    (-b + root >= 0.0).then(|| (-b - root).max(0.0))
}

/// The 3D fluence at `p` (x, y in texels, z a depth), by source: each lamp's light over its own
/// cone (as the height-field reference's), and the rest over the whole sphere of directions at
/// `azimuths` evenly spaced azimuths (turned by the 2D reference's
/// fixed offset for the point's texel) times `elevations` evenly spaced elevations from the
/// layers' plane, each ring weighted by its cos(elevation) solid angle. Inside a slab, the
/// texel `p` is in is skipped.
pub fn fluence_at(scene: &LayeredScene, p: [f64; 3], azimuths: u32, elevations: u32) -> Fluence {
    let start = layer_at(scene, p[2]);
    let shapes: Vec<Emitters> = scene.layers.iter().map(|l| emitters(&l.grid)).collect();
    let turn = crate::gi_reference::offset((p[0], p[1]));
    let mut out = Fluence {
        by_layer: vec![[0.0; 3]; scene.layers.len()],
        sky: [0.0; 3],
    };
    for j in 0..elevations {
        let el = -PI / 2.0 + (j as f64 + 0.5) * PI / elevations as f64;
        let (flat, up) = (math::cos(el), math::sin(el));
        let weight = flat * (PI / elevations as f64) * (TAU / azimuths as f64);
        for i in 0..azimuths {
            let az = (i as f64 + turn) * TAU / azimuths as f64;
            let d = [flat * math::cos(az), flat * math::sin(az), up];
            gather(scene, p, d, start, Gather::Grid(&shapes), weight, &mut out);
        }
    }
    let samples = crate::gi_heights::lamp_samples(azimuths, elevations);
    for (k, (_, lamp)) in scene.lamps.iter().enumerate() {
        let (directions, omega) = crate::gi_heights::lamp_cone(lamp, p, samples);
        let weight = omega / directions.len() as f64;
        for d in directions {
            gather(scene, p, d, start, Gather::Lamp(k), weight, &mut out);
        }
    }
    // Each layer's light shapes: opaque ones over their texel boxes' faces, by area; others
    // over the cones of their bounding spheres (their texels' boxes through the slab), counting
    // only that shape's emission.
    for (layer, found) in shapes.iter().enumerate() {
        let l = &scene.layers[layer];
        let w = l.grid.size.0 as usize;
        for (k, shape) in found.shapes.iter().enumerate() {
            if shape.iter().all(|&i| l.grid.opacity[i] == [1.0; 3]) {
                faces(scene, layer, shape, p, start, samples, &mut out);
                continue;
            }
            let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
            for &i in shape {
                let (x, y) = ((i % w) as f64, (i / w) as f64);
                lo = [lo[0].min(x), lo[1].min(y)];
                hi = [hi[0].max(x + 1.0), hi[1].max(y + 1.0)];
            }
            let half = [
                (hi[0] - lo[0]) / 2.0,
                (hi[1] - lo[1]) / 2.0,
                l.thickness / 2.0,
            ];
            let bound = Lamp {
                center: [lo[0] + half[0], lo[1] + half[1], l.depth],
                radius: (half[0] * half[0] + half[1] * half[1] + half[2] * half[2]).sqrt(),
                radiance: [0.0; 3],
            };
            let (directions, omega) = crate::gi_heights::lamp_cone(&bound, p, samples);
            let weight = omega / directions.len() as f64;
            let mode = Gather::Shape(&shapes, layer, k as u32);
            for d in directions {
                gather(scene, p, d, start, mode, weight, &mut out);
            }
        }
    }
    out
}
