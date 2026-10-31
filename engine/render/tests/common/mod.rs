//! The scenes drawn by the pixel goldens in `tests/gpu.rs` (WARP, lavapipe) and
//! `tests/browser.rs` (SwiftShader).
//!
//! - The sprite scene: two atlases, overlapping sprites, a tint, a rotation, a checkerboard
//!   shrunk to a quarter (mipmaps), and a screen-pass sprite.
//! - The shape scene: gradient fills, a stroke, an even-odd star, a dashed zigzag, a small
//!   circle drawn eight times bigger, repeating stripes, and two rotated sprites, drawn with 1
//!   and 4 MSAA samples.

use engine_render::atlas::AtlasBuilder;
use engine_render::batch::Stats;
use engine_render::color::Color;
use engine_render::gpu::{Gpu, Target};
use engine_render::image::Image;
use engine_render::renderer::Renderer;
use engine_render::scene::{MeshId, Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::shapes::{
    Cap, Dash, FillRule, Join, Paint, Part, Path, Shape, Spread, Stop, Stroke, Style,
};
use engine_render::transform::Transform;

pub const SIZE: (u32, u32) = (96, 64);
const VIEWPORT: (f64, f64) = (96.0, 64.0);
pub const BACKGROUND: [u8; 4] = [30, 30, 40, 255];

const GRADIENT: TextureId = TextureId(1);
const CHECKER: TextureId = TextureId(2);
const BLOB: TextureId = TextureId(3);

fn background() -> Color {
    let [r, g, b, a] = BACKGROUND;
    Color::srgb8(r, g, b, a)
}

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

/// A renderer with `samples` MSAA samples and the two atlases: the gradient and checker with
/// the default mip levels, and the blob with none.
pub fn renderer(gpu: &Gpu, samples: u32) -> Renderer {
    let mut renderer = Renderer::with_samples(gpu, samples).unwrap();
    let mut art = AtlasBuilder::default();
    art.add(GRADIENT, gradient());
    art.add(CHECKER, checker());
    renderer.load_atlas(gpu, &art).unwrap();
    let mut small = AtlasBuilder::new(0);
    small.add(BLOB, blob());
    renderer.load_atlas(gpu, &small).unwrap();
    renderer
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

/// Clears the target to the background and draws the sprite scene.
pub fn draw_sprite_scene(gpu: &Gpu, renderer: &mut Renderer, target: &Target) -> Stats {
    let frame = sprite_scene().frame(1.0, VIEWPORT);
    renderer.render(gpu, &frame, VIEWPORT, target, background())
}

fn pixel(rgba: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * width + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

/// What every rasterizer must agree on before a golden is recorded.
pub fn check_sprite_scene(stats: Stats, rgba: &[u8]) -> Result<(), String> {
    let expected = Stats {
        draws: 4,
        mesh_draws: 0,
        instances: 5,
        skipped: 0,
    };
    if stats != expected {
        return Err(format!("stats {stats:?}, expected {expected:?}"));
    }
    let pixel = |x, y| pixel(rgba, SIZE.0, x, y);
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

pub const SHAPE_SIZE: (u32, u32) = (128, 96);
const SHAPE_VIEWPORT: (f64, f64) = (128.0, 96.0);

const PANEL: MeshId = MeshId(1);
const ORB: MeshId = MeshId(2);
const STAR: MeshId = MeshId(3);
const ZIGZAG: MeshId = MeshId(4);
const DOT: MeshId = MeshId(5);
const STRIPES: MeshId = MeshId(6);

fn srgb(r: u8, g: u8, b: u8) -> Color {
    Color::srgb8(r, g, b, 255)
}

fn stop(offset: f32, color: Color) -> Stop {
    Stop { offset, color }
}

/// Registers the scene's shapes.
pub fn add_shapes(gpu: &Gpu, renderer: &mut Renderer) {
    let mut outline = Stroke::new(2.0);
    outline.join = Join::Round;
    let panel = Shape {
        parts: vec![
            Part::fill(
                Path::rounded_rect(0.0, 0.0, 40.0, 28.0, 6.0),
                Paint::Linear {
                    start: (0.0, 0.0),
                    end: (40.0, 0.0),
                    stops: vec![stop(0.0, srgb(255, 0, 0)), stop(1.0, srgb(255, 255, 0))],
                    spread: Spread::Pad,
                },
            ),
            Part::stroke(
                Path::rounded_rect(0.0, 0.0, 40.0, 28.0, 6.0),
                outline,
                Paint::Solid(srgb(240, 240, 240)),
            ),
        ],
    };
    let orb = Shape {
        parts: vec![Part::fill(
            Path::circle(0.0, 0.0, 14.0),
            Paint::Radial {
                center: (0.0, 0.0),
                radius: 7.0,
                stops: vec![stop(0.0, srgb(0, 0, 255)), stop(1.0, srgb(0, 255, 255))],
                spread: Spread::Reflect,
            },
        )],
    };
    let points: Vec<(f32, f32)> = (0..5)
        .map(|k| {
            let a = k as f64 * 4.0 * std::f64::consts::PI / 5.0;
            let (x, y) = (engine_core::math::cos(a), engine_core::math::sin(a));
            ((12.0 * x) as f32, (12.0 * y) as f32)
        })
        .collect();
    let star = Shape {
        parts: vec![Part {
            path: Path::polygon(&points),
            style: Style::Fill(FillRule::EvenOdd),
            paint: Paint::Solid(srgb(40, 200, 60)),
        }],
    };
    let mut dashed = Stroke::new(3.0);
    dashed.cap = Cap::Square;
    // Square caps add half the width to both ends of each dash, so 6-unit gaps leave 3 open.
    dashed.dash = Some(Dash {
        pattern: vec![6.0, 6.0],
        offset: 2.0,
    });
    let zigzag = Shape {
        parts: vec![Part::stroke(
            Path::polyline(&[(0.0, 0.0), (20.0, 10.0), (40.0, 0.0), (60.0, 10.0)]),
            dashed,
            Paint::Solid(srgb(255, 140, 0)),
        )],
    };
    let dot = Shape {
        parts: vec![Part::fill(
            Path::circle(0.0, 0.0, 2.0),
            Paint::Solid(Color::WHITE),
        )],
    };
    let stripes = Shape {
        parts: vec![Part::fill(
            Path::rect(0.0, 0.0, 30.0, 10.0),
            Paint::Linear {
                start: (0.0, 0.0),
                end: (6.0, 0.0),
                stops: vec![stop(0.0, Color::BLACK), stop(1.0, Color::WHITE)],
                spread: Spread::Repeat,
            },
        )],
    };
    for (id, shape) in [
        (PANEL, panel),
        (ORB, orb),
        (STAR, star),
        (ZIGZAG, zigzag),
        (DOT, dot),
        (STRIPES, stripes),
    ] {
        renderer.add_shape(gpu, id, shape).unwrap();
    }
}

fn mesh(id: MeshId) -> Visual {
    Visual::Mesh {
        mesh: id,
        tint: Color::WHITE,
    }
}

fn turned(x: f64, y: f64, rotation: f64) -> Transform {
    Transform {
        translation: (x, y),
        rotation,
        scale: (1.0, 1.0),
    }
}

pub fn shape_scene() -> Scene {
    let mut scene = Scene::default();
    scene.teleport_view(View {
        center: (64.0, 48.0),
        zoom: 1.0,
    });
    let world = Pass::World;
    scene.add(world, None, 0, mesh(PANEL), Transform::at(4.0, 4.0));
    scene.add(world, None, 0, mesh(ORB), Transform::at(70.0, 22.0));
    scene.add(world, None, 0, mesh(STAR), Transform::at(110.0, 20.0));
    scene.add(world, None, 0, mesh(ZIGZAG), Transform::at(4.0, 50.0));
    scene.add(
        world,
        None,
        0,
        mesh(DOT),
        Transform {
            translation: (100.0, 70.0),
            rotation: 0.0,
            scale: (8.0, 8.0),
        },
    );
    scene.add(world, None, 0, mesh(STRIPES), Transform::at(4.0, 76.0));
    let white = Color::WHITE;
    scene.add(
        world,
        None,
        1,
        sprite(BLOB, 16.0, 20.0, 0.5, white),
        turned(60.0, 72.0, 0.6),
    );
    scene.add(
        world,
        None,
        1,
        sprite(GRADIENT, 16.0, 16.0, 0.5, white),
        turned(44.0, 72.0, 0.6),
    );
    scene
}

/// Clears the target to the background and draws the shape scene.
pub fn draw_shape_scene(gpu: &Gpu, renderer: &mut Renderer, target: &Target) -> Stats {
    let frame = shape_scene().frame(1.0, SHAPE_VIEWPORT);
    renderer.render(gpu, &frame, SHAPE_VIEWPORT, target, background())
}

/// A named check on one pixel.
type Check = (&'static str, (u32, u32), fn([u8; 4]) -> bool);

/// What every rasterizer must agree on before a golden is recorded.
pub fn check_shape_scene(stats: Stats, rgba: &[u8]) -> Result<(), String> {
    let expected = Stats {
        draws: 8,
        mesh_draws: 6,
        instances: 8,
        skipped: 0,
    };
    if stats != expected {
        return Err(format!("stats {stats:?}, expected {expected:?}"));
    }
    let pixel = |x, y| pixel(rgba, SHAPE_SIZE.0, x, y);
    let checks: [Check; 7] = [
        ("the corner is background", (0, 0), |p| p == BACKGROUND),
        ("the star's middle is empty (even-odd)", (110, 20), |p| {
            p == BACKGROUND
        }),
        ("the star's arm is green", (118, 20), |p| {
            p[1] > 150 && p[0] < 100
        }),
        // The pixel's center is 0.7 units from the orb's, 0.1 of the way to cyan.
        ("the orb's middle is blue", (70, 22), |p| {
            p[2] > 220 && p[0] < 30 && p[1] < 120
        }),
        ("the zoomed dot is white", (100, 70), |p| {
            p[..3].iter().all(|&c| c > 245)
        }),
        ("the panel starts red", (6, 18), |p| p[0] > 200 && p[1] < 90),
        ("the panel ends yellow", (40, 18), |p| {
            p[0] > 200 && p[1] > 180
        }),
    ];
    for (what, (x, y), ok) in checks {
        let p = pixel(x, y);
        if !ok(p) {
            return Err(format!("{what}: ({x}, {y}) is {p:?}"));
        }
    }
    Ok(())
}

/// The number of distinct colors: smoothed edges add in-between ones.
pub fn distinct_colors(rgba: &[u8]) -> usize {
    let mut colors: Vec<[u8; 4]> = rgba.as_chunks::<4>().0.to_vec();
    colors.sort();
    colors.dedup();
    colors.len()
}
