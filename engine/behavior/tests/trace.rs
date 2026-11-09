//! M11 step 6: a text trace per step, on demand: each node visited in depth-first order with its
//! status, plus utility scores, random choices, cooldowns and timeouts. It is never state.

mod common;

use common::{Act, Cond, Ctx, In, T, build, dice};
use engine_behavior::{
    Curve, Status, action, condition, cooldown, option, random, selector, sequence, timeout,
    utility,
};
use engine_core::ease::Ease;
use engine_core::state_hash::state_hash;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn herd_tree() -> T {
    build(selector(vec![
        sequence(vec![condition(Cond::Scared), action(Act::Flee)]),
        utility(vec![
            option(action(Act::Eat)).consider(In::Hunger, Curve::Ease(Ease::Linear)),
            option(action(Act::Walk)).consider(In::Fear, Curve::Ease(Ease::Linear)),
        ]),
    ]))
}

#[test]
fn a_traced_tick_reads_as_the_path_through_the_tree() {
    let tree = herd_tree();
    let mut brain = tree.brain();
    let mut trace = String::new();
    let ctx = Ctx {
        hunger: 0.5,
        fear: 0.25,
        ..Ctx::default()
    };
    tree.tick_traced(&mut brain, &ctx, dice(0), &mut trace);
    brain.report(Status::Success);
    let scared = Ctx {
        scared: true,
        ..Ctx::default()
    };
    tree.tick_traced(&mut brain, &scared, dice(1), &mut trace);
    assert_eq!(
        trace,
        "tick 0\n\
         #0 selector -> running\n\
         \x20 #1 sequence -> failure\n\
         \x20   #2 condition Scared -> failure\n\
         \x20 #4 utility -> running\n\
         \x20   scores [0.5, 0.25]\n\
         \x20   #5 action Eat -> running\n\
         tick 1\n\
         #0 selector -> running\n\
         \x20 #1 sequence -> running\n\
         \x20   #2 condition Scared -> success\n\
         \x20   #3 action Flee -> running\n"
    );
}

#[test]
fn traces_note_random_choices_cooldowns_and_timeouts() {
    let tree = build(selector(vec![
        cooldown(5, condition(Cond::No)),
        timeout(1, action(Act::Sleep)),
        random(vec![(1.0, action(Act::Walk))]),
    ]));
    let mut brain = tree.brain();
    let ctx = Ctx::default();
    let mut trace = String::new();
    for step in 0..2 {
        tree.tick_traced(&mut brain, &ctx, dice(step), &mut trace);
    }
    assert_eq!(
        trace,
        "tick 0\n\
         #0 selector -> running\n\
         \x20 #1 cooldown 5 steps -> failure\n\
         \x20   #2 condition No -> failure\n\
         \x20 #3 timeout 1 steps -> running\n\
         \x20   #4 action Sleep -> running\n\
         tick 1\n\
         #0 selector -> running\n\
         \x20 #1 cooldown 5 steps -> failure\n\
         \x20   cooling until tick 6\n\
         \x20 #3 timeout 1 steps -> failure\n\
         \x20   timed out\n\
         \x20 #5 random -> running\n\
         \x20   chose #6\n\
         \x20   #6 action Walk -> running\n"
    );
}

#[test]
fn tracing_never_changes_the_brain() {
    let tree = herd_tree();
    let mut plain = tree.brain();
    let mut traced = tree.brain();
    let mut trace = String::new();
    for step in 0..40 {
        let ctx = Ctx {
            scared: step % 7 == 3,
            hunger: (step % 5) as f64 / 4.0,
            fear: (step % 3) as f64 / 2.0,
            ..Ctx::default()
        };
        let a = tree.tick(&mut plain, &ctx, dice(step));
        let b = tree.tick_traced(&mut traced, &ctx, dice(step), &mut trace);
        assert_eq!(a, b);
        if step % 4 == 0 {
            plain.report(Status::Success);
            traced.report(Status::Success);
        }
        assert_eq!(state_hash(&plain), state_hash(&traced), "step {step}");
        assert_eq!(plain, traced);
    }
    assert!(trace.lines().count() > 40);
}
