//! Track H shown (`DECISIONS.md`, 2026-11-18, "Track H, the combat kit" through "Track H's demo
//! document"): small side-on scenes drawn in code, each run by the real combat kit
//! (`engine-combat`) stepped at 60 a second. Hit shapes draw translucent red, hurt shapes blue,
//! the flare's ring warm.
//!
//! - **h1:** a beetle's shapes on its bones (shell and thorns on the body, a bite on the jaw, on
//!   only during the bite clip's frames 2 to 4), idle and mid-bite.
//! - **h2:** a strip of a bite landing: the wanderer walking in; the touch (a lantern lost, the
//!   hurt hop); blinking through the safe time; the safe time over.
//! - **h3:** a strip of a flare's ring growing from the lantern and reaching two beetles in turn,
//!   each stunned and pushed away as it's reached.
//! - **h4:** the beetle and the sturdy variant, which differs only in data (the flare doesn't stun
//!   it), before and half a second after one flare.

use engine_combat::{Area, CombatShapes, Layers, Posed, Role, Vitals, meets};
use engine_core::transform::{Affine, Transform as Place};
use engine_physics::TriggerShape;
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::image::Image;
use engine_render::light::LightRange;
use engine_render::renderer::Renderer;
use engine_render::scene::{MeshId, NodeId, Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::shapes::{Paint, Part, Path, Shape};
use engine_render::transform::Transform;

/// A single shot's size, a strip frame's, and a strip's (four frames across).
pub const SIZE: (u32, u32) = (960, 540);
pub const FRAME: (u32, u32) = (480, 270);
pub const STRIP: (u32, u32) = (4 * FRAME.0, FRAME.1);
const VIEWPORT: (f64, f64) = (960.0, 540.0);

const WANDERER: TextureId = TextureId(1);
const BEETLE: TextureId = TextureId(2);
const LANTERN: TextureId = TextureId(3);
const STURDY: TextureId = TextureId(4);
const GROUND: MeshId = MeshId(1);
const WALL: MeshId = MeshId(2);
const UNIT_BOX: MeshId = MeshId(3);
const UNIT_DISC: MeshId = MeshId(4);

const FLOOR: f64 = 440.0;
const LAYER: i32 = 3;
const DT: f64 = 1.0 / 60.0;

/// The beetle: its shell (hurt) and thorns (hit) on its body bone, and a bite (hit) on its jaw,
/// on only during the bite clip's frames 2 to 4; harmless while stunned.
const BEETLE_FILE: &str = r#"
[defaults]
damage = 4
impulse = [180, 630]
hitstop = [0.25, 0.1]

[target]
health = 4
safe = 0.0

[responses]
harmless_while_stunned = true

[[hurt]]
name = "shell"
bone = "body"
layer = "creature"
box = [-62, -66, 124, 66]

[[hit]]
name = "thorns"
bone = "body"
mask = ["wanderer"]
box = [-50, -58, 100, 30]

[[hit]]
name = "bite"
bone = "jaw"
mask = ["wanderer"]
circle = [-16, 0, 14]
clip = "bite"
frames = [2, 4]
"#;

/// The sturdy variant: the same shapes, differing only in data: it bites twice as hard, takes
/// twice the beating, and a flare doesn't stun it.
const STURDY_FILE: &str = r#"
[defaults]
damage = 8
impulse = [180, 630]

[target]
health = 8
safe = 0.0

[responses]
harmless_while_stunned = true
stunned_by = []

[[hurt]]
name = "shell"
bone = "body"
layer = "creature"
box = [-62, -66, 124, 66]

[[hit]]
name = "thorns"
bone = "body"
mask = ["wanderer"]
box = [-50, -58, 100, 30]
"#;

/// The wanderer: three lanterns in quarters, a second safe after a hit, its body drawn in 4 a side.
const WANDERER_FILE: &str = r#"
[target]
health = 12
safe = 1.0

[[hurt]]
name = "body"
layer = "wanderer"
box = [4, 4, 32, 56]
"#;

fn layers() -> Layers {
    Layers::new(&["wanderer", "creature"]).expect("two layers")
}

fn shapes(file: &str) -> CombatShapes {
    CombatShapes::read(file, &layers()).expect("the demo's files read")
}

fn vitals(shapes: &CombatShapes) -> Vitals {
    Vitals::with_responses(
        shapes.target().expect("a target"),
        shapes.responses().clone(),
    )
}

/// The flare's ring: 520 out over 0.4 s, stunning creatures 1.5 s and pushing them away.
fn flare(from: f64) -> Area {
    Area::new(
        "flare",
        (from, FLOOR - 30.0),
        520.0,
        0.4,
        layers().bit("creature").expect("a layer"),
        engine_combat::HitEffect {
            stun: 1.5,
            push: (720.0, 6.0),
            ..engine_combat::HitEffect::default()
        },
    )
}

fn clear() -> Color {
    Color::srgb8(38, 44, 72, 255)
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

/// A beetle 31 by 17 texels: a domed shell of `shell` (sRGB) from row 3 down, its thorns of `thorns`
/// standing on the dome's edge.
fn beetle_art(shell: [u8; 3], thorns: [u8; 3]) -> Image {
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
            [thorns[0], thorns[1], thorns[2], 255]
        } else {
            [0, 0, 0, 0]
        }
    })
}

