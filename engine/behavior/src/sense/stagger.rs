//! Staggered checks (M13-Q12 B): a sense that is checked every N steps, with each entity's turn
//! set by a hash, so the cost of a step is spread instead of landing on one step in N.

use engine_core::hash::hash1;

/// How often one sense is checked. A setting per sense, passed in by the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stagger {
    /// The sense is checked once every `every` steps; 0 and 1 both mean every step.
    pub every: u32,
    /// Chooses which step of the `every` each entity gets.
    pub seed: u64,
}

impl Stagger {
    /// Whether `entity` checks this sense on `step`: when `step mod every` equals
    /// `hash1(entity, seed) mod every`. So an entity is due exactly once in any `every` steps
    /// in a row, always on the same ones, and entities are spread over the steps by the hash.
    pub fn due(&self, entity: u32, step: u32) -> bool {
        if self.every <= 1 {
            return true;
        }
        let phase = hash1(entity as u64, self.seed) % self.every as u64;
        (step % self.every) as u64 == phase
    }

    /// The time one check stands for: `every` steps of `dt`. A sense that gives a rate per
    /// second (sight) is applied over this time, so staggering delays a reaction by up to
    /// `every` steps without changing how fast awareness builds.
    pub fn elapsed(&self, dt: f64) -> f64 {
        dt * self.every.max(1) as f64
    }
}
