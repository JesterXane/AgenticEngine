//! The painter's sort on the GPU (M4 step 4, `docs/design/g-depth-animation.md`): a three-quarter
//! room with one figure behind a counter and one in front, added in an order that tree order
//! would draw wrong, on the pinned software rasterizers (WARP and lavapipe) with exact-hash goldens.

#![cfg(not(target_arch = "wasm32"))]

use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::finish::Finish;
use engine_render::gpu::{Target, read_rgba};
use engine_render::image::Image;
use engine_render::renderer::Renderer;
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::sort::LayerSort;
use engine_render::transform::Transform;
use engine_testkit::pixels::{Rasterizer, assert_pixels, block_on, gpu};

const SIZE: (u32, u32) = (96, 64);
const VIEWPORT: (f64, f64) = (96.0, 64.0);
const BACKGROUND: [u8; 4] = [30, 30, 40, 255];
const COUNTER: TextureId = TextureId(1);
const BEHIND: TextureId = TextureId(2);
const FRONT: TextureId = TextureId(3);
const BROWN: [u8; 4] = [140, 90, 40, 255];
const RED: [u8; 4] = [220, 40, 40, 255];
const BLUE: [u8; 4] = [40, 80, 230, 255];

// GOLDEN: record on first run (after the demo-checklist review, CLAUDE.md rule 9).
const ROOM_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x6576c821f70215d7),
    (Rasterizer::Lavapipe, 0x6576c821f70215d7),
];

fn solid(size: (u32, u32), color: [u8; 4]) -> Image {
    Image::new(size, color.repeat((size.0 * size.1) as usize)).unwrap()
}

/// A sprite showing all of a `texels`-sized image, `texels` units big, anchored at its bottom
/// middle (its feet).
fn standing(texture: TextureId, texels: (f64, f64)) -> Visual {
    Visual::Sprite(Sprite {
        texture,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: texels.0,
            height: texels.1,
        },
        size: texels,
        anchor: (0.5, 1.0),
        tint: Color::WHITE,
    })
}

/// The room: a counter whose front edge is at y 36 (x 32 to 64, y 28 to 36), a red figure whose
/// feet are at y 30 (behind it: x 36 to 44, y 14 to 30) and a blue one whose feet are at y 44 (in
/// front: x 52 to 60, y 28 to 44). Added front figure, counter, back figure: tree order would put
/// the red figure over the counter and the counter over the blue one.
fn room() -> Scene {
    let mut scene = Scene::new();
    let finish = Finish {
        tone_map: false,
        dither: false,
        ..Finish::DEFAULT
    };
    scene.teleport_finish(finish).unwrap();
    scene.teleport_view(View::new((48.0, 32.0), 1.0));
    let world = Pass::World;
    scene.add(
        world,
        None,
        0,
        standing(FRONT, (8.0, 16.0)),
        Transform::at(56.0, 44.0),
    );
    scene.add(
        world,
        None,
        0,
        standing(COUNTER, (32.0, 8.0)),
        Transform::at(48.0, 36.0),
    );
    scene.add(
        world,
        None,
        0,
        standing(BEHIND, (8.0, 16.0)),
        Transform::at(40.0, 30.0),
    );
    scene
        .set_sorting(vec![LayerSort {
            layers: 0..=0,
            axis: (0.0, -1.0),
            view_depth: false,
        }])
        .unwrap();
    scene
}

fn pixel(rgba: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((y * SIZE.0 + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

fn near(a: [u8; 4], b: [u8; 4]) -> bool {
    a.iter().zip(b).all(|(&x, y)| x.abs_diff(y) <= 2)
}

/// What every rasterizer must agree on before a golden is recorded.
fn check_room(rgba: &[u8]) -> Result<(), String> {
    let wanted = [
        ((2, 2), BACKGROUND, "the background"),
        ((48, 32), BROWN, "the counter"),
        ((40, 20), RED, "the back figure above the counter"),
        ((40, 29), BROWN, "the counter over the back figure's legs"),
        ((56, 32), BLUE, "the front figure over the counter"),
        ((56, 40), BLUE, "the front figure below the counter"),
    ];
    for ((x, y), color, what) in wanted {
        let got = pixel(rgba, x, y);
        if !near(got, color) {
            return Err(format!("{what}: ({x}, {y}) is {got:?}, not {color:?}"));
        }
    }
    Ok(())
}

#[test]
fn a_sorted_room_draws_figures_behind_and_in_front_of_a_counter() {
    let [r, g, b, a] = BACKGROUND;
    let background = Color::srgb8(r, g, b, a);
    for rasterizer in engine_testkit::pixels::native_rasterizers() {
        let gpu = gpu(rasterizer).unwrap();
        let mut renderer = Renderer::with_samples(&gpu, 1).unwrap();
        renderer.set_hdr(&gpu, false).unwrap();
        let mut art = AtlasBuilder::default();
        art.add(COUNTER, solid((32, 8), BROWN));
        art.add(BEHIND, solid((8, 16), RED));
        art.add(FRONT, solid((8, 16), BLUE));
        renderer.load_atlas(&gpu, &art).unwrap();
        let target = Target::new(&gpu, SIZE);
        let frame = room().frame(1.0, VIEWPORT);
        renderer.render(&gpu, &frame, VIEWPORT, &target, background);
        let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
        check_room(&rgba).unwrap_or_else(|e| panic!("{rasterizer:?}: {e}"));
        assert_pixels("sorted-room", rasterizer, target.size, &rgba, &ROOM_GOLDENS);
    }
}
