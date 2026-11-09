//! M11 step 1: trees as Rust values, checked by `Tree::build`, which returns every problem.

mod common;

use common::{Act, Cond, In, N, build};
use engine_behavior::{
    BuildError, BuildErrorKind, Curve, Tree, action, condition, cooldown, invert, option, random,
    repeat, selector, selector_with_memory, sequence, sequence_with_memory, succeed, timeout,
    utility,
};
use engine_core::ease::Ease;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn errors(root: N) -> Vec<BuildError> {
    match Tree::build(root) {
        Ok(_) => Vec::new(),
        Err(e) => e,
    }
}

fn kinds(root: N) -> Vec<(u32, BuildErrorKind)> {
    errors(root).into_iter().map(|e| (e.node, e.kind)).collect()
}

fn hunger() -> Curve {
    Curve::Ease(Ease::Linear)
}

#[test]
fn a_good_tree_builds() {
    let tree = build(selector(vec![
        sequence(vec![condition(Cond::Scared), action(Act::Flee)]),
        action(Act::Walk),
    ]));
    assert_eq!(tree.len(), 5);
}

#[test]
fn empty_composites_are_errors() {
    assert_eq!(
        kinds(sequence(vec![])),
        [(0, BuildErrorKind::EmptyComposite)]
    );
    assert_eq!(
        kinds(selector_with_memory(vec![])),
        [(0, BuildErrorKind::EmptyComposite)]
    );
    assert_eq!(
        kinds(utility(vec![])),
        [(0, BuildErrorKind::EmptyComposite)]
    );
    assert_eq!(kinds(random(vec![])), [(0, BuildErrorKind::EmptyComposite)]);
}

#[test]
fn a_utility_option_needs_a_consideration() {
    let root = utility(vec![
        option(action(Act::Eat)).consider(In::Hunger, hunger()),
        option(action(Act::Walk)),
    ]);
    assert_eq!(kinds(root), [(0, BuildErrorKind::NoConsiderations)]);
}

#[test]
fn children_that_can_never_run_are_errors() {
    // A selector child after one that can't fail.
    let root = selector(vec![succeed(action(Act::Walk)), action(Act::Eat)]);
    assert_eq!(kinds(root), [(0, BuildErrorKind::Unreachable { child: 3 })]);
    // A sequence child after one that can't succeed.
    let root = sequence(vec![
        invert(succeed(condition(Cond::Yes))),
        action(Act::Eat),
    ]);
    assert_eq!(kinds(root), [(0, BuildErrorKind::Unreachable { child: 4 })]);
    // An option of weight 0, and a random child of weight 0.
    let root = utility(vec![
        option(action(Act::Eat)).consider(In::Hunger, hunger()),
        option(action(Act::Walk))
            .consider(In::Fear, hunger())
            .weight(0.0),
    ]);
    assert_eq!(kinds(root), [(0, BuildErrorKind::Unreachable { child: 2 })]);
    let root = random(vec![(1.0, action(Act::Eat)), (0.0, action(Act::Walk))]);
    assert_eq!(kinds(root), [(0, BuildErrorKind::Unreachable { child: 2 })]);
}

#[test]
fn reachability_follows_what_each_child_can_report() {
    // Cooldowns and timeouts can always fail, so what follows them in a selector is reachable.
    assert!(
        errors(selector(vec![
            cooldown(5, succeed(action(Act::Walk))),
            action(Act::Eat)
        ]))
        .is_empty()
    );
    assert!(
        errors(selector(vec![
            timeout(5, succeed(action(Act::Walk))),
            action(Act::Eat)
        ]))
        .is_empty()
    );
    // A child that can succeed keeps a sequence's later children reachable, and a selector
    // whose only child can't succeed can't succeed either.
    assert!(
        errors(sequence(vec![
            succeed(condition(Cond::No)),
            action(Act::Eat)
        ]))
        .is_empty()
    );
    let root = sequence_with_memory(vec![
        selector(vec![invert(succeed(condition(Cond::No)))]),
        action(Act::Eat),
    ]);
    assert_eq!(kinds(root), [(0, BuildErrorKind::Unreachable { child: 5 })]);
    // Repeat passes its child's outcomes through.
    let root = selector(vec![
        repeat(2, succeed(action(Act::Walk))),
        action(Act::Eat),
    ]);
    assert_eq!(kinds(root), [(0, BuildErrorKind::Unreachable { child: 4 })]);
}

