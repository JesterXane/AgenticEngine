//! The vignette (`docs/design/bar-test.md`, step 6; `DECISIONS.md`, 2026-11-15, "The scene's
//! layout, the beetle's hit, the ending and the backdrop picks"): three screens of dusk forest, left
//! to right, the camera following the wanderer. It starts on the forest floor; mid-way the
//! thorn-beetle patrols a raised ledge; the forest giant lies at the far right.
//!
//! The movement and jump are the sample game's (box against solid, flush stops, a jump only from
//! the ground), scaled to a 1920 by 1080 view; the game is a plain struct stepped at 60 Hz, its
//! scene built once and moved each step so the host interpolates between steps.

use crate::cutout::Rig;
use crate::{forest_giant, thorn_beetle, wanderer};
use engine_core::animation::{Clip, ClipId, Player, Switch, Transition};
use engine_core::bone_clip::{BoneClip, animate};
use engine_core::camera::{AxisRig, Bounds, Camera, CameraRig, OneSided, Smoothing, Target};
use engine_core::scaled_clock::ScaledClock;
use engine_core::skeleton::{Pose, Skeleton};
use engine_core::timeline::Playhead;
use engine_host::{Config, Game, Graphics, GraphicsConfig};
use engine_platform::input::{ActionMap, Button, InputFrame, Key, PadButton, PadSlot};
use engine_platform::viewport::{Fit, Viewport};
use engine_render::atlas::AtlasBuilder;
use engine_render::bloom::Bloom;
use engine_render::color::Color;
use engine_render::fog::Fog;
use engine_render::gpu::Gpu;
use engine_render::groups::LayerGroup;
use engine_render::image::Image;
use engine_render::light::{Light, PointLight};
use engine_render::particles::{Emitter, Spawn};
use engine_render::ramp::LayerRamp;
use engine_render::renderer::Renderer;
use engine_render::rig::{RigNodes, add_rig, add_slots};
use engine_render::scene::{NodeId, Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::spectacle::{Impact, Place, impact};
use engine_render::transform::Transform;

/// The fixed step.
pub const STEP: f64 = 1.0 / 60.0;
/// The view, in world units (pixels at 1080p).
pub const VIEW: (f64, f64) = (1920.0, 1080.0);
/// The level's width: three screens.
pub const WIDTH: f64 = 5760.0;
/// The forest floor's top.
pub const FLOOR: f64 = 900.0;
/// The raised ledge the beetle patrols: x, top, width (it stands on the floor).
pub const LEDGE: (f64, f64, f64) = (2300.0, 720.0, 1100.0);
/// Where the wanderer may go no further right: before the giant.
pub const END: f64 = 4870.0;

/// The wanderer's box (width, height), its rig's scale, and its movement: it runs at `RUN`, and a
/// jump rises about 240 (twice its height) in 0.38 s.
pub const HERO_SIZE: (f64, f64) = (56.0, 120.0);
pub const HERO_SCALE: f64 = 0.14;
pub const RUN: f64 = 330.0;
pub const JUMP: f64 = 1260.0;
pub const GRAVITY: f64 = 3300.0;
/// The walk clip plays this much faster than written, to go with the game's run speed.
const WALK_RATE: f64 = 1.5;
/// Seconds a clip change blends over.
const BLEND: f64 = 0.12;

/// Layers, back to front: the sky, the far trees, the mid trunks, the floor and ledge art, the
/// wanderer, the fern clumps in front.
const SKY_LAYER: i32 = -400;
const FAR_LAYER: i32 = -200;
const MID_LAYER: i32 = -100;
const GROUND_LAYER: i32 = 0;
const LEDGE_LAYER: i32 = 5;
const HERO_LAYER: i32 = 10;
const NEAR_LAYER: i32 = 150;

/// The backdrop's textures, and the first id they use.
const TEXTURES: u32 = 8_000;
const GROUND: TextureId = TextureId(TEXTURES);
const LEDGE_ART: TextureId = TextureId(TEXTURES + 1);
const SKY: TextureId = TextureId(TEXTURES + 2);
const FAR: TextureId = TextureId(TEXTURES + 3);
const MID_A: TextureId = TextureId(TEXTURES + 4);
const MID_B: TextureId = TextureId(TEXTURES + 5);
const NEAR_A: TextureId = TextureId(TEXTURES + 6);
const NEAR_B: TextureId = TextureId(TEXTURES + 7);
/// A small white picture, tinted for the fade.
const WHITE: TextureId = TextureId(TEXTURES + 8);
/// The ground strips' grass lines (the walk surface) in their 1344 by 768 pictures.
const GROUND_GRASS: f64 = 290.0;
const LEDGE_GRASS: f64 = 306.0;

macro_rules! art {
    ($path:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/art/", $path))
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Left,
    Right,
    Jump,
}

/// Binds arrows or A/D and the d-pad to move, Space, Up, W or the bottom face button to jump.
pub fn bind(map: &mut ActionMap<Action>) {
    let bindings: [(Action, &[Key], PadButton); 3] = [
        (
            Action::Left,
            &[Key::ArrowLeft, Key::KeyA],
            PadButton::DPadLeft,
        ),
        (
            Action::Right,
            &[Key::ArrowRight, Key::KeyD],
            PadButton::DPadRight,
        ),
        (
            Action::Jump,
            &[Key::Space, Key::ArrowUp, Key::KeyW],
            PadButton::South,
        ),
    ];
    for (action, keys, button) in bindings {
        for &key in keys {
            map.bind_button(action, Button::Key(key));
        }
        map.bind_button(action, Button::Pad(PadSlot::Any, button));
    }
}

/// A solid box: top-left and size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Solid {
    pub at: (f64, f64),
    pub size: (f64, f64),
}

/// The level's solids: the floor, the ledge, and walls at the start and before the giant.
pub fn solids() -> Vec<Solid> {
    vec![
        Solid {
            at: (-200.0, FLOOR),
            size: (WIDTH + 400.0, 400.0),
        },
        Solid {
            at: (LEDGE.0, LEDGE.1),
            size: (LEDGE.2, FLOOR - LEDGE.1),
        },
        Solid {
            at: (-200.0, -1000.0),
            size: (200.0, 2000.0),
        },
        Solid {
            at: (END, -1000.0),
            size: (400.0, 2000.0),
        },
    ]
}

/// Whether two boxes (top-left, size) overlap; touching doesn't count.
fn overlaps(a: (f64, f64), a_size: (f64, f64), b: (f64, f64), b_size: (f64, f64)) -> bool {
    a.0 < b.0 + b_size.0 && b.0 < a.0 + a_size.0 && a.1 < b.1 + b_size.1 && b.1 < a.1 + a_size.1
}

/// Moves a box along one axis, stopping it flush against the first solid in its way (the sample
/// game's `move_axis`, against boxes instead of tiles). Whether it hit one.
fn move_axis(
    solids: &[Solid],
    pos: &mut (f64, f64),
    vel: &mut (f64, f64),
    size: (f64, f64),
    axis: usize,
    delta: f64,
) -> bool {
    if delta == 0.0 {
        return false;
    }
    let mut to = *pos;
    if axis == 0 {
        to.0 += delta;
    } else {
        to.1 += delta;
    }
    let hit: Vec<&Solid> = solids
        .iter()
        .filter(|s| overlaps(to, size, s.at, s.size))
        .collect();
    if hit.is_empty() {
        *pos = to;
        return false;
    }
    // Flush against the nearest edge in the direction of travel.
    let edge = if delta > 0.0 {
        hit.iter()
            .map(|s| {
                if axis == 0 {
                    s.at.0 - size.0
                } else {
                    s.at.1 - size.1
                }
            })
            .fold(f64::INFINITY, f64::min)
    } else {
        hit.iter()
            .map(|s| {
                if axis == 0 {
                    s.at.0 + s.size.0
                } else {
                    s.at.1 + s.size.1
                }
            })
            .fold(f64::NEG_INFINITY, f64::max)
    };
    if axis == 0 {
        pos.0 = edge;
        vel.0 = 0.0;
    } else {
        pos.1 = edge;
        vel.1 = 0.0;
    }
    true
}

/// The wanderer: its box, velocity, footing, facing, and its rig's clip player.
pub struct Hero {
    pub pos: (f64, f64),
    pub vel: (f64, f64),
    pub on_ground: bool,
    /// 1 facing right, −1 left.
    pub facing: f64,
    player: Player,
    /// The pose the current clip blends from.
    left: Pose,
    pose: Pose,
}

impl Hero {
    /// The ground point under the wanderer: its rig's root.
    pub fn feet(&self) -> (f64, f64) {
        (self.pos.0 + HERO_SIZE.0 * 0.5, self.pos.1 + HERO_SIZE.1)
    }

    pub fn center(&self) -> (f64, f64) {
        (
            self.pos.0 + HERO_SIZE.0 * 0.5,
            self.pos.1 + HERO_SIZE.1 * 0.5,
        )
    }
}

/// The thorn-beetle on the ledge: where it is, which way it faces, and its clips' times.
pub struct Beetle {
    /// Its root's x (the ground under its body).
    pub x: f64,
    /// 1 facing right, −1 left.
    pub facing: f64,
    /// Seconds into its patrol clip (it keeps its phase through a turn).
    patrol: f64,
    /// Seconds into a turn, while it turns.
    turning: Option<f64>,
}

impl Beetle {
    fn new() -> Beetle {
        Beetle {
            x: LEDGE.0 + LEDGE.2 * 0.6,
            facing: -1.0,
            patrol: 0.0,
            turning: None,
        }
    }

    /// Its body's box (top-left, size): the shell and belly, not the thorns' tips or the legs.
    pub fn body(&self) -> ((f64, f64), (f64, f64)) {
        (
            (
                self.x - BEETLE_BOX.0 * 0.5,
                LEDGE.1 - BEETLE_BOX.1 - BEETLE_LIFT,
            ),
            BEETLE_BOX,
        )
    }
}

/// The beetle's rig scale (about 150 long on screen), how much faster than written its patrol
/// plays (so it carries it 48 a second), how far in from the ledge's ends it turns, and its body's
/// box (width, height) and how far that sits above the ledge.
pub const BEETLE_SCALE: f64 = 0.16;
const BEETLE_RATE: f64 = 2.5;
const BEETLE_MARGIN: f64 = 140.0;
const BEETLE_BOX: (f64, f64) = (124.0, 66.0);
const BEETLE_LIFT: f64 = 14.0;
const BEETLE_LAYER: i32 = 8;

/// Lives, the hit-stop (seconds, time scale) and the safe time after a hit, and the hop a hit gives
/// (half a jump): the sample game's, at this scale.
pub const LIVES: u32 = 3;
const HIT_STOP: (f64, f64) = (0.25, 0.1);
const SAFE_TIME: f64 = 1.0;
const HURT_HOP: f64 = 630.0;
/// Seconds from losing the last life to the restart.
const OVER_TIME: f64 = 1.2;
/// How far the wanderer's box is drawn in for touching the beetle, so a graze isn't a hit.
const TOUCH_INSET: f64 = 8.0;

/// The HUD's lantern icons: their size on screen and where the first sits.
const ICON_SCALE: f64 = 0.28;
const ICON_AT: (f64, f64) = (48.0, 40.0);

/// The forest giant: its rig scale (about 665 long and 457 tall on screen), where its root lies
/// (facing left, its snout about 85 past the end wall), how far it sinks into the floor, and its
/// layer behind the wanderer and the beetle.
pub const GIANT_SCALE: f64 = 0.5;
pub const GIANT_X: f64 = 5280.0;
const GIANT_SINK: f64 = 10.0;
const GIANT_LAYER: i32 = 7;
/// The giant wakes once the wanderer's feet pass this.
pub const WAKE_X: f64 = 4100.0;
/// The ending (`DECISIONS.md`, 2026-11-15): standing still within `NEAR_END` of the end wall
/// for `STILL_FOR` before the awake giant, it bows (its neck and head lowered a further
/// `NECK_BOW` and `HEAD_BOW` over `BOW_TIME`), and from `FADE_START` the screen fades to the
/// night sky over `FADE_TIME`.
const NEAR_END: f64 = 160.0;
const STILL_FOR: f64 = 1.0;
const BOW_TIME: f64 = 1.5;
const NECK_BOW: f64 = 0.15;
const HEAD_BOW: f64 = 0.3;
const FADE_START: f64 = 2.0;
const FADE_TIME: f64 = 2.0;
/// The fade in after a start or a restart, and the fade's layer over everything.
const FADE_IN: f64 = 0.6;
const FADE_LAYER: i32 = 100;

/// The light (`docs/design/bar-test.md`, step 6): a dusky blue ambient over the playfield (the
/// backdrop's layers are left as painted), the lantern's warm light (brighter by `LANTERN_RISE`
/// as the giant bows), the giant's flowers' soft blue, a faint amber at the beetle's thorns.
const AMBIENT: (f32, f32, f32) = (0.4, 0.42, 0.6);
const LANTERN: (f32, f32, f32) = (3.2, 1.9, 0.75);
const LANTERN_RADIUS: f64 = 380.0;
const LANTERN_CORE: f64 = 90.0;
const LANTERN_RISE: f64 = 1.8;
/// The lantern's glass in its part's bone (master pixels from the lantern's pivot).
const LANTERN_GLASS: (f64, f64) = (2.0, 94.0);
/// The giant's flower light, from its body's pivot (master pixels, before the mirror).
const FLOWERS: (f64, f64) = (-120.0, -170.0);
/// The beetle's thorn light, from its body's pivot.
const THORNS: (f64, f64) = (0.0, -230.0);
/// Drifting motes: their layer, just in front of the playfield's characters.
const MOTE_LAYER: i32 = 12;

/// Where the giant is in its waking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waking {
    Asleep,
    Waking,
    Awake,
}

