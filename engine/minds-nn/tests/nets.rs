//! Living Minds Phase 0 step 14: the mind networks' shapes (`DECISIONS.md`, "Living Minds mind
//! networks, step 14"). The weights here are random: nothing is trained until Phase 2. These
//! tests pin each network's size to the count the owner approved, and check what holds whatever
//! the weights are: shapes, masking, ranges, and that an NPC's result doesn't depend on who else
//! is in its batch.

use std::sync::Mutex;

use burn::module::Module;
use burn::tensor::{Bool, Device, Int, Tensor, TensorData};
use engine_minds_nn::cpu;
use engine_minds_nn::nets::{
    AFFORDANCE_COLUMN, CANDIDATE_VALUES, CHOOSING, Candidates, EVENT_VALUES, Events, FEELINGS,
    HIDDEN, MindNets, PERCEPT_VALUES, PERCEPTS, Percepts, SUMMARY, Tables, Tick, TickValues,
    VERDICTS,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// A small game's tables: five kinds, seven affordances, four kinds of event.
const TABLES: Tables = Tables {
    kinds: 5,
    affordances: 7,
    event_kinds: 4,
};

/// The CPU backend's seed is one for the whole process (`burn-flex` 0.22.1, `backend.rs`, the
/// `SEED` static), so two tests building networks at once would draw from each other's stream.
static BUILDING: Mutex<()> = Mutex::new(());

fn nets_for(tables: Tables, seed: u64) -> MindNets {
    let _alone = BUILDING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    MindNets::seeded(tables, seed, &cpu())
}

fn nets(seed: u64) -> MindNets {
    nets_for(TABLES, seed)
}

/// `count` values from −1 to 1 that differ from one to the next. `salt` picks a different run.
fn values(count: usize, salt: usize) -> Vec<f32> {
    (0..count)
        .map(|at| ((at * 31 + salt * 17) % 101) as f32 / 50.0 - 1.0)
        .collect()
}

fn floats<const D: usize>(shape: [usize; D], salt: usize, device: &Device) -> Tensor<D> {
    let count = shape.iter().product();
    Tensor::from_data(TensorData::new(values(count, salt), shape), device)
}

fn whole<const D: usize>(shape: [usize; D], numbers: Vec<i64>, device: &Device) -> Tensor<D, Int> {
    Tensor::from_data(TensorData::new(numbers, shape), device)
}

fn flags<const D: usize>(shape: [usize; D], set: Vec<bool>, device: &Device) -> Tensor<D, Bool> {
    Tensor::from_data(TensorData::new(set, shape), device)
}

fn read<const D: usize>(tensor: Tensor<D>) -> Vec<f32> {
    tensor.into_data_as::<f32>().try_into_vec::<f32>().unwrap()
}

/// The furthest apart two lists of the same length are.
fn furthest(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max)
}

/// Close enough to be the same result reached by a different batch.
const SAME: f32 = 1.0e-5;

/// Percepts for `npcs` NPCs, each with `present` of its sixteen slots filled.
fn percepts(npcs: usize, present: usize, salt: usize, device: &Device) -> Percepts {
    let kinds = (0..npcs * PERCEPTS)
        .map(|at| (at % TABLES.kinds) as i64)
        .collect();
    let filled = (0..npcs * PERCEPTS)
        .map(|at| at % PERCEPTS < present)
        .collect();
    Percepts {
        values: floats([npcs, PERCEPTS, PERCEPT_VALUES], salt, device),
        kinds: whole([npcs, PERCEPTS], kinds, device),
        present: flags([npcs, PERCEPTS], filled, device),
    }
}

