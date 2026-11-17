//! The vignette (`docs/design/bar-test.md`, step 6; `DECISIONS.md`, 2026-11-15, "The scene's
//! layout, the beetle's hit, the ending and the backdrop picks"): three screens of dusk forest, left
//! to right, the camera following the wanderer. It starts on the forest floor; mid-way the
//! thorn-beetle patrols a raised ledge; the forest giant lies at the far right.
//!
//! The movement and jump are the sample game's (box against solid, flush stops, a jump only from
//! the ground), scaled to a 1920 by 1080 view; the game is a plain struct stepped at 60 Hz, its
//! scene built once and moved each step so the host interpolates between steps.

use crate::cutout::{self, PaperRig, Rig};
use crate::figure::{self, Clothes, Motion};
use crate::sound::{self, Audio};
use crate::{forest_giant, thorn_beetle};
use engine_audio::{Clock, Report, Sender};
use engine_core::animation::ClipId;
use engine_core::bone_clip::BoneClip;
use engine_core::camera::{AxisRig, Bounds, Camera, CameraRig, OneSided, Smoothing, Target};
use engine_core::scaled_clock::ScaledClock;
use engine_core::skeleton::{Pose, Skeleton};
use engine_core::slots::Slot;
use engine_core::timeline::Playhead;
use engine_host::{AudioInfo, AudioSetup, Config, Game, Graphics, GraphicsConfig};
use engine_platform::input::{ActionMap, Button, InputFrame, Key, PadButton, PadSlot};
use engine_platform::viewport::{Fit, Viewport};
use engine_render::atlas::AtlasBuilder;
use engine_render::bloom::Bloom;
use engine_render::color::Color;
use engine_render::fog::Fog;
use engine_render::gpu::Gpu;
use engine_render::groups::{DepthBlur, LayerGroup};
use engine_render::image::Image;
use engine_render::light::{Light, PointLight};
use engine_render::particles::{Emitter, FireLights, Spawn};
use engine_render::ramp::LayerRamp;
use engine_render::renderer::Renderer;
use engine_render::rig::{RigNodes, Skin, add_rig, add_slots};
use engine_render::scene::{NodeId, Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::simulation::Simulation;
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
/// The mound the beetle patrols (`DECISIONS.md`, 2026-11-15, "a painted mound for the ledge"):
/// its picture's left edge, and how far below the floor's grass line its base sits (the floor's
/// edge overlaps its foot, so it grows out of the ground).
pub const MOUND_X: f64 = 2150.0;
const MOUND_SINK: f64 = 20.0;
/// Its picture's base row (its earth's flat bottom).
const MOUND_BASE: f64 = 507.0;
/// The steepest rise a walk climbs (per unit run); steeper is a step to jump.
const WALKABLE: f64 = 0.8;
/// The most the wanderer is drawn below its box to stand on a slope (world units).
const SETTLE_MOST: f64 = 18.0;
/// Seconds a jump is still allowed after walking off an edge (coyote time).
const COYOTE: f64 = 0.1;
/// Where the wanderer may go no further right: before the giant.
pub const END: f64 = 4870.0;

/// The wanderer's box (width, height), its rig's scale, and its movement: it runs at `RUN`, and a
/// jump rises about 240 (twice its height) in 0.38 s.
pub const HERO_SIZE: (f64, f64) = (56.0, 120.0);
pub const HERO_SCALE: f64 = 0.14;
pub const RUN: f64 = 330.0;
pub const JUMP: f64 = 1260.0;
pub const GRAVITY: f64 = 3300.0;
/// How fast the figure eases into and out of its stride (its walking share a second), and how long
/// a landing's squash lasts.
const STRIDE_EASE: f64 = 6.0;
/// How fast the wanderer gathers speed and sheds it (world units a second squared), and the speed
/// below which it walks rather than runs.
const ACCELERATION: f64 = 650.0;
const DECELERATION: f64 = 1800.0;
const WALK_SPEED: f64 = 130.0;
const LANDING: f64 = 0.35;

/// Layers, back to front: the sky, the far trees, the mid trunks, the floor and ledge art, the
/// wanderer, the fern clumps in front.
const SKY_LAYER: i32 = -400;
const FAR_LAYER: i32 = -200;
const DISTANT_LAYER: i32 = -150;
const MID_LAYER: i32 = -100;
const GROUND_LAYER: i32 = 0;
/// The mound stands just behind the floor, which overlaps its foot.
const MOUND_LAYER: i32 = -2;
const HERO_LAYER: i32 = 40;
const NEAR_LAYER: i32 = 150;

/// The backdrop's textures, and the first id they use.
const TEXTURES: u32 = 8_000;
/// A small white picture, tinted for the fade.
const WHITE: TextureId = TextureId(TEXTURES + 8);
/// The book (`DECISIONS.md`, 2026-11-15, "a pop-up book look"), drawn at load: the paper's grain
/// over the whole view, the stack of pages at the level's start, the gutter's shadow at its end.
const GRAIN: TextureId = TextureId(TEXTURES + 9);
const PAGES: TextureId = TextureId(TEXTURES + 10);
const GUTTER: TextureId = TextureId(TEXTURES + 11);
const FACING: TextureId = TextureId(TEXTURES + 12);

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

/// The level's walls: at the start and before the giant. The ground is a height map ([`Ground`]).
pub fn solids() -> Vec<Solid> {
    vec![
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

/// The ground: the floor, and the mound's top read from its picture, a height a world pixel.
pub struct Ground {
    /// The ground's y from x 0, one a pixel; past either end, the floor.
    surface: Vec<f64>,
    /// The mound's level top, where the beetle walks: its first and last x.
    pub top: (f64, f64),
}

impl Ground {
    /// The floor, with the mound's outline: each column's first opaque row (its grass), smoothed
    /// over 15 pixels so a tuft isn't a step.
    pub fn new() -> Result<Ground, String> {
        let image = Image::decode_png(MOUND_PNG)?;
        let (w, h) = image.size();
        let alpha = image.rgba();
        let top_y = FLOOR + MOUND_SINK - MOUND_BASE;
        let rows: Vec<Option<f64>> = (0..w)
            .map(|x| {
                (0..h)
                    .find(|&y| alpha[((y * w + x) * 4 + 3) as usize] > 128)
                    .map(f64::from)
            })
            .collect();
        let mut surface = vec![FLOOR; WIDTH as usize + 1];
        let half = 7i64;
        for x in 0..i64::from(w) {
            let near: Vec<f64> = (x - half..=x + half)
                .filter_map(|i| rows.get(usize::try_from(i).ok()?).copied().flatten())
                .collect();
            if near.is_empty() || rows[x as usize].is_none() {
                continue;
            }
            let at = (MOUND_X as i64 + x) as usize;
            if at < surface.len() {
                let mean = near.iter().sum::<f64>() / near.len() as f64;
                surface[at] = (top_y + mean).min(FLOOR);
            }
        }
        // The level top: where the mound is within 30 of its highest.
        let highest = surface.iter().copied().fold(FLOOR, f64::min);
        let level: Vec<usize> = (0..surface.len())
            .filter(|&x| surface[x] <= highest + 30.0)
            .collect();
        let top = (
            level.first().copied().unwrap_or(0) as f64,
            level.last().copied().unwrap_or(0) as f64,
        );
        Ok(Ground { surface, top })
    }

    /// The ground's y at `x`.
    pub fn at(&self, x: f64) -> f64 {
        let i = x.round();
        if i < 0.0 || i as usize >= self.surface.len() {
            return FLOOR;
        }
        self.surface[i as usize]
    }

    /// The highest ground (least y) under `from` to `to`.
    pub fn under(&self, from: f64, to: f64) -> f64 {
        let (a, b) = (from.floor().max(0.0) as usize, to.ceil().max(0.0) as usize);
        (a..=b).map(|x| self.at(x as f64)).fold(FLOOR, f64::min)
    }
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
    /// Seconds left in which a jump is still allowed after leaving the ground.
    coyote: f64,
    /// 1 facing right, −1 left.
    pub facing: f64,
    /// Where it is in its stride (`figure::advance`, from the distance it covers).
    phase: f64,
    /// Its acceleration along its facing this step (−1 to 1), and that eased for the lean.
    urge: f64,
    eased_urge: f64,
    /// How far into its stride it is (0 standing, 1 walking).
    walking: f64,
    /// Seconds since it left the ground, while airborne.
    airborne: Option<f64>,
    /// What is left of a landing's squash (1 at touchdown, 0 done).
    landing: f64,
    /// How far below its box the wanderer is drawn, eased: on a slope the box rests on the
    /// uphill ground under its width, and the figure is settled onto the ground under its middle
    /// so it walks on the slope rather than hovering up it.
    settle: f64,
    pose: Pose,
}

impl Hero {
    /// The ground point under the wanderer: its rig's root.
    pub fn feet(&self) -> (f64, f64) {
        (self.pos.0 + HERO_SIZE.0 * 0.5, self.pos.1 + HERO_SIZE.1)
    }

    /// Where its figure stands: its feet, settled onto the ground under its middle.
    pub fn drawn_feet(&self) -> (f64, f64) {
        let (x, y) = self.feet();
        (x, y + self.settle)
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
    fn new(ground: &Ground) -> Beetle {
        Beetle {
            x: ground.top.0 + (ground.top.1 - ground.top.0) * 0.6,
            facing: -1.0,
            patrol: 0.0,
            turning: None,
        }
    }

    /// Its body's box (top-left, size) standing on `ground`: the shell and belly, not the thorns'
    /// tips or the legs.
    pub fn body(&self, ground: &Ground) -> ((f64, f64), (f64, f64)) {
        (
            (
                self.x - BEETLE_BOX.0 * 0.5,
                ground.at(self.x) - BEETLE_BOX.1 - BEETLE_LIFT,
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
const BEETLE_LAYER: i32 = 30;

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
const GIANT_LAYER: i32 = 20;
/// The giant wakes once the wanderer's feet pass this.
pub const WAKE_X: f64 = 4100.0;
/// The ending (`DECISIONS.md`, 2026-11-15): standing still within `NEAR_END` of the end wall
/// for `STILL_FOR` before the awake giant, it bows (its neck and head lowered a further
/// `NECK_BOW` and `HEAD_BOW` over `BOW_TIME`); from `NIGHT_START` night falls over `NIGHT_TIME`
/// (the playfield's ambient sinks to `NIGHT_AMBIENT` and a wash darkens the cards behind it, while
/// the lantern, the embers, the motes and the giant's flowers go on glowing), and from `FADE_START`
/// the screen fades to the night sky over `FADE_TIME`.
const NEAR_END: f64 = 160.0;
const STILL_FOR: f64 = 1.0;
const BOW_TIME: f64 = 1.5;
const NECK_BOW: f64 = 0.32;
const HEAD_BOW: f64 = 0.25;
const NIGHT_START: f64 = 0.6;
const NIGHT_TIME: f64 = 3.0;
const NIGHT_AMBIENT: (f32, f32, f32) = (0.05, 0.06, 0.13);
/// The ferns' card in front, unlit at dusk (as painted), darkened this far by night.
const NIGHT_NEAR: (f32, f32, f32) = (0.2, 0.22, 0.34);
/// The night's wash over the cards: the front of the mid card's group (over its trunks and so
/// over every card behind it, behind the playfield); how dark it gets at most.
const NIGHT_LAYER: i32 = MID_LAYER + 29;
const NIGHT_WASH: f64 = 0.86;
const FADE_START: f64 = 5.5;
const FADE_TIME: f64 = 2.5;
/// The fade in after a start or a restart, and the fade's layer over everything.
const FADE_IN: f64 = 0.6;
const FADE_LAYER: i32 = 100;

/// The light (`docs/design/bar-test.md`, step 6): a dusky blue ambient over the playfield (the
/// backdrop's layers are left as painted), the lantern's warm light (brighter by `LANTERN_RISE`
/// as the giant bows), the giant's flowers' soft blue, a faint amber at the beetle's thorns.
/// Radii and cores are world units (a light under a rig's bone is scaled by the rig, so [`light`]
/// divides it back out).
const AMBIENT: (f32, f32, f32) = (0.4, 0.42, 0.6);
const LANTERN: (f32, f32, f32) = (1.7, 1.0, 0.38);
const LANTERN_RADIUS: f64 = 520.0;
const LANTERN_CORE: f64 = 110.0;
const LANTERN_RISE: f64 = 1.4;
/// The lantern's flame (`lantern_flame`): soft glowing dots in its glass, lighting what is near
/// with the flicker of their own births and deaths (fire lights), this much of their summed colour.
const FLAME_LIGHT: f64 = 0.08;
const FLAME_RADIUS: f64 = 380.0;
/// The lantern drawn a little larger than the figure's hand would hold (a storybook lantern), so it
/// reads at the wanderer's size; and how much of the scene's light its painted glass takes: none (it is
/// lit from within, so it shows as painted, never bleached by its own light).
const LANTERN_SIZE: f64 = 1.35;
const LANTERN_LIT: f32 = 0.0;
/// The far leg's shade: the near leg's picture darkened and cooled, in shadow behind the body.
fn far_shade() -> Color {
    Color::linear(0.58, 0.6, 0.7, 1.0)
}
/// The far leg's parts.
const FAR_LEG: [&str; 3] = ["far-thigh", "far-shin", "far-foot"];
/// The lantern's embers (`lantern_embers`): a few sparks drifting up out of it and off on the
/// air, left behind where they rose as the wanderer walks on.
const EMBER_LAYER: i32 = MOTE_LAYER;
/// The lantern's glass in its part's bone (master pixels from the lantern's pivot).
const LANTERN_GLASS: (f64, f64) = (4.0, 73.0);
/// The giant's flower light, from its body's pivot (master pixels, before the mirror).
const FLOWERS: (f64, f64) = (-120.0, -170.0);
/// The beetle's thorn light, from its body's pivot.
const THORNS: (f64, f64) = (0.0, -230.0);
/// Drifting motes: their layer, just in front of the playfield's characters.
const MOTE_LAYER: i32 = 50;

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

/// What the vignette makes a sound of, for `crate::sound` to voice (`docs/design/bar-test.md`,
/// step 7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    /// A foot strikes the ground.
    Step,
    Jump,
    Land,
    /// The beetle's foot, each tripod's step.
    Click,
    /// The beetle turning.
    Scrape,
    /// The giant's breath, each of its sleeping or waking clip's cycles.
    Breath,
    /// The giant waking.
    Groan,
    Hurt,
    /// The last life lost.
    Lose,
    /// The giant bows.
    Bow,
    /// The vignette began again.
    Restart,
}

/// A sound heard this step: what, where along the world, and how strongly (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard {
    pub sound: Sound,
    pub x: f64,
    pub strength: f64,
}

/// How near harm is for the score (`Vignette::danger`): full within `DANGER_NEAR` of the beetle's
/// body, none past `DANGER_FAR`; `WAKING_DANGER` while the giant wakes, easing to none over
/// `WAKING_EASE` seconds once it is awake (its waking is shorter than a bar, so the score's turn
/// to tense, which waits for the next bar, would otherwise be called off before it came).
const DANGER_NEAR: f64 = 220.0;
const DANGER_FAR: f64 = 700.0;
const WAKING_DANGER: f64 = 0.8;
const WAKING_EASE: f64 = 4.0;
/// The beetle's patrol clip time between its feet's clicks (half its clip: one a tripod).
const CLICK_EVERY: f64 = 0.45;
/// The fall speed (pixels a second) that lands at full strength.
const HARD_LANDING: f64 = 1400.0;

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
    /// The floor and the mound.
    pub ground: Ground,
    w_skeleton: Skeleton,
    /// The wanderer's clothes in motion.
    clothes: Clothes,
    w_rig: RigNodes,
    b_skeleton: Skeleton,
    b_clips: [BoneClip; 3],
    b_rig: RigNodes,
    /// The characters' rims and shadows: copies of each rig behind it (the wanderer's, the
    /// beetle's, the giant's).
    rims: [RigNodes; 3],
    /// The rims' sprites: unlit at dusk, taking the light as night falls (so they sink into the
    /// dark but for what the lantern lights).
    rim_sprites: Vec<NodeId>,
    shadows: [RigNodes; 3],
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
    /// The night's wash over the cards in the ending, and how far night had fallen when the
    /// playfield's ambient was last set.
    night_wash: NodeId,
    lit_night: f64,
    /// The lantern's light.
    lantern: NodeId,
    /// The lantern's embers, an emitter at its glass in the world.
    embers: NodeId,
    /// The scenery standing on the cards, folding up into view.
    cards: Vec<Card>,
    /// Sparks from a hit, and the scene time they are gone.
    sparks: Vec<(NodeId, f64)>,
    /// Seconds played (real time).
    pub time: f64,
    /// What was heard this step.
    pub heard: Vec<Heard>,
}

/// How far in from its box's sides the wanderer stands on the ground (its boots, not its cloak).
const FOOTING: f64 = 10.0;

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
            min: (-MARGIN, 0.0),
            max: (WIDTH, VIEW.1),
        }),
        ..CameraRig::default()
    }
}

/// The camera on `center`, `DISTANCE` in front of the playfield.
fn new_camera(center: (f64, f64)) -> Camera {
    let mut camera = Camera::new(camera_rig(), center);
    camera.distance = Some(DISTANCE);
    camera
}

fn hero_at_start(skeleton: &Skeleton) -> Hero {
    Hero {
        pos: START,
        vel: (0.0, 0.0),
        on_ground: true,
        coyote: COYOTE,
        facing: 1.0,
        phase: 0.0,
        urge: 0.0,
        eased_urge: 0.0,
        walking: 0.0,
        airborne: None,
        landing: 0.0,
        settle: 0.0,
        pose: skeleton.setup_pose(),
    }
}

impl Vignette {
    pub fn new() -> Vignette {
        let mut scene = Scene::new();
        let cards = backdrop(&mut scene);
        book(&mut scene);
        let w_skeleton = figure::RIG.skeleton();
        let w_rig = add_rig(
            &mut scene,
            Pass::World,
            None,
            HERO_LAYER,
            Transform::IDENTITY,
            &w_skeleton,
        );
        let mut w_skin = figure::RIG.skin();
        for entry in &mut w_skin.entries {
            if let Visual::Sprite(sprite) = &mut entry.visual
                && FAR_LEG.contains(&entry.name.as_str())
            {
                sprite.tint = far_shade();
            }
        }
        let w_slots = add_slots(&mut scene, &w_rig, &figure::RIG.slots(), &[&w_skin]);
        for (name, node, _) in w_slots.slots.iter().flatten() {
            if name == "lantern" {
                scene.set_lit(*node, LANTERN_LIT);
            }
        }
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
        // A copy of a rig behind it in `skin`: its rim (unlit, a muted cream) or its shadow.
        let copy = |scene: &mut Scene,
                    skeleton: &Skeleton,
                    slots: &[Slot],
                    skin: &Skin,
                    layer: i32,
                    lit: bool| {
            let nodes = add_rig(
                scene,
                Pass::World,
                None,
                layer,
                Transform::IDENTITY,
                skeleton,
            );
            let sprites = add_slots(scene, &nodes, slots, &[skin]);
            let drawn: Vec<NodeId> = sprites.slots.iter().flatten().map(|s| s.1).collect();
            if !lit {
                for node in &drawn {
                    scene.set_lit(*node, 0.0);
                }
            }
            (nodes, drawn)
        };
        let rigs: [(&Rig, &Skeleton, i32); 3] = [
            (&figure::RIG, &w_skeleton, HERO_LAYER),
            (&thorn_beetle::RIG, &b_skeleton, BEETLE_LAYER),
            (&forest_giant::RIG, &g_skeleton, GIANT_LAYER),
        ];
        let rim_copies = rigs.map(|(rig, skeleton, layer)| {
            let skin = rig.rim_skin(rim_tint());
            copy(&mut scene, skeleton, &rig.slots(), &skin, layer - 1, false)
        });
        let rim_sprites: Vec<NodeId> = rim_copies.iter().flat_map(|c| c.1.clone()).collect();
        let rims = rim_copies.map(|c| c.0);
        let shadows = rigs.map(|(rig, skeleton, layer)| {
            let skin = rig.shadow_skin(shadow_tint());
            copy(&mut scene, skeleton, &rig.slots(), &skin, layer - 2, true).0
        });
        let fade = scene.add(
            Pass::Screen,
            None,
            FADE_LAYER,
            fade_visual(1.0),
            Transform::IDENTITY,
        );
        let night_wash = scene.add(
            Pass::World,
            None,
            NIGHT_LAYER,
            night_visual(0.0),
            Transform::at(-MARGIN - 3000.0, -1200.0),
        );
        scene.set_lit(night_wash, 0.0);
        scene.set_visible(night_wash, false);
        let giant = Giant {
            waking: Waking::Asleep,
            t: 0.0,
            pose: g_skeleton.setup_pose(),
        };
        let lantern_bone = w_rig.bones[figure::RIG.index("lantern")];
        let lantern = light(
            &mut scene,
            lantern_bone,
            (HERO_LAYER, HERO_SCALE * LANTERN_SIZE),
            LANTERN_GLASS,
            lantern_light(0.0),
        );
        scene.add(
            Pass::World,
            Some(lantern_bone),
            HERO_LAYER + 1,
            Visual::Particles(lantern_flame()),
            Transform::at(LANTERN_GLASS.0, LANTERN_GLASS.1),
        );
        scene.add(
            Pass::World,
            Some(lantern_bone),
            HERO_LAYER + 1,
            Visual::Particles(lantern_haze()),
            Transform::at(LANTERN_GLASS.0, LANTERN_GLASS.1),
        );
        let embers = scene.add(
            Pass::World,
            None,
            EMBER_LAYER,
            Visual::Particles(lantern_embers()),
            Transform::IDENTITY,
        );
        light(
            &mut scene,
            g_rig.bones[forest_giant::RIG.index("body")],
            (GIANT_LAYER, GIANT_SCALE),
            FLOWERS,
            PointLight::new(Color::linear(0.25, 0.7, 1.0, 1.0), 420.0, 130.0),
        );
        light(
            &mut scene,
            b_rig.bones[thorn_beetle::RIG.index("body")],
            (BEETLE_LAYER, BEETLE_SCALE),
            THORNS,
            PointLight::new(Color::linear(1.0, 0.5, 0.15, 1.0), 140.0, 50.0),
        );
        motes(&mut scene);
        set_atmosphere(&mut scene);
        let hero = hero_at_start(&w_skeleton);
        let camera = new_camera(hero.center());
        let mut vignette = Vignette {
            scene,
            camera,
            hero,
            beetle: Beetle::new(&Ground::new().expect("the mound's picture decodes")),
            lives: LIVES,
            clock: ScaledClock::new(),
            safe: None,
            over: None,
            solids: solids(),
            ground: Ground::new().expect("the mound's picture decodes"),
            clothes: Clothes::new(&w_skeleton, HERO_SCALE),
            w_skeleton,
            w_rig,
            b_clips: thorn_beetle::bone_clips(),
            b_skeleton,
            b_rig,
            rims,
            rim_sprites,
            shadows,
            icons,
            g_clips: forest_giant::bone_clips(),
            g_skeleton,
            g_rig,
            giant,
            near: 0.0,
            ending: None,
            since: 0.0,
            fade,
            night_wash,
            lit_night: 0.0,
            lantern,
            embers,
            cards,
            sparks: Vec::new(),
            time: 0.0,
            heard: Vec::new(),
        };
        vignette.restart();
        vignette
    }

    /// Back to the start: the wanderer on the floor at the left with every life, the beetle on its
    /// ledge, the camera on the wanderer; everything placed without blending (a cut).
    pub fn restart(&mut self) {
        self.hero = hero_at_start(&self.w_skeleton);
        self.clothes.reset();
        self.beetle = Beetle::new(&self.ground);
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
        self.heard.push(Heard {
            sound: Sound::Restart,
            x: START.0,
            strength: 1.0,
        });
        for (node, _) in self.sparks.drain(..) {
            self.scene.remove(node);
        }
        self.camera = new_camera(self.hero.center());
        self.scene.teleport_view(View::from_camera(&self.camera));
        self.place(true);
    }

    /// One fixed step: input, movement, the beetle, a touch of it, the clips, the camera, the
    /// scene.
    pub fn step(&mut self, input: &InputFrame<Action>) {
        self.heard.clear();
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
        // How fast it was falling when it came down.
        let mut fell = 0.0;
        {
            let hero = &mut self.hero;
            // Speed builds over about half a second (so a walk breaks into a run) and falls
            // faster; turning about is quick.
            let wanted = run * RUN;
            let rate = if wanted.abs() > hero.vel.0.abs() && wanted * hero.vel.0 >= 0.0 {
                ACCELERATION
            } else {
                DECELERATION
            };
            let before = hero.vel.0;
            hero.vel.0 += (wanted - hero.vel.0).clamp(-rate * dt, rate * dt);
            hero.urge = ((hero.vel.0.abs() - before.abs()) / (ACCELERATION * dt)).clamp(-1.0, 1.0);
            if run != 0.0 {
                hero.facing = run.signum();
            }
            if jump && (hero.on_ground || hero.coyote > 0.0) {
                hero.vel.1 = -JUMP;
                hero.on_ground = false;
                hero.coyote = 0.0;
                self.heard.push(Heard {
                    sound: Sound::Jump,
                    x: hero.pos.0 + HERO_SIZE.0 * 0.5,
                    strength: 1.0,
                });
            }
            hero.vel.1 += GRAVITY * dt;
            // Along: the walls stop it; the ground ahead it walks up where the rise is walkable,
            // else that is a step it must jump.
            let dx = hero.vel.0 * dt;
            let from = hero.pos.0;
            move_axis(&self.solids, &mut hero.pos, &mut hero.vel, HERO_SIZE, 0, dx);
            let feet = hero.pos.1 + HERO_SIZE.1;
            let ahead = self
                .ground
                .under(hero.pos.0 + FOOTING, hero.pos.0 + HERO_SIZE.0 - FOOTING);
            if ahead < feet - 0.5 {
                let rise = feet - ahead;
                if hero.on_ground && rise <= dx.abs() * WALKABLE + 1.0 {
                    hero.pos.1 = ahead - HERO_SIZE.1;
                } else {
                    hero.pos.0 = from;
                    hero.vel.0 = 0.0;
                }
            }
            // Up and down: it lands on the ground, and stays on it down a walkable slope.
            let feet = hero.pos.1 + HERO_SIZE.1;
            let below = self
                .ground
                .under(hero.pos.0 + FOOTING, hero.pos.0 + HERO_SIZE.0 - FOOTING);
            let dy = hero.vel.1 * dt;
            let descent = (hero.vel.0 * dt).abs() * WALKABLE + 2.0;
            if hero.vel.1 >= 0.0
                && (feet + dy >= below || (hero.on_ground && below - feet <= descent))
            {
                hero.pos.1 = below - HERO_SIZE.1;
                fell = hero.vel.1;
                hero.vel.1 = 0.0;
                hero.on_ground = true;
                hero.coyote = COYOTE;
            } else {
                hero.pos.1 += dy;
                hero.on_ground = false;
                hero.coyote = (hero.coyote - dt).max(0.0);
            }
        }
        {
            // Settled onto the ground under its middle while on a slope; eased, so a step
            // onto the slope doesn't jump.
            let hero = &mut self.hero;
            let (x, y) = hero.feet();
            let want = if hero.on_ground {
                (self.ground.at(x) - y).clamp(0.0, SETTLE_MOST)
            } else {
                0.0
            };
            hero.settle += (want - hero.settle) * (dt * 18.0).min(1.0);
        }
        self.step_beetle(dt);

        // A touch of the beetle costs a life, outside the safe time.
        if let Some(safe) = &mut self.safe {
            safe.advance(dt);
            if safe.total() >= SAFE_TIME {
                self.safe = None;
            }
        }
        let (body, size) = self.beetle.body(&self.ground);
        let inset = (self.hero.pos.0 + TOUCH_INSET, self.hero.pos.1 + TOUCH_INSET);
        let inset_size = (
            HERO_SIZE.0 - 2.0 * TOUCH_INSET,
            HERO_SIZE.1 - 2.0 * TOUCH_INSET,
        );
        if playing && self.safe.is_none() && overlaps(inset, inset_size, body, size) {
            self.lives -= 1;
            self.clock.hit_stop(HIT_STOP.0, HIT_STOP.1);
            let x = self.hero.center().0;
            self.heard.push(Heard {
                sound: Sound::Hurt,
                x,
                strength: 1.0,
            });
            if self.lives == 0 {
                self.heard.push(Heard {
                    sound: Sound::Lose,
                    x,
                    strength: 1.0,
                });
            }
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
                self.heard.push(Heard {
                    sound: Sound::Bow,
                    x: GIANT_X,
                    strength: 1.0,
                });
            }
        } else {
            self.near = 0.0;
        }
        self.step_giant(dt);

        // The wanderer's figure: its stride driven by the distance it covers, easing in and out;
        // its time in the air; a landing's squash; then its clothes swung over the pose.
        {
            let hero = &mut self.hero;
            let pace = ((hero.vel.0.abs() - WALK_SPEED) / (RUN - WALK_SPEED)).clamp(0.0, 1.0);
            let before = hero.phase;
            hero.phase = figure::advance(hero.phase, (hero.vel.0 * dt).abs() / HERO_SCALE, pace);
            // A footfall as either foot's stance begins (the near foot's at phase 0, the far
            // foot's at a half), striding on the ground.
            let moved = (hero.phase - before).rem_euclid(1.0);
            let strikes = [0.0, 0.5]
                .iter()
                .any(|&at: &f64| moved > 0.0 && (at - before).rem_euclid(1.0) <= moved);
            if hero.on_ground && hero.walking > 0.3 && strikes {
                self.heard.push(Heard {
                    sound: Sound::Step,
                    x: hero.pos.0 + HERO_SIZE.0 * 0.5,
                    strength: 0.55 + 0.45 * pace,
                });
            }
            hero.eased_urge += (hero.urge - hero.eased_urge) * (dt * 8.0).min(1.0);
            let wants = if hero.on_ground {
                (hero.vel.0.abs() / WALK_SPEED).min(1.0)
            } else {
                hero.walking
            };
            hero.walking += (wants - hero.walking).clamp(-STRIDE_EASE * dt, STRIDE_EASE * dt);
            hero.airborne = if hero.on_ground {
                None
            } else {
                Some(hero.airborne.unwrap_or(0.0) + dt)
            };
            if hero.on_ground && !was_on_ground {
                hero.landing = 1.0;
                self.heard.push(Heard {
                    sound: Sound::Land,
                    x: hero.pos.0 + HERO_SIZE.0 * 0.5,
                    strength: (fell / HARD_LANDING).clamp(0.25, 1.0),
                });
            }
            hero.landing = (hero.landing - dt / LANDING).max(0.0);
            let squash = if hero.landing > 0.0 {
                engine_core::math::sin(std::f64::consts::PI * (1.0 - hero.landing))
            } else {
                0.0
            };
            let motion = Motion {
                phase: hero.phase,
                walking: hero.walking,
                pace,
                urge: hero.eased_urge,
                airborne: hero.airborne,
                rise: (hero.vel.1 / JUMP).clamp(-1.0, 1.0),
                landing: squash,
                time: self.time,
            };
            let mut pose = figure::pose(&self.w_skeleton, &motion);
            let feet = hero.drawn_feet();
            let mut root = Transform::at(feet.0, feet.1);
            root.scale = (HERO_SCALE * hero.facing, HERO_SCALE);
            self.clothes.step(
                &self.w_skeleton,
                &mut pose,
                root.matrix(),
                dt,
                breeze(self.time),
            );
            // The lantern, larger at its handle.
            pose.local[figure::RIG.index("lantern")].scale = (LANTERN_SIZE, LANTERN_SIZE);
            hero.pose = pose;
        }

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
        let was = beetle.patrol;
        beetle.patrol += dt * BEETLE_RATE;
        if (was / CLICK_EVERY).floor() != (beetle.patrol / CLICK_EVERY).floor() {
            self.heard.push(Heard {
                sound: Sound::Click,
                x: beetle.x,
                strength: 1.0,
            });
        }
        beetle.x += beetle.facing * thorn_beetle::PATROL_SPEED * BEETLE_SCALE * BEETLE_RATE * dt;
        let (low, high) = (
            self.ground.top.0 + BEETLE_MARGIN,
            self.ground.top.1 - BEETLE_MARGIN,
        );
        if (beetle.facing > 0.0 && beetle.x >= high) || (beetle.facing < 0.0 && beetle.x <= low) {
            beetle.x = beetle.x.clamp(low, high);
            beetle.turning = Some(0.0);
            self.heard.push(Heard {
                sound: Sound::Scrape,
                x: beetle.x,
                strength: 1.0,
            });
        }
    }

    /// The giant's step: asleep until the wanderer passes `WAKE_X`, then waking, then awake; its
    /// head following the wanderer's from part way through its waking (through
    /// `forest_giant::follow`, worked as if it faced right: the root unmirrored and the target
    /// mirrored about it), and bowing in the ending.
    fn step_giant(&mut self, dt: f64) {
        let wake_len = forest_giant::CLIPS[forest_giant::WAKE.0 as usize].1;
        let giant = &mut self.giant;
        let was = giant.t;
        giant.t += dt;
        // A breath each cycle of its sleeping or awake clip.
        let cycle = match giant.waking {
            Waking::Asleep => forest_giant::CLIPS[forest_giant::SLEEP.0 as usize].1,
            Waking::Awake => forest_giant::CLIPS[forest_giant::AWAKE.0 as usize].1,
            Waking::Waking => 0.0,
        };
        if cycle > 0.0 && (was / cycle).floor() != (giant.t / cycle).floor() {
            self.heard.push(Heard {
                sound: Sound::Breath,
                x: GIANT_X,
                strength: 1.0,
            });
        }
        match giant.waking {
            Waking::Asleep if self.hero.feet().0 > WAKE_X => {
                giant.waking = Waking::Waking;
                giant.t = 0.0;
                self.heard.push(Heard {
                    sound: Sound::Groan,
                    x: GIANT_X,
                    strength: 1.0,
                });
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

    /// How near the wanderer is to harm, 0 to 1, for the score: by its distance from the beetle's
    /// body, at least `WAKING_DANGER` while the giant wakes and easing off after, none in the
    /// ending or once lost.
    pub fn danger(&self) -> f32 {
        if self.ending.is_some() || self.over.is_some() {
            return 0.0;
        }
        let (body, size) = self.beetle.body(&self.ground);
        let c = self.hero.center();
        let (dx, dy) = (c.0 - (body.0 + size.0 * 0.5), c.1 - (body.1 + size.1 * 0.5));
        let d = (dx * dx + dy * dy).sqrt();
        let near = (1.0 - (d - DANGER_NEAR) / (DANGER_FAR - DANGER_NEAR)).clamp(0.0, 1.0);
        let waking = match self.giant.waking {
            Waking::Asleep => 0.0,
            Waking::Waking => WAKING_DANGER,
            Waking::Awake => WAKING_DANGER * (1.0 - self.giant.t / WAKING_EASE).max(0.0),
        };
        near.max(waking) as f32
    }

    /// How dark the fade is: in from the night sky at a start, out to it as the last life goes
    /// or as the ending finishes.
    /// How far night has fallen in the ending, 0 to 1.
    pub fn night(&self) -> f64 {
        self.ending
            .map_or(0.0, |ending| ramp((ending - NIGHT_START) / NIGHT_TIME))
    }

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
        let night = self.night();
        let scene = &mut self.scene;
        let set = |scene: &mut Scene, node, t| {
            if cut {
                scene.teleport(node, t);
            } else {
                scene.set_transform(node, t);
            }
        };
        // A rig and its rim and shadow copies posed together, the shadow fallen down and right.
        let pose_rig = |scene: &mut Scene, rigs: [&RigNodes; 3], root: Transform, pose: &Pose| {
            let mut fallen = root;
            fallen.translation.0 += FIGURE_SHADOW.0;
            fallen.translation.1 += FIGURE_SHADOW.1;
            for (rig, at) in rigs.into_iter().zip([root, root, fallen]) {
                set(scene, rig.root, at);
                for (node, local) in rig.bones.iter().zip(&pose.local) {
                    set(scene, *node, *local);
                }
            }
        };
        let feet = self.hero.drawn_feet();
        let mut root = Transform::at(feet.0, feet.1);
        root.scale = (HERO_SCALE * self.hero.facing, HERO_SCALE);
        let rigs = [&self.w_rig, &self.rims[0], &self.shadows[0]];
        pose_rig(scene, rigs, root, &self.hero.pose);
        // The embers rise from the lantern's glass, wherever the walk has swung it.
        let bones = self.w_skeleton.world(&self.hero.pose, root.matrix());
        let glass = bones[figure::RIG.index("lantern")].apply(LANTERN_GLASS);
        set(scene, self.embers, Transform::at(glass.0, glass.1));
        // Blinks five times a second of scaled time while safe.
        let shown = self
            .safe
            .as_ref()
            .is_none_or(|safe| (safe.total() * 10.0).floor() as i64 % 2 == 0);
        scene.set_visible(self.w_rig.root, shown);
        scene.set_visible(self.rims[0].root, shown);
        scene.set_visible(self.shadows[0].root, shown);

        // The beetle and the giant fold up into view like the scenery, hinged at their feet.
        let cx = self.camera.view_center().0;
        let beetle = &self.beetle;
        let mut root = Transform::at(beetle.x, self.ground.at(beetle.x));
        root.scale = (
            BEETLE_SCALE * beetle.facing,
            BEETLE_SCALE * standing(beetle.x, BEETLE_HALF, cx),
        );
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
        pose_rig(
            scene,
            [&self.b_rig, &self.rims[1], &self.shadows[1]],
            root,
            &pose,
        );
        for (i, icon) in self.icons.iter().enumerate() {
            scene.set_visible(*icon, (i as u32) < self.lives);
        }
        let mut root = Transform::at(GIANT_X, FLOOR + GIANT_SINK);
        root.scale = (
            -GIANT_SCALE,
            GIANT_SCALE * standing(GIANT_X, GIANT_HALF, cx),
        );
        let rigs = [&self.g_rig, &self.rims[2], &self.shadows[2]];
        pose_rig(scene, rigs, root, &self.giant.pose);
        scene.set_visual(self.fade, fade_visual(fade));
        scene.set_visible(self.fade, fade > 0.0);
        scene.set_visual(self.night_wash, night_visual(night));
        scene.set_visible(self.night_wash, night > 0.0);
        if night != self.lit_night {
            set_ambient(scene, night);
            for node in &self.rim_sprites {
                scene.set_lit(*node, night as f32);
            }
            self.lit_night = night;
        }

        // The scenery folds up into view: each piece, hinged at its base, stands as it comes
        // `FOLD_BAND` in from either side of the screen (its own half width counted), and lies down
        // again as it leaves. Its shadow folds with it.
        for card in &self.cards {
            if !card.folds {
                continue;
            }
            let x = VIEW.0 * 0.5 + (card.hinge.0 - cx) * card.card;
            let up = standing_at(x, card.half * card.card);
            let mut at = placed(card.hinge, card.scale, card.mirror);
            at.scale.1 *= up;
            set(scene, card.node, at);
            if let Some(shadow) = card.shadow {
                at.translation.0 += CARD_SHADOW.0 / card.card;
                at.translation.1 += CARD_SHADOW.1 / card.card;
                set(scene, shadow, at);
            }
        }
    }
}

/// The evening breeze on the wanderer's clothes, the most it blows (world units a second squared;
/// the clothes' gravity at the wanderer's scale is about 3,400).
const BREEZE: f64 = 900.0;

/// The breeze at `t` seconds: from the right (behind the wanderer as it sets out), gusting slowly
/// and never quite still, with a quick flutter over it that lifts the hem a little.
fn breeze(t: f64) -> (f64, f64) {
    use engine_core::math::sin;
    let gust = 0.55 + 0.45 * sin(t * 0.7) * sin(t * 0.31 + 1.3);
    let flutter = 0.3 * sin(t * 5.3) * sin(t * 2.9 + 0.5);
    (-BREEZE * (gust + flutter), -0.2 * BREEZE * flutter.abs())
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

/// A point light under `bone` of a rig drawn at `scale`, on `layer`, at `at` in the bone's frame;
/// its radius and core in world units (the renderer scales a light by its node, so they are
/// divided by the rig's scale here).
fn light(
    scene: &mut Scene,
    bone: NodeId,
    (layer, scale): (i32, f64),
    at: (f64, f64),
    mut light: PointLight,
) -> NodeId {
    light.radius /= scale;
    light.core /= scale;
    scene.add(
        Pass::World,
        Some(bone),
        layer,
        Visual::Light(Light::Point(light)),
        Transform::at(at.0, at.1),
    )
}

/// The lantern's flame: small bright tongues welling up inside its glass and fading, drawn as
/// light (bloom gives the glass its glow), their fire lights flickering on what is near; the
/// painted lantern shows round them. In the lantern bone's space, so in master pixels (world units
/// over the lantern's scale).
fn lantern_flame() -> Emitter {
    let k = 1.0 / (HERO_SCALE * LANTERN_SIZE);
    let mut flame = Emitter::new(0x1a47_e2a0, 22.0, 0.4);
    flame.spawn = Spawn::Box {
        size: (1.5 * k, 1.5 * k),
    };
    flame.life_spread = 0.35;
    flame.velocity = (0.0, -4.0 * k);
    flame.spread = 0.4;
    flame.speed_spread = 0.6;
    flame.wobble = (0.6 * k, 2.3);
    flame.size = (8.0 * k, 3.0 * k);
    flame.color = (
        Color::linear(3.2, 1.7, 0.5, 0.9),
        Color::linear(0.3, 0.08, 0.0, 0.0),
    );
    flame.glow = true;
    flame.lights = Some(FireLights {
        count: 1,
        strength: FLAME_LIGHT,
        radius: FLAME_RADIUS * k,
    });
    flame
}

/// The lantern's haze: a few wide, very faint warm dots swelling at the glass and fading,
/// overlapping, so the air just round the lantern glows and gently breathes without hiding it. In
/// the lantern bone's space.
fn lantern_haze() -> Emitter {
    let k = 1.0 / (HERO_SCALE * LANTERN_SIZE);
    let mut haze = Emitter::new(0x1a47_e2a2, 2.5, 1.8);
    haze.life_spread = 0.3;
    haze.size = (40.0 * k, 70.0 * k);
    haze.color = (
        Color::linear(0.15, 0.08, 0.02, 0.0),
        Color::linear(0.0, 0.0, 0.0, 0.0),
    );
    haze.glow = true;
    haze
}

/// The lantern's embers: gold sparks rising out of it and wandering off on the air, fading to
/// amber, glowing dots like the forest's motes. Simulated in the world where the GPU can (left
/// behind where they rose as the wanderer walks on); elsewhere they rise with the lantern.
fn lantern_embers() -> Emitter {
    let mut embers = Emitter::new(0x1a47_e2a1, 4.5, 2.6);
    embers.spawn = Spawn::Box { size: (10.0, 8.0) };
    embers.life_spread = 0.4;
    embers.velocity = (0.0, -34.0);
    embers.spread = 0.8;
    embers.speed_spread = 0.5;
    embers.gravity = (0.0, -6.0);
    embers.drag = 0.5;
    embers.wobble = (10.0, 0.45);
    embers.size = (12.0, 5.0);
    embers.color = (
        Color::linear(2.4, 1.5, 0.5, 1.0),
        Color::linear(0.9, 0.35, 0.06, 0.0),
    );
    embers.glow = true;
    let mut air = Simulation::new(64);
    air.world_space = true;
    air.turbulence = (35.0, 90.0);
    embers.simulate = Some(air);
    embers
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

/// The scene's ambient light, fog, blur and bloom: the dusky ambient over the playfield's layers;
/// a blue fog thickening with each card's depth, and blur from depth, both nothing on the
/// playfield; bloom on what the lantern lights past white.
fn set_atmosphere(scene: &mut Scene) {
    set_ambient(scene, 0.0);
    let mist = Fog {
        color: Color::srgb8(62, 76, 148, 255),
        depths: (0.0, 3500.0),
        depth_amounts: (0.0, 0.6),
        desaturate: 0.2,
        ..Fog::NONE
    };
    let fogged = scene.set_fog(
        [FAR_LAYER, DISTANT_LAYER, MID_LAYER]
            .map(|layer| LayerRamp {
                layers: layer - 15..=layer + 15,
                near: mist,
                far: mist,
            })
            .to_vec(),
    );
    let blurred = scene.set_depth_blur(Some(DepthBlur {
        focus: 0.0,
        aperture: 4.0,
        max: 5.0,
    }));
    let bloomed = scene.set_bloom(Bloom::new(0.45, 1.0));
    for result in [fogged, blurred, bloomed] {
        if let Err(error) = result {
            eprintln!("bar-test: {error}");
        }
    }
}

/// The playfield's ambient light, `night` (0 to 1) of the way from the dusk's to the night's.
fn set_ambient(scene: &mut Scene, night: f64) {
    let n = night as f32;
    let mix = |a: f32, b: f32| a + (b - a) * n;
    let ambient = Color::linear(
        mix(AMBIENT.0, NIGHT_AMBIENT.0),
        mix(AMBIENT.1, NIGHT_AMBIENT.1),
        mix(AMBIENT.2, NIGHT_AMBIENT.2),
        1.0,
    );
    // The ferns' card takes night as it falls; at dusk it is as painted.
    let near = Color::linear(
        mix(1.0, NIGHT_NEAR.0),
        mix(1.0, NIGHT_NEAR.1),
        mix(1.0, NIGHT_NEAR.2),
        1.0,
    );
    let mut ranges = vec![LayerRamp {
        layers: -50..=99,
        near: ambient,
        far: ambient,
    }];
    if night > 0.0 {
        ranges.push(LayerRamp {
            layers: NEAR_LAYER - 30..=NEAR_LAYER + 30,
            near,
            far: near,
        });
    }
    if let Err(error) = scene.set_lighting(ranges) {
        eprintln!("bar-test: {error}");
    }
}

/// The night's wash over the cards: a deep night blue, `night` (0 to 1) of the way to
/// `NIGHT_WASH`, over the whole mid card and past it (in its units, at its scale).
fn night_visual(night: f64) -> Visual {
    Visual::Sprite(Sprite {
        texture: WHITE,
        source: Rect {
            x: 1.0,
            y: 1.0,
            width: 2.0,
            height: 2.0,
        },
        size: (WIDTH + 2.0 * MARGIN + 7000.0, VIEW.1 + 2400.0),
        anchor: (0.0, 0.0),
        tint: Color::srgb8(
            5,
            12,
            36,
            (night.clamp(0.0, 1.0) * NIGHT_WASH * 255.0).round() as u8,
        ),
    })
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
    let (index, part) = figure::RIG.part("lantern");
    let (w, h) = (f64::from(part.crop.2), f64::from(part.crop.3));
    let mut at = Transform::at(ICON_AT.0 + f64::from(i) * w * ICON_SCALE * 1.4, ICON_AT.1);
    at.scale = (ICON_SCALE, ICON_SCALE);
    scene.add(
        Pass::Screen,
        None,
        0,
        Visual::Sprite(Sprite {
            texture: TextureId(figure::TEXTURES + index as u32),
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

/// The backdrop's pictures in ink and watercolour (`DECISIONS.md`, 2026-11-15, "everything
/// repainted in ink and watercolour" and "more varied scenery"): each a single piece, the builder's
/// picks. With each: its texture, the picture, and its opaque box in it (x0, y0, x1, y1).
struct Piece {
    texture: TextureId,
    png: &'static [u8],
    bbox: (f64, f64, f64, f64),
}

macro_rules! piece {
    ($n:expr, $file:literal, $bbox:expr) => {
        Piece {
            texture: TextureId(TEXTURES + 20 + $n),
            png: art!($file),
            bbox: $bbox,
        }
    };
}

/// The sky, and the part of it painted (inside the paper's ragged border).
const SKY_PIECE: Piece = piece!(
    0,
    "masters/backdrop/bt-ink-sky-1.png",
    (100.0, 90.0, 1244.0, 660.0)
);
/// The far bands: their feet stand at the box's foot.
const FARS: [Piece; 2] = [
    piece!(
        1,
        "masters/backdrop/bt-ink-far-trees-1.png",
        (107.0, 322.0, 1237.0, 608.0)
    ),
    piece!(
        2,
        "masters/backdrop/bt-ink-far-trees-2.png",
        (32.0, 237.0, 1311.0, 563.0)
    ),
];
/// The trunks, each a different tree.
const TREES: [Piece; 9] = [
    piece!(
        3,
        "masters/backdrop/bt-ink-trunk-1.png",
        (18.0, 83.0, 737.0, 976.0)
    ),
    piece!(
        4,
        "masters/backdrop/bt-ink-trunk-2.png",
        (30.0, 24.0, 723.0, 996.0)
    ),
    piece!(
        5,
        "masters/backdrop/bt-ink-trunk-3.png",
        (24.0, 49.0, 754.0, 987.0)
    ),
    piece!(
        6,
        "masters/backdrop/bt-ink-trunk-4.png",
        (27.0, 32.0, 754.0, 1004.0)
    ),
    piece!(
        7,
        "masters/backdrop/bt-ink-trunk-5.png",
        (26.0, 57.0, 741.0, 974.0)
    ),
    piece!(
        8,
        "masters/backdrop/bt-ink-trunk-6.png",
        (22.0, 84.0, 733.0, 946.0)
    ),
    piece!(
        9,
        "masters/backdrop/bt-ink-trunk-7.png",
        (9.0, 45.0, 756.0, 985.0)
    ),
    piece!(
        10,
        "masters/backdrop/bt-ink-trunk-8.png",
        (0.0, 68.0, 768.0, 982.0)
    ),
    piece!(
        11,
        "masters/backdrop/bt-ink-trunk-9.png",
        (39.0, 28.0, 723.0, 998.0)
    ),
];
/// The near card's clumps, each a different bush.
const BUSHES: [Piece; 7] = [
    piece!(
        12,
        "masters/backdrop/bt-ink-bush-1.png",
        (164.0, 119.0, 844.0, 618.0)
    ),
    piece!(
        13,
        "masters/backdrop/bt-ink-bush-2.png",
        (79.0, 105.0, 955.0, 645.0)
    ),
    piece!(
        14,
        "masters/backdrop/bt-ink-bush-3.png",
        (128.0, 108.0, 873.0, 626.0)
    ),
    piece!(
        15,
        "masters/backdrop/bt-ink-bush-4.png",
        (128.0, 90.0, 910.0, 690.0)
    ),
    piece!(
        16,
        "masters/backdrop/bt-ink-bush-5.png",
        (118.0, 206.0, 883.0, 636.0)
    ),
    piece!(
        17,
        "masters/backdrop/bt-ink-bush-6.png",
        (177.0, 69.0, 849.0, 633.0)
    ),
    piece!(
        18,
        "masters/backdrop/bt-ink-bush-7.png",
        (93.0, 165.0, 912.0, 667.0)
    ),
];
/// The floor's strips, and where each one's solid sod starts (row): its grass tufts stand above.
const STRIPS: [(Piece, f64); 3] = [
    (
        piece!(
            19,
            "masters/backdrop/bt-ink-ground-1.png",
            (27.0, 321.0, 1303.0, 551.0)
        ),
        386.0,
    ),
    (
        piece!(
            20,
            "masters/backdrop/bt-ink-ground-2.png",
            (10.0, 270.0, 1334.0, 524.0)
        ),
        344.0,
    ),
    (
        piece!(
            21,
            "masters/backdrop/bt-ink-ground-3.png",
            (68.0, 313.0, 1280.0, 558.0)
        ),
        344.0,
    ),
];
/// The mound's picture, and its size.
const MOUND: TextureId = TextureId(TEXTURES + 42);
const MOUND_PNG: &[u8] = art!("masters/backdrop/bt-ink-mound-1.png");
const MOUND_SIZE: (f64, f64) = (1536.0, 640.0);
/// How far the far bands overlap at their ragged ends.
const OVERLAP: f64 = 70.0;
/// How far the floor's strips overlap: wide, so one meadow blends into the next (its grass, its
/// flowers, the depth of its soil) rather than meeting it at a line.
const STRIP_OVERLAP: f64 = 240.0;
/// The earth under the floor: its colour, from the strips' dark earth.
fn earth() -> Color {
    Color::srgb8(26, 34, 44, 255)
}

/// The pictures cut as paper (`DECISIONS.md`, 2026-11-15, "a pop-up book look"), each with its
/// shadow `PAPER_SHADOW` past its texture: all but the sky and the far bands, whose soft tops would
/// take a hard rim.
fn papered(id: TextureId) -> bool {
    id == MOUND
        || TREES.iter().chain(&BUSHES).any(|p| p.texture == id)
        || STRIPS.iter().any(|(p, _)| p.texture == id)
}

/// Every piece's texture and picture.
fn pieces() -> Vec<(TextureId, &'static [u8])> {
    std::iter::once(&SKY_PIECE)
        .chain(&FARS)
        .chain(&TREES)
        .chain(&BUSHES)
        .chain(STRIPS.iter().map(|(p, _)| p))
        .map(|p| (p.texture, p.png))
        .chain([(MOUND, MOUND_PNG)])
        .collect()
}

/// The camera's distance in front of the playfield plane: the cards behind and in front draw at
/// `DISTANCE / (DISTANCE + depth)` about the view's center and scroll by that.
pub const DISTANCE: f64 = 1500.0;
/// The cards' depths behind the playfield (the ferns' in front of it).
const FAR_DEPTH: f64 = 2500.0;
const DISTANT_DEPTH: f64 = 1500.0;
const MID_DEPTH: f64 = 800.0;
const NEAR_DEPTH: f64 = -350.0;

/// The scale a card at `depth` draws at.
fn card_scale(depth: f64) -> f64 {
    DISTANCE / (DISTANCE + depth)
}

/// The y in a card at scale `s` that shows at `screen_y` (the camera's y never moves).
fn card_y(screen_y: f64, s: f64) -> f64 {
    VIEW.1 * 0.5 + (screen_y - VIEW.1 * 0.5) / s
}

/// The x range a card at scale `s` shows as the camera crosses the level, with `margin` either
/// side (in card units).
fn card_span(s: f64, margin: f64) -> (f64, f64) {
    let half = VIEW.0 * 0.5;
    (half - half / s - margin, WIDTH - half + half / s + margin)
}

/// How far left of the level the camera may see: the book's edge, past the page.
const MARGIN: f64 = 260.0;
/// Where the book folds: the right edge the view reaches with the wanderer at the end wall (the
/// giant's tail sinks into the gutter's shadow).
const FOLD_X: f64 = 5575.0;
/// The page edge's width (its stack of pages), and the gutter's.
const PAGE_EDGE: f64 = 28.0;
const GUTTER_WIDTH: f64 = 360.0;
/// Over the cards and the playfield, under the ferns: the book's edge and its gutter.
const BOOK_LAYER: i32 = 95;
/// The grain's layer on the screen: over the HUD, under the fade.
const GRAIN_LAYER: i32 = 90;
/// The grain's picture's size (stretched over the view), and how strong it lies.
const GRAIN_SIZE: (u32, u32) = (1024, 576);
const GRAIN_ALPHA: f32 = 0.05;

/// A hash of `(x, y, seed)` to 0..1, for the paper's procedural pictures.
fn noise(x: u32, y: u32, seed: u32) -> f64 {
    let mut h = x
        .wrapping_mul(0x8da6_b343)
        .wrapping_add(y.wrapping_mul(0xd816_3841))
        .wrapping_add(seed.wrapping_mul(0xcb1a_b31f));
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    f64::from(h & 0xffff) / 65535.0
}

/// Smooth noise: `noise` at the corners of `cell`-pixel cells, eased between them.
fn smooth(x: u32, y: u32, cell: u32, seed: u32) -> f64 {
    let (cx, cy) = (x / cell, y / cell);
    let (fx, fy) = (
        ramp(f64::from(x % cell) / f64::from(cell)),
        ramp(f64::from(y % cell) / f64::from(cell)),
    );
    let at = |i: u32, j: u32| noise(cx + i, cy + j, seed);
    let top = at(0, 0) + (at(1, 0) - at(0, 0)) * fx;
    let bottom = at(0, 1) + (at(1, 1) - at(0, 1)) * fx;
    top + (bottom - top) * fy
}

/// The paper's grain: a fine tooth over a broad mottling, light and dark, mostly clear.
fn grain() -> Result<Image, String> {
    let (w, h) = GRAIN_SIZE;
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let tooth = smooth(x, y, 2, 1) - 0.5;
            let mottle = smooth(x, y, 24, 5) - 0.5;
            let v = tooth * 0.9 + mottle * 0.25;
            let (shade, a) = if v >= 0.0 {
                (250u8, (v * 255.0).min(255.0) as u8)
            } else {
                (60u8, (-v * 255.0).min(255.0) as u8)
            };
            rgba.extend([shade, shade.saturating_sub(12), shade.saturating_sub(30), a]);
        }
    }
    Image::new((w, h), rgba)
}

/// The stack of pages at the book's edge: cream, ruled with fine darker page lines, 8 wide.
fn pages() -> Result<Image, String> {
    let (w, h) = (PAGE_EDGE as u32, 8u32);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for _ in 0..h {
        for x in 0..w {
            let line = x % 4 == 3 || noise(x, 0, 11) > 0.85;
            let (r, g, b) = if line {
                (170, 155, 128)
            } else {
                (236, 226, 200)
            };
            rgba.extend([r, g, b, 255]);
        }
    }
    Image::new((w, h), rgba)
}

/// The gutter's shadow over the page as it curves down into the fold: clear, then deepening
/// slowly and more steeply toward the crease, eased at both ends as a curve's falling light is.
fn gutter() -> Result<Image, String> {
    let w = 128u32;
    let mut rgba = Vec::with_capacity((w * 4 * 4) as usize);
    for _ in 0..4 {
        for x in 0..w {
            let t = f64::from(x) / f64::from(w - 1);
            let shade = 0.96 * engine_core::math::pow(ramp(t), 1.4);
            rgba.extend([10, 12, 22, (shade * 255.0).round() as u8]);
        }
    }
    Image::new((w, 4), rgba)
}

/// How wide the facing page shows past the fold, and its paper's colour in the dusk (dimmer than
/// the painted page's cream, unpainted).
const FACING_WIDTH: f64 = 900.0;
fn facing_paper() -> [f64; 3] {
    [118.0, 110.0, 92.0]
}

/// The facing page past the fold: rising out of the crease's dark, its paper catching the light as
/// it curves up, then lying flat and plain (the next spread, unpainted).
fn facing() -> Result<Image, String> {
    let w = 128u32;
    let dark = [10.0, 12.0, 22.0];
    let paper = facing_paper();
    let mut rgba = Vec::with_capacity((w * 4 * 4) as usize);
    for _ in 0..4 {
        for x in 0..w {
            let t = f64::from(x) / f64::from(w - 1);
            // Out of the crease over the first eighth, a soft highlight where it turns, then flat.
            let rise = ramp(t / 0.12);
            let turn = 0.12 * (1.0 - ((t - 0.16) / 0.1).abs()).max(0.0);
            for c in 0..3 {
                let v = dark[c] + (paper[c] - dark[c]) * rise + 255.0 * turn * rise;
                rgba.push(v.round().clamp(0.0, 255.0) as u8);
            }
            rgba.push(255);
        }
    }
    Image::new((w, 4), rgba)
}

/// The book's edge at the level's start: past the page, the dark of the table; at the page's
/// edge, its stack of pages. Its gutter at the level's end. And the paper's grain over the view.
fn book(scene: &mut Scene) {
    let tall = VIEW.1 + 200.0;
    let table = Visual::Sprite(Sprite {
        texture: WHITE,
        source: Rect {
            x: 1.0,
            y: 1.0,
            width: 2.0,
            height: 2.0,
        },
        size: (MARGIN + 400.0, tall),
        anchor: (1.0, 0.0),
        tint: Color::srgb8(8, 10, 18, 255),
    });
    let edge = scene.add(
        Pass::World,
        None,
        BOOK_LAYER,
        table,
        Transform::at(-PAGE_EDGE, -100.0),
    );
    scene.set_lit(edge, 0.0);
    let pages = scene.add(
        Pass::World,
        None,
        BOOK_LAYER,
        Visual::Sprite(Sprite {
            texture: PAGES,
            source: Rect {
                x: 0.0,
                y: 0.0,
                width: PAGE_EDGE,
                height: 8.0,
            },
            size: (PAGE_EDGE, tall),
            anchor: (1.0, 0.0),
            tint: Color::WHITE,
        }),
        Transform::at(0.0, -100.0),
    );
    scene.set_lit(pages, 0.0);
    let fold = scene.add(
        Pass::World,
        None,
        BOOK_LAYER,
        Visual::Sprite(Sprite {
            texture: GUTTER,
            source: Rect {
                x: 0.0,
                y: 1.0,
                width: 64.0,
                height: 2.0,
            },
            size: (GUTTER_WIDTH, tall),
            anchor: (1.0, 0.0),
            tint: Color::WHITE,
        }),
        Transform::at(FOLD_X, -100.0),
    );
    scene.set_lit(fold, 0.0);
    // Past the fold, the facing page rising out of the crease: plain paper, nothing painted on it.
    let spine = scene.add(
        Pass::World,
        None,
        BOOK_LAYER,
        Visual::Sprite(Sprite {
            texture: FACING,
            source: Rect {
                x: 0.0,
                y: 1.0,
                width: 128.0,
                height: 2.0,
            },
            size: (FACING_WIDTH, tall),
            anchor: (0.0, 0.0),
            tint: Color::WHITE,
        }),
        Transform::at(FOLD_X, -100.0),
    );
    scene.set_lit(spine, 0.0);
    scene.add(
        Pass::Screen,
        None,
        GRAIN_LAYER,
        Visual::Sprite(Sprite {
            texture: GRAIN,
            source: Rect {
                x: 0.0,
                y: 0.0,
                width: f64::from(GRAIN_SIZE.0),
                height: f64::from(GRAIN_SIZE.1),
            },
            size: VIEW,
            anchor: (0.0, 0.0),
            tint: Color::linear(1.0, 1.0, 1.0, GRAIN_ALPHA),
        }),
        Transform::IDENTITY,
    );
}

/// Where on the ferns' card the first clump may stand (its hinge): its left edge then meets the
/// book's edge as the camera starts.
const FERN_START: f64 = 700.0;

/// How far up (0 flat, 1 standing) a piece hinged at screen x `x`, `half` screen pixels wide each
/// way, stands: up as it comes `FOLD_BAND` in from either side of the screen (its own half width
/// counted), down again as it leaves.
fn standing_at(x: f64, half: f64) -> f64 {
    let shown = ((x + half) / (half + FOLD_BAND)).min((VIEW.0 + half - x) / (half + FOLD_BAND));
    ramp(shown).max(FOLD_FLAT)
}

/// [`standing_at`] for something on the playfield at world x `x` with the view centred on `cx`.
fn standing(x: f64, half: f64, cx: f64) -> f64 {
    standing_at(VIEW.0 * 0.5 + (x - cx), half)
}

/// The beetle's and the giant's half widths on screen, for their folding.
const BEETLE_HALF: f64 = 80.0;
const GIANT_HALF: f64 = 330.0;

/// How far in from a screen edge a piece of scenery takes to fold up (screen pixels), and how
/// flat it lies before (a sliver, so it never vanishes outright).
const FOLD_BAND: f64 = 300.0;
const FOLD_FLAT: f64 = 0.02;

/// The trunks' size on screen against their pictures': the mid card's, and the distant card's.
const TREE_SIZE: f64 = 0.62;
const DISTANT_TREE_SIZE: f64 = 0.4;
/// Where the distant trunks' feet show on screen: behind the floor, so they rise out of the
/// mist beyond it.
const DISTANT_FEET: f64 = 960.0;

/// Where the trunks' feet show on screen: below the floor's grass line (900) by their root flares'
/// height, so the floor covers their roots and mushrooms and the trunks rise out of the ground.
const TRUNK_FEET: f64 = 1040.0;

/// A piece of scenery standing on a card: its node, its hinge (its base, in its card's units), its
/// sprite's scale, its card's scale, and its half width (card units); whether it folds up into view.
pub struct Card {
    pub node: NodeId,
    pub shadow: Option<NodeId>,
    pub hinge: (f64, f64),
    pub scale: f64,
    pub card: f64,
    pub half: f64,
    pub mirror: bool,
    pub folds: bool,
}

/// The layer groups, back to front: the sky flat and still; then the cards (`DECISIONS.md`,
/// 2026-11-15, "a pop-up book look"): the far trees 2500 behind the playfield and the mid trunks
/// 800, the playfield, the ferns 350 in front. Depth blur and fog fall on them by their depth.
pub fn groups() -> Vec<LayerGroup> {
    let card = |layers: std::ops::RangeInclusive<i32>, depth: f64| LayerGroup {
        depth: Some(depth),
        ..LayerGroup::new(layers)
    };
    let mut sky = LayerGroup::new(SKY_LAYER - 50..=SKY_LAYER + 50);
    sky.parallax = (0.0, 1.0);
    vec![
        sky,
        card(FAR_LAYER - 30..=FAR_LAYER + 30, FAR_DEPTH),
        // Distant and soft, so drawn at half resolution.
        LayerGroup {
            scale: 0.5,
            ..card(DISTANT_LAYER - 15..=DISTANT_LAYER + 15, DISTANT_DEPTH)
        },
        card(MID_LAYER - 30..=MID_LAYER + 30, MID_DEPTH),
        card(-50..=99, 0.0),
        card(NEAR_LAYER - 30..=NEAR_LAYER + 30, NEAR_DEPTH),
    ]
}

/// A sprite of `source` (x, y, width, height) in `texture`, drawn at its own size from `anchor`,
/// tinted by `tint`.
fn sprite_tinted(
    texture: TextureId,
    source: (f64, f64, f64, f64),
    anchor: (f64, f64),
    tint: Color,
) -> Visual {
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
        tint,
    })
}

/// A sprite of `source` in `texture`, untinted.
fn sprite(texture: TextureId, source: (f64, f64, f64, f64), anchor: (f64, f64)) -> Visual {
    sprite_tinted(texture, source, anchor, Color::WHITE)
}

/// A transform at `at`, scaled by `scale` and mirrored in x when `mirror`.
fn placed(at: (f64, f64), scale: f64, mirror: bool) -> Transform {
    let mut t = Transform::at(at.0, at.1);
    t.scale = (if mirror { -scale } else { scale }, scale);
    t
}

/// How far past a paper piece's texture its shadow's is.
const PAPER_SHADOW: u32 = 100;
/// The backdrop's paper rim, in its pictures' pixels (they show at about their own size).
const BACKDROP_RIM: u32 = 3;
/// Each rig's paper rim, in its master's pixels: about 2 on screen at its scale.
const RIMS: [u32; 3] = [14, 12, 5];
/// A shadow's tint, and how far down and right it falls on screen: the scenery's and the
/// characters'.
const SHADOW: (f32, f32) = (0.02, 0.65);
const CARD_SHADOW: (f64, f64) = (26.0, 18.0);
const FIGURE_SHADOW: (f64, f64) = (12.0, 8.0);

/// The characters' rims: a muted cream, unlit, that sits in the dusk.
fn rim_tint() -> Color {
    Color::linear(0.5, 0.46, 0.38, 1.0)
}

fn shadow_tint() -> Color {
    Color::linear(0.0, 0.0, SHADOW.0, SHADOW.1)
}

/// The scale of the card `layer` is on.
fn scale_of(layer: i32) -> f64 {
    if (FAR_LAYER - 30..=FAR_LAYER + 30).contains(&layer) {
        card_scale(FAR_DEPTH)
    } else if (DISTANT_LAYER - 15..=DISTANT_LAYER + 15).contains(&layer) {
        card_scale(DISTANT_DEPTH)
    } else if (MID_LAYER - 30..=MID_LAYER + 30).contains(&layer) {
        card_scale(MID_DEPTH)
    } else if (NEAR_LAYER - 30..=NEAR_LAYER + 30).contains(&layer) {
        card_scale(NEAR_DEPTH)
    } else {
        1.0
    }
}

/// Adds `visual` at `at` on `layer`; a paper picture's shadow goes first, a layer behind it,
/// fallen `CARD_SHADOW` down and right on screen.
fn add_card(
    scene: &mut Scene,
    layer: i32,
    visual: Visual,
    at: Transform,
) -> (NodeId, Option<NodeId>) {
    let shadow = match &visual {
        Visual::Sprite(sprite) if papered(sprite.texture) => {
            let s = scale_of(layer);
            let mut shade = *sprite;
            shade.texture = TextureId(sprite.texture.0 + PAPER_SHADOW);
            shade.source = Rect {
                x: sprite.source.x * 0.5,
                y: sprite.source.y * 0.5,
                width: sprite.source.width * 0.5,
                height: sprite.source.height * 0.5,
            };
            shade.tint = shadow_tint();
            let mut fallen = at;
            fallen.translation.0 += CARD_SHADOW.0 / s;
            fallen.translation.1 += CARD_SHADOW.1 / s;
            Some(scene.add(Pass::World, None, layer - 1, Visual::Sprite(shade), fallen))
        }
        _ => None,
    };
    (scene.add(Pass::World, None, layer, visual, at), shadow)
}

/// The scene's cards, back to front (`DECISIONS.md`, 2026-11-15: the builder's picks of the
/// owner's kept takes, and "a pop-up book look"): sky-2, flat and still, filling the view; the far
/// card, far-trees-2 tiled with mirrored joins on a strip of ground-2 tinted deep blue; the mid
/// card, the six trunks of both mid-tree pictures standing along a strip of ground-4 tinted pale;
/// the playfield, its floor of ground-2 and its ledge cut from ground-4; and the ferns' card in
/// front, clumps of near-foliage 3 and 1 rising from the frame's bottom. Each piece of scenery on
/// the far, mid and near cards is returned to fold up into view.
fn backdrop(scene: &mut Scene) -> Vec<Card> {
    let mut cards = Vec::new();
    let source = |p: &Piece| (p.bbox.0, p.bbox.1, p.bbox.2 - p.bbox.0, p.bbox.3 - p.bbox.1);
    // The sky's painted middle, scaled to cover the view, still; its amber low, behind the far
    // bands' feet.
    let (sx, sy, sw, sh) = source(&SKY_PIECE);
    let mut sky = Transform::at(0.0, VIEW.1 * 0.5);
    let cover = (VIEW.0 / sw).max(VIEW.1 / sh) * 1.05;
    sky.scale = (cover, cover);
    add_card(
        scene,
        SKY_LAYER,
        sprite(SKY_PIECE.texture, (sx, sy, sw, sh), (0.5, 0.5)),
        sky,
    );

    // The far card: the two bands in turn, overlapping, their feet at y 905.
    let s = card_scale(FAR_DEPTH);
    let scale = 1.0 / s;
    let widest = FARS.iter().map(|p| source(p).2).fold(0.0, f64::max);
    let (from, to) = card_span(s, widest * scale);
    let mut x = from;
    let mut i = 0;
    while x < to {
        let p = &FARS[i % FARS.len()];
        let (_, _, w, _) = source(p);
        let hinge = (x + w * scale * 0.5, card_y(905.0, s));
        let (node, shadow) = add_card(
            scene,
            FAR_LAYER,
            sprite(p.texture, source(p), (0.5, 1.0)),
            placed(hinge, scale, i % 3 == 2),
        );
        cards.push(Card {
            node,
            shadow,
            hinge,
            scale,
            card: s,
            half: w * scale * 0.5,
            mirror: i % 3 == 2,
            // A continuous band: folding one would open a gap at its neighbour.
            folds: false,
        });
        x += (w - OVERLAP) * scale;
        i += 1;
    }

    // The distant card: the trunks again, smaller and the other way round, a row of forest half
    // lost in the mist between the far bands and the mid card.
    let s = card_scale(DISTANT_DEPTH);
    let scale = DISTANT_TREE_SIZE / s;
    let (from, to) = card_span(s, 0.0);
    let count = TREES.len();
    for (k, p) in TREES.iter().rev().enumerate() {
        let (_, _, w, _) = source(p);
        let hinge = (
            from + (to - from) * (k as f64 + 0.15) / count as f64,
            card_y(DISTANT_FEET, s),
        );
        let (node, shadow) = add_card(
            scene,
            DISTANT_LAYER,
            sprite(p.texture, source(p), (0.5, 1.0)),
            placed(hinge, scale, k % 2 == 0),
        );
        cards.push(Card {
            node,
            shadow,
            hinge,
            scale,
            card: s,
            half: w * scale * 0.5,
            mirror: k % 2 == 0,
            folds: true,
        });
    }

    // The mid card: every trunk once, rising from behind the floor, at `TREE_SIZE` of its picture
    // so the crowns leave the sky open.
    let s = card_scale(MID_DEPTH);
    let scale = TREE_SIZE / s;
    let (from, to) = card_span(s, 0.0);
    let count = TREES.len();
    for (k, p) in TREES.iter().enumerate() {
        let (_, _, w, _) = source(p);
        let hinge = (
            from + (to - from) * (k as f64 + 0.5) / count as f64,
            card_y(TRUNK_FEET, s),
        );
        let (node, shadow) = add_card(
            scene,
            MID_LAYER,
            sprite(p.texture, source(p), (0.5, 1.0)),
            placed(hinge, scale, k % 2 == 1),
        );
        cards.push(Card {
            node,
            shadow,
            hinge,
            scale,
            card: s,
            half: w * scale * 0.5,
            mirror: k % 2 == 1,
            folds: true,
        });
    }

    // The playfield: dark earth under the floor, then the strips in turn, overlapping, each grass
    // line at the floor.
    scene.add(
        Pass::World,
        None,
        GROUND_LAYER - 1,
        Visual::Sprite(Sprite {
            texture: WHITE,
            source: Rect {
                x: 1.0,
                y: 1.0,
                width: 2.0,
                height: 2.0,
            },
            size: (WIDTH + 2.0 * MARGIN, 400.0),
            anchor: (0.0, 0.0),
            tint: earth(),
        }),
        Transform::at(-MARGIN, FLOOR + 40.0),
    );
    let mut x = -STRIP_OVERLAP;
    let mut i = 0;
    while x < WIDTH + STRIP_OVERLAP {
        let (p, grass) = &STRIPS[i % STRIPS.len()];
        let (sx, sy, w, h) = source(p);
        add_card(
            scene,
            GROUND_LAYER,
            sprite(p.texture, (sx, sy, w, h), (0.0, (grass - sy) / h)),
            placed((x, FLOOR), 1.0, false),
        );
        x += w - STRIP_OVERLAP;
        i += 1;
    }
    // The mound, just behind the floor, its base below the floor's grass line.
    let (mw, mh) = MOUND_SIZE;
    add_card(
        scene,
        MOUND_LAYER,
        sprite(MOUND, (0.0, 0.0, mw, mh), (0.0, 0.0)),
        Transform::at(MOUND_X, FLOOR + MOUND_SINK - MOUND_BASE),
    );

    // The near card: every clump once, rising from below the frame, its top just over the floor.
    let s = card_scale(NEAR_DEPTH);
    let scale = 1.0 / s;
    let (from, to) = card_span(s, 0.0);
    // Kept inside the page: a clump left of this would hang past the book's edge when the
    // camera is at the start.
    let from = from.max(FERN_START);
    let clumps = BUSHES.len();
    for (k, p) in BUSHES.iter().enumerate() {
        let (_, _, w, h) = source(p);
        // Its top shows a little above the floor, at y 860 to 900 in turn.
        let top = 860.0 + 20.0 * (k % 3) as f64;
        let hinge = (
            from + (to - from) * (k as f64 + 0.3) / clumps as f64,
            card_y(top + h, s),
        );
        let (node, shadow) = add_card(
            scene,
            NEAR_LAYER,
            sprite(p.texture, source(p), (0.5, 1.0)),
            placed(hinge, scale, k % 3 == 1),
        );
        cards.push(Card {
            node,
            shadow,
            hinge,
            scale,
            card: s,
            half: w * scale * 0.5,
            mirror: k % 3 == 1,
            folds: true,
        });
    }
    cards
}

/// Loads every picture the vignette draws, and its layer groups: the wanderer's parts and the
/// backdrop.
pub fn load(gpu: &Gpu, renderer: &mut Renderer) -> Result<(), String> {
    let rigs: [&Rig; 3] = [&figure::RIG, &thorn_beetle::RIG, &forest_giant::RIG];
    let mut atlas = AtlasBuilder::default();
    for (rig, rim) in rigs.into_iter().zip(RIMS) {
        rig.add_paper_to(&mut atlas, rim)?;
    }
    for (id, png) in pieces() {
        let image = Image::decode_png(png)?;
        let image = if papered(id) {
            cutout::paper(&image, BACKDROP_RIM)?
        } else {
            image
        };
        // The far bands and the floor's strips run into their neighbours: their ends fade over
        // the overlap, after the paper is cut, so neighbours cross-fade (paper and all) and no
        // straight cut shows.
        let ends = FARS
            .iter()
            .map(|p| (p, OVERLAP))
            .chain(STRIPS.iter().map(|(p, _)| (p, STRIP_OVERLAP)))
            .find(|(p, _)| p.texture == id)
            .map(|(p, overlap)| (p.bbox, overlap));
        let image = match ends {
            Some(((x0, _, x1, _), overlap)) => fade(&image, |x, _| {
                ramp((x - x0) / overlap) * ramp((x1 - x) / overlap)
            })?,
            None => image,
        };
        if papered(id) {
            atlas.add(TextureId(id.0 + PAPER_SHADOW), cutout::shadow(&image)?);
        }
        atlas.add(id, image);
    }
    atlas.add(WHITE, Image::new((4, 4), vec![255; 64])?);
    atlas.add(GRAIN, grain()?);
    atlas.add(PAGES, pages()?);
    atlas.add(GUTTER, gutter()?);
    atlas.add(FACING, facing()?);
    renderer.load_atlas(gpu, &atlas)?;
    renderer.set_groups(groups())?;
    Ok(())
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

/// 0 below 0, 1 above 1, eased between.
fn ramp(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The night sky's colour, #040b17, behind everything.
pub fn sky() -> Color {
    Color::srgb8(4, 11, 23, 255)
}

/// The frame's GPU budget for dynamic resolution, in milliseconds (a 60 Hz frame with room).
const FRAME_BUDGET_MS: f64 = 15.0;

/// The vignette run by the engine's host.
#[derive(Default)]
pub struct VignetteGame {
    pub vignette: Vignette,
    /// The sound, once the mixer is running (`crate::sound`).
    audio: Option<Audio>,
    /// Steps run, the seed of each step's sounds.
    steps: u64,
    /// With `BAR_TEST_FPS` set, frames drawn since the last report and when it was.
    fps: Option<(u32, std::time::Instant)>,
    /// With `BAR_TEST_FPS` set, the GPU's timings since the last report.
    gpu_times: Vec<engine_render::renderer::GpuTimings>,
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
            // For the frame rate (the owner's ask, 2026-11-16: at least 30 frames a second; it
            // ran 7 to 8 maximized on a 4K screen): no MSAA, which the cut-out art doesn't need
            // (its edges are its pictures' alpha, not geometry; a frame looks the same without)
            // and which at 4K filled five layer groups' targets of about 265 MB each; and dynamic
            // resolution aiming at 60 frames a second, for when the GPU is shared.
            graphics: GraphicsConfig {
                samples: Some(1),
                dynamic_budget_ms: Some(FRAME_BUDGET_MS),
                ..GraphicsConfig::default()
            },
        }
    }

    fn bind(&self, map: &mut ActionMap<Action>) {
        bind(map);
    }

    fn step(&mut self, input: &InputFrame<Action>) {
        self.vignette.step(input);
        self.steps += 1;
        if let Some(audio) = &mut self.audio {
            let v = &self.vignette;
            audio.step(&v.heard, self.steps, v.camera.position().0, v.danger());
        }
    }

    fn audio(&self) -> Option<AudioSetup> {
        Some(AudioSetup::new(sound::config()))
    }

    /// The score and the bed are cut at the device's rate (48 kHz if the host didn't say).
    fn audio_started(&mut self, sender: Sender, info: AudioInfo) {
        match Audio::new(sender, info.sample_rate.unwrap_or(48_000)) {
            Ok(audio) => self.audio = Some(audio),
            Err(e) => eprintln!("bar-test: no sound ({e})"),
        }
    }

    fn audio_report(&mut self, report: &Report) {
        if let Some(audio) = &mut self.audio
            && let Some([a, b]) = audio.players()
        {
            audio.set_clock(Clock {
                now: report.frame,
                taken: [report.taken(a), report.taken(b)],
            });
        }
    }

    /// With `BAR_TEST_FPS` set in the environment, prints the frames drawn a second every five
    /// seconds (for measuring the frame rate; the host has no readout without a font).
    fn draw(&mut self, _alpha: f64, _viewport: &Viewport) {
        if self.fps.is_none() && std::env::var_os("BAR_TEST_FPS").is_some() {
            self.fps = Some((0, std::time::Instant::now()));
        }
        if let Some((frames, since)) = &mut self.fps {
            *frames += 1;
            let seconds = since.elapsed().as_secs_f64();
            if seconds >= 5.0 {
                eprintln!(
                    "bar-test: {:.1} frames a second",
                    f64::from(*frames) / seconds
                );
                let times = std::mem::take(&mut self.gpu_times);
                if let Some(first) = times.first() {
                    let n = times.len() as f64;
                    let mean = |f: &dyn Fn(&engine_render::renderer::GpuTimings) -> f64| {
                        times.iter().map(f).sum::<f64>() / n
                    };
                    let mut line = format!("  GPU {:.2} ms:", mean(&|g| g.frame_ms));
                    for (label, _) in &first.passes {
                        let ms = mean(&|g| {
                            g.passes
                                .iter()
                                .filter(|(l, _)| l == label)
                                .map(|(_, v)| v)
                                .sum::<f64>()
                        });
                        line += &format!(" {label} {ms:.2}");
                    }
                    eprintln!("{line}");
                }
                *frames = 0;
                *since = std::time::Instant::now();
            }
        }
    }

    fn scene(&self) -> Option<&Scene> {
        Some(&self.vignette.scene)
    }

    fn clear_color(&self) -> Color {
        sky()
    }

    /// The vignette has no pause yet; losing focus changes nothing.
    fn focus_changed(&mut self, _focused: bool) {}

    /// With `BAR_TEST_FPS` set, collects the GPU's timings for [`Game::draw`]'s report; the
    /// host draws the frame.
    fn render(&mut self, graphics: &mut Graphics, _target: &engine_render::gpu::Target) -> bool {
        if self.fps.is_some() {
            self.gpu_times.extend(graphics.renderer.take_gpu_timings());
        }
        false
    }

    fn load(&mut self, graphics: &mut Graphics) {
        if std::env::var_os("BAR_TEST_FPS").is_some() {
            graphics.renderer.set_gpu_timing(true);
        }
        if let Err(error) = load(graphics.gpu, graphics.renderer) {
            eprintln!("bar-test: could not load the vignette's pictures: {error}");
        }
    }
}
