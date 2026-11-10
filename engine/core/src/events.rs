//! Event queues (`DECISIONS.md`, "Event queues").
//!
//! - [`Events`]: a queue inside the simulation. Systems send during a step, and later systems
//!   in the same step read every event in send order (reading doesn't consume). The game clears
//!   a queue once a step (an ECS game in a system of its own), so nothing carries over.
//! - [`Outbox`]: events leaving the simulation, such as sounds, which the host drains after
//!   each frame (Meat Grinder's `drainSounds`). It keeps only the latest `cap` events, so it
//!   can't grow while nothing drains it.

use crate::state_hash::{StateHash, StateHasher};
use std::collections::VecDeque;

#[derive(Clone, Debug, PartialEq)]
pub struct Events<T> {
    events: Vec<T>,
}

impl<T> Default for Events<T> {
    fn default() -> Self {
        Events { events: Vec::new() }
    }
}

impl<T> Events<T> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn send(&mut self, event: T) {
        self.events.push(event);
    }

    /// Every event sent so far this step, in send order.
    pub fn iter(&self) -> std::slice::Iter<'_, T> {
        self.events.iter()
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub fn clear(&mut self) {
        self.events.clear();
    }
}

impl<T: StateHash> StateHash for Events<T> {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.events.hash_state(hasher);
    }
}

/// Meat Grinder's sound queue size (`config.js`, `audio.queue`).
const DEFAULT_CAP: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub struct Outbox<T> {
    events: VecDeque<T>,
    cap: usize,
}

impl<T> Default for Outbox<T> {
    /// An outbox keeping the latest 64 events, Meat Grinder's sound queue size.
    fn default() -> Self {
        Self::new(DEFAULT_CAP)
    }
}

impl<T> Outbox<T> {
    /// An outbox keeping the latest `cap` events (at least 1).
    pub fn new(cap: usize) -> Self {
        assert!(cap >= 1, "an outbox's cap must be at least 1");
        Outbox {
            events: VecDeque::with_capacity(cap),
            cap,
        }
    }

    /// Adds an event, dropping the oldest when full.
    pub fn send(&mut self, event: T) {
        if self.events.len() == self.cap {
            self.events.pop_front();
        }
        self.events.push_back(event);
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Takes every waiting event, oldest first.
    pub fn drain(&mut self) -> Vec<T> {
        self.events.drain(..).collect()
    }
}
