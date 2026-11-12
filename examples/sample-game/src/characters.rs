//! 3c-A's gate (`ROADMAP.md`, 3c-A; `DECISIONS.md`, "3c-A gate"): a rigged and a flipbook
//! character in the sample game, with replay goldens (checklist trait 19: a blend golden and a
//! replay golden of a procedural rig).
//!
//! The characters have their own scene beside the game's play scene, so the game's goldens
//! (including the WebGPU ones recorded on the pinned Intel GPU) stay as they are (my reading of
//! "in the sample game").
//!
//! - **The villager** is a cut-out rig: 9 bones, 9 slots drawn back to front across the bone
//!   tree, its back limbs darkened by their slots' colour. A 1 s walk loops, then a 0.5 s
//!   crossfade at step 90 eases into a 2 s idle (bone and slot clips on one player). The head
//!   slot swaps to a blinking head on keys. Each step its boots are planted (the hips shifted so
//!   the lower boot stands on the ground, through any blend), then, from step 150, two-bone IK
//!   draws the musket hand along a small circle, its mix rising over 30 steps.
//! - **The turkey** is a flipbook: six code-drawn frames of a peck, looping.
//!
//! All art is made in code, like the rest of the sample game. Everything the simulation keeps
//! (step, position, players, poses) is in its state hash; the scene is not.

use crate::draw::CLEAR;
use engine_core::animation::{Clip, ClipFrame, ClipId, Mode, Player, Switch, Transition};
use engine_core::bone_clip::{BoneClip, BoneTrack, animate};
use engine_core::ease::Ease;
use engine_core::ik::{Bend, Constraint, TwoBone, solve};
use engine_core::skeleton::{Bone, Pose, Skeleton};
use engine_core::slots::{Slot, SlotClip, SlotPose, SlotTrack, animate_slots, setup_slots};
use engine_core::state_hash::{StateHash, StateHasher};
use engine_core::timeline::{Key, Track};
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::flipbook::{FrameImage, show};
use engine_render::gpu::Gpu;
use engine_render::image::Image;
use engine_render::renderer::Renderer;
use engine_render::rig::{
    RigNodes, RigSlots, Skin, SkinEntry, add_rig, add_slots, sync, sync_slots,
};
use engine_render::scene::{MeshId, NodeId, Pass, Scene, TextureId, View, Visual};
use engine_render::shapes::{Paint, Part, Path, Shape, Stroke};
use engine_render::transform::Transform;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// The characters' view: 320×180, as the game's.
pub const VIEW: (f64, f64) = (320.0, 180.0);
/// The background, the game's sky.
pub const SKY: Color = CLEAR;
const DT: f64 = 1.0 / 60.0;
/// The villager's hips, and the ground line under its boots.
const HIPS_Y: f64 = 126.0;
const GROUND_Y: f64 = 160.0;
/// The villager's walking speed, units a second, and where it starts.
const WALK_SPEED: f64 = 40.0;
const START_X: f64 = 60.0;
/// The step the walk eases into idle, its length in seconds, and the IK's start and ramp.
pub const IDLE_AT: u64 = 90;
const BLEND: f64 = 0.5;
pub const IK_AT: u64 = 150;
const IK_RAMP: u64 = 30;
/// The boots' radius, round the legs' ends.
pub const BOOT_RADIUS: f64 = 3.6;
/// The ground's top.
pub const GROUND_TOP: f64 = GROUND_Y;
/// The turkey's place (its feet).
pub const TURKEY_AT: (f64, f64) = (250.0, GROUND_Y);

const WALK: ClipId = ClipId(0);
const IDLE: ClipId = ClipId(1);

// Bones.
const HIPS: usize = 0;
const TORSO: usize = 1;
const HEAD: usize = 2;
const BACK_UPPER: usize = 3;
const BACK_FORE: usize = 4;
const FRONT_UPPER: usize = 5;
const FRONT_FORE: usize = 6;
const BACK_THIGH: usize = 7;
const FRONT_THIGH: usize = 8;
/// The head's slot.
pub const HEAD_SLOT: usize = 5;

