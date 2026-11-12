//! Aim assist, the look side (track G, M10; `DECISIONS.md`, 2026-11-12, "Track G, M10 aim
//! assist"; design `docs/design/g-aim-assist.md`). Shot bending, the other side, is
//! `engine-physics`' `aim_bend`, beside `Trajectory`.
//!
//! Axes as [`crate::first_person`]: x right, y forward, z up; yaw 0 looks along +y and positive
//! turns right; pitch positive looks up.
//!
//! - **The choice** (M10-Q3, Q4): the game passes candidates each step ([`AimCandidate`]); the
//!   one at the smallest angle from [`EyePose::aim`] inside its window is chosen
//!   ([`choose_target`]), the game's priority breaking ties and then the key. The window is the
//!   target's size plus a margin in the world, never under a minimum angle, fading past the
//!   weapon's range ([`AimWindow`]). The current target is a little sticky. Candidates behind
//!   cover are marked by the caller (`engine-physics`' `mark_hidden` casts for it).
//! - **State** (M10-Q8): [`AssistState`], the current target and how long it is held, which the
//!   game keeps and hashes with its own state.
//!
//! Everything is a pure function of its arguments and uses engine maths only, so the same
//! inputs give the same result on a build every time.

use crate::first_person::{EyePose, Look};
use crate::math::atan2;
use crate::state_hash::{StateHash, StateHasher};
use crate::vec::{Vec2, Vec3};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// Which assist a look input gets, by what is doing the looking (M10-Q6 B): the game binds
/// mouse look, touch look and the pad stick as separate inputs and gives each a class.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AssistClass {
    /// No assist at all: the input passes through untouched.
    #[default]
    None,
    /// A pad's stick: slowdown, magnetism and shot bending.
    Pad,
    /// A touch look zone: magnetism and shot bending, no slowdown.
    Touch,
    /// The mouse: off unless the player turns it on (an accessibility setting).
    Mouse,
}

impl StateHash for AssistClass {
    fn hash_state(&self, hasher: &mut StateHasher) {
        let tag: u8 = match self {
            AssistClass::None => 0,
            AssistClass::Pad => 1,
            AssistClass::Touch => 2,
            AssistClass::Mouse => 3,
        };
        tag.hash_state(hasher);
    }
}

/// Something assist may aim at, passed by the game each step. Only what the game passes can be
/// chosen, so farm animals, villagers and decoys are left out by the game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AimCandidate<K> {
    /// The game's name for it (an ECS game uses `Entity`). Ties break by it, smallest first.
    pub key: K,
    /// Where assist aims: for an animal, its card's anchor plus a height the game sets.
    pub point: Vec3,
    /// Its own size around `point`, in world units: the window's inner edge.
    pub radius: f64,
    /// How fast it moves, in world units per second (a card's `(anchor - previous) / dt`).
    pub velocity: Vec3,
    /// Breaks ties of angle: higher first.
    pub priority: i32,
    /// Whether the eye can see it, which the caller fills (`engine-physics`' `mark_hidden`
    /// casts against the solids with the shot's mask). A hidden candidate is never chosen.
    pub visible: bool,
}

impl<K> AimCandidate<K> {
    /// At `point` with radius `radius`: still, of priority 0, visible.
    pub const fn new(key: K, point: Vec3, radius: f64) -> Self {
        AimCandidate {
            key,
            point,
            radius,
            velocity: Vec3::ZERO,
            priority: 0,
            visible: true,
        }
    }
}

/// The window assist works in, one per kind of weapon (M10-Q3, Q4 C).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AimWindow {
    /// How far past a target's own size the window reaches, in world units, so its angle
    /// shrinks with distance.
    pub margin: f64,
    /// The window's half angle is never under this, in radians.
    pub min_angle: f64,
    /// Full strength up to this distance, in world units.
    pub range: f64,
    /// Past the range, strength fades to nothing over this much further. 0 ends it at the
    /// range.
    pub fade: f64,
    /// The current target counts as this many radians nearer the aim than it is, so a flock
    /// doesn't make the choice jump from bird to bird. 0 is no stickiness.
    pub sticky: f64,
}

impl AimWindow {
    /// Every number finite and not negative; the floor under a quarter turn.
    pub fn check(&self) -> Result<(), String> {
        let ok = |x: f64| x.is_finite() && x >= 0.0;
        if !(ok(self.margin) && ok(self.range) && ok(self.fade) && ok(self.sticky)) {
            return Err(format!(
                "an aim window's margin, range, fade and stickiness must be finite and not \
                 negative: {self:?}"
            ));
        }
        if !(ok(self.min_angle) && self.min_angle < FRAC_PI_2) {
            return Err(format!(
                "an aim window's floor must be 0 to under a quarter turn, not {}",
                self.min_angle
            ));
        }
        Ok(())
    }
}

/// Assist's state, which the game keeps and hashes with its own (M10-Q8 b).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AssistState<K> {
    /// The target chosen on the last step, if any.
    pub target: Option<K>,
    /// How many steps before this one it has been the target (0 on the step it was chosen).
    pub held: u32,
    /// The class of the most recent look input that steered: shot bending uses it (M10-Q6 B).
    pub last_class: AssistClass,
}

