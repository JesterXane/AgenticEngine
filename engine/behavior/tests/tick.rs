//! M11 step 2: ticking from the root every step with a per-entity `BrainState`. Actions become
//! the entity's intent; the game reports how they went, and the tree reads that report on the
//! next tick.

mod common;

use common::{Act, Cond, Ctx, build, script, tick};
use engine_behavior::Status::{Failure as F, Running as R, Success as S};
use engine_behavior::{
    action, condition, selector, selector_with_memory, sequence, sequence_with_memory,
};
use engine_core::state_hash::{StateHasher, state_hash};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use Act::{Eat, Flee, Walk};

fn calm() -> Ctx {
    Ctx::default()
}

fn scared() -> Ctx {
    Ctx {
        scared: true,
        ..Ctx::default()
    }
}

#[test]
fn a_sequence_with_memory_runs_its_actions_in_turn() {
    let tree = build(sequence_with_memory(vec![action(Walk), action(Eat)]));
    let got = script(&tree, &calm(), &[Some(S), None, Some(S), None, None]);
    assert_eq!(
        got,
        [
            (R, Some(Walk)),
            (R, Some(Eat)),
            (R, Some(Eat)),
            (S, None),
            (R, Some(Walk)),
        ]
    );
    let got = script(&tree, &calm(), &[Some(F), None]);
    assert_eq!(got, [(R, Some(Walk)), (F, None)]);
}

#[test]
fn a_sequence_without_memory_starts_again_from_its_first_child() {
    // So a finished action earlier in it starts again: memoryless sequences are for guards.
    let tree = build(sequence(vec![action(Walk), action(Eat)]));
    let got = script(&tree, &calm(), &[Some(S), None, None]);
    assert_eq!(got, [(R, Some(Walk)), (R, Some(Eat)), (R, Some(Walk))]);
}

#[test]
fn a_selector_with_memory_falls_through_failures() {
    let tree = build(selector_with_memory(vec![action(Walk), action(Eat)]));
    let got = script(&tree, &calm(), &[Some(F), None, Some(S), None]);
    assert_eq!(
        got,
        [(R, Some(Walk)), (R, Some(Eat)), (R, Some(Eat)), (S, None)]
    );
}

#[test]
fn a_selector_without_memory_tries_its_first_child_again() {
    let tree = build(selector(vec![action(Walk), action(Eat)]));
    let got = script(&tree, &calm(), &[Some(F), None, None]);
    assert_eq!(got, [(R, Some(Walk)), (R, Some(Eat)), (R, Some(Walk))]);
}

#[test]
fn composites_over_conditions_finish_in_one_tick() {
    let yes = || condition(Cond::Yes);
    let no = || condition(Cond::No);
    let cases = [
        (sequence(vec![yes(), yes()]), S),
        (sequence(vec![yes(), no()]), F),
        (sequence_with_memory(vec![no(), yes()]), F),
        (selector(vec![no(), yes()]), S),
        (selector(vec![no(), no()]), F),
        (selector_with_memory(vec![yes(), no()]), S),
    ];
    for (i, (root, expected)) in cases.into_iter().enumerate() {
        let tree = build(root);
        assert_eq!(
            script(&tree, &calm(), &[None]),
            [(expected, None)],
            "case {i}"
        );
    }
}

#[test]
fn the_reactive_selector_aborts_a_lower_priority_running_child() {
    let tree = build(selector(vec![
        sequence(vec![condition(Cond::Scared), action(Flee)]),
        action(Walk),
    ]));
    let mut brain = tree.brain();
    assert_eq!(tick(&tree, &mut brain, &calm()), (R, Some(Walk)));
    assert!(brain.intent_is_new());
    assert_eq!(tick(&tree, &mut brain, &calm()), (R, Some(Walk)));
    assert!(!brain.intent_is_new());
    assert_eq!(tick(&tree, &mut brain, &scared()), (R, Some(Flee)));
    assert!(brain.intent_is_new());
    assert_eq!(tick(&tree, &mut brain, &calm()), (R, Some(Walk)));
    assert!(brain.intent_is_new(), "the aborted walk starts again");
}

#[test]
fn a_selector_with_memory_doesnt_look_back_while_a_child_runs() {
    let tree = build(selector_with_memory(vec![
        sequence(vec![condition(Cond::Scared), action(Flee)]),
        action(Walk),
    ]));
    let mut brain = tree.brain();
    assert_eq!(tick(&tree, &mut brain, &calm()), (R, Some(Walk)));
    assert_eq!(tick(&tree, &mut brain, &scared()), (R, Some(Walk)));
}

