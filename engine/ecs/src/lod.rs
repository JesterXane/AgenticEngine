//! LOD bands (`docs/design/ecs.md`, G9; `DECISIONS.md`, "ECS LOD bands"): every entity with a band sits
//! in a chunk of that band, and a system can declare a rate per band, so whole chunks that aren't due are
//! skipped.
//!
//! A band is a const-shared value, so a band change is the move to a sibling chunk the plan describes.
//! [`update_bands`] is the plan's shared LOD system. It's a plain system a game can replace.

use crate::bundle::ConstShared;
use crate::commands::Commands;
use crate::component::{Component, SharedComponent};
use crate::entity::Entity;
use crate::query::Query;
use crate::schedule::Res;
use engine_core::state_hash::{StateHash, StateHasher};

/// How often a row is worth updating, nearest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Band {
    High,
    Medium,
    Low,
    /// Never ticks in a system with rates. A system with none still reaches it.
    Off,
}

impl SharedComponent for Band {}

impl StateHash for Band {
    fn hash_state(&self, hasher: &mut StateHasher) {
        (*self as u8).hash_state(hasher);
    }
}

impl Band {
    const ALL: [Band; 4] = [Band::High, Band::Medium, Band::Low, Band::Off];
}

/// How often a system runs on each band's chunks, in Hz. Off never does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rates {
    pub high: u32,
    pub medium: u32,
    pub low: u32,
}

impl Rates {
    /// A build turns these into whole numbers of steps, and refuses one that doesn't divide the world's
    /// step rate evenly. Zero means never.
    pub fn hz(high: u32, medium: u32, low: u32) -> Rates {
        Rates { high, medium, low }
    }

    pub(crate) fn as_array(self) -> [u32; 3] {
        [self.high, self.medium, self.low]
    }
}

/// What the shared LOD system reads. A game writes it, from its camera and its own idea of what matters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LodInput {
    /// How far from what matters, in the game's units.
    pub distance: f32,
    pub visible: bool,
    /// Stretches distance: twice as important counts as half as far.
    pub importance: f32,
}

impl Component for LodInput {
    const INSTANCE: crate::component::Instance = crate::component::Instance::Skip;
}

impl StateHash for LodInput {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.distance.hash_state(hasher);
        self.visible.hash_state(hasher);
        self.importance.hash_state(hasher);
    }
}

/// The shared LOD system's settings, as a resource. The formula is the owner's choice of my proposal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LodSettings {
    /// The highest score in High, Medium and Low. Past the last is Off.
    pub limits: [f32; 3],
    /// The most rows in High, Medium and Low. Past one, the highest scores drop to the next band.
    pub max_counts: [u32; 3],
    /// How many bands a row not visible drops.
    pub invisible_drop: u32,
    /// How far past a limit a score has to go to change band, as a fraction, so rows don't flip back
    /// and forth.
    pub margin: f32,
}

impl Default for LodSettings {
    fn default() -> LodSettings {
        LodSettings {
            limits: [50.0, 200.0, 800.0],
            max_counts: [500, 5_000, u32::MAX],
            invisible_drop: 1,
            margin: 0.10,
        }
    }
}

impl StateHash for LodSettings {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.limits.hash_state(hasher);
        self.max_counts.hash_state(hasher);
        self.invisible_drop.hash_state(hasher);
        self.margin.hash_state(hasher);
    }
}

/// Off's place in [`Band::ALL`].
const OFF: usize = 3;

impl LodSettings {
    /// The band for a score, leaving a row where it is unless the score clears a limit by the margin.
    fn natural_band(&self, score: f32, current: Option<usize>) -> usize {
        let first = |scale: f32| {
            self.limits
                .iter()
                .position(|limit| score <= limit * scale)
                .unwrap_or(OFF)
        };
        let Some(current) = current else {
            return first(1.0);
        };
        let farther = first(1.0 + self.margin);
        if farther > current {
            return farther;
        }
        let nearer = first(1.0 - self.margin);
        if nearer < current {
            return nearer;
        }
        current
    }

    /// The band for a row, before maximum counts.
    fn band_for(&self, input: &LodInput, score: f32, current: Option<usize>) -> usize {
        let drop = if input.visible {
            0
        } else {
            self.invisible_drop as usize
        };
        let natural = self.natural_band(score, current.map(|c| c.saturating_sub(drop)));
        (natural + drop).min(OFF)
    }

    /// Moves rows past a band's maximum to the next band, keeping the lowest scores. Ties go by entity,
    /// so the result doesn't depend on row order.
    fn apply_maximums(&self, rows: &mut [Row]) {
        let mut counts = [0u64; 4];
        for row in rows.iter() {
            counts[row.band] += 1;
        }
        let over = (0..3).any(|band| counts[band] > u64::from(self.max_counts[band]));
        if !over {
            return;
        }
        rows.sort_unstable_by(|a, b| a.score.total_cmp(&b.score).then(a.entity.cmp(&b.entity)));
        let mut taken = [0u32; 3];
        for row in rows {
            while row.band < OFF && taken[row.band] >= self.max_counts[row.band] {
                row.band += 1;
            }
            if row.band < OFF {
                taken[row.band] += 1;
            }
        }
    }
}

/// How a row scores: distance over importance. No importance, or nonsense, scores past every limit.
fn score_of(input: &LodInput) -> f32 {
    if input.importance > 0.0 {
        input.distance / input.importance
    } else {
        f32::INFINITY
    }
}

struct Row {
    entity: Entity,
    score: f32,
    band: usize,
    current: Option<usize>,
}

/// The plan's shared LOD system: reads each row's [`LodInput`] and moves it to the band [`LodSettings`]
/// gives. Add it to a phase, with a run condition if it needn't run every step, since it looks at every
/// row. A row that stays in its band doesn't move.
pub fn update_bands(
    mut rows: Query<(Entity, &LodInput)>,
    settings: Res<LodSettings>,
    mut commands: Commands,
) {
    let mut found = Vec::new();
    rows.for_each_chunk(|mut chunk| {
        let current = chunk.band().map(|band| band as usize);
        for (entity, input) in chunk.iter_mut() {
            let score = score_of(input);
            found.push(Row {
                entity,
                score,
                band: settings.band_for(input, score, current),
                current,
            });
        }
    });
    settings.apply_maximums(&mut found);
    for row in &found {
        if row.current != Some(row.band) {
            commands.insert(row.entity, ConstShared::new(Band::ALL[row.band]));
        }
    }
}
