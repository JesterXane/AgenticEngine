//! The thorn-beetle: the bar test's enemy as a cut-out bone rig (`docs/design/bar-test.md`, step 4;
//! `DECISIONS.md`, 2026-11-15, "The thorn-beetle's master, rig parts and turn").
//!
//! Its fourteen parts were cut from the owner's chosen take (`art/rigs/thorn-beetle.rig.toml`, cut
//! by `cargo xtask asset-parts`): the body (shell, belly and neck plate), the head, and each of the
//! six legs as an upper and a lower jointed at hip and knee. `cutout` builds the rig from them.
//! Units are the master's pixels (the beetle is about 940 long and 570 tall with its thorns); it
//! faces right.
//!
//! It patrols with a tripod gait, and turns with a squash-flip: the turn clip scales the body from
//! facing right to facing left, and when it ends the game flips the root (scale x times −1) and
//! plays the patrol again, so the patrol clip serves both directions.

use crate::cutout::{self, Part, Rig};
use engine_core::animation::{Clip, ClipFrame, ClipId, Mode};
use engine_core::bone_clip::BoneClip;
use engine_core::skeleton::{Pose, Skeleton};

/// The ground point under the beetle's body in the master's pixels: the rig's root. Its x is the
/// body's pivot's, so the turn flips the beetle in place.
pub const ROOT: (f64, f64) = (450.0, 812.0);
/// The first texture id the beetle's parts use.
pub const TEXTURES: u32 = 7_100;
/// How fast the patrol carries the beetle, in master pixels a second: its stance legs sweep about
/// 54 pixels at the foot each half cycle of 0.9 s.
pub const PATROL_SPEED: f64 = 120.0;

macro_rules! art {
    ($path:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/art/", $path))
    };
}

macro_rules! part {
    ($id:literal, $parent:expr, $pivot:expr, $crop:expr, $scale:literal, $picture:literal) => {
        Part {
            id: $id,
            parent: $parent,
            pivot: $pivot,
            crop: $crop,
            scale: $scale,
            picture: art!($picture),
            mask: include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/art/rigs/thorn-beetle-",
                $id,
                ".mask.png"
            )),
            key_ground: false,
        }
    };
}

/// The parts, parent before child (the skeleton's order). Pivots and parents are the rig file's;
/// crops and scales the cut events' (`tests/thorn_beetle.rs` checks both).
pub const PARTS: [Part; 14] = [
    part!(
        "body",
        None,
        (450.0, 520.0),
        (46, 227, 765, 485),
        1,
        "masters/character/bt-thorn-beetle-body-fill-1.png"
    ),
    part!(
        "head",
        Some("body"),
        (790.0, 480.0),
        (729, 304, 264, 331),
        3,
        "masters/character/bt-thorn-beetle-head-fill-1.png"
    ),
    part!(
        "near-front-upper",
        Some("body"),
        (584.0, 638.0),
        (544, 599, 104, 131),
        7,
        "masters/character/thorn-beetle-near-front-upper-1.png"
    ),
    part!(
        "near-front-lower",
        Some("near-front-upper"),
        (612.0, 705.0),
        (574, 665, 138, 152),
        6,
        "masters/character/bt-thorn-beetle-near-front-lower-fill-1.png"
    ),
    part!(
        "near-middle-upper",
        Some("body"),
        (425.0, 638.0),
        (355, 595, 109, 151),
        6,
        "masters/character/thorn-beetle-near-middle-upper-1.png"
    ),
    part!(
        "near-middle-lower",
        Some("near-middle-upper"),
        (390.0, 725.0),
        (309, 686, 113, 138),
        7,
        "masters/character/bt-thorn-beetle-near-middle-lower-fill-1.png"
    ),
    part!(
        "near-rear-upper",
        Some("body"),
        (270.0, 640.0),
        (173, 602, 145, 141),
        7,
        "masters/character/thorn-beetle-near-rear-upper-1.png"
    ),
    part!(
        "near-rear-lower",
        Some("near-rear-upper"),
        (205.0, 712.0),
        (85, 673, 165, 138),
        6,
        "masters/character/bt-thorn-beetle-near-rear-lower-fill-1.png"
    ),
    part!(
        "far-middle-upper",
        Some("body"),
        (690.0, 605.0),
        (632, 569, 117, 106),
        8,
        "masters/character/bt-thorn-beetle-far-middle-upper-fill-1.png"
    ),
    part!(
        "far-middle-lower",
        Some("far-middle-upper"),
        (708.0, 655.0),
        (679, 625, 95, 88),
        8,
        "masters/character/bt-thorn-beetle-far-middle-lower-fill-1.png"
    ),
    part!(
        "far-front-upper",
        Some("body"),
        (755.0, 605.0),
        (710, 569, 109, 136),
        7,
        "masters/character/bt-thorn-beetle-far-front-upper-fill-1.png"
    ),
    part!(
        "far-front-lower",
        Some("far-front-upper"),
        (792.0, 668.0),
        (752, 635, 132, 120),
        7,
        "masters/character/bt-thorn-beetle-far-front-lower-fill-1.png"
    ),
    part!(
        "far-rear-upper",
        Some("body"),
        (122.0, 640.0),
        (80, 609, 76, 83),
        8,
        "masters/character/bt-thorn-beetle-far-rear-upper-fill-1.png"
    ),
    part!(
        "far-rear-lower",
        Some("far-rear-upper"),
        (112.0, 676.0),
        (26, 644, 119, 90),
        8,
        "masters/character/bt-thorn-beetle-far-rear-lower-fill-1.png"
    ),
];

