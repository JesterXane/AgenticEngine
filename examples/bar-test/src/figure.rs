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
//! [`pose`] moves it by its place in its stride ([`advance`], from the distance covered), so a
//! planted foot never slides, blending a walk into a run by its pace: walking, a long stance with
//! both feet down at once, the hips vaulting over the planted foot, the heel striking first and the
//! foot rolling onto its toe; running, a short stance and a flight, deeper knees, more lean,
//! pumping elbows. The torso leans with its acceleration and rocks with each push-off; the head
//! nods a beat behind the hips and the forearms follow the upper arms; a slow variation keeps the
//! strides from repeating exactly; standing, the weight drifts and the head looks about. Each leg
//! is solved to its foot by two-bone IK (circle intersection, the knee forward), worked in the
//! figure's own frame. In the air the legs tuck; landing squashes the hips onto bent knees.

use crate::cutout::{Rig, RigFile, part_art, rig_file};
use engine_core::math::{atan2, cos, sin, sqrt};
use engine_core::secondary::{Chain, Collider, Settings};
use engine_core::skeleton::{Pose, Skeleton};
use engine_core::transform::Affine;
use std::f64::consts::{PI, TAU};
use std::sync::LazyLock;

/// The ground point under the figure in the master's pixels: the rig's root.
pub const ROOT: (f64, f64) = (380.0, 990.0);
/// The first texture id its parts use.
pub const TEXTURES: u32 = 7_300;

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

/// A far limb drawn with its near twin's picture, mask and log (and so its crop and scale), and,
/// by [`body_rig`], its pivot: the far leg's own fills came back a thin dark stocking and a jumble,
/// and a far limb in shadow behind the body reads as the near one darkened (the vignette tints
/// it). Its id and parent stay its own.
macro_rules! twin_art {
    ($id:literal, $twin:literal, $picture:literal) => {
        crate::cutout::PartArt {
            id: $id.to_string(),
            ..part_art!("wanderer-body", $twin, $picture)
        }
    };
}

/// Each far limb and the near twin it is drawn with ([`twin_art!`]).
const TWINS: [(&str, &str); 3] = [
    ("far-thigh", "near-thigh"),
    ("far-shin", "near-shin"),
    ("far-foot", "near-foot"),
];

/// The body's rig file with each far limb's pivot its near twin's ([`TWINS`]).
fn body_rig() -> String {
    let source = rig_file!("wanderer-body");
    let blocks: Vec<&str> = source.split("[[part]]").collect();
    let is = |block: &str, id: &str| {
        block
            .lines()
            .any(|l| l.trim_end() == format!("id = \"{id}\""))
    };
    let pivot = |id: &str| -> &str {
        blocks
            .iter()
            .find(|b| is(b, id))
            .and_then(|b| b.lines().find(|l| l.starts_with("pivot = ")))
            .map(str::trim_end)
            .unwrap_or_else(|| panic!("the body's rig file has a pivot for `{id}`"))
    };
    blocks
        .iter()
        .map(|block| match TWINS.iter().find(|(far, _)| is(block, far)) {
            Some((far, near)) => block.replacen(pivot(far), pivot(near), 1),
            None => (*block).to_string(),
        })
        .collect::<Vec<_>>()
        .join("[[part]]")
}