/// The forest giant: its waking, seconds into it, and its pose this step.
pub struct Giant {
    pub waking: Waking,
    t: f64,
    pose: Pose,
}

/// The game's state and its scene.
pub struct Vignette {
    pub scene: Scene,
    pub camera: Camera,
    pub hero: Hero,
    pub beetle: Beetle,
    pub lives: u32,
    /// The scaled clock: a hit's hit-stop slows the world.
    clock: ScaledClock,
    /// The safe time after a hit, while it runs.
    safe: Option<Playhead>,
    /// Seconds since the last life was lost, until the restart.
    over: Option<f64>,
    solids: Vec<Solid>,
    w_skeleton: Skeleton,
    w_clips: [BoneClip; 4],
    w_timing: [Clip<(), ()>; 4],
    w_rig: RigNodes,
    b_skeleton: Skeleton,
    b_clips: [BoneClip; 3],
    b_rig: RigNodes,
    /// The lantern icons, one a life.
    icons: Vec<NodeId>,
    g_skeleton: Skeleton,
    g_clips: [BoneClip; 3],
    g_rig: RigNodes,
    pub giant: Giant,
    /// Seconds the wanderer has stood still before the awake giant.
    near: f64,
    /// Seconds since the ending began.
    pub ending: Option<f64>,
    /// Seconds since the start or the last restart.
    since: f64,
    /// The full-screen fade.
    fade: NodeId,
    /// The lantern's light.
    lantern: NodeId,
    /// Sparks from a hit, and the scene time they are gone.
    sparks: Vec<(NodeId, f64)>,
    /// Seconds played (real time).
    pub time: f64,
}