fn art() -> AtlasBuilder {
    let mut atlas = AtlasBuilder::new(0);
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
    atlas.add(BEETLE, beetle_art([168, 44, 40], [70, 20, 20]));
    atlas.add(STURDY, beetle_art([70, 150, 80], [24, 60, 30]));
    atlas.add(
        LANTERN,
        painted(8, 10, |x, y| {
            if x == 0 || x == 7 || y == 0 || y == 9 || y == 1 {
                [40, 30, 26, 255]
            } else {
                [255, 196, 96, 255]
            }
        }),
    );
    atlas
}

fn meshes() -> [(MeshId, Shape); 4] {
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
        (
            WALL,
            fill(
                Path::rect(0.0, 0.0, 960.0, FLOOR as f32),
                Color::srgb8(150, 146, 156, 255),
            ),
        ),
        (UNIT_BOX, fill(Path::rect(0.0, 0.0, 1.0, 1.0), Color::WHITE)),
        (UNIT_DISC, fill(Path::circle(0.0, 0.0, 1.0), Color::WHITE)),
    ]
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

fn stage() -> Scene {
    let mut scene = Scene::default();
    scene.teleport_view(View::new((480.0, 345.0), 1.4));
    scene
        .teleport_lighting(vec![LightRange::new(
            -10..=10,
            Color::linear(0.6, 0.6, 0.7, 1.0),
        )])
        .expect("one ambient range");
    for mesh in [GROUND, WALL] {
        let v = Visual::Mesh {
            mesh,
            tint: Color::WHITE,
        };
        scene.add(Pass::World, None, 0, v, Transform::IDENTITY);
    }
    scene
}

/// A posed shape drawn behind the figures (so their colours stay true): hit red, hurt blue,
/// translucent and unlit.
fn draw_shape(scene: &mut Scene, posed: &Posed) {
    let tint = match posed.role {
        Role::Hit { .. } => Color::linear(0.95, 0.1, 0.06, 0.55),
        Role::Hurt { .. } => Color::linear(0.1, 0.35, 1.0, 0.45),
    };
    let (mesh, at) = match &posed.shape {
        TriggerShape::Box(b) => (
            UNIT_BOX,
            Transform {
                translation: (b.pos.x as f64, b.pos.y as f64),
                rotation: 0.0,
                scale: (b.size.x as f64, b.size.y as f64),
            },
        ),
        TriggerShape::Circle(c) => (
            UNIT_DISC,
            Transform {
                translation: (c.centre().x as f64, c.centre().y as f64),
                rotation: 0.0,
                scale: (c.radius() as f64, c.radius() as f64),
            },
        ),
        TriggerShape::Polygon(p) => {
            let b = TriggerShape::Polygon(p.clone()).bounds();
            (
                UNIT_BOX,
                Transform {
                    translation: (b.pos.x as f64, b.pos.y as f64),
                    rotation: 0.0,
                    scale: (b.size.x as f64, b.size.y as f64),
                },
            )
        }
    };
    let node = scene.add(
        Pass::World,
        None,
        LAYER - 1,
        Visual::Mesh { mesh, tint },
        at,
    );
    scene.set_lit(node, 0.0);
}

