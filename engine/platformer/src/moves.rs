//! Hooks for moves the controller doesn't have (track C step 3; `DECISIONS.md`, 2026-11-18, "Track
//! C step 3, hooks for future moves"): grapple, swimming and ladders, each a game's [`Move`] that
//! takes over the body while active and hands control back when it ends. Water and ladders are
//! zones ([`MoveZone`], trigger shapes named in the room's map): a zone's move starts when the body
//! enters it (a ladder's also needs up or down pressed) and ends when the body leaves or the move
//! says so. A grapple starts by a call, [`Moves::start`]. The engine ships the switching, not the
//! moves.

use engine_physics::{Actor, Solids, TriggerShape};

use crate::{Controls, Event, Motion, Powers, Tuning};

/// What a takeover move's step did: its events, and whether it is over.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MoveStep {
    pub events: Vec<Event>,
    pub done: bool,
}

/// A move that takes over the body while active: a game's swimming, ladder or grapple swing. It
/// gets the controller's state, the actor, this step's controls, the tuning and the solids. `Send` and
/// `Sync`, so a body's moves can be an ECS component.
pub trait Move: std::fmt::Debug + Send + Sync {
    /// A copy of it, as its own box (`Box::new(self.clone())`), so a body's moves can be cloned.
    fn boxed(&self) -> Box<dyn Move>;

    fn step(
        &mut self,
        motion: &mut Motion,
        actor: &mut Actor,
        c: &Controls,
        t: &Tuning,
        solids: &Solids,
        dt: f64,
    ) -> MoveStep;
}

/// A zone in the room where a move starts: water, a ladder.
#[derive(Clone, Debug)]
pub struct MoveZone {
    /// Its name in the room's map; the move is reported by it.
    pub name: String,
    pub shape: TriggerShape,
    /// Whether up or down must be pressed (`Controls::climb`) to start it, as on a ladder.
    pub needs_climb: bool,
    /// Makes the move when the zone starts it.
    pub start: fn(&MoveZone) -> Box<dyn Move>,
}

/// Where the active move came from.
#[derive(Clone, Debug)]
enum From {
    /// The zone at this index.
    Zone(usize),
    /// A call, by this name.
    Call(String),
}

/// A body's takeover moves: the room's zones, the move active now, and what began or ended in the
/// last step.
#[derive(Debug)]
pub struct Moves {
    zones: Vec<MoveZone>,
    active: Option<(From, Box<dyn Move>)>,
    /// A zone whose move ended while the body was still in it: it won't start again until the
    /// body has left it (so a swimmer that leaps out isn't caught again at once).
    spent: Option<usize>,
    began: Option<String>,
    ended: Option<String>,
    /// A call started a move since the last step.
    called: bool,
}

fn inside(actor: &Actor, zone: &MoveZone) -> bool {
    zone.shape.intersects(&TriggerShape::Box(actor.aabb()))
}

impl Moves {
    /// A body's moves among `zones`, none active.
    pub fn new(zones: Vec<MoveZone>) -> Moves {
        Moves {
            zones,
            active: None,
            spent: None,
            began: None,
            ended: None,
            called: false,
        }
    }

    /// Starts `that` now, by a call (a grapple at its target): it ends only when it says so.
    /// It replaces any active move.
    pub fn start(&mut self, name: &str, that: Box<dyn Move>) {
        if let Some(old) = self.active_name() {
            self.ended = Some(old.to_string());
        }
        self.active = Some((From::Call(name.to_string()), that));
        self.began = Some(name.to_string());
        self.called = true;
    }

    /// The active move's name.
    pub fn active(&self) -> Option<&str> {
        self.active_name()
    }

    fn active_name(&self) -> Option<&str> {
        self.active.as_ref().map(|(from, _)| match from {
            From::Zone(i) => self.zones[*i].name.as_str(),
            From::Call(name) => name.as_str(),
        })
    }

    /// The move that began in the last step (or by a call since), if one did.
    pub fn began(&self) -> Option<&str> {
        self.began.as_deref()
    }

    /// The move that ended in the last step, if one did.
    pub fn ended(&self) -> Option<&str> {
        self.ended.as_deref()
    }

    /// One step: the active move if there is one, else the built-in [`Motion::step`]. Before it, a
    /// zone the body is in starts its move (with up or down pressed if it needs it). After it, a
    /// zone's move whose body has left the zone ends, as does any move that says it's done.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        motion: &mut Motion,
        actor: &mut Actor,
        c: &Controls,
        powers: Powers,
        t: &Tuning,
        solids: &Solids,
        dt: f64,
    ) -> Vec<Event> {
        // A call's start is reported through the step after it.
        if !std::mem::take(&mut self.called) {
            self.began = None;
        }
        self.ended = None;
        if let Some(i) = self.spent
            && !inside(actor, &self.zones[i])
        {
            self.spent = None;
        }
        if self.active.is_none() {
            let entered = self
                .zones
                .iter()
                .position(|z| inside(actor, z) && (!z.needs_climb || c.climb != 0.0));
            if let Some(i) = entered.filter(|&i| self.spent != Some(i)) {
                let made = (self.zones[i].start)(&self.zones[i]);
                self.active = Some((From::Zone(i), made));
                self.began = Some(self.zones[i].name.clone());
            }
        }
        let Some((from, mut that)) = self.active.take() else {
            return motion.step(actor, c, powers, t, solids, dt);
        };
        let done = that.step(motion, actor, c, t, solids, dt);
        let left = matches!(from, From::Zone(i) if !inside(actor, &self.zones[i]));
        if done.done || left {
            self.ended = Some(match &from {
                From::Zone(i) => self.zones[*i].name.clone(),
                From::Call(name) => name.clone(),
            });
            if let From::Zone(i) = from
                && !left
            {
                self.spent = Some(i);
            }
        } else {
            self.active = Some((from, that));
        }
        done.events
    }
}

impl Clone for Moves {
    fn clone(&self) -> Self {
        Moves {
            zones: self.zones.clone(),
            active: self
                .active
                .as_ref()
                .map(|(from, that)| (from.clone(), that.boxed())),
            spent: self.spent,
            began: self.began.clone(),
            ended: self.ended.clone(),
            called: self.called,
        }
    }
}