/// `count` candidates for each of `npcs` NPCs: the first is idle, the rest offer an affordance.
fn candidates(npcs: usize, count: usize, salt: usize, device: &Device) -> Candidates {
    let mut described = values(npcs * count * CANDIDATE_VALUES, salt);
    for candidate in 0..npcs * count {
        let idle = candidate % count == 0;
        let row = &mut described[candidate * CANDIDATE_VALUES..][..3];
        row.copy_from_slice(if idle {
            &[1.0, 0.0, 0.0]
        } else {
            &[0.0, 1.0, 0.0]
        });
    }
    let affordances = (0..npcs * count)
        .map(|at| (at % TABLES.affordances) as i64)
        .collect();
    Candidates {
        values: Tensor::from_data(
            TensorData::new(described, [npcs, count, CANDIDATE_VALUES]),
            device,
        ),
        affordances: whole([npcs, count], affordances, device),
    }
}

/// A whole tick's input for `npcs` NPCs with `count` candidates each.
fn tick(npcs: usize, count: usize, device: &Device) -> Tick {
    Tick {
        percepts: percepts(npcs, 9, 1, device),
        feelings: floats([npcs, FEELINGS], 2, device),
        elapsed: floats([npcs, 1], 3, device),
        h: floats([npcs, HIDDEN], 4, device),
        choosing: floats([npcs, CHOOSING], 5, device),
        candidates: candidates(npcs, count, 6, device),
    }
}

/// One NPC's rows of a batch, as a batch of one.
fn only<const D: usize>(tensor: &Tensor<D>, npc: usize) -> Tensor<D> {
    tensor.clone().narrow(0, npc, 1)
}

// --- sizes ---

/// Each network has the number of weights the owner approved. Burn counts them.
#[test]
fn each_network_is_the_size_that_was_approved() {
    let nets = nets(1);
    assert_eq!(nets.encoder.num_params(), 35_584 + 8 * TABLES.kinds);
    assert_eq!(nets.core.num_params(), 87_552);
    assert_eq!(nets.policy.num_params(), 78_208);
    assert_eq!(
        nets.candidates.num_params(),
        5_760 + 16 * TABLES.affordances
    );
    assert_eq!(
        nets.salience.num_params(),
        10_243 + 8 * (TABLES.event_kinds + 1)
    );
    assert_eq!(nets.num_params(), 217_347 + 40 + 112 + 40);
}

/// A game with no kinds or affordances in its data has no learned vectors, and still runs.
#[test]
fn a_game_with_empty_tables_has_no_learned_vectors() {
    let empty = Tables {
        kinds: 0,
        affordances: 0,
        event_kinds: 0,
    };
    let nets = nets_for(empty, 1);
    assert_eq!(nets.encoder.num_params(), 35_584);
    assert_eq!(nets.candidates.num_params(), 5_760);
    assert_eq!(nets.salience.num_params(), 10_243 + 8, "the one-off's row");

    let device = cpu();
    let mut input = tick(2, 4, &device);
    input.percepts.kinds = whole([2, PERCEPTS], vec![0; 2 * PERCEPTS], &device);
    input.candidates.affordances = whole([2, 4], vec![0; 8], &device);
    let out = nets.tick(input);
    assert!(read(out.scores).iter().all(|score| score.is_finite()));
}

// --- the perception encoder ---

#[test]
fn the_encoder_gives_each_npc_a_summary_of_64_values() {
    let summary = nets(1).encoder.forward(percepts(3, 9, 1, &cpu()));
    assert_eq!(summary.dims(), [3, SUMMARY]);
    assert!(read(summary).iter().all(|value| value.is_finite()));
}

/// What sits in an empty slot is whatever was there before, so it must not count.
#[test]
fn an_empty_slots_contents_do_not_change_the_summary() {
    let device = cpu();
    let nets = nets(1);
    let filled = 5;
    let first = percepts(2, filled, 1, &device);
    let mut second = percepts(2, filled, 1, &device);
    // Different values and kinds everywhere, then the filled slots put back.
    let other = percepts(2, filled, 77, &device);
    let keep = first.present.clone().unsqueeze_dim::<3>(2).float();
    second.values = first.values.clone() * keep.clone() + other.values * (keep.neg() + 1.0);
    second.kinds = first
        .kinds
        .clone()
        .mask_fill(first.present.clone().bool_not(), 3);

    let a = read(nets.encoder.forward(first));
    let b = read(nets.encoder.forward(second));
    assert!(furthest(&a, &b) < SAME, "{}", furthest(&a, &b));
}

