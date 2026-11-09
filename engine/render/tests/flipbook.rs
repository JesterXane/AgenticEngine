//! The flipbook sprite helper (M6 step 1c, `docs/design/g-depth-animation.md`; `DECISIONS.md`,
//! 2026-11-09, "Track G, ... M6 animation": one atlas image per frame): a render-sync system sets
//! a node's sprite from the frame its simulation-side player shows.

use engine_core::animation::{Clip, ClipFrame, ClipId, Mode, Player};
use engine_render::backend::RenderBackend;
use engine_render::color::Color;
use engine_render::flipbook::{FrameImage, show};
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::transform::Transform;
use engine_testkit::render::{RecordingBackend, describe};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEWPORT: (f64, f64) = (320.0, 180.0);

/// Texture `id`, a 16 by 24 image drawn 32 by 48 units, anchored at its feet.
fn image(id: u32) -> FrameImage {
    FrameImage {
        texture: TextureId(id),
        texels: (16.0, 24.0),
        size: (32.0, 48.0),
        anchor: (0.5, 1.0),
    }
}

/// Textures 1, 2 and 3 for a quarter second each, looping.
fn clips() -> Vec<Clip<FrameImage, ()>> {
    let frame = |id| ClipFrame {
        image: image(id),
        duration: 0.25,
        events: Vec::new(),
    };
    vec![Clip::new(vec![frame(1), frame(2), frame(3)], Mode::Loop)]
}

#[test]
fn a_frame_image_is_a_sprite_of_its_whole_image() {
    let tint = Color::linear(1.0, 0.5, 0.5, 1.0);
    assert_eq!(
        image(7).sprite(tint),
        Sprite {
            texture: TextureId(7),
            source: Rect {
                x: 0.0,
                y: 0.0,
                width: 16.0,
                height: 24.0,
            },
            size: (32.0, 48.0),
            anchor: (0.5, 1.0),
            tint,
        }
    );
}

#[test]
fn the_node_shows_the_players_frame_each_step() {
    let clips = clips();
    let mut scene = Scene::new();
    scene.teleport_view(View::new((160.0, 90.0), 1.0));
    let node = scene.add(
        Pass::World,
        None,
        0,
        Visual::Group,
        Transform::at(100.0, 120.0),
    );
    let mut player = Player::new(ClipId(0));
    let mut backend = RecordingBackend::default();
    for _ in 0..5 {
        scene.begin_step();
        player.advance(&clips, 0.25);
        assert!(show(&mut scene, node, &player, &clips, Color::WHITE));
        backend.submit(&scene.frame(1.0, VIEWPORT));
    }
    let lines: Vec<String> = backend.frames.iter().flat_map(describe).collect();
    let at = |t: u32| format!("world layer 0: sprite texture {t} at (100.00, 120.00)");
    // 0.25 s a step: frames 2, 3, then the loop's 1, 2, 3.
    assert_eq!(lines, [at(2), at(3), at(1), at(2), at(3)]);
}

#[test]
fn a_frame_between_steps_shows_the_current_steps_image() {
    // Visuals don't blend: only transforms interpolate (`docs/spec/render.md`, "Scene graph").
    let clips = clips();
    let mut scene = Scene::new();
    let node = scene.add(Pass::World, None, 0, Visual::Group, Transform::IDENTITY);
    let mut player = Player::new(ClipId(0));
    player.advance(&clips, 0.0);
    show(&mut scene, node, &player, &clips, Color::WHITE);
    scene.begin_step();
    player.advance(&clips, 0.25);
    show(&mut scene, node, &player, &clips, Color::WHITE);
    for alpha in [0.0, 0.5, 1.0] {
        let frame = scene.frame(alpha, VIEWPORT);
        match frame.world.items[0].visual {
            Visual::Sprite(s) => assert_eq!(s.texture, TextureId(2), "alpha {alpha}"),
            other => panic!("not a sprite: {other:?}"),
        }
    }
}

#[test]
fn the_helper_keeps_the_tint_it_is_given_and_reports_a_stale_node() {
    let clips = clips();
    let mut scene = Scene::new();
    let node = scene.add(Pass::World, None, 0, Visual::Group, Transform::IDENTITY);
    let player = Player::new(ClipId(0));
    let red = Color::linear(1.0, 0.0, 0.0, 1.0);
    assert!(show(&mut scene, node, &player, &clips, red));
    match scene.frame(1.0, VIEWPORT).world.items[0].visual {
        Visual::Sprite(s) => assert_eq!((s.texture, s.tint), (TextureId(1), red)),
        other => panic!("not a sprite: {other:?}"),
    }
    scene.remove(node);
    assert!(!show(&mut scene, node, &player, &clips, red));
}
