//! The scenes drawn by the pixel goldens in `tests/gpu.rs` (WARP, lavapipe) and
//! `tests/browser.rs` and `tests/browser_look.rs` (SwiftShader).
//!
//! - The sprite scene: two atlases, overlapping sprites, a tint, a rotation, a checkerboard
//!   shrunk to a quarter (mipmaps), and a screen-pass sprite.
//! - The shape scene: gradient fills, a stroke, an even-odd star, a dashed zigzag, a small
//!   circle drawn eight times bigger, repeating stripes, and two rotated sprites, drawn with 1
//!   and 4 MSAA samples.
//! - The text scene: small text, big text with an outline and a soft shadow, a rotated line
//!   and a wrapped, centered paragraph in the baked Noto Sans, drawn with 1 and 4 samples.
//! - The runtime text scene (`runtime-text` feature): the same texts shaped at run time, with
//!   a ligature, an accent, runes from a fallback font and zoomed text.
//! - The layer-group scene: a half-resolution background group with half parallax, the
//!   playfield, and a zoomed foreground group.
//! - The blur and fog scene: a blurred half-resolution group with a square inside the view and
//!   one just off it, and playfield squares under flat fog, a height gradient and full
//!   desaturation, with a UI square on a fogged layer.
//! - The lit scene: white walls under dark ambient, lit by a point light, a spot, a shape
//!   light and a light ray, with an emissive square, an unlit square and a ray in the air.
//! - The bloom scene: a very bright glow in a blooming group, the same in a group that doesn't
//!   bloom, and a dim square below the threshold.
//! - The motion scene: a striped background bent by a shockwave ring and left alone by a
//!   neutral texture distortion in a back group, a front square over the ring, and a swaying
//!   blade.
//! - The motion blur scenes: a square moving 20 pixels a step and a still one over a still
//!   background, and a camera pan past a still square.
//! - The overdraw scene: three opaque squares overlapping so their pixels draw 1, 2 and 3
//!   layers, for the overdraw heatmap.
//! - The pen scene: a hand-drawn circle with an ink outline and an edge shade, and a tapered
//!   ink line, at a scene time that picks their boil frames.
//! - The letters scene: "CUT 42" in cut-paper letters with the poster stack behind.
//! - The packed scene: the packed-atlas fixture's three sprites (a gradient, a soft disc, a lit
//!   stone) drawn from a packed atlas in a given page format, or from a runtime atlas of the
//!   same art.
//! - The finish scene: a grey strip from black to 4 times white, a reddish square graded by a
//!   mix of a red-blue swap LUT and the identity, under exposure and a vignette, and a UI
//!   square.
//!
//! The scenes before the final pass (step 6) turn its tone mapping and dither off
//! ([`untoned`]), so each keeps testing its own feature.
//! - The six-way scene: spheres painted with six-way light maps, each in its own layer group
//!   with its own lights (from the right, behind, both sides, the front with an emissive
//!   mask), and a flat disc without maps.

pub mod gi;

use engine_render::atlas::AtlasBuilder;
use engine_render::batch::Stats;
use engine_render::color::Color;
use engine_render::gpu::{Gpu, Target};
use engine_render::image::Image;
use engine_render::renderer::Renderer;
use engine_render::scene::{MeshId, Pass, Rect, Scene, Sprite, TextId, TextureId, View, Visual};
use engine_render::shapes::{
    Cap, Dash, FillRule, Join, Paint, Part, Path, Shape, Spread, Stop, Stroke, Style,
};
use engine_render::text::{Align, Font, FontId, Outline, Shadow, TextSpec, layout};
use engine_render::transform::Transform;
use engine_render::wgpu;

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
    // The scenes recorded before layer groups keep the 8-bit path (DECISIONS.md, "Layer groups
    // and HDR"); their goldens are unchanged.
    renderer.set_hdr(gpu, false).unwrap();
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
    untoned(&mut scene);
    scene.teleport_view(View::new((48.0, 32.0), 1.0));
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
        pen: None,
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
        pen: None,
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
        pen: None,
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
        pen: None,
    };
    let dot = Shape {
        parts: vec![Part::fill(
            Path::circle(0.0, 0.0, 2.0),
            Paint::Solid(Color::WHITE),
        )],
        pen: None,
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
        pen: None,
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
    // Untoned: 8-bit runs the final pass for the default dither since the 3b-P gate.
    untoned(&mut scene);
    scene.teleport_view(View::new((64.0, 48.0), 1.0));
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

pub const TEXT_SIZE: (u32, u32) = (128, 96);
const TEXT_VIEWPORT: (f64, f64) = (128.0, 96.0);

const METRICS: &str = include_str!("../../../../assets/fonts/noto-sans.msdf.txt");
const PAGE: &[u8] = include_bytes!("../../../../assets/fonts/noto-sans-0.msdf.png");
const NOTO: FontId = FontId(0);

fn noto() -> Font {
    Font::parse(METRICS).unwrap()
}

/// The text scene's texts: id, spec, position and rotation.
fn texts() -> Vec<(TextId, TextSpec, (f64, f64), f64)> {
    let mut small = TextSpec::new(NOTO, "Hello, Agentic!", 14.0);
    small.color = srgb(240, 240, 240);
    let mut big = TextSpec::new(NOTO, "IV", 40.0);
    big.color = srgb(250, 220, 60);
    big.outline = Some(Outline {
        width: 2.0,
        color: srgb(220, 30, 30),
    });
    big.shadow = Some(Shadow {
        offset: (3.0, 3.0),
        blur: 1.0,
        color: Color::linear(0.0, 0.0, 0.0, 0.8),
    });
    let mut tilted = TextSpec::new(NOTO, "rotated line", 12.0);
    tilted.color = srgb(120, 200, 255);
    let mut wrapped = TextSpec::new(NOTO, "wrap me inside a box", 10.0);
    wrapped.max_width = Some(50.0);
    wrapped.align = Align::Center;
    vec![
        (TextId(1), small, (4.0, 4.0), 0.0),
        (TextId(2), big, (4.0, 30.0), 0.0),
        (TextId(3), tilted, (66.0, 84.0), -0.4),
        (TextId(4), wrapped, (74.0, 24.0), 0.0),
    ]
}

/// Registers the font and the scene's texts.
pub fn add_texts(gpu: &Gpu, renderer: &mut Renderer) {
    let page = Image::decode_png(PAGE).unwrap();
    renderer.add_font(gpu, NOTO, noto(), &[page]).unwrap();
    for (id, spec, _, _) in texts() {
        renderer.set_text(id, spec).unwrap();
    }
}

pub fn text_scene() -> Scene {
    let mut scene = Scene::default();
    // Untoned: 8-bit runs the final pass for the default dither since the 3b-P gate.
    untoned(&mut scene);
    scene.teleport_view(View::new((64.0, 48.0), 1.0));
    for (id, _, (x, y), rotation) in texts() {
        let visual = Visual::Text {
            text: id,
            tint: Color::WHITE,
        };
        scene.add(Pass::World, None, 0, visual, turned(x, y, rotation));
    }
    scene
}

/// Clears the target to the background and draws the text scene.
pub fn draw_text_scene(gpu: &Gpu, renderer: &mut Renderer, target: &Target) -> Stats {
    let frame = text_scene().frame(1.0, TEXT_VIEWPORT);
    renderer.render(gpu, &frame, TEXT_VIEWPORT, target, background())
}

/// What every rasterizer must agree on before a golden is recorded.
pub fn check_text_scene(stats: Stats, rgba: &[u8]) -> Result<(), String> {
    // 14 + 2 (and 2 shadows) + 11 + 16 drawn glyphs, all on the font's one page, in a row.
    let expected = Stats {
        draws: 1,
        mesh_draws: 0,
        instances: 45,
        skipped: 0,
    };
    if stats != expected {
        return Err(format!("stats {stats:?}, expected {expected:?}"));
    }
    let pixel = |x, y| pixel(rgba, TEXT_SIZE.0, x, y);
    if pixel(0, 95) != BACKGROUND {
        return Err(format!(
            "the corner is {:?}, not the background",
            pixel(0, 95)
        ));
    }
    // The middle of the big I's stem is the fill color.
    let (_, big, (x, y), _) = texts().remove(1);
    let i = layout(&noto(), &big).unwrap().glyphs[0];
    let cx = (x + (i.rect[0] + i.rect[2] / 2.0) as f64) as u32;
    let cy = (y + (i.rect[1] + i.rect[3] / 2.0) as f64) as u32;
    let p = pixel(cx, cy);
    if p[..3]
        .iter()
        .zip([250, 220, 60])
        .any(|(&a, b)| a.abs_diff(b) > 2)
    {
        return Err(format!(
            "the big I's middle ({cx}, {cy}) is {p:?}, not the fill"
        ));
    }
    let pixels = rgba.as_chunks::<4>().0;
    let count = |test: fn(&[u8; 4]) -> bool| pixels.iter().filter(|p| test(p)).count();
    let red = count(|p| p[0] > 180 && p[1] < 80 && p[2] < 80);
    if red < 30 {
        return Err(format!("only {red} outline pixels"));
    }
    let shadow = count(|p| p[0] < 20 && p[1] < 20 && p[2] < 25);
    if shadow < 30 {
        return Err(format!("only {shadow} shadow pixels"));
    }
    let blue = count(|p| p[2] > 200 && p[0] < 160);
    if blue < 30 {
        return Err(format!("only {blue} pixels of the rotated line"));
    }
    Ok(())
}

#[cfg(feature = "runtime-text")]
const NOTO_TTF: &[u8] = include_bytes!("../../../../assets/fonts/NotoSans-Regular.ttf");
#[cfg(feature = "runtime-text")]
const RUNIC_TTF: &[u8] = include_bytes!("../../../../assets/fonts/runic/NotoSansRunic-Regular.ttf");
#[cfg(feature = "runtime-text")]
pub const RUNTIME: FontId = FontId(1);

/// A runtime text node: id, spec, position, rotation and scale.
#[cfg(feature = "runtime-text")]
type RuntimeTextNode = (TextId, TextSpec, (f64, f64), f64, f64);

/// How many pixels pass a test, and how many there must be.
#[cfg(feature = "runtime-text")]
type PixelCount = (&'static str, fn(&[u8; 4]) -> bool, usize);

/// The runtime text scene: the text scene's texts in the runtime font (Noto Sans with the
/// runic fallback), plus a ligature and accent in the first line, runes in the rotated one,
/// and a small text drawn four times bigger.
#[cfg(feature = "runtime-text")]
fn runtime_texts() -> Vec<RuntimeTextNode> {
    let mut out: Vec<_> = texts()
        .into_iter()
        .map(|(id, mut spec, at, rotation)| {
            spec.font = RUNTIME;
            (id, spec, at, rotation, 1.0)
        })
        .collect();
    out[0].1.string = "Hello, fine caf\u{e9}!".into();
    out[2].1.string = "rotated \u{16A0}\u{16A2}\u{16A6} line".into();
    let mut zoomed = TextSpec::new(RUNTIME, "Zoom", 4.0);
    zoomed.color = srgb(160, 255, 160);
    out.push((TextId(5), zoomed, (4.0, 72.0), 0.0, 4.0));
    out
}

/// Registers the runtime fonts and the scene's texts.
#[cfg(feature = "runtime-text")]
pub fn add_runtime_texts(renderer: &mut Renderer) {
    renderer
        .add_runtime_font(RUNTIME, NOTO_TTF.to_vec())
        .unwrap();
    renderer
        .add_runtime_font(FontId(2), RUNIC_TTF.to_vec())
        .unwrap();
    for (id, spec, _, _, _) in runtime_texts() {
        renderer.set_text(id, spec).unwrap();
    }
}

#[cfg(feature = "runtime-text")]
pub fn runtime_text_scene() -> Scene {
    let mut scene = Scene::default();
    // Untoned: 8-bit runs the final pass for the default dither since the 3b-P gate.
    untoned(&mut scene);
    scene.teleport_view(View::new((64.0, 48.0), 1.0));
    for (id, _, (x, y), rotation, scale) in runtime_texts() {
        let visual = Visual::Text {
            text: id,
            tint: Color::WHITE,
        };
        let mut at = turned(x, y, rotation);
        at.scale = (scale, scale);
        scene.add(Pass::World, None, 0, visual, at);
    }
    scene
}

/// Clears the target to the background and draws the runtime text scene.
#[cfg(feature = "runtime-text")]
pub fn draw_runtime_text_scene(gpu: &Gpu, renderer: &mut Renderer, target: &Target) -> Stats {
    let frame = runtime_text_scene().frame(1.0, TEXT_VIEWPORT);
    renderer.render(gpu, &frame, TEXT_VIEWPORT, target, background())
}

/// What every rasterizer must agree on before a golden is recorded. Every glyph is on the
/// first runtime glyph page, so all texts are one draw.
#[cfg(feature = "runtime-text")]
pub fn check_runtime_text_scene(stats: Stats, rgba: &[u8]) -> Result<(), String> {
    if (stats.draws, stats.mesh_draws, stats.skipped) != (1, 0, 0) || stats.instances < 50 {
        return Err(format!("stats {stats:?}"));
    }
    let pixel = |x, y| pixel(rgba, TEXT_SIZE.0, x, y);
    if pixel(0, 95) != BACKGROUND {
        return Err(format!(
            "the corner is {:?}, not the background",
            pixel(0, 95)
        ));
    }
    let pixels = rgba.as_chunks::<4>().0;
    let count = |test: fn(&[u8; 4]) -> bool| pixels.iter().filter(|p| test(p)).count();
    let checks: [PixelCount; 5] = [
        ("fill", |p| p[0] > 240 && p[1] > 210 && p[2] < 80, 30),
        ("outline", |p| p[0] > 180 && p[1] < 80 && p[2] < 80, 30),
        ("shadow", |p| p[0] < 20 && p[1] < 20 && p[2] < 25, 30),
        ("rotated line", |p| p[2] > 200 && p[0] < 160, 30),
        (
            "zoomed text",
            |p| p[1] > 200 && (110..210).contains(&p[0]) && p[2] < 210,
            30,
        ),
    ];
    for (what, test, least) in checks {
        let n = count(test);
        if n < least {
            return Err(format!("only {n} {what} pixels"));
        }
    }
    Ok(())
}

/// A clock that moves on a fixed step every time it's read, so CPU timings are exact.
pub struct SteppingClock {
    now: std::cell::Cell<u64>,
    step: u64,
}

impl SteppingClock {
    pub fn new(step_ns: u64) -> Self {
        SteppingClock {
            now: std::cell::Cell::new(0),
            step: step_ns,
        }
    }
}

impl engine_platform::timing::Clock for SteppingClock {
    fn now_ns(&self) -> u64 {
        let now = self.now.get();
        self.now.set(now + self.step);
        now
    }
}

/// The overlay over the sprite scene: a quarter of a millisecond per clock read, no GPU
/// timing, so its text (and image) never change. It's the second frame: the overlay is built
/// before its own frame finishes, so it shows the frames before.
pub fn draw_overlay_scene(gpu: &Gpu, renderer: &mut Renderer, target: &Target) -> Stats {
    use engine_render::renderer::{Corner, Overlay};
    add_texts(gpu, renderer);
    renderer.set_clock(Box::new(SteppingClock::new(250_000)));
    renderer.set_gpu_timing(false);
    renderer
        .set_overlay(Some(Overlay {
            font: NOTO,
            size: 8.0,
            corner: Corner::TopLeft,
        }))
        .unwrap();
    draw_sprite_scene(gpu, renderer, target);
    draw_sprite_scene(gpu, renderer, target)
}

pub const OVERLAY_TEXT: &str = "cpu 1.00 ms\ndraws 4  instances 5\ntarget 96x64";

/// The overlay's white text sits in the top-left corner, over the sprite scene.
pub fn check_overlay_scene(rgba: &[u8]) -> Result<(), String> {
    let mut white = 0;
    for y in 0..30 {
        for x in 0..60 {
            let p = pixel(rgba, SIZE.0, x, y);
            if p[..3].iter().all(|&c| c > 220) {
                white += 1;
            }
        }
    }
    if white < 40 {
        return Err(format!("only {white} white overlay pixels in the corner"));
    }
    Ok(())
}

pub const SURFACE: (u32, u32) = (160, 90);
pub const BARS: [u8; 4] = [60, 0, 0, 255];

/// The sprite scene rendered at half resolution (48x32), presented into a 160x90 stand-in
/// surface of `format`: letterboxed (fit 96x64 into it: 135x90 at x 12), upscaled linearly.
pub fn present_scene(gpu: &Gpu, format: wgpu::TextureFormat) -> Target {
    use engine_platform::viewport::{Fit, fit};
    use engine_render::present::Presenter;
    use engine_render::scale::RenderScale;
    let fitted = fit(
        Fit::Fixed {
            width: 96.0,
            height: 64.0,
            max_scale: 4.0,
        },
        SURFACE.0,
        SURFACE.1,
    );
    let scale = RenderScale::new(0.5);
    let size = scale.target_size(fitted.render_size());
    let mut renderer = renderer(gpu, 1);
    let target = Target::new(gpu, size);
    draw_sprite_scene(gpu, &mut renderer, &target);
    let surface = Target::with_format(gpu, SURFACE, format);
    let [r, g, b, a] = BARS;
    let presenter = Presenter::new(gpu, format);
    presenter.present(
        gpu,
        &target,
        &surface,
        fitted.rect,
        Color::srgb8(r, g, b, a),
    );
    surface
}

/// The bars, the letterboxed image and its background.
pub fn check_presented(rgba: &[u8]) -> Result<(), String> {
    let pixel = |x, y| pixel(rgba, SURFACE.0, x, y);
    for (x, y) in [(0, 45), (11, 0), (148, 89), (159, 45)] {
        if pixel(x, y) != BARS {
            return Err(format!("({x}, {y}) is {:?}, not a bar", pixel(x, y)));
        }
    }
    // The scene's top-left is plain background, upscaled.
    let corner = pixel(14, 2);
    if corner != BACKGROUND {
        return Err(format!(
            "the image's corner is {corner:?}, not the background"
        ));
    }
    // The checker shrinks to mid grey at half resolution too, and stays grey upscaled.
    let grey = pixel(12 + 90, 17);
    if grey[..3].iter().any(|&c| !(170..=205).contains(&c)) {
        return Err(format!("the checker is {grey:?}"));
    }
    Ok(())
}

pub const GROUP_SIZE: (u32, u32) = (128, 72);
const GROUP_VIEWPORT: (f64, f64) = (128.0, 72.0);

/// The layer-group scene: a background group at half resolution and half parallax, the
/// playfield, a foreground group zoomed 1.2x with matching parallax, and a screen sprite.
pub fn draw_group_scene(gpu: &Gpu, renderer: &mut Renderer, target: &Target) -> Stats {
    use engine_render::groups::LayerGroup;
    let mut far = LayerGroup::new(-100..=-10);
    far.scale = 0.5;
    far.parallax = (0.5, 0.5);
    let mut near = LayerGroup::new(10..=20);
    near.parallax = (1.2, 1.2);
    near.zoom = 1.2;
    renderer.set_groups(vec![far, near]).unwrap();
    let mut scene = Scene::default();
    untoned(&mut scene);
    scene.teleport_view(View::new((64.0, 36.0), 1.0));
    let white = Color::WHITE;
    let world = Pass::World;
    scene.add(
        world,
        None,
        -50,
        sprite(GRADIENT, 16.0, 48.0, 0.0, white),
        Transform::at(20.0, 10.0),
    );
    scene.add(
        world,
        None,
        0,
        sprite(BLOB, 16.0, 32.0, 0.0, white),
        Transform::at(60.0, 30.0),
    );
    let green = Color::linear(0.5, 1.0, 0.5, 1.0);
    scene.add(
        world,
        None,
        15,
        sprite(GRADIENT, 16.0, 24.0, 0.0, green),
        Transform::at(100.0, 10.0),
    );
    scene.add(
        Pass::Screen,
        None,
        0,
        sprite(BLOB, 16.0, 12.0, 0.0, white),
        Transform::at(4.0, 56.0),
    );
    let frame = scene.frame(1.0, GROUP_VIEWPORT);
    renderer.render(gpu, &frame, GROUP_VIEWPORT, target, background())
}

/// Parallax and zoom put each group where its own view says, and the UI is on top.
pub fn check_group_scene(stats: Stats, rgba: &[u8]) -> Result<(), String> {
    if (stats.draws, stats.instances, stats.skipped) != (4, 4, 0) {
        return Err(format!("stats {stats:?}"));
    }
    let pixel = |x, y| pixel(rgba, GROUP_SIZE.0, x, y);
    let checks: [(&str, (u32, u32), bool); 5] = [
        ("the corner is background", (0, 0), true),
        // With half parallax the background sprite sits at (52, 28), not (20, 10).
        (
            "the background sprite moved with half parallax",
            (25, 15),
            true,
        ),
        ("the background sprite is drawn", (95, 70), false),
        // Zoomed 1.2x with 1.2 parallax the foreground sprite starts at (92, -4), not (100, 10).
        ("the foreground sprite moved with its zoom", (95, 5), false),
        ("the UI sprite is drawn", (9, 61), false),
    ];
    for (what, (x, y), is_background) in checks {
        if (pixel(x, y) == BACKGROUND) != is_background {
            return Err(format!("{what}: ({x}, {y}) is {:?}", pixel(x, y)));
        }
    }
    Ok(())
}

/// The HDR proof: two additive white glows (2.0 in linear light together) in a back group,
/// under a 50% black veil in a front group. Returns the middle pixel: white in HDR, where the
/// sum survives to the veil; mid grey in 8-bit, where the back group's target clamps it to 1.
pub const HDR_PROOF_SIZE: (u32, u32) = (64, 48);

pub fn draw_hdr_proof(gpu: &Gpu, renderer: &mut Renderer, target: &Target) {
    use engine_render::groups::LayerGroup;
    let white = TextureId(9);
    let mut atlas = AtlasBuilder::new(0);
    atlas.add(white, Image::new((4, 4), vec![255; 64]).unwrap());
    renderer.load_atlas(gpu, &atlas).unwrap();
    let veil = Shape {
        parts: vec![Part::fill(
            Path::rect(0.0, 0.0, 64.0, 48.0),
            Paint::Solid(Color::linear(0.0, 0.0, 0.0, 0.5)),
        )],
        pen: None,
    };
    renderer.add_shape(gpu, MeshId(40), veil).unwrap();
    renderer
        .set_groups(vec![LayerGroup::new(-10..=-1), LayerGroup::new(1..=10)])
        .unwrap();
    let mut scene = Scene::default();
    untoned(&mut scene);
    scene.teleport_view(View::new((32.0, 24.0), 1.0));
    // Alpha 0: premultiplied "over" adds the color.
    let glow = Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 0.0,
    };
    for _ in 0..2 {
        let visual = sprite(white, 4.0, 64.0, 0.0, glow);
        scene.add(Pass::World, None, -5, visual, Transform::IDENTITY);
    }
    let veil = Visual::Mesh {
        mesh: MeshId(40),
        tint: Color::WHITE,
    };
    scene.add(Pass::World, None, 5, veil, Transform::IDENTITY);
    let viewport = (64.0, 48.0);
    renderer.render(
        gpu,
        &scene.frame(1.0, viewport),
        viewport,
        target,
        Color::BLACK,
    );
}

/// The proof's middle pixel: 255 in HDR (2.0 under the 50% veil is 1.0); in 8-bit the 1.0
/// under the veil, about 0.5 linear (alpha stored as 128/255 in the 8-bit group target), which
/// is 187 or 188 in sRGB.
pub fn check_hdr_proof(hdr: bool, rgba: &[u8]) -> Result<(), String> {
    let [r, g, b, a] = pixel(rgba, HDR_PROOF_SIZE.0, 32, 24);
    let ok = r == g
        && g == b
        && a == 255
        && if hdr {
            r == 255
        } else {
            (187..=188).contains(&r)
        };
    if ok {
        Ok(())
    } else {
        Err(format!("hdr {hdr}: the middle is {:?}", [r, g, b, a]))
    }
}

pub const LOOK_SIZE: (u32, u32) = (128, 72);
const LOOK_VIEWPORT: (f64, f64) = (128.0, 72.0);
const WHITE: TextureId = TextureId(9);

/// A `width` × `height` sprite of the plain white texture, tinted.
fn white_sprite(width: f64, height: f64, tint: Color) -> Visual {
    Visual::Sprite(Sprite {
        texture: WHITE,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 4.0,
            height: 4.0,
        },
        size: (width, height),
        anchor: (0.0, 0.0),
        tint,
    })
}