#[test]
fn a_filled_slots_contents_do_change_the_summary() {
    let device = cpu();
    let nets = nets(1);
    let a = read(nets.encoder.forward(percepts(1, 5, 1, &device)));
    let b = read(nets.encoder.forward(percepts(1, 5, 77, &device)));
    assert!(furthest(&a, &b) > 1.0e-3);
}

/// An NPC that perceives nothing gets a summary of zeros, not a division by nothing.
#[test]
fn an_npc_with_no_percepts_gets_a_summary_of_zeros() {
    let summary = read(nets(1).encoder.forward(percepts(2, 0, 1, &cpu())));
    assert_eq!(summary, vec![0.0; 2 * SUMMARY]);
}

/// A percept's kind reaches the summary through its learned vector, and a percept with no kind
/// (one past the last row) has none.
#[test]
fn a_percepts_kind_changes_the_summary() {
    let device = cpu();
    let nets = nets(1);
    let summary_with = |kind: i64| {
        let mut input = percepts(1, 1, 1, &device);
        input.kinds = whole([1, PERCEPTS], vec![kind; PERCEPTS], &device);
        read(nets.encoder.forward(input))
    };
    let none = summary_with(TABLES.kinds as i64);
    assert!(furthest(&summary_with(0), &summary_with(1)) > 1.0e-4);
    assert!(furthest(&summary_with(0), &none) > 1.0e-4);
    assert!(none.iter().all(|value| value.is_finite()));
}

#[test]
fn an_npcs_summary_does_not_depend_on_its_batch() {
    let device = cpu();
    let nets = nets(1);
    // Each NPC has a different number of percepts, so the masks differ within the batch.
    let mut input = percepts(3, 0, 1, &device);
    let filled = (0..3 * PERCEPTS)
        .map(|at| at % PERCEPTS < 2 + 5 * (at / PERCEPTS))
        .collect();
    input.present = flags([3, PERCEPTS], filled, &device);
    let alone: Vec<f32> = (0..3)
        .flat_map(|npc| {
            read(nets.encoder.forward(Percepts {
                values: only(&input.values, npc),
                kinds: input.kinds.clone().narrow(0, npc, 1),
                present: input.present.clone().narrow(0, npc, 1),
            }))
        })
        .collect();
    let together = read(nets.encoder.forward(input));
    assert!(
        furthest(&alone, &together) < SAME,
        "{}",
        furthest(&alone, &together)
    );
}

// --- the mind core ---

#[test]
fn the_core_gives_a_new_latent_state_within_one_of_zero() {
    let device = cpu();
    let nets = nets(1);
    let h = floats([4, HIDDEN], 4, &device);
    let next = nets.core.forward(
        floats([4, SUMMARY], 1, &device),
        floats([4, FEELINGS], 2, &device),
        floats([4, 1], 3, &device),
        h.clone(),
    );
    assert_eq!(next.dims(), [4, HIDDEN]);
    let next = read(next);
    assert!(next.iter().all(|value| value.abs() <= 1.0));
    assert!(furthest(&next, &read(h)) > 1.0e-3, "it moved");
}

/// One core runs at every tier's rate, so the time since the last tick is an input.
#[test]
fn the_time_since_the_last_tick_changes_the_new_state() {
    let device = cpu();
    let nets = nets(1);
    let after = |seconds: f32| {
        read(nets.core.forward(
            floats([1, SUMMARY], 1, &device),
            floats([1, FEELINGS], 2, &device),
            Tensor::from_data([[seconds]], &device),
            floats([1, HIDDEN], 4, &device),
        ))
    };
    assert!(furthest(&after(0.1), &after(1.0)) > 1.0e-4);
}

// --- the policy and its candidates ---

