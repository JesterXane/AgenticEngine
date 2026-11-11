//! The showcase's scene, Every target, every tier (`DECISIONS.md`, "ECS Phase 7 steps 6, 7 and 9"): one
//! realistic scene at one size, stepped a frame at a time with each frame timed, and what the view
//! draws. The ECS's own share comes from a second run with the work off, measured where the caller can
//! afford it (the native stills) and left out where it can't.

use crate::Scene;
use crate::measure::{FrameStats, frame, stats};
use crate::particles::Particle;
use crate::village::{Spot, Tier, VillageStats};
use engine_ecs::query::QueryState;
use engine_ecs::schedule::Phases;
use engine_ecs::signal::Asleep;
use engine_ecs::world::World;
use engine_platform::timing::Clock as _;

/// The stills: each scene at each size, and how many frames it runs before its still. The village
/// needs a second past its first tier pass for Mid minds to tick.
pub fn stages() -> Vec<(Scene, u64, u64)> {
    let mut out = Vec::new();
    for scene in Scene::ALL {
        for size in crate::SIZES {
            let frames = if scene == Scene::Village { 62 } else { 30 };
            out.push((scene, size, frames));
        }
    }
    out
}

/// A still's file stem: `village-10000`.
pub fn stage_name(scene: Scene, size: u64) -> String {
    let short = match scene {
        Scene::Village => "village",
        Scene::ParticlesChurn => "particles-churn",
        Scene::ParticlesPooled => "particles-pooled",
    };
    format!("{short}-{size}")
}

/// What a drawn entity is, for its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Near,
    Mid,
    FarAwake,
    FarAsleep,
    Particle,
    /// The camera the village's tiers follow, drawn as a short white bar.
    Camera,
}

/// One drawn entity, in the scene's units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub at: (f32, f32),
    pub kind: Kind,
}

/// How many frames the share is timed over: for the village, enough to include its once-a-second tier
/// pass, the heaviest ECS work it has.
pub fn share_frames(scene: Scene) -> u32 {
    if scene == Scene::Village { 62 } else { 30 }
}

/// The ECS's own share of a scene at a size: its frames with the work off, on a build of its own that's
/// dropped before this returns. The tier pass runs on the first step, so no frame is left untimed.
pub fn share_of(scene: Scene, size: u64, frames: u32) -> FrameStats {
    let (mut world, mut phases) = scene.build(size, false);
    crate::measure::time_frames(&mut world, &mut phases, 0, frames)
}

pub struct Show {
    pub scene: Scene,
    pub size: u64,
    world: World,
    phases: Phases,
    frames: u64,
    recent: Vec<f64>,
    /// The ECS's own share, from a run with the work off, if measured, and over how many frames.
    pub share: Option<(FrameStats, u32)>,
    /// Which build draws it: native, web threaded or web single.
    pub build: &'static str,
    clock: engine_host::HostClock,
}

impl Show {
    pub fn new(scene: Scene, size: u64) -> Show {
        let (world, phases) = scene.build(size, true);
        Show {
            scene,
            size,
            world,
            phases,
            frames: 0,
            recent: Vec::new(),
            share: None,
            build: "native",
            clock: engine_host::HostClock::new(),
        }
    }