/// Where the wanderer starts: a little in from the left, on the floor.
const START: (f64, f64) = (240.0, FLOOR - HERO_SIZE.1);

/// The camera's rig: a window and push zone along x with a spring, the level's bounds.
fn camera_rig() -> CameraRig {
    CameraRig {
        x: AxisRig {
            window: 120.0,
            push_zone: 40.0,
            smoothing: Smoothing::Spring { omega: 6.0 },
            ..AxisRig::default()
        },
        y: AxisRig {
            window: 200.0,
            one_sided: OneSided::Both,
            platform_snap: true,
            smoothing: Smoothing::Lerp {
                remaining_after_1s: 0.02,
            },
            ..AxisRig::default()
        },
        bounds: Some(Bounds {
            min: (0.0, 0.0),
            max: (WIDTH, VIEW.1),
        }),
        ..CameraRig::default()
    }
}

fn hero_at_start(skeleton: &Skeleton) -> Hero {
    Hero {
        pos: START,
        vel: (0.0, 0.0),
        on_ground: true,
        facing: 1.0,
        player: Player::new(wanderer::IDLE),
        left: skeleton.setup_pose(),
        pose: skeleton.setup_pose(),
    }
}

impl Vignette {
    pub fn new() -> Vignette {
        let mut scene = Scene::new();
        backdrop(&mut scene);
        let w_skeleton = wanderer::skeleton();
        let w_rig = add_rig(
            &mut scene,
            Pass::World,
            None,
            HERO_LAYER,
            Transform::IDENTITY,
            &w_skeleton,
        );
        add_slots(&mut scene, &w_rig, &wanderer::slots(), &[&wanderer::skin()]);
        let b_skeleton = thorn_beetle::RIG.skeleton();
        let b_rig = add_rig(
            &mut scene,
            Pass::World,
            None,
            BEETLE_LAYER,
            Transform::IDENTITY,
            &b_skeleton,
        );
        add_slots(
            &mut scene,
            &b_rig,
            &thorn_beetle::RIG.slots(),
            &[&thorn_beetle::RIG.skin()],
        );
        let icons = (0..LIVES).map(|i| add_icon(&mut scene, i)).collect();
        let g_skeleton = forest_giant::RIG.skeleton();
        let g_rig = add_rig(
            &mut scene,
            Pass::World,
            None,
            GIANT_LAYER,
            Transform::IDENTITY,
            &g_skeleton,
        );
        add_slots(
            &mut scene,
            &g_rig,
            &forest_giant::RIG.slots(),
            &[&forest_giant::RIG.skin()],
        );
        let fade = scene.add(
            Pass::Screen,
            None,
            FADE_LAYER,
            fade_visual(1.0),
            Transform::IDENTITY,
        );
        let giant = Giant {
            waking: Waking::Asleep,
            t: 0.0,
            pose: g_skeleton.setup_pose(),
        };
        let lantern = light(
            &mut scene,
            w_rig.bones[wanderer::RIG.index("lantern")],
            HERO_LAYER,
            LANTERN_GLASS,
            lantern_light(0.0),
        );
        light(
            &mut scene,
            g_rig.bones[forest_giant::RIG.index("body")],
            GIANT_LAYER,
            FLOWERS,
            PointLight::new(Color::linear(0.25, 0.7, 1.0, 1.0), 420.0, 130.0),
        );
        light(
            &mut scene,
            b_rig.bones[thorn_beetle::RIG.index("body")],
            BEETLE_LAYER,
            THORNS,
            PointLight::new(Color::linear(1.0, 0.5, 0.15, 1.0), 140.0, 50.0),
        );
        motes(&mut scene);
        set_atmosphere(&mut scene);
        let hero = hero_at_start(&w_skeleton);
        let camera = Camera::new(camera_rig(), hero.center());
        let mut vignette = Vignette {
            scene,
            camera,
            hero,
            beetle: Beetle::new(),
            lives: LIVES,
            clock: ScaledClock::new(),
            safe: None,
            over: None,
            solids: solids(),
            w_clips: wanderer::bone_clips(),
            w_timing: wanderer::timing(),
            w_skeleton,
            w_rig,
            b_clips: thorn_beetle::bone_clips(),
            b_skeleton,
            b_rig,
            icons,
            g_clips: forest_giant::bone_clips(),
            g_skeleton,
            g_rig,
            giant,
            near: 0.0,
            ending: None,
            since: 0.0,
            fade,
            lantern,
            sparks: Vec::new(),
            time: 0.0,
        };
        vignette.restart();
        vignette
    }

