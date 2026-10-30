//! The system scheduler (`DECISIONS.md`, "Scheduler"): the game's systems in a fixed order,
//! each a plain function over the game's own state struct `S` and the step's read-only input
//! `I`.
//!
//! Each system declares the state it reads and writes, and the event queues it sends and
//! receives, by name. The compiler can't check that a function keeps to its declarations;
//! [`Schedule::build`] checks that the declarations fit together:
//! - a queue is received only after some earlier system has sent it,
//! - every queue sent is received somewhere,
//! - every resource read is written somewhere,
//! - system names are unique.
//!
//! Reading a resource that is written later in the step is allowed: it sees the previous
//! step's value.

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

    /// Event queues this system sends to.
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
    NeverReceived {
        queue: String,
        senders: Vec<String>,
    },
    NeverWritten {
        resource: String,
        readers: Vec<String>,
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
            ScheduleError::NeverReceived { queue, senders } => write!(
                f,
                "queue {queue:?} is sent by {} but no system receives it",
                quoted(senders)
            ),
            ScheduleError::NeverWritten { resource, readers } => write!(
                f,
                "{resource:?} is read by {} but no system writes it",
                quoted(readers)
            ),
        }
    }
}

impl std::error::Error for ScheduleError {}

/// Systems in their run order, with checked declarations.
pub struct Schedule<S, I> {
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
    /// Checks the declarations and returns every problem found, in this order: duplicate
    /// names, receive problems (by system, then queue), unreceived queues, unwritten
    /// resources.
    pub fn build(systems: Vec<System<S, I>>) -> Result<Self, Vec<ScheduleError>> {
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

        let senders = users(&systems, |s| &s.sends);
        let receivers = users(&systems, |s| &s.receives);
        for (i, system) in systems.iter().enumerate() {
            for &queue in &system.receives {
                match senders.iter().find(|(q, _)| *q == queue) {
                    None => errors.push(ScheduleError::NeverSent {
                        system: system.name.into(),
                        queue: queue.into(),
                    }),
                    Some((_, by)) if by[0] >= i => errors.push(ScheduleError::ReceivedBeforeSent {
                        system: system.name.into(),
                        queue: queue.into(),
                        first_sender: name_of(by[0]),
                    }),
                    Some(_) => {}
                }
            }
        }
        for (queue, by) in &senders {
            if !receivers.iter().any(|(q, _)| q == queue) {
                errors.push(ScheduleError::NeverReceived {
                    queue: (*queue).into(),
                    senders: by.iter().map(|&i| name_of(i)).collect(),
                });
            }
        }

        let writers = users(&systems, |s| &s.writes);
        for (resource, by) in users(&systems, |s| &s.reads) {
            if !writers.iter().any(|(w, _)| *w == resource) {
                errors.push(ScheduleError::NeverWritten {
                    resource: resource.into(),
                    readers: by.iter().map(|&i| name_of(i)).collect(),
                });
            }
        }

        if errors.is_empty() {
            Ok(Schedule { systems })
        } else {
            Err(errors)
        }
    }

    /// Runs every system once, in order.
    pub fn run(&self, state: &mut S, input: &I) {
        for system in &self.systems {
            (system.run)(state, input);
        }
    }

    /// System names in run order.
    pub fn names(&self) -> impl Iterator<Item = &'static str> {
        self.systems.iter().map(|s| s.name)
    }

    /// One line per system: its position, name and declarations, for agents and debugging.
    pub fn plan(&self) -> String {
        let mut plan = String::new();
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
