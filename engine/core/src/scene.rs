//! The scene stack (`DECISIONS.md`, "Scene stack"): the game's own scene values (Title, Play,
//! Pause and so on) on a stack, each scene kind with its own [`Schedule`].
//!
//! - **Transitions** (`push`, `pop`, `replace`) apply immediately, so later systems in the
//!   same step see the new stack.
//! - **Below the top:** each scene says whether the scenes under it keep updating
//!   ([`Scene::updates_below`]) and keep drawing ([`Scene::draws_below`]). [`SceneStack::active`]
//!   and [`SceneStack::visible`] list them bottom to top.
//! - **Lifecycle:** `Entered`, `Covered` and `Uncovered` go to the scene's own inbox and are
//!   delivered ([`SceneStack::current_events`]) when its schedule next runs, then cleared.
//!   A scene that leaves goes to the exited outbox, which the game or host drains.
//! - **[`Director::run`]** runs the active scenes' schedules bottom to top, each at most once
//!   per step, recomputing the active set after each, so a scene pushed or uncovered mid-step
//!   runs in the same step.

use crate::events::Outbox;
use crate::schedule::Schedule;
use crate::state_hash::{StateHash, StateHasher};
use std::fmt;

/// A game's scene type, usually an enum.
pub trait Scene: Clone {
    /// Every scene kind's name; the director needs one schedule for each.
    const NAMES: &'static [&'static str];

    /// This scene's kind, one of `NAMES`.
    fn name(&self) -> &'static str;

    /// Whether the scenes under this one keep updating. Default: no.
    fn updates_below(&self) -> bool {
        false
    }

    /// Whether the scenes under this one keep drawing. Default: no.
    fn draws_below(&self) -> bool {
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneEvent {
    /// Pushed onto the stack (or replaced in).
    Entered,
    /// Another scene was pushed on top of it.
    Covered,
    /// The scene on top of it was popped.
    Uncovered,
}

impl StateHash for SceneEvent {
    fn hash_state(&self, hasher: &mut StateHasher) {
        (*self as u8).hash_state(hasher);
    }
}

#[derive(Clone, Debug)]
struct Entry<Sc> {
    scene: Sc,
    /// Tells entries apart within a step, even for equal scene values.
    id: u64,
    inbox: Vec<SceneEvent>,
}

/// The stack of scenes, kept in the game's state so systems can change it.
#[derive(Clone, Debug)]
pub struct SceneStack<Sc> {
    entries: Vec<Entry<Sc>>,
    next_id: u64,
    exited: Outbox<Sc>,
    current: Option<Sc>,
    current_events: Vec<SceneEvent>,
}

impl<Sc> Default for SceneStack<Sc> {
    fn default() -> Self {
        SceneStack {
            entries: Vec::new(),
            next_id: 0,
            exited: Outbox::default(),
            current: None,
            current_events: Vec::new(),
        }
    }
}

impl<Sc: Scene> SceneStack<Sc> {
    pub fn new() -> Self {
        Self::default()
    }

    fn enter(&mut self, scene: Sc) {
        self.entries.push(Entry {
            scene,
            id: self.next_id,
            inbox: vec![SceneEvent::Entered],
        });
        self.next_id += 1;
    }

    /// Puts `scene` on top; the old top is covered.
    pub fn push(&mut self, scene: Sc) {
        if let Some(top) = self.entries.last_mut() {
            top.inbox.push(SceneEvent::Covered);
        }
        self.enter(scene);
    }

    /// Removes the top scene, which goes to the exited outbox; the new top is uncovered.
    pub fn pop(&mut self) -> Option<Sc> {
        let entry = self.entries.pop()?;
        if let Some(top) = self.entries.last_mut() {
            top.inbox.push(SceneEvent::Uncovered);
        }
        self.exited.send(entry.scene.clone());
        Some(entry.scene)
    }

    /// Swaps the top scene for `scene` (pushes onto an empty stack). The scene below stays
    /// covered and is told nothing.
    pub fn replace(&mut self, scene: Sc) {
        if let Some(entry) = self.entries.pop() {
            self.exited.send(entry.scene);
        }
        self.enter(scene);
    }

    pub fn top(&self) -> Option<&Sc> {
        self.entries.last().map(|e| &e.scene)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Every scene, bottom to top.
    pub fn scenes(&self) -> impl Iterator<Item = &Sc> {
        self.entries.iter().map(|e| &e.scene)
    }

    /// The undelivered lifecycle events of the scene at `position` (0 is the bottom).
    pub fn inbox(&self, position: usize) -> &[SceneEvent] {
        &self.entries[position].inbox
    }

    /// The position of the lowest scene that updates or draws, by `lets_below`.
    fn lowest(&self, lets_below: impl Fn(&Sc) -> bool) -> usize {
        let mut i = self.entries.len();
        while i > 0 {
            i -= 1;
            if !lets_below(&self.entries[i].scene) {
                return i;
            }
        }
        0
    }

    /// The scenes that update this step, bottom to top.
    pub fn active(&self) -> Vec<Sc> {
        let from = self.lowest(Sc::updates_below);
        self.entries[from..]
            .iter()
            .map(|e| e.scene.clone())
            .collect()
    }

    /// The scenes that draw, bottom to top.
    pub fn visible(&self) -> Vec<Sc> {
        let from = self.lowest(Sc::draws_below);
        self.entries[from..]
            .iter()
            .map(|e| e.scene.clone())
            .collect()
    }

    /// The scene whose schedule is running, if any.
    pub fn current(&self) -> Option<&Sc> {
        self.current.as_ref()
    }

    /// The running scene's lifecycle events, delivered for this run only.
    pub fn current_events(&self) -> &[SceneEvent] {
        &self.current_events
    }

    /// Scenes that have left the stack since the last drain, oldest first (at most 64 kept).
    pub fn drain_exited(&mut self) -> Vec<Sc> {
        self.exited.drain()
    }

    /// The lowest active entry not yet run this step: its id, scene and taken inbox.
    fn next_to_run(&mut self, ran: &[u64]) -> Option<(u64, Sc, Vec<SceneEvent>)> {
        let from = self.lowest(Sc::updates_below);
        let entry = self.entries[from..]
            .iter_mut()
            .find(|e| !ran.contains(&e.id))?;
        Some((
            entry.id,
            entry.scene.clone(),
            std::mem::take(&mut entry.inbox),
        ))
    }
}

/// Each scene's value and undelivered events, bottom to top. Entry ids, the exited outbox
/// (outside the simulation) and the between-runs current scene are left out.
impl<Sc: StateHash> StateHash for SceneStack<Sc> {
    fn hash_state(&self, hasher: &mut StateHasher) {
        (self.entries.len() as u64).hash_state(hasher);
        for entry in &self.entries {
            entry.scene.hash_state(hasher);
            entry.inbox.hash_state(hasher);
        }
    }
}

/// A problem with a director's scene schedules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DirectorError {
    DuplicateScene {
        name: String,
    },
    /// A schedule for a name not in `Scene::NAMES`.
    UnknownScene {
        name: String,
    },
    /// A name in `Scene::NAMES` without a schedule.
    MissingScene {
        name: String,
    },
}

impl fmt::Display for DirectorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DirectorError::DuplicateScene { name } => {
                write!(f, "scene {name:?} has more than one schedule")
            }
            DirectorError::UnknownScene { name } => {
                write!(
                    f,
                    "scene {name:?} has a schedule but is not in Scene::NAMES"
                )
            }
            DirectorError::MissingScene { name } => write!(f, "scene {name:?} has no schedule"),
        }
    }
}

