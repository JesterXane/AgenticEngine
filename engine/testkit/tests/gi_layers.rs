//! The layered GI reference for parallax side-scrollers (`DECISIONS.md`, "3b-GI M1 step 2d";
//! `docs/design/2d-gi.md`, 4.7 and 6.3): layers as slabs in 3D, unit-cube texels, lamps as
//! spheres, the fluence split by source layer, direct light only.

use engine_testkit::gi_heights::Lamp;
use engine_testkit::gi_layers::{Layer, LayeredScene, fluence_at};
use engine_testkit::gi_reference::GiScene;
use engine_testkit::gi_scenes::{self as scenes, Shape};
use std::f64::consts::{PI, TAU};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// Empty layers 8 thick at `depths`, 96×96.
fn layered(depths: &[f64]) -> LayeredScene {
    let layers = depths
        .iter()
        .map(|&depth| Layer {
            depth,
            thickness: 8.0,
            grid: GiScene::new((96, 96)),
        })
        .collect();
    LayeredScene {
        size: (96, 96),
        layers,
        lamps: Vec::new(),
        sky: [0.0; 3],
    }
}

fn lamp(center: [f64; 3], radius: f64) -> Lamp {
    Lamp {
        center,
        radius,
        radiance: [1.0, 0.5, 0.25],
    }
}

#[test]
fn a_lamp_lights_its_own_layer_and_others_by_its_solid_angle() {
    // Nothing in the way: the fluence is the radiance times 2π(1 − √(1 − (r/D)²)) within 1%,
    // all of it from the lamp's layer.
    let mut scene = layered(&[32.0, 0.0]);
    scene.lamps.push((1, lamp([48.0, 48.0, 0.0], 3.0)));
    for p in [[60.5, 48.5, 0.0], [48.5, 30.5, 0.0], [52.5, 44.5, 32.0]] {
        let d2: f64 = (0..3)
            .map(|k| (p[k] - [48.0, 48.0, 0.0][k]) * (p[k] - [48.0, 48.0, 0.0][k]))
            .sum();
        let omega = TAU * (1.0 - (1.0 - 9.0 / d2).sqrt());
        let got = fluence_at(&scene, p, 512, 512);
        assert_eq!(got.by_layer[0], [0.0; 3]);
        assert_eq!(got.sky, [0.0; 3]);
        for (c, l) in [1.0, 0.5, 0.25].iter().enumerate() {
            let want = l * omega;
            let g = got.by_layer[1][c];
            assert!((g / want - 1.0).abs() <= 0.01, "{p:?}: {g} against {want}");
        }
    }
}

#[test]
fn the_sky_fills_every_direction() {
    let mut scene = layered(&[0.0]);
    scene.sky = [0.5, 0.25, 0.0];
    let got = fluence_at(&scene, [48.5, 48.5, 0.0], 64, 64);
    // Rays leaving the cards' extent see the sky; the empty card passes everything.
    for (g, s) in got.sky.iter().zip([0.5, 0.25, 0.0]) {
        assert!(
            (g - s * 4.0 * PI).abs() <= 1e-3 * s * 4.0 * PI + 1e-12,
            "{got:?}"
        );
    }
    assert_eq!(got.by_layer, vec![[0.0; 3]]);
}

#[test]
fn a_wall_in_a_layer_shadows_that_layer() {
    // What thin planes couldn't do: an opaque wall through the slab hides a lamp in it.
    let mut scene = layered(&[0.0]);
    scene.lamps.push((0, lamp([30.0, 48.0, 0.0], 3.0)));
    let p = [70.5, 48.5, 0.0];
    let open = fluence_at(&scene, p, 512, 256).by_layer[0][0];
    assert!(open > 0.0);
    let wall = Shape::Rect {
        center: (50.0, 48.0),
        size: (2.0, 30.0),
        angle: 0.0,
    };
    scenes::draw(&mut scene.layers[0].grid, &wall, &scenes::Paint::solid(0.5));
    assert_eq!(fluence_at(&scene, p, 512, 256).by_layer[0], [0.0; 3]);
}

/// The share of a lamp's light through a layer of `opacity` (per channel) between: the
/// fluence with the layer over the fluence without.
fn passed(mut scene: LayeredScene, p: [f64; 3], layer: usize, opacity: [f32; 3]) -> [f64; 3] {
    let open = fluence_at(&scene, p, 512, 512).total();
    for o in scene.layers[layer].grid.opacity.iter_mut() {
        *o = opacity;
    }
    let through = fluence_at(&scene, p, 512, 512).total();
    [0, 1, 2].map(|c| through[c] / open[c])
}

