//! IK, aim and two-bone (3c-A step 4a; `DECISIONS.md`, track G "M6 rest": IK aim and two-bone
//! first, with bend direction, mix and angle limits, on exactly rounded ops; design
//! `docs/design/g-animation-particles.md`, M6-Q21 to Q23).

use engine_core::ik::{Aim, Bend, Constraint, TwoBone, solve};
use engine_core::skeleton::{Bone, Pose, Skeleton};
use engine_core::state_hash::state_hash;
use engine_core::transform::{Affine, Transform};

fn near(a: (f64, f64), b: (f64, f64), tolerance: f64) -> bool {
    (a.0 - b.0).abs() <= tolerance && (a.1 - b.1).abs() <= tolerance
}

/// A shoulder at (100, 100) with an upper arm 30 long and a forearm 20 long at its end.
fn arm() -> Skeleton {
    Skeleton::new(vec![
        Bone::new("shoulder", None, Transform::at(100.0, 100.0), 0.0),
        Bone::new("upper", Some(0), Transform::IDENTITY, 30.0),
        Bone::new("fore", Some(1), Transform::at(30.0, 0.0), 20.0),
    ])
    .unwrap()
}

fn reach(target: (f64, f64), bend: Bend, mix: f64) -> Constraint {
    Constraint::TwoBone(TwoBone {
        upper: 1,
        lower: 2,
        target,
        bend,
        mix,
    })
}

#[test]
fn a_reachable_target_is_met() {
    let s = arm();
    for target in [(130.0, 120.0), (110.0, 70.0), (85.0, 110.0), (140.0, 100.0)] {
        let mut pose = s.setup_pose();
        solve(
            &s,
            &mut pose,
            Affine::IDENTITY,
            &[reach(target, Bend::Positive, 1.0)],
        );
        let world = s.world(&pose, Affine::IDENTITY);
        assert!(
            near(s.end(&world, 2), target, 1e-9),
            "{target:?}: {:?}",
            s.end(&world, 2)
        );
        // The forearm still starts at the upper arm's end.
        assert!(near(world[2].apply((0.0, 0.0)), s.end(&world, 1), 1e-9));
    }
}

#[test]
fn out_of_reach_points_straight_at_the_target() {
    let s = arm();
    let mut pose = s.setup_pose();
    solve(
        &s,
        &mut pose,
        Affine::IDENTITY,
        &[reach((100.0, 300.0), Bend::Positive, 1.0)],
    );
    let world = s.world(&pose, Affine::IDENTITY);
    // Straight down, fully out: the hand 50 below the shoulder.
    assert!(
        near(s.end(&world, 2), (100.0, 150.0), 1e-9),
        "{:?}",
        s.end(&world, 2)
    );
}

#[test]
fn the_bend_picks_the_elbow_side() {
    let s = arm();
    let elbow = |bend| {
        let mut pose = s.setup_pose();
        solve(
            &s,
            &mut pose,
            Affine::IDENTITY,
            &[reach((140.0, 100.0), bend, 1.0)],
        );
        s.end(&s.world(&pose, Affine::IDENTITY), 1)
    };
    // Reaching right along y = 100: one bend puts the elbow below the line (+y), the other above.
    let (p, n) = (elbow(Bend::Positive), elbow(Bend::Negative));
    assert!(p.1 > 100.0 && n.1 < 100.0, "{p:?} {n:?}");
}

#[test]
fn mix_zero_leaves_the_pose_and_a_half_mix_blends_it() {
    let s = arm();
    let mut clip_pose = s.setup_pose();
    clip_pose.local[1].rotation = 0.4;
    let mut untouched = clip_pose.clone();
    solve(
        &s,
        &mut untouched,
        Affine::IDENTITY,
        &[reach((120.0, 130.0), Bend::Positive, 0.0)],
    );
    assert_eq!(untouched, clip_pose, "bit for bit");
    let mut full = clip_pose.clone();
    solve(
        &s,
        &mut full,
        Affine::IDENTITY,
        &[reach((120.0, 130.0), Bend::Positive, 1.0)],
    );
    let mut half = clip_pose.clone();
    solve(
        &s,
        &mut half,
        Affine::IDENTITY,
        &[reach((120.0, 130.0), Bend::Positive, 0.5)],
    );
    let mid = Transform::lerp(&clip_pose.local[1], &full.local[1], 0.5);
    assert!((half.local[1].rotation - mid.rotation).abs() < 1e-12);
}

