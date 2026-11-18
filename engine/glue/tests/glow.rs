//! Track O step 4, emissive props (`DECISIONS.md`, 2026-11-18, "Track O step 4, emissive props"
//! and "how the glue keeps an emissive prop in the scene"): a `Glowing` entity with extract's
//! `Placed` is kept in the scene by `GlowSync` as its art drawn unlit and its point light as the
//! art's child; one glow level scales the art's tint and the light's colour together.

use engine_ecs::world::World;
use engine_extract::Placed;
use engine_glue::{GlowNode, GlowSync, Glowed, Glowing};
use engine_render::color::Color;
use engine_render::light::{Light, PointLight, point_light_sample};
use engine_render::probe::{LightArea, LightProbe};
use engine_render::scene::{DrawItem, NodeId, Pass, Rect, Scene, Sprite, TextureId, Visual};
use engine_render::transform::Transform;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const LAYER: i32 = 30;

fn lamp_art() -> Visual {
    Visual::Sprite(Sprite {
        texture: TextureId(3),
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 8.0,
            height: 8.0,
        },
        size: (16.0, 24.0),
        anchor: (0.5, 1.0),
        tint: Color::linear(1.0, 0.8, 0.6, 1.0),
    })
}

fn warm() -> PointLight {
    PointLight::new(Color::linear(1.6, 1.1, 0.5, 1.0), 160.0, 30.0)
}

fn lamp() -> Glowing {
    Glowing::new(Pass::World, LAYER, lamp_art(), warm()).light_at((0.0, -12.0))
}

fn items(scene: &Scene) -> Vec<DrawItem> {
    scene.frame(1.0, (320.0, 180.0)).world.items
}

fn item(scene: &Scene, node: NodeId) -> Option<DrawItem> {
    items(scene).into_iter().find(|i| i.node == node)
}

fn nodes(world: &World, entity: engine_ecs::entity::Entity) -> GlowNode {
    *world.get::<GlowNode>(entity).expect("synced")
}

#[test]
fn a_glowing_entity_gets_unlit_art_and_its_light_on_it() {
    let mut world = World::new();
    let mut scene = Scene::default();
    let mut sync = GlowSync::new(&mut world);
    let e = world.spawn((Placed(Transform::at(400.0, 300.0)), lamp()));
    let done = sync.run(&mut world, &mut scene);
    assert_eq!(done.made, 1);
    let GlowNode { art, light } = nodes(&world, e);
    let art = item(&scene, art).expect("the art is drawn");
    assert_eq!(art.lit, 0.0, "drawn unlit: it glows");
    assert_eq!(art.layer, LAYER);
    assert_eq!(art.visual, lamp_art());
    let light = item(&scene, light).expect("the light is in the scene");
    assert_eq!(light.layer, LAYER);
    assert_eq!(light.visual, Visual::Light(Light::Point(warm())));
    assert_eq!(light.transform.apply((0.0, 0.0)), (400.0, 288.0));
}

#[test]
fn a_still_prop_costs_nothing_and_a_moved_one_takes_its_light_along() {
    let mut world = World::new();
    let mut scene = Scene::default();
    let mut sync = GlowSync::new(&mut world);
    let e = world.spawn((Placed(Transform::at(400.0, 300.0)), lamp()));
    sync.run(&mut world, &mut scene);
    assert_eq!(sync.run(&mut world, &mut scene), Glowed::default());
    world.get_mut::<Placed>(e).unwrap().0 = Transform::at(100.0, 50.0);
    let done = sync.run(&mut world, &mut scene);
    assert_eq!(done.moved, 1);
    let GlowNode { art, light } = nodes(&world, e);
    assert_eq!(
        item(&scene, art).unwrap().transform.apply((0.0, 0.0)),
        (100.0, 50.0)
    );
    assert_eq!(
        item(&scene, light).unwrap().transform.apply((0.0, 0.0)),
        (100.0, 38.0)
    );
}

