//! Rigs in the scene (3c-A step 2d; `DECISIONS.md`, track G "M6 rest": rigs are node hierarchies
//! with front and back copies; design `docs/design/g-animation-particles.md`, M6-Q17 C): each bone
//! a group node under its parent bone's, attachments child nodes, the rig's root a sort root; the
//! game syncs each step's pose into the bones' transforms.

use engine_core::skeleton::{Bone, Skeleton};
use engine_render::color::Color;
use engine_render::rig::{add_rig, attach, sync};
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, Visual};
use engine_render::transform::{Affine, Transform};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn close(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9
}

/// A body with an upper arm, and a forearm at the upper arm's end (20 along it).
fn arm() -> Skeleton {
    Skeleton::new(vec![
        Bone::new("body", None, Transform::IDENTITY, 30.0),
        Bone::new("upper", Some(0), Transform::at(0.0, -20.0), 20.0),
        Bone::new("fore", Some(1), Transform::at(20.0, 0.0), 20.0),
    ])
    .unwrap()
}

/// A sprite to read a node's frame transform by (the scene draws it whether or not its
/// texture is loaded).
fn probe() -> Visual {
    Visual::Sprite(Sprite {
        texture: TextureId(1),
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
        },
        size: (1.0, 1.0),
        anchor: (0.0, 0.0),
        tint: Color::WHITE,
    })
}

fn origin(frame_item: &Affine) -> (f64, f64) {
    frame_item.apply((0.0, 0.0))
}

#[test]
fn a_rig_is_a_tree_of_group_nodes_under_a_sort_root() {
    let s = arm();
    let mut scene = Scene::new();
    let rig = add_rig(
        &mut scene,
        Pass::World,
        None,
        2,
        Transform::at(100.0, 50.0),
        &s,
    );
    assert_eq!(rig.bones.len(), 3);
    let hand = attach(&mut scene, &rig, 2, Visual::Group, Transform::at(20.0, 0.0));
    assert!(scene.contains(hand));
    // The rig's nodes all sit on its layer; a group draws nothing, so the frame holds no items.
    let frame = scene.frame(1.0, (200.0, 200.0));
    assert!(frame.world.items.is_empty());
}

#[test]
fn syncing_a_pose_places_each_bone_where_the_skeleton_computes_it() {
    let s = arm();
    let mut scene = Scene::new();
    let at = Transform::at(100.0, 50.0);
    let rig = add_rig(&mut scene, Pass::World, None, 0, at, &s);
    let mut pose = s.setup_pose();
    pose.local[1].rotation = std::f64::consts::FRAC_PI_2;
    scene.begin_step();
    sync(&mut scene, &rig, &pose);
    // A dot at each bone's origin, to read the frame's transforms.
    let dots: Vec<_> = (0..3)
        .map(|b| {
            let visual = probe();
            attach(&mut scene, &rig, b, visual, Transform::IDENTITY)
        })
        .collect();
    let frame = scene.frame(1.0, (200.0, 200.0));
    let world = s.world(&pose, at.matrix());
    for (b, dot) in dots.iter().enumerate() {
        let item = frame.world.items.iter().find(|i| i.node == *dot).unwrap();
        assert!(
            close(origin(&item.transform), world[b].apply((0.0, 0.0))),
            "bone {b}"
        );
    }
}

#[test]
fn between_steps_a_joint_stays_on_its_parent_s_end() {
    // The upper arm swings a half turn in one step; at alpha 0.5 the forearm's origin is still the
    // upper arm's end, because each bone's local transform blends, not its world one.
    let s = arm();
    let mut scene = Scene::new();
    let rig = add_rig(&mut scene, Pass::World, None, 0, Transform::IDENTITY, &s);
    let visual = probe;
    let upper = attach(&mut scene, &rig, 1, visual(), Transform::at(20.0, 0.0));
    let fore = attach(&mut scene, &rig, 2, visual(), Transform::IDENTITY);
    let mut pose = s.setup_pose();
    sync(&mut scene, &rig, &pose);
    scene.begin_step();
    pose.local[1].rotation = 3.0;
    sync(&mut scene, &rig, &pose);
    let frame = scene.frame(0.5, (200.0, 200.0));
    let at = |n| {
        let item = frame.world.items.iter().find(|i| i.node == n).unwrap();
        origin(&item.transform)
    };
    assert!(close(at(upper), at(fore)), "{:?} {:?}", at(upper), at(fore));
}