#[test]
fn aim_points_a_bone_at_its_target_under_a_turned_parent() {
    let s = Skeleton::new(vec![
        Bone::new(
            "body",
            None,
            Transform {
                rotation: 0.7,
                ..Transform::at(50.0, 50.0)
            },
            0.0,
        ),
        Bone::new("gun", Some(0), Transform::at(10.0, 0.0), 25.0),
    ])
    .unwrap();
    let mut pose = s.setup_pose();
    let target = (200.0, 10.0);
    let aim = Constraint::Aim(Aim {
        bone: 1,
        target,
        mix: 1.0,
    });
    solve(&s, &mut pose, Affine::IDENTITY, &[aim]);
    let world = s.world(&pose, Affine::IDENTITY);
    let (o, e) = (world[1].apply((0.0, 0.0)), s.end(&world, 1));
    // The gun's end lies on the line from its origin to the target.
    let cross = (e.0 - o.0) * (target.1 - o.1) - (e.1 - o.1) * (target.0 - o.0);
    let dot = (e.0 - o.0) * (target.0 - o.0) + (e.1 - o.1) * (target.1 - o.1);
    assert!(cross.abs() < 1e-6 && dot > 0.0, "{cross} {dot}");
}

#[test]
fn constraints_run_in_order_and_each_target_reproduces_itself() {
    let s = arm();
    let run = || {
        let mut pose: Pose = s.setup_pose();
        let constraints = [
            Constraint::Aim(Aim {
                bone: 1,
                target: (100.0, 0.0),
                mix: 1.0,
            }),
            reach((125.0, 125.0), Bend::Negative, 0.75),
        ];
        solve(&s, &mut pose, Affine::IDENTITY, &constraints);
        state_hash(&pose)
    };
    assert_eq!(run(), run());
}

// FABRIK (3c-A step 4b).

use engine_core::ik::Chain;

/// Four bones of 10 in a row from (0, 0), along x.
fn tail() -> Skeleton {
    let mut bones = vec![Bone::new("t0", None, Transform::IDENTITY, 10.0)];
    for i in 1..4 {
        bones.push(Bone::new(
            &format!("t{i}"),
            Some(i - 1),
            Transform::at(10.0, 0.0),
            10.0,
        ));
    }
    Skeleton::new(bones).unwrap()
}

fn chain(target: (f64, f64), limits: Vec<Option<(f64, f64)>>) -> Chain {
    Chain {
        bones: vec![0, 1, 2, 3],
        target,
        mix: 1.0,
        tolerance: 1e-6,
        iterations: 64,
        limits,
    }
}

fn lengths(s: &Skeleton, pose: &Pose) -> Vec<f64> {
    let w = s.world(pose, Affine::IDENTITY);
    (0..4)
        .map(|i| {
            let (a, b) = (w[i].apply((0.0, 0.0)), s.end(&w, i));
            ((b.0 - a.0) * (b.0 - a.0) + (b.1 - a.1) * (b.1 - a.1)).sqrt()
        })
        .collect()
}

#[test]
fn fabrik_reaches_a_reachable_target_keeping_lengths_and_root() {
    let s = tail();
    let mut pose = s.setup_pose();
    let c = Constraint::Fabrik(chain((20.0, 25.0), vec![None; 4]));
    solve(&s, &mut pose, Affine::IDENTITY, &[c]);
    let w = s.world(&pose, Affine::IDENTITY);
    assert!(near(s.end(&w, 3), (20.0, 25.0), 1e-5), "{:?}", s.end(&w, 3));
    assert!(lengths(&s, &pose).iter().all(|l| (l - 10.0).abs() < 1e-9));
    assert!(
        near(w[0].apply((0.0, 0.0)), (0.0, 0.0), 1e-12),
        "the root stays"
    );
}

#[test]
fn fabrik_out_of_reach_stretches_straight_at_the_target() {
    // The paper's unreachable rule: the chain lies on the line to the target.
    let s = tail();
    let mut pose = s.setup_pose();
    solve(
        &s,
        &mut pose,
        Affine::IDENTITY,
        &[Constraint::Fabrik(chain((0.0, 100.0), vec![None; 4]))],
    );
    let w = s.world(&pose, Affine::IDENTITY);
    assert!(near(s.end(&w, 3), (0.0, 40.0), 1e-9), "{:?}", s.end(&w, 3));
}

#[test]
fn fabrik_respects_joint_limits() {
    // Every joint may bend at most 0.3 radians from its parent: a target behind the root is not
    // met, and no joint bends further than its limit.
    let s = tail();
    let mut pose = s.setup_pose();
    let limits = vec![
        None,
        Some((-0.3, 0.3)),
        Some((-0.3, 0.3)),
        Some((-0.3, 0.3)),
    ];
    solve(
        &s,
        &mut pose,
        Affine::IDENTITY,
        &[Constraint::Fabrik(chain((-5.0, 5.0), limits))],
    );
    for i in 1..4 {
        assert!(
            pose.local[i].rotation.abs() <= 0.3 + 1e-9,
            "joint {i}: {:?}",
            pose.local[i]
        );
    }
}

// CCD (3c-A step 4c).