#[test]
fn the_policy_scores_every_candidate() {
    let device = cpu();
    let nets = nets(1);
    for count in [1, 5, 32, 100] {
        let wants = nets.policy.forward(
            floats([2, HIDDEN], 4, &device),
            floats([2, FEELINGS], 2, &device),
            floats([2, CHOOSING], 5, &device),
        );
        assert_eq!(wants.dims(), [2, HIDDEN]);
        let embedded = nets.candidates.embed(candidates(2, count, 6, &device));
        assert_eq!(embedded.dims(), [2, count, HIDDEN]);
        let scores = nets.candidates.score(embedded, wants);
        assert_eq!(scores.dims(), [2, count]);
        assert!(read(scores).iter().all(|score| score.is_finite()));
    }
}

/// A score is the candidate's 128 values dotted with the policy's 128.
#[test]
fn a_score_is_the_dot_product_of_candidate_and_policy() {
    let device = cpu();
    let nets = nets(1);
    let wants = nets.policy.forward(
        floats([2, HIDDEN], 4, &device),
        floats([2, FEELINGS], 2, &device),
        floats([2, CHOOSING], 5, &device),
    );
    let embedded = nets.candidates.embed(candidates(2, 3, 6, &device));
    let scores = read(nets.candidates.score(embedded.clone(), wants.clone()));
    let (wants, embedded) = (read(wants), read(embedded));
    for npc in 0..2 {
        for candidate in 0..3 {
            let by_hand: f32 = (0..HIDDEN)
                .map(|at| embedded[(npc * 3 + candidate) * HIDDEN + at] * wants[npc * HIDDEN + at])
                .sum();
            let score = scores[npc * 3 + candidate];
            assert!(
                (score - by_hand).abs() < 1.0e-3,
                "{score} against {by_hand}"
            );
        }
    }
}

/// Only a candidate that offers an affordance has an affordance's learned vector.
#[test]
fn the_affordance_counts_only_for_a_candidate_that_offers_one() {
    let device = cpu();
    let nets = nets(1);
    let embedded_with = |affordance: i64| {
        let mut input = candidates(1, 2, 6, &device);
        input.affordances = whole([1, 2], vec![affordance; 2], &device);
        read(nets.candidates.embed(input))
    };
    let (a, b) = (embedded_with(0), embedded_with(1));
    assert_eq!(a[..HIDDEN], b[..HIDDEN], "the idle candidate is the same");
    assert!(
        furthest(&a[HIDDEN..], &b[HIDDEN..]) > 1.0e-4,
        "the affordance one is not"
    );
    // The column the test relies on is the one the crate names.
    assert_eq!(AFFORDANCE_COLUMN, 1);
}

// --- the salience net ---

#[test]
fn the_salience_net_gives_three_verdicts_from_0_to_1() {
    let device = cpu();
    let nets = nets(1);
    // The last row is a one-off's.
    let kinds = whole([5], vec![0, 1, 2, 3, TABLES.event_kinds as i64], &device);
    let verdicts = nets.salience.forward(Events {
        values: floats([5, EVENT_VALUES], 8, &device),
        kinds,
    });
    assert_eq!(verdicts.dims(), [5, VERDICTS]);
    assert!(
        read(verdicts)
            .iter()
            .all(|verdict| (0.0..=1.0).contains(verdict))
    );
}

#[test]
fn the_kind_of_event_changes_the_verdicts() {
    let device = cpu();
    let nets = nets(1);
    let verdicts_for = |kind: i64| {
        read(nets.salience.forward(Events {
            values: floats([1, EVENT_VALUES], 8, &device),
            kinds: whole([1], vec![kind], &device),
        }))
    };
    assert!(furthest(&verdicts_for(0), &verdicts_for(1)) > 1.0e-5);
}

// --- a whole tick ---

/// A tick is the encoder, then the core, then the policy scoring the candidates from the new
/// state.
#[test]
fn a_tick_is_the_networks_run_in_order() {
    let device = cpu();
    let nets = nets(1);
    let out = nets.tick(tick(3, 6, &device));
    assert_eq!(out.h.dims(), [3, HIDDEN]);
    assert_eq!(out.scores.dims(), [3, 6]);

    let input = tick(3, 6, &device);
    let summary = nets.encoder.forward(input.percepts);
    let h = nets
        .core
        .forward(summary, input.feelings.clone(), input.elapsed, input.h);
    let wants = nets
        .policy
        .forward(h.clone(), input.feelings, input.choosing);
    let scores = nets
        .candidates
        .score(nets.candidates.embed(input.candidates), wants);
    assert!(furthest(&read(out.h), &read(h)) < SAME);
    assert!(furthest(&read(out.scores), &read(scores)) < SAME);
}

