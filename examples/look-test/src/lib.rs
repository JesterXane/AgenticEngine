//! Phase 3b's gate (`DECISIONS.md`, "3b gate plan"): a diorama using every 3b look feature, and a
//! feature grid showing each one off and on ([`grid`]). The art is painted in code by
//! `cargo xtask gen-look-art` and packed into compressed pages (`assets/`); the rest (the sky,
//! a hand-drawn cart, the cut-paper title, the dusk grade) is made here at load.
//!
//! The diorama is a stone arch at dusk, in world units centred on the origin (one unit a logical
//! pixel of the 960×540 view, y down):
//! - a sky gradient that never moves, and far hills in a half-scale, blurred, fogged group;
//! - the middle: ground, a lit six-way-mapped rock arch, swaying grass, a torch with a point
//!   light, a hot core in its glow and heat haze, glowing coals whose shape lights light the
//!   ground, a spot light and a dusty light ray through the arch, and a hand-drawn cart;
//! - a blurred near group of dark foreground;
//! - a cut-paper title on the screen pass;
//! - bloom, the final pass (exposure, tone mapping, a dusk LUT, vignette, dither) and motion blur
//!   from the camera's pan.

pub mod bench;
#[cfg(target_arch = "wasm32")]
pub mod bench_web;
pub mod grid;
pub mod host;
pub mod lint_spec;

