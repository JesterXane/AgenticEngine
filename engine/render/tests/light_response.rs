//! Track O step 5, light-reactive materials (`DECISIONS.md`, 2026-11-18, "Track O step 5,
//! light-reactive materials"): a node's `LightResponse { color, strength }` shifts its art's
//! colour toward `color` by strength × the brightness of the light on it (ambient left out),
//! clamped to 1, keeping the art's brightness: a colour shift only. Headless here: the CPU
//! reference the shader follows, the setting's check, and what batching hands the shader.

use engine_render::batch::{Instance, batch};
use engine_render::color::Color;
use engine_render::light::{LightResponse, respond};
use engine_render::probe::luminance;
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, Visual};
use engine_render::transform::Transform;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn warm() -> LightResponse {
    LightResponse {
        color: Color::linear(1.0, 0.5, 0.1, 1.0),
        strength: 2.0,
    }
}

fn close(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5)
}

#[test]
fn no_light_or_no_strength_leaves_the_colour() {
    let paper = [0.8, 0.8, 0.7];
    assert_eq!(respond(paper, [0.0; 3], &warm()), paper);
    let none = LightResponse {
        strength: 0.0,
        ..warm()
    };
    assert_eq!(respond(paper, [1.0; 3], &none), paper);
}

#[test]
fn bright_light_turns_it_to_the_colour_at_the_same_brightness() {
    let paper = [0.8, 0.8, 0.7];
    let shifted = respond(paper, [1.0; 3], &warm());
    assert!(
        (luminance(shifted) - luminance(paper)).abs() < 1e-5,
        "{shifted:?}"
    );
    // The response's hue: in proportion to its colour.
    let k = shifted[0];
    assert!(close(shifted, [k, k * 0.5, k * 0.1]), "{shifted:?}");
}

#[test]
fn some_light_mixes_part_of_the_way_by_strength_times_its_brightness() {
    let paper = [0.8, 0.8, 0.7];
    let light = [0.2, 0.2, 0.2];
    let full = respond(paper, [10.0; 3], &warm());
    let t = 2.0 * luminance(light);
    let want: Vec<f32> = paper
        .iter()
        .zip(full)
        .map(|(p, f)| p + (f - p) * t)
        .collect();
    assert!(close(
        respond(paper, light, &warm()),
        [want[0], want[1], want[2]]
    ));
}

#[test]
fn a_black_response_colour_leaves_the_colour() {
    let black = LightResponse {
        color: Color::linear(0.0, 0.0, 0.0, 1.0),
        strength: 5.0,
    };
    assert_eq!(respond([0.5; 3], [1.0; 3], &black), [0.5; 3]);
}

#[test]
fn a_response_is_checked() {
    assert!(warm().check().is_ok());
    for bad in [
        LightResponse {
            strength: -1.0,
            ..warm()
        },
        LightResponse {
            strength: f32::NAN,
            ..warm()
        },
        LightResponse {
            color: Color::linear(-0.5, 0.0, 0.0, 1.0),
            ..warm()
        },
    ] {
        assert!(bad.check().is_err(), "{bad:?}");
    }
}

fn card() -> Visual {
    Visual::Sprite(Sprite {
        texture: TextureId(1),
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 4.0,
            height: 4.0,
        },
        size: (40.0, 20.0),
        anchor: (0.0, 0.0),
        tint: Color::WHITE,
    })
}

fn region(_: TextureId) -> Option<engine_render::batch::Region> {
    Some(engine_render::batch::Region {
        page: 0,
        origin: (0.0, 0.0),
        page_size: (64.0, 64.0),
        normal: false,
        height: false,
        nearest: false,
    })
}

#[test]
fn the_scene_keeps_a_nodes_response_and_batching_hands_it_to_the_shader() {
    let mut scene = Scene::default();
    let node = scene.add(Pass::World, None, 0, card(), Transform::IDENTITY);
    let plain = scene.add(Pass::World, None, 0, card(), Transform::at(50.0, 0.0));
    assert_eq!(scene.set_light_response(node, Some(warm())), Ok(true));
    let bad = LightResponse {
        strength: -1.0,
        ..warm()
    };
    assert!(scene.set_light_response(node, Some(bad)).is_err());
    let frame = scene.frame(1.0, (320.0, 180.0));
    let item = |n| frame.world.items.iter().find(|i| i.node == n).unwrap();
    assert_eq!(item(node).response, Some(warm()), "the bad one wasn't kept");
    assert_eq!(item(plain).response, None);
    let b = batch(&frame, region, |_| true, |_, _| None);
    let response: Vec<[f32; 4]> = b.instances.iter().map(|i| i.response).collect();
    assert_eq!(response, [[1.0, 0.5, 0.1, 2.0], [0.0; 4]]);

    scene.set_light_response(node, None).unwrap();
    assert_eq!(
        scene.frame(1.0, (320.0, 180.0)).world.items[0].response,
        None,
        "cleared"
    );
    scene.remove(node);
    assert_eq!(scene.set_light_response(node, Some(warm())), Ok(false));
}

#[test]
fn an_instance_carries_its_response_last_in_its_bytes() {
    let i = Instance {
        response: [1.0, 2.0, 3.0, 4.0],
        ..Instance::default()
    };
    let bytes = i.to_bytes();
    let tail: Vec<f32> = bytes[bytes.len() - 16..]
        .chunks(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();
    assert_eq!(tail, [1.0, 2.0, 3.0, 4.0]);
}
