//! Depth per layer group, the view's distance and billboard Z (M4 steps 1, 2 and 5 in
//! `docs/design/g-depth-animation.md`; `DECISIONS.md`, 2026-11-09, "Track G, ... M4 depth" and
//! "Track G wave 1, the builders' questions").
//!
//! With the camera `D` in front of the playfield plane and a group `d` behind it, the group draws
//! at scale `s = D / (D + d)` and scrolls by `s`: its view is (center · parallax, zoom · s · zoom
//! factor), its art-directed factors multiplying. A billboard group draws a node at Z at
//! `D / (D + d + z)`, shifted toward the vanishing point (the view's center), still facing the
//! camera.

use engine_core::camera::{Camera, CameraRig};
use engine_render::batch::{Region, batch};
use engine_render::color::Color;
use engine_render::groups::{LayerGroup, split, validate};
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::transform::{Affine, Transform};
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

/// A view at `center` and `zoom` with the camera `distance` in front of the playfield.
fn at_distance(center: (f64, f64), zoom: f64, distance: f64) -> View {
    View {
        distance: Some(distance),
        ..View::new(center, zoom)
    }
}

fn deep(layers: std::ops::RangeInclusive<i32>, depth: f64) -> LayerGroup {
    LayerGroup {
        depth: Some(depth),
        ..LayerGroup::new(layers)
    }
}

// Step 1: depth per group.

#[test]
fn a_view_and_a_group_have_no_distance_or_depth_by_default() {
    let view = View::new((1.0, 2.0), 3.0);
    assert_eq!(
        (view.center, view.zoom, view.distance),
        ((1.0, 2.0), 3.0, None)
    );
    let group = LayerGroup::new(0..=0);
    assert_eq!(group.depth, None);
    assert!(!group.billboard);
}

#[test]
fn a_group_without_depth_or_a_view_without_distance_is_unchanged() {
    let mut far = LayerGroup::new(0..=0);
    far.parallax = (0.5, 0.25);
    far.zoom = 0.5;
    let flat = View::new((40.0, 20.0), 2.0);
    let today = View::new((20.0, 5.0), 1.0);
    assert_eq!(far.view(flat), today);
    // A distance alone changes nothing for a group without depth.
    let seen = far.view(at_distance((40.0, 20.0), 2.0, 300.0));
    assert_eq!((seen.center, seen.zoom), (today.center, today.zoom));
    // A depth alone changes nothing without a distance.
    far.depth = Some(100.0);
    assert_eq!(far.view(flat), today);
}

#[test]
fn depth_0_is_the_playfield_plane() {
    let view = at_distance((40.0, 20.0), 2.0, 300.0);
    let plane = deep(0..=0, 0.0);
    assert_eq!(plane.depth_scale(view), Some(1.0));
    let seen = plane.view(view);
    assert_eq!((seen.center, seen.zoom), ((40.0, 20.0), 2.0));
}

#[test]
fn a_group_draws_at_d_over_d_plus_its_depth_and_scrolls_by_it() {
    let view = at_distance((40.0, 20.0), 2.0, 300.0);
    let far = deep(0..=0, 100.0);
    assert_eq!(far.depth_scale(view), Some(0.75), "300 / 400");
    let seen = far.view(view);
    // The center is the camera's (parallax 1); the zoom carries s.
    assert_eq!((seen.center, seen.zoom), ((40.0, 20.0), 1.5));
    // So moving the camera 10 moves the group's art 10 · zoom · s on screen.
    let moved = far.view(at_distance((50.0, 20.0), 2.0, 300.0));
    let shift =
        seen.matrix(VIEWPORT).apply((0.0, 0.0)).0 - moved.matrix(VIEWPORT).apply((0.0, 0.0)).0;
    assert_eq!(shift, 15.0);
    // A group in front of the playfield is bigger.
    assert_eq!(
        deep(0..=0, -100.0).depth_scale(view),
        Some(1.5),
        "300 / 200"
    );
}

#[test]
fn art_directed_factors_multiply_the_depth() {
    let view = at_distance((40.0, 20.0), 2.0, 300.0);
    let mut far = deep(0..=0, 100.0);
    far.parallax = (0.5, 0.25);
    far.zoom = 2.0;
    let seen = far.view(view);
    assert_eq!((seen.center, seen.zoom), ((20.0, 5.0), 3.0), "2 · 0.75 · 2");
    // A painted backdrop keeps its painted size with zoom 1/s.
    far.zoom = 1.0 / 0.75;
    far.parallax = (1.0, 1.0);
    assert_eq!(far.view(view).zoom, 2.0 * 0.75 * (1.0 / 0.75));
}

