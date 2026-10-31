//! Colors (linear light, premultiplied alpha) and 2D transforms.

use engine_render::color::Color;
use engine_render::transform::{Affine, Transform};
use std::f64::consts::PI;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9
}

#[test]
fn colors_are_premultiplied() {
    let c = Color::linear(1.0, 0.5, 0.0, 0.5);
    assert_eq!(
        c,
        Color {
            r: 0.5,
            g: 0.25,
            b: 0.0,
            a: 0.5
        }
    );
    assert_eq!(Color::WHITE, Color::linear(1.0, 1.0, 1.0, 1.0));
    assert_eq!(Color::TRANSPARENT.a, 0.0);
}

#[test]
fn srgb_bytes_round_trip_for_every_value() {
    for v in 0..=255u8 {
        let c = Color::srgb8(v, v, v, 255);
        assert_eq!(c.to_srgb8(), [v, v, v, 255], "{v}");
    }
    // The sRGB curve: mid grey (188) is about half the light.
    assert!((Color::srgb8(188, 188, 188, 255).r - 0.5).abs() < 0.005);
    assert_eq!(Color::srgb8(0, 0, 0, 255).r, 0.0);
    assert_eq!(Color::srgb8(255, 255, 255, 255).r, 1.0);
}

#[test]
fn translucent_srgb_colors_are_premultiplied_and_round_trip() {
    let c = Color::srgb8(255, 0, 0, 128);
    assert!((c.r - 128.0 / 255.0).abs() < 1e-6, "red scaled by alpha");
    assert_eq!(c.to_srgb8(), [255, 0, 0, 128]);
    assert_eq!(Color::TRANSPARENT.to_srgb8(), [0, 0, 0, 0]);
}

#[test]
fn tints_multiply_componentwise() {
    let tint = Color::linear(1.0, 0.5, 0.25, 0.5);
    assert_eq!(
        Color::WHITE.multiply(tint),
        tint,
        "white times anything is that thing"
    );
}

#[test]
fn affine_maps_compose_child_after_parent() {
    let parent = Transform {
        translation: (10.0, 20.0),
        rotation: 0.0,
        scale: (2.0, 2.0),
    };
    let child = Transform::at(3.0, 0.0);
    let world = parent.matrix().then_local(child.matrix());
    let p = world.apply((1.0, 1.0));
    // Child moves (1, 1) to (4, 1); the parent scales by 2 and moves by (10, 20).
    assert_eq!(p, (18.0, 22.0));
    assert_eq!(Affine::IDENTITY.apply((5.0, -2.0)), (5.0, -2.0));
}

#[test]
fn rotation_turns_x_toward_y_which_points_down() {
    let t = Transform {
        rotation: PI / 2.0,
        ..Transform::IDENTITY
    };
    let (x, y) = t.matrix().apply((1.0, 0.0));
    assert!(near(x, 0.0) && near(y, 1.0), "({x}, {y})");
}

#[test]
fn transforms_interpolate_rotation_the_short_way() {
    let a = Transform {
        translation: (0.0, 0.0),
        rotation: 350.0_f64.to_radians(),
        scale: (1.0, 1.0),
    };
    let b = Transform {
        translation: (10.0, -4.0),
        rotation: 10.0_f64.to_radians(),
        scale: (3.0, 1.0),
    };
    let mid = Transform::lerp(&a, &b, 0.5);
    assert_eq!(mid.translation, (5.0, -2.0));
    assert_eq!(mid.scale, (2.0, 1.0));
    let degrees = mid.rotation.to_degrees().rem_euclid(360.0);
    assert!(near(degrees, 0.0) || near(degrees, 360.0), "{degrees}");
    assert_eq!(Transform::lerp(&a, &b, 1.0), b);
    assert_eq!(Transform::lerp(&a, &b, 0.0), a);
}