#[test]
fn fabrik_and_ccd_both_reach_reachable_targets() {
    let s = tail();
    for target in [(20.0, 25.0), (30.0, -10.0), (-10.0, 20.0), (5.0, 5.0)] {
        for c in [
            Constraint::Fabrik(chain(target, vec![None; 4])),
            Constraint::Ccd(Chain {
                iterations: 200,
                ..chain(target, vec![None; 4])
            }),
        ] {
            let mut pose = s.setup_pose();
            solve(&s, &mut pose, Affine::IDENTITY, std::slice::from_ref(&c));
            let w = s.world(&pose, Affine::IDENTITY);
            assert!(
                near(s.end(&w, 3), target, 1e-4),
                "{target:?} {:?}",
                s.end(&w, 3)
            );
            assert!(lengths(&s, &pose).iter().all(|l| (l - 10.0).abs() < 1e-9));
        }
    }
}

#[test]
fn ccd_respects_joint_limits_and_its_cap() {
    let s = tail();
    let limits = vec![
        None,
        Some((-0.3, 0.3)),
        Some((-0.3, 0.3)),
        Some((-0.3, 0.3)),
    ];
    let mut pose = s.setup_pose();
    let c = Constraint::Ccd(chain((-5.0, 5.0), limits));
    solve(&s, &mut pose, Affine::IDENTITY, std::slice::from_ref(&c));
    for i in 1..4 {
        assert!(
            pose.local[i].rotation.abs() <= 0.3 + 1e-9,
            "joint {i}: {:?}",
            pose.local[i]
        );
    }
    // No passes at all leaves the chain where it was.
    let mut still = s.setup_pose();
    let Constraint::Ccd(mut none) = c else {
        unreachable!()
    };
    none.iterations = 0;
    solve(&s, &mut still, Affine::IDENTITY, &[Constraint::Ccd(none)]);
    assert_eq!(still, s.setup_pose());
}

// IK in the pipeline (3c-A step 4d): the clip, then the constraints in order, then the world pose.

use engine_core::animation::{Clip, ClipFrame, ClipId, Mode, Player};
use engine_core::bone_clip::{BoneClip, BoneTrack};
use engine_core::ease::Ease;
use engine_core::ik::pose_now;
use engine_core::timeline::{Key, Track};

/// A walker: a body bobbing on a step clip, a musket aimed from its shoulder.
fn walker() -> (Skeleton, [Clip<(), ()>; 1], [BoneClip; 1]) {
    let s = Skeleton::new(vec![
        Bone::new("body", None, Transform::IDENTITY, 0.0),
        Bone::new("musket", Some(0), Transform::at(4.0, -10.0), 30.0),
    ])
    .unwrap();
    fn key<T>(time: f64, value: T) -> Key<T> {
        Key {
            time,
            value,
            ease: Ease::InOutSine,
        }
    }
    let bob = BoneClip {
        tracks: vec![BoneTrack {
            bone: 0,
            rotation: Some(Track::new(vec![
                key(0.0, -0.1),
                key(0.5, 0.1),
                key(1.0, -0.1),
            ])),
            translation: Some(Track::new(vec![
                key(0.0, (0.0, 0.0)),
                key(0.5, (0.0, -3.0)),
                key(1.0, (0.0, 0.0)),
            ])),
            scale: None,
        }],
    };
    let timing = [Clip::new(
        vec![ClipFrame {
            image: (),
            duration: 1.0,
            events: Vec::new(),
        }],
        Mode::Loop,
    )];
    (s, timing, [bob])
}

#[test]
fn a_musket_aimed_while_walking_points_at_its_target_every_step_and_replays() {
    let target = (200.0, -40.0);
    let run = || {
        let (s, timing, clips) = walker();
        let left = s.setup_pose();
        let mut player = Player::new(ClipId(0));
        let aim = [Constraint::Aim(Aim {
            bone: 1,
            target,
            mix: 1.0,
        })];
        let root = Transform::at(50.0, 100.0).matrix();
        let mut hashes = Vec::new();
        for _ in 0..600 {
            player.advance(&timing, 1.0 / 60.0);
            let (pose, world) = pose_now(&s, &timing, &clips, &player, &left, &aim, root);
            // The muzzle, as gameplay reads it, lies on the line to the target.
            let (o, muzzle) = (world[1].apply((0.0, 0.0)), s.end(&world, 1));
            let cross = (muzzle.0 - o.0) * (target.1 - o.1) - (muzzle.1 - o.1) * (target.0 - o.0);
            assert!(cross.abs() < 1e-6, "{cross}");
            hashes.push(state_hash(&pose));
        }
        hashes
    };
    let a = run();
    assert_eq!(a, run());
    assert!(a.windows(2).any(|w| w[0] != w[1]), "it walks");
}
