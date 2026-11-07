//! Signals and sleeping entities (`docs/design/ecs.md`, G10; `DECISIONS.md`, "ECS signals and sleep,
//! step 6").
//!
//! An entity sleeps with [`World::sleep`], which gives it [`Asleep`], an enableable marker: the first
//! time moves it once, and after that sleeping and waking flip a bit. Every query skips entities with
//! `Asleep` on unless it names `Asleep` itself, so a sleeper costs a bit test per visit.
//!
//! A signal wakes one entity and fires [`Signal<P>`] at it, reaching observers of that entity or of every
//! entity. [`World::signal_after`] sends one later: the delay in seconds becomes whole steps at the
//! world's step rate, rounded up, and it arrives when its step begins, before that step's input phase,
//! in the order signals were sent. One whose entity was despawned meanwhile is dropped.

use crate::component::Component;
use crate::entity::Entity;
use crate::observer::Event;
use crate::world::World;

/// An entity asleep until a signal wakes it. Every query skips it while it's on, unless the query names
/// `Asleep`, so `With<Asleep>` reaches only sleepers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Asleep;

impl Component for Asleep {
    const ENABLEABLE: bool = true;
    /// An instance starts awake.
    const INSTANCE: crate::component::Instance = crate::component::Instance::Skip;
}

/// A signal's arrival at its entity, with its payload.
#[derive(Clone, Debug, PartialEq)]
pub struct Signal<P> {
    pub payload: P,
}

impl<P: Send + Sync + 'static> Event for Signal<P> {}

/// How many slots the timer wheel has: signals due in steps that share a remainder share a slot (my
/// judgment).
const SLOTS: u64 = 256;

/// A signal waiting for its step.
struct Pending {
    due: u64,
    /// The order it was sent in, for signals due together.
    sent: u64,
    deliver: Box<dyn FnOnce(&mut World) + Send + Sync>,
}

/// Delayed signals, in a hashed timer wheel: one slot per step, modulo [`SLOTS`].
#[derive(Default)]
pub(crate) struct Timers {
    slots: Vec<Vec<Pending>>,
    sent: u64,
}

impl std::fmt::Debug for Timers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Timers")
            .field("waiting", &self.slots.iter().map(Vec::len).sum::<usize>())
            .finish()
    }
}

impl Timers {
    fn add(&mut self, due: u64, deliver: Box<dyn FnOnce(&mut World) + Send + Sync>) {
        if self.slots.is_empty() {
            self.slots.resize_with(SLOTS as usize, Vec::new);
        }
        let sent = self.sent;
        self.sent += 1;
        self.slots[(due % SLOTS) as usize].push(Pending { due, sent, deliver });
    }

    /// The signals due at `step`, in the order sent.
    fn take_due(&mut self, step: u64) -> Vec<Pending> {
        let Some(slot) = self.slots.get_mut((step % SLOTS) as usize) else {
            return Vec::new();
        };
        let mut due = Vec::new();
        let mut at = 0;
        while at < slot.len() {
            if slot[at].due <= step {
                due.push(slot.swap_remove(at));
            } else {
                at += 1;
            }
        }
        due.sort_unstable_by_key(|pending| pending.sent);
        due
    }
}

/// A delay in seconds as whole steps at `step_hz`, rounded up. One within a billionth of a step of a
/// whole number is that number, so a tenth of a second at 60 Hz is six steps, not seven.
pub(crate) fn delay_steps(seconds: f64, step_hz: u32) -> u64 {
    assert!(
        !seconds.is_nan(),
        "a signal's delay is a number of seconds, not NaN"
    );
    let exact = (seconds * f64::from(step_hz)).max(0.0);
    let whole = exact.round();
    if (exact - whole).abs() < 1e-9 {
        whole as u64
    } else {
        exact.ceil() as u64
    }
}

impl World {
    /// Puts an entity to sleep: every query skips it until it wakes. The first time gives it `Asleep`,
    /// moving it once; after that it flips a bit. Returns false if the handle is stale.
    pub fn sleep(&mut self, entity: Entity) -> bool {
        if !self.contains(entity) {
            return false;
        }
        if self.get::<Asleep>(entity).is_some() {
            self.set_enabled::<Asleep>(entity, true)
        } else {
            self.insert(entity, Asleep)
        }
    }

    /// Wakes an entity, so queries reach it again. Returns false if the handle is stale or it never
    /// slept.
    pub fn wake(&mut self, entity: Entity) -> bool {
        self.get::<Asleep>(entity).is_some() && self.set_enabled::<Asleep>(entity, false)
    }

    /// Whether an entity is asleep.
    pub fn is_asleep(&self, entity: Entity) -> bool {
        self.is_enabled::<Asleep>(entity) == Some(true)
    }

    /// Wakes an entity now and fires `Signal<P>` at it. Does nothing if the handle is stale.
    pub fn signal<P: Send + Sync + 'static>(&mut self, entity: Entity, payload: P) {
        if !self.contains(entity) {
            return;
        }
        self.wake(entity);
        self.trigger_at(Signal { payload }, entity);
    }

    /// Wakes an entity and fires `Signal<P>` at it after a delay in seconds, when its step begins. A
    /// delay of zero sends it now. Panics if the delay is NaN.
    pub fn signal_after<P: Send + Sync + 'static>(
        &mut self,
        entity: Entity,
        payload: P,
        seconds: f64,
    ) {
        let steps = delay_steps(seconds, self.step_hz());
        if steps == 0 {
            self.signal(entity, payload);
            return;
        }
        let due = self.step() + steps;
        self.timers.add(
            due,
            Box::new(move |world: &mut World| world.signal(entity, payload)),
        );
    }

    /// Delivers the signals due as a step begins.
    pub(crate) fn deliver_due_signals(&mut self) {
        let step = self.step();
        for pending in self.timers.take_due(step) {
            (pending.deliver)(self);
        }
    }
}
