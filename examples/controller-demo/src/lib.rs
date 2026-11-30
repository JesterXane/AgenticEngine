//! Track C shown (`DECISIONS.md`, 2026-11-18, "Track C, the platformer controller" through "Track
//! C's demo, and lanternfold's reload"): side-on rooms drawn in code, each run by the real
//! controller (`engine-platformer`) at 60 steps a second with lanternfold's tuning (a body 56 by
//! 120, running 430, jumping 270). Each move is a time-lapse: the body drawn every few steps,
//! fainter the older, over the path its feet took.
//!
//! - **c1 to c7:** the moves: run and a held jump; a tap against a held jump; a double jump; a
//!   wall cling and leap; a dash; a glide; a slide down a steep slope.
//! - **c8:** the F7 arc preview over a room: held, tap and double, stopped by a wall.
//! - **c9:** a takeover move in a water zone (the demo's own float move, not an engine one).
//! - **c10:** one tuning's preview before and after a change to its jump.
//! - **c11 to c18:** track B2, B3 and B5 (`track_b`): one-way ledges, lifts and squishes, corner
//!   correction, the ledge climb-up, no-cling walls, ice and thorns.

pub mod play;
mod track_b;

use engine_core::vec::IVec2;
use engine_physics::{Aabb, Actor, GroundLine, SolidBox, Solids, TriggerShape};
use engine_platformer::{
    Arc, ArcKind, Controls, Event, Motion, Move, MoveStep, MoveZone, Moves, Powers, Tuning,
    preview, read_tuning,
};
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::image::Image;
use engine_render::light::LightRange;
use engine_render::renderer::Renderer;
use engine_render::scene::{MeshId, Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::shapes::{Cap, Join, Paint, Part, Path, Shape, Stroke};
use engine_render::transform::Transform;

pub const SIZE: (u32, u32) = (960, 540);
const VIEWPORT: (f64, f64) = (960.0, 540.0);

const FIGURE: TextureId = TextureId(1);
const UNIT_BOX: MeshId = MeshId(1);
const FIRST_SHAPE: u32 = 100;

const DT: f64 = 1.0 / 60.0;
const FLOOR: i32 = 1000;
const BODY: (f64, f64) = (56.0, 120.0);
/// lanternfold's tuning, the engine's test copy.
const TUNING: &str = include_str!("../../../engine/platformer/tests/data/movement.toml");

fn tuning() -> Tuning {
    read_tuning(TUNING).expect("the tuning reads")
}

fn b(x: i32, y: i32, w: i32, h: i32) -> SolidBox {
    SolidBox {
        aabb: Aabb::new(IVec2::new(x, y), IVec2::new(w, h)),
        layer: 1,
        height: None,
    }
}

/// A floor at y 1000 from x -2000 to 6000, deep, and `more`.
fn room(more: Vec<SolidBox>) -> Solids {
    let mut boxes = vec![b(-2000, FLOOR, 8000, 1000)];
    boxes.extend(more);
    Solids::new(boxes, None, 64)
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

/// A hooded figure 14 by 30 texels in white, tinted per trail.
fn art() -> AtlasBuilder {
    let mut atlas = AtlasBuilder::new(0);
    atlas.add(
        FIGURE,
        painted(14, 30, |x, y| {
            let (dx, dy) = (x as i32 * 2 - 13, y as i32 * 2 - 7);
            let face = dx * dx + dy * dy <= 30;
            let hood = y < 10 && (dx * dx + dy * dy <= 64);
            let body = y >= 7 && (1..=12).contains(&x) && (y >= 12 || (2..=11).contains(&x));
            if face {
                [250, 236, 220, 255]
            } else if hood || body {
                [255, 255, 255, 255]
            } else {
                [0, 0, 0, 0]
            }
        }),
    );
    atlas
}

/// A run's record: the feet every step, and what happened when.
struct Trail {
    feet: Vec<(f64, f64)>,
    events: Vec<(usize, Event)>,
}

/// The body standing at x `x` on the floor.
fn body_at(x: f64) -> (Motion, Actor) {
    (
        Motion::new(),
        Actor::new(
            IVec2::new(x as i32, FLOOR - BODY.1 as i32),
            IVec2::new(BODY.0 as i32, BODY.1 as i32),
            1,
            u32::MAX,
        ),
    )
}

fn feet_of(a: &Actor) -> (f64, f64) {
    (
        a.pos.x as f64 + a.remainder.x + BODY.0 / 2.0,
        (a.pos.y + a.size.y) as f64 + a.remainder.y,
    )
}

/// `steps` steps from `start`, with `powers`, the controls from `script`, among `solids`; with
/// `moves`, through its takeover moves.
fn run(
    start: (Motion, Actor),
    powers: Powers,
    solids: &Solids,
    steps: usize,
    script: impl Fn(usize, &Motion) -> Controls,
    mut moves: Option<&mut Moves>,
    t: &Tuning,
) -> Trail {
    let (mut m, mut a) = start;
    let mut trail = Trail {
        feet: vec![feet_of(&a)],
        events: Vec::new(),
    };
    for step in 0..steps {
        let c = script(step, &m);
        let happened = match moves.as_deref_mut() {
            Some(mv) => mv.step(&mut m, &mut a, &c, powers, t, solids, DT),
            None => m.step(&mut a, &c, powers, t, solids, DT),
        };
        trail.events.extend(happened.into_iter().map(|e| (step, e)));
        trail.feet.push(feet_of(&a));
    }
    trail
}

/// A `Landed` from standing still: gravity's one step stopped by the floor, every step it stands.
fn standing(e: &Event) -> bool {
    matches!(e, Event::Landed(speed) if *speed < 150.0)
}

/// The events' names in order, for the notices.
fn named(trail: &Trail) -> String {
    trail
        .events
        .iter()
        .filter(|(_, e)| !standing(e))
        .map(|(step, e)| {
            let what = match e {
                Event::Jumped => "jumped".to_string(),
                Event::DoubleJumped => "double jumped".to_string(),
                Event::WallJumped(_) => "wall jumped".to_string(),
                Event::Dashed => "dashed".to_string(),
                Event::Landed(_) => "landed".to_string(),
                Event::Clung(_) => "clung".to_string(),
                Event::Hazard(_) => "touched a hazard".to_string(),
            };
            format!("{what} at {step}")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// A scene and the shapes made for it.
struct Panel {
    scene: Scene,
    shapes: Vec<(MeshId, Shape)>,
}

impl Panel {
    /// `solids` seen so that `bounds` (min and max corners) fills the frame with a margin.
    fn new(solids: &Solids, bounds: ((f64, f64), (f64, f64))) -> Panel {
        let ((x0, y0), (x1, y1)) = bounds;
        let zoom = (960.0 / (x1 - x0 + 240.0)).min(540.0 / (y1 - y0 + 200.0));
        let mut scene = Scene::default();
        scene.teleport_view(View::new(((x0 + x1) / 2.0, (y0 + y1) / 2.0), zoom));
        scene
            .teleport_lighting(vec![LightRange::new(
                -10..=10,
                Color::linear(0.9, 0.9, 0.95, 1.0),
            )])
            .expect("one ambient range");
        let mut panel = Panel {
            scene,
            shapes: Vec::new(),
        };
        for (_, s) in solids.live_boxes() {
            let (p, size) = (s.aabb.pos, s.aabb.size);
            let at = (p.x as f64, p.y as f64);
            panel.rect(
                at,
                (size.x as f64, size.y as f64),
                Color::srgb8(92, 74, 60, 255),
                0,
            );
            panel.rect(at, (size.x as f64, 6.0), Color::srgb8(132, 108, 82, 255), 0);
        }
        for line in solids.lines() {
            let pts: Vec<(f64, f64)> = line
                .points()
                .iter()
                .map(|p| (p.x as f64, p.y as f64))
                .collect();
            let mut fill = pts.clone();
            fill.push((pts.last().unwrap().0, 2000.0));
            fill.push((pts[0].0, 2000.0));
            panel.polygon(&fill, Color::srgb8(92, 74, 60, 255));
            panel.line(&pts, 6.0, Color::srgb8(132, 108, 82, 255), 0);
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

    fn next_id(&self) -> MeshId {
        MeshId(FIRST_SHAPE + self.shapes.len() as u32)
    }

    fn add_shape(&mut self, shape: Shape, layer: i32) {
        let id = self.next_id();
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

    fn polygon(&mut self, points: &[(f64, f64)], color: Color) {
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
            0,
        );
    }

    fn line(&mut self, points: &[(f64, f64)], width: f32, color: Color, layer: i32) {
        if points.len() < 2 {
            return;
        }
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

    /// The figure with its feet at `feet`, tinted `rgb` at `alpha`.
    fn figure(&mut self, feet: (f64, f64), rgb: (f32, f32, f32), alpha: f32, layer: i32) {
        self.scene.add(
            Pass::World,
            None,
            layer,
            Visual::Sprite(Sprite {
                texture: FIGURE,
                source: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 14.0,
                    height: 30.0,
                },
                size: BODY,
                anchor: (0.5, 1.0),
                tint: Color::linear(rgb.0, rgb.1, rgb.2, alpha),
            }),
            Transform::at(feet.0, feet.1),
        );
    }

    /// A trail: its feet's path, and the figure every `every` steps, fainter the older, the last
    /// one solid.
    fn trail(&mut self, trail: &Trail, rgb: (f32, f32, f32), every: usize) {
        let path: Vec<(f64, f64)> = trail.feet.iter().map(|&(x, y)| (x, y - 2.0)).collect();
        self.line(&path, 4.0, Color::linear(rgb.0, rgb.1, rgb.2, 0.9), 3);
        let n = trail.feet.len();
        let picks: Vec<usize> = (0..n).step_by(every).chain([n - 1]).collect();
        for (k, &i) in picks.iter().enumerate() {
            let age = k as f32 / (picks.len() - 1).max(1) as f32;
            let last = i == n - 1;
            let alpha = if last { 1.0 } else { 0.15 + 0.45 * age };
            self.figure(trail.feet[i], rgb, alpha, if last { 6 } else { 4 });
        }
    }

    /// Previewed arcs: held white, tap yellow, double pink; a dot where each ends.
    fn arcs(&mut self, arcs: &[Arc]) {
        for arc in arcs {
            let color = match arc.kind {
                ArcKind::Held => Color::linear(1.0, 1.0, 1.0, 1.0),
                ArcKind::Tap => Color::linear(1.0, 0.85, 0.2, 1.0),
                ArcKind::Double => Color::linear(1.0, 0.45, 0.75, 1.0),
            };
            self.line(&arc.points, 5.0, color, 3);
            let end = *arc.points.last().unwrap();
            self.rect((end.0 - 7.0, end.1 - 7.0), (14.0, 14.0), color, 4);
            // The body where the arc ends: the arc traces its feet, the middle of its box.
            self.figure(end, (0.6, 0.6, 0.65), 0.35, 2);
        }
    }
}

/// Every trail's feet, for framing.
fn bounds(trails: &[&Trail], extra: &[(f64, f64)]) -> ((f64, f64), (f64, f64)) {
    let pts = trails
        .iter()
        .flat_map(|t| t.feet.iter())
        .chain(extra.iter());
    let (mut lo, mut hi) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for &(x, y) in pts {
        lo = (lo.0.min(x - 40.0), lo.1.min(y - BODY.1 - 20.0));
        hi = (hi.0.max(x + 40.0), hi.1.max(y + 40.0));
    }
    (lo, hi)
}

async fn draw(gpu: &Gpu, renderer: &mut Renderer, panel: Panel) -> Result<Vec<u8>, String> {
    for (id, shape) in &panel.shapes {
        renderer.add_shape(gpu, *id, shape.clone())?;
    }
    let target = Target::new(gpu, SIZE);
    renderer.render(
        gpu,
        &panel.scene.frame(1.0, VIEWPORT),
        VIEWPORT,
        &target,
        Color::srgb8(150, 160, 186, 255),
    );
    let rgba = read_rgba(gpu, &target).await;
    for (id, _) in &panel.shapes {
        renderer.remove_shape(*id);
    }
    rgba
}

/// The demo's takeover move: floating in water, rising at 40 a second, moving with the stick at a
/// third of the run. At the surface it leaves the zone, falls back in and floats again. A game's move, written here; the engine ships none.
#[derive(Clone, Debug)]
struct Float;

impl Move for Float {
    fn boxed(&self) -> Box<dyn Move> {
        Box::new(self.clone())
    }

    fn step(
        &mut self,
        motion: &mut Motion,
        actor: &mut Actor,
        c: &Controls,
        t: &Tuning,
        solids: &Solids,
        dt: f64,
    ) -> MoveStep {
        motion.vel = (c.run * t.run / 3.0, -40.0);
        actor.move_x(motion.vel.0 * dt, solids);
        actor.move_y(motion.vel.1 * dt, solids);
        MoveStep::default()
    }
}

/// Every shot's name, in order.
pub const SHOTS: [&str; 18] = [
    "c1-run-jump",
    "c2-tap-held",
    "c3-double",
    "c4-wall",
    "c5-dash",
    "c6-glide",
    "c7-slide",
    "c8-preview",
    "c9-water",
    "c10-reload",
    "c11-one-way",
    "c12-lift",
    "c13-squish",
    "c14-corner",
    "c15-climb",
    "c16-no-cling",
    "c17-slippery",
    "c18-hazard",
];

const TEAL: (f32, f32, f32) = (0.12, 0.42, 0.5);
const RED: (f32, f32, f32) = (0.65, 0.12, 0.1);

/// Running right, jump pressed at step `at` and held until `held_until`; stopping once down again.
fn right_and_jump(at: usize, held_until: usize) -> impl Fn(usize, &Motion) -> Controls {
    move |step, m| Controls {
        run: if step > at + 2 && m.on_ground {
            0.0
        } else {
            1.0
        },
        jump_pressed: step == at,
        jump_held: step >= at && step < held_until,
        ..Controls::default()
    }
}

/// Every shot ([`SHOTS`]), each passed to `each` as `(name, rgba)`; `notice` gets what the
/// controller did in each.
pub async fn shots(
    gpu: &Gpu,
    mut each: impl FnMut(String, Vec<u8>) -> Result<(), String>,
    mut notice: impl FnMut(String),
) -> Result<(), String> {
    notice(format!("tier {:?}", gpu.tier()));
    let mut renderer = Renderer::with_samples(gpu, 4)?;
    renderer.load_atlas(gpu, &art())?;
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
    let t = tuning();
    let none = Powers::default();

    // c1: run and a held jump.
    let solids = room(Vec::new());
    let trail = run(
        body_at(0.0),
        none,
        &solids,
        66,
        right_and_jump(14, 66),
        None,
        &t,
    );
    notice(format!("run-jump: {}", named(&trail)));
    let mut panel = Panel::new(&solids, bounds(&[&trail], &[]));
    panel.trail(&trail, TEAL, 6);
    each("c1-run-jump".into(), draw(gpu, &mut renderer, panel).await?)?;

    // c2: a tap (red) against a held jump (teal), from the same spot.
    let held = run(
        body_at(0.0),
        none,
        &solids,
        60,
        right_and_jump(4, 60),
        None,
        &t,
    );
    let tap = run(
        body_at(0.0),
        none,
        &solids,
        60,
        right_and_jump(4, 5),
        None,
        &t,
    );
    let peak = |tr: &Trail| FLOOR as f64 - tr.feet.iter().map(|f| f.1).fold(f64::MAX, f64::min);
    notice(format!(
        "tap-held: held rose {:.1}, tap rose {:.1}",
        peak(&held),
        peak(&tap)
    ));
    let mut panel = Panel::new(&solids, bounds(&[&held, &tap], &[]));
    panel.trail(&tap, RED, 6);
    panel.trail(&held, TEAL, 6);
    each("c2-tap-held".into(), draw(gpu, &mut renderer, panel).await?)?;

    // c3: a double jump, pressed again at the top.
    let double = Powers {
        double_jump: true,
        ..none
    };
    let trail = run(
        body_at(0.0),
        double,
        &solids,
        90,
        |step, _: &Motion| Controls {
            run: 1.0,
            jump_pressed: step == 4 || step == 26,
            jump_held: step >= 4,
            ..Controls::default()
        },
        None,
        &t,
    );
    notice(format!(
        "double: {}; rose {:.1}",
        named(&trail),
        peak(&trail)
    ));
    let mut panel = Panel::new(&solids, bounds(&[&trail], &[]));
    panel.trail(&trail, TEAL, 6);
    each("c3-double".into(), draw(gpu, &mut renderer, panel).await?)?;

    // c4: into a wall, cling and slide, then leap off it.
    let walled = room(vec![b(400, -400, 200, 1400)]);
    let wall = Powers {
        wall_jump: true,
        ..none
    };
    let trail = run(
        body_at(180.0),
        wall,
        &walled,
        110,
        |step, _: &Motion| Controls {
            run: if step <= 70 { 1.0 } else { -1.0 },
            jump_pressed: step == 6 || step == 70,
            jump_held: (6..30).contains(&step) || (70..95).contains(&step),
            ..Controls::default()
        },
        None,
        &t,
    );
    notice(format!("wall: {}", named(&trail)));
    let mut panel = Panel::new(&walled, bounds(&[&trail], &[(600.0, 700.0)]));
    panel.trail(&trail, TEAL, 5);
    each("c4-wall".into(), draw(gpu, &mut renderer, panel).await?)?;

    // c5: a dash at the top of a jump.
    let dash = Powers { dash: true, ..none };
    let trail = run(
        body_at(0.0),
        dash,
        &solids,
        60,
        |step, _: &Motion| Controls {
            run: 1.0,
            jump_pressed: step == 4,
            jump_held: (4..26).contains(&step),
            dash_pressed: step == 24,
            ..Controls::default()
        },
        None,
        &t,
    );
    notice(format!("dash: {}", named(&trail)));
    let mut panel = Panel::new(&solids, bounds(&[&trail], &[]));
    panel.trail(&trail, TEAL, 3);
    each("c5-dash".into(), draw(gpu, &mut renderer, panel).await?)?;

    // c6: a glide off a high ledge, against a plain fall (red).
    let ledge = room(vec![b(-600, 500, 700, 500)]);
    let glide = Powers {
        glide: true,
        ..none
    };
    let start = || {
        let (m, mut a) = body_at(0.0);
        a.pos = IVec2::new(-60, 500 - BODY.1 as i32);
        (m, a)
    };
    // The same held jump both times: holding jump glides only with the power.
    let held_jump = |step: usize, _: &Motion| Controls {
        run: 1.0,
        jump_pressed: step == 2,
        jump_held: step >= 2,
        ..Controls::default()
    };
    let gliding = run(start(), glide, &ledge, 150, held_jump, None, &t);
    let falling = run(start(), none, &ledge, 150, held_jump, None, &t);
    let land = |tr: &Trail| {
        tr.events
            .iter()
            .find(|(_, e)| matches!(e, Event::Landed(_)) && !standing(e))
            .map(|(s, _)| *s)
    };
    notice(format!(
        "glide: landed at step {:?} gliding, {:?} falling; {:.0} and {:.0} across",
        land(&gliding),
        land(&falling),
        gliding.feet.last().unwrap().0,
        falling.feet.last().unwrap().0
    ));
    let mut panel = Panel::new(&ledge, bounds(&[&gliding, &falling], &[]));
    panel.trail(&falling, RED, 8);
    panel.trail(&gliding, TEAL, 8);
    each("c6-glide".into(), draw(gpu, &mut renderer, panel).await?)?;

    // c7: a slide down a slope too steep to stand on (53°).
    let slope = room(Vec::new()).with_lines(vec![GroundLine::new(
        vec![
            IVec2::new(-400, 500),
            IVec2::new(0, 500),
            IVec2::new(450, 1000),
        ],
        1,
    )]);
    let slid = run(
        {
            let (m, mut a) = body_at(0.0);
            a.pos = IVec2::new(-200, 500 - BODY.1 as i32);
            (m, a)
        },
        none,
        &slope,
        90,
        |step, _: &Motion| Controls {
            run: if step < 30 { 1.0 } else { 0.0 },
            ..Controls::default()
        },
        None,
        &t,
    );
    notice(format!(
        "slide: from {:?} to {:?}",
        slid.feet[0],
        slid.feet.last().unwrap()
    ));
    let mut panel = Panel::new(&slope, bounds(&[&slid], &[]));
    panel.trail(&slid, TEAL, 6);
    each("c7-slide".into(), draw(gpu, &mut renderer, panel).await?)?;

    // c8: the arc preview: held, tap and double, with a wall ahead.
    let previewed = room(vec![b(560, 300, 120, 700)]);
    let (mut m, mut a) = body_at(100.0);
    for _ in 0..5 {
        m.step(&mut a, &Controls::default(), double, &t, &previewed, DT);
    }
    let arcs = preview(&m, &a, double, &t, &previewed);
    notice(format!(
        "preview: {}",
        arcs.iter()
            .map(|arc| format!(
                "{:?} {} at x {:.0}",
                arc.kind,
                if arc.landed { "landed" } else { "hit" },
                arc.points.last().unwrap().0
            ))
            .collect::<Vec<_>>()
            .join("; ")
    ));
    let all: Vec<(f64, f64)> = arcs.iter().flat_map(|x| x.points.clone()).collect();
    let mut panel = Panel::new(&previewed, bounds(&[], &all));
    panel.arcs(&arcs);
    panel.figure(feet_of(&a), TEAL, 1.0, 6);
    each("c8-preview".into(), draw(gpu, &mut renderer, panel).await?)?;

    // c9: walking into water: the zone's takeover move floats the body.
    let pool = room(Vec::new());
    let water = MoveZone {
        name: "water".into(),
        shape: TriggerShape::Box(Aabb::new(IVec2::new(300, 700), IVec2::new(600, 300))),
        needs_climb: false,
        start: |_| Box::new(Float),
    };
    let mut moves = Moves::new(vec![water]);
    let mut began_at = None;
    let (mut m, mut a) = body_at(0.0);
    let mut trail = Trail {
        feet: vec![feet_of(&a)],
        events: Vec::new(),
    };
    for step in 0..150 {
        let c = Controls {
            run: 1.0,
            ..Controls::default()
        };
        moves.step(&mut m, &mut a, &c, none, &t, &pool, DT);
        if began_at.is_none() && moves.began() == Some("water") {
            began_at = Some(step);
        }
        trail.feet.push(feet_of(&a));
    }
    notice(format!(
        "water: the float began at step {began_at:?}; ended at {:?}; active at the end {:?}",
        trail.feet.last().unwrap(),
        moves.active()
    ));
    let mut panel = Panel::new(&pool, bounds(&[&trail], &[(300.0, 700.0), (900.0, 1000.0)]));
    panel.rect(
        (300.0, 700.0),
        (600.0, 300.0),
        Color::linear(0.15, 0.45, 0.9, 0.35),
        5,
    );
    panel.trail(&trail, TEAL, 14);
    each("c9-water".into(), draw(gpu, &mut renderer, panel).await?)?;

    // c10: one tuning's preview before (white) and after (pink) its jump height is raised.
    let changed = read_tuning(&TUNING.replace("jump_height = 270.0", "jump_height = 380.0"))
        .expect("the changed tuning reads");
    let open = room(Vec::new());
    let (mut m, mut a) = body_at(100.0);
    for _ in 0..5 {
        m.step(&mut a, &Controls::default(), none, &t, &open, DT);
    }
    let before = preview(&m, &a, none, &t, &open);
    let after = preview(&m, &a, none, &changed, &open);
    let top =
        |arcs: &[Arc]| FLOOR as f64 - arcs[0].points.iter().map(|p| p.1).fold(f64::MAX, f64::min);
    notice(format!(
        "reload: the held jump rose {:.1} before and {:.1} after",
        top(&before),
        top(&after)
    ));
    let all: Vec<(f64, f64)> = before
        .iter()
        .chain(after.iter())
        .flat_map(|x| x.points.clone())
        .collect();
    let mut panel = Panel::new(&open, bounds(&[], &all));
    panel.arcs(&before[..1]);
    let mut raised = after[0].clone();
    raised.kind = ArcKind::Double;
    panel.arcs(&[raised]);
    panel.figure(feet_of(&a), TEAL, 1.0, 6);
    each("c10-reload".into(), draw(gpu, &mut renderer, panel).await?)?;
    track_b::shots(gpu, &mut renderer, &mut each, &mut notice).await?;
    Ok(())
}

/// Each shot's size: all are single frames.
pub fn size_of(_: &str) -> (u32, u32) {
    SIZE
}

/// A shot as PNG bytes.
pub fn png(name: &str, rgba: Vec<u8>) -> Result<Vec<u8>, String> {
    Image::new(size_of(name), rgba)?.encode_png()
}