    /// Back to the start: the wanderer on the floor at the left with every life, the beetle on its
    /// ledge, the camera on the wanderer; everything placed without blending (a cut).
    pub fn restart(&mut self) {
        self.hero = hero_at_start(&self.w_skeleton);
        self.beetle = Beetle::new();
        self.lives = LIVES;
        self.clock = ScaledClock::new();
        self.safe = None;
        self.over = None;
        self.giant = Giant {
            waking: Waking::Asleep,
            t: 0.0,
            pose: self.g_skeleton.setup_pose(),
        };
        self.near = 0.0;
        self.ending = None;
        self.since = 0.0;
        for (node, _) in self.sparks.drain(..) {
            self.scene.remove(node);
        }
        self.camera = Camera::new(camera_rig(), self.hero.center());
        self.scene.teleport_view(View::from_camera(&self.camera));
        self.place(true);
    }

    /// Plays `clip` on the wanderer, blending from where it is, unless it already plays.
    fn play(&mut self, clip: ClipId) {
        let hero = &mut self.hero;
        if hero.player.clip() == clip {
            return;
        }
        hero.left = hero.pose.clone();
        hero.player.play(
            &self.w_timing,
            clip,
            Transition {
                duration: BLEND,
                switch: Switch::Immediate,
                offset: 0.0,
            },
        );
    }