/// The blur and fog scene. World units are viewport pixels (centered view at zoom 1).
/// - Layer -50, in a half-resolution group blurred 4 pixels: a white square at (16, 16) to
///   (40, 40), and one at (-12, 50) to (0, 62), just off the left edge.
/// - Layer 0, flat fog half of blue: a white square at (48, 8) to (64, 24).
/// - Layer 1, black fog from none at y 10 to full at y 60: a white bar at x 72 to 80.
/// - Layer 2, fully desaturated: a red square at (88, 8) to (104, 24).
/// - Screen pass, layer 0: a red square at (108, 50) to (124, 66), never fogged.
///
/// The goldens draw the blurred group at half scale; at full scale it gets MSAA too.
pub fn draw_look_scene(gpu: &Gpu, renderer: &mut Renderer, target: &Target, scale: f64) -> Stats {
    use engine_render::fog::{Fog, FogRange};
    use engine_render::groups::LayerGroup;
    if renderer.region(WHITE).is_none() {
        let mut atlas = AtlasBuilder::new(0);
        atlas.add(WHITE, Image::new((4, 4), vec![255; 64]).unwrap());
        renderer.load_atlas(gpu, &atlas).unwrap();
    }
    let mut far = LayerGroup::new(-100..=-10);
    far.scale = scale;
    far.blur = 4.0;
    renderer.set_groups(vec![far]).unwrap();
    let mut scene = Scene::default();
    untoned(&mut scene);
    scene.teleport_view(View::new((64.0, 36.0), 1.0));
    let blue = Fog::flat(Color::linear(0.0, 0.0, 1.0, 1.0), 0.5);
    let gradient = Fog {
        color: Color::BLACK,
        heights: (10.0, 60.0),
        amounts: (0.0, 1.0),
        desaturate: 0.0,
        densities: (0.0, 0.0),
        ..Fog::NONE
    };
    let grey = Fog {
        desaturate: 1.0,
        ..Fog::NONE
    };
    scene
        .teleport_fog(vec![
            FogRange::new(0..=0, blue),
            FogRange::new(1..=1, gradient),
            FogRange::new(2..=2, grey),
        ])
        .unwrap();
    let (white, red) = (Color::WHITE, Color::linear(1.0, 0.0, 0.0, 1.0));
    let world = Pass::World;
    scene.add(
        world,
        None,
        -50,
        white_sprite(24.0, 24.0, white),
        Transform::at(16.0, 16.0),
    );
    scene.add(
        world,
        None,
        -50,
        white_sprite(12.0, 12.0, white),
        Transform::at(-12.0, 50.0),
    );
    scene.add(
        world,
        None,
        0,
        white_sprite(16.0, 16.0, white),
        Transform::at(48.0, 8.0),
    );
    scene.add(
        world,
        None,
        1,
        white_sprite(8.0, 72.0, white),
        Transform::at(72.0, 0.0),
    );
    scene.add(
        world,
        None,
        2,
        white_sprite(16.0, 16.0, red),
        Transform::at(88.0, 8.0),
    );
    let ui = white_sprite(16.0, 16.0, red);
    scene.add(Pass::Screen, None, 0, ui, Transform::at(108.0, 50.0));
    let frame = scene.frame(1.0, LOOK_VIEWPORT);
    renderer.render(gpu, &frame, LOOK_VIEWPORT, target, background())
}

