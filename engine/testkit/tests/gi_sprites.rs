//! Directional GI on sprites, the CPU reference (`DECISIONS.md`, "3b-GI M1 step 2b, directional
//! light on sprites"; `docs/design/2d-gi.md`, 6.1): radiance in 64 angle bins, six-way and
//! normal-map shading from them, and the sphere scenes.

use engine_core::math;
use engine_render::light::{LightSample, six_way_light};
use engine_testkit::gi_reference::{BINS, fluence_at, radiance_bins};
use engine_testkit::gi_scenes::{SphereLights, sphere_room};
use engine_testkit::gi_sprites::{
    self as sprites, SPHERE_TEXELS, normal_shade, read_point, six_way_shade, toward,
};
use std::f64::consts::{PI, TAU};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const ELEVATIONS: [f64; 3] = [0.0, 30.0, 60.0];

#[test]
fn the_bins_add_up_to_the_fluence() {
    let scene = sphere_room(SphereLights::Orbit(1));
    for p in [(30.5, 90.5), (64.5, 20.5), (100.25, 70.75)] {
        let bins = radiance_bins(&scene, None, p, 4);
        assert_eq!(bins.len(), BINS);
        let fluence = fluence_at(&scene, None, p, 4 * BINS as u32);
        for c in 0..3 {
            let sum: f64 = bins.iter().map(|b| b[c] * TAU / BINS as f64).sum();
            assert!(
                (sum - fluence[c]).abs() <= 1e-12 * fluence[c].max(1.0),
                "{p:?}: {sum} against {}",
                fluence[c]
            );
        }
    }
}

#[test]
fn one_bin_alone_shades_exactly_as_one_point_light_does() {
    for e in ELEVATIONS {
        let e = e.to_radians();
        for k in [0, 5, 16, 30, 47, 63] {
            let mut bins = vec![[0.0; 3]; BINS];
            bins[k] = [1.0, 0.5, 0.25];
            let d = toward(k, e);
            // `engine-render`'s six-way reference with one light of that direction.
            let sample = LightSample {
                undirected: [0.0; 3],
                color: [1.0; 3],
                intensity: 1.0,
                plus: d.map(|v| v.max(0.0) as f32),
                minus: d.map(|v| (-v).max(0.0) as f32),
            };
            for (x, y) in SPHERE_TEXELS {
                let (a, b) = sprites::sphere_maps(x, y);
                let want = six_way_light([0.0; 3], &sample, a, b);
                let got = six_way_shade(&bins, a, b, e);
                for c in 0..3 {
                    assert!(
                        (got[c] - want[c] as f64).abs() < 1e-6,
                        "bin {k} at ({x}, {y})"
                    );
                }
                let n = sprites::sphere_normal(x, y).unwrap();
                let lambert = (n[0] * d[0] + n[1] * d[1] + n[2] * d[2]).max(0.0);
                let got = normal_shade(&bins, n, e);
                assert!(got.iter().all(|g| (g - lambert).abs() < 1e-12));
            }
        }
    }
}

#[test]
fn even_light_shades_by_elevation() {
    // The same radiance in every bin: a face-on normal gets sin e of the flat light; a sideways
    // one cos e times the mean of max(0, cos θ) over the circle, 1/π.
    let bins = vec![[2.0; 3]; BINS];
    for e in ELEVATIONS {
        let e = e.to_radians();
        let face = normal_shade(&bins, [0.0, 0.0, 1.0], e)[0];
        assert!((face - math::sin(e)).abs() < 1e-12, "{face}");
        for n in [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0]] {
            let side = normal_shade(&bins, n, e)[0];
            assert!((side - math::cos(e) / PI).abs() < 1e-3, "{side}");
        }
    }
    // No light at all shades nothing.
    assert_eq!(
        normal_shade(&vec![[0.0; 3]; BINS], [0.0, 0.0, 1.0], 0.5),
        [0.0; 3]
    );
}

