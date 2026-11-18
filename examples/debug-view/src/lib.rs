//! Track A shown (`DECISIONS.md`, 2026-11-17, "Storybook-family engine tracks" through "Track A
//! step 5"): a small side-on scene drawn in code, with the debug overlay off and on, the
//! drawn-versus-solid lint on lanternfold's 80-unit step slip, a scaled rig's lantern (the
//! light-size bug of Nov 17, fixed by track O step 1) seen through the overlay, and F4 to F6's
//! pause, frame-step and slow motion as strips of frames.
//!
//! Everything here needs the `debug-view` feature; without it the crate is empty.

#![cfg(feature = "debug-view")]

use engine_core::camera::{Bounds, Region};
use engine_core::vec::IVec2;
use engine_glue::debug_shapes;
use engine_host::{Config, Game, GraphicsConfig, Runner};
use engine_physics::{Aabb, Actor, GroundLine, SlopeTile, SolidBox, Solids, TileMap};
use engine_platform::input::{ActionMap, InputEvent, InputFrame, Key};
use engine_platform::viewport::{Fit, Viewport};
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::debug::{DebugKind, DebugShape, camera_shapes};
use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::image::Image;
use engine_render::light::{Light, LightRange, PointLight};
use engine_render::lint::{LintSettings, LintSpec};
use engine_render::renderer::Renderer;
use engine_render::scene::{MeshId, NodeId, Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::shapes::{Paint, Part, Path, Shape};
use engine_render::transform::Transform;
use engine_testkit::clock::FakeClock;

/// Each shot's size.
pub const SIZE: (u32, u32) = (960, 540);
const VIEWPORT: (f64, f64) = (960.0, 540.0);
/// A frame of a strip, and the strip of four.
pub const FRAME: (u32, u32) = (480, 270);
pub const STRIP: (u32, u32) = (4 * FRAME.0, FRAME.1);

const PAPER: TextureId = TextureId(1);
const WANDERER: TextureId = TextureId(2);
const BEETLE: TextureId = TextureId(3);
const LANTERN: TextureId = TextureId(4);
const GROUND: MeshId = MeshId(1);
const BLOCK: MeshId = MeshId(2);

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

/// The scene's art, made in code: a cream paper card with an ink edge, the wanderer (a cloaked
/// figure with a pale face), a beetle (a dark shell) and a lantern (amber glass in a dark frame).
fn art() -> AtlasBuilder {
    let mut atlas = AtlasBuilder::new(0);
    atlas.add(
        PAPER,
        painted(32, 8, |x, y| {
            let edge = x == 0 || y == 0 || x == 31 || y == 7;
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
        BEETLE,
        painted(24, 12, |x, y| {
            let (dx, dy) = (x as i32 * 2 - 23, y as i32 * 2 - 23);
            if dx * dx * 4 + dy * dy * 16 <= 23 * 23 * 4 {
                [96, 36, 40, 255]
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
    atlas
}

/// The ground line's points: a meadow at y 440 with a low mound.
fn ground_points() -> Vec<IVec2> {
    [
        (0, 440),
        (200, 440),
        (320, 400),
        (440, 400),
        (560, 440),
        (960, 440),
    ]
    .map(|(x, y)| IVec2::new(x, y))
    .to_vec()
}

/// The raised block of tiles at the right: 32-unit tiles from (720, 376), a 45° slope tile then
/// solid tiles on top, solid tiles below.
fn tile_map() -> TileMap {
    let mut map = TileMap::new(IVec2::new(720, 376), IVec2::new(32, 32), 6, 2, 1);
    map.set_slope(1, 0, SlopeTile::Rise45);
    for col in 2..6 {
        map.set(col, 0, true);
    }
    for col in 1..6 {
        map.set(col, 1, true);
    }
    map
}

fn shapes() -> [(MeshId, Shape); 2] {
    let earth = Color::srgb8(70, 62, 52, 255);
    let mut ground: Vec<(f32, f32)> = ground_points()
        .iter()
        .map(|p| (p.x as f32, p.y as f32))
        .collect();
    ground.extend([(960.0, 540.0), (0.0, 540.0)]);
    let block = [
        (752.0, 440.0),
        (752.0, 408.0),
        (784.0, 376.0),
        (912.0, 376.0),
        (912.0, 440.0),
    ];
    let fill = |points: &[(f32, f32)]| Shape {
        parts: vec![Part::fill(Path::polygon(points), Paint::Solid(earth))],
        pen: None,
    };
    [(GROUND, fill(&ground)), (BLOCK, fill(&block))]
}

fn sprite(texture: TextureId, texels: (f64, f64), size: (f64, f64), anchor: (f64, f64)) -> Visual {
    Visual::Sprite(Sprite {
        texture,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: texels.0,
            height: texels.1,
        },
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

fn aabb(r: Rect) -> Aabb {
    Aabb::new(
        IVec2::new(r.x as i32, r.y as i32),
        IVec2::new(r.width as i32, r.height as i32),
    )
}

/// A scene viewing the 960 by 540 world, with the ground and the block drawn.
fn stage() -> Scene {
    let mut scene = Scene::default();
    scene.teleport_view(View::new((480.0, 270.0), 1.0));
    // Dusk: everything lit low, so the lantern's glow shows.
    let ambient = Color::linear(0.32, 0.34, 0.46, 1.0);
    scene
        .teleport_lighting(vec![LightRange::new(-10..=10, ambient)])
        .expect("one ambient range");
    let mesh = |mesh| Visual::Mesh {
        mesh,
        tint: Color::WHITE,
    };
    scene.add(Pass::World, None, 0, mesh(GROUND), Transform::IDENTITY);
    scene.add(Pass::World, None, 0, mesh(BLOCK), Transform::IDENTITY);
    scene
}

/// A paper card, taking less of the dusk's tint than the rest so it reads cream.
fn paper(scene: &mut Scene, card: Visual, at: (f64, f64)) -> NodeId {
    let node = scene.add(Pass::World, None, 2, card, Transform::at(at.0, at.1));
    scene.set_lit(node, 0.35);
    node
}

/// A lantern held by `figure` at `at` in its units, `size` big there: its art (emissive) and
/// its point light, `reach` its radius and core in world units (track O step 1).
fn hold_lantern(
    scene: &mut Scene,
    figure: NodeId,
    at: (f64, f64),
    size: (f64, f64),
    reach: (f64, f64),
) {
    let art = sprite(LANTERN, (8.0, 10.0), size, (0.5, 0.5));
    let lamp = scene.add(Pass::World, Some(figure), 3, art, Transform::at(at.0, at.1));
    scene.set_lit(lamp, 0.0);
    let light = PointLight::new(Color::linear(1.6, 1.1, 0.55, 1.0), reach.0, reach.1);
    let glow = Visual::Light(Light::Point(light));
    scene.add(
        Pass::World,
        Some(figure),
        3,
        glow,
        Transform::at(at.0, at.1),
    );
}

/// The paper steps' solid boxes.
const STEPS: [(f64, f64, f64, f64); 2] = [(300.0, 340.0, 96.0, 16.0), (470.0, 290.0, 96.0, 16.0)];
/// The wanderer's box: 28 by 60, its feet on the meadow.
const WANDERER_BOX: (f64, f64, f64, f64) = (120.0, 380.0, 28.0, 60.0);
/// The beetle's hurt box, and a flare's hit box in front of the wanderer.
const HURT: (f64, f64, f64, f64) = (578.0, 427.0, 44.0, 13.0);
const HIT: (f64, f64, f64, f64) = (160.0, 360.0, 60.0, 40.0);

/// The demo scene: ground, a raised block, two paper steps, the wanderer holding a lantern (a
/// point light) and a beetle; with `overlay`, its physics, hurt and hit boxes and camera as the
/// overlay's shapes (the lights and sprites come from the frame).
fn demo(overlay: bool) -> Scene {
    let mut scene = stage();
    for (x, y, w, h) in STEPS {
        paper(
            &mut scene,
            sprite(PAPER, (32.0, 8.0), (w, h), (0.0, 0.0)),
            (x, y),
        );
    }
    // The figure's art is wider and taller than its collision box, as a cloak is.
    let (x, y, w, h) = WANDERER_BOX;
    let wanderer = sprite(WANDERER, (14.0, 30.0), (40.0, 64.0), (0.5, 1.0));
    let figure = scene.add(
        Pass::World,
        None,
        3,
        wanderer,
        Transform::at(x + w / 2.0, y + h),
    );
    hold_lantern(
        &mut scene,
        figure,
        (22.0, -30.0),
        (10.0, 12.0),
        (160.0, 40.0),
    );
    let beetle = sprite(BEETLE, (24.0, 12.0), (48.0, 24.0), (0.5, 1.0));
    scene.add(Pass::World, None, 3, beetle, Transform::at(600.0, 440.0));
    if overlay {
        let boxes = STEPS
            .map(|(x, y, w, h)| SolidBox {
                aabb: aabb(rect(x, y, w, h)),
                layer: 1,
                height: None,
            })
            .to_vec();
        let solids = Solids::new(boxes, Some(tile_map()), 64)
            .with_lines(vec![GroundLine::new(ground_points(), 1)]);
        let (x, y, w, h) = WANDERER_BOX;
        let actor = Actor::new(
            IVec2::new(x as i32, y as i32),
            IVec2::new(w as i32, h as i32),
            1,
            u32::MAX,
        );
        let mut shapes = debug_shapes(&solids, [actor.aabb()]);
        let (x, y, w, h) = HURT;
        shapes.push(DebugShape::Box {
            kind: DebugKind::Hurt,
            rect: rect(x, y, w, h),
        });
        let (x, y, w, h) = HIT;
        shapes.push(DebugShape::Box {
            kind: DebugKind::Hit,
            rect: rect(x, y, w, h),
        });
        let mut region = Region::new(Bounds {
            min: (600.0, 40.0),
            max: (900.0, 500.0),
        });
        region.bounds = Some(Bounds {
            min: (620.0, 70.0),
            max: (880.0, 470.0),
        });
        let edges = Bounds {
            min: (16.0, 16.0),
            max: (944.0, 524.0),
        };
        shapes.extend(camera_shapes(Some(edges), &[region]));
        scene.set_debug(shapes);
    }
    scene
}

/// The step slip: one paper step whose solid runs 380 to 540 across and 300 to 340 down, its
/// picture placed from the box's middle with its anchor at its corner (`slipped`, lanternfold
/// before 46856f9) or at its middle; and the node to lint.
fn slip(slipped: bool) -> (Scene, NodeId, Rect) {
    let mut scene = stage();
    let solid = rect(380.0, 300.0, 160.0, 40.0);
    let anchor = if slipped { (0.0, 0.0) } else { (0.5, 0.5) };
    let card = sprite(PAPER, (32.0, 8.0), (160.0, 40.0), anchor);
    let node = paper(&mut scene, card, (460.0, 320.0));
    scene.set_debug(vec![DebugShape::Box {
        kind: DebugKind::Solid,
        rect: solid,
    }]);
    (scene, node, solid)
}

/// A scaled rig's lantern: the wanderer drawn as a rig at scale 0.2 on the flat meadow (its art
/// 200 by 320 rig units, so 40 by 64 on screen), its lantern reaching 150 world units with a core
/// of 40. Until track O step 1 a light under the rig was drawn a fifth of that (the Nov 17
/// light-size bug); a light's reach is now in world units whatever its node's scale
/// (`DECISIONS.md`, 2026-11-17, "Track O step 1, debug-view's lantern scene").
fn lantern() -> Scene {
    let mut scene = stage();
    let rig = scene.add(
        Pass::World,
        None,
        3,
        Visual::Group,
        Transform {
            translation: (640.0, 440.0),
            rotation: 0.0,
            scale: (0.2, 0.2),
        },
    );
    let figure = sprite(WANDERER, (14.0, 30.0), (200.0, 320.0), (0.5, 1.0));
    scene.add(Pass::World, Some(rig), 3, figure, Transform::IDENTITY);
    hold_lantern(
        &mut scene,
        rig,
        (110.0, -150.0),
        (50.0, 60.0),
        (150.0, 40.0),
    );
    scene
}

/// The strips' game: a paper card dropped from y 100, falling a steady 24 units each step, its box
/// on the overlay.
struct Drop {
    scene: Scene,
    ball: NodeId,
    y: f64,
    speed: f64,
    steps: u32,
}

impl Drop {
    fn new() -> Drop {
        let mut scene = stage();
        let ball = sprite(PAPER, (32.0, 8.0), (96.0, 24.0), (0.5, 0.5));
        let ball = scene.add(Pass::World, None, 3, ball, Transform::at(480.0, 100.0));
        // Lit by nothing but itself, so it reads at dusk under the overlay.
        scene.set_lit(ball, 0.0);
        let mut drop = Drop {
            scene,
            ball,
            y: 100.0,
            speed: 0.0,
            steps: 0,
        };
        drop.place();
        drop
    }

    fn place(&mut self) {
        self.scene
            .set_transform(self.ball, Transform::at(480.0, self.y));
        self.scene.set_debug(vec![DebugShape::Box {
            kind: DebugKind::Actor,
            rect: rect(432.0, self.y - 12.0, 96.0, 24.0),
        }]);
    }
}

impl Game for Drop {
    type Action = ();

    fn config(&self) -> Config {
        Config {
            title: "drop".into(),
            rate_hz: 60,
            max_frame_ns: 250_000_000,
            max_steps: 8,
            fit: Fit::Fixed {
                width: VIEWPORT.0,
                height: VIEWPORT.1,
                max_scale: 4.0,
            },
            wheel_line_px: 40.0,
            graphics: GraphicsConfig::default(),
        }
    }

    fn bind(&self, _: &mut ActionMap<()>) {}

    fn step(&mut self, _: &InputFrame<()>) {
        self.speed = 24.0;
        self.y += self.speed;
        self.steps += 1;
        self.place();
    }

    fn draw(&mut self, _: f64, _: &Viewport) {}

    fn focus_changed(&mut self, _: bool) {}

    fn scene(&self) -> Option<&Scene> {
        Some(&self.scene)
    }
}

/// One fixed step at 60 Hz, in nanoseconds.
const STEP_NS: u64 = 16_666_667;

/// How a strip is driven: the keys pressed first, and before each of its four frames whether F5
/// is pressed.
struct StripPlan {
    name: &'static str,
    keys: &'static [Key],
    f5: [bool; 4],
}

const STRIPS: [StripPlan; 3] = [
    StripPlan {
        name: "time-full",
        keys: &[],
        f5: [false; 4],
    },
    StripPlan {
        name: "time-quarter",
        keys: &[Key::F6, Key::F6],
        f5: [false; 4],
    },
    StripPlan {
        name: "time-paused-f5",
        keys: &[Key::F4],
        f5: [false, false, true, true],
    },
];

fn press(runner: &mut Runner<Drop, FakeClock>, key: Key) {
    runner.handle(InputEvent::KeyDown { key, repeat: false });
    runner.handle(InputEvent::KeyUp { key });
}

/// Draws `scene` and reads it back, at `size`.
async fn draw(
    gpu: &Gpu,
    renderer: &mut Renderer,
    scene: &Scene,
    size: (u32, u32),
) -> Result<Vec<u8>, String> {
    let target = Target::new(gpu, size);
    renderer.render(gpu, &scene.frame(1.0, VIEWPORT), VIEWPORT, &target, clear());
    read_rgba(gpu, &target).await
}

/// A renderer with the scene's art and shapes loaded, the overlay shown or hidden.
fn renderer(gpu: &Gpu, shown: bool) -> Result<Renderer, String> {
    let mut renderer = Renderer::with_samples(gpu, 4)?;
    renderer.load_atlas(gpu, &art())?;
    for (id, shape) in shapes() {
        renderer.add_shape(gpu, id, shape)?;
    }
    renderer.set_debug_shown(shown);
    Ok(renderer)
}

/// Every shot, each passed to `each` as `(name, rgba)`: [`SIZE`] shots, and the three time
/// strips at [`STRIP`]. `notice` gets the lint's findings and the strips' steps per frame.
pub async fn shots(
    gpu: &Gpu,
    mut each: impl FnMut(String, Vec<u8>) -> Result<(), String>,
    mut notice: impl FnMut(String),
) -> Result<(), String> {
    notice(format!("tier {:?}", gpu.tier()));
    let mut hidden = renderer(gpu, false)?;
    let mut shown = renderer(gpu, true)?;
    each(
        "scene-off".into(),
        draw(gpu, &mut hidden, &demo(false), SIZE).await?,
    )?;
    each(
        "scene-on".into(),
        draw(gpu, &mut shown, &demo(true), SIZE).await?,
    )?;

    for (slipped, name) in [(true, "slip"), (false, "slip-fixed")] {
        let (scene, node, solid) = slip(slipped);
        if slipped {
            each(
                "slip-off".into(),
                draw(gpu, &mut hidden, &scene, SIZE).await?,
            )?;
        }
        let spec = LintSpec::new().pictures(node, solid);
        let frame = scene.frame(1.0, VIEWPORT);
        let findings = shown.lint(&frame, VIEWPORT, &spec, &LintSettings::DEFAULT);
        let lines = findings.lines();
        notice(format!("{name}: {} finding(s)", lines.len()));
        for line in lines {
            notice(format!("{name}: {line}"));
        }
        each(
            format!("{name}-on"),
            draw(gpu, &mut shown, &scene, SIZE).await?,
        )?;
    }

    let scene = lantern();
    each(
        "lantern-off".to_string(),
        draw(gpu, &mut hidden, &scene, SIZE).await?,
    )?;
    each(
        "lantern-on".to_string(),
        draw(gpu, &mut shown, &scene, SIZE).await?,
    )?;

    for plan in &STRIPS {
        let clock = FakeClock::new(0);
        let mut runner = Runner::new(Drop::new(), clock.clone(), SIZE.0, SIZE.1);
        runner.frame();
        press(&mut runner, Key::F3);
        for &key in plan.keys {
            press(&mut runner, key);
        }
        let mut strip = vec![0u8; (STRIP.0 * STRIP.1 * 4) as usize];
        let mut steps = Vec::new();
        for (i, &f5) in plan.f5.iter().enumerate() {
            if f5 {
                press(&mut runner, Key::F5);
            }
            let before = runner.game().steps;
            clock.advance(2 * STEP_NS);
            runner.frame();
            steps.push(runner.game().steps - before);
            // The host hands the renderer F3's flag each frame, as the window host does.
            shown.set_debug_shown(runner.debug_shown());
            let rgba = draw(gpu, &mut shown, &runner.game().scene, FRAME).await?;
            let row = (FRAME.0 * 4) as usize;
            for y in 0..FRAME.1 as usize {
                let to = y * STRIP.0 as usize * 4 + i * row;
                strip[to..to + row].copy_from_slice(&rgba[y * row..(y + 1) * row]);
            }
        }
        notice(format!(
            "{}: speed 1/{}, paused {}, steps per frame {steps:?}",
            plan.name,
            runner.debug_speed(),
            runner.debug_paused()
        ));
        // A 2-pixel light line between frames, so the four read as four.
        for i in 1..4usize {
            for y in 0..STRIP.1 as usize {
                for x in [i * FRAME.0 as usize - 1, i * FRAME.0 as usize] {
                    let at = (y * STRIP.0 as usize + x) * 4;
                    strip[at..at + 4].copy_from_slice(&[200, 200, 210, 255]);
                }
            }
        }
        each(plan.name.into(), strip)?;
    }
    Ok(())
}

/// A shot as PNG bytes: `rgba` at `size`.
pub fn png(size: (u32, u32), rgba: Vec<u8>) -> Result<Vec<u8>, String> {
    Image::new(size, rgba)?.encode_png()
}

/// Each shot's size, by its name.
pub fn size_of(name: &str) -> (u32, u32) {
    if name.starts_with("time-") {
        STRIP
    } else {
        SIZE
    }
}
