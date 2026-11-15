//! The wanderer: the bar test's hero as a cut-out bone rig (`docs/design/bar-test.md`, step 3;
//! `DECISIONS.md`, 2026-11-13 and 14, "The wanderer's rig parts", "The part cutter fits M15 as
//! derived masters", "The wanderer's hood in the rig", "The wanderer's other fills in the rig",
//! "Sheets skip takes painted from a superseded input; the near hand gets its fill").
//!
//! Its nine parts were cut from the owner's chosen take (`art/rigs/wanderer.rig.toml`, cut by
//! `cargo xtask asset-parts`) and their hidden regions painted and kept on sheets; `cutout` builds
//! the rig from them. Its legs have knees (`DECISIONS.md`, 2026-11-15, "a pop-up book look, and
//! knees for the wanderer"): each boot hangs from a thigh, a bone with no picture, since the
//! cloak covers the thighs in every pose. Units are the master's pixels (the wanderer stands
//! about 930 tall).

use crate::cutout::{Joint, Rig};
pub use crate::cutout::{Part, picture};
use engine_core::animation::{Clip, ClipFrame, ClipId, Mode};
use engine_core::bone_clip::BoneClip;
use engine_core::skeleton::{Pose, Skeleton};
use engine_core::slots::Slot;
use engine_render::gpu::Gpu;
use engine_render::renderer::Renderer;
use engine_render::rig::Skin;

/// The ground point under the wanderer in the master's pixels: the rig's root.
pub const ROOT: (f64, f64) = (530.0, 990.0);
/// The first texture id the wanderer's parts use.
pub const TEXTURES: u32 = 7_000;

macro_rules! art {
    ($path:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/art/", $path))
    };
}

/// The parts, parent before child (the skeleton's order). Pivots and parents are the rig file's;
/// crops and scales the cut events' (`tests/wanderer.rs` checks both).
pub const PARTS: [Part; 9] = [
    Part {
        id: "body",
        parent: None,
        pivot: (520.0, 560.0),
        crop: (314, 274, 376, 572),
        scale: 1,
        picture: art!("masters/character/bt-wanderer-body-fill-5.png"),
        mask: art!("rigs/wanderer-body.mask.png"),
        key_ground: false,
    },
    Part {
        id: "cape",
        parent: Some("body"),
        pivot: (430.0, 320.0),
        crop: (189, 284, 257, 431),
        scale: 2,
        picture: art!("masters/character/bt-wanderer-cape-fill-1.png"),
        mask: art!("rigs/wanderer-cape.mask.png"),
        key_ground: false,
    },
    Part {
        id: "far-boot",
        parent: Some("far-thigh"),
        pivot: (560.0, 815.0),
        crop: (503, 754, 170, 204),
        scale: 5,
        picture: art!("masters/character/bt-wanderer-far-boot-fill-1.png"),
        mask: art!("rigs/wanderer-far-boot.mask.png"),
        key_ground: false,
    },
    Part {
        id: "near-boot",
        parent: Some("near-thigh"),
        pivot: (485.0, 815.0),
        crop: (414, 754, 159, 249),
        scale: 4,
        picture: art!("masters/character/bt-wanderer-near-boot-fill-7.png"),
        mask: art!("rigs/wanderer-near-boot.mask.png"),
        key_ground: false,
    },
    Part {
        id: "hood",
        parent: Some("body"),
        pivot: (548.0, 300.0),
        crop: (379, 57, 262, 259),
        scale: 3,
        picture: art!("masters/character/bt-wanderer-hood-fill-1.png"),
        mask: art!("rigs/wanderer-hood.mask.png"),
        key_ground: false,
    },
    Part {
        id: "face",
        parent: Some("hood"),
        pivot: (572.0, 270.0),
        crop: (530, 122, 107, 167),
        scale: 6,
        picture: art!("masters/character/wanderer-face-1.png"),
        mask: art!("rigs/wanderer-face.mask.png"),
        key_ground: false,
    },
    Part {
        id: "far-hand",
        parent: Some("body"),
        pivot: (628.0, 545.0),
        crop: (606, 515, 96, 107),
        scale: 8,
        picture: art!("masters/character/wanderer-far-hand-1.png"),
        mask: art!("rigs/wanderer-far-hand.mask.png"),
        key_ground: false,
    },
    Part {
        id: "near-hand",
        parent: Some("body"),
        pivot: (455.0, 545.0),
        crop: (394, 516, 91, 91),
        scale: 8,
        picture: art!("masters/character/bt-wanderer-near-hand-fill-2.png"),
        mask: art!("rigs/wanderer-near-hand.mask.png"),
        key_ground: false,
    },
    Part {
        id: "lantern",
        parent: Some("near-hand"),
        pivot: (443.0, 586.0),
        crop: (394, 569, 106, 199),
        scale: 5,
        picture: art!("masters/character/wanderer-lantern-1.png"),
        mask: art!("rigs/wanderer-lantern.mask.png"),
        key_ground: false,
    },
];

