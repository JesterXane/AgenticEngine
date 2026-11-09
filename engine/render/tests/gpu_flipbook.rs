//! A flipbook on the GPU (M6 step 1c, `docs/design/g-depth-animation.md`): one node whose sprite
//! the helper sets from a player's frame, rendered at four times on the pinned software
//! rasterizers (WARP and lavapipe) with exact-hash goldens. Each frame is its own atlas image.

#![cfg(not(target_arch = "wasm32"))]

use engine_core::animation::{Clip, ClipFrame, ClipId, Mode, Player};
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::finish::Finish;
use engine_render::flipbook::{FrameImage, show};
use engine_render::gpu::{Target, read_rgba};
use engine_render::image::Image;
use engine_render::renderer::Renderer;
use engine_render::scene::{Pass, Scene, TextureId, View, Visual};
use engine_render::transform::Transform;
use engine_testkit::pixels::{Rasterizer, assert_pixels, block_on, gpu};

const SIZE: (u32, u32) = (64, 48);
const VIEWPORT: (f64, f64) = (64.0, 48.0);
const BACKGROUND: [u8; 4] = [30, 30, 40, 255];
/// Each frame's colour, and the bar's height in texels: a figure rising and sinking.
const FRAMES: [([u8; 4], u32); 3] = [
    ([220, 40, 40, 255], 8),
    ([40, 200, 60, 255], 12),
    ([40, 80, 230, 255], 16),
];

// GOLDEN: record on first run (after the demo-checklist review, CLAUDE.md rule 9), one per time.
const FLIPBOOK_GOLDENS: [[(Rasterizer, u64); 2]; 4] =
    [[(Rasterizer::Warp, 0), (Rasterizer::Lavapipe, 0)]; 4];

/// A 16-texel-wide image, `height` tall: transparent above a solid bar of `color` at its bottom.
fn bar(color: [u8; 4], height: u32) -> Image {
    let mut rgba = Vec::new();
    for y in 0..16 {
        for _ in 0..16 {
            rgba.extend(if y >= 16 - height { color } else { [0; 4] });
        }
    }
    Image::new((16, 16), rgba).unwrap()
}

/// Frames 0, 1, 2 then 1 again (ping-pong), 0.25 s each.
fn clips() -> Vec<Clip<FrameImage, ()>> {
    let frames = (0..3)
        .map(|i| ClipFrame {
            image: FrameImage {
                texture: TextureId(i + 1),
                texels: (16.0, 16.0),
                size: (32.0, 32.0),
                anchor: (0.5, 1.0),
            },
            duration: 0.25,
            events: Vec::new(),
        })
        .collect();
    vec![Clip::new(frames, Mode::PingPong)]
}

fn pixel(rgba: &[u8], x: u32, y: u32) -> [u8; 4] {
    let i = ((y * SIZE.0 + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

fn near(a: [u8; 4], b: [u8; 4]) -> bool {
    a.iter().zip(b).all(|(&x, y)| x.abs_diff(y) <= 2)
}

/// The figure stands at (32, 40), 32 units square: each texel is 2 pixels, so frame `k`'s bar
/// fills y from 40 - 2 × height to 40.
fn check(rgba: &[u8], k: usize) -> Result<(), String> {
    let (color, height) = FRAMES[k];
    let top = 40 - 2 * height;
    let wanted = [
        ((2, 2), BACKGROUND, "the background"),
        ((32, 38), color, "the bar's foot"),
        ((32, top + 1), color, "the bar's top"),
        ((32, top - 2), BACKGROUND, "above the bar"),
    ];
    for ((x, y), want, what) in wanted {
        let got = pixel(rgba, x, y);
        if !near(got, want) {
            return Err(format!(
                "frame {k}, {what}: ({x}, {y}) is {got:?}, not {want:?}"
            ));
        }
    }
    Ok(())
}

#[test]
fn a_flipbook_shows_each_frame_at_its_time() {
    let [r, g, b, a] = BACKGROUND;
    let background = Color::srgb8(r, g, b, a);
    let clips = clips();
    // Times 0, 0.25, 0.5 and 0.75: frames 0, 1, 2 and 1 on the way back.
    let times = [(0.0, 0), (0.25, 1), (0.5, 2), (0.75, 1)];
    for rasterizer in engine_testkit::pixels::native_rasterizers() {
        let gpu = gpu(rasterizer).unwrap();
        let mut renderer = Renderer::with_samples(&gpu, 1).unwrap();
        renderer.set_hdr(&gpu, false).unwrap();
        let mut art = AtlasBuilder::default();
        for (i, (color, height)) in FRAMES.iter().enumerate() {
            art.add(TextureId(i as u32 + 1), bar(*color, *height));
        }
        renderer.load_atlas(&gpu, &art).unwrap();
        let mut scene = Scene::new();
        let finish = Finish {
            tone_map: false,
            dither: false,
            ..Finish::DEFAULT
        };
        scene.teleport_finish(finish).unwrap();
        scene.teleport_view(View::new((32.0, 24.0), 1.0));
        let node = scene.add(
            Pass::World,
            None,
            0,
            Visual::Group,
            Transform::at(32.0, 40.0),
        );
        let mut player = Player::new(ClipId(0));
        let mut now = 0.0;
        for (shot, &(time, k)) in times.iter().enumerate() {
            player.advance(&clips, time - now);
            now = time;
            assert_eq!(player.frame(&clips), k);
            show(&mut scene, node, &player, &clips, Color::WHITE);
            let target = Target::new(&gpu, SIZE);
            renderer.render(
                &gpu,
                &scene.frame(1.0, VIEWPORT),
                VIEWPORT,
                &target,
                background,
            );
            let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
            check(&rgba, k).unwrap_or_else(|e| panic!("{rasterizer:?}: {e}"));
            let name = format!("flipbook-{shot}");
            assert_pixels(&name, rasterizer, SIZE, &rgba, &FLIPBOOK_GOLDENS[shot]);
        }
    }
}
