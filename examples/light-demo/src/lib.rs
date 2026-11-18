//! Track O shown (`DECISIONS.md`, 2026-11-17 and 2026-11-18, "Track O, light as gameplay" through
//! "Track O's demo document"): small side-on scenes drawn in code, one panel set a step.
//!
//! - **O1:** a rig scaled 0.2 holding a lantern meant to reach 150 world units, the scene
//!   `examples/debug-view` draws (its "before" comes from debug-view at the commit before O1).
//! - **O2:** the light query: dots over a dusk meadow lit by the wanderer's lantern and a blue
//!   lamp, coloured by which lights the query says reach each one.
//! - **O3:** paper folds standing where the lantern's light on them reaches lanternfold's glow
//!   threshold, for a full lantern and a spent one.
//! - **O4:** a glowing street lamp (an `engine_glue::Glowing` entity) at full glow, dimmed, and
//!   out.
//! - **O5:** paper cards under the lantern, plain and warming where lit.

use engine_ecs::world::World;
use engine_extract::Placed;
use engine_glue::{GlowSync, Glowing};
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::image::Image;
use engine_render::light::{Light, LightRange, LightResponse, PointLight, point_light_sample};
use engine_render::probe::{LightArea, LightProbe, LightReading, luminance};
use engine_render::renderer::Renderer;
use engine_render::scene::{MeshId, NodeId, Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::shapes::{Paint, Part, Path, Shape};
use engine_render::transform::Transform;

/// Every shot's size, and the world it views.
pub const SIZE: (u32, u32) = (960, 540);
const VIEWPORT: (f64, f64) = (960.0, 540.0);

const PAPER: TextureId = TextureId(1);
const WANDERER: TextureId = TextureId(2);
const LANTERN: TextureId = TextureId(3);
const FOLD: TextureId = TextureId(4);
const LAMP: TextureId = TextureId(5);
const GROUND: MeshId = MeshId(1);
const DOT: MeshId = MeshId(2);
const POST: MeshId = MeshId(3);
const WALL: MeshId = MeshId(4);

/// The meadow's top.
const FLOOR: f64 = 440.0;
/// The layer everything stands on (one ambient range, no layer groups).
const LAYER: i32 = 3;

/// The dusk behind everything.
fn clear() -> Color {
    Color::srgb8(38, 44, 72, 255)
}

/// An image `w`×`h` painted by `texel`, which gives each texel's sRGB colour and alpha.
fn painted(w: u32, h: u32, texel: impl Fn(u32, u32) -> [u8; 4]) -> Image {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            rgba.extend(texel(x, y));
        }
    }
    Image::new((w, h), rgba).expect("a painted image")
}

/// The scenes' art, made in code: a cream paper card with an ink edge, the wanderer (as
/// debug-view paints it), a lantern, a fold of paper with a crease, and a street lamp's glass.
fn art() -> AtlasBuilder {
    let mut atlas = AtlasBuilder::new(0);
    atlas.add(
        PAPER,
        painted(50, 80, |x, y| {
            let edge = x == 0 || y == 0 || x == 49 || y == 79;
            if edge {
                [58, 44, 40, 255]
            } else {
                [236, 224, 196, 255]
            }
        }),
    );
    atlas.add(
        WANDERER,
        painted(14, 30, |x, y| {
            let (dx, dy) = (x as i32 * 2 - 13, y as i32 * 2 - 7);
            let face = dx * dx + dy * dy <= 30;
            let hood = y < 10 && (dx * dx + dy * dy <= 64);
            let cloak = y >= 7 && (1..=12).contains(&x) && (y >= 12 || (2..=11).contains(&x));
            if face {
                [238, 214, 188, 255]
            } else if hood || cloak {
                [44, 92, 104, 255]
            } else {
                [0, 0, 0, 0]
            }
        }),
    );
    atlas.add(
        LANTERN,
        painted(8, 10, |x, y| {
            let frame = x == 0 || x == 7 || y == 0 || y == 9 || y == 1;
            if frame {
                [40, 30, 26, 255]
            } else {
                [255, 196, 96, 255]
            }
        }),
    );
    atlas.add(
        FOLD,
        painted(24, 16, |x, y| {
            let edge = x == 0 || y == 0 || x == 23 || y == 15;
            let crease = x == 12;
            if edge || crease {
                [70, 54, 46, 255]
            } else {
                [232, 220, 190, 255]
            }
        }),
    );
    atlas.add(
        LAMP,
        painted(10, 14, |x, y| {
            let frame = x == 0 || x == 9 || y == 0 || y == 13 || y == 1;
            if frame {
                [30, 34, 40, 255]
            } else {
                [190, 220, 255, 255]
            }
        }),
    );
    atlas
}

