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

// Step 2: billboards under yaw, the view-depth sort and fog, the near band.

use engine_core::math::{cos, sin};
use engine_render::scene::DrawItem;
use engine_render::sort::LayerSort;

fn billboard(layers: std::ops::RangeInclusive<i32>, depth: f64) -> LayerGroup {
    LayerGroup {
        billboard: true,
        ..deep(layers, depth)
    }
}

fn looking(center: (f64, f64), eye: Eye) -> View {
    View {
        eye: Some(eye),
        ..View::new(center, 1.0)
    }
}

/// Where the exact pinhole puts a point at world `(x, y)` and absolute `depth`: its screen
/// position and view depth (M5.2), for an eye at `center` (no roll).
fn pinhole(center: (f64, f64), eye: Eye, (x, y): (f64, f64), depth: f64) -> ((f64, f64), f64) {
    let (dx, dz) = (x - center.0, depth - eye.depth);
    let (s, c) = (sin(eye.yaw), cos(eye.yaw));
    let (across, ahead) = (dx * c - dz * s, dx * s + dz * c);
    let screen = (
        VIEWPORT.0 / 2.0 + eye.focal * across / ahead,
        VIEWPORT.1 / 2.0 + eye.focal * (y - center.1) / ahead + eye.focal * tan(eye.pitch),
    );
    (screen, ahead)
}

/// The split parts' items with their maps to the screen (the group's view after the item's).
fn drawn(scene: &Scene, groups: &[LayerGroup]) -> Vec<(DrawItem, Affine)> {
    let frame = scene.frame(1.0, VIEWPORT);
    let mut out = Vec::new();
    for part in split(&frame, groups, VIEWPORT) {
        let view = part.frame.world.view;
        for item in part.frame.world.items {
            let on_screen = view.then_local(item.transform);
            out.push((item, on_screen));
        }
    }
    out
}

#[test]
fn billboards_are_placed_exactly_at_every_yaw() {
    let center = (0.0, -10.0);
    for yaw in [0.0, 0.25, -0.6, 1.0] {
        for pitch in [0.0, 0.2] {
            let eye = Eye {
                yaw,
                pitch,
                ..Eye::new(-100.0, 500.0)
            };
            let mut scene = Scene::new();
            let node = scene.add(Pass::World, None, 0, sprite(), Transform::at(30.0, 5.0));
            scene.teleport_z(node, Some(50.0)).unwrap();
            scene.teleport_view(looking(center, eye));
            let groups = validate(&[billboard(0..=0, 20.0)]).unwrap();
            let items = drawn(&scene, &groups);
            assert_eq!(items.len(), 1, "yaw {yaw}");
            let (item, on_screen) = &items[0];
            let (screen, ahead) = pinhole(center, eye, (30.0, 5.0), 70.0);
            let at = on_screen.apply((0.0, 0.0));
            close(at.0, screen.0, &format!("x at yaw {yaw}, pitch {pitch}"));
            close(at.1, screen.1, &format!("y at yaw {yaw}, pitch {pitch}"));
            // Plane-aligned: an upright square at f / v, facing the view.
            close(on_screen.m[0], eye.focal / ahead, "scale across");
            close(on_screen.m[3], eye.focal / ahead, "scale down");
            close(on_screen.m[1], 0.0, "no shear");
            close(on_screen.m[2], 0.0, "no shear");
            // Its depth, for depth fog, is the view depth.
            close(item.depth.unwrap(), ahead, "view depth");
        }
    }
}

#[test]
fn a_node_without_z_sits_on_its_billboard_group_s_plane() {
    let center = (0.0, 0.0);
    let eye = Eye {
        yaw: 0.3,
        ..Eye::new(-100.0, 500.0)
    };
    let mut scene = Scene::new();
    scene.add(Pass::World, None, 0, sprite(), Transform::at(-40.0, 12.0));
    scene.teleport_view(looking(center, eye));
    let groups = validate(&[billboard(0..=0, 60.0)]).unwrap();
    let items = drawn(&scene, &groups);
    let (screen, _) = pinhole(center, eye, (-40.0, 12.0), 60.0);
    let at = items[0].1.apply((0.0, 0.0));
    close(at.0, screen.0, "x");
    close(at.1, screen.1, "y");
}