#[test]
fn groups_at_or_behind_the_camera_are_not_drawn() {
    let view = at_distance((0.0, 0.0), 1.0, 300.0);
    assert_eq!(deep(0..=0, -300.0).depth_scale(view), None, "at the camera");
    assert_eq!(deep(0..=0, -400.0).depth_scale(view), None, "behind it");
    let mut scene = Scene::new();
    scene.teleport_view(view);
    scene.add(Pass::World, None, -1, sprite(), Transform::IDENTITY);
    scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY);
    scene.add(Pass::World, None, 1, sprite(), Transform::IDENTITY);
    let groups = validate(&[deep(-1..=-1, 100.0), deep(1..=1, -300.0)]).unwrap();
    let frame = scene.frame(1.0, VIEWPORT);
    let parts = split(&frame, &groups, VIEWPORT);
    let layers: Vec<i32> = parts
        .iter()
        .flat_map(|g| g.frame.world.items.iter().map(|i| i.layer))
        .collect();
    assert_eq!(layers, [-1, 0], "the group at the camera is left out");
}

#[test]
fn bad_depths_are_refused() {
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(validate(&[deep(0..=0, bad)]).is_err(), "{bad}");
    }
    assert!(validate(&[deep(0..=0, -50.0)]).is_ok(), "in front is fine");
}

#[test]
fn a_distance_that_isnt_above_0_and_finite_is_the_flat_view() {
    let far = deep(0..=0, 100.0);
    for bad in [0.0, -300.0, f64::NAN, f64::INFINITY] {
        assert_eq!(
            far.depth_scale(at_distance((0.0, 0.0), 1.0, bad)),
            Some(1.0),
            "{bad}"
        );
    }
}

#[test]
fn a_groups_views_at_both_steps_follow_the_dolly() {
    let mut scene = Scene::new();
    scene.teleport_view(at_distance((0.0, 0.0), 1.0, 300.0));
    scene.begin_step();
    scene.set_view(at_distance((0.0, 0.0), 1.0, 100.0));
    scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY);
    let groups = validate(&[deep(0..=0, 100.0)]).unwrap();
    let frame = scene.frame(0.5, VIEWPORT);
    // The distance blends like the view: 200 halfway.
    assert_eq!(frame.view.distance, Some(200.0));
    let part = &split(&frame, &groups, VIEWPORT)[0];
    assert_eq!(part.frame.world.view.m[0], 200.0 / 300.0);
    assert_eq!(part.frame.world.views.0.m[0], 0.75, "previous: 300 / 400");
    assert_eq!(part.frame.world.views.1.m[0], 0.5, "current: 100 / 200");
}

#[test]
fn a_new_distance_with_none_before_holds_over_the_step() {
    let mut scene = Scene::new();
    scene.begin_step();
    scene.set_view(at_distance((0.0, 0.0), 1.0, 100.0));
    assert_eq!(scene.frame(0.0, VIEWPORT).view.distance, Some(100.0));
    scene.begin_step();
    scene.set_view(View::new((0.0, 0.0), 1.0));
    assert_eq!(scene.frame(0.5, VIEWPORT).view.distance, None);
}

// Step 2: the camera's distance.

#[test]
fn the_cameras_view_carries_its_distance() {
    let mut camera = Camera::new(CameraRig::default(), (10.0, 20.0));
    assert_eq!(View::from_camera(&camera).distance, None);
    camera.distance = Some(250.0);
    let view = View::from_camera(&camera);
    assert_eq!(
        (view.center, view.zoom, view.distance),
        ((10.0, 20.0), 1.0, Some(250.0))
    );
}

// Step 5: billboard Z.

fn region(_: TextureId) -> Option<Region> {
    Some(Region {
        page: 0,
        origin: (0.0, 0.0),
        page_size: (64.0, 64.0),
        normal: false,
        height: false,
        nearest: false,
    })
}

/// A billboard group at `depth` over layer 0, seen from 300 in front with (100, 50) at the
/// viewport's middle, and one sprite at (140, 50) with Z `z`.
fn billboard(depth: f64, z: Option<f64>) -> (Scene, Vec<LayerGroup>) {
    let mut scene = Scene::new();
    scene.teleport_view(at_distance((100.0, 50.0), 1.0, 300.0));
    let node = scene.add(Pass::World, None, 0, sprite(), Transform::at(140.0, 50.0));
    scene.teleport_z(node, z).unwrap();
    let group = LayerGroup {
        billboard: true,
        ..deep(0..=0, depth)
    };
    (scene, validate(&[group]).unwrap())
}

fn projected(scene: &Scene, groups: &[LayerGroup]) -> Vec<Affine> {
    let frame = scene.frame(1.0, VIEWPORT);
    split(&frame, groups, VIEWPORT)
        .iter()
        .flat_map(|g| g.frame.world.items.iter().map(|i| i.transform))
        .collect()
}

