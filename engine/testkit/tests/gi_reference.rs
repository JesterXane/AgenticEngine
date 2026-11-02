//! The CPU reference for 3b-GI (`DECISIONS.md`, the "3b-GI M1" rows): a deterministic 2D path
//! tracer over a texel grid, checked against exact geometry and simple cases.

use engine_core::math;
use engine_testkit::gi_reference::{GiScene, Traced, fluence_at, trace};
use std::f64::consts::{PI, TAU};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// An opaque disc of radiance `l`: the texels whose centers lie within `r` of `c`.
fn disc(scene: &mut GiScene, c: (f64, f64), r: f64, l: f32) -> Vec<(u32, u32)> {
    let (w, h) = scene.size;
    let mut texels = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (x as f64 + 0.5 - c.0, y as f64 + 0.5 - c.1);
            if dx * dx + dy * dy <= r * r {
                let i = scene.index(x, y);
                scene.emission[i] = [l; 3];
                scene.opacity[i] = [1.0; 3];
                texels.push((x, y));
            }
        }
    }
    texels
}

/// The angle the union of `texels`' unit squares subtends seen from `p` (outside them), from
/// each square's corners: each square spans the arc between its extreme corner angles, and the
/// arcs are merged.
fn subtended(texels: &[(u32, u32)], p: (f64, f64)) -> f64 {
    let mut arcs: Vec<(f64, f64)> = texels
        .iter()
        .map(|&(x, y)| {
            let corners = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)]
                .map(|(cx, cy)| math::atan2(y as f64 + cy - p.1, x as f64 + cx - p.0));
            // Unwrap around the square's middle so arcs crossing ±π stay whole.
            let mid = math::atan2(y as f64 + 0.5 - p.1, x as f64 + 0.5 - p.0);
            let unwrap = |a: f64| mid + (a - mid + PI).rem_euclid(TAU) - PI;
            let angles = corners.map(unwrap);
            let lo = angles.iter().cloned().fold(f64::INFINITY, f64::min);
            let hi = angles.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            (lo, hi)
        })
        .collect();
    arcs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut total = 0.0;
    let mut current = arcs[0];
    for &(lo, hi) in &arcs[1..] {
        if lo <= current.1 {
            current.1 = current.1.max(hi);
        } else {
            total += current.1 - current.0;
            current = (lo, hi);
        }
    }
    total + current.1 - current.0
}

#[test]
fn a_disc_lights_a_point_by_exactly_the_angle_its_texels_subtend() {
    // The tracer against exact geometry (`DECISIONS.md`, "3b-GI M1, two corrections"): within
    // 0.2% from 8,192 rays. The continuous 2L·asin(R/d) is checked at R = 64 by `cargo xtask
    // gi-reference` in release.
    let mut scene = GiScene::new((160, 160));
    let center = (80.0, 80.0);
    let l = 1.0;
    let texels = disc(&mut scene, center, 8.0, l as f32);
    for d in [16.0, 24.0, 32.0, 48.0, 64.0] {
        for (dx, dy) in [(1.0, 0.0), (0.0, -1.0), (0.6, 0.8)] {
            let p = (center.0 + dx * d, center.1 + dy * d);
            let got = fluence_at(&scene, None, p, 8192)[0];
            let want = l * subtended(&texels, p);
            let error = (got / want - 1.0).abs();
            assert!(
                error <= 0.002,
                "d {d} dir ({dx}, {dy}): {got} against {want}"
            );
        }
    }
}

#[test]
fn an_empty_scene_is_dark_and_the_sky_fills_every_direction() {
    let mut scene = GiScene::new((16, 16));
    assert_eq!(fluence_at(&scene, None, (8.5, 8.5), 256), [0.0; 3]);
    scene.sky = [0.5, 0.25, 0.0];
    let got = fluence_at(&scene, None, (8.5, 8.5), 256);
    for (g, s) in got.iter().zip([0.5, 0.25, 0.0]) {
        assert!((g - s * TAU).abs() <= 1e-9, "{got:?}");
    }
}

