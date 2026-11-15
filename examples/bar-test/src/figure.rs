//! The rebuilt wanderer's body (`DECISIONS.md`, 2026-11-15, "the wanderer rebuilt as a rigged body
//! with simulated clothing"): a fitted base layer cut into twelve parts and rigged like a person,
//! its pose worked out each step rather than read from clips.
//!
//! Its parts were cut from the builder's pick (`art/rigs/wanderer-body.rig.toml`, cut by `cargo
//! xtask asset-parts`) and their hidden regions painted; the far limbs, painted whole, have the
//! grey the model set them on keyed out. Units are the master's pixels (the figure stands about 950
//! tall); the root is on the ground under it, facing right.
//!
//! It is dressed (`art/rigs/wanderer-clothes.rig.toml`): a hood, a cape and a cloak cut from a
//! picture of the same body clothed, hung on its bones, and the hands and lantern over them; the
//! cloak and the cape are bands on bone chains and [`Clothes`] swings them, the hood and the lantern,
//! with the engine's secondary motion.
//!
//! [`pose`] walks it by the distance it has travelled, so a planted foot never slides: each leg is
//! on the ground for half a stride, its foot moving back exactly as far as the body moves on, then
//! swings forward in an arc; the hips drop as the stride lengthens (so the knees bend) and bob at
//! each footfall; the arms swing against the legs; each leg is solved to its foot by two-bone IK
//! (circle intersection, the knee forward), worked in the figure's own frame. In the air the legs
//! tuck; landing squashes the hips onto bent knees.

use crate::cutout::{Joint, Part, Rig};
use engine_core::math::{atan2, cos, sin, sqrt};
use engine_core::secondary::{Chain, Collider, Settings};
use engine_core::skeleton::{Pose, Skeleton};
use engine_core::transform::Affine;
use std::f64::consts::{PI, TAU};

/// The ground point under the figure in the master's pixels: the rig's root.
pub const ROOT: (f64, f64) = (380.0, 990.0);
/// The first texture id its parts use.
pub const TEXTURES: u32 = 7_300;

macro_rules! art {
    ($path:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/art/", $path))
    };
}

macro_rules! cloth {
    ($id:literal, $parent:expr, $pivot:expr, $crop:expr, $scale:literal, $picture:literal) => {
        cloth!($id, $parent, $pivot, $crop, $scale, $picture, false)
    };
    ($id:literal, $parent:expr, $pivot:expr, $crop:expr, $scale:literal, $picture:literal, $key:literal) => {
        Part {
            id: $id,
            parent: Some($parent),
            pivot: $pivot,
            crop: $crop,
            scale: $scale,
            picture: art!($picture),
            mask: include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/art/rigs/wanderer-clothes-",
                $id,
                ".mask.png"
            )),
            key_ground: $key,
        }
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
                "/art/rigs/wanderer-body-",
                $id,
                ".mask.png"
            )),
            key_ground: $key,
        }
    };
}