#[test]
fn m4_s_billboards_draw_the_same_under_the_eye_form() {
    let (center, zoom, distance) = ((40.0, 20.0), 2.0, 300.0);
    let mut scene = Scene::new();
    let near = scene.add(Pass::World, None, 0, sprite(), Transform::at(10.0, 30.0));
    let far = scene.add(Pass::World, None, 0, sprite(), Transform::at(90.0, -5.0));
    scene.teleport_z(near, Some(-60.0)).unwrap();
    scene.teleport_z(far, Some(200.0)).unwrap();
    let groups = validate(&[billboard(0..=0, 100.0)]).unwrap();
    scene.teleport_view(View {
        distance: Some(distance),
        ..View::new(center, zoom)
    });
    let m4 = drawn(&scene, &groups);
    scene.teleport_view(View {
        eye: Some(Eye::new(-distance, zoom * distance)),
        ..View::new(center, zoom)
    });
    let eye = drawn(&scene, &groups);
    assert_eq!(m4.len(), 2);
    assert_eq!(eye.len(), 2);
    for ((_, a), (_, b)) in m4.iter().zip(&eye) {
        close_affine(*b, *a, "billboard on screen");
    }
}

#[test]
fn nodes_behind_the_eye_are_not_drawn_and_turning_brings_them_back() {
    let center = (0.0, 0.0);
    let mut scene = Scene::new();
    // Beside the eye, a little behind it.
    scene.add(Pass::World, None, 0, sprite(), Transform::at(100.0, 0.0));
    let groups = validate(&[billboard(0..=0, -10.0)]).unwrap();
    scene.teleport_view(looking(center, Eye::new(0.0, 500.0)));
    assert!(drawn(&scene, &groups).is_empty(), "behind, looking ahead");
    // Turned right a little less than a quarter turn, it is ahead.
    scene.teleport_view(looking(
        center,
        Eye {
            yaw: 1.4,
            ..Eye::new(0.0, 500.0)
        },
    ));
    assert_eq!(drawn(&scene, &groups).len(), 1, "ahead once turned");
}

#[test]
fn a_billboard_group_whose_plane_is_behind_the_eye_still_draws_nodes_ahead() {
    let center = (0.0, 0.0);
    let eye = Eye::new(50.0, 500.0);
    let mut scene = Scene::new();
    let ahead = scene.add(Pass::World, None, 0, sprite(), Transform::at(5.0, 5.0));
    scene.add(Pass::World, None, 0, sprite(), Transform::at(-5.0, 5.0));
    scene.teleport_z(ahead, Some(100.0)).unwrap();
    scene.teleport_view(looking(center, eye));
    // The plane at 0 is behind the eye at 50; the node at 100 is 50 ahead.
    let groups = validate(&[billboard(0..=0, 0.0)]).unwrap();
    assert!(groups[0].depth_scale(looking(center, eye)).is_some());
    let items = drawn(&scene, &groups);
    assert_eq!(items.len(), 1);
    let (screen, _) = pinhole(center, eye, (5.0, 5.0), 100.0);
    let at = items[0].1.apply((0.0, 0.0));
    close(at.0, screen.0, "x");
    close(at.1, screen.1, "y");
}

