//! Track C step 2, the platformer controller in the ECS (`DECISIONS.md`, 2026-11-18, "Track C step
//! 2, the controller in the glue"):
//! - a [`Controller`] (engine-platformer's `Motion` and the entity's `Powers`) steps the entity's
//!   own [`Body`] from its [`Pad`] in [`step_controllers`], with its kind's tuning
//!   ([`ControllerKinds`]); its events go to [`ControllerEvents`], keyed;
//! - [`pads_from_moves`] turns track I's [`PlatformMove`] into the pad directly, so creatures and
//!   the player share one controller;
//! - [`profile_promises`] checks a creature's hand-written `[movement]` profile against its tuning.

use engine_behavior::path::{Intent, MoveProfile};
use engine_ecs::Component;
use engine_ecs::query::Query;
use engine_ecs::schedule::{Res, ResMut};
use engine_platformer::{Controls, Event, Motion, Moves, Powers, Tuning};

use crate::bodies::{Body, Scenery};
use crate::clock::FixedDt;
use crate::keys::{Key, Kind};
use crate::platforms::PlatformMove;

/// An entity's controller: its state and the powers it has learned. Not saved (its state's
/// fields are private).
#[derive(Component, Clone, Debug, PartialEq)]
#[component(opaque)]
pub struct Controller {
    pub motion: Motion,
    pub powers: Powers,
}

impl Controller {
    /// At rest, with `powers`.
    pub fn new(powers: Powers) -> Controller {
        Controller {
            motion: Motion::new(),
            powers,
        }
    }
}

/// This step's controls: the player's input, or a creature's from [`pads_from_moves`]. Rewritten
/// every step, so not saved.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
#[component(opaque)]
pub struct Pad(pub Controls);

/// An entity's takeover moves (track C step 3): the room's water and ladder zones, and a game's
/// calls (a grapple). While one is active, [`step_controllers`] steps it instead of the built-in
/// moves; what began or ended is read from it. Not saved (it holds the game's moves).
#[derive(Component, Clone, Debug)]
#[component(opaque)]
pub struct Takeovers(pub Moves);

/// Each [`Kind`]'s tuning, a row per kind. The game's, and not saved.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ControllerKinds(pub Vec<Tuning>);

impl ControllerKinds {
    /// `kind`'s tuning. Panics, naming it, if the table has none.
    pub fn get(&self, kind: Kind) -> &Tuning {
        self.0.get(kind.0 as usize).unwrap_or_else(|| {
            panic!(
                "{kind:?} has no row in ControllerKinds, which has {} rows",
                self.0.len()
            )
        })
    }
}

/// This step's controller events (jumped, landed, clung...), by entity key, in key order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ControllerEvents(pub Vec<(Key, Event)>);

/// For `Phase::PrePhysics`, after `follow_platform_routes`: each [`PlatformMove`] as its entity's
/// pad. Run sets the stick; jump presses and holds jump with the stick; air holds jump with the
/// stick (the full-height arc the graph planned); arrived and repath give no input, and so do
/// climb, fly and burrow until step 3's hooks.
pub fn pads_from_moves(mut pads: Query<(&PlatformMove, &mut Pad)>) {
    pads.for_each(|(moved, pad)| {
        pad.0 = match moved.0 {
            Intent::Run(d) => Controls {
                run: d,
                ..Controls::default()
            },
            Intent::Jump(d) => Controls {
                run: d,
                jump_pressed: true,
                jump_held: true,
                ..Controls::default()
            },
            Intent::Air(d) => Controls {
                run: d,
                jump_held: true,
                ..Controls::default()
            },
            _ => Controls::default(),
        };
    });
}

/// For `Phase::Physics`: each controller steps its entity's [`Body`] from its [`Pad`] (through its
/// [`Takeovers`] if it has them), with its
/// kind's tuning and the [`Scenery`], by the fixed step. A controlled body moves only here, so it
/// takes no `Velocity` for `move_bodies`. [`ControllerEvents`] is rewritten, in key order.
#[allow(clippy::type_complexity)]
pub fn step_controllers(
    (dt, scenery, kinds): (Res<FixedDt>, Res<Scenery>, Res<ControllerKinds>),
    mut events: ResMut<ControllerEvents>,
    mut controlled: Query<(
        &Key,
        &Kind,
        &mut Body,
        &mut Controller,
        &Pad,
        Option<&mut Takeovers>,
    )>,
) {
    let mut all = Vec::new();
    controlled.for_each(|(&key, &kind, body, controller, pad, takeovers)| {
        let (powers, t) = (controller.powers, kinds.get(kind));
        let motion = &mut controller.motion;
        let happened = match takeovers {
            Some(moves) => moves
                .0
                .step(motion, &mut body.0, &pad.0, powers, t, &scenery.0, dt.0),
            None => motion.step(&mut body.0, &pad.0, powers, t, &scenery.0, dt.0),
        };
        all.extend(happened.into_iter().map(|ev| (key, ev)));
    });
    // Stable: each entity's events keep their order.
    all.sort_by_key(|(key, _)| *key);
    events.0 = all;
}

