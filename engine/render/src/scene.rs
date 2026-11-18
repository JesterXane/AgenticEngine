//! The retained scene graph (`DECISIONS.md`, "Render API").
//!
//! The game keeps its render nodes here between frames, usually from a render-sync system at
//! the end of each simulation step. Nodes live in two passes: the world pass, seen through the
//! [`View`] (the camera), and the screen pass in logical viewport pixels (UI). Each node has an
//! optional parent in the same pass and a local transform; its drawn transform is its parent's
//! times its own. Nodes keep their previous and current transforms, and [`Scene::frame`]
//! blends them by the frame's alpha, so motion is smooth between fixed simulation steps.
//!
//! Draw order within a pass: by integer layer, then tree order (depth-first, a node before its
//! children, siblings and roots in the order they were added). Hiding a node hides its
//! subtree; groups draw nothing themselves. World layers the game sorts ([`crate::sort`]) draw
//! back to front by a key instead: a node's Z ([`Scene::set_z`]) where set, else its origin along
//! the layer's axis, with sort roots keeping their subtrees together.
//!
//! The scene also keeps the world's fog ranges ([`crate::fog`]), ambient light ranges
//! ([`crate::light`]), bloom and final-pass settings ([`crate::bloom`], [`crate::finish`]) and
//! time (seconds, for animated looks
//! such as rays' dust) beside the view, blended between steps like it, and a real time beside
//! it; a node on the real [`Clock`] ([`Scene::set_clock`], inherited down the tree) animates by
//! the real time instead, through slow motion and hit-stops. Each node has a lit amount (0 to 1, default 1): how
//! much light and ambient change it where its layer is lit; 0 is emissive. A sprite node can
//! sway ([`crate::sway`]) in the scene's wind.

use crate::bloom::Bloom;
use crate::color::Color;
use crate::distortion::Distortion;
use crate::finish::Finish;
use crate::fog::{self, FogRange};
use crate::light::{Light, LightRange, Ray};
use crate::motion::MotionBlur;
use crate::ramp;
use crate::sort::{self, LayerSort};
use crate::sway::{Sway, Wind};
use crate::transform::{Affine, Transform};
use engine_core::timeline::Lerp;

/// Names one draw node in a [`Scene`]; stale once the node is removed (`DECISIONS.md`, "ECS Phase 6,
/// the engine port": the renderer's own id, not a game entity).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId {
    index: u32,
    generation: u32,
}

impl NodeId {
    pub fn index(self) -> u32 {
        self.index
    }

    pub fn generation(self) -> u32 {
        self.generation
    }
}

impl engine_core::state_hash::StateHash for NodeId {
    fn hash_state(&self, hasher: &mut engine_core::state_hash::StateHasher) {
        self.index.hash_state(hasher);
        self.generation.hash_state(hasher);
    }
}

/// The scene's nodes: a generational slot map, as engine-core's old world was, without its flags.
/// The most recently freed slot is reused first; a slot at the last generation is retired rather
/// than wrapped, so an old id never names a new node.
#[derive(Clone, Debug)]
struct Nodes<T> {
    slots: Vec<(u32, Option<T>)>,
    free: Vec<u32>,
    len: usize,
}

impl<T> Default for Nodes<T> {
    fn default() -> Self {
        Nodes {
            slots: Vec::new(),
            free: Vec::new(),
            len: 0,
        }
    }
}

impl<T> Nodes<T> {
    fn len(&self) -> usize {
        self.len
    }

    fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn spawn(&mut self, value: T) -> NodeId {
        self.len += 1;
        if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index as usize];
            slot.1 = Some(value);
            return NodeId {
                index,
                generation: slot.0,
            };
        }
        let index = u32::try_from(self.slots.len()).expect("more than u32::MAX scene nodes");
        self.slots.push((0, Some(value)));
        NodeId {
            index,
            generation: 0,
        }
    }

    fn despawn(&mut self, id: NodeId) -> Option<T> {
        let slot = self
            .slots
            .get_mut(id.index as usize)
            .filter(|s| s.0 == id.generation && s.1.is_some())?;
        let value = slot.1.take();
        if slot.0 != u32::MAX {
            slot.0 += 1;
            self.free.push(id.index);
        }
        self.len -= 1;
        value
    }

    fn contains(&self, id: NodeId) -> bool {
        self.get(id).is_some()
    }

    fn get(&self, id: NodeId) -> Option<&T> {
        self.slots
            .get(id.index as usize)
            .filter(|s| s.0 == id.generation)
            .and_then(|s| s.1.as_ref())
    }

    fn get_mut(&mut self, id: NodeId) -> Option<&mut T> {
        self.slots
            .get_mut(id.index as usize)
            .filter(|s| s.0 == id.generation)
            .and_then(|s| s.1.as_mut())
    }

    fn iter_mut(&mut self) -> impl Iterator<Item = (NodeId, &mut T)> {
        self.slots
            .iter_mut()
            .enumerate()
            .filter_map(|(i, (generation, value))| {
                let id = NodeId {
                    index: i as u32,
                    generation: *generation,
                };
                value.as_mut().map(|v| (id, v))
            })
    }
}

/// A texture registered with the backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextureId(pub u32);

/// A mesh (for example tessellated shapes) registered with the backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MeshId(pub u32);

/// A laid-out text registered with the backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextId(pub u32);

/// A rectangle; for sprite sources, in texels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A textured quad `size` units big; `anchor` (0 to 1 in each axis) is the point placed at the
/// node's origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sprite {
    pub texture: TextureId,
    pub source: Rect,
    pub size: (f64, f64),
    pub anchor: (f64, f64),
    pub tint: Color,
}

/// What a node draws.
#[derive(Clone, Copy, Debug, PartialEq)]
// Visuals are `Copy` values the scene stores inline; an emitter is the largest, and boxing it
// would end that.
#[allow(clippy::large_enum_variant)]
pub enum Visual {
    /// Nothing: a node that only carries a transform for its children.
    Group,
    Sprite(Sprite),
    Mesh {
        mesh: MeshId,
        tint: Color,
    },
    /// A text, drawn from the node's origin in text units (its size is units per em).
    Text {
        text: TextId,
        tint: Color,
    },
    /// A light in its layer group's light buffer; nothing in the scene itself. World pass only.
    Light(Light),
    /// A shaft of light drawn additively.
    Ray(Ray),
    /// Bends what's behind it in its layer group; nothing in the scene itself. World pass
    /// only.
    Distortion(Distortion),
    /// Particles from an emitter at the node, in its space (`docs/spec/particles.md`).
    Particles(crate::particles::Emitter),
    /// Water whose top edge mirrors what its layer group and those behind drew above it, and
    /// whose ripples bend what's seen through it (`docs/spec/water.md`); nothing in the scene
    /// itself. World pass only.
    Water(crate::water::Water),
    /// A twinkling sparkle at the node, as bright as the light where it stands
    /// (`docs/spec/glints.md`).
    Glint(crate::glint::Glint),
    /// A light shaft source at the node (`docs/spec/shafts.md`): drawn in screen space after its
    /// layer group, cut by what's on layers in front; nothing in the scene itself. World pass
    /// only.
    Shaft(crate::shafts::Shaft),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    /// World units, seen through the view.
    World,
    /// Logical viewport pixels, top-left origin.
    Screen,
}

impl Pass {
    fn index(self) -> usize {
        match self {
            Pass::World => 0,
            Pass::Screen => 1,
        }
    }
}

