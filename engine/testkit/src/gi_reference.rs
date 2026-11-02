//! The CPU reference for 3b-GI (`DECISIONS.md`, the "3b-GI M1" rows; `docs/design/2d-gi.md`,
//! section 2): a deterministic 2D path tracer over a texel grid, the same description the GPU's
//! input pass will make.
//!
//! Each texel has emission E, albedo a and opacity α, in linear light. A ray from a point marches
//! texel by texel (Amanatides and Woo's grid traversal), the starting texel skipped, and takes
//! the length ℓ it runs inside each (`DECISIONS.md`, "3b-GI M1, two corrections"):
//! - a texel with α > 0 passes (1 − α)^ℓ of the light behind it and adds its radiance (emission
//!   plus reflected light) times 1 − (1 − α)^ℓ, so an opaque texel shows exactly its radiance;
//!   opacity is per channel, so tinted glass passes tinted light;
//! - a glow (α = 0 in every channel) adds its emission × ℓ, light per unit length, and shades
//!   nothing;
//! - a ray leaving the grid sees the sky through what's left.
//!
//! Only occluding texels on a surface (a free neighbour of 8) reflect; buried ones stay dark.
//!
//! Fluence at a point is the radiance summed over the full circle of directions, sampled at
//! evenly spaced angles turned by a fixed offset for the point. An occluding texel reflects
//! a · (its incoming fluence) / 2π in every direction, iterated bounce by bounce until the added
//! light shrinks by a steady ratio, when the geometric rest of the series is added.

use std::f64::consts::TAU;

/// A GI scene as a texel grid, row by row from the top.
#[derive(Clone, Debug, PartialEq)]
pub struct GiScene {
    pub size: (u32, u32),
    /// Radiance each texel emits, linear RGB.
    pub emission: Vec<[f32; 3]>,
    /// The share of incoming light each occluding texel reflects, per channel.
    pub albedo: Vec<[f32; 3]>,
    /// 0 (clear) to 1 (opaque), per channel.
    pub opacity: Vec<[f32; 3]>,
    /// What rays leaving the grid see.
    pub sky: [f32; 3],
}

impl GiScene {
    /// A clear, dark grid with a black sky.
    pub fn new((w, h): (u32, u32)) -> GiScene {
        let n = w as usize * h as usize;
        GiScene {
            size: (w, h),
            emission: vec![[0.0; 3]; n],
            albedo: vec![[0.0; 3]; n],
            opacity: vec![[0.0; 3]; n],
            sky: [0.0; 3],
        }
    }

    pub fn index(&self, x: u32, y: u32) -> usize {
        y as usize * self.size.0 as usize + x as usize
    }
}

/// A traced scene: each texel's fluence at its center, each occluding texel's reflected
/// radiance, and how many bounce passes converged it.
#[derive(Clone, Debug, PartialEq)]
pub struct Traced {
    pub size: (u32, u32),
    pub fluence: Vec<[f64; 3]>,
    pub reflected: Vec<[f64; 3]>,
    pub bounces: u32,
    /// Whether the bounce settled before [`MAX_BOUNCES`] (always, with nothing to bounce off).
    pub converged: bool,
}

impl Traced {
    pub fn index(&self, x: u32, y: u32) -> usize {
        y as usize * self.size.0 as usize + x as usize
    }
}

/// The angle offset for a point, in [0, 1) of one step: a fixed hash of its texel, so
/// neighbours' directions don't line up.
pub(crate) fn offset((x, y): (f64, f64)) -> f64 {
    let v = 0.618_033_988_75 * x.floor() + 0.754_877_666_25 * y.floor();
    v - v.floor()
}