#[test]
fn a_view_depth_layer_sorts_by_depth_along_the_view_after_a_turn() {
    let mut scene = Scene::new();
    let left = scene.add(Pass::World, None, 0, sprite(), Transform::at(-50.0, 0.0));
    let right = scene.add(Pass::World, None, 0, sprite(), Transform::at(50.0, 0.0));
    scene.teleport_z(left, Some(20.0)).unwrap();
    scene.teleport_z(right, Some(10.0)).unwrap();
    scene
        .set_sorting(vec![LayerSort {
            layers: 0..=0,
            axis: (0.0, -1.0),
            view_depth: true,
        }])
        .unwrap();
    let order = |scene: &Scene| -> Vec<_> {
        scene
            .frame(1.0, VIEWPORT)
            .world
            .items
            .iter()
            .map(|i| i.node)
            .collect()
    };
    // Looking straight ahead, the left node is farther (Z 20 against 10) and draws first.
    scene.teleport_view(looking((0.0, 0.0), Eye::new(-100.0, 500.0)));
    assert_eq!(order(&scene), vec![left, right]);
    // Turned 60° right, the right node is far along the view (about 98 against 17).
    scene.teleport_view(looking(
        (0.0, 0.0),
        Eye {
            yaw: PI / 3.0,
            ..Eye::new(-100.0, 500.0)
        },
    ));
    assert_eq!(order(&scene), vec![right, left]);
    // Without an eye the layer sorts by Z, as before.
    scene.teleport_view(View::new((0.0, 0.0), 1.0));
    assert_eq!(order(&scene), vec![left, right]);
}

#[test]
fn a_flat_group_s_items_get_their_depth_from_the_eye_for_fog() {
    let mut scene = Scene::new();
    let node = scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY);
    scene.add(Pass::World, None, 0, sprite(), Transform::at(9.0, 0.0));
    scene.teleport_z(node, Some(5.0)).unwrap();
    scene.teleport_view(looking((0.0, 0.0), Eye::new(-100.0, 500.0)));
    let groups = validate(&[deep(0..=0, 40.0)]).unwrap();
    let depths: Vec<f64> = drawn(&scene, &groups)
        .iter()
        .map(|(item, _)| item.depth.unwrap())
        .collect();
    assert_eq!(depths, vec![145.0, 140.0]);
}

fn tint_alpha(visual: &Visual) -> f32 {
    match visual {
        Visual::Sprite(s) => s.tint.a,
        other => panic!("a sprite, not {other:?}"),
    }
}

#[test]
fn the_near_band_fades_billboards_then_drops_them() {
    let eye = Eye {
        near: (5.0, 15.0),
        ..Eye::new(0.0, 500.0)
    };
    assert!(eye.check().is_ok());
    let mut scene = Scene::new();
    for z in [3.0, 5.0, 10.0, 15.0, 40.0] {
        let node = scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY);
        scene.teleport_z(node, Some(z)).unwrap();
    }
    scene.teleport_view(looking((0.0, 0.0), eye));
    let groups = validate(&[billboard(0..=0, 0.0)]).unwrap();
    let alphas: Vec<f32> = drawn(&scene, &groups)
        .iter()
        .map(|(item, _)| tint_alpha(&item.visual))
        .collect();
    // 3 and 5 are dropped; 10 is halfway in; 15 and beyond are whole.
    assert_eq!(alphas, vec![0.5, 1.0, 1.0]);
}

#[test]
fn the_near_band_fades_a_flat_group_by_its_plane() {
    let eye = Eye {
        near: (10.0, 30.0),
        ..Eye::new(0.0, 500.0)
    };
    let mut scene = Scene::new();
    scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY);
    scene.add(Pass::World, None, 1, sprite(), Transform::IDENTITY);
    scene.add(Pass::World, None, 2, sprite(), Transform::IDENTITY);
    scene.teleport_view(looking((0.0, 0.0), eye));
    let groups = validate(&[deep(0..=0, 5.0), deep(1..=1, 20.0), deep(2..=2, 50.0)]).unwrap();
    let seen: Vec<(i32, f32)> = drawn(&scene, &groups)
        .iter()
        .map(|(item, _)| (item.layer, tint_alpha(&item.visual)))
        .collect();
    assert_eq!(seen, vec![(1, 0.5), (2, 1.0)]);
}

#[test]
fn a_bad_near_band_is_refused() {
    for near in [
        (-1.0, 2.0),
        (3.0, 2.0),
        (f64::NAN, 1.0),
        (0.0, f64::INFINITY),
    ] {
        let eye = Eye {
            near,
            ..Eye::new(0.0, 500.0)
        };
        assert!(eye.check().is_err(), "{near:?}");
    }
}

