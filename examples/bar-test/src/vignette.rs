//! The vignette (`docs/design/bar-test.md`, step 6; `DECISIONS.md`, 2026-11-15, "The scene's
//! layout, the beetle's hit, the ending and the backdrop picks"): three screens of dusk forest, left
//! to right, the camera following the wanderer. It starts on the forest floor; mid-way the
//! thorn-beetle patrols a raised ledge; the forest giant lies at the far right.
//!
//! The movement and jump are the sample game's (box against solid, flush stops, a jump only from
//! the ground), scaled to a 1920 by 1080 view; the game is a plain struct stepped at 60 Hz, its
//! scene built once and moved each step so the host interpolates between steps.

use crate::cutout::Rig;
use crate::wanderer;
use engine_core::animation::{Clip, ClipId, Player, Switch, Transition};
use engine_core::bone_clip::{BoneClip, animate};
use engine_core::camera::{AxisRig, Bounds, Camera, CameraRig, OneSided, Smoothing, Target};
use engine_core::skeleton::{Pose, Skeleton};
use engine_host::{Config, Game, Graphics, GraphicsConfig};
use engine_platform::input::{ActionMap, Button, InputFrame, Key, PadButton, PadSlot};
use engine_platform::viewport::{Fit, Viewport};
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::gpu::Gpu;
use engine_render::image::Image;
use engine_render::renderer::Renderer;
use engine_render::rig::{RigNodes, add_rig, add_slots, sync};
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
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
pub const END: f64 = 4820.0;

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

/// Layers: the floor and ledge art, the wanderer.
const GROUND_LAYER: i32 = 0;
const LEDGE_LAYER: i32 = 5;
const HERO_LAYER: i32 = 10;

/// The backdrop's textures, and the first id they use.
const TEXTURES: u32 = 8_000;
const GROUND: TextureId = TextureId(TEXTURES);
const LEDGE_ART: TextureId = TextureId(TEXTURES + 1);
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

/// The game's state and its scene.
pub struct Vignette {
    pub scene: Scene,
    pub camera: Camera,
    pub hero: Hero,
    solids: Vec<Solid>,
    w_skeleton: Skeleton,
    w_clips: [BoneClip; 4],
    w_timing: [Clip<(), ()>; 4],
    w_rig: RigNodes,
    /// Seconds played.
    pub time: f64,
}

/// Where the wanderer starts: a little in from the left, on the floor.
const START: (f64, f64) = (240.0, FLOOR - HERO_SIZE.1);

impl Vignette {
    pub fn new() -> Vignette {
        let mut scene = Scene::new();
        backdrop(&mut scene);
        let w_skeleton = wanderer::skeleton();
        let mut at = Transform::at(START.0 + HERO_SIZE.0 * 0.5, START.1 + HERO_SIZE.1);
        at.scale = (HERO_SCALE, HERO_SCALE);
        let w_rig = add_rig(&mut scene, Pass::World, None, HERO_LAYER, at, &w_skeleton);
        add_slots(&mut scene, &w_rig, &wanderer::slots(), &[&wanderer::skin()]);
        let rig = CameraRig {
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
        };
        let hero = Hero {
            pos: START,
            vel: (0.0, 0.0),
            on_ground: true,
            facing: 1.0,
            player: Player::new(wanderer::IDLE),
            left: w_skeleton.setup_pose(),
            pose: w_skeleton.setup_pose(),
        };
        let camera = Camera::new(rig, hero.center());
        scene.teleport_view(View::from_camera(&camera));
        Vignette {
            scene,
            camera,
            hero,
            solids: solids(),
            w_clips: wanderer::bone_clips(),
            w_timing: wanderer::timing(),
            w_skeleton,
            w_rig,
            time: 0.0,
        }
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

    /// One fixed step: input, movement, the wanderer's clip, the camera, the scene.
    pub fn step(&mut self, input: &InputFrame<Action>) {
        let dt = STEP;
        self.time += dt;
        let run = f64::from(u8::from(input.held(Action::Right)))
            - f64::from(u8::from(input.held(Action::Left)));
        let jump = input.presses(Action::Jump) > 0;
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
        self.scene.set_view(View::from_camera(&self.camera));
        let mut root = Transform::at(self.hero.feet().0, self.hero.feet().1);
        root.scale = (HERO_SCALE * self.hero.facing, HERO_SCALE);
        self.scene.set_transform(self.w_rig.root, root);
        sync(&mut self.scene, &self.w_rig, &self.hero.pose);
    }

    /// Whether the land clip has played through.
    fn landed(&self) -> bool {
        self.hero.player.time() >= wanderer::CLIPS[wanderer::LAND.0 as usize].1
    }
}

impl Default for Vignette {
    fn default() -> Self {
        Self::new()
    }
}

/// The floor's strip of ground-2 tiled across the level, each other tile mirrored so the joins
/// match, and the ledge's strip of ground-4 cut to its width.
fn backdrop(scene: &mut Scene) {
    let (w, h) = (1344.0, 768.0);
    let tiles = (WIDTH / w).ceil() as usize + 1;
    for i in 0..tiles {
        let mut at = Transform::at(w * (i as f64 + 0.5), FLOOR - GROUND_GRASS);
        if i % 2 == 1 {
            at.scale = (-1.0, 1.0);
        }
        scene.add(
            Pass::World,
            None,
            GROUND_LAYER,
            Visual::Sprite(Sprite {
                texture: GROUND,
                source: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: w,
                    height: h,
                },
                size: (w, h),
                anchor: (0.5, 0.0),
                tint: Color::WHITE,
            }),
            at,
        );
    }
    let from = (w - LEDGE.2) * 0.5;
    scene.add(
        Pass::World,
        None,
        LEDGE_LAYER,
        Visual::Sprite(Sprite {
            texture: LEDGE_ART,
            source: Rect {
                x: from,
                y: 0.0,
                width: LEDGE.2,
                height: h,
            },
            size: (LEDGE.2, h),
            anchor: (0.0, 0.0),
            tint: Color::WHITE,
        }),
        Transform::at(LEDGE.0, LEDGE.1 - LEDGE_GRASS),
    );
}

/// Loads every picture the vignette draws: the wanderer's parts and the backdrop.
pub fn load(gpu: &Gpu, renderer: &mut Renderer) -> Result<(), String> {
    let rigs: [&Rig; 1] = [&wanderer::RIG];
    let mut atlas = AtlasBuilder::default();
    for rig in rigs {
        rig.add_to(&mut atlas)?;
    }
    for (id, png) in [
        (GROUND, &art!("masters/backdrop/bt-ground-2.png")[..]),
        (LEDGE_ART, &art!("masters/backdrop/bt-ground-4.png")[..]),
    ] {
        atlas.add(id, Image::decode_png(png)?);
    }
    renderer.load_atlas(gpu, &atlas)?;
    Ok(())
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