#[test]
fn an_aborted_branch_forgets_where_it_was() {
    let tree = build(selector(vec![
        sequence(vec![condition(Cond::Scared), action(Flee)]),
        sequence_with_memory(vec![action(Walk), action(Eat)]),
    ]));
    let mut brain = tree.brain();
    assert_eq!(tick(&tree, &mut brain, &calm()), (R, Some(Walk)));
    brain.report(S);
    assert_eq!(tick(&tree, &mut brain, &calm()), (R, Some(Eat)));
    assert_eq!(tick(&tree, &mut brain, &scared()), (R, Some(Flee)));
    assert_eq!(
        tick(&tree, &mut brain, &calm()),
        (R, Some(Walk)),
        "starts from the first action, not the eat it was on"
    );
}

#[test]
fn a_report_is_read_on_the_next_tick() {
    let tree = build(action(Walk));
    let mut brain = tree.brain();
    assert_eq!(tick(&tree, &mut brain, &calm()), (R, Some(Walk)));
    brain.report(S);
    assert_eq!(
        tree.intent(&brain),
        Some(&Walk),
        "nothing changes until the tick"
    );
    assert_eq!(tick(&tree, &mut brain, &calm()), (S, None));
    assert_eq!(brain.intent_node(), None);
}

#[test]
fn reporting_running_is_the_same_as_no_report() {
    let tree = build(action(Walk));
    let mut brain = tree.brain();
    tick(&tree, &mut brain, &calm());
    brain.report(R);
    assert_eq!(tick(&tree, &mut brain, &calm()), (R, Some(Walk)));
    assert!(!brain.intent_is_new());
}

#[test]
fn a_report_for_an_abandoned_intent_is_dropped() {
    let tree = build(selector(vec![
        sequence(vec![condition(Cond::Scared), action(Flee)]),
        action(Walk),
    ]));
    let mut brain = tree.brain();
    tick(&tree, &mut brain, &calm());
    brain.report(F);
    assert_eq!(tick(&tree, &mut brain, &scared()), (R, Some(Flee)));
    assert_eq!(tick(&tree, &mut brain, &calm()), (R, Some(Walk)));
}

#[test]
fn ticks_are_counted() {
    let tree = build(action(Walk));
    let mut brain = tree.brain();
    for _ in 0..5 {
        tick(&tree, &mut brain, &calm());
    }
    assert_eq!(brain.ticks(), 5);
}

#[test]
#[should_panic(expected = "another tree")]
fn a_brain_from_another_tree_is_refused() {
    let small = build(action(Walk));
    let big = build(sequence(vec![action(Walk), action(Eat)]));
    let mut brain = small.brain();
    big.tick(&mut brain, &calm(), common::dice(0));
}

#[test]
fn a_fresh_brain_hashes_to_its_documented_bytes() {
    let tree = build(sequence(vec![action(Walk), action(Eat)]));
    let mut expected = StateHasher::new();
    expected.write_bytes(&0u32.to_le_bytes()); // ticks
    expected.write_bytes(&[0]); // no intent
    expected.write_bytes(&0u32.to_le_bytes());
    expected.write_bytes(&[0]); // not fresh
    expected.write_bytes(&[0]); // no report
    expected.write_bytes(&3u64.to_le_bytes()); // memory
    expected.write_bytes(&[0; 12]);
    expected.write_bytes(&3u64.to_le_bytes()); // running
    expected.write_bytes(&[0; 3]);
    assert_eq!(state_hash(&tree.brain()), expected.finish());
}

#[test]
fn the_brain_hash_follows_its_state() {
    let tree = build(sequence_with_memory(vec![action(Walk), action(Eat)]));
    let run = |reports: &[Option<engine_behavior::Status>]| {
        let mut brain = tree.brain();
        for r in reports {
            tick(&tree, &mut brain, &calm());
            if let Some(r) = r {
                brain.report(*r);
            }
        }
        state_hash(&brain)
    };
    assert_eq!(run(&[Some(S), None]), run(&[Some(S), None]));
    assert_ne!(run(&[Some(S), None]), run(&[None, None]));
    assert_ne!(run(&[None]), run(&[Some(S)]), "a pending report is state");
}
