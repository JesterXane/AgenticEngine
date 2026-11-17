//! The debug overlay's shapes (track A step 2; `DECISIONS.md`, 2026-11-17, "Track A step 2"):
//! a list on the scene, carried in the frame, drawn by the renderer after the world pass's
//! layer groups and before the screen pass as 2 px outlines and faint fills, one colour per kind.

#![cfg(feature = "debug-view")]

use engine_render::color::Color;
use engine_render::debug::{DebugKind, DebugShape, colour, screen_pass};
use engine_render::scene::{Rect, Scene, Sprite, View, Visual};
use engine_render::transform::Affine;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEWPORT: (f64, f64) = (96.0, 64.0);

fn solid(x: f64, y: f64, width: f64, height: f64) -> DebugShape {
    DebugShape::Box {
        kind: DebugKind::Solid,
        rect: Rect {
            x,
            y,
            width,
            height,
        },
    }
}

/// A drawn quad's corners in viewport pixels: (0, 0), (1, 0), (1, 1), (0, 1) of the sprite.
fn corners(transform: Affine, sprite: &Sprite) -> [(f64, f64); 4] {
    let (w, h) = sprite.size;
    let quad = transform.then_local(Affine {
        m: [w, 0.0, 0.0, h, -sprite.anchor.0 * w, -sprite.anchor.1 * h],
    });
    [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].map(|p| quad.apply(p))
}

fn near(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9
}

fn sprites(shapes: &[DebugShape], view: Affine) -> Vec<(Affine, Sprite)> {
    screen_pass(shapes, view, VIEWPORT)
        .items
        .into_iter()
        .map(|item| match item.visual {
            Visual::Sprite(sprite) => (item.transform, sprite),
            other => panic!("not a sprite: {other:?}"),
        })
        .collect()
}

#[test]
fn the_scene_carries_its_debug_list_into_the_frame_until_replaced() {
    let mut scene = Scene::default();
    assert!(scene.frame(1.0, VIEWPORT).debug.is_empty());
    scene.set_debug(vec![solid(1.0, 2.0, 3.0, 4.0)]);
    assert_eq!(
        scene.frame(1.0, VIEWPORT).debug,
        [solid(1.0, 2.0, 3.0, 4.0)]
    );
    assert_eq!(
        scene.frame(0.5, VIEWPORT).debug.len(),
        1,
        "kept across frames"
    );
    scene.set_debug(Vec::new());
    assert!(scene.frame(1.0, VIEWPORT).debug.is_empty());
}

#[test]
fn the_debug_list_is_in_neither_pass_so_coverage_and_the_lint_never_see_it() {
    let mut scene = Scene::default();
    scene.set_debug(vec![solid(1.0, 2.0, 3.0, 4.0)]);
    let frame = scene.frame(1.0, VIEWPORT);
    assert!(frame.world.items.is_empty());
    assert!(frame.screen.items.is_empty());
}

#[test]
fn each_kind_has_its_colour() {
    // Solids green, tiles a dimmer green, actors cyan, slope tiles and ground lines yellow.
    let green = Color::linear(0.1, 0.9, 0.2, 1.0);
    assert_eq!(colour(DebugKind::Solid), green);
    assert_eq!(colour(DebugKind::Tile), Color::linear(0.05, 0.45, 0.1, 1.0));
    assert_eq!(colour(DebugKind::Actor), Color::linear(0.0, 0.8, 0.9, 1.0));
    assert_eq!(
        colour(DebugKind::Slope),
        Color::linear(0.95, 0.85, 0.1, 1.0)
    );
    assert_eq!(colour(DebugKind::GroundLine), colour(DebugKind::Slope));
}