/// The parts: the body's, then the clothes'. Pivots and parents are the rig files'; crops and
/// scales the cut events'.
pub const PARTS: [Part; 21] = [
    part!(
        "torso",
        None,
        (368.0, 532.0),
        (294, 228, 172, 350),
        2,
        "masters/character/bt-wanderer-body-torso-fill-1.png",
        true
    ),
    part!(
        "head",
        Some("torso"),
        (372.0, 238.0),
        (279, 30, 222, 242),
        4,
        "masters/character/wanderer-body-head-1.png",
        false
    ),
    part!(
        "near-thigh",
        Some("torso"),
        (362.0, 548.0),
        (301, 520, 122, 236),
        4,
        "masters/character/bt-wanderer-body-near-thigh-fill-1.png",
        true
    ),
    part!(
        "near-shin",
        Some("near-thigh"),
        (370.0, 730.0),
        (312, 700, 110, 226),
        4,
        "masters/character/bt-wanderer-body-near-shin-fill-1.png",
        true
    ),
    part!(
        "near-foot",
        Some("near-shin"),
        (372.0, 902.0),
        (310, 883, 186, 121),
        5,
        "masters/character/wanderer-body-near-foot-1.png",
        false
    ),
    part!(
        "far-thigh",
        Some("torso"),
        (398.0, 548.0),
        (380, 520, 80, 236),
        4,
        "masters/character/bt-wanderer-body-far-thigh-fill-1.png",
        true
    ),
    part!(
        "far-shin",
        Some("far-thigh"),
        (404.0, 730.0),
        (374, 700, 64, 218),
        4,
        "masters/character/bt-wanderer-body-far-shin-fill-1.png",
        true
    ),
    part!(
        "far-foot",
        Some("far-shin"),
        (414.0, 893.0),
        (356, 866, 149, 114),
        6,
        "masters/character/bt-wanderer-body-far-foot-fill-1.png",
        true
    ),
    part!(
        "near-upper-arm",
        Some("torso"),
        (360.0, 285.0),
        (306, 246, 120, 215),
        4,
        "masters/character/wanderer-body-near-upper-arm-1.png",
        false
    ),
    part!(
        "near-forearm",
        Some("near-upper-arm"),
        (370.0, 432.0),
        (322, 402, 115, 265),
        3,
        "masters/character/bt-wanderer-body-near-forearm-fill-1.png",
        true
    ),
    part!(
        "far-upper-arm",
        Some("torso"),
        (398.0, 285.0),
        (358, 246, 92, 215),
        4,
        "masters/character/bt-wanderer-body-far-upper-arm-fill-1.png",
        true
    ),
    part!(
        "far-forearm",
        Some("far-upper-arm"),
        (414.0, 432.0),
        (376, 402, 113, 248),
        4,
        "masters/character/bt-wanderer-body-far-forearm-fill-1.png",
        true
    ),
    cloth!(
        "near-hand",
        "near-forearm",
        (395.0, 594.0),
        (352, 574, 85, 104),
        8,
        "masters/character/wanderer-clothes-near-hand-1.png"
    ),
    cloth!(
        "far-hand",
        "far-forearm",
        (446.0, 545.0),
        (412, 524, 66, 84),
        8,
        "masters/character/wanderer-clothes-far-hand-2.png"
    ),
    cloth!(
        "lantern",
        "far-hand",
        (448.0, 575.0),
        (410, 552, 86, 172),
        5,
        "masters/character/bt-wanderer-clothes-lantern-fill-1.png"
    ),
    cloth!(
        "hood",
        "head",
        (360.0, 240.0),
        (262, 31, 203, 247),
        4,
        "masters/character/wanderer-clothes-hood-1.png"
    ),
    cloth!(
        "cape-upper",
        "torso",
        (300.0, 252.0),
        (242, 220, 224, 266),
        3,
        "masters/character/bt-wanderer-clothes-cape-upper-fill-1.png"
    ),
    cloth!(
        "cape-lower",
        "cape-upper",
        (272.0, 450.0),
        (209, 414, 111, 448),
        2,
        "masters/character/bt-wanderer-clothes-cape-lower-fill-1.png"
    ),
    cloth!(
        "cloak-top",
        "torso",
        (370.0, 268.0),
        (284, 244, 201, 252),
        4,
        "masters/character/bt-wanderer-clothes-cloak-top-fill-1.png",
        true
    ),
    cloth!(
        "cloak-mid",
        "cloak-top",
        (370.0, 465.0),
        (276, 434, 222, 282),
        3,
        "masters/character/bt-wanderer-clothes-cloak-mid-fill-1.png",
        true
    ),
    cloth!(
        "cloak-hem",
        "cloak-mid",
        (365.0, 685.0),
        (223, 654, 277, 237),
        3,
        "masters/character/bt-wanderer-clothes-cloak-hem-fill-1.png"
    ),
];

/// Draw order, back to front: the body (the arms behind the cloak), the cloak's bands from the hem
/// up, the cape over it, the hood, then the lantern and the hands in front.
pub const DRAW: [&str; 21] = [
    "far-forearm",
    "far-upper-arm",
    "far-thigh",
    "far-shin",
    "far-foot",
    "torso",
    "near-thigh",
    "near-shin",
    "near-foot",
    "near-forearm",
    "near-upper-arm",
    "head",
    "cloak-hem",
    "cloak-mid",
    "cloak-top",
    "cape-lower",
    "cape-upper",
    "hood",
    "lantern",
    "far-hand",
    "near-hand",
];