/// The beetle's body bone: its root on the floor at `x`, tipped by `tilt` (radians, stunned).
fn body_bone(x: f64, tilt: f64) -> Affine {
    Place {
        translation: (x, FLOOR),
        rotation: tilt,
        scale: (1.0, 1.0),
    }
    .matrix()
}

/// The jaw, at the shell's front (it faces left), opened by `open` radians.
fn jaw_bone(x: f64, open: f64) -> Affine {
    body_bone(x, 0.0).then_local(
        Place {
            translation: (-58.0, -24.0),
            rotation: -open,
            scale: (1.0, 1.0),
        }
        .matrix(),
    )
}

/// The beetle's sprite at `x`, tipped by `tilt`: up on the side the light came from, pivoting on
/// its other bottom corner so it never sinks into the floor.
fn draw_beetle(scene: &mut Scene, x: f64, tilt: f64, texture: TextureId) -> NodeId {
    let (anchor, pivot) = if tilt > 0.0 {
        ((1.0, 1.0), x + 62.0)
    } else if tilt < 0.0 {
        ((0.0, 1.0), x - 62.0)
    } else {
        ((0.5, 1.0), x)
    };
    scene.add(
        Pass::World,
        None,
        LAYER,
        Visual::Sprite(Sprite {
            tint: Color::WHITE,
            ..match sprite(texture, (31.0, 17.0), (124.0, 66.0), anchor) {
                Visual::Sprite(s) => s,
                _ => unreachable!(),
            }
        }),
        Place {
            translation: (pivot, FLOOR),
            rotation: tilt,
            scale: (1.0, 1.0),
        },
    )
}

/// The wanderer's sprite with its top-left at `at`, shown or hidden (a blink).
fn draw_wanderer(scene: &mut Scene, at: (f64, f64), shown: bool) {
    let node = scene.add(
        Pass::World,
        None,
        LAYER,
        sprite(WANDERER, (14.0, 30.0), (40.0, 64.0), (0.0, 0.0)),
        Transform::at(at.0, at.1),
    );
    scene.set_visible(node, shown);
}

/// The HUD: three lanterns, each lit by its quarters of `health` left (a lantern's lost
/// quarters dim it).
fn draw_health(scene: &mut Scene, health: u32) {
    for i in 0..3u32 {
        let quarters = health.saturating_sub(i * 4).min(4);
        let k = 0.25 + 0.75 * quarters as f32 / 4.0;
        let node = scene.add(
            Pass::Screen,
            None,
            LAYER + 3,
            Visual::Sprite(Sprite {
                tint: Color::linear(k, k, k, 1.0),
                ..match sprite(LANTERN, (8.0, 10.0), (24.0, 30.0), (0.0, 0.0)) {
                    Visual::Sprite(s) => s,
                    _ => unreachable!(),
                }
            }),
            Transform::at(24.0 + i as f64 * 34.0, 20.0),
        );
        scene.set_lit(node, 0.0);
    }
}

