//! A sample level showing where 3b-GI stands: an underground cavern, original and drawn entirely from
//! shapes and art made in code. It uses what GI has so far (`docs/spec/gi.md`):
//! - a hanging lantern (a point light on 3b's curve), its walls shadowed and lit;
//! - glowing fungi (glows) and fireflies (moving point lights);
//! - a magenta crystal (an emitter) beside a pale wall, to show bounce and colour bleeding;
//! - a gap in the roof, where the sky's ambient comes in and a dusty shaft of light falls;
//! - rock that occludes and reflects, a back wall that catches the light, and parallax depth;
//! - a traveller, a dark figure standing against the sky;
//! - participating media (M9): mist pooling low that dims the light and glows where it's lit, a
//!   dusty beam from the lantern lit by GI, a crimson pane tinting the lantern's light, and the
//!   lantern's smoke.
//!
//! Run it with `cargo run -p gi-level --bin gi-level-window --release` (arrow keys pan, G turns GI
//! off and on), or render stills with `cargo run -p gi-level --bin gi-level-shots --release`.

pub mod host;

use engine_core::math;
use engine_render::scene::NodeId;
use engine_render::atlas::AtlasBuilder;
use engine_render::bloom::Bloom;
use engine_render::color::Color;
use engine_render::finish::{Finish, Vignette};
use engine_render::fog::{Fog, FogRange};
use engine_render::gi::{Gi, GiDomain, GiNode, GiPreset, GiSky};
use engine_render::gpu::Gpu;
use engine_render::groups::LayerGroup;
use engine_render::halo::{Glow, Outline};
use engine_render::image::Image;
use engine_render::light::{Light, LightRange, PointLight, Ray};
use engine_render::renderer::Renderer;
use engine_render::scene::{MeshId, Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::shapes::{Paint, Part, Path, Shape, Spread, Stop};
use engine_render::sway::Sway;
use engine_render::transform::Transform;

/// The logical view, one world unit a logical pixel at zoom 1.
pub const VIEWPORT: (f64, f64) = (960.0, 540.0);
/// The size the stills render at.
pub const SIZE: (u32, u32) = (1920, 1080);
/// One simulation step.
pub const STEP: f64 = 1.0 / 60.0;

/// How far the camera may go from the level's middle.
pub const REACH: f64 = 640.0;

/// The back of the level, unmoving and blurred; the cavern, with GI; dark rock in front.
const SKY_LAYER: i32 = -400;
const FAR_LAYER: i32 = -300;
const BACK_WALL_LAYER: i32 = -40;
const COLUMN_LAYER: i32 = -5;
const STONE_LAYER: i32 = -1;
const ROCK_LAYER: i32 = 0;
const PROP_LAYER: i32 = 5;
const FIGURE_LAYER: i32 = 10;
const FERN_LAYER: i32 = 12;
const NEAR_LAYER: i32 = 100;

const SKY: MeshId = MeshId(1);
const FAR_ROCK: MeshId = MeshId(2);
const BACK_WALL_LEFT: MeshId = MeshId(3);
const BACK_WALL_RIGHT: MeshId = MeshId(4);
const FLOOR: MeshId = MeshId(5);
const ROOF_LEFT: MeshId = MeshId(6);
const ROOF_RIGHT: MeshId = MeshId(7);
const HANGING: MeshId = MeshId(8);
const STANDING: MeshId = MeshId(17);
const LEDGE: MeshId = MeshId(9);
const PALE_WALL: MeshId = MeshId(10);
const CRYSTAL: MeshId = MeshId(11);
const CHAIN: MeshId = MeshId(12);
const LANTERN: MeshId = MeshId(13);
const STEM: MeshId = MeshId(14);
const FIGURE: MeshId = MeshId(15);
const NEAR_ROCK: MeshId = MeshId(16);
const AMBER_PANE: MeshId = MeshId(18);

const SOFT: TextureId = TextureId(1);
const FERN: TextureId = TextureId(2);
const STONE: TextureId = TextureId(3);
/// The stone art's side, in texels.
pub const STONE_SIDE: u32 = 128;

/// The opening in the roof, x from..to.
pub const GAP: (f64, f64) = (-150.0, 40.0);
/// Where the lantern hangs.
pub const LANTERN_AT: (f64, f64) = (-620.0, -40.0);
/// Where the crystal stands, its base on the floor.
pub const CRYSTAL_AT: f64 = 700.0;
/// Where the traveller stands, under the opening.
pub const FIGURE_AT: f64 = -30.0;
/// Where the columns stand: rock hanging from the roof and rising from the floor, with a gap between
/// where light passes from room to room.
pub const COLUMNS: [f64; 2] = [-300.0, 390.0];
/// The columns' gap, y from..to.
pub const COLUMN_GAP: (f64, f64) = (-40.0, 70.0);
/// The slab's rough extent, x from..to and y from..to.
pub const LEDGE_BOX: ((f64, f64), (f64, f64)) = ((0.0, 260.0), (6.0, 52.0));
/// The pale wall's left face.
pub const PALE_WALL_AT: f64 = 800.0;
/// Whether the level shows M9's native-only media: lit mist and the lantern's dusty beam.
const NATIVE_MEDIA: bool = !cfg!(target_arch = "wasm32");

/// The crimson pane's middle, right of the lantern (3b-GI M9).
pub const PANE_AT: (f64, f64) = (-565.0, 10.0);

/// The rough edge of the rock: a few sines of `x`, from -1 to 1 or so.
fn rough(x: f64, seed: f64) -> f64 {
    0.55 * math::sin(x * 0.0071 + seed)
        + 0.3 * math::sin(x * 0.019 + 2.1 * seed)
        + 0.15 * math::sin(x * 0.053 + 4.3 * seed)
}

/// The floor's height at `x`, y down.
pub fn floor_at(x: f64) -> f64 {
    170.0 + 34.0 * rough(x, 1.3)
}

/// The roof's underside at `x`.
pub fn roof_at(x: f64) -> f64 {
    -225.0 + 42.0 * rough(x, 4.1)
}

fn stop(offset: f32, r: f32, g: f32, b: f32) -> Stop {
    Stop {
        offset,
        color: Color::linear(r, g, b, 1.0),
    }
}

/// A vertical gradient between two colours, from `y0` to `y1`.
fn down(y0: f32, y1: f32, a: [f32; 3], b: [f32; 3]) -> Paint {
    Paint::Linear {
        start: (0.0, y0),
        end: (0.0, y1),
        stops: vec![stop(0.0, a[0], a[1], a[2]), stop(1.0, b[0], b[1], b[2])],
        spread: Spread::Pad,
    }
}

fn shape(points: &[(f32, f32)], paint: Paint) -> Shape {
    Shape {
        parts: vec![Part::fill(Path::polygon(points), paint)],
        pen: None,
    }
}

/// The band of rock under `edge` (`top` true: above it) from `x0` to `x1`, out to `far` in y.
fn band(x0: f64, x1: f64, far: f64, edge: impl Fn(f64) -> f64, paint: Paint) -> Shape {
    let mut points = Vec::new();
    let mut x = x0;
    while x < x1 {
        points.push((x as f32, edge(x) as f32));
        x += 16.0;
    }
    points.push((x1 as f32, edge(x1) as f32));
    points.push((x1 as f32, far as f32));
    points.push((x0 as f32, far as f32));
    shape(&points, paint)
}

/// A column's half-width `y` along it, from `base` (wide) to `tip` (narrow).
fn column_half(y: f64, base: f64, tip: f64) -> f64 {
    let t = ((y - base) / (tip - base)).clamp(0.0, 1.0);
    10.0 + 62.0 * (1.0 - t) * (1.0 - t)
}

/// Rock tapering from `base` to `tip` in y, around x 0.
fn column(base: f64, tip: f64, paint: Paint) -> Shape {
    let rows = 24;
    let mut left = Vec::new();
    let mut right = Vec::new();
    for k in 0..=rows {
        let y = base + (tip - base) * k as f64 / rows as f64;
        let half = column_half(y, base, tip);
        let wob = 6.0 * rough(y * 2.3, 2.2);
        left.push(((-half + wob) as f32, y as f32));
        right.push(((half + 0.6 * wob) as f32, y as f32));
    }
    right.reverse();
    left.extend(right);
    shape(&left, paint)
}

/// The back wall on one side of the opening the sky shows through: its inner edge is rough, and
/// wider at the middle of the room than at the roof and floor.
fn back_wall(side: f64) -> Shape {
    let center = (GAP.0 + GAP.1) / 2.0;
    let mut points = Vec::new();
    let mut y: f64 = -900.0;
    while y <= 900.0 {
        let mouth: f64 = 1.0 - (y / 320.0) * (y / 320.0);
        let half = 118.0 + 62.0 * mouth.max(0.0) + 15.0 * rough(y * 1.7, 1.0 + side);
        points.push(((center + side * half) as f32, y as f32));
        y += 18.0;
    }
    points.push(((center + side * 2600.0) as f32, 900.0));
    points.push(((center + side * 2600.0) as f32, -900.0));
    shape(
        &points,
        down(-300.0, 300.0, [0.10, 0.105, 0.14], [0.13, 0.125, 0.15]),
    )
}

/// A hanging slab, its top flat and its underside rough, around x 0.
fn ledge() -> Shape {
    let mut points = vec![(-130.0f32, -10.0f32), (130.0, -14.0)];
    let mut x = 130.0f64;
    while x >= -130.0 {
        let dip = 1.0 - (x / 130.0) * (x / 130.0);
        points.push((
            x as f32,
            (6.0 + 26.0 * dip + 5.0 * rough(x * 3.0, 0.7)) as f32,
        ));
        x -= 16.0;
    }
    shape(
        &points,
        down(-14.0, 40.0, [0.24, 0.22, 0.22], [0.09, 0.09, 0.11]),
    )
}

/// A hooded traveller, its feet at the origin, about 64 tall: nearly a silhouette against the sky.
fn figure() -> Shape {
    let cloak = [
        (-13.0, 0.0),
        (-20.0, -4.0),
        (-17.0, -22.0),
        (-13.0, -40.0),
        (-10.0, -52.0),
        (-5.0, -62.0),
        (3.0, -64.0),
        (9.0, -58.0),
        (10.0, -50.0),
        (6.0, -46.0),
        (10.0, -36.0),
        (14.0, -18.0),
        (16.0, 0.0),
    ];
    shape(&cloak, Paint::Solid(Color::linear(0.05, 0.05, 0.07, 1.0)))
}

/// A crystal's shard cluster, its base at the origin.
fn crystal() -> Shape {
    let shards = [
        (-34.0, 0.0),
        (-40.0, -28.0),
        (-22.0, -52.0),
        (-12.0, -26.0),
        (-4.0, -96.0),
        (14.0, -40.0),
        (30.0, -68.0),
        (42.0, -18.0),
        (36.0, 0.0),
    ];
    shape(&shards, Paint::Solid(Color::linear(0.9, 0.4, 0.8, 1.0)))
}

/// A soft round glow's art: white, its alpha falling smoothly to the edge, premultiplied by the host
/// at load.
fn soft_disc() -> Image {
    let side = 64u32;
    let mut rgba = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let dx = (x as f64 + 0.5) / side as f64 * 2.0 - 1.0;
            let dy = (y as f64 + 0.5) / side as f64 * 2.0 - 1.0;
            let d = (dx * dx + dy * dy).sqrt().min(1.0);
            let a = (1.0 - d) * (1.0 - d);
            rgba.extend([255, 255, 255, (a * 255.0).round() as u8]);
        }
    }
    Image::new((side, side), rgba).expect("the art's size matches its bytes")
}

