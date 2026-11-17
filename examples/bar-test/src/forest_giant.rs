//! The forest giant: the bar test's large creature as a cut-out bone rig (`docs/design/bar-test.md`,
//! step 5; `DECISIONS.md`, 2026-11-15, "The forest giant lies down and lifts its head").
//!
//! Its four parts were cut from the builder's pick (`art/rigs/forest-giant.rig.toml`, cut by
//! `cargo xtask asset-parts`): the body, lying with its legs folded under it; the neck; the head
//! with its antlers; and the eye, cut from the head so that the head's fill under it is a closed
//! eyelid. `cutout` builds the rig from them. Units are the master's pixels (the giant is about
//! 1330 long and 915 tall with its antlers); it faces right.
//!
//! Asleep its neck and head are lowered and the eye is shut (scaled to nothing in y); waking, the
//! eye opens and the head lifts; awake it breathes, and [`follow`] turns its neck and head toward a
//! point (the wanderer) after the clip has posed it.

use crate::cutout::{self, Part, Rig};
use engine_core::animation::{Clip, ClipFrame, ClipId, Mode};
use engine_core::bone_clip::BoneClip;
use engine_core::ik::{self, Aim, Constraint};
use engine_core::math;
use engine_core::skeleton::{Pose, Skeleton};
use engine_core::transform::Affine;

/// The ground point under the giant's body in the master's pixels: the rig's root.
pub const ROOT: (f64, f64) = (700.0, 950.0);
/// The first texture id the giant's parts use.
pub const TEXTURES: u32 = 7_200;

macro_rules! art {
    ($path:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/art/", $path))
    };
}

macro_rules! part {
    ($id:literal, $parent:expr, $pivot:expr, $crop:expr, $scale:literal, $picture:literal, $key:literal) => {
        Part {
            id: $id,
            parent: $parent,
            pivot: $pivot,
            crop: $crop,
            scale: $scale,
            picture: art!($picture),
            mask: include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/art/rigs/forest-giant-",
                $id,
                ".mask.png"
            )),
            key_ground: $key,
        }
    };
}

/// The parts, parent before child (the skeleton's order). Pivots and parents are the rig file's;
/// crops and scales the cut events' (`tests/forest_giant.rs` checks both). The neck keys out the
/// grey its fill left in the corner under the back of the head, so its top ends where the fill
/// painted a nape and no straight-cut sliver pokes out as the head bows.
pub const PARTS: [Part; 4] = [
    part!(
        "body",
        None,
        (700.0, 700.0),
        (57, 424, 1352, 539),
        1,
        "masters/character/bt-forest-giant-body-fill-3.png",
        false
    ),
    part!(
        "neck",
        Some("body"),
        (1070.0, 770.0),
        (922, 344, 344, 487),
        2,
        "masters/character/bt-forest-giant-neck-fill-3.png",
        true
    ),
    part!(
        "head",
        Some("neck"),
        (1090.0, 480.0),
        (511, 19, 865, 520),
        1,
        "masters/character/bt-forest-giant-head-fill-2.png",
        false
    ),
    part!(
        "eye",
        Some("head"),
        (1110.0, 366.0),
        (1064, 329, 90, 73),
        8,
        "masters/character/forest-giant-eye-2.png",
        false
    ),
];

/// Draw order, back to front: the rig file's front-to-back order reversed.
pub const DRAW: [&str; 4] = ["body", "neck", "head", "eye"];

/// The forest giant's rig.
pub const RIG: Rig = Rig {
    name: "forest-giant",
    root: ROOT,
    textures: TEXTURES,
    parts: &PARTS,
    joints: &[],
    draw: &DRAW,
};

// ---- Clips ----

/// The clips, by id.
pub const SLEEP: ClipId = ClipId(0);
pub const WAKE: ClipId = ClipId(1);
pub const AWAKE: ClipId = ClipId(2);
/// Each clip's name, length (s) and mode, in id order.
pub const CLIPS: [(&str, f64, Mode); 3] = [
    ("sleep", 5.0, Mode::Loop),
    ("wake", 1.8, Mode::Once),
    ("awake", 3.0, Mode::Loop),
];

/// How far asleep lowers the neck and the head (clockwise: the head goes forward and down).
const NECK_DOWN: f64 = 0.28;
const HEAD_DOWN: f64 = 0.22;

/// The eye's scale: shut (nothing in y) or open.
fn eye(keys: &[(f64, f64)]) -> engine_core::bone_clip::BoneTrack {
    let mut track = RIG.turns(
        "eye",
        &keys.iter().map(|&(t, _)| (t, 0.0)).collect::<Vec<_>>(),
    );
    track.scale = cutout::track(keys.iter().map(|&(t, y)| (t, (1.0, y))).collect());
    track
}