#[test]
fn the_sphere_scenes_hold_the_sphere_and_their_lights() {
    let lit = |s: &engine_testkit::gi_reference::GiScene| {
        let mut texels = Vec::new();
        for y in 0..s.size.1 {
            for x in 0..s.size.0 {
                if s.emission[s.index(x, y)][0] > 0.0 {
                    texels.push((x as f64 + 0.5, y as f64 + 0.5));
                }
            }
        }
        texels
    };
    let centroid = |t: &[(f64, f64)]| {
        let n = t.len() as f64;
        (
            t.iter().map(|p| p.0).sum::<f64>() / n,
            t.iter().map(|p| p.1).sum::<f64>() / n,
        )
    };
    let sphere = (0..32 * 32)
        .filter(|i| sprites::sphere_normal(i % 32, i / 32).is_some())
        .count();
    for k in 0..8 {
        let scene = sphere_room(SphereLights::Orbit(k));
        assert_eq!(scene.size, (128, 128));
        // The sphere: opaque, white, at the room's middle.
        let solid = (0..32 * 32)
            .filter(|i| {
                let at = scene.index(48 + i % 32, 48 + i / 32);
                scene.opacity[at] == [1.0; 3] && scene.albedo[at] == [1.0; 3]
            })
            .count();
        assert_eq!(solid, sphere);
        // The lamp 32 texels out at k × 45°, counted up from the right.
        let angle = (k as f64 * 45.0).to_radians();
        let want = (
            64.0 + 32.0 * math::cos(angle),
            64.0 - 32.0 * math::sin(angle),
        );
        let got = centroid(&lit(&scene));
        assert!(
            (got.0 - want.0).abs() < 0.5 && (got.1 - want.1).abs() < 0.5,
            "{k}: {got:?}"
        );
    }
    let both = lit(&sphere_room(SphereLights::Opposite));
    let (left, right): (Vec<_>, Vec<_>) = both.iter().partition(|p| p.0 < 64.0);
    assert!((centroid(&left).0 - 32.0).abs() < 0.5 && (centroid(&right).0 - 96.0).abs() < 0.5);
    let strip = lit(&sphere_room(SphereLights::Strip));
    let row = strip.iter().filter(|p| p.1 == strip[0].1).count();
    assert_eq!(row, 40);
    assert!(strip.iter().all(|p| p.1 < 48.0), "above the sphere");
}

#[test]
fn each_texel_reads_one_texel_past_the_surface_along_its_normal() {
    let scene = sphere_room(SphereLights::Opposite);
    for (x, y) in SPHERE_TEXELS {
        let p = read_point(x, y);
        let (dx, dy) = (p.0 - 64.0, p.1 - 64.0);
        let r = (dx * dx + dy * dy).sqrt();
        assert!((r - 17.0).abs() < 1e-12, "({x}, {y}) reads at radius {r}");
        // Along the texel's own direction from the middle.
        let (tx, ty) = (x as f64 + 0.5 - 16.0, y as f64 + 0.5 - 16.0);
        assert!((dx * ty - dy * tx).abs() < 1e-9 && dx * tx + dy * ty > 0.0);
        let at = scene.index(p.0.floor() as u32, p.1.floor() as u32);
        assert_eq!(
            scene.opacity[at], [0.0; 3],
            "({x}, {y}) reads in free space"
        );
    }
}

#[test]
fn a_lamp_on_the_right_lights_the_right_side() {
    let scene = sphere_room(SphereLights::Orbit(0));
    let shade = |(x, y): (u32, u32), e: f64| {
        let bins = radiance_bins(&scene, None, read_point(x, y), 4);
        let (a, b) = sprites::sphere_maps(x, y);
        let n = sprites::sphere_normal(x, y).unwrap();
        let flat = bins.iter().map(|b| b[0]).sum::<f64>();
        (
            flat,
            six_way_shade(&bins, a, b, e)[0],
            normal_shade(&bins, n, e)[0],
        )
    };
    let e = 30f64.to_radians();
    let (right_flat, right_six, right_normal) = shade((29, 16), e);
    let (left_flat, left_six, left_normal) = shade((3, 16), e);
    assert!(right_flat > 0.0 && right_six > 0.5 && right_normal > 0.5);
    // The left side faces away and reads its own, shaded edge: no direct light at all.
    assert_eq!((left_flat, left_six, left_normal), (0.0, 0.0, 0.0));
}