// Meshes and the turkey's frames.
const COAT: MeshId = MeshId(10);
const HEAD_OPEN: MeshId = MeshId(11);
const HEAD_BLINK: MeshId = MeshId(12);
const UPPER_ARM: MeshId = MeshId(13);
const FOREARM: MeshId = MeshId(14);
const LEG: MeshId = MeshId(15);
const MUSKET: MeshId = MeshId(16);
const GROUND: MeshId = MeshId(17);
/// The far forearm without its hand, and the far hand on its own (with its cuff).
const FOREARM_BARE: MeshId = MeshId(18);
const HAND: MeshId = MeshId(19);
/// The forearm's length, where the hand sits.
const FOREARM_LENGTH: f64 = 13.0;
const TURKEY_FRAMES: u32 = 100;
/// The turkey's frames: drawn at 1.5 times its 48 by 40 design, so it stands about half the
/// villager's height.
const TURKEY_SIZE: (u32, u32) = (72, 60);
const TURKEY_SCALE: f32 = 1.5;
/// Each frame's peck: the head's offset in texels, and how long it shows.
const PECK: [((f32, f32), f64); 6] = [
    ((0.0, 0.0), 0.4),
    ((2.0, 4.0), 0.1),
    ((5.0, 11.0), 0.1),
    ((7.0, 19.0), 0.15),
    ((5.0, 11.0), 0.1),
    ((2.0, 4.0), 0.1),
];

fn srgb(r: u8, g: u8, b: u8) -> Color {
    Color::srgb8(r, g, b, 255)
}

/// The villager's skeleton: hips at the root; the torso up from them, the head on it, two arms
/// hanging from its shoulders; two legs down from the hips. Each bone's x axis runs along it.
pub fn skeleton() -> Skeleton {
    let at = |x, y, rotation| Transform {
        rotation,
        ..Transform::at(x, y)
    };
    Skeleton::new(vec![
        Bone::new("hips", None, Transform::IDENTITY, 0.0),
        Bone::new("torso", Some(HIPS), at(0.0, 0.0, -FRAC_PI_2), 30.0),
        Bone::new("head", Some(TORSO), at(30.0, 0.0, 0.0), 18.0),
        Bone::new("back upper arm", Some(TORSO), at(26.0, 1.0, PI - 0.5), 14.0),
        Bone::new("back forearm", Some(BACK_UPPER), at(14.0, 0.0, -0.9), 13.0),
        Bone::new("front upper arm", Some(TORSO), at(26.0, 2.0, PI), 14.0),
        Bone::new(
            "front forearm",
            Some(FRONT_UPPER),
            at(14.0, 0.0, -0.4),
            13.0,
        ),
        Bone::new("back thigh", Some(HIPS), at(-2.0, 0.0, FRAC_PI_2), 30.0),
        Bone::new("front thigh", Some(HIPS), at(2.0, 0.0, FRAC_PI_2), 30.0),
    ])
    .expect("the villager's skeleton")
}

/// The villager's slots, back to front: the back limbs (darkened), the coat, the front leg, the
/// head, the musket, the back hand (darkened) and the front arm.
pub fn slots() -> Vec<Slot> {
    let back = |name, bone, attachment| Slot {
        color: [0.7, 0.7, 0.72, 1.0],
        ..Slot::new(name, bone, Some(attachment))
    };
    vec![
        back("back leg", BACK_THIGH, "leg"),
        back("back arm", BACK_UPPER, "upper arm"),
        back("back forearm", BACK_FORE, "forearm"),
        Slot::new("torso", TORSO, Some("coat")),
        Slot::new("front leg", FRONT_THIGH, Some("leg")),
        Slot::new("head", HEAD, Some("head")),
        Slot::new("musket", FRONT_FORE, Some("musket")),
        // The far hand wraps the stock, so it draws over the musket (its forearm stays behind the
        // coat) and under the near arm: the owner wanted it visible in every shot.
        back("back hand", BACK_FORE, "hand"),
        Slot::new("front arm", FRONT_UPPER, Some("upper arm")),
        Slot::new("front forearm", FRONT_FORE, Some("forearm")),
    ]
}

