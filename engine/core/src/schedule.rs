//! The system scheduler (`DECISIONS.md`, "Scheduler" and "Event queues"): the game's systems
//! in a fixed order, each a plain function over the game's own state struct `S` and the
//! step's read-only input `I`.
//!
//! Each system declares the state it reads and writes, and the event queues it sends and
//! receives, by name. The game registers its queues ([`ScheduleBuilder::queue`]), its outboxes
//! ([`ScheduleBuilder::outbox`]), and the resources set outside systems
//! ([`ScheduleBuilder::given`]). The compiler can't check that a function keeps to its
//! declarations; [`ScheduleBuilder::build`] checks that they fit together:
//! - system names and queue names are unique,
//! - every queue a system names is registered,
//! - a queue is received only after some earlier system has sent it, and outboxes are not
//!   received by systems at all (the host drains them),
//! - every queue sent is received somewhere,
//! - every resource read is written by a system or given, and given ones are never written.
//!
//! Reading a resource that is written later in the step is allowed: it sees the previous
//! step's value. [`Schedule::run`] clears the registered queues when the step ends.

use crate::events::Events;
use std::fmt;

/// A system: one function run once per step.
pub type SystemFn<S, I> = fn(&mut S, &I);

/// A system with its declarations, built with `System::new(name, f).reads(..).writes(..)`.
pub struct System<S, I> {
    name: &'static str,
    run: SystemFn<S, I>,
    reads: Vec<&'static str>,
    writes: Vec<&'static str>,
    sends: Vec<&'static str>,
    receives: Vec<&'static str>,
}

impl<S, I> System<S, I> {
    pub fn new(name: &'static str, run: SystemFn<S, I>) -> Self {
        System {
            name,
            run,
            reads: Vec::new(),
            writes: Vec::new(),
            sends: Vec::new(),
            receives: Vec::new(),
        }
    }

    /// State this system reads.
    pub fn reads(mut self, names: &[&'static str]) -> Self {
        self.reads.extend_from_slice(names);
        self
    }

    /// State this system writes.
    pub fn writes(mut self, names: &[&'static str]) -> Self {
        self.writes.extend_from_slice(names);
        self
    }

    /// Event queues and outboxes this system sends to.
    pub fn sends(mut self, queues: &[&'static str]) -> Self {
        self.sends.extend_from_slice(queues);
        self
    }

    /// Event queues this system receives from.
    pub fn receives(mut self, queues: &[&'static str]) -> Self {
        self.receives.extend_from_slice(queues);
        self
    }
}

/// A problem with a schedule's declarations. Positions count from 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScheduleError {
    DuplicateName {
        name: String,
        positions: (usize, usize),
    },
    /// The name was registered more than once (as a queue or an outbox); the first counts.
    DuplicateQueue {
        queue: String,
    },
    UnregisteredQueue {
        system: String,
        queue: String,
    },
    /// `system` receives `queue`, but its first sender runs at the same position or later.
    ReceivedBeforeSent {
        system: String,
        queue: String,
        first_sender: String,
    },
    NeverSent {
        system: String,
        queue: String,
    },
    ReceivesOutbox {
        system: String,
        queue: String,
    },
    NeverReceived {
        queue: String,
        senders: Vec<String>,
    },
    NeverWritten {
        resource: String,
        readers: Vec<String>,
    },
    WritesGiven {
        system: String,
        resource: String,
    },
}

fn quoted(names: &[String]) -> String {
    names
        .iter()
        .map(|n| format!("{n:?}"))
        .collect::<Vec<_>>()
        .join(", ")
}

impl fmt::Display for ScheduleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ScheduleError::DuplicateName { name, positions } => write!(
                f,
                "systems {} and {} are both named {name:?}",
                positions.0 + 1,
                positions.1 + 1
            ),
            ScheduleError::DuplicateQueue { queue } => {
                write!(f, "queue {queue:?} is registered more than once")
            }
            ScheduleError::UnregisteredQueue { system, queue } => write!(
                f,
                "system {system:?} names queue {queue:?}, which is not registered"
            ),
            ScheduleError::ReceivedBeforeSent {
                system,
                queue,
                first_sender,
            } => write!(
                f,
                "system {system:?} receives queue {queue:?} before its first sender \
                 {first_sender:?} has run"
            ),
            ScheduleError::NeverSent { system, queue } => {
                write!(
                    f,
                    "system {system:?} receives queue {queue:?}, which no system sends"
                )
            }
            ScheduleError::ReceivesOutbox { system, queue } => write!(
                f,
                "system {system:?} receives outbox {queue:?}; outboxes are drained by the host"
            ),
            ScheduleError::NeverReceived { queue, senders } => write!(
                f,
                "queue {queue:?} is sent by {} but no system receives it",
                quoted(senders)
            ),
            ScheduleError::NeverWritten { resource, readers } => write!(
                f,
                "{resource:?} is read by {} but no system writes it and it is not given",
                quoted(readers)
            ),
            ScheduleError::WritesGiven { system, resource } => write!(
                f,
                "system {system:?} writes {resource:?}, which is given (set outside systems)"
            ),
        }
    }
}

