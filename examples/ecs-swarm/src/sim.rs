//! The swarm itself. Each storage class has a job here:
//!
//! - **Chunked columns:** `Position`, `Velocity` and `Life`, which every row needs.
//! - **Enable bits:** `Glow`, a tag twinkling on and off with no move.
//! - **Sparse set:** `Burst`, given to a few entities and soon taken off, with no move.
//! - **Shared:** `Stats`, one value per flock, so one write retunes a whole flock.
//! - **Const-shared:** `Flock`, which groups chunks, so a chunk's flock is read once per chunk.
//! - **Chunk component:** `Turn`, which lets most chunks skip their rows on a given step.
//! - **Commands:** an expired entity is despawned and replaced at the end of the step.

use engine_core::rng::Pcg32;
use engine_core::state_hash::{StateHash, StateHasher};
use engine_ecs::bundle::{ConstShared, PerChunk, Shared};
use engine_ecs::commands::CommandBuffer;
use engine_ecs::component::{ChunkComponent, Component, SharedComponent, Storage};
use engine_ecs::entity::Entity;
use engine_ecs::world::World;

/// One simulation step.
pub const STEP: f64 = 1.0 / 60.0;

/// The field's half-size, in world units, around (0, 0).
pub const HALF_FIELD: (f64, f64) = (690.0, 520.0);

/// Each flock's whirl center.
const CENTERS: [(f64, f64); 3] = [(-320.0, -180.0), (320.0, -120.0), (0.0, 240.0)];

/// How many steps pass between a flock's stats changing.
const STATS_EVERY: u64 = 240;

/// A chunk's rows age on one step of this many, so most chunks skip their rows each step.
const TURNS: u32 = 8;

/// The rows that twinkle each step are one chunk in this many.
const TWINKLE_TURNS: u32 = 60;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Position(pub f64, pub f64);
impl Component for Position {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Velocity(pub f64, pub f64);
impl Component for Velocity {}

/// Seconds left before expiring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Life(pub f64);
impl Component for Life {}

/// Whether a dot is bright. An enableable tag, so twinkling moves nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glow;
impl Component for Glow {
    const ENABLEABLE: bool = true;
}

/// A flash on a few entities, added and removed often, so it's sparse. The value is its strength.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Burst(pub f64);
impl Component for Burst {
    const STORAGE: Storage = Storage::Sparse;
}

/// Which flock a row is in. Chunks are grouped by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Flock(pub u32);
impl SharedComponent for Flock {}

/// A flock's tuning, shared by its rows. Whole numbers, so values compare and hash exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Stats {
    pub flock: u32,
    /// How hard the flock pulls to its center, in thousandths.
    pub pull_milli: u32,
}
impl SharedComponent for Stats {}

/// Which turn a chunk's rows age on, given on its first visit.
#[derive(Clone, Copy, Debug, Default)]
pub struct Turn {
    assigned: bool,
    turn: u32,
}
impl ChunkComponent for Turn {}

/// An entity that never expires, holding its flock's shared stats.
#[derive(Clone, Copy, Debug)]
struct Anchor;
impl Component for Anchor {}

/// One row of the swarm.
type Row = (
    Position,
    Velocity,
    Life,
    Glow,
    Shared<Stats>,
    ConstShared<Flock>,
    PerChunk<Turn>,
);

#[derive(Clone, Copy, Debug)]
pub struct SwarmConfig {
    /// The population when full.
    pub full: u32,
    /// The population after draining.
    pub low: u32,
    pub seed: u64,
}

impl Default for SwarmConfig {
    fn default() -> SwarmConfig {
        SwarmConfig {
            full: 100_000,
            low: 30_000,
            seed: 1,
        }
    }
}

/// What the script is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Spawning,
    Holding,
    Draining,
    Low,
    Regrowing,
}

impl Stage {
    pub fn name(self) -> &'static str {
        match self {
            Stage::Spawning => "spawning",
            Stage::Holding => "holding",
            Stage::Draining => "draining",
            Stage::Low => "low",
            Stage::Regrowing => "regrowing",
        }
    }
}

/// How the last step went.
#[derive(Clone, Copy, Debug, Default)]
pub struct Report {
    pub chunks_touched: u32,
    pub chunks_skipped: u32,
    pub expired: u32,
    pub toggled: u32,
    pub bursts: u32,
    /// Row moves in the last step.
    pub row_moves: u64,
    /// How long the step took, in milliseconds. Not part of the simulation's state.
    pub step_ms: f64,
}