use engine_core::math;
use engine_render::atlas::AtlasBuilder;
use engine_render::bloom::Bloom;
use engine_render::color::Color;
use engine_render::distortion::Distortion;
use engine_render::finish::{Finish, Grade, Vignette};
use engine_render::fog::{Fog, FogRange};
use engine_render::gpu::Gpu;
use engine_render::groups::LayerGroup;
use engine_render::image::Image;
use engine_render::letters::{Lettering, Stack, fit_line};
use engine_render::light::{Cone, Light, LightRange, PointLight, Ray};
use engine_render::lut::{Lut, LutId};
use engine_render::motion::MotionBlur;
use engine_render::packed::AtlasLayout;
use engine_render::pen::Pen;
use engine_render::ramp::LayerRamp;
use engine_render::renderer::Renderer;
use engine_render::scene::{MeshId, Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::shapes::{Cap, Join, Paint, Part, Path, Shape, Spread, Stop, Stroke};
use engine_render::sway::Sway;
use engine_render::text::{Font, FontId, Outline, TextSpec};
use engine_render::transform::Transform;
use engine_render::water::{Ripples, Water};

/// The logical view and the size the gate renders at (`DECISIONS.md`: 1920×1080 goldens).
pub const VIEWPORT: (f64, f64) = (960.0, 540.0);
pub const SIZE: (u32, u32) = (1920, 1080);
/// A simulation step, for the camera's motion between steps.
pub const STEP: f64 = 1.0 / 60.0;
/// The moment the goldens render.
pub const GOLDEN_TIME: f64 = 1.25;

/// The packed art (`xtask/src/look_art.rs` names them).
pub const HILLS: TextureId = TextureId(101);
pub const ROCK: TextureId = TextureId(102);
pub const GRASS: TextureId = TextureId(103);
pub const GROUND: TextureId = TextureId(104);
pub const TORCH: TextureId = TextureId(105);
pub const EMBER: TextureId = TextureId(106);
/// The rock again in a runtime atlas: uncompressed and without light maps, for the grid's
/// "off" panels.
pub const ROCK_PLAIN: TextureId = TextureId(112);

pub const SKY: MeshId = MeshId(201);
pub const CART: MeshId = MeshId(202);
pub const CART_EXACT: MeshId = MeshId(203);
pub const TITLE: MeshId = MeshId(204);
pub const DUSK: LutId = LutId(1);
/// The night diorama's sky and grade.
pub const NIGHT_SKY: MeshId = MeshId(205);
pub const NIGHT: LutId = LutId(2);
pub const FONT: FontId = FontId(0);

const METRICS: &str = include_str!("../../../assets/fonts/noto-sans.msdf.txt");
const FONT_PAGE: &[u8] = include_bytes!("../../../assets/fonts/noto-sans-0.msdf.png");
const LAYOUT: &str = include_str!("../assets/look.layout");

/// The packed atlas's page files, by name.
pub fn packed_file(name: &str) -> Option<Vec<u8>> {
    let bytes: &[u8] = match name {
        "look-0.png" => include_bytes!("../assets/look-0.png"),
        "look-0-a.png" => include_bytes!("../assets/look-0-a.png"),
        "look-0-b.png" => include_bytes!("../assets/look-0-b.png"),
        "look-0.bc7.ktx2" => include_bytes!("../assets/look-0.bc7.ktx2"),
        "look-0-a.bc7.ktx2" => include_bytes!("../assets/look-0-a.bc7.ktx2"),
        "look-0-b.bc7.ktx2" => include_bytes!("../assets/look-0-b.bc7.ktx2"),
        "look-0.astc.ktx2" => include_bytes!("../assets/look-0.astc.ktx2"),
        "look-0-a.astc.ktx2" => include_bytes!("../assets/look-0-a.astc.ktx2"),
        "look-0-b.astc.ktx2" => include_bytes!("../assets/look-0-b.astc.ktx2"),
        "look-0.etc2.ktx2" => include_bytes!("../assets/look-0.etc2.ktx2"),
        "look-0-a.etc2.ktx2" => include_bytes!("../assets/look-0-a.etc2.ktx2"),
        "look-0-b.etc2.ktx2" => include_bytes!("../assets/look-0-b.etc2.ktx2"),
        _ => return None,
    };
    Some(bytes.to_vec())
}

/// The packed atlas's layout.
pub fn layout() -> AtlasLayout {
    AtlasLayout::parse(LAYOUT).expect("the committed layout parses")
}

fn srgb(r: u8, g: u8, b: u8) -> Color {
    Color::srgb8(r, g, b, 255)
}

/// A dusk grade as a `.cube` file: shadows lifted toward violet, highlights a little warmer.
pub fn dusk_cube() -> String {
    const N: usize = 17;
    let mut text = String::from("TITLE \"dusk\"\nLUT_3D_SIZE 17\n");
    for b in 0..N {
        for g in 0..N {
            for r in 0..N {
                let [r, g, b] = [r, g, b].map(|v| v as f64 / (N - 1) as f64);
                let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                let shade = 1.0 - luma;
                let out = [
                    r * 1.05 + 0.03 * shade,
                    g * 0.96 + 0.01 * shade,
                    b * 0.90 + 0.08 * shade,
                ]
                .map(|v| v.clamp(0.0, 1.0));
                text += &format!("{:.6} {:.6} {:.6}\n", out[0], out[1], out[2]);
            }
        }
    }
    text
}

/// A night grade as a `.cube` file: cool, shadows lifted toward blue, highlights kept warm.
pub fn night_cube() -> String {
    const N: usize = 17;
    let mut text = String::from("TITLE \"night\"\nLUT_3D_SIZE 17\n");
    for b in 0..N {
        for g in 0..N {
            for r in 0..N {
                let [r, g, b] = [r, g, b].map(|v| v as f64 / (N - 1) as f64);
                let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                let shade = 1.0 - luma;
                let out = [r * 0.94, g * 0.97 + 0.015 * shade, b * 1.04 + 0.07 * shade]
                    .map(|v| v.clamp(0.0, 1.0));
                text += &format!("{:.6} {:.6} {:.6}\n", out[0], out[1], out[2]);
            }
        }
    }
    text
}

/// The night sky: near black above, a faint blue horizon, dark navy below.
fn night_sky() -> Shape {
    let (w, h) = VIEWPORT;
    let stops = vec![
        Stop {
            offset: 0.0,
            color: srgb(4, 6, 16),
        },
        Stop {
            offset: 0.55,
            color: srgb(26, 36, 70),
        },
        Stop {
            offset: 0.75,
            color: srgb(14, 18, 38),
        },
        Stop {
            offset: 1.0,
            color: srgb(6, 8, 18),
        },
    ];
    let paint = Paint::Linear {
        start: (0.0, -(h as f32) / 2.0),
        end: (0.0, h as f32 / 2.0),
        stops,
        spread: Spread::Pad,
    };
    let rect = Path::rect(-(w as f32) / 2.0, -(h as f32) / 2.0, w as f32, h as f32);
    Shape {
        parts: vec![Part::fill(rect, paint)],
        pen: None,
    }
}

/// The sky: deep indigo above, a warm horizon, dusk violet below.
fn sky() -> Shape {
    let (w, h) = VIEWPORT;
    let stops = vec![
        Stop {
            offset: 0.0,
            color: srgb(14, 12, 36),
        },
        Stop {
            offset: 0.55,
            color: srgb(214, 116, 74),
        },
        Stop {
            offset: 0.75,
            color: srgb(120, 64, 96),
        },
        Stop {
            offset: 1.0,
            color: srgb(40, 26, 52),
        },
    ];
    let paint = Paint::Linear {
        start: (0.0, -(h as f32) / 2.0),
        end: (0.0, h as f32 / 2.0),
        stops,
        spread: Spread::Pad,
    };
    let rect = Path::rect(-(w as f32) / 2.0, -(h as f32) / 2.0, w as f32, h as f32);
    Shape {
        parts: vec![Part::fill(rect, paint)],
        pen: None,
    }
}

/// A hand-cart, its origin at the middle of its bed's bottom: a plank bed, two spoked wheels and
/// a handle, inked; with the pen or exactly.
pub fn cart(pen: Option<Pen>) -> Shape {
    let wood = Paint::Solid(srgb(122, 82, 52));
    let ink = Paint::Solid(srgb(30, 20, 18));
    let mut outline = Stroke::new(3.0);
    outline.join = Join::Round;
    outline.cap = Cap::Round;
    let bed = Path::rounded_rect(-70.0, -46.0, 140.0, 40.0, 6.0);
    let mut parts = vec![
        Part::fill(bed.clone(), wood),
        Part::stroke(bed, outline.clone(), ink.clone()),
    ];
    for x in [-42.0, 42.0] {
        let wheel = Path::circle(x, 10.0, 22.0);
        parts.push(Part::fill(wheel.clone(), Paint::Solid(srgb(84, 58, 40))));
        parts.push(Part::stroke(wheel, outline.clone(), ink.clone()));
        let mut spokes = Path::new();
        for i in 0..4 {
            let a = i as f64 * std::f64::consts::FRAC_PI_4;
            let (c, s) = (math::cos(a) as f32 * 18.0, math::sin(a) as f32 * 18.0);
            spokes.move_to(x - c, 10.0 - s).line_to(x + c, 10.0 + s);
        }
        parts.push(Part::stroke(spokes, Stroke::new(2.0), ink.clone()));
    }
    let handle = Path::polyline(&[(70.0, -30.0), (118.0, -62.0)]);
    parts.push(Part::stroke(handle, outline, ink));
    Shape { parts, pen }
}

/// The cut-paper title with its poster stack.
fn title() -> Shape {
    let line = fit_line("STONE ARCH", 64.0, 760.0, &Lettering::DEFAULT);
    let stack = Stack::new(6.0, srgb(18, 12, 20), srgb(150, 30, 34));
    line.to_shape(srgb(240, 226, 196), Some(stack))
}

/// A label for the grid's panels: white with a dark outline.
pub fn label(string: &str, size: f32) -> TextSpec {
    let mut spec = TextSpec::new(FONT, string, size);
    spec.outline = Some(Outline {
        width: size / 14.0,
        color: srgb(8, 8, 14),
    });
    spec
}

/// Loads everything both scenes draw: the packed art (its pages in the best format the device
/// takes), the plain rock, the sky, carts and title, the dusk LUT, the font and the grid's labels.
pub fn load(gpu: &Gpu, renderer: &mut Renderer) -> Result<(), String> {
    renderer.load_packed_atlas(gpu, &layout(), &packed_file)?;
    let mut plain = AtlasBuilder::new(4);
    plain.add(
        ROCK_PLAIN,
        Image::decode_png(include_bytes!("../art/rock.png"))?,
    );
    renderer.load_atlas(gpu, &plain)?;
    renderer.add_shape(gpu, SKY, sky())?;
    renderer.add_shape(gpu, CART, cart(Some(Pen::DEFAULT)))?;
    renderer.add_shape(gpu, CART_EXACT, cart(None))?;
    renderer.add_shape(gpu, TITLE, title())?;
    renderer.add_lut(gpu, DUSK, &Lut::parse_cube(&dusk_cube())?)?;
    renderer.add_shape(gpu, NIGHT_SKY, night_sky())?;
    renderer.add_lut(gpu, NIGHT, &Lut::parse_cube(&night_cube())?)?;
    let page = Image::decode_png(FONT_PAGE)?;
    renderer.add_font(gpu, FONT, Font::parse(METRICS)?, &[page])?;
    grid::load_labels(gpu, renderer)?;
    Ok(())
}

/// A sprite of a whole packed image (`texels` its size) drawn `scale` times bigger, anchored
/// at `anchor`, tinted.
pub fn sprite(
    texture: TextureId,
    texels: (f64, f64),
    scale: f64,
    anchor: (f64, f64),
    tint: Color,
) -> Visual {
    Visual::Sprite(Sprite {
        texture,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: texels.0,
            height: texels.1,
        },
        size: (texels.0 * scale, texels.1 * scale),
        anchor,
        tint,
    })
}

