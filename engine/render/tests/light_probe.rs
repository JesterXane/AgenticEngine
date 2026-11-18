//! Track O step 2, the gameplay light query (`DECISIONS.md`, 2026-11-17, "Track O step 2, the
//! gameplay light query"): how lit a point or a box on a layer is, and by which lights, as the
//! renderer draws them. Point and spot lights only, in world units, for the lights that light
//! that layer's group; a box counts each light at its point nearest that light.

use std::f64::consts::FRAC_PI_2;

use engine_render::color::Color;
use engine_render::groups::LayerGroup;
use engine_render::light::{Cone, Light, LightRange, PointLight, falloff, point_light_sample};
use engine_render::probe::{LightArea, LightProbe, luminance};
use engine_render::scene::{NodeId, Pass, Rect, Scene, Sprite, TextureId, Visual};
use engine_render::transform::Transform;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn light(scene: &mut Scene, layer: i32, light: PointLight, at: Transform) -> NodeId {
    scene.add(
        Pass::World,
        None,
        layer,
        Visual::Light(Light::Point(light)),
        at,
    )
}

fn probe(scene: &Scene, groups: &[LayerGroup]) -> LightProbe {
    LightProbe::new(&scene.frame(1.0, (320.0, 180.0)), groups)
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1e-5 * b.abs().max(1.0)
}

#[test]
fn a_point_reads_the_drawn_falloff_times_the_lights_colour() {
    let mut scene = Scene::default();
    let warm = PointLight::new(Color::linear(2.0, 1.0, 0.5, 1.0), 100.0, 10.0);
    let node = light(&mut scene, 0, warm, Transform::at(50.0, 40.0));
    let reading = probe(&scene, &[]).at(0, LightArea::Point((80.0, 80.0)));
    let f = falloff(50.0, 100.0, 10.0) as f32;
    let want = [2.0 * f, 1.0 * f, 0.5 * f];
    for (got, want) in reading.color.iter().zip(want) {
        assert!(close(*got, want), "{reading:?}");
    }
    assert!(close(reading.luminance, luminance(want)));
    assert_eq!(reading.lights.len(), 1);
    assert_eq!(reading.lights[0].node, node);
    assert_eq!(reading.lights[0].color, reading.color);
}

#[test]
fn luminance_is_rec_709s_weights_on_linear_light() {
    assert!(close(luminance([1.0, 0.0, 0.0]), 0.2126));
    assert!(close(luminance([0.0, 1.0, 0.0]), 0.7152));
    assert!(close(luminance([0.0, 0.0, 1.0]), 0.0722));
    assert!(close(luminance([1.0, 1.0, 1.0]), 1.0));
}

#[test]
fn a_light_under_a_scaled_rotated_node_reads_in_world_units() {
    // Track O step 1: its node places and turns it; its reach stays in world units.
    let mut scene = Scene::default();
    let rig = scene.add(
        Pass::World,
        None,
        0,
        Visual::Group,
        Transform {
            translation: (100.0, 100.0),
            rotation: FRAC_PI_2,
            scale: (0.2, 0.2),
        },
    );
    let spot = PointLight {
        cone: Some(Cone {
            inner: 0.3,
            outer: 0.6,
        }),
        ..PointLight::new(Color::WHITE, 60.0, 8.0)
    };
    scene.add(
        Pass::World,
        Some(rig),
        0,
        Visual::Light(Light::Point(spot)),
        Transform::at(50.0, 0.0),
    );
    // 50 along the rig's x axis, turned to point down and scaled 0.2: at (100, 110).
    let p = probe(&scene, &[]);
    let ahead = p.at(0, LightArea::Point((100.0, 140.0)));
    let want = point_light_sample(&spot, (100.0, 110.0), FRAC_PI_2, (100.0, 140.0)).color;
    assert!(close(ahead.color[0], want[0]) && want[0] > 0.0, "{ahead:?}");
    let behind = p.at(0, LightArea::Point((100.0, 80.0)));
    assert_eq!(behind.color, [0.0; 3], "outside its cone");
    assert!(behind.lights.is_empty());
}

#[test]
fn a_box_counts_each_light_at_its_point_nearest_that_light() {
    let mut scene = Scene::default();
    let lamp = PointLight::new(Color::WHITE, 100.0, 10.0);
    light(&mut scene, 0, lamp, Transform::at(0.0, 0.0));
    let p = probe(&scene, &[]);
    let fold = Rect {
        x: 30.0,
        y: -10.0,
        width: 40.0,
        height: 20.0,
    };
    let reading = p.at(0, LightArea::Box(fold));
    let nearest = p.at(0, LightArea::Point((30.0, 0.0)));
    assert_eq!(reading.color, nearest.color);
    let around = Rect {
        x: -5.0,
        y: -5.0,
        width: 10.0,
        height: 10.0,
    };
    assert_eq!(
        p.at(0, LightArea::Box(around)).color,
        [1.0; 3],
        "a box round the light is lit fully"
    );
}

