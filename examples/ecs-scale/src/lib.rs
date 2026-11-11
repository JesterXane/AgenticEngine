//! ECS Phase 7's realistic scenes (`docs/design/ecs.md`, "Performance targets and benchmark plan";
//! `DECISIONS.md`, "ECS Phase 7 steps 6, 7 and 9, the realistic scenes"): [`village`], a stand-in Living
//! Minds village, and [`particles`], a particle-heavy action scene in two forms. [`measure`] times a
//! scene's frames, and again with its work off for the ECS's own share.

pub mod draw;
pub mod host;
pub mod measure;
pub mod particles;
pub mod show;
pub mod village;
#[cfg(target_arch = "wasm32")]
mod web;

/// The sizes each scene runs at, as the benchmark suite's.
pub const SIZES: [u64; 3] = [10_000, 100_000, 1_000_000];

/// The scenes, each a line in the limits report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    Village,
    ParticlesChurn,
    ParticlesPooled,
}

impl Scene {
    pub const ALL: [Scene; 3] = [
        Scene::Village,
        Scene::ParticlesChurn,
        Scene::ParticlesPooled,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Scene::Village => "village",
            Scene::ParticlesChurn => "particles, churn",
            Scene::ParticlesPooled => "particles, pooled",
        }
    }

    /// The scene at `size`, its systems built; `work` off skips the scene's own math.
    pub fn build(
        self,
        size: u64,
        work: bool,
    ) -> (engine_ecs::world::World, engine_ecs::schedule::Phases) {
        match self {
            Scene::Village => village::build(size, work),
            Scene::ParticlesChurn => particles::build(size, particles::Form::Churn, work),
            Scene::ParticlesPooled => particles::build(size, particles::Form::Pooled, work),
        }
    }
}

/// A small seeded generator (splitmix64), so every run makes the same scene.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// In [0, 1).
    pub fn unit(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }

    /// In [-1, 1).
    pub fn signed(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }

    /// In [0, n), for n above zero.
    pub fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n.max(1)
    }
}