fn shapes() -> [(MeshId, Shape); 4] {
    let fill = |path, color| Shape {
        parts: vec![Part::fill(path, Paint::Solid(color))],
        pen: None,
    };
    [
        (
            GROUND,
            fill(
                Path::rect(0.0, FLOOR as f32, 960.0, 540.0 - FLOOR as f32),
                Color::srgb8(70, 62, 52, 255),
            ),
        ),
        (DOT, fill(Path::circle(0.0, 0.0, 7.0), Color::WHITE)),
        (
            POST,
            fill(
                Path::rect(-4.0, 0.0, 8.0, 150.0),
                Color::srgb8(48, 44, 46, 255),
            ),
        ),
        // A pale plaster wall behind, so the lights' pools read on it.
        (
            WALL,
            fill(
                Path::rect(0.0, 0.0, 960.0, FLOOR as f32),
                Color::srgb8(150, 146, 156, 255),
            ),
        ),
    ]
}

fn sprite(texture: TextureId, texels: (f64, f64), size: (f64, f64), anchor: (f64, f64)) -> Visual {
    Visual::Sprite(Sprite {
        texture,
        source: rect(0.0, 0.0, texels.0, texels.1),
        size,
        anchor,
        tint: Color::WHITE,
    })
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x,
        y,
        width,
        height,
    }
}

/// A scene viewing the 960 by 540 world at dusk, with the meadow and a plaster wall behind it drawn.
fn stage() -> Scene {
    let mut scene = Scene::default();
    scene.teleport_view(View::new((480.0, 270.0), 1.0));
    let ambient = Color::linear(0.32, 0.34, 0.46, 1.0);
    scene
        .teleport_lighting(vec![LightRange::new(-10..=10, ambient)])
        .expect("one ambient range");
    let ground = Visual::Mesh {
        mesh: GROUND,
        tint: Color::WHITE,
    };
    scene.add(Pass::World, None, 0, ground, Transform::IDENTITY);
    let wall = Visual::Mesh {
        mesh: WALL,
        tint: Color::WHITE,
    };
    scene.add(Pass::World, None, 0, wall, Transform::IDENTITY);
    scene
}

/// The lantern's light: warm, reaching `reach` world units with a core of `core`.
fn lantern_light(reach: f64, core: f64, brightness: f32) -> PointLight {
    let k = brightness;
    PointLight::new(Color::linear(1.6 * k, 1.1 * k, 0.55 * k, 1.0), reach, core)
}

/// The wanderer standing on the meadow at `x`, 40 by 64, holding a lantern with `light`; the
/// lantern's light node.
fn wanderer(scene: &mut Scene, x: f64, light: PointLight) -> NodeId {
    let figure = sprite(WANDERER, (14.0, 30.0), (40.0, 64.0), (0.5, 1.0));
    let figure = scene.add(Pass::World, None, LAYER, figure, Transform::at(x, FLOOR));
    let art = sprite(LANTERN, (8.0, 10.0), (10.0, 12.0), (0.5, 0.5));
    let lamp = scene.add(
        Pass::World,
        Some(figure),
        LAYER,
        art,
        Transform::at(22.0, -30.0),
    );
    scene.set_lit(lamp, 0.0);
    scene.add(
        Pass::World,
        Some(figure),
        LAYER,
        Visual::Light(Light::Point(light)),
        Transform::at(22.0, -30.0),
    )
}

/// O1: the scene debug-view's `lantern` draws (track O step 1): the wanderer as a rig at scale
/// 0.2 (its art 200 by 320 rig units, so 40 by 64 on screen), its lantern reaching 150 world
/// units with a core of 40, now in world units whatever the rig's scale.
fn scaled_lantern() -> Scene {
    let mut scene = stage();
    let rig = scene.add(
        Pass::World,
        None,
        LAYER,
        Visual::Group,
        Transform {
            translation: (640.0, FLOOR),
            rotation: 0.0,
            scale: (0.2, 0.2),
        },
    );
    let figure = sprite(WANDERER, (14.0, 30.0), (200.0, 320.0), (0.5, 1.0));
    scene.add(Pass::World, Some(rig), LAYER, figure, Transform::IDENTITY);
    let art = sprite(LANTERN, (8.0, 10.0), (50.0, 60.0), (0.5, 0.5));
    let lamp = scene.add(
        Pass::World,
        Some(rig),
        LAYER,
        art,
        Transform::at(110.0, -150.0),
    );
    scene.set_lit(lamp, 0.0);
    let light = PointLight::new(Color::linear(1.6, 1.1, 0.55, 1.0), 150.0, 40.0);
    scene.add(
        Pass::World,
        Some(rig),
        LAYER,
        Visual::Light(Light::Point(light)),
        Transform::at(110.0, -150.0),
    );
    scene
}

