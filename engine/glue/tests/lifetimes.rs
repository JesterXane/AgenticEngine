//! Glue step 11, M7: `Lifetime` and `lifetimes` (`docs/design/g-ecs-glue.md`, section 5, "M7
//! particles and juice"; section 10, test 4): one-shot effects, such as a hit puff, that go after
//! a number of steps.

use engine_core::state_hash::state_hash;
use engine_ecs::schedule::{Phase, Phases};
use engine_ecs::world::World;
use engine_glue::{Key, Keys, Lifetime, lifetimes};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn world() -> (World, Phases) {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    let mut phases = Phases::new();
    phases.add(Phase::PostPhysics, lifetimes);
    phases.build(&mut world).expect("build");
    (world, phases)
}

#[test]
fn a_lifetime_hashes_as_its_u32() {
    assert_eq!(state_hash(&Lifetime(7)), state_hash(&7u32));
}

#[test]
fn an_entity_lives_its_lifetimes_steps_and_then_goes() {
    let (mut world, mut phases) = world();
    let es: Vec<_> = (0..5u32)
        .map(|n| world.spawn((Key(n), Lifetime(n))))
        .collect();
    // One with no lifetime stays.
    let forever = world.spawn((Key(9),));
    for step in 1..=5u32 {
        phases.run_step(&mut world);
        for (n, &e) in es.iter().enumerate() {
            // Lifetime n: gone once n steps have run (0 goes on the first).
            assert_eq!(
                world.contains(e),
                step < (n as u32).max(1),
                "lifetime {n}, step {step}"
            );
            if world.contains(e) {
                assert_eq!(world.get::<Lifetime>(e), Some(&Lifetime(n as u32 - step)));
            }
        }
    }
    assert!(world.contains(forever));
    assert_eq!(
        world.resource::<Keys>().unwrap().len(),
        1,
        "the gone keys are unfiled"
    );
}
