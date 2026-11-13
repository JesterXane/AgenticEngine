//! Glue step 6, M11: `Brain`, `Intent<A>`, `Trees` and `dice` (`docs/design/g-ecs-glue.md`,
//! section 5, "M11 behavior"; section 10, tests 1 and 4). No ready-made tick system: a tree's
//! `Context` is built from the game's own data, so the game writes its own `think`, as here.

use engine_behavior::Curve;
use engine_behavior::{
    BrainState, Context, Dice, Tree, action, condition, option, random, selector, sequence, utility,
};
use engine_core::ease::Ease;
use engine_core::rng::Pcg32;
use engine_core::state_hash::state_hash;
use engine_ecs::entity::Entity;
use engine_ecs::query::Query;
use engine_ecs::schedule::{Phase, Phases, Res};
use engine_ecs::world::World;
use engine_glue::{
    Brain, DiceSeed, Intent, Key, Keys, Kind, STEP_NOW, StepNow, Trees, dice, step_now,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const SEED: u64 = 77;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Flee,
    Watch,
    Graze,
    Roam,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cond {
    Scared,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum In {
    Fear,
    Calm,
}

type Hunt = Tree<Act, Cond, In>;

fn tree(roam_weight: f64) -> Hunt {
    let built = Tree::build(selector(vec![
        sequence(vec![condition(Cond::Scared), action(Act::Flee)]),
        utility(vec![
            option(action(Act::Watch)).consider(In::Fear, Curve::Ease(Ease::Linear)),
            option(random(vec![
                (1.0, action(Act::Graze)),
                (roam_weight, action(Act::Roam)),
            ]))
            .consider(In::Calm, Curve::Ease(Ease::Linear)),
        ]),
    ]));
    match built {
        Ok(tree) => tree,
        Err(errors) => panic!("{errors:?}"),
    }
}

/// The test's own context: a fear level, from its own data.
#[derive(Clone, Copy, Debug)]
struct Fear(f64);
impl engine_ecs::component::Component for Fear {}

impl Context<Cond, In> for Fear {
    fn condition(&self, c: &Cond) -> bool {
        match c {
            Cond::Scared => self.0 > 0.8,
        }
    }

    fn input(&self, k: &In) -> f64 {
        match k {
            In::Fear => self.0,
            In::Calm => 1.0 - self.0,
        }
    }
}

/// The game's `think`: its tree per kind, its dice by key.
fn think(
    now: Res<StepNow>,
    seed: Res<DiceSeed>,
    trees: Res<Trees<Act, Cond, In>>,
    mut q: Query<(&Key, &Kind, &Fear, &mut Brain, &mut Intent<Act>)>,
) {
    q.for_each(|(&key, &kind, fear, brain, intent)| {
        let tree = trees.get(kind);
        tree.tick(&mut brain.0, fear, dice(key, now.0, seed.0));
        intent.0 = tree.intent(&brain.0).copied();
    });
}

#[test]
fn a_brain_hashes_as_its_state_and_an_intent_as_a_flag_then_its_action() {
    let tree = tree(1.0);
    let mut brain = tree.brain();
    tree.tick(
        &mut brain,
        &Fear(0.3),
        Dice {
            seed: 1,
            entity: 2,
            step: 3,
        },
    );
    assert_eq!(state_hash(&Brain(brain.clone())), state_hash(&brain));
    // Whether there is one, then the action.
    assert_eq!(state_hash(&Intent(Some(4u8))), state_hash(&(true, 4u8)));
    assert_eq!(state_hash(&Intent::<u8>(None)), state_hash(&false));
}

#[test]
fn a_kind_picks_its_tree() {
    let trees = Trees(vec![tree(0.25), tree(5.0)]);
    assert_eq!(trees.get(Kind(1)).len(), tree(5.0).len());
    assert!(std::ptr::eq(trees.get(Kind(0)), &trees.0[0]));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "Kind(2)")]
fn a_kind_past_the_trees_is_refused() {
    Trees(vec![tree(0.25), tree(5.0)]).get(Kind(2));
}

#[test]
fn a_game_think_through_the_glue_equals_ticking_by_key() {
    let trees = Trees(vec![tree(0.5), tree(3.0)]);
    let mut world = World::new();
    world.insert_resource(Keys::default());
    world.insert_resource(StepNow::default());
    world.insert_resource(DiceSeed(SEED));
    world.insert_resource(Trees(vec![tree(0.5), tree(3.0)]));
    let mut rng = Pcg32::new(SEED, 9);
    let mut plain: Vec<(u32, u16, BrainState)> = Vec::new();
    let mut entities: Vec<Entity> = Vec::new();
    // Keys out of storage order, so the dice can only agree if they're rolled by key.
    for i in 0..24u32 {
        let key = 1000 - 7 * i;
        let kind = (i % 2) as u16;
        let brain = trees.0[kind as usize].brain();
        entities.push(world.spawn((
            Key(key),
            Kind(kind),
            Fear(0.0),
            Brain(brain.clone()),
            Intent::<Act>(None),
        )));
        plain.push((key, kind, brain));
    }
    let mut phases = Phases::new();
    phases.add_exclusive(Phase::Input, STEP_NOW, step_now);
    phases.add(Phase::PrePhysics, think);
    phases.build(&mut world).expect("build");
    let mut seen = [false; 4];
    for step in 0..300u32 {
        let fears: Vec<f64> = (0..plain.len()).map(|_| rng.next_f64()).collect();
        for (&e, &fear) in entities.iter().zip(&fears) {
            world.insert(e, Fear(fear));
        }
        phases.run_step(&mut world);
        for (((key, kind, brain), &e), &fear) in plain.iter_mut().zip(&entities).zip(&fears) {
            let tree = &trees.0[*kind as usize];
            tree.tick(
                brain,
                &Fear(fear),
                Dice {
                    seed: SEED,
                    entity: *key,
                    step,
                },
            );
            let intent = tree.intent(brain).copied();
            assert_eq!(
                world.get::<Brain>(e),
                Some(&Brain(brain.clone())),
                "step {step}"
            );
            assert_eq!(
                world.get::<Intent<Act>>(e),
                Some(&Intent(intent)),
                "step {step}"
            );
            if let Some(act) = intent {
                seen[act as usize] = true;
            }
        }
    }
    assert!(
        seen.iter().all(|&s| s),
        "every act should come up: {seen:?}"
    );
}