fn mesh(id: MeshId) -> Visual {
    Visual::Mesh {
        mesh: id,
        tint: Color::WHITE,
    }
}

/// The villager's one skin.
pub fn skin() -> Skin {
    let entry = |slot, name: &str, id, local| SkinEntry {
        slot,
        name: name.into(),
        visual: mesh(id),
        local,
    };
    let at = Transform::IDENTITY;
    let musket = musket_place();
    Skin {
        name: "villager".into(),
        entries: vec![
            entry(0, "leg", LEG, at),
            entry(1, "upper arm", UPPER_ARM, at),
            entry(2, "forearm", FOREARM_BARE, at),
            entry(3, "coat", COAT, at),
            entry(4, "leg", LEG, at),
            entry(HEAD_SLOT, "head", HEAD_OPEN, at),
            entry(HEAD_SLOT, "head blink", HEAD_BLINK, at),
            entry(6, "musket", MUSKET, musket),
            entry(7, "hand", HAND, Transform::at(FOREARM_LENGTH, 0.0)),
            entry(8, "upper arm", UPPER_ARM, at),
            entry(9, "forearm", FOREARM, at),
        ],
    }
}

/// Where the musket sits in the front forearm's space: through the hand, angled forward.
pub fn musket_place() -> Transform {
    Transform {
        rotation: -1.0,
        ..Transform::at(12.0, 0.0)
    }
}

/// The point (in the musket's own space) the back hand holds: on the stock, 8 behind the near hand;
/// the hand is drawn over the wood it wraps.
pub const GRIP: (f64, f64) = (-8.0, 0.0);

fn key<T>(time: f64, value: T) -> Key<T> {
    Key {
        time,
        value,
        ease: Ease::InOutSine,
    }
}

fn track<T>(keys: &[(f64, T)]) -> Option<Track<T>>
where
    T: Clone + engine_core::timeline::Lerp,
{
    Some(Track::new(
        keys.iter().map(|(t, v)| key(*t, v.clone())).collect(),
    ))
}

fn rotate(bone: usize, keys: &[(f64, f64)]) -> BoneTrack {
    BoneTrack {
        bone,
        rotation: track(keys),
        translation: None,
        scale: None,
    }
}

/// The walk (1 s) and idle (2 s) bone clips. Rotations are the bones' local ones, setup
/// included: legs swing ±0.45 about straight down, arms ±0.35 against them. The hips drop 3 at a
/// stride's extremes, where the swung legs reach 30 · (1 − cos 0.45) ≈ 3 less far down, and are
/// level as the legs pass under them, so the boots stay on the ground (the demo checklist's
/// grounding; eased alike, the two agree to a small fraction of a texel).
pub fn bone_clips() -> [BoneClip; 2] {
    let down = FRAC_PI_2;
    let swing = |bone, from: f64, amount: f64| {
        rotate(
            bone,
            &[
                (0.0, from + amount),
                (0.5, from - amount),
                (1.0, from + amount),
            ],
        )
    };
    let walk = BoneClip {
        tracks: vec![
            BoneTrack {
                bone: HIPS,
                rotation: None,
                translation: track(&[
                    (0.0, (0.0, 3.0)),
                    (0.25, (0.0, 0.0)),
                    (0.5, (0.0, 3.0)),
                    (0.75, (0.0, 0.0)),
                    (1.0, (0.0, 3.0)),
                ]),
                scale: None,
            },
            rotate(TORSO, &[(0.0, -down + 0.06), (1.0, -down + 0.06)]),
            swing(BACK_THIGH, down, 0.45),
            swing(FRONT_THIGH, down, -0.45),
            swing(BACK_UPPER, PI - 0.5, -0.2),
            swing(FRONT_UPPER, PI, 0.35),
        ],
    };
    // The idle breathes through the torso; the hips stay put, so the boots do too.
    let idle = BoneClip {
        tracks: vec![
            rotate(TORSO, &[(0.0, -down), (1.0, -down - 0.02), (2.0, -down)]),
            rotate(BACK_THIGH, &[(0.0, down + 0.06), (2.0, down + 0.06)]),
            rotate(FRONT_THIGH, &[(0.0, down - 0.06), (2.0, down - 0.06)]),
            rotate(
                BACK_UPPER,
                &[(0.0, PI - 0.52), (1.0, PI - 0.48), (2.0, PI - 0.52)],
            ),
            rotate(
                FRONT_UPPER,
                &[(0.0, PI + 0.04), (1.0, PI - 0.04), (2.0, PI + 0.04)],
            ),
        ],
    };
    [walk, idle]
}

