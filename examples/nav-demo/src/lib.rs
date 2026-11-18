//! Track I's navigation half shown (`DECISIONS.md`, 2026-11-18, "Track I step 1" through "Track
//! I's navigation demo"): side-on rooms drawn in code. Each panel runs the real graph
//! (`engine_behavior::path::PlatformGraph`), planner and follower, through the glue's platformer
//! systems at 60 steps a second, with an engine-physics actor per creature moved by the intents.
//!
//! - **i1:** a room and the hopper's graph: floors green, jump arcs orange, falls blue, each traced
//!   along the arc the graph tested. No link reaches the high shelf over the far ground: the
//!   hopper's jump is too low, though it can jump down from it.
//! - **i2:** a strip of a creature told to go to the ledge: two jumps, its planned path drawn faint.
//! - **i3:** a strip of a chase: a red creature chasing one walking to the far ground.
//! - **i4:** a strip of a flight: a creature fleeing a beetle to the floor farthest from it.
//! - **i5:** a flyer's graph: an authored fly zone over a wide pit, linked to the floors it touches.
//! - **i6:** a climber's graph: the wall faces it clings to, and its path up and over a tower.

use engine_behavior::path::{
    Intent, LinkKind, MoveProfile, NavZones, PlatformGraph, PlatformPath, PlatformSettings,
    SpanKind,
};
use engine_core::vec::{IVec2, Vec2};
use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Phase, Phases};
use engine_ecs::world::World;
use engine_glue::{
    Body, Key, Keys, Kind, PlatformAct, PlatformAction, PlatformBudget, PlatformKind,
    PlatformKinds, PlatformMove, PlatformNav, PlatformRoute, Scenery, feet, follow_platform_routes,
    plan_platform_routes, platform_actions,
};
use engine_physics::{Aabb, Actor, SolidBox, Solids, TriggerShape};
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::image::Image;
use engine_render::light::LightRange;
use engine_render::renderer::Renderer;
use engine_render::scene::{MeshId, Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::shapes::{Cap, Join, Paint, Part, Path, Shape, Stroke};
use engine_render::transform::Transform;

/// A single shot's size, a strip frame's, and a strip's (four frames across).
pub const SIZE: (u32, u32) = (960, 540);
pub const FRAME: (u32, u32) = (480, 270);
pub const STRIP: (u32, u32) = (4 * FRAME.0, FRAME.1);
const VIEWPORT: (f64, f64) = (960.0, 540.0);

const WANDERER: TextureId = TextureId(1);
const CHASER: TextureId = TextureId(2);
const BEETLE: TextureId = TextureId(3);
const CLIMBER: TextureId = TextureId(4);
const UNIT_BOX: MeshId = MeshId(1);
const UNIT_DISC: MeshId = MeshId(2);
/// Shapes made for one panel get ids from here up.
const FIRST_SHAPE: u32 = 100;

const DT: f64 = 1.0 / 60.0;
const DEEP: i32 = 1000;

/// The hopper: walks at 120, jumps 96 high and 200 across.
const HOPPER: &str = r#"
[movement]
walk = 120.0
jump_height = 96.0
jump_speed = 200.0
gravity = 2000.0
max_fall = 900.0
size = [20, 30]
kinds = ["walk", "jump"]
"#;

fn profile(kinds: &str) -> MoveProfile {
    MoveProfile::read(&HOPPER.replace("[\"walk\", \"jump\"]", kinds)).expect("the demo's profile")
}

fn hopper() -> MoveProfile {
    profile("[\"walk\", \"jump\"]")
}

fn b(x: i32, y: i32, w: i32, h: i32) -> SolidBox {
    SolidBox {
        aabb: Aabb::new(IVec2::new(x, y), IVec2::new(w, h)),
        layer: 1,
        height: None,
    }
}

/// The demo's room: ground A, a gap, ground B with ledge C 70 above its far end, a gap, ground D;
/// a shelf E 80 above A (in reach), and a shelf F 140 above D (out of reach).
fn room() -> Solids {
    Solids::new(
        vec![
            b(0, 460, 300, DEEP - 460),
            b(380, 460, 320, DEEP - 460),
            b(560, 390, 140, 20),
            b(780, 460, 300, DEEP - 460),
            b(70, 380, 150, 20),
            b(840, 320, 140, 20),
        ],
        None,
        64,
    )
}

fn clear() -> Color {
    Color::srgb8(150, 160, 186, 255)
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

/// A hooded figure 14 by 30 texels, its cloak `cloak` (sRGB).
fn figure(cloak: [u8; 3]) -> Image {
    painted(14, 30, |x, y| {
        let (dx, dy) = (x as i32 * 2 - 13, y as i32 * 2 - 7);
        let face = dx * dx + dy * dy <= 30;
        let hood = y < 10 && (dx * dx + dy * dy <= 64);
        let body = y >= 7 && (1..=12).contains(&x) && (y >= 12 || (2..=11).contains(&x));
        if face {
            [238, 214, 188, 255]
        } else if hood || body {
            [cloak[0], cloak[1], cloak[2], 255]
        } else {
            [0, 0, 0, 0]
        }
    })
}

/// A beetle 31 by 17 texels with a domed shell of `shell` and thorns on it.
fn beetle(shell: [u8; 3]) -> Image {
    let inside = |x: i32, y: i32| {
        let (dx, dy) = (
            (x as f64 + 0.5 - 15.5) / 15.5,
            (y as f64 + 0.5 - 17.0) / 13.5,
        );
        dx * dx + dy * dy <= 1.0
    };
    painted(31, 17, |x, y| {
        let (x, y) = (x as i32, y as i32);
        if inside(x, y) {
            [shell[0], shell[1], shell[2], 255]
        } else if x % 5 == 2 && (inside(x, y + 1) || inside(x, y + 2)) {
            [50, 20, 20, 255]
        } else {
            [0, 0, 0, 0]
        }
    })
}

fn art() -> AtlasBuilder {
    let mut atlas = AtlasBuilder::new(0);
    atlas.add(WANDERER, figure([44, 92, 104]));
    atlas.add(CHASER, figure([170, 40, 36]));
    atlas.add(BEETLE, beetle([168, 44, 40]));
    atlas.add(CLIMBER, beetle([214, 130, 48]));
    atlas
}

fn meshes() -> [(MeshId, Shape); 2] {
    let fill = |path| Shape {
        parts: vec![Part::fill(path, Paint::Solid(Color::WHITE))],
        pen: None,
    };
    [
        (UNIT_BOX, fill(Path::rect(0.0, 0.0, 1.0, 1.0))),
        (UNIT_DISC, fill(Path::circle(0.0, 0.0, 1.0))),
    ]
}

/// A scene, and the shapes made for it (lines and arcs) to add before drawing it.
struct Panel {
    scene: Scene,
    shapes: Vec<(MeshId, Shape)>,
}

impl Panel {
    /// A room's panel seen from `centre` at `zoom`: its solids drawn brown, under even light.
    fn new(solids: &Solids, centre: (f64, f64), zoom: f64) -> Panel {
        let mut scene = Scene::default();
        scene.teleport_view(View::new(centre, zoom));
        scene
            .teleport_lighting(vec![LightRange::new(
                -10..=10,
                Color::linear(0.85, 0.85, 0.9, 1.0),
            )])
            .expect("one ambient range");
        let mut panel = Panel {
            scene,
            shapes: Vec::new(),
        };
        for (_, s) in solids.live_boxes() {
            let (p, size) = (s.aabb.pos, s.aabb.size);
            panel.rect(
                (p.x as f64, p.y as f64),
                (size.x as f64, size.y as f64),
                Color::srgb8(92, 74, 60, 255),
                0,
            );
            panel.rect(
                (p.x as f64, p.y as f64),
                (size.x as f64, 4.0),
                Color::srgb8(128, 104, 80, 255),
                0,
            );
        }
        panel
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

    fn dot(&mut self, at: (f64, f64), radius: f64, tint: Color, layer: i32) {
        let node = self.scene.add(
            Pass::World,
            None,
            layer,
            Visual::Mesh {
                mesh: UNIT_DISC,
                tint,
            },
            Transform {
                translation: at,
                rotation: 0.0,
                scale: (radius, radius),
            },
        );
        self.scene.set_lit(node, 0.0);
    }

    /// A line through `points`, `width` units wide, in `color`.
    fn line(&mut self, points: &[(f64, f64)], width: f32, color: Color, layer: i32) {
        if points.len() < 2 {
            return;
        }
        let id = MeshId(FIRST_SHAPE + self.shapes.len() as u32);
        let pts: Vec<(f32, f32)> = points.iter().map(|&(x, y)| (x as f32, y as f32)).collect();
        let mut stroke = Stroke::new(width);
        stroke.join = Join::Round;
        stroke.cap = Cap::Round;
        self.shapes.push((
            id,
            Shape {
                parts: vec![Part::stroke(
                    Path::polyline(&pts),
                    stroke,
                    Paint::Solid(color),
                )],
                pen: None,
            },
        ));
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

    /// A creature's sprite standing with its feet at `at`.
    fn creature(&mut self, texture: TextureId, at: (f64, f64)) {
        let (texels, size) = match texture {
            BEETLE | CLIMBER => ((31.0, 17.0), (40.0, 22.0)),
            _ => ((14.0, 30.0), (20.0, 34.0)),
        };
        self.scene.add(
            Pass::World,
            None,
            5,
            Visual::Sprite(Sprite {
                texture,
                source: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: texels.0,
                    height: texels.1,
                },
                size,
                anchor: (0.5, 1.0),
                tint: Color::WHITE,
            }),
            Transform::at(at.0, at.1),
        );
    }

    /// A graph's floors (green), walls (yellow-green) and links: jump arcs orange, falls blue,
    /// each traced along the arc the graph tested, a dot where it lands; cling meeting points as dots; fly and burrow
    /// links as straight lines to the zone's middle, violet.
    fn graph(&mut self, g: &PlatformGraph, p: &MoveProfile) {
        for s in g.spans() {
            match s.kind {
                SpanKind::Floor => self.line(&[s.a, s.b], 5.0, Color::srgb8(90, 210, 110, 255), 2),
                SpanKind::Wall { .. } => {
                    self.line(&[s.a, s.b], 5.0, Color::srgb8(200, 220, 80, 255), 2)
                }
                SpanKind::Fly | SpanKind::Burrow => {
                    let (w, h) = (s.b.0 - s.a.0, s.b.1 - s.a.1);
                    self.rect(s.a, (w, h), Color::linear(0.5, 0.3, 0.9, 0.18), 1);
                }
                SpanKind::Ceiling => {}
            }
        }
        for l in g.links() {
            match l.kind {
                LinkKind::Jump => {
                    self.line(&arc(p, l.leave, l.arrive, true), 2.5, jump_color(), 3);
                    self.dot(l.arrive, 5.0, jump_color(), 4);
                }
                LinkKind::Fall => {
                    self.line(&arc(p, l.leave, l.arrive, false), 2.5, fall_color(), 3);
                    self.dot(l.arrive, 5.0, fall_color(), 4);
                }
                LinkKind::Cling => self.dot(l.leave, 5.0, Color::srgb8(250, 250, 160, 255), 4),
                LinkKind::Fly | LinkKind::Burrow => self.line(
                    &[l.leave, l.arrive],
                    2.5,
                    Color::srgb8(160, 100, 240, 255),
                    3,
                ),
                LinkKind::Walk => self.dot(l.leave, 4.0, Color::srgb8(240, 240, 240, 255), 4),
            }
        }
    }

    /// A planned path, faint: from `from` along each leg (arcs traced) to the goal.
    /// With `halo`, drawn wide and soft under the graph's lines, so it shows beside them.
    fn path(&mut self, path: &PlatformPath, p: &MoveProfile, from: (f64, f64), halo: bool) {
        let mut pts = vec![from];
        for leg in &path.legs {
            match leg.kind {
                LinkKind::Jump | LinkKind::Fall => {
                    pts.push(leg.leave);
                    pts.extend(arc(p, leg.leave, leg.arrive, leg.kind == LinkKind::Jump));
                }
                _ => {
                    pts.push(leg.leave);
                    pts.push(leg.arrive);
                }
            }
        }
        pts.push(path.goal);
        if halo {
            // Raised by half its width, so it sits above the floor line, not over the ground.
            let raised: Vec<(f64, f64)> = pts.iter().map(|&(x, y)| (x, y - 6.0)).collect();
            self.line(&raised, 12.0, Color::linear(1.0, 1.0, 1.0, 0.4), 1);
        } else {
            let lifted: Vec<(f64, f64)> = pts.iter().map(|&(x, y)| (x, y - 3.0)).collect();
            self.line(&lifted, 3.0, Color::linear(1.0, 1.0, 1.0, 0.55), 4);
        }
    }
}

fn jump_color() -> Color {
    Color::srgb8(255, 160, 50, 255)
}

fn fall_color() -> Color {
    Color::srgb8(70, 150, 255, 255)
}

/// The arc from `leave` to `arrive`, rising first if `rise`: as the graph tests it.
fn arc(p: &MoveProfile, leave: (f64, f64), arrive: (f64, f64), rise: bool) -> Vec<(f64, f64)> {
    let dir = if arrive.0 >= leave.0 { 1.0 } else { -1.0 };
    let start = if rise {
        leave
    } else {
        (leave.0 + dir * p.size.0 as f64 / 2.0, leave.1)
    };
    let (vx, mut vy) = (
        dir * p.jump_speed,
        if rise { -p.jump_launch() } else { 0.0 },
    );
    let (mut x, mut y) = start;
    let mut pts = vec![leave, start];
    let dt = 1.0 / 240.0;
    for _ in 0..2400 {
        x += vx * dt;
        vy = (vy + p.gravity * dt).min(p.max_fall);
        y += vy * dt;
        if vy > 0.0 && y >= arrive.1 {
            break;
        }
        pts.push((x, y));
    }
    pts.push(arrive);
    pts
}

/// The glue's world for one strip: `solids`, the hopper's graph, and the platformer systems.
fn world(solids: Solids, flee_reach: u64) -> (World, Phases) {
    let mut world = World::new();
    world.insert_resource(Keys::default());
    world.insert_resource(PlatformNav {
        graphs: vec![PlatformGraph::build(
            &solids,
            &NavZones::default(),
            &hopper(),
        )],
    });
    world.insert_resource(Scenery(solids));
    world.insert_resource(PlatformKinds(vec![PlatformKind {
        graph: 0,
        follow: PlatformSettings {
            arrive_radius: 4.0,
            point_radius: 3.0,
            min_progress: 0.5,
            blocked_steps: 90,
        },
        chase_steps: 30,
        flee_reach,
    }]));
    world.insert_resource(PlatformBudget {
        per_step: 4,
        node_cap: 1000,
        retry_steps: 30,
    });
    let mut phases = Phases::new();
    phases.add(Phase::PrePhysics, platform_actions);
    phases.add(
        Phase::PrePhysics,
        plan_platform_routes.after("platform_actions"),
    );
    phases.add(
        Phase::PrePhysics,
        follow_platform_routes.after("plan_platform_routes"),
    );
    phases.build(&mut world).expect("the systems build");
    (world, phases)
}

fn spawn(world: &mut World, key: u32, at: (i32, i32), act: Option<PlatformAction>) -> Entity {
    world.spawn((
        Key(key),
        Kind(0),
        Body(Actor::new(
            IVec2::new(at.0 - 10, at.1 - 30),
            IVec2::new(20, 30),
            1,
            u32::MAX,
        )),
        PlatformAct::new(act),
    ))
}

/// The demo's controller: each creature's `PlatformMove`, acted on at the hopper's speeds and
/// gravity, as a game's controller (track C) would.
fn act(world: &mut World, vy: &mut [(Entity, f64)]) {
    let p = hopper();
    let solids = world.resource::<Scenery>().expect("scenery").0.clone();
    for (e, v) in vy.iter_mut() {
        let intent = world.get::<PlatformMove>(*e).map(|m| m.0);
        let body = &mut world.get_mut::<Body>(*e).expect("a body").0;
        let vx = match intent {
            Some(Intent::Run(d)) => d * p.walk,
            Some(Intent::Jump(d)) => {
                *v = -p.jump_launch();
                d * p.jump_speed
            }
            Some(Intent::Air(d)) => d * p.jump_speed,
            _ => 0.0,
        };
        body.move_x(vx * DT, &solids);
        *v = (*v + p.gravity * DT).min(p.max_fall);
        if body.move_y(*v * DT, &solids).is_some() {
            *v = 0.0;
            body.remainder.y = 0.0;
        }
    }
}

fn at(world: &World, e: Entity) -> (f64, f64) {
    feet(world.get::<Body>(e).expect("a body"))
}

fn moving(world: &World, e: Entity) -> Option<Intent> {
    world.get::<PlatformMove>(e).map(|m| m.0)
}

fn planned(world: &World, e: Entity) -> Option<PlatformPath> {
    world
        .get::<PlatformRoute>(e)
        .and_then(|r| r.follower())
        .map(|f| f.path().clone())
}

/// One step of a strip's record: where each creature stood, and the first one's planned path.
#[derive(Clone)]
struct Moment {
    feet: Vec<(f64, f64)>,
    path: Option<PlatformPath>,
    /// Where the first creature stood when its current path was planned.
    from: (f64, f64),
}

/// What a frame must show, left to right: the creatures, and the path's goal if it's drawn.
fn extent(moment: &Moment, show_path: bool) -> (f64, f64) {
    let mut xs: Vec<f64> = moment.feet.iter().map(|f| f.0).collect();
    if show_path && let Some(path) = &moment.path {
        xs.push(path.goal.0);
    }
    (
        xs.iter().cloned().fold(f64::MAX, f64::min),
        xs.iter().cloned().fold(f64::MIN, f64::max),
    )
}

/// One zoom for a whole strip: close enough to see the creatures, far enough that every frame
/// shows what it must.
fn strip_zoom(moments: &[&Moment], show_path: bool) -> f64 {
    moments
        .iter()
        .map(|m| {
            let (lo, hi) = extent(m, show_path);
            (900.0 / (hi - lo + 160.0)).clamp(0.9, 1.7)
        })
        .fold(f64::MAX, f64::min)
}

/// A strip frame at `zoom`: the room, the planned path faint, the creatures, the camera centred on
/// what it must show.
fn frame(moment: &Moment, textures: &[TextureId], show_path: bool, zoom: f64) -> Panel {
    let (lo, hi) = extent(moment, show_path);
    let half = 480.0 / zoom;
    let cx = ((lo + hi) / 2.0).clamp(half - 20.0, 1100.0 - half);
    let mut panel = Panel::new(&room(), (cx, 420.0), zoom);
    if show_path && let Some(path) = &moment.path {
        panel.path(path, &hopper(), moment.from, false);
    }
    for (f, &t) in moment.feet.iter().zip(textures) {
        panel.creature(t, *f);
    }
    panel
}

/// Draws `panel` at `size` (the viewport scaled into it) and reads it back; its own shapes are
/// added first and removed after.
async fn draw(
    gpu: &Gpu,
    renderer: &mut Renderer,
    panel: Panel,
    size: (u32, u32),
) -> Result<Vec<u8>, String> {
    for (id, shape) in &panel.shapes {
        renderer.add_shape(gpu, *id, shape.clone())?;
    }
    let target = Target::new(gpu, size);
    renderer.render(
        gpu,
        &panel.scene.frame(1.0, VIEWPORT),
        VIEWPORT,
        &target,
        clear(),
    );
    let rgba = read_rgba(gpu, &target).await;
    for (id, _) in &panel.shapes {
        renderer.remove_shape(*id);
    }
    rgba
}

/// Four frames side by side, with a light line between them.
fn strip(frames: Vec<Vec<u8>>) -> Vec<u8> {
    let mut out = vec![0u8; (STRIP.0 * STRIP.1 * 4) as usize];
    let row = (FRAME.0 * 4) as usize;
    for (i, rgba) in frames.iter().enumerate() {
        for y in 0..FRAME.1 as usize {
            let to = y * STRIP.0 as usize * 4 + i * row;
            out[to..to + row].copy_from_slice(&rgba[y * row..(y + 1) * row]);
        }
    }
    for i in 1..4usize {
        for y in 0..STRIP.1 as usize {
            for x in [i * FRAME.0 as usize - 1, i * FRAME.0 as usize] {
                let at = (y * STRIP.0 as usize + x) * 4;
                out[at..at + 4].copy_from_slice(&[230, 230, 240, 255]);
            }
        }
    }
    out
}

/// Runs a strip's world until the first creature arrives (or `limit` steps), recording every step.
fn record(
    world: &mut World,
    phases: &mut Phases,
    who: &[Entity],
    vy: &mut [(Entity, f64)],
    limit: usize,
) -> (Vec<Moment>, Option<usize>) {
    let mut moments: Vec<Moment> = Vec::new();
    for step in 0..limit {
        let before = at(world, who[0]);
        phases.run_step(world);
        let path = planned(world, who[0]);
        let from = match moments.last() {
            Some(last) if last.path == path => last.from,
            _ => before,
        };
        moments.push(Moment {
            feet: who.iter().map(|&e| at(world, e)).collect(),
            path,
            from,
        });
        if moving(world, who[0]) == Some(Intent::Arrived) {
            return (moments, Some(step));
        }
        act(world, vy);
    }
    (moments, None)
}

/// The steps a creature's feet were highest in each of its jumps.
fn jump_tops(moments: &[Moment]) -> Vec<usize> {
    let ys: Vec<f64> = moments.iter().map(|m| m.feet[0].1).collect();
    (1..ys.len().saturating_sub(1))
        .filter(|&i| ys[i] < ys[i - 1] && ys[i] <= ys[i + 1] && ys[i] < 455.0)
        .collect()
}

/// Every shot's name, in order.
pub const SHOTS: [&str; 6] = [
    "i1-graph",
    "i2-goto-strip",
    "i3-chase-strip",
    "i4-flee-strip",
    "i5-flyer",
    "i6-climber",
];

/// Every shot ([`SHOTS`]), each passed to `each` as `(name, rgba)`; `notice` gets what the graph
/// holds and what the creatures did.
pub async fn shots(
    gpu: &Gpu,
    mut each: impl FnMut(String, Vec<u8>) -> Result<(), String>,
    mut notice: impl FnMut(String),
) -> Result<(), String> {
    notice(format!("tier {:?}", gpu.tier()));
    let mut renderer = Renderer::with_samples(gpu, 4)?;
    renderer.load_atlas(gpu, &art())?;
    for (id, shape) in meshes() {
        renderer.add_shape(gpu, id, shape)?;
    }
    let p = hopper();

    // i1: the room and the hopper's graph.
    let solids = room();
    let g = PlatformGraph::build(&solids, &NavZones::default(), &p);
    let count = |k: LinkKind| g.links().iter().filter(|l| l.kind == k).count();
    let shelf_f = g.span_under((910.0, 320.0)).expect("shelf F is a floor");
    let onto_f = g.links().iter().filter(|l| l.to == shelf_f).count();
    let off_f = g.links().iter().filter(|l| l.from == shelf_f).count();
    notice(format!(
        "graph: {} spans; {} jumps, {} falls, {} walks; links onto shelf F: {onto_f}, off it: {off_f}",
        g.spans().len(),
        count(LinkKind::Jump),
        count(LinkKind::Fall),
        count(LinkKind::Walk),
    ));
    let mut panel = Panel::new(&solids, (540.0, 400.0), 0.86);
    panel.graph(&g, &p);
    each(
        "i1-graph".into(),
        draw(gpu, &mut renderer, panel, SIZE).await?,
    )?;

    // i2: going to the ledge.
    let (mut w, mut phases) = world(room(), 0);
    let e = spawn(
        &mut w,
        1,
        (40, 460),
        Some(PlatformAction::GoTo(Vec2::new(640.0, 390.0))),
    );
    let mut vy = vec![(e, 0.0)];
    let (moments, arrived) = record(&mut w, &mut phases, &[e], &mut vy, 600);
    let end = arrived.ok_or("the goer never arrived")?;
    let tops = jump_tops(&moments);
    notice(format!(
        "goto: arrived at step {end} at {:?}; jump tops at steps {tops:?}",
        moments[end].feet[0]
    ));
    let picks = [1, tops[0], tops[1], end];
    let zoom = strip_zoom(&picks.map(|i| &moments[i]), true);
    let mut rgba = Vec::new();
    for i in picks {
        rgba.push(
            draw(
                gpu,
                &mut renderer,
                frame(&moments[i], &[WANDERER], true, zoom),
                FRAME,
            )
            .await?,
        );
    }
    each("i2-goto-strip".into(), strip(rgba))?;

    // i3: a chase: the red one chases the walker heading for D.
    let (mut w, mut phases) = world(room(), 0);
    let chaser = spawn(&mut w, 1, (40, 460), Some(PlatformAction::Chase(Key(2))));
    let walker = spawn(
        &mut w,
        2,
        (240, 460),
        Some(PlatformAction::GoTo(Vec2::new(1000.0, 460.0))),
    );
    let mut vy = vec![(chaser, 0.0), (walker, 0.0)];
    let (moments, arrived) = record(&mut w, &mut phases, &[chaser, walker], &mut vy, 900);
    let end = arrived.ok_or("the chaser never caught up")?;
    notice(format!(
        "chase: caught up at step {end}: chaser at {:?}, walker at {:?}",
        moments[end].feet[0], moments[end].feet[1]
    ));
    // The last frame: the chaser landed on D and closing in, before the two overlap.
    let close = (1..=end)
        .find(|&i| {
            let (c, w) = (moments[i].feet[0], moments[i].feet[1]);
            c.1 == 460.0 && c.0 > 780.0 && (w.0 - c.0).abs() < 90.0
        })
        .unwrap_or(end);
    notice(format!("chase: closing in on D at step {close}"));
    let picks = [1, close / 3, 2 * close / 3, close];
    let zoom = strip_zoom(&picks.map(|i| &moments[i]), false);
    let mut rgba = Vec::new();
    for i in picks {
        rgba.push(
            draw(
                gpu,
                &mut renderer,
                frame(&moments[i], &[CHASER, WANDERER], false, zoom),
                FRAME,
            )
            .await?,
        );
    }
    each("i3-chase-strip".into(), strip(rgba))?;

    // i4: a flight from the beetle on A, to the floor farthest from it.
    let (mut w, mut phases) = world(room(), 60_000);
    let runner = spawn(&mut w, 1, (440, 460), Some(PlatformAction::Flee(Key(2))));
    let threat = spawn(&mut w, 2, (60, 460), None);
    let mut vy = vec![(runner, 0.0), (threat, 0.0)];
    let (moments, arrived) = record(&mut w, &mut phases, &[runner, threat], &mut vy, 900);
    let end = arrived.ok_or("the runner never got away")?;
    notice(format!(
        "flee: arrived at step {end} at {:?}, the threat at {:?}",
        moments[end].feet[0], moments[end].feet[1]
    ));
    let picks = [1, end / 3, 2 * end / 3, end];
    let zoom = strip_zoom(&picks.map(|i| &moments[i]), true);
    let mut rgba = Vec::new();
    for i in picks {
        rgba.push(
            draw(
                gpu,
                &mut renderer,
                frame(&moments[i], &[WANDERER, BEETLE], true, zoom),
                FRAME,
            )
            .await?,
        );
    }
    each("i4-flee-strip".into(), strip(rgba))?;

    // i5: a flyer over a wide pit, through an authored fly zone.
    let pit = Solids::new(
        vec![b(0, 460, 320, DEEP - 460), b(700, 460, 380, DEEP - 460)],
        None,
        64,
    );
    let zones = NavZones {
        fly: vec![(
            "the updraft".into(),
            TriggerShape::Box(Aabb::new(IVec2::new(260, 220), IVec2::new(500, 242))),
        )],
        burrow: Vec::new(),
    };
    let flyer = profile("[\"walk\", \"jump\", \"fly\"]");
    let g = PlatformGraph::build(&pit, &zones, &flyer);
    let route = g
        .plan((100.0, 460.0), (950.0, 460.0), 1000)
        .map_err(|e| format!("the flyer has no path: {e:?}"))?;
    notice(format!(
        "flyer: path legs {:?}",
        route.legs.iter().map(|l| l.kind).collect::<Vec<_>>()
    ));
    let mut panel = Panel::new(&pit, (540.0, 400.0), 0.86);
    panel.graph(&g, &flyer);
    panel.path(&route, &flyer, (100.0, 460.0), true);
    panel.creature(WANDERER, (100.0, 460.0));
    each(
        "i5-flyer".into(),
        draw(gpu, &mut renderer, panel, SIZE).await?,
    )?;

    // i6: a climber over a tower.
    let tower = Solids::new(
        vec![b(0, 460, 1080, DEEP - 460), b(480, 220, 120, 240)],
        None,
        64,
    );
    let climber = profile("[\"walk\", \"cling\"]");
    let g = PlatformGraph::build(&tower, &NavZones::default(), &climber);
    let route = g
        .plan((150.0, 460.0), (900.0, 460.0), 1000)
        .map_err(|e| format!("the climber has no path: {e:?}"))?;
    notice(format!(
        "climber: path legs {:?}",
        route.legs.iter().map(|l| l.kind).collect::<Vec<_>>()
    ));
    let mut panel = Panel::new(&tower, (540.0, 380.0), 0.86);
    panel.graph(&g, &climber);
    panel.path(&route, &climber, (150.0, 460.0), true);
    panel.creature(CLIMBER, (150.0, 460.0));
    each(
        "i6-climber".into(),
        draw(gpu, &mut renderer, panel, SIZE).await?,
    )?;
    Ok(())
}

/// Each shot's size, by its name.
pub fn size_of(name: &str) -> (u32, u32) {
    if name.ends_with("-strip") {
        STRIP
    } else {
        SIZE
    }
}

/// A shot as PNG bytes.
pub fn png(name: &str, rgba: Vec<u8>) -> Result<Vec<u8>, String> {
    Image::new(size_of(name), rgba)?.encode_png()
}
