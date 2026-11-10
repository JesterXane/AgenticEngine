//! The rewind ring, for dev builds (`DECISIONS.md`, "ECS rewind, step 9"), behind the `rewind`
//! feature.
//!
//! It takes a snapshot every `every` fixed steps and keeps the last `seconds` of them. When it's full,
//! the oldest is folded into the next, which becomes a base, so every snapshot it holds restores.
//! Viewing a snapshot keeps them all; resuming play from one drops those after it, like an editor's
//! undo.

use crate::save::LoadError;
use crate::snapshot::{Snapshot, SnapshotConfig, Snapshots};
use crate::world::World;

/// How often the ring takes a snapshot, how much history it keeps, and how often a base is taken.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RewindConfig {
    /// A snapshot every this many fixed steps.
    pub every: u32,
    /// How many seconds of history it keeps.
    pub seconds: f64,
    /// A base every this many snapshots, as [`SnapshotConfig::base_every`].
    pub base_every: u32,
}

impl Default for RewindConfig {
    /// Every step, for the last 5 seconds, a base every 60 snapshots.
    fn default() -> RewindConfig {
        RewindConfig {
            every: 1,
            seconds: 5.0,
            base_every: SnapshotConfig::default().base_every,
        }
    }
}

/// The last few seconds of one world's snapshots.
#[derive(Clone, Debug)]
pub struct Rewind {
    every: u32,
    capacity: usize,
    snapshots: Snapshots,
}

impl Rewind {
    /// A ring for a world stepping `step_hz` times a second.
    pub fn new(config: RewindConfig, step_hz: u32) -> Rewind {
        assert!(config.every > 0, "a snapshot every 0 steps can't be");
        assert!(
            config.seconds > 0.0 && config.seconds.is_finite(),
            "rewind keeps a positive, finite number of seconds"
        );
        let steps = crate::signal::delay_steps(config.seconds, step_hz);
        let capacity = usize::try_from(steps.div_ceil(u64::from(config.every)))
            .expect("the ring fits in memory")
            .max(1);
        Rewind {
            every: config.every,
            capacity,
            snapshots: Snapshots::new(SnapshotConfig {
                base_every: config.base_every,
            }),
        }
    }

    /// How many snapshots it keeps at most.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// How many it holds.
    pub fn len(&self) -> usize {
        self.snapshots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.snapshots.is_empty()
    }

    /// One by its place, the oldest at 0.
    pub fn get(&self, index: usize) -> Option<&Snapshot> {
        self.snapshots.get(index)
    }

    /// The world's step when the snapshot at this place was taken.
    pub fn step_at(&self, index: usize) -> Option<u64> {
        self.get(index).map(Snapshot::step)
    }

    /// Takes a snapshot if the world's step is one to take and isn't held yet, dropping the oldest
    /// if the ring is full. Called once a fixed step, before or after it runs. Whether it took one.
    pub fn record(&mut self, world: &World) -> bool {
        let step = world.step();
        if !step.is_multiple_of(u64::from(self.every)) {
            return false;
        }
        if let Some(last) = self.snapshots.len().checked_sub(1)
            && self.step_at(last) == Some(step)
        {
            return false;
        }
        if self.snapshots.len() == self.capacity {
            self.snapshots.drop_oldest();
        }
        self.snapshots.take(world);
        true
    }

    /// Builds the world as it was at a snapshot in `world`, which must have no entities and must
    /// register the same types. Every snapshot is kept, to scrub on.
    pub fn view(&self, index: usize, world: &mut World) -> Result<(), LoadError> {
        self.snapshots.restore(index, world)
    }

    /// What changed from the snapshot at `from` to the one at `to`, as [`Snapshots::diff`]'s JSON.
    pub fn diff(&self, from: usize, to: usize, registry: &World) -> Result<String, LoadError> {
        self.snapshots.diff(from, to, registry)
    }

    /// Builds the world as it was at a snapshot, to play on from: every snapshot after it is dropped,
    /// and the ring goes on recording from `world`, which the caller plays on.
    pub fn resume(&mut self, index: usize, world: &mut World) -> Result<(), LoadError> {
        self.snapshots.restore(index, world)?;
        self.snapshots.truncate_after(index);
        Ok(())
    }
}
