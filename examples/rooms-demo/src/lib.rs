//! Track E shown (`DECISIONS.md`, 2026-11-18 and 2026-11-19, "Track E, side-on rooms as data"
//! through "Track E demo"): a chapter of three rooms written as data (`data/`), drawn with art
//! painted in code.
//!
//! - **e1:** the meadow, a room written by hand, loaded: its cards through `add_cards` (pictures
//!   by name), its solids and slope through `solids`, its entities through `Spawners`.
//! - **e2:** a broken copy of the meadow and the lint's findings, each marked where it is.
//! - **e3:** the chapter: the meadow, the hollow (laid out from `hollow.plan.toml`) and the cave
//!   (with tiles), placed by their exits into one world, with one `Solids`.
//! - **e4 to e6:** the hero run by the platformer controller across the chapter, the camera
//!   following within the chapter's bounds, then keeping to the cave's region once inside it.
//! - **e7:** the sheet of the hollow's two plans, drawn small by `engine_rooms::picture`.

use engine_assets::{Registry, RegistryBuilder, Texture};
use engine_core::camera::{AxisRig, Bounds, Camera, CameraRig, Region, Smoothing, Target};
use engine_core::math::sin;
use engine_core::vec::IVec2;
use engine_physics::{Actor, Solids};
use engine_platformer::{Controls, Motion, Powers, read_tuning};
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::gpu::{Gpu, Target as GpuTarget, read_rgba};
use engine_render::image::Image;
use engine_render::light::LightRange;
use engine_render::renderer::Renderer;
use engine_render::scene::{MeshId, Pass, Scene, TextureId, View, Visual};
use engine_render::shapes::{Cap, Join, Paint, Part, Path, Shape, Stroke};
use engine_render::transform::Transform;
use engine_rooms::{
    Chapter, Edge, Entity, Finding, Room, Spawners, add_cards, camera, chapter_solids, lint_room,
    lint_rooms, picture, sheet, solids,
};

/// The shots' size, but for the chapter's (wider) and the plan sheet's (its own).
pub const SIZE: (u32, u32) = (960, 540);
const CHAPTER_SIZE: (u32, u32) = (1600, 360);
/// The plan sheet: two pictures of a 2000 by 1080 room at 0.2, 16 apart.
const SHEET_SIZE: (u32, u32) = (816, 216);
const PLAN_SCALE: f64 = 0.2;

const UNIT_BOX: MeshId = MeshId(1);
const FIRST_SHAPE: u32 = 100;
const DT: f64 = 1.0 / 60.0;
const BODY: (f64, f64) = (56.0, 120.0);
/// Where every demo room ends below: they are all 1080 tall, side by side.
const ROOM_BOTTOM: f64 = 1080.0;
/// The camera's view in world units, at zoom 1440 / 960.
const VIEW: (f64, f64) = (1440.0, 810.0);

/// lanternfold's tuning, the engine's test copy.
const TUNING: &str = include_str!("../../../engine/platformer/tests/data/movement.toml");

pub const MEADOW: &str = include_str!("../data/meadow.room.toml");
pub const HOLLOW: &str = include_str!("../data/hollow.room.toml");
pub const HOLLOW_PLAN: &str = include_str!("../data/hollow.plan.toml");
pub const HOLLOW_B_PLAN: &str = include_str!("../data/hollow-b.plan.toml");
pub const CAVE: &str = include_str!("../data/cave.room.toml");
pub const CHAPTER: &str = include_str!("../data/chapter.toml");

/// The chapter's files by name, as `Chapter::read` asks for them.
pub fn read_file(name: &str) -> Result<String, String> {
    match name {
        "meadow.room.toml" => Ok(MEADOW.into()),
        "hollow.room.toml" => Ok(HOLLOW.into()),
        "cave.room.toml" => Ok(CAVE.into()),
        _ => Err(format!("no file `{name}`")),
    }
}

