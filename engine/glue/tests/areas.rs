//! Track B4c, the ECS glue for runtime solids and triggers (`DECISIONS.md`, 2026-11-17, "Track
//! B4c, triggers in the overlay and the ECS glue"): `SolidBody` entities kept in the `Scenery`'s
//! solids by `sync_solids`, and `TriggerArea` entities stepped against keyed bodies by
//! `step_triggers`, whose events name entities in the `TriggerEvents` resource.

use engine_core::vec::IVec2;
use engine_ecs::entity::Entity;
use engine_ecs::schedule::{Phase, Phases};
use engine_ecs::world::World;
use engine_glue::{
    AreaEvent, Body, Key, Keys, Scenery, SolidBody, SolidLinks, TriggerArea, TriggerEvents,
    TriggerSet, step_triggers, sync_solids,
};
use engine_physics::{Aabb, Actor, Circle, Solids, TriggerPhase, TriggerShape};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const ALL: u32 = u32::MAX;
const WANDERER: u32 = 1 << 0;

fn b(x: i32, y: i32, w: i32, h: i32) -> Aabb {
    Aabb::new(IVec2::new(x, y), IVec2::new(w, h))
}

fn world() -> (World, Phases) {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    world.insert_resource(Scenery(Solids::new(Vec::new(), None, 32)));
    world.insert_resource(SolidLinks::default());
    world.insert_resource(TriggerSet::default());
    world.insert_resource(TriggerEvents::default());
    let mut phases = Phases::new();
    phases.add(Phase::PrePhysics, sync_solids);
    phases.add(Phase::PostPhysics, step_triggers);
    phases.build(&mut world).expect("build");
    (world, phases)
}

fn solids(world: &World) -> &Solids {
    &world.resource::<Scenery>().unwrap().0
}

fn events(world: &World) -> Vec<AreaEvent> {
    world.resource::<TriggerEvents>().unwrap().0.clone()
}

fn fold(aabb: Aabb) -> SolidBody {
    SolidBody {
        aabb,
        layer: 1,
        enabled: true,
    }
}

#[test]
fn a_solid_body_is_added_moved_toggled_and_removed_with_its_entity() {
    let (mut world, mut phases) = world();
    let paper = world.spawn((fold(b(0, 0, 32, 8)),));
    phases.run_step(&mut world);
    assert!(solids(&world).collides(&b(4, 2, 4, 4), ALL), "added");

    world.get_mut::<SolidBody>(paper).unwrap().aabb = b(100, 0, 32, 8);
    phases.run_step(&mut world);
    assert!(!solids(&world).collides(&b(4, 2, 4, 4), ALL));
    assert!(solids(&world).collides(&b(104, 2, 4, 4), ALL), "moved");

    world.get_mut::<SolidBody>(paper).unwrap().enabled = false;
    phases.run_step(&mut world);
    assert!(!solids(&world).collides(&b(104, 2, 4, 4), ALL), "disabled");
    world.get_mut::<SolidBody>(paper).unwrap().enabled = true;
    phases.run_step(&mut world);
    assert!(
        solids(&world).collides(&b(104, 2, 4, 4), ALL),
        "enabled again"
    );

    world.despawn(paper);
    phases.run_step(&mut world);
    assert!(!solids(&world).collides(&b(104, 2, 4, 4), ALL), "removed");
    assert!(world.resource::<SolidLinks>().unwrap().0.is_empty());
}

#[test]
fn a_solid_bodys_layer_change_is_kept() {
    let (mut world, mut phases) = world();
    let door = world.spawn((fold(b(0, 0, 8, 32)),));
    phases.run_step(&mut world);
    world.get_mut::<SolidBody>(door).unwrap().layer = 1 << 3;
    phases.run_step(&mut world);
    assert!(!solids(&world).collides(&b(2, 2, 2, 2), 1));
    assert!(solids(&world).collides(&b(2, 2, 2, 2), 1 << 3));
}