#[test]
fn a_texel_passes_one_minus_its_opacity_face_on_and_in_plane() {
    // Unit-cube texels (`DECISIONS.md`, "3b-GI M1 step 2d"): a card crossed face-on passes
    // (1 − α), not (1 − α)^8. A ray at θ from face-on crosses the card 8 thick over an optical
    // length √(1 + 64 tan²θ); the lamp straight ahead fills a cone up to asin(1/64), so the
    // share passed is (1 − α)^ℓ averaged over that cone (even in solid angle), integrated here
    // independently of the tracer, within 0.2%.
    let opacity = [0.5, 0.25, 0.75];
    let mut scene = layered(&[64.0, 32.0, 0.0]);
    scene.lamps.push((2, lamp([48.5, 48.5, 0.0], 1.0)));
    let got = passed(scene, [48.5, 48.5, 64.0], 1, opacity);
    let edge = (1.0 - 1.0 / (64.0f64 * 64.0)).sqrt();
    let n = 100_000;
    for c in 0..3 {
        let base = 1.0 - opacity[c] as f64;
        let want: f64 = (0..n)
            .map(|k| {
                let cos = 1.0 - (k as f64 + 0.5) / n as f64 * (1.0 - edge);
                let tan2 = (1.0 - cos * cos) / (cos * cos);
                engine_core::math::pow(base, (1.0 + 64.0 * tan2).sqrt()) / n as f64
            })
            .sum();
        assert!((want / base - 1.0).abs() < 0.01, "about face-on: {want}");
        assert!(
            (got[c] / want - 1.0).abs() <= 0.002,
            "face-on {c}: {got:?} against {want}"
        );
    }
    // In-plane, a wall one texel thick between the lamp and the point passes the same.
    let mut scene = layered(&[0.0]);
    scene.lamps.push((0, lamp([30.0, 48.0, 0.0], 1.5)));
    let p = [70.5, 48.5, 0.0];
    let open = fluence_at(&scene, p, 512, 512).total();
    for y in 0..96 {
        let i = scene.layers[0].grid.index(50, y);
        scene.layers[0].grid.opacity[i] = opacity;
    }
    let through = fluence_at(&scene, p, 512, 512).total();
    for c in 0..3 {
        let want = 1.0 - opacity[c] as f64;
        let got = through[c] / open[c];
        assert!(
            (got / want - 1.0).abs() <= 0.01,
            "in-plane {c}: {got} against {want}"
        );
    }
}

#[test]
fn the_diorama_holds_its_layers_and_lights_across_them() {
    let scene = scenes::layered_diorama();
    assert_eq!(scene.size, (128, 128));
    let depths: Vec<f64> = scene.layers.iter().map(|l| l.depth).collect();
    assert_eq!(depths, vec![64.0, 0.0, 64.0 / 1.2 - 64.0]);
    assert!(scene.layers.iter().all(|l| l.thickness == 8.0));
    assert_eq!(scene.lamps.len(), 1);
    assert_eq!(scene.lamps[0].0, scenes::PLAYFIELD);
    let at = |name: &str| {
        let (_, p) = scenes::LAYERED_RECEIVERS
            .iter()
            .find(|r| r.0 == name)
            .unwrap();
        fluence_at(&scene, *p, 256, 256)
    };
    let (bg, pf) = (scenes::BACKGROUND, scenes::PLAYFIELD);
    // The lamp lights its own layer near it, and its light reaches the other layers.
    let near = at("playfield near the lamp");
    assert!(near.by_layer[pf][0] > 0.0);
    assert!(
        near.by_layer[bg][2] > 0.0,
        "the background's glow reaches the playfield"
    );
    assert!(at("background behind the lamp").by_layer[pf][0] > 0.0);
    assert!(at("foreground leaf near the lamp").by_layer[pf][0] > 0.0);
    assert!(at("playfield ground").by_layer[pf][0] > 0.0);
    // A pillar hides the lamp from the point behind it, in its own layer.
    assert_eq!(at("playfield behind a pillar").by_layer[pf], [0.0; 3]);
    assert_eq!(scenes::LAYERED_RECEIVERS.len(), 6);
}

#[test]
fn a_far_small_lamp_is_exact_with_few_rays() {
    // As in the height-field reference: an unblocked lamp gives exactly L·Ω from its own cone,
    // in its layer and across empty layers, with a coarse grid of directions.
    let mut scene = layered(&[48.0, 0.0]);
    scene.lamps.push((1, lamp([20.0, 20.0, 0.0], 2.0)));
    for p in [[80.5, 70.5, 0.0], [70.5, 30.5, 48.0]] {
        let d2: f64 = (0..3)
            .map(|k| (p[k] - [20.0, 20.0, 0.0][k]) * (p[k] - [20.0, 20.0, 0.0][k]))
            .sum();
        let omega = TAU * (1.0 - (1.0 - 4.0 / d2).sqrt());
        let got = fluence_at(&scene, p, 32, 32).by_layer[1];
        for (c, l) in [1.0, 0.5, 0.25].iter().enumerate() {
            assert!((got[c] / (l * omega) - 1.0).abs() <= 1e-9, "{p:?}: {got:?}");
        }
    }
}