/// The head's blinks: in the walk at 0.80 s, in the idle at 1.5 s, each for about a tenth of a
/// second.
pub fn slot_clips() -> [SlotClip; 2] {
    let blink = |at: f64| SlotClip {
        tracks: vec![SlotTrack {
            slot: HEAD_SLOT,
            attachment: vec![
                (0.0, Some("head".into())),
                (at, Some("head blink".into())),
                (at + 0.1, Some("head".into())),
            ],
            color: None,
            alpha: None,
        }],
    };
    [blink(0.8), blink(1.5)]
}

/// The clips' timing: the walk 1 s and the idle 2 s, both looping.
pub fn timing() -> [Clip<(), ()>; 2] {
    let one = |duration| {
        Clip::new(
            vec![ClipFrame {
                image: (),
                duration,
                events: Vec::new(),
            }],
            Mode::Loop,
        )
    };
    [one(1.0), one(2.0)]
}

/// The turkey's peck: six frames, looping.
pub fn turkey_clips() -> [Clip<FrameImage, ()>; 1] {
    let (w, h) = (TURKEY_SIZE.0 as f64, TURKEY_SIZE.1 as f64);
    let frames = PECK
        .iter()
        .enumerate()
        .map(|(i, &(_, duration))| ClipFrame {
            image: FrameImage {
                texture: TextureId(TURKEY_FRAMES + i as u32),
                texels: (w, h),
                size: (w, h),
                anchor: (0.5, 1.0),
            },
            duration,
            events: Vec::new(),
        })
        .collect();
    [Clip::new(frames, Mode::Loop)]
}

/// The characters' simulation and their scene.
pub struct Characters {
    step: u64,
    x: f64,
    skeleton: Skeleton,
    slots: Vec<Slot>,
    timing: [Clip<(), ()>; 2],
    bone_clips: [BoneClip; 2],
    slot_clips: [SlotClip; 2],
    turkey_clips: [Clip<FrameImage, ()>; 1],
    villager: Player,
    /// The pose and slots the villager switched from (the setup's until the crossfade).
    left: Pose,
    left_slots: SlotPose,
    /// What the villager shows this step, and its bones' world transforms.
    pose: Pose,
    slot_pose: SlotPose,
    world: Vec<engine_core::transform::Affine>,
    /// The musket hand's target this step, and the IK's mix.
    target: (f64, f64),
    mix: f64,
    turkey: Player,
    scene: Scene,
    rig: RigNodes,
    rig_slots: RigSlots,
    turkey_node: NodeId,
}

impl StateHash for Characters {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.step.hash_state(hasher);
        self.x.hash_state(hasher);
        self.villager.hash_state(hasher);
        self.left.hash_state(hasher);
        self.left_slots.hash_state(hasher);
        self.pose.hash_state(hasher);
        self.slot_pose.hash_state(hasher);
        self.target.0.hash_state(hasher);
        self.target.1.hash_state(hasher);
        self.mix.hash_state(hasher);
        self.turkey.hash_state(hasher);
    }
}

impl Default for Characters {
    fn default() -> Self {
        Self::new()
    }
}

