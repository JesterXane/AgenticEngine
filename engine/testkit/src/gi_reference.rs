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
//! a · (½ ∫ L·max(0, cos to its surface normal)) in every direction, the 2D Lambertian rule
//! (a · φ / 2π where it's open on opposite sides), iterated bounce by bounce until the added
//! light shrinks by a steady ratio, when the geometric rest of the series is added.

use std::f64::consts::{PI, TAU};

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

/// Which light a ray gathers.
#[derive(Clone, Copy)]
enum Light<'a> {
    /// Reflected light, glows and the sky: light shapes' emission comes from their spans.
    Grid,
    /// Only the emission of light shape `k` (a sample of its span).
    Shape(&'a Emitters, u32),
}

/// The radiance arriving at `p` from direction `theta`, the starting texel skipped.
fn radiance(
    scene: &GiScene,
    reflected: Option<&[[f64; 3]]>,
    p: (f64, f64),
    theta: f64,
    light: Light,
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
        let grid = matches!(light, Light::Grid);
        if cx < 0 || cy < 0 || cx >= w || cy >= h {
            if grid {
                for (c, s) in sum.iter_mut().enumerate() {
                    *s += transmit[c] * scene.sky[c] as f64;
                }
            }
            return sum;
        }
        let i = (cy * w + cx) as usize;
        let alpha = scene.opacity[i].map(f64::from);
        if alpha.iter().any(|&a| a > 0.0) {
            // An occluder shows its reflected light to the grid, and its emission, if it's
            // in a light shape, to that shape's samples.
            let shown = match light {
                Light::Grid => reflected.map_or([0.0; 3], |r| r[i]),
                Light::Shape(e, k) if e.id[i] == Some(k) => scene.emission[i].map(f64::from),
                Light::Shape(..) => [0.0; 3],
            };
            for c in 0..3 {
                let pass = engine_core::math::pow(1.0 - alpha[c], length);
                sum[c] += transmit[c] * shown[c] * (1.0 - pass);
                transmit[c] *= pass;
            }
        } else if grid {
            let emission = scene.emission[i].map(f64::from);
            for c in 0..3 {
                sum[c] += transmit[c] * emission[c] * length;
            }
        }
        if transmit.iter().all(|&t| t < 1e-9) {
            return sum;
        }
    }
}

/// The angles light shape `shape` spans seen from `p`: its start and width. The whole circle
/// if `p` is in one of its texels or it spans half a turn or more.
fn span(scene: &GiScene, shape: &[usize], p: (f64, f64)) -> (f64, f64) {
    let w = scene.size.0 as usize;
    let at = |i: usize| ((i % w) as f64, (i / w) as f64);
    let inside = shape.iter().any(|&i| at(i) == (p.0.floor(), p.1.floor()));
    let (x0, y0) = at(shape[0]);
    let reference = engine_core::math::atan2(y0 + 0.5 - p.1, x0 + 0.5 - p.0);
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for &i in shape {
        let (x, y) = at(i);
        for (cx, cy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let a = engine_core::math::atan2(y + cy - p.1, x + cx - p.0);
            let a = reference + (a - reference + PI).rem_euclid(TAU) - PI;
            lo = lo.min(a);
            hi = hi.max(a);
        }
    }
    if inside || hi - lo >= PI {
        (0.0, TAU)
    } else {
        (lo, hi - lo)
    }
}

/// How many samples a span of `width` radians gets, against `rays` grid rays a turn: 16 times
/// the grid's density, at least 8, at most 16 × `rays`.
fn span_samples(width: f64, rays: u32) -> u32 {
    let n = (16.0 * rays as f64 * width / TAU).ceil() as u32;
    n.clamp(8, 16 * rays)
}