impl std::error::Error for ScheduleError {}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Queue,
    Outbox,
}

type Clear<S> = Box<dyn Fn(&mut S)>;

/// Collects registrations and systems; [`ScheduleBuilder::build`] checks them.
pub struct ScheduleBuilder<S, I> {
    queues: Vec<(&'static str, Kind)>,
    clears: Vec<Clear<S>>,
    given: Vec<&'static str>,
    systems: Vec<System<S, I>>,
}

impl<S: 'static, I> ScheduleBuilder<S, I> {
    /// Registers an in-simulation queue; `access` finds it in the state, so `run` can clear it
    /// when each step ends.
    pub fn queue<T: 'static>(
        mut self,
        name: &'static str,
        access: fn(&mut S) -> &mut Events<T>,
    ) -> Self {
        self.queues.push((name, Kind::Queue));
        self.clears
            .push(Box::new(move |state| access(state).clear()));
        self
    }
}

impl<S, I> ScheduleBuilder<S, I> {
    /// Registers an outbox: sent by systems, drained by the host, never cleared by `run`.
    pub fn outbox(mut self, name: &'static str) -> Self {
        self.queues.push((name, Kind::Outbox));
        self
    }

    /// Resources set outside systems, such as settings: readable, never written by systems.
    pub fn given(mut self, names: &[&'static str]) -> Self {
        self.given.extend_from_slice(names);
        self
    }

    pub fn system(mut self, system: System<S, I>) -> Self {
        self.systems.push(system);
        self
    }

    pub fn systems(mut self, systems: Vec<System<S, I>>) -> Self {
        self.systems.extend(systems);
        self
    }

    fn kind(&self, queue: &str) -> Option<Kind> {
        self.queues
            .iter()
            .find(|(name, _)| *name == queue)
            .map(|&(_, kind)| kind)
    }

    /// Checks everything and returns every problem found, in this order: duplicate system
    /// names, duplicate queues, unregistered queue names (by system: sends, then receives),
    /// receive problems (by system, then queue), unreceived queues, unwritten resources,
    /// written given resources.
    pub fn build(self) -> Result<Schedule<S, I>, Vec<ScheduleError>> {
        let systems = &self.systems;
        let mut errors = Vec::new();
        let name_of = |i: usize| systems[i].name.to_string();

        for (j, system) in systems.iter().enumerate() {
            if let Some(i) = systems[..j].iter().position(|s| s.name == system.name) {
                errors.push(ScheduleError::DuplicateName {
                    name: system.name.into(),
                    positions: (i, j),
                });
            }
        }
        for (j, (queue, _)) in self.queues.iter().enumerate() {
            if self.queues[..j].iter().any(|(q, _)| q == queue) {
                errors.push(ScheduleError::DuplicateQueue {
                    queue: (*queue).into(),
                });
            }
        }
        for system in systems {
            for &queue in system.sends.iter().chain(&system.receives) {
                if self.kind(queue).is_none() {
                    errors.push(ScheduleError::UnregisteredQueue {
                        system: system.name.into(),
                        queue: queue.into(),
                    });
                }
            }
        }

        let senders = users(systems, |s| &s.sends);
        let receivers = users(systems, |s| &s.receives);
        for (i, system) in systems.iter().enumerate() {
            for &queue in &system.receives {
                match self.kind(queue) {
                    None => {}
                    Some(Kind::Outbox) => errors.push(ScheduleError::ReceivesOutbox {
                        system: system.name.into(),
                        queue: queue.into(),
                    }),
                    Some(Kind::Queue) => match senders.iter().find(|(q, _)| *q == queue) {
                        None => errors.push(ScheduleError::NeverSent {
                            system: system.name.into(),
                            queue: queue.into(),
                        }),
                        Some((_, by)) if by[0] >= i => {
                            errors.push(ScheduleError::ReceivedBeforeSent {
                                system: system.name.into(),
                                queue: queue.into(),
                                first_sender: name_of(by[0]),
                            })
                        }
                        Some(_) => {}
                    },
                }
            }
        }
        for (queue, by) in &senders {
            let unreceived = !receivers.iter().any(|(q, _)| q == queue);
            if self.kind(queue) == Some(Kind::Queue) && unreceived {
                errors.push(ScheduleError::NeverReceived {
                    queue: (*queue).into(),
                    senders: by.iter().map(|&i| name_of(i)).collect(),
                });
            }
        }

        let writers = users(systems, |s| &s.writes);
        for (resource, by) in users(systems, |s| &s.reads) {
            let written = writers.iter().any(|(w, _)| *w == resource);
            if !written && !self.given.contains(&resource) {
                errors.push(ScheduleError::NeverWritten {
                    resource: resource.into(),
                    readers: by.iter().map(|&i| name_of(i)).collect(),
                });
            }
        }
        for system in systems {
            for &resource in &system.writes {
                if self.given.contains(&resource) {
                    errors.push(ScheduleError::WritesGiven {
                        system: system.name.into(),
                        resource: resource.into(),
                    });
                }
            }
        }

        if errors.is_empty() {
            Ok(Schedule {
                queues: self.queues,
                clears: self.clears,
                given: self.given,
                systems: self.systems,
            })
        } else {
            Err(errors)
        }
    }
}

/// Systems in their run order, with checked declarations.
pub struct Schedule<S, I> {
    queues: Vec<(&'static str, Kind)>,
    clears: Vec<Clear<S>>,
    given: Vec<&'static str>,
    systems: Vec<System<S, I>>,
}

/// Each distinct name with the systems that list it, in order of first appearance.
fn users<'a, S, I>(
    systems: &'a [System<S, I>],
    list: impl Fn(&'a System<S, I>) -> &'a [&'static str],
) -> Vec<(&'static str, Vec<usize>)> {
    let mut out: Vec<(&'static str, Vec<usize>)> = Vec::new();
    for (i, system) in systems.iter().enumerate() {
        for &name in list(system) {
            match out.iter_mut().find(|(n, _)| *n == name) {
                Some((_, positions)) => {
                    if positions.last() != Some(&i) {
                        positions.push(i);
                    }
                }
                None => out.push((name, vec![i])),
            }
        }
    }
    out
}

impl<S, I> Schedule<S, I> {
    pub fn builder() -> ScheduleBuilder<S, I> {
        ScheduleBuilder {
            queues: Vec::new(),
            clears: Vec::new(),
            given: Vec::new(),
            systems: Vec::new(),
        }
    }

    /// A schedule with no queues, outboxes or given resources.
    pub fn build(systems: Vec<System<S, I>>) -> Result<Self, Vec<ScheduleError>> {
        Self::builder().systems(systems).build()
    }

    /// Runs every system once, in order, then clears the registered queues.
    pub fn run(&self, state: &mut S, input: &I) {
        for system in &self.systems {
            (system.run)(state, input);
        }
        for clear in &self.clears {
            clear(state);
        }
    }

    /// System names in run order.
    pub fn names(&self) -> impl Iterator<Item = &'static str> {
        self.systems.iter().map(|s| s.name)
    }

    /// The registrations, then one line per system with its declarations, for agents and
    /// debugging.
    pub fn plan(&self) -> String {
        let mut plan = String::new();
        let names_of = |kind| -> Vec<&str> {
            self.queues
                .iter()
                .filter(|(_, k)| *k == kind)
                .map(|(n, _)| *n)
                .collect()
        };
        for (label, names) in [
            ("queues", names_of(Kind::Queue)),
            ("outboxes", names_of(Kind::Outbox)),
            ("given", self.given.clone()),
        ] {
            if !names.is_empty() {
                plan.push_str(&format!("{label}: {}\n", names.join(", ")));
            }
        }
        for (i, system) in self.systems.iter().enumerate() {
            let parts: Vec<String> = [
                ("reads", &system.reads),
                ("writes", &system.writes),
                ("sends", &system.sends),
                ("receives", &system.receives),
            ]
            .into_iter()
            .filter(|(_, names)| !names.is_empty())
            .map(|(verb, names)| format!("{verb} {}", names.join(", ")))
            .collect();
            plan.push_str(&format!("{}. {}", i + 1, system.name));
            if !parts.is_empty() {
                plan.push_str(": ");
                plan.push_str(&parts.join("; "));
            }
            plan.push('\n');
        }
        plan
    }
}

impl<S, I> fmt::Debug for Schedule<S, I> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Schedule {{\n{}}}", self.plan())
    }
}