/// The blur softens the square's edge and brings in the off-screen square through the guard
/// band; each fog does what it says; the UI keeps its color.
pub fn check_look_scene(stats: Stats, rgba: &[u8]) -> Result<(), String> {
    if (stats.draws, stats.instances, stats.skipped) != (3, 6, 0) {
        return Err(format!("stats {stats:?}"));
    }
    let pixel = |x, y| pixel(rgba, LOOK_SIZE.0, x, y);
    let between = |x, y| {
        let [r, ..] = pixel(x, y);
        r > BACKGROUND[0] + 10 && r < 245
    };
    // Grey within a level: the HDR scene format keeps a bit less blue than red and green.
    let grey = |x, y, range: std::ops::RangeInclusive<u8>| {
        let [r, g, b, a] = pixel(x, y);
        r.abs_diff(g) <= 1 && g.abs_diff(b) <= 1 && a == 255 && range.contains(&r)
    };
    let checks: [(&str, (u32, u32), bool); 10] = [
        (
            "the blurred square's middle is white",
            (28, 28),
            pixel(28, 28)[0] >= 250,
        ),
        (
            // 2 pixels out, past what the half-resolution upscale softens.
            "the blur reaches past the square's edge",
            (14, 28),
            between(14, 28),
        ),
        (
            "well clear of the blur is background",
            (6, 28),
            pixel(6, 28) == BACKGROUND,
        ),
        ("the off-screen square blurs in", (0, 56), between(0, 56)),
        ("half of blue fog", (56, 16), {
            let [r, g, b, _] = pixel(56, 16);
            r == g && (186..=189).contains(&r) && b == 255
        }),
        ("no fog above the gradient", (76, 5), grey(76, 5, 255..=255)),
        (
            "half way down the gradient",
            (76, 35),
            grey(76, 35, 180..=192),
        ),
        ("full fog below the gradient", (76, 65), grey(76, 65, 0..=1)),
        // Red's Rec. 709 luma, 0.2126 linear, is about 128 in sRGB.
        ("desaturated red is grey", (96, 16), {
            let [r, g, b, _] = pixel(96, 16);
            r.abs_diff(g) <= 1 && g.abs_diff(b) <= 1 && (125..=131).contains(&r)
        }),
        (
            "the UI is never fogged",
            (116, 58),
            pixel(116, 58) == [255, 0, 0, 255],
        ),
    ];
    for (what, (x, y), ok) in checks {
        if !ok {
            return Err(format!("{what}: ({x}, {y}) is {:?}", pixel(x, y)));
        }
    }
    Ok(())
}

const FOGGED_PANEL: MeshId = MeshId(41);
const FOGGED_TEXT: TextId = TextId(20);

/// Registers a white panel mesh and white "IV" text for [`draw_fogged_kinds`].
pub fn add_fogged_kinds(gpu: &Gpu, renderer: &mut Renderer) {
    let panel = Shape {
        parts: vec![Part::fill(
            Path::rect(0.0, 0.0, 40.0, 30.0),
            Paint::Solid(Color::WHITE),
        )],
        pen: None,
    };
    renderer.add_shape(gpu, FOGGED_PANEL, panel).unwrap();
    let page = Image::decode_png(PAGE).unwrap();
    renderer.add_font(gpu, NOTO, noto(), &[page]).unwrap();
    let mut text = TextSpec::new(NOTO, "IV", 40.0);
    text.color = Color::WHITE;
    renderer.set_text(FOGGED_TEXT, text).unwrap();
}

/// The white panel at (4, 4) and the white text at (60, 10) on world layer 0, with or without
/// half of blue fog there.
pub fn draw_fogged_kinds(gpu: &Gpu, renderer: &mut Renderer, target: &Target, fogged: bool) {
    use engine_render::fog::{Fog, FogRange};
    let mut scene = Scene::default();
    untoned(&mut scene);
    scene.teleport_view(View::new((64.0, 36.0), 1.0));
    if fogged {
        let blue = Fog::flat(Color::linear(0.0, 0.0, 1.0, 1.0), 0.5);
        scene
            .teleport_fog(vec![FogRange::new(0..=0, blue)])
            .unwrap();
    }
    scene.add(
        Pass::World,
        None,
        0,
        mesh(FOGGED_PANEL),
        Transform::at(4.0, 4.0),
    );
    let text = Visual::Text {
        text: FOGGED_TEXT,
        tint: Color::WHITE,
    };
    scene.add(Pass::World, None, 0, text, Transform::at(60.0, 10.0));
    let frame = scene.frame(1.0, LOOK_VIEWPORT);
    renderer.render(gpu, &frame, LOOK_VIEWPORT, target, background());
}

/// Every pixel white without fog is half of blue with it: the panel's middle, and the text's
/// solid insides.
pub fn check_fogged_kinds(plain: &[u8], fogged: &[u8]) -> Result<(), String> {
    let half_blue =
        |[r, g, b, a]: [u8; 4]| r == g && (186..=189).contains(&r) && b == 255 && a == 255;
    let white = [255; 4];
    let middle = (24, 19);
    let (x, y) = middle;
    if pixel(plain, LOOK_SIZE.0, x, y) != white || !half_blue(pixel(fogged, LOOK_SIZE.0, x, y)) {
        return Err(format!(
            "the panel's middle is {:?} plain and {:?} fogged",
            pixel(plain, LOOK_SIZE.0, x, y),
            pixel(fogged, LOOK_SIZE.0, x, y)
        ));
    }
    let mut text = 0;
    for y in 0..LOOK_SIZE.1 {
        for x in 56..LOOK_SIZE.0 {
            if pixel(plain, LOOK_SIZE.0, x, y) == white {
                text += 1;
                let f = pixel(fogged, LOOK_SIZE.0, x, y);
                if !half_blue(f) {
                    return Err(format!("text at ({x}, {y}) is {f:?} fogged"));
                }
            }
        }
    }
    if text < 20 {
        return Err(format!("only {text} solid text pixels"));
    }
    Ok(())
}

/// The fogged kinds' white panel and text (`add_fogged_kinds`), children of one group node on
/// world layer 0, with `flash` set on the group (`DECISIONS.md`, "3c step 2, flash").
pub fn draw_flashed_kinds(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    flash: Option<engine_render::scene::Flash>,
) {
    let mut scene = Scene::default();
    untoned(&mut scene);
    scene.teleport_view(View::new((64.0, 36.0), 1.0));
    let group = scene.add(Pass::World, None, 0, Visual::Group, Transform::IDENTITY);
    scene.add(
        Pass::World,
        Some(group),
        0,
        mesh(FOGGED_PANEL),
        Transform::at(4.0, 4.0),
    );
    let text = Visual::Text {
        text: FOGGED_TEXT,
        tint: Color::WHITE,
    };
    scene.add(Pass::World, Some(group), 0, text, Transform::at(60.0, 10.0));
    scene.set_flash(group, flash).unwrap();
    let frame = scene.frame(1.0, LOOK_VIEWPORT);
    renderer.render(gpu, &frame, LOOK_VIEWPORT, target, background());
}

/// Every pixel white unflashed is pure red under a full red flash, and the background is the
/// same in both: the panel, and the text's solid insides.
pub fn check_flashed_kinds(plain: &[u8], flashed: &[u8]) -> Result<(), String> {
    let white = [255; 4];
    let red = [255, 0, 0, 255];
    let mut solid = 0;
    for y in 0..LOOK_SIZE.1 {
        for x in 0..LOOK_SIZE.0 {
            let (p, f) = (
                pixel(plain, LOOK_SIZE.0, x, y),
                pixel(flashed, LOOK_SIZE.0, x, y),
            );
            if p == white {
                solid += 1;
                if f != red {
                    return Err(format!("({x}, {y}) is white plain but {f:?} flashed"));
                }
            }
        }
    }
    let (x, y) = (LOOK_SIZE.0 - 1, LOOK_SIZE.1 - 1);
    let (a, b) = (
        pixel(plain, LOOK_SIZE.0, x, y),
        pixel(flashed, LOOK_SIZE.0, x, y),
    );
    if a != b {
        return Err(format!("the background changed: {a:?} to {b:?}"));
    }
    // Most of the panel's 40 by 30, and some text.
    if solid < 1100 {
        return Err(format!("only {solid} solid white pixels"));
    }
    Ok(())
}

/// A grey panel (linear 0.25) in the world pass at (4, 4) and another in the screen pass at
/// (70, 30), untoned, under `flash`, on a black clear (`DECISIONS.md`, "3c step 2, flash").
pub fn draw_screen_flash(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    flash: engine_render::scene::ScreenFlash,
) {
    let mut scene = Scene::default();
    untoned(&mut scene);
    scene.teleport_view(View::new((64.0, 36.0), 1.0));
    let grey = Visual::Mesh {
        mesh: FOGGED_PANEL,
        tint: Color::linear(0.25, 0.25, 0.25, 1.0),
    };
    scene.add(Pass::World, None, 0, grey, Transform::at(4.0, 4.0));
    scene.add(Pass::Screen, None, 0, grey, Transform::at(70.0, 30.0));
    scene.teleport_screen_flash(flash).unwrap();
    let frame = scene.frame(1.0, LOOK_VIEWPORT);
    renderer.render(gpu, &frame, LOOK_VIEWPORT, target, Color::BLACK);
}

/// Under a white screen flash of 0.25, the world panel's linear 0.25 becomes 0.5 (sRGB 188) and
/// the black clear 0.25 (sRGB 137), while the screen-pass panel stays 0.25 (sRGB 137): the flash
/// adds light to the world image only. Within one level, for rounding.
pub fn check_screen_flash(plain: &[u8], flashed: &[u8]) -> Result<(), String> {
    let near = |p: [u8; 4], v: u8| p[..3].iter().all(|&c| c.abs_diff(v) <= 1);
    let at = |rgba: &[u8], (x, y): (u32, u32)| pixel(rgba, LOOK_SIZE.0, x, y);
    let (world, screen, clear) = ((24, 19), (90, 45), (60, 66));
    let checks = [
        ("the world panel, plain", at(plain, world), 137),
        ("the world panel, flashed", at(flashed, world), 188),
        ("the screen panel, plain", at(plain, screen), 137),
        ("the screen panel, flashed", at(flashed, screen), 137),
        ("the clear, plain", at(plain, clear), 0),
        ("the clear, flashed", at(flashed, clear), 137),
    ];
    for (what, p, v) in checks {
        if !near(p, v) {
            return Err(format!("{what} is {p:?}, not about {v}"));
        }
    }
    Ok(())
}

pub const LIT_SIZE: (u32, u32) = (160, 90);
const LIT_VIEWPORT: (f64, f64) = (160.0, 90.0);
const AMBIENT: f32 = 0.1;
const POINT_AT: (f64, f64) = (20.0, 30.0);
const SPOT_AT: (f64, f64) = (120.0, 0.0);

fn point_light() -> engine_render::light::PointLight {
    engine_render::light::PointLight::new(Color::WHITE, 30.0, 6.0)
}

fn spot_light() -> engine_render::light::PointLight {
    use engine_render::light::{Cone, PointLight};
    PointLight {
        cone: Some(Cone {
            inner: 0.3,
            outer: 0.5,
        }),
        ..PointLight::new(Color::WHITE, 60.0, 20.0)
    }
}

/// The lit scene, in world units that are viewport pixels. Ambient 0.1 lights layers 0 to 2.
/// - Layer 0: a white wall at (0, 0) to (80, 90), with a point light at (20, 30), a shape
///   light (the white texture, tinted half grey) at (0, 74) to (16, 90), and a half-grey light
///   ray from (30, 55) along x, 40 long and 8 wide; a white wall at (80, 0) to (160, 60), with
///   a spot at (120, 0) pointing down (half-angles 0.3 and 0.5).
/// - Layer 1: an emissive white square at (60, 4) to (68, 12).
/// - Layer 2: a half-grey ray in the air from (84, 75) along x, 60 long and 10 wide.
/// - Layer 5 (unlit): a white square at (148, 62) to (158, 70).
pub fn draw_lit_scene(gpu: &Gpu, renderer: &mut Renderer, target: &Target) -> Stats {
    use engine_render::light::{Light, LightRange, Ray};
    if renderer.region(WHITE).is_none() {
        let mut atlas = AtlasBuilder::new(0);
        atlas.add(WHITE, Image::new((4, 4), vec![255; 64]).unwrap());
        renderer.load_atlas(gpu, &atlas).unwrap();
    }
    let mut scene = Scene::default();
    untoned(&mut scene);
    scene.teleport_view(View::new((80.0, 45.0), 1.0));
    let ambient = Color::linear(AMBIENT, AMBIENT, AMBIENT, 1.0);
    scene
        .teleport_lighting(vec![LightRange::new(0..=2, ambient)])
        .unwrap();
    let white = Color::WHITE;
    let grey = Color::linear(0.5, 0.5, 0.5, 1.0);
    let world = Pass::World;
    scene.add(
        world,
        None,
        0,
        white_sprite(80.0, 90.0, white),
        Transform::at(0.0, 0.0),
    );
    scene.add(
        world,
        None,
        0,
        white_sprite(80.0, 60.0, white),
        Transform::at(80.0, 0.0),
    );
    let point = Visual::Light(Light::Point(point_light()));
    scene.add(world, None, 0, point, Transform::at(POINT_AT.0, POINT_AT.1));
    let spot = Visual::Light(Light::Point(spot_light()));
    let down = Transform {
        translation: SPOT_AT,
        rotation: std::f64::consts::FRAC_PI_2,
        scale: (1.0, 1.0),
    };
    scene.add(world, None, 0, spot, down);
    let Visual::Sprite(cookie) = white_sprite(16.0, 16.0, grey) else {
        unreachable!()
    };
    scene.add(
        world,
        None,
        0,
        Visual::Light(Light::Sprite(cookie)),
        Transform::at(0.0, 74.0),
    );
    let light_ray = Ray::new(40.0, 8.0, grey);
    scene.add(
        world,
        None,
        0,
        Visual::Light(Light::Ray(light_ray)),
        Transform::at(30.0, 55.0),
    );
    let emissive = scene.add(
        world,
        None,
        1,
        white_sprite(8.0, 8.0, white),
        Transform::at(60.0, 4.0),
    );
    scene.set_lit(emissive, 0.0);
    let air = Ray::new(60.0, 10.0, grey);
    scene.add(world, None, 2, Visual::Ray(air), Transform::at(84.0, 75.0));
    scene.add(
        world,
        None,
        5,
        white_sprite(10.0, 8.0, white),
        Transform::at(148.0, 62.0),
    );
    let frame = scene.frame(1.0, LIT_VIEWPORT);
    renderer.render(gpu, &frame, LIT_VIEWPORT, target, background())
}

/// The sRGB level of a lit white wall under `light` (linear, added to the ambient).
fn wall(light: f64) -> u8 {
    let v = AMBIENT + light as f32;
    Color::linear(v, v, v, 1.0).to_srgb8()[0]
}