#[test]
fn each_lights_share_is_listed_strongest_first_and_unreached_lights_are_left_out() {
    let mut scene = Scene::default();
    let near = light(
        &mut scene,
        0,
        PointLight::new(Color::WHITE, 100.0, 10.0),
        Transform::at(10.0, 0.0),
    );
    let far = light(
        &mut scene,
        0,
        PointLight::new(Color::WHITE, 100.0, 10.0),
        Transform::at(60.0, 0.0),
    );
    light(
        &mut scene,
        0,
        PointLight::new(Color::WHITE, 10.0, 2.0),
        Transform::at(500.0, 0.0),
    );
    let reading = probe(&scene, &[]).at(0, LightArea::Point((0.0, 0.0)));
    let nodes: Vec<NodeId> = reading.lights.iter().map(|l| l.node).collect();
    assert_eq!(nodes, [near, far]);
    let sum: f32 = reading.lights.iter().map(|l| l.color[0]).sum();
    assert!(close(reading.color[0], sum));
    assert!(reading.lights[0].luminance > reading.lights[1].luminance);
}

#[test]
fn ambient_shape_lights_and_hidden_or_invalid_lights_add_nothing() {
    let mut scene = Scene::default();
    scene
        .teleport_lighting(vec![LightRange::new(
            0..=0,
            Color::linear(0.5, 0.5, 0.5, 1.0),
        )])
        .unwrap();
    let hidden = light(
        &mut scene,
        0,
        PointLight::new(Color::WHITE, 100.0, 10.0),
        Transform::IDENTITY,
    );
    scene.set_visible(hidden, false);
    let broken = PointLight {
        core: -1.0,
        ..PointLight::new(Color::WHITE, 100.0, 10.0)
    };
    light(&mut scene, 0, broken, Transform::IDENTITY);
    let reading = probe(&scene, &[]).at(0, LightArea::Point((0.0, 0.0)));
    assert_eq!(reading.color, [0.0; 3], "{reading:?}");
    assert_eq!(reading.luminance, 0.0);
    assert!(reading.lights.is_empty());
}

#[test]
fn without_groups_every_light_lights_every_layer() {
    let mut scene = Scene::default();
    light(
        &mut scene,
        7,
        PointLight::new(Color::WHITE, 100.0, 10.0),
        Transform::IDENTITY,
    );
    let reading = probe(&scene, &[]).at(-3, LightArea::Point((0.0, 0.0)));
    assert_eq!(reading.color, [1.0; 3]);
}

/// A sprite drawn on `layer`, so the frame holds that layer.
fn drawn(scene: &mut Scene, layer: i32) {
    let square = Rect {
        x: 0.0,
        y: 0.0,
        width: 4.0,
        height: 4.0,
    };
    let sprite = Sprite {
        texture: TextureId(1),
        source: square,
        size: (4.0, 4.0),
        anchor: (0.0, 0.0),
        tint: Color::WHITE,
    };
    scene.add(
        Pass::World,
        None,
        layer,
        Visual::Sprite(sprite),
        Transform::IDENTITY,
    );
}

#[test]
fn with_groups_a_light_lights_only_its_own_groups_layers() {
    let mut scene = Scene::default();
    let back = LayerGroup::new(-10..=-5);
    let play = LayerGroup::new(0..=4);
    light(
        &mut scene,
        -6,
        PointLight::new(Color::WHITE, 100.0, 10.0),
        Transform::IDENTITY,
    );
    let p = probe(&scene, &[back.clone(), play.clone()]);
    let at = LightArea::Point((0.0, 0.0));
    assert_eq!(p.at(-9, at).color, [1.0; 3], "its own group");
    assert_eq!(p.at(2, at).color, [0.0; 3], "another group");
    assert_eq!(p.at(20, at).color, [0.0; 3], "an implicit group");

    // Outside every group: one implicit group spans layers with no drawn explicit group between.
    let mut scene = Scene::default();
    light(
        &mut scene,
        -20,
        PointLight::new(Color::WHITE, 100.0, 10.0),
        Transform::IDENTITY,
    );
    let groups = [play];
    let p = probe(&scene, &groups);
    assert_eq!(
        p.at(30, at).color,
        [1.0; 3],
        "the group between draws nothing, so one implicit group"
    );
    drawn(&mut scene, 2);
    let p = probe(&scene, &groups);
    assert_eq!(
        p.at(30, at).color,
        [0.0; 3],
        "a drawn explicit group between splits them"
    );
    assert_eq!(p.at(-30, at).color, [1.0; 3], "the same side");
}

#[test]
fn scene_light_at_asks_once() {
    let mut scene = Scene::default();
    light(
        &mut scene,
        0,
        PointLight::new(Color::WHITE, 100.0, 10.0),
        Transform::at(10.0, 0.0),
    );
    let at = LightArea::Point((20.0, 0.0));
    assert_eq!(scene.light_at(&[], 0, at), probe(&scene, &[]).at(0, at));
}