/// h1: the beetle at x 480 with its shapes, idle or mid-bite (frame 3 of the bite clip, its jaw
/// open).
fn shapes_scene(biting: bool) -> Scene {
    let mut scene = stage();
    let beetle = shapes(BEETLE_FILE);
    let x = 480.0;
    draw_beetle(&mut scene, x, 0.0, BEETLE);
    let open = if biting { 0.5 } else { 0.0 };
    let bone = |name: &str| match name {
        "body" => Some(body_bone(x, 0.0)),
        "jaw" => Some(jaw_bone(x, open)),
        _ => None,
    };
    let playing = biting.then_some(("bite", 3));
    for posed in beetle
        .pose(body_bone(x, 0.0), bone, playing)
        .expect("the beetle's bones")
    {
        draw_shape(&mut scene, &posed);
    }
    scene
}

/// The bite strip's simulation: the wanderer walking right into a beetle at x 600, the touch,
/// the hurt hop (up and back), the blink. Returns each step's scene and what happened.
struct Bite {
    wanderer: CombatShapes,
    beetle: CombatShapes,
    life: Vitals,
    pos: (f64, f64),
    vel: (f64, f64),
    hit_at: Option<usize>,
}

impl Bite {
    fn new() -> Bite {
        let wanderer = shapes(WANDERER_FILE);
        Bite {
            life: vitals(&wanderer),
            wanderer,
            beetle: shapes(BEETLE_FILE),
            pos: (360.0, FLOOR - 64.0),
            vel: (180.0, 0.0),
            hit_at: None,
        }
    }

    const BEETLE_X: f64 = 600.0;

    fn step(&mut self, n: usize) {
        self.life.step(DT);
        self.vel.1 += 2400.0 * DT;
        self.pos.0 += self.vel.0 * DT;
        self.pos.1 = (self.pos.1 + self.vel.1 * DT).min(FLOOR - 64.0);
        if self.pos.1 >= FLOOR - 64.0 {
            self.vel.1 = 0.0;
            if self.hit_at.is_some() {
                self.vel.0 = 0.0;
            }
        }
        let x = Bite::BEETLE_X;
        let bone = |name: &str| (name == "body").then(|| body_bone(x, 0.0));
        let thorns = self
            .beetle
            .pose(body_bone(x, 0.0), bone, None)
            .expect("bones");
        let body = self
            .wanderer
            .pose(
                Transform::at(self.pos.0, self.pos.1).matrix(),
                |_| None,
                None,
            )
            .expect("no bones");
        let met = thorns
            .iter()
            .find(|h| body.iter().any(|b| meets(h, b)))
            .cloned();
        if let Some(hit) = met
            && let Some(out) = self.life.take_hit(
                &hit.name,
                &hit.effect.unwrap_or_default(),
                x,
                self.pos.0 + 20.0,
            )
        {
            self.vel = out.impulse;
            self.hit_at.get_or_insert(n);
        }
    }

    fn scene(&self) -> Scene {
        let mut scene = stage();
        draw_beetle(&mut scene, Bite::BEETLE_X, 0.0, BEETLE);
        let elapsed = 1.0 - self.life.safe_left();
        let shown = !self.life.safe() || (elapsed * 10.0).floor() as i64 % 2 == 0;
        draw_wanderer(&mut scene, self.pos, shown);
        let x = Bite::BEETLE_X;
        let bone = |name: &str| (name == "body").then(|| body_bone(x, 0.0));
        for p in self
            .beetle
            .pose(body_bone(x, 0.0), bone, None)
            .expect("bones")
        {
            draw_shape(&mut scene, &p);
        }
        for p in self
            .wanderer
            .pose(
                Transform::at(self.pos.0, self.pos.1).matrix(),
                |_| None,
                None,
            )
            .expect("no bones")
        {
            draw_shape(&mut scene, &p);
        }
        draw_health(&mut scene, self.life.health());
        scene
    }
}

/// A creature in the ring and push scenes: its shapes, its vitals and where it stands.
struct Creature {
    shapes: CombatShapes,
    life: Vitals,
    x: f64,
    texture: TextureId,
}

impl Creature {
    fn new(file: &str, x: f64, texture: TextureId) -> Creature {
        let shapes = shapes(file);
        Creature {
            life: vitals(&shapes),
            shapes,
            x,
            texture,
        }
    }