/// One entity, as drawing needs it.
#[derive(Clone, Copy, Debug)]
pub struct Dot {
    pub x: f64,
    pub y: f64,
    pub flock: u32,
    pub glow: bool,
}

/// One burst, as drawing needs it.
#[derive(Clone, Copy, Debug)]
pub struct BurstView {
    pub x: f64,
    pub y: f64,
    pub strength: f64,
    pub flock: u32,
}

/// Starts timing; calling the result gives the milliseconds since. Phase 0's showcase is native, so
/// on the web this reads as 0 ms.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn stopwatch() -> impl FnOnce() -> f64 {
    let begun = std::time::Instant::now();
    move || begun.elapsed().as_secs_f64() * 1000.0
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn stopwatch() -> impl FnOnce() -> f64 {
    || 0.0
}

/// The swarm's world and its script.
pub struct Swarm {
    config: SwarmConfig,
    world: World,
    rng: Pcg32,
    step: u64,
    buffer: CommandBuffer,
    anchors: [Entity; 3],
    next_turn: u32,
    total_expired: u64,
    report: Report,
    expired: Vec<Entity>,
    twinkling: Vec<Entity>,
    fading: Vec<Entity>,
}

impl Swarm {
    pub fn new(config: SwarmConfig) -> Swarm {
        let mut world = World::new();
        let anchors = [0, 1, 2].map(|flock| {
            world.spawn((
                Anchor,
                ConstShared::new(Flock(flock)),
                Shared::new(starting_stats(flock)),
            ))
        });
        Swarm {
            config,
            world,
            rng: Pcg32::new(config.seed, 7),
            step: 0,
            buffer: CommandBuffer::new(),
            anchors,
            next_turn: 0,
            total_expired: 0,
            report: Report::default(),
            expired: Vec::new(),
            twinkling: Vec::new(),
            fading: Vec::new(),
        }
    }

    /// What the script does at a step: it spawns, holds, drains, stays low, regrows and holds, then
    /// repeats from the drain every 720 steps.
    pub fn stage_at(step: u64) -> Stage {
        let beat = |s: u64| match s {
            0..480 => Stage::Holding,
            480..600 => Stage::Draining,
            600..720 => Stage::Low,
            720..840 => Stage::Regrowing,
            _ => Stage::Holding,
        };
        match step {
            0..120 => Stage::Spawning,
            120..1200 => beat(step),
            _ => beat(480 + (step - 1200) % 720),
        }
    }

    /// The population the script wants now.
    fn wanted(&self) -> u32 {
        match Swarm::stage_at(self.step) {
            Stage::Spawning | Stage::Holding | Stage::Regrowing => self.config.full,
            Stage::Draining | Stage::Low => self.config.low,
        }
    }

    /// How many entities may appear or leave per step: a whole change takes about 100 steps.
    fn rate(&self) -> u32 {
        (self.config.full / 100).max(1)
    }

    pub fn step_number(&self) -> u64 {
        self.step
    }

    pub fn stage(&self) -> Stage {
        Swarm::stage_at(self.step)
    }