/// The broken meadow for the lint: a misspelt picture, a box overlapping the floor, the lantern
/// past the room's right edge, and its exit's span changed so the hollow's doesn't meet it.
pub fn broken_meadow() -> String {
    MEADOW
        .replacen(
            "picture = \"backdrop/tree\"\ndepth = 800.0\nat = [1250, 900]",
            "picture = \"backdrop/tre\"\ndepth = 800.0\nat = [1250, 900]",
            1,
        )
        .replace(
            "[[solid]]\nbox = [1500, 640, 260, 24]",
            "[[solid]]\nbox = [1500, 640, 260, 24]\n\n[[solid]]\nbox = [300, 820, 160, 120]",
        )
        .replace(
            "kind = \"item/lantern\"\nat = [1300, 900]",
            "kind = \"item/lantern\"\nat = [2560, 900]",
        )
        .replace("span = [500, 900]", "span = [400, 900]")
}

fn painted(w: u32, h: u32, texel: impl Fn(u32, u32) -> [u8; 4]) -> Image {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            rgba.extend(texel(x, y));
        }
    }
    Image::new((w, h), rgba).expect("a painted image")
}

/// A small hash for painted texture.
fn speckle(x: u32, y: u32) -> u32 {
    let mut h = x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^ (h >> 16)
}

/// The pictures, by name: each painted in code at its size in texels.
fn pictures() -> Vec<(&'static str, Image)> {
    let clear = [0, 0, 0, 0];
    vec![
        (
            "backdrop/sky",
            painted(200, 108, |_, y| {
                let t = y as f32 / 107.0;
                let mix = |a: f32, b: f32| (a + (b - a) * t) as u8;
                [mix(120.0, 236.0), mix(160.0, 214.0), mix(214.0, 178.0), 255]
            }),
        ),
        (
            "backdrop/hills",
            painted(240, 80, |x, y| {
                let fx = x as f64 / 240.0 * std::f64::consts::TAU;
                // Tapering to nothing at both ends, so the band settles into the horizon at the
                // room's edges rather than stopping.
                let rise =
                    sin(fx / 2.0) * (44.0 + 14.0 * sin(fx * 2.0) + 8.0 * sin(fx * 5.0 + 1.0));
                let top = 80.0 - rise;
                if (y as f64) >= top {
                    [96, 128, 150, 255]
                } else {
                    clear
                }
            }),
        ),
        (
            "backdrop/tree",
            painted(60, 140, |x, y| {
                let (dx, dy) = (x as i32 - 30, y as i32 - 46);
                let crown = dx * dx + dy * dy * 2 / 3 <= 26 * 26;
                let trunk = (25..=35).contains(&x) && y >= 60;
                if crown {
                    let s = (speckle(x, y) % 24) as u8;
                    [44 + s, 98 + s, 60, 255]
                } else if trunk {
                    [96, 70, 48, 255]
                } else {
                    clear
                }
            }),
        ),
        (
            "backdrop/bush",
            painted(90, 40, |x, y| {
                let (dx, dy) = (x as i32 - 45, y as i32 - 40);
                if dx * dx / 2 + dy * dy * 2 <= 40 * 40 {
                    [40, 92, 52, 255]
                } else {
                    clear
                }
            }),
        ),
        (
            "backdrop/rock",
            // Strata: bands a few texels tall, each its own shade, grained along its length.
            painted(160, 108, |x, y| {
                let band = (speckle(0, y / 6) % 18) as u8;
                let grain = (speckle(x / 3, y) % 6) as u8;
                [50 + band + grain, 46 + band + grain, 58 + band + grain, 255]
            }),
        ),
        (
            "backdrop/crystal",
            painted(30, 60, |x, y| {
                let half = (y as i32 * 15 / 60).min(15);
                if (x as i32 - 15).abs() <= half && y > 4 {
                    [110, 200 - (y as u8), 230, 255]
                } else {
                    clear
                }
            }),
        ),
        (
            "figure/hero",
            painted(14, 30, |x, y| {
                let (dx, dy) = (x as i32 * 2 - 13, y as i32 * 2 - 7);
                let face = dx * dx + dy * dy <= 30;
                let hood = y < 10 && (dx * dx + dy * dy <= 64);
                let body = y >= 7 && (1..=12).contains(&x) && (y >= 12 || (2..=11).contains(&x));
                if face {
                    [250, 236, 220, 255]
                } else if hood || body {
                    [40, 120, 136, 255]
                } else {
                    clear
                }
            }),
        ),
        (
            "creature/beetle",
            painted(24, 14, |x, y| {
                let (dx, dy) = (x as i32 * 2 - 23, y as i32 * 2 - 27);
                if dx * dx + dy * dy * 3 <= 24 * 24 {
                    [150, 36, 30, 255]
                } else if y >= 11 && x % 5 == 2 {
                    [40, 20, 20, 255]
                } else {
                    clear
                }
            }),
        ),
        (
            "item/lantern",
            painted(12, 20, |x, y| {
                let glass = (2..=9).contains(&x) && (5..=19).contains(&y);
                let cap = y < 5 && (4..=7).contains(&x);
                if glass {
                    [255, 214, 90, 255]
                } else if cap {
                    [60, 50, 40, 255]
                } else {
                    clear
                }
            }),
        ),
    ]
}