impl<K> AssistState<K> {
    /// No target, no steering yet.
    pub const fn new() -> Self {
        AssistState {
            target: None,
            held: 0,
            last_class: AssistClass::None,
        }
    }
}

impl<K> Default for AssistState<K> {
    fn default() -> Self {
        AssistState::new()
    }
}

impl<K: StateHash> StateHash for AssistState<K> {
    fn hash_state(&self, hasher: &mut StateHasher) {
        match &self.target {
            Some(key) => {
                true.hash_state(hasher);
                key.hash_state(hasher);
            }
            None => false.hash_state(hasher),
        }
        self.held.hash_state(hasher);
        self.last_class.hash_state(hasher);
    }
}

/// The chosen target, as assist measured it this step. The game may show it, for example by
/// tinting the reticle (M10-Q10 B).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AimTarget<K> {
    pub key: K,
    pub point: Vec3,
    pub velocity: Vec3,
    /// From the eye to `point`.
    pub distance: f64,
    /// Between the aim and the direction to `point`, in radians.
    pub angle: f64,
    /// The turn that would centre it: x the yaw (positive right), y the pitch (positive up),
    /// in radians, the yaw the short way round.
    pub offset: Vec2,
    /// The window's inner edge (the target's own size) and outer edge, as half angles.
    pub inner: f64,
    pub outer: f64,
    /// 1 inside the inner edge, 0 at the outer, in a straight line between (in angle).
    pub closeness: f64,
    /// 1 within the range, fading in a straight line to 0 at the fade's end.
    pub reach: f64,
    /// Steps it was the target before this one: 0 on the step it is first chosen.
    pub held: u32,
}

impl<K> AimTarget<K> {
    /// How much assist acts on it, 0 to 1: `closeness × reach`.
    pub fn weight(&self) -> f64 {
        self.closeness * self.reach
    }
}

/// `angle` wrapped into (-π, π].
pub(crate) fn wrap(angle: f64) -> f64 {
    let wrapped = (angle + PI).rem_euclid(TAU) - PI;
    if wrapped == -PI { PI } else { wrapped }
}

/// The yaw and pitch that look from the origin along `to` (not zero).
pub(crate) fn heading(to: Vec3) -> Vec2 {
    Vec2::new(atan2(to.x, to.y), atan2(to.z, to.xy().length()))
}

/// One candidate as seen from `pose` through `window`, or none if it is outside.
fn measure<K: Copy>(
    pose: &EyePose,
    c: &AimCandidate<K>,
    window: &AimWindow,
    held: u32,
) -> Option<AimTarget<K>> {
    if !c.visible {
        return None;
    }
    let to = c.point - pose.position;
    let distance = to.length();
    if !(distance > 0.0 && distance.is_finite()) {
        return None;
    }
    let reach = if distance <= window.range {
        1.0
    } else if window.fade > 0.0 {
        1.0 - (distance - window.range) / window.fade
    } else {
        0.0
    };
    if reach <= 0.0 {
        return None;
    }
    let aim = pose.aim();
    let angle = atan2(aim.cross(to).length(), aim.dot(to));
    let inner = atan2(c.radius.max(0.0), distance);
    let outer = atan2(c.radius.max(0.0) + window.margin, distance).max(window.min_angle);
    if angle >= outer {
        return None;
    }
    let closeness = if angle <= inner {
        1.0
    } else {
        (outer - angle) / (outer - inner)
    };
    let look = heading(to);
    Some(AimTarget {
        key: c.key,
        point: c.point,
        velocity: c.velocity,
        distance,
        angle,
        offset: Vec2::new(wrap(look.x - pose.yaw), look.y - pose.pitch),
        inner,
        outer,
        closeness,
        reach,
        held,
    })
}

/// Chooses this step's target from `candidates` (their order doesn't matter) and updates
/// `state`: the visible candidate inside its window at the smallest angle from the aim, the
/// current target counting as [`AimWindow::sticky`] radians nearer; equal angles go to the
/// higher priority, then the smaller key. None inside clears the state's target.
pub fn choose_target<K: Copy + Ord>(
    pose: &EyePose,
    candidates: &[AimCandidate<K>],
    window: &AimWindow,
    state: &mut AssistState<K>,
) -> Option<AimTarget<K>> {
    let mut best: Option<(f64, i32, AimTarget<K>)> = None;
    for c in candidates {
        let current = state.target == Some(c.key);
        let held = if current {
            state.held.saturating_add(1)
        } else {
            0
        };
        let Some(t) = measure(pose, c, window, held) else {
            continue;
        };
        let score = if current {
            t.angle - window.sticky
        } else {
            t.angle
        };
        let better = best.as_ref().is_none_or(|(s, p, b)| {
            score < *s || (score == *s && (c.priority > *p || (c.priority == *p && t.key < b.key)))
        });
        if better {
            best = Some((score, c.priority, t));
        }
    }
    let chosen = best.map(|(_, _, t)| t);
    match &chosen {
        Some(t) => {
            state.target = Some(t.key);
            state.held = t.held;
        }
        None => {
            state.target = None;
            state.held = 0;
        }
    }
    chosen
}