/// What the world pass looks at: `center` is shown at the viewport's middle, `zoom` times
/// bigger (usually from the engine's camera), with the camera `distance` in front of the
/// playfield plane (depth 0) for perspective layer groups ([`crate::groups::LayerGroup::depth`]),
/// turned by `rotation` (3b-C step 5).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub center: (f64, f64),
    pub zoom: f64,
    /// In world units; perspective needs it above 0 and finite. None, the default, is flat.
    pub distance: Option<f64>,
    /// The camera's roll in radians about `center` (`DECISIONS.md`, "3b-C step 5"): positive
    /// turns the camera clockwise, so the world turns counterclockwise on screen. The world pass
    /// and every layer group turn by it; the screen pass stays upright. 0 is level.
    pub rotation: f64,
    /// The first-person eye (track G, M5; [`crate::first_person`]): `center` is then the eye's x
    /// and height. It takes over from `distance`. None, the default, draws as before.
    pub eye: Option<crate::first_person::Eye>,
}

impl View {
    /// Looking at `center`, `zoom` times bigger, with no distance (the flat view), level.
    pub const fn new(center: (f64, f64), zoom: f64) -> View {
        View {
            center,
            zoom,
            distance: None,
            rotation: 0.0,
            eye: None,
        }
    }

    /// The engine camera's view: its center (shake offset included) and zoom. A render-sync
    /// system passes this to `set_view` each step, or to `teleport_view` on a cut.
    pub fn from_camera(camera: &engine_core::camera::Camera) -> View {
        View {
            distance: camera.distance,
            ..View::new(camera.view_center(), camera.zoom)
        }
    }

    /// This view shaken (`DECISIONS.md`, "3c step 1, the clocks and shake"): the sample's
    /// offset added to the center, as adding it to the camera's `offset` would, and its roll
    /// added to the rotation. `View::from_camera(&camera).shaken(shake.sample())`.
    pub fn shaken(self, sample: engine_core::shake::ShakeSample) -> View {
        View {
            center: (
                self.center.0 + sample.offset.0,
                self.center.1 + sample.offset.1,
            ),
            rotation: self.rotation + sample.roll,
            ..self
        }
    }

    /// The map from world units to logical viewport pixels: the world turned by −`rotation`
    /// about `center` and scaled by `zoom`, `center` at the viewport's middle. With an eye, its
    /// turn and look pan the world first ([`crate::first_person::panned`]).
    pub fn matrix(&self, viewport: (f64, f64)) -> Affine {
        if self.eye.is_some() {
            return crate::first_person::panned(*self).matrix(viewport);
        }
        let z = self.zoom;
        let (s, c) = if self.rotation == 0.0 {
            (0.0, 1.0)
        } else {
            (
                engine_core::math::sin(self.rotation),
                engine_core::math::cos(self.rotation),
            )
        };
        let (cx, cy) = self.center;
        Affine {
            m: [
                z * c,
                -z * s,
                z * s,
                z * c,
                viewport.0 / 2.0 - z * (c * cx + s * cy),
                viewport.1 / 2.0 - z * (-s * cx + c * cy),
            ],
        }
    }

    /// The axis-aligned world rectangle the view shows of a `viewport`: (left, top, right,
    /// bottom). Turned, it is the box around the turned viewport, so it covers every corner.
    pub fn world_bounds(&self, viewport: (f64, f64)) -> (f64, f64, f64, f64) {
        if self.eye.is_some() {
            return crate::first_person::panned(*self).world_bounds(viewport);
        }
        let (s, c) = (
            engine_core::math::sin(self.rotation).abs(),
            engine_core::math::cos(self.rotation).abs(),
        );
        let half = (
            (c * viewport.0 + s * viewport.1) / (2.0 * self.zoom),
            (s * viewport.0 + c * viewport.1) / (2.0 * self.zoom),
        );
        (
            self.center.0 - half.0,
            self.center.1 - half.1,
            self.center.0 + half.0,
            self.center.1 + half.1,
        )
    }
}

/// One thing to draw: its node, layer, transform into its pass's space (interpolated, and at the
/// previous and current steps, for motion blur), visual, lit amount, sway and GI override.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawItem {
    pub node: NodeId,
    pub layer: i32,
    pub transform: Affine,
    pub previous: Affine,
    pub current: Affine,
    pub visual: Visual,
    pub lit: f32,
    pub sway: Option<Sway>,
    pub gi: Option<crate::gi::GiNode>,
    pub outline: Option<crate::halo::Outline>,
    pub glow: Option<crate::halo::Glow>,
    /// Its gloss, for highlights on its normal-mapped texels ([`crate::light::Gloss`]).
    pub gloss: Option<crate::light::Gloss>,
    /// Its light response ([`crate::light::LightResponse`], track O step 5): how its art warms
    /// where lit.
    pub response: Option<crate::light::LightResponse>,
    /// Its Z down the tree ([`Scene::set_z`]; none where nothing above it set one), interpolated,
    /// and at the previous and current steps.
    pub z: Option<f64>,
    pub z_previous: Option<f64>,
    pub z_current: Option<f64>,
    /// Its depth for depth fog ([`crate::fog::Fog::at_depth`]): its Z in the scene's frame, plus
    /// its layer group's depth once [`crate::groups::split`] has placed it in a group.
    pub depth: Option<f64>,
    /// The time it animates by, in seconds: the frame's scaled time, or its real time where the
    /// node's [`Clock`] is real.
    pub time: f64,
    /// For a burst emitter ([`crate::particles::Emitter::burst`]), the emitters it bursts from:
    /// its parent node's, then on up while each is a burst, nearest first (`DECISIONS.md`, "3c
    /// step 3, sub-emitters"). Empty for everything else, or when its parent isn't an emitter.
    pub ancestors: Vec<crate::particles::Emitter>,
    /// Its flash ([`Scene::set_flash`]), its own or the nearest above it; none without.
    pub flash: Option<Flash>,
    /// Its trail's points in its pass's space ([`Scene::set_trail`]), none without one or with
    /// fewer than two points. A trailed group's item draws only this.
    pub trail: Option<TrailDraw>,
    /// How fast its origin moved over the last step, in its pass's units a second: from the
    /// previous step's place to the current one, over its clock's time for the step (0 when the
    /// clock held, as in hitstop).
    pub velocity: (f64, f64),
    /// Its smear ([`Scene::set_smear`]; a sprite's only), none without.
    pub smear: Option<crate::smear::Smear>,
    /// Where a simulated emitter's particles are on the GPU (`DECISIONS.md`, "3c step 8, compute
    /// particles on native"): set by the renderer on its own copy of the frame where it
    /// simulates; none from the scene.
    pub sim: Option<crate::simulation::SimDraw>,
    /// Its mark for a depth pass ([`Scene::set_opaque`]; M4 step 8): sprites and meshes only.
    pub opaque: Option<Opaque>,
    /// Its sort key and its layer's sort axis where its layer sorts ([`crate::sort`]); none
    /// elsewhere. A depth pass draws by them.
    pub sort_key: Option<f64>,
    pub sort_axis: Option<(f64, f64)>,
    /// Its ground ([`Scene::set_ground`], track G M5 step 6) and the views it is seen through, none
    /// without one. A ground node's item draws only this.
    pub ground: Option<crate::ground::GroundDraw>,
}

/// How a node marked for a depth pass (M4 step 8; `DECISIONS.md`, "M4 step 8, how a marked node's
/// depth runs across it") writes depth: at one depth, its sort key (figures, a counter's front
/// face), or lying flat, each pixel at its own place along its layer's sort axis (a counter top,
/// a rug). A lying surface `raised` world units above the floor (`DECISIONS.md`, "M4 step 8: lying
/// surfaces have a height") counts each pixel as the floor that far nearer along the axis: a
/// counter top raised 20, a rug 0. A node keyed by Z writes its Z either way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Opaque {
    Upright,
    Lying { raised: f64 },
}

/// A trail as a frame draws it: its settings and its points, head first, in its pass's space
/// ([`crate::trail::trail_points`]).
#[derive(Clone, Debug, PartialEq)]
pub struct TrailDraw {
    pub trail: crate::trail::Trail,
    pub points: Vec<crate::particles::RibbonPoint>,
}

