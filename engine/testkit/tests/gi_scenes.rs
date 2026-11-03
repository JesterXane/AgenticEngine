//! 3b-GI's standard 2D scenes (`DECISIONS.md`, "3b-GI M1, the scene set" and "step 2 plan";
//! `docs/design/2d-gi.md`, sections 2 and 8.1), and the rasterizing that turns shapes into
//! texels as the engine will.

use engine_testkit::gi_reference::{GiScene, fluence_at};
use engine_testkit::gi_scenes::{self as scenes, Mode, Paint, Shape, coverage, draw};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn coverage_is_the_share_of_each_texel_a_shape_covers() {
    // A 4×2 rectangle on texel corners covers 8 texels fully.
    let rect = Shape::Rect {
        center: (8.0, 8.0),
        size: (4.0, 2.0),
        angle: 0.0,
    };
    let cover = coverage((16, 16), &rect);
    let full = cover.iter().filter(|&&c| c == 1.0).count();
    let total: f32 = cover.iter().sum();
    assert_eq!((full, total), (8, 8.0));
    // A disc's covered area is close to πr² (16×16 samples a texel).
    let disc = Shape::Disc {
        center: (16.0, 16.0),
        radius: 6.0,
    };
    let area: f32 = coverage((32, 32), &disc).iter().sum();
    let want = std::f32::consts::PI * 36.0;
    assert!((area - want).abs() / want < 0.01, "{area} against {want}");
}

#[test]
fn occluders_follow_the_decided_rule() {
    // `docs/design/2d-gi.md` 2.2: binary is opaque where coverage × alpha ≥ 0.5; fractional
    // keeps coverage × alpha; glows never occlude and emit by coverage.
    let half = Shape::Rect {
        center: (2.0, 2.0),
        size: (4.0, 1.0),
        angle: 0.0,
    };
    let paint = |mode, alpha| Paint {
        emission: [1.0, 0.5, 0.25],
        albedo: [0.5; 3],
        alpha,
        color: [1.0; 3],
        mode,
    };
    let mut scene = GiScene::new((4, 3));
    draw(&mut scene, &half, &paint(Mode::Binary, 1.0));
    // The rectangle covers half of rows 1 and 2: 0.5 × 1.0 reaches the threshold.
    assert_eq!(scene.opacity[scene.index(1, 1)], [1.0; 3]);
    assert_eq!(scene.emission[scene.index(1, 1)], [1.0, 0.5, 0.25]);
    let mut under = GiScene::new((4, 3));
    draw(&mut under, &half, &paint(Mode::Binary, 0.98));
    let i = under.index(1, 1);
    assert_eq!(under.opacity[i], [0.0; 3], "0.49 is under the threshold");
    let mut frac = GiScene::new((4, 3));
    draw(&mut frac, &half, &paint(Mode::Fractional, 0.8));
    let i = frac.index(1, 1);
    assert!(frac.opacity[i].iter().all(|o| (o - 0.4).abs() < 1e-6));
    assert_eq!(frac.albedo[i], [0.5; 3]);
    let mut glow = GiScene::new((4, 3));
    draw(&mut glow, &half, &paint(Mode::Glow, 1.0));
    let i = glow.index(1, 1);
    assert_eq!(glow.opacity[i], [0.0; 3]);
    assert_eq!(glow.emission[i], [0.5, 0.25, 0.125]);
}

/// The fluence at `p` from direct light only, few rays (enough for the checks here).
fn direct(scene: &GiScene, p: (f64, f64)) -> f64 {
    fluence_at(scene, None, p, 512)[0]
}

#[test]
fn every_scene_is_its_decided_size_and_closed_scenes_keep_the_sky_out() {
    let sized = [
        ("closed box", scenes::closed_box(0.9), 128),
        ("thin wall", scenes::thin_wall(2.0, 0.25, 30.0), 128),
        ("ringing probe", scenes::ringing_probe(), 256),
        ("small lights", scenes::small_lights(100), 128),
        ("area lights", scenes::area_lights(), 128),
        ("dense occluders", scenes::dense_occluders(), 128),
        ("bleed box", scenes::bleed_box(true), 128),
        ("switch", scenes::switch_room(true), 128),
        ("lit wall", scenes::lit_wall(), 128),
        ("entry", scenes::light_entry((-40.0, 64.0)), 128),
    ];
    for (name, scene, side) in sized {
        assert_eq!(scene.size, (side, side), "{name}");
        // Every scene is inside walls: with the sky lit, the middle sees none of it.
        let mut skylit = scene.clone();
        skylit.sky = [1.0; 3];
        let mid = (side as f64 / 2.0 + 0.5, side as f64 / 2.0 + 0.5);
        let open = direct(&skylit, mid) - direct(&scene, mid);
        assert!(
            open.abs() < 1e-9,
            "{name}: the sky reaches the middle ({open})"
        );
    }
}

