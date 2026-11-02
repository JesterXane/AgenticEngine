//! The height-field GI reference for top-down and isometric scenes (`DECISIONS.md`, "3b-GI M1
//! step 2c"; `docs/design/2d-gi.md`, 6.2): the true answer the 2.5D options are measured
//! against.
//!
//! Each texel holds a column from the floor (height 0) up to its height, in texels; lamps are
//! spheres. A ray from a receiver point (x, y, h) goes in 3D and is blocked where it passes
//! through a column; the floor neither occludes nor reflects, so a ray under it passes under
//! the columns. Direct light only: columns are black. The texel a ray starts in is skipped, as
//! in the 2D reference.

use crate::gi_scenes::{Shape, coverage};
use engine_core::math;
use std::f64::consts::{PI, TAU};

/// A spherical lamp: the same radiance from any direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lamp {
    /// x and y in texels (the grid's top left at 0, 0, y down), z the height.
    pub center: [f64; 3],
    pub radius: f64,
    /// Linear RGB.
    pub radiance: [f64; 3],
}

/// A height-field scene: column heights row by row from the top, lamps, and what rays leaving
/// the grid see.
#[derive(Clone, Debug, PartialEq)]
pub struct HeightScene {
    pub size: (u32, u32),
    pub heights: Vec<f64>,
    pub lamps: Vec<Lamp>,
    pub sky: [f64; 3],
}

impl HeightScene {
    /// A flat, empty floor under a black sky.
    pub fn new((w, h): (u32, u32)) -> HeightScene {
        HeightScene {
            size: (w, h),
            heights: vec![0.0; w as usize * h as usize],
            lamps: Vec::new(),
            sky: [0.0; 3],
        }
    }

    pub fn index(&self, x: u32, y: u32) -> usize {
        y as usize * self.size.0 as usize + x as usize
    }

    /// Raises a column of `height` where `shape` covers at least half a texel (the binary
    /// occluder rule), keeping taller columns already there.
    pub fn column(&mut self, shape: &Shape, height: f64) {
        for (i, &c) in coverage(self.size, shape).iter().enumerate() {
            if c >= 0.5 {
                self.heights[i] = self.heights[i].max(height);
            }
        }
    }

    fn tallest(&self) -> f64 {
        self.heights.iter().fold(0.0, |a, &b| a.max(b))
    }
}

/// Whether a column blocks the ray from `p` along the unit `d` before distance `t_max`.
fn blocked(scene: &HeightScene, top: f64, p: [f64; 3], d: [f64; 3], t_max: f64) -> bool {
    let horizontal = (d[0] * d[0] + d[1] * d[1]).sqrt();
    if horizontal < 1e-12 {
        // Straight up or down: it never leaves the texel it starts in.
        return false;
    }
    let (dx, dy) = (d[0] / horizontal, d[1] / horizontal);
    // Height gained per texel of horizontal distance s.
    let slope = d[2] / horizontal;
    let s_max = t_max * horizontal;
    let (w, h) = (scene.size.0 as i64, scene.size.1 as i64);
    let (mut cx, mut cy) = (p[0].floor() as i64, p[1].floor() as i64);
    let step_x = if dx > 0.0 { 1 } else { -1 };
    let step_y = if dy > 0.0 { 1 } else { -1 };
    let next = |c: i64, pos: f64, d: f64| {
        if d == 0.0 {
            f64::INFINITY
        } else {
            let edge = if d > 0.0 { c as f64 + 1.0 } else { c as f64 };
            (edge - pos) / d
        }
    };
    let delta = |d: f64| {
        if d == 0.0 {
            f64::INFINITY
        } else {
            (1.0 / d).abs()
        }
    };
    let (mut s_x, mut s_y) = (next(cx, p[0], dx), next(cy, p[1], dy));
    let (ds_x, ds_y) = (delta(dx), delta(dy));
    loop {
        let enter = if s_x < s_y {
            cx += step_x;
            s_x += ds_x;
            s_x - ds_x
        } else {
            cy += step_y;
            s_y += ds_y;
            s_y - ds_y
        };
        if enter >= s_max || cx < 0 || cy < 0 || cx >= w || cy >= h {
            return false;
        }
        let z_in = p[2] + slope * enter;
        // Above every column and rising, or under the floor and falling: nothing can block.
        if (z_in >= top && slope >= 0.0) || (z_in <= 0.0 && slope <= 0.0) {
            return false;
        }
        let height = scene.heights[(cy * w + cx) as usize];
        if height > 0.0 {
            let z_out = p[2] + slope * s_x.min(s_y).min(s_max);
            let (lo, hi) = (z_in.min(z_out), z_in.max(z_out));
            if lo < height && hi > 0.0 {
                return true;
            }
        }
    }
}

/// The distance along the unit `d` from `p` to where it meets `lamp`, if it does (0 inside).
pub(crate) fn hit(lamp: &Lamp, p: [f64; 3], d: [f64; 3]) -> Option<f64> {
    let o = [
        p[0] - lamp.center[0],
        p[1] - lamp.center[1],
        p[2] - lamp.center[2],
    ];
    let b = o[0] * d[0] + o[1] * d[1] + o[2] * d[2];
    let c = o[0] * o[0] + o[1] * o[1] + o[2] * o[2] - lamp.radius * lamp.radius;
    let disc = b * b - c;
    if disc < 0.0 {
        return None;
    }
    let root = disc.sqrt();
    if -b + root < 0.0 {
        None
    } else {
        Some((-b - root).max(0.0))
    }
}