/// The radiance arriving at `p` from direction `theta`, the starting texel skipped.
fn radiance(
    scene: &GiScene,
    reflected: Option<&[[f64; 3]]>,
    p: (f64, f64),
    theta: f64,
) -> [f64; 3] {
    let (w, h) = (scene.size.0 as i64, scene.size.1 as i64);
    let (dx, dy) = (engine_core::math::cos(theta), engine_core::math::sin(theta));
    let (mut cx, mut cy) = (p.0.floor() as i64, p.1.floor() as i64);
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
    let (mut t_x, mut t_y) = (next(cx, p.0, dx), next(cy, p.1, dy));
    let (dt_x, dt_y) = (
        if dx == 0.0 {
            f64::INFINITY
        } else {
            (1.0 / dx).abs()
        },
        if dy == 0.0 {
            f64::INFINITY
        } else {
            (1.0 / dy).abs()
        },
    );
    let mut sum = [0.0f64; 3];
    let mut transmit = [1.0f64; 3];
    loop {
        // Into the next texel at `enter`, out of it at the nearer of the next boundaries.
        let enter = if t_x < t_y {
            cx += step_x;
            t_x += dt_x;
            t_x - dt_x
        } else {
            cy += step_y;
            t_y += dt_y;
            t_y - dt_y
        };
        let length = t_x.min(t_y) - enter;
        if cx < 0 || cy < 0 || cx >= w || cy >= h {
            for (c, s) in sum.iter_mut().enumerate() {
                *s += transmit[c] * scene.sky[c] as f64;
            }
            return sum;
        }
        let i = (cy * w + cx) as usize;
        let alpha = scene.opacity[i].map(f64::from);
        let emission = scene.emission[i].map(f64::from);
        if alpha.iter().any(|&a| a > 0.0) {
            let bounce = reflected.map_or([0.0; 3], |r| r[i]);
            for c in 0..3 {
                let pass = engine_core::math::pow(1.0 - alpha[c], length);
                sum[c] += transmit[c] * (emission[c] + bounce[c]) * (1.0 - pass);
                transmit[c] *= pass;
            }
        } else {
            for c in 0..3 {
                sum[c] += transmit[c] * emission[c] * length;
            }
        }
        if transmit.iter().all(|&t| t < 1e-9) {
            return sum;
        }
    }
}

/// The fluence at `p` (texel units, the grid's top left at 0, 0) from `rays` evenly spaced
/// directions, given each texel's reflected radiance (none: direct light only).
pub fn fluence_at(
    scene: &GiScene,
    reflected: Option<&[[f64; 3]]>,
    p: (f64, f64),
    rays: u32,
) -> [f64; 3] {
    let turn = offset(p);
    let weight = TAU / rays as f64;
    let mut sum = [0.0; 3];
    for k in 0..rays {
        let theta = (k as f64 + turn) * weight;
        let l = radiance(scene, reflected, p, theta);
        for c in 0..3 {
            sum[c] += l[c] * weight;
        }
    }
    sum
}

/// How many angle bins [`radiance_bins`] splits the circle into (`DECISIONS.md`, "3b-GI M1, the
/// scene set").
pub const BINS: usize = 64;

/// The mean radiance arriving at `p` within each of [`BINS`] equal arcs, bin k nominally
/// k / BINS to (k + 1) / BINS of a turn (angles as [`fluence_at`]'s, y down). Each bin takes
/// `rays_per_bin` of the rays [`fluence_at`] would cast with `rays_per_bin × BINS`, so the
/// bins times 2π / BINS add up to that fluence.
pub fn radiance_bins(
    scene: &GiScene,
    reflected: Option<&[[f64; 3]]>,
    p: (f64, f64),
    rays_per_bin: u32,
) -> Vec<[f64; 3]> {
    let rays = rays_per_bin * BINS as u32;
    let turn = offset(p);
    let step = TAU / rays as f64;
    let mut bins = vec![[0.0; 3]; BINS];
    for j in 0..rays {
        let l = radiance(scene, reflected, p, (j as f64 + turn) * step);
        let bin = &mut bins[(j / rays_per_bin) as usize];
        for c in 0..3 {
            bin[c] += l[c] / rays_per_bin as f64;
        }
    }
    bins
}

/// The texels that reflect light, in order: occluding (some opacity) with some albedo, and not
/// buried: at least one of the 8 neighbours is free (no opacity), outside the grid counting as
/// free, since it's the sky. Buried texels are never seen from open space, and lit only through
/// other wall texels they kept the bounce from finishing (`DECISIONS.md`, "3b-GI M1, after the
/// first reference run").
pub fn reflecting(scene: &GiScene) -> Vec<usize> {
    let (w, h) = (scene.size.0 as i64, scene.size.1 as i64);
    let occludes = |x: i64, y: i64| {
        x >= 0 && y >= 0 && x < w && y < h && scene.opacity[(y * w + x) as usize] != [0.0; 3]
    };
    (0..scene.opacity.len())
        .filter(|&i| {
            let (x, y) = (i as i64 % w, i as i64 / w);
            let surface = (-1..=1).any(|dy| (-1..=1).any(|dx| !occludes(x + dx, y + dy)));
            surface && occludes(x, y) && scene.albedo[i].iter().any(|&a| a > 0.0)
        })
        .collect()
}

/// A texel's center, in texel units.
pub fn texel_center(size: (u32, u32), i: usize) -> (f64, f64) {
    (
        (i as u32 % size.0) as f64 + 0.5,
        (i as u32 / size.0) as f64 + 0.5,
    )
}

