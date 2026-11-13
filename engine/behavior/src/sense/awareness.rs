//! Awareness (M13-Q4 C): a meter per animal that rises with what it senses and decays when it
//! is left alone, thresholds that name it calm, wary or alarmed, and a short memory of where and
//! when each source was last sensed. M11's trees read these through the game's `Context`, as
//! conditions and utility inputs; there is no blackboard.

use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::vec::Vec2;

use super::hearing::Heard;
use super::scent::Smell;
use super::sight::Sighting;

/// An animal kind's awareness settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AwarenessSettings {
    /// At or above this level the animal is wary.
    pub wary: f64,
    /// At or above this level the animal is alarmed.
    pub alarmed: f64,
    /// How far below a state's threshold the level must fall before the animal leaves that
    /// state (alarmed for wary, wary for calm); entering is by the thresholds alone. Not above 0
    /// is no band (`DECISIONS.md`, 2026-11-13, "Track G, M13's choices revisited in its demo,
    /// and three choices built Nov 12", item 2).
    pub hysteresis: f64,
    /// Awareness lost per second once nothing has been sensed for more than `hold_steps`
    /// steps. 0 never decays (Splinter Cell: Blacklist's guards don't lower raised awareness,
    /// \[P5\] in the design document).
    pub decay: f64,
    /// How many steps after the last stimulus the level is held before it decays.
    pub hold_steps: u32,
    /// How many sources are remembered at once.
    pub memory_slots: u32,
    /// A memory more than this many steps old is forgotten.
    pub forget_steps: u32,
}

impl AwarenessSettings {
    /// A tuning default for `hysteresis`. Why this value: `docs/spec/behavior.md`, "Awareness
    /// and memory".
    pub const DEFAULT_HYSTERESIS: f64 = 0.15;
}

/// What the meter's level means.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Alert {
    Calm,
    Wary,
    Alarmed,
}

/// Where and when a source was last sensed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Memory<K> {
    pub source: K,
    /// The last known position.
    pub pos: Vec2,
    /// The step it was last sensed on.
    pub step: u32,
}

impl<K> Memory<K> {
    /// How many steps ago this was, as of `step` (0 if `step` is earlier).
    pub fn age(&self, step: u32) -> u32 {
        step.saturating_sub(self.step)
    }
}

/// One animal's awareness: its meter and its memory, kept in the game's entity. `K` names a
/// source: any copyable, ordered key the game uses.
#[derive(Clone, Debug, PartialEq)]
pub struct Awareness<K> {
    /// 0 to 1.
    level: f64,
    /// The step of the last stimulus, if there has been one.
    sensed: Option<u32>,
    /// The state the last settle found, which the hysteresis band holds on to.
    state: Alert,
    /// The step a settle first found the level alarmed, while it stays alarmed.
    alarmed_since: Option<u32>,
    /// Sorted by source.
    memories: Vec<Memory<K>>,
}

impl<K> Default for Awareness<K> {
    fn default() -> Self {
        Awareness {
            level: 0.0,
            sensed: None,
            state: Alert::Calm,
            alarmed_since: None,
            memories: Vec::new(),
        }
    }
}

impl<K: Copy + Ord> Awareness<K> {
    /// Calm, at 0, with nothing remembered.
    pub fn new() -> Self {
        Self::default()
    }

    /// The meter, 0 to 1: usable as a utility input as it is.
    pub fn level(&self) -> f64 {
        self.level
    }

    /// Calm, wary or alarmed. A level equal to a threshold has reached it. With a `hysteresis`
    /// band, the state the last settle found is kept while the level is no more than the band
    /// below that state's threshold, so a level hovering at a threshold doesn't flicker. Read
    /// between settles, the state rises with the level at once and falls only at a settle.
    pub fn alert(&self, settings: &AwarenessSettings) -> Alert {
        let holds = |threshold: f64, state: Alert| {
            self.level >= threshold
                || (self.state >= state && self.level >= threshold - settings.hysteresis)
        };
        if holds(settings.alarmed, Alert::Alarmed) {
            Alert::Alarmed
        } else if holds(settings.wary, Alert::Wary) {
            Alert::Wary
        } else {
            Alert::Calm
        }
    }

    /// Adds `stimulus` to the meter (which is full at 1) and holds off the decay from `step`.
    /// A stimulus that isn't above 0 does nothing.
    pub fn sense(&mut self, stimulus: f64, step: u32) {
        if stimulus > 0.0 {
            self.level = (self.level + stimulus).min(1.0);
            self.sensed = Some(self.sensed.map_or(step, |s| s.max(step)));
        }
    }

    /// Takes in a sighting of `source` at `pos` that stands for `elapsed` seconds (one step's
    /// `dt`, or [`super::Stagger::elapsed`] for a staggered check): adds the sighting's rate
    /// over that time, and remembers the place.
    pub fn see(
        &mut self,
        source: K,
        pos: Vec2,
        sighting: &Sighting,
        elapsed: f64,
        step: u32,
        settings: &AwarenessSettings,
    ) {
        self.sense(sighting.rate * elapsed, step);
        self.remember(source, pos, step, settings);
    }

    /// Takes in a heard noise: adds its stimulus at once, and remembers where it was made.
    pub fn hear(&mut self, heard: &Heard<K>, step: u32, settings: &AwarenessSettings) {
        self.sense(heard.stimulus, step);
        self.remember(heard.source, heard.pos, step, settings);
    }