    /// Its tilt when stunned: tipped away from the light, settling as the stun wears off.
    fn tilt(&self) -> f64 {
        if self.life.stunned() {
            self.life.push().signum() * 0.3 * (self.life.stun_left() / 1.5).min(1.0)
        } else {
            0.0
        }
    }

    /// Its shapes, upright: the stunned tilt is a drawn reel, as lanternfold's is, not a move.
    fn posed(&self) -> Vec<Posed> {
        let x = self.x;
        let bone = |name: &str| (name == "body").then(|| body_bone(x, 0.0));
        self.shapes
            .pose(body_bone(x, 0.0), bone, None)
            .expect("bones")
    }

    fn step(&mut self) {
        self.x += self.life.step(DT);
    }

    fn draw(&self, scene: &mut Scene) {
        draw_beetle(scene, self.x, self.tilt(), self.texture);
        for p in self.posed() {
            draw_shape(scene, &p);
        }
    }
}

/// The wanderer holding up the lantern at `x`, and its glowing lantern.
fn draw_lamp_bearer(scene: &mut Scene, x: f64) {
    draw_wanderer(scene, (x - 20.0, FLOOR - 64.0), true);
    let lamp = scene.add(
        Pass::World,
        None,
        LAYER + 1,
        sprite(LANTERN, (8.0, 10.0), (10.0, 12.0), (0.5, 0.5)),
        Transform::at(x + 22.0, FLOOR - 30.0),
    );
    scene.set_lit(lamp, 0.0);
}

/// The flare's ring at its radius now, translucent and warm, behind the figures.
fn draw_ring(scene: &mut Scene, area: &Area) {
    let r = area.radius();
    let node = scene.add(
        Pass::World,
        None,
        LAYER - 2,
        Visual::Mesh {
            mesh: UNIT_DISC,
            tint: Color::linear(1.0, 0.75, 0.3, 0.2),
        },
        Place {
            translation: area.centre(),
            rotation: 0.0,
            scale: (r, r),
        },
    );
    scene.set_lit(node, 0.0);
}

/// One step of a flare's ring over `creatures`: the ring grows, then reaches those it hasn't,
/// each once (`hit` remembers whom).
fn ring_step(area: &mut Area, creatures: &mut [Creature], hit: &mut Vec<usize>) -> Vec<String> {
    area.step(DT);
    let mut said = Vec::new();
    for (i, c) in creatures.iter_mut().enumerate() {
        if hit.contains(&i) || !c.posed().iter().any(|p| area.reaches(p)) {
            continue;
        }
        hit.push(i);
        let landed = c
            .life
            .take_hit(area.name(), &area.effect(), area.centre().0, c.x);
        said.push(format!(
            "creature {i} at x {:.0}: reached at radius {:.0}, {}",
            c.x,
            area.radius(),
            match landed {
                Some(_) if c.life.stunned() => "stunned",
                Some(_) => "not stunned (its responses)",
                None => "ignored",
            }
        ));
    }
    for c in creatures.iter_mut() {
        c.step();
    }
    said
}

/// Draws `scene` at `size` (the viewport scaled into it) and reads it back.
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
                out[at..at + 4].copy_from_slice(&[200, 200, 210, 255]);
            }
        }
    }
    out
}

/// The shots' names, in order.
pub const SHOTS: [&str; 6] = [
    "h1-shapes-idle",
    "h1-shapes-biting",
    "h2-bite-strip",
    "h3-ring-strip",
    "h4-before",
    "h4-after",
];

