//! 2D transforms in engine-core (3c-A step 2a; track G "M6 rest": bones share the renderer's
//! types). The renderer's own tests keep covering them through its re-export.

use engine_core::transform::{Affine, Transform};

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