/// Draw order, back to front: the rig file's front-to-back order reversed. The far legs and the
/// head are behind the body (its belly and neck plate cover their painted hips and neck), each
/// upper in front of its lower (covering the painted knee).
pub const DRAW: [&str; 14] = [
    "far-rear-lower",
    "far-rear-upper",
    "far-front-lower",
    "far-front-upper",
    "far-middle-lower",
    "far-middle-upper",
    "head",
    "body",
    "near-rear-lower",
    "near-rear-upper",
    "near-middle-lower",
    "near-middle-upper",
    "near-front-lower",
    "near-front-upper",
];

/// The thorn-beetle's rig.
pub const RIG: Rig = Rig {
    name: "thorn-beetle",
    root: ROOT,
    textures: TEXTURES,
    parts: &PARTS,
    joints: &[],
    draw: &DRAW,
};

// ---- Clips ----

/// The clips, by id.
pub const IDLE: ClipId = ClipId(0);
pub const PATROL: ClipId = ClipId(1);
pub const TURN: ClipId = ClipId(2);
/// Each clip's name, length (s) and mode, in id order.
pub const CLIPS: [(&str, f64, Mode); 3] = [
    ("idle", 2.0, Mode::Loop),
    ("patrol", 0.9, Mode::Loop),
    ("turn", 0.36, Mode::Once),
];

/// The legs: (id stem, which tripod, the sign of the lower's turn that folds the knee). A lower
/// pointing back from its knee folds by turning clockwise (+), one pointing forward by turning
/// anticlockwise (−).
const LEGS: [(&str, Tripod, f64); 6] = [
    ("near-front", Tripod::A, -1.0),
    ("near-middle", Tripod::B, 1.0),
    ("near-rear", Tripod::A, 1.0),
    ("far-front", Tripod::B, -1.0),
    ("far-middle", Tripod::A, -1.0),
    ("far-rear", Tripod::B, 1.0),
];

#[derive(Clone, Copy, PartialEq)]
enum Tripod {
    A,
    B,
}

/// The three clips' tracks, in id order.
///
/// - **Idle** (2 s, looping): the body rises 2 and settles, the head lowers a little and lifts, the
///   front legs shift their weight.
/// - **Patrol** (0.9 s, looping): a tripod gait. The near front, near rear and far middle legs
///   (tripod A) sweep back on the ground while the other three (tripod B) swing forward with their
///   knees folded, then they trade; each upper sweeps 0.18 either side of rest, each lifted knee
///   folds 0.35. The body dips 3 as each tripod plants and the head nods with it.
/// - **Turn** (0.36 s, once, holding its end): the squash-flip. The body's x scale runs from 1 through
///   0 to −1 in one eased sweep while it hops 14, the legs bunching (knees folded 0.3) at the top.
pub fn bone_clips() -> [BoneClip; 3] {
    let still = (0.0, 0.0);
    let idle = BoneClip {
        tracks: vec![
            RIG.moves(
                "body",
                &[
                    (0.0, still, 0.0),
                    (1.0, (0.0, -2.0), 0.0),
                    (2.0, still, 0.0),
                ],
            ),
            RIG.turns("head", &[(0.0, 0.0), (0.8, 0.04), (1.6, 0.0), (2.0, 0.0)]),
            RIG.turns("near-front-upper", &[(0.0, 0.0), (1.0, 0.03), (2.0, 0.0)]),
            RIG.turns("far-front-upper", &[(0.0, 0.0), (1.0, -0.03), (2.0, 0.0)]),
        ],
    };

    let (sweep, fold) = (0.18, 0.35);
    let mut patrol = vec![
        RIG.moves(
            "body",
            &[
                (0.0, (0.0, 3.0), 0.0),
                (0.225, still, 0.0),
                (0.45, (0.0, 3.0), 0.0),
                (0.675, still, 0.0),
                (0.9, (0.0, 3.0), 0.0),
            ],
        ),
        RIG.turns(
            "head",
            &[
                (0.0, 0.02),
                (0.225, 0.0),
                (0.45, 0.02),
                (0.675, 0.0),
                (0.9, 0.02),
            ],
        ),
    ];
    for (leg, tripod, sign) in LEGS {
        // Tripod A plants at 0 and swings in the second half; tripod B the other way round.
        let (upper, lower) = match tripod {
            Tripod::A => (
                vec![(0.0, -sweep), (0.45, sweep), (0.675, 0.0), (0.9, -sweep)],
                vec![(0.0, 0.0), (0.45, 0.0), (0.675, sign * fold), (0.9, 0.0)],
            ),
            Tripod::B => (
                vec![(0.0, sweep), (0.225, 0.0), (0.45, -sweep), (0.9, sweep)],
                vec![(0.0, 0.0), (0.225, sign * fold), (0.45, 0.0), (0.9, 0.0)],
            ),
        };
        patrol.push(RIG.turns(&format!("{leg}-upper"), &upper));
        patrol.push(RIG.turns(&format!("{leg}-lower"), &lower));
    }
    let patrol = BoneClip { tracks: patrol };

    let mut body = RIG.moves(
        "body",
        &[
            (0.0, still, 0.0),
            (0.18, (0.0, -14.0), 0.0),
            (0.36, still, 0.0),
        ],
    );
    // One eased segment, so the x scale passes 0 at its fastest (two meeting at 0 would rest
    // there, the beetle a sliver for several frames).
    body.scale = cutout::track(vec![(0.0, (1.0, 1.0)), (0.36, (-1.0, 1.0))]);
    let mut turn = vec![body];
    for (leg, _, sign) in LEGS {
        turn.push(RIG.turns(
            &format!("{leg}-lower"),
            &[(0.0, 0.0), (0.18, sign * 0.3), (0.36, 0.0)],
        ));
    }
    let turn = BoneClip { tracks: turn };
    [idle, patrol, turn]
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
