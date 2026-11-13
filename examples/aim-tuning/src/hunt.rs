//! The tuning scene's simulation, headless: an eye in a field of trees, deer crossing it, a
//! shifting wind, arrows, and M10's aim assist between the player's look and the eye.
//!
//! Every number here is a starting point for the owner to tune on a pad and a phone
//! (`docs/design/g-aim-assist.md`, step 9); none is decided.

use engine_core::aim_assist::{
    AimCandidate, AimTarget, AimWindow, AssistClass, AssistSettings, AssistState, AssistStrength,
    ClassTuning, LookSource, assist_look, choose_target,
};
use engine_core::first_person::{EyePose, Look};
use engine_core::math::{cos, sin};
use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::{IVec2, Vec2, Vec3};
use engine_physics::{
    Aabb, BendTarget, HurtCard, HurtShape, HurtTarget, Projectile, ProjectileKind, SolidBox,
    Solids, Struck, WindSettings, Zone, bend_shot, mark_hidden,
};

/// Simulation steps per second.
pub const RATE: u32 = 60;
pub const DT: f64 = 1.0 / RATE as f64;
/// How many deer cross the field.
pub const DEER: u32 = 4;
/// The eye's height, metres.
pub const EYE_HEIGHT: f64 = 1.6;
/// Where assist aims on a deer: the middle of its body, above its feet.
pub const BODY_HEIGHT: f64 = 1.05;
/// A deer's size for assist's window, metres.
pub const DEER_RADIUS: f64 = 0.7;
pub const ARROW_SPEED: f64 = 55.0;
/// The bow's bend cone at full strength, radians.
pub const BEND_CONE: f64 = 0.06;
const WALK_SPEED: f64 = 3.0;
const SEED: u64 = 1621;

const GAME: u32 = 1 << 0;
const SHOTS: u32 = 1 << 1;

/// The player's assist setting, as harvest-1621's menu words (Q7); the numbers are the scene's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Off,
    Gentle,
    Strong,
}

impl Preset {
    /// The next one round: Off, Gentle, Strong, Off.
    pub fn next(self) -> Preset {
        match self {
            Preset::Off => Preset::Gentle,
            Preset::Gentle => Preset::Strong,
            Preset::Strong => Preset::Off,
        }
    }

    /// The pad and touch strengths for it (the scene's starting numbers).
    pub fn strengths(self) -> (f64, f64) {
        match self {
            Preset::Off => (0.0, 0.0),
            Preset::Gentle => (0.5, 0.6),
            Preset::Strong => (1.0, 1.0),
        }
    }
}

/// The game's tuning per class: starting numbers to tune.
pub fn tuning() -> (ClassTuning, ClassTuning, ClassTuning) {
    let pad = ClassTuning {
        slowdown: 0.35,
        away: 0.3,
        magnetism: 0.4,
        pull: 1.5,
        bending: 1.0,
    };
    // Touch: magnetism and bending, no slowdown, a little stronger (decided); the numbers
    // are the scene's.
    let touch = ClassTuning {
        slowdown: 0.0,
        magnetism: 0.5,
        pull: 2.0,
        ..pad
    };
    // The mouse, when the player turns it on, gets what touch gets (`DECISIONS.md`,
    // 2026-11-12, "Track G, M10 aim assist as built", answer 1).
    let mouse = touch;
    (pad, touch, mouse)
}

/// The bow's window.
pub fn window() -> AimWindow {
    AimWindow {
        margin: 0.8,
        min_angle: 0.02,
        range: 45.0,
        fade: 15.0,
        sticky: 0.01,
        tie: 0.0,
    }
}

/// One step's look and move input, by source (the game binds each separately, Q6 B).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HuntInput {
    /// Mouse motion while the pointer is locked, logical pixels.
    pub mouse_look: (f64, f64),
    /// The touch look zone's drag, logical pixels.
    pub touch_look: (f64, f64),
    /// The pad's right stick.
    pub pad_look: (f64, f64),
    /// The arrow keys as a look stick: class `None`.
    pub key_look: (f64, f64),
    pub pad_move: (f64, f64),
    pub touch_move: (f64, f64),
    pub key_move: (f64, f64),
    /// Loose an arrow this step.
    pub fire: bool,
}

/// An arrow in flight, and whether it was bent.
#[derive(Clone, Debug, PartialEq)]
pub struct Arrow {
    pub id: u32,
    pub flight: Projectile<u32>,
    pub bent: bool,
    /// Steps since it was loosed.
    pub age: u32,
}