    /// Measures the ECS's own share on a second build with the work off, while this one is alive. A
    /// caller short of memory measures it first with [`share_of`] instead.
    pub fn measure_share(&mut self, frames: u32) {
        self.share = Some((share_of(self.scene, self.size, frames), frames));
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// One frame, timed.
    pub fn advance(&mut self) {
        let begun = self.clock.now_ns();
        frame(&mut self.world, &mut self.phases);
        let ms = self.clock.now_ns().saturating_sub(begun) as f64 / 1e6;
        self.recent.push(ms);
        if self.recent.len() > 30 {
            self.recent.remove(0);
        }
        self.frames += 1;
    }

    /// The last 30 frames' median and 99th percentile.
    pub fn frame_stats(&self) -> FrameStats {
        stats(&self.recent)
    }

    /// Every entity to draw, and how far out the scene reaches, for the view's scale.
    pub fn dots(&mut self) -> (Vec<Dot>, f32) {
        let mut dots = Vec::new();
        match self.scene {
            Scene::Village => {
                // Sleepers from `With<Asleep>`, which the signal module's docs say reaches only them.
                let mut asleep = QueryState::<
                    engine_ecs::entity::Entity,
                    engine_ecs::query::With<Asleep>,
                >::new(&mut self.world);
                let mut sleeping = std::collections::HashSet::new();
                asleep.for_each(&mut self.world, |entity| {
                    sleeping.insert(entity);
                });
                let mut query =
                    QueryState::<(engine_ecs::entity::Entity, &Spot, &Tier, Option<&Asleep>)>::new(
                        &mut self.world,
                    );
                let mut reach = 1.0f32;
                query.for_each(&mut self.world, |(entity, spot, tier, _)| {
                    reach = reach.max(spot.x.abs()).max(spot.y.abs());
                    dots.push(Dot {
                        at: (spot.x, spot.y),
                        kind: match (tier.tier, sleeping.contains(&entity)) {
                            (0, _) => Kind::Near,
                            (1, _) => Kind::Mid,
                            (_, false) => Kind::FarAwake,
                            (_, true) => Kind::FarAsleep,
                        },
                    });
                });
                if let Some(camera) = self.world.resource::<crate::village::Camera>() {
                    dots.push(Dot {
                        at: (camera.x, camera.y),
                        kind: Kind::Camera,
                    });
                }
                (dots, reach)
            }
            _ => {
                let mut query = QueryState::<&Particle>::new(&mut self.world);
                query.for_each(&mut self.world, |p| {
                    dots.push(Dot {
                        at: (p.pos[0], p.pos[1]),
                        kind: Kind::Particle,
                    });
                });
                (dots, 0.0)
            }
        }
    }

    /// The panel's text.
    pub fn panel(&mut self) -> String {
        let f = self.frame_stats();
        let mut out = format!(
            "{}, {} entities, {} build\nsimulation step (no drawing), last 30 steps:\n  median {:.2} ms, p99 {:.2} ms\n",
            self.scene.name(),
            self.size,
            self.build,
            f.median_ms,
            f.p99_ms
        );
        match self.share {
            Some((s, frames)) => {
                let verdict = if s.median_ms <= 0.5 && s.p99_ms <= 0.5 {
                    "within"
                } else {
                    "OVER"
                };
                out.push_str(&format!(
                    "ECS's own share (same scene, its math switched off), {frames} steps:\n  median {:.3} ms, p99 {:.3} ms: {verdict} the 0.5 ms budget\n",
                    s.median_ms, s.p99_ms
                ));
                if self.scene != Scene::Village {
                    out.push_str("  (a particle's math is four float operations, so the share is nearly the whole step)\n");
                }
            }
            None => out.push_str("ECS's own share: not measured in the web build\n"),
        }
        if self.scene == Scene::Village {
            let [near, mid, far] = crate::village::tier_counts(&mut self.world);
            let asleep = crate::village::asleep_count(&mut self.world);
            let stats = self
                .world
                .resource::<VillageStats>()
                .copied()
                .unwrap_or_default();
            out.push_str(&format!(
                "tiers: Near {near}, Mid {mid}, Far {far}; asleep {asleep}\nmind ticks (Near and Mid) {}, Far wakes {}\ngossip signals {}, speech requests {}\n",
                stats.mind_ticks, stats.far_ticks, stats.gossip, stats.speech
            ));
        } else {
            let live = crate::particles::live(&mut self.world);
            let respawned = self
                .world
                .resource::<crate::particles::Graveyard>()
                .map_or(0, |g| g.respawned);
            out.push_str(&format!("{live} live, {respawned} respawned so far\n"));
        }
        out
    }
}