impl std::error::Error for DirectorError {}

/// The most scene schedules one step runs; past it, a chain of pushes is runaway.
const MAX_RUNS_PER_STEP: usize = 64;

/// Collects one schedule per scene kind; [`DirectorBuilder::build`] checks them.
pub struct DirectorBuilder<S, I, Sc> {
    access: fn(&mut S) -> &mut SceneStack<Sc>,
    schedules: Vec<(&'static str, Schedule<S, I>)>,
}

impl<S, I, Sc: Scene> DirectorBuilder<S, I, Sc> {
    pub fn scene(mut self, name: &'static str, schedule: Schedule<S, I>) -> Self {
        self.schedules.push((name, schedule));
        self
    }

    /// Checks that each name in `Scene::NAMES` has exactly one schedule. Errors come in this
    /// order: duplicates and unknown names (in the order given), then missing names (in
    /// `NAMES` order).
    pub fn build(self) -> Result<Director<S, I, Sc>, Vec<DirectorError>> {
        let mut errors = Vec::new();
        for (j, (name, _)) in self.schedules.iter().enumerate() {
            if self.schedules[..j].iter().any(|(n, _)| n == name) {
                errors.push(DirectorError::DuplicateScene {
                    name: (*name).into(),
                });
            } else if !Sc::NAMES.contains(name) {
                errors.push(DirectorError::UnknownScene {
                    name: (*name).into(),
                });
            }
        }
        for name in Sc::NAMES {
            if !self.schedules.iter().any(|(n, _)| n == name) {
                errors.push(DirectorError::MissingScene {
                    name: (*name).into(),
                });
            }
        }
        if errors.is_empty() {
            Ok(Director {
                access: self.access,
                schedules: self.schedules,
            })
        } else {
            Err(errors)
        }
    }
}

/// Runs the active scenes' schedules each step.
pub struct Director<S, I, Sc> {
    access: fn(&mut S) -> &mut SceneStack<Sc>,
    schedules: Vec<(&'static str, Schedule<S, I>)>,
}

impl<S, I, Sc: Scene> Director<S, I, Sc> {
    /// `access` finds the scene stack in the game's state.
    pub fn builder(access: fn(&mut S) -> &mut SceneStack<Sc>) -> DirectorBuilder<S, I, Sc> {
        DirectorBuilder {
            access,
            schedules: Vec::new(),
        }
    }