/// Sizes of the packed art in texels.
pub const HILLS_TEXELS: (f64, f64) = (512.0, 160.0);
pub const ROCK_TEXELS: (f64, f64) = (256.0, 256.0);
pub const GRASS_TEXELS: (f64, f64) = (64.0, 48.0);
pub const GROUND_TEXELS: (f64, f64) = (512.0, 64.0);
pub const TORCH_TEXELS: (f64, f64) = (24.0, 96.0);
pub const EMBER_TEXELS: (f64, f64) = (32.0, 32.0);

/// The layers of the diorama's groups, and of the middle's arch, grass and torch (behind the
/// ground at 0, so its front edge hides their bases; the cart, at 30, stands in front).
pub const SKY_LAYER: i32 = -300;
pub const ARCH_LAYER: i32 = -8;
pub const GRASS_LAYER: i32 = -5;
pub const TORCH_LAYER: i32 = -2;
/// Coals lie behind the grass, so blades stand in front of their glow.
pub const COAL_LAYER: i32 = -6;
pub const FAR_LAYER: i32 = -150;
/// The night diorama's mist hills, in their own group between the far hills and the middle.
pub const MIST_LAYER: i32 = -80;
pub const NEAR_LAYER: i32 = 150;

/// The diorama's layer groups: a still, half-scale sky; far hills at a third of the camera's
/// motion, half scale and blurred; the middle (implicit); blurred near foreground ahead of the
/// camera.
pub fn diorama_groups() -> Vec<LayerGroup> {
    let mut sky = LayerGroup::new(-400..=-250);
    sky.parallax = (0.0, 0.0);
    sky.scale = 0.5;
    sky.bloom = 0.0;
    let mut far = LayerGroup::new(-200..=-100);
    far.parallax = (0.35, 0.35);
    far.scale = 0.5;
    far.blur = 3.0;
    far.bloom = 0.0;
    let mut near = LayerGroup::new(100..=200);
    near.parallax = (1.5, 1.2);
    near.blur = 2.5;
    near.bloom = 0.0;
    vec![sky, far, near]
}