/// Every shot ([`SHOTS`]), each passed to `each` as `(name, rgba)`; `notice` gets what the kit
/// did: the bite's step and health, who the ring reached when, and the two creatures' answers.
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

    for (name, biting) in [("h1-shapes-idle", false), ("h1-shapes-biting", true)] {
        let scene = shapes_scene(biting);
        each(name.into(), draw(gpu, &mut renderer, &scene, SIZE).await?)?;
    }

    // h2: the bite, frames before, at, during and after the safe time.
    let mut bite = Bite::new();
    let mut frames: Vec<(usize, Scene)> = Vec::new();
    let mut n = 0;
    while n < 200 {
        bite.step(n);
        let at = bite.hit_at;
        // Before; the touch; the first blink-off step half a second on (hidden); safe time over.
        let blink_off =
            bite.life.safe() && ((1.0 - bite.life.safe_left()) * 10.0).floor() as i64 % 2 == 1;
        let want = match at {
            None => n == 20,
            Some(h) => n == h || (n >= h + 12 && blink_off && frames.len() == 2) || n == h + 70,
        };
        if want {
            frames.push((n, bite.scene()));
        }
        if at.is_some_and(|h| n >= h + 70) {
            break;
        }
        n += 1;
    }
    notice(format!(
        "bite: landed at step {:?}; health {} quarters; frames at steps {:?}",
        bite.hit_at,
        bite.life.health(),
        frames.iter().map(|(n, _)| *n).collect::<Vec<_>>()
    ));
    let mut rgba = Vec::new();
    for (_, scene) in &frames {
        rgba.push(draw(gpu, &mut renderer, scene, FRAME).await?);
    }
    each("h2-bite-strip".into(), strip(rgba))?;

    // h3: the ring reaching two beetles in turn.
    let mut area = flare(220.0);
    let mut creatures = vec![
        Creature::new(BEETLE_FILE, 360.0, BEETLE),
        Creature::new(BEETLE_FILE, 660.0, BEETLE),
    ];
    let mut hit = Vec::new();
    // Every step's scene, then four picked by when the ring reached each beetle: just before the
    // first is reached, as it's reached, as the second is, and a fifth of a second on.
    let mut scenes: Vec<Scene> = Vec::new();
    let mut reached: Vec<usize> = Vec::new();
    for step in 1..=40 {
        for line in ring_step(&mut area, &mut creatures, &mut hit) {
            notice(format!("ring: step {step}: {line}"));
            reached.push(step);
        }
        let mut scene = stage();
        draw_lamp_bearer(&mut scene, 220.0);
        draw_ring(&mut scene, &area);
        for c in &creatures {
            c.draw(&mut scene);
        }
        scenes.push(scene);
    }
    let (first, second) = (reached[0], reached[1]);
    let picks = [first - 1, first, second, (second + 12).min(40)];
    notice(format!("ring: frames at steps {picks:?}"));
    let mut rgba = Vec::new();
    for step in picks {
        rgba.push(draw(gpu, &mut renderer, &scenes[step - 1], FRAME).await?);
    }
    each("h3-ring-strip".into(), strip(rgba))?;

    // h4: the beetle and the sturdy variant, one flare, half a second on.
    let mut pair = vec![
        Creature::new(BEETLE_FILE, 400.0, BEETLE),
        Creature::new(STURDY_FILE, 680.0, STURDY),
    ];
    let pair_scene = |pair: &[Creature], area: Option<&Area>| {
        let mut scene = stage();
        draw_lamp_bearer(&mut scene, 220.0);
        if let Some(a) = area {
            draw_ring(&mut scene, a);
        }
        for c in pair {
            c.draw(&mut scene);
        }
        scene
    };
    each(
        "h4-before".into(),
        draw(gpu, &mut renderer, &pair_scene(&pair, None), SIZE).await?,
    )?;
    let mut area = flare(220.0);
    let mut hit = Vec::new();
    for step in 1..=30 {
        for line in ring_step(&mut area, &mut pair, &mut hit) {
            notice(format!("pair: step {step}: {line}"));
        }
    }
    notice(format!(
        "pair: half a second on, the beetle at x {:.1}, the sturdy one at x {:.1}",
        pair[0].x, pair[1].x
    ));
    each(
        "h4-after".into(),
        draw(gpu, &mut renderer, &pair_scene(&pair, Some(&area)), SIZE).await?,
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
