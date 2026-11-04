//! The CPU reference for 3b-GI (`DECISIONS.md`, the "3b-GI M1" rows): a deterministic 2D path
//! tracer over a texel grid, checked against exact geometry and simple cases.

use engine_core::math;
use engine_testkit::gi_reference::{
    GiScene, Traced, emitters, fluence_at, gathered, reflecting, surface_normal, trace,
};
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

/// The arcs the union of `texels`' unit squares covers seen from `p` (outside them), merged:
/// each square spans the arc between its extreme corner angles. Angles near ±π aren't handled,
/// so the tests keep their texels away from the left of `p`.
fn arcs(texels: &[(u32, u32)], p: (f64, f64)) -> Vec<(f64, f64)> {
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
    let mut merged: Vec<(f64, f64)> = Vec::new();
    for (lo, hi) in arcs {
        match merged.last_mut() {
            Some(last) if lo <= last.1 => last.1 = last.1.max(hi),
            _ => merged.push((lo, hi)),
        }
    }
    merged
}

/// The angle the union of `texels`' unit squares subtends seen from `p`.
fn subtended(texels: &[(u32, u32)], p: (f64, f64)) -> f64 {
    arcs(texels, p).iter().map(|(lo, hi)| hi - lo).sum()
}

/// The angle of `emitters` seen from `p` past `blockers` (all nearer than the emitters).
fn visible(emitters: &[(u32, u32)], blockers: &[(u32, u32)], p: (f64, f64)) -> f64 {
    let hidden = arcs(blockers, p);
    arcs(emitters, p)
        .iter()
        .map(|&(lo, hi)| {
            let covered: f64 = hidden
                .iter()
                .map(|&(a, b)| (hi.min(b) - lo.max(a)).max(0.0))
                .sum();
            hi - lo - covered
        })
        .sum()
}