#[test]
fn an_npcs_tick_does_not_depend_on_its_batch() {
    let device = cpu();
    let nets = nets(1);
    let whole_batch = tick(4, 6, &device);
    let mut h = Vec::new();
    let mut scores = Vec::new();
    for npc in 0..4 {
        let out = nets.tick(Tick {
            percepts: Percepts {
                values: only(&whole_batch.percepts.values, npc),
                kinds: whole_batch.percepts.kinds.clone().narrow(0, npc, 1),
                present: whole_batch.percepts.present.clone().narrow(0, npc, 1),
            },
            feelings: only(&whole_batch.feelings, npc),
            elapsed: only(&whole_batch.elapsed, npc),
            h: only(&whole_batch.h, npc),
            choosing: only(&whole_batch.choosing, npc),
            candidates: Candidates {
                values: only(&whole_batch.candidates.values, npc),
                affordances: whole_batch.candidates.affordances.clone().narrow(0, npc, 1),
            },
        });
        h.extend(read(out.h));
        scores.extend(read(out.scores));
    }
    let together = nets.tick(whole_batch);
    assert!(furthest(&h, &read(together.h)) < SAME);
    assert!(furthest(&scores, &read(together.scores)) < 1.0e-4);
}

// --- seeds ---

#[test]
fn the_same_seed_gives_the_same_networks() {
    let device = cpu();
    let (a, b) = (nets(7), nets(7));
    let (a, b) = (a.tick(tick(2, 4, &device)), b.tick(tick(2, 4, &device)));
    assert_eq!(read(a.h), read(b.h));
    assert_eq!(read(a.scores), read(b.scores));
}

#[test]
fn a_different_seed_gives_different_networks() {
    let device = cpu();
    let (a, b) = (nets(7), nets(8));
    let (a, b) = (a.tick(tick(2, 4, &device)), b.tick(tick(2, 4, &device)));
    assert!(furthest(&read(a.h), &read(b.h)) > 1.0e-3);
}

/// Burn makes a layer's weights when they are first used. `seeded` makes them all at once, so
/// what a seed gives doesn't depend on what else is built or run in between.
#[test]
fn the_weights_are_made_when_the_networks_are_built() {
    let device = cpu();
    let first = nets(7);
    let _between = nets(8);
    let late = first.tick(tick(2, 4, &device));
    let fresh = nets(7).tick(tick(2, 4, &device));
    assert_eq!(read(late.h), read(fresh.h));
    assert_eq!(read(late.scores), read(fresh.scores));
}

// --- on the GPU ---

/// The same weights moved to the GPU give the same tick, to within what `f32` sums in a
/// different order allow. Built only with `--features gpu`; it needs a GPU that wgpu can use.
#[cfg(feature = "gpu")]
#[test]
fn a_tick_on_the_gpu_matches_the_cpu() {
    let on_cpu = nets(7);
    let gpu = engine_minds_nn::gpu();
    let on_gpu = on_cpu.clone().to_device(&gpu);

    let cpu_out = on_cpu.tick(tick(50, 32, &cpu()));
    let gpu_out = on_gpu.tick(tick(50, 32, &gpu));
    let (h, scores) = (read(cpu_out.h), read(cpu_out.scores));
    assert!(furthest(&h, &read(gpu_out.h)) < 1.0e-4);
    assert!(furthest(&scores, &read(gpu_out.scores)) < 1.0e-3);

    let events = |device: &Device| Events {
        values: floats([50, EVENT_VALUES], 8, device),
        kinds: whole([50], (0..50).map(|at| at % 5).collect(), device),
    };
    let cpu_verdicts = read(on_cpu.salience.forward(events(&cpu())));
    let gpu_verdicts = read(on_gpu.salience.forward(events(&gpu)));
    assert!(furthest(&cpu_verdicts, &gpu_verdicts) < 1.0e-4);
}