    /// One fixed step: input, movement, the beetle, a touch of it, the clips, the camera, the
    /// scene.
    pub fn step(&mut self, input: &InputFrame<Action>) {
        self.time += STEP;
        self.since += STEP;
        if let Some(ending) = &mut self.ending {
            *ending += STEP;
        }
        // Scaled seconds: a hit's hit-stop slows everything but the clock itself.
        let dt = self.clock.advance(STEP);
        if let Some(over) = &mut self.over {
            *over += STEP;
            if *over >= OVER_TIME {
                self.restart();
                return;
            }
        }
        let playing = self.over.is_none() && self.ending.is_none();
        let held = |action| playing && input.held(action);
        let run =
            f64::from(u8::from(held(Action::Right))) - f64::from(u8::from(held(Action::Left)));
        let jump = playing && input.presses(Action::Jump) > 0;
        let was_on_ground = self.hero.on_ground;
        {
            let hero = &mut self.hero;
            hero.vel.0 = run * RUN;
            if run != 0.0 {
                hero.facing = run.signum();
            }
            if jump && hero.on_ground {
                hero.vel.1 = -JUMP;
                hero.on_ground = false;
            }
            hero.vel.1 += GRAVITY * dt;
            let dx = hero.vel.0 * dt;
            move_axis(&self.solids, &mut hero.pos, &mut hero.vel, HERO_SIZE, 0, dx);
            let falling = hero.vel.1 > 0.0;
            let dy = hero.vel.1 * dt;
            let hit = move_axis(&self.solids, &mut hero.pos, &mut hero.vel, HERO_SIZE, 1, dy);
            hero.on_ground = hit && falling;
        }
        self.step_beetle(dt);

        // A touch of the beetle costs a life, outside the safe time.
        if let Some(safe) = &mut self.safe {
            safe.advance(dt);
            if safe.total() >= SAFE_TIME {
                self.safe = None;
            }
        }
        let (body, size) = self.beetle.body();
        let inset = (self.hero.pos.0 + TOUCH_INSET, self.hero.pos.1 + TOUCH_INSET);
        let inset_size = (
            HERO_SIZE.0 - 2.0 * TOUCH_INSET,
            HERO_SIZE.1 - 2.0 * TOUCH_INSET,
        );
        if playing && self.safe.is_none() && overlaps(inset, inset_size, body, size) {
            self.lives -= 1;
            self.clock.hit_stop(HIT_STOP.0, HIT_STOP.1);
            // Amber sparks off the beetle's thorns where they met.
            let at = (
                (self.hero.center().0 + self.beetle.x) * 0.5,
                body.1 + size.1 * 0.3,
            );
            let burst = impact(
                &mut self.scene,
                Place::world(at, HERO_LAYER + 1),
                self.time,
                &Impact {
                    seed: 0xbee7_0000 + self.lives,
                    sparks: 18,
                    color: Color::linear(2.4, 1.2, 0.35, 1.0),
                    speed: 420.0,
                    splat: false,
                    ..Impact::default()
                },
            );
            if let Some(ends) = burst.ends {
                self.sparks.push((burst.nodes[0], ends));
            }
            self.safe = Some(Playhead::once());
            self.hero.vel.1 = -HURT_HOP;
            self.hero.on_ground = false;
            if self.lives == 0 {
                self.over = Some(0.0);
            }
        }

        // The ending: standing still near the end wall before the awake giant.
        let near = self.hero.pos.0 + HERO_SIZE.0 >= END - NEAR_END;
        if playing
            && self.giant.waking == Waking::Awake
            && self.hero.on_ground
            && run == 0.0
            && near
        {
            self.near += STEP;
            if self.near >= STILL_FOR {
                self.ending = Some(0.0);
            }
        } else {
            self.near = 0.0;
        }
        self.step_giant(dt);

        // The wanderer's clip: the jump while airborne, the land as it touches down, else the
        // walk or the idle.
        let clip = self.hero.player.clip();
        let next = if !self.hero.on_ground {
            wanderer::JUMP
        } else if !was_on_ground || (clip == wanderer::LAND && run == 0.0 && !self.landed()) {
            wanderer::LAND
        } else if run != 0.0 {
            wanderer::WALK
        } else {
            wanderer::IDLE
        };
        self.play(next);
        let rate = if next == wanderer::WALK {
            WALK_RATE
        } else {
            1.0
        };
        self.hero.player.advance(&self.w_timing, dt * rate);
        self.hero.pose = animate(
            &self.w_skeleton,
            &self.w_timing,
            &self.w_clips,
            &self.hero.player,
            &self.hero.left,
        );

        self.camera.update(
            dt,
            &[Target {
                position: self.hero.center(),
                velocity: self.hero.vel,
                facing: self.hero.facing,
                grounded: self.hero.on_ground,
                ..Target::at(0.0, 0.0)
            }],
            VIEW,
        );
        self.scene.begin_step();
        self.scene.set_time(self.time);
        self.scene.set_view(View::from_camera(&self.camera));
        let now = self.time;
        let scene = &mut self.scene;
        self.sparks.retain(|&(node, ends)| {
            let spent = now > ends;
            if spent {
                scene.remove(node);
            }
            !spent
        });
        let bow = self.ending.map_or(0.0, |e| ramp(e / BOW_TIME));
        self.scene.set_visual(
            self.lantern,
            Visual::Light(Light::Point(lantern_light(bow))),
        );
        self.place(false);
    }

    /// The beetle's step: along the ledge at its patrol speed, turning (in place, by its turn
    /// clip) at either end, then on the other way.
    fn step_beetle(&mut self, dt: f64) {
        let beetle = &mut self.beetle;
        let turn = thorn_beetle::CLIPS[thorn_beetle::TURN.0 as usize].1;
        if let Some(t) = &mut beetle.turning {
            *t += dt * BEETLE_RATE * 0.5;
            if *t >= turn {
                beetle.turning = None;
                beetle.facing = -beetle.facing;
            }
            return;
        }
        beetle.patrol += dt * BEETLE_RATE;
        beetle.x += beetle.facing * thorn_beetle::PATROL_SPEED * BEETLE_SCALE * BEETLE_RATE * dt;
        let (low, high) = (LEDGE.0 + BEETLE_MARGIN, LEDGE.0 + LEDGE.2 - BEETLE_MARGIN);
        if (beetle.facing > 0.0 && beetle.x >= high) || (beetle.facing < 0.0 && beetle.x <= low) {
            beetle.x = beetle.x.clamp(low, high);
            beetle.turning = Some(0.0);
        }
    }

    /// The giant's step: asleep until the wanderer passes `WAKE_X`, then waking, then awake; its
    /// head following the wanderer's from part way through its waking (through
    /// `forest_giant::follow`, worked as if it faced right: the root unmirrored and the target
    /// mirrored about it), and bowing in the ending.
    fn step_giant(&mut self, dt: f64) {
        let wake_len = forest_giant::CLIPS[forest_giant::WAKE.0 as usize].1;
        let giant = &mut self.giant;
        giant.t += dt;
        match giant.waking {
            Waking::Asleep if self.hero.feet().0 > WAKE_X => {
                giant.waking = Waking::Waking;
                giant.t = 0.0;
            }
            Waking::Waking if giant.t >= wake_len => {
                giant.waking = Waking::Awake;
                giant.t = 0.0;
            }
            _ => {}
        }
        let length = |clip: ClipId| forest_giant::CLIPS[clip.0 as usize].1;
        let (clip, time, look) = match giant.waking {
            Waking::Asleep => (
                forest_giant::SLEEP,
                giant.t % length(forest_giant::SLEEP),
                0.0,
            ),
            Waking::Waking => (forest_giant::WAKE, giant.t, ramp((giant.t - 0.8) / 1.0)),
            Waking::Awake => (
                forest_giant::AWAKE,
                giant.t % length(forest_giant::AWAKE),
                1.0,
            ),
        };
        let mut pose = forest_giant::pose_at(&self.g_skeleton, &self.g_clips, clip, time);
        if look > 0.0 {
            let mut root = Transform::at(GIANT_X, FLOOR + GIANT_SINK);
            root.scale = (GIANT_SCALE, GIANT_SCALE);
            let head = (self.hero.center().0, self.hero.pos.1 + 20.0);
            let target = (2.0 * GIANT_X - head.0, head.1);
            forest_giant::follow(&self.g_skeleton, &mut pose, root.matrix(), target, look);
        }
        if let Some(ending) = self.ending {
            let bow = ramp(ending / BOW_TIME);
            pose.local[forest_giant::RIG.index("neck")].rotation += NECK_BOW * bow;
            pose.local[forest_giant::RIG.index("head")].rotation += HEAD_BOW * bow;
        }
        giant.pose = pose;
    }