impl Characters {
    /// Both characters at step 0: the villager at its setup pose, walking from the left.
    pub fn new() -> Characters {
        let skeleton = skeleton();
        let slots = slots();
        engine_core::slots::check_slots(&skeleton, &slots).expect("the villager's slots");
        let mut scene = Scene::new();
        let at = Transform::at(START_X, HIPS_Y);
        scene.add(
            Pass::World,
            None,
            0,
            mesh(GROUND),
            Transform::at(0.0, GROUND_Y),
        );
        let rig = add_rig(&mut scene, Pass::World, None, 1, at, &skeleton);
        let rig_slots = add_slots(&mut scene, &rig, &slots, &[&skin()]);
        let slot_clips = slot_clips();
        for clip in &slot_clips {
            clip.check(&slots).expect("the villager's slot clips");
            rig_slots
                .check_clip(clip)
                .expect("the skin has every keyed attachment");
        }
        let turkey_clips = turkey_clips();
        let turkey_node = scene.add(
            Pass::World,
            None,
            1,
            Visual::Sprite(turkey_clips[0].frames()[0].image.sprite(Color::WHITE)),
            Transform::at(TURKEY_AT.0, TURKEY_AT.1),
        );
        scene.teleport_view(View::new((VIEW.0 / 2.0, VIEW.1 / 2.0), 1.0));
        let pose = skeleton.setup_pose();
        let world = skeleton.world(&pose, at.matrix());
        Characters {
            step: 0,
            x: START_X,
            left: pose.clone(),
            left_slots: setup_slots(&slots),
            slot_pose: setup_slots(&slots),
            pose,
            world,
            skeleton,
            slots,
            timing: timing(),
            bone_clips: bone_clips(),
            slot_clips,
            turkey_clips,
            villager: Player::new(WALK),
            target: (0.0, 0.0),
            mix: 0.0,
            turkey: Player::new(ClipId(0)),
            scene,
            rig,
            rig_slots,
            turkey_node,
        }
    }

    /// One 1/60 s step: the script (walk, the crossfade to idle, the IK), the poses, and the scene.
    pub fn step(&mut self) {
        if self.step == IDLE_AT {
            self.left = self.pose.clone();
            self.left_slots = self.slot_pose.clone();
            self.villager.play(
                &self.timing,
                IDLE,
                Transition {
                    duration: BLEND,
                    switch: Switch::Immediate,
                    offset: 0.0,
                },
            );
        }
        self.step += 1;
        self.villager.advance(&self.timing, DT);
        self.turkey.advance(&self.turkey_clips, DT);
        // Walking slows to a stand as the idle takes over (the game's root motion).
        let walking = if self.villager.clip() == WALK {
            1.0
        } else {
            1.0 - self.villager.weight()
        };
        self.x += WALK_SPEED * walking * DT;
        // The hand circles in front of the chest once every 1.5 s.
        let t = self.step as f64 * DT;
        let angle = TAU * t / 1.5;
        self.target = (
            self.x + 16.0 + 4.0 * engine_core::math::cos(angle),
            HIPS_Y - 22.0 + 4.0 * engine_core::math::sin(angle),
        );
        self.mix = (self.step.saturating_sub(IK_AT) as f64 / IK_RAMP as f64).min(1.0);
        let constraints = [Constraint::TwoBone(TwoBone {
            upper: FRONT_UPPER,
            lower: FRONT_FORE,
            target: self.target,
            bend: Bend::Positive,
            mix: self.mix,
        })];
        let root = Transform::at(self.x, HIPS_Y);
        // The clip, then the game's procedural layers in order: the boots planted (the hips
        // shifted so the lower boot's bottom is on the ground, through any blend), then the IK, then
        // the world pose (`ik::pose_now` is this pipeline without the planting).
        let root = root.matrix();
        let mut pose = animate(
            &self.skeleton,
            &self.timing,
            &self.bone_clips,
            &self.villager,
            &self.left,
        );
        let world = self.skeleton.world(&pose, root);
        let lowest = [BACK_THIGH, FRONT_THIGH]
            .map(|leg| self.skeleton.end(&world, leg).1 + BOOT_RADIUS)
            .into_iter()
            .fold(f64::NEG_INFINITY, f64::max);
        pose.local[HIPS].translation.1 += GROUND_Y - lowest;
        solve(&self.skeleton, &mut pose, root, &constraints);
        // The back hand holds the musket's stock wherever the front arm carries it: a second
        // two-bone IK, always at full mix, against the world the first left.
        let world = self.skeleton.world(&pose, root);
        let grip = self.grip_in(&world);
        let back = [Constraint::TwoBone(TwoBone {
            upper: BACK_UPPER,
            lower: BACK_FORE,
            target: grip,
            bend: Bend::Positive,
            mix: 1.0,
        })];
        solve(&self.skeleton, &mut pose, root, &back);
        self.world = self.skeleton.world(&pose, root);
        self.pose = pose;
        self.slot_pose = animate_slots(
            &self.slots,
            &self.timing,
            &self.slot_clips,
            &self.villager,
            &self.left_slots,
        );
        self.scene.begin_step();
        self.scene
            .set_transform(self.rig.root, Transform::at(self.x, HIPS_Y));
        sync(&mut self.scene, &self.rig, &self.pose);
        sync_slots(&mut self.scene, &self.rig_slots, &self.slot_pose);
        show(
            &mut self.scene,
            self.turkey_node,
            &self.turkey,
            &self.turkey_clips,
            Color::WHITE,
        );
    }