/// The three clips' tracks, in id order.
///
/// - **Sleep** (5 s, looping): the neck lowered 0.28 and the head 0.22, the eye shut; the body
///   rises 3 and settles in a slow breath, the head sinking a little further as it does.
/// - **Wake** (1.8 s, once, holding its end): the eye opens over 0.3 s from 0.2 s; the neck lifts
///   from 0.4 s and the head after it, the head overshooting a little (−0.04) at 1.4 s before it
///   settles at rest.
/// - **Awake** (3 s, looping): the rest pose breathing, the body rising 2, the head lifting 0.02.
pub fn bone_clips() -> [BoneClip; 3] {
    let still = (0.0, 0.0);
    let sleep = BoneClip {
        tracks: vec![
            RIG.moves(
                "body",
                &[
                    (0.0, still, 0.0),
                    (2.5, (0.0, -3.0), 0.0),
                    (5.0, still, 0.0),
                ],
            ),
            RIG.turns(
                "neck",
                &[(0.0, NECK_DOWN), (2.5, NECK_DOWN - 0.01), (5.0, NECK_DOWN)],
            ),
            RIG.turns(
                "head",
                &[(0.0, HEAD_DOWN), (2.5, HEAD_DOWN + 0.02), (5.0, HEAD_DOWN)],
            ),
            eye(&[(0.0, 0.0), (5.0, 0.0)]),
        ],
    };
    let wake = BoneClip {
        tracks: vec![
            RIG.moves(
                "body",
                &[
                    (0.0, still, 0.0),
                    (0.9, (0.0, -4.0), 0.0),
                    (1.8, still, 0.0),
                ],
            ),
            RIG.turns(
                "neck",
                &[(0.0, NECK_DOWN), (0.4, NECK_DOWN), (1.3, -0.02), (1.8, 0.0)],
            ),
            RIG.turns(
                "head",
                &[(0.0, HEAD_DOWN), (0.6, HEAD_DOWN), (1.4, -0.04), (1.8, 0.0)],
            ),
            eye(&[(0.0, 0.0), (0.2, 0.0), (0.5, 1.0), (1.8, 1.0)]),
        ],
    };
    let awake = BoneClip {
        tracks: vec![
            RIG.moves(
                "body",
                &[
                    (0.0, still, 0.0),
                    (1.5, (0.0, -2.0), 0.0),
                    (3.0, still, 0.0),
                ],
            ),
            RIG.turns("head", &[(0.0, 0.0), (1.5, -0.02), (3.0, 0.0)]),
            eye(&[(0.0, 1.0), (3.0, 1.0)]),
        ],
    };
    [sleep, wake, awake]
}

/// The clips' timing, in id order: one frame each, as long as the clip.
pub fn timing() -> [Clip<(), ()>; 3] {
    CLIPS.map(|(_, duration, mode)| {
        Clip::new(
            vec![ClipFrame {
                image: (),
                duration,
                events: Vec::new(),
            }],
            mode,
        )
    })
}

/// The pose of clip `clip` at `time` seconds into it.
pub fn pose_at(skeleton: &Skeleton, clips: &[BoneClip; 3], clip: ClipId, time: f64) -> Pose {
    clips[clip.0 as usize].pose_at(skeleton, time)
}

/// How far the neck and the head may turn from rest (their own rotation, radians, clockwise
/// positive: down), and the share of the turn toward a target the neck takes.
const NECK_TURN: (f64, f64) = (-0.3, 0.2);
const HEAD_TURN: (f64, f64) = (-0.45, 0.35);
const NECK_SHARE: f64 = 0.4;
/// The head's gaze at rest, in its own frame: from its pivot toward the snout (1350, 450).
const GAZE: f64 = -0.115;

/// An angle brought into −π to π.
fn wrap(angle: f64) -> f64 {
    use std::f64::consts::{PI, TAU};
    (angle + PI).rem_euclid(TAU) - PI
}

/// Turns `pose`'s neck and head so the giant looks at `target` (in the space `root` maps the rig
/// into, the giant facing right), by `mix` (0 leaves the pose, 1 looks fully). The turn is the
/// angle between its gaze (from the eye, along the snout) and the target as seen from the eye; the
/// neck takes 40% of it and the head the rest, each held within its limits (or no further out than
/// the clip had it), and each applied through `engine_core::ik`'s aim. Run after the clip has
/// posed it.
pub fn follow(skeleton: &Skeleton, pose: &mut Pose, root: Affine, target: (f64, f64), mix: f64) {
    let (eye, head) = (RIG.index("eye"), RIG.index("head"));
    for (id, (low, high), share) in [("neck", NECK_TURN, NECK_SHARE), ("head", HEAD_TURN, 1.0)] {
        let bone = RIG.index(id);
        let world = skeleton.world(pose, root);
        let from = (world[eye].m[4], world[eye].m[5]);
        let gaze = math::atan2(world[head].m[1], world[head].m[0]) + GAZE;
        let wanted = wrap(math::atan2(target.1 - from.1, target.0 - from.0) - gaze) * share;
        let local = pose.local[bone].rotation;
        let delta = (local + wanted).clamp(low.min(local), high.max(local)) - local;
        let angle = math::atan2(world[bone].m[1], world[bone].m[0]) + delta;
        let at = (world[bone].m[4], world[bone].m[5]);
        let aim = Aim {
            bone,
            target: (at.0 + math::cos(angle), at.1 + math::sin(angle)),
            mix,
        };
        ik::solve(skeleton, pose, root, &[Constraint::Aim(aim)]);
    }
}