/// A node's hit flash (`DECISIONS.md`, "3c step 2, flash"): what it draws mixed toward `color`
/// by `amount`, after its lighting and fog, keeping its alpha and shape. Amount 1 with white is
/// the all-white hit frame. The game sets the amount each step; it isn't blended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flash {
    /// Linear light, straight (its alpha is ignored); above 1 is brighter than white in HDR.
    pub color: Color,
    /// 0 (none) to 1 (all flash colour).
    pub amount: f32,
}

impl Flash {
    /// White at `amount`.
    pub const fn white(amount: f32) -> Flash {
        Flash {
            color: Color::WHITE,
            amount,
        }
    }

    /// Amount from 0 to 1, colour finite and at least 0.
    pub fn check(&self) -> Result<(), String> {
        if !(self.amount.is_finite() && (0.0..=1.0).contains(&self.amount)) {
            return Err(format!(
                "a flash's amount must be 0 to 1, not {}",
                self.amount
            ));
        }
        let c = self.color;
        if ![c.r, c.g, c.b].iter().all(|v| v.is_finite() && *v >= 0.0) {
            return Err(format!(
                "a flash's colour must be finite and at least 0, not {c:?}"
            ));
        }
        Ok(())
    }
}

/// The screen flash (`DECISIONS.md`, "3c step 2, flash"): `color × amount` of light added to
/// the whole world image before bloom, exposure and tone mapping, so it glows and the bright
/// parts bloom harder. It never reaches pure white through the tone map, and the screen pass
/// (the UI) draws after it, untouched. Blended between steps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenFlash {
    /// Linear light, straight (its alpha is ignored).
    pub color: Color,
    /// 0 (none) or more.
    pub amount: f32,
}

impl ScreenFlash {
    pub const OFF: ScreenFlash = ScreenFlash {
        color: Color::WHITE,
        amount: 0.0,
    };

    /// The light it adds, per channel.
    pub fn light(&self) -> [f32; 3] {
        let c = self.color;
        [c.r * self.amount, c.g * self.amount, c.b * self.amount]
    }

    /// Whether it adds any light.
    pub fn is_on(&self) -> bool {
        self.light().iter().any(|&v| v > 0.0)
    }

    /// Amount and colour finite and at least 0.
    pub fn check(&self) -> Result<(), String> {
        let c = self.color;
        let fine = |v: f32| v.is_finite() && v >= 0.0;
        if !(fine(self.amount) && fine(c.r) && fine(c.g) && fine(c.b)) {
            return Err(format!(
                "a screen flash's amount and colour must be finite and at least 0, not {} and {c:?}",
                self.amount
            ));
        }
        Ok(())
    }
}

impl Lerp for ScreenFlash {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        ScreenFlash {
            color: Color::lerp(&a.color, &b.color, t),
            amount: f32::lerp(&a.amount, &b.amount, t),
        }
    }
}

/// Which of the scene's times a node animates by (`DECISIONS.md`, "3c step 1b"): its particles,
/// rays, haze, ripples, glints, sway and light flicker.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Clock {
    /// The scene's time ([`Scene::set_time`]), usually a scaled clock's: it slows and stops
    /// with the game.
    #[default]
    Scaled,
    /// The scene's real time ([`Scene::set_real_time`]): it runs on through slow motion and
    /// hit-stops.
    Real,
}

/// A pass's items in draw order, the map from its space to logical viewport pixels, and its
/// fog and ambient light ranges (none for the screen pass), the wind (calm for the screen
/// pass), its views at the previous and current steps (identity for the screen pass), and its
/// GI layer ranges (none for the screen pass).
#[derive(Clone, Debug, PartialEq)]
pub struct PassFrame {
    pub view: Affine,
    pub views: (Affine, Affine),
    pub items: Vec<DrawItem>,
    pub fog: Vec<FogRange>,
    pub lighting: Vec<LightRange>,
    pub wind: Wind,
    pub gi_layers: Vec<crate::gi::GiLayers>,
    /// Whether fog that is also a GI medium takes GI's light on these layers (M9): set by the
    /// renderer for a group with a GI domain, natively.
    pub gi_lit_fog: bool,
}

/// Everything a backend draws for one frame: the world pass, then the screen pass on top, the
/// interpolated view the world pass was made with (layer groups see it through their parallax
/// and zoom) and the views at the previous and current steps, the interpolated scene time and
/// real time in seconds, and the interpolated bloom, finish, motion blur and screen flash.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub world: PassFrame,
    pub screen: PassFrame,
    pub view: View,
    pub views: (View, View),
    pub time: f64,
    pub real_time: f64,
    pub bloom: Bloom,
    pub finish: Finish,
    pub motion_blur: MotionBlur,
    pub screen_flash: ScreenFlash,
    /// Group blur from depth ([`crate::groups::DepthBlur`]; M4 step 7), blended; none when off.
    pub depth_blur: Option<crate::groups::DepthBlur>,
    /// The debug overlay's shapes in world units, as [`Scene::set_debug`] last set them (track
    /// A; [`crate::debug`]). Layer group frames carry none: the renderer draws them once.
    #[cfg(feature = "debug-view")]
    pub debug: Vec<crate::debug::DebugShape>,
}

#[derive(Clone, Debug)]
struct Node {
    pass: Pass,
    parent: Option<NodeId>,
    children: Vec<NodeId>,
    layer: i32,
    visual: Visual,
    visible: bool,
    lit: f32,
    sway: Option<Sway>,
    gi: Option<crate::gi::GiNode>,
    outline: Option<crate::halo::Outline>,
    glow: Option<crate::halo::Glow>,
    gloss: Option<crate::light::Gloss>,
    response: Option<crate::light::LightResponse>,
    previous: Transform,
    current: Transform,
    /// Z toward the far side (none unless set), at the previous and current steps.
    z_previous: Option<f64>,
    z_current: Option<f64>,
    /// Whether the node is a sort root; none for the default (roots are, other nodes aren't).
    sort_root: Option<bool>,
    /// Its clock; none inherits its parent's (a root's is scaled).
    clock: Option<Clock>,
    /// Its draw order inside its sort-root unit; none inherits its parent's there (0 at the
    /// unit's top) (`DECISIONS.md`, "3c-A step 3, slot draw order").
    draw_order: Option<i32>,
    opaque: Option<Opaque>,
    /// Its flash; none inherits its parent's.
    flash: Option<Flash>,
    /// Its trail (`DECISIONS.md`, "3c step 5, ribbons, trails and smears"), and where its
    /// trailed point was at each step, in its pass's space, stamped with its clock's time.
    trail: Option<crate::trail::Trail>,
    history: std::collections::VecDeque<(f64, (f64, f64))>,
    /// Its smear (`DECISIONS.md`, "3c step 5, ribbons, trails and smears").
    smear: Option<crate::smear::Smear>,
    /// Its ground (track G, M5 step 6); world nodes only.
    ground: Option<crate::ground::Ground>,
}

impl Node {
    /// Z blended `alpha` of the way from the previous step's, as a transform is; a Z set this step
    /// with none before holds over the whole step.
    fn z(&self, alpha: f64) -> Option<f64> {
        match (self.z_previous, self.z_current) {
            (Some(a), Some(b)) => Some(f64::lerp(&a, &b, alpha)),
            (_, current) => current,
        }
    }
}

/// Z down the tree: a parent's plus a child's, set where either is.
fn add_z(parent: Option<f64>, own: Option<f64>) -> Option<f64> {
    match (parent, own) {
        (Some(a), Some(b)) => Some(a + b),
        (a, None) => a,
        (None, b) => b,
    }
}

/// A sort point: Z down the tree (if set) and the origin in the pass's space.
type SortPoint = (Option<f64>, (f64, f64));

fn check_z(z: Option<f64>) -> Result<(), String> {
    match z {
        Some(z) if !z.is_finite() => Err(format!("a node's Z must be finite, not {z}")),
        _ => Ok(()),
    }
}

