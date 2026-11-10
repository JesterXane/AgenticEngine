//! Timing a scene's frames (`DECISIONS.md`, "ECS Phase 7 steps 6, 7 and 9"): a frame is one fixed step
//! and one frame's phases, as the host runs them at 60 Hz. A scene is timed with its work on, then
//! built again with it off: the second is the ECS's own share, judged against the 0.5 ms budget.

use crate::Scene;
use engine_ecs::schedule::Phases;
use engine_ecs::world::World;
use engine_platform::timing::Clock as _;

/// The 16.7 ms a frame at 60 Hz has.
pub const FRAME_BUDGET_MS: f64 = 1000.0 / 60.0;
/// The ECS's own share of a frame (`DECISIONS.md`, "ECS Phase 1 plan").
pub const OVERHEAD_BUDGET_MS: f64 = 0.5;

/// Untimed frames first, then timed ones, by size: 1M frames take long.
pub fn frames_for(size: u64) -> (u32, u32) {
    match size {
        0..=10_000 => (30, 240),
        10_001..=100_000 => (15, 120),
        _ => (5, 30),
    }
}

/// A run's frame times, ms.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameStats {
    pub median_ms: f64,
    pub p99_ms: f64,
}

/// One frame: a step and a frame's phases.
pub fn frame(world: &mut World, phases: &mut Phases) {
    phases.run_step(world);
    phases.run_frame(world);
}

/// The median and 99th percentile of `samples`.
pub fn stats(samples: &[f64]) -> FrameStats {
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    if sorted.is_empty() {
        return FrameStats {
            median_ms: 0.0,
            p99_ms: 0.0,
        };
    }
    let at = |fraction: f64| sorted[((sorted.len() - 1) as f64 * fraction).round() as usize];
    FrameStats {
        median_ms: at(0.5),
        p99_ms: at(0.99),
    }
}

/// Times `frames` frames after `warm` untimed ones.
pub fn time_frames(world: &mut World, phases: &mut Phases, warm: u32, frames: u32) -> FrameStats {
    let clock = engine_host::HostClock::new();
    for _ in 0..warm {
        frame(world, phases);
    }
    let mut samples = Vec::with_capacity(frames as usize);
    for _ in 0..frames {
        let begun = clock.now_ns();
        frame(world, phases);
        samples.push(clock.now_ns().saturating_sub(begun) as f64 / 1e6);
    }
    stats(&samples)
}

/// A scene at a size: its frames with work on, and with work off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneTiming {
    pub scene: Scene,
    pub size: u64,
    pub frame: FrameStats,
    pub overhead: FrameStats,
}

impl SceneTiming {
    /// The line the limits report reads: `scene | size | frame median | p99 | overhead median | p99`.
    pub fn line(&self) -> String {
        format!(
            "{} | {} | {:.3} | {:.3} | {:.3} | {:.3}",
            self.scene.name(),
            self.size,
            self.frame.median_ms,
            self.frame.p99_ms,
            self.overhead.median_ms,
            self.overhead.p99_ms
        )
    }
}

/// Times a scene at a size, both ways.
pub fn time_scene(scene: Scene, size: u64) -> SceneTiming {
    let (warm, frames) = frames_for(size);
    let (mut world, mut phases) = scene.build(size, true);
    let frame = time_frames(&mut world, &mut phases, warm, frames);
    drop((world, phases));
    let (mut world, mut phases) = scene.build(size, false);
    let overhead = time_frames(&mut world, &mut phases, warm, frames);
    SceneTiming {
        scene,
        size,
        frame,
        overhead,
    }
}