#[test]
fn billboard_motion_comes_from_the_placed_affines_at_each_step() {
    let mut scene = Scene::new();
    let node = scene.add(Pass::World, None, 0, sprite(), Transform::at(20.0, 0.0));
    scene.teleport_z(node, Some(80.0)).unwrap();
    let groups = validate(&[billboard(0..=0, 0.0)]).unwrap();
    let still = Eye::new(-100.0, 500.0);
    scene.teleport_view(looking((0.0, 0.0), still));
    scene.begin_step();
    scene.set_view(looking((0.0, 0.0), still));
    let frame = scene.frame(0.5, VIEWPORT);
    let parts = split(&frame, &groups, VIEWPORT);
    let world = &parts[0].frame.world;
    let item = &world.items[0];
    // A still node under a still eye: the same place at both steps.
    close_affine(
        world.views.1.then_local(item.current),
        world.views.0.then_local(item.previous),
        "still",
    );
    // Turning between the steps moves its place on screen by the turn (camera motion; step 8
    // makes it optional).
    scene.begin_step();
    let turned = Eye { yaw: 0.1, ..still };
    scene.set_view(looking((0.0, 0.0), turned));
    let frame = scene.frame(0.5, VIEWPORT);
    let parts = split(&frame, &groups, VIEWPORT);
    let world = &parts[0].frame.world;
    let item = &world.items[0];
    let before = world.views.0.then_local(item.previous).apply((0.0, 0.0));
    let after = world.views.1.then_local(item.current).apply((0.0, 0.0));
    let expected = (
        pinhole((0.0, 0.0), still, (20.0, 0.0), 80.0).0,
        pinhole((0.0, 0.0), turned, (20.0, 0.0), 80.0).0,
    );
    close(before.0, expected.0.0, "before");
    close(after.0, expected.1.0, "after");
    assert!(after.0 < before.0, "turning right moves it left");
}

// Step 3: direction views with a flipbook.

use engine_core::animation::{Clip, ClipFrame, ClipId, Mode, Player};
use engine_core::first_person::direction_view;
use engine_render::flipbook::{FrameImage, show};

/// Four views of a walking animal, one clip each, two frames a clip: view `v`'s frames are
/// textures `10 v` and `10 v + 1`.
fn four_views() -> Vec<Clip<FrameImage, ()>> {
    let frame = |id| ClipFrame {
        image: FrameImage {
            texture: TextureId(id),
            texels: (16.0, 16.0),
            size: (32.0, 32.0),
            anchor: (0.5, 1.0),
        },
        duration: 0.25,
        events: Vec::new(),
    };
    (0..4)
        .map(|v| Clip::new(vec![frame(10 * v), frame(10 * v + 1)], Mode::Loop))
        .collect()
}

/// The texture the node draws and whether it is flipped across.
fn shown(scene: &Scene) -> (u32, bool) {
    let frame = scene.frame(1.0, VIEWPORT);
    let item = &frame.world.items[0];
    let Visual::Sprite(sprite) = item.visual else {
        panic!("a sprite");
    };
    (sprite.texture.0, item.transform.m[0] < 0.0)
}

#[test]
fn a_flipbook_with_four_views_shows_the_view_its_heading_picks() {
    let clips = four_views();
    let mut scene = Scene::new();
    let node = scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY);
    let eye_yaw = 0.4;
    // Facing the eye, turned a quarter clockwise, away, and a quarter the other way; with
    // mirroring the last is view 1 flipped.
    let cases = [
        (eye_yaw + PI, (0, false)),
        (eye_yaw - PI / 2.0, (10, false)),
        (eye_yaw, (20, false)),
        (eye_yaw + PI / 2.0, (10, true)),
    ];
    for (heading, want) in cases {
        let pick = direction_view(heading, eye_yaw, 4, true);
        let player = Player::new(ClipId(pick.index));
        let flip = if pick.mirrored { -1.0 } else { 1.0 };
        scene.teleport(
            node,
            Transform {
                scale: (flip, 1.0),
                ..Transform::IDENTITY
            },
        );
        assert!(show(&mut scene, node, &player, &clips, Color::WHITE));
        assert_eq!(shown(&scene), want, "heading {heading}");
    }
    // The clip plays on as usual: past a quarter second, the second frame of the view.
    let mut player = Player::new(ClipId(direction_view(eye_yaw, eye_yaw, 4, true).index));
    player.advance(&clips, 0.3);
    scene.teleport(node, Transform::IDENTITY);
    show(&mut scene, node, &player, &clips, Color::WHITE);
    assert_eq!(shown(&scene), (21, false));
}

