//! Glue step 1: `StepNow` and `FixedDt` (`docs/design/g-ecs-glue.md`, section 5, "Shared pieces").

use engine_ecs::schedule::{IntoSystem, Phase, Phases, Res, ResMut};
use engine_ecs::world::World;
use engine_glue::{FixedDt, STEP_NOW, StepNow, step_now};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Default)]
struct Seen(Vec<(u32, f64)>);

fn look(now: Res<StepNow>, dt: Res<FixedDt>, mut seen: ResMut<Seen>) {
    seen.0.push((now.0, dt.0));
}

#[test]
fn step_now_gives_systems_the_step_being_run() {
    let mut world = World::new();
    // A schedule checks its resources when built, so `StepNow` is there before the first step.
    world.insert_resource(StepNow::default());
    world.insert_resource(FixedDt(1.0 / 60.0));
    world.insert_resource(Seen::default());
    let mut phases = Phases::new();
    phases.add_exclusive(Phase::Input, STEP_NOW, step_now);
    phases.add(Phase::Input, look.after(STEP_NOW));
    phases.add(Phase::Physics, look);
    phases.build(&mut world).expect("build");
    for _ in 0..3 {
        phases.run_step(&mut world);
    }
    let dt = 1.0 / 60.0;
    assert_eq!(
        world.resource::<Seen>().unwrap().0,
        vec![(0, dt), (0, dt), (1, dt), (1, dt), (2, dt), (2, dt)]
    );
    assert_eq!(world.step(), 3);
}

#[test]
fn step_now_needs_no_resource_set_beforehand() {
    let mut world = World::new();
    step_now(&mut world);
    assert_eq!(world.resource::<StepNow>(), Some(&StepNow(0)));
}