/// The figure's rig.
///
/// Read from its rig files and its parts' logs at first use (`engine-cutout`): each part's
/// parent and pivot, and its latest cut's crop and scale. The parts are in the order given
/// here, parent before child (the skeleton's order and their textures' offsets), each with the
/// picture it uses.
pub static RIG: LazyLock<Rig> = LazyLock::new(|| {
    Rig::read(
        "figure",
        ROOT,
        TEXTURES,
        vec![
            RigFile::new(
                body_rig(),
                vec![
                    part_art!(
                        "wanderer-body",
                        "torso",
                        "masters/character/wanderer-body-torso-2.png"
                    )
                    .keying_ground(),
                    part_art!(
                        "wanderer-body",
                        "head",
                        "masters/character/wanderer-body-head-2.png"
                    ),
                    part_art!(
                        "wanderer-body",
                        "near-thigh",
                        "masters/character/bt-wanderer-body-near-thigh-fill-2.png"
                    )
                    .keying_ground(),
                    part_art!(
                        "wanderer-body",
                        "near-shin",
                        "masters/character/bt-wanderer-body-near-shin-fill-2.png"
                    )
                    .keying_ground(),
                    part_art!(
                        "wanderer-body",
                        "near-foot",
                        "masters/character/wanderer-body-near-foot-2.png"
                    ),
                    twin_art!(
                        "far-thigh",
                        "near-thigh",
                        "masters/character/bt-wanderer-body-near-thigh-fill-2.png"
                    )
                    .keying_ground(),
                    twin_art!(
                        "far-shin",
                        "near-shin",
                        "masters/character/bt-wanderer-body-near-shin-fill-2.png"
                    )
                    .keying_ground(),
                    twin_art!(
                        "far-foot",
                        "near-foot",
                        "masters/character/wanderer-body-near-foot-2.png"
                    ),
                    part_art!(
                        "wanderer-body",
                        "near-upper-arm",
                        "masters/character/wanderer-body-near-upper-arm-2.png"
                    ),
                    part_art!(
                        "wanderer-body",
                        "near-forearm",
                        "masters/character/bt-wanderer-body-near-forearm-fill-2.png"
                    )
                    .keying_ground(),
                    part_art!(
                        "wanderer-body",
                        "far-upper-arm",
                        "masters/character/bt-wanderer-body-far-upper-arm-fill-3.png"
                    )
                    .keying_ground(),
                    part_art!(
                        "wanderer-body",
                        "far-forearm",
                        "masters/character/bt-wanderer-body-far-forearm-fill-3.png"
                    )
                    .keying_ground(),
                ],
            ),
            RigFile::new(
                rig_file!("wanderer-clothes"),
                vec![
                    part_art!(
                        "wanderer-clothes",
                        "near-hand",
                        "masters/character/wanderer-clothes-near-hand-2.png"
                    ),
                    part_art!(
                        "wanderer-clothes",
                        "far-hand",
                        "masters/character/wanderer-clothes-far-hand-3.png"
                    ),
                    part_art!(
                        "wanderer-clothes",
                        "lantern",
                        "masters/character/bt-wanderer-clothes-lantern-fill-2.png"
                    ),
                    part_art!(
                        "wanderer-clothes",
                        "hood",
                        "masters/character/wanderer-clothes-hood-2.png"
                    ),
                    part_art!(
                        "wanderer-clothes",
                        "cape-upper",
                        "masters/character/bt-wanderer-clothes-cape-upper-fill-2.png"
                    ),
                    part_art!(
                        "wanderer-clothes",
                        "cape-lower",
                        "masters/character/bt-wanderer-clothes-cape-lower-fill-2.png"
                    ),
                    part_art!(
                        "wanderer-clothes",
                        "cloak-top",
                        "masters/character/bt-wanderer-clothes-cloak-top-fill-3.png"
                    ),
                    part_art!(
                        "wanderer-clothes",
                        "cloak-mid",
                        "masters/character/bt-wanderer-clothes-cloak-mid-fill-4.png"
                    )
                    .keying_ground(),
                    part_art!(
                        "wanderer-clothes",
                        "cloak-hem",
                        "masters/character/bt-wanderer-clothes-cloak-hem-fill-2.png"
                    ),
                ],
            ),
        ],
    )
    .and_then(|rig| rig.with_draw(&DRAW))
    .unwrap_or_else(|e| panic!("the figure's rig: {e}"))
});

/// How it moves this step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    /// Where it is in its stride, 0 to 1 a stride of two footfalls (from [`advance`]).
    pub phase: f64,
    /// How far into its stride it is: 0 standing, 1 moving (blend it over a few steps).
    pub walking: f64,
    /// How fast it goes: 0 a walk, 1 a run.
    pub pace: f64,
    /// Its acceleration along its facing, −1 (stopping hard) to 1 (setting off hard).
    pub urge: f64,
    /// Seconds since it left the ground, while airborne.
    pub airborne: Option<f64>,
    /// Where it is in a jump's arc: −1 leaving the ground at full speed, 0 at the top, 1 falling
    /// as fast as it took off (its vertical speed over the jump's).
    pub rise: f64,
    /// How hard it is landing: 0 none, 1 the deepest squash.
    pub landing: f64,
    /// Seconds since it started, for its breathing and the variation in its rhythm.
    pub time: f64,
}

/// A gait's shape: how far a footfall carries the body, the share of the stride each foot is down,
/// how far the hips are lowered, how much they bob, how high a swinging foot lifts, the lean, the
/// arms' swing and the elbows' bend, and the heel strike and toe-off.
#[derive(Clone, Copy)]
struct Gait {
    step: f64,
    stance: f64,
    drop: f64,
    bob: f64,
    lift: f64,
    lean: f64,
    swing: f64,
    elbow: f64,
    heel: f64,
    toe: f64,
}