const NO_JOINTS: [Joint; 0] = [];

/// The figure's rig.
pub const RIG: Rig = Rig {
    name: "figure",
    root: ROOT,
    textures: TEXTURES,
    parts: &PARTS,
    joints: &NO_JOINTS,
    draw: &DRAW,
};

/// How it moves this step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    /// The distance it has walked, master pixels (only its growth matters).
    pub travelled: f64,
    /// How far into walking it is: 0 standing, 1 walking (blend it over a few steps).
    pub walking: f64,
    /// Seconds since it left the ground, while airborne.
    pub airborne: Option<f64>,
    /// How hard it is landing: 0 none, 1 the deepest squash.
    pub landing: f64,
    /// Seconds since it started, for its breathing.
    pub time: f64,
}

/// How far the body travels a footfall (master pixels): about half its height, a light jog.
pub const STEP: f64 = 420.0;
/// The share of a stride each foot is down; less than half, so both are briefly off the ground.
const STANCE: f64 = 0.34;
/// The hips' drop at a footfall (so the leg reaches with a bent knee), how much further they give
/// at mid-stance, how high they rise in the flight, how high a swinging foot lifts, the forward
/// lean, the arms' swing and the elbows' bend.
const DROP: f64 = 38.0;
const GIVE: f64 = 12.0;
const RISE: f64 = 30.0;
const LIFT: f64 = 120.0;
const LEAN: f64 = 0.1;
const ARM_SWING: f64 = 0.4;
const ELBOW: f64 = 0.6;
/// The landing's deepest squash of the hips.
const SQUASH: f64 = 90.0;

/// A leg: its thigh, shin and foot's ids, and where the setup puts its hip, knee and ankle.
struct Leg {
    thigh: &'static str,
    shin: &'static str,
    foot: &'static str,
}

const LEGS: [Leg; 2] = [
    Leg {
        thigh: "near-thigh",
        shin: "near-shin",
        foot: "near-foot",
    },
    Leg {
        thigh: "far-thigh",
        shin: "far-shin",
        foot: "far-foot",
    },
];

fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `m`'s inverse (the figure's frames never collapse).
fn inverse(m: Affine) -> Affine {
    let [a, b, c, d, e, f] = m.m;
    let det = a * d - b * c;
    let (ia, ib, ic, id) = (d / det, -b / det, -c / det, a / det);
    Affine {
        m: [ia, ib, ic, id, -(ia * e + ic * f), -(ib * e + id * f)],
    }
}

fn origin(m: &Affine) -> (f64, f64) {
    (m.m[4], m.m[5])
}

/// Turns `bone` in `pose` so its rest direction `rest` (in its own frame) points from its origin to
/// `to` (in the world under `root`).
fn aim(
    skeleton: &Skeleton,
    pose: &mut Pose,
    root: Affine,
    bone: usize,
    rest: (f64, f64),
    to: (f64, f64),
) {
    let world = skeleton.world(pose, root);
    let parent = skeleton.bones()[bone].parent.map_or(root, |p| world[p]);
    let local = inverse(parent).apply(to);
    let from = pose.local[bone].translation;
    let want = (local.0 - from.0, local.1 - from.1);
    pose.local[bone].rotation = atan2(want.1, want.0) - atan2(rest.1, rest.0);
}