    /// Takes in a smell of `source` that stands for `elapsed` seconds, as [`Awareness::see`]
    /// does a sighting: adds the smell's rate over that time, and remembers where the source
    /// is, since a smell tells the animal the source's position as a noise does.
    pub fn smell(
        &mut self,
        source: K,
        smell: &Smell,
        elapsed: f64,
        step: u32,
        settings: &AwarenessSettings,
    ) {
        self.sense(smell.rate * elapsed, step);
        self.remember(source, smell.pos, step, settings);
    }

    /// Notes that `source` was sensed at `pos` on `step`. A source has one memory, updated
    /// unless what it holds is newer. When every slot is taken, the memories kept are the
    /// newest, with the smaller source winning among equals, so the order in which a step's
    /// reports arrive doesn't change which sources are kept.
    pub fn remember(&mut self, source: K, pos: Vec2, step: u32, settings: &AwarenessSettings) {
        let new = Memory { source, pos, step };
        match self.memories.binary_search_by(|m| m.source.cmp(&source)) {
            Ok(i) => {
                if step >= self.memories[i].step {
                    self.memories[i] = new;
                }
            }
            Err(i) => {
                if self.memories.len() < settings.memory_slots as usize {
                    self.memories.insert(i, new);
                    return;
                }
                // The memory to give up: the oldest, and among those the largest source.
                let worst = (0..self.memories.len()).min_by(|&a, &b| {
                    let (a, b) = (&self.memories[a], &self.memories[b]);
                    a.step.cmp(&b.step).then(b.source.cmp(&a.source))
                });
                let Some(w) = worst else {
                    return;
                };
                let old = self.memories[w];
                if step > old.step || (step == old.step && source < old.source) {
                    self.memories.remove(w);
                    let at = self
                        .memories
                        .binary_search_by(|m| m.source.cmp(&source))
                        .unwrap_or_else(|at| at);
                    self.memories.insert(at, new);
                }
            }
        }
    }

    /// Ends a step, after the senses: once more than `hold_steps` steps have passed since the
    /// last stimulus, the level falls by `decay` per second, to 0 at the lowest; and memories
    /// more than `forget_steps` old are dropped. It also notes the state ([`Awareness::alert`],
    /// which the hysteresis band holds) and the step the state became alarmed
    /// ([`Awareness::alarmed_since`]).
    pub fn settle(&mut self, dt: f64, step: u32, settings: &AwarenessSettings) {
        let held = self
            .sensed
            .is_some_and(|s| step.saturating_sub(s) <= settings.hold_steps);
        if !held && settings.decay > 0.0 {
            self.level = (self.level - settings.decay * dt).max(0.0);
        }
        self.state = self.alert(settings);
        if self.state != Alert::Alarmed {
            self.alarmed_since = None;
        } else if self.alarmed_since.is_none() {
            self.alarmed_since = Some(step);
        }
        self.memories
            .retain(|m| m.age(step) <= settings.forget_steps);
    }

    /// The step on which a settle first found this animal alarmed, for as long as it stays
    /// alarmed; `None` when the last settle found it no longer alarmed (below the alarmed
    /// threshold by more than the hysteresis band). It is noted at
    /// the settle, so it is the step on which the state became alarmed as
    /// [`super::AlarmSettings::call`] sees it; a stimulus sensed after a step's settle is noted
    /// on the next step's.
    pub fn alarmed_since(&self) -> Option<u32> {
        self.alarmed_since
    }

    /// What is remembered of `source`.
    pub fn memory(&self, source: K) -> Option<&Memory<K>> {
        self.memories
            .binary_search_by(|m| m.source.cmp(&source))
            .ok()
            .map(|i| &self.memories[i])
    }

    /// Every memory, sorted by source.
    pub fn memories(&self) -> &[Memory<K>] {
        &self.memories
    }

    /// The most recent memory; among memories of the same step, the smallest source's.
    pub fn latest(&self) -> Option<&Memory<K>> {
        // `max_by_key` returns the last of equal elements, so walk from the largest source.
        self.memories.iter().rev().max_by_key(|m| m.step)
    }

    /// How fresh the latest memory is, as a utility input: 1 on the step it was sensed, falling
    /// in a straight line to 0 at `forget_steps` old, and 0 with nothing remembered.
    pub fn freshness(&self, step: u32, settings: &AwarenessSettings) -> f64 {
        let Some(latest) = self.latest() else {
            return 0.0;
        };
        if settings.forget_steps == 0 {
            return if latest.age(step) == 0 { 1.0 } else { 0.0 };
        }
        (1.0 - latest.age(step) as f64 / settings.forget_steps as f64).clamp(0.0, 1.0)
    }
}

impl<K: StateHash> StateHash for Awareness<K> {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.level.hash_state(hasher);
        self.sensed.is_some().hash_state(hasher);
        self.sensed.unwrap_or(0).hash_state(hasher);
        (self.state as u8).hash_state(hasher);
        self.alarmed_since.is_some().hash_state(hasher);
        self.alarmed_since.unwrap_or(0).hash_state(hasher);
        (self.memories.len() as u64).hash_state(hasher);
        for m in &self.memories {
            m.source.hash_state(hasher);
            m.pos.hash_state(hasher);
            m.step.hash_state(hasher);
        }
    }
}