#[test]
fn a_disc_lights_a_point_by_exactly_the_angle_its_texels_subtend() {
    // The tracer against exact geometry (`DECISIONS.md`, "3b-GI M1, two corrections"): within
    // 0.2% from 8,192 rays. The continuous 2L·asin(R/d) is checked at R = 128 by `cargo xtask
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
    assert!(dark.converged && grey.converged);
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

/// A closed box `side` texels wide, walls `thick` texels thick of `albedo`, a light of radiance
/// 4 in the middle.
fn small_box(side: u32, thick: u32, albedo: f32) -> GiScene {
    let mut scene = GiScene::new((side, side));
    for y in 0..side {
        for x in 0..side {
            if x.min(y).min(side - 1 - x).min(side - 1 - y) < thick {
                let at = scene.index(x, y);
                scene.opacity[at] = [1.0; 3];
                scene.albedo[at] = [albedo; 3];
            }
        }
    }
    let at = scene.index(side / 2, side / 2);
    scene.emission[at] = [4.0; 3];
    scene.opacity[at] = [1.0; 3];
    scene
}

/// [`small_box`] 28 wide with one-texel walls, its light moved left, and a solid block 10×10
/// of `albedo` right of the middle, as `lit_wall`'s thick wall.
fn box_with_block(albedo: f32) -> GiScene {
    let mut scene = small_box(28, 1, albedo);
    let middle = scene.index(14, 14);
    scene.emission[middle] = [0.0; 3];
    scene.opacity[middle] = [0.0; 3];
    let at = scene.index(5, 14);
    scene.emission[at] = [4.0; 3];
    scene.opacity[at] = [1.0; 3];
    for y in 9..19 {
        for x in 14..24 {
            let at = scene.index(x, y);
            scene.opacity[at] = [1.0; 3];
            scene.albedo[at] = [albedo; 3];
        }
    }
    scene
}

/// The exact fixed point of the bounce with `rays` rays, reflected = a (direct + K reflected),
/// on the grey walls' first channel: what a wall texel gathers is linear in reflected light, so
/// K's columns come from lighting one wall texel at a time; the system is solved directly.
fn exact_reflected(scene: &GiScene, rays: u32) -> Vec<(usize, f64)> {
    let walls = reflecting(scene);
    let lights = emitters(scene);
    let m = walls.len();
    let zero = vec![[0.0; 3]; scene.opacity.len()];
    // What each wall texel gathers (reflected = albedo × gathered), linear in reflected light.
    let direct: Vec<f64> = walls
        .iter()
        .map(|&i| gathered(scene, &lights, Some(&zero), i, rays)[0])
        .collect();
    // Rows: (I − A K) x = A direct, augmented.
    let mut rows = vec![vec![0.0; m + 1]; m];
    for (r, &i) in walls.iter().enumerate() {
        let a = scene.albedo[i][0] as f64;
        rows[r][r] += 1.0;
        rows[r][m] = a * direct[r];
    }
    for (col, &j) in walls.iter().enumerate() {
        let mut unit = zero.clone();
        unit[j] = [1.0; 3];
        for (r, &i) in walls.iter().enumerate() {
            let k = gathered(scene, &lights, Some(&unit), i, rays)[0] - direct[r];
            rows[r][col] -= scene.albedo[i][0] as f64 * k;
        }
    }
    // Gaussian elimination with partial pivoting.
    for c in 0..m {
        let pivot = (c..m)
            .max_by(|&a, &b| rows[a][c].abs().total_cmp(&rows[b][c].abs()))
            .unwrap();
        rows.swap(c, pivot);
        let pivot_row = rows[c].clone();
        for (r, row) in rows.iter_mut().enumerate() {
            if r != c {
                let f = row[c] / pivot_row[c];
                for (v, p) in row[c..].iter_mut().zip(&pivot_row[c..]) {
                    *v -= f * p;
                }
            }
        }
    }
    walls
        .iter()
        .enumerate()
        .map(|(r, &i)| (i, rows[r][m] / rows[r][r]))
        .collect()
}

#[test]
fn bounce_reaches_the_exact_fixed_point_of_its_rays() {
    // `DECISIONS.md`, "3b-GI M1 step 3": with the geometric tail added, within 0.1% of the
    // directly solved fixed point, even at albedo 0.99 (about 690 plain passes). Thick walls'
    // inner texels, lit only through other wall texels, settle at their own rates: the series
    // stops on its remainder's size there (`lit_wall` never settled texel by texel).
    let scenes = [
        small_box(24, 1, 0.9),
        small_box(24, 1, 0.99),
        small_box(20, 3, 0.9),
        box_with_block(0.5),
    ];
    for scene in scenes {
        let albedo = scene.albedo[0][0];
        let traced = trace(&scene, 64);
        assert!(
            traced.converged,
            "albedo {albedo}: {} passes",
            traced.bounces
        );
        for (i, want) in exact_reflected(&scene, 64) {
            // Texels on the grid's edge facing only the black sky and buried texels stay 0.
            let got = traced.reflected[i][0];
            assert!(
                got == want || (got / want - 1.0).abs() <= 0.001,
                "albedo {albedo}, texel {i}: {got} against {want} after {} passes",
                traced.bounces
            );
        }
    }
}

#[test]
fn a_thick_wall_scene_converges_on_its_remainder() {
    // `lit_wall`'s 16-texel wall: its inner texels, lit only through other wall texels, never
    // settled texel by texel within MAX_BOUNCES, though each pass's added light had fallen to
    // about 1e-14 (`DECISIONS.md`, "3b-GI M1, stopping on the remainder"). Few rays suffice to
    // show it.
    let traced = trace(&engine_testkit::gi_scenes::lit_wall(), 32);
    assert!(traced.converged, "{} passes", traced.bounces);
}

#[test]
fn buried_texels_dont_reflect() {
    // `DECISIONS.md`, "3b-GI M1, after the first reference run": only occluding texels with a
    // free neighbour (of 8; outside the grid is the sky, so free) reflect. Walls 3 thick: x = 0
    // borders the grid's edge, x = 1 is buried, x = 2 faces the room.
    let scene = small_box(20, 3, 0.9);
    let list = reflecting(&scene);
    let at = |x, y| scene.index(x, y);
    assert!(list.contains(&at(0, 10)) && list.contains(&at(2, 10)));
    assert!(!list.contains(&at(1, 10)) && !list.contains(&at(1, 1)));
    let traced = trace(&scene, 64);
    assert_eq!(traced.reflected[at(1, 10)], [0.0; 3]);
    assert!(traced.reflected[at(2, 10)][0] > 0.0);
}

#[test]
fn a_sphere_room_converges() {
    // The white sphere's inner texels, lit only through other sphere texels, kept the bounce
    // from finishing in 64 passes before buried texels stopped reflecting.
    let scene =
        engine_testkit::gi_scenes::sphere_room(engine_testkit::gi_scenes::SphereLights::Orbit(0));
    let traced = trace(&scene, 32);
    assert!(traced.converged, "{} passes", traced.bounces);
}

#[test]
fn a_small_far_light_is_seen_at_its_exact_angle_with_few_rays() {
    // `DECISIONS.md`, "3b-GI M1, 2D emitter spans": direct light from a light shape is
    // integrated over the angle it spans, so a 2×2 light 130 texels off (0.015 rad, under one
    // grid step at 256 rays) still lights the point by its exact angle.
    let mut scene = GiScene::new((160, 40));
    let mut light = Vec::new();
    for (x, y) in [(150, 20), (151, 20), (150, 21), (151, 21)] {
        let i = scene.index(x, y);
        scene.emission[i] = [2.0; 3];
        scene.opacity[i] = [1.0; 3];
        light.push((x, y));
    }
    let p = (20.5, 20.5);
    let want = 2.0 * subtended(&light, p);
    let got = fluence_at(&scene, None, p, 256)[0];
    assert!((got / want - 1.0).abs() <= 1e-3, "{got} against {want}");
}

#[test]
fn a_lamp_seen_through_a_gap_lights_by_the_sliver_it_shows() {
    // A disc lamp behind a wall with a one-texel gap: the point sees a sliver of it, about
    // 0.02 rad. Against the exact visible angle of its texels past the wall's, within 0.5%.
    let mut scene = GiScene::new((140, 80));
    let lamp = disc(&mut scene, (120.0, 40.0), 6.0, 1.0);
    let mut wall = Vec::new();
    for y in (0..80).filter(|&y| y != 40) {
        for x in 70..73 {
            let i = scene.index(x, y);
            scene.opacity[i] = [1.0; 3];
            wall.push((x, y));
        }
    }
    let p = (20.5, 40.5);
    let want = visible(&lamp, &wall, p);
    assert!(want > 0.005 && want < 0.03, "a sliver: {want}");
    let got = fluence_at(&scene, None, p, 16384)[0];
    assert!((got / want - 1.0).abs() <= 0.005, "{got} against {want}");
}

#[test]
fn emitting_occluders_group_into_light_shapes() {
    // 8-connected groups of texels with opacity and emission; glows (no opacity) aren't shapes.
    let mut scene = GiScene::new((32, 32));
    disc(&mut scene, (8.0, 8.0), 3.0, 1.0);
    for (x, y) in [(20, 20), (21, 21), (25, 5)] {
        let i = scene.index(x, y);
        scene.emission[i] = [1.0; 3];
        scene.opacity[i] = [1.0; 3];
    }
    let glow = scene.index(28, 28);
    scene.emission[glow] = [1.0; 3];
    let shapes = emitters(&scene).shapes;
    let mut sizes: Vec<usize> = shapes.iter().map(|s| s.len()).collect();
    sizes.sort();
    assert_eq!(sizes.len(), 3, "the disc, a diagonal pair, a single texel");
    assert_eq!(sizes[..2], [1, 2]);
    assert!(shapes.iter().all(|s| !s.contains(&glow)));
}

#[test]
fn a_furnace_box_glows_at_e_over_one_minus_a() {
    // `DECISIONS.md`, "3b-GI M1, Lambertian walls": walls 2 thick that all emit E with albedo a
    // fill the box with radiance E / (1 − a), so the fluence inside is 2πE / (1 − a), within 1%.
    // Reflecting a·φ/2π from a full circle half of which faces into the wall gives E / (1 − a/2).
    for albedo in [0.5, 0.9] {
        let mut scene = small_box(24, 2, albedo);
        for i in 0..scene.opacity.len() {
            if scene.albedo[i][0] > 0.0 {
                scene.emission[i] = [1.0; 3];
            }
        }
        let middle = scene.index(12, 12);
        scene.emission[middle] = [0.0; 3];
        scene.opacity[middle] = [0.0; 3];
        let traced = trace(&scene, 128);
        assert!(traced.converged);
        let want = TAU / (1.0 - albedo as f64);
        for (x, y) in [(12, 12), (5, 9), (18, 4)] {
            let got = traced.fluence[traced.index(x, y)][0];
            assert!(
                (got / want - 1.0).abs() <= 0.01,
                "albedo {albedo} ({x}, {y}): {got} against {want}"
            );
        }
    }
}

#[test]
fn surface_normals_face_the_free_side() {
    // A box with walls 2 thick, and a one-texel wall standing free inside it.
    let mut scene = small_box(24, 2, 0.5);
    for y in 8..16 {
        let i = scene.index(12, y);
        scene.opacity[i] = [1.0; 3];
        scene.albedo[i] = [0.5; 3];
    }
    let normal = |x, y| surface_normal(&scene, scene.index(x, y));
    let close = |n: Option<(f64, f64)>, want: (f64, f64)| {
        n.is_some_and(|(a, b)| (a - want.0).abs() < 1e-12 && (b - want.1).abs() < 1e-12)
    };
    // The left wall's inner face points right, the top wall's down (y grows downward).
    assert!(close(normal(1, 12), (1.0, 0.0)), "{:?}", normal(1, 12));
    assert!(close(normal(12, 1), (0.0, 1.0)), "{:?}", normal(12, 1));
    // The inner corner points diagonally into the room.
    let h = std::f64::consts::FRAC_1_SQRT_2;
    assert!(close(normal(1, 1), (h, h)), "{:?}", normal(1, 1));
    // The grid's edge faces the sky outside; the free-standing wall is open on both sides.
    assert!(close(normal(0, 12), (-1.0, 0.0)), "{:?}", normal(0, 12));
    assert_eq!(normal(12, 12), None);
}

#[test]
fn a_wall_gathers_light_at_grazing_angles() {
    // A wall's gather starts at its surface, so light well off its normal isn't blocked by the wall's
    // own neighbouring texels: a disc lamp of radius r and radiance L at distance d, at angle θ off
    // the normal, gathers L × (r / d) × cos θ, the 2D Lambertian rule.
    use engine_testkit::gi_reference::{emitters, gathered};
    use engine_testkit::gi_scenes::{Paint, Shape, draw};
    let mut scene = GiScene::new((128, 128));
    let wall = Shape::Rect {
        center: (108.0, 64.0),
        size: (8.0, 120.0),
        angle: 0.0,
    };
    draw(&mut scene, &wall, &Paint::solid(0.5));
    let lamp = Shape::Disc {
        center: (70.0, 64.0),
        radius: 4.0,
    };
    draw(&mut scene, &lamp, &Paint::light([8.0; 3]));
    let found = emitters(&scene);
    for y in [64u32, 44, 24, 12] {
        let i = (y * 128 + 104) as usize;
        let got = gathered(&scene, &found, None, i, 2048)[0];
        // From the texel's middle on the surface: x = 104, y + 0.5.
        let (dx, dy) = (104.0 - 70.0, y as f64 + 0.5 - 64.0);
        let d2 = dx * dx + dy * dy;
        let want = 8.0 * 4.0 * dx / d2;
        assert!(
            (got - want).abs() < 0.12 * want,
            "y {y}: {got} against {want}"
        );
    }
}