/// The figure's pose for `motion`.
pub fn pose(skeleton: &Skeleton, motion: &Motion) -> Pose {
    let mut pose = skeleton.setup_pose();
    let index = |id: &str| RIG.index(id);
    let part = |id: &str| RIG.part(id).1.pivot;
    let w = motion.walking.clamp(0.0, 1.0);
    // The stride's phase for the near leg (a stride is two footfalls); the far leg is half on.
    let phase = (motion.travelled / (2.0 * STEP)).rem_euclid(1.0);
    let breath = sin(TAU * motion.time / 2.4);
    let tuck = motion.airborne.map_or(0.0, |t| smooth(t / 0.15));

    // The hips: lowered and giving through each footfall, rising in the flight between; squashed
    // landing; breathing.
    let torso = index("torso");
    let half = (phase * 2.0).rem_euclid(1.0);
    let down = 2.0 * STANCE;
    let jog = if half < down {
        DROP + GIVE * sin(PI * half / down)
    } else {
        DROP - RISE * sin(PI * (half - down) / (1.0 - down))
    };
    let drop = jog * w + SQUASH * motion.landing - 2.0 * breath * (1.0 - w);
    pose.local[torso].translation.1 += drop - 20.0 * tuck;
    pose.local[torso].rotation = LEAN * w + 0.04 * motion.landing;
    // The head stays level.
    pose.local[index("head")].rotation = -0.8 * pose.local[torso].rotation + 0.01 * breath;

    // Each foot's target, in the figure's frame (the ground at y 0): planted moving back, swinging
    // forward and up; in the air, tucked; standing, under its hip.
    let root = Affine::IDENTITY;
    for (n, leg) in LEGS.iter().enumerate() {
        let p = (phase + 0.5 * n as f64).rem_euclid(1.0);
        // Down, the foot moves back exactly as far as the body goes on; up, it swings forward.
        let reach = STANCE * 2.0 * STEP;
        let (stride_x, lift) = if p < STANCE {
            (reach * 0.5 - reach * (p / STANCE), 0.0)
        } else {
            let u = (p - STANCE) / (1.0 - STANCE);
            (-reach * 0.5 + reach * smooth(u), LIFT * sin(PI * u))
        };
        let (hip, knee, ankle) = (part(leg.thigh), part(leg.shin), part(leg.foot));
        let sole = ROOT.1 - ankle.1;
        let rest = (ankle.0 - ROOT.0, ankle.1 - ROOT.1);
        let walk = (rest.0 + stride_x * w, rest.1 - lift * w);
        let tucked = if n == 0 {
            (40.0, -sole - 130.0)
        } else {
            (-50.0, -sole - 70.0)
        };
        let target = (
            walk.0 + (tucked.0 - walk.0 + rest.0) * tuck,
            walk.1 + (tucked.1 - walk.1) * tuck,
        );
        let target = (target.0, target.1.min(-sole));
        // Two-bone IK: the knee where circles round hip and ankle meet, forward of the leg.
        let world = skeleton.world(&pose, root);
        let h = origin(&world[index(leg.thigh)]);
        let span = |a: (f64, f64), b: (f64, f64)| {
            sqrt((b.0 - a.0) * (b.0 - a.0) + (b.1 - a.1) * (b.1 - a.1))
        };
        let (l1, l2) = (span(hip, knee), span(knee, ankle));
        let to = (target.0 - h.0, target.1 - h.1);
        let d = sqrt(to.0 * to.0 + to.1 * to.1).clamp(1e-6, (l1 + l2) * 0.999);
        let u = (to.0 / d, to.1 / d);
        let a = (l1 * l1 - l2 * l2 + d * d) / (2.0 * d);
        let k = sqrt((l1 * l1 - a * a).max(0.0));
        // Forward of the line hip to foot: for a leg pointing down, the side toward +x.
        let side = (-u.1, u.0);
        let side = if side.0 >= 0.0 {
            side
        } else {
            (-side.0, -side.1)
        };
        let knee_at = (h.0 + u.0 * a + side.0 * k, h.1 + u.1 * a + side.1 * k);
        let foot_at = (h.0 + u.0 * d, h.1 + u.1 * d);
        aim(
            skeleton,
            &mut pose,
            root,
            index(leg.thigh),
            (knee.0 - hip.0, knee.1 - hip.1),
            knee_at,
        );
        aim(
            skeleton,
            &mut pose,
            root,
            index(leg.shin),
            (ankle.0 - knee.0, ankle.1 - knee.1),
            foot_at,
        );
        // The foot flat on the ground, its toe dropping a little as it swings.
        let world = skeleton.world(&pose, root);
        let shin_angle = atan2(world[index(leg.shin)].m[1], world[index(leg.shin)].m[0]);
        let toe = if p < STANCE {
            0.0
        } else {
            0.35 * sin(PI * (p - STANCE) / (1.0 - STANCE)) * w
        };
        pose.local[index(leg.foot)].rotation = -shin_angle + toe - 0.3 * tuck;
    }

    // The arms swing against the legs (the near arm back as the near leg goes forward), elbows
    // bent for the jog; in the air drawn back a little, elbows bent up.
    let near_forward = cos(TAU * phase);
    // The far arm, behind the body, swings less forward and bends less, so its elbow stays tucked
    // behind the chest rather than poking out ahead of it with the forearm level.
    for (upper, fore, sign, reach, elbow) in [
        ("near-upper-arm", "near-forearm", 1.0, 1.0, ELBOW),
        ("far-upper-arm", "far-forearm", -1.0, 0.45, ELBOW * 0.5),
    ] {
        let swing = ARM_SWING * w * near_forward * sign;
        let swing = if swing < 0.0 { swing * reach } else { swing };
        pose.local[index(upper)].rotation = swing * (1.0 - tuck) + 0.3 * tuck - 0.01 * breath;
        pose.local[index(fore)].rotation = -(0.15 + elbow * w) * (1.0 - tuck) - 0.9 * tuck;
    }
    pose
}