    pub fn steps(&self) -> u64 {
        self.step
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// The villager's x, its player, its pose and slots, and its bones' world transforms.
    pub fn x(&self) -> f64 {
        self.x
    }

    pub fn villager(&self) -> &Player {
        &self.villager
    }

    pub fn pose(&self) -> &Pose {
        &self.pose
    }

    pub fn slot_pose(&self) -> &SlotPose {
        &self.slot_pose
    }

    pub fn world(&self) -> &[engine_core::transform::Affine] {
        &self.world
    }

    /// The musket hand (the front forearm's end) and its target.
    pub fn hand(&self) -> (f64, f64) {
        self.skeleton.end(&self.world, FRONT_FORE)
    }

    pub fn target(&self) -> (f64, f64) {
        self.target
    }

    /// The musket's grip in the world `world` gives, and the back hand (the back forearm's end).
    fn grip_in(&self, world: &[engine_core::transform::Affine]) -> (f64, f64) {
        world[FRONT_FORE]
            .then_local(musket_place().matrix())
            .apply(GRIP)
    }

    pub fn grip(&self) -> (f64, f64) {
        self.grip_in(&self.world)
    }

    pub fn back_hand(&self) -> (f64, f64) {
        self.skeleton.end(&self.world, BACK_FORE)
    }

    /// The two boots' centres (the legs' ends), back then front.
    pub fn boots(&self) -> [(f64, f64); 2] {
        [
            self.skeleton.end(&self.world, BACK_THIGH),
            self.skeleton.end(&self.world, FRONT_THIGH),
        ]
    }

    pub fn turkey_frame(&self) -> usize {
        self.turkey.frame(&self.turkey_clips)
    }
}

/// The villager's parts, each in its bone's space (x along the bone; the bones point up the body
/// and down the limbs, so +y is the side facing right).
fn part(path: Path, fill: Color, line: Color) -> [Part; 2] {
    [
        Part::fill(path.clone(), Paint::Solid(fill)),
        Part::stroke(path, Stroke::new(1.0), Paint::Solid(line)),
    ]
}

fn shape(parts: Vec<Part>) -> Shape {
    Shape { parts, pen: None }
}

fn coat() -> Shape {
    let line = srgb(30, 22, 18);
    let mut parts = part(
        Path::rounded_rect(-2.0, -8.0, 33.0, 16.0, 4.0),
        srgb(78, 58, 44),
        line,
    )
    .to_vec();
    // A belt and a white collar.
    parts.push(Part::fill(
        Path::rect(4.0, -8.0, 3.0, 16.0),
        Paint::Solid(srgb(40, 30, 22)),
    ));
    parts.extend(part(
        Path::rounded_rect(25.0, -7.0, 6.0, 14.0, 2.0),
        srgb(232, 226, 210),
        line,
    ));
    shape(parts)
}

fn head(blink: bool) -> Shape {
    let line = srgb(30, 22, 18);
    let mut parts = part(Path::circle(8.0, 0.0, 7.5), srgb(232, 186, 150), line).to_vec();
    // A tall brimmed hat.
    parts.extend(part(
        Path::rounded_rect(13.0, -12.0, 3.0, 24.0, 1.0),
        srgb(36, 30, 28),
        line,
    ));
    parts.extend(part(
        Path::rounded_rect(15.0, -7.0, 11.0, 14.0, 2.0),
        srgb(36, 30, 28),
        line,
    ));
    // The eye facing right, open or shut.
    let eye = if blink {
        Path::rect(8.5, 2.6, 1.0, 3.6)
    } else {
        Path::circle(9.2, 4.0, 1.9)
    };
    parts.push(Part::fill(eye, Paint::Solid(srgb(30, 22, 18))));
    shape(parts)
}

fn limb(length: f32, half: f32, fill: Color, end: Option<(Color, f32)>, cuff: bool) -> Shape {
    let line = srgb(30, 22, 18);
    let mut parts = part(
        Path::rounded_rect(-half, -half, length + 2.0 * half, 2.0 * half, half),
        fill,
        line,
    )
    .to_vec();
    if let Some((color, r)) = end {
        // A white cuff at the wrist.
        if cuff {
            parts.extend(part(
                Path::rect(length - r - 2.2, -half, 2.2, 2.0 * half),
                srgb(232, 226, 210),
                line,
            ));
        }
        parts.extend(part(Path::circle(length, 0.0, r), color, line));
    }
    shape(parts)
}

/// A hand of radius `r` at the origin with its white cuff behind it, for a hand in its own slot.
fn hand(skin: Color, r: f32) -> Shape {
    let line = srgb(30, 22, 18);
    let mut parts = part(
        Path::rect(-r - 2.2, -r, 2.2, 2.0 * r),
        srgb(232, 226, 210),
        line,
    )
    .to_vec();
    parts.extend(part(Path::circle(0.0, 0.0, r), skin, line));
    shape(parts)
}

fn musket() -> Shape {
    // A matchlock musket along x, muzzle at +32: a wooden stock from the butt to a fore-end under
    // the barrel, the grey barrel with a darker muzzle ring past it, a brass band, and the dark
    // lock and trigger guard by the hands.
    let line = srgb(20, 16, 14);
    let wood = srgb(118, 74, 40);
    let mut parts = part(Path::rect(-6.0, -1.0, 38.0, 2.0), srgb(84, 86, 92), line).to_vec();
    parts.extend(part(
        Path::polygon(&[
            (-20.0, -1.4),
            (14.0, -1.4),
            (14.0, 1.4),
            (-6.0, 1.6),
            (-20.0, 4.2),
        ]),
        wood,
        line,
    ));
    parts.push(Part::fill(
        Path::rect(30.0, -1.3, 2.0, 2.6),
        Paint::Solid(srgb(40, 40, 46)),
    ));
    parts.push(Part::fill(
        Path::rect(8.0, -1.5, 1.2, 3.0),
        Paint::Solid(srgb(196, 160, 72)),
    ));
    parts.extend(part(
        Path::rect(-5.0, -2.8, 4.5, 1.6),
        srgb(46, 44, 46),
        line,
    ));
    parts.push(Part::stroke(
        Path::polygon(&[(-4.5, 1.6), (-3.5, 3.6), (-0.5, 3.6), (0.0, 1.6)]),
        Stroke::new(0.8),
        Paint::Solid(srgb(46, 44, 46)),
    ));
    shape(parts)
}

fn ground() -> Shape {
    shape(vec![
        Part::fill(
            Path::rect(0.0, 0.0, 320.0, 20.0),
            Paint::Solid(srgb(64, 78, 40)),
        ),
        Part::fill(
            Path::rect(0.0, 0.0, 320.0, 2.0),
            Paint::Solid(srgb(96, 112, 58)),
        ),
    ])
}

fn distance_to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let along = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    let (cx, cy) = (a.0 + dx * along, a.1 + dy * along);
    ((p.0 - cx) * (p.0 - cx) + (p.1 - cy) * (p.1 - cy)).sqrt()
}

