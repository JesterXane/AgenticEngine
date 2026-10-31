//! The sprite scene drawn by the pixel goldens in `tests/gpu.rs` (WARP, lavapipe) and
//! `tests/browser.rs` (SwiftShader): two atlases, overlapping sprites, a tint, a rotation, a
//! checkerboard shrunk to a quarter (mipmaps), and a screen-pass sprite.

use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::gpu::{Gpu, Target};
use engine_render::image::Image;
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::sprites::{SpriteRenderer, Stats};
use engine_render::transform::Transform;

pub const SIZE: (u32, u32) = (96, 64);
const VIEWPORT: (f64, f64) = (96.0, 64.0);
pub const BACKGROUND: [u8; 4] = [30, 30, 40, 255];

const GRADIENT: TextureId = TextureId(1);
const CHECKER: TextureId = TextureId(2);
const BLOB: TextureId = TextureId(3);

/// Red across, green down, opaque.
fn gradient() -> Image {
    let mut rgba = Vec::new();
    for y in 0..16u8 {
        for x in 0..16u8 {
            rgba.extend([x * 17, y * 17, 60, 255]);
        }
    }
    Image::new((16, 16), rgba).unwrap()
}

/// One-texel black and white squares.
fn checker() -> Image {
    let mut rgba = Vec::new();
    for y in 0..32u32 {
        for x in 0..32u32 {
            let v = if (x + y) % 2 == 0 { 255 } else { 0 };
            rgba.extend([v, v, v, 255]);
        }
    }
    Image::new((32, 32), rgba).unwrap()
}

/// A blue disc fading out to transparent edges.
fn blob() -> Image {
    let mut rgba = Vec::new();
    for y in 0..16 {
        for x in 0..16 {
            let (dx, dy) = (x as f64 - 7.5, y as f64 - 7.5);
            let a = (255.0 - (dx * dx + dy * dy) * 4.0).clamp(0.0, 255.0) as u8;
            rgba.extend([40, 80, 255, a]);
        }
    }
    Image::new((16, 16), rgba).unwrap()
}

fn sprite(texture: TextureId, texels: f64, size: f64, anchor: f64, tint: Color) -> Visual {
    Visual::Sprite(Sprite {
        texture,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: texels,
            height: texels,
        },
        size: (size, size),
        anchor: (anchor, anchor),
        tint,
    })
}

/// Loads the two atlases: the gradient and checker with the default mip levels, and the blob
/// with none.
pub fn sprite_renderer(gpu: &Gpu) -> SpriteRenderer {
    let mut sprites = SpriteRenderer::new(gpu);
    let mut art = AtlasBuilder::default();
    art.add(GRADIENT, gradient());
    art.add(CHECKER, checker());
    sprites.load_atlas(gpu, &art).unwrap();
    let mut small = AtlasBuilder::new(0);
    small.add(BLOB, blob());
    sprites.load_atlas(gpu, &small).unwrap();
    sprites
}

pub fn sprite_scene() -> Scene {
    let mut scene = Scene::default();
    scene.teleport_view(View {
        center: (48.0, 32.0),
        zoom: 1.0,
    });
    let white = Color::WHITE;
    let world = Pass::World;
    scene.add(
        world,
        None,
        0,
        sprite(GRADIENT, 16.0, 32.0, 0.0, white),
        Transform::at(12.0, 12.0),
    );
    scene.add(
        world,
        None,
        0,
        sprite(BLOB, 16.0, 32.0, 0.0, white),
        Transform::at(28.0, 20.0),
    );
    scene.add(
        world,
        None,
        0,
        sprite(CHECKER, 32.0, 8.0, 0.0, white),
        Transform::at(60.0, 8.0),
    );
    scene.add(
        world,
        None,
        1,
        sprite(
            GRADIENT,
            16.0,
            24.0,
            0.5,
            Color::linear(0.5, 1.0, 0.5, 0.75),
        ),
        Transform {
            translation: (72.0, 44.0),
            rotation: 0.5,
            scale: (1.0, 1.0),
        },
    );
    scene.add(
        Pass::Screen,
        None,
        0,
        sprite(BLOB, 16.0, 12.0, 0.0, white),
        Transform::at(4.0, 48.0),
    );
    scene
}

/// Clears the target and draws the scene.
pub fn draw_sprite_scene(gpu: &Gpu, sprites: &mut SpriteRenderer, target: &Target) -> Stats {
    let [r, g, b, a] = BACKGROUND;
    target.clear(gpu, Color::srgb8(r, g, b, a));
    sprites.render(gpu, &sprite_scene().frame(1.0, VIEWPORT), VIEWPORT, target)
}

/// What every rasterizer must agree on before a golden is recorded.
pub fn check_sprite_scene(stats: Stats, rgba: &[u8]) -> Result<(), String> {
    let expected = Stats {
        draws: 4,
        instances: 5,
        skipped: 0,
    };
    if stats != expected {
        return Err(format!("stats {stats:?}, expected {expected:?}"));
    }
    let pixel = |x: u32, y: u32| {
        let i = ((y * SIZE.0 + x) * 4) as usize;
        [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
    };
    if pixel(0, 0) != BACKGROUND {
        return Err(format!(
            "the corner is {:?}, not the background",
            pixel(0, 0)
        ));
    }
    // The checker averages to 0.5 in linear light, which sRGB stores as 188. Without mipmaps a
    // quarter-size checker samples single black or white texels instead.
    let grey = pixel(64, 12);
    if grey[..3].iter().any(|&c| !(180..=196).contains(&c)) {
        return Err(format!("the shrunk checker is {grey:?}, not mid grey"));
    }
    let blue = pixel(44, 36);
    if !(blue[2] > blue[0] + 60 && blue[2] > blue[1] + 60) {
        return Err(format!("the blob over the gradient is {blue:?}, not blue"));
    }
    if pixel(16, 16) == BACKGROUND || pixel(72, 44) == BACKGROUND || pixel(9, 53) == BACKGROUND {
        return Err("a sprite is missing".into());
    }
    Ok(())
}