// Step 4: the pose's view, screen rays and projection.

use engine_core::first_person::{EyePose, floor_to_render, render_to_floor};
use engine_core::vec::Vec3;
use engine_render::first_person::view_from_pose;

fn close3(a: Vec3, b: Vec3, what: &str) {
    for (x, y, axis) in [(a.x, b.x, "x"), (a.y, b.y, "y"), (a.z, b.z, "z")] {
        assert!((x - y).abs() < 1e-7, "{what} {axis}: {a:?} against {b:?}");
    }
}

#[test]
fn a_pose_s_view_puts_the_eye_where_the_pose_is() {
    let pose = EyePose {
        yaw: 0.3,
        pitch: -0.1,
        ..EyePose::new(Vec3::new(12.0, -40.0, 48.0))
    };
    let view = view_from_pose(&pose, 1080.0);
    // The floor plan's x, the render's y is minus the height, and the depth is the floor's y.
    assert_eq!(view.center, (12.0, -48.0));
    let eye = view.eye.expect("an eye");
    assert_eq!((eye.depth, eye.yaw, eye.pitch), (-40.0, 0.3, -0.1));
    close(eye.focal, focal_for_fov(pose.fov, 1080.0), "focal");
    assert_eq!(eye.near, (0.0, 0.0));
    assert_eq!((view.zoom, view.rotation, view.distance), (1.0, 0.0, None));
}

/// Views to try rays on: turned, looking up and down, rolled, and M4's distance form.
fn views() -> Vec<View> {
    let pose = |yaw, pitch| {
        view_from_pose(
            &EyePose {
                yaw,
                pitch,
                ..EyePose::new(Vec3::new(5.0, -100.0, 30.0))
            },
            VIEWPORT.1,
        )
    };
    vec![
        pose(0.0, 0.0),
        pose(0.7, 0.0),
        pose(-1.1, 0.3),
        pose(2.5, -0.2),
        View {
            rotation: 0.15,
            ..pose(0.4, 0.1)
        },
        View {
            distance: Some(300.0),
            ..View::new((40.0, 20.0), 2.0)
        },
    ]
}

#[test]
fn projection_and_the_screen_ray_invert_each_other() {
    for view in views() {
        for screen in [(100.0, 50.0), (0.0, 0.0), (200.0, 100.0), (37.0, 81.0)] {
            let ray = view.ray(screen, VIEWPORT).expect("a ray");
            for depth in [1.0, 25.0, 400.0] {
                let point = ray.at(depth);
                let (back, ahead) = view.project(point, VIEWPORT).expect("in front");
                close(back.0, screen.0, &format!("{view:?} x"));
                close(back.1, screen.1, &format!("{view:?} y"));
                assert!(
                    (ahead - depth).abs() < 1e-9,
                    "{view:?}: {ahead} against {depth}"
                );
            }
        }
    }
}

#[test]
fn a_ray_starts_at_the_eye_and_has_one_unit_of_view_depth_per_unit() {
    let pose = EyePose {
        yaw: 0.6,
        pitch: 0.15,
        ..EyePose::new(Vec3::new(5.0, -100.0, 30.0))
    };
    let view = view_from_pose(&pose, VIEWPORT.1);
    let ray = view.ray((150.0, 20.0), VIEWPORT).unwrap();
    close3(ray.origin, floor_to_render(pose.position), "origin");
    let (_, ahead) = view.project(ray.at(10.0), VIEWPORT).unwrap();
    close(ahead, 10.0, "view depth");
    // Through the middle of the screen it is the pose's aim.
    let middle = view
        .ray((VIEWPORT.0 / 2.0, VIEWPORT.1 / 2.0), VIEWPORT)
        .unwrap();
    close3(render_to_floor(middle.direction), pose.aim(), "aim");
}

