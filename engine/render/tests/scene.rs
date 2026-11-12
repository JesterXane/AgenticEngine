//! The retained scene graph: nodes in two passes, hierarchy, layers, visibility,
//! interpolation between simulation steps, and the frame handed to a render backend.

use engine_render::color::Color;
use engine_render::scene::{
    DrawItem, MeshId, Pass, Rect, Scene, Sprite, TextId, TextureId, View, Visual,
};
use engine_render::transform::Transform;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEWPORT: (f64, f64) = (320.0, 180.0);

fn sprite(texture: u32) -> Visual {
    Visual::Sprite(Sprite {
        texture: TextureId(texture),
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 16.0,
            height: 16.0,
        },
        size: (16.0, 16.0),
        anchor: (0.5, 0.5),
        tint: Color::WHITE,
    })
}

fn mesh(id: u32) -> Visual {
    Visual::Mesh {
        mesh: MeshId(id),
        tint: Color::WHITE,
    }
}

/// The textures (or meshes, or texts) of a pass's items, in draw order.
fn order(items: &[DrawItem]) -> Vec<u32> {
    items
        .iter()
        .map(|item| match &item.visual {
            Visual::Sprite(s) => s.texture.0,
            Visual::Mesh { mesh, .. } => 100 + mesh.0,
            Visual::Text { text, .. } => 200 + text.0,
            Visual::Group => unreachable!("groups aren't drawn"),
            Visual::Light(_)
            | Visual::Ray(_)
            | Visual::Distortion(_)
            | Visual::Particles(_)
            | Visual::Water(_)
            | Visual::Glint(_)
            | Visual::Shaft(_) => unreachable!("none of these here"),
        })
        .collect()
}

#[test]
fn text_nodes_draw_in_order_like_other_visuals() {
    let mut scene = Scene::new();
    let text = Visual::Text {
        text: TextId(4),
        tint: Color::WHITE,
    };
    scene.add(Pass::World, None, 1, sprite(1), Transform::IDENTITY);
    scene.add(Pass::World, None, 0, text, Transform::at(2.0, 3.0));
    let frame = scene.frame(1.0, VIEWPORT);
    assert_eq!(order(&frame.world.items), [204, 1]);
    assert_eq!(frame.world.items[0].visual, text);
}

#[test]
fn items_draw_by_layer_then_tree_order() {
    let mut scene = Scene::new();
    let a = scene.add(Pass::World, None, 1, sprite(1), Transform::IDENTITY);
    scene.add(Pass::World, None, 0, sprite(2), Transform::IDENTITY);
    scene.add(Pass::World, Some(a), 1, sprite(3), Transform::IDENTITY);
    scene.add(Pass::World, None, 1, mesh(4), Transform::IDENTITY);
    scene.add(Pass::World, Some(a), 0, sprite(5), Transform::IDENTITY);
    let frame = scene.frame(1.0, VIEWPORT);
    // Tree order is a (1), its children 3 and 5, then the roots 2 and mesh 4. Layer 0 keeps
    // that order (5 before 2); layer 1 follows (1, 3, 104).
    assert_eq!(order(&frame.world.items), [5, 2, 1, 3, 104]);
    assert!(frame.screen.items.is_empty());
}

#[test]
fn children_inherit_their_parents_transform() {
    let mut scene = Scene::new();
    let body = scene.add(
        Pass::World,
        None,
        0,
        Visual::Group,
        Transform {
            translation: (100.0, 50.0),
            rotation: 0.0,
            scale: (2.0, 2.0),
        },
    );
    let arm = scene.add(
        Pass::World,
        Some(body),
        0,
        sprite(1),
        Transform::at(5.0, 0.0),
    );
    let frame = scene.frame(1.0, VIEWPORT);
    assert_eq!(frame.world.items.len(), 1, "groups aren't drawn");
    let item = &frame.world.items[0];
    assert_eq!(item.node, arm);
    assert_eq!(item.transform.apply((0.0, 0.0)), (110.0, 50.0));
}

