//! Saving and loading sleep and pending signals (`DECISIONS.md`, "ECS saves, step 6": pending signals
//! with reflected payloads, and who is asleep).

use engine_ecs::entity::Entity;
use engine_ecs::observer::Trigger;
use engine_ecs::query::Query;
use engine_ecs::save::SaveError;
use engine_ecs::schedule::{ResMut, Schedule};
use engine_ecs::signal::Signal;
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Name(String);

/// The dawn bell, for one family.
#[derive(Reflect, Clone, Debug, PartialEq)]
struct Bell {
    family: u8,
}

/// Not reflected, so a save can't hold it while it's pending.
#[derive(Clone, Debug, PartialEq)]
struct Whisper(u8);

#[derive(Reflect, Clone, Debug, Default, PartialEq)]
struct Heard(Vec<String>);

fn rang(trigger: Trigger<Signal<Bell>>, names: Query<&Name>, mut heard: ResMut<Heard>) {
    let name = names.get(trigger.entity().unwrap()).unwrap().0.clone();
    heard
        .0
        .push(format!("{name} {}", trigger.event().payload.family));
}

fn types(world: &mut World) {
    world.register::<Name>().unwrap();
    world.register_reflected_resource::<Heard>();
    world.register_reflected_signal::<Bell>();
    world.insert_resource(Heard::default());
    world.observe(rang);
}

/// Advances the world's steps, as a host's schedule does.
fn run(world: &mut World, steps: u32) {
    let mut schedule = Schedule::new();
    schedule.build(world).unwrap();
    for _ in 0..steps {
        schedule.run(world);
    }
}

fn evening() -> (World, Entity, Entity) {
    let mut world = World::new();
    types(&mut world);
    let bram = world.spawn((Name("Bram".into()),));
    let bea = world.spawn((Name("Bea".into()),));
    run(&mut world, 10);
    world.sleep(bram);
    world.sleep(bea);
    world.wake(bea);
    world.signal_after(bram, Bell { family: 2 }, 1.0);
    for e in [bram, bea] {
        world.give_stable_id(e);
    }
    (world, bram, bea)
}

fn loaded(bytes: &[u8]) -> World {
    let mut world = World::new();
    types(&mut world);
    world.load(bytes).unwrap();
    world
}

#[test]
fn who_is_asleep_and_the_step_count_come_back() {
    let (world, bram, bea) = evening();
    let back = loaded(&world.save().unwrap());
    let find = |e: Entity| back.find_stable(world.stable_id(e).unwrap()).unwrap();
    assert!(back.is_asleep(find(bram)));
    assert!(!back.is_asleep(find(bea)), "woken before the save");
    assert_eq!(back.step(), world.step());
}

#[test]
fn a_pending_signal_arrives_on_its_step_after_loading() {
    let (mut world, bram, _) = evening();
    let mut back = loaded(&world.save().unwrap());
    let find = |e: Entity| back.find_stable(world.stable_id(e).unwrap()).unwrap();
    let bram2 = find(bram);
    // One second at 60 Hz from step 10: the bell rings as step 70 begins, in the run that starts at
    // step 70, the 61st.
    run(&mut back, 60);
    assert!(back.resource::<Heard>().unwrap().0.is_empty(), "not yet");
    assert!(back.is_asleep(bram2));
    run(&mut back, 1);
    assert_eq!(back.resource::<Heard>().unwrap().0, ["Bram 2"]);
    assert!(!back.is_asleep(bram2), "the signal woke him");
    // The original rings on the same step.
    run(&mut world, 61);
    assert_eq!(world.resource::<Heard>().unwrap().0, ["Bram 2"]);
}

#[test]
fn a_pending_signal_with_an_unreflected_payload_refuses_the_save() {
    let (mut world, _, bea) = evening();
    world.signal_after(bea, Whisper(1), 2.0);
    let error = world.save().unwrap_err();
    assert!(
        matches!(error, SaveError::UnreflectedSignal { .. }),
        "{error:?}"
    );
    assert!(error.to_string().contains("Whisper"), "{error}");
}