/// Calls `add(theta, radiance, weight)` for every ray of the fluence at `p`: `rays` evenly
/// spaced directions for reflected light, glows and the sky, and each light shape's span
/// sampled for its emission (`DECISIONS.md`, "3b-GI M1, 2D emitter spans"). Angles are turned
/// by the point's fixed offset.
fn each_ray(
    scene: &GiScene,
    emitters: &Emitters,
    reflected: Option<&[[f64; 3]]>,
    p: (f64, f64),
    rays: u32,
    mut add: impl FnMut(f64, [f64; 3], f64),
) {
    let turn = offset(p);
    let step = TAU / rays as f64;
    for k in 0..rays {
        let theta = (k as f64 + turn) * step;
        add(
            theta,
            radiance(scene, reflected, p, theta, Light::Grid),
            step,
        );
    }
    for (k, shape) in emitters.shapes.iter().enumerate() {
        let (start, width) = span(scene, shape, p);
        let n = span_samples(width, rays);
        let weight = width / n as f64;
        for j in 0..n {
            let theta = start + (j as f64 + turn) * weight;
            let light = Light::Shape(emitters, k as u32);
            add(theta, radiance(scene, reflected, p, theta, light), weight);
        }
    }
}

/// The fluence at `p` (texel units, the grid's top left at 0, 0) from `rays` evenly spaced
/// directions, given each texel's reflected radiance (none: direct light only); light shapes'
/// emission over their spans.
pub fn fluence_at(
    scene: &GiScene,
    reflected: Option<&[[f64; 3]]>,
    p: (f64, f64),
    rays: u32,
) -> [f64; 3] {
    fluence_with(scene, &emitters(scene), reflected, p, rays)
}

/// [`fluence_at`] with the scene's light shapes found once ([`emitters`]).
pub fn fluence_with(
    scene: &GiScene,
    emitters: &Emitters,
    reflected: Option<&[[f64; 3]]>,
    p: (f64, f64),
    rays: u32,
) -> [f64; 3] {
    let mut sum = [0.0; 3];
    each_ray(scene, emitters, reflected, p, rays, |_, l, weight| {
        for c in 0..3 {
            sum[c] += l[c] * weight;
        }
    });
    sum
}

/// The outward normal of occluding texel `i`, in the grid's directions (y down): the unit
/// vectors toward its free neighbours (of 8; outside the grid counts as free) summed and
/// normalized. None where they cancel, a texel open on opposite sides (`DECISIONS.md`, "3b-GI
/// M1, Lambertian walls").
pub fn surface_normal(scene: &GiScene, i: usize) -> Option<(f64, f64)> {
    let (w, h) = (scene.size.0 as i64, scene.size.1 as i64);
    let (x, y) = (i as i64 % w, i as i64 / w);
    let free = |x: i64, y: i64| {
        x < 0 || y < 0 || x >= w || y >= h || scene.opacity[(y * w + x) as usize] == [0.0; 3]
    };
    let (mut nx, mut ny) = (0.0, 0.0);
    for (dx, dy) in (-1i64..=1).flat_map(|dy| (-1i64..=1).map(move |dx| (dx, dy))) {
        if (dx, dy) != (0, 0) && free(x + dx, y + dy) {
            let length = ((dx * dx + dy * dy) as f64).sqrt();
            nx += dx as f64 / length;
            ny += dy as f64 / length;
        }
    }
    let length = (nx * nx + ny * ny).sqrt();
    (length > 1e-9).then(|| (nx / length, ny / length))
}

