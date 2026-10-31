//! The Ease enum: every easing function as plain data.

use engine_core::bezier::CubicBezier;
use engine_core::ease::{self, Ease};
use engine_core::state_hash::state_hash;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

type Pair = (Ease, fn(f64) -> f64);

const PAIRS: [Pair; 33] = [
    (Ease::Linear, ease::linear),
    (Ease::Smoothstep, ease::smoothstep),
    (Ease::Smootherstep, ease::smootherstep),
    (Ease::InQuad, ease::in_quad),
    (Ease::OutQuad, ease::out_quad),
    (Ease::InOutQuad, ease::in_out_quad),
    (Ease::InCubic, ease::in_cubic),
    (Ease::OutCubic, ease::out_cubic),
    (Ease::InOutCubic, ease::in_out_cubic),
    (Ease::InQuart, ease::in_quart),
    (Ease::OutQuart, ease::out_quart),
    (Ease::InOutQuart, ease::in_out_quart),
    (Ease::InQuint, ease::in_quint),
    (Ease::OutQuint, ease::out_quint),
    (Ease::InOutQuint, ease::in_out_quint),
    (Ease::InSine, ease::in_sine),
    (Ease::OutSine, ease::out_sine),
    (Ease::InOutSine, ease::in_out_sine),
    (Ease::InExpo, ease::in_expo),
    (Ease::OutExpo, ease::out_expo),
    (Ease::InOutExpo, ease::in_out_expo),
    (Ease::InCirc, ease::in_circ),
    (Ease::OutCirc, ease::out_circ),
    (Ease::InOutCirc, ease::in_out_circ),
    (Ease::InElastic, ease::in_elastic),
    (Ease::OutElastic, ease::out_elastic),
    (Ease::InOutElastic, ease::in_out_elastic),
    (Ease::InBack, ease::in_back),
    (Ease::OutBack, ease::out_back),
    (Ease::InOutBack, ease::in_out_back),
    (Ease::InBounce, ease::in_bounce),
    (Ease::OutBounce, ease::out_bounce),
    (Ease::InOutBounce, ease::in_out_bounce),
];

#[test]
fn each_variant_applies_its_function_exactly() {
    for (ease, f) in PAIRS {
        for i in 0..=64 {
            let t = i as f64 / 64.0;
            assert_eq!(ease.apply(t).to_bits(), f(t).to_bits(), "{ease:?} at {t}");
        }
    }
    assert_eq!(Ease::FUNCTIONS.len(), 33);
    for (i, (ease, _)) in PAIRS.iter().enumerate() {
        assert_eq!(
            &Ease::FUNCTIONS[i],
            ease,
            "FUNCTIONS lists them in this order"
        );
    }
}

#[test]
fn bezier_uses_the_cubic_bezier_solver() {
    let ease = Ease::Bezier {
        x1: 0.25,
        y1: 0.1,
        x2: 0.25,
        y2: 1.0,
    };
    let curve = CubicBezier::new(0.25, 0.1, 0.25, 1.0);
    for i in 0..=20 {
        let t = i as f64 / 20.0;
        assert_eq!(ease.apply(t).to_bits(), curve.solve(t).to_bits());
    }
}

#[test]
fn variants_and_bezier_points_hash_differently() {
    let mut hashes: Vec<u64> = Ease::FUNCTIONS.iter().map(state_hash).collect();
    hashes.push(state_hash(&Ease::Bezier {
        x1: 0.0,
        y1: 0.0,
        x2: 1.0,
        y2: 1.0,
    }));
    hashes.push(state_hash(&Ease::Bezier {
        x1: 0.0,
        y1: 0.0,
        x2: 1.0,
        y2: 0.5,
    }));
    let mut unique = hashes.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), hashes.len());
}