#[derive(Clone, Debug)]
pub struct Scene {
    nodes: Nodes<Node>,
    roots: [Vec<NodeId>; 2],
    view_previous: View,
    view_current: View,
    fog_previous: Vec<FogRange>,
    fog_current: Vec<FogRange>,
    lighting_previous: Vec<LightRange>,
    lighting_current: Vec<LightRange>,
    time_previous: f64,
    time_current: f64,
    real_time_previous: f64,
    real_time_current: f64,
    bloom_previous: Bloom,
    bloom_current: Bloom,
    finish_previous: Finish,
    finish_current: Finish,
    depth_blur_previous: Option<crate::groups::DepthBlur>,
    depth_blur_current: Option<crate::groups::DepthBlur>,
    wind_previous: Wind,
    wind_current: Wind,
    motion_previous: MotionBlur,
    motion_current: MotionBlur,
    screen_flash_previous: ScreenFlash,
    screen_flash_current: ScreenFlash,
    gi_layers: Vec<crate::gi::GiLayers>,
    sorting: Vec<LayerSort>,
    /// Whether the camera's own motion is left out of motion blur (track G, M5-Q13 B).
    object_motion_only: bool,
    #[cfg(feature = "debug-view")]
    debug: Vec<crate::debug::DebugShape>,
}

impl Default for Scene {
    fn default() -> Self {
        let view = View::new((0.0, 0.0), 1.0);
        Scene {
            nodes: Nodes::default(),
            roots: [Vec::new(), Vec::new()],
            view_previous: view,
            view_current: view,
            fog_previous: Vec::new(),
            fog_current: Vec::new(),
            lighting_previous: Vec::new(),
            lighting_current: Vec::new(),
            time_previous: 0.0,
            time_current: 0.0,
            real_time_previous: 0.0,
            real_time_current: 0.0,
            bloom_previous: Bloom::OFF,
            bloom_current: Bloom::OFF,
            finish_previous: Finish::DEFAULT,
            finish_current: Finish::DEFAULT,
            depth_blur_previous: None,
            depth_blur_current: None,
            wind_previous: Wind::DEFAULT,
            wind_current: Wind::DEFAULT,
            motion_previous: MotionBlur::OFF,
            motion_current: MotionBlur::OFF,
            screen_flash_previous: ScreenFlash::OFF,
            screen_flash_current: ScreenFlash::OFF,
            gi_layers: Vec::new(),
            sorting: Vec::new(),
            object_motion_only: false,
            #[cfg(feature = "debug-view")]
            debug: Vec::new(),
        }
    }
}

impl Scene {
    /// An empty scene viewing world (0, 0) at zoom 1.
    pub fn new() -> Self {
        Self::default()
    }

    /// The debug overlay's shapes, in world units (track A; [`crate::debug`]): kept, and carried
    /// in every frame, until set again; an empty list draws nothing. Not interpolated: a game
    /// sets the shapes of each step.
    #[cfg(feature = "debug-view")]
    pub fn set_debug(&mut self, shapes: Vec<crate::debug::DebugShape>) {
        self.debug = shapes;
    }

    /// Adds a node to `pass`, after its siblings. A parent must be a live node in the same
    /// pass. A new node starts where it is, without blending in.
    pub fn add(
        &mut self,
        pass: Pass,
        parent: Option<NodeId>,
        layer: i32,
        visual: Visual,
        transform: Transform,
    ) -> NodeId {
        if let Some(p) = parent {
            let parent_pass = self.nodes.get(p).expect("the parent node is gone").pass;
            assert_eq!(parent_pass, pass, "a child must be in its parent's pass");
        }
        let node = Node {
            pass,
            parent,
            children: Vec::new(),
            layer,
            visual,
            visible: true,
            lit: 1.0,
            sway: None,
            gi: None,
            outline: None,
            glow: None,
            gloss: None,
            response: None,
            previous: transform,
            current: transform,
            z_previous: None,
            z_current: None,
            sort_root: None,
            clock: None,
            flash: None,
            draw_order: None,
            opaque: None,
            trail: None,
            history: std::collections::VecDeque::new(),
            smear: None,
            ground: None,
        };
        let handle = self.nodes.spawn(node);
        match parent {
            Some(p) => self.nodes.get_mut(p).unwrap().children.push(handle),
            None => self.roots[pass.index()].push(handle),
        }
        handle
    }

    fn update(&mut self, handle: NodeId, change: impl FnOnce(&mut Node)) -> bool {
        match self.nodes.get_mut(handle) {
            Some(node) => {
                change(node);
                true
            }
            None => false,
        }
    }

    /// The node's new transform, blended from the previous step's.
    pub fn set_transform(&mut self, handle: NodeId, transform: Transform) -> bool {
        self.update(handle, |n| n.current = transform)
    }

    /// The node's new transform, without blending. Its trail forgets where it was.
    pub fn teleport(&mut self, handle: NodeId, transform: Transform) -> bool {
        self.update(handle, |n| {
            n.current = transform;
            n.previous = transform;
            n.history.clear();
        })
    }

    /// The node's smear (`DECISIONS.md`, "3c step 5, ribbons, trails and smears"; checked by
    /// [`crate::smear::Smear::check`]), none for none: a sprite stretched along its motion, or an
    /// artist frame above a speed ([`crate::smear::smeared`]). Other visuals ignore it. Ok(false)
    /// for a removed node; a bad smear changes nothing.
    pub fn set_smear(
        &mut self,
        handle: NodeId,
        smear: Option<crate::smear::Smear>,
    ) -> Result<bool, String> {
        if let Some(s) = &smear {
            s.check()?;
        }
        Ok(self.update(handle, |n| n.smear = smear))
    }

    /// The node's trail (`DECISIONS.md`, "3c step 5, ribbons, trails and smears"; checked by
    /// [`crate::trail::Trail::check`]), none for none. Setting it starts its history afresh; from
    /// then on each [`Scene::begin_step`] records where its trailed point was. A trailed group
    /// draws its trail alone. Ok(false) for a removed node; a bad trail changes nothing.
    pub fn set_trail(
        &mut self,
        handle: NodeId,
        trail: Option<crate::trail::Trail>,
    ) -> Result<bool, String> {
        if let Some(t) = &trail {
            t.check()?;
        }
        Ok(self.update(handle, |n| {
            n.trail = trail;
            n.history.clear();
        }))
    }

    /// Where `handle`'s trailed point is at the current step, in its pass's space, and its
    /// clock's time then: its own clock or the nearest above it.
    fn trail_sample(&self, handle: NodeId, offset: (f64, f64)) -> (f64, (f64, f64)) {
        let mut matrix = Affine::IDENTITY;
        let mut clock = None;
        let mut up = Some(handle);
        while let Some(h) = up {
            let n = self.nodes.get(h).expect("tree links stay valid");
            matrix = n.current.matrix().then_local(matrix);
            clock = clock.or(n.clock);
            up = n.parent;
        }
        let time = match clock.unwrap_or(Clock::Scaled) {
            Clock::Scaled => self.time_current,
            Clock::Real => self.real_time_current,
        };
        (time, matrix.apply(offset))
    }

    /// The node's ground (track G, M5 step 6; checked by [`crate::ground::Ground::check`]), none
    /// for none: a textured floor in perspective, drawn in the node's layer and tree order (or by
    /// its key in a sorted layer). The node's transform doesn't move it, and a ground node draws
    /// only its ground. World nodes only: a screen node's is refused. Ok(false) for a removed
    /// node; a bad ground changes nothing.
    pub fn set_ground(
        &mut self,
        handle: NodeId,
        ground: Option<crate::ground::Ground>,
    ) -> Result<bool, String> {
        if let Some(g) = &ground {
            g.check()?;
            if self
                .nodes
                .get(handle)
                .is_some_and(|n| n.pass == Pass::Screen)
            {
                return Err("a ground draws in the world pass only".into());
            }
        }
        Ok(self.update(handle, |n| n.ground = ground))
    }

    pub fn set_visual(&mut self, handle: NodeId, visual: Visual) -> bool {
        self.update(handle, |n| n.visual = visual)
    }