/// A walk: a long stance (both feet down at once), the hips vaulting over the planted foot.
const WALK: Gait = Gait {
    step: 300.0,
    stance: 0.62,
    drop: 12.0,
    bob: 14.0,
    lift: 55.0,
    lean: 0.03,
    swing: 0.28,
    elbow: 0.15,
    heel: 0.22,
    toe: 0.45,
};
/// A run: a short stance and a flight between, deeper knees, more lean, pumping elbows.
const RUN: Gait = Gait {
    step: 420.0,
    stance: 0.34,
    drop: 38.0,
    bob: 30.0,
    lift: 120.0,
    lean: 0.11,
    swing: 0.42,
    elbow: 0.5,
    heel: 0.1,
    toe: 0.55,
};

fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

impl Gait {
    fn at(pace: f64) -> Gait {
        let t = smooth(pace);
        Gait {
            step: mix(WALK.step, RUN.step, t),
            stance: mix(WALK.stance, RUN.stance, t),
            drop: mix(WALK.drop, RUN.drop, t),
            bob: mix(WALK.bob, RUN.bob, t),
            lift: mix(WALK.lift, RUN.lift, t),
            lean: mix(WALK.lean, RUN.lean, t),
            swing: mix(WALK.swing, RUN.swing, t),
            elbow: mix(WALK.elbow, RUN.elbow, t),
            heel: mix(WALK.heel, RUN.heel, t),
            toe: mix(WALK.toe, RUN.toe, t),
        }
    }
}

