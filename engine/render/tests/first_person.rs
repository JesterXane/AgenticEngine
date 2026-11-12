//! The first-person eye form on `View` (track G, M5 step 1 in `docs/design/g-controls-fpview.md`;
//! `DECISIONS.md`, 2026-11-09, "Track G wave 2: M2, M5, M6 rest, M7, M9 and M13": an eye form on
//! `View`, Hor+ field of view, exact billboards and a pan for flat groups, y-shear look).
//!
//! The eye sits at an absolute depth `e` with a focal length `f` in logical pixels. A group at
//! depth `d` draws at zoom `f / (d - e)` (times its zoom factor), so M4's distance form is the
//! case `e = -D`, `f = zoom · D`. A turn (yaw θ) pans every group by `f · tan θ` on screen and a
//! look (pitch φ) shears it by `f · tan φ`, whatever its depth.
//!
//! Written before the code; not yet run.

use engine_core::math::{atan, tan};
use engine_render::color::Color;
use engine_render::first_person::{Eye, focal_for_fov, horizontal_fov};
use engine_render::groups::{LayerGroup, split, validate};
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::transform::{Affine, Transform};
use std::f64::consts::PI;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEWPORT: (f64, f64) = (200.0, 100.0);

fn sprite() -> Visual {
    Visual::Sprite(Sprite {
        texture: TextureId(1),
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 8.0,
            height: 8.0,
        },
        size: (8.0, 8.0),
        anchor: (0.0, 0.0),
        tint: Color::WHITE,
    })
}

fn deep(layers: std::ops::RangeInclusive<i32>, depth: f64) -> LayerGroup {
    LayerGroup {
        depth: Some(depth),
        ..LayerGroup::new(layers)
    }
}

/// A first-person view at `center` (the eye's x and height in world y), its eye at `depth` with
/// focal length `focal`.
fn eye_view(center: (f64, f64), depth: f64, focal: f64) -> View {
    View {
        eye: Some(Eye::new(depth, focal)),
        ..View::new(center, 1.0)
    }
}

fn close(a: f64, b: f64, what: &str) {
    assert!((a - b).abs() < 1e-9, "{what}: {a} against {b}");
}

fn close_affine(a: Affine, b: Affine, what: &str) {
    for i in 0..6 {
        close(a.m[i], b.m[i], &format!("{what}, m[{i}]"));
    }
}

#[test]
fn a_view_has_no_eye_by_default_and_draws_as_before() {
    let view = View::new((40.0, 20.0), 2.0);
    assert_eq!(view.eye, None);
    // The flat view's map is the scale and shift it always was.
    assert_eq!(
        view.matrix(VIEWPORT).m,
        [2.0, 0.0, 0.0, 2.0, 100.0 - 80.0, 50.0 - 40.0]
    );
    // A depth group under it is flat, as before.
    let far = deep(0..=0, 100.0);
    assert_eq!(far.view(view), view);
    assert_eq!(far.depth_scale(view), Some(1.0));
}

#[test]
fn a_new_eye_looks_straight_ahead_with_no_near_band() {
    let eye = Eye::new(-300.0, 600.0);
    assert_eq!(
        (eye.depth, eye.focal, eye.yaw, eye.pitch),
        (-300.0, 600.0, 0.0, 0.0)
    );
    assert!(eye.check().is_ok());
}

#[test]
fn an_eye_needs_a_finite_depth_and_angles_and_a_focal_length_above_0() {
    for bad in [
        Eye::new(f64::NAN, 600.0),
        Eye::new(0.0, 0.0),
        Eye::new(0.0, -1.0),
        Eye::new(0.0, f64::INFINITY),
        Eye {
            yaw: f64::NAN,
            ..Eye::new(0.0, 600.0)
        },
        Eye {
            pitch: f64::INFINITY,
            ..Eye::new(0.0, 600.0)
        },
        // Pitch is a y-shear, so it stays inside a quarter turn either way.
        Eye {
            pitch: PI / 2.0,
            ..Eye::new(0.0, 600.0)
        },
    ] {
        assert!(bad.check().is_err(), "{bad:?}");
    }
}

#[test]
fn m4_s_distance_form_is_the_eye_form_with_eye_depth_minus_d_and_focal_zoom_times_d() {
    let (center, zoom, distance) = ((40.0, 20.0), 2.0, 300.0);
    let m4 = View {
        distance: Some(distance),
        ..View::new(center, zoom)
    };
    let eye = View {
        eye: Some(Eye::new(-distance, zoom * distance)),
        ..View::new(center, zoom)
    };
    let mut factored = deep(0..=0, 100.0);
    factored.parallax = (0.5, 0.25);
    factored.zoom = 2.0;
    for group in [
        deep(0..=0, 0.0),
        deep(0..=0, 100.0),
        deep(0..=0, -100.0),
        deep(0..=0, 250.0),
        factored,
        LayerGroup::new(0..=0),
    ] {
        close_affine(
            group.view(eye).matrix(VIEWPORT),
            group.view(m4).matrix(VIEWPORT),
            &format!("group at {:?}", group.depth),
        );
        match (group.depth_scale(eye), group.depth_scale(m4)) {
            (Some(a), Some(b)) => close(a, b, "depth scale"),
            other => panic!("both drawn: {other:?}"),
        }
    }
    // At or behind the camera in both forms.
    for depth in [-300.0, -400.0] {
        assert_eq!(deep(0..=0, depth).depth_scale(eye), None);
        assert_eq!(deep(0..=0, depth).depth_scale(m4), None);
    }
}