/// The light query's scene (track O step 2): the lit scene's wall under its ambient, lit by a
/// point light and a spot under a rig scaled 0.25 and turned a quarter (so world units and the
/// node's turn both show), and the probe of the frame drawn. Returns the probe with the stats.
// Used by `tests/light_probe_gpu.rs` and `tests/browser_look.rs` only.
#[allow(dead_code)]
pub fn draw_probe_scene(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
) -> (Stats, engine_render::probe::LightProbe) {
    use engine_render::light::{Cone, Light, LightRange, PointLight};
    use engine_render::probe::LightProbe;
    if renderer.region(WHITE).is_none() {
        let mut atlas = AtlasBuilder::new(0);
        atlas.add(WHITE, Image::new((4, 4), vec![255; 64]).unwrap());
        renderer.load_atlas(gpu, &atlas).unwrap();
    }
    let mut scene = Scene::default();
    untoned(&mut scene);
    scene.teleport_view(View::new((80.0, 45.0), 1.0));
    let ambient = Color::linear(AMBIENT, AMBIENT, AMBIENT, 1.0);
    scene
        .teleport_lighting(vec![LightRange::new(0..=0, ambient)])
        .unwrap();
    let world = Pass::World;
    scene.add(
        world,
        None,
        0,
        white_sprite(160.0, 90.0, Color::WHITE),
        Transform::at(0.0, 0.0),
    );
    let rig = scene.add(
        world,
        None,
        0,
        Visual::Group,
        Transform {
            translation: (40.0, 20.0),
            rotation: std::f64::consts::FRAC_PI_2,
            scale: (0.25, 0.25),
        },
    );
    // At (40, 45): 100 along the rig's x axis, which points down.
    let point = PointLight::new(Color::linear(0.8, 0.8, 0.8, 1.0), 40.0, 8.0);
    scene.add(
        world,
        Some(rig),
        0,
        Visual::Light(Light::Point(point)),
        Transform::at(100.0, 0.0),
    );
    // At (40, 20) turned back to point right along the world's x axis: (120, 20) is ahead.
    let spot = PointLight {
        cone: Some(Cone {
            inner: 0.3,
            outer: 0.6,
        }),
        ..PointLight::new(Color::linear(0.9, 0.9, 0.9, 1.0), 90.0, 25.0)
    };
    let back = Transform {
        translation: (0.0, 0.0),
        rotation: -std::f64::consts::FRAC_PI_2,
        scale: (1.0, 1.0),
    };
    scene.add(world, Some(rig), 0, Visual::Light(Light::Point(spot)), back);
    let frame = scene.frame(1.0, LIT_VIEWPORT);
    let probe = LightProbe::new(&frame, &[]);
    let stats = renderer.render(gpu, &frame, LIT_VIEWPORT, target, background());
    (stats, probe)
}

/// Each test pixel of the light query's scene drawn as the probe says, within 3 levels (the lit
/// scene's bound), and the probe lit where the lights reach and dark where none does.
#[allow(dead_code)]
pub fn check_probe_scene(
    probe: &engine_render::probe::LightProbe,
    rgba: &[u8],
) -> Result<(), String> {
    use engine_render::probe::LightArea;
    let read = |x: u32, y: u32| {
        let at = LightArea::Point((x as f64 + 0.5, y as f64 + 0.5));
        probe.at(0, at).color[0] as f64
    };
    let mut failures = Vec::new();
    for (x, y) in [
        (40, 45),
        (52, 45),
        (40, 62),
        (25, 70),
        (70, 20),
        (100, 22),
        (130, 30),
        (90, 50),
        (150, 80),
    ] {
        let [r, g, b, a] = pixel(rgba, LIT_SIZE.0, x, y);
        let want = wall(read(x, y));
        if r.abs_diff(want) > 3 || r.abs_diff(g) > 1 || g.abs_diff(b) > 1 || a != 255 {
            failures.push(format!(
                "({x}, {y}): drawn {:?}, the probe says {want}",
                [r, g, b, a]
            ));
        }
    }
    if read(52, 45) <= 0.0 || read(100, 22) <= 0.0 {
        failures.push("the probe reads no light where the lights reach".into());
    }
    if read(150, 80) != 0.0 {
        failures.push("the probe reads light where none reaches".into());
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; "))
    }
}

/// The light response's scene (track O step 5): a grey wall under the lit scene's ambient, its
/// left half warming where lit (`RESPONSE`), its right half plain, and one point light on the
/// seam.
#[allow(dead_code)]
pub const RESPONSE_LIGHT_AT: (f64, f64) = (80.0, 45.0);
#[allow(dead_code)]
const RESPONSE_GREY: f32 = 0.5;

#[allow(dead_code)]
pub fn response_light() -> engine_render::light::PointLight {
    engine_render::light::PointLight::new(Color::linear(0.7, 0.7, 0.7, 1.0), 70.0, 12.0)
}

#[allow(dead_code)]
pub fn response() -> engine_render::light::LightResponse {
    engine_render::light::LightResponse {
        color: Color::linear(1.0, 0.5, 0.1, 1.0),
        strength: 2.0,
    }
}

// Used by `tests/light_response_gpu.rs` and `tests/browser_look.rs` only.
#[allow(dead_code)]
pub fn draw_response_scene(gpu: &Gpu, renderer: &mut Renderer, target: &Target) -> Stats {
    use engine_render::light::LightRange;
    if renderer.region(WHITE).is_none() {
        let mut atlas = AtlasBuilder::new(0);
        atlas.add(WHITE, Image::new((4, 4), vec![255; 64]).unwrap());
        renderer.load_atlas(gpu, &atlas).unwrap();
    }
    let mut scene = Scene::default();
    untoned(&mut scene);
    scene.teleport_view(View::new((80.0, 45.0), 1.0));
    let ambient = Color::linear(AMBIENT, AMBIENT, AMBIENT, 1.0);
    scene
        .teleport_lighting(vec![LightRange::new(0..=0, ambient)])
        .unwrap();
    let g = RESPONSE_GREY;
    let grey = Color::linear(g, g, g, 1.0);
    let warm = scene.add(
        Pass::World,
        None,
        0,
        white_sprite(80.0, 90.0, grey),
        Transform::at(0.0, 0.0),
    );
    scene.set_light_response(warm, Some(response())).unwrap();
    scene.add(
        Pass::World,
        None,
        0,
        white_sprite(80.0, 90.0, grey),
        Transform::at(80.0, 0.0),
    );
    let light = Visual::Light(engine_render::light::Light::Point(response_light()));
    scene.add(
        Pass::World,
        None,
        0,
        light,
        Transform::at(RESPONSE_LIGHT_AT.0, RESPONSE_LIGHT_AT.1),
    );
    let frame = scene.frame(1.0, LIT_VIEWPORT);
    renderer.render(gpu, &frame, LIT_VIEWPORT, target, background())
}

/// Each test pixel drawn as the CPU reference (`light::respond`) gives within 3 levels a
/// channel: the grey shifted by the response (left) or not (right), times the ambient and the
/// light; and the lit left warmer than the lit right, the unlit corner the same on both sides.
#[allow(dead_code)]
pub fn check_response_scene(rgba: &[u8]) -> Result<(), String> {
    use engine_render::light::{point_light_sample, respond};
    let light_at = |x: u32, y: u32| {
        let p = (x as f64 + 0.5, y as f64 + 0.5);
        point_light_sample(&response_light(), RESPONSE_LIGHT_AT, 0.0, p).color
    };
    let want = |x: u32, y: u32| {
        let light = light_at(x, y);
        let g = RESPONSE_GREY;
        let art = if x < 80 {
            respond([g; 3], light, &response())
        } else {
            [g; 3]
        };
        let c = [0, 1, 2].map(|i| art[i] * (AMBIENT + light[i]));
        Color::linear(c[0], c[1], c[2], 1.0).to_srgb8()
    };
    let mut failures = Vec::new();
    for (x, y) in [
        (70, 45),
        (60, 45),
        (50, 55),
        (30, 30),
        (90, 45),
        (100, 45),
        (2, 2),
        (157, 2),
    ] {
        let got = pixel(rgba, LIT_SIZE.0, x, y);
        let w = want(x, y);
        if (0..3).any(|i| got[i].abs_diff(w[i]) > 3) || got[3] != 255 {
            failures.push(format!("({x}, {y}): drawn {got:?}, the reference {w:?}"));
        }
    }
    let (left, right) = (
        pixel(rgba, LIT_SIZE.0, 70, 45),
        pixel(rgba, LIT_SIZE.0, 90, 45),
    );
    if !(left[0] > left[2] + 20 && right[0].abs_diff(right[2]) <= 1) {
        failures.push(format!("lit: warm {left:?}, plain {right:?}"));
    }
    let (a, b) = (
        pixel(rgba, LIT_SIZE.0, 2, 2),
        pixel(rgba, LIT_SIZE.0, 157, 2),
    );
    if a != b {
        failures.push(format!("unlit corners differ: {a:?} and {b:?}"));
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; "))
    }
}

/// Each light where it should be, at the brightness its formula gives within 3 levels (HDR
/// stores a little less precision, and 8-bit light buffers store light / 2).
pub fn check_lit_scene(stats: Stats, rgba: &[u8]) -> Result<(), String> {
    use engine_render::light::{cone_factor, falloff};
    // Draws: the walls and emissive square, the air ray, the unlit square; then the light
    // buffer's point lights, shape light and light ray. Instances: 5 sprites, 2 lights, 2 rays.
    if (stats.draws, stats.instances, stats.skipped) != (6, 9, 0) {
        return Err(format!("stats {stats:?}"));
    }
    let pixel = |x: u32, y: u32| pixel(rgba, LIT_SIZE.0, x, y);
    let distance = |(x, y): (u32, u32), (lx, ly): (f64, f64)| {
        let (dx, dy) = (x as f64 + 0.5 - lx, y as f64 + 0.5 - ly);
        ((dx * dx + dy * dy).sqrt(), engine_core::math::atan2(dy, dx))
    };
    let point = |at| falloff(distance(at, POINT_AT).0, 30.0, 6.0);
    let spot = |at| {
        let (d, angle) = distance(at, SPOT_AT);
        // The spot points down: angle pi/2 is straight ahead.
        let off = (angle - std::f64::consts::FRAC_PI_2).abs();
        falloff(d, 60.0, 20.0) * cone_factor(spot_light().cone, off)
    };
    let near = |(x, y): (u32, u32), level: u8| {
        let [r, g, b, a] = pixel(x, y);
        r.abs_diff(level) <= 3 && r.abs_diff(g) <= 1 && g.abs_diff(b) <= 1 && a == 255
    };
    let checks: Vec<(&str, (u32, u32), bool)> = vec![
        (
            "the point light's middle is white",
            (20, 30),
            pixel(20, 30) == [255; 4],
        ),
        (
            "the point light falls off",
            (32, 30),
            near((32, 30), wall(point((32, 30)))),
        ),
        (
            "further out",
            (20, 50),
            near((20, 50), wall(point((20, 50)))),
        ),
        ("the ambient alone", (70, 70), near((70, 70), wall(0.0))),
        (
            "the spot lights ahead",
            (120, 30),
            near((120, 30), wall(spot((120, 30)))),
        ),
        (
            "the spot's edge",
            (132, 30),
            near((132, 30), wall(spot((132, 30)))),
        ),
        (
            "outside the spot's cone",
            (155, 30),
            near((155, 30), wall(0.0)),
        ),
        ("the shape light", (8, 82), near((8, 82), wall(0.5))),
        (
            "the light ray lights the wall",
            (36, 55),
            pixel(36, 55)[0] > wall(0.0) + 20,
        ),
        ("beside the light ray", (36, 64), near((36, 64), wall(0.0))),
        (
            "the emissive square ignores the dark",
            (64, 8),
            pixel(64, 8) == [255; 4],
        ),
        (
            "the unlit layer is as painted",
            (153, 66),
            pixel(153, 66) == [255; 4],
        ),
        (
            "the ray shows in the air",
            (90, 75),
            pixel(90, 75)[0] > BACKGROUND[0] + 60,
        ),
        (
            "beside the ray is background",
            (90, 85),
            pixel(90, 85) == BACKGROUND,
        ),
    ];
    for (what, (x, y), ok) in checks {
        if !ok {
            return Err(format!("{what}: ({x}, {y}) is {:?}", pixel(x, y)));
        }
    }
    Ok(())
}

pub const SIX_SIZE: (u32, u32) = (256, 48);
const SIX_VIEWPORT: (f64, f64) = (256.0, 48.0);
const SIX_AMBIENT: f32 = 0.05;
const SPHERE: TextureId = TextureId(30);
const GLOWING: TextureId = TextureId(31);
const DISC: TextureId = TextureId(32);

/// A 32-texel sphere's normal at texel (x, y): x right, y up, z toward the viewer; none
/// outside its disc.
fn sphere_normal(x: u32, y: u32) -> Option<[f64; 3]> {
    let nx = (x as f64 + 0.5 - 16.0) / 16.0;
    let ny = -(y as f64 + 0.5 - 16.0) / 16.0;
    let r = nx * nx + ny * ny;
    (r < 1.0).then(|| [nx, ny, (1.0 - r).sqrt()])
}

/// A white disc, opaque inside.
fn disc() -> Image {
    let mut rgba = Vec::new();
    for y in 0..32 {
        for x in 0..32 {
            let a = if sphere_normal(x, y).is_some() {
                255
            } else {
                0
            };
            rgba.extend([255, 255, 255, a]);
        }
    }
    Image::new((32, 32), rgba).unwrap()
}

/// The test sphere's alpha disc, its six-way maps with no emissive mask, and its normal map.
pub fn sphere_disc() -> Image {
    disc()
}

pub fn sphere_light_maps() -> [Image; 2] {
    sphere_maps(false)
}