/// The pictures' registry: names to texture ids, numbered from 1.
pub fn registry() -> Registry<Texture> {
    let mut b = RegistryBuilder::new();
    for (name, _) in pictures() {
        b.add(name, "painted in code").expect("each name once");
    }
    b.finish_at(1)
}

fn size_of_picture(name: &str) -> Option<(f64, f64)> {
    pictures()
        .into_iter()
        .find(|(n, _)| *n == name)
        .map(|(_, i)| (i.size().0 as f64, i.size().1 as f64))
}

fn art(registry: &Registry<Texture>) -> AtlasBuilder {
    let mut atlas = AtlasBuilder::new(0);
    for (name, image) in pictures() {
        let id = registry.get(name).expect("registered").id();
        atlas.add(TextureId(id), image);
    }
    atlas
}

/// A card's layer from its depth, where the card doesn't give one: far behind, the mid card, in
/// front of the play.
fn layer_of(depth: f64) -> i32 {
    if depth >= 2000.0 {
        -300
    } else if depth > 0.0 {
        -100
    } else if depth < 0.0 {
        150
    } else {
        -350
    }
}

/// What a room's entities spawn: each a picture at its feet.
#[derive(Default)]
pub struct Spawned {
    pub figures: Vec<(&'static str, (f64, f64), bool)>,
}

fn facing_left(e: &Entity) -> bool {
    matches!(e.props.get("facing").map(|f| &f.item), Some(engine_agent::doc::Item::Str(s)) if s == "left")
}

/// The demo's spawners: one per kind its rooms use.
pub fn spawners() -> Spawners<Spawned> {
    let mut s: Spawners<Spawned> = Spawners::new();
    s.add("hero/start", |out: &mut Spawned, e: &Entity, at| {
        out.figures
            .push(("figure/hero", (e.at.0 + at.0, e.at.1 + at.1), false));
        Ok(())
    });
    s.add("creature/beetle", |out: &mut Spawned, e: &Entity, at| {
        out.figures.push((
            "creature/beetle",
            (e.at.0 + at.0, e.at.1 + at.1),
            facing_left(e),
        ));
        Ok(())
    });
    s.add("item/lantern", |out: &mut Spawned, e: &Entity, at| {
        out.figures
            .push(("item/lantern", (e.at.0 + at.0, e.at.1 + at.1), false));
        Ok(())
    });
    s
}

/// A scene and the shapes made for it.
struct Panel {
    scene: Scene,
    shapes: Vec<(MeshId, Shape)>,
    size: (u32, u32),
}

impl Panel {
    /// A panel `size` pixels, seeing `center` at `zoom`.
    fn new(size: (u32, u32), center: (f64, f64), zoom: f64) -> Panel {
        let mut scene = Scene::default();
        scene.teleport_view(View::new(center, zoom));
        scene
            .teleport_lighting(vec![LightRange::new(
                -1000..=1000,
                Color::linear(1.0, 1.0, 1.0, 1.0),
            )])
            .expect("one ambient range");
        Panel {
            scene,
            shapes: Vec::new(),
            size,
        }
    }