    /// How many swarming entities are alive, leaving out the anchors.
    pub fn alive(&self) -> u32 {
        self.world.len() - self.anchors.len() as u32
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    pub fn report(&self) -> Report {
        self.report
    }

    pub fn total_expired(&self) -> u64 {
        self.total_expired
    }

    /// A flock's shared pull, read from its anchor.
    pub fn flock_pull(&self, flock: usize) -> u32 {
        self.world
            .shared::<Stats>(self.anchors[flock])
            .expect("an anchor keeps its stats")
            .pull_milli
    }

    fn new_row(&mut self, flock: u32) -> Row {
        let center = CENTERS[flock as usize];
        let across = (self.rng.next_f64() - 0.5) * 2.0;
        let down = (self.rng.next_f64() - 0.5) * 2.0;
        let stats = *self
            .world
            .shared::<Stats>(self.anchors[flock as usize])
            .expect("an anchor keeps its stats");
        (
            Position(center.0 + across * 260.0, center.1 + down * 240.0),
            Velocity(down * 90.0, -across * 90.0),
            Life(self.rng.range_f64(4.0, 12.0)),
            Glow,
            Shared::new(stats),
            ConstShared::new(Flock(flock)),
            PerChunk::<Turn>::new(),
        )
    }

    fn adjust_population(&mut self) {
        let (alive, wanted, rate) = (self.alive(), self.wanted(), self.rate());
        if alive < wanted {
            let count = (wanted - alive).min(rate);
            for i in 0..count {
                let row = self.new_row((alive + i) % 3);
                self.world.spawn(row);
            }
        } else if alive > wanted {
            // Draining: the first rows found go, by giving them no time left.
            let mut left = (alive - wanted).min(rate);
            let expired = &mut self.expired;
            self.world.for_each_chunk::<&mut Life>(|entities, lives| {
                for (entity, life) in entities.iter().zip(lives) {
                    if left == 0 {
                        return;
                    }
                    if life.0 > 0.0 {
                        life.0 = 0.0;
                        expired.push(*entity);
                        left -= 1;
                    }
                }
            });
        }
    }

    fn retune(&mut self) {
        if self.step > 0 && self.step.is_multiple_of(STATS_EVERY) {
            let round = self.step / STATS_EVERY;
            let flock = (round % 3) as usize;
            let swing = 200 + (round % 4) as u32 * 150;
            self.world
                .update_shared::<Stats>(self.anchors[flock], |stats| {
                    stats.pull_milli = 500 + swing;
                });
        }
    }

    fn move_rows(&mut self) {
        let pulls = [0, 1, 2].map(|flock| f64::from(self.flock_pull(flock)) / 1000.0);
        let (w, h) = HALF_FIELD;
        self.world
            .for_each_chunk_const::<(&mut Position, &mut Velocity), Flock>(
                |_, (positions, velocities), flock| {
                    let center = CENTERS[flock.0 as usize];
                    let pull = pulls[flock.0 as usize] * 220.0;
                    for (p, v) in positions.iter_mut().zip(velocities.iter_mut()) {
                        let (dx, dy) = (center.0 - p.0, center.1 - p.1);
                        let r = (dx * dx + dy * dy + 400.0).sqrt();
                        // Pulled in, and pushed around, so a flock whirls.
                        let (ax, ay) = ((dx - dy * 1.6) * pull / r, (dy + dx * 1.6) * pull / r);
                        v.0 = (v.0 + ax * STEP) * 0.992;
                        v.1 = (v.1 + ay * STEP) * 0.992;
                        p.0 += v.0 * STEP;
                        p.1 += v.1 * STEP;
                        if p.0.abs() > w {
                            p.0 = p.0.clamp(-w, w);
                            v.0 = -v.0;
                        }
                        if p.1.abs() > h {
                            p.1 = p.1.clamp(-h, h);
                            v.1 = -v.1;
                        }
                    }
                },
            );
    }

    /// Ages the rows of the chunks whose turn it is. The others aren't touched at all, which their
    /// chunk component lets them decide without looking at a row.
    fn age_rows(&mut self) {
        let now = (self.step % u64::from(TURNS)) as u32;
        let next_turn = &mut self.next_turn;
        let expired = &mut self.expired;
        let (mut touched, mut skipped) = (0, 0);
        self.world
            .for_each_chunk_with::<&mut Life, Turn>(|entities, lives, turn| {
                if !turn.assigned {
                    turn.assigned = true;
                    turn.turn = *next_turn % TURNS;
                    *next_turn += 1;
                }
                if turn.turn != now {
                    skipped += 1;
                    return;
                }
                touched += 1;
                for (entity, life) in entities.iter().zip(lives) {
                    // A row given no time left while draining was counted when that happened.
                    if life.0 > 0.0 {
                        life.0 -= STEP * f64::from(TURNS);
                        if life.0 <= 0.0 {
                            expired.push(*entity);
                        }
                    }
                }
            });
        self.report.chunks_touched = touched;
        self.report.chunks_skipped = skipped;
    }

    /// Expired rows leave through commands, with replacements if the script still wants them.
    fn expire_rows(&mut self) {
        let expired = std::mem::take(&mut self.expired);
        self.report.expired = expired.len() as u32;
        self.total_expired += expired.len() as u64;
        for entity in &expired {
            self.buffer.despawn(*entity);
        }
        // Only what expired comes back: growing is `adjust_population`'s job, at its own rate.
        let mut after = self.alive() - expired.len() as u32;
        let wanted = self.wanted();
        let most = expired.len() as u32;
        let mut made = 0;
        while after < wanted && made < most {
            let flock = ((self.step + u64::from(made)) % 3) as u32;
            let row = self.new_row(flock);
            self.buffer.spawn(row);
            after += 1;
            made += 1;
        }
        self.world.apply(&mut self.buffer);
        self.expired = expired;
        self.expired.clear();
    }

    /// Flips the glow on one chunk's rows in sixty, which moves nothing, and flashes a few of them.
    fn twinkle(&mut self) {
        let now = (self.step % u64::from(TWINKLE_TURNS)) as u32;
        let mut index = 0;
        let mut twinkling = std::mem::take(&mut self.twinkling);
        self.world.for_each_chunk::<&Life>(|entities, _| {
            if index % TWINKLE_TURNS == now {
                twinkling.extend_from_slice(entities);
            }
            index += 1;
        });
        for entity in &twinkling {
            let on = self.rng.below(3) == 0;
            self.world.set_enabled::<Glow>(*entity, on);
        }
        self.report.toggled = twinkling.len() as u32;

        let mut bursts = 0;
        for entity in twinkling.iter().step_by(40) {
            if self.world.insert(*entity, Burst(1.0)) {
                bursts += 1;
            }
        }
        self.report.bursts = bursts;
        twinkling.clear();
        self.twinkling = twinkling;

        // Bursts fade, and come off when spent.
        let mut fading = std::mem::take(&mut self.fading);
        self.world.for_each_sparse::<Burst>(|entity, burst| {
            burst.0 -= STEP * 1.5;
            if burst.0 <= 0.0 {
                fading.push(entity);
            }
        });
        for entity in &fading {
            self.world.remove::<Burst>(*entity);
        }
        fading.clear();
        self.fading = fading;
    }

    /// One simulation step.
    pub fn step(&mut self) {
        let moves_before = self.world.row_moves();
        let watch = stopwatch();
        self.retune();
        self.adjust_population();
        self.move_rows();
        self.age_rows();
        self.expire_rows();
        self.twinkle();
        self.step += 1;
        self.report.step_ms = watch();
        self.report.row_moves = self.world.row_moves() - moves_before;
    }

    /// Every entity and burst, as drawing needs them. Both lists are cleared first.
    pub fn snapshot(&mut self, dots: &mut Vec<Dot>, bursts: &mut Vec<BurstView>) {
        dots.clear();
        bursts.clear();
        self.world
            .for_each_chunk_const::<&Position, Flock>(|_, positions, flock| {
                dots.extend(positions.iter().map(|p| Dot {
                    x: p.0,
                    y: p.1,
                    flock: flock.0,
                    glow: false,
                }));
            });
        // Same order: both visits walk the same chunks in creation order.
        let mut at = 0;
        self.world
            .for_each_chunk_masked::<&Position, Glow>(|_, positions, mask| {
                for row in mask.enabled_rows() {
                    dots[at + row].glow = true;
                }
                at += positions.len();
            });
        let mut found = Vec::new();
        self.world.for_each_sparse::<Burst>(|entity, burst| {
            found.push((entity, burst.0));
        });
        for (entity, strength) in found {
            if let (Some(p), Some(flock)) = (
                self.world.get::<Position>(entity),
                self.world.const_shared::<Flock>(entity),
            ) {
                bursts.push(BurstView {
                    x: p.0,
                    y: p.1,
                    strength,
                    flock: flock.0,
                });
            }
        }
    }

    /// A fingerprint of the simulation: every row's entity, position, velocity and life, and the
    /// random generator. Used to check that one seed repeats exactly on one build.
    pub fn state_hash(&mut self) -> u64 {
        let mut hasher = StateHasher::new();
        self.step.hash_state(&mut hasher);
        self.rng.hash_state(&mut hasher);
        self.world
            .for_each_chunk::<(&Position, &Velocity, &Life)>(|entities, (ps, vs, ls)| {
                for (((e, p), v), l) in entities.iter().zip(ps).zip(vs).zip(ls) {
                    e.to_bits().hash_state(&mut hasher);
                    [p.0, p.1, v.0, v.1, l.0].hash_state(&mut hasher);
                }
            });
        hasher.finish()
    }
}

fn starting_stats(flock: u32) -> Stats {
    Stats {
        flock,
        pull_milli: 700 + flock * 100,
    }
}