#[test]
fn a_box_is_a_faint_fill_then_four_2_px_outlines_through_the_world_view() {
    // The world view zooms 2 and moves world (10, 5) to the viewport's corner.
    let view = Affine {
        m: [2.0, 0.0, 0.0, 2.0, -20.0, -10.0],
    };
    let drawn = sprites(&[solid(10.0, 5.0, 20.0, 10.0)], view);
    assert_eq!(drawn.len(), 5, "a fill and four sides");

    let (fill_at, fill) = &drawn[0];
    let c = corners(*fill_at, fill);
    assert!(near(c[0], (0.0, 0.0)) && near(c[2], (40.0, 20.0)), "{c:?}");
    let green = colour(DebugKind::Solid);
    assert_eq!(
        fill.tint,
        Color::linear(0.1, 0.9, 0.2, 0.15),
        "a faint fill"
    );

    // Each side runs corner to corner, 2 px wide, centred on the box's edge.
    let wanted = [
        ((0.0, 0.0), (40.0, 0.0)),
        ((40.0, 0.0), (40.0, 20.0)),
        ((40.0, 20.0), (0.0, 20.0)),
        ((0.0, 20.0), (0.0, 0.0)),
    ];
    for ((at, line), (from, to)) in drawn[1..].iter().zip(wanted) {
        assert_eq!(line.tint, green);
        assert_eq!(line.size.1, 2.0, "2 px wide");
        assert!(near(at.apply((0.0, 0.0)), from), "{from:?}");
        assert!(near(at.apply((line.size.0, 0.0)), to), "{to:?}");
    }
}

#[test]
fn a_line_is_one_outline_and_a_polygon_closes_with_no_fill() {
    let line = DebugShape::Line {
        kind: DebugKind::GroundLine,
        from: (0.0, 10.0),
        to: (30.0, 20.0),
    };
    let drawn = sprites(&[line], Affine::IDENTITY);
    assert_eq!(drawn.len(), 1);
    let (at, sprite) = &drawn[0];
    assert!(near(at.apply((0.0, 0.0)), (0.0, 10.0)));
    assert!(near(at.apply((sprite.size.0, 0.0)), (30.0, 20.0)));
    assert_eq!(sprite.tint, colour(DebugKind::GroundLine));

    let slope = DebugShape::Polygon {
        kind: DebugKind::Slope,
        points: vec![(0.0, 32.0), (32.0, 0.0), (32.0, 32.0)],
    };
    let drawn = sprites(&[slope], Affine::IDENTITY);
    assert_eq!(drawn.len(), 3, "three sides, the last closing it");
    let (at, sprite) = &drawn[2];
    assert!(near(at.apply((0.0, 0.0)), (32.0, 32.0)));
    assert!(near(at.apply((sprite.size.0, 0.0)), (0.0, 32.0)));
}

#[test]
fn fills_draw_before_every_outline() {
    let shapes = [solid(0.0, 0.0, 4.0, 4.0), solid(10.0, 0.0, 4.0, 4.0)];
    let drawn = sprites(&shapes, Affine::IDENTITY);
    assert_eq!(drawn.len(), 10);
    assert!(
        drawn[..2].iter().all(|(_, s)| s.tint.a < 0.5),
        "two fills first"
    );
    assert!(drawn[2..].iter().all(|(_, s)| s.tint.a == 1.0));
}

#[test]
fn a_zero_length_side_draws_nothing() {
    // A 45° slope tile's outline repeats a corner where its top meets its bottom.
    let slope = DebugShape::Polygon {
        kind: DebugKind::Slope,
        points: vec![(0.0, 32.0), (0.0, 32.0), (32.0, 0.0), (32.0, 32.0)],
    };
    assert_eq!(sprites(&[slope], Affine::IDENTITY).len(), 3);
}

#[test]
fn the_pass_follows_a_turned_view() {
    let mut scene = Scene::default();
    let mut view = View::new((0.0, 0.0), 1.0);
    view.rotation = std::f64::consts::FRAC_PI_2;
    scene.teleport_view(view);
    let world = scene.frame(1.0, VIEWPORT).world.view;
    let drawn = sprites(&[solid(0.0, 0.0, 10.0, 4.0)], world);
    let (at, fill) = &drawn[0];
    let c = corners(*at, fill);
    for (corner, point) in c
        .iter()
        .zip([(0.0, 0.0), (10.0, 0.0), (10.0, 4.0), (0.0, 4.0)])
    {
        assert!(near(*corner, world.apply(point)), "{c:?}");
    }
}