/// The share of `node`'s light in `reading`, as luminance; 0 if it didn't reach.
fn share(reading: &LightReading, node: NodeId) -> f32 {
    reading
        .lights
        .iter()
        .find(|l| l.node == node)
        .map_or(0.0, |l| l.luminance)
}

/// The light a dot needs from a light to count as reached by it, in luminance.
const REACHED: f32 = 0.08;

/// O2: the wanderer's lantern on the left and a blue street lamp on the right over the meadow;
/// with `dots`, a grid of dots each coloured by which lights the light query says reach it at
/// least [`REACHED`]: amber the lantern, blue the lamp, white both, dark neither. Every dot's
/// reading goes to `notice`.
fn query(dots: bool, notice: &mut dyn FnMut(String)) -> Scene {
    let mut scene = stage();
    let lantern = wanderer(&mut scene, 260.0, lantern_light(300.0, 60.0, 1.0));
    let post = Visual::Mesh {
        mesh: POST,
        tint: Color::WHITE,
    };
    scene.add(
        Pass::World,
        None,
        LAYER,
        post,
        Transform::at(500.0, FLOOR - 150.0),
    );
    let glass = sprite(LAMP, (10.0, 14.0), (20.0, 28.0), (0.5, 1.0));
    let glass = scene.add(
        Pass::World,
        None,
        LAYER,
        glass,
        Transform::at(500.0, FLOOR - 150.0),
    );
    scene.set_lit(glass, 0.0);
    let blue = PointLight::new(Color::linear(0.5, 0.8, 1.6, 1.0), 260.0, 50.0);
    let lamp = scene.add(
        Pass::World,
        Some(glass),
        LAYER,
        Visual::Light(Light::Point(blue)),
        Transform::at(0.0, -14.0),
    );
    if dots {
        let probe = LightProbe::new(&scene.frame(1.0, VIEWPORT), &[]);
        for row in 0..4 {
            for col in 0..15 {
                let at = (60.0 + col as f64 * 60.0, 90.0 + row as f64 * 80.0);
                let reading = probe.at(LAYER, LightArea::Point(at));
                let (a, b) = (share(&reading, lantern), share(&reading, lamp));
                let tint = match (a >= REACHED, b >= REACHED) {
                    (true, true) => Color::srgb8(255, 255, 255, 255),
                    (true, false) => Color::srgb8(255, 170, 60, 255),
                    (false, true) => Color::srgb8(90, 170, 255, 255),
                    (false, false) => Color::srgb8(160, 160, 172, 255),
                };
                notice(format!(
                    "query: ({}, {}) total {:.3}, lantern {a:.3}, lamp {b:.3}",
                    at.0, at.1, reading.luminance
                ));
                let dot = scene.add(
                    Pass::World,
                    None,
                    LAYER + 1,
                    Visual::Mesh { mesh: DOT, tint },
                    Transform::at(at.0, at.1),
                );
                scene.set_lit(dot, 0.0);
            }
        }
    }
    scene
}

/// The folds' lantern light at full charge; spent, it burns at 35% and reaches 84% as far, as
/// lanternfold's spent lantern does (`SPENT_LIGHT`, the radius's 0.75 + 0.25 × burn).
fn fold_lantern(full: bool) -> PointLight {
    if full {
        lantern_light(520.0, 110.0, 1.0)
    } else {
        lantern_light(520.0 * 0.8375, 110.0, 0.35)
    }
}

/// The folds' threshold, as lanternfold sets it (track O step 3): a full lantern's light at its
/// glow radius, 300 world units.
fn glow_threshold() -> f32 {
    luminance(point_light_sample(&fold_lantern(true), (0.0, 0.0), 0.0, (300.0, 0.0)).color)
}

/// Where the folds stand: their boxes once unfolded, 72 by 96 on the meadow.
const FOLDS: [f64; 3] = [300.0, 480.0, 660.0];

/// O3: the wanderer at x 180 with a full or spent lantern, and three folds of paper; each stands
/// where the light query's lantern share on its unfolded box is at least the glow threshold, and
/// lies folded flat otherwise. Each fold's reading goes to `notice`.
fn folds(full: bool, notice: &mut dyn FnMut(String)) -> Scene {
    let mut scene = stage();
    let lantern = wanderer(&mut scene, 180.0, fold_lantern(full));
    let probe = LightProbe::new(&scene.frame(1.0, VIEWPORT), &[]);
    let threshold = glow_threshold();
    let name = if full { "full" } else { "spent" };
    for x in FOLDS {
        let unfolded = rect(x, FLOOR - 96.0, 72.0, 96.0);
        let light = share(&probe.at(LAYER, LightArea::Box(unfolded)), lantern);
        let up = light >= threshold;
        notice(format!(
            "folds {name}: fold at x {x}: lantern {light:.4} against {threshold:.4}, {}",
            if up { "standing" } else { "folded" }
        ));
        let size = if up { (72.0, 96.0) } else { (72.0, 8.0) };
        let card = sprite(FOLD, (24.0, 16.0), size, (0.0, 1.0));
        scene.add(Pass::World, None, LAYER, card, Transform::at(x, FLOOR));
    }
    scene
}