/// The night diorama's groups: the day's, plus a half-scale, lightly blurred mist group between
/// the far hills and the middle, at two thirds of the camera's motion.
pub fn night_groups() -> Vec<LayerGroup> {
    let mut groups = diorama_groups();
    let mut mist = LayerGroup::new(-95..=-60);
    mist.parallax = (0.65, 0.65);
    mist.scale = 0.5;
    mist.blur = 1.5;
    mist.bloom = 0.0;
    groups.insert(2, mist);
    groups
}

/// The camera's x at `time`: a slow pan back and forth.
pub fn camera_x(time: f64) -> f64 {
    90.0 * math::sin(time * 0.8)
}

/// The fog over the far hills: dusk violet thickening toward their foot.
pub fn far_fog() -> FogRange {
    let fog = Fog {
        color: srgb(110, 70, 110),
        heights: (-80.0, 200.0),
        amounts: (0.15, 0.55),
        desaturate: 0.35,
        densities: (0.0, 0.0),
        ..Fog::NONE
    };
    LayerRamp {
        layers: -200..=-100,
        near: fog,
        far: fog,
    }
}

/// The night's fog: navy over the far hills, thicker over the mist hills.
pub fn night_fog() -> Vec<FogRange> {
    let far = Fog {
        color: srgb(24, 30, 60),
        heights: (-80.0, 200.0),
        amounts: (0.25, 0.6),
        desaturate: 0.5,
        densities: (0.0, 0.0),
        ..Fog::NONE
    };
    let mist = Fog {
        color: srgb(30, 40, 72),
        heights: (-40.0, 180.0),
        amounts: (0.3, 0.7),
        desaturate: 0.4,
        densities: (0.0, 0.0),
        ..Fog::NONE
    };
    vec![
        LayerRamp {
            layers: -200..=-100,
            near: far,
            far,
        },
        LayerRamp {
            layers: -95..=-60,
            near: mist,
            far: mist,
        },
    ]
}