pub fn sphere_normal_map() -> Image {
    let encode = |v: f64| ((v * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut map = Vec::new();
    for y in 0..32 {
        for x in 0..32 {
            let n = sphere_normal(x, y).unwrap_or([0.0, 0.0, 1.0]);
            map.extend([encode(n[0]), encode(n[1]), encode(n[2]), 255]);
        }
    }
    Image::new((32, 32), map).unwrap()
}

/// The sphere's six maps from its normals, with an emissive mask over the middle 8×8 texels
/// when `glowing`.
fn sphere_maps(glowing: bool) -> [Image; 2] {
    use engine_render::atlas::LightMaps;
    let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut six: [Vec<u8>; 6] = Default::default();
    let mut mask = Vec::new();
    for y in 0..32 {
        for x in 0..32 {
            let n = sphere_normal(x, y).unwrap_or([0.0, 0.0, 1.0]);
            // Right, top, back, left, bottom, front.
            let values = [n[0], n[1], -n[2], -n[0], -n[1], n[2]];
            for (map, v) in six.iter_mut().zip(values) {
                map.extend([byte(v), 0, 0, 255]);
            }
            let inside = (12..20).contains(&x) && (12..20).contains(&y);
            mask.extend([if glowing && inside { 255 } else { 0 }, 0, 0, 255]);
        }
    }
    let images = six.map(|m| Image::new((32, 32), m).unwrap());
    let mask = Image::new((32, 32), mask).unwrap();
    let refs = [
        &images[0], &images[1], &images[2], &images[3], &images[4], &images[5],
    ];
    LightMaps::pack(refs, Some(&mask)).unwrap()
}

/// A sphere's top-left, its layer and art, and its lights: (x, y, height, brightness).
type SixWaySphere = ((f64, f64), i32, TextureId, Vec<(f64, f64, f64, f32)>);

/// Where each sphere sits, its layer, and its lights.
fn six_way_setup() -> Vec<SixWaySphere> {
    vec![
        // Lit from the right.
        ((8.0, 8.0), 0, SPHERE, vec![(50.0, 24.0, 0.0, 1.0)]),
        // From behind and to the right: a rim.
        ((56.0, 8.0), 1, SPHERE, vec![(92.0, 24.0, -20.0, 1.0)]),
        // From both sides.
        (
            (104.0, 8.0),
            2,
            SPHERE,
            vec![(96.0, 24.0, 0.0, 1.0), (144.0, 24.0, 0.0, 1.0)],
        ),
        // Dimly from the front, glowing in the middle.
        ((152.0, 8.0), 3, GLOWING, vec![(168.0, 24.0, 40.0, 0.3)]),
        // A disc without maps, lit from the right: flat.
        ((200.0, 8.0), 4, DISC, vec![(246.0, 24.0, 0.0, 1.0)]),
    ]
}

fn six_way_lamp() -> engine_render::light::PointLight {
    engine_render::light::PointLight::new(Color::WHITE, 30.0, 12.0)
}

/// One sphere under one lamp to its right and 0.05 ambient, as six-way art or as normal art with a
/// tall height map.
pub fn draw_normal_or_six_way_sphere(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    normal: bool,
) {
    draw_sphere_with_gloss(gpu, renderer, target, normal, None);
}

/// [`draw_normal_or_six_way_sphere`] with the sphere's gloss (`docs/spec/glints.md`).
pub fn draw_sphere_with_gloss(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    normal: bool,
    gloss: Option<engine_render::light::Gloss>,
) {
    draw_sphere_turned(gpu, renderer, target, normal, gloss, None);
}

/// [`draw_sphere_with_gloss`], seen from `turned`: a view centred on the sphere turned by its angle
/// (3b-C step 5); the lamp to the sphere's right in the world then shows wherever the turn puts it.
pub fn draw_sphere_turned(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    normal: bool,
    gloss: Option<engine_render::light::Gloss>,
    turned: Option<f64>,
) {
    use engine_render::light::{Light, LightRange};
    let mut atlas = AtlasBuilder::new(0);
    if normal {
        let mut map = Vec::new();
        let encode = |v: f64| ((v * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
        for y in 0..32 {
            for x in 0..32 {
                let n = sphere_normal(x, y).unwrap_or([0.0, 0.0, 1.0]);
                map.extend([encode(n[0]), encode(n[1]), encode(n[2]), 255]);
            }
        }
        let map = Image::new((32, 32), map).unwrap();
        let height = Image::new((32, 32), [255, 0, 0, 255].repeat(32 * 32)).unwrap();
        atlas.add_normal(SPHERE, disc(), map, Some(height)).unwrap();
    } else {
        atlas.add_lit(SPHERE, disc(), sphere_maps(false));
    }
    renderer.load_atlas(gpu, &atlas).unwrap();
    renderer
        .set_groups(vec![engine_render::groups::LayerGroup::new(0..=0)])
        .unwrap();
    let mut scene = Scene::default();
    untoned(&mut scene);
    scene.teleport_view(match turned {
        None => View::new((128.0, 24.0), 1.0),
        Some(rotation) => View {
            rotation,
            ..View::new((24.0, 24.0), 1.0)
        },
    });
    let ambient = Color::linear(SIX_AMBIENT, SIX_AMBIENT, SIX_AMBIENT, 1.0);
    scene
        .teleport_lighting(vec![LightRange::new(0..=0, ambient)])
        .unwrap();
    let art = sprite(SPHERE, 32.0, 32.0, 0.0, Color::WHITE);
    let sphere = scene.add(Pass::World, None, 0, art, Transform::at(8.0, 8.0));
    scene.set_gloss(sphere, gloss).unwrap();
    let lamp = Visual::Light(Light::Point(six_way_lamp()));
    scene.add(Pass::World, None, 0, lamp, Transform::at(50.0, 24.0));
    let frame = scene.frame(1.0, SIX_VIEWPORT);
    renderer.render(gpu, &frame, SIX_VIEWPORT, target, background());
}

/// The six-way scene: each sphere (and the flat disc) in its own layer group with its own
/// lights, under 0.05 ambient.
pub fn draw_six_way_scene(gpu: &Gpu, renderer: &mut Renderer, target: &Target) -> Stats {
    use engine_render::groups::LayerGroup;
    use engine_render::light::{Light, LightRange, PointLight};
    if renderer.region(SPHERE).is_none() {
        let mut atlas = AtlasBuilder::new(0);
        atlas.add_lit(SPHERE, disc(), sphere_maps(false));
        atlas.add_lit(GLOWING, disc(), sphere_maps(true));
        atlas.add(DISC, disc());
        renderer.load_atlas(gpu, &atlas).unwrap();
    }
    let groups = (0..5).map(|layer| LayerGroup::new(layer..=layer)).collect();
    renderer.set_groups(groups).unwrap();
    let mut scene = Scene::default();
    untoned(&mut scene);
    scene.teleport_view(View::new((128.0, 24.0), 1.0));
    let ambient = Color::linear(SIX_AMBIENT, SIX_AMBIENT, SIX_AMBIENT, 1.0);
    scene
        .teleport_lighting(vec![LightRange::new(0..=4, ambient)])
        .unwrap();
    for ((x, y), layer, texture, lights) in six_way_setup() {
        let art = sprite(texture, 32.0, 32.0, 0.0, Color::WHITE);
        scene.add(Pass::World, None, layer, art, Transform::at(x, y));
        for (lx, ly, height, v) in lights {
            let light = PointLight {
                height,
                color: Color::linear(v, v, v, 1.0),
                ..six_way_lamp()
            };
            let visual = Visual::Light(Light::Point(light));
            scene.add(Pass::World, None, layer, visual, Transform::at(lx, ly));
        }
    }
    let frame = scene.frame(1.0, SIX_VIEWPORT);
    renderer.render(gpu, &frame, SIX_VIEWPORT, target, background())
}

/// The sRGB level the CPU reference ([`engine_render::light::six_way_light`]) gives a white
/// texel at `pixel` of the sphere at index `which`.
fn six_way_expected(which: usize, (px, py): (u32, u32)) -> u8 {
    use engine_render::light::{
        LightSample, PointLight, point_light_sample, six_way_light, texel_lit,
    };
    let setup = six_way_setup();
    let ((x0, y0), _, texture, lights) = &setup[which];
    let (tx, ty) = (px - *x0 as u32, py - *y0 as u32);
    let maps = if *texture == DISC {
        ([0.0; 4], [0.0; 4])
    } else {
        let [a, b] = sphere_maps(*texture == GLOWING);
        let at = ((ty * 32 + tx) * 4) as usize;
        let texel = |m: &Image| {
            let t = &m.rgba()[at..at + 4];
            [t[0], t[1], t[2], t[3]].map(|v| v as f32 / 255.0)
        };
        (texel(&a), texel(&b))
    };
    let center = (px as f64 + 0.5, py as f64 + 0.5);
    let mut sample = LightSample::default();
    for &(lx, ly, height, v) in lights {
        let light = PointLight {
            height,
            color: Color::linear(v, v, v, 1.0),
            ..six_way_lamp()
        };
        sample = sample.add(&point_light_sample(&light, (lx, ly), 0.0, center));
    }
    let light = six_way_light([SIX_AMBIENT; 3], &sample, maps.0, maps.1);
    let lit = texel_lit(1.0, maps.0, maps.1);
    let v = 1.0 + (light[0] - 1.0) * lit;
    Color::linear(v, v, v, 1.0).to_srgb8()[0]
}

/// The spheres light by their maps as the CPU reference says, within 4 levels.
pub fn check_six_way_scene(stats: Stats, rgba: &[u8]) -> Result<(), String> {
    // One sprite and its lights' draw per group: 5 sprites, 6 lights.
    if (stats.draws, stats.instances, stats.skipped) != (10, 11, 0) {
        return Err(format!("stats {stats:?}"));
    }
    let pixel = |x: u32, y: u32| pixel(rgba, SIX_SIZE.0, x, y);
    let checks: [(&str, usize, (u32, u32)); 12] = [
        ("lit on the right", 0, (37, 24)),
        ("dark on the left", 0, (11, 24)),
        ("lit up the right side", 0, (34, 16)),
        ("a rim on the right", 1, (85, 24)),
        ("no light on the face", 1, (72, 24)),
        ("lit on the left", 2, (107, 24)),
        ("lit on the right too", 2, (133, 24)),
        ("dark on the face, side-on", 2, (120, 24)),
        ("glowing in the middle", 3, (168, 24)),
        ("dimly lit outside the glow", 3, (168, 14)),
        ("flat art lit by distance alone, near", 4, (229, 24)),
        ("flat art lit by distance alone, far", 4, (203, 24)),
    ];
    for (what, which, (x, y)) in checks {
        let expected = six_way_expected(which, (x, y));
        let [r, g, b, a] = pixel(x, y);
        let ok = r.abs_diff(expected) <= 4 && r.abs_diff(g) <= 1 && g.abs_diff(b) <= 1 && a == 255;
        if !ok {
            return Err(format!(
                "{what}: ({x}, {y}) is {:?}, expected about {expected}",
                [r, g, b, a]
            ));
        }
    }
    let level = |x, y| pixel(x, y)[0];
    let contrasts = [
        ("the right side over the left", level(37, 24), level(11, 24)),
        ("the rim over the face", level(85, 24), level(72, 24)),
        (
            "both sides over the face",
            level(107, 24).min(level(133, 24)),
            level(120, 24),
        ),
        ("the glow over its surround", level(168, 24), level(168, 14)),
    ];
    for (what, bright, dark) in contrasts {
        if bright < dark.saturating_add(40) {
            return Err(format!("{what}: {bright} against {dark}"));
        }
    }
    Ok(())
}

pub const BLOOM_SIZE: (u32, u32) = (128, 72);
const BLOOM_VIEWPORT: (f64, f64) = (128.0, 72.0);

/// The bloom scene, in viewport pixels: groups -10 to -1 (blooming) and 1 to 10 (bloom 0).
/// - Layer -5: a glow 8 times white at (20, 20) to (24, 24), and a square 0.4 of white at
///   (60, 50) to (64, 54), below the threshold of 1.
/// - Layer 5: the same glow at (100, 20) to (104, 24), in the group that doesn't bloom.
///
/// Bloom: strength 0.5 from threshold 1 with a half-soft knee, over 3 mips, when `on`.
pub fn draw_bloom_scene(gpu: &Gpu, renderer: &mut Renderer, target: &Target, on: bool) {
    use engine_render::bloom::Bloom;
    use engine_render::groups::LayerGroup;
    if renderer.region(WHITE).is_none() {
        let mut atlas = AtlasBuilder::new(0);
        atlas.add(WHITE, Image::new((4, 4), vec![255; 64]).unwrap());
        renderer.load_atlas(gpu, &atlas).unwrap();
    }
    let dull = LayerGroup {
        bloom: 0.0,
        ..LayerGroup::new(1..=10)
    };
    renderer
        .set_groups(vec![LayerGroup::new(-10..=-1), dull])
        .unwrap();
    let mut scene = Scene::default();
    untoned(&mut scene);
    scene.teleport_view(View::new((64.0, 36.0), 1.0));
    if on {
        let bloom = Bloom {
            mips: 3,
            ..Bloom::new(0.5, 1.0)
        };
        scene.teleport_bloom(bloom).unwrap();
    }
    let glow = Color::linear(8.0, 8.0, 8.0, 1.0);
    let dim = Color::linear(0.4, 0.4, 0.4, 1.0);
    let world = Pass::World;
    scene.add(
        world,
        None,
        -5,
        white_sprite(4.0, 4.0, glow),
        Transform::at(20.0, 20.0),
    );
    scene.add(
        world,
        None,
        -5,
        white_sprite(4.0, 4.0, dim),
        Transform::at(60.0, 50.0),
    );
    scene.add(
        world,
        None,
        5,
        white_sprite(4.0, 4.0, glow),
        Transform::at(100.0, 20.0),
    );
    let frame = scene.frame(1.0, BLOOM_VIEWPORT);
    renderer.render(gpu, &frame, BLOOM_VIEWPORT, target, background());
}

/// The blooming glow has a halo that fades; the glow that doesn't bloom, the dim square and
/// the far corner have none.
pub fn check_bloom_scene(rgba: &[u8]) -> Result<(), String> {
    let pixel = |x: u32, y: u32| pixel(rgba, BLOOM_SIZE.0, x, y);
    let level = |x, y| pixel(x, y)[0];
    let checks: [(&str, (u32, u32), bool); 6] = [
        (
            "a halo beside the glow",
            (26, 22),
            level(26, 22) > BACKGROUND[0] + 8,
        ),
        (
            "fading further out",
            (30, 22),
            level(30, 22) < level(26, 22),
        ),
        (
            "the glow itself is white",
            (22, 22),
            pixel(22, 22) == [255; 4],
        ),
        (
            "no halo where the group doesn't bloom",
            (106, 22),
            pixel(106, 22) == BACKGROUND,
        ),
        (
            "none from below the threshold",
            (66, 52),
            pixel(66, 52) == BACKGROUND,
        ),
        (
            "none in the far corner",
            (127, 71),
            pixel(127, 71) == BACKGROUND,
        ),
    ];
    for (what, (x, y), ok) in checks {
        if !ok {
            return Err(format!("{what}: ({x}, {y}) is {:?}", pixel(x, y)));
        }
    }
    Ok(())
}

/// No tone mapping or dither: HDR clamps at the output, as before the final pass.
pub fn untoned(scene: &mut Scene) {
    use engine_render::finish::Finish;
    let finish = Finish {
        tone_map: false,
        dither: false,
        ..Finish::DEFAULT
    };
    scene.teleport_finish(finish).unwrap();
}

pub const FINISH_SIZE: (u32, u32) = (128, 72);
const FINISH_VIEWPORT: (f64, f64) = (128.0, 72.0);
const SWAP_LUT: engine_render::lut::LutId = engine_render::lut::LutId(1);
const IDENTITY_LUT: engine_render::lut::LutId = engine_render::lut::LutId(2);
/// The strip's squares: linear white times each.
const STRIP: [f32; 8] = [0.0, 0.25, 0.5, 0.75, 1.0, 1.5, 2.5, 4.0];
const REDDISH: [f32; 3] = [0.5, 0.0, 0.1];

fn swap_lut() -> engine_render::lut::Lut {
    let text = "LUT_3D_SIZE 2\n0 0 0\n0 0 1\n0 1 0\n0 1 1\n1 0 0\n1 0 1\n1 1 0\n1 1 1\n";
    engine_render::lut::Lut::parse_cube(text).unwrap()
}

fn finish() -> engine_render::finish::Finish {
    use engine_render::finish::{Finish, Grade, Vignette};
    Finish {
        exposure: 0.5,
        grade: Some(Grade {
            from: SWAP_LUT,
            to: IDENTITY_LUT,
            mix: 0.25,
        }),
        vignette: Some(Vignette {
            strength: 0.8,
            radius: 0.9,
            softness: 0.4,
            color: Color::BLACK,
        }),
        ..Finish::DEFAULT
    }
}

/// The finish scene, in viewport pixels: the strip's 16-pixel squares across y 28 to 44, the
/// reddish square at (56, 52) to (72, 68), and a red UI square at (100, 4) to (108, 12).
pub fn draw_finish_scene(gpu: &Gpu, renderer: &mut Renderer, target: &Target) {
    use engine_render::lut::Lut;
    if renderer.region(WHITE).is_none() {
        let mut atlas = AtlasBuilder::new(0);
        atlas.add(WHITE, Image::new((4, 4), vec![255; 64]).unwrap());
        renderer.load_atlas(gpu, &atlas).unwrap();
        renderer.add_lut(gpu, SWAP_LUT, &swap_lut()).unwrap();
        renderer
            .add_lut(gpu, IDENTITY_LUT, &Lut::identity(2))
            .unwrap();
    }
    let mut scene = Scene::default();
    scene.teleport_view(View::new((64.0, 36.0), 1.0));
    scene.teleport_finish(finish()).unwrap();
    for (i, v) in STRIP.iter().enumerate() {
        let tint = Color::linear(*v, *v, *v, 1.0);
        let at = Transform::at(i as f64 * 16.0, 28.0);
        scene.add(Pass::World, None, 0, white_sprite(16.0, 16.0, tint), at);
    }
    let [r, g, b] = REDDISH;
    let reddish = white_sprite(16.0, 16.0, Color::linear(r, g, b, 1.0));
    scene.add(Pass::World, None, 0, reddish, Transform::at(56.0, 52.0));
    let ui = white_sprite(8.0, 8.0, Color::linear(1.0, 0.0, 0.0, 1.0));
    scene.add(Pass::Screen, None, 0, ui, Transform::at(100.0, 4.0));
    let frame = scene.frame(1.0, FINISH_VIEWPORT);
    renderer.render(gpu, &frame, FINISH_VIEWPORT, target, Color::BLACK);
}

fn encode(v: f32) -> f32 {
    if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * engine_core::math::pow(v as f64, 1.0 / 2.4) as f32 - 0.055
    }
}

fn decode(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        engine_core::math::pow(((v + 0.055) / 1.055) as f64, 2.4) as f32
    }
}

/// What the CPU reference gives `color` (linear) at `pixel`: exposed, tone mapped, graded by
/// the mix of the two LUTs (resampled as the renderer does), vignetted, as sRGB bytes. In 8-bit
/// the scene first clamps at 1.
fn finished(color: [f32; 3], (x, y): (u32, u32), hdr: bool) -> [u8; 3] {
    use engine_render::finish::{tone_map, vignette_amount};
    use engine_render::lut::{LUT_SIZE, Lut};
    let f = finish();
    let scene = if hdr {
        color
    } else {
        color.map(|v| v.min(1.0))
    };
    let exposure = engine_core::math::exp2(f.exposure) as f32;
    let toned = tone_map(scene.map(|v| v * exposure));
    let encoded = toned.map(|v| encode(v.clamp(0.0, 1.0)));
    let grade = f.grade.unwrap();
    let from = swap_lut().resample(LUT_SIZE).sample(encoded);
    let to = Lut::identity(2).resample(LUT_SIZE).sample(encoded);
    let mix = grade.mix as f32;
    let graded: [f32; 3] = std::array::from_fn(|i| decode(from[i] + (to[i] - from[i]) * mix));
    let uv = (
        (x as f32 + 0.5) / FINISH_SIZE.0 as f32,
        (y as f32 + 0.5) / FINISH_SIZE.1 as f32,
    );
    let amount = vignette_amount(uv, &f.vignette.unwrap());
    let out = graded.map(|v| v * (1.0 - amount));
    out.map(|v| (encode(v.clamp(0.0, 1.0)) * 255.0).round() as u8)
}

/// Every square as the CPU reference says, within 2 levels (the dither, and 8-bit's own
/// rounding); the UI untouched; the vignette darkening the corners and not the middle.
pub fn check_finish_scene(hdr: bool, rgba: &[u8]) -> Result<(), String> {
    let pixel = |x: u32, y: u32| pixel(rgba, FINISH_SIZE.0, x, y);
    let mut checks: Vec<(String, (u32, u32), [f32; 3])> = STRIP
        .iter()
        .enumerate()
        .map(|(i, &v)| (format!("the strip at {v}"), (i as u32 * 16 + 8, 36), [v; 3]))
        .collect();
    checks.push(("the graded reddish square".into(), (64, 60), REDDISH));
    for (what, (x, y), color) in checks {
        let expected = finished(color, (x, y), hdr);
        let [r, g, b, a] = pixel(x, y);
        let ok = [r, g, b]
            .iter()
            .zip(expected)
            .all(|(got, want)| got.abs_diff(want) <= 2);
        if !ok || a != 255 {
            return Err(format!(
                "{what}: ({x}, {y}) is {:?}, expected about {expected:?}",
                [r, g, b, a]
            ));
        }
    }
    if pixel(104, 8) != [255, 0, 0, 255] {
        return Err(format!("the UI is untouched: {:?}", pixel(104, 8)));
    }
    // The last square, darker toward the screen's edge.
    let (edge, inner) = (pixel(126, 36)[0], pixel(113, 36)[0]);
    if edge + 4 > inner {
        return Err(format!(
            "the vignette darkens the edge: {edge} against {inner}"
        ));
    }
    Ok(())
}

/// The levels the HDR output tests use: 200-nit paper white, a 1000-nit peak, Windows' scRGB.
pub const HDR_LEVELS: engine_render::hdr::Levels = engine_render::hdr::Levels {
    paper_white_nits: 200.0,
    peak_nits: 1000.0,
    unit_nits: 80.0,
};

/// An `Rgba16Float` readback's pixels as floats.
pub fn halves(bytes: &[u8]) -> Vec<[f32; 4]> {
    use engine_render::finish::f16_value;
    bytes
        .as_chunks::<8>()
        .0
        .iter()
        .map(|p| std::array::from_fn(|i| f16_value(u16::from_le_bytes([p[i * 2], p[i * 2 + 1]]))))
        .collect()
}

/// Float pixels (1.0 = paper white) as 8-bit sRGB for a failure's image: 0 to 4 times paper
/// white shown as 0 to 1.
pub fn preview(pixels: &[[f32; 4]]) -> Vec<u8> {
    pixels
        .iter()
        .flat_map(|p| {
            let [r, g, b, a] = *p;
            let show = |v: f32| (encode((v / 4.0).clamp(0.0, 1.0)) * 255.0).round() as u8;
            [
                show(r),
                show(g),
                show(b),
                (a.clamp(0.0, 1.0) * 255.0).round() as u8,
            ]
        })
        .collect()
}

/// What the CPU reference gives `color` (linear) at `pixel` with HDR output at [`HDR_LEVELS`]:
/// graded as in SDR, then lifted by the highlight ratio, then vignetted; linear, 1.0 = paper
/// white.
fn finished_hdr(color: [f32; 3], (x, y): (u32, u32)) -> [f32; 3] {
    use engine_render::finish::{tone_map, vignette_amount};
    use engine_render::hdr::highlight_ratio;
    use engine_render::lut::{LUT_SIZE, Lut};
    let f = finish();
    let exposure = engine_core::math::exp2(f.exposure) as f32;
    let exposed = color.map(|v| v * exposure);
    let encoded = tone_map(exposed).map(|v| encode(v.clamp(0.0, 1.0)));
    let grade = f.grade.unwrap();
    let from = swap_lut().resample(LUT_SIZE).sample(encoded);
    let to = Lut::identity(2).resample(LUT_SIZE).sample(encoded);
    let mix = grade.mix as f32;
    let graded: [f32; 3] = std::array::from_fn(|i| decode(from[i] + (to[i] - from[i]) * mix));
    let ratio = highlight_ratio(exposed, &HDR_LEVELS);
    let uv = (
        (x as f32 + 0.5) / FINISH_SIZE.0 as f32,
        (y as f32 + 0.5) / FINISH_SIZE.1 as f32,
    );
    let amount = vignette_amount(uv, &f.vignette.unwrap());
    graded.map(|v| v * ratio * (1.0 - amount))
}

/// The finish scene drawn with HDR output: every square as the CPU reference says, within 2%
/// (and 0.005); the strip's brightest squares above paper white, under the peak; the UI
/// exactly paper-white red.
pub fn check_hdr_output(pixels: &[[f32; 4]]) -> Result<(), String> {
    let pixel = |x: u32, y: u32| pixels[(y * FINISH_SIZE.0 + x) as usize];
    let mut checks: Vec<(String, (u32, u32), [f32; 3])> = STRIP
        .iter()
        .enumerate()
        .map(|(i, &v)| (format!("the strip at {v}"), (i as u32 * 16 + 8, 36), [v; 3]))
        .collect();
    checks.push(("the graded reddish square".into(), (64, 60), REDDISH));
    for (what, (x, y), color) in checks {
        let expected = finished_hdr(color, (x, y));
        let [r, g, b, a] = pixel(x, y);
        let ok = [r, g, b]
            .iter()
            .zip(expected)
            .all(|(got, want)| (got - want).abs() <= 0.02 * want.abs() + 0.005);
        if !ok || a != 1.0 {
            return Err(format!(
                "{what}: ({x}, {y}) is {:?}, expected about {expected:?}",
                [r, g, b, a]
            ));
        }
    }
    let peak = (HDR_LEVELS.peak_nits / HDR_LEVELS.paper_white_nits) as f32;
    let brightest = pixel(7 * 16 + 4, 36)[0];
    if !(brightest > 1.5 && brightest <= peak) {
        return Err(format!(
            "the brightest square is {brightest} times paper white; expected above 1.5, at most {peak}"
        ));
    }
    if pixel(104, 8) != [1.0, 0.0, 0.0, 1.0] {
        return Err(format!("the UI is paper white: {:?}", pixel(104, 8)));
    }
    Ok(())
}

/// The HDR presenting test's surface: the source's 4 pixels at x 1 to 4, bars at x 0 and 5.
pub const HDR_PRESENT_SIZE: (u32, u32) = (6, 1);
/// The source's pixels (linear, 1.0 = paper white) and the bars' color.
const HDR_SOURCE: [[f32; 3]; 4] = [[0.0; 3], [1.0; 3], [4.0, 2.0, 1.0], [0.5, 0.0, 0.25]];
const HDR_BARS: [f32; 3] = [0.1, 0.2, 0.3];

/// Presents [`HDR_SOURCE`] (an `Rgba16Float` target, as HDR output renders) through an HDR
/// presenter for `output` at [`HDR_LEVELS`]: the surface's bytes, and its pixels as floats (the
/// scRGB values, or HDR10's PQ codes over 1023).
#[cfg(not(target_arch = "wasm32"))]
pub fn present_hdr(gpu: &Gpu, output: engine_render::hdr::Output) -> (Vec<u8>, Vec<[f32; 4]>) {
    use engine_platform::viewport::Rect;
    use engine_render::finish::f16_bits;
    use engine_render::gpu::{HDR_OUTPUT_FORMAT, read_pixels};
    use engine_render::present::Presenter;
    let source = Target::with_format(gpu, (4, 1), HDR_OUTPUT_FORMAT);
    let texels: Vec<u8> = HDR_SOURCE
        .iter()
        .flat_map(|c| [c[0], c[1], c[2], 1.0])
        .flat_map(|v| f16_bits(v).to_le_bytes())
        .collect();
    gpu.queue.write_texture(
        source.texture.as_image_copy(),
        &texels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * 8),
            rows_per_image: Some(1),
        },
        wgpu::Extent3d {
            width: 4,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    let (format, _) = output.surface().expect("an HDR output");
    let surface = Target::with_format(gpu, HDR_PRESENT_SIZE, format);
    let presenter = Presenter::hdr(gpu, output, &HDR_LEVELS).unwrap();
    let [r, g, b] = HDR_BARS;
    let rect = Rect {
        x: 1,
        y: 0,
        width: 4,
        height: 1,
    };
    presenter.present(gpu, &source, &surface, rect, Color::linear(r, g, b, 1.0));
    let bytes = engine_testkit::pixels::block_on(read_pixels(gpu, &surface)).unwrap();
    let pixels = match output {
        engine_render::hdr::Output::Hdr10 => bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| {
                let v = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
                let code = |shift: u32| ((v >> shift) & 0x3ff) as f32 / 1023.0;
                [code(0), code(10), code(20), (v >> 30) as f32 / 3.0]
            })
            .collect(),
        _ => halves(&bytes),
    };
    (bytes, pixels)
}

/// Each pixel as the CPU reference encodes it: scRGB within half-float rounding; HDR10 within
/// one code of PQ plus the dither (±0.5 code by interleaved gradient noise at the pixel), the
/// bars cleared without dither.
pub fn check_present_hdr(
    output: engine_render::hdr::Output,
    pixels: &[[f32; 4]],
) -> Result<(), String> {
    use engine_render::finish::{dither_offset, ign};
    use engine_render::hdr::{Output, encode_hdr10, encode_scrgb};
    let f64s = |c: [f32; 3]| c.map(f64::from);
    for (x, got) in pixels.iter().enumerate() {
        let x = x as u32;
        let (color, bar) = match x {
            1..=4 => (HDR_SOURCE[x as usize - 1], false),
            _ => (HDR_BARS, true),
        };
        let expected: [f64; 3] = match output {
            Output::Scrgb => encode_scrgb(f64s(color), &HDR_LEVELS),
            Output::Hdr10 => {
                let pq = encode_hdr10(f64s(color), &HDR_LEVELS);
                pq.map(|v| {
                    let dither = if bar {
                        0.0
                    } else {
                        f64::from(dither_offset(ign(x, 0), v as f32, 1023.0)) / 1023.0
                    };
                    (v + dither).clamp(0.0, 1.0)
                })
            }
            Output::Sdr => unreachable!(),
        };
        let tolerance = |want: f64| match output {
            Output::Hdr10 => 1.0 / 1023.0 + 1e-6,
            _ => want.abs() / 1024.0 + 1e-6,
        };
        let ok = got[..3]
            .iter()
            .zip(expected)
            .all(|(g, w)| (f64::from(*g) - w).abs() <= tolerance(w));
        if !ok || got[3] != 1.0 {
            return Err(format!("pixel {x}: {got:?}, expected about {expected:?}"));
        }
    }
    Ok(())
}

pub const MOTION_SIZE: (u32, u32) = (128, 72);
const MOTION_VIEWPORT: (f64, f64) = (128.0, 72.0);
const STRIPED: TextureId = TextureId(40);
const NEUTRAL: TextureId = TextureId(41);

/// The motion scene, in viewport pixels, drawn at scene time 2. Groups -10 to -1 (back) and 1
/// to 10 (front).
/// - Layer -5: a background of 16-pixel black and white stripes over the whole view; with
///   `distorted`, a shockwave ring (radius 12, width 8, 6 pixels strong) around (32, 36) and a
///   neutral texture distortion (every texel 128) at (80, 44) to (96, 60).
/// - Layer 5: a white square at (40, 32) to (48, 40), over the ring; a white blade at (100, 40)
///   to (104, 64), free at the top, swaying 6 units at 0.25 Hz with a 400-unit wavelength (a
///   full swing right at time 2 and x 100).
pub fn draw_motion_scene(gpu: &Gpu, renderer: &mut Renderer, target: &Target, distorted: bool) {
    use engine_render::distortion::Distortion;
    use engine_render::groups::LayerGroup;
    use engine_render::sway::Sway;
    if renderer.region(WHITE).is_none() {
        let stripes: Vec<u8> = (0..8)
            .flat_map(|i| if i % 2 == 0 { [255; 4] } else { [0, 0, 0, 255] })
            .collect();
        let mut atlas = AtlasBuilder::new(0);
        atlas.add(WHITE, Image::new((4, 4), vec![255; 64]).unwrap());
        atlas.add(STRIPED, Image::new((8, 1), stripes).unwrap());
        atlas.add(
            NEUTRAL,
            Image::new((4, 4), [128, 128, 0, 255].repeat(16)).unwrap(),
        );
        renderer.load_atlas(gpu, &atlas).unwrap();
    }
    renderer
        .set_groups(vec![LayerGroup::new(-10..=-1), LayerGroup::new(1..=10)])
        .unwrap();
    let mut scene = Scene::default();
    untoned(&mut scene);
    scene.teleport_view(View::new((64.0, 36.0), 1.0));
    scene.teleport_time(2.0);
    let world = Pass::World;
    let stripes = Visual::Sprite(Sprite {
        texture: STRIPED,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 8.0,
            height: 1.0,
        },
        size: (128.0, 72.0),
        anchor: (0.0, 0.0),
        tint: Color::WHITE,
    });
    scene.add(world, None, -5, stripes, Transform::IDENTITY);
    if distorted {
        let ring = Distortion::Ring {
            radius: 12.0,
            width: 8.0,
            strength: 6.0,
        };
        scene.add(
            world,
            None,
            -5,
            Visual::Distortion(ring),
            Transform::at(32.0, 36.0),
        );
        let neutral = Distortion::Texture {
            sprite: Sprite {
                texture: NEUTRAL,
                source: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 4.0,
                    height: 4.0,
                },
                size: (16.0, 16.0),
                anchor: (0.0, 0.0),
                tint: Color::WHITE,
            },
            strength: 6.0,
        };
        scene.add(
            world,
            None,
            -5,
            Visual::Distortion(neutral),
            Transform::at(80.0, 44.0),
        );
    }
    let white = Color::WHITE;
    scene.add(
        world,
        None,
        5,
        white_sprite(8.0, 8.0, white),
        Transform::at(40.0, 32.0),
    );
    let blade = scene.add(
        world,
        None,
        5,
        white_sprite(4.0, 24.0, white),
        Transform::at(100.0, 40.0),
    );
    scene
        .set_sway(blade, Some(Sway::new(6.0, 0.25, 400.0)))
        .unwrap();
    let frame = scene.frame(1.0, MOTION_VIEWPORT);
    renderer.render(gpu, &frame, MOTION_VIEWPORT, target, Color::BLACK);
}

