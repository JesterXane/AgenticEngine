//! Each system's cost in the benchmark's village, and the whole frame's.

use crate::clock::time;
use crate::village::{SYSTEMS, Summary, Village};

/// What a run of the village measured.
#[derive(Clone, Debug)]
pub struct SystemsRun {
    pub npcs: usize,
    /// What the village was doing when the run ended.
    pub summary: Summary,
    /// Each timed step's whole time, in nanoseconds: every system and the commands between them.
    pub frames_ns: Vec<f64>,
    /// Each system's mean time a step, in nanoseconds, in the order they run.
    pub systems_ns: Vec<(&'static str, f64)>,
    /// The mean time a step spent applying commands, in nanoseconds.
    pub sync_ns: f64,
}

/// Runs a village of `npcs` for `warm` untimed steps and then `steps` timed ones.
pub fn run_systems(npcs: usize, warm: u32, steps: u32, seed: u64) -> SystemsRun {
    assert!(steps > 0, "a run needs timed steps");
    let mut village = Village::new(npcs, seed);
    for _ in 0..warm {
        village.step();
    }
    village.reset_profile();
    let frames_ns: Vec<f64> = (0..steps).map(|_| time(|| village.step())).collect();
    let profile = village.profile();
    let per_step = |total_ns: u64| total_ns as f64 / f64::from(steps);
    let systems_ns = SYSTEMS
        .iter()
        .map(|&name| {
            let total = profile
                .systems
                .iter()
                .find(|system| system.name.ends_with(name))
                .map_or(0, |system| system.total_ns);
            (name, per_step(total))
        })
        .collect();
    SystemsRun {
        npcs,
        summary: village.summary(),
        frames_ns,
        systems_ns,
        sync_ns: per_step(profile.sync_ns),
    }
}