/// The stride's phase after covering `distance` (master pixels) at `pace`: a stride is two
/// footfalls of the gait's step, so a planted foot moves back exactly as the body moves on whatever
/// the pace.
pub fn advance(phase: f64, distance: f64, pace: f64) -> f64 {
    (phase + distance / (2.0 * Gait::at(pace).step)).rem_euclid(1.0)
}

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
    let g = Gait::at(motion.pace.clamp(0.0, 1.0));
    let run = smooth(motion.pace.clamp(0.0, 1.0));
    let phase = motion.phase;
    let t = motion.time;
    let breath = sin(TAU * t / 2.4);
    let tuck = motion.airborne.map_or(0.0, |a| smooth(a / 0.15));
    // Through the arc: rising (driving up), over the top (tucked), falling (reaching for the
    // ground); shares of the tuck that sum to it.
    let rising = tuck * smooth(-motion.rise / 0.7);
    let falling = tuck * smooth(motion.rise / 0.7);
    let top = tuck - rising - falling;
    // A slow variation, so no two strides are quite the same.
    let vary = 1.0 + 0.12 * sin(t * 0.71) * sin(t * 0.43 + 1.0);

    // The hips through a footfall (half a stride): walking, highest as the body passes over the
    // planted foot and lowest as the next heel strikes; running, giving at mid-stance and rising
    // in the flight between.
    let torso = index("torso");
    let half = (phase * 2.0).rem_euclid(1.0);
    let walk_bob = -g.bob * cos(TAU * half);
    let down = 2.0 * RUN.stance;
    let run_bob = if half < down {
        0.4 * g.bob * sin(PI * half / down)
    } else {
        -g.bob * sin(PI * (half - down) / (1.0 - down))
    };
    let bob = mix(walk_bob, run_bob, run) * vary;
    // Standing, the weight drifts slowly from foot to foot.
    let idle = (1.0 - w) * (1.0 - tuck);
    let sway = idle * 0.018 * sin(TAU * t / 5.3);
    let drop = (g.drop + bob) * w + SQUASH * motion.landing - 2.0 * breath * idle;
    pose.local[torso].translation.1 += drop - 20.0 * tuck;
    // The lean: more running, more setting off, back when stopping; a rock with each push-off.
    let rock = 0.02 * w * sin(TAU * half + 0.6);
    // In the air it leans into the rise and straightens to fall.
    pose.local[torso].rotation =
        g.lean * w + 0.07 * motion.urge + rock + sway + 0.04 * motion.landing + 0.08 * rising
            - 0.04 * falling;
    // The head stays level, nodding a beat behind the hips, and looks about now and then standing.
    let nod = 0.035 * w * sin(TAU * half - 1.1) * vary;
    let look = idle * 0.05 * sin(TAU * t / 7.7) * sin(TAU * t / 3.1);
    pose.local[index("head")].rotation =
        -0.85 * pose.local[torso].rotation + nod + look + 0.01 * breath;

    // Each foot's target, in the figure's frame (the ground at y 0): planted moving back, swinging
    // forward and up; in the air, tucked; standing, under its hip.
    let root = Affine::IDENTITY;
    for (n, leg) in LEGS.iter().enumerate() {
        let p = (phase + 0.5 * n as f64).rem_euclid(1.0);
        // Down, the foot moves back exactly as far as the body goes on; up, it swings forward.
        let reach = g.stance * 2.0 * g.step;
        let (stride_x, lift, roll) = if p < g.stance {
            let u = p / g.stance;
            // Heel first (toe up), flat through the middle, onto the toe at the end.
            let roll = -g.heel * smooth(1.0 - u / 0.2) + g.toe * smooth((u - 0.7) / 0.3);
            (reach * 0.5 - reach * u, 0.0, roll)
        } else {
            let u = (p - g.stance) / (1.0 - g.stance);
            let roll = g.toe * (1.0 - smooth(u / 0.4)) + 0.2 * sin(PI * u)
                - g.heel * smooth((u - 0.75) / 0.25);
            (
                -reach * 0.5 + reach * smooth(u),
                g.lift * sin(PI * u) * vary,
                roll,
            )
        };
        let (hip, knee, ankle) = (part(leg.thigh), part(leg.shin), part(leg.foot));
        let sole = ROOT.1 - ankle.1;
        let rest = (ankle.0 - ROOT.0, ankle.1 - ROOT.1);
        // Rolling onto the toe lifts the ankle.
        let lifted = if p < g.stance {
            60.0 * roll.max(0.0)
        } else {
            0.0
        };
        let walk = (rest.0 + stride_x * w, rest.1 - (lift + lifted) * w);
        // In the air, by the arc: rising, the near knee drives high and the far leg trails back;
        // over the top, both tuck; falling, both reach down and a little forward for the ground.
        let ((ux, uy), (tx, ty), (fx, fy)) = if n == 0 {
            ((70.0, 180.0), (40.0, 130.0), (30.0, 35.0))
        } else {
            ((-90.0, 45.0), (-50.0, 70.0), (-5.0, 20.0))
        };
        let tucked = if tuck > 0.0 {
            (
                (ux * rising + tx * top + fx * falling) / tuck,
                -sole - (uy * rising + ty * top + fy * falling) / tuck,
            )
        } else {
            (tx, -sole - ty)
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
        // The foot level with the ground, then rolled: heel strike, toe-off, toe down in the swing.
        let world = skeleton.world(&pose, root);
        let shin_angle = atan2(world[index(leg.shin)].m[1], world[index(leg.shin)].m[0]);
        pose.local[index(leg.foot)].rotation = -shin_angle + roll * w - 0.3 * tuck;
    }

    // The arms swing against the legs (the near arm back as the near leg goes forward), the
    // forearms following a beat behind; walking loose, running bent and pumping; in the air drawn
    // back a little, elbows bent up. The far arm, behind the body, swings less forward and bends
    // less, so its elbow stays tucked behind the chest.
    // In the air, by the arc: rising, the near arm reaches forward and up and the far arm swings
    // back; over the top, drawn in, elbows bent; falling, both open for balance. Each as (upper,
    // forearm) turns for rising, the top and falling; an upper arm's positive turn is back.
    for (upper, fore, sign, reach, bend, air) in [
        (
            "near-upper-arm",
            "near-forearm",
            1.0,
            0.6,
            1.0,
            [(-0.85, -0.55), (0.3, -0.9), (-0.45, -0.25)],
        ),
        (
            "far-upper-arm",
            "far-forearm",
            -1.0,
            0.45,
            0.5,
            [(0.55, -0.35), (0.3, -0.9), (0.6, -0.2)],
        ),
    ] {
        let swing = g.swing * w * cos(TAU * phase) * sign * vary;
        let swing = if swing < 0.0 { swing * reach } else { swing };
        let follow = 0.12 * w * cos(TAU * phase - 0.9) * sign;
        let idle_hang = idle * 0.03 * sin(TAU * t / 4.1 + sign);
        let [u, o, f] = air;
        pose.local[index(upper)].rotation =
            (swing + idle_hang) * (1.0 - tuck) + u.0 * rising + o.0 * top + f.0 * falling
                - 0.01 * breath;
        pose.local[index(fore)].rotation = (-(0.15 + g.elbow * bend * w) + follow * bend)
            * (1.0 - tuck)
            + u.1 * rising
            + o.1 * top
            + f.1 * falling;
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
                    stiffness: 0.06,
                    damping: 0.1,
                    limit: Some(0.65),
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
