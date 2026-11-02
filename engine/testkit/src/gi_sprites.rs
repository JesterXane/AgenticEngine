//! Directional GI on sprites, the CPU reference (`DECISIONS.md`, "3b-GI M1 step 2b, directional
//! light on sprites"; `docs/design/2d-gi.md`, 6.1).
//!
//! Each of [`BINS`] angle bins acts as one of `lit_mapped`'s lights: its weight is its share of
//! the fluence, per channel; its direction is the bin's, raised to an elevation e toward the
//! viewer. The shading is a ratio to the flat sprite's GI light: Σ weight × response, where the
//! response is `six_way_light`'s half-axis rule for six-way maps and max(0, n·d) for normal maps.
//!
//! The sphere is the six-way test's (`engine-render`'s `tests/common`): 32 texels, its normals
//! and maps painted the same way. It sits at the middle of [`crate::gi_scenes::sphere_room`] and
//! occludes, so its texels read GI one texel past its surface along their outward normal
//! (design 4.5).

use crate::gi_reference::BINS;
use engine_core::math;
use std::f64::consts::TAU;

/// The sphere's top left and middle in its room, and its radius, in texels.
pub const SPHERE_ORIGIN: (f64, f64) = (48.0, 48.0);
pub const SPHERE_CENTER: (f64, f64) = (64.0, 64.0);
pub const SPHERE_RADIUS: f64 = 16.0;

/// The sphere texels the six-way test reads (its 12 checks fall on these 5): the right edge,
/// the left edge, up the right side, the middle, and above the middle.
pub const SPHERE_TEXELS: [(u32, u32); 5] = [(29, 16), (3, 16), (26, 8), (16, 16), (16, 6)];

/// The direction toward bin `k`'s light at `elevation` radians: x right, y up, z toward the
/// viewer. The bin's nominal middle, (k + 0.5) / BINS of a turn, y down as the grid's.
pub fn toward(k: usize, elevation: f64) -> [f64; 3] {
    let theta = (k as f64 + 0.5) * TAU / BINS as f64;
    let flat = math::cos(elevation);
    [
        flat * math::cos(theta),
        -flat * math::sin(theta),
        math::sin(elevation),
    ]
}

/// Σ over bins of each bin's share of the light, per channel, times `response` of its
/// direction; nothing where there's no light.
fn shade(bins: &[[f64; 3]], elevation: f64, response: impl Fn([f64; 3]) -> f64) -> [f64; 3] {
    let mut out = [0.0; 3];
    for c in 0..3 {
        let total: f64 = bins.iter().map(|b| b[c]).sum();
        if total > 0.0 {
            out[c] = bins
                .iter()
                .enumerate()
                .map(|(k, b)| b[c] / total * response(toward(k, elevation)))
                .sum();
        }
    }
    out
}

/// A normal-mapped texel's light as a ratio to the flat sprite's: Lambert, max(0, n·d), per bin.
pub fn normal_shade(bins: &[[f64; 3]], n: [f64; 3], elevation: f64) -> [f64; 3] {
    shade(bins, elevation, |d| {
        (n[0] * d[0] + n[1] * d[1] + n[2] * d[2]).max(0.0)
    })
}

/// A six-way texel's light (maps `a` and `b`, as `six_way_light` takes them) as a ratio to the
/// flat sprite's: the half-axis rule per bin, max(n, 0)·max(d, 0) + max(−n, 0)·max(−d, 0),
/// mixed toward flat (1) by A's alpha.
pub fn six_way_shade(bins: &[[f64; 3]], a: [f32; 4], b: [f32; 4], elevation: f64) -> [f64; 3] {
    let n = engine_render::light::pseudo_normal(a, b).map(f64::from);
    let mapped = shade(bins, elevation, |d| {
        (0..3)
            .map(|i| n[i].max(0.0) * d[i].max(0.0) + (-n[i]).max(0.0) * (-d[i]).max(0.0))
            .sum()
    });
    let has_maps = a[3] as f64;
    mapped.map(|m| 1.0 + (m - 1.0) * has_maps)
}

/// The sphere's normal at texel (x, y): x right, y up, z toward the viewer; none outside its
/// disc.
pub fn sphere_normal(x: u32, y: u32) -> Option<[f64; 3]> {
    let nx = (x as f64 + 0.5 - 16.0) / 16.0;
    let ny = -(y as f64 + 0.5 - 16.0) / 16.0;
    let r = nx * nx + ny * ny;
    (r < 1.0).then(|| [nx, ny, (1.0 - r).sqrt()])
}

/// The sphere's six-way maps at texel (x, y) as the GPU samples them (8 bits a channel):
/// A (right, top, back, has maps), B (left, bottom, front, emissive).
pub fn sphere_maps(x: u32, y: u32) -> ([f32; 4], [f32; 4]) {
    let n = sphere_normal(x, y).unwrap_or([0.0, 0.0, 1.0]);
    let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as f32 / 255.0;
    (
        [byte(n[0]), byte(n[1]), byte(-n[2]), 1.0],
        [byte(-n[0]), byte(-n[1]), byte(n[2]), 0.0],
    )
}

/// Where the sphere's texel (x, y) reads GI: one texel past its surface along its outward
/// normal from the middle, in room texels.
pub fn read_point(x: u32, y: u32) -> (f64, f64) {
    let (cx, cy) = SPHERE_CENTER;
    let (dx, dy) = (
        SPHERE_ORIGIN.0 + x as f64 + 0.5 - cx,
        SPHERE_ORIGIN.1 + y as f64 + 0.5 - cy,
    );
    let length = (dx * dx + dy * dy).sqrt();
    let reach = SPHERE_RADIUS + 1.0;
    (cx + dx / length * reach, cy + dy / length * reach)
}