#[test]
fn a_ray_through_a_billboard_s_centre_hits_it() {
    let pose = EyePose {
        yaw: -0.4,
        pitch: 0.1,
        ..EyePose::new(Vec3::new(0.0, -100.0, 30.0))
    };
    let view = view_from_pose(&pose, VIEWPORT.1);
    let mut scene = Scene::new();
    let node = scene.add(Pass::World, None, 0, sprite(), Transform::at(-25.0, -12.0));
    scene.teleport_z(node, Some(60.0)).unwrap();
    scene.teleport_view(view);
    let groups = validate(&[billboard(0..=0, 40.0)]).unwrap();
    let items = drawn(&scene, &groups);
    let (item, on_screen) = &items[0];
    let screen = on_screen.apply((0.0, 0.0));
    let ray = view.ray(screen, VIEWPORT).unwrap();
    // The node's origin in the render's world: x, y and its depth (group 40 + Z 60).
    close3(
        ray.at(item.depth.unwrap()),
        Vec3::new(-25.0, -12.0, 100.0),
        "hit",
    );
    // And projecting the node's point gives where it is drawn.
    let (at, _) = view
        .project(Vec3::new(-25.0, -12.0, 100.0), VIEWPORT)
        .unwrap();
    close(at.0, screen.0, "x");
    close(at.1, screen.1, "y");
}

#[test]
fn a_flat_view_has_no_rays_and_points_behind_the_eye_have_no_projection() {
    let flat = View::new((0.0, 0.0), 1.0);
    assert_eq!(flat.ray((10.0, 10.0), VIEWPORT), None);
    assert_eq!(flat.project(Vec3::new(0.0, 0.0, 10.0), VIEWPORT), None);
    let view = view_from_pose(&EyePose::new(Vec3::new(0.0, 0.0, 0.0)), VIEWPORT.1);
    assert_eq!(
        view.project(Vec3::new(0.0, 0.0, 0.0), VIEWPORT),
        None,
        "at the eye"
    );
    assert_eq!(
        view.project(Vec3::new(3.0, 1.0, -5.0), VIEWPORT),
        None,
        "behind"
    );
    assert!(view.project(Vec3::new(3.0, 1.0, 5.0), VIEWPORT).is_some());
}

#[test]
fn projection_under_m4_s_distance_is_where_billboard_z_draws() {
    let view = View {
        distance: Some(300.0),
        ..View::new((40.0, 20.0), 2.0)
    };
    let mut scene = Scene::new();
    let node = scene.add(Pass::World, None, 0, sprite(), Transform::at(70.0, -10.0));
    scene.teleport_z(node, Some(50.0)).unwrap();
    scene.teleport_view(view);
    let groups = validate(&[billboard(0..=0, 100.0)]).unwrap();
    let items = drawn(&scene, &groups);
    let screen = items[0].1.apply((0.0, 0.0));
    let (at, ahead) = view
        .project(Vec3::new(70.0, -10.0, 150.0), VIEWPORT)
        .unwrap();
    close(at.0, screen.0, "x");
    close(at.1, screen.1, "y");
    close(ahead, 450.0, "300 in front plus 150 behind");
}

// Step 8: object-only motion blur (M5-Q13 B, a scene setting).

use engine_render::batch::{Region, batch};

/// Each split item's step motion on screen at its origin: its current place through the current
/// step's view less its previous place through the previous step's (what the instance carries).
fn motions(scene: &Scene, groups: &[LayerGroup]) -> Vec<(f64, f64)> {
    let frame = scene.frame(0.5, VIEWPORT);
    let mut out = Vec::new();
    for part in split(&frame, groups, VIEWPORT) {
        let (before, after) = part.frame.world.views;
        for item in &part.frame.world.items {
            let a = before.then_local(item.previous).apply((0.0, 0.0));
            let b = after.then_local(item.current).apply((0.0, 0.0));
            out.push((b.0 - a.0, b.1 - a.1));
        }
    }
    out
}

