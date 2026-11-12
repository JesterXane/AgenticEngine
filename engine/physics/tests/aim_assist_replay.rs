//! M10 step 8 (`docs/design/g-aim-assist.md`; `DECISIONS.md`, 2026-11-12, "Track G, M10 aim
//! assist", Q9: a 600-step pad replay golden, native and Wasm). A scripted pad hunt: three
//! deer cross a field among trees in a shifting wind; the player sweeps the stick after them
//! and looses an arrow every 75 steps. Each step the deer are offered as candidates, cover is
//! marked by a cast, a target is chosen, the look is assisted, and shots are bent on their arcs
//! and flown. The eye, the assist state and every arrow are hashed every 60 steps.
//!
//! The same hunt with assist off must match the hunt with no assist code at all, bit for bit.
//!
//! Written before the code; not run yet.

use engine_core::aim_assist::{
    AimCandidate, AimWindow, AssistClass, AssistSettings, AssistState, AssistStrength, ClassTuning,
    LookSource, assist_look, choose_target,
};
use engine_core::first_person::{EyePose, Look};
use engine_core::math::{cos, sin};
use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::{IVec2, Vec2, Vec3};
use engine_physics::{
    Aabb, BendTarget, HurtCard, HurtShape, HurtTarget, Projectile, ProjectileKind, SolidBox,
    Solids, WindSettings, Zone, bend_shot, mark_hidden,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const GAME: u32 = 1 << 0;
const SHOTS: u32 = 1 << 1;
const DT: f64 = 1.0 / 60.0;
const STEPS: u32 = 600;
const SEED: u64 = 1621;
const ARROW_SPEED: f64 = 55.0;
const BEND_CONE: f64 = 0.08;

fn arrow() -> ProjectileKind {
    ProjectileKind {
        gravity: Vec3::new(0.0, 0.0, -9.8),
        drag: 0.25,
        half: 0.05,
        pierce: 0,
        solid_mask: SHOTS,
        target_mask: GAME,
    }
}

fn wind() -> WindSettings {
    WindSettings {
        prevailing: 0.3,
        spread: 0.6,
        min_speed: 1.0,
        max_speed: 5.0,
        min_hold: 90,
        max_hold: 200,
        swing: 60,
        drift: 0.05,
        drift_period: 45,
    }
}

fn trees() -> Solids {
    let trunk = |x: i32, y: i32| SolidBox {
        aabb: Aabb::new(IVec2::new(x, y), IVec2::new(1, 1)),
        layer: SHOTS,
        height: None,
    };
    Solids::new(
        vec![trunk(-6, 22), trunk(4, 30), trunk(-1, 38), trunk(9, 45)],
        None,
        8,
    )
}

fn deer_shape() -> HurtShape {
    HurtShape::new(vec![
        Zone {
            name: "body",
            min: Vec2::new(-0.7, 0.6),
            max: Vec2::new(0.7, 1.5),
            multiplier: 1.0,
            priority: 0,
        },
        Zone {
            name: "head",
            min: Vec2::new(0.5, 1.3),
            max: Vec2::new(0.9, 1.8),
            multiplier: 1.0,
            priority: 1,
        },
    ])
}

/// Deer `k`'s feet at time `t`: crossing the field at its own pace and depth, turning back at
/// the edges.
fn deer_at(k: u32, t: f64) -> Vec3 {
    let k = f64::from(k);
    let depth = 26.0 + 9.0 * k;
    let pace = 0.35 + 0.15 * k;
    let across = 14.0 * sin(pace * t + 1.7 * k);
    Vec3::new(across, depth + 2.0 * cos(0.4 * t + k), 0.0)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// The assist code, with the given settings.
    Assist,
    /// No assist code at all: `Look::apply` on the summed input, shots as aimed.
    Plain,
}

/// The hunt, hashed every 60 steps; `settings` is used only in `Mode::Assist`.
fn hunt(mode: Mode, settings: &AssistSettings) -> u64 {
    hunt_with(mode, settings, true)
}

/// [`hunt`], hashing the assist state too when `with_state` (the plain hunt has none).
fn hunt_with(mode: Mode, settings: &AssistSettings, with_state: bool) -> u64 {
    let look = Look {
        yaw_limits: Some((-1.2, 1.2)),
        ..Look::new(0.003, 1.8)
    };
    let window = AimWindow {
        margin: 1.0,
        min_angle: 0.03,
        range: 50.0,
        fade: 15.0,
        sticky: 0.01,
        tie: 0.0,
    };
    let kind = arrow();
    let shape = deer_shape();
    let solids = trees();
    let wind = wind();
    let mut pose = EyePose::new(Vec3::new(0.0, 0.0, 1.6));
    let mut state: AssistState<u32> = AssistState::new();
    let mut shots: Vec<(u32, Projectile<u32>)> = Vec::new();
    let mut hasher = StateHasher::new();
    for step in 0..STEPS {
        let t = f64::from(step) * DT;
        let air = wind.vector(step, SEED);
        // Each deer's card over this step and its candidate.
        let mut cards = Vec::new();
        let mut candidates = Vec::new();
        for k in 0..3u32 {
            let before = deer_at(k, t);
            let now = deer_at(k, t + DT);
            let card = HurtCard::facing(now, before, pose.forward(), 0.4);
            cards.push((k, card));
            let velocity = (now - before) / DT;
            candidates.push(AimCandidate {
                velocity,
                ..AimCandidate::new(k, now + Vec3::new(0.0, 0.0, 1.05), 0.7)
            });
        }
        // The player sweeps the right stick: a slow wave, sometimes still, a little up and down.
        let stick = if step % 150 < 20 {
            (0.0, 0.0)
        } else {
            (0.45 * sin(0.9 * t), 0.1 * cos(1.3 * t))
        };
        let moving = step % 200 >= 100;
        let source = LookSource {
            moving,
            ..LookSource::stick(AssistClass::Pad, stick)
        };
        let target = match mode {
            Mode::Assist => {
                mark_hidden(&solids, pose.position, &mut candidates, SHOTS);
                let target = choose_target(&pose, &candidates, &window, &mut state);
                assist_look(
                    &look,
                    &mut pose,
                    &[source],
                    DT,
                    target.as_ref(),
                    settings,
                    &mut state,
                );
                target
            }
            Mode::Plain => {
                look.apply(&mut pose, (0.0, 0.0), stick, DT);
                None
            }
        };
        // An arrow every 75 steps, along the aim at the arrow's speed.
        if step % 75 == 74 {
            let aim = pose.aim().normalized_or_zero() * ARROW_SPEED;
            let launch = match (mode, target) {
                (Mode::Assist, Some(t)) => {
                    let cone = settings.bend_cone(state.last_class, BEND_CONE, &t);
                    let goal = BendTarget {
                        point: t.point,
                        velocity: t.velocity,
                    };
                    bend_shot(&kind, pose.position, aim, air, &goal, cone).velocity
                }
                _ => aim,
            };
            shots.push((step, Projectile::launch(&kind, pose.position, launch, air)));
        }
        for (id, shot) in &mut shots {
            let targets = cards.iter().map(|(k, card)| HurtTarget {
                key: *k,
                layer: GAME,
                card: *card,
                shape: &shape,
                pose: None,
            });
            for hit in shot.step(*id, &kind, DT, air, &solids, targets) {
                hit.time.hash_state(&mut hasher);
                hit.point.hash_state(&mut hasher);
            }
        }
        if step % 60 == 59 {
            pose.hash_state(&mut hasher);
            if mode == Mode::Assist && with_state {
                state.hash_state(&mut hasher);
            }
            for (id, shot) in &shots {
                id.hash_state(&mut hasher);
                shot.hash_state(&mut hasher);
            }
        }
    }
    hasher.finish()
}

/// harvest-1621-like starting numbers for the test (mine, to be tuned in the demo).
fn gentle() -> AssistSettings {
    let pad = ClassTuning {
        slowdown: 0.35,
        away: 0.3,
        magnetism: 0.4,
        pull: 1.5,
        bending: 1.0,
    };
    AssistSettings {
        pad,
        touch: ClassTuning {
            slowdown: 0.0,
            magnetism: 0.5,
            pull: 2.0,
            ..pad
        },
        mouse: pad,
        strength: AssistStrength::new(0.6, 0.8),
        ramp_in: 12,
        lock_rate: 0.0,
    }
}

// GOLDEN: recorded natively 2026-11-12 (the WebAssembly build must match until they first
// diverge, `DECISIONS.md`, Nov 4).
const HUNT_GOLDEN: u64 = 0x5a2881ac1af594ee;

#[test]
fn a_pad_hunt_with_assist_matches_its_golden_hash() {
    let hash = hunt(Mode::Assist, &gentle());
    assert_eq!(hash, HUNT_GOLDEN, "got {hash:#018x}");
}

#[test]
fn a_pad_hunt_with_assist_is_the_same_every_time() {
    assert_eq!(hunt(Mode::Assist, &gentle()), hunt(Mode::Assist, &gentle()));
}

#[test]
fn assist_changes_the_hunt() {
    assert_ne!(hunt(Mode::Assist, &gentle()), hunt(Mode::Plain, &gentle()));
}

#[test]
fn with_assist_off_the_hunt_matches_no_assist_bit_for_bit() {
    let plain = hunt_with(Mode::Plain, &AssistSettings::OFF, false);
    // Every strength 0 with the game's tuning on, and every tuning off.
    let zero = AssistSettings {
        strength: AssistStrength::new(0.0, 0.0),
        ..gentle()
    };
    assert_eq!(hunt_with(Mode::Assist, &zero, false), plain);
    assert_eq!(hunt_with(Mode::Assist, &AssistSettings::OFF, false), plain);
}