/// The thighs: bones with no picture, each from its hip to its boot's top (the knee). The rig
/// file lists them as joints (`tests/wanderer.rs` checks).
pub const JOINTS: [Joint; 2] = [
    Joint {
        id: "near-thigh",
        parent: Some("body"),
        pivot: (485.0, 690.0),
    },
    Joint {
        id: "far-thigh",
        parent: Some("body"),
        pivot: (560.0, 690.0),
    },
];

/// Draw order, back to front: the boots behind the body (the cloak's hem covers their painted
/// tops), the near hand in front of the lantern (its fingers over the handle).
pub const DRAW: [&str; 9] = [
    "cape",
    "far-boot",
    "near-boot",
    "body",
    "hood",
    "face",
    "far-hand",
    "lantern",
    "near-hand",
];

/// The wanderer's rig.
pub const RIG: Rig = Rig {
    name: "wanderer",
    root: ROOT,
    textures: TEXTURES,
    parts: &PARTS,
    joints: &JOINTS,
    draw: &DRAW,
};

/// The wanderer's skeleton: a bone a part at its pivot, unrotated.
pub fn skeleton() -> Skeleton {
    RIG.skeleton()
}

/// A slot a part, in draw order, each on its part's bone.
pub fn slots() -> Vec<Slot> {
    RIG.slots()
}

/// Each part's sprite, placed so its pivot is its bone's origin.
pub fn skin() -> Skin {
    RIG.skin()
}

/// Loads the parts' pictures into `renderer`.
pub fn load(gpu: &Gpu, renderer: &mut Renderer) -> Result<(), String> {
    RIG.load(gpu, renderer)
}

// ---- Clips ----

/// The clips, by id.
pub const IDLE: ClipId = ClipId(0);
pub const WALK: ClipId = ClipId(1);
pub const JUMP: ClipId = ClipId(2);
pub const LAND: ClipId = ClipId(3);
/// Each clip's name, length (s) and mode, in id order.
pub const CLIPS: [(&str, f64, Mode); 4] = [
    ("idle", 2.4, Mode::Loop),
    ("walk", 0.8, Mode::Loop),
    ("jump", 0.45, Mode::Once),
    ("land", 0.4, Mode::Once),
];

