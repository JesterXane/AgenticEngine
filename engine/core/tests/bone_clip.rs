//! Bone clips (3c-A step 2c; `DECISIONS.md`, track G "M6 rest": clips key rotation, translation
//! and scale per bone, one track blended by the player's weight; design
//! `docs/design/g-animation-particles.md`, M6.9).

use engine_core::animation::{Clip, ClipFrame, ClipId, Mode, Player, Switch, Transition};
use engine_core::bone_clip::{BoneClip, BoneTrack, animate, blend};
use engine_core::ease::Ease;
use engine_core::skeleton::{Bone, Pose, Skeleton};
use engine_core::state_hash::state_hash;
use engine_core::timeline::{Key, Track};
use engine_core::transform::Transform;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn rig() -> Skeleton {
    Skeleton::new(vec![
        Bone::new("body", None, Transform::IDENTITY, 10.0),
        Bone::new("arm", Some(0), Transform::at(5.0, 0.0), 10.0),
    ])
    .unwrap()
}

/// A one-second clip for its timing and events (one frame, event `e` at its start).
fn timing(mode: Mode, e: u32) -> Clip<(), u32> {
    Clip::new(
        vec![ClipFrame {
            duration: 1.0,
            image: (),
            events: vec![e],
        }],
        mode,
    )
}

fn key<T>(time: f64, value: T, ease: Ease) -> Key<T> {
    Key { time, value, ease }
}

/// The arm turning from 0 to 1 radian over the second, easing as `ease`.
fn swing(ease: Ease) -> BoneClip {
    BoneClip {
        tracks: vec![BoneTrack {
            bone: 1,
            rotation: Some(Track::new(vec![
                key(0.0, 0.0, ease),
                key(1.0, 1.0, Ease::Linear),
            ])),
            translation: None,
            scale: None,
        }],
    }
}

#[test]
fn bone_clips_are_checked_against_their_skeleton() {
    let s = rig();
    assert_eq!(swing(Ease::Linear).check(&s), Ok(()));
    let mut past = swing(Ease::Linear);
    past.tracks[0].bone = 2;
    assert!(past.check(&s).is_err(), "no bone 2");
    let mut twice = swing(Ease::Linear);
    twice.tracks.push(twice.tracks[0].clone());
    assert!(twice.check(&s).is_err(), "one track a bone");
}

#[test]
fn a_pose_at_a_time_samples_the_keys_and_keeps_the_rest_at_setup() {
    let s = rig();
    let c = swing(Ease::Linear);
    let p = c.pose_at(&s, 0.25);
    assert!(close(p.local[1].rotation, 0.25));
    assert_eq!(p.local[1].translation, (5.0, 0.0), "unkeyed: the setup's");
    assert_eq!(p.local[0], Transform::IDENTITY);
    assert!(close(c.pose_at(&s, 1.0).local[1].rotation, 1.0), "at a key");
    // Each ease shapes the segment as the timeline's tracks do.
    for ease in [Ease::Linear, Ease::InQuad, Ease::OutCubic, Ease::InOutSine] {
        let want = Track::new(vec![key(0.0, 0.0, ease), key(1.0, 1.0, Ease::Linear)]).sample(0.4);
        assert!(
            close(swing(ease).pose_at(&s, 0.4).local[1].rotation, want),
            "{ease:?}"
        );
    }
}

#[test]
fn blending_mixes_by_weight_and_turns_the_short_way() {
    let s = rig();
    let mut from = s.setup_pose();
    let mut to = s.setup_pose();
    from.local[1].rotation = 3.0;
    to.local[1].rotation = -3.0;
    to.local[1].translation = (15.0, 0.0);
    assert_eq!(blend(&from, &to, 0.0), from);
    assert_eq!(blend(&from, &to, 1.0), to);
    let half = blend(&from, &to, 0.5);
    assert!(close(half.local[1].translation.0, 10.0));
    // 3 to -3 radians the short way crosses π.
    assert!(close(half.local[1].rotation.abs(), std::f64::consts::PI));
}

#[test]
fn the_player_drives_the_pose_and_only_the_destination_fires() {
    let s = rig();
    let timings = [timing(Mode::Loop, 1), timing(Mode::Loop, 2)];
    let clips = [swing(Ease::Linear), BoneClip { tracks: Vec::new() }];
    let mut player = Player::new(ClipId(0));
    let left = s.setup_pose();
    player.advance(&timings, 0.5);
    let p = animate(&s, &timings, &clips, &player, &left);
    assert!(close(p.local[1].rotation, 0.5));
    // Switch to clip 1 over half a second: a quarter second in, half way back to the setup.
    let at_switch = p.clone();
    player.play(
        &timings,
        ClipId(1),
        Transition {
            duration: 0.5,
            switch: Switch::Immediate,
            offset: 0.0,
        },
    );
    let fired = player.advance(&timings, 0.25);
    // Only the destination fires: its event at its start.
    assert!(fired.iter().all(|f| f.clip == ClipId(1)), "{fired:?}");
    assert!(
        fired
            .iter()
            .any(|f| f.event == engine_core::animation::ClipEvent::Frame(2))
    );
    let p = animate(&s, &timings, &clips, &player, &at_switch);
    assert!(close(p.local[1].rotation, 0.25), "{:?}", p.local[1]);
}

#[test]
fn a_600_step_replay_gives_the_same_poses() {
    let run = || {
        let s = rig();
        let timings = [timing(Mode::Loop, 1)];
        let clips = [swing(Ease::InOutSine)];
        let mut player = Player::new(ClipId(0));
        let left: Pose = s.setup_pose();
        (0..600)
            .map(|_| {
                player.advance(&timings, 1.0 / 60.0);
                state_hash(&animate(&s, &timings, &clips, &player, &left))
            })
            .collect::<Vec<u64>>()
    };
    assert_eq!(run(), run());
}