#[test]
fn the_same_spawns_give_the_same_slots() {
    let run = || {
        let (mut world, mut phases) = world();
        for i in 0..6 {
            world.spawn((fold(b(i * 40, 0, 10, 10)),));
        }
        phases.run_step(&mut world);
        solids(&world)
            .live_boxes()
            .map(|(id, s)| (id, s.aabb))
            .collect::<Vec<_>>()
    };
    assert_eq!(run(), run());
}

fn walker(world: &mut World, x: i32) -> (Entity, Key) {
    let key = world.resource_mut::<Keys>().unwrap().next_key();
    let entity = world.spawn((
        key,
        Body(Actor::new(
            IVec2::new(x, 50),
            IVec2::new(10, 20),
            WANDERER,
            ALL,
        )),
    ));
    (entity, key)
}

fn place(world: &mut World, actor: Entity, x: i32) {
    world.get_mut::<Body>(actor).unwrap().0.pos.x = x;
}

fn exit_area() -> TriggerArea {
    TriggerArea {
        shape: TriggerShape::Box(b(100, 0, 20, 100)),
        mask: WANDERER,
    }
}

fn ev(area: Entity, actor: Entity, phase: TriggerPhase) -> AreaEvent {
    AreaEvent { area, actor, phase }
}

#[test]
fn an_actor_entering_staying_in_and_leaving_an_area_names_both_entities() {
    let (mut world, mut phases) = world();
    let exit = world.spawn((exit_area(),));
    let (wanderer, _) = walker(&mut world, 0);
    phases.run_step(&mut world);
    assert!(events(&world).is_empty());
    place(&mut world, wanderer, 105);
    phases.run_step(&mut world);
    assert_eq!(events(&world), [ev(exit, wanderer, TriggerPhase::Enter)]);
    phases.run_step(&mut world);
    assert_eq!(events(&world), [ev(exit, wanderer, TriggerPhase::Stay)]);
    place(&mut world, wanderer, 200);
    phases.run_step(&mut world);
    assert_eq!(events(&world), [ev(exit, wanderer, TriggerPhase::Exit)]);
}

#[test]
fn a_despawned_area_or_actor_exits_named_as_it_was() {
    let (mut world, mut phases) = world();
    let exit = world.spawn((exit_area(),));
    let (wanderer, _) = walker(&mut world, 105);
    phases.run_step(&mut world);
    world.despawn(exit);
    phases.run_step(&mut world);
    assert_eq!(events(&world), [ev(exit, wanderer, TriggerPhase::Exit)]);

    let glow = world.spawn((TriggerArea {
        shape: TriggerShape::Circle(Circle::new(IVec2::new(110, 60), 40).unwrap()),
        mask: WANDERER,
    },));
    phases.run_step(&mut world);
    assert_eq!(events(&world), [ev(glow, wanderer, TriggerPhase::Enter)]);
    world.despawn(wanderer);
    phases.run_step(&mut world);
    assert_eq!(events(&world), [ev(glow, wanderer, TriggerPhase::Exit)]);
}

#[test]
fn an_areas_shape_and_mask_changes_are_kept() {
    let (mut world, mut phases) = world();
    let area = world.spawn((exit_area(),));
    let (wanderer, _) = walker(&mut world, 105);
    phases.run_step(&mut world);
    world.get_mut::<TriggerArea>(area).unwrap().shape = TriggerShape::Box(b(400, 0, 20, 100));
    phases.run_step(&mut world);
    assert_eq!(events(&world), [ev(area, wanderer, TriggerPhase::Exit)]);
    world.get_mut::<TriggerArea>(area).unwrap().shape = TriggerShape::Box(b(100, 0, 20, 100));
    world.get_mut::<TriggerArea>(area).unwrap().mask = 1 << 5;
    phases.run_step(&mut world);
    assert!(
        events(&world).is_empty(),
        "its mask no longer meets the wanderer's layer"
    );
}

#[test]
fn events_are_cleared_each_step() {
    let (mut world, mut phases) = world();
    world.spawn((exit_area(),));
    let (wanderer, _) = walker(&mut world, 105);
    phases.run_step(&mut world);
    place(&mut world, wanderer, 500);
    phases.run_step(&mut world);
    phases.run_step(&mut world);
    assert!(events(&world).is_empty());
}