/// With distortion against without: the ring bends the stripes on it and nowhere else; the
/// neutral texture changes nothing; the front square stays put; the blade's top has swung right
/// while its foot stays.
pub fn check_motion_scene(with: &[u8], without: &[u8]) -> Result<(), String> {
    let at = |rgba: &[u8], x: u32, y: u32| pixel(rgba, MOTION_SIZE.0, x, y);
    // On the ring's radius, across the stripes: (44, 36) is 12 to the ring's right, where the
    // stripe edge at x 48 moves.
    let ring_moved = (36..52).any(|x| at(with, x, 36) != at(without, x, 36))
        || (20..32).any(|x| at(with, x, 36) != at(without, x, 36));
    if !ring_moved {
        return Err("the ring bends nothing".into());
    }
    let mut far = Vec::new();
    for (x, y) in [(2, 2), (64, 4), (120, 10), (70, 66), (8, 68)] {
        if at(with, x, y) != at(without, x, y) {
            far.push((x, y));
        }
    }
    for y in 45..59 {
        for x in 81..95 {
            if at(with, x, y) != at(without, x, y) {
                far.push((x, y));
            }
        }
    }
    if !far.is_empty() {
        return Err(format!(
            "bent away from the ring or under the neutral texture: {far:?}"
        ));
    }
    for (x, y) in [(41, 36), (46, 36), (44, 33), (44, 38)] {
        if at(with, x, y) != [255; 4] {
            return Err(format!(
                "the front square bent at ({x}, {y}): {:?}",
                at(with, x, y)
            ));
        }
    }
    let blade = [
        ("the blade's foot stays", (101, 63), true),
        ("its top has swung right", (107, 40), true),
        ("its top has left its foot's column", (101, 40), false),
    ];
    for (what, (x, y), white) in blade {
        if (at(with, x, y) == [255; 4]) != white {
            return Err(format!("{what}: ({x}, {y}) is {:?}", at(with, x, y)));
        }
    }
    Ok(())
}