/// Dim blue ambient light over the middle, so its lights read.
pub fn mid_ambient() -> LightRange {
    let ambient = Color::linear(0.10, 0.10, 0.18, 1.0);
    LayerRamp {
        layers: -50..=99,
        near: ambient,
        far: ambient,
    }
}

/// The torch's flame, in world units.
pub const FLAME: (f64, f64) = (-300.0, 30.0);
/// The night diorama's second torch, right of the arch: a little smaller and lower than the
/// first, so the two don't repeat (its foot still buried below the ground's lip).
pub const SECOND_FLAME: (f64, f64) = (430.0, 44.0);
pub const SECOND_TORCH_SCALE: f64 = 1.8;
/// The torch art's anchor: the middle of its head (texel 18 of 96 down).
pub const TORCH_HEAD: (f64, f64) = (0.5, 0.1875);
/// Glowing coals on the ground round the torch's foot (the post stands in front): their x from
/// the flame, their y, and the width of the light pool each casts.
pub const COALS: [(f64, f64, f64); 1] = [(-25.0, 158.0, 240.0)];

/// The torch's point light: warm, bright, a little toward the viewer for the light maps.
pub fn torch_light() -> PointLight {
    PointLight {
        color: Color::linear(2.6, 1.2, 0.45, 1.0),
        radius: 520.0,
        core: 140.0,
        cone: None,
        height: 40.0,
    }
}

/// The spot through the arch, from above right.
pub fn spot_light() -> PointLight {
    PointLight {
        color: Color::linear(1.2, 1.1, 1.5, 1.0),
        radius: 680.0,
        core: 260.0,
        cone: Some(Cone {
            inner: 0.18,
            outer: 0.42,
        }),
        height: 0.0,
    }
}

/// Moonlight through the arch: the spot cooled and dimmed.
pub fn moon_light() -> PointLight {
    PointLight {
        color: Color::linear(0.45, 0.55, 0.95, 1.0),
        ..spot_light()
    }
}

/// The moonlit shaft through the arch.
pub fn moon_ray() -> Ray {
    Ray {
        color: Color::linear(0.22, 0.28, 0.46, 1.0),
        dust: 0.45,
        ..light_ray()
    }
}

/// The dusty shaft through the arch.
pub fn light_ray() -> Ray {
    Ray {
        length: 380.0,
        widths: (50.0, 190.0),
        softness: 0.7,
        color: Color::linear(0.55, 0.48, 0.40, 1.0),
        dust: 0.6,
        dust_scale: 9.0,
        speed: 14.0,
        density: 0.0,
    }
}

/// The torch's heat haze, above the flame.
pub fn haze() -> Distortion {
    Distortion::Haze {
        size: (70.0, 120.0),
        strength: 3.5,
        scale: 9.0,
        speed: 22.0,
    }
}

/// Grass swaying in the scene's wind.
pub fn grass_sway() -> Sway {
    Sway::new(6.0, 0.7, 260.0)
}

/// 3b-C's gate shots (`DECISIONS.md`, "3b-C gate"): the camera's distance for the perspective
/// shots, in world units; the far hills and the near rocks get depths ([`perspective_groups`]).
pub const PERSPECTIVE_DISTANCE: f64 = 1000.0;

/// The diorama's groups with depths, for a view with a distance (3b-C step 4): the far hills
/// 300 units behind the playfield and the near rocks 80 in front, their art-directed parallax
/// kept. The sky stays flat and still. The depths are my choice: under
/// [`PERSPECTIVE_DISTANCE`] they draw the hills at 0.77 and the rocks at 1.09 of the playfield's
/// scale, which keeps the rocks' top in view.
pub fn perspective_groups() -> Vec<LayerGroup> {
    let mut groups = diorama_groups();
    groups[1].depth = Some(300.0);
    groups[2].depth = Some(-80.0);
    groups
}