    pub fn set_layer(&mut self, handle: NodeId, layer: i32) -> bool {
        self.update(handle, |n| n.layer = layer)
    }

    /// How much light and ambient change the node where its layer is lit: 0 (emissive) to 1
    /// (the default). Clamped to 0 to 1; NaN counts as 1.
    pub fn set_lit(&mut self, handle: NodeId, lit: f32) -> bool {
        let lit = if lit.is_nan() {
            1.0
        } else {
            lit.clamp(0.0, 1.0)
        };
        self.update(handle, |n| n.lit = lit)
    }

    /// The node's clock (`DECISIONS.md`, "3c step 1b"): which time it and its subtree animate
    /// by, until a node below sets its own. None inherits its parent's; a root's default is
    /// [`Clock::Scaled`]. False for a stale handle.
    pub fn set_clock(&mut self, handle: NodeId, clock: Option<Clock>) -> bool {
        self.update(handle, |n| n.clock = clock)
    }

    /// The node's flash (`DECISIONS.md`, "3c step 2, flash", checked by [`Flash::check`]): it
    /// and its subtree draw mixed toward the flash colour, until a node below sets its own (a
    /// child unflashed under a flashing parent sets amount 0). None inherits its parent's.
    /// Ok(false) for a stale handle; a bad flash changes nothing.
    pub fn set_flash(&mut self, handle: NodeId, flash: Option<Flash>) -> Result<bool, String> {
        if let Some(f) = flash {
            f.check()?;
        }
        Ok(self.update(handle, |n| n.flash = flash))
    }

    /// Sets or clears a node's GI override (checked by [`crate::gi::GiNode::check`]; none
    /// follows its layer). Ok(false) for a stale handle.
    pub fn set_gi(
        &mut self,
        handle: NodeId,
        gi: Option<crate::gi::GiNode>,
    ) -> Result<bool, String> {
        if let Some(gi) = gi {
            gi.check()?;
        }
        Ok(self.update(handle, |n| n.gi = gi))
    }

    /// Sets or clears a node's gloss (checked by [`crate::light::Gloss::check`]; none shows no
    /// highlight). Ok(false) for a stale handle.
    pub fn set_gloss(
        &mut self,
        handle: NodeId,
        gloss: Option<crate::light::Gloss>,
    ) -> Result<bool, String> {
        if let Some(gloss) = gloss {
            gloss.check()?;
        }
        Ok(self.update(handle, |n| n.gloss = gloss))
    }

    /// Sets or clears a node's light response (track O step 5; checked by
    /// [`crate::light::LightResponse::check`]): where light falls on its art, a sprite's colour
    /// shifts toward the response's. None reacts to nothing. Ok(false) for a stale handle.
    pub fn set_light_response(
        &mut self,
        handle: NodeId,
        response: Option<crate::light::LightResponse>,
    ) -> Result<bool, String> {
        if let Some(response) = response {
            response.check()?;
        }
        Ok(self.update(handle, |n| n.response = response))
    }

    /// Sets or clears a node's outline (checked by [`crate::halo::Outline::check`]); sprites and
    /// meshes draw one, other visuals don't. Ok(false) for a stale handle.
    pub fn set_outline(
        &mut self,
        handle: NodeId,
        outline: Option<crate::halo::Outline>,
    ) -> Result<bool, String> {
        if let Some(outline) = outline {
            outline.check()?;
        }
        Ok(self.update(handle, |n| n.outline = outline))
    }

    /// Sets or clears a node's glow (checked by [`crate::halo::Glow::check`]); sprites and meshes
    /// draw one, other visuals don't. Ok(false) for a stale handle.
    pub fn set_glow(
        &mut self,
        handle: NodeId,
        glow: Option<crate::halo::Glow>,
    ) -> Result<bool, String> {
        if let Some(glow) = glow {
            glow.check()?;
        }
        Ok(self.update(handle, |n| n.glow = glow))
    }

    /// Sets or clears a sprite node's sway (checked by [`Sway::check`]); other visuals don't
    /// sway. Ok(false) for a stale handle.
    pub fn set_sway(&mut self, handle: NodeId, sway: Option<Sway>) -> Result<bool, String> {
        if let Some(sway) = sway {
            sway.check()?;
        }
        Ok(self.update(handle, |n| n.sway = sway))
    }

    /// The wind every sway swings in ([`Wind::DEFAULT`] unless set).
    pub fn wind(&self) -> Wind {
        self.wind_current
    }

    /// New wind (checked by [`Wind::check`]), blended from the previous step's.
    pub fn set_wind(&mut self, wind: Wind) -> Result<(), String> {
        wind.check()?;
        self.wind_current = wind;
        Ok(())
    }

    /// New wind, without blending.
    pub fn teleport_wind(&mut self, wind: Wind) -> Result<(), String> {
        self.set_wind(wind)?;
        self.wind_previous = wind;
        Ok(())
    }

    /// The node's new Z (none clears it), blended from the previous step's like a transform; it
    /// adds down the tree, and is a sorted layer's key where set ([`crate::sort`]). Z must be
    /// finite. Ok(false) for a stale handle.
    pub fn set_z(&mut self, handle: NodeId, z: Option<f64>) -> Result<bool, String> {
        check_z(z)?;
        Ok(self.update(handle, |n| n.z_current = z))
    }

    /// The node's new Z, without blending.
    pub fn teleport_z(&mut self, handle: NodeId, z: Option<f64>) -> Result<bool, String> {
        check_z(z)?;
        Ok(self.update(handle, |n| {
            n.z_current = z;
            n.z_previous = z;
        }))
    }

    /// Marks or unmarks the node as a sort root ([`crate::sort`]): its whole subtree sorts at its
    /// key, in tree order inside. Root nodes are sort roots until unmarked; other nodes aren't
    /// until marked.
    pub fn set_sort_root(&mut self, handle: NodeId, sort_root: bool) -> bool {
        self.update(handle, |n| n.sort_root = Some(sort_root))
    }

    /// The node's draw order inside its sort-root unit (`DECISIONS.md`, "3c-A step 3, slot draw
    /// order"): items inside one unit draw by draw order, then tree order; none inherits its
    /// parent's inside the unit (0 at the unit's top). Units keep their place against each other.
    /// A rig gives each slot's attachments its slot index.
    pub fn set_draw_order(&mut self, handle: NodeId, order: Option<i32>) -> bool {
        self.update(handle, |n| n.draw_order = order)
    }

    /// Marks a sprite or mesh to write depth in a depth pass (M4 step 8; [`Opaque`]), or unmarks it
    /// (`None`). Only a group with [`crate::groups::LayerGroup::depth_pass`] uses it. Not
    /// inherited. False for a stale handle, or for marking anything but a sprite or mesh.
    pub fn set_opaque(&mut self, handle: NodeId, opaque: Option<Opaque>) -> bool {
        let markable = self
            .nodes
            .get(handle)
            .is_some_and(|n| matches!(n.visual, Visual::Sprite(_) | Visual::Mesh { .. }));
        if opaque.is_some() && !markable {
            return false;
        }
        self.update(handle, |n| n.opaque = opaque)
    }

    /// The world's sorted layer ranges, in layer order.
    pub fn sorting(&self) -> &[LayerSort] {
        &self.sorting
    }

    /// The world's new sorted layer ranges (checked and ordered by [`sort::validate`]), not
    /// blended. A bad range leaves the sorting unchanged.
    pub fn set_sorting(&mut self, sorts: Vec<LayerSort>) -> Result<(), String> {
        self.sorting = sort::validate(&sorts)?;
        Ok(())
    }

    /// Hides or shows the node and its subtree.
    pub fn set_visible(&mut self, handle: NodeId, visible: bool) -> bool {
        self.update(handle, |n| n.visible = visible)
    }