/// Where a boulder's lumps sit, how wide they are and how tall, in its art from -1 to 1.
const STONE_LUMPS: [(f64, f64, f64, f64); 11] = [
    (-0.42, -0.38, 0.42, 0.20),
    (0.18, -0.52, 0.36, 0.14),
    (0.52, -0.16, 0.44, 0.18),
    (-0.58, 0.14, 0.34, 0.12),
    (-0.12, -0.02, 0.5, 0.16),
    (0.34, 0.34, 0.38, 0.15),
    (-0.32, 0.46, 0.4, 0.14),
    (0.1, 0.62, 0.26, 0.08),
    (0.68, 0.28, 0.24, 0.07),
    (-0.7, -0.22, 0.22, 0.06),
    (-0.08, -0.7, 0.24, 0.07),
];

/// A boulder's height at (dx, dy), each from -1 to 1 across its art, or none outside it: a low dome
/// with overlapping rounded lumps.
fn stone_height(dx: f64, dy: f64) -> Option<f64> {
    // Wider than tall, its outline wandering with the direction from its middle.
    let (ex, ey) = (dx / 0.96, (dy - 0.14) / 0.74);
    let reach = (ex * ex + ey * ey).sqrt().max(1e-6);
    let (c, s) = (ex / reach, ey / reach);
    let edge = 0.9 + 0.06 * (4.0 * c * c * c - 3.0 * c) + 0.04 * (2.0 * s * c);
    let r = reach / edge;
    if r >= 1.0 {
        return None;
    }
    let dome = (1.0 - r * r).sqrt();
    let mut lumps = 0.0;
    for (x, y, width, tall) in STONE_LUMPS {
        let d = ((dx - x) * (dx - x) + (dy - y) * (dy - y)) / (width * width);
        if d < 1.0 {
            lumps += tall * (1.0 - d) * (1.0 - d);
        }
    }
    Some((0.5 * dome + lumps * dome).clamp(0.0, 1.0))
}

