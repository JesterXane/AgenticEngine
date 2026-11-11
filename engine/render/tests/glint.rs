//! Glint sprites (`DECISIONS.md`, "Glint sprites"; `docs/spec/glints.md`): their checks, twinkle,
//! shape, instance and batching.

use engine_render::batch::{Source, batch};
use engine_render::color::Color;
use engine_render::glint::{
    GLINT_CORE, GLINT_INSTANCE_BYTES, GLINT_RATE_SPREAD, Glint, glint_instance, glint_shape,
    twinkle,
};
use engine_render::scene::{Pass, Scene, TextId, Visual};
use engine_render::text::TextLayout;
use engine_render::transform::{Affine, Transform};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEWPORT: (f64, f64) = (200.0, 100.0);

fn no_text(_: TextId, _: f64) -> Option<(&'static TextLayout, u32)> {
    None
}

#[test]
fn glints_are_checked() {
    let g = Glint::new(12.0, 3);
    assert_eq!(g.check(), Ok(()));
    let bad = [
        Glint { size: 0.0, ..g },
        Glint {
            size: f64::NAN,
            ..g
        },
        Glint { rate: 0.0, ..g },
        Glint {
            rate: f64::INFINITY,
            ..g
        },
        Glint { low: 1.5, ..g },
        Glint { low: -0.1, ..g },
        Glint {
            color: Color::linear(-1.0, 1.0, 1.0, 1.0),
            ..g
        },
    ];
    for b in bad {
        assert!(b.check().is_err(), "{b:?}");
    }
}

#[test]
fn a_glint_twinkles_between_low_and_full_repeating_at_its_rate() {
    let g = Glint {
        rate: 2.0,
        low: 0.25,
        ..Glint::new(10.0, 9)
    };
    let samples: Vec<f64> = (0..2000).map(|k| twinkle(&g, k as f64 * 0.003)).collect();
    let (lo, hi) = samples
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), &v| (a.min(v), b.max(v)));
    assert!((0.25 - 1e-12..0.26).contains(&lo), "low {lo}");
    assert!(hi <= 1.0 + 1e-12 && hi > 0.99, "high {hi}");
    // Its period is 1 / (its rate, varied by at most the spread).
    let longest = 1.0 / (2.0 * (1.0 - GLINT_RATE_SPREAD));
    let shortest = 1.0 / (2.0 * (1.0 + GLINT_RATE_SPREAD));
    let found = (1..4000)
        .map(|k| shortest + (longest - shortest) * k as f64 / 4000.0)
        .any(|p| {
            (0..20).all(|j| {
                (twinkle(&g, j as f64 * 0.07) - twinkle(&g, j as f64 * 0.07 + p)).abs() < 1e-3
            })
        });
    assert!(found, "no period within the rate's spread");
    // The same seed and time, the same brightness; another seed, another rhythm.
    assert_eq!(twinkle(&g, 1.234), twinkle(&g, 1.234));
    let other = Glint { seed: 10, ..g };
    assert!((0..50).any(|k| twinkle(&g, k as f64 * 0.1) != twinkle(&other, k as f64 * 0.1)));
}

#[test]
fn a_glints_shape_is_a_soft_core_and_a_cross_of_thin_rays() {
    assert_eq!(glint_shape((0.0, 0.0)), 1.0);
    // Inside the core, softening; past it and off the rays, nothing.
    let half = glint_shape((GLINT_CORE / 2.0, GLINT_CORE / 2.0));
    assert!(half > 0.0 && half < 1.0);
    assert_eq!(glint_shape((0.5, 0.5)), 0.0);
    // Along a ray it fades to its tip; at the tip and beyond, nothing.
    assert!(glint_shape((0.5, 0.0)) > glint_shape((0.8, 0.0)));
    assert!(glint_shape((0.8, 0.0)) > 0.0);
    assert_eq!(glint_shape((1.0, 0.0)), 0.0);
    // The four rays match.
    for p in [(0.0, 0.6), (-0.6, 0.0), (0.0, -0.6)] {
        assert!((glint_shape(p) - glint_shape((0.6, 0.0))).abs() < 1e-12);
    }
    // Just off a ray, less than on it.
    assert!(glint_shape((0.5, 0.02)) < glint_shape((0.5, 0.0)));
}

#[test]
fn a_glint_instance_is_its_square_and_its_twinkled_colour() {
    let g = Glint {
        color: Color::linear(1.0, 0.8, 0.6, 1.0),
        ..Glint::new(10.0, 5)
    };
    let node = Affine {
        m: [2.0, 0.0, 0.0, 2.0, 50.0, 40.0],
    };
    let light = [0.1, 0.1, 0.1, 1.0];
    let i = glint_instance(&g, node, 0.4, light);
    // 20 pixels square, centred on (50, 40).
    assert_eq!(i.affine, [20.0, 0.0, 0.0, 20.0, 40.0, 30.0]);
    let k = twinkle(&g, 0.4) as f32;
    assert_eq!(i.color, [k, 0.8 * k, 0.6 * k, 0.0]);
    assert_eq!(i.light, light);
    assert_eq!(i.to_bytes().len() as u64, GLINT_INSTANCE_BYTES);
}

#[test]
fn glints_batch_in_draw_order_as_glint_draws() {
    let mut scene = Scene::new();
    let g = Glint::new(8.0, 1);
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Glint(g),
        Transform::at(10.0, 10.0),
    );
    let bad = Glint { rate: 0.0, ..g };
    scene.add(
        Pass::World,
        None,
        1,
        Visual::Glint(bad),
        Transform::IDENTITY,
    );
    scene.add(
        Pass::World,
        None,
        2,
        Visual::Glint(g),
        Transform::at(20.0, 10.0),
    );
    let b = batch(&scene.frame(1.0, VIEWPORT), |_| None, |_| true, no_text);
    assert_eq!(b.glint_instances.len(), 2);
    assert_eq!(b.stats.skipped, 1);
    let sources: Vec<Source> = b.draws.iter().map(|d| d.source).collect();
    assert_eq!(sources, [Source::Glints]);
    assert_eq!(b.draws[0].instances, 0..2);
}