    /// Removes the node and its subtree.
    pub fn remove(&mut self, handle: NodeId) -> bool {
        let Some(node) = self.nodes.get(handle) else {
            return false;
        };
        let siblings = match node.parent {
            Some(p) => &mut self.nodes.get_mut(p).unwrap().children,
            None => &mut self.roots[node.pass.index()],
        };
        siblings.retain(|&h| h != handle);
        let mut doomed = vec![handle];
        while let Some(h) = doomed.pop() {
            if let Some(node) = self.nodes.despawn(h) {
                doomed.extend(node.children);
            }
        }
        true
    }

    pub fn contains(&self, handle: NodeId) -> bool {
        self.nodes.contains(handle)
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Starts a simulation step: every node's (and the view's) current transform becomes its
    /// previous one, to blend from.
    pub fn begin_step(&mut self) {
        // Each trailed node's place as the last step left it (`DECISIONS.md`, "3c step 5,
        // ribbons, trails and smears").
        let trailed: Vec<(NodeId, (f64, f64))> = self
            .nodes
            .iter_mut()
            .filter_map(|(h, n)| n.trail.map(|t| (h, t.offset)))
            .collect();
        for (h, offset) in trailed {
            let (time, at) = self.trail_sample(h, offset);
            let n = self.nodes.get_mut(h).expect("just found");
            crate::trail::record(&mut n.history, time, at);
        }
        for (_, node) in self.nodes.iter_mut() {
            node.previous = node.current;
            node.z_previous = node.z_current;
        }
        self.view_previous = self.view_current;
        self.fog_previous.clone_from(&self.fog_current);
        self.lighting_previous.clone_from(&self.lighting_current);
        self.time_previous = self.time_current;
        self.real_time_previous = self.real_time_current;
        self.bloom_previous = self.bloom_current;
        self.finish_previous = self.finish_current;
        self.depth_blur_previous = self.depth_blur_current;
        self.wind_previous = self.wind_current;
        self.motion_previous = self.motion_current;
        self.screen_flash_previous = self.screen_flash_current;
    }

    /// The world pass's new view, blended from the previous step's.
    pub fn set_view(&mut self, view: View) {
        self.view_current = view;
    }

    /// The world pass's new view, without blending.
    pub fn teleport_view(&mut self, view: View) {
        self.view_current = view;
        self.view_previous = view;
    }

    /// The world's fog ranges, back to front.
    pub fn fog(&self) -> &[FogRange] {
        &self.fog_current
    }

    /// The world's new fog ranges (checked and sorted by [`fog::validate`]), blended from the
    /// previous step's when they cover the same layers. A bad range leaves the fog unchanged.
    pub fn set_fog(&mut self, ranges: Vec<FogRange>) -> Result<(), String> {
        self.fog_current = fog::validate(&ranges)?;
        Ok(())
    }

    /// The world's new fog ranges, without blending.
    pub fn teleport_fog(&mut self, ranges: Vec<FogRange>) -> Result<(), String> {
        self.set_fog(ranges)?;
        self.fog_previous.clone_from(&self.fog_current);
        Ok(())
    }

    /// The world's GI layer ranges, back to front.
    pub fn gi_layers(&self) -> &[crate::gi::GiLayers] {
        &self.gi_layers
    }

    /// The world's new GI layer ranges (checked and sorted by [`crate::gi::internal::validate`]), not
    /// blended: a layer occludes or it doesn't. A bad range leaves them unchanged.
    pub fn set_gi_layers(&mut self, ranges: Vec<crate::gi::GiLayers>) -> Result<(), String> {
        self.gi_layers = crate::gi::internal::validate(&ranges)?;
        Ok(())
    }

    /// The world's ambient light ranges, back to front.
    pub fn lighting(&self) -> &[LightRange] {
        &self.lighting_current
    }

    /// The world's new ambient light ranges (checked and sorted by
    /// [`crate::light::validate`]), blended from the previous step's when they cover the same
    /// layers. A bad range leaves the lighting unchanged.
    pub fn set_lighting(&mut self, ranges: Vec<LightRange>) -> Result<(), String> {
        self.lighting_current = crate::light::validate(&ranges)?;
        Ok(())
    }

    /// The world's new ambient light ranges, without blending.
    pub fn teleport_lighting(&mut self, ranges: Vec<LightRange>) -> Result<(), String> {
        self.set_lighting(ranges)?;
        self.lighting_previous.clone_from(&self.lighting_current);
        Ok(())
    }

    /// The scene's time in seconds (usually the simulation's), blended from the previous
    /// step's.
    pub fn set_time(&mut self, seconds: f64) {
        self.time_current = seconds;
    }

    /// The scene's time, without blending.
    pub fn teleport_time(&mut self, seconds: f64) {
        self.time_current = seconds;
        self.time_previous = seconds;
    }

    /// The scene's real time in seconds (usually a scaled clock's real time), blended from the
    /// previous step's: what nodes on [`Clock::Real`] animate by.
    pub fn set_real_time(&mut self, seconds: f64) {
        self.real_time_current = seconds;
    }

    /// The scene's real time, without blending.
    pub fn teleport_real_time(&mut self, seconds: f64) {
        self.real_time_current = seconds;
        self.real_time_previous = seconds;
    }

    /// The screen flash (checked by [`ScreenFlash::check`]; off unless set), blended from the
    /// previous step's. A bad flash changes nothing.
    pub fn set_screen_flash(&mut self, flash: ScreenFlash) -> Result<(), String> {
        flash.check()?;
        self.screen_flash_current = flash;
        Ok(())
    }

    /// The screen flash, without blending.
    pub fn teleport_screen_flash(&mut self, flash: ScreenFlash) -> Result<(), String> {
        self.set_screen_flash(flash)?;
        self.screen_flash_previous = flash;
        Ok(())
    }

    /// The screen flash as set this step.
    pub fn screen_flash(&self) -> ScreenFlash {
        self.screen_flash_current
    }

    /// The bloom settings (off unless set).
    pub fn bloom(&self) -> Bloom {
        self.bloom_current
    }

    /// New bloom settings (checked by [`Bloom::check`]), blended from the previous step's (the
    /// mips cut). Bad settings leave the bloom unchanged.
    pub fn set_bloom(&mut self, bloom: Bloom) -> Result<(), String> {
        bloom.check()?;
        self.bloom_current = bloom;
        Ok(())
    }

    /// New bloom settings, without blending.
    pub fn teleport_bloom(&mut self, bloom: Bloom) -> Result<(), String> {
        self.set_bloom(bloom)?;
        self.bloom_previous = bloom;
        Ok(())
    }

    /// Object-only motion blur (track G, M5-Q13 B; a scene setting, off by default): with it on,
    /// both steps are seen through the current step's view, so the camera's turn, walk or pan
    /// adds no motion and only things that move blur. Not blended.
    pub fn set_object_motion_only(&mut self, on: bool) {
        self.object_motion_only = on;
    }

    /// Whether only objects' motion blurs ([`Scene::set_object_motion_only`]).
    pub fn object_motion_only(&self) -> bool {
        self.object_motion_only
    }

    /// The motion blur settings (off unless set; native tier only).
    pub fn motion_blur(&self) -> MotionBlur {
        self.motion_current
    }

    /// New motion blur settings (checked by [`MotionBlur::check`]), blended from the previous
    /// step's (the samples cut).
    pub fn set_motion_blur(&mut self, blur: MotionBlur) -> Result<(), String> {
        blur.check()?;
        self.motion_current = blur;
        Ok(())
    }

    /// New motion blur settings, without blending.
    pub fn teleport_motion_blur(&mut self, blur: MotionBlur) -> Result<(), String> {
        self.set_motion_blur(blur)?;
        self.motion_previous = blur;
        Ok(())
    }

    /// The final pass's settings ([`Finish::DEFAULT`] unless set).
    pub fn finish(&self) -> Finish {
        self.finish_current
    }

    /// New final-pass settings (checked by [`Finish::check`]), blended from the previous
    /// step's. Bad settings leave the finish unchanged.
    pub fn set_finish(&mut self, finish: Finish) -> Result<(), String> {
        finish.check()?;
        self.finish_current = finish;
        Ok(())
    }