/// The whole scene's state.
#[derive(Clone, Debug)]
pub struct Hunt {
    pub pose: EyePose,
    pub look: Look,
    pub window: AimWindow,
    pub settings: AssistSettings,
    pub preset: Preset,
    /// Mouse assist, the accessibility setting: its own on/off, kept through preset changes;
    /// while on, the mouse's strength follows the preset's pad strength.
    pub mouse_assist: bool,
    pub state: AssistState<u32>,
    /// This step's choice, for the overlay.
    pub target: Option<AimTarget<u32>>,
    /// This step's candidates, cover marked, for the overlay.
    pub candidates: Vec<AimCandidate<u32>>,
    /// The turn assist added this step.
    pub added: Vec2,
    /// The bend cone the next shot would get, radians.
    pub cone: f64,
    pub step: u32,
    pub solids: Solids,
    pub wind: WindSettings,
    pub arrows: Vec<Arrow>,
    pub fired: u32,
    pub hits: u32,
    pub bent: u32,
    shape: HurtShape,
    kind: ProjectileKind,
}

/// The trees: trunks a metre square, scattered across the field.
pub const TREES: [(i32, i32); 9] = [
    (-9, 14),
    (-4, 22),
    (5, 18),
    (11, 27),
    (-12, 33),
    (2, 36),
    (8, 44),
    (-6, 48),
    (14, 52),
];

/// Deer `k`'s feet at time `t`: crossing at its own pace and depth, turning back at the edges.
pub fn deer_at(k: u32, t: f64) -> Vec3 {
    let k = f64::from(k);
    let depth = 18.0 + 9.0 * k;
    let pace = 0.3 + 0.12 * k;
    let across = (12.0 + 2.0 * k) * sin(pace * t + 1.9 * k);
    Vec3::new(across, depth + 2.5 * cos(0.35 * t + k), 0.0)
}

impl Hunt {
    /// The scene at its start: the eye at the field's edge, assist on Gentle, the mouse and
    /// lock-on off.
    pub fn new() -> Hunt {
        let (pad, touch, mouse) = tuning();
        let preset = Preset::Gentle;
        let (p, t) = preset.strengths();
        let trunk = |(x, y): (i32, i32)| SolidBox {
            aabb: Aabb::new(IVec2::new(x, y), IVec2::new(1, 1)),
            layer: SHOTS,
            height: None,
        };
        Hunt {
            pose: EyePose::new(Vec3::new(0.0, 0.0, EYE_HEIGHT)),
            look: Look::new(0.003, 1.8),
            window: window(),
            settings: AssistSettings {
                pad,
                touch,
                mouse,
                strength: AssistStrength::new(p, t),
                ramp_in: 10,
                lock_rate: 1.2,
            },
            preset,
            mouse_assist: false,
            state: AssistState::new(),
            target: None,
            candidates: Vec::new(),
            added: Vec2::ZERO,
            cone: 0.0,
            step: 0,
            solids: Solids::new(TREES.iter().copied().map(trunk).collect(), None, 8),
            wind: WindSettings {
                prevailing: 0.2,
                spread: 0.7,
                min_speed: 0.5,
                max_speed: 5.0,
                min_hold: 240,
                max_hold: 480,
                swing: 90,
                drift: 0.05,
                drift_period: 60,
            },
            arrows: Vec::new(),
            fired: 0,
            hits: 0,
            bent: 0,
            shape: HurtShape::new(vec![Zone {
                name: "body",
                min: Vec2::new(-0.7, 0.6),
                max: Vec2::new(0.7, 1.5),
                multiplier: 1.0,
                priority: 0,
            }]),
            kind: ProjectileKind {
                gravity: Vec3::new(0.0, 0.0, -9.8),
                drag: 0.25,
                half: 0.05,
                pierce: 0,
                solid_mask: SHOTS,
                target_mask: GAME,
            },
        }
    }

    /// Picks a preset: the pad and touch strengths change, and the mouse's with them while
    /// mouse assist is on; whether mouse assist and lock-on are on stays.
    pub fn set_preset(&mut self, preset: Preset) {
        self.preset = preset;
        let (pad, touch) = preset.strengths();
        self.settings.strength.pad = pad;
        self.settings.strength.touch = touch;
        self.settings.strength.mouse = if self.mouse_assist { pad } else { 0.0 };
    }

    /// The accessibility setting: mouse assist on (at the preset's pad strength) or off.
    /// It stays on through preset changes, even Off, which gives it strength 0.
    pub fn set_mouse_assist(&mut self, on: bool) {
        self.mouse_assist = on;
        self.settings.strength.mouse = if on { self.preset.strengths().0 } else { 0.0 };
    }

