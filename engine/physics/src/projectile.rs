//! A projectile's step (track G, M9 step 6; `DECISIONS.md`, "Track G wave 2: M2, M5, M6 rest,
//! M7, M9 and M13": every shot flies; hits come back sorted, with a pierce count; projectiles
//! live in the game's entities; wind is a vector the game passes).
//!
//! A [`Projectile`] is plain state. Since the ECS merge it is meant to sit in an entity as a
//! wrapper component from a glue crate that is not built yet (`DECISIONS.md`, "Track G resumes
//! after the ECS merge", Nov 10); this crate stays free of the ECS. The game steps each one and
//! gets its hits back as return values, which it may send on its own event queue.
//!
//! Each step the projectile moves along its closed-form arc, and what it meets is tested along
//! the straight chord between the arc's points at the step's start and end. At 60 steps a
//! second the chord sags under the arc by at most `g dt^2 / 8`.

use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::{Vec2, Vec3};

use crate::hurt::{Chord, HurtTarget, Struck, contacts};
use crate::solids::Solids;
use crate::trajectory::Trajectory;

/// The settings of one kind of projectile (a ball, a pellet, an arrow). The game owns them and
/// passes the same ones to [`Projectile::launch`] and to every [`Projectile::step`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectileKind {
    /// The acceleration that pulls it down, as a vector: the game may exaggerate it per kind.
    pub gravity: Vec3,
    /// Linear drag `mu`, per second; zero for none, and then wind does nothing to it.
    pub drag: f64,
    /// Its radius: it is a sphere (`DECISIONS.md`, 2026-11-12, "Track G, choices revisited in
    /// the M9, M3 and M13 demos", M9 item 6), tested against cards and solids alike. The field
    /// kept its name from when it was a cube's half size, the same number. Zero is a point.
    pub half: f64,
    /// How many targets it passes through before one stops it.
    pub pierce: u32,
    /// The solid layers that stop it.
    pub solid_mask: u32,
    /// The target layers it can hit.
    pub target_mask: u32,
}

/// A flight in progress.
#[derive(Clone, Debug, PartialEq)]
pub struct Projectile<K> {
    /// The arc it is on. It is replaced only when the wind changes under a projectile with
    /// drag.
    pub trajectory: Trajectory,
    /// The flight time at which `trajectory` began: zero until the wind first changes.
    pub arc_start: f64,
    /// Seconds flown since launch. Once stopped, the time of the stop.
    pub time: f64,
    /// How many more targets it may pass through.
    pub pierce_left: u32,
    /// The targets it has passed through, which it can't hit again.
    pub passed: Vec<K>,
    /// Whether something has stopped it. A stopped projectile no longer moves; the game
    /// removes it when it likes.
    pub stopped: bool,
}

/// One thing a projectile hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectileHit<K> {
    /// The key the game gave for the projectile.
    pub projectile: K,
    /// The solid, or the target and its zone.
    pub what: Struck<K>,
    /// Where the projectile's centre was at the hit.
    pub point: Vec3,
    /// The flight time of the hit, in seconds since launch.
    pub time: f64,
    /// Whether this hit stopped the projectile, rather than being passed through.
    pub stopped: bool,
}

impl<K: Copy + Ord> Projectile<K> {
    /// A projectile of `kind` leaving `origin` at `velocity`, in wind `wind` (a vector on the
    /// plane).
    pub fn launch(kind: &ProjectileKind, origin: Vec3, velocity: Vec3, wind: Vec2) -> Self {
        Projectile {
            trajectory: Trajectory::with_drag(
                origin,
                velocity,
                kind.gravity,
                kind.drag,
                Vec3::from_plane(wind, 0.0),
            ),
            arc_start: 0.0,
            time: 0.0,
            pierce_left: kind.pierce,
            passed: Vec::new(),
            stopped: false,
        }
    }

    /// Where it is now.
    pub fn position(&self) -> Vec3 {
        self.trajectory.position(self.time - self.arc_start)
    }

    /// Its velocity now (for a stopped projectile, the velocity it was stopped at).
    pub fn velocity(&self) -> Vec3 {
        self.trajectory.velocity_at(self.time - self.arc_start)
    }

    /// The arc the next step flies and the flight time it began at: a new arc from here when
    /// the wind has changed under a projectile with drag, the current one otherwise.
    fn arc(&self, wind: Vec2) -> (Trajectory, f64) {
        let air = Vec3::from_plane(wind, 0.0);
        if self.trajectory.drag > 0.0 && air != self.trajectory.air {
            let restarted = self.trajectory.restarted(self.time - self.arc_start, air);
            (restarted, self.time)
        } else {
            (self.trajectory, self.arc_start)
        }
    }

    /// The straight move the next [`Projectile::step`] with the same arguments will test. A
    /// game with many targets gives its [`Chord::footprint`] to an [`crate::ActorGrid`] of card
    /// footprints, and passes `step` only the targets found.
    pub fn chord(&self, kind: &ProjectileKind, dt: f64, wind: Vec2) -> Chord {
        let (arc, start) = self.arc(wind);
        Chord {
            from: arc.position(self.time - start),
            to: arc.position(self.time + dt - start),
            half: kind.half,
            solid_mask: kind.solid_mask,
            target_mask: kind.target_mask,
        }
    }

    /// Flies `dt` seconds in wind `wind` and returns what it hit, in order (see
    /// [`contacts`]): targets passed through, then whatever stopped it, if anything did.
    ///
    /// `me` is the game's key for this projectile, copied into each hit. `targets` are the
    /// things it might hit, each with its card for this step; their order doesn't matter. A
    /// stopped projectile does nothing.
    pub fn step<'a, I>(
        &mut self,
        me: K,
        kind: &ProjectileKind,
        dt: f64,
        wind: Vec2,
        solids: &Solids,
        targets: I,
    ) -> Vec<ProjectileHit<K>>
    where
        I: IntoIterator<Item = HurtTarget<'a, K>>,
    {
        if self.stopped {
            return Vec::new();
        }
        let chord = self.chord(kind, dt, wind);
        (self.trajectory, self.arc_start) = self.arc(wind);
        let met = contacts(&chord, solids, targets, self.pierce_left, &self.passed);
        let last = met.list.len().wrapping_sub(1);
        let mut hits = Vec::with_capacity(met.list.len());
        for (i, contact) in met.list.iter().enumerate() {
            let stopped = met.stopped && i == last;
            if let Struck::Target { key, .. } = contact.what
                && !stopped
            {
                self.pierce_left -= 1;
                self.passed.push(key);
            }
            hits.push(ProjectileHit {
                projectile: me,
                what: contact.what,
                point: chord.from + (chord.to - chord.from) * contact.t,
                time: self.time + dt * contact.t,
                stopped,
            });
        }
        match hits.last() {
            Some(hit) if met.stopped => {
                self.stopped = true;
                self.time = hit.time;
            }
            _ => self.time += dt,
        }
        hits
    }
}

impl<K: StateHash> StateHash for Projectile<K> {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.trajectory.hash_state(hasher);
        self.arc_start.hash_state(hasher);
        self.time.hash_state(hasher);
        self.pierce_left.hash_state(hasher);
        self.passed.hash_state(hasher);
        self.stopped.hash_state(hasher);
    }
}