/// Gravity on the clothes in the master's pixels a second squared (the vignette's 3300 at its scale
/// of 0.137); scaled by the figure's scale for the world it hangs in.
pub const CLOTH_GRAVITY: f64 = 24_000.0;

/// The figure's clothes in motion: a secondary-motion chain each for the cloak's lower bands, the
/// cape's two bands, the hood and the lantern.
pub struct Clothes {
    chains: Vec<Chain>,
}

impl Clothes {
    /// The clothes on `skeleton` (the figure's), for a world in which the figure is drawn at
    /// `scale`.
    pub fn new(skeleton: &Skeleton, scale: f64) -> Clothes {
        let index = |id: &str| RIG.index(id);
        let pivot = |id: &str| RIG.part(id).1.pivot;
        let tip = |id: &str, to: (f64, f64)| (to.0 - pivot(id).0, to.1 - pivot(id).1);
        let gravity = (0.0, CLOTH_GRAVITY * scale);
        let chain = |bones: &[&str], end: (f64, f64), settings: Settings| {
            Chain::new(
                skeleton,
                bones.iter().map(|b| index(b)).collect(),
                tip(bones[bones.len() - 1], end),
                Settings {
                    gravity,
                    ..settings
                },
            )
            .expect("the clothes' chains run parent to child")
        };
        // The knees push the cloak's hem: a circle round each knee and the shin below it.
        let knees = ["near-shin", "far-shin"]
            .into_iter()
            .flat_map(|shin| {
                [
                    Collider {
                        bone: index(shin),
                        center: (0.0, 0.0),
                        radius: 55.0,
                    },
                    Collider {
                        bone: index(shin),
                        center: (0.0, 90.0),
                        radius: 45.0,
                    },
                ]
            })
            .collect();
        let chains = vec![
            chain(
                &["cloak-mid", "cloak-hem"],
                (355.0, 872.0),
                Settings {
                    stiffness: 0.1,
                    damping: 0.14,
                    limit: Some(0.55),
                    ..Settings::default()
                },
            )
            .with_colliders(knees),
            chain(
                &["cape-upper", "cape-lower"],
                (262.0, 846.0),
                Settings {
                    stiffness: 0.06,
                    damping: 0.1,
                    limit: Some(0.7),
                    ..Settings::default()
                },
            ),
            chain(
                &["hood"],
                (300.0, 90.0),
                Settings {
                    stiffness: 0.5,
                    damping: 0.2,
                    limit: Some(0.12),
                    ..Settings::default()
                },
            ),
            chain(
                &["lantern"],
                (452.0, 706.0),
                Settings {
                    stiffness: 0.03,
                    damping: 0.1,
                    limit: Some(0.75),
                    ..Settings::default()
                },
            ),
        ];
        Clothes { chains }
    }

    /// One step: each chain run over `pose` (already posed by [`pose`]) under `root`, the
    /// figure's map into the world, with `wind`.
    pub fn step(
        &mut self,
        skeleton: &Skeleton,
        pose: &mut Pose,
        root: Affine,
        dt: f64,
        wind: (f64, f64),
    ) {
        for chain in &mut self.chains {
            chain.step(skeleton, pose, root, dt, wind);
        }
    }

    /// Starts them again at rest on the next pose, for a cut.
    pub fn reset(&mut self) {
        for chain in &mut self.chains {
            chain.reset();
        }
    }
}