#[test]
fn hiding_a_node_hides_its_subtree() {
    let mut scene = Scene::new();
    let parent = scene.add(Pass::World, None, 0, sprite(1), Transform::IDENTITY);
    scene.add(Pass::World, Some(parent), 0, sprite(2), Transform::IDENTITY);
    scene.add(Pass::World, None, 0, sprite(3), Transform::IDENTITY);
    assert!(scene.set_visible(parent, false));
    assert_eq!(order(&scene.frame(1.0, VIEWPORT).world.items), [3]);
    scene.set_visible(parent, true);
    assert_eq!(order(&scene.frame(1.0, VIEWPORT).world.items), [1, 2, 3]);
}

#[test]
fn transforms_blend_from_the_previous_step_by_alpha() {
    let mut scene = Scene::new();
    let node = scene.add(Pass::World, None, 0, sprite(1), Transform::at(0.0, 0.0));
    assert_eq!(
        scene.frame(0.5, VIEWPORT).world.items[0]
            .transform
            .apply((0.0, 0.0)),
        (0.0, 0.0),
        "a new node doesn't blend in from anywhere"
    );
    scene.begin_step();
    assert!(scene.set_transform(node, Transform::at(10.0, -4.0)));
    let at = |scene: &Scene, alpha| {
        scene.frame(alpha, VIEWPORT).world.items[0]
            .transform
            .apply((0.0, 0.0))
    };
    assert_eq!(at(&scene, 0.0), (0.0, 0.0));
    assert_eq!(at(&scene, 0.5), (5.0, -2.0));
    assert_eq!(at(&scene, 1.0), (10.0, -4.0));
    scene.begin_step();
    assert!(scene.teleport(node, Transform::at(500.0, 0.0)));
    assert_eq!(at(&scene, 0.25), (500.0, 0.0), "a teleport doesn't blend");
}

#[test]
fn removing_a_node_removes_its_subtree() {
    let mut scene = Scene::new();
    let parent = scene.add(Pass::World, None, 0, sprite(1), Transform::IDENTITY);
    let child = scene.add(Pass::World, Some(parent), 0, sprite(2), Transform::IDENTITY);
    scene.add(Pass::World, None, 0, sprite(3), Transform::IDENTITY);
    assert_eq!(scene.len(), 3);
    assert!(scene.remove(parent));
    assert_eq!(scene.len(), 1);
    assert!(!scene.contains(child));
    assert!(!scene.remove(parent), "already gone");
    assert!(!scene.set_transform(child, Transform::IDENTITY));
    assert_eq!(order(&scene.frame(1.0, VIEWPORT).world.items), [3]);
}

#[test]
fn removing_a_child_keeps_its_siblings_in_order() {
    let mut scene = Scene::new();
    let parent = scene.add(Pass::World, None, 0, Visual::Group, Transform::IDENTITY);
    let kids: Vec<_> = (1..=3)
        .map(|i| scene.add(Pass::World, Some(parent), 0, sprite(i), Transform::IDENTITY))
        .collect();
    scene.remove(kids[1]);
    scene.add(Pass::World, Some(parent), 0, sprite(4), Transform::IDENTITY);
    assert_eq!(order(&scene.frame(1.0, VIEWPORT).world.items), [1, 3, 4]);
}

#[test]
fn the_world_pass_is_seen_through_the_view_and_the_screen_pass_is_not() {
    let mut scene = Scene::new();
    scene.add(Pass::World, None, 0, sprite(1), Transform::at(110.0, 60.0));
    scene.add(Pass::Screen, None, 0, sprite(2), Transform::at(8.0, 8.0));
    scene.teleport_view(View::new((100.0, 50.0), 2.0));
    let frame = scene.frame(1.0, VIEWPORT);
    // (110, 60) is 10 right and 10 below the center; at zoom 2 that's 20 from the
    // viewport's middle (160, 90).
    let world = &frame.world;
    let p = world.view.apply(world.items[0].transform.apply((0.0, 0.0)));
    assert_eq!(p, (180.0, 110.0));
    let screen = &frame.screen;
    assert_eq!(
        screen
            .view
            .apply(screen.items[0].transform.apply((0.0, 0.0))),
        (8.0, 8.0)
    );
}