/// One frame of the turkey's peck, its head `peck` texels forward and down: a banded tail fan,
/// a body and wing, a blue-grey head and neck with a red wattle, and legs. Opaque or clear
/// texels only.
pub fn turkey_frame(peck: (f32, f32)) -> Image {
    let (w, h) = TURKEY_SIZE;
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    let head = (34.0 + peck.0, 12.0 + peck.1);
    // The beak, eye and wattle turn down with the head as it dips (0 up, 1 at the ground).
    let t = peck.1 / 19.0;
    let on = |up: (f32, f32), down: (f32, f32)| {
        (
            head.0 + up.0 + (down.0 - up.0) * t,
            head.1 + up.1 + (down.1 - up.1) * t,
        )
    };
    let (beak, eye, wattle) = (
        on((4.0, -0.5), (1.5, 3.8)),
        on((1.2, -1.0), (1.8, 0.2)),
        on((2.0, 3.5), (-1.8, 2.6)),
    );
    for y in 0..h {
        for x in 0..w {
            let p = (
                (x as f32 + 0.5) / TURKEY_SCALE,
                (y as f32 + 0.5) / TURKEY_SCALE,
            );
            let d = |c: (f32, f32)| ((p.0 - c.0) * (p.0 - c.0) + (p.1 - c.1) * (p.1 - c.1)).sqrt();
            let ellipse = |c: (f32, f32), rx: f32, ry: f32| {
                let (u, v) = ((p.0 - c.0) / rx, (p.1 - c.1) / ry);
                u * u + v * v <= 1.0
            };
            let tail = d((16.0, 23.0));
            let color = if d(beak) <= 1.2 {
                Some((222, 180, 60))
            } else if d(eye) <= 0.8 {
                Some((20, 16, 14))
            } else if d(wattle) <= 1.7 {
                Some((196, 40, 40))
            } else if d(head) <= 3.5 || distance_to_segment(p, (29.0, 18.0), head) <= 2.0 {
                Some((150, 162, 178))
            } else if ellipse((22.0, 25.0), 7.0, 5.0) {
                Some((84, 54, 34))
            } else if ellipse((24.0, 25.0), 12.0, 9.0) {
                Some((112, 72, 46))
            } else if p.1 < 26.0 && tail <= 15.0 {
                Some(if tail <= 9.0 {
                    (124, 74, 40)
                } else if tail <= 12.0 {
                    (196, 154, 92)
                } else {
                    (70, 46, 30)
                })
            } else if distance_to_segment(p, (21.0, 33.0), (20.0, 39.5)) <= 0.9
                || distance_to_segment(p, (27.0, 33.0), (28.0, 39.5)) <= 0.9
            {
                Some((206, 134, 52))
            } else {
                None
            };
            rgba.extend(match color {
                Some((r, g, b)) => [r, g, b, 255],
                None => [0; 4],
            });
        }
    }
    Image::new(TURKEY_SIZE, rgba).expect("the turkey's frame")
}

