//! Replays and golden hashes.
//!
//! [`replay`] runs a step function over recorded inputs and fingerprints the state with
//! [`StateHash`] at fixed checkpoints. Tests compare the checkpoints with goldens written as
//! constants in the test; the same test runs natively and as WebAssembly, so both builds must
//! reach the same hashes. Changing a golden means simulation behavior changed, and the commit
//! message must say what and why (CLAUDE.md rule 5).

use engine_core::state_hash::{StateHash, state_hash};
use std::fmt::Write;

/// `(step, hash)`: the state hash after `step` inputs have been applied.
pub type Checkpoint = (u64, u64);

/// Applies `inputs` to `state` in order with `step`, recording a checkpoint before the first
/// input, after every `every` inputs, and after the last input. Leaves `state` at the end.
pub fn replay<S: StateHash, I>(
    state: &mut S,
    inputs: &[I],
    every: usize,
    mut step: impl FnMut(&mut S, &I),
) -> Vec<Checkpoint> {
    assert!(every >= 1, "checkpoint spacing `every` must be at least 1");
    let mut checkpoints = vec![(0, state_hash(state))];
    for (i, input) in inputs.iter().enumerate() {
        step(state, input);
        let done = i + 1;
        if done % every == 0 || done == inputs.len() {
            checkpoints.push((done as u64, state_hash(state)));
        }
    }
    checkpoints
}

/// `None` if `actual` equals `golden`; otherwise a message naming the first checkpoint that
/// differs, followed by every actual checkpoint.
pub fn first_mismatch(actual: &[Checkpoint], golden: &[Checkpoint]) -> Option<String> {
    let index = (0..actual.len().max(golden.len())).find(|&i| actual.get(i) != golden.get(i))?;
    let describe = |c: Option<&Checkpoint>| match c {
        Some((step, hash)) => format!("step {step}, hash {hash:#018x}"),
        None => "none".to_string(),
    };
    let step = actual
        .get(index)
        .or(golden.get(index))
        .map(|c| c.0)
        .unwrap();
    let mut message = format!(
        "replay diverged at checkpoint {index} (step {step}):\n  golden: {}\n  actual: {}\n",
        describe(golden.get(index)),
        describe(actual.get(index)),
    );
    message.push_str("actual checkpoints: [");
    for (i, (step, hash)) in actual.iter().enumerate() {
        let sep = if i == 0 { "" } else { ", " };
        write!(message, "{sep}({step}, {hash:#018x})").unwrap();
    }
    message.push(']');
    Some(message)
}

/// Panics with [`first_mismatch`]'s message if `actual` differs from `golden`.
pub fn assert_golden(actual: &[Checkpoint], golden: &[Checkpoint]) {
    if let Some(message) = first_mismatch(actual, golden) {
        panic!("{message}");
    }
}