    /// How dark the fade is: in from the night sky at a start, out to it as the last life goes
    /// or as the ending finishes.
    pub fn fade(&self) -> f64 {
        if let Some(ending) = self.ending {
            ramp((ending - FADE_START) / FADE_TIME)
        } else if let Some(over) = self.over {
            ramp(over / OVER_TIME)
        } else {
            1.0 - ramp(self.since / FADE_IN)
        }
    }

    /// Moves every moving thing's nodes to where the state has it: blended from the last step, or
    /// placed outright on a `cut`.
    fn place(&mut self, cut: bool) {
        let fade = self.fade();
        let scene = &mut self.scene;
        let set = |scene: &mut Scene, node, t| {
            if cut {
                scene.teleport(node, t);
            } else {
                scene.set_transform(node, t);
            }
        };
        let feet = self.hero.feet();
        let mut root = Transform::at(feet.0, feet.1);
        root.scale = (HERO_SCALE * self.hero.facing, HERO_SCALE);
        set(scene, self.w_rig.root, root);
        for (node, local) in self.w_rig.bones.iter().zip(&self.hero.pose.local) {
            set(scene, *node, *local);
        }
        // Blinks five times a second of scaled time while safe.
        let shown = self
            .safe
            .as_ref()
            .is_none_or(|safe| (safe.total() * 10.0).floor() as i64 % 2 == 0);
        scene.set_visible(self.w_rig.root, shown);

        let beetle = &self.beetle;
        let mut root = Transform::at(beetle.x, LEDGE.1);
        root.scale = (BEETLE_SCALE * beetle.facing, BEETLE_SCALE);
        set(scene, self.b_rig.root, root);
        let pose = match beetle.turning {
            Some(t) => {
                thorn_beetle::pose_at(&self.b_skeleton, &self.b_clips, thorn_beetle::TURN, t)
            }
            None => thorn_beetle::pose_at(
                &self.b_skeleton,
                &self.b_clips,
                thorn_beetle::PATROL,
                beetle.patrol % thorn_beetle::CLIPS[thorn_beetle::PATROL.0 as usize].1,
            ),
        };
        for (node, local) in self.b_rig.bones.iter().zip(&pose.local) {
            set(scene, *node, *local);
        }
        for (i, icon) in self.icons.iter().enumerate() {
            scene.set_visible(*icon, (i as u32) < self.lives);
        }
        let mut root = Transform::at(GIANT_X, FLOOR + GIANT_SINK);
        root.scale = (-GIANT_SCALE, GIANT_SCALE);
        set(scene, self.g_rig.root, root);
        for (node, local) in self.g_rig.bones.iter().zip(&self.giant.pose.local) {
            set(scene, *node, *local);
        }
        scene.set_visual(self.fade, fade_visual(fade));
        scene.set_visible(self.fade, fade > 0.0);
    }

    /// Whether the land clip has played through.
    fn landed(&self) -> bool {
        self.hero.player.time() >= wanderer::CLIPS[wanderer::LAND.0 as usize].1
    }
}

/// The lantern's light, `rise` (0 to 1) of the way to its brightest in the ending.
fn lantern_light(rise: f64) -> PointLight {
    let k = (1.0 + (LANTERN_RISE - 1.0) * rise) as f32;
    PointLight::new(
        Color::linear(LANTERN.0 * k, LANTERN.1 * k, LANTERN.2 * k, 1.0),
        LANTERN_RADIUS * (1.0 + 0.4 * rise),
        LANTERN_CORE,
    )
}

/// A point light under `bone`, at `at` in its frame.
fn light(scene: &mut Scene, bone: NodeId, layer: i32, at: (f64, f64), light: PointLight) -> NodeId {
    scene.add(
        Pass::World,
        Some(bone),
        layer,
        Visual::Light(Light::Point(light)),
        Transform::at(at.0, at.1),
    )
}

/// Glowing motes drifting low over the whole level, pale green, rising a little and swaying.
fn motes(scene: &mut Scene) {
    let mut motes = Emitter::new(0x6d07_e500, 60.0, 7.0);
    motes.spawn = Spawn::Box {
        size: (WIDTH, 440.0),
    };
    motes.life_spread = 0.4;
    motes.velocity = (0.0, -14.0);
    motes.spread = std::f64::consts::PI;
    motes.speed_spread = 0.7;
    motes.wobble = (16.0, 0.22);
    motes.size = (7.0, 3.0);
    motes.color = (
        Color::linear(0.35, 0.95, 0.45, 0.8),
        Color::linear(0.0, 0.0, 0.0, 0.0),
    );
    motes.glow = true;
    scene.add(
        Pass::World,
        None,
        MOTE_LAYER,
        Visual::Particles(motes),
        Transform::at(WIDTH * 0.5, 690.0),
    );
}

/// The scene's ambient light, mist and bloom: the dusky ambient over the playfield's layers; a
/// blue mist gathering toward the mid trunks' feet; bloom on what the lantern lights past white.
fn set_atmosphere(scene: &mut Scene) {
    let ambient = Color::linear(AMBIENT.0, AMBIENT.1, AMBIENT.2, 1.0);
    let lit = scene.set_lighting(vec![LayerRamp {
        layers: -50..=99,
        near: ambient,
        far: ambient,
    }]);
    let mist = Fog {
        color: Color::srgb8(70, 84, 150, 255),
        heights: (560.0, 900.0),
        amounts: (0.0, 0.45),
        desaturate: 0.2,
        densities: (0.0, 0.0),
        ..Fog::NONE
    };
    let fogged = scene.set_fog(vec![LayerRamp {
        layers: MID_LAYER - 30..=MID_LAYER + 30,
        near: mist,
        far: mist,
    }]);
    let bloomed = scene.set_bloom(Bloom::new(0.45, 1.0));
    for result in [lit, fogged, bloomed] {
        if let Err(error) = result {
            eprintln!("bar-test: {error}");
        }
    }
}