    /// New final-pass settings, without blending.
    pub fn teleport_finish(&mut self, finish: Finish) -> Result<(), String> {
        self.set_finish(finish)?;
        self.finish_previous = finish;
        Ok(())
    }

    /// The group blur from depth ([`crate::groups::DepthBlur`]; M4 step 7), none unless set.
    pub fn depth_blur(&self) -> Option<crate::groups::DepthBlur> {
        self.depth_blur_current
    }

    /// Sets or clears group blur from depth (checked by [`crate::groups::DepthBlur::check`]),
    /// blended from the previous step's; turning it on or off fades by its aperture. Bad settings
    /// leave it unchanged.
    pub fn set_depth_blur(&mut self, blur: Option<crate::groups::DepthBlur>) -> Result<(), String> {
        if let Some(b) = blur {
            b.check()?;
        }
        self.depth_blur_current = blur;
        Ok(())
    }

    /// [`Self::set_depth_blur`] without blending.
    pub fn teleport_depth_blur(
        &mut self,
        blur: Option<crate::groups::DepthBlur>,
    ) -> Result<(), String> {
        self.set_depth_blur(blur)?;
        self.depth_blur_previous = blur;
        Ok(())
    }

    /// A burst emitter node's ancestor emitters, nearest first, up to and including the first
    /// that isn't a burst; empty when `node` isn't a burst, or a node above it before that isn't
    /// an emitter (the chain is broken, and batching skips it). The walk stops one past
    /// [`crate::particles::MAX_DEPTH`], so an over-deep chain fails its plan.
    fn burst_ancestors(&self, node: &Node) -> Vec<crate::particles::Emitter> {
        let Visual::Particles(e) = node.visual else {
            return Vec::new();
        };
        if e.burst.is_none() {
            return Vec::new();
        }
        let mut ancestors = Vec::new();
        let mut up = node.parent;
        while let Some(handle) = up {
            let Some(parent) = self.nodes.get(handle) else {
                break;
            };
            let Visual::Particles(p) = parent.visual else {
                return Vec::new();
            };
            ancestors.push(p);
            if p.burst.is_none() || ancestors.len() > crate::particles::MAX_DEPTH {
                return ancestors;
            }
            up = parent.parent;
        }
        // Bursts all the way up, with no emitter of its own at the top.
        Vec::new()
    }

    fn pass_frame(
        &self,
        pass: Pass,
        view: Affine,
        views: (Affine, Affine),
        alpha: f64,
        times: (f64, f64),
        eye: Option<(crate::first_person::Eye, (f64, f64))>,
    ) -> PassFrame {
        let (fog, lighting, wind, gi_layers) = match pass {
            Pass::World => (
                fog::blend(&self.fog_previous, &self.fog_current, alpha),
                ramp::blend(&self.lighting_previous, &self.lighting_current, alpha),
                Wind::lerp(&self.wind_previous, &self.wind_current, alpha),
                self.gi_layers.clone(),
            ),
            Pass::Screen => (Vec::new(), Vec::new(), Wind::DEFAULT, Vec::new()),
        };
        let mut items = Vec::new();
        // Each item's sort point: the outermost sort root's above it, or its own.
        let mut points: Vec<SortPoint> = Vec::new();
        // Depth-first, parents before children, in insertion order.
        // Each node's parent's transform interpolated, at the previous step and at the current,
        // its parent's Z down the tree, the outermost sort root's point above it, and what it
        // inherits (its parent's clock and flash).
        let identity = (Affine::IDENTITY, Affine::IDENTITY, Affine::IDENTITY);
        type Zs = (Option<f64>, Option<f64>, Option<f64>);
        // Each entry's unit (`DECISIONS.md`, "3c-A step 3, slot draw order"): the index of the
        // outermost sort root above it, in the order units are met, and the draw order it inherits
        // inside that unit.
        type Entry = (
            NodeId,
            (Affine, Affine, Affine),
            Zs,
            Option<SortPoint>,
            (Clock, Option<Flash>),
            (Option<usize>, i32),
        );
        let mut units = 0usize;
        let mut orders: Vec<(usize, i32)> = Vec::new();
        let mut stack: Vec<Entry> = self.roots[pass.index()]
            .iter()
            .rev()
            .map(|&h| {
                let inherited = (Clock::Scaled, None);
                (h, identity, (None, None, None), None, inherited, (None, 0))
            })
            .collect();
        while let Some((
            handle,
            (parent, parent_previous, parent_current),
            parent_zs,
            unit,
            (parent_clock, parent_flash),
            (parent_unit, parent_order),
        )) = stack.pop()
        {
            let node = self.nodes.get(handle).expect("tree links stay valid");
            if !node.visible {
                continue;
            }
            let clock = node.clock.unwrap_or(parent_clock);
            let flash = node.flash.or(parent_flash);
            let local = Transform::lerp(&node.previous, &node.current, alpha);
            let transform = parent.then_local(local.matrix());
            let previous = parent_previous.then_local(node.previous.matrix());
            let current = parent_current.then_local(node.current.matrix());
            let z = add_z(parent_zs.0, node.z(alpha));
            let zs = (
                z,
                add_z(parent_zs.1, node.z(0.0)),
                add_z(parent_zs.2, node.z(1.0)),
            );
            let point = (z, (transform.m[4], transform.m[5]));
            let sort_root = node.sort_root.unwrap_or(node.parent.is_none());
            let unit = unit.or(if sort_root { Some(point) } else { None });
            // Its sort-root unit and its draw order inside it (inherited there, else its own or 0).
            let unit_id = parent_unit.or_else(|| {
                sort_root.then(|| {
                    units += 1;
                    units - 1
                })
            });
            let order = node.draw_order.unwrap_or(if parent_unit.is_some() {
                parent_order
            } else {
                0
            });
            // Groups draw nothing, and the screen pass is never lit or bent.
            let world_only = matches!(
                node.visual,
                Visual::Light(_) | Visual::Distortion(_) | Visual::Water(_) | Visual::Shaft(_)
            );
            let light = world_only && pass == Pass::Screen;
            // Its velocity over the last step, on its clock (`DECISIONS.md`, "3c step 5,
            // ribbons, trails and smears").
            let step = match clock {
                Clock::Scaled => self.time_current - self.time_previous,
                Clock::Real => self.real_time_current - self.real_time_previous,
            };
            let velocity = if step > 0.0 {
                (
                    (current.m[4] - previous.m[4]) / step,
                    (current.m[5] - previous.m[5]) / step,
                )
            } else {
                (0.0, 0.0)
            };
            let now = match clock {
                Clock::Scaled => times.0,
                Clock::Real => times.1,
            };
            // Its trail's points, head first, the head where it is now (`DECISIONS.md`, "3c step
            // 5, ribbons, trails and smears"); none with fewer than two.
            let trail = node.trail.and_then(|t| {
                let head = transform.apply(t.offset);
                let points = crate::trail::trail_points(&t, &node.history, now, head);
                (!points.is_empty()).then_some(TrailDraw { trail: t, points })
            });
            // Its ground, seen through views the frame fills in (track G, M5 step 6).
            let ground = node.ground.map(|ground| crate::ground::GroundDraw {
                ground,
                views: [View::new((0.0, 0.0), 1.0); 3],
            });
            if (node.visual != Visual::Group || trail.is_some() || ground.is_some()) && !light {
                // A burst emitter draws from its ancestor emitters' particles, in its parent's
                // space (`DECISIONS.md`, "3c step 3, sub-emitters").
                let ancestors = self.burst_ancestors(node);
                let (drawn, drawn_previous, drawn_current) = if ancestors.is_empty() {
                    (transform, previous, current)
                } else {
                    (parent, parent_previous, parent_current)
                };
                items.push(DrawItem {
                    node: handle,
                    layer: node.layer,
                    transform: drawn,
                    previous: drawn_previous,
                    current: drawn_current,
                    ancestors,
                    visual: node.visual,
                    lit: node.lit,
                    sway: node.sway,
                    gi: node.gi,
                    outline: node.outline,
                    glow: node.glow,
                    gloss: node.gloss,
                    response: node.response,
                    z,
                    z_previous: zs.1,
                    z_current: zs.2,
                    depth: z,
                    time: now,
                    flash,
                    trail,
                    velocity,
                    smear: node.smear.clone(),
                    sim: None,
                    opaque: node.opaque,
                    sort_key: None,
                    sort_axis: None,
                    ground,
                });
                points.push(unit.unwrap_or(point));
                // An item outside any sort root is a unit of its own.
                let own = unit_id.unwrap_or_else(|| {
                    units += 1;
                    units - 1
                });
                orders.push((own, order));
            }
            let chain = (transform, previous, current);
            stack.extend(
                node.children
                    .iter()
                    .rev()
                    .map(|&h| (h, chain, zs, unit, (clock, flash), (unit_id, order))),
            );
        }
        if pass == Pass::World && !self.sorting.is_empty() {
            // By layer, then a sorted layer's keys from the biggest (farthest); stable, so equal
            // keys and unsorted layers keep tree order. Adding 0 makes -0 a plain 0, so the two
            // tie.
            // Inside a key, by unit then draw order (`DECISIONS.md`, "3c-A step 3, slot draw
            // order"); a unit's items share its key.
            let mut keyed: Vec<(f64, (usize, i32), DrawItem)> = items
                .into_iter()
                .zip(points)
                .zip(orders)
                .map(|((item, (z, origin)), order)| {
                    // A view-depth layer under an eye keys by view depth (M5 step 2).
                    let key = sort::sort_at(&self.sorting, item.layer).map_or(0.0, |s| {
                        match (s.view_depth, eye) {
                            (true, Some((eye, center))) => {
                                crate::first_person::view_depth_key(&eye, center, z, origin) + 0.0
                            }
                            _ => sort::key(s.axis, z, origin) + 0.0,
                        }
                    });
                    let mut item = item;
                    if let Some(s) = sort::sort_at(&self.sorting, item.layer) {
                        item.sort_key = Some(key);
                        item.sort_axis = Some(s.axis);
                    }
                    (key, order, item)
                })
                .collect();
            keyed.sort_by(|a, b| {
                a.2.layer
                    .cmp(&b.2.layer)
                    .then(b.0.total_cmp(&a.0))
                    .then(a.1.cmp(&b.1))
            });
            items = keyed.into_iter().map(|(_, _, item)| item).collect();
        } else {
            // By layer, then unit and draw order inside it; stable, so tree order otherwise.
            let mut ordered: Vec<((usize, i32), DrawItem)> =
                orders.into_iter().zip(items).collect();
            ordered.sort_by_key(|(order, item)| (item.layer, *order));
            items = ordered.into_iter().map(|(_, item)| item).collect();
        }
        PassFrame {
            view,
            views,
            items,
            fog,
            lighting,
            wind,
            gi_layers,
            gi_lit_fog: false,
        }
    }

