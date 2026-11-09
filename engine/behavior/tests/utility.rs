//! M11 step 3: the utility selector. Each option scores its weight times the product of its
//! considerations (inputs clamped to [0, 1], shaped by an `Ease` or a piecewise curve), times
//! `1 + bonus` while it runs. The best positive score runs; ties go to the earlier option.

mod common;

use common::{Act, Ctx, In, build, tick};
use engine_behavior::Status::{Failure as F, Running as R, Success as S};
use engine_behavior::{Curve, action, option, utility};
use engine_core::ease::Ease;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn ctx(hunger: f64, fear: f64) -> Ctx {
    Ctx {
        hunger,
        fear,
        ..Ctx::default()
    }
}

fn ramp() -> Curve {
    Curve::Piecewise(vec![(0.0, 0.0), (0.5, 1.0), (1.0, 1.0)])
}

#[test]
fn scores_are_exact_for_known_inputs() {
    let tree = build(utility(vec![
        option(action(Act::Eat))
            .consider(In::Hunger, Curve::Ease(Ease::Linear))
            .weight(2.0),
        option(action(Act::Flee)).consider(In::Fear, ramp()),
        option(action(Act::Walk))
            .consider(In::Hunger, Curve::Ease(Ease::InQuad))
            .consider(In::Fear, Curve::Ease(Ease::Linear))
            .weight(0.5),
    ]));
    let brain = tree.brain();
    assert_eq!(
        tree.utility_scores(0, &brain, &ctx(0.75, 0.25)),
        Some(vec![1.5, 0.5, 0.5 * 0.5625 * 0.25])
    );
    assert_eq!(
        tree.utility_scores(1, &brain, &ctx(0.75, 0.25)),
        None,
        "not a utility node"
    );
    let mut brain = tree.brain();
    assert_eq!(
        tick(&tree, &mut brain, &ctx(0.75, 0.25)),
        (R, Some(Act::Eat))
    );
}

#[test]
fn a_zero_consideration_vetoes_its_option() {
    let tree = build(utility(vec![
        option(action(Act::Eat))
            .consider(In::Hunger, Curve::Ease(Ease::Linear))
            .consider(In::Fear, Curve::Ease(Ease::Linear))
            .weight(1000.0),
        option(action(Act::Walk)).consider(In::Hunger, Curve::Ease(Ease::Linear)),
    ]));
    let mut brain = tree.brain();
    assert_eq!(
        tick(&tree, &mut brain, &ctx(0.5, 0.0)),
        (R, Some(Act::Walk))
    );
}

#[test]
fn with_every_score_zero_it_fails_without_running_anything() {
    let tree = build(utility(vec![
        option(action(Act::Eat)).consider(In::Hunger, Curve::Ease(Ease::Linear)),
        option(action(Act::Walk)).consider(In::Fear, Curve::Ease(Ease::Linear)),
    ]));
    let mut brain = tree.brain();
    assert_eq!(tick(&tree, &mut brain, &ctx(0.0, -3.0)), (F, None));
}

#[test]
fn equal_scores_go_to_the_earlier_option() {
    let tree = build(utility(vec![
        option(action(Act::Sleep)).consider(In::Hunger, Curve::Ease(Ease::Linear)),
        option(action(Act::Eat)).consider(In::Fear, Curve::Ease(Ease::Linear)),
    ]));
    let mut brain = tree.brain();
    assert_eq!(
        tick(&tree, &mut brain, &ctx(0.5, 0.5)),
        (R, Some(Act::Sleep))
    );
}

#[test]
fn the_running_option_keeps_its_bonus_against_dithering() {
    let options = |bonus: f64| {
        utility(vec![
            option(action(Act::Eat))
                .consider(In::Hunger, Curve::Ease(Ease::Linear))
                .running_bonus(bonus),
            option(action(Act::Walk)).consider(In::Fear, Curve::Ease(Ease::Linear)),
        ])
    };
    let with = build(options(0.5));
    let mut brain = with.brain();
    assert_eq!(tick(&with, &mut brain, &ctx(0.5, 0.4)), (R, Some(Act::Eat)));
    assert_eq!(
        with.utility_scores(0, &brain, &ctx(0.5, 0.6)),
        Some(vec![0.75, 0.6])
    );
    assert_eq!(tick(&with, &mut brain, &ctx(0.5, 0.6)), (R, Some(Act::Eat)));
    // Above the bonus, the other option takes over and the bonus moves with the running option.
    assert_eq!(
        tick(&with, &mut brain, &ctx(0.5, 0.8)),
        (R, Some(Act::Walk))
    );
    assert_eq!(
        with.utility_scores(0, &brain, &ctx(0.5, 0.8)),
        Some(vec![0.5, 0.8])
    );

    let without = build(options(0.0));
    let mut brain = without.brain();
    assert_eq!(
        tick(&without, &mut brain, &ctx(0.5, 0.4)),
        (R, Some(Act::Eat))
    );
    assert_eq!(
        tick(&without, &mut brain, &ctx(0.5, 0.6)),
        (R, Some(Act::Walk))
    );
}

#[test]
fn the_bonus_ends_when_the_option_finishes() {
    let tree = build(utility(vec![
        option(action(Act::Eat))
            .consider(In::Hunger, Curve::Ease(Ease::Linear))
            .running_bonus(1.0),
        option(action(Act::Walk)).consider(In::Fear, Curve::Ease(Ease::Linear)),
    ]));
    let mut brain = tree.brain();
    tick(&tree, &mut brain, &ctx(0.5, 0.4));
    brain.report(S);
    assert_eq!(tick(&tree, &mut brain, &ctx(0.5, 0.4)), (S, None));
    assert_eq!(
        tree.utility_scores(0, &brain, &ctx(0.5, 0.4)),
        Some(vec![0.5, 0.4])
    );
}

#[test]
fn ease_curves_equal_the_engine_ease_clamped_to_0_and_1() {
    for ease in Ease::FUNCTIONS {
        for i in 0..=64 {
            let x = i as f64 / 64.0;
            let expected = ease.apply(x).clamp(0.0, 1.0);
            assert_eq!(Curve::Ease(ease).apply(x), expected, "{ease:?} at {x}");
        }
    }
}

#[test]
fn inputs_are_clamped_to_0_and_1() {
    let curve = Curve::Ease(Ease::Linear);
    assert_eq!(curve.apply(-2.0), 0.0);
    assert_eq!(curve.apply(7.0), 1.0);
    assert_eq!(curve.apply(f64::NAN), 0.0);
    assert_eq!(Curve::Ease(Ease::InQuad).apply(0.5), 0.25);
}

#[test]
fn piecewise_curves_are_straight_between_points_and_flat_beyond() {
    let curve = Curve::Piecewise(vec![(0.25, 0.5), (0.5, 1.0), (0.75, 0.0)]);
    let cases = [
        (0.0, 0.5),
        (0.25, 0.5),
        (0.375, 0.75),
        (0.5, 1.0),
        (0.625, 0.5),
        (0.75, 0.0),
        (1.0, 0.0),
    ];
    for (x, y) in cases {
        assert_eq!(curve.apply(x), y, "at {x}");
    }
    assert_eq!(Curve::Piecewise(vec![(0.5, 0.3)]).apply(0.9), 0.3);
}