/// Loads the characters' art into `renderer`: the turkey's frames and the villager's meshes.
pub fn load(gpu: &Gpu, renderer: &mut Renderer) -> Result<(), String> {
    let mut atlas = AtlasBuilder::default();
    for (i, &(peck, _)) in PECK.iter().enumerate() {
        atlas.add(TextureId(TURKEY_FRAMES + i as u32), turkey_frame(peck));
    }
    renderer.load_atlas(gpu, &atlas)?;
    let skin = srgb(232, 186, 150);
    let sleeve = srgb(56, 40, 30);
    for (id, shape) in [
        (COAT, coat()),
        (HEAD_OPEN, head(false)),
        (HEAD_BLINK, head(true)),
        (UPPER_ARM, limb(14.0, 3.0, sleeve, None, false)),
        (FOREARM, limb(13.0, 2.6, sleeve, Some((skin, 2.6)), true)),
        (FOREARM_BARE, limb(13.0, 2.6, sleeve, None, false)),
        (HAND, hand(skin, 2.6)),
        (
            LEG,
            limb(
                30.0,
                3.6,
                srgb(96, 82, 68),
                Some((srgb(28, 22, 20), BOOT_RADIUS as f32)),
                false,
            ),
        ),
        (MUSKET, musket()),
        (GROUND, ground()),
    ] {
        renderer.add_shape(gpu, id, shape)?;
    }
    Ok(())
}