/// The radiance arriving at `p` from the unit direction `d`, lamps aside: a ray meeting a lamp
/// brings nothing (its light is integrated over its cone, [`lamp_cone`]), but the lamp still
/// hides what's behind it.
fn radiance(scene: &HeightScene, top: f64, p: [f64; 3], d: [f64; 3]) -> [f64; 3] {
    let nearest = scene
        .lamps
        .iter()
        .filter_map(|lamp| hit(lamp, p, d))
        .min_by(|a, b| a.total_cmp(b));
    if nearest.is_some() || blocked(scene, top, p, d, f64::INFINITY) {
        return [0.0; 3];
    }
    scene.sky
}

/// `samples` directions from `p` spread evenly over the cone `lamp` fills (a golden-angle
/// spiral, even in solid angle), and that cone's solid angle (the whole sphere from inside the
/// lamp). `DECISIONS.md`, "3b-GI M1, after the first reference run".
pub(crate) fn lamp_cone(lamp: &Lamp, p: [f64; 3], samples: u32) -> (Vec<[f64; 3]>, f64) {
    let to = [0, 1, 2].map(|k| lamp.center[k] - p[k]);
    let distance = (to[0] * to[0] + to[1] * to[1] + to[2] * to[2]).sqrt();
    let edge = if distance <= lamp.radius {
        -1.0
    } else {
        let s = lamp.radius / distance;
        (1.0 - s * s).sqrt()
    };
    let w = if distance > 0.0 {
        to.map(|v| v / distance)
    } else {
        [0.0, 0.0, 1.0]
    };
    let unit = |v: [f64; 3]| {
        let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        v.map(|x| x / length)
    };
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let helper = if w[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let u = unit(cross(w, helper));
    let v = cross(w, u);
    let golden = PI * (3.0 - 5f64.sqrt());
    let directions = (0..samples)
        .map(|k| {
            let cos = 1.0 - (k as f64 + 0.5) / samples as f64 * (1.0 - edge);
            let sin = (1.0 - cos * cos).max(0.0).sqrt();
            let (c, s) = (math::cos(k as f64 * golden), math::sin(k as f64 * golden));
            [0, 1, 2].map(|i| w[i] * cos + sin * (c * u[i] + s * v[i]))
        })
        .collect();
    (directions, TAU * (1.0 - edge))
}

/// How many cone samples each lamp gets for a grid of `azimuths` × `elevations` directions.
pub(crate) fn lamp_samples(azimuths: u32, elevations: u32) -> u32 {
    (azimuths * elevations / 16).max(16)
}

/// The 3D fluence at `p`: each lamp's light over its own cone ([`lamp_cone`], with
/// [`lamp_samples`] directions), and the rest (the sky) over the whole sphere of directions, at
/// `azimuths` evenly spaced azimuths (turned by the 2D reference's fixed offset for the point's
/// texel) times
/// `elevations` evenly spaced elevations, each ring weighted by its cos(elevation) solid angle.
pub fn fluence_at(scene: &HeightScene, p: [f64; 3], azimuths: u32, elevations: u32) -> [f64; 3] {
    let top = scene.tallest();
    let turn = crate::gi_reference::offset((p[0], p[1]));
    let mut sum = [0.0; 3];
    for j in 0..elevations {
        let el = -PI / 2.0 + (j as f64 + 0.5) * PI / elevations as f64;
        let (flat, up) = (math::cos(el), math::sin(el));
        let weight = flat * (PI / elevations as f64) * (TAU / azimuths as f64);
        for i in 0..azimuths {
            let az = (i as f64 + turn) * TAU / azimuths as f64;
            let d = [flat * math::cos(az), flat * math::sin(az), up];
            let l = radiance(scene, top, p, d);
            for c in 0..3 {
                sum[c] += l[c] * weight;
            }
        }
    }
    // Each lamp's light over its own cone, where no column or nearer lamp is in the way.
    for (k, lamp) in scene.lamps.iter().enumerate() {
        let (directions, omega) = lamp_cone(lamp, p, lamp_samples(azimuths, elevations));
        let weight = omega / directions.len() as f64;
        for d in directions {
            let t = hit(lamp, p, d).unwrap_or(0.0);
            let nearer = scene
                .lamps
                .iter()
                .enumerate()
                .any(|(j, other)| j != k && hit(other, p, d).is_some_and(|u| u < t));
            if !nearer && !blocked(scene, top, p, d, t) {
                for (s, l) in sum.iter_mut().zip(lamp.radiance) {
                    *s += l * weight;
                }
            }
        }
    }
    sum
}

/// The share of lamp `lamp` that `p` sees, 0 to 1: `samples` points spread evenly (a golden-
/// angle spiral) over the lamp's disc facing `p`, each tested for a column in the way.
pub fn visibility(scene: &HeightScene, p: [f64; 3], lamp: usize, samples: u32) -> f64 {
    let top = scene.tallest();
    let Lamp { center, radius, .. } = scene.lamps[lamp];
    let unit = |v: [f64; 3]| {
        let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        v.map(|x| x / length)
    };
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let w = unit([center[0] - p[0], center[1] - p[1], center[2] - p[2]]);
    let helper = if w[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let u = unit(cross(w, helper));
    let v = cross(w, u);
    let golden = PI * (3.0 - 5f64.sqrt());
    let mut seen = 0;
    for i in 0..samples {
        let rho = radius * ((i as f64 + 0.5) / samples as f64).sqrt();
        let (c, s) = (math::cos(i as f64 * golden), math::sin(i as f64 * golden));
        let q = [0, 1, 2].map(|k| center[k] + rho * (c * u[k] + s * v[k]));
        let to = [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
        let t = (to[0] * to[0] + to[1] * to[1] + to[2] * to[2]).sqrt();
        if !blocked(scene, top, p, to.map(|x| x / t), t) {
            seen += 1;
        }
    }
    seen as f64 / samples as f64
}