/// A boulder's art, normal map and height map, all [`STONE_SIDE`] square.
pub fn stone_art() -> [Image; 3] {
    let side = STONE_SIDE;
    let at = |x: f64, y: f64| {
        let dx = (x + 0.5) / side as f64 * 2.0 - 1.0;
        let dy = (y + 0.5) / side as f64 * 2.0 - 1.0;
        stone_height(dx, dy)
    };
    let texels = (side * side * 4) as usize;
    let (mut art, mut normal, mut height) = (
        Vec::with_capacity(texels),
        Vec::with_capacity(texels),
        Vec::with_capacity(texels),
    );
    let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    for y in 0..side {
        for x in 0..side {
            let (fx, fy) = (x as f64, y as f64);
            let here = at(fx, fy);
            let h = here.unwrap_or(0.0);
            let slope = |a: Option<f64>, b: Option<f64>| {
                (a.unwrap_or(0.0) - b.unwrap_or(0.0)) * side as f64 / 4.0
            };
            // A normal's y is up, and the art's rows go down.
            let (nx, ny) = (
                -slope(at(fx + 1.0, fy), at(fx - 1.0, fy)),
                slope(at(fx, fy + 1.0), at(fx, fy - 1.0)),
            );
            let length = (nx * nx + ny * ny + 1.0).sqrt();
            let encode = |v: f64| byte(v / length * 0.5 + 0.5);
            let shade = 0.62 + 0.3 * h;
            art.extend([
                byte(shade),
                byte(shade * 0.96),
                byte(shade * 0.9),
                if here.is_some() { 255 } else { 0 },
            ]);
            normal.extend([encode(nx), encode(ny), encode(1.0), 255]);
            height.extend([byte(h), 0, 0, 255]);
        }
    }
    let image = |rgba| Image::new((side, side), rgba).expect("the art's size matches its bytes");
    [image(art), image(normal), image(height)]
}

