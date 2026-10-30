//! The replay runner hashes state at fixed checkpoints, and golden assertions name the first
//! checkpoint where a replay diverges.

use engine_core::state_hash::state_hash;
use engine_testkit::replay::{assert_golden, first_mismatch, replay};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn add(total: &mut u64, input: &u64) {
    *total = total.wrapping_mul(31).wrapping_add(*input);
}

#[test]
fn checkpoints_at_the_start_every_n_steps_and_the_end() {
    let inputs: Vec<u64> = (1..=10).collect();
    let steps: Vec<u64> = replay(&mut 0u64, &inputs, 4, add)
        .iter()
        .map(|c| c.0)
        .collect();
    assert_eq!(steps, [0, 4, 8, 10]);
}

#[test]
fn the_end_is_not_repeated_when_it_falls_on_a_checkpoint() {
    let inputs = [1u64; 8];
    let steps: Vec<u64> = replay(&mut 0u64, &inputs, 4, add)
        .iter()
        .map(|c| c.0)
        .collect();
    assert_eq!(steps, [0, 4, 8]);
}

#[test]
fn no_inputs_gives_only_the_start() {
    let checkpoints = replay(&mut 5u64, &[] as &[u64], 3, add);
    assert_eq!(checkpoints, [(0, state_hash(&5u64))]);
}

#[test]
fn each_checkpoint_is_the_state_hash_after_that_many_steps() {
    let inputs: Vec<u64> = (1..=6).collect();
    let checkpoints = replay(&mut 0u64, &inputs, 3, add);
    let mut expected = Vec::new();
    let mut total = 0u64;
    expected.push((0, state_hash(&total)));
    for (i, input) in inputs.iter().enumerate() {
        add(&mut total, input);
        if (i + 1) % 3 == 0 {
            expected.push(((i + 1) as u64, state_hash(&total)));
        }
    }
    assert_eq!(checkpoints, expected);
}

#[test]
fn inputs_are_applied_in_order_and_the_state_is_left_at_the_end() {
    let mut seen = Vec::new();
    let mut state = 0u64;
    replay(&mut state, &[3u64, 1, 2], 1, |s, i| {
        seen.push(*i);
        add(s, i);
    });
    assert_eq!(seen, [3, 1, 2]);
    assert_eq!(state, ((3 * 31) + 1) * 31 + 2);
}

#[test]
fn matching_replays_have_no_mismatch() {
    let golden = [(0, 10), (4, 20)];
    assert_eq!(first_mismatch(&golden, &golden), None);
    assert_golden(&golden, &golden);
}

#[test]
fn a_mismatch_names_the_first_differing_checkpoint() {
    let golden = [(0, 10), (4, 20), (8, 30)];
    let actual = [(0, 10), (4, 21), (8, 31)];
    let message = first_mismatch(&actual, &golden).expect("they differ");
    assert!(message.contains("checkpoint 1 (step 4)"), "{message}");
    assert!(message.contains("0x0000000000000014"), "{message}");
    assert!(message.contains("0x0000000000000015"), "{message}");
}

#[test]
fn a_missing_or_extra_checkpoint_is_a_mismatch() {
    let golden = [(0, 10), (4, 20)];
    let short = first_mismatch(&golden[..1], &golden).expect("shorter");
    assert!(short.contains("checkpoint 1"), "{short}");
    let long = first_mismatch(&[(0, 10), (4, 20), (8, 30)], &golden).expect("longer");
    assert!(long.contains("checkpoint 2"), "{long}");
}

#[test]
fn a_different_checkpoint_step_is_a_mismatch() {
    let message = first_mismatch(&[(0, 10), (5, 20)], &[(0, 10), (4, 20)]).expect("steps differ");
    assert!(message.contains("checkpoint 1"), "{message}");
}

#[test]
fn a_mismatch_message_lists_the_actual_checkpoints_to_compare() {
    let message = first_mismatch(&[(0, 1), (4, 2)], &[(0, 1), (4, 3)]).unwrap();
    assert!(
        message.contains("(0, 0x0000000000000001), (4, 0x0000000000000002)"),
        "{message}"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "checkpoint 1 (step 4)")]
fn assert_golden_panics_on_a_mismatch() {
    assert_golden(&[(0, 10), (4, 21)], &[(0, 10), (4, 20)]);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "every")]
fn checkpoint_spacing_must_be_at_least_one() {
    replay(&mut 0u64, &[1u64], 0, add);
}