#[test]
fn the_scenes_hold_what_their_tests_need() {
    // The closed box's walls carry the albedo asked for.
    let boxed = scenes::closed_box(0.99);
    assert_eq!(boxed.albedo[boxed.index(0, 64)], [0.99; 3]);
    // Small lights: as many emitting texels as asked, each alone.
    for n in [1, 10, 1000] {
        let lights = scenes::small_lights(n);
        let lit = lights.emission.iter().filter(|e| e[0] > 0.0).count();
        assert_eq!(lit, n, "{n} lights");
    }
    // The bleed box: the light doesn't reach the white wall's face directly; the red wall has
    // the grey wall's luminance when made grey.
    let red = scenes::bleed_box(true);
    assert!(
        direct(&red, scenes::BLEED_WHITE_FACE) < 1e-9,
        "the white wall is shaded"
    );
    let grey = scenes::bleed_box(false);
    let lum = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let red_at = red.index(scenes::BLEED_RED_TEXEL.0, scenes::BLEED_RED_TEXEL.1);
    let (red_albedo, grey_albedo) = (red.albedo[red_at], grey.albedo[red_at]);
    assert!(red_albedo[0] > red_albedo[1] * 4.0);
    assert!((lum(red_albedo) - lum(grey_albedo)).abs() < 1e-6);
    assert_eq!(grey_albedo[0], grey_albedo[1]);
    // The switch: the same room, its light on or off.
    let (on, off) = (scenes::switch_room(true), scenes::switch_room(false));
    assert_eq!(on.opacity, off.opacity);
    assert!(on.emission.iter().any(|e| e[0] > 0.0));
    assert!(off.emission.iter().all(|e| e[0] == 0.0));
    // A thin wall's light is on its left; behind the wall it's dark, without the wall bright.
    let walled = scenes::thin_wall(2.0, 0.0, 0.0);
    let open = scenes::thin_wall(0.0, 0.0, 0.0);
    let behind = scenes::THIN_WALL_PROBE;
    assert!(direct(&walled, behind) < direct(&open, behind) * 0.01);
    assert!(direct(&open, behind) > 0.0);
}

#[test]
fn the_occluder_set_shows_each_rule() {
    // Soft-edged rock: binary is opaque out to where its alpha falls under half; fractional
    // fades with it.
    let binary = scenes::soft_rock(Mode::Binary);
    let fractional = scenes::soft_rock(Mode::Fractional);
    let opaque = |s: &GiScene| s.opacity.iter().filter(|o| o[0] == 1.0).count();
    let partial = |s: &GiScene| {
        s.opacity
            .iter()
            .filter(|o| o[0] > 0.0 && o[0] < 1.0)
            .count()
    };
    assert!(opaque(&binary) > 0 && partial(&binary) == 0);
    assert!(partial(&fractional) > 0);
    // A glow over a wall: the glow's texels emit and don't occlude.
    let glow = scenes::glow_over_wall();
    let emits_clear = glow.emission.iter().zip(&glow.opacity);
    assert!(emits_clear.clone().any(|(e, o)| e[0] > 0.0 && o[0] == 0.0));
    // Glass at alpha 0.5, tinted: binary is opaque; fractional passes half the light in the
    // glass's color (opacity 1 − 0.5 × color per channel).
    let glass_b = scenes::glass(Mode::Binary);
    let glass_f = scenes::glass(Mode::Fractional);
    let at = glass_b.index(scenes::GLASS_TEXEL.0, scenes::GLASS_TEXEL.1);
    assert_eq!(glass_b.opacity[at], [1.0; 3]);
    // Transmittance (1 − a) × mix(1, color, a) at a = 0.5 (`DECISIONS.md`, "3b-GI M2, the
    // continuous tint rule").
    let want = scenes::GLASS_COLOR.map(|t| 1.0 - 0.5 * (0.5 + 0.5 * t));
    for (o, w) in glass_f.opacity[at].iter().zip(want) {
        assert!((o - w).abs() < 1e-6, "{:?}", glass_f.opacity[at]);
    }
    // At the threshold: alpha 0.5 occludes, 0.49 doesn't.
    let on = scenes::threshold(0.5);
    let off = scenes::threshold(0.49);
    let t = on.index(scenes::THRESHOLD_TEXEL.0, scenes::THRESHOLD_TEXEL.1);
    assert_eq!((on.opacity[t], off.opacity[t]), ([1.0; 3], [0.0; 3]));
}

#[test]
fn glass_casts_a_shadow_in_its_own_color() {
    // `DECISIONS.md`, "3b-GI, tinted transmission" and "glass depth": a fractional pane 2 texels
    // thick at alpha 0.5 passes (0.5 × color)² per channel along its normal; the lamp is far
    // enough that its rays cross within 0.1% of 2 texels. Binary glass passes nothing.
    let probe = scenes::GLASS_PROBE;
    let open = fluence_at(&scenes::occluder_room(), None, probe, 2048);
    let through = fluence_at(&scenes::glass(Mode::Fractional), None, probe, 2048);
    for c in 0..3 {
        let per_texel = 0.5 * (0.5 + 0.5 * scenes::GLASS_COLOR[c] as f64);
        let want = engine_core::math::pow(per_texel, 2.0);
        let got = through[c] / open[c];
        assert!(
            (got / want - 1.0).abs() < 0.01,
            "channel {c}: {got} against {want}"
        );
    }
    let blocked = fluence_at(&scenes::glass(Mode::Binary), None, probe, 2048);
    assert_eq!(blocked, [0.0; 3]);
}