/// A tuft of fern blades, curved up from its bottom edge.
fn fern_art() -> Image {
    let (w, h) = (48u32, 64u32);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for (lean, reach, width) in [
        (-0.34, 0.92, 2.6),
        (-0.14, 1.0, 3.0),
        (0.1, 0.96, 3.0),
        (0.33, 0.84, 2.4),
    ] {
        for step in 0..600 {
            let t = step as f64 / 600.0;
            let x = w as f64 * (0.5 + lean * t * t);
            let y = h as f64 * (1.0 - reach * t);
            let half = width * (1.0 - t * 0.85);
            let (x0, x1) = ((x - half) as i64, (x + half) as i64 + 1);
            for px in x0..x1 {
                if px >= 0 && px < w as i64 && (y as i64) >= 0 && (y as i64) < h as i64 {
                    let i = 4 * (y as usize * w as usize + px as usize);
                    rgba[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
                }
            }
        }
    }
    Image::new((w, h), rgba).expect("the art's size matches its bytes")
}

/// Makes the level's art and shapes.
pub fn load(gpu: &Gpu, renderer: &mut Renderer) -> Result<(), String> {
    let mut atlas = AtlasBuilder::new(4);
    atlas.add(SOFT, soft_disc());
    atlas.add(FERN, fern_art());
    renderer.load_atlas(gpu, &atlas)?;
    // Its own page, so art without maps skips reading GI's direction.
    let mut stones = AtlasBuilder::new(4);
    let [stone, normal, height] = stone_art();
    stones.add_normal(STONE, stone, normal, Some(height))?;
    renderer.load_atlas(gpu, &stones)?;
    let rock = |top: [f32; 3], bottom: [f32; 3], y0: f32, y1: f32| down(y0, y1, top, bottom);
    let shapes = [
        (
            SKY,
            shape(
                &[
                    (-3000.0, -900.0),
                    (3000.0, -900.0),
                    (3000.0, 900.0),
                    (-3000.0, 900.0),
                ],
                down(-500.0, 300.0, [0.40, 0.55, 0.72], [0.05, 0.10, 0.17]),
            ),
        ),
        (
            FAR_ROCK,
            band(
                -3000.0,
                3000.0,
                900.0,
                |x| 60.0 + 70.0 * rough(x * 0.6, 3.0),
                down(-40.0, 300.0, [0.05, 0.10, 0.15], [0.02, 0.04, 0.07]),
            ),
        ),
        (BACK_WALL_LEFT, back_wall(-1.0)),
        (BACK_WALL_RIGHT, back_wall(1.0)),
        (
            FLOOR,
            band(
                -2600.0,
                2600.0,
                1200.0,
                floor_at,
                rock([0.24, 0.22, 0.22], [0.08, 0.075, 0.095], 140.0, 300.0),
            ),
        ),
        (
            ROOF_LEFT,
            band(
                -2600.0,
                GAP.0,
                -1200.0,
                roof_at,
                rock([0.07, 0.07, 0.10], [0.20, 0.19, 0.22], -320.0, -190.0),
            ),
        ),
        (
            ROOF_RIGHT,
            band(
                GAP.1,
                2600.0,
                -1200.0,
                roof_at,
                rock([0.07, 0.07, 0.10], [0.20, 0.19, 0.22], -320.0, -190.0),
            ),
        ),
        (
            HANGING,
            column(
                -360.0,
                -40.0,
                down(-360.0, -40.0, [0.08, 0.08, 0.11], [0.17, 0.165, 0.20]),
            ),
        ),
        (
            STANDING,
            column(
                300.0,
                70.0,
                down(70.0, 300.0, [0.20, 0.19, 0.21], [0.07, 0.07, 0.09]),
            ),
        ),
        (LEDGE, ledge()),
        (
            PALE_WALL,
            shape(
                &[(0.0, -800.0), (400.0, -800.0), (400.0, 800.0), (0.0, 800.0)],
                Paint::Solid(Color::linear(0.78, 0.76, 0.70, 1.0)),
            ),
        ),
        (CRYSTAL, crystal()),
        (
            CHAIN,
            shape(
                &[(-1.5, -260.0), (1.5, -260.0), (1.5, -14.0), (-1.5, -14.0)],
                Paint::Solid(Color::linear(0.08, 0.08, 0.09, 1.0)),
            ),
        ),
        (
            LANTERN,
            shape(
                &[
                    (-9.0, -14.0),
                    (9.0, -14.0),
                    (12.0, 10.0),
                    (0.0, 18.0),
                    (-12.0, 10.0),
                ],
                Paint::Solid(Color::linear(1.0, 0.8, 0.5, 1.0)),
            ),
        ),
        (
            STEM,
            shape(
                &[(-3.0, 0.0), (3.0, 0.0), (2.0, -30.0), (-2.0, -30.0)],
                down(-30.0, 0.0, [0.5, 0.75, 0.75], [0.12, 0.2, 0.22]),
            ),
        ),
        (FIGURE, figure()),
        (
            AMBER_PANE,
            // Thin, as GI's glass is Beer-Lambert per world unit (`DECISIONS.md`, "3b-GI, glass
            // depth"): 4 wide at alpha 0.1 passes about two thirds of its red and under half of
            // its blue.
            shape(
                &[(-2.0, -80.0), (2.0, -80.0), (2.0, 80.0), (-2.0, 80.0)],
                Paint::Solid(Color::linear(1.0, 0.2, 0.15, 0.1)),
            ),
        ),
        (
            NEAR_ROCK,
            band(
                -3000.0,
                3000.0,
                1000.0,
                |x| 292.0 + 34.0 * rough(x * 1.4, 5.5),
                Paint::Solid(Color::linear(0.006, 0.008, 0.014, 1.0)),
            ),
        ),
    ];
    for (id, s) in shapes {
        renderer.add_shape(gpu, id, s)?;
    }
    Ok(())
}

/// The far group's layers: the sky and the far rock.
pub fn far_layers() -> std::ops::RangeInclusive<i32> {
    SKY_LAYER..=FAR_LAYER
}

/// The level's depth: a blurred far group, the cavern, and a blurred near group.
pub fn groups() -> Vec<LayerGroup> {
    let mut far = LayerGroup::new(SKY_LAYER..=FAR_LAYER);
    far.parallax = (0.35, 0.35);
    far.scale = 0.5;
    far.blur = 2.5;
    far.bloom = 0.0;
    let mut cavern = LayerGroup::new(-50..=50);
    // Ambient occlusion from GI's field (3b-GI M8): a strength chosen for this level by eye.
    cavern.ambient_occlusion.strength = 0.6;
    let mut near = LayerGroup::new(NEAR_LAYER..=NEAR_LAYER);
    near.parallax = (1.45, 1.15);
    near.blur = 3.0;
    near.bloom = 0.0;
    vec![far, cavern, near]
}

/// GI over the cavern group, at `preset`.
pub fn gi(preset: GiPreset) -> Gi {
    Gi {
        preset,
        domains: vec![GiDomain::group(1..=1)],
        bounce: 1.0,
        rim: engine_render::gi::GI_RIM,
        disc_budget: engine_render::gi::GI_DISC_BUDGET,
        elevation: engine_render::gi::GI_ELEVATION,
        height_scale: engine_render::gi::GI_HEIGHT_SCALE,
        sky: GiSky::Above,
    }
}

/// The level's fixed things.
struct Build<'a> {
    scene: &'a mut Scene,
}