/// The zoom of the gate's turned shots: the diorama's sky and ground are sized for a level view,
/// and at 1.35 the view turned by [`TURN`] stays inside them (its bounding box, 1048 by 720
/// logical pixels at zoom 1, fits 960 by 540).
pub const TURNED_ZOOM: f64 = 1.35;
/// The turned shots' camera roll, in radians (about 11.5 degrees).
pub const TURN: f64 = 0.2;

/// Adds the far hills mirrored around the one wide sprite, for the perspective shots: a group
/// behind the playfield draws smaller, so its view reaches past the sprite's ends and below its
/// foot. Copies mirrored across on either side, and three mirrored upside down below, meet the
/// original edge to edge without a seam.
pub fn add_hills_cover(scene: &mut Scene) {
    let (width, height) = (HILLS_TEXELS.0 * 2.5, HILLS_TEXELS.1 * 2.5);
    let top = -215.0;
    for column in [-1.0, 0.0, 1.0] {
        let across = if column == 0.0 { 1.0 } else { -1.0 };
        // Beside: the same height, mirrored across. Below: mirrored down too, so the copy's foot
        // meets the original's (the quad runs up from its origin when flipped).
        let beside = (column != 0.0).then_some(((column * width, top), (across, 1.0)));
        let below = Some(((column * width, top + 2.0 * height), (across, -1.0)));
        for (translation, scale) in [beside, below].into_iter().flatten() {
            let hills = sprite(HILLS, HILLS_TEXELS, 2.5, (0.5, 0.0), Color::WHITE);
            let at = Transform {
                translation,
                rotation: 0.0,
                scale,
            };
            scene.add(Pass::World, None, FAR_LAYER, hills, at);
        }
    }
}

/// Where the gate's water line lies: 14 units below the foot of the ground's grassy lip (12 to
/// 28 units below its top), so a strip of bank stays between what stands on the ground and the
/// water, which reflects them.
pub const WATER_LINE: f64 = 192.0;
/// The water's layer: over the ground, under the cart and the lights' layers.
pub const WATER_LAYER: i32 = 1;

/// Adds still water with a little gloss and slow ripples across the diorama's foreground, its
/// mirror line at [`WATER_LINE`] (3b-C step 6's mirror node). The look is my choice.
pub fn add_water_line(scene: &mut Scene) {
    let water = Water {
        strength: 0.75,
        fade: 120.0,
        tint: Color::linear(0.75, 0.85, 1.0, 1.0),
        gloss: 0.02,
        ripples: Ripples {
            amplitude: 3.0,
            wavelength: 60.0,
            speed: 20.0,
            seed: 7,
        },
        ..Water::new((3200.0, 200.0))
    };
    scene.add(
        Pass::World,
        None,
        WATER_LAYER,
        Visual::Water(water),
        Transform::at(-1600.0, WATER_LINE),
    );
}

/// The diorama's whole-frame settings: bloom, the final pass and motion blur.
pub fn diorama_bloom() -> Bloom {
    Bloom::new(0.45, 1.0)
}

pub fn diorama_finish() -> Finish {
    Finish {
        exposure: 0.25,
        tone_map: true,
        dither: true,
        grade: Some(Grade::one(DUSK)),
        vignette: Some(Vignette {
            strength: 0.45,
            radius: 0.7,
            softness: 0.55,
            color: Color::BLACK,
        }),
    }
}

/// The diorama at `time`: its nodes, its settings, and the camera stepping from `time - STEP`
/// to `time` (so the frame carries the pan's motion).
pub fn diorama(time: f64) -> Scene {
    build(time, false)
}

/// The night diorama at `time` (`DECISIONS.md`, "3b-P gate, prewarming and the switch"): the
/// day's art and layout under a night sky, moonlight through the arch, a second torch, mist
/// hills in their own group ([`night_groups`]), night fog and ambient, stronger bloom and the
/// night grade.
pub fn diorama_night(time: f64) -> Scene {
    build(time, true)
}

