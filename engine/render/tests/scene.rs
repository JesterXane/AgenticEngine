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
            Visual::Light(_) | Visual::Ray(_) | Visual::Distortion(_) => {
                unreachable!("no lights or distortions here")
            }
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
    scene.teleport_view(View {
        center: (100.0, 50.0),
        zoom: 2.0,
    });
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
    scene.teleport_view(View {
        center: (0.0, 0.0),
        zoom: 1.0,
    });
    scene.begin_step();
    scene.set_view(View {
        center: (20.0, 0.0),
        zoom: 1.0,
    });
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
    assert_eq!(
        View::from_camera(&camera),
        View {
            center: (11.0, 18.0),
            zoom: 2.0
        }
    );
}
