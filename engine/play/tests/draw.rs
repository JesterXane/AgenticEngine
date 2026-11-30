//! Track D+Q step 5c, a frame drawn (`DECISIONS.md`, 2026-11-30, "Track D+Q step 5c, the play
//! tool's debug view"): a game's scene on WARP; the debug overlay's shapes over it when the crate's
//! `debug-view` feature is on, and refused when it is off.

#![cfg(not(target_arch = "wasm32"))]

use engine_play::draw;
use engine_render::color::Color;
use engine_render::renderer::Renderer;
use engine_render::scene::{Scene, View};
use engine_testkit::pixels::{Rasterizer, block_on, gpu};

/// Whether pixel `p` is within `by` levels of `want` in every channel.
fn near(p: &[u8], want: [u8; 4], by: u8) -> bool {
    p.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= by)
}

fn scene() -> Scene {
    let mut scene = Scene::new();
    scene.teleport_view(View::new((100.0, 50.0), 1.0));
    scene
}

#[test]
fn a_frame_is_the_scene_drawn_at_its_size() {
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = Renderer::with_samples(&gpu, 1).unwrap();
    let clear = Color::srgb8(10, 20, 30, 255);
    let rgba = block_on(draw(&gpu, &mut renderer, &scene(), (200, 100), clear, None)).unwrap();
    assert_eq!(rgba.len(), 200 * 100 * 4);
    // Every pixel the clear colour, to two levels (the renderer's output varies it a little).
    assert!(
        rgba.chunks(4).all(|p| near(p, [10, 20, 30, 255], 2)),
        "an empty scene is its clear colour"
    );
}

#[cfg(not(feature = "debug-view"))]
#[test]
fn the_debug_view_is_refused_without_its_feature() {
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = Renderer::with_samples(&gpu, 1).unwrap();
    let e = block_on(draw(
        &gpu,
        &mut renderer,
        &scene(),
        (200, 100),
        Color::WHITE,
        Some(()),
    ))
    .unwrap_err();
    assert!(e.contains("debug-view"), "{e}");
}

#[cfg(feature = "debug-view")]
#[test]
fn the_debug_views_shapes_are_drawn_over_the_scene() {
    use engine_render::debug::{DebugKind, DebugShape};
    use engine_render::scene::Rect;
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = Renderer::with_samples(&gpu, 1).unwrap();
    let clear = Color::srgb8(10, 20, 30, 255);
    let solid = DebugShape::Box {
        kind: DebugKind::Solid,
        rect: Rect {
            x: 60.0,
            y: 20.0,
            width: 80.0,
            height: 60.0,
        },
    };
    let rgba = block_on(draw(
        &gpu,
        &mut renderer,
        &scene(),
        (200, 100),
        clear,
        Some(vec![solid]),
    ))
    .unwrap();
    let changed = rgba
        .chunks(4)
        .filter(|p| !near(p, [10, 20, 30, 255], 3))
        .count();
    assert!(changed > 200, "the box shows: {changed} pixels");
    // Its outline at the box's left edge (x 60), not far outside it (x 20).
    let at = |x: usize, y: usize| &rgba[(y * 200 + x) * 4..(y * 200 + x) * 4 + 4];
    assert!(!near(at(60, 50), [10, 20, 30, 255], 3));
    assert!(near(at(20, 50), [10, 20, 30, 255], 2));
}