/// O4: a street lamp on its post, its glass an `engine_glue::Glowing` prop (its art unlit, its
/// light on it), drawn through `GlowSync` at `glow`; paper cards beside it show its light.
fn glowing(glow: f32) -> Scene {
    let mut scene = stage();
    for x in [340.0, 544.0] {
        let card = sprite(PAPER, (50.0, 80.0), (96.0, 72.0), (0.0, 1.0));
        scene.add(Pass::World, None, LAYER, card, Transform::at(x, FLOOR));
    }
    let post = Visual::Mesh {
        mesh: POST,
        tint: Color::WHITE,
    };
    scene.add(
        Pass::World,
        None,
        LAYER,
        post,
        Transform::at(480.0, FLOOR - 150.0),
    );
    let mut world = World::new();
    let mut sync = GlowSync::new(&mut world);
    let glass = sprite(LAMP, (10.0, 14.0), (20.0, 28.0), (0.5, 1.0));
    let light = PointLight::new(Color::linear(0.5, 0.85, 2.0, 1.0), 280.0, 60.0);
    let mut lamp = Glowing::new(Pass::World, LAYER, glass, light).light_at((0.0, -14.0));
    lamp.glow = glow;
    world.spawn((Placed(Transform::at(480.0, FLOOR - 150.0)), lamp));
    sync.run(&mut world, &mut scene);
    scene
}

/// The paper's response in O5: warm amber, strongly.
fn warm() -> LightResponse {
    LightResponse {
        color: Color::linear(1.0, 0.45, 0.12, 1.0),
        strength: 3.0,
    }
}

/// O5: a row of paper cards hung on the wall above the wanderer's lantern, plain, or `warming` where lit.
fn paper(warming: bool) -> Scene {
    let mut scene = stage();
    for i in 0..7 {
        let x = 90.0 + i as f64 * 112.0;
        let card = sprite(PAPER, (50.0, 80.0), (100.0, 160.0), (0.0, 1.0));
        let node = scene.add(
            Pass::World,
            None,
            LAYER - 1,
            card,
            Transform::at(x, FLOOR - 80.0),
        );
        if warming {
            scene
                .set_light_response(node, Some(warm()))
                .expect("a valid response");
        }
    }
    wanderer(&mut scene, 470.0, lantern_light(300.0, 60.0, 1.0));
    scene
}

/// Draws `scene` and reads it back.
async fn draw(gpu: &Gpu, renderer: &mut Renderer, scene: &Scene) -> Result<Vec<u8>, String> {
    let target = Target::new(gpu, SIZE);
    renderer.render(gpu, &scene.frame(1.0, VIEWPORT), VIEWPORT, &target, clear());
    read_rgba(gpu, &target).await
}

/// The shots' names, in order.
pub const SHOTS: [&str; 10] = [
    "o1-scaled-lantern",
    "o2-query-off",
    "o2-query-on",
    "o3-folds-full",
    "o3-folds-spent",
    "o4-glow-full",
    "o4-glow-dim",
    "o4-glow-out",
    "o5-paper-plain",
    "o5-paper-warming",
];

/// Every shot ([`SHOTS`]), each passed to `each` as `(name, rgba)` at [`SIZE`]; `notice` gets
/// the device's tier, the query's readings and the folds' readings.
pub async fn shots(
    gpu: &Gpu,
    mut each: impl FnMut(String, Vec<u8>) -> Result<(), String>,
    mut notice: impl FnMut(String),
) -> Result<(), String> {
    notice(format!("tier {:?}", gpu.tier()));
    let mut renderer = Renderer::with_samples(gpu, 4)?;
    renderer.load_atlas(gpu, &art())?;
    for (id, shape) in shapes() {
        renderer.add_shape(gpu, id, shape)?;
    }
    let mut quiet = |_: String| {};
    let scenes = [
        scaled_lantern(),
        query(false, &mut quiet),
        query(true, &mut notice),
        folds(true, &mut notice),
        folds(false, &mut notice),
        glowing(1.0),
        glowing(0.35),
        glowing(0.0),
        paper(false),
        paper(true),
    ];
    for (name, scene) in SHOTS.iter().zip(&scenes) {
        each(name.to_string(), draw(gpu, &mut renderer, scene).await?)?;
    }
    Ok(())
}

/// A shot as PNG bytes.
pub fn png(rgba: Vec<u8>) -> Result<Vec<u8>, String> {
    Image::new(SIZE, rgba)?.encode_png()
}