// --- plain numbers in and out ---

/// A tick's input as plain numbers, the same values `tick` builds as tensors.
fn tick_values(npcs: usize, count: usize) -> TickValues {
    let device = cpu();
    let input = tick(npcs, count, &device);
    let ints = |tensor: Tensor<2, Int>| tensor.into_data_as::<i64>().try_into_vec::<i64>().unwrap();
    TickValues {
        npcs,
        candidates: count,
        percepts: read(input.percepts.values),
        percept_kinds: ints(input.percepts.kinds),
        present: input
            .percepts
            .present
            .into_data()
            .try_into_vec::<bool>()
            .unwrap(),
        feelings: read(input.feelings),
        elapsed: read(input.elapsed),
        h: read(input.h),
        choosing: read(input.choosing),
        candidate_values: read(input.candidates.values),
        affordances: ints(input.candidates.affordances),
    }
}

/// A caller that keeps minds as plain numbers, as components do, gets the same tick without
/// naming a tensor.
#[test]
fn a_tick_from_plain_numbers_is_the_same_tick() {
    let device = cpu();
    let nets = nets(7);
    let from_tensors = nets.tick(tick(3, 6, &device));
    let from_numbers = nets.tick_values(&tick_values(3, 6), &device);
    assert_eq!(from_numbers.h, read(from_tensors.h));
    assert_eq!(from_numbers.scores, read(from_tensors.scores));
    assert_eq!(from_numbers.h.len(), 3 * HIDDEN);
    assert_eq!(from_numbers.scores.len(), 3 * 6);
}

#[test]
fn plain_numbers_of_the_wrong_length_are_refused() {
    let mut values = tick_values(3, 6);
    assert_eq!(values.problem(), None);
    values.feelings.pop();
    let problem = values.problem().expect("one value short");
    assert!(problem.contains("feelings"), "{problem}");
    assert!(problem.contains("99"), "{problem}");

    let mut values = tick_values(3, 6);
    values.affordances.push(0);
    assert!(values.problem().unwrap().contains("affordances"));
}

#[test]
#[should_panic(expected = "feelings")]
#[cfg(not(target_arch = "wasm32"))]
fn a_tick_from_numbers_of_the_wrong_length_panics() {
    let mut values = tick_values(3, 6);
    values.feelings.pop();
    nets(7).tick_values(&values, &cpu());
}

#[test]
fn verdicts_from_plain_numbers_are_the_same_verdicts() {
    let device = cpu();
    let nets = nets(7);
    let kinds = vec![0, 1, 2, 3, TABLES.event_kinds as i64];
    let from_tensors = nets.salience.forward(Events {
        values: floats([5, EVENT_VALUES], 8, &device),
        kinds: whole([5], kinds.clone(), &device),
    });
    let from_numbers = nets.judge_values(&values(5 * EVENT_VALUES, 8), &kinds, &device);
    assert_eq!(from_numbers, read(from_tensors));
}

// --- for callers that don't name Burn ---

/// Networks copied to a device give the same tick there.
#[test]
fn networks_copied_to_a_device_are_the_same_networks() {
    let device = cpu();
    let nets = nets(7);
    let copy = nets.on(&device);
    assert_eq!(
        copy.tick_values(&tick_values(2, 4), &device),
        nets.tick_values(&tick_values(2, 4), &device)
    );
}

#[test]
fn a_device_has_a_name_for_a_report() {
    let name = engine_minds_nn::device_name(&cpu());
    assert!(name.contains("CPU"), "{name}");
}

#[cfg(feature = "gpu")]
#[test]
fn the_gpu_devices_name_is_the_adapters() {
    let name = engine_minds_nn::device_name(&engine_minds_nn::gpu());
    assert!(!name.is_empty() && !name.contains("CPU (Flex)"), "{name}");
    eprintln!("the GPU device: {name}");
}