    /// How lit `area` on `layer` is now, by which lights (track O step 2): one query through a
    /// [`crate::probe::LightProbe`] of the current step's frame, its layers split by `groups`
    /// (the renderer's). For many queries a step, make one probe and ask it.
    pub fn light_at(
        &self,
        groups: &[crate::groups::LayerGroup],
        layer: i32,
        area: crate::probe::LightArea,
    ) -> crate::probe::LightReading {
        // World items don't depend on the viewport.
        crate::probe::LightProbe::new(&self.frame(1.0, (1.0, 1.0)), groups).at(layer, area)
    }

    /// The frame to draw, `alpha` (0 to 1) of the way from the previous step to the current
    /// one, for a viewport of `viewport` logical pixels.
    pub fn frame(&self, alpha: f64, viewport: (f64, f64)) -> Frame {
        // The distance blends like the rest where both steps have one; one set this step with
        // none before holds over the whole step, as Z does.
        let distance = match (self.view_previous.distance, self.view_current.distance) {
            (Some(a), Some(b)) => Some(f64::lerp(&a, &b, alpha)),
            (_, current) => current,
        };
        let view = View {
            center: <(f64, f64)>::lerp(
                &self.view_previous.center,
                &self.view_current.center,
                alpha,
            ),
            zoom: f64::lerp(&self.view_previous.zoom, &self.view_current.zoom, alpha),
            distance,
            // The angles as set, blended straight: a game turning past a full turn sets the
            // next angle on from the last, or teleports the view.
            rotation: f64::lerp(
                &self.view_previous.rotation,
                &self.view_current.rotation,
                alpha,
            ),
            // The eye blends like the distance (yaw the short way round, M5 step 1).
            eye: match (self.view_previous.eye, self.view_current.eye) {
                (Some(a), Some(b)) => Some(crate::first_person::Eye::lerp(&a, &b, alpha)),
                (_, current) => current,
            },
        };
        let time = f64::lerp(&self.time_previous, &self.time_current, alpha);
        let real_time = f64::lerp(&self.real_time_previous, &self.real_time_current, alpha);
        // The step views motion is measured through: with object-only motion, the current one at
        // both steps (M5 step 8).
        let previous = if self.object_motion_only {
            self.view_current
        } else {
            self.view_previous
        };
        let mut world = self.pass_frame(
            Pass::World,
            view.matrix(viewport),
            (
                previous.matrix(viewport),
                self.view_current.matrix(viewport),
            ),
            alpha,
            (time, real_time),
            view.eye.map(|eye| (eye, view.center)),
        );
        // Grounds see the world through the views themselves, not their flat maps (M5 step 6).
        for ground in world.items.iter_mut().filter_map(|i| i.ground.as_mut()) {
            ground.views = [view, previous, self.view_current];
        }
        Frame {
            world,
            screen: self.pass_frame(
                Pass::Screen,
                Affine::IDENTITY,
                (Affine::IDENTITY, Affine::IDENTITY),
                alpha,
                (time, real_time),
                None,
            ),
            view,
            views: (previous, self.view_current),
            time,
            real_time,
            bloom: Bloom::lerp(&self.bloom_previous, &self.bloom_current, alpha),
            finish: Finish::lerp(&self.finish_previous, &self.finish_current, alpha),
            motion_blur: MotionBlur::lerp(&self.motion_previous, &self.motion_current, alpha),
            screen_flash: ScreenFlash::lerp(
                &self.screen_flash_previous,
                &self.screen_flash_current,
                alpha,
            ),
            depth_blur: crate::groups::DepthBlur::lerp(
                self.depth_blur_previous,
                self.depth_blur_current,
                alpha,
            ),
            #[cfg(feature = "debug-view")]
            debug: self.debug.clone(),
        }
    }
}

#[cfg(test)]
mod node_store_tests {
    use super::{NodeId, Nodes};

    #[test]
    fn a_removed_node_s_id_stays_stale_after_its_slot_is_reused() {
        let mut nodes = Nodes::default();
        let a = nodes.spawn('a');
        assert_eq!(nodes.despawn(a), Some('a'));
        let b = nodes.spawn('b');
        assert_eq!(b.index(), a.index(), "the freed slot is reused");
        assert!(!nodes.contains(a));
        assert_eq!(nodes.get(b), Some(&'b'));
        assert_eq!(nodes.len(), 1);
    }

    #[test]
    fn a_slot_at_the_last_generation_is_retired_not_reused() {
        let mut nodes = Nodes::default();
        let a = nodes.spawn(1);
        nodes.slots[0].0 = u32::MAX;
        let a = NodeId {
            generation: u32::MAX,
            ..a
        };
        assert_eq!(nodes.despawn(a), Some(1));
        let b = nodes.spawn(2);
        assert_eq!(b.index(), 1, "slot 0 is retired");
        assert!(!nodes.is_empty() && nodes.get(a).is_none());
    }
}
