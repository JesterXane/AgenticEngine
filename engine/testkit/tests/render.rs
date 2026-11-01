//! The recording render backend.

use engine_render::backend::RenderBackend;
use engine_render::color::Color;
use engine_render::scene::{MeshId, Pass, Rect, Scene, Sprite, TextId, TextureId, View, Visual};
use engine_render::transform::Transform;
use engine_testkit::render::{RecordingBackend, describe};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn scene() -> Scene {
    let mut scene = Scene::new();
    scene.teleport_view(View {
        center: (100.0, 50.0),
        zoom: 1.0,
    });
    scene.add(
        Pass::World,
        None,
        2,
        Visual::Sprite(Sprite {
            texture: TextureId(3),
            source: Rect {
                x: 0.0,
                y: 0.0,
                width: 8.0,
                height: 8.0,
            },
            size: (8.0, 8.0),
            anchor: (0.5, 1.0),
            tint: Color::WHITE,
        }),
        Transform::at(110.0, 60.0),
    );
    scene.add(
        Pass::Screen,
        None,
        0,
        Visual::Mesh {
            mesh: MeshId(9),
            tint: Color::linear(1.0, 0.0, 0.0, 0.5),
        },
        Transform::at(4.0, 4.0),
    );
    scene.add(
        Pass::Screen,
        None,
        1,
        Visual::Text {
            text: TextId(5),
            tint: Color::WHITE,
        },
        Transform::at(10.0, 20.0),
    );
    scene
}

#[test]
fn it_records_every_frame_submitted() {
    let mut backend = RecordingBackend::default();
    let frame = scene().frame(1.0, (320.0, 180.0));
    backend.submit(&frame);
    backend.submit(&frame);
    assert_eq!(backend.frames.len(), 2);
    assert_eq!(backend.frames[1], frame);
}

#[test]
fn frames_describe_as_readable_lines_in_draw_order() {
    let frame = scene().frame(1.0, (320.0, 180.0));
    assert_eq!(
        describe(&frame),
        [
            "world layer 2: sprite texture 3 at (170.00, 100.00)",
            "screen layer 0: mesh 9 at (4.00, 4.00) tint (0.50, 0.00, 0.00, 0.50)",
            "screen layer 1: text 5 at (10.00, 20.00)",
        ]
    );
}

#[test]
fn lights_and_rays_describe_too() {
    use engine_render::light::{Light, PointLight, Ray};
    let mut scene = Scene::default();
    let glow = Color::linear(1.0, 0.5, 0.0, 1.0);
    let point = Visual::Light(Light::Point(PointLight::new(glow, 40.0, 4.0)));
    scene.add(Pass::World, None, 0, point, Transform::at(10.0, 0.0));
    let ray = Ray::new(25.0, 4.0, Color::WHITE);
    scene.add(Pass::World, None, 1, Visual::Ray(ray), Transform::IDENTITY);
    scene.add(
        Pass::World,
        None,
        1,
        Visual::Light(Light::Ray(ray)),
        Transform::IDENTITY,
    );
    let frame = scene.frame(1.0, (20.0, 10.0));
    assert_eq!(
        describe(&frame),
        [
            "world layer 0: light radius 40.00 at (20.00, 5.00) tint (1.00, 0.50, 0.00, 1.00)",
            "world layer 1: ray 25.00 long at (10.00, 5.00)",
            "world layer 1: light ray 25.00 long at (10.00, 5.00)",
        ]
    );
}

#[test]
fn distortions_describe_by_kind() {
    use engine_render::distortion::Distortion;
    let mut scene = Scene::default();
    let ring = Distortion::Ring {
        radius: 5.0,
        width: 2.0,
        strength: 1.0,
    };
    scene.add(
        Pass::World,
        None,
        3,
        Visual::Distortion(ring),
        Transform::IDENTITY,
    );
    let frame = scene.frame(1.0, (20.0, 10.0));
    assert_eq!(
        describe(&frame),
        ["world layer 3: distortion ring at (10.00, 5.00)"]
    );
}
