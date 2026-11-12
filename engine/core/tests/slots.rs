//! Slots (3c-A step 3b; `DECISIONS.md`, track G "M6 rest": clips key attachments, tint and alpha;
//! attachments plus skins; design `docs/design/g-animation-particles.md`, M6-Q18 B and M6-Q20 B).

use engine_core::animation::{Clip, ClipFrame, ClipId, Mode, Player, Switch, Transition};
use engine_core::ease::Ease;
use engine_core::skeleton::{Bone, Skeleton};
use engine_core::slots::{Slot, SlotClip, SlotTrack, animate_slots, blend_slots, check_slots};
use engine_core::state_hash::state_hash;
use engine_core::timeline::{Key, Track};
use engine_core::transform::Transform;

fn rig() -> Skeleton {
    Skeleton::new(vec![
        Bone::new("body", None, Transform::IDENTITY, 10.0),
        Bone::new("arm", Some(0), Transform::IDENTITY, 10.0),
    ])
    .unwrap()
}

/// A back arm, the body, a front arm: draw order back to front.
fn slots() -> Vec<Slot> {
    vec![
        Slot::new("arm back", 1, None),
        Slot::new("body", 0, Some("torso")),
        Slot::new("arm front", 1, Some("arm")),
    ]
}

fn timing() -> [Clip<(), ()>; 2] {
    let one = || {
        Clip::new(
            vec![ClipFrame {
                image: (),
                duration: 1.0,
                events: Vec::new(),
            }],
            Mode::Loop,
        )
    };
    [one(), one()]
}

fn fade() -> Track<f64> {
    Track::new(vec![
        Key {
            time: 0.0,
            value: 1.0,
            ease: Ease::Linear,
        },
        Key {
            time: 1.0,
            value: 0.0,
            ease: Ease::Linear,
        },
    ])
}

/// Halfway, the arm moves behind the body; the body fades out over the second.
fn turn() -> SlotClip {
    SlotClip {
        tracks: vec![
            SlotTrack {
                slot: 0,
                attachment: vec![(0.0, None), (0.5, Some("arm".into()))],
                color: None,
                alpha: None,
            },
            SlotTrack {
                slot: 2,
                attachment: vec![(0.0, Some("arm".into())), (0.5, None)],
                color: None,
                alpha: None,
            },
            SlotTrack {
                slot: 1,
                attachment: Vec::new(),
                color: None,
                alpha: Some(fade()),
            },
        ],
    }
}

#[test]
fn slots_and_their_clips_are_checked() {
    assert_eq!(check_slots(&rig(), &slots()), Ok(()));
    let mut bad = slots();
    bad[0].bone = 5;
    assert!(check_slots(&rig(), &bad).is_err(), "no bone 5");
    let mut twice = slots();
    twice[1].name = "arm back".into();
    assert!(check_slots(&rig(), &twice).is_err(), "names unique");
    assert_eq!(turn().check(&slots()), Ok(()));
    let mut late = turn();
    late.tracks[0].attachment = vec![(0.5, None), (0.2, None)];
    assert!(late.check(&slots()).is_err(), "keys in time order");
}

#[test]
fn a_slot_clip_steps_attachments_and_eases_colour() {
    let s = slots();
    let c = turn();
    let early = c.pose_at(&s, 0.25);
    assert_eq!(early.slots[0].attachment, None);
    assert_eq!(early.slots[2].attachment.as_deref(), Some("arm"));
    assert!((early.slots[1].color[3] - 0.75).abs() < 1e-9, "alpha eased");
    assert_eq!(
        early.slots[1].attachment.as_deref(),
        Some("torso"),
        "unkeyed: setup"
    );
    let late = c.pose_at(&s, 0.75);
    assert_eq!(
        late.slots[0].attachment.as_deref(),
        Some("arm"),
        "now behind"
    );
    assert_eq!(late.slots[2].attachment, None);
}

#[test]
fn blending_mixes_colour_and_switches_attachments_at_once() {
    let s = slots();
    let from = turn().pose_at(&s, 0.0);
    let to = turn().pose_at(&s, 0.75);
    let half = blend_slots(&from, &to, 0.5);
    assert_eq!(
        half.slots[0].attachment, to.slots[0].attachment,
        "the destination's"
    );
    let want = 0.5 * from.slots[1].color[3] + 0.5 * to.slots[1].color[3];
    assert!((half.slots[1].color[3] - want).abs() < 1e-9);
    assert_eq!(blend_slots(&from, &to, 0.0), from, "none of it at weight 0");
}

#[test]
fn the_player_drives_slots_like_bones() {
    let s = slots();
    let clips = [turn(), SlotClip { tracks: Vec::new() }];
    let timing = timing();
    let mut player = Player::new(ClipId(0));
    let setup = engine_core::slots::setup_slots(&s);
    player.advance(&timing, 0.75);
    let p = animate_slots(&s, &timing, &clips, &player, &setup);
    assert_eq!(p.slots[0].attachment.as_deref(), Some("arm"));
    player.play(
        &timing,
        ClipId(1),
        Transition {
            duration: 1.0,
            switch: Switch::Immediate,
            offset: 0.0,
        },
    );
    player.advance(&timing, 0.5);
    let q = animate_slots(&s, &timing, &clips, &player, &p);
    assert_eq!(
        q,
        blend_slots(&p, &engine_core::slots::setup_slots(&s), 0.5)
    );
    assert_ne!(state_hash(&p), state_hash(&q));
}
