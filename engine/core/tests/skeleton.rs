//! Skeletons and poses (3c-A step 2b; `DECISIONS.md`, track G "M6 rest"; design
//! `docs/design/g-animation-particles.md`, M6.9): bones listed parent before child, each with a
//! setup local pose and a length; a pose holds each bone's local transform; its world pose is
//! each bone's chain of parents composed.

use engine_core::skeleton::{Bone, Pose, Skeleton};
use engine_core::state_hash::state_hash;
use engine_core::transform::{Affine, Transform};

fn close(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9
}

/// A body with an upper arm off it and a forearm off that, each arm bone 20 long.
fn arm() -> Skeleton {
    Skeleton::new(vec![
        Bone::new("body", None, Transform::at(100.0, 50.0), 30.0),
        Bone::new("upper", Some(0), Transform::at(0.0, -20.0), 20.0),
        Bone::new("fore", Some(1), Transform::at(20.0, 0.0), 20.0),
    ])
    .expect("a valid skeleton")
}

#[test]
fn a_skeleton_needs_each_parent_before_its_child_and_unique_names() {
    let parent_after = Skeleton::new(vec![
        Bone::new("a", Some(1), Transform::IDENTITY, 1.0),
        Bone::new("b", None, Transform::IDENTITY, 1.0),
    ]);
    assert!(parent_after.is_err());
    let own_parent = Skeleton::new(vec![Bone::new("a", Some(0), Transform::IDENTITY, 1.0)]);
    assert!(own_parent.is_err());
    let twice = Skeleton::new(vec![
        Bone::new("a", None, Transform::IDENTITY, 1.0),
        Bone::new("a", Some(0), Transform::IDENTITY, 1.0),
    ]);
    assert!(twice.is_err());
    let bad_length = Skeleton::new(vec![Bone::new("a", None, Transform::IDENTITY, -1.0)]);
    assert!(bad_length.is_err());
    assert_eq!(arm().bone("fore"), Some(2));
    assert_eq!(arm().bone("tail"), None);
}

#[test]
fn the_world_pose_composes_each_chain_of_parents() {
    let s = arm();
    let mut pose = s.setup_pose();
    pose.local[1].rotation = std::f64::consts::FRAC_PI_2;
    let root = Transform::at(10.0, 0.0).matrix();
    let world = s.world(&pose, root);
    // Each world transform is its chain of local ones composed from the root down, as
    // then_local does.
    let chain = |i: usize| -> Affine {
        let mut m = root;
        for b in s.chain(i).iter().rev() {
            m = m.then_local(pose.local[*b].matrix());
        }
        m
    };
    for (i, w) in world.iter().enumerate() {
        assert_eq!(*w, chain(i), "bone {i}");
    }
    // The upper arm turned a quarter: the forearm's origin is 20 down from the shoulder.
    assert!(close(world[2].apply((0.0, 0.0)), (110.0, 50.0)));
    // A bone's end is its length along its x.
    assert!(close(s.end(&world, 2), (110.0, 70.0)));
}

#[test]
fn a_pose_hashes_its_transforms() {
    let s = arm();
    let a = s.setup_pose();
    let mut b = s.setup_pose();
    assert_eq!(state_hash(&a), state_hash(&b));
    b.local[2].rotation = 0.1;
    assert_ne!(state_hash(&a), state_hash(&b));
    assert_eq!(s.check_pose(&a), Ok(()));
    let short = Pose {
        local: vec![Transform::IDENTITY],
    };
    assert!(s.check_pose(&short).is_err(), "one transform a bone");
}

#[test]
fn a_600_step_replay_gives_the_same_world_poses() {
    // The forearm swings by a fixed rule each step; two runs hash the same at every step.
    let run = || {
        let s = arm();
        let mut pose = s.setup_pose();
        let mut hashes = Vec::with_capacity(600);
        for step in 0..600 {
            let t = step as f64 / 60.0;
            pose.local[1].rotation = 0.5 * engine_core::math::sin(2.0 * t);
            pose.local[2].rotation = 0.8 * engine_core::math::sin(3.0 * t + 1.0);
            let world = s.world(&pose, Affine::IDENTITY);
            hashes.push(state_hash(&world));
        }
        hashes
    };
    let (a, b) = (run(), run());
    assert_eq!(a, b);
    assert!(a.windows(2).any(|w| w[0] != w[1]), "it moves");
}