fn build(time: f64, night: bool) -> Scene {
    let mut scene = Scene::default();
    scene.teleport_view(View::new((camera_x(time - STEP), 0.0), 1.0));
    scene.teleport_time(time - STEP);
    let world = Pass::World;
    let white = Color::WHITE;
    let at = Transform::at;

    // The sky, still.
    let sky = Visual::Mesh {
        mesh: if night { NIGHT_SKY } else { SKY },
        tint: white,
    };
    scene.add(world, None, SKY_LAYER, sky, Transform::IDENTITY);

    // Far hills: one wide sprite covers the far group's view (its parallax is 0.35), fogged and
    // blurred by their group.
    let hills = sprite(HILLS, HILLS_TEXELS, 2.5, (0.5, 0.0), white);
    scene.add(world, None, FAR_LAYER, hills, at(0.0, -215.0));
    if night {
        // Mist hills: the same art, dark and lower, fogged in their own group.
        let dark = Color::linear(0.05, 0.06, 0.1, 1.0);
        // Wide enough to cover the mist group's view (two thirds of the camera's pan) edge to edge.
        let mist = sprite(HILLS, HILLS_TEXELS, 3.0, (0.5, 0.0), dark);
        scene.add(world, None, MIST_LAYER, mist, at(0.0, -150.0));
    }

    // The middle, back to front: the arch, the grass and the torch, all planted behind the
    // ground's front edge (its grassy lip, 12 to 28 units below its top), then the ground with
    // glowing coals on it, then the cart standing on it.
    for x in [-1024.0, 0.0, 1024.0] {
        // The ground art tiles seamlessly, so its tiles abut without overlapping.
        let ground = sprite(GROUND, GROUND_TEXELS, 2.0, (0.5, 0.0), white);
        scene.add(world, None, 0, ground, at(x, 150.0));
    }
    let arch = sprite(ROCK, ROCK_TEXELS, 2.0, (0.5, 1.0), white);
    // Sunk below the lip: the art's rough bottom edge ends short of the sprite's base.
    scene.add(world, None, ARCH_LAYER, arch, at(80.0, 205.0));
    // Anchored at the middle of its head, so the flame sits on it; its foot is buried.
    let flames: &[(f64, f64)] = if night {
        &[FLAME, SECOND_FLAME]
    } else {
        &[FLAME]
    };
    for &(fx, fy) in flames {
        let scale = if (fx, fy) == SECOND_FLAME {
            SECOND_TORCH_SCALE
        } else {
            2.0
        };
        let torch = sprite(TORCH, TORCH_TEXELS, scale, TORCH_HEAD, white);
        scene.add(world, None, TORCH_LAYER, torch, at(fx, fy));
    }
    let cart = Visual::Mesh {
        mesh: CART,
        tint: white,
    };
    // At 1.4 times its size its wheels reach 45 units below its origin: on the ground line.
    let cart_at = Transform {
        translation: (-120.0, 125.0),
        rotation: 0.034,
        scale: (1.4, 1.4),
    };
    scene.add(world, None, 30, cart, cart_at);
    // Tufts wider than tall, frame edge to frame edge (behind the cart too, where they show
    // between its wheels), each rooted below the lip's lowest point.
    for i in 0..16 {
        let jitter = math::sin(i as f64 * 12.9898) * 43.7585;
        let jitter = jitter - jitter.floor();
        let x = -380.0 + 66.0 * i as f64 + 24.0 * jitter;
        // Tuft 5 would sit mostly behind the cart's front wheel (the lint found it over half
        // hidden): nudged clear.
        let x = if i == 5 { x + 22.0 } else { x };
        let (w, h) = (2.0 + 0.4 * jitter, 1.3 + 0.35 * jitter);
        // Tuft 4 grows under the cart: shorter, so no blade reaches up into its bed.
        let h = if i == 4 { h * 0.75 } else { h };
        let tuft = Visual::Sprite(Sprite {
            texture: GRASS,
            source: Rect {
                x: 0.0,
                y: 0.0,
                width: GRASS_TEXELS.0,
                height: GRASS_TEXELS.1,
            },
            size: (GRASS_TEXELS.0 * w, GRASS_TEXELS.1 * h),
            anchor: (0.5, 1.0),
            tint: white,
        });
        let handle = scene.add(world, None, GRASS_LAYER, tuft, at(x, 182.0));
        scene
            .set_sway(handle, Some(grass_sway()))
            .expect("a valid sway");
    }

    // Light: the torch (a hot core inside a wide glow), coals glowing on the ground and lighting
    // it, the spot and the ray through the arch.
    for &(fx, fy) in flames {
        let flame = Visual::Light(Light::Point(torch_light()));
        scene.add(world, None, 50, flame, at(fx, fy));
        for (scale, glow) in [
            (2.5, Color::glow(1.8, 0.8, 0.28)),
            (1.5, Color::glow(4.0, 2.1, 0.8)),
        ] {
            let visual = sprite(EMBER, EMBER_TEXELS, scale, (0.5, 0.5), glow);
            let node = scene.add(world, None, 50, visual, at(fx, fy));
            scene.set_lit(node, 0.0);
        }
    }
    for (dx, y, pool) in COALS {
        let at_coal = at(FLAME.0 + dx, y);
        // A bed of coals: a flat glow lying on the ground behind the grass, wide enough to read
        // at a glance.
        let coal = Visual::Sprite(Sprite {
            texture: EMBER,
            source: Rect {
                x: 0.0,
                y: 0.0,
                width: EMBER_TEXELS.0,
                height: EMBER_TEXELS.1,
            },
            size: (pool * 0.85, 46.0),
            anchor: (0.5, 0.5),
            tint: Color::glow(5.0, 1.8, 0.4),
        });
        let node = scene.add(world, None, COAL_LAYER, coal, at_coal);
        scene.set_lit(node, 0.0);
        let light = Sprite {
            texture: EMBER,
            source: Rect {
                x: 0.0,
                y: 0.0,
                width: EMBER_TEXELS.0,
                height: EMBER_TEXELS.1,
            },
            size: (pool, pool * 0.6),
            anchor: (0.5, 0.5),
            tint: Color::linear(1.8, 0.7, 0.22, 1.0),
        };
        scene.add(
            world,
            None,
            50,
            Visual::Light(Light::Sprite(light)),
            at_coal,
        );
    }
    let spot = Transform {
        translation: (420.0, -300.0),
        rotation: 2.2,
        scale: (1.0, 1.0),
    };
    let (spot_kind, ray) = if night {
        (moon_light(), moon_ray())
    } else {
        (spot_light(), light_ray())
    };
    scene.add(
        world,
        None,
        50,
        Visual::Light(Light::Point(spot_kind)),
        spot,
    );
    scene.add(world, None, 60, Visual::Ray(ray), spot);
    let haze_at = at(FLAME.0 - 35.0, FLAME.1 - 130.0);
    scene.add(world, None, 60, Visual::Distortion(haze()), haze_at);

    // Near foreground: a dark silhouette of ground, its seamless tiles abutting.
    for x in [-614.0, 614.0] {
        let dark = Color::linear(0.07, 0.055, 0.08, 1.0);
        let rocks = sprite(GROUND, GROUND_TEXELS, 2.4, (0.5, 0.0), dark);
        scene.add(world, None, NEAR_LAYER, rocks, at(x, 215.0));
    }

    // The title.
    let title = Visual::Mesh {
        mesh: TITLE,
        tint: white,
    };
    scene.add(Pass::Screen, None, 0, title, at(VIEWPORT.0 / 2.0, 70.0));

    if night {
        scene.teleport_fog(night_fog()).expect("valid fog");
        let ambient = Color::linear(0.035, 0.045, 0.09, 1.0);
        let lighting = LayerRamp {
            layers: -50..=99,
            near: ambient,
            far: ambient,
        };
        scene
            .teleport_lighting(vec![lighting])
            .expect("valid lighting");
        scene
            .teleport_bloom(Bloom::new(0.6, 0.9))
            .expect("valid bloom");
        let finish = Finish {
            exposure: 0.1,
            grade: Some(Grade::one(NIGHT)),
            vignette: Some(Vignette {
                strength: 0.55,
                ..diorama_finish().vignette.expect("the day's vignette")
            }),
            ..diorama_finish()
        };
        scene.teleport_finish(finish).expect("a valid finish");
    } else {
        scene.teleport_fog(vec![far_fog()]).expect("valid fog");
        scene
            .teleport_lighting(vec![mid_ambient()])
            .expect("valid lighting");
        scene.teleport_bloom(diorama_bloom()).expect("valid bloom");
        scene
            .teleport_finish(diorama_finish())
            .expect("a valid finish");
    }
    scene
        .teleport_motion_blur(MotionBlur::new(0.5))
        .expect("valid motion blur");

    // One step of the pan.
    scene.begin_step();
    scene.set_view(View::new((camera_x(time), 0.0), 1.0));
    scene.set_time(time);
    scene
}