#[test]
fn one_glow_level_blends_the_art_from_self_lit_to_lit_and_scales_the_light() {
    // `DECISIONS.md`, 2026-11-18, "Emissive props at low glow": the art's lit amount is 1 − glow
    // (clamped 0 to 1) and its tint stays as painted; above 1 the glow brightens the tint.
    let mut world = World::new();
    let mut scene = Scene::default();
    let mut sync = GlowSync::new(&mut world);
    let e = world.spawn((Placed(Transform::at(0.0, 0.0)), lamp()));
    sync.run(&mut world, &mut scene);
    let GlowNode { art, light } = nodes(&world, e);
    let drawn = |scene: &Scene| {
        let art = item(scene, art).unwrap();
        let Visual::Sprite(sprite) = art.visual else {
            panic!("a sprite")
        };
        let Visual::Light(Light::Point(point)) = item(scene, light).unwrap().visual else {
            panic!("a point light")
        };
        (art.lit, sprite.tint, point)
    };
    let painted = Color::linear(1.0, 0.8, 0.6, 1.0);

    world.get_mut::<Glowing>(e).unwrap().glow = 0.5;
    assert_eq!(sync.run(&mut world, &mut scene).restyled, 1);
    let (lit, tint, point) = drawn(&scene);
    assert_eq!(
        (lit, tint),
        (0.5, painted),
        "half self-lit, the tint as painted"
    );
    assert_eq!(point.color, Color::linear(0.8, 0.55, 0.25, 1.0));
    assert_eq!((point.radius, point.core), (160.0, 30.0), "its reach kept");

    world.get_mut::<Glowing>(e).unwrap().glow = 0.0;
    sync.run(&mut world, &mut scene);
    let (lit, tint, point) = drawn(&scene);
    assert_eq!(
        (lit, tint),
        (1.0, painted),
        "out: lit by the ambient and nearby lights like any sprite, not black"
    );
    assert_eq!(point.color, Color::linear(0.0, 0.0, 0.0, 1.0));

    world.get_mut::<Glowing>(e).unwrap().glow = -1.0;
    sync.run(&mut world, &mut scene);
    assert_eq!(drawn(&scene).0, 1.0, "below 0 is 0");

    world.get_mut::<Glowing>(e).unwrap().glow = 2.0;
    sync.run(&mut world, &mut scene);
    let (lit, tint, point) = drawn(&scene);
    assert_eq!(
        (lit, tint),
        (0.0, Color::linear(2.0, 1.6, 1.2, 1.0)),
        "brighter"
    );
    assert_eq!(point.color, Color::linear(3.2, 2.2, 1.0, 1.0));
}

#[test]
fn the_light_query_sees_a_props_light_and_its_glow() {
    let mut world = World::new();
    let mut scene = Scene::default();
    let mut sync = GlowSync::new(&mut world);
    let e = world.spawn((Placed(Transform::at(0.0, 12.0)), lamp()));
    sync.run(&mut world, &mut scene);
    let at = LightArea::Point((60.0, 0.0));
    let read = |scene: &Scene| {
        LightProbe::new(&scene.frame(1.0, (320.0, 180.0)), &[])
            .at(LAYER, at)
            .color[0]
    };
    let full = point_light_sample(&warm(), (0.0, 0.0), 0.0, (60.0, 0.0)).color[0];
    assert!((read(&scene) - full).abs() < 1e-6 && full > 0.0);
    world.get_mut::<Glowing>(e).unwrap().glow = 0.25;
    sync.run(&mut world, &mut scene);
    assert!((read(&scene) - full * 0.25).abs() < 1e-6);
}

#[test]
fn a_hidden_prop_draws_and_lights_nothing_and_a_gone_one_leaves_the_scene() {
    let mut world = World::new();
    let mut scene = Scene::default();
    let mut sync = GlowSync::new(&mut world);
    let e = world.spawn((Placed(Transform::at(0.0, 0.0)), lamp()));
    sync.run(&mut world, &mut scene);
    world.get_mut::<Glowing>(e).unwrap().visible = false;
    sync.run(&mut world, &mut scene);
    assert!(items(&scene).is_empty(), "neither the art nor its light");
    world.get_mut::<Glowing>(e).unwrap().visible = true;
    sync.run(&mut world, &mut scene);
    assert_eq!(items(&scene).len(), 2);
    world.despawn(e);
    assert_eq!(sync.run(&mut world, &mut scene).removed, 1);
    assert!(items(&scene).is_empty());
}