/// What reflecting texel `i` gathers, so that it reflects albedo × this (`DECISIONS.md`,
/// "3b-GI M1, Lambertian walls"): with a surface normal n, the 2D Lambertian rule,
/// ½ ∫ L·max(0, cos(θ − n)) dθ, which is L under even light L; open on opposite sides, the
/// mean over the full circle, φ / 2π. From the same rays as [`fluence_at`], starting at the texel's
/// surface.
pub fn gathered(
    scene: &GiScene,
    emitters: &Emitters,
    reflected: Option<&[[f64; 3]]>,
    i: usize,
    rays: u32,
) -> [f64; 3] {
    let p = texel_center(scene.size, i);
    let Some((nx, ny)) = surface_normal(scene, i) else {
        return fluence_with(scene, emitters, reflected, p, rays).map(|v| v / TAU);
    };
    // From the surface: rays from the texel's middle would cross its neighbours first, and light
    // over 45° off the normal would never arrive.
    let out = (0.5 + 1e-6) / nx.abs().max(ny.abs());
    let p = (p.0 + nx * out, p.1 + ny * out);
    let mut sum = [0.0; 3];
    each_ray(scene, emitters, reflected, p, rays, |theta, l, weight| {
        let cos = engine_core::math::cos(theta) * nx + engine_core::math::sin(theta) * ny;
        if cos > 0.0 {
            for c in 0..3 {
                sum[c] += l[c] * weight * cos / 2.0;
            }
        }
    });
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
    let width = TAU / BINS as f64;
    let mut bins = vec![[0.0; 3]; BINS];
    each_ray(
        scene,
        &emitters(scene),
        reflected,
        p,
        rays,
        |theta, l, weight| {
            let k = ((theta.rem_euclid(TAU) / width) as usize).min(BINS - 1);
            for c in 0..3 {
                bins[k][c] += l[c] * weight / width;
            }
        },
    );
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

/// The scene's light shapes: 8-connected groups of emitting occluder texels (some opacity and
/// some emission), each a list of texels; `id` gives each texel's shape, if any (`DECISIONS.md`,
/// "3b-GI M1, 2D emitter spans"). Glows (no opacity) aren't shapes.
#[derive(Clone, Debug, PartialEq)]
pub struct Emitters {
    pub shapes: Vec<Vec<usize>>,
    pub id: Vec<Option<u32>>,
}

/// Finds `scene`'s light shapes.
pub fn emitters(scene: &GiScene) -> Emitters {
    let (w, h) = (scene.size.0 as i64, scene.size.1 as i64);
    let emits = |i: usize| {
        scene.opacity[i].iter().any(|&o| o > 0.0) && scene.emission[i].iter().any(|&e| e > 0.0)
    };
    let mut id = vec![None; scene.opacity.len()];
    let mut shapes = Vec::new();
    for first in 0..scene.opacity.len() {
        if id[first].is_some() || !emits(first) {
            continue;
        }
        let k = shapes.len() as u32;
        let (mut shape, mut stack) = (Vec::new(), vec![first]);
        id[first] = Some(k);
        while let Some(i) = stack.pop() {
            shape.push(i);
            let (x, y) = (i as i64 % w, i as i64 / w);
            for (dx, dy) in (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy))) {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= w || ny >= h {
                    continue;
                }
                let j = (ny * w + nx) as usize;
                if id[j].is_none() && emits(j) {
                    id[j] = Some(k);
                    stack.push(j);
                }
            }
        }
        shape.sort();
        shapes.push(shape);
    }
    Emitters { shapes, id }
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
    let lights = emitters(scene);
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
                let g = gathered(scene, &lights, Some(&reflected), i, rays);
                for c in 0..3 {
                    next[i][c] = scene.albedo[i][c] as f64 * g[c];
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
                        before.abs() < 1e-12 * last_change
                            || (now / before / r - 1.0).abs() <= 0.005
                    })
                });
                let total_steady = ratios.len() >= 3
                    && ratios[ratios.len() - 3..]
                        .iter()
                        .all(|q| (q / r - 1.0).abs() <= 0.005);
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
                let settled = (estimate - last_estimate).abs() <= 0.0005 * estimate;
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
        .map(|i| fluence_with(scene, &lights, Some(&reflected), center(i), rays))
        .collect();
    Traced {
        size: scene.size,
        fluence,
        reflected,
        bounces,
        converged,
    }
}