pub const BLUR_SIZE: (u32, u32) = (128, 72);
const BLUR_VIEWPORT: (f64, f64) = (128.0, 72.0);

/// A motion blur scene in viewport pixels, a step after the last, with motion blur at shutter
/// 0.5 when `on`. Groups -10 to -1 (a dark grey background over the whole view, still) and 1
/// to 10. Without `pan`: a white square moving from (20, 20) to (40, 20) over the step, and a
/// still one at (100, 50). With `pan`: the camera pans 20 units right over the step past a
/// still white square at world (60, 20) (drawn at (40, 20)).
pub fn draw_motion_blur_scene(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    pan: bool,
    on: bool,
) {
    use engine_render::groups::LayerGroup;
    use engine_render::motion::MotionBlur;
    if renderer.region(WHITE).is_none() {
        let mut atlas = AtlasBuilder::new(0);
        atlas.add(WHITE, Image::new((4, 4), vec![255; 64]).unwrap());
        renderer.load_atlas(gpu, &atlas).unwrap();
    }
    renderer
        .set_groups(vec![LayerGroup::new(-10..=-1), LayerGroup::new(1..=10)])
        .unwrap();
    let mut scene = Scene::default();
    untoned(&mut scene);
    if on {
        scene.teleport_motion_blur(MotionBlur::new(0.5)).unwrap();
    }
    let start = View::new((64.0, 36.0), 1.0);
    scene.teleport_view(start);
    let world = Pass::World;
    let grey = Color::linear(0.05, 0.05, 0.05, 1.0);
    let background = scene.add(
        world,
        None,
        -5,
        white_sprite(128.0, 72.0, grey),
        Transform::IDENTITY,
    );
    let white = Color::WHITE;
    let square = if pan {
        scene.add(
            world,
            None,
            5,
            white_sprite(8.0, 8.0, white),
            Transform::at(60.0, 20.0),
        )
    } else {
        scene.add(
            world,
            None,
            5,
            white_sprite(8.0, 8.0, white),
            Transform::at(100.0, 50.0),
        );
        scene.add(
            world,
            None,
            5,
            white_sprite(8.0, 8.0, white),
            Transform::at(20.0, 20.0),
        )
    };
    scene.begin_step();
    if pan {
        // The background moves with the camera, so it stays still on screen.
        scene.set_transform(background, Transform::at(20.0, 0.0));
        scene.set_view(View {
            center: (84.0, 36.0),
            ..start
        });
    } else {
        scene.set_transform(square, Transform::at(40.0, 20.0));
    }
    let frame = scene.frame(1.0, BLUR_VIEWPORT);
    renderer.render(gpu, &frame, BLUR_VIEWPORT, target, Color::BLACK);
}

/// With blur against without, for the moving square: it smears behind and ahead, while the
/// still square and the still background are exact. Native only: WebGL2 has no motion blur.
#[cfg(not(target_arch = "wasm32"))]
pub fn check_motion_blur_scene(with: &[u8], without: &[u8]) -> Result<(), String> {
    let at = |rgba: &[u8], x: u32, y: u32| pixel(rgba, BLUR_SIZE.0, x, y);
    for (what, (x, y)) in [("behind", (37, 24)), ("ahead", (50, 24))] {
        if at(with, x, y)[0] <= at(without, x, y)[0] + 20 {
            return Err(format!(
                "the moving square smears {what}: ({x}, {y}) is {:?} against {:?}",
                at(with, x, y),
                at(without, x, y)
            ));
        }
    }
    for y in (0..BLUR_SIZE.1).step_by(3) {
        for x in (0..BLUR_SIZE.0).step_by(3) {
            let near_mover = (16..72).contains(&x) && (8..40).contains(&y);
            if !near_mover && at(with, x, y) != at(without, x, y) {
                return Err(format!(
                    "away from the moving square, ({x}, {y}) is {:?} against {:?}",
                    at(with, x, y),
                    at(without, x, y)
                ));
            }
        }
    }
    Ok(())
}

/// With blur against without, for the pan: the still square's edges smear. Native only.
#[cfg(not(target_arch = "wasm32"))]
pub fn check_panned_blur(with: &[u8], without: &[u8]) -> Result<(), String> {
    let at = |rgba: &[u8], x: u32, y: u32| pixel(rgba, BLUR_SIZE.0, x, y);
    for (x, y) in [(37, 24), (50, 24)] {
        if at(with, x, y)[0] <= at(without, x, y)[0] + 20 {
            return Err(format!(
                "the pan smears the still square: ({x}, {y}) is {:?} against {:?}",
                at(with, x, y),
                at(without, x, y)
            ));
        }
    }
    Ok(())
}

pub const OVERDRAW_SIZE: (u32, u32) = (64, 32);
const OVERDRAW_VIEWPORT: (f64, f64) = (64.0, 32.0);

/// The overdraw scene in viewport pixels: 16-pixel white squares at x 4, 10 and 16 (y 4 to
/// 20), on layers 0, 1 and 2. Returns the scene, for the CPU report to compare.
pub fn draw_overdraw_scene(gpu: &Gpu, renderer: &mut Renderer, target: &Target) -> Scene {
    if renderer.region(WHITE).is_none() {
        let mut atlas = AtlasBuilder::new(0);
        atlas.add(WHITE, Image::new((4, 4), vec![255; 64]).unwrap());
        renderer.load_atlas(gpu, &atlas).unwrap();
    }
    let mut scene = Scene::default();
    scene.teleport_view(View::new((32.0, 16.0), 1.0));
    for (i, x) in [4.0, 10.0, 16.0].into_iter().enumerate() {
        let square = white_sprite(16.0, 16.0, Color::WHITE);
        scene.add(Pass::World, None, i as i32, square, Transform::at(x, 4.0));
    }
    let frame = scene.frame(1.0, OVERDRAW_VIEWPORT);
    renderer.render(gpu, &frame, OVERDRAW_VIEWPORT, target, background());
    scene
}

/// The squares cover x 4 to 20, 10 to 26 and 16 to 32: one layer at x 6, two at 12, three at
/// 18, two at 22, one at 28, none at 40.
pub fn check_overdraw_scene(rgba: &[u8]) -> Result<(), String> {
    use engine_render::coverage::heat;
    for (x, layers) in [(6, 1), (12, 2), (18, 3), (22, 2), (28, 1), (40, 0)] {
        let got = pixel(rgba, OVERDRAW_SIZE.0, x, 12);
        let want = heat(layers);
        if (0..4).any(|c| got[c].abs_diff(want[c]) > 1) {
            return Err(format!(
                "{layers} layers at ({x}, 12): {got:?}, expected {want:?}"
            ));
        }
    }
    Ok(())
}