    /// A room's world, framed: its cards, solids and entities, offset by `at`.
    fn room(
        &mut self,
        room: &Room,
        at: (f64, f64),
        registry: &Registry<Texture>,
    ) -> Result<(), String> {
        add_cards(
            room,
            &mut self.scene,
            registry,
            size_of_picture,
            layer_of,
            at,
        )?;
        let mut spawned = Spawned::default();
        spawners().spawn(room, &mut spawned, at)?;
        self.figures(&spawned, registry);
        Ok(())
    }

    fn figures(&mut self, spawned: &Spawned, registry: &Registry<Texture>) {
        for &(name, feet, mirror) in &spawned.figures {
            let (w, h) = size_of_picture(name).expect("painted");
            let scale = if name == "figure/hero" { 4.0 } else { 3.5 };
            self.sprite(
                registry,
                name,
                (w, h),
                (w * scale, h * scale),
                feet,
                mirror,
                50,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn sprite(
        &mut self,
        registry: &Registry<Texture>,
        name: &str,
        texels: (f64, f64),
        size: (f64, f64),
        feet: (f64, f64),
        mirror: bool,
        layer: i32,
    ) {
        let mut t = Transform::at(feet.0, feet.1);
        if mirror {
            t.scale = (-1.0, 1.0);
        }
        let node = self.scene.add(
            Pass::World,
            None,
            layer,
            Visual::Sprite(engine_render::scene::Sprite {
                texture: TextureId(registry.get(name).expect("registered").id()),
                source: engine_render::scene::Rect {
                    x: 0.0,
                    y: 0.0,
                    width: texels.0,
                    height: texels.1,
                },
                size,
                anchor: (0.5, 1.0),
                tint: Color::WHITE,
            }),
            t,
        );
        self.scene.set_lit(node, 0.0);
    }

    /// Every solid box and ground line, earth, with grass on any top nothing stands on; a ground
    /// line filled down to the rooms' bottom.
    fn solids(&mut self, solids: &Solids) {
        let boxes: Vec<_> = solids.live_boxes().map(|(_, s)| s.aabb).collect();
        for a in &boxes {
            let (p, size) = (a.pos, a.size);
            let at = (p.x as f64, p.y as f64);
            self.rect(at, (size.x as f64, size.y as f64), earth(), 0);
            let covered = boxes.iter().any(|b| {
                b.pos.y + b.size.y == p.y && b.pos.x <= p.x && b.pos.x + b.size.x >= p.x + size.x
            });
            if !covered {
                self.rect(at, (size.x as f64, 8.0), grass(), 1);
            }
        }
        for line in solids.lines() {
            let pts: Vec<(f64, f64)> = line
                .points()
                .iter()
                .map(|p| (p.x as f64, p.y as f64))
                .collect();
            let mut fill = pts.clone();
            fill.push((pts.last().expect("points").0, ROOM_BOTTOM));
            fill.push((pts[0].0, ROOM_BOTTOM));
            self.polygon(&fill, earth(), 0);
            self.line(&pts, 8.0, grass(), 1);
        }
    }

    fn rect(&mut self, at: (f64, f64), size: (f64, f64), tint: Color, layer: i32) {
        let node = self.scene.add(
            Pass::World,
            None,
            layer,
            Visual::Mesh {
                mesh: UNIT_BOX,
                tint,
            },
            Transform {
                translation: at,
                rotation: 0.0,
                scale: size,
            },
        );
        self.scene.set_lit(node, 0.0);
    }

    fn add_shape(&mut self, shape: Shape, layer: i32) {
        let id = MeshId(FIRST_SHAPE + self.shapes.len() as u32);
        self.shapes.push((id, shape));
        let node = self.scene.add(
            Pass::World,
            None,
            layer,
            Visual::Mesh {
                mesh: id,
                tint: Color::WHITE,
            },
            Transform::IDENTITY,
        );
        self.scene.set_lit(node, 0.0);
    }

    fn polygon(&mut self, points: &[(f64, f64)], color: Color, layer: i32) {
        let mut path = Path::new();
        path.move_to(points[0].0 as f32, points[0].1 as f32);
        for p in &points[1..] {
            path.line_to(p.0 as f32, p.1 as f32);
        }
        path.close();
        self.add_shape(
            Shape {
                parts: vec![Part::fill(path, Paint::Solid(color))],
                pen: None,
            },
            layer,
        );
    }

    fn line(&mut self, points: &[(f64, f64)], width: f32, color: Color, layer: i32) {
        let pts: Vec<(f32, f32)> = points.iter().map(|&(x, y)| (x as f32, y as f32)).collect();
        let mut stroke = Stroke::new(width);
        stroke.join = Join::Round;
        stroke.cap = Cap::Round;
        self.add_shape(
            Shape {
                parts: vec![Part::stroke(
                    Path::polyline(&pts),
                    stroke,
                    Paint::Solid(color),
                )],
                pen: None,
            },
            layer,
        );
    }

    /// A rectangle's outline.
    fn outline(
        &mut self,
        (x, y, w, h): (f64, f64, f64, f64),
        width: f32,
        color: Color,
        layer: i32,
    ) {
        self.line(
            &[(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)],
            width,
            color,
            layer,
        );
    }

    /// A room's edges (white) and its exits (green bars on its edges), offset by `at`.
    fn edges(&mut self, room: &Room, at: (f64, f64), width: f32) {
        let (w, h) = room.size;
        self.outline(
            (at.0, at.1, w, h),
            width,
            Color::linear(1.0, 1.0, 1.0, 0.7),
            200,
        );
        for x in &room.exits {
            let (a, b) = x.span;
            let pts = match x.edge {
                Edge::Left => [(at.0, at.1 + a), (at.0, at.1 + b)],
                Edge::Right => [(at.0 + w, at.1 + a), (at.0 + w, at.1 + b)],
                Edge::Top => [(at.0 + a, at.1), (at.0 + b, at.1)],
                Edge::Bottom => [(at.0 + a, at.1 + h), (at.0 + b, at.1 + h)],
            };
            self.line(&pts, width * 3.0, Color::linear(0.15, 0.8, 0.3, 1.0), 260);
        }
    }
}

fn earth() -> Color {
    Color::srgb8(92, 74, 60, 255)
}

fn grass() -> Color {
    Color::srgb8(110, 150, 70, 255)
}

fn red() -> Color {
    Color::linear(1.0, 0.1, 0.08, 1.0)
}

async fn draw(gpu: &Gpu, renderer: &mut Renderer, panel: Panel) -> Result<Vec<u8>, String> {
    for (id, shape) in &panel.shapes {
        renderer.add_shape(gpu, *id, shape.clone())?;
    }
    let viewport = (panel.size.0 as f64, panel.size.1 as f64);
    let target = GpuTarget::new(gpu, panel.size);
    renderer.render(
        gpu,
        &panel.scene.frame(1.0, viewport),
        viewport,
        &target,
        Color::srgb8(30, 30, 38, 255),
    );
    let rgba = read_rgba(gpu, &target).await;
    for (id, _) in &panel.shapes {
        renderer.remove_shape(*id);
    }
    rgba
}

/// Every shot, in order.
pub const SHOTS: [&str; 7] = [
    "e1-room",
    "e2-lint",
    "e3-chapter",
    "e4-camera-meadow",
    "e5-camera-crossing",
    "e6-camera-cave",
    "e7-plan-sheet",
];

/// Each shot's size.
pub fn size_of(name: &str) -> (u32, u32) {
    match name {
        "e3-chapter" => CHAPTER_SIZE,
        "e7-plan-sheet" => SHEET_SIZE,
        _ => SIZE,
    }
}

/// A shot as PNG bytes.
pub fn png(name: &str, rgba: Vec<u8>) -> Result<Vec<u8>, String> {
    Image::new(size_of(name), rgba)?.encode_png()
}

fn bounds(b: (f64, f64, f64, f64)) -> Bounds {
    Bounds {
        min: (b.0, b.1),
        max: (b.0 + b.2, b.1 + b.3),
    }
}

/// The chapter's camera rig: following the hero, smoothed, inside the chapter's bounds, with every
/// room's regions.
fn rig(chapter: &Chapter) -> CameraRig {
    let (all, regions) = camera(chapter);
    let smooth = AxisRig {
        smoothing: Smoothing::Lerp {
            remaining_after_1s: 0.02,
        },
        ..AxisRig::default()
    };
    CameraRig {
        x: smooth,
        y: smooth,
        bounds: Some(bounds(all)),
        regions: regions
            .iter()
            .map(|r| Region {
                area: bounds(r.area),
                priority: r.priority,
                bounds: r.bounds.map(bounds),
                anchor: r.anchor,
                focus_weight: r.focus_weight,
                blend_time: r.blend_time,
            })
            .collect(),
        zoom_fit: None,
    }
}

/// One step of the walk: the hero's feet, the camera's view centre and its region.
pub struct Step {
    pub feet: (f64, f64),
    pub view: (f64, f64),
    pub region: Option<usize>,
}

/// The hero run right across the chapter from the meadow's start by the platformer controller
/// (lanternfold's tuning), jumping at the hollow's gap; the camera following each step.
pub fn walk(chapter: &Chapter, solids: &Solids, steps: usize) -> Vec<Step> {
    let tuning = read_tuning(TUNING).expect("the tuning reads");
    let mut spawned = Spawned::default();
    let (meadow, at) = &chapter.rooms[0];
    spawners()
        .spawn(meadow, &mut spawned, *at)
        .expect("the meadow spawns");
    let start = spawned
        .figures
        .iter()
        .find(|f| f.0 == "figure/hero")
        .expect("a hero")
        .1;
    let mut actor = Actor::new(
        IVec2::new((start.0 - BODY.0 / 2.0) as i32, (start.1 - BODY.1) as i32),
        IVec2::new(BODY.0 as i32, BODY.1 as i32),
        1,
        u32::MAX,
    );
    let mut motion = Motion::new();
    let feet = |a: &Actor| {
        (
            a.pos.x as f64 + a.remainder.x + BODY.0 / 2.0,
            (a.pos.y + a.size.y) as f64 + a.remainder.y,
        )
    };
    let hollow_x = chapter.rooms[1].1.0;
    let gap = (hollow_x + 1000.0 - 60.0, hollow_x + 1000.0);
    let mut camera = Camera::new(rig(chapter), (feet(&actor).0, feet(&actor).1 - 200.0));
    let mut out = Vec::new();
    let mut jumped_at = None;
    for step in 0..steps {
        let (x, _) = feet(&actor);
        let jump = jumped_at.is_none() && motion.on_ground && x >= gap.0 && x < gap.1;
        if jump {
            jumped_at = Some(step);
        }
        let controls = Controls {
            run: 1.0,
            jump_pressed: jump,
            jump_held: jumped_at.is_some_and(|j| step < j + 30),
            ..Controls::default()
        };
        motion.step(
            &mut actor,
            &controls,
            Powers::default(),
            &tuning,
            solids,
            DT,
        );
        let f = feet(&actor);
        camera.update(DT, &[Target::at(f.0, f.1 - 200.0)], VIEW);
        out.push(Step {
            feet: f,
            view: camera.view_center(),
            region: camera.region(),
        });
    }
    out
}

/// The step counts of the three camera shots: in the meadow, crossing into the hollow, and in
/// the cave once its region has blended in.
pub const CAMERA_STEPS: [usize; 3] = [200, 330, 700];

/// Every shot ([`SHOTS`]), each passed to `each` as `(name, rgba)`; `notice` gets what each shows.
pub async fn shots(
    gpu: &Gpu,
    mut each: impl FnMut(String, Vec<u8>) -> Result<(), String>,
    mut notice: impl FnMut(String),
) -> Result<(), String> {
    notice(format!("tier {:?}", gpu.tier()));
    let registry = registry();
    let mut renderer = Renderer::with_samples(gpu, 4)?;
    renderer.load_atlas(gpu, &art(&registry))?;
    renderer.add_shape(
        gpu,
        UNIT_BOX,
        Shape {
            parts: vec![Part::fill(
                Path::rect(0.0, 0.0, 1.0, 1.0),
                Paint::Solid(Color::WHITE),
            )],
            pen: None,
        },
    )?;

    // e1: the meadow, loaded.
    let meadow = Room::read(MEADOW)?;
    notice(format!(
        "room: {} is {:?}, {} cards, {} solids, {} ground line, {} entities, {} exit; findings {:?}",
        meadow.name.as_str(),
        meadow.size,
        meadow.cards.len(),
        meadow.solids.len(),
        meadow.grounds.len(),
        meadow.entities.len(),
        meadow.exits.len(),
        lint_room(&meadow, &registry)
    ));
    // Framed as e2 is, so the two differ only by the breaks.
    let mut panel = Panel::new(SIZE, (1300.0, 560.0), 0.34);
    panel.room(&meadow, (0.0, 0.0), &registry)?;
    panel.solids(&solids(&meadow, (0, 0)));
    panel.edges(&meadow, (0.0, 0.0), 4.0);
    each("e1-room".into(), draw(gpu, &mut renderer, panel).await?)?;

    // e2: the broken meadow and its findings, each marked.
    let broken = Room::read(&broken_meadow())?;
    let hollow = Room::read(HOLLOW)?;
    let mut findings: Vec<Finding> = lint_room(&broken, &registry);
    findings.extend(lint_rooms(&[
        broken.clone(),
        hollow.clone(),
        Room::read(CAVE)?,
    ]));
    for f in &findings {
        notice(format!(
            "lint: {} line {} [{}] {}",
            f.room, f.line, f.rule, f.message
        ));
    }
    let mut shown = broken.clone();
    shown
        .cards
        .retain(|c| registry.get(c.picture.as_str()).is_ok());
    let mut panel = Panel::new(SIZE, (1300.0, 560.0), 0.34);
    panel.room(&shown, (0.0, 0.0), &registry)?;
    panel.solids(&solids(&broken, (0, 0)));
    panel.edges(&broken, (0.0, 0.0), 4.0);
    // The meadow's own findings, marked where they are (the hollow's names its own line).
    for f in findings.iter().filter(|f| f.room == broken.name.as_str()) {
        let mark = match f.rule {
            "overlapping solids" => broken.solids.iter().find(|s| s.line == f.line).map(|s| {
                let (x, y, w, h) = s.rect;
                (x as f64, y as f64, w as f64, h as f64)
            }),
            "entity outside the room" => broken
                .entities
                .iter()
                .find(|e| e.line == f.line)
                .map(|e| (e.at.0 - 50.0, e.at.1 - 100.0, 100.0, 110.0)),
            "missing art" => broken
                .cards
                .iter()
                .find(|c| c.line == f.line)
                .map(|c| (c.at.0 - 80.0, c.at.1 - 340.0, 160.0, 340.0)),
            "exit doesn't match" => broken
                .exits
                .iter()
                .find(|x| x.line == f.line)
                .map(|x| (broken.size.0 - 30.0, x.span.0, 60.0, x.span.1 - x.span.0)),
            _ => None,
        };
        if let Some(r) = mark {
            panel.outline(r, 10.0, red(), 300);
        }
    }
    each("e2-lint".into(), draw(gpu, &mut renderer, panel).await?)?;

    // e3: the chapter, placed by its exits.
    let chapter = Chapter::read(CHAPTER, read_file)?;
    let all = chapter_solids(&chapter);
    let (whole, regions) = camera(&chapter);
    for (room, at) in &chapter.rooms {
        notice(format!("chapter: {} at {at:?}", room.name.as_str()));
    }
    notice(format!(
        "chapter: camera bounds {whole:?}, {} region(s); {} boxes, {} ground lines",
        regions.len(),
        all.live_boxes().count(),
        all.lines().len()
    ));
    let zoom = CHAPTER_SIZE.0 as f64 / (whole.2 + 200.0);
    let mut panel = Panel::new(
        CHAPTER_SIZE,
        (whole.0 + whole.2 / 2.0, whole.1 + whole.3 / 2.0),
        zoom,
    );
    for (room, at) in &chapter.rooms {
        panel.room(room, *at, &registry)?;
        panel.edges(room, *at, 6.0);
    }
    panel.solids(&all);
    for r in &regions {
        panel.outline(
            r.bounds.unwrap_or(r.area),
            10.0,
            Color::linear(1.0, 0.8, 0.1, 1.0),
            250,
        );
    }
    each("e3-chapter".into(), draw(gpu, &mut renderer, panel).await?)?;

    // e4 to e6: the walk, the camera following.
    let walked = walk(&chapter, &all, CAMERA_STEPS[2] + 1);
    let names = ["e4-camera-meadow", "e5-camera-crossing", "e6-camera-cave"];
    for (name, &at) in names.iter().zip(&CAMERA_STEPS) {
        let s = &walked[at];
        let room = chapter
            .rooms
            .iter()
            .find(|(r, o)| s.feet.0 >= o.0 && s.feet.0 < o.0 + r.size.0)
            .map_or("none", |(r, _)| r.name.as_str());
        notice(format!(
            "{name}: step {at}, feet {:.0} {:.0} in {room}, view centre {:.0} {:.0}, region {:?}",
            s.feet.0, s.feet.1, s.view.0, s.view.1, s.region
        ));
        let mut panel = Panel::new(SIZE, s.view, SIZE.0 as f64 / VIEW.0);
        for (room, at) in &chapter.rooms {
            panel.room(room, *at, &registry)?;
            panel.edges(room, *at, 3.0);
        }
        panel.solids(&all);
        // The hero, where the walk has it, and its path so far.
        let path: Vec<(f64, f64)> = walked[..=at].iter().map(|w| w.feet).collect();
        panel.line(&path, 4.0, Color::linear(0.2, 0.9, 1.0, 0.8), 60);
        let texels = size_of_picture("figure/hero").expect("painted");
        panel.sprite(&registry, "figure/hero", texels, BODY, s.feet, false, 61);
        each((*name).into(), draw(gpu, &mut renderer, panel).await?)?;
    }

    // e7: the hollow's two plans, drawn small on one sheet.
    let a = Room::read(&engine_rooms::lay_out(HOLLOW_PLAN)?)?;
    let b = Room::read(&engine_rooms::lay_out(HOLLOW_B_PLAN)?)?;
    let sheet = sheet(&[picture(&a, PLAN_SCALE), picture(&b, PLAN_SCALE)], 16);
    notice(format!("plans: sheet {:?}", sheet.size()));
    each("e7-plan-sheet".into(), sheet.rgba().to_vec())?;
    Ok(())
}
