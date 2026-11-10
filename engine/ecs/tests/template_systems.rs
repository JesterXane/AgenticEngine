//! A trait's systems, named in code with their phase and added once when `Phases` builds (`DECISIONS.md`,
//! "ECS templates, step 10").

use engine_ecs::schedule::{Phase, Phases, ResMut, ScheduleError};
use engine_ecs::world::World;
use engine_ecs::{Component, Reflect};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[derive(Component, Reflect, Clone, Debug, PartialEq)]
struct Voice(u8);

#[derive(Default)]
struct Ran {
    avoid: u32,
    chat: u32,
    idle: u32,
}

fn avoid(mut ran: ResMut<Ran>) {
    ran.avoid += 1;
}

fn chat(mut ran: ResMut<Ran>) {
    ran.chat += 1;
}

fn idle(mut ran: ResMut<Ran>) {
    ran.idle += 1;
}

fn world() -> World {
    let mut world = World::new();
    world.register::<Voice>().unwrap();
    world.insert_resource(Ran::default());
    world
}

fn phases() -> Phases {
    let mut phases = Phases::new();
    phases.name_system("avoid", Phase::PrePhysics, avoid);
    phases.name_system("chat", Phase::PostPhysics, chat);
    phases.name_system("idle", Phase::Physics, idle);
    phases
}

#[test]
fn a_traits_named_systems_are_added_once_however_many_traits_and_templates_list_them() {
    let mut world = world();
    world
        .load_traits_json(
            r#"[{"trait": "Avoidance", "systems": ["avoid"]},
                {"trait": "Crowd", "systems": ["avoid", "chat"]},
                {"trait": "Talks", "components": {"Voice": 1}, "systems": ["chat"]}]"#,
        )
        .unwrap();
    world
        .load_templates_json(
            r#"[{"template": "A", "traits": ["Avoidance", "Talks"]},
                {"template": "B", "traits": ["Crowd"]}]"#,
        )
        .unwrap();
    let mut phases = phases();
    phases.build(&mut world).unwrap();
    // Building again adds nothing more.
    phases.build(&mut world).unwrap();
    for _ in 0..3 {
        phases.run_step(&mut world);
    }
    let ran = world.resource::<Ran>().unwrap();
    // A named system no trait lists isn't added.
    assert_eq!((ran.avoid, ran.chat, ran.idle), (3, 3, 0));
}

#[test]
fn a_trait_loaded_after_a_build_adds_its_systems_at_the_next() {
    let mut world = world();
    let mut phases = phases();
    phases.build(&mut world).unwrap();
    phases.run_step(&mut world);
    world
        .load_traits_json(r#"[{"trait": "Lazy", "systems": ["idle"]}]"#)
        .unwrap();
    phases.build(&mut world).unwrap();
    phases.run_step(&mut world);
    assert_eq!(world.resource::<Ran>().unwrap().idle, 1);
}

#[test]
fn a_trait_naming_an_unknown_system_fails_the_build_with_both_names() {
    let mut world = world();
    world
        .load_traits_json(r#"[{"trait": "Flies", "systems": ["flap"]}]"#)
        .unwrap();
    let errors = phases().build(&mut world).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].phase, Phase::Input);
    assert_eq!(
        errors[0].error,
        ScheduleError::UnknownTraitSystem {
            trait_name: "Flies".into(),
            system: "flap".into(),
            known: vec!["avoid".into(), "chat".into(), "idle".into()],
        }
    );
    let text = errors[0].to_string();
    assert!(text.contains("Flies") && text.contains("flap"), "{text}");
}
