//! Double buffering (M13-Q11 A): every animal reads what the others showed and sounded on the
//! step before, and writes this step's. So the order animals are updated in can't change the
//! result, and an alarm crosses a flock one hop a step instead of all at once.
//!
//! Two buffers do it: [`NoiseQueue`] for sounds and [`Snapshot`] for whatever each animal
//! shows the others (its place, velocity, whether it is alarmed). The game flips both once at
//! the end of a step.

use engine_core::state_hash::{StateHash, StateHasher};

use super::hearing::Noise;

/// The noises of two steps: those being made, and those made on the step before, which are
/// the ones heard.
#[derive(Clone, Debug, PartialEq)]
pub struct NoiseQueue<K> {
    heard: Vec<Noise<K>>,
    made: Vec<Noise<K>>,
}

impl<K> Default for NoiseQueue<K> {
    fn default() -> Self {
        NoiseQueue {
            heard: Vec::new(),
            made: Vec::new(),
        }
    }
}

impl<K: Copy + Ord> NoiseQueue<K> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Makes a noise. It is heard on the next step, after [`NoiseQueue::flip`].
    pub fn send(&mut self, noise: Noise<K>) {
        self.made.push(noise);
    }

    /// The noises to hear this step: those made on the step before, ordered by source, each
    /// source's own in the order it sent them.
    pub fn iter(&self) -> core::slice::Iter<'_, Noise<K>> {
        self.heard.iter()
    }

    /// How many noises there are to hear this step.
    pub fn len(&self) -> usize {
        self.heard.len()
    }

    pub fn is_empty(&self) -> bool {
        self.heard.is_empty()
    }

    /// How many noises have been made this step, waiting for the flip.
    pub fn pending(&self) -> usize {
        self.made.len()
    }

    /// Ends the step: the noises made become the noises to hear, and those heard are dropped.
    /// They are put in order of source (a stable sort), so the order the sources were updated
    /// in leaves no trace.
    pub fn flip(&mut self) {
        core::mem::swap(&mut self.heard, &mut self.made);
        self.made.clear();
        self.heard.sort_by_key(|noise| noise.source);
    }
}

impl<K: StateHash> StateHash for NoiseQueue<K> {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.heard.hash_state(hasher);
        self.made.hash_state(hasher);
    }
}

/// What each animal showed the others at the end of the last step, by key, while this step's
/// is being recorded. `T` is whatever the game shares: a flocking
/// [`Boid`](crate::steer::Boid), an alarmed flag, a size.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot<K, T> {
    /// Sorted by key.
    shown: Vec<(K, T)>,
    next: Vec<(K, T)>,
}

impl<K, T> Default for Snapshot<K, T> {
    fn default() -> Self {
        Snapshot {
            shown: Vec::new(),
            next: Vec::new(),
        }
    }
}

impl<K: Copy + Ord, T> Snapshot<K, T> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records what `key` shows as of this step, for the others to read on the next. Each key
    /// records once a step.
    pub fn record(&mut self, key: K, value: T) {
        self.next.push((key, value));
    }

    /// What `key` showed at the end of the last step, if it recorded then.
    pub fn get(&self, key: K) -> Option<&T> {
        self.shown
            .binary_search_by(|(k, _)| k.cmp(&key))
            .ok()
            .map(|i| &self.shown[i].1)
    }

    /// Everything shown at the end of the last step, in key order.
    pub fn iter(&self) -> impl Iterator<Item = (K, &T)> {
        self.shown.iter().map(|(k, t)| (*k, t))
    }

    /// How many animals showed something at the end of the last step.
    pub fn len(&self) -> usize {
        self.shown.len()
    }

    pub fn is_empty(&self) -> bool {
        self.shown.is_empty()
    }

    /// Ends the step: what was recorded becomes what is shown, in key order, and what was
    /// shown is dropped. An animal that didn't record this step is no longer shown.
    pub fn flip(&mut self) {
        core::mem::swap(&mut self.shown, &mut self.next);
        self.next.clear();
        self.shown.sort_by_key(|(key, _)| *key);
        debug_assert!(
            self.shown.windows(2).all(|pair| pair[0].0 < pair[1].0),
            "a key recorded twice in one step"
        );
    }
}

impl<K: StateHash, T: StateHash> StateHash for Snapshot<K, T> {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.shown.hash_state(hasher);
        self.next.hash_state(hasher);
    }
}