#[test]
fn a_billboard_node_behind_its_group_shrinks_toward_the_vanishing_point() {
    // z 100: 300 / 400 = 0.75 of the way from the view's center (100, 50).
    let (scene, groups) = billboard(0.0, Some(100.0));
    assert_eq!(
        projected(&scene, &groups),
        [Affine {
            m: [0.75, 0.0, 0.0, 0.75, 130.0, 50.0]
        }]
    );
}

#[test]
fn a_billboard_node_in_front_of_its_group_grows_away_from_it() {
    // z -100: 300 / 200 = 1.5.
    let (scene, groups) = billboard(0.0, Some(-100.0));
    assert_eq!(
        projected(&scene, &groups),
        [Affine {
            m: [1.5, 0.0, 0.0, 1.5, 160.0, 50.0]
        }]
    );
}

#[test]
fn billboard_z_is_relative_to_the_groups_own_depth() {
    // The group at 100 already draws at 0.75; the node at z 100 more at 300 / 500 overall, so
    // 0.8 of the group's scale about the group's view center.
    let (scene, groups) = billboard(100.0, Some(100.0));
    let m = projected(&scene, &groups)[0].m;
    assert!(
        (m[0] - 0.8).abs() < 1e-12 && (m[4] - 132.0).abs() < 1e-12,
        "{m:?}"
    );
}

#[test]
fn nodes_without_z_and_groups_without_billboarding_are_unchanged() {
    let (scene, groups) = billboard(0.0, None);
    assert_eq!(
        projected(&scene, &groups),
        [Transform::at(140.0, 50.0).matrix()]
    );
    let (scene, _) = billboard(0.0, Some(100.0));
    let plain = validate(&[deep(0..=0, 0.0)]).unwrap();
    assert_eq!(
        projected(&scene, &plain),
        [Transform::at(140.0, 50.0).matrix()]
    );
}

#[test]
fn a_billboard_node_at_or_behind_the_camera_is_not_drawn() {
    let (scene, groups) = billboard(0.0, Some(-300.0));
    assert!(projected(&scene, &groups).is_empty());
    let (scene, groups) = billboard(0.0, Some(-450.0));
    assert!(projected(&scene, &groups).is_empty());
}

#[test]
fn billboard_motion_comes_from_the_projected_affines() {
    // Still, but its Z moves from 0 to 100 over the step: the instance shrinks from 8 to 6
    // pixels and slides from x 140 to 130 (the view maps world units to pixels one to one).
    let (mut scene, groups) = billboard(0.0, Some(0.0));
    scene.begin_step();
    let node = scene.frame(1.0, VIEWPORT).world.items[0].node;
    scene.set_z(node, Some(100.0)).unwrap();
    let frame = scene.frame(1.0, VIEWPORT);
    let part = &split(&frame, &groups, VIEWPORT)[0];
    let item = &part.frame.world.items[0];
    assert_eq!(item.previous, Transform::at(140.0, 50.0).matrix());
    assert_eq!(
        item.current,
        Affine {
            m: [0.75, 0.0, 0.0, 0.75, 130.0, 50.0]
        }
    );
    let b = batch(&part.frame, region, |_| true, |_, _| None);
    assert_eq!(b.instances[0].affine, [6.0, 0.0, 0.0, 6.0, 130.0, 50.0]);
    assert_eq!(b.instances[0].motion, [-2.0, 0.0, 0.0, -2.0, -10.0, 0.0]);
}

#[test]
fn z_and_depth_reach_draw_items() {
    // Each item carries its Z down the tree (interpolated and at both steps) and its depth for
    // fog: Z in the scene's frame, plus its group's depth once split.
    let mut scene = Scene::new();
    scene.teleport_view(at_distance((0.0, 0.0), 1.0, 300.0));
    let parent = scene.add(Pass::World, None, 0, Visual::Group, Transform::IDENTITY);
    scene.teleport_z(parent, Some(10.0)).unwrap();
    let child = scene.add(Pass::World, Some(parent), 0, sprite(), Transform::IDENTITY);
    scene.begin_step();
    scene.set_z(child, Some(4.0)).unwrap();
    let plain = scene.add(Pass::World, None, 0, sprite(), Transform::IDENTITY);
    let frame = scene.frame(0.5, VIEWPORT);
    let item = |h| {
        frame
            .world
            .items
            .iter()
            .find(|i| i.node == h)
            .unwrap()
            .clone()
    };
    let c = item(child);
    assert_eq!(
        (c.z, c.z_previous, c.z_current),
        (Some(14.0), Some(14.0), Some(14.0))
    );
    assert_eq!(c.depth, Some(14.0));
    assert_eq!(item(plain).depth, None);
    let parts = split(&frame, &validate(&[deep(0..=0, 100.0)]).unwrap(), VIEWPORT);
    let depths: Vec<Option<f64>> = parts[0].frame.world.items.iter().map(|i| i.depth).collect();
    assert_eq!(depths, [Some(114.0), Some(100.0)]);
}