#[test]
fn the_view_blends_between_steps_too() {
    let mut scene = Scene::new();
    scene.teleport_view(View::new((0.0, 0.0), 1.0));
    scene.begin_step();
    scene.set_view(View::new((20.0, 0.0), 1.0));
    let view = scene.frame(0.5, VIEWPORT).world.view;
    assert_eq!(
        view.apply((10.0, 0.0)),
        (160.0, 90.0),
        "centered on (10, 0)"
    );
}

#[test]
fn layers_visuals_and_stale_handles() {
    let mut scene = Scene::new();
    let a = scene.add(Pass::World, None, 0, sprite(1), Transform::IDENTITY);
    let b = scene.add(Pass::World, None, 0, sprite(2), Transform::IDENTITY);
    assert!(scene.set_layer(a, 5));
    assert_eq!(order(&scene.frame(1.0, VIEWPORT).world.items), [2, 1]);
    assert!(scene.set_visual(b, mesh(7)));
    assert_eq!(order(&scene.frame(1.0, VIEWPORT).world.items), [107, 1]);
    scene.remove(b);
    assert!(!scene.set_layer(b, 1));
    assert!(!scene.set_visual(b, sprite(1)));
    assert!(!scene.set_visible(b, false));
    assert!(!scene.teleport(b, Transform::IDENTITY));
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
#[should_panic(expected = "pass")]
fn a_child_must_be_in_its_parents_pass() {
    let mut scene = Scene::new();
    let parent = scene.add(Pass::World, None, 0, Visual::Group, Transform::IDENTITY);
    scene.add(
        Pass::Screen,
        Some(parent),
        0,
        sprite(1),
        Transform::IDENTITY,
    );
}

#[test]
fn the_view_follows_a_camera_with_its_offset_and_zoom() {
    use engine_core::camera::{Camera, CameraRig};
    let mut camera = Camera::new(CameraRig::default(), (10.0, 20.0));
    camera.offset = (1.0, -2.0);
    camera.zoom = 2.0;
    assert_eq!(View::from_camera(&camera), View::new((11.0, 18.0), 2.0));
}

#[test]
fn a_shaken_view_adds_the_offset_and_roll_and_keeps_the_rest() {
    use engine_core::camera::{Camera, CameraRig};
    use engine_core::shake::ShakeSample;
    let mut camera = Camera::new(CameraRig::default(), (10.0, 20.0));
    camera.zoom = 2.0;
    camera.distance = Some(500.0);
    let sample = ShakeSample {
        offset: (1.5, -0.5),
        roll: 0.05,
    };
    let shaken = View::from_camera(&camera).shaken(sample);
    // The same as putting the offset on the camera.
    camera.offset = sample.offset;
    let expected = View {
        rotation: 0.05,
        ..View::from_camera(&camera)
    };
    assert_eq!(shaken, expected);
    assert_eq!(shaken.distance, Some(500.0));
    assert_eq!(
        View::new((3.0, 4.0), 1.0).shaken(ShakeSample::NONE),
        View::new((3.0, 4.0), 1.0)
    );
}

// The rotating camera (`DECISIONS.md`, "3b-C step 5").

fn near(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9
}

#[test]
fn a_level_view_maps_as_before_and_a_turned_one_turns_the_world_the_other_way() {
    let level = View::new((100.0, 50.0), 2.0);
    assert_eq!(
        level.matrix(VIEWPORT).m,
        [2.0, 0.0, 0.0, 2.0, 160.0 - 200.0, 90.0 - 100.0]
    );
    // A quarter turn clockwise of the camera: a point right of the center shows above it.
    let turned = View {
        rotation: std::f64::consts::FRAC_PI_2,
        ..level
    };
    let m = turned.matrix(VIEWPORT);
    assert!(
        near(m.apply((100.0, 50.0)), (160.0, 90.0)),
        "the center stays put"
    );
    assert!(near(m.apply((110.0, 50.0)), (160.0, 70.0)));
    assert!(near(m.apply((100.0, 60.0)), (180.0, 90.0)));
}

#[test]
fn a_turned_views_world_bounds_cover_every_corner_of_the_viewport() {
    let view = View {
        rotation: 0.6,
        ..View::new((30.0, -20.0), 1.5)
    };
    let (left, top, right, bottom) = view.world_bounds(VIEWPORT);
    let m = view.matrix(VIEWPORT);
    // The inverse of the view's map, for the viewport's corners.
    let [a, b, c, d, e, f] = m.m;
    let det = a * d - b * c;
    let to_world = |(x, y): (f64, f64)| {
        let (x, y) = (x - e, y - f);
        ((d * x - c * y) / det, (a * y - b * x) / det)
    };
    for corner in [(0.0, 0.0), (VIEWPORT.0, 0.0), (0.0, VIEWPORT.1), VIEWPORT] {
        let (x, y) = to_world(corner);
        assert!(
            x >= left - 1e-9 && x <= right + 1e-9 && y >= top - 1e-9 && y <= bottom + 1e-9,
            "{corner:?} lands at ({x}, {y}), outside {:?}",
            (left, top, right, bottom)
        );
    }
    // Level, the bounds are the viewport exactly.
    let level = View::new((30.0, -20.0), 1.5);
    let (l, t, r, b) = level.world_bounds(VIEWPORT);
    assert!(near((l, t), (30.0 - 160.0 / 1.5, -20.0 - 90.0 / 1.5)));
    assert!(near((r, b), (30.0 + 160.0 / 1.5, -20.0 + 90.0 / 1.5)));
}

#[test]
fn the_frames_view_blends_its_rotation_and_the_screen_pass_stays_upright() {
    let mut scene = Scene::new();
    scene.teleport_view(View::new((0.0, 0.0), 1.0));
    scene.set_view(View {
        rotation: 0.4,
        ..View::new((0.0, 0.0), 1.0)
    });
    let frame = scene.frame(0.5, VIEWPORT);
    assert!((frame.view.rotation - 0.2).abs() < 1e-12);
    assert_eq!(frame.world.view, frame.view.matrix(VIEWPORT));
    assert_eq!(
        frame.screen.view,
        engine_render::transform::Affine::IDENTITY
    );
}

#[test]
fn layer_groups_turn_with_the_camera_whatever_their_parallax() {
    use engine_render::groups::LayerGroup;
    let mut group = LayerGroup::new(-10..=10);
    group.parallax = (0.5, 0.25);
    let view = View {
        rotation: -1.1,
        ..View::new((40.0, 20.0), 1.0)
    };
    let seen = group.view(view);
    assert_eq!(seen.rotation, -1.1);
    assert_eq!(seen.center, (20.0, 5.0));
}

// The clocks (`DECISIONS.md`, "3c step 1b"): a real time beside the scaled one, and a clock per
// node, inherited down the tree.

#[test]
fn the_real_time_blends_and_teleports_like_the_scene_time() {
    let mut scene = Scene::new();
    scene.teleport_time(1.0);
    scene.teleport_real_time(10.0);
    scene.begin_step();
    scene.set_time(1.5);
    scene.set_real_time(12.0);
    let frame = scene.frame(0.5, (100.0, 100.0));
    assert_eq!(frame.time, 1.25);
    assert_eq!(frame.real_time, 11.0);
    scene.teleport_real_time(20.0);
    assert_eq!(scene.frame(0.0, (100.0, 100.0)).real_time, 20.0);
}

#[test]
fn a_node_s_clock_picks_its_time_and_its_subtree_inherits_it() {
    use engine_render::scene::Clock;
    let mut scene = Scene::new();
    scene.teleport_time(2.0);
    scene.teleport_real_time(7.0);
    let ui = scene.add(Pass::Screen, None, 0, Visual::Group, Transform::IDENTITY);
    let child = scene.add(Pass::Screen, Some(ui), 0, sprite(1), Transform::IDENTITY);
    let back = scene.add(Pass::Screen, Some(ui), 0, sprite(2), Transform::IDENTITY);
    let grandchild = scene.add(Pass::Screen, Some(back), 0, sprite(3), Transform::IDENTITY);
    let world = scene.add(Pass::World, None, 0, sprite(4), Transform::IDENTITY);
    let time_of = |scene: &Scene, node| {
        let frame = scene.frame(1.0, (100.0, 100.0));
        frame
            .world
            .items
            .iter()
            .chain(&frame.screen.items)
            .find(|i| i.node == node)
            .map(|i| i.time)
    };
    // Scaled by default.
    assert_eq!(time_of(&scene, child), Some(2.0));
    assert_eq!(time_of(&scene, world), Some(2.0));
    assert!(scene.set_clock(ui, Some(Clock::Real)));
    assert!(scene.set_clock(back, Some(Clock::Scaled)));
    assert_eq!(
        time_of(&scene, child),
        Some(7.0),
        "inherited from its parent"
    );
    assert_eq!(time_of(&scene, back), Some(2.0), "its own clock wins");
    assert_eq!(
        time_of(&scene, grandchild),
        Some(2.0),
        "from the nearest set"
    );
    assert_eq!(
        time_of(&scene, world),
        Some(2.0),
        "another tree is untouched"
    );
    assert!(scene.set_clock(back, None));
    assert_eq!(
        time_of(&scene, grandchild),
        Some(7.0),
        "none inherits again"
    );
    scene.remove(world);
    assert!(!scene.set_clock(world, Some(Clock::Real)), "a stale handle");
}

// The screen flash (`DECISIONS.md`, "3c step 2, flash").

#[test]
fn the_screen_flash_is_off_by_default_checked_and_blended_between_steps() {
    use engine_render::scene::ScreenFlash;
    let mut scene = Scene::new();
    assert_eq!(
        scene.frame(1.0, (10.0, 10.0)).screen_flash,
        ScreenFlash::OFF
    );
    assert!(!ScreenFlash::OFF.is_on());
    let white = |amount| ScreenFlash {
        color: Color::WHITE,
        amount,
    };
    scene.teleport_screen_flash(white(1.0)).unwrap();
    scene.begin_step();
    scene.set_screen_flash(white(0.0)).unwrap();
    let half = scene.frame(0.5, (10.0, 10.0)).screen_flash;
    assert_eq!(half.amount, 0.5);
    assert_eq!(half.light(), [0.5, 0.5, 0.5]);
    assert!(scene.set_screen_flash(white(-1.0)).is_err());
    assert!(scene.set_screen_flash(white(f32::NAN)).is_err());
    assert_eq!(
        scene.screen_flash(),
        white(0.0),
        "a bad flash changes nothing"
    );
}

// Draw order inside a sort root (`DECISIONS.md`, "3c-A step 3, slot draw order").

#[test]
fn draw_order_reorders_items_inside_a_sort_root_only() {
    use engine_render::scene::{Pass, Scene, Visual};
    use engine_render::transform::Transform;
    let mut scene = Scene::new();
    let mesh = |id| Visual::Mesh {
        mesh: engine_render::scene::MeshId(id),
        tint: engine_render::color::Color::WHITE,
    };
    // Rig A: a child bone's art (drawn first by tree order) given a higher draw order than its
    // parent's art; then rig B after it.
    let a = scene.add(Pass::World, None, 0, Visual::Group, Transform::IDENTITY);
    let bone = scene.add(Pass::World, Some(a), 0, Visual::Group, Transform::IDENTITY);
    let arm = scene.add(Pass::World, Some(bone), 0, mesh(1), Transform::IDENTITY);
    let body = scene.add(Pass::World, Some(a), 0, mesh(2), Transform::IDENTITY);
    let b = scene.add(Pass::World, None, 0, mesh(3), Transform::IDENTITY);
    let order = |scene: &Scene| -> Vec<_> {
        let frame = scene.frame(1.0, (100.0, 100.0));
        frame.world.items.iter().map(|i| i.node).collect()
    };
    assert_eq!(order(&scene), [arm, body, b], "tree order by default");
    assert!(scene.set_draw_order(bone, Some(2)));
    assert!(scene.set_draw_order(body, Some(1)));
    // The arm inherits its bone's 2 and draws after the body's 1; rig B keeps its place after A.
    assert_eq!(order(&scene), [body, arm, b]);
    // A draw order on another unit's root doesn't move it ahead of A.
    scene.set_draw_order(b, Some(-5));
    assert_eq!(order(&scene), [body, arm, b]);
}