/// One source's look input for a step, before the sources are added together (M10-Q6 B): the
/// game binds mouse look, touch look and the pad stick as separate actions and passes each with
/// its class. The units are [`Look::apply`]'s: `delta` in logical pixels (y down), `stick` a
/// stick's value (up negative).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LookSource {
    pub class: AssistClass,
    pub delta: (f64, f64),
    pub stick: (f64, f64),
    /// Whether this device's move input is non-zero this step: moving counts as steering for
    /// magnetism (M10-Q4 b), as Halo 1's does.
    pub moving: bool,
}

impl LookSource {
    /// A delta source (mouse or touch look), not moving.
    pub const fn delta(class: AssistClass, delta: (f64, f64)) -> Self {
        LookSource {
            class,
            delta,
            stick: (0.0, 0.0),
            moving: false,
        }
    }

    /// A stick source (a pad), not moving.
    pub const fn stick(class: AssistClass, stick: (f64, f64)) -> Self {
        LookSource {
            class,
            delta: (0.0, 0.0),
            stick,
            moving: false,
        }
    }

    /// Whether the player is steering with it: any look input, or moving.
    pub fn steering(&self) -> bool {
        self.moving
            || self.delta.0 != 0.0
            || self.delta.1 != 0.0
            || self.stick.0 != 0.0
            || self.stick.1 != 0.0
    }

    /// The turn and rise this input gives through `look`, in radians, as [`Look::apply`] works
    /// them out (inversion included), before limits.
    fn turn(&self, look: &Look, dt: f64) -> Vec2 {
        let turn = self.delta.0 * look.mouse + self.stick.0 * look.stick * dt;
        let rise = 0.0 - (self.delta.1 * look.mouse + self.stick.1 * look.stick * dt);
        Vec2::new(turn, if look.invert_y { 0.0 - rise } else { rise })
    }

    /// The same input scaled by `scale`.
    fn scaled(self, scale: f64) -> Self {
        LookSource {
            delta: (self.delta.0 * scale, self.delta.1 * scale),
            stick: (self.stick.0 * scale, self.stick.1 * scale),
            ..self
        }
    }
}

/// The game's tuned strength of each kind of assist for one class (M10-Q2: each kind its own
/// strength, 0 turning it off). The player's 0-to-1 strength for the class multiplies them all.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClassTuning {
    /// Slowdown: the share of look input taken away on the target, 0 to 1 (M10-Q4). Touch never
    /// gets slowdown (decided), whatever this says.
    pub slowdown: f64,
    /// The share of the slowdown kept when steering straight away from the target, 0 to 1;
    /// steering across keeps all of it, and between the two it eases in a straight line.
    pub away: f64,
    /// Magnetism's adhesion: the share of the target's own turn across the view that the view
    /// follows while the player steers, 0 to 1.
    pub magnetism: f64,
    /// Magnetism's pull: the share of the way to the target the view drifts each second while
    /// the player steers.
    pub pull: f64,
    /// Shot bending: the share of the weapon's bend cone this class gets, 0 to 1.
    pub bending: f64,
}

impl ClassTuning {
    /// No assist of any kind.
    pub const OFF: ClassTuning = ClassTuning {
        slowdown: 0.0,
        away: 0.0,
        magnetism: 0.0,
        pull: 0.0,
        bending: 0.0,
    };
}

/// Slowdown on one source (step 3): near `target` its input is scaled by `1 - slowdown ×
/// strength × weight`, the share easing in across the window ([`AimTarget::weight`]) and
/// letting go as the input turns away from the target ([`ClassTuning::away`]). `strength` is
/// the player's for the source's class, 0 to 1.
///
/// Pads and the mouse get slowdown; touch and [`AssistClass::None`] never do. Whenever nothing
/// would change (no target, strength or slowdown 0, a still input) the source comes back
/// exactly as given, bit for bit.
pub fn slow<K>(
    look: &Look,
    source: LookSource,
    dt: f64,
    target: Option<&AimTarget<K>>,
    tuning: &ClassTuning,
    strength: f64,
) -> LookSource {
    if !matches!(source.class, AssistClass::Pad | AssistClass::Mouse) {
        return source;
    }
    let Some(target) = target else {
        return source;
    };
    let u = source.turn(look, dt);
    if u == Vec2::ZERO {
        return source;
    }
    let o = target.offset;
    let lengths = u.length() * o.length();
    let let_go = if lengths > 0.0 && lengths.is_finite() {
        let c = (u.dot(o) / lengths).clamp(-1.0, 1.0);
        if c < 0.0 {
            1.0 + c * (1.0 - tuning.away)
        } else {
            1.0
        }
    } else {
        1.0
    };
    let amount = (tuning.slowdown * strength * target.weight() * let_go).min(1.0);
    if amount.is_nan() || amount <= 0.0 {
        return source;
    }
    source.scaled(1.0 - amount)
}
