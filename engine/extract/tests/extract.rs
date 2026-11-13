//! Extraction: nodes made, moved, restyled and removed only when something changed.

use engine_ecs::world::World;
use engine_extract::{DrawNode, Drawn, Extracted, Extraction, Placed};
use engine_render::color::Color;
use engine_render::scene::{MeshId, Pass, Scene, Visual};
use engine_render::transform::Transform;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn mesh() -> Visual {
    Visual::Mesh {
        mesh: MeshId(1),
        tint: Color::WHITE,
    }
}

#[test]
fn a_new_entity_gets_a_node_once_and_a_still_one_costs_nothing() {
    let mut world = World::new();
    let mut scene = Scene::new();
    let mut extraction = Extraction::new(&mut world);
    let e = world.spawn((
        Drawn::new(Pass::World, 1, mesh()),
        Placed(Transform::at(3.0, 4.0)),
    ));
    let first = extraction.run(&mut world, &mut scene);
    assert_eq!(first.made, 1);
    assert!(world.get::<DrawNode>(e).is_some());
    let second = extraction.run(&mut world, &mut scene);
    assert_eq!(second, Extracted::default(), "nothing changed: {second:?}");
}

#[test]
fn a_moved_entity_moves_its_node_and_a_despawned_one_loses_it() {
    let mut world = World::new();
    let mut scene = Scene::new();
    let mut extraction = Extraction::new(&mut world);
    let e = world.spawn((
        Drawn::new(Pass::World, 1, mesh()),
        Placed(Transform::at(0.0, 0.0)),
    ));
    extraction.run(&mut world, &mut scene);
    world.get_mut::<Placed>(e).unwrap().0 = Transform::at(10.0, 0.0);
    assert_eq!(extraction.run(&mut world, &mut scene).moved, 1);
    world.get_mut::<Drawn>(e).unwrap().visible = false;
    assert_eq!(extraction.run(&mut world, &mut scene).restyled, 1);
    world.despawn(e);
    assert_eq!(extraction.run(&mut world, &mut scene).removed, 1);
}