/// The most bounce passes [`trace`] makes before giving up on converging.
pub const MAX_BOUNCES: u32 = 64;

/// Traces `scene` with `rays` directions a point: occluding texels' reflected light, bounce
/// by bounce until the added light shrinks by a steady ratio, in total and either in every
/// texel or with every texel's rest under 0.1% of its value; then with the geometric rest of
/// the series added once that estimate settles within 0.1%; then every texel's fluence at its
/// center.
pub fn trace(scene: &GiScene, rays: u32) -> Traced {
    let n = scene.opacity.len();
    let reflecting = reflecting(scene);
    let center = |i: usize| texel_center(scene.size, i);
    let mut reflected = vec![[0.0f64; 3]; n];
    let mut bounces = 1;
    let mut converged = reflecting.is_empty();
    if !reflecting.is_empty() {
        // Each pass adds the next bounce. Once the added light shrinks by a steady ratio r, the
        // rest is a geometric series: Δ·r / (1 − r) per texel (`DECISIONS.md`, "3b-GI M1
        // step 3").
        let (mut ratios, mut last_change, mut last_estimate) = (Vec::new(), 0.0, f64::NAN);
        let mut last_delta = vec![[0.0f64; 3]; n];
        for pass in 1..=MAX_BOUNCES {
            bounces = pass;
            let mut next = reflected.clone();
            for &i in &reflecting {
                let phi = fluence_at(scene, Some(&reflected), center(i), rays);
                for c in 0..3 {
                    next[i][c] = scene.albedo[i][c] as f64 * phi[c] / TAU;
                }
            }
            let change: f64 = reflecting
                .iter()
                .flat_map(|&i| (0..3).map(move |c| (i, c)))
                .map(|(i, c)| (next[i][c] - reflected[i][c]).abs())
                .sum();
            if change == 0.0 {
                reflected = next;
                converged = true;
                break;
            }
            if last_change > 0.0 {
                ratios.push(change / last_change);
            }
            let r = ratios.last().copied().unwrap_or(0.0);
            if r > 0.0 && r < 1.0 {
                let tail = r / (1.0 - r);
                let extrapolated: Vec<[f64; 3]> = (0..n)
                    .map(|i| [0, 1, 2].map(|c| next[i][c] + (next[i][c] - reflected[i][c]) * tail))
                    .collect();
                let estimate: f64 = reflecting.iter().flat_map(|&i| extrapolated[i]).sum();
                // The ratio is steady over 3 passes in total. Then either each texel's own
                // increments are steady too (the series' shape has settled) and the estimate
                // has, or what's left in every texel, |Δ|·r / (1 − r) with r the larger of the
                // total's ratio and its own, is under 0.1% of its value: inner texels of thick
                // walls, lit only through other wall texels, may never settle texel by texel
                // (`DECISIONS.md`, "3b-GI M1, stopping on the remainder"). Increments at
                // rounding noise, under 1e-12 of the value, count as done.
                let each = reflecting.iter().all(|&i| {
                    (0..3).all(|c| {
                        let (now, before) = (next[i][c] - reflected[i][c], last_delta[i][c]);
                        before.abs() < 1e-12 * last_change || (now / before / r - 1.0).abs() <= 0.01
                    })
                });
                let total_steady = ratios.len() >= 3
                    && ratios[ratios.len() - 3..]
                        .iter()
                        .all(|q| (q / r - 1.0).abs() <= 0.01);
                let small = reflecting.iter().all(|&i| {
                    (0..3).all(|c| {
                        let (now, before) = (next[i][c] - reflected[i][c], last_delta[i][c]);
                        let value = next[i][c].abs();
                        if now.abs() <= 1e-12 * value {
                            return true;
                        }
                        let own = if before == 0.0 {
                            1.0
                        } else {
                            (now / before).abs()
                        };
                        let bound = r.max(own);
                        bound < 1.0 && now.abs() * bound / (1.0 - bound) <= 0.001 * value
                    })
                });
                let settled = (estimate - last_estimate).abs() <= 0.001 * estimate;
                last_estimate = estimate;
                let steady = total_steady && ((each && settled) || small);
                if steady {
                    reflected = extrapolated;
                    converged = true;
                    break;
                }
            }
            for &i in &reflecting {
                last_delta[i] = [0, 1, 2].map(|c| next[i][c] - reflected[i][c]);
            }
            reflected = next;
            last_change = change;
        }
    }
    let fluence = (0..n)
        .map(|i| fluence_at(scene, Some(&reflected), center(i), rays))
        .collect();
    Traced {
        size: scene.size,
        fluence,
        reflected,
        bounces,
        converged,
    }
}
