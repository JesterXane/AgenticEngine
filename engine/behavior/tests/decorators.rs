//! M11 step 5: decorators, counted in steps (brain ticks) so they stay exact.

mod common;

use common::{Act, Cond, Ctx, build, script};
use engine_behavior::Status::{Failure as F, Running as R, Success as S};
use engine_behavior::{action, condition, cooldown, invert, repeat, succeed, timeout};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use Act::Walk;

fn statuses(got: &[(engine_behavior::Status, Option<Act>)]) -> Vec<engine_behavior::Status> {
    got.iter().map(|&(s, _)| s).collect()
}

#[test]
fn repeat_runs_an_action_until_it_has_succeeded_n_times() {
    let tree = build(repeat(3, action(Walk)));
    let got = script(&tree, &Ctx::default(), &[Some(S); 4]);
    assert_eq!(
        got,
        [(R, Some(Walk)), (R, Some(Walk)), (R, Some(Walk)), (S, None)]
    );
}

#[test]
fn repeat_starts_each_run_afresh() {
    let tree = build(repeat(3, action(Walk)));
    let mut brain = tree.brain();
    let ctx = Ctx::default();
    tree.tick(&mut brain, &ctx, common::dice(0));
    brain.report(S);
    tree.tick(&mut brain, &ctx, common::dice(1));
    assert!(brain.intent_is_new(), "the second walk is a new one");
}

#[test]
fn repeat_over_conditions_finishes_in_one_tick() {
    let ctx = Ctx::default();
    let tree = build(repeat(3, condition(Cond::CountA)));
    assert_eq!(script(&tree, &ctx, &[None]), [(S, None)]);
    assert_eq!(ctx.count_a.get(), 3);
    let tree = build(repeat(3, condition(Cond::No)));
    assert_eq!(script(&tree, &ctx, &[None]), [(F, None)]);
}

#[test]
fn repeat_fails_as_soon_as_its_child_fails_and_forgets_its_count() {
    let tree = build(repeat(2, action(Walk)));
    let got = script(
        &tree,
        &Ctx::default(),
        &[Some(S), Some(F), None, Some(S), Some(S), None],
    );
    assert_eq!(
        statuses(&got),
        [R, R, F, R, R, S],
        "after the failure it needs two more successes"
    );
}

#[test]
fn cooldown_fails_for_exactly_n_steps_after_its_child_finishes() {
    let tree = build(cooldown(3, condition(Cond::Yes)));
    let got = script(&tree, &Ctx::default(), &[None; 9]);
    assert_eq!(statuses(&got), [S, F, F, F, S, F, F, F, S]);
}

#[test]
fn cooldown_starts_when_a_running_child_finishes() {
    let tree = build(cooldown(3, action(Walk)));
    let got = script(
        &tree,
        &Ctx::default(),
        &[None, Some(F), None, None, None, None, None],
    );
    // Step 2 reads the failure; steps 3 to 5 cool down; step 6 runs again.
    assert_eq!(statuses(&got), [R, R, F, F, F, F, R]);
}

#[test]
fn timeout_fails_once_its_child_has_run_n_steps() {
    let tree = build(timeout(3, action(Walk)));
    let got = script(&tree, &Ctx::default(), &[None; 8]);
    assert_eq!(statuses(&got), [R, R, R, F, R, R, R, F]);
    assert_eq!(
        got[3].1, None,
        "the timed-out action is no longer the intent"
    );
}

#[test]
fn timeout_passes_a_finish_in_time_through() {
    let tree = build(timeout(3, action(Walk)));
    let got = script(&tree, &Ctx::default(), &[None, Some(S), None]);
    assert_eq!(statuses(&got), [R, R, S]);
}

#[test]
fn invert_and_succeed_truth_tables() {
    let ctx = Ctx::default();
    let cases = [
        (invert(condition(Cond::Yes)), F),
        (invert(condition(Cond::No)), S),
        (invert(action(Walk)), R),
        (succeed(condition(Cond::No)), S),
        (succeed(condition(Cond::Yes)), S),
        (succeed(action(Walk)), R),
    ];
    for (i, (root, expected)) in cases.into_iter().enumerate() {
        assert_eq!(
            script(&build(root), &ctx, &[None])[0].0,
            expected,
            "case {i}"
        );
    }
    let tree = build(succeed(action(Walk)));
    assert_eq!(statuses(&script(&tree, &ctx, &[Some(F), None])), [R, S]);
    let tree = build(invert(action(Walk)));
    assert_eq!(statuses(&script(&tree, &ctx, &[Some(F), None])), [R, S]);
}
