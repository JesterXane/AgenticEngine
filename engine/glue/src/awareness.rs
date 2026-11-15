//! M13 part 1 (`docs/design/g-ecs-glue.md`, section 5, "M13 perception, flocking, wind and
//! scent"): the step's wind, the double buffers every animal reads the step before from, the
//! group calls, each animal's awareness with its settle, and the per-kind settings tables.

use engine_behavior::sense::{
    AlarmSettings, Alert, Awareness, AwarenessSettings, GroupCalls, HearingSettings, NoiseQueue,
    ScentSettings, SightRays, SightSettings, Snapshot, Stagger, Stature,
};
use engine_behavior::steer::{
    Boid, Containment, FlockSettings, HeadingSettings, LeaderSettings, Swerve, WanderSettings,
};
use engine_core::state_hash::{StateHash, StateHasher};
use engine_ecs::Component;
use engine_ecs::query::Query;
use engine_ecs::schedule::{Res, ResMut};
use engine_physics::{Wind, WindSettings};

use crate::bodies::Body;
use crate::clock::{FixedDt, StepNow};
use crate::keys::{Group, Key, Kind};

/// Where the wind comes from: its settings and seed, the game's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindPlace {
    pub settings: WindSettings,
    pub seed: u64,
}

impl WindPlace {
    /// The wind on `step`, for a game to insert as [`WindNow`] before building its schedule.
    pub fn now(&self, step: u32) -> WindNow {
        WindNow(self.settings.at(step, self.seed))
    }
}

/// This step's wind, which [`wind`] sets. Not saved: it's worked out again from the step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindNow(pub Wind);

/// For `Phase::Input`, after `step_now`: sets [`WindNow`] from [`WindPlace`] for the step.
pub fn wind(now: Res<StepNow>, place: Res<WindPlace>, mut wind: ResMut<WindNow>) {
    *wind = place.now(now.0);
}

/// What an animal shows the others, read a step later: its flocking boid, and whether it
/// spreads alarm by sight. Its hash is the boid's place, velocity and heading, then the flag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    pub boid: Boid,
    pub alarmed: bool,
}

impl StateHash for Shown {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.boid.pos.hash_state(hasher);
        self.boid.velocity.hash_state(hasher);
        self.boid.heading.hash_state(hasher);
        self.alarmed.hash_state(hasher);
    }
}

/// The noises: those made this step, and those made the step before, which are heard. Not saved.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heard(pub NoiseQueue<Key>);