#[test]
fn zero_counts_are_errors() {
    assert_eq!(
        kinds(repeat(0, action(Act::Walk))),
        [(0, BuildErrorKind::ZeroCount)]
    );
    assert_eq!(
        kinds(cooldown(0, action(Act::Walk))),
        [(0, BuildErrorKind::ZeroCount)]
    );
    assert_eq!(
        kinds(timeout(0, action(Act::Walk))),
        [(0, BuildErrorKind::ZeroCount)]
    );
}

#[test]
fn bad_weights_and_curves_are_errors() {
    let root = utility(vec![
        option(action(Act::Eat))
            .consider(In::Hunger, hunger())
            .weight(-1.0),
        option(action(Act::Walk))
            .consider(In::Fear, hunger())
            .running_bonus(f64::INFINITY),
        option(action(Act::Sleep)).consider(In::Raw, Curve::Piecewise(vec![])),
        option(action(Act::Flee)).consider(In::Raw, Curve::Piecewise(vec![(0.5, 0.0), (0.5, 1.0)])),
        option(action(Act::Flee)).consider(In::Raw, Curve::Piecewise(vec![(0.0, f64::NAN)])),
    ]);
    assert_eq!(
        kinds(root),
        [
            (0, BuildErrorKind::BadWeight { value: -1.0 }),
            (
                0,
                BuildErrorKind::BadWeight {
                    value: f64::INFINITY
                }
            ),
            (0, BuildErrorKind::BadCurve),
            (0, BuildErrorKind::BadCurve),
            (0, BuildErrorKind::BadCurve),
        ]
    );
    let nan = errors(random(vec![(f64::NAN, action(Act::Eat))]));
    assert_eq!(nan.len(), 1);
    assert!(matches!(nan[0].kind, BuildErrorKind::BadWeight { value } if value.is_nan()));
}

#[test]
fn every_error_is_returned_at_once_with_its_node() {
    let root = selector(vec![
        sequence(vec![]),
        repeat(0, action(Act::Walk)),
        succeed(action(Act::Eat)),
        action(Act::Sleep),
    ]);
    assert_eq!(
        kinds(root),
        [
            (1, BuildErrorKind::EmptyComposite),
            (2, BuildErrorKind::ZeroCount),
            (0, BuildErrorKind::Unreachable { child: 6 }),
        ]
    );
}

#[test]
fn errors_read_as_sentences() {
    let text: Vec<String> = errors(selector(vec![succeed(action(Act::Walk)), sequence(vec![])]))
        .iter()
        .map(|e| e.to_string())
        .collect();
    assert_eq!(
        text,
        [
            "node #3 has no children",
            "node #0's child #3 can never run"
        ]
    );
}

#[test]
fn the_plan_lists_every_node_in_depth_first_order() {
    let tree = build(selector(vec![
        sequence(vec![condition(Cond::Scared), action(Act::Flee)]),
        utility(vec![
            option(action(Act::Eat))
                .consider(In::Hunger, hunger())
                .running_bonus(0.25),
            option(action(Act::Walk))
                .consider(In::Fear, hunger())
                .consider(In::Raw, hunger())
                .weight(0.5),
        ]),
        random(vec![
            (1.0, action(Act::Sleep)),
            (3.0, cooldown(30, action(Act::Walk))),
        ]),
        sequence_with_memory(vec![
            timeout(10, invert(condition(Cond::Hungry))),
            repeat(2, succeed(action(Act::Eat))),
        ]),
    ]));
    assert_eq!(
        tree.plan(),
        "#0 selector\n\
         \x20 #1 sequence\n\
         \x20   #2 condition Scared\n\
         \x20   #3 action Flee\n\
         \x20 #4 utility #5 x1 [Hunger] bonus 0.25; #6 x0.5 [Fear, Raw]\n\
         \x20   #5 action Eat\n\
         \x20   #6 action Walk\n\
         \x20 #7 random #8 x1, #9 x3\n\
         \x20   #8 action Sleep\n\
         \x20   #9 cooldown 30 steps\n\
         \x20     #10 action Walk\n\
         \x20 #11 sequence with memory\n\
         \x20   #12 timeout 10 steps\n\
         \x20     #13 invert\n\
         \x20       #14 condition Hungry\n\
         \x20   #15 repeat 2\n\
         \x20     #16 succeed\n\
         \x20       #17 action Eat\n"
    );
}