/// A scene with a still sprite in a billboard group and one in a flat group, the eye turning and
/// walking between two steps.
fn turning(objects_only: bool) -> Scene {
    let mut scene = Scene::new();
    let tree = scene.add(Pass::World, None, 0, sprite(), Transform::at(20.0, 0.0));
    scene.teleport_z(tree, Some(80.0)).unwrap();
    scene.add(Pass::World, None, 1, sprite(), Transform::at(-30.0, 5.0));
    scene.set_object_motion_only(objects_only);
    let eye = Eye::new(-100.0, 500.0);
    scene.teleport_view(looking((0.0, 0.0), eye));
    scene.begin_step();
    scene.set_view(looking(
        (3.0, 0.0),
        Eye {
            yaw: 0.1,
            depth: -90.0,
            ..eye
        },
    ));
    scene
}

fn turning_groups() -> Vec<LayerGroup> {
    validate(&[billboard(0..=0, 0.0), deep(1..=1, 50.0)]).unwrap()
}

#[test]
fn object_only_motion_is_off_by_default() {
    assert!(!Scene::new().object_motion_only());
    // Off, the camera's turn and walk move still things on screen, as before.
    let moved = motions(&turning(false), &turning_groups());
    assert_eq!(moved.len(), 2);
    for (dx, _) in &moved {
        assert!(dx.abs() > 1.0, "{moved:?}");
    }
}

#[test]
fn a_turn_gives_no_motion_to_still_nodes_when_only_objects_blur() {
    let scene = turning(true);
    assert!(scene.object_motion_only());
    for (dx, dy) in motions(&scene, &turning_groups()) {
        close(dx, 0.0, "across");
        close(dy, 0.0, "down");
    }
    // Both steps are seen through the current view.
    let frame = scene.frame(0.5, VIEWPORT);
    assert_eq!(frame.views.0, frame.views.1);
    assert_eq!(frame.world.views.0, frame.world.views.1);
}

#[test]
fn a_moving_node_keeps_its_own_motion_when_only_objects_blur() {
    let mut scene = Scene::new();
    let arrow = scene.add(Pass::World, None, 0, sprite(), Transform::at(0.0, 0.0));
    scene.teleport_z(arrow, Some(100.0)).unwrap();
    scene.set_object_motion_only(true);
    let eye = Eye::new(-100.0, 500.0);
    scene.teleport_view(looking((0.0, 0.0), eye));
    scene.begin_step();
    // The arrow flies 10 to the right while the eye turns.
    scene.set_transform(arrow, Transform::at(10.0, 0.0));
    let turned = Eye { yaw: 0.2, ..eye };
    scene.set_view(looking((0.0, 0.0), turned));
    let moved = motions(&scene, &validate(&[billboard(0..=0, 0.0)]).unwrap());
    // Its motion is where it is now less where it was, both through the turned eye.
    let expected = pinhole((0.0, 0.0), turned, (10.0, 0.0), 100.0).0.0
        - pinhole((0.0, 0.0), turned, (0.0, 0.0), 100.0).0.0;
    close(moved[0].0, expected, "across");
    assert!(moved[0].0 > 1.0);
}

#[test]
fn a_camera_pan_gives_no_motion_to_still_nodes_when_only_objects_blur() {
    // Not only first person: a flat camera's pan is the camera's motion too.
    let mut scene = Scene::new();
    scene.add(Pass::World, None, 0, sprite(), Transform::at(5.0, 5.0));
    scene.set_object_motion_only(true);
    scene.teleport_view(View::new((0.0, 0.0), 2.0));
    scene.begin_step();
    scene.set_view(View::new((40.0, 0.0), 2.0));
    let frame = scene.frame(0.5, VIEWPORT);
    let region = |_: TextureId| {
        Some(Region {
            page: 0,
            origin: (0.0, 0.0),
            page_size: (64.0, 64.0),
            normal: false,
            height: false,
            nearest: false,
        })
    };
    let batches = batch(&frame, region, |_| true, |_, _| None);
    assert!(batches.instances.iter().all(|i| i.motion == [0.0; 6]));
    // Turned off again, the pan moves it.
    scene.set_object_motion_only(false);
    let frame = scene.frame(0.5, VIEWPORT);
    let batches = batch(&frame, region, |_| true, |_, _| None);
    assert!(batches.instances.iter().any(|i| i.motion != [0.0; 6]));
}