/// A ring of one-texel walls round the middle of a 32×32 grid, from texel 8 to 24.
fn ring(opacity: f32) -> GiScene {
    let mut scene = GiScene::new((32, 32));
    scene.sky = [1.0; 3];
    for i in 8..=24 {
        for (x, y) in [(i, 8), (i, 24), (8, i), (24, i)] {
            let at = scene.index(x, y);
            scene.opacity[at] = [opacity; 3];
        }
    }
    scene
}

#[test]
fn walls_pass_light_by_their_opacity_over_the_length_crossed() {
    // Opaque: the sky is shut out.
    assert_eq!(fluence_at(&ring(1.0), None, (16.5, 16.5), 512), [0.0; 3]);
    // Half transparent, per length (Beer–Lambert): from the middle a ray crosses a wall 1 texel
    // thick over 1 / max(|cos θ|, |sin θ|) texels, passing 0.5 to that power. Integrated here
    // independently of the tracer; the corners, where rays clip two walls, allow 1%.
    let n = 100_000;
    let want: f64 = (0..n)
        .map(|k| {
            let t = (k as f64 + 0.5) / n as f64 * TAU;
            let along = math::cos(t).abs().max(math::sin(t).abs());
            math::pow(0.5, 1.0 / along) * TAU / n as f64
        })
        .sum();
    let got = fluence_at(&ring(0.5), None, (16.5, 16.5), 4096)[0];
    assert!((got / want - 1.0).abs() <= 0.01, "{got} against {want}");
}

#[test]
fn a_glow_adds_light_without_shading_what_is_behind_it() {
    // An emitting, fully clear texel (α = 0) between a point and the sky.
    let mut scene = GiScene::new((32, 32));
    scene.sky = [1.0; 3];
    let alone = fluence_at(&scene, None, (8.5, 16.5), 1024)[0];
    for y in 12..21 {
        let at = scene.index(20, y);
        scene.emission[at] = [2.0; 3];
    }
    let lit = fluence_at(&scene, None, (8.5, 16.5), 1024)[0];
    assert!(lit > alone, "the glow adds light: {lit} against {alone}");
    // The same texels, clear and dark, change nothing.
    for y in 12..21 {
        let at = scene.index(20, y);
        scene.emission[at] = [0.0; 3];
    }
    assert_eq!(fluence_at(&scene, None, (8.5, 16.5), 1024)[0], alone);
}

#[test]
fn bounce_adds_light_converges_and_is_deterministic() {
    // A closed box with grey walls and a small light inside.
    let build = |albedo: f32| {
        let mut scene = GiScene::new((24, 24));
        for i in 0..24 {
            for (x, y) in [(i, 0), (i, 23), (0, i), (23, i)] {
                let at = scene.index(x, y);
                scene.opacity[at] = [1.0; 3];
                scene.albedo[at] = [albedo; 3];
            }
        }
        let at = scene.index(12, 12);
        scene.emission[at] = [4.0; 3];
        scene.opacity[at] = [1.0; 3];
        scene
    };
    let dark = trace(&build(0.0), 128);
    let grey = trace(&build(0.7), 128);
    let probe = |t: &Traced| t.fluence[t.index(6, 6)][0];
    assert!(probe(&grey) > probe(&dark) * 1.2, "bounce adds light");
    assert_eq!(dark.bounces, 1, "nothing to bounce off black walls");
    assert!(
        grey.bounces > 1 && grey.bounces < 64,
        "{} bounces",
        grey.bounces
    );
    // Each bounce adds less than the last: the total stays under the geometric bound.
    assert!(probe(&grey) < probe(&dark) / (1.0 - 0.7));
    let again = trace(&build(0.7), 128);
    assert_eq!(again.fluence, grey.fluence, "deterministic, bit for bit");
}
