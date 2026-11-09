//! M11 step 4: the weighted random selector, through stateless `hash3` of (entity slot, step,
//! node index) under the seed.

mod common;

use common::{Act, Cond, Ctx, T, build};
use engine_behavior::{BrainState, Dice, Status, action, condition, random};
use engine_core::hash::{hash3, to_unit_f64};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn coin() -> T {
    build(random(vec![
        (1.0, action(Act::Walk)),
        (1.0, action(Act::Eat)),
    ]))
}

/// The first tick's choice for a fresh brain.
fn draw(tree: &T, dice: Dice) -> Option<Act> {
    let mut brain: BrainState = tree.brain();
    tree.tick(&mut brain, &Ctx::default(), dice);
    tree.intent(&brain).copied()
}

fn choices(seed: u64, entity: u32, steps: u32) -> Vec<Option<Act>> {
    let tree = coin();
    (0..steps)
        .map(|step| draw(&tree, Dice { seed, entity, step }))
        .collect()
}

#[test]
fn the_choice_is_hash3_of_entity_step_and_node_under_the_seed() {
    let tree = build(random(vec![
        (1.0, action(Act::Walk)),
        (2.0, action(Act::Eat)),
        (1.0, action(Act::Sleep)),
    ]));
    for step in 0..200 {
        let dice = Dice {
            seed: 5,
            entity: 3,
            step,
        };
        let mut brain = tree.brain();
        tree.tick(&mut brain, &Ctx::default(), dice);
        let u = to_unit_f64(hash3(3, step, 0, 5)) * 4.0;
        let expected = if u < 1.0 {
            Act::Walk
        } else if u < 3.0 {
            Act::Eat
        } else {
            Act::Sleep
        };
        assert_eq!(tree.intent(&brain), Some(&expected), "step {step}");
    }
}

#[test]
fn the_same_seed_gives_the_same_choices() {
    assert_eq!(choices(7, 2, 1000), choices(7, 2, 1000));
    assert_ne!(choices(7, 2, 1000), choices(8, 2, 1000));
    assert_ne!(choices(7, 2, 1000), choices(7, 3, 1000));
}

#[test]
fn frequencies_follow_the_weights_over_100000_draws() {
    let tree = build(random(vec![
        (1.0, condition(Cond::CountA)),
        (3.0, condition(Cond::CountB)),
    ]));
    let ctx = Ctx::default();
    let mut brain = tree.brain();
    for step in 0..100_000 {
        let status = tree.tick(
            &mut brain,
            &ctx,
            Dice {
                seed: 11,
                entity: 0,
                step,
            },
        );
        assert_eq!(status, Status::Success);
    }
    let (a, b) = (ctx.count_a.get(), ctx.count_b.get());
    assert_eq!(a + b, 100_000);
    let share = b as f64 / 100_000.0;
    assert!((share - 0.75).abs() < 0.01, "weight 3 of 4 drew {share}");
}

#[test]
fn another_entity_never_changes_this_ones_draws() {
    // Ticked alone, and ticked after entity 6 every step, entity 5 draws the same.
    let tree = coin();
    let alone = choices(21, 5, 300);
    let together: Vec<Option<Act>> = (0..300)
        .map(|step| {
            draw(
                &tree,
                Dice {
                    seed: 21,
                    entity: 6,
                    step,
                },
            );
            draw(
                &tree,
                Dice {
                    seed: 21,
                    entity: 5,
                    step,
                },
            )
        })
        .collect();
    assert_eq!(alone, together);
}

#[test]
fn the_choice_is_kept_while_the_child_runs() {
    let tree = coin();
    let mut brain = tree.brain();
    let mut seen = Vec::new();
    for step in 0..50 {
        tree.tick(
            &mut brain,
            &Ctx::default(),
            Dice {
                seed: 1,
                entity: 0,
                step,
            },
        );
        seen.push(tree.intent(&brain).copied());
    }
    assert!(
        seen.iter().all(|&s| s == seen[0] && s.is_some()),
        "{seen:?}"
    );
}
