//! The arc preview (track C step 5; `DECISIONS.md`, 2026-11-18, "Track C step 5, the arc
//! preview"): from where the body stands, facing its way at full run, the held jump, a tap jump
//! and (if learned) a double jump at the held jump's peak. Each is traced by stepping a copy of the
//! real controller (its state and actor, with scripted controls) until it lands or hits a solid,
//! so the preview is exactly what play does, walls and ceilings included.

use engine_physics::{Actor, Solids};

use crate::{Controls, Event, Motion, Powers, Tuning};

/// Which jump an arc shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArcKind {
    /// Jump held all the way.
    Held,
    /// Jump tapped: pressed for one step.
    Tap,
    /// Jump held, and pressed again at the held jump's peak.
    Double,
}

/// One previewed arc: the feet's path, step by step, from where the body stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Arc {
    pub kind: ArcKind,
    pub points: Vec<(f64, f64)>,
    /// Whether it came down on something; false if it hit a solid first (or ran out of time).
    pub landed: bool,
}

/// The longest an arc is traced: ten seconds of steps.
const LONGEST: usize = 600;
const DT: f64 = 1.0 / 60.0;

fn feet(actor: &Actor) -> (f64, f64) {
    (
        f64::from(actor.pos.x) + actor.remainder.x + f64::from(actor.size.x) / 2.0,
        f64::from(actor.pos.y) + actor.remainder.y + f64::from(actor.size.y),
    )
}

fn trace(
    kind: ArcKind,
    motion: &Motion,
    actor: &Actor,
    powers: Powers,
    t: &Tuning,
    solids: &Solids,
) -> Arc {
    let (mut m, mut a) = (motion.clone(), *actor);
    let dir = m.facing;
    let mut points = vec![feet(&a)];
    let mut pressed_again = false;
    let mut landed = false;
    for step in 0..LONGEST {
        let again = kind == ArcKind::Double && !pressed_again && step > 0 && m.vel.1 >= 0.0;
        pressed_again |= again;
        let c = Controls {
            run: dir,
            jump_pressed: step == 0 || again,
            jump_held: kind != ArcKind::Tap,
            ..Controls::default()
        };
        let rising = m.vel.1 < 0.0;
        let events = m.step(&mut a, &c, powers, t, solids, DT);
        points.push(feet(&a));
        if step > 0 && events.iter().any(|e| matches!(e, Event::Landed(_))) {
            landed = true;
            break;
        }
        let wall = m.vel.0 == 0.0;
        let ceiling = rising && m.vel.1 == 0.0 && !m.on_ground;
        if step > 0 && (wall || ceiling) {
            break;
        }
    }
    Arc {
        kind,
        points,
        landed,
    }
}

/// The arcs from a body standing with `motion` and `actor`, with `powers` and tuning `t`, among
/// `solids`: the held jump, the tap and (with the power) the double jump. Empty unless it stands
/// on the ground. The body itself is left alone.
pub fn preview(
    motion: &Motion,
    actor: &Actor,
    powers: Powers,
    t: &Tuning,
    solids: &Solids,
) -> Vec<Arc> {
    if !motion.on_ground {
        return Vec::new();
    }
    let mut kinds = vec![ArcKind::Held, ArcKind::Tap];
    if powers.double_jump {
        kinds.push(ArcKind::Double);
    }
    kinds
        .into_iter()
        .map(|k| trace(k, motion, actor, powers, t, solids))
        .collect()
}