impl Build<'_> {
    fn mesh(&mut self, layer: i32, mesh: MeshId, at: (f64, f64), node: Option<GiNode>) -> NodeId {
        let visual = Visual::Mesh {
            mesh,
            tint: Color::WHITE,
        };
        let handle = self
            .scene
            .add(Pass::World, None, layer, visual, Transform::at(at.0, at.1));
        self.scene.set_gi(handle, node).expect("a valid GI node");
        handle
    }

    /// A soft glow of `size` around `at`, its own light, not lit by anything.
    fn glow(&mut self, at: (f64, f64), size: f64, color: [f32; 3]) {
        let visual = Visual::Sprite(Sprite {
            texture: SOFT,
            source: Rect {
                x: 0.0,
                y: 0.0,
                width: 64.0,
                height: 64.0,
            },
            size: (size, size),
            anchor: (0.5, 0.5),
            tint: Color::glow(color[0], color[1], color[2]),
        });
        let node = self.scene.add(
            Pass::World,
            None,
            PROP_LAYER,
            visual,
            Transform::at(at.0, at.1),
        );
        self.scene.set_lit(node, 0.0);
    }

    /// A fungus: a stem and a glowing cap.
    fn fungus(&mut self, x: f64, scale: f64) {
        let y = floor_at(x) + 2.0;
        let visual = Visual::Mesh {
            mesh: STEM,
            tint: Color::WHITE,
        };
        let at = Transform {
            translation: (x, y),
            scale: (scale, scale),
            ..Transform::IDENTITY
        };
        let stem = self.scene.add(Pass::World, None, PROP_LAYER, visual, at);
        self.scene
            .set_gi(stem, Some(GiNode::none()))
            .expect("a valid GI node");
        self.glow((x, y - 34.0 * scale), 30.0 * scale, [0.13, 0.62, 0.52]);
    }

    fn stone(&mut self, x: f64, size: f64) {
        let side = STONE_SIDE as f64;
        let visual = Visual::Sprite(Sprite {
            texture: STONE,
            source: Rect {
                x: 0.0,
                y: 0.0,
                width: side,
                height: side,
            },
            size: (size, size),
            anchor: (0.5, 1.0),
            tint: Color::WHITE,
        });
        // Behind the rock, which hides its foot: art over rock would take the rock's rim and dark.
        let at = Transform::at(x, floor_at(x) + size * 0.2);
        let node = self.scene.add(Pass::World, None, STONE_LAYER, visual, at);
        self.scene
            .set_gi(node, Some(GiNode::none()))
            .expect("a valid GI node");
    }

    fn fern(&mut self, x: f64, size: f64, tint: Color) {
        let visual = Visual::Sprite(Sprite {
            texture: FERN,
            source: Rect {
                x: 0.0,
                y: 0.0,
                width: 48.0,
                height: 64.0,
            },
            size: (size * 0.75, size),
            anchor: (0.5, 1.0),
            tint,
        });
        let at = Transform::at(x, floor_at(x) + 3.0);
        let node = self.scene.add(Pass::World, None, FERN_LAYER, visual, at);
        self.scene
            .set_gi(node, Some(GiNode::none()))
            .expect("a valid GI node");
        self.scene
            .set_sway(node, Some(Sway::new(5.0, 0.35, 240.0)))
            .expect("a valid sway");
    }
}