pub const PEN_SIZE: (u32, u32) = (96, 64);
const PEN_VIEWPORT: (f64, f64) = (96.0, 64.0);
const PEN_CIRCLE: MeshId = MeshId(31);
const PEN_LINE: MeshId = MeshId(32);
const PEN_FILL: [u8; 4] = [240, 220, 170, 255];

/// Registers the pen scene's shapes, in viewport pixels: a circle of radius 20 at (30, 32),
/// filled cream with a 3-pixel dark ink outline and a black edge shade; a 4-pixel ink line from
/// (56, 52) to (90, 12). Both drawn with the default pen.
pub fn add_pen_shapes(gpu: &Gpu, renderer: &mut Renderer) {
    use engine_render::pen::{EdgeShade, Pen};
    let ink = Paint::Solid(Color::srgb8(60, 40, 30, 255));
    {
        let pen = Pen {
            edge: Some(EdgeShade::new(Color::BLACK)),
            ..Pen::DEFAULT
        };
        let circle = Path::circle(30.0, 32.0, 20.0);
        let [r, g, b, a] = PEN_FILL;
        let shape = Shape {
            parts: vec![
                Part::fill(circle.clone(), Paint::Solid(Color::srgb8(r, g, b, a))),
                Part::stroke(circle, Stroke::new(3.0), ink.clone()),
            ],
            pen: Some(pen),
        };
        renderer.add_shape(gpu, PEN_CIRCLE, shape).unwrap();
        let line = Path::polyline(&[(56.0, 52.0), (90.0, 12.0)]);
        let shape = Shape {
            parts: vec![Part::stroke(line, Stroke::new(4.0), ink)],
            pen: Some(Pen::DEFAULT),
        };
        renderer.add_shape(gpu, PEN_LINE, shape).unwrap();
    }
}

/// The pen scene ([`add_pen_shapes`]) at scene `time`.
pub fn draw_pen_scene(gpu: &Gpu, renderer: &mut Renderer, target: &Target, time: f64) {
    let mut scene = Scene::default();
    untoned(&mut scene);
    scene.set_time(time);
    scene.teleport_view(View::new((48.0, 32.0), 1.0));
    let world = Pass::World;
    scene.add(world, None, 0, mesh(PEN_CIRCLE), Transform::IDENTITY);
    scene.add(world, None, 0, mesh(PEN_LINE), Transform::IDENTITY);
    let frame = scene.frame(1.0, PEN_VIEWPORT);
    renderer.render(gpu, &frame, PEN_VIEWPORT, target, background());
}

/// The circle's middle is its fill; just inside its top edge the shade darkens it; its ink
/// crosses the column through its middle near the top; the line's middle is ink; a far corner
/// is background.
pub fn check_pen_scene(rgba: &[u8]) -> Result<(), String> {
    let at = |x, y| pixel(rgba, PEN_SIZE.0, x, y);
    let sum = |p: [u8; 4]| p[0] as u32 + p[1] as u32 + p[2] as u32;
    let middle = at(30, 32);
    if middle != PEN_FILL {
        return Err(format!("the circle's middle is {middle:?}, not its fill"));
    }
    let shaded = at(30, 17);
    if sum(shaded) >= sum(middle) {
        return Err(format!("4 pixels inside the edge, {shaded:?} isn't shaded"));
    }
    let darkest = (8..16).map(|y| sum(at(30, y))).min().unwrap();
    if darkest > 3 * 90 {
        return Err(format!(
            "no ink across the circle's top (darkest {darkest})"
        ));
    }
    let line = at(73, 32);
    if sum(line) > 3 * 90 {
        return Err(format!("the line's middle is {line:?}, not ink"));
    }
    let corner = at(94, 62);
    if corner != BACKGROUND {
        return Err(format!("the corner is {corner:?}, not the background"));
    }
    Ok(())
}

pub const LETTERS_SIZE: (u32, u32) = (128, 48);
const LETTERS_VIEWPORT: (f64, f64) = (128.0, 48.0);
const LETTERS: MeshId = MeshId(33);
const LETTER_CREAM: [u8; 4] = [240, 225, 190, 255];
const LETTER_RED: [u8; 4] = [170, 20, 25, 255];
const LETTER_SHADOW: [u8; 4] = [15, 10, 12, 255];

/// "CUT 42" at 40 pixels, fit within 120, centered at (64, 24): cream letters over a blood-red
/// copy 4 pixels down and right, over a near-black shadow 8 down and right.
fn letters_line() -> engine_render::letters::CutLine {
    use engine_render::letters::{Lettering, fit_line};
    fit_line("CUT 42", 40.0, 120.0, &Lettering::DEFAULT)
}

pub fn draw_letters_scene(gpu: &Gpu, renderer: &mut Renderer, target: &Target) {
    use engine_render::letters::Stack;
    let srgb = |[r, g, b, a]: [u8; 4]| Color::srgb8(r, g, b, a);
    let stack = Stack::new(8.0, srgb(LETTER_SHADOW), srgb(LETTER_RED));
    let shape = letters_line().to_shape(srgb(LETTER_CREAM), Some(stack));
    renderer.add_shape(gpu, LETTERS, shape).unwrap();
    let mut scene = Scene::default();
    untoned(&mut scene);
    scene.teleport_view(View::new((64.0, 24.0), 1.0));
    let at = Transform::at(64.0, 24.0);
    scene.add(Pass::World, None, 0, mesh(LETTERS), at);
    let frame = scene.frame(1.0, LETTERS_VIEWPORT);
    renderer.render(gpu, &frame, LETTERS_VIEWPORT, target, background());
}

/// Down the middle of the C's bottom bar (33 of its 56 units across): the letter, then the red
/// copy just below it, then the shadow below that; the corner is background.
pub fn check_letters_scene(rgba: &[u8]) -> Result<(), String> {
    let line = letters_line();
    let k = line.size * 0.72 / 100.0;
    let c = &line.letters[0];
    let x = (64.0 + c.x + 33.0 * k).round() as u32;
    // The bar is 80 to 100 units down a letter centered on 50: its middle 40 units below the
    // line's middle; the copies reach 4 and 8 pixels below its bottom edge (50 units down).
    let bottom = 24.0 + 50.0 * k;
    let checks = [
        ("the letter", 24.0 + 40.0 * k, LETTER_CREAM),
        ("the red copy", bottom + 2.0, LETTER_RED),
        ("the shadow", bottom + 6.0, LETTER_SHADOW),
    ];
    for (name, y, want) in checks {
        let got = pixel(rgba, LETTERS_SIZE.0, x, y.round() as u32);
        if got != want {
            return Err(format!("{name} at ({x}, {y:.1}) is {got:?}, not {want:?}"));
        }
    }
    let corner = pixel(rgba, LETTERS_SIZE.0, 1, 1);
    if corner != BACKGROUND {
        return Err(format!("the corner is {corner:?}, not the background"));
    }
    Ok(())
}

pub const PACKED_SIZE: (u32, u32) = (96, 40);
const PACKED_VIEWPORT: (f64, f64) = (96.0, 40.0);
const PACKED_IDS: [(u32, f64); 3] = [(41, 24.0), (42, 16.0), (43, 16.0)];

/// The packed-atlas fixture's committed files, by name.
pub fn packed_file(name: &str) -> Option<Vec<u8>> {
    let bytes: &[u8] = match name {
        "fixture.layout" => include_bytes!("../data/packed/out/fixture.layout"),
        "fixture-0.png" => include_bytes!("../data/packed/out/fixture-0.png"),
        "fixture-0-a.png" => include_bytes!("../data/packed/out/fixture-0-a.png"),
        "fixture-0-b.png" => include_bytes!("../data/packed/out/fixture-0-b.png"),
        "fixture-0.bc7.ktx2" => include_bytes!("../data/packed/out/fixture-0.bc7.ktx2"),
        "fixture-0-a.bc7.ktx2" => include_bytes!("../data/packed/out/fixture-0-a.bc7.ktx2"),
        "fixture-0-b.bc7.ktx2" => include_bytes!("../data/packed/out/fixture-0-b.bc7.ktx2"),
        "fixture-0.astc.ktx2" => include_bytes!("../data/packed/out/fixture-0.astc.ktx2"),
        "fixture-0-a.astc.ktx2" => include_bytes!("../data/packed/out/fixture-0-a.astc.ktx2"),
        "fixture-0-b.astc.ktx2" => include_bytes!("../data/packed/out/fixture-0-b.astc.ktx2"),
        "fixture-0.etc2.ktx2" => include_bytes!("../data/packed/out/fixture-0.etc2.ktx2"),
        "fixture-0-a.etc2.ktx2" => include_bytes!("../data/packed/out/fixture-0-a.etc2.ktx2"),
        "fixture-0-b.etc2.ktx2" => include_bytes!("../data/packed/out/fixture-0-b.etc2.ktx2"),
        _ => return None,
    };
    Some(bytes.to_vec())
}

/// The fixture's layout.
pub fn packed_layout() -> engine_render::packed::AtlasLayout {
    let text = packed_file("fixture.layout").unwrap();
    engine_render::packed::AtlasLayout::parse(std::str::from_utf8(&text).unwrap()).unwrap()
}

/// The fixture's art as a runtime atlas (the same packer, borders and mip levels).
pub fn add_runtime_fixture(gpu: &Gpu, renderer: &mut Renderer) {
    let image = |bytes: &[u8]| Image::decode_png(bytes).unwrap();
    let mut atlas = AtlasBuilder::new(2);
    atlas.add(
        TextureId(41),
        image(include_bytes!("../data/packed/gradient.png")),
    );
    atlas.add(
        TextureId(42),
        image(include_bytes!("../data/packed/disc.png")),
    );
    let maps = [
        image(include_bytes!("../data/packed/stone-a.png")),
        image(include_bytes!("../data/packed/stone-b.png")),
    ];
    atlas.add_lit(
        TextureId(43),
        image(include_bytes!("../data/packed/stone.png")),
        maps,
    );
    renderer.load_atlas(gpu, &atlas).unwrap();
}

/// The three sprites at full size, then each again at a third (drawing from the mips), over
/// the background.
pub fn draw_packed_scene(gpu: &Gpu, renderer: &mut Renderer, target: &Target) {
    let mut scene = Scene::default();
    // Untoned: 8-bit runs the final pass for the default dither since the 3b-P gate.
    untoned(&mut scene);
    scene.teleport_view(View::new((48.0, 20.0), 1.0));
    for (i, (id, side)) in PACKED_IDS.into_iter().enumerate() {
        let visual = |size: f64| {
            Visual::Sprite(Sprite {
                texture: TextureId(id),
                source: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: side,
                    height: side,
                },
                size: (size, size),
                anchor: (0.0, 0.0),
                tint: Color::WHITE,
            })
        };
        let x = 4.0 + 30.0 * i as f64;
        scene.add(Pass::World, None, 0, visual(side), Transform::at(x, 4.0));
        scene.add(
            Pass::World,
            None,
            0,
            visual(side / 3.0),
            Transform::at(x, 32.0),
        );
    }
    let frame = scene.frame(1.0, PACKED_VIEWPORT);
    renderer.render(gpu, &frame, PACKED_VIEWPORT, target, background());
}

/// The largest difference of any channel between two images.
pub fn worst_difference(a: &[u8], b: &[u8]) -> u8 {
    a.iter()
        .zip(b)
        .map(|(x, y)| x.abs_diff(*y))
        .max()
        .unwrap_or(0)
}

/// The first compute test (`DECISIONS.md`, "3b-P step 2"): a kernel fills a storage buffer
/// with `i * i + 7` for i in 0..256, read back.
pub async fn compute_buffer(gpu: &Gpu) -> Vec<u32> {
    use engine_render::wgpu;
    const SHADER: &str = "
@group(0) @binding(0) var<storage, read_write> out: array<u32>;
@compute @workgroup_size(64)
fn fill(@builtin(global_invocation_id) id: vec3<u32>) {
    out[id.x] = id.x * id.x + 7u;
}";
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("compute out"),
        size: 256 * 4,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let module = gpu
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("compute buffer"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
    let pipeline = gpu
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("compute buffer"),
            layout: None,
            module: &module,
            entry_point: Some("fill"),
            compilation_options: Default::default(),
            cache: None,
        });
    let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: buffer.as_entire_binding(),
        }],
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(4, 1, 1);
    }
    gpu.queue.submit([encoder.finish()]);
    let bytes = engine_render::gpu::read_buffer(gpu, &buffer).await.unwrap();
    let (words, _) = bytes.as_chunks::<4>();
    words.iter().map(|w| u32::from_le_bytes(*w)).collect()
}

/// A kernel writes a 16×16 `Rgba8Unorm` storage texture: each texel is
/// `[16x, 16y, 16 (x xor y), 255]`, read back.
pub async fn compute_texture(gpu: &Gpu) -> Vec<u8> {
    use engine_render::wgpu;
    const SHADER: &str = "
@group(0) @binding(0) var out: texture_storage_2d<rgba8unorm, write>;
@compute @workgroup_size(8, 8)
fn paint(@builtin(global_invocation_id) id: vec3<u32>) {
    let c = vec3<u32>(id.x * 16u, id.y * 16u, (id.x ^ id.y) * 16u);
    textureStore(out, vec2<i32>(id.xy), vec4<f32>(vec3<f32>(c) / 255.0, 1.0));
}";
    let size = 16;
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("compute texture"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let module = gpu
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("compute texture"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
    let pipeline = gpu
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("compute texture"),
            layout: None,
            module: &module,
            entry_point: Some("paint"),
            compilation_options: Default::default(),
            cache: None,
        });
    let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(&view),
        }],
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(2, 2, 1);
    }
    gpu.queue.submit([encoder.finish()]);
    let target = Target {
        texture,
        view,
        size: (size, size),
    };
    engine_render::gpu::read_rgba(gpu, &target).await.unwrap()
}

/// What [`compute_texture`] should read back.
pub fn compute_texture_expected() -> Vec<u8> {
    let mut rgba = Vec::new();
    for y in 0..16u32 {
        for x in 0..16u32 {
            rgba.extend([(x * 16) as u8, (y * 16) as u8, ((x ^ y) * 16) as u8, 255]);
        }
    }
    rgba
}