/// The fade: the night sky's colour over the whole view at `amount` (0 clear, 1 opaque).
fn fade_visual(amount: f64) -> Visual {
    Visual::Sprite(Sprite {
        texture: WHITE,
        source: Rect {
            x: 1.0,
            y: 1.0,
            width: 2.0,
            height: 2.0,
        },
        size: VIEW,
        anchor: (0.0, 0.0),
        tint: Color::srgb8(4, 11, 23, (amount.clamp(0.0, 1.0) * 255.0).round() as u8),
    })
}

/// A life's lantern icon on the screen: the wanderer's own lantern part, small, top-left.
fn add_icon(scene: &mut Scene, i: u32) -> NodeId {
    let index = wanderer::RIG.index("lantern");
    let part = &wanderer::PARTS[index];
    let (w, h) = (f64::from(part.crop.2), f64::from(part.crop.3));
    let mut at = Transform::at(ICON_AT.0 + f64::from(i) * w * ICON_SCALE * 1.4, ICON_AT.1);
    at.scale = (ICON_SCALE, ICON_SCALE);
    scene.add(
        Pass::Screen,
        None,
        0,
        Visual::Sprite(Sprite {
            texture: TextureId(wanderer::TEXTURES + index as u32),
            source: Rect {
                x: 0.0,
                y: 0.0,
                width: w,
                height: h,
            },
            size: (w, h),
            anchor: (0.0, 0.0),
            tint: Color::WHITE,
        }),
        at,
    )
}

impl Default for Vignette {
    fn default() -> Self {
        Self::new()
    }
}

/// The backdrop's pictures: (texture, file). All are 1344 by 768.
const PICTURES: [(TextureId, &[u8]); 8] = [
    (GROUND, art!("masters/backdrop/bt-ground-2.png")),
    (LEDGE_ART, art!("masters/backdrop/bt-ground-4.png")),
    (SKY, art!("masters/backdrop/bt-sky-2.png")),
    (FAR, art!("masters/backdrop/bt-far-trees-2.png")),
    (MID_A, art!("masters/backdrop/bt-mid-trees-1.png")),
    (MID_B, art!("masters/backdrop/bt-mid-trees-2.png")),
    (NEAR_A, art!("masters/backdrop/bt-near-foliage-3.png")),
    (NEAR_B, art!("masters/backdrop/bt-near-foliage-1.png")),
];
const PICTURE: (f64, f64) = (1344.0, 768.0);

/// The six trunks cut from the two mid-tree pictures: (texture, x, y, width, height). The second
/// picture's trees touch at the roots and are split at their thinnest columns.
const TRUNKS: [(TextureId, f64, f64, f64, f64); 6] = [
    (MID_A, 59.0, 50.0, 387.0, 631.0),
    (MID_B, 19.0, 113.0, 427.0, 511.0),
    (MID_A, 470.0, 51.0, 410.0, 642.0),
    (MID_B, 446.0, 113.0, 447.0, 511.0),
    (MID_A, 900.0, 56.0, 401.0, 621.0),
    (MID_B, 893.0, 113.0, 410.0, 511.0),
];

/// The layer groups, back to front. The camera's y never moves (the level is one screen tall), so
/// every group's y parallax is 1 and a backdrop's y is where it shows; along x the sky is still,
/// the far trees move at 0.3 of the camera and the mid trunks at 0.6, the playfield at 1, the
/// fern clumps in front at 1.35. The far and near layers are blurred, the trunks a little.
pub fn groups() -> Vec<LayerGroup> {
    let group = |layers: std::ops::RangeInclusive<i32>, parallax: f64, blur: f64| {
        let mut g = LayerGroup::new(layers);
        g.parallax = (parallax, 1.0);
        g.blur = blur;
        g
    };
    vec![
        group(SKY_LAYER - 50..=SKY_LAYER + 50, 0.0, 0.0),
        group(FAR_LAYER - 30..=FAR_LAYER + 30, 0.3, 2.0),
        group(MID_LAYER - 30..=MID_LAYER + 30, 0.6, 0.8),
        group(NEAR_LAYER - 30..=NEAR_LAYER + 30, 1.35, 3.0),
    ]
}

/// A sprite of `source` (x, y, width, height) in `texture`, drawn at its own size from `anchor`.
fn sprite(texture: TextureId, source: (f64, f64, f64, f64), anchor: (f64, f64)) -> Visual {
    Visual::Sprite(Sprite {
        texture,
        source: Rect {
            x: source.0,
            y: source.1,
            width: source.2,
            height: source.3,
        },
        size: (source.2, source.3),
        anchor,
        tint: Color::WHITE,
    })
}

/// A transform at `at`, mirrored in x when `mirror`.
fn placed(at: (f64, f64), mirror: bool) -> Transform {
    let mut t = Transform::at(at.0, at.1);
    if mirror {
        t.scale = (-1.0, 1.0);
    }
    t
}