    /// One step: runs the lowest active scene not yet run, with its inbox delivered, then
    /// looks again, until every active scene has run once. Panics after 64 scene runs in one
    /// step, which only a runaway chain of pushes reaches.
    pub fn run(&self, state: &mut S, input: &I) {
        let mut ran = Vec::new();
        while let Some((id, scene, events)) = (self.access)(state).next_to_run(&ran) {
            assert!(
                ran.len() < MAX_RUNS_PER_STEP,
                "more than {MAX_RUNS_PER_STEP} scene runs in one step: a runaway chain of pushes"
            );
            ran.push(id);
            let name = scene.name();
            let schedule = self
                .schedules
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, s)| s)
                .unwrap_or_else(|| panic!("scene {name:?} is not in Scene::NAMES"));
            let stack = (self.access)(state);
            stack.current = Some(scene);
            stack.current_events = events;
            schedule.run(state, input);
            let stack = (self.access)(state);
            stack.current = None;
            stack.current_events.clear();
        }
    }
}

impl<S, I, Sc> Director<S, I, Sc> {
    /// Each scene's name and its schedule's plan, in the order given, for agents and debugging.
    pub fn plan(&self) -> String {
        self.schedules
            .iter()
            .map(|(name, schedule)| {
                format!(
                    "{name}:
{}",
                    schedule.plan()
                )
            })
            .collect()
    }
}

impl<S, I, Sc> fmt::Debug for Director<S, I, Sc> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<&str> = self.schedules.iter().map(|(n, _)| *n).collect();
        write!(f, "Director {{ scenes: {names:?} }}")
    }
}