/// Each firefly's middle: the open air, clear of the columns and the slab by more than its drift.
const FIREFLY_HOMES: [(f64, f64); 9] = [
    (-820.0, 50.0),
    (-640.0, 90.0),
    (-470.0, 30.0),
    (-150.0, 60.0),
    (90.0, -90.0),
    (225.0, 105.0),
    (515.0, 20.0),
    (640.0, -60.0),
    (560.0, 95.0),
];

/// A firefly's place at `time`: each drifts on its own small loop.
pub fn firefly_at(k: usize, time: f64) -> (f64, f64) {
    let kf = k as f64;
    let (cx, cy) = FIREFLY_HOMES[k];
    let (t, u) = (
        time * (0.31 + 0.04 * kf) + kf,
        time * (0.23 + 0.03 * kf) + 2.0 * kf,
    );
    (cx + 46.0 * math::sin(t), cy + 26.0 * math::sin(u))
}

/// How many fireflies there are.
pub const FIREFLIES: usize = FIREFLY_HOMES.len();

/// The level at `time`, seen from `center`.
pub fn level(center: (f64, f64), zoom: f64, time: f64) -> Scene {
    let mut scene = Scene::default();
    scene.teleport_view(View::new(center, zoom));
    scene.teleport_time(time);
    // The cavern's ambient is the sky's colour: GI lets it in only where the sky can be seen.
    let sky = Color::linear(0.55, 0.78, 1.05, 1.0);
    scene
        .teleport_lighting(vec![LightRange::new(-50..=50, sky)])
        .expect("a valid range");
    let haze = Fog {
        color: Color::linear(0.05, 0.11, 0.17, 1.0),
        heights: (-200.0, 300.0),
        amounts: (0.2, 0.75),
        desaturate: 0.3,
        densities: (0.0, 0.0),
        ..Fog::NONE
    };
    // Mist pooling low in the cavern (3b-GI M9): a GI medium that dims the light crossing it and
    // glows where it's lit, as fog on art does. Native only: the web doesn't light fog yet, and a
    // fixed colour would grey the dark rock.
    let mist = Fog {
        color: Color::linear(0.7, 0.75, 0.8, 1.0),
        heights: (40.0, 190.0),
        amounts: (0.0, 0.25),
        desaturate: 0.1,
        densities: (0.0, 0.004),
        ..Fog::NONE
    };
    let mut fog = vec![FogRange::new(SKY_LAYER..=FAR_LAYER, haze)];
    if NATIVE_MEDIA {
        // Behind the floor rock and the props, so the figure, the crystal and the ferns stay clear.
        fog.push(FogRange::new(-50..=-1, mist));
    }
    scene.teleport_fog(fog).expect("valid fog");
    scene
        .teleport_bloom(Bloom::new(0.42, 1.1))
        .expect("valid bloom");
    scene
        .teleport_finish(Finish {
            exposure: 0.15,
            tone_map: true,
            dither: true,
            grade: None,
            vignette: Some(Vignette {
                strength: 0.4,
                radius: 0.72,
                softness: 0.5,
                color: Color::BLACK,
            }),
        })
        .expect("a valid finish");

    let mut b = Build { scene: &mut scene };
    // The far group.
    b.mesh(SKY_LAYER, SKY, (0.0, 0.0), None);
    b.mesh(FAR_LAYER, FAR_ROCK, (0.0, 0.0), None);
    // The cavern: what it's lit on, and what occludes and reflects.
    b.mesh(
        BACK_WALL_LAYER,
        BACK_WALL_LEFT,
        (0.0, 0.0),
        Some(GiNode::none()),
    );
    b.mesh(
        BACK_WALL_LAYER,
        BACK_WALL_RIGHT,
        (0.0, 0.0),
        Some(GiNode::none()),
    );
    b.mesh(ROCK_LAYER, FLOOR, (0.0, 0.0), None);
    b.mesh(ROCK_LAYER, ROOF_LEFT, (0.0, 0.0), None);
    b.mesh(ROCK_LAYER, ROOF_RIGHT, (0.0, 0.0), None);
    for x in COLUMNS {
        b.mesh(COLUMN_LAYER, HANGING, (x, 0.0), None);
        b.mesh(COLUMN_LAYER, STANDING, (x, 0.0), None);
    }
    b.mesh(ROCK_LAYER, LEDGE, (130.0, 20.0), None);
    b.mesh(ROCK_LAYER, PALE_WALL, (PALE_WALL_AT, 0.0), None);

    // The crystal: an emitter, its light reddening the pale wall beside it.
    let crystal_y = floor_at(CRYSTAL_AT) + 4.0;
    let glow = Color::linear(3.2, 0.5, 2.2, 1.0);
    let crystal = b.mesh(
        PROP_LAYER,
        CRYSTAL,
        (CRYSTAL_AT, crystal_y),
        Some(GiNode::emitter(glow)),
    );
    // A halo round it (3b-GI M8); its emitter color is what GI sees.
    let halo = Glow::new(Color::linear(1.2, 0.25, 0.9, 1.0), 14.0);
    b.scene.set_glow(crystal, Some(halo)).expect("a valid glow");

    // The lantern: a chain, its lit glass and a point light.
    let top = (LANTERN_AT.0, LANTERN_AT.1);
    b.mesh(PROP_LAYER, CHAIN, top, Some(GiNode::none()));
    let lantern = Visual::Mesh {
        mesh: LANTERN,
        tint: Color::linear(3.2, 2.1, 0.9, 1.0),
    };
    let handle = b.scene.add(
        Pass::World,
        None,
        PROP_LAYER,
        lantern,
        Transform::at(top.0, top.1),
    );
    b.scene
        .set_gi(handle, Some(GiNode::none()))
        .expect("a valid GI node");
    b.scene.set_lit(handle, 0.0);
    // Its smoke, drifting up and left: a wisp of GI medium dimming the light above it (3b-GI M9).
    // GI takes a medium's coverage per world unit, so the medium node is faint; a second, denser
    // sprite that takes no part in GI is what the eye sees.
    let wisp = |alpha: f32| {
        Visual::Sprite(Sprite {
            texture: SOFT,
            source: Rect {
                x: 0.0,
                y: 0.0,
                width: 64.0,
                height: 64.0,
            },
            size: (50.0, 96.0),
            anchor: (0.5, 0.5),
            tint: Color::linear(0.85, 0.83, 0.8, alpha),
        })
    };
    let at = Transform {
        translation: (top.0 - 34.0, top.1 - 64.0),
        rotation: -0.5,
        scale: (1.0, 1.0),
    };
    let medium = b.scene.add(Pass::World, None, PROP_LAYER, wisp(0.02), at);
    b.scene
        .set_gi(
            medium,
            Some(GiNode::medium(Color::linear(0.6, 0.6, 0.62, 1.0))),
        )
        .expect("a valid GI node");
    let seen = b.scene.add(Pass::World, None, PROP_LAYER, wisp(0.5), at);
    b.scene
        .set_gi(seen, Some(GiNode::none()))
        .expect("a valid GI node");
    // A crimson pane right of it, tinting the light that passes (3b-GI M9).
    let pane = b.mesh(
        PROP_LAYER,
        AMBER_PANE,
        PANE_AT,
        Some(GiNode::occluder(
            engine_render::gi::Occlusion::Transmittance,
        )),
    );
    b.scene.set_lit(pane, 0.6);
    // A dusty beam from it down across the pane: dust lit by GI's light, bright by the lantern and
    // reddened and dimmed past the pane (3b-GI M9). Native only: on the web a light ray still
    // emits, and this one would flood the room.
    let beam = Ray {
        length: 460.0,
        widths: (24.0, 150.0),
        softness: 0.8,
        color: Color::linear(0.9, 0.85, 0.75, 1.0),
        dust: 0.35,
        dust_scale: 40.0,
        speed: 6.0,
        density: 0.003,
    };
    let down_right = Transform {
        translation: (top.0, top.1 + 12.0),
        rotation: 0.45,
        scale: (1.0, 1.0),
    };
    if NATIVE_MEDIA {
        b.scene.add(
            Pass::World,
            None,
            PROP_LAYER,
            Visual::Light(Light::Ray(beam)),
            down_right,
        );
    }
    let warm = Color::linear(3.4, 2.1, 0.95, 1.0);
    let light = Visual::Light(Light::Point(PointLight::new(warm, 520.0, 74.0)));
    b.scene.add(
        Pass::World,
        None,
        PROP_LAYER,
        light,
        Transform::at(top.0, top.1 + 2.0),
    );

    // The fungi.
    for (x, scale) in [
        (-880.0, 1.3),
        (-845.0, 0.8),
        (-210.0, 1.0),
        (-180.0, 1.4),
        (-150.0, 0.75),
        (250.0, 1.1),
        (285.0, 0.8),
        (520.0, 1.2),
        (555.0, 0.8),
    ] {
        b.fungus(x, scale);
    }

    // Boulders with normal and height maps, lit by GI's direction.
    for (x, size) in [
        (-735.0, 118.0),
        (-455.0, 88.0),
        (-250.0, 104.0),
        (135.0, 92.0),
        (420.0, 112.0),
        (725.0, 96.0),
    ] {
        b.stone(x, size);
    }

    // The ferns, lit like everything else, and not in GI.
    for k in 0..28 {
        let kf = k as f64;
        let x = -1000.0 + 72.0 * kf + 22.0 * math::sin(kf * 2.4);
        if (x - CRYSTAL_AT).abs() < 60.0 || (x - FIGURE_AT).abs() < 46.0 || x > PALE_WALL_AT - 8.0 {
            continue;
        }
        let shade = 0.62 + 0.22 * math::sin(kf * 1.3);
        let tint = Color::linear(
            0.42 * shade as f32,
            0.62 * shade as f32,
            0.46 * shade as f32,
            1.0,
        );
        b.fern(x, 42.0 + 22.0 * (0.5 + 0.5 * math::sin(kf * 3.1)), tint);
    }

    // The traveller, under the gap.
    let figure_x = FIGURE_AT;
    let body = Visual::Mesh {
        mesh: FIGURE,
        tint: Color::WHITE,
    };
    let at = Transform::at(figure_x, floor_at(figure_x) + 2.0);
    let node = b.scene.add(Pass::World, None, FIGURE_LAYER, body, at);
    b.scene
        .set_gi(node, Some(GiNode::none()))
        .expect("a valid GI node");
    // A pale outline, so the dark cloak reads against the shaft (3b-GI M8).
    let outline = Outline::new(Color::linear(0.55, 0.68, 0.75, 1.0), 1.5);
    b.scene
        .set_outline(node, Some(outline))
        .expect("a valid outline");

    // Dusty light down through the gap: a shaft in the air, and shape light where it lands.
    let shaft = Ray {
        length: 860.0,
        widths: (GAP.1 - GAP.0 - 10.0, 430.0),
        softness: 0.9,
        color: Color::linear(0.15, 0.2, 0.26, 1.0),
        dust: 0.22,
        dust_scale: 70.0,
        speed: 8.0,
        density: 0.0,
    };
    let across = Transform {
        translation: ((GAP.0 + GAP.1) / 2.0 - 40.0, -560.0),
        rotation: std::f64::consts::FRAC_PI_2 - 0.09,
        scale: (1.0, 1.0),
    };
    b.scene
        .add(Pass::World, None, PROP_LAYER, Visual::Ray(shaft), across);

    // The fireflies: moving point lights, each with a small glow.
    for k in 0..FIREFLIES {
        let at = firefly_at(k, time);
        let green = Color::linear(0.95, 1.5, 0.5, 1.0);
        let light = Visual::Light(Light::Point(PointLight::new(green, 90.0, 12.0)));
        b.scene.add(
            Pass::World,
            None,
            PROP_LAYER,
            light,
            Transform::at(at.0, at.1),
        );
        b.glow(at, 12.0, [2.6, 3.4, 1.2]);
    }

    // Dark rock near the camera, framing the bottom.
    b.mesh(NEAR_LAYER, NEAR_ROCK, (0.0, 0.0), None);
    scene
}
