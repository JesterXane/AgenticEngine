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

// Slots and skins (3c-A step 3b; `DECISIONS.md`, "3c-A step 3, slot draw order").

use engine_core::slots::{Slot, SlotClip, SlotTrack, setup_slots};
use engine_render::rig::{Skin, SkinEntry, add_slots, combine, sync_slots};
use engine_render::scene::MeshId;

fn mesh(id: u32) -> Visual {
    Visual::Mesh {
        mesh: MeshId(id),
        tint: Color::WHITE,
    }
}

fn entry(slot: usize, name: &str, id: u32) -> SkinEntry {
    SkinEntry {
        slot,
        name: name.into(),
        visual: mesh(id),
        local: Transform::IDENTITY,
    }
}

/// A back arm, the body and a front arm (both arms on the forearm bone).
fn arm_slots() -> Vec<Slot> {
    vec![
        Slot::new("arm back", 2, None),
        Slot::new("body", 0, Some("torso")),
        Slot::new("arm front", 2, Some("arm")),
    ]
}

fn body_skin() -> Skin {
    Skin {
        name: "villager".into(),
        entries: vec![entry(0, "arm", 1), entry(1, "torso", 2), entry(2, "arm", 1)],
    }
}

#[test]
fn skins_combine_with_later_entries_replacing_earlier() {
    let coat = Skin {
        name: "coat".into(),
        entries: vec![entry(1, "torso", 9)],
    };
    let all = combine(&[&body_skin(), &coat]);
    assert_eq!(all.len(), 3);
    assert_eq!(all.iter().find(|e| e.slot == 1).unwrap().visual, mesh(9));
}

#[test]
fn slots_draw_in_slot_order_across_bones_and_show_one_attachment() {
    let s = arm();
    let mut scene = Scene::new();
    let rig = add_rig(&mut scene, Pass::World, None, 0, Transform::IDENTITY, &s);
    let slots = arm_slots();
    let rs = add_slots(&mut scene, &rig, &slots, &[&body_skin()]);
    let drawn = |scene: &Scene| -> Vec<Visual> {
        let frame = scene.frame(1.0, (100.0, 100.0));
        frame.world.items.iter().map(|i| i.visual).collect()
    };
    // At setup: the body, then the arm in front (the forearm's node is under the body's bone in
    // the tree, yet draws after the body by slot order).
    assert_eq!(drawn(&scene), [mesh(2), mesh(1)]);
    // Turned: the arm behind the body, the body half transparent.
    let mut pose = setup_slots(&slots);
    pose.slots[0].attachment = Some("arm".into());
    pose.slots[2].attachment = None;
    pose.slots[1].color[3] = 0.5;
    sync_slots(&mut scene, &rs, &pose);
    let items = drawn(&scene);
    assert_eq!(items[0], mesh(1), "the arm first, behind");
    let Visual::Mesh { tint, .. } = items[1] else {
        panic!("the body's mesh");
    };
    assert!(
        (tint.a - 0.5).abs() < 1e-6 && (tint.r - 0.5).abs() < 1e-6,
        "premultiplied"
    );
}

#[test]
fn a_slot_clip_naming_an_attachment_the_skin_lacks_is_refused() {
    let s = arm();
    let mut scene = Scene::new();
    let rig = add_rig(&mut scene, Pass::World, None, 0, Transform::IDENTITY, &s);
    let rs = add_slots(&mut scene, &rig, &arm_slots(), &[&body_skin()]);
    let clip = |name: &str| SlotClip {
        tracks: vec![SlotTrack {
            slot: 0,
            attachment: vec![(0.0, Some(name.into()))],
            color: None,
            alpha: None,
        }],
    };
    assert_eq!(rs.check_clip(&clip("arm")), Ok(()));
    assert!(rs.check_clip(&clip("wing")).is_err());
}

#[test]
fn the_drawn_muzzle_is_where_gameplay_reads_it() {
    // 3c-A step 4d: the pose after IK, synced into the rig, draws its muzzle (an attachment at
    // the gun's end) exactly where the world pose puts it.
    use engine_core::ik::{Aim, Constraint, solve};
    let s = Skeleton::new(vec![
        Bone::new("body", None, Transform::IDENTITY, 0.0),
        Bone::new("musket", Some(0), Transform::at(4.0, -10.0), 30.0),
    ])
    .unwrap();
    let at = Transform::at(50.0, 100.0);
    let mut scene = Scene::new();
    let rig = add_rig(&mut scene, Pass::World, None, 0, at, &s);
    let muzzle = attach(&mut scene, &rig, 1, probe(), Transform::at(30.0, 0.0));
    let mut pose = s.setup_pose();
    pose.local[0].rotation = 0.2;
    let aim = Constraint::Aim(Aim {
        bone: 1,
        target: (200.0, -40.0),
        mix: 1.0,
    });
    solve(&s, &mut pose, at.matrix(), &[aim]);
    scene.begin_step();
    sync(&mut scene, &rig, &pose);
    let frame = scene.frame(1.0, (400.0, 300.0));
    let drawn = frame.world.items.iter().find(|i| i.node == muzzle).unwrap();
    let world = s.world(&pose, at.matrix());
    assert!(close(origin(&drawn.transform), s.end(&world, 1)));
}