#[test]
fn a_group_draws_at_focal_over_its_depth_from_the_eye() {
    let view = eye_view((40.0, 20.0), -100.0, 500.0);
    let far = deep(0..=0, 150.0);
    let seen = far.view(view);
    close(seen.zoom, 500.0 / 250.0, "f / (d - e)");
    // The group's own zoom factor multiplies it.
    let mut doubled = far.clone();
    doubled.zoom = 2.0;
    close(doubled.view(view).zoom, 4.0, "times the zoom factor");
    // A group's view is flat (its map a scale and shift), so instances and GI's views are as before.
    assert_eq!(seen.eye, None);
}

#[test]
fn the_eye_can_walk_past_depth_0() {
    let mut scene = Scene::new();
    scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY);
    scene.add(Pass::World, None, 1, sprite(), Transform::IDENTITY);
    let groups = validate(&[deep(0..=0, 0.0), deep(1..=1, 100.0)]).unwrap();
    // In front of the playfield, both draw.
    scene.teleport_view(eye_view((0.0, 0.0), -100.0, 500.0));
    let parts = split(&scene.frame(1.0, VIEWPORT), &groups, VIEWPORT);
    assert_eq!(parts.len(), 2);
    // Walked 150 forward, past the playfield plane: depth 0 is behind the eye and isn't drawn, and
    // the far group is 50 ahead.
    let walked = eye_view((0.0, 0.0), 50.0, 500.0);
    assert_eq!(groups[0].depth_scale(walked), None);
    close(groups[1].view(walked).zoom, 500.0 / 50.0, "f / 50");
    scene.teleport_view(walked);
    let parts = split(&scene.frame(1.0, VIEWPORT), &groups, VIEWPORT);
    let layers: Vec<i32> = parts.iter().map(|p| *p.group.layers.start()).collect();
    assert_eq!(layers, vec![1]);
    // Exactly at the eye's depth isn't drawn either.
    assert_eq!(deep(0..=0, 50.0).depth_scale(walked), None);
}

#[test]
fn the_focal_length_keeps_the_vertical_field_of_view_hor_plus() {
    let fov = 50.0 * PI / 180.0;
    // A fixed logical height (`Fit::FixedHeight`) gives one focal length at every aspect.
    let height = 1080.0;
    let f = focal_for_fov(fov, height);
    close(f, height / (2.0 * tan(fov / 2.0)), "H / (2 tan(fov / 2))");
    close(
        2.0 * atan(height / (2.0 * f)),
        fov,
        "the vertical field of view back",
    );
    // Wider screens see more across (Hor+): 79.3° at 16:9 and 90.6° at 19.5:9 (the design's
    // arithmetic, M5.2).
    let degrees = |radians: f64| radians * 180.0 / PI;
    let wide = degrees(horizontal_fov(f, height * 16.0 / 9.0));
    let phone = degrees(horizontal_fov(f, height * 19.5 / 9.0));
    assert!((wide - 79.3).abs() < 0.05, "16:9 gives {wide}");
    assert!((phone - 90.6).abs() < 0.05, "19.5:9 gives {phone}");
    assert!(phone > wide);
}

#[test]
fn a_turn_pans_every_group_by_focal_times_tan_yaw_whatever_its_depth() {
    let f = 500.0;
    let yaw = 0.3;
    let straight = eye_view((40.0, 20.0), -100.0, f);
    let turned = View {
        eye: Some(Eye {
            yaw,
            ..Eye::new(-100.0, f)
        }),
        ..straight
    };
    let mut sky = LayerGroup::new(0..=0);
    sky.parallax = (0.0, 0.0);
    for group in [
        deep(0..=0, 0.0),
        deep(0..=0, 400.0),
        deep(0..=0, -50.0),
        LayerGroup::new(0..=0),
        sky,
    ] {
        let before = group.view(straight).matrix(VIEWPORT);
        let after = group.view(turned).matrix(VIEWPORT);
        // Turning right moves the world left by f · tan θ, with no parallax in a turn.
        for point in [(40.0, 20.0), (0.0, 0.0), (-75.0, 33.0)] {
            let (a, b) = (before.apply(point), after.apply(point));
            close(
                b.0 - a.0,
                -f * tan(yaw),
                &format!("{:?} across", group.depth),
            );
            close(b.1 - a.1, 0.0, &format!("{:?} down", group.depth));
        }
        // The scale is unchanged: only flat groups' pan.
        close(after.m[0], before.m[0], "scale");
    }
    // The camera's own view (implicit groups' map) pans the same way.
    let (a, b) = (
        straight.matrix(VIEWPORT).apply((40.0, 20.0)),
        turned.matrix(VIEWPORT).apply((40.0, 20.0)),
    );
    close(b.0 - a.0, -f * tan(yaw), "the camera's view");
}