    pub fn set_lock_on(&mut self, on: bool) {
        self.settings.strength.lock_on = on;
    }

    /// The wind on the plane at this step.
    pub fn air(&self) -> Vec2 {
        self.wind.vector(self.step, SEED)
    }

    /// One fixed step.
    pub fn advance(&mut self, input: &HuntInput) {
        let t = f64::from(self.step) * DT;
        let air = self.air();

        // Walk: every move source summed, on the floor.
        let walk = (
            input.pad_move.0 + input.touch_move.0 + input.key_move.0,
            input.pad_move.1 + input.touch_move.1 + input.key_move.1,
        );
        let step = self.pose.right() * (walk.0 * WALK_SPEED * DT)
            + self.pose.forward() * (0.0 - walk.1 * WALK_SPEED * DT);
        self.pose.position += Vec3::from_plane(step, 0.0);

        // The deer this step, as cards and as candidates.
        let mut cards = Vec::new();
        self.candidates.clear();
        for k in 0..DEER {
            let before = deer_at(k, t);
            let now = deer_at(k, t + DT);
            cards.push((k, HurtCard::facing(now, before, self.pose.forward(), 0.4)));
            self.candidates.push(AimCandidate {
                velocity: (now - before) / DT,
                ..AimCandidate::new(k, now + Vec3::new(0.0, 0.0, BODY_HEIGHT), DEER_RADIUS)
            });
        }
        mark_hidden(
            &self.solids,
            self.pose.position,
            &mut self.candidates,
            SHOTS,
        );
        self.target = choose_target(&self.pose, &self.candidates, &self.window, &mut self.state);

        let moving = |m: (f64, f64)| m != (0.0, 0.0);
        let sources = [
            LookSource::delta(AssistClass::Mouse, input.mouse_look),
            LookSource {
                moving: moving(input.touch_move),
                ..LookSource::delta(AssistClass::Touch, input.touch_look)
            },
            LookSource {
                moving: moving(input.pad_move),
                ..LookSource::stick(AssistClass::Pad, input.pad_look)
            },
            LookSource::stick(AssistClass::None, input.key_look),
        ];
        self.added = assist_look(
            &self.look,
            &mut self.pose,
            &sources,
            DT,
            self.target.as_ref(),
            &self.settings,
            &mut self.state,
        );

        self.cone = self.target.map_or(0.0, |target| {
            self.settings
                .bend_cone(self.state.last_class, BEND_CONE, &target)
        });
        if input.fire {
            let aim = self.pose.aim().normalized_or_zero() * ARROW_SPEED;
            let (launch, bent) = match self.target {
                Some(target) => {
                    let goal = BendTarget {
                        point: target.point,
                        velocity: target.velocity,
                    };
                    let bend =
                        bend_shot(&self.kind, self.pose.position, aim, air, &goal, self.cone);
                    (bend.velocity, bend.bent)
                }
                None => (aim, false),
            };
            self.arrows.push(Arrow {
                id: self.fired,
                flight: Projectile::launch(&self.kind, self.pose.position, launch, air),
                bent,
                age: 0,
            });
            self.fired += 1;
            self.bent += u32::from(bent);
        }

        for arrow in &mut self.arrows {
            let targets = cards.iter().map(|(k, card)| HurtTarget {
                key: *k,
                layer: GAME,
                card: *card,
                shape: &self.shape,
                pose: None,
            });
            let hits = arrow
                .flight
                .step(arrow.id, &self.kind, DT, air, &self.solids, targets);
            self.hits += hits
                .iter()
                .filter(|h| matches!(h.what, Struck::Target { .. }))
                .count() as u32;
        }
        // Arrows go four seconds after they are loosed, stuck or not.
        for arrow in &mut self.arrows {
            arrow.age += 1;
        }
        self.arrows.retain(|a| a.age < 4 * RATE);
        self.step += 1;
    }

    /// The scene's state hashed: the eye, assist's state and the arrows.
    pub fn hash(&self) -> u64 {
        let mut h = StateHasher::new();
        self.pose.hash_state(&mut h);
        self.state.hash_state(&mut h);
        for arrow in &self.arrows {
            arrow.id.hash_state(&mut h);
            arrow.flight.hash_state(&mut h);
        }
        self.hits.hash_state(&mut h);
        h.finish()
    }
}

impl Default for Hunt {
    fn default() -> Self {
        Hunt::new()
    }
}
