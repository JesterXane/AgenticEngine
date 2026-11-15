//! 2D transforms in engine-core (3c-A step 2a; track G "M6 rest": bones share the renderer's
//! types). The renderer's own tests keep covering them through its re-export.

use engine_core::transform::{Affine, Transform};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn close(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9
}

#[test]
fn a_parent_then_a_child_places_the_child_in_the_parent_s_space() {
    let parent = Transform {
        rotation: std::f64::consts::FRAC_PI_2,
        ..Transform::at(10.0, 0.0)
    };
    let child = Transform::at(5.0, 0.0);
    let world = parent.matrix().then_local(child.matrix());
    // A quarter turn takes the child's x toward y.
    assert!(close(world.apply((0.0, 0.0)), (10.0, 5.0)));
    assert!(close(
        Affine::IDENTITY.then_local(world).apply((1.0, 0.0)),
        (10.0, 6.0)
    ));
}

#[test]
fn transforms_blend_the_short_way_round() {
    let a = Transform {
        rotation: 3.0,
        ..Transform::IDENTITY
    };
    let b = Transform {
        rotation: -3.0,
        ..Transform::IDENTITY
    };
    // From 3 to -3 radians the short way crosses π, not 0.
    let mid = Transform::lerp(&a, &b, 0.5);
    assert!(
        (mid.rotation.abs() - std::f64::consts::PI).abs() < 1e-9,
        "{mid:?}"
    );
}

/// The jitter harvest-1621's motion log found (`DECISIONS.md`, 2026-11-15, "Track G, the
/// animals' jitter"): a card turned over between two steps (its x scale from 1 to -1) was
/// blended through 0, so a frame between the steps drew it edge on. A scale whose sign changes
/// now takes the new sign at once; translation and rotation still blend.
#[test]
fn a_scale_that_changes_sign_turns_over_at_once() {
    let a = Transform {
        scale: (2.0, 1.0),
        ..Transform::at(0.0, 0.0)
    };
    let b = Transform {
        rotation: 1.0,
        scale: (-2.0, 1.0),
        ..Transform::at(10.0, 4.0)
    };
    for t in [0.001, 0.25, 0.5, 0.999] {
        let mid = Transform::lerp(&a, &b, t);
        assert_eq!(mid.scale, (-2.0, 1.0), "at {t}");
        assert!(
            close(mid.translation, (10.0 * t, 4.0 * t)),
            "at {t}: {mid:?}"
        );
        assert!((mid.rotation - t).abs() < 1e-12, "at {t}: {mid:?}");
    }
    // The ends are still the two transforms exactly.
    assert_eq!(Transform::lerp(&a, &b, 0.0), a);
    assert_eq!(Transform::lerp(&a, &b, 1.0), b);
    // Each axis on its own: a flip in y only, while x grows.
    let up = Transform {
        scale: (1.0, 3.0),
        ..Transform::IDENTITY
    };
    let down = Transform {
        scale: (2.0, -3.0),
        ..Transform::IDENTITY
    };
    assert_eq!(Transform::lerp(&up, &down, 0.5).scale, (1.5, -3.0));
}

#[test]
fn a_scale_that_keeps_its_sign_or_starts_from_nothing_still_blends() {
    let small = Transform {
        scale: (-1.0, 0.0),
        ..Transform::IDENTITY
    };
    let big = Transform {
        scale: (-3.0, 2.0),
        ..Transform::IDENTITY
    };
    // Both negative in x: a plain blend. From 0 in y: a plain blend, as a node grows in.
    assert_eq!(Transform::lerp(&small, &big, 0.5).scale, (-2.0, 1.0));
    assert_eq!(Transform::lerp(&big, &small, 0.25).scale, (-2.5, 1.5));
}