#[test]
fn a_look_up_shears_every_group_down_by_focal_times_tan_pitch() {
    let f = 500.0;
    let pitch = 20.0 * PI / 180.0;
    let level = eye_view((0.0, -30.0), -100.0, f);
    let up = View {
        eye: Some(Eye {
            pitch,
            ..Eye::new(-100.0, f)
        }),
        ..level
    };
    for group in [deep(0..=0, 0.0), deep(0..=0, 900.0), LayerGroup::new(0..=0)] {
        let (a, b) = (
            group.view(level).matrix(VIEWPORT).apply((10.0, 10.0)),
            group.view(up).matrix(VIEWPORT).apply((10.0, 10.0)),
        );
        // y points down: looking up moves the world (and the horizon) down the screen.
        close(b.0 - a.0, 0.0, "across");
        close(b.1 - a.1, f * tan(pitch), "down");
    }
}

#[test]
fn the_horizon_is_at_the_eye_s_height_moved_by_the_look() {
    // A point at the eye's height, far away, draws on the horizon row: the middle, level.
    let f = 500.0;
    let level = eye_view((0.0, -30.0), 0.0, f);
    let far = deep(0..=0, 1.0e9);
    let row = far.view(level).matrix(VIEWPORT).apply((0.0, -30.0)).1;
    close(row, VIEWPORT.1 / 2.0, "level");
    let up = View {
        eye: Some(Eye {
            pitch: 0.2,
            ..Eye::new(0.0, f)
        }),
        ..level
    };
    let row = far.view(up).matrix(VIEWPORT).apply((0.0, -30.0)).1;
    close(row, VIEWPORT.1 / 2.0 + f * tan(0.2), "looking up");
}

#[test]
fn the_world_bounds_follow_the_pan() {
    let f = 500.0;
    let straight = eye_view((0.0, 0.0), -100.0, f);
    let turned = View {
        eye: Some(Eye {
            yaw: 0.2,
            pitch: -0.1,
            ..Eye::new(-100.0, f)
        }),
        ..straight
    };
    let (l0, t0, r0, b0) = straight.world_bounds(VIEWPORT);
    let (l1, t1, r1, b1) = turned.world_bounds(VIEWPORT);
    // Zoom 1 at the camera's own view: the bounds move by the pan in world units.
    close(l1 - l0, f * tan(0.2), "left");
    close(r1 - r0, f * tan(0.2), "right");
    close(t1 - t0, f * tan(0.1), "top");
    close(b1 - b0, f * tan(0.1), "bottom");
}

#[test]
fn steps_blend_the_eye_and_turn_the_short_way_round() {
    let mut scene = Scene::new();
    let at = |yaw: f64, depth: f64| View {
        eye: Some(Eye {
            yaw,
            pitch: depth / 1000.0,
            ..Eye::new(depth, 400.0 + depth)
        }),
        ..View::new((0.0, 0.0), 1.0)
    };
    let a = 170.0 * PI / 180.0;
    scene.teleport_view(at(a, 0.0));
    scene.begin_step();
    scene.set_view(at(-a, 100.0));
    let eye = scene.frame(0.5, VIEWPORT).view.eye.expect("blended");
    close(eye.depth, 50.0, "depth");
    close(eye.focal, 450.0, "focal");
    close(eye.pitch, 0.05, "pitch");
    // From 170° to -170° is 20° the short way, through 180°.
    let turned = (eye.yaw - PI).abs().min((eye.yaw + PI).abs());
    close(turned, 0.0, "yaw at 180°");
    // Exact at the ends.
    assert_eq!(scene.frame(0.0, VIEWPORT).view.eye, at(a, 0.0).eye);
    assert_eq!(scene.frame(1.0, VIEWPORT).view.eye, at(-a, 100.0).eye);
}

#[test]
fn an_eye_set_with_none_before_holds_over_the_step() {
    let mut scene = Scene::new();
    scene.teleport_view(View::new((0.0, 0.0), 1.0));
    scene.begin_step();
    let view = eye_view((0.0, 0.0), -100.0, 500.0);
    scene.set_view(view);
    assert_eq!(scene.frame(0.25, VIEWPORT).view.eye, view.eye);
    // And one dropped this step is gone at once.
    scene.begin_step();
    scene.set_view(View::new((0.0, 0.0), 1.0));
    assert_eq!(scene.frame(0.25, VIEWPORT).view.eye, None);
}

#[test]
fn the_eye_takes_over_from_a_distance() {
    // With both set, the eye decides and the distance is unused.
    let eye = eye_view((40.0, 20.0), -100.0, 500.0);
    let both = View {
        distance: Some(300.0),
        ..eye
    };
    let far = deep(0..=0, 100.0);
    assert_eq!(
        far.view(both).matrix(VIEWPORT),
        far.view(eye).matrix(VIEWPORT)
    );
}