/// How far across an arc is when it first comes down to `depth` below its start (y grows
/// downward); None if it never does. With `stepped`, the point of the step that reaches it: a body
/// moved a step at a time touches down there, not between steps.
fn landing(points: &[(f64, f64)], depth: f64, stepped: bool) -> Option<f64> {
    let mut falling = false;
    for pair in points.windows(2) {
        let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
        falling |= y1 > y0;
        if falling && y0 < depth && y1 >= depth {
            return Some(if stepped {
                x1
            } else {
                x0 + (x1 - x0) * (depth - y0) / (y1 - y0)
            });
        }
    }
    None
}

/// The arc the graph tests for `profile` (one gravity), from the origin at full speed across.
fn profile_arc(p: &MoveProfile, rise: bool) -> Vec<(f64, f64)> {
    let dt = 1.0 / 600.0;
    let (mut x, mut y) = (0.0, 0.0);
    let mut vy = if rise { -p.jump_launch() } else { 0.0 };
    let mut out = vec![(x, y)];
    for _ in 0..6000 {
        vy = (vy + p.gravity * dt).min(p.max_fall);
        x += p.jump_speed * dt;
        y += vy * dt;
        out.push((x, y));
    }
    out
}

/// The controller's arc at 60 steps a second, jump held, at full run speed across: rising at its
/// gravity, falling `fall_gravity` times faster, at most `max_fall`.
fn tuning_arc(t: &Tuning, rise: bool) -> Vec<(f64, f64)> {
    let dt = 1.0 / 60.0;
    let (mut x, mut y) = (0.0, 0.0);
    let mut vy = if rise { -t.jump_speed() } else { 0.0 };
    let mut out = vec![(x, y)];
    for _ in 0..600 {
        let g = if vy < 0.0 {
            t.gravity()
        } else {
            t.gravity() * t.fall_gravity
        };
        vy = (vy + g * dt).min(t.max_fall);
        x += t.run * dt;
        y += vy * dt;
        out.push((x, y));
    }
    out
}

/// Where a profile promises more than its controller's tuning can do, each a line naming what is
/// at fault; empty when it promises no more. It checks the walk speed against the run speed; the
/// jump's height against the height the stepped jump reaches; and, for jumps and falls, how far
/// across each comes down at every depth from its peak to 1,000 below, against the controller's.
pub fn profile_promises(profile: &MoveProfile, t: &Tuning) -> Vec<String> {
    let mut out = Vec::new();
    if profile.walk > t.run {
        out.push(format!(
            "walk {} is faster than the controller's run {}",
            profile.walk, t.run
        ));
    }
    let tuned = tuning_arc(t, true);
    let peak = -tuned.iter().map(|p| p.1).fold(0.0, f64::min);
    if profile.jump_height > peak + 0.5 {
        out.push(format!(
            "jump_height {} is above the {peak:.1} the stepped jump rises",
            profile.jump_height
        ));
    }
    for (rise, what) in [(true, "jump"), (false, "fall")] {
        let (p, c) = (profile_arc(profile, rise), tuning_arc(t, rise));
        let top = if rise { profile.jump_height } else { 0.0 };
        let mut depth = 1.0 - top;
        while depth <= 1000.0 {
            if let Some(px) = landing(&p, depth, false) {
                match landing(&c, depth, true) {
                    Some(cx) if px <= cx + 0.5 => {}
                    Some(cx) => {
                        out.push(format!(
                            "a {what}'s reach at {depth:.0} below: the profile comes down \
                             {px:.1} across, the controller {cx:.1}"
                        ));
                        break;
                    }
                    None => {
                        out.push(format!(
                            "a {what}'s reach at {depth:.0} below: the controller never comes \
                             down there"
                        ));
                        break;
                    }
                }
            }
            depth += 10.0;
        }
    }
    out
}