/// The overlay drawn by the renderer (WARP and lavapipe), in 8-bit straight into the target and
/// in HDR through layer groups: a solid's outline green, its inside faintly green over the
/// clear colour, and the rest of the frame untouched.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn the_renderer_draws_the_overlay_over_the_world() {
    use engine_render::gpu::{Target, read_rgba};
    use engine_render::renderer::Renderer;
    use engine_testkit::pixels::{Rasterizer, block_on, gpu};

    let size = (96, 64);
    let clear = Color::srgb8(30, 30, 40, 255);
    let pixel = |rgba: &[u8], x: u32, y: u32| {
        let i = ((y * size.0 + x) * 4) as usize;
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    };
    for r in [Rasterizer::Warp, Rasterizer::Lavapipe] {
        for hdr in [false, true] {
            let gpu = gpu(r).unwrap();
            let mut renderer = Renderer::with_samples(&gpu, 1).unwrap();
            renderer.set_hdr(&gpu, hdr).unwrap();
            let mut scene = Scene::default();
            // World (0, 0) is the viewport's middle: the box covers 28 to 68 across, 22 to 42 down.
            scene.set_debug(vec![solid(-20.0, -10.0, 40.0, 20.0)]);
            let target = Target::new(&gpu, size);
            let frame = scene.frame(1.0, VIEWPORT);
            renderer.render(&gpu, &frame, VIEWPORT, &target, clear);
            let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
            let what = format!("{r:?}, hdr {hdr}");
            let [cr, cg, cb] = pixel(&rgba, 4, 4);
            assert!(
                cg < 60 && cr < 60,
                "{what}: the clear colour, {:?}",
                (cr, cg, cb)
            );
            let [er, eg, eb] = pixel(&rgba, 28, 32);
            assert!(
                eg > 200 && er < 120 && eb < 140,
                "{what}: the left side {:?}",
                (er, eg, eb)
            );
            let [ir, ig, ib] = pixel(&rgba, 48, 32);
            assert!(
                ig > cg + 10 && ig < 140,
                "{what}: the faint fill {:?}",
                (ir, ig, ib)
            );
            assert!(
                ir < 80 && ib < 80,
                "{what}: the faint fill {:?}",
                (ir, ig, ib)
            );
            // Two pixels outside the 2 px side is clear again.
            assert_eq!(
                pixel(&rgba, 25, 32),
                [cr, cg, cb],
                "{what}: outside the side"
            );
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_frame_with_no_debug_shapes_draws_no_overlay() {
    use engine_render::gpu::{Target, read_rgba};
    use engine_render::renderer::Renderer;
    use engine_testkit::pixels::{Rasterizer, block_on, gpu};

    // A scene whose list was emptied renders byte for byte as one that never had shapes (the
    // clear colour is dithered, so the frames are compared, not each pixel to the clear).
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = Renderer::with_samples(&gpu, 1).unwrap();
    renderer.set_hdr(&gpu, false).unwrap();
    let clear = Color::srgb8(30, 30, 40, 255);
    let mut render = |scene: &Scene| {
        let target = Target::new(&gpu, (96, 64));
        renderer.render(&gpu, &scene.frame(1.0, VIEWPORT), VIEWPORT, &target, clear);
        block_on(read_rgba(&gpu, &target)).unwrap()
    };
    let never = render(&Scene::default());
    let mut emptied = Scene::default();
    emptied.set_debug(vec![solid(-20.0, -10.0, 40.0, 20.0)]);
    let shown = render(&emptied);
    emptied.set_debug(Vec::new());
    let after = render(&emptied);
    assert!(after != shown, "the overlay went away");
    assert!(after == never, "as if it had never been set");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn hidden_the_overlay_draws_nothing_and_shown_again_it_returns() {
    use engine_render::gpu::{Target, read_rgba};
    use engine_render::renderer::Renderer;
    use engine_testkit::pixels::{Rasterizer, block_on, gpu};

    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = Renderer::with_samples(&gpu, 1).unwrap();
    renderer.set_hdr(&gpu, false).unwrap();
    let clear = Color::srgb8(30, 30, 40, 255);
    let render = |renderer: &mut Renderer, scene: &Scene| {
        let target = Target::new(&gpu, (96, 64));
        renderer.render(&gpu, &scene.frame(1.0, VIEWPORT), VIEWPORT, &target, clear);
        block_on(read_rgba(&gpu, &target)).unwrap()
    };
    let never = render(&mut renderer, &Scene::default());
    let mut scene = Scene::default();
    scene.set_debug(vec![solid(-20.0, -10.0, 40.0, 20.0)]);
    let shown = render(&mut renderer, &scene);
    assert!(shown != never, "shown by default");
    renderer.set_debug_shown(false);
    assert!(render(&mut renderer, &scene) == never, "hidden");
    renderer.set_debug_shown(true);
    assert!(render(&mut renderer, &scene) == shown, "shown again");
}