#[test]
fn billboards_are_placed_looking_exactly_along_x() {
    // `DECISIONS.md`, 2026-11-17, "Track G: ground and trees vanish when the eye looks exactly
    // along x": at a quarter turn either way, tan(yaw) is about 1.6e16, and the turn must not be
    // carried as a pan of that size.
    let center = (0.0, -10.0);
    for (yaw, x) in [
        (std::f64::consts::FRAC_PI_2, 400.0),
        (-std::f64::consts::FRAC_PI_2, -400.0),
    ] {
        let eye = Eye {
            yaw,
            ..Eye::new(-100.0, 500.0)
        };
        let mut scene = Scene::new();
        // Ahead along x, a little to the side in depth.
        let node = scene.add(Pass::World, None, 0, sprite(), Transform::at(x, 5.0));
        scene.teleport_z(node, Some(-90.0)).unwrap();
        scene.teleport_view(looking(center, eye));
        let groups = validate(&[billboard(0..=0, 20.0)]).unwrap();
        let items = drawn(&scene, &groups);
        assert_eq!(items.len(), 1, "yaw {yaw}");
        let (_, on_screen) = &items[0];
        let (screen, ahead) = pinhole(center, eye, (x, 5.0), -70.0);
        assert!(ahead > 0.0);
        let at = on_screen.apply((0.0, 0.0));
        assert!(
            (at.0 - screen.0).abs() < 1e-6,
            "x at yaw {yaw}: {} against {}",
            at.0,
            screen.0
        );
        assert!(
            (at.1 - screen.1).abs() < 1e-6,
            "y at yaw {yaw}: {} against {}",
            at.1,
            screen.1
        );
    }
}

#[test]
fn a_flat_backdrop_stays_in_view_at_every_heading() {
    // `DECISIONS.md`, 2026-11-17, "Track G: flat backdrops stay in place at every heading": a
    // sky at parallax 0 pans by f · tan(yaw) as before at ordinary headings, and within a degree
    // of looking along x its pan is held at f · tan(89°), toward the side turned to, so a
    // backdrop that wide stays in view.
    let f = 500.0;
    let mut sky = LayerGroup::new(0..=0);
    sky.parallax = (0.0, 0.0);
    let turned = |yaw: f64| View {
        eye: Some(Eye {
            yaw,
            ..Eye::new(-100.0, f)
        }),
        ..eye_view((40.0, 20.0), -100.0, f)
    };
    let across =
        |yaw: f64| sky.view(turned(yaw)).matrix(VIEWPORT).apply((0.0, 0.0)).0 - VIEWPORT.0 / 2.0;
    // Ordinary headings: exactly as before, either side and past a quarter turn.
    for yaw in [0.0, 0.3, -1.2, 1.5, 1.55, 2.0, -3.0, 3.1] {
        assert_eq!(
            Eye {
                yaw,
                ..Eye::new(-100.0, f)
            }
            .pan()
            .0,
            0.0 - f * tan(yaw),
            "yaw {yaw}"
        );
    }
    let held = f * tan(89f64.to_radians());
    let quarter = std::f64::consts::FRAC_PI_2;
    for (yaw, pan) in [
        // Turning right moves the world left: up to the quarter turn the pan is -held.
        (quarter - 0.01, -held),
        (quarter - 1e-9, -held),
        (quarter, -held),
        // Past it the side flips, as tan does.
        (quarter + 1e-9, held),
        (-quarter, held),
        (-quarter + 1e-9, held),
        (3.0 * quarter, -held),
    ] {
        let at = across(yaw);
        assert!(at.is_finite(), "yaw {yaw}");
        assert!(
            (at - pan).abs() < 1e-6 * held,
            "yaw {yaw}: {at} against {pan}"
        );
    }
    // Just short of the hold, the pan is still tan's.
    let edge = 89f64.to_radians() - 1e-6;
    close(across(edge), -f * tan(edge), "just short of the hold");
}
