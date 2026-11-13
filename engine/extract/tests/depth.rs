//! Extraction's per-node depth (`DECISIONS.md`, 2026-11-13, "Track G, the ECS glue crate", Q6:
//! per-node settings extraction didn't copy are added to it, depth first; glue design step 12): a
//! `Depth` beside `Drawn` and `Placed` sets the node's Z when it's made and whenever it changes.

use engine_ecs::world::World;
use engine_extract::{Depth, DrawNode, Drawn, Extracted, Extraction, Placed};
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

/// Each drawn node's Z as the scene's frame shows it, by layer.
fn zs(scene: &Scene) -> Vec<(i32, Option<f64>)> {
    let mut items: Vec<(i32, Option<f64>)> = scene
        .frame(1.0, (320.0, 180.0))
        .world
        .items
        .iter()
        .map(|item| (item.layer, item.z))
        .collect();
    items.sort_by_key(|i| i.0);
    items
}

#[test]
fn a_new_node_gets_its_depth_and_one_without_has_none() {
    let mut world = World::new();
    let mut scene = Scene::new();
    let mut extraction = Extraction::new(&mut world);
    world.spawn((
        Drawn::new(Pass::World, 1, mesh()),
        Placed(Transform::at(0.0, 0.0)),
        Depth(Some(40.0)),
    ));
    world.spawn((
        Drawn::new(Pass::World, 2, mesh()),
        Placed(Transform::at(1.0, 0.0)),
    ));
    let done = extraction.run(&mut world, &mut scene);
    assert_eq!(done.made, 2);
    assert_eq!(zs(&scene), vec![(1, Some(40.0)), (2, None)]);
}

#[test]
fn a_changed_depth_sets_the_nodes_z_and_a_still_one_costs_nothing() {
    let mut world = World::new();
    let mut scene = Scene::new();
    let mut extraction = Extraction::new(&mut world);
    let e = world.spawn((
        Drawn::new(Pass::World, 1, mesh()),
        Placed(Transform::at(0.0, 0.0)),
        Depth(Some(10.0)),
    ));
    extraction.run(&mut world, &mut scene);
    assert!(world.get::<DrawNode>(e).is_some());
    let still = extraction.run(&mut world, &mut scene);
    assert_eq!(still, Extracted::default(), "nothing changed: {still:?}");
    world.insert(e, Depth(Some(25.0)));
    let done = extraction.run(&mut world, &mut scene);
    assert_eq!(done.depths, 1);
    assert_eq!((done.moved, done.restyled), (0, 0));
    // Blended from the step before, as a transform is: the frame at alpha 1 shows the new one.
    assert_eq!(zs(&scene), vec![(1, Some(25.0))]);
    world.insert(e, Depth(None));
    extraction.run(&mut world, &mut scene);
    assert_eq!(zs(&scene), vec![(1, None)]);
}

#[test]
fn a_depth_added_later_reaches_the_node() {
    let mut world = World::new();
    let mut scene = Scene::new();
    let mut extraction = Extraction::new(&mut world);
    let e = world.spawn((
        Drawn::new(Pass::World, 1, mesh()),
        Placed(Transform::at(0.0, 0.0)),
    ));
    extraction.run(&mut world, &mut scene);
    world.insert(e, Depth(Some(-3.5)));
    let done = extraction.run(&mut world, &mut scene);
    assert_eq!(done.depths, 1);
    assert_eq!(zs(&scene), vec![(1, Some(-3.5))]);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[should_panic(expected = "finite")]
fn a_depth_that_isnt_finite_is_refused() {
    let mut world = World::new();
    let mut scene = Scene::new();
    let mut extraction = Extraction::new(&mut world);
    world.spawn((
        Drawn::new(Pass::World, 1, mesh()),
        Placed(Transform::at(0.0, 0.0)),
        Depth(Some(f64::NAN)),
    ));
    extraction.run(&mut world, &mut scene);
}