impl StateHash for Heard {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

/// What each animal showed at the end of the last step, while this step's is recorded. Not saved.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Showing(pub Snapshot<Key, Shown>);

impl StateHash for Showing {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

/// Alarm calls, at most one per group in its gap. A group is a [`Group`], or the [`Kind`] of an
/// animal without one. Not saved.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Calls(pub GroupCalls<u16, Key>);

impl StateHash for Calls {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

/// For `Phase::PostPhysics`, last: the noises made become those heard, and what was recorded
/// becomes what is shown.
pub fn flip(mut heard: ResMut<Heard>, mut showing: ResMut<Showing>) {
    heard.0.flip();
    showing.0.flip();
}

/// An animal's awareness meter and memory, keyed by [`Key`]. Its fields are private to M13, so
/// it isn't saved (`DECISIONS.md`, 2026-11-13, "Track G, the ECS glue crate", Q4). Its hash is
/// the meter's.
#[derive(Component, Clone, Debug, Default, PartialEq)]
#[component(opaque)]
pub struct Aware(pub Awareness<Key>);

impl StateHash for Aware {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.0.hash_state(hasher);
    }
}

/// The alert an animal had as the step began, before its senses: `sense` notes it and `settle`
/// reads it, since a call is given only on the step the state becomes alarmed. Not saved.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[component(opaque)]
pub struct AlertBefore(pub Alert);

impl Default for AlertBefore {
    fn default() -> Self {
        AlertBefore(Alert::Calm)
    }
}

/// One kind's settings, for every M13 call the glue makes for it.
#[derive(Clone, Debug, PartialEq)]
pub struct SenseKind {
    pub sight: SightSettings,
    pub rays: SightRays,
    pub scent: ScentSettings,
    pub hearing: HearingSettings,
    pub awareness: AwarenessSettings,
    pub alarm: AlarmSettings,
    pub flock: FlockSettings,
    /// How a herd member follows its lead animal.
    pub leader: LeaderSettings,
    pub wander: WanderSettings,
    /// How high its eye is above the plane.
    pub eye_height: f64,
    /// How it stands, for another's sight rays.
    pub stature: Stature,
    /// How far ahead, in seconds, it looks for neighbours it might run into.
    pub avoid_seconds: f64,
    /// How hard it steps aside from the obstacles and neighbours it would run into, in
    /// [`crate::steer`]. [`Swerve::Full`] (top speed) keeps the behaviour from before the jitter
    /// fixes. How a herd member steps out of its leader's way is the leader settings' own.
    pub swerve: Swerve,
    /// The area it keeps inside, by engine-behavior's `contain`, first in [`crate::steer`]'s
    /// budget; `None` keeps nowhere, the behaviour from before the jitter fixes.
    pub contain: Option<Containment>,
    /// How its heading follows its velocity in [`crate::steer`] (a slowest speed it turns at,
    /// and a most it turns in a second). [`HeadingSettings::FREE`] keeps the behaviour from
    /// before the jitter fixes (`DECISIONS.md`, 2026-11-15, "Track G, the animals' jitter").
    pub heading: HeadingSettings,
}

/// The per-kind settings, a row per [`Kind`], which the game fills at start. Not saved, so
/// tuning changes reach old saves (Q5).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SenseKinds(pub Vec<SenseKind>);

impl SenseKinds {
    /// `kind`'s row. Panics, naming it, if the table has none.
    pub fn get(&self, kind: Kind) -> &SenseKind {
        self.0.get(kind.0 as usize).unwrap_or_else(|| {
            panic!(
                "{kind:?} has no row in SenseKinds, which has {} rows",
                self.0.len()
            )
        })
    }
}

/// How often the staggered senses are checked: sight and scent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Staggers {
    pub look: Stagger,
    pub sniff: Stagger,
}

/// What [`settle`] reads and writes of each animal.
type Settling = (
    &'static Key,
    &'static Kind,
    Option<&'static Group>,
    &'static Body,
    &'static mut Aware,
    &'static AlertBefore,
);

/// For `Phase::PrePhysics`, after the senses: each animal's [`Awareness::settle`], then the call
/// its kind gives if its state became alarmed this step ([`AlarmSettings::call`], from the
/// middle of its body), offered to [`Calls`] for its group: its [`Group`], or its [`Kind`] without one.
pub fn settle(
    now: Res<StepNow>,
    dt: Res<FixedDt>,
    kinds: Res<SenseKinds>,
    mut calls: ResMut<Calls>,
    mut animals: Query<Settling>,
) {
    let (step, dt) = (now.0, dt.0);
    animals.for_each(|(&key, &kind, group, body, aware, before)| {
        let settings = kinds.get(kind);
        aware.0.settle(dt, step, &settings.awareness);
        let after = aware.0.alert(&settings.awareness);
        if let Some(call) = settings.alarm.call(before.0, after, body.middle(), key) {
            let group = group.map_or(kind.0, |g| g.0);
            calls.0.offer(group, call, step, &settings.alarm);
        }
    });
}

/// For `Phase::PrePhysics`, after [`settle`]: the step's calls, at most one a group, are sent on
/// [`Heard`], to be heard on the next step. [`GroupCalls::take`] picks the smallest key among a
/// group's offers, so the order the animals were settled in leaves no trace.
pub fn send_calls(now: Res<StepNow>, mut calls: ResMut<Calls>, mut heard: ResMut<Heard>) {
    for call in calls.0.take(now.0) {
        heard.0.send(call);
    }
}
