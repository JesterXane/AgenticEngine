//! Occluded light shafts (`DECISIONS.md`, "Occluded light shafts"; `docs/spec/shafts.md`): the
//! settings, the source disc and the radial blur's CPU reference.

use engine_render::color::Color;
use engine_render::shafts::{Shaft, radial_shaft, shaft_disc};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn shafts_are_checked() {
    let s = Shaft::new(20.0);
    assert_eq!(s.check(), Ok(()));
    let bad = [
        Shaft {
            strength: -1.0,
            ..s
        },
        Shaft { radius: 0.0, ..s },
        Shaft { length: 0.0, ..s },
        Shaft { length: 1.5, ..s },
        Shaft { decay: 0.0, ..s },
        Shaft {
            decay: f64::NAN,
            ..s
        },
        Shaft {
            color: Color::linear(f32::INFINITY, 1.0, 1.0, 1.0),
            ..s
        },
    ];
    for b in bad {
        assert!(b.check().is_err(), "{b:?}");
    }
}

#[test]
fn the_source_disc_is_soft_and_ends_at_its_radius() {
    assert_eq!(shaft_disc(0.0), 1.0);
    assert!((shaft_disc(0.5) - 0.5625).abs() < 1e-12);
    assert_eq!(shaft_disc(1.0), 0.0);
    assert_eq!(shaft_disc(2.0), 0.0);
}

#[test]
fn the_blur_carries_the_source_outward_and_an_occluder_casts_a_gap() {
    let center = (0.5, 0.5);
    // A disc of radius 0.05 at the center.
    let disc = |p: (f64, f64)| {
        let (dx, dy) = (p.0 - 0.5, p.1 - 0.5);
        let d = (dx * dx + dy * dy).sqrt();
        shaft_disc(d / 0.05)
    };
    let at = |uv| radial_shaft(uv, center, 1.0, 0.97, 64, disc);
    // Outward from the source, its light reaches, fading with distance.
    let near = at((0.6, 0.5));
    let far = at((0.9, 0.5));
    assert!(near > far && far > 0.0, "near {near}, far {far}");
    // With nothing in its way every direction alike.
    assert!((at((0.5, 0.8)) - at((0.8, 0.5))).abs() < 1e-9);
    // An occluder over the disc's upper half (y < 0.5 is cut) darkens the shaft going up only.
    let cut = |p: (f64, f64)| if p.1 < 0.5 { 0.0 } else { disc(p) };
    let cut_at = |uv| radial_shaft(uv, center, 1.0, 0.97, 64, cut);
    assert!(cut_at((0.5, 0.2)) < 0.25 * at((0.5, 0.2)));
    assert!((cut_at((0.5, 0.8)) - at((0.5, 0.8))).abs() < 1e-9);
    // A shorter reach doesn't get back to the source from far away.
    assert_eq!(radial_shaft((0.95, 0.5), center, 0.5, 0.97, 64, disc), 0.0);
}

#[test]
fn decay_weighs_taps_nearer_the_pixel_more() {
    let ones = |_: (f64, f64)| 1.0;
    let no_decay = radial_shaft((0.9, 0.5), (0.5, 0.5), 1.0, 1.0, 16, ones);
    assert!((no_decay - 1.0).abs() < 1e-12);
    let decayed = radial_shaft((0.9, 0.5), (0.5, 0.5), 1.0, 0.9, 16, ones);
    let want = (1.0 - engine_core::math::pow(0.9, 16.0)) / (1.0 - 0.9) / 16.0;
    assert!((decayed - want).abs() < 1e-12);
}