/// The four clips' tracks, in id order.
///
/// - **Idle** (2.4 s, looping): breathing; the body and hood rise 2 and settle, the cape and the
///   lantern sway a little out of step.
/// - **Walk** (0.8 s, looping, a stride a half): the legs swing from the hips (each thigh 0.3
///   forward to 0.3 back) and bend at the knees, the passing leg's knee folded 0.75 so its boot
///   lifts behind; the body dips 5 as each boot plants and leans 0.04 forward; the hands swing
///   against the legs; the cape trails and the lantern swings, each a quarter behind.
/// - **Jump** (0.45 s, once, holding its end): a crouch on bent knees (body down 14), the legs
///   straightening into the air (body up 6), then tucked, knees up and boots folded under, the cape
///   lifting behind and the lantern lagging.
/// - **Land** (0.4 s, once): a squash onto deeply bent knees (body down 16), the cape and lantern
///   overshooting forward, then the rest pose.
pub fn bone_clips() -> [BoneClip; 4] {
    let still = (0.0, 0.0);
    let idle = BoneClip {
        tracks: vec![
            RIG.moves(
                "body",
                &[
                    (0.0, still, 0.0),
                    (1.2, (0.0, -2.0), 0.0),
                    (2.4, still, 0.0),
                ],
            ),
            RIG.moves(
                "hood",
                &[
                    (0.0, still, 0.0),
                    (1.3, (0.0, -1.5), -0.015),
                    (2.4, still, 0.0),
                ],
            ),
            RIG.turns("cape", &[(0.0, 0.0), (1.4, 0.03), (2.4, 0.0)]),
            RIG.turns("lantern", &[(0.0, -0.03), (1.2, 0.03), (2.4, -0.03)]),
        ],
    };
    // One leg's walk, starting at its forward contact: (time, thigh, knee).
    let step: [(f64, f64, f64); 6] = [
        (0.0, -0.3, 0.1),
        (0.2, -0.05, 0.05),
        (0.4, 0.3, 0.15),
        (0.55, 0.05, 0.75),
        (0.7, -0.32, 0.25),
        (0.8, -0.3, 0.1),
    ];
    // The same, half a cycle on, for the other leg.
    let shifted: Vec<(f64, f64, f64)> = {
        let mut keys: Vec<_> = step[..5]
            .iter()
            .map(|&(t, a, b)| ((t + 0.4) % 0.8, a, b))
            .collect();
        keys.sort_by(|a, b| a.0.total_cmp(&b.0));
        let first = keys[0];
        keys.push((0.8, first.1, first.2));
        if keys[0].0 > 0.0 {
            // Start at 0 with the pose at 0.8.
            keys.insert(0, (0.0, first.1, first.2));
        }
        keys
    };
    let leg = |side: &str, keys: &[(f64, f64, f64)]| {
        [
            RIG.turns(
                &format!("{side}-thigh"),
                &keys.iter().map(|&(t, a, _)| (t, a)).collect::<Vec<_>>(),
            ),
            RIG.turns(
                &format!("{side}-boot"),
                &keys.iter().map(|&(t, _, b)| (t, b)).collect::<Vec<_>>(),
            ),
        ]
    };
    let walk = BoneClip {
        tracks: leg("near", &step)
            .into_iter()
            .chain(leg("far", &shifted))
            .chain([
                RIG.moves(
                    "body",
                    &[
                        (0.0, (0.0, 5.0), 0.04),
                        (0.2, (0.0, 0.0), 0.04),
                        (0.4, (0.0, 5.0), 0.04),
                        (0.6, (0.0, 0.0), 0.04),
                        (0.8, (0.0, 5.0), 0.04),
                    ],
                ),
                RIG.moves(
                    "near-hand",
                    &[
                        (0.0, (-8.0, 0.0), 0.0),
                        (0.4, (8.0, -2.0), 0.0),
                        (0.8, (-8.0, 0.0), 0.0),
                    ],
                ),
                RIG.moves(
                    "far-hand",
                    &[
                        (0.0, (8.0, -2.0), 0.0),
                        (0.4, (-8.0, 0.0), 0.0),
                        (0.8, (8.0, -2.0), 0.0),
                    ],
                ),
                RIG.turns(
                    "cape",
                    &[
                        (0.0, 0.08),
                        (0.2, 0.12),
                        (0.4, 0.08),
                        (0.6, 0.12),
                        (0.8, 0.08),
                    ],
                ),
                RIG.turns(
                    "lantern",
                    &[(0.0, 0.0), (0.2, 0.1), (0.6, -0.06), (0.8, 0.0)],
                ),
                RIG.moves(
                    "hood",
                    &[
                        (0.0, (0.0, 1.0), 0.0),
                        (0.25, (0.0, 0.0), 0.01),
                        (0.45, (0.0, 1.0), 0.0),
                        (0.65, (0.0, 0.0), 0.01),
                        (0.8, (0.0, 1.0), 0.0),
                    ],
                ),
            ])
            .collect(),
    };
    let jump = BoneClip {
        tracks: vec![
            RIG.moves(
                "body",
                &[
                    (0.0, still, 0.0),
                    (0.1, (0.0, 14.0), 0.06),
                    (0.25, (0.0, -6.0), -0.03),
                    (0.45, (0.0, -4.0), 0.0),
                ],
            ),
            RIG.turns(
                "near-thigh",
                &[
                    (0.0, 0.0),
                    (0.1, -0.35),
                    (0.25, 0.1),
                    (0.35, -0.9),
                    (0.45, -0.85),
                ],
            ),
            RIG.turns(
                "near-boot",
                &[
                    (0.0, 0.0),
                    (0.1, 0.7),
                    (0.25, 0.1),
                    (0.35, 1.3),
                    (0.45, 1.25),
                ],
            ),
            RIG.turns(
                "far-thigh",
                &[
                    (0.0, 0.0),
                    (0.1, -0.3),
                    (0.25, 0.12),
                    (0.35, -0.6),
                    (0.45, -0.55),
                ],
            ),
            RIG.turns(
                "far-boot",
                &[
                    (0.0, 0.0),
                    (0.1, 0.6),
                    (0.25, 0.1),
                    (0.35, 1.0),
                    (0.45, 0.95),
                ],
            ),
            RIG.turns(
                "cape",
                &[(0.0, 0.0), (0.1, -0.05), (0.3, 0.35), (0.45, 0.3)],
            ),
            RIG.turns(
                "lantern",
                &[(0.0, 0.0), (0.1, -0.08), (0.3, 0.22), (0.45, 0.15)],
            ),
            RIG.moves(
                "near-hand",
                &[
                    (0.0, still, 0.0),
                    (0.1, (0.0, 6.0), 0.0),
                    (0.3, (-6.0, -10.0), 0.0),
                ],
            ),
            RIG.moves(
                "far-hand",
                &[
                    (0.0, still, 0.0),
                    (0.1, (0.0, 6.0), 0.0),
                    (0.3, (6.0, -12.0), 0.0),
                ],
            ),
        ],
    };
    let land = BoneClip {
        tracks: vec![
            RIG.moves(
                "body",
                &[
                    (0.0, (0.0, -4.0), 0.0),
                    (0.08, (0.0, 16.0), 0.05),
                    (0.4, still, 0.0),
                ],
            ),
            RIG.turns("near-thigh", &[(0.0, -0.85), (0.08, -0.45), (0.4, 0.0)]),
            RIG.turns("near-boot", &[(0.0, 1.25), (0.08, 0.9), (0.4, 0.0)]),
            RIG.turns("far-thigh", &[(0.0, -0.55), (0.08, -0.4), (0.4, 0.0)]),
            RIG.turns("far-boot", &[(0.0, 0.95), (0.08, 0.8), (0.4, 0.0)]),
            RIG.turns(
                "cape",
                &[(0.0, 0.3), (0.12, -0.08), (0.28, 0.03), (0.4, 0.0)],
            ),
            RIG.turns(
                "lantern",
                &[(0.0, 0.15), (0.12, -0.18), (0.28, 0.06), (0.4, 0.0)],
            ),
            RIG.moves(
                "near-hand",
                &[
                    (0.0, (-6.0, -10.0), 0.0),
                    (0.08, (0.0, 8.0), 0.0),
                    (0.4, still, 0.0),
                ],
            ),
            RIG.moves(
                "far-hand",
                &[
                    (0.0, (6.0, -12.0), 0.0),
                    (0.08, (0.0, 8.0), 0.0),
                    (0.4, still, 0.0),
                ],
            ),
        ],
    };
    [idle, walk, jump, land]
}

/// The clips' timing, in id order: one frame each, as long as the clip.
pub fn timing() -> [Clip<(), ()>; 4] {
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
pub fn pose_at(skeleton: &Skeleton, clips: &[BoneClip; 4], clip: ClipId, time: f64) -> Pose {
    clips[clip.0 as usize].pose_at(skeleton, time)
}
