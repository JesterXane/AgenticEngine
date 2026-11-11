//! The mind networks' batches on a device: plain numbers up, one tick, plain numbers back, which
//! is the round trip a game pays when minds live in components.

use engine_minds_nn::Device;
use engine_minds_nn::nets::{
    CANDIDATE_VALUES, CHOOSING, EVENT_VALUES, FEELINGS, HIDDEN, MindNets, PERCEPT_VALUES, PERCEPTS,
    Tables, TickValues,
};

use crate::clock::time;

/// The village's tables: three kinds, three affordances, two kinds of event.
pub const TABLES: Tables = Tables {
    kinds: 3,
    affordances: 3,
    event_kinds: 2,
};

/// Candidates for each mind: the spec's "up to 32".
pub const CANDIDATES: usize = 32;

/// The batch sizes timed. 50, 200 and 750 are the spec's tiers.
pub const BATCHES: [usize; 7] = [1, 8, 50, 200, 750, 1_000, 4_000];

/// Untimed runs before a batch size's timed ones, so a first use's setup doesn't count: on the
/// GPU that is compiling the shaders for these shapes.
pub const WARM_RUNS: u32 = 3;

/// `count` values from −1 to 1 that differ from one to the next.
fn values(count: usize, salt: usize) -> Vec<f32> {
    (0..count)
        .map(|at| ((at * 31 + salt * 17) % 101) as f32 / 50.0 - 1.0)
        .collect()
}

/// A tick's input for `npcs` minds: nine percepts each, and [`CANDIDATES`] candidates of which
/// the first is idle and the rest offer an affordance. The numbers are made up; the networks'
/// cost doesn't depend on them.
pub fn tick_values(npcs: usize) -> TickValues {
    let mut candidate_values = values(npcs * CANDIDATES * CANDIDATE_VALUES, 6);
    for candidate in 0..npcs * CANDIDATES {
        let idle = candidate % CANDIDATES == 0;
        let kind = &mut candidate_values[candidate * CANDIDATE_VALUES..][..3];
        kind.copy_from_slice(if idle {
            &[1.0, 0.0, 0.0]
        } else {
            &[0.0, 1.0, 0.0]
        });
    }
    TickValues {
        npcs,
        candidates: CANDIDATES,
        percepts: values(npcs * PERCEPTS * PERCEPT_VALUES, 1),
        percept_kinds: (0..npcs * PERCEPTS)
            .map(|at| (at % TABLES.kinds) as i64)
            .collect(),
        present: (0..npcs * PERCEPTS).map(|at| at % PERCEPTS < 9).collect(),
        feelings: values(npcs * FEELINGS, 2),
        elapsed: values(npcs, 3),
        h: values(npcs * HIDDEN, 4),
        choosing: values(npcs * CHOOSING, 5),
        candidate_values,
        affordances: (0..npcs * CANDIDATES)
            .map(|at| (at % TABLES.affordances) as i64)
            .collect(),
    }
}

/// How long a tick of `npcs` minds takes on `device`, in nanoseconds, once for each of `rounds`:
/// upload, tick, read back.
pub fn time_ticks(nets: &MindNets, device: &Device, npcs: usize, rounds: u32) -> Vec<f64> {
    let input = tick_values(npcs);
    for _ in 0..WARM_RUNS {
        std::hint::black_box(nets.tick_values(&input, device));
    }
    (0..rounds)
        .map(|_| {
            time(|| {
                std::hint::black_box(nets.tick_values(&input, device));
            })
        })
        .collect()
}

/// How long the salience net takes to judge `events` events on `device`, in nanoseconds, once
/// for each of `rounds`.
pub fn time_verdicts(nets: &MindNets, device: &Device, events: usize, rounds: u32) -> Vec<f64> {
    let described = values(events * EVENT_VALUES, 8);
    let kinds: Vec<i64> = (0..events)
        .map(|at| (at % (TABLES.event_kinds + 1)) as i64)
        .collect();
    for _ in 0..WARM_RUNS {
        std::hint::black_box(nets.judge_values(&described, &kinds, device));
    }
    (0..rounds)
        .map(|_| {
            time(|| {
                std::hint::black_box(nets.judge_values(&described, &kinds, device));
            })
        })
        .collect()
}
