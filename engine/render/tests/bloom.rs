//! Bloom (`DECISIONS.md`, "Bloom"): its settings and their blending, layer groups' bloom
//! amounts, Flick's soft threshold, the Karis weight, the mip chain's sizes and the filters'
//! weights.

use engine_render::bloom::{
    Bloom, DOWNSAMPLE_WEIGHTS, TENT_WEIGHTS, karis_weight, mip_sizes, prefilter,
};
use engine_render::groups::{LayerGroup, validate};
use engine_render::scene::Scene;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn bloom_is_off_by_default_and_checked() {
    assert!(!Bloom::OFF.is_on());
    assert_eq!(Scene::default().bloom(), Bloom::OFF);
    let on = Bloom::new(0.5, 1.0);
    assert!(on.is_on());
    assert_eq!((on.soft, on.mips, on.radius), (0.5, 6, 0.005));
    assert!(on.check().is_ok());
    let bad = |b: Bloom, word: &str| {
        let e = b.check().unwrap_err();
        assert!(e.contains(word), "{e}");
    };
    bad(
        Bloom {
            strength: 1.5,
            ..on
        },
        "strength",
    );
    bad(
        Bloom {
            threshold: -1.0,
            ..on
        },
        "threshold",
    );
    bad(Bloom { soft: 2.0, ..on }, "soft");
    bad(Bloom { mips: 0, ..on }, "mips");
    bad(Bloom { mips: 9, ..on }, "mips");
    bad(Bloom { radius: 0.0, ..on }, "radius");
    bad(
        Bloom {
            radius: f64::NAN,
            ..on
        },
        "radius",
    );
}

#[test]
fn the_scene_blends_bloom_between_steps_and_cuts_its_mips() {
    let mut scene = Scene::default();
    assert!(
        scene
            .set_bloom(Bloom {
                strength: 2.0,
                ..Bloom::OFF
            })
            .is_err()
    );
    scene.teleport_bloom(Bloom::new(0.0, 1.0)).unwrap();
    scene.begin_step();
    scene
        .set_bloom(Bloom {
            mips: 4,
            ..Bloom::new(0.5, 3.0)
        })
        .unwrap();
    let frame = scene.frame(0.5, (10.0, 10.0));
    assert_eq!(frame.bloom.strength, 0.25);
    assert_eq!(frame.bloom.threshold, 2.0);
    assert_eq!(frame.bloom.mips, 4, "the current step's");
    scene.teleport_bloom(Bloom::new(0.1, 1.0)).unwrap();
    assert_eq!(scene.frame(0.5, (10.0, 10.0)).bloom, Bloom::new(0.1, 1.0));
}

#[test]
fn a_groups_bloom_amount_is_checked() {
    let group = LayerGroup::new(0..=1);
    assert_eq!(group.bloom, 1.0);
    for amount in [-0.1, 1.1, f64::NAN] {
        let g = LayerGroup {
            bloom: amount,
            ..group.clone()
        };
        assert!(validate(&[g]).unwrap_err().contains("bloom"), "{amount}");
    }
}

#[test]
fn the_soft_threshold_is_flicks_curve() {
    // Catlike Coding, "Bloom": knee = t * soft; s = clamp(b - t + knee, 0, 2 knee)^2 / (4 knee);
    // contribution = max(s, b - t) / b, with b the largest component.
    let flick = |c: [f32; 3], t: f32, soft: f32| {
        let b = c[0].max(c[1]).max(c[2]);
        let knee = t * soft;
        let s = (b - t + knee).clamp(0.0, 2.0 * knee);
        let s = s * s / (4.0 * knee + 0.00001);
        let k = s.max(b - t) / b.max(0.00001);
        c.map(|v| v * k)
    };
    for c in [
        [2.0, 1.0, 0.5],
        [0.9, 0.2, 0.1],
        [0.4, 0.4, 0.4],
        [5.0, 5.0, 5.0],
        [0.0; 3],
    ] {
        for (t, soft) in [(1.0, 0.5), (1.0, 0.0), (0.5, 1.0)] {
            let got = prefilter(c, t, soft);
            let want = flick(c, t, soft);
            assert!(
                (0..3).all(|i| (got[i] - want[i]).abs() < 1e-5),
                "{c:?} {t} {soft}"
            );
        }
    }
    assert_eq!(
        prefilter([0.5, 0.25, 0.0], 0.0, 0.5),
        [0.5, 0.25, 0.0],
        "threshold 0 keeps all"
    );
    assert_eq!(
        prefilter([0.5, 0.5, 0.5], 1.0, 0.0),
        [0.0; 3],
        "below a hard threshold"
    );
}

#[test]
fn the_karis_weight_tames_bright_texels() {
    assert_eq!(karis_weight([0.0; 3]), 1.0);
    assert!(karis_weight([10.0; 3]) < karis_weight([1.0; 3]));
    // 1 / (1 + luma), Rec. 709 luma of linear color.
    let w = karis_weight([1.0, 0.0, 0.0]);
    assert!((w - 1.0 / 1.2126).abs() < 1e-6, "{w}");
}

#[test]
fn the_chain_halves_from_half_resolution_and_stops_at_one_texel() {
    assert_eq!(
        mip_sizes((128, 72), 4),
        [(64, 36), (32, 18), (16, 9), (8, 5)]
    );
    assert_eq!(mip_sizes((8, 4), 6), [(4, 2), (2, 1), (1, 1)]);
    assert_eq!(mip_sizes((1, 1), 3), [(1, 1)]);
}

#[test]
fn the_filters_keep_their_energy() {
    let down: f32 = DOWNSAMPLE_WEIGHTS.iter().map(|&(_, w)| w).sum();
    assert!((down - 1.0).abs() < 1e-6);
    assert_eq!(DOWNSAMPLE_WEIGHTS.len(), 13);
    let tent: f32 = TENT_WEIGHTS.iter().map(|&(_, w)| w).sum();
    assert!((tent - 1.0).abs() < 1e-6);
    assert_eq!(TENT_WEIGHTS.len(), 9);
}