/// The backdrop, back to front (`DECISIONS.md`, 2026-11-15: the builder's picks of the owner's
/// kept takes): sky-2, still, filling the view; far-trees-2 tiled across what its group sees, each
/// other tile mirrored so the joins match; the six trunks of both mid-tree pictures spread along
/// theirs, standing behind the floor; the floor of ground-2 tiled across the level, mirrored in
/// turn; the ledge cut from ground-4; and clumps of ferns (near-foliage 3 and 1) in front, low,
/// their tips just over the floor.
fn backdrop(scene: &mut Scene) {
    let (w, h) = PICTURE;
    let full = (0.0, 0.0, w, h);
    // The sky, scaled to cover the view, centred where the still group's view is along x, and
    // raised so its orange glow (rows 550 to 600 of its picture) sits just above the far trees.
    let mut sky = Transform::at(0.0, 313.0);
    let cover = (VIEW.0 / w).max(VIEW.1 / h) * 1.05;
    sky.scale = (cover, cover);
    scene.add(
        Pass::World,
        None,
        SKY_LAYER,
        sprite(SKY, full, (0.5, 0.5)),
        sky,
    );
    // What a group at parallax `p` sees along x as the camera crosses the level.
    let seen = |p: f64| {
        (
            VIEW.0 * 0.5 * p - VIEW.0 * 0.5,
            (WIDTH - VIEW.0 * 0.5) * p + VIEW.0 * 0.5,
        )
    };
    let (from, to) = seen(0.3);
    let mut x = from - w * 0.5;
    let mut i = 0;
    while x < to + w * 0.5 {
        scene.add(
            Pass::World,
            None,
            FAR_LAYER,
            sprite(FAR, full, (0.5, 0.0)),
            placed((x, 330.0), i % 2 == 1),
        );
        x += w;
        i += 1;
    }
    let (from, to) = seen(0.6);
    let count = 7;
    for k in 0..count {
        let (texture, sx, sy, sw, sh) = TRUNKS[k % TRUNKS.len()];
        let x = from + (to - from) * (k as f64 + 0.5) / count as f64;
        scene.add(
            Pass::World,
            None,
            MID_LAYER,
            sprite(texture, (sx, sy, sw, sh), (0.5, 1.0)),
            placed((x, FLOOR + 30.0), k % 2 == 1),
        );
    }
    let tiles = (WIDTH / w).ceil() as usize + 1;
    for i in 0..tiles {
        scene.add(
            Pass::World,
            None,
            GROUND_LAYER,
            sprite(GROUND, full, (0.5, 0.0)),
            placed((w * (i as f64 + 0.5), FLOOR - GROUND_GRASS), i % 2 == 1),
        );
    }
    scene.add(
        Pass::World,
        None,
        LEDGE_LAYER,
        sprite(
            LEDGE_ART,
            ((w - LEDGE.2) * 0.5, 0.0, LEDGE.2, h),
            (0.0, 0.0),
        ),
        Transform::at(LEDGE.0, LEDGE.1 - LEDGE_GRASS),
    );
    let (from, to) = seen(1.35);
    let clumps = 6;
    for k in 0..clumps {
        let x = from + (to - from) * (k as f64 + 0.3) / clumps as f64;
        let (texture, top) = if k % 2 == 0 {
            (NEAR_A, 640.0)
        } else {
            (NEAR_B, 700.0)
        };
        scene.add(
            Pass::World,
            None,
            NEAR_LAYER,
            sprite(texture, full, (0.5, 0.0)),
            placed((x, top), k % 3 == 1),
        );
    }
}

/// Loads every picture the vignette draws, and its layer groups: the wanderer's parts and the
/// backdrop.
pub fn load(gpu: &Gpu, renderer: &mut Renderer) -> Result<(), String> {
    let rigs: [&Rig; 3] = [&wanderer::RIG, &thorn_beetle::RIG, &forest_giant::RIG];
    let mut atlas = AtlasBuilder::default();
    for rig in rigs {
        rig.add_to(&mut atlas)?;
    }
    for (id, png) in PICTURES {
        let image = Image::decode_png(png)?;
        let image = match id {
            // The far band's top is a hard edge where its painted haze starts: faded in over
            // 150 rows, so the trees rise out of the sky.
            FAR => fade(&image, |_, y| ramp((y - 175.0) / 150.0))?,
            // The ledge is cut from the middle of its strip: its cut ends faded over 70 columns.
            LEDGE_ART => {
                let (x0, x1) = ((PICTURE.0 - LEDGE.2) * 0.5, (PICTURE.0 + LEDGE.2) * 0.5);
                fade(&image, |x, _| ramp((x - x0) / 70.0) * ramp((x1 - x) / 70.0))?
            }
            _ => image,
        };
        atlas.add(id, image);
    }
    atlas.add(WHITE, Image::new((4, 4), vec![255; 64])?);
    renderer.load_atlas(gpu, &atlas)?;
    renderer.set_groups(groups())?;
    Ok(())
}

/// 0 below 0, 1 above 1, eased between.
fn ramp(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `image` with each pixel's alpha times `by(x, y)` (pixel centres).
fn fade(image: &Image, by: impl Fn(f64, f64) -> f64) -> Result<Image, String> {
    let (w, h) = image.size();
    let mut rgba = image.rgba().to_vec();
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4 + 3) as usize;
            let k = by(f64::from(x) + 0.5, f64::from(y) + 0.5);
            rgba[i] = (f64::from(rgba[i]) * k).round() as u8;
        }
    }
    Image::new((w, h), rgba)
}

/// The night sky's colour, #040b17, behind everything.
pub fn sky() -> Color {
    Color::srgb8(4, 11, 23, 255)
}

/// The vignette run by the engine's host.
#[derive(Default)]
pub struct VignetteGame {
    pub vignette: Vignette,
}

impl Game for VignetteGame {
    type Action = Action;

    fn config(&self) -> Config {
        Config {
            title: "Bar test: the dusk forest".into(),
            rate_hz: 60,
            max_frame_ns: 250_000_000,
            max_steps: 8,
            fit: Fit::Fixed {
                width: VIEW.0,
                height: VIEW.1,
                max_scale: 4.0,
            },
            wheel_line_px: 40.0,
            graphics: GraphicsConfig::default(),
        }
    }

    fn bind(&self, map: &mut ActionMap<Action>) {
        bind(map);
    }

    fn step(&mut self, input: &InputFrame<Action>) {
        self.vignette.step(input);
    }

    fn draw(&mut self, _alpha: f64, _viewport: &Viewport) {}

    fn scene(&self) -> Option<&Scene> {
        Some(&self.vignette.scene)
    }

    fn clear_color(&self) -> Color {
        sky()
    }

    /// The vignette has no pause yet; losing focus changes nothing.
    fn focus_changed(&mut self, _focused: bool) {}

    fn load(&mut self, graphics: &mut Graphics) {
        if let Err(error) = load(graphics.gpu, graphics.renderer) {
            eprintln!("bar-test: could not load the vignette's pictures: {error}");
        }
    }
}
