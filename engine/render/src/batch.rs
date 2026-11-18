//! Batching (`DECISIONS.md`, "Sprites and atlases" and "Shapes"): a [`Frame`] becomes instances
//! in draw order (the world pass, then the screen pass), with one instanced draw per run of
//! consecutive sprites on the same atlas page, or of the same mesh at the same zoom bucket.
//!
//! Each instance is a 2×3 affine (computed in f64, stored as f32), a UV rectangle, a linear
//! premultiplied tint, its layer's fog ([`crate::fog`]) and its lighting ([`crate::light`]): the
//! layer's ambient and the node's lit amount. For a sprite the affine maps the unit quad to
//! logical viewport pixels; for a mesh it maps the shape's own units to them, and the UVs are
//! unused. The fog's heights are mapped into logical viewport pixels through the pass's view,
//! which never rotates (a [`crate::scene::View`] has a center and a zoom).
//!
//! Text goes in its own instances ([`TextInstance`]), one per drawn glyph, and its draws
//! ([`Source::Font`]) index those. A text with a shadow draws all its shadow glyphs first.
//!
//! Lights (`Visual::Light`) go in their own draws ([`Batches::light_draws`]), for the light
//! buffer: point lights as [`LightInstance`]s, shape lights as sprite and mesh instances with
//! their tint and no fog or lighting, and light rays as [`RayInstance`]s. Rays drawn in the
//! scene (`Visual::Ray`) are item draws. Lights or rays that fail their check are skipped and
//! counted. (The scene leaves lights out of the screen pass.)
//!
//! Swaying sprites ([`crate::sway`]) carry their free end's shift and draw apart
//! ([`Source::SwayPage`]), as strips. Distortion nodes ([`crate::distortion`]) go in their own
//! draws ([`Batches::distortion_draws`]) for their group's offset buffer.
//!
//! A sprite or mesh with an outline or glow ([`crate::halo`]) draws a [`HaloInstance`] just
//! before itself ([`Source::Halo`]), and a copy of its own instance, with its halo's id in the
//! tint, goes in the mask ([`Batches::mask_draws`]) that measures distance from silhouettes. A
//! swaying sprite draws neither yet.

use crate::color::Color;
use crate::distortion::{Distortion, DistortionInstance};
use crate::fog::{Fog, fog_at};
use crate::light::{Light, PointLight, Ray, ambient_at};
use crate::scene::{DrawItem, Frame, MeshId, PassFrame, Sprite, TextId, TextureId, Visual};
use crate::shapes::bucket;
use crate::sway::{FreeEnd, shift};
use crate::text::TextLayout;
use crate::transform::Affine;
use std::ops::Range;

/// A projective ground (track G, M5 step 6) as the GPU draws it, on [`Source::Ground`] draws.
pub use crate::ground::{GROUND_INSTANCE_BYTES, GroundInstance};

/// The size of one instance in the vertex buffer (WebGL2 allows strides up to 255).
pub const INSTANCE_BYTES: u64 = 184;

/// One sprite or mesh as the GPU draws it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Instance {
    /// `[a, b, c, d, e, f]`: the point (x, y) lands on (a x + c y + e, b x + d y + f) in
    /// logical viewport pixels.
    pub affine: [f32; 6],
    /// A sprite's page UVs at its top-left and bottom-right corners.
    pub uv: [f32; 4],
    /// Linear, premultiplied.
    pub tint: [f32; 4],
    /// The fog's color and desaturation (all 0 without fog).
    pub fog: [f32; 4],
    /// The fog's two heights in logical viewport pixels and its amounts there.
    pub fog_ramp: [f32; 4],
    /// The layer's ambient color and the node's lit amount (all 0 where unlit).
    pub light: [f32; 4],
    /// A swaying sprite's free-end shift (over its width), stiffness, segments, and 1 if its
    /// top is free (all 0 without sway).
    pub sway: [f32; 4],
    /// The step's motion in viewport pixels: the current step's affine less the previous
    /// step's ([`crate::motion`]); all 0 for still items, lights and the screen pass.
    pub motion: [f32; 6],
    /// The node's gloss ([`crate::light::Gloss`]): strength and sharpness; all 0 without.
    pub gloss: [f32; 2],
    /// The node's flash ([`crate::scene::Flash`]): its colour (linear, straight) and amount; all 0
    /// without.
    pub flash: [f32; 4],
    /// The node's light response ([`crate::light::LightResponse`], track O step 5): its colour
    /// (linear) and strength; all 0 without.
    pub response: [f32; 4],
}

impl Instance {
    /// The vertex-buffer bytes: every field in order, little-endian f32.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(INSTANCE_BYTES as usize);
        self.write(&mut bytes);
        bytes
    }

    pub(crate) fn write(&self, bytes: &mut Vec<u8>) {
        let fields = [
            &self.uv,
            &self.tint,
            &self.fog,
            &self.fog_ramp,
            &self.light,
            &self.sway,
            &self.motion[..4],
            &self.motion[4..],
            &self.gloss[..],
            &self.flash[..],
            &self.response[..],
        ];
        write_floats(
            bytes,
            self.affine.iter().chain(fields.into_iter().flatten()),
        );
    }
}

fn write_floats<'a>(bytes: &mut Vec<u8>, values: impl Iterator<Item = &'a f32>) {
    for v in values {
        bytes.extend(v.to_le_bytes());
    }
}

/// The size of one halo instance in the vertex buffer.
pub const HALO_INSTANCE_BYTES: u64 = 88;

/// A node's outline and glow ([`crate::halo`]) as the GPU draws them, over its quad.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct HaloInstance {
    /// The node's affine, as its own instance has it.
    pub affine: [f32; 6],
    /// What the affine maps to the node's extent: a sprite's unit quad, or a mesh's bounds in its
    /// own units (filled by the renderer, from [`Batches::halo_meshes`]), as min x, min y, max x,
    /// max y.
    pub bounds: [f32; 4],
    /// The outline's color, linear and premultiplied; 0 without one.
    pub outline: [f32; 4],
    /// The glow's color, linear and premultiplied; 0 without one.
    pub glow: [f32; 4],
    /// The halo's id in the mask (from 1), the outline's width and the glow's radius in logical
    /// viewport pixels (0 without), and 0.
    pub params: [f32; 4],
}

impl HaloInstance {
    /// The vertex-buffer bytes: every field in order, little-endian f32.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(HALO_INSTANCE_BYTES as usize);
        let fields = [&self.bounds, &self.outline, &self.glow, &self.params];
        write_floats(
            &mut bytes,
            self.affine.iter().chain(fields.into_iter().flatten()),
        );
        bytes
    }
}

/// The size of one text instance in the vertex buffer.
pub const TEXT_INSTANCE_BYTES: u64 = 152;

/// One glyph as the GPU draws it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextInstance {
    /// Maps the unit quad to logical viewport pixels, as for sprites.
    pub affine: [f32; 6],
    /// The glyph's page UVs (left, top, right, bottom).
    pub uv: [f32; 4],
    /// Fill and outline colors, linear and premultiplied (the fill is clear for a shadow).
    pub color: [f32; 4],
    pub outline: [f32; 4],
    /// The font's range in texels, screen pixels per texel, the outline width in texels and
    /// the blur in texels (0 for sharp).
    pub params: [f32; 4],
    /// The glyph's fog and lighting, as for sprites.
    pub fog: [f32; 4],
    pub fog_ramp: [f32; 4],
    pub light: [f32; 4],
    /// Its node's flash, as for sprites.
    pub flash: [f32; 4],
}

impl TextInstance {
    /// The vertex-buffer bytes: every field in order, little-endian f32.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(TEXT_INSTANCE_BYTES as usize);
        self.write(&mut bytes);
        bytes
    }

    pub(crate) fn write(&self, bytes: &mut Vec<u8>) {
        let fields = [
            &self.uv,
            &self.color,
            &self.outline,
            &self.params,
            &self.fog,
            &self.fog_ramp,
            &self.light,
            &self.flash,
        ];
        write_floats(
            bytes,
            self.affine.iter().chain(fields.into_iter().flatten()),
        );
    }
}

/// The size of one point light instance in the vertex buffer.
pub const LIGHT_INSTANCE_BYTES: u64 = 48;

/// One point or spot light as the GPU draws it, in logical viewport pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LightInstance {
    pub center: [f32; 2],
    pub radius: f32,
    pub core: f32,
    /// Linear, then the height toward the viewer in viewport pixels.
    pub color: [f32; 4],
    /// The direction (x, y), then the cosines of the outer and inner half-angles; a light
    /// without a cone has -2 and -1, so every direction is inside.
    pub cone: [f32; 4],
}

impl LightInstance {
    /// The vertex-buffer bytes: every field in order, little-endian f32.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(LIGHT_INSTANCE_BYTES as usize);
        self.write(&mut bytes);
        bytes
    }

    pub(crate) fn write(&self, bytes: &mut Vec<u8>) {
        let size = [self.radius, self.core];
        let fields = [&size[..], &self.color, &self.cone];
        write_floats(
            bytes,
            self.center.iter().chain(fields.into_iter().flatten()),
        );
    }
}

/// The size of one ray instance in the vertex buffer.
pub const RAY_INSTANCE_BYTES: u64 = 88;

/// One ray as the GPU draws it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RayInstance {
    /// Maps the unit square (x along the ray, y across it) to logical viewport pixels.
    pub affine: [f32; 6],
    /// Linear; alpha 0, but 1 for a light ray that is dust in GI's inject pass (M9).
    pub color: [f32; 4],
    /// The start and end widths over the wider one, the softness and the dust amount.
    pub shape: [f32; 4],
    /// Dust cells along and across the ray, how many cells it has scrolled, and its GI density.
    pub dust: [f32; 4],
    /// A light ray's layer's ambient (alpha 0), which lights it in a GI group as much as it sees
    /// the sky (M9); 0 for others.
    pub ambient: [f32; 4],
}

impl RayInstance {
    /// The vertex-buffer bytes: every field in order, little-endian f32.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(RAY_INSTANCE_BYTES as usize);
        self.write(&mut bytes);
        bytes
    }

    pub(crate) fn write(&self, bytes: &mut Vec<u8>) {
        let fields = [&self.color, &self.shape, &self.dust, &self.ambient];
        write_floats(
            bytes,
            self.affine.iter().chain(fields.into_iter().flatten()),
        );
    }
}

/// Where a texture lives: its page, its top-left texel there, and the page's size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub page: u32,
    pub origin: (f64, f64),
    pub page_size: (f64, f64),
    /// Whether the art's maps hold a normal and height. Its instances carry a negative lit amount,
    /// which is how the shader knows: −lit, or −(lit + 2) with a height map.
    pub normal: bool,
    pub height: bool,
    /// Whether its atlas samples nearest: pixel art, whose sprites snap to whole art pixels
    /// (`DECISIONS.md`, "3b-C step 2").
    pub nearest: bool,
}

/// Snapping for pixel art in one pass (`DECISIONS.md`, "3b-C step 2"): the pass's view, whose
/// world origin anchors the art-pixel grid, and the device pixels per logical viewport pixel
/// (0 where unknown: the grid is then not rounded to device pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snap {
    pub view: Affine,
    pub device_scale: f64,
}

/// `m` (a sprite's affine to logical viewport pixels, `texels` across and down its source)
/// with its corner moved to the nearest whole art pixel of `snap`'s grid: one fixed in the world,
/// so all pixel art shares it while the camera moves smoothly, with the grid's origin on a whole
/// device pixel. A rotated or sheared sprite, or one with no texels, is left as it is.
pub fn snap_to_art_pixels(m: [f64; 6], texels: (f64, f64), snap: Snap) -> [f64; 6] {
    if m[1] != 0.0 || m[2] != 0.0 || texels.0 <= 0.0 || texels.1 <= 0.0 {
        return m;
    }
    let art = (m[0] / texels.0, m[3] / texels.1);
    if art.0 == 0.0 || art.1 == 0.0 || !(art.0.is_finite() && art.1.is_finite()) {
        return m;
    }
    let origin = (snap.view.m[4], snap.view.m[5]);
    let device = |v: f64| {
        if snap.device_scale > 0.0 {
            (v * snap.device_scale).round() / snap.device_scale
        } else {
            v
        }
    };
    let mut out = m;
    out[4] = device(origin.0) + ((m[4] - origin.0) / art.0).round() * art.0;
    out[5] = device(origin.1) + ((m[5] - origin.1) / art.1).round() * art.1;
    out
}

/// What a draw binds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Sprites on an atlas page.
    Page(u32),
    /// A mesh tessellated for a zoom bucket ([`crate::shapes::bucket`]).
    Mesh { mesh: MeshId, bucket: i32 },
    /// Glyphs on a font page.
    Font(u32),
    /// Point and spot lights.
    Lights,
    /// Rays.
    Rays,
    /// Swaying sprites on an atlas page, drawn as strips.
    SwayPage(u32),
    /// Haze and ring distortions.
    Distort,
    /// Texture distortions on an atlas page.
    DistortPage(u32),
    /// Outlines and glows ([`Batches::halo_instances`]).
    Halo,
    /// Particle emitters ([`Batches::particle_instances`]), their art on this atlas page, or
    /// [`PARTICLE_DOTS`] for soft dots.
    Particles(u32),
    /// Glint sprites ([`crate::glint`]), in [`Batches::glint_instances`].
    Glints,
    /// A projective ground on its texture and detail texture ([`crate::ground`]), in
    /// [`Batches::ground_instances`].
    Ground {
        texture: crate::ground::GroundTextureId,
        detail: Option<crate::ground::GroundTextureId>,
    },
}

/// The smallest a particle draws in GI's inject pass, in GI texels, so a glowing one doesn't ring
/// (`DECISIONS.md`, "Particles"; M5 found small glowing shapes ring); its emission is scaled to
/// keep its total.
pub const PARTICLE_GI_MIN: f32 = 3.0;

/// [`Source::Particles`]'s page for soft dots, which read no art.
pub const PARTICLE_DOTS: u32 = u32::MAX;

/// The size of one particle emitter instance in the vertex buffer.
pub const PARTICLE_INSTANCE_BYTES: u64 = 88;

/// Texels (4 words each) of one emitter's settings in a particle row.
pub const EMITTER_TEXELS: usize = 13;

/// Emitters a particle row holds: the drawn one, then up to [`crate::particles::MAX_DEPTH`]
/// ancestors it bursts from (`DECISIONS.md`, "3c step 3, sub-emitters").
pub const PARTICLE_LEVELS: usize = 1 + crate::particles::MAX_DEPTH;

/// Texels in one particle row.
pub const PARTICLE_ROW_TEXELS: usize = EMITTER_TEXELS * PARTICLE_LEVELS;

/// One emitter instance's settings for the vertex shader, a row of the particle data texture
/// (`DECISIONS.md`, "3c step 3, sub-emitters"): [`emitter_texels`] for the emitter, then its
/// ancestors', nearest first, zero past the last. Floats are stored as their bits.
pub type ParticleRow = [[u32; 4]; PARTICLE_ROW_TEXELS];

/// One emitter, drawn as all its slots' particles from one instance (`docs/spec/particles.md`):
/// the vertex shader evaluates each particle from its row of settings and the time.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ParticleInstance {
    /// Maps the emitter's space to logical viewport pixels: the linear part, then the offset.
    pub linear: [f32; 4],
    pub offset: [f32; 2],
    /// Its row in the particle data texture (set on upload: its index among the frame's
    /// particle instances), slots, art (0 a dot, 1 a sprite) and glow (0 or 1).
    pub ids: [u32; 4],
    /// A sprite's UVs at its top left and bottom right.
    pub uv: [f32; 4],
    /// The layer's ambient and the node's lit amount (0 for glows and unlit).
    pub light: [f32; 4],
    /// The smallest size a particle draws at, in viewport pixels (GI's inject pass: a few
    /// texels, so glows don't ring), the time it is drawn at, and for a simulated emitter its
    /// first state row and 1 (else 0 and 0; `DECISIONS.md`, "3c step 8, compute particles on
    /// native").
    pub extra: [f32; 4],
}

impl ParticleInstance {
    /// The vertex-buffer bytes: every field in order, little-endian.
    pub fn write(&self, out: &mut Vec<u8>) {
        for v in self.linear.iter().chain(&self.offset) {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in &self.ids {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for group in [&self.uv, &self.light, &self.extra] {
            for v in group {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
}

/// An emitter's settings as the shader reads them, thirteen texels:
/// 0. rate, life, life spread, slots;
/// 1. velocity, spread, speed spread;
/// 2. gravity, drag, streak;
/// 3. wobble amplitude and frequency, size at birth and at death;
/// 4. and 5. colour (premultiplied) at birth and at death;
/// 6. spawn kind (0 point, 1 line, 2 box), its two sizes, GI's strength;
/// 7. words: the seed, its level's copies, its burst's trigger (0 none, 1 birth, 2 death, 3 hit) and
///    count;
/// 8. its burst's inherited velocity (a float) and 1 if it inherits colour (a word), its
///    plane's response (a word: 0 none, 1 stop, 2 bounce) and splat (a float);
/// 9. its plane's point and unit normal;
/// 10. a bounce's restitution and friction (`DECISIONS.md`, "3c step 4, collision and
///     splats"), then words: its ribbon's kind (0 none, 1 trail, 2 rope) and a trail's points;
/// 11. a trail's seconds, the ribbon's head and tail widths and its fade;
/// 12. its tile length (0 to stretch; `DECISIONS.md`, "3c step 5, ribbons, trails and smears"),
///     its one-shot window's start and duration (0 for none; "3c step 7, spectacle presets"),
///     then 0.
///
/// Slots and copies are its level's in a chain ([`crate::particles::plan`]).
pub fn emitter_texels(
    emitter: &crate::particles::Emitter,
    level: &crate::particles::Level,
) -> [[u32; 4]; EMITTER_TEXELS] {
    use crate::particles::{Response, RibbonKind, RibbonTexture, Spawn, Trigger};
    let (kind, a, b) = match emitter.spawn {
        Spawn::Point => (0.0, 0.0, 0.0),
        Spawn::Line { length } => (1.0, length, 0.0),
        Spawn::Box { size } => (2.0, size.0, size.1),
    };
    let w = |v: f64| (v as f32).to_bits();
    let c = |c: crate::color::Color| [c.r, c.g, c.b, c.a].map(f32::to_bits);
    // Its ribbon.
    let (ribbon_kind, points, seconds) = match emitter.ribbon.map(|r| r.kind) {
        None => (0, 0, 0.0),
        Some(RibbonKind::Trail { seconds, points }) => (1, points, seconds),
        Some(RibbonKind::Rope) => (2, 0, 0.0),
    };
    let (width, fade, tile) = emitter.ribbon.map_or(((0.0, 0.0), 0.0, 0.0), |r| {
        let tile = match r.texture {
            RibbonTexture::Stretch => 0.0,
            RibbonTexture::Tile { length } => length,
        };
        (r.width, r.fade, tile)
    });
    // Its plane, its normal made unit length here as the CPU model does.
    let collide = emitter.collide;
    let (response, (restitution, friction)) = match collide.map(|c| c.response) {
        None => (0, (0.0, 0.0)),
        Some(Response::Stop) => (1, (0.0, 0.0)),
        Some(Response::Bounce {
            restitution,
            friction,
        }) => (2, (restitution, friction)),
    };
    let (point, normal) = collide.map_or(((0.0, 0.0), (0.0, 0.0)), |c| {
        let len = (c.normal.0 * c.normal.0 + c.normal.1 * c.normal.1).sqrt();
        (c.point, (c.normal.0 / len, c.normal.1 / len))
    });
    [
        [
            w(emitter.rate),
            w(emitter.life),
            w(emitter.life_spread),
            w(level.slots as f64),
        ],
        [
            w(emitter.velocity.0),
            w(emitter.velocity.1),
            w(emitter.spread),
            w(emitter.speed_spread),
        ],
        [
            w(emitter.gravity.0),
            w(emitter.gravity.1),
            w(emitter.drag),
            w(emitter.streak),
        ],
        [
            w(emitter.wobble.0),
            w(emitter.wobble.1),
            w(emitter.size.0),
            w(emitter.size.1),
        ],
        c(emitter.color.0),
        c(emitter.color.1),
        [w(kind), w(a), w(b), w(emitter.gi)],
        [
            emitter.seed,
            level.copies,
            match emitter.burst.map(|b| b.trigger) {
                None => 0,
                Some(Trigger::Birth) => 1,
                Some(Trigger::Death) => 2,
                Some(Trigger::Hit) => 3,
            },
            emitter.burst.map_or(0, |b| b.count),
        ],
        [
            emitter.burst.map_or(0, |b| w(b.inherit_velocity)),
            emitter.burst.is_some_and(|b| b.inherit_color) as u32,
            response,
            collide.map_or(0, |c| w(c.splat)),
        ],
        [w(point.0), w(point.1), w(normal.0), w(normal.1)],
        [w(restitution), w(friction), ribbon_kind, points],
        [w(seconds), w(width.0), w(width.1), w(fade)],
        [
            w(tile),
            emitter.window.map_or(0, |w_| w(w_.start)),
            emitter.window.map_or(0, |w_| w(w_.duration)),
            0,
        ],
    ]
}

/// A fire light's core (where it's half as bright) as a share of its radius (`DECISIONS.md`, "3c
/// step 6, fire lights"; my choice: soft, like firelight).
pub const FIRE_LIGHT_CORE: f64 = 0.25;

/// Where a node trail's points start in its row: after its look, in the first emitter's
/// texels.
pub const TRAIL_POINT_TEXEL: usize = EMITTER_TEXELS;

const _: () = assert!(
    TRAIL_POINT_TEXEL + crate::trail::MAX_TRAIL_SAMPLES <= PARTICLE_ROW_TEXELS,
    "a node trail's points fit in a particle row"
);

/// A node trail (`DECISIONS.md`, "3c step 5, ribbons, trails and smears") as a particle
/// instance with one slot drawing a quad between each two of its points, in its pass's space
/// (`view` maps that to viewport pixels), and its row: texel 4 its colour, texel 10 ribbon kind 3
/// (stored points) and its point count, texel 11 its widths and fade, texel 12 its tile length (0
/// to stretch), then from [`TRAIL_POINT_TEXEL`] each point's place, `f` and u. None when its
/// sprite isn't loaded.
pub fn trail_instance(
    trail: &crate::scene::TrailDraw,
    view: Affine,
    time: f64,
    light: [f32; 4],
    region: &impl Fn(TextureId) -> Option<Region>,
) -> Option<(Source, ParticleInstance, ParticleRow)> {
    use crate::particles::{Emitter, RibbonTexture};
    let t = &trail.trail;
    // Its art, glow and light as an emitter of its look would have them.
    let look = Emitter {
        art: t.art,
        glow: t.glow,
        ..Emitter::new(0, 1.0, 1.0)
    };
    let (source, mut instance) = particle_instance(&look, view, time, light, 0.0, region)?;
    instance.ids[1] = 1;
    let w = |v: f64| (v as f32).to_bits();
    let mut row = [[0; 4]; PARTICLE_ROW_TEXELS];
    let c = t.color;
    row[4] = [c.r, c.g, c.b, c.a].map(f32::to_bits);
    row[10] = [0, 0, 3, trail.points.len() as u32];
    row[11] = [0, w(t.width.0), w(t.width.1), w(t.fade)];
    row[12][0] = match t.texture {
        RibbonTexture::Stretch => 0,
        RibbonTexture::Tile { length } => w(length),
    };
    for (k, p) in trail
        .points
        .iter()
        .take(crate::trail::MAX_TRAIL_SAMPLES)
        .enumerate()
    {
        row[TRAIL_POINT_TEXEL + k] = [w(p.position.0), w(p.position.1), w(p.f), w(p.u)];
    }
    Some((source, instance, row))
}

/// The row for `chain` (the drawn emitter, then its ancestors nearest first) with its `levels`
/// ([`crate::particles::plan`]); at most [`PARTICLE_LEVELS`] of them are kept.
pub fn particle_row(
    chain: &[crate::particles::Emitter],
    levels: &[crate::particles::Level],
) -> ParticleRow {
    let mut row = [[0; 4]; PARTICLE_ROW_TEXELS];
    for (i, (e, level)) in chain.iter().zip(levels).take(PARTICLE_LEVELS).enumerate() {
        row[i * EMITTER_TEXELS..(i + 1) * EMITTER_TEXELS]
            .copy_from_slice(&emitter_texels(e, level));
    }
    row
}

/// An emitter's instance at `node` (its space to viewport pixels), at scene time `time`, lit by
/// `light`, drawn at least `min_size` pixels; its source, or none when its sprite art isn't
/// loaded. Its settings go in its row ([`particle_row`]).
pub fn particle_instance(
    emitter: &crate::particles::Emitter,
    node: Affine,
    time: f64,
    light: [f32; 4],
    min_size: f32,
    region: &impl Fn(TextureId) -> Option<Region>,
) -> Option<(Source, ParticleInstance)> {
    use crate::particles::ParticleArt;
    let (page, art, uv) = match emitter.art {
        ParticleArt::Dot => (PARTICLE_DOTS, 0, [0.0; 4]),
        ParticleArt::Sprite { texture, source } => {
            let r = region(texture)?;
            let u = |x: f64| ((r.origin.0 + x) / r.page_size.0) as f32;
            let v = |y: f64| ((r.origin.1 + y) / r.page_size.1) as f32;
            let uv = [
                u(source.x),
                v(source.y),
                u(source.x + source.width),
                v(source.y + source.height),
            ];
            (r.page, 1, uv)
        }
    };
    let f = |v: f64| v as f32;
    let m = node.m;
    Some((
        Source::Particles(page),
        ParticleInstance {
            linear: [f(m[0]), f(m[1]), f(m[2]), f(m[3])],
            offset: [f(m[4]), f(m[5])],
            ids: [0, emitter.slots(), art, emitter.glow as u32],
            uv,
            light: if emitter.glow { [0.0; 4] } else { light },
            extra: [min_size, f(time), 0.0, 0.0],
        },
    ))
}

/// One instanced draw: a run of instances with one source.
#[derive(Clone, Debug, PartialEq)]
pub struct Draw {
    pub source: Source,
    pub instances: Range<u32>,
}

/// What a frame drew. `draws` counts every draw (lights' too), `mesh_draws` those of meshes,
/// `instances` every kind of instance, and `skipped` the sprites, meshes and texts whose id
/// isn't loaded and the lights and rays that fail their check.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub draws: u32,
    pub mesh_draws: u32,
    pub instances: u32,
    pub skipped: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Batches {
    /// GI's point and spot lights, in its domain's texels, for K2's table ([`crate::gi`]).
    pub gi_lights: Vec<LightInstance>,
    pub instances: Vec<Instance>,
    /// Beside each of `instances`, its depth for a depth pass (M4 step 8): its key at its quad's
    /// (0, 0) corner (a mesh's local origin), the key's change across the quad's width and down
    /// its height (a mesh's per local unit along x and y), and flags: 1 when keyed, plus 2 when
    /// marked opaque. All 0 for lights and anything unkeyed ([`item_depth`]).
    pub instance_depth: Vec<[f32; 4]>,
    /// Beside each of `instances`, its item's layer (0 for lights), so a depth pass keeps painter's
    /// order between layers (M4 step 8).
    pub instance_layer: Vec<i32>,
    pub text_instances: Vec<TextInstance>,
    pub light_instances: Vec<LightInstance>,
    pub ray_instances: Vec<RayInstance>,
    /// Particle emitters, and each one's quads: its slots × its quads a slot (a draw draws its
    /// largest's).
    pub particle_instances: Vec<ParticleInstance>,
    pub particle_slots: Vec<u32>,
    /// Each particle instance's settings, in the same order ([`ParticleRow`]).
    pub particle_rows: Vec<ParticleRow>,
    /// What the scene draws.
    pub draws: Vec<Draw>,
    /// What the light buffers draw.
    pub light_draws: Vec<Draw>,
    pub distortion_instances: Vec<DistortionInstance>,
    /// What the offset buffers draw.
    pub distortion_draws: Vec<Draw>,
    /// Water nodes ([`crate::water`]), in draw order: each group's ripple pass and mirror draw
    /// the ones its [`Batches::append`] added.
    pub water_instances: Vec<crate::water::WaterInstance>,
    /// Glint sprites ([`crate::glint`]), drawn by [`Source::Glints`] draws.
    pub glint_instances: Vec<crate::glint::GlintInstance>,
    /// Projective grounds ([`crate::ground`]), drawn by [`Source::Ground`] draws.
    pub ground_instances: Vec<GroundInstance>,
    /// Outlines and glows, in draw order ([`Source::Halo`] draws index them).
    pub halo_instances: Vec<HaloInstance>,
    /// For each halo, its mesh and zoom bucket, whose bounds the renderer fills in; none for a
    /// sprite.
    pub halo_meshes: Vec<Option<(MeshId, i32)>>,
    /// The silhouettes of nodes with halos: copies of their instances with the halo's id in the
    /// tint's red.
    pub mask_instances: Vec<Instance>,
    /// What the halo mask draws.
    pub mask_draws: Vec<Draw>,
    /// The mask draws each [`Batches::append`] added, in order.
    pub mask_runs: Vec<Range<usize>>,
    pub stats: Stats,
}

/// Adds `n` (the next instance of `source`'s kind) to `draws`, extending the last draw when it
/// has the same source and ends at `n`.
fn push_draw(draws: &mut Vec<Draw>, source: Source, n: u32) {
    match draws.last_mut() {
        Some(d) if d.source == source && d.instances.end == n => d.instances.end = n + 1,
        _ => draws.push(Draw {
            source,
            instances: n..n + 1,
        }),
    }
}

impl Batches {
    /// Adds `other`'s draws and light draws after these, never merged with them (they may go
    /// to another target), with their instance ranges shifted past these instances of their
    /// kind. Returns the range of the added (scene) draws.
    pub fn append(&mut self, other: Batches) -> Range<usize> {
        let start = self.draws.len();
        let bases = (
            self.instances.len() as u32,
            self.text_instances.len() as u32,
            self.light_instances.len() as u32,
            self.ray_instances.len() as u32,
            self.distortion_instances.len() as u32,
            self.halo_instances.len() as u32,
            self.particle_instances.len() as u32,
            self.glint_instances.len() as u32,
            self.ground_instances.len() as u32,
        );
        let shift = |mut draw: Draw| {
            let base = match draw.source {
                Source::Page(_) | Source::SwayPage(_) | Source::Mesh { .. } => bases.0,
                Source::Font(_) => bases.1,
                Source::Lights => bases.2,
                Source::Rays => bases.3,
                Source::Distort | Source::DistortPage(_) => bases.4,
                Source::Halo => bases.5,
                Source::Particles(_) => bases.6,
                Source::Glints => bases.7,
                Source::Ground { .. } => bases.8,
            };
            draw.instances = draw.instances.start + base..draw.instances.end + base;
            draw
        };
        let masks = self.mask_instances.len() as u32;
        let mask_start = self.mask_draws.len();
        self.mask_draws
            .extend(other.mask_draws.into_iter().map(|mut draw| {
                draw.instances = draw.instances.start + masks..draw.instances.end + masks;
                draw
            }));
        self.mask_runs.push(mask_start..self.mask_draws.len());
        self.mask_instances.extend(other.mask_instances);
        self.halo_instances.extend(other.halo_instances);
        self.halo_meshes.extend(other.halo_meshes);
        self.draws.extend(other.draws.into_iter().map(shift));
        self.light_draws
            .extend(other.light_draws.into_iter().map(shift));
        self.distortion_draws
            .extend(other.distortion_draws.into_iter().map(shift));
        self.distortion_instances.extend(other.distortion_instances);
        self.water_instances.extend(other.water_instances);
        let (mine, theirs) = (self.instances.len(), other.instances.len());
        self.instance_depth.resize(mine, [0.0; 4]);
        let mut depths = other.instance_depth;
        depths.resize(theirs, [0.0; 4]);
        self.instance_depth.extend(depths);
        self.instance_layer.resize(mine, 0);
        let mut layers = other.instance_layer;
        layers.resize(theirs, 0);
        self.instance_layer.extend(layers);
        self.instances.extend(other.instances);
        self.text_instances.extend(other.text_instances);
        self.light_instances.extend(other.light_instances);
        self.ray_instances.extend(other.ray_instances);
        self.particle_instances.extend(other.particle_instances);
        self.particle_slots.extend(other.particle_slots);
        self.particle_rows.extend(other.particle_rows);
        self.glint_instances.extend(other.glint_instances);
        self.ground_instances.extend(other.ground_instances);
        self.stats.draws += other.stats.draws;
        self.stats.mesh_draws += other.stats.mesh_draws;
        self.stats.instances += other.stats.instances;
        self.stats.skipped += other.stats.skipped;
        start..self.draws.len()
    }
}

/// How an item is fogged and lit, as its instances carry it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Shading {
    pub fog: [f32; 4],
    pub fog_ramp: [f32; 4],
    pub light: [f32; 4],
}

/// An item's fog through `view`, and its lighting: its layer's ambient and its lit amount.
fn shading(pass: &PassFrame, item: &DrawItem) -> Shading {
    // At a depth, the larger of the height's and the depth's amounts (track G M4, depth fog).
    let here = fog_at(&pass.fog, item.layer).map(|f| match item.depth {
        Some(depth) => f.at_depth(depth),
        None => f,
    });
    let (mut fog, fog_ramp) = fog_fields(here, &pass.view);
    // In a GI group, fog that is also a medium takes GI's light: its desaturation + 2 says so
    // (M9; `DECISIONS.md`, "fog as a medium").
    if pass.gi_lit_fog && here.is_some_and(|f| f.is_medium()) {
        fog[3] += 2.0;
    }
    let light = match ambient_at(&pass.lighting, item.layer) {
        Some(a) => [a.r, a.g, a.b, item.lit],
        None => [0.0; 4],
    };
    Shading {
        fog,
        fog_ramp,
        light,
    }
}

/// The world's +y on screen through `view`, as a unit vector: (0, 1) for a level view
/// (3b-C step 5). A degenerate view gives (0, 1).
pub fn up_on_screen(view: &Affine) -> (f64, f64) {
    let (x, y) = (view.m[2], view.m[3]);
    let length = (x * x + y * y).sqrt();
    if length > 0.0 && length.is_finite() {
        (x / length, y / length)
    } else {
        (0.0, 1.0)
    }
}

/// An instance's fog fields for `fog` seen through `view` (all 0 without fog).
fn fog_fields(fog: Option<Fog>, view: &Affine) -> ([f32; 4], [f32; 4]) {
    let Some(fog) = fog else {
        return ([0.0; 4], [0.0; 4]);
    };
    // Each height as a distance along the world's up on screen, which the shaders measure the
    // same way (`globals.up`), so a band stays level in the world as the view turns (3b-C step
    // 5). Level, this is the height's viewport y.
    let up = up_on_screen(view);
    let along = |h: f64| {
        let (x, y) = view.apply((0.0, h));
        x * up.0 + y * up.1
    };
    let (y0, y1) = (along(fog.heights.0), along(fog.heights.1));
    let c = fog.color;
    (
        [c.r, c.g, c.b, fog.desaturate as f32],
        [
            y0 as f32,
            y1 as f32,
            fog.amounts.0 as f32,
            fog.amounts.1 as f32,
        ],
    )
}

fn tinted(color: Color, tint: Color) -> [f32; 4] {
    let c = color.multiply(tint);
    [c.r, c.g, c.b, c.a]
}

/// A node's flash as an instance field: its colour and amount, all 0 without.
fn flash_field(flash: Option<crate::scene::Flash>) -> [f32; 4] {
    flash.map_or([0.0; 4], |f| [f.color.r, f.color.g, f.color.b, f.amount])
}

/// Adds a text's glyph instances (shadows first) and their draws.
pub(crate) fn push_text(
    out: &mut Batches,
    text: &TextLayout,
    first_page: u32,
    node: Affine,
    drawn: f64,
    tint: Color,
    shading: Shading,
) {
    // Screen pixels per atlas texel.
    let per_texel = (drawn / text.texels_per_unit as f64) as f32;
    let (outline, width) = text.outline.unwrap_or((Color::TRANSPARENT, 0.0));
    let shadow = text.shadow.map(|(color, offset, blur)| {
        let params = [text.range, per_texel, width, blur];
        (Color::TRANSPARENT, color, offset, params)
    });
    let fill = (
        text.color,
        outline,
        (0.0, 0.0),
        [text.range, per_texel, width, 0.0],
    );
    for (color, outline, offset, params) in shadow.into_iter().chain([fill]) {
        for g in &text.glyphs {
            let [x, y, w, h] = g.rect.map(|v| v as f64);
            let quad = Affine {
                m: [w, 0.0, 0.0, h, x + offset.0 as f64, y + offset.1 as f64],
            };
            let n = out.text_instances.len() as u32;
            out.text_instances.push(TextInstance {
                affine: node.then_local(quad).m.map(|v| v as f32),
                uv: g.uv,
                color: tinted(color, tint),
                outline: tinted(outline, tint),
                params,
                fog: shading.fog,
                fog_ramp: shading.fog_ramp,
                light: shading.light,
                flash: [0.0; 4],
            });
            push_draw(&mut out.draws, Source::Font(first_page + g.page), n);
        }
    }
}

/// The larger of the affine's two axis scales: how many viewport pixels a unit is drawn.
pub(crate) fn scale(m: &[f64; 6]) -> f64 {
    let [a, b, c, d, ..] = *m;
    (a * a + b * b).sqrt().max((c * c + d * d).sqrt())
}

/// A light's transform with its reach in world units (track O step 1; `DECISIONS.md`,
/// 2026-11-17, "Track O, light as gameplay"): `node` (the view times the light's node) still
/// places and turns it, but its axes are rescaled to the view's scale, so only the view, not the
/// node, scales the light's radius, core and height.
fn world_units(node: Affine, view: &Affine) -> Affine {
    let drawn = scale(&node.m);
    if !(drawn.is_finite() && drawn > 0.0) {
        return node;
    }
    let k = scale(&view.m) / drawn;
    let [a, b, c, d, e, f] = node.m;
    Affine {
        m: [a * k, b * k, c * k, d * k, e, f],
    }
}

/// A sprite's instance through `node` (its transform into viewport pixels), or none if its
/// texture isn't loaded.
fn sprite_instance(
    sprite: &Sprite,
    node: Affine,
    region: &impl Fn(TextureId) -> Option<Region>,
    shading: Shading,
    snap: Option<Snap>,
) -> Option<(Source, Instance)> {
    let r = region(sprite.texture)?;
    let (w, h) = sprite.size;
    let quad = Affine {
        m: [w, 0.0, 0.0, h, -sprite.anchor.0 * w, -sprite.anchor.1 * h],
    };
    let src = sprite.source;
    let mut m = node.then_local(quad).m;
    if let (Some(snap), true) = (snap, r.nearest) {
        m = snap_to_art_pixels(m, (src.width, src.height), snap);
    }
    let u = |x: f64| ((r.origin.0 + x) / r.page_size.0) as f32;
    let v = |y: f64| ((r.origin.1 + y) / r.page_size.1) as f32;
    let tint = sprite.tint;
    let instance = Instance {
        affine: m.map(|x| x as f32),
        uv: [
            u(src.x),
            v(src.y),
            u(src.x + src.width),
            v(src.y + src.height),
        ],
        tint: [tint.r, tint.g, tint.b, tint.a],
        fog: shading.fog,
        fog_ramp: shading.fog_ramp,
        light: if r.normal {
            let [red, green, blue, lit] = shading.light;
            let height = if r.height { 2.0 } else { 0.0 };
            [red, green, blue, -(lit + height)]
        } else {
            shading.light
        },
        sway: [0.0; 4],
        motion: [0.0; 6],
        gloss: [0.0; 2],
        flash: [0.0; 4],
        response: [0.0; 4],
    };
    Some((Source::Page(r.page), instance))
}

/// A mesh's instance through `node`, or none at zero or non-finite scale.
fn mesh_instance(
    mesh: MeshId,
    tint: Color,
    node: Affine,
    shading: Shading,
) -> Option<(Source, Instance)> {
    let m = node.m;
    let bucket = bucket(scale(&m))?;
    let instance = Instance {
        affine: m.map(|x| x as f32),
        uv: [0.0; 4],
        tint: [tint.r, tint.g, tint.b, tint.a],
        fog: shading.fog,
        fog_ramp: shading.fog_ramp,
        light: shading.light,
        sway: [0.0; 4],
        motion: [0.0; 6],
        gloss: [0.0; 2],
        flash: [0.0; 4],
        response: [0.0; 4],
    };
    Some((Source::Mesh { mesh, bucket }, instance))
}

fn light_instance(light: &PointLight, node: Affine) -> LightInstance {
    let m = node.m;
    let (x, y) = node.apply((0.0, 0.0));
    let s = scale(&m);
    // The node's x axis on screen.
    let length = (m[0] * m[0] + m[1] * m[1]).sqrt();
    let direction = if length > 0.0 {
        [(m[0] / length) as f32, (m[1] / length) as f32]
    } else {
        [1.0, 0.0]
    };
    let cosines = match light.cone {
        Some(c) => [
            engine_core::math::cos(c.outer) as f32,
            engine_core::math::cos(c.inner) as f32,
        ],
        None => [-2.0, -1.0],
    };
    let c = light.color;
    LightInstance {
        center: [x as f32, y as f32],
        radius: (light.radius * s) as f32,
        core: (light.core * s) as f32,
        color: [c.r, c.g, c.b, (light.height * s) as f32],
        cone: [direction[0], direction[1], cosines[0], cosines[1]],
    }
}

fn ray_instance(ray: &Ray, node: Affine, time: f64) -> RayInstance {
    let width = ray.max_width();
    let square = Affine {
        m: [ray.length, 0.0, 0.0, width, 0.0, -width / 2.0],
    };
    let c = ray.color;
    let cells = |v: f64| (v / ray.dust_scale) as f32;
    RayInstance {
        affine: node.then_local(square).m.map(|v| v as f32),
        color: [c.r, c.g, c.b, 0.0],
        shape: [
            (ray.widths.0 / width) as f32,
            (ray.widths.1 / width) as f32,
            ray.softness as f32,
            ray.dust as f32,
        ],
        dust: [
            cells(ray.length),
            cells(width),
            cells(time * ray.speed),
            ray.density as f32,
        ],
        ambient: [0.0; 4],
    }
}

/// Batches `frame`, looking up textures with `region`, meshes with `mesh_known`, and texts
/// with `text` (a layout and its font's first page). A mesh or text drawn at zero (or
/// non-finite) scale draws nothing and isn't counted.
pub fn batch<'a>(
    frame: &Frame,
    region: impl Fn(TextureId) -> Option<Region>,
    mesh_known: impl Fn(MeshId) -> bool,
    text: impl Fn(TextId, f64) -> Option<(&'a TextLayout, u32)>,
) -> Batches {
    batch_passes(&[&frame.world, &frame.screen], region, mesh_known, text)
}

/// Batches `passes` in order, each item at its own time ([`DrawItem::time`]), as [`batch`] does a
/// frame's two passes. Pixel art snaps to whole art pixels, not rounded to device pixels
/// ([`batch_passes_at`]).
pub fn batch_passes<'a>(
    passes: &[&PassFrame],
    region: impl Fn(TextureId) -> Option<Region>,
    mesh_known: impl Fn(MeshId) -> bool,
    text: impl Fn(TextId, f64) -> Option<(&'a TextLayout, u32)>,
) -> Batches {
    batch_passes_at(passes, 0.0, region, mesh_known, text)
}

/// [`batch_passes`] for a target `device_scale` device pixels per logical viewport pixel: each
/// pass's art-pixel grid starts on a whole device pixel (`DECISIONS.md`, "3b-C step 2").
pub fn batch_passes_at<'a>(
    passes: &[&PassFrame],
    device_scale: f64,
    region: impl Fn(TextureId) -> Option<Region>,
    mesh_known: impl Fn(MeshId) -> bool,
    text: impl Fn(TextId, f64) -> Option<(&'a TextLayout, u32)>,
) -> Batches {
    let mut out = Batches::default();
    for &pass in passes {
        let shade = |item: &DrawItem, _: &Affine| Some(shading(pass, item));
        let lights = batch_items(
            &mut out,
            pass,
            pass.view,
            &region,
            &mesh_known,
            &text,
            &shade,
            true,
            0.0,
            Some(device_scale),
        );
        for (light, node, layer, _, time, _) in lights {
            let ambient =
                ambient_at(&pass.lighting, layer).map_or([0.0; 4], |a| [a.r, a.g, a.b, 0.0]);
            push_light(&mut out, &light, node, ambient, time, &region, &mesh_known);
        }
    }
    let n = out.instances.len();
    out.instance_depth.resize(n, [0.0; 4]);
    out.instance_layer.resize(n, 0);
    finish_stats(&mut out);
    out
}

/// Batches one pass's items seen through `view` into `out`, with each item's fog and lighting
/// fields from `shade` (an item it gives none for is left out), and their motion when `moving`.
/// Gives the pass's lights back, for the caller to batch after the items so shape lights
/// (sharing the sprite and mesh instances) never break the items' draws. With a
/// `device_scale`, pixel art snaps to whole art pixels ([`snap_to_art_pixels`]).
#[allow(clippy::too_many_arguments)]
fn batch_items<'a>(
    out: &mut Batches,
    pass: &PassFrame,
    view: Affine,
    region: &impl Fn(TextureId) -> Option<Region>,
    mesh_known: &impl Fn(MeshId) -> bool,
    text: &impl Fn(TextId, f64) -> Option<(&'a TextLayout, u32)>,
    shade: &impl Fn(&DrawItem, &Affine) -> Option<Shading>,
    moving: bool,
    particle_min: f32,
    device_scale: Option<f64>,
) -> Vec<ItemLight> {
    let snap = device_scale.map(|device_scale| Snap { view, device_scale });
    let mut lights = Vec::new();
    {
        for item in &pass.items {
            let time = item.time;
            let node = view.then_local(item.transform);
            let Some(shading) = shade(item, &node) else {
                continue;
            };
            // Its trail, drawn just before it (`DECISIONS.md`, "3c step 5, ribbons, trails and
            // smears").
            if let Some(trail) = &item.trail {
                match trail_instance(trail, view, time, shading.light, region) {
                    Some((source, instance, row)) => {
                        let n = out.particle_instances.len() as u32;
                        out.particle_instances.push(instance);
                        out.particle_slots.push(trail.points.len() as u32 - 1);
                        out.particle_rows.push(row);
                        push_draw(&mut out.draws, source, n);
                    }
                    None => out.stats.skipped += 1,
                }
            }
            // Its ground (track G, M5 step 6): a ground node draws only this. Through a flat view it
            // has no horizon and draws nothing.
            if let Some(ground) = &item.ground {
                let fog = fog_at(&pass.fog, item.layer);
                let drawn =
                    crate::ground::instance(ground, fog, shading.fog, shading.light, moving);
                if let Some(instance) = drawn {
                    let n = out.ground_instances.len() as u32;
                    out.ground_instances.push(instance);
                    let g = &ground.ground;
                    let source = Source::Ground {
                        texture: g.texture,
                        detail: g.detail.map(|d| d.texture),
                    };
                    push_draw(&mut out.draws, source, n);
                }
                continue;
            }
            let (source, instance) = match item.visual {
                Visual::Group => continue,
                Visual::Text { text: id, tint } => {
                    let drawn = scale(&node.m);
                    let Some((laid_out, first_page)) = text(id, drawn) else {
                        out.stats.skipped += 1;
                        continue;
                    };
                    if !(drawn.is_finite() && drawn > 0.0) {
                        continue;
                    }
                    let first = out.text_instances.len();
                    push_text(out, laid_out, first_page, node, drawn, tint, shading);
                    for glyph in &mut out.text_instances[first..] {
                        glyph.flash = flash_field(item.flash);
                    }
                    continue;
                }
                Visual::Ray(ray) => {
                    if ray.check().is_err() {
                        out.stats.skipped += 1;
                        continue;
                    }
                    let n = out.ray_instances.len() as u32;
                    out.ray_instances.push(ray_instance(&ray, node, time));
                    push_draw(&mut out.draws, Source::Rays, n);
                    continue;
                }
                Visual::Light(light) => {
                    let height = item.gi.and_then(|g| g.height);
                    // A point light's reach is in world units; shape lights and rays are drawn
                    // shapes, scaled with their node like any other.
                    let node = match light {
                        Light::Point(_) => world_units(node, &view),
                        _ => node,
                    };
                    lights.push((light, node, item.layer, height, time, false));
                    continue;
                }
                Visual::Distortion(distortion) => {
                    push_distortion(out, &distortion, node, time, region);
                    continue;
                }
                // Shafts draw in their group's own passes, from its items (`docs/spec/shafts.md`).
                Visual::Shaft(_) => continue,
                Visual::Glint(glint) => {
                    if glint.check().is_err() {
                        out.stats.skipped += 1;
                        continue;
                    }
                    let n = out.glint_instances.len() as u32;
                    let instance = crate::glint::glint_instance(&glint, node, time, shading.light);
                    out.glint_instances.push(instance);
                    push_draw(&mut out.draws, Source::Glints, n);
                    continue;
                }
                Visual::Water(water) => {
                    if water.check().is_err() {
                        out.stats.skipped += 1;
                        continue;
                    }
                    let instance = crate::water::water_instance(&water, node, time);
                    out.water_instances.push(instance);
                    continue;
                }
                Visual::Particles(emitter) => {
                    // A burst draws from its ancestors' particles (`DECISIONS.md`, "3c step 3,
                    // sub-emitters"); a broken or oversized chain draws nothing.
                    let chain: Vec<crate::particles::Emitter> = std::iter::once(emitter)
                        .chain(item.ancestors.iter().copied())
                        .collect();
                    let levels = chain
                        .iter()
                        .try_for_each(|e| e.check())
                        .and_then(|()| crate::particles::plan(&chain));
                    let Ok(levels) = levels else {
                        out.stats.skipped += 1;
                        continue;
                    };
                    // Simulated on the GPU (`DECISIONS.md`, "3c step 8, compute particles on
                    // native"): its pool's particles from the state texture, in its pass's space
                    // when they are in world space.
                    let drawn_at = match item.sim {
                        Some(sim) if sim.world_space => view,
                        _ => node,
                    };
                    match particle_instance(
                        &emitter,
                        drawn_at,
                        time,
                        shading.light,
                        particle_min,
                        region,
                    ) {
                        Some((source, mut instance)) => {
                            instance.ids[1] = levels[0].slots;
                            let mut quads =
                                levels[0].slots * crate::particles::quads_per_slot(&emitter);
                            if let Some(sim) = item.sim {
                                instance.ids[1] = sim.count;
                                instance.extra[2] = sim.row as f32;
                                instance.extra[3] = 1.0;
                                quads = sim.count;
                            }
                            let n = out.particle_instances.len() as u32;
                            out.particle_instances.push(instance);
                            // A trail draws points − 1 quads a slot (`DECISIONS.md`, "3c step
                            // 5, ribbons, trails and smears").
                            out.particle_slots.push(quads);
                            out.particle_rows.push(particle_row(&chain, &levels));
                            push_draw(&mut out.draws, source, n);
                        }
                        None => out.stats.skipped += 1,
                    }
                    // Its fire lights, as point lights at their places in its space, lighting
                    // directly only (`DECISIONS.md`, "3c step 6, fire lights").
                    if let Some(settings) = emitter.lights {
                        for l in crate::particles::fire_lights(&chain, &levels, time) {
                            let at = Affine {
                                m: [1.0, 0.0, 0.0, 1.0, l.position.0, l.position.1],
                            };
                            let point = crate::light::PointLight::new(
                                l.color,
                                settings.radius,
                                settings.radius * FIRE_LIGHT_CORE,
                            );
                            let light = Light::Point(point);
                            let node = world_units(node.then_local(at), &view);
                            lights.push((light, node, item.layer, None, time, true));
                        }
                    }
                    continue;
                }
                Visual::Sprite(sprite) => {
                    // A smear stretches it along its motion or swaps in an artist frame
                    // (`DECISIONS.md`, "3c step 5, ribbons, trails and smears").
                    let (sprite, node) = match &item.smear {
                        Some(s) => {
                            let (art, at) =
                                crate::smear::smeared(s, sprite, item.transform, item.velocity);
                            (art, view.then_local(at))
                        }
                        None => (sprite, node),
                    };
                    match sprite_instance(&sprite, node, region, shading, snap) {
                        Some((Source::Page(page), mut instance)) if item.sway.is_some() => {
                            let sway = item.sway.unwrap();
                            let x = item.transform.apply((0.0, 0.0)).0;
                            let along = shift(&sway, &pass.wind, time, x) / sprite.size.0;
                            let top = if sway.free == FreeEnd::Top { 1.0 } else { 0.0 };
                            let (stiffness, segments) =
                                (sway.stiffness as f32, sway.segments as f32);
                            instance.sway = [along as f32, stiffness, segments, top];
                            (Source::SwayPage(page), instance)
                        }
                        Some(drawn) => drawn,
                        None => {
                            out.stats.skipped += 1;
                            continue;
                        }
                    }
                }
                Visual::Mesh { mesh, tint } => {
                    if !mesh_known(mesh) {
                        out.stats.skipped += 1;
                        continue;
                    }
                    let Some(drawn) = mesh_instance(mesh, tint, node, shading) else {
                        continue;
                    };
                    drawn
                }
            };
            let mut instance = instance;
            instance.flash = flash_field(item.flash);
            if let Some(gloss) = item.gloss {
                instance.gloss = [gloss.strength, gloss.sharpness];
            }
            if let Some(r) = item.response {
                instance.response = [r.color.r, r.color.g, r.color.b, r.strength];
            }
            if moving {
                instance.motion = item_motion(pass, item);
            }
            if item.outline.is_some() || item.glow.is_some() {
                push_halo(out, item, source, &instance);
            }
            let depth = item_depth(item);
            let n = out.instances.len() as u32;
            out.instance_depth.resize(n as usize, [0.0; 4]);
            out.instance_layer.resize(n as usize, 0);
            out.instance_layer.push(item.layer);
            // Marked and unmarked instances never share a draw: a depth pass draws them apart.
            let marked = |d: [f32; 4]| d[3] >= 2.0;
            let split = n > 0 && marked(out.instance_depth[n as usize - 1]) != marked(depth);
            out.instance_depth.push(depth);
            out.instances.push(instance);
            if split {
                out.draws.push(Draw {
                    source,
                    instances: n..n + 1,
                });
            } else {
                push_draw(&mut out.draws, source, n);
            }
        }
    }
    lights
}

/// An item's depth record ([`Batches::instance_depth`]; M4 step 8): unkeyed, all 0 (drawn in
/// front, never marked); upright, or keyed by Z, its key, flat across it; lying, its quad's (or
/// mesh's) place along its layer's sort axis, as a plane.
pub fn item_depth(item: &DrawItem) -> [f32; 4] {
    let Some(key) = item.sort_key else {
        return [0.0; 4];
    };
    let flags = if item.opaque.is_some() { 3.0 } else { 1.0 };
    let raised = match item.opaque {
        Some(crate::scene::Opaque::Lying { raised }) if item.z.is_none() => Some(raised),
        _ => None,
    };
    let Some(((ax, ay), raised)) = item.sort_axis.zip(raised) else {
        return [key as f32, 0.0, 0.0, flags];
    };
    let along = |p: (f64, f64)| ax * p.0 + ay * p.1;
    // A raised surface: each pixel counts as the floor `raised` nearer along the axis.
    let lift = raised * (ax * ax + ay * ay).sqrt();
    let t = item.transform;
    match item.visual {
        Visual::Sprite(s) => {
            let (w, h) = s.size;
            let corner = (-s.anchor.0 * w, -s.anchor.1 * h);
            let k0 = along(t.apply(corner));
            let across = along(t.apply((corner.0 + w, corner.1))) - k0;
            let down = along(t.apply((corner.0, corner.1 + h))) - k0;
            [(k0 - lift) as f32, across as f32, down as f32, flags]
        }
        Visual::Mesh { .. } => {
            let [a, b, c, d, e, f] = t.m;
            [
                (along((e, f)) - lift) as f32,
                along((a, b)) as f32,
                along((c, d)) as f32,
                flags,
            ]
        }
        _ => [key as f32, 0.0, 0.0, flags],
    }
}

/// Batches a GI domain's inject pass (`DECISIONS.md`, "3b-GI M2" rows): `pass`'s items that take
/// part in GI ([`crate::gi::internal::role`] under its GI ranges), seen through `view` (world units to the
/// domain's texels, [`crate::gi::internal::domain_view`]), without motion. GI items take no fog or ambient,
/// so their fog, fog-ramp and light fields carry their role instead:
/// - fog: occlusion (0 none, 1 binary, 2 transmittance), the binary threshold, emission (0 none,
///   1 what it draws, 2 a color), and 1 if its albedo is overridden;
/// - fog_ramp: the emitted color, and the mip level matching a GI texel's footprint (log2 of art
///   texels per GI texel, at least 0; sprites only);
/// - light: the overriding albedo (straight), and 0.
pub fn batch_gi<'a>(
    pass: &PassFrame,
    view: Affine,
    region: impl Fn(TextureId) -> Option<Region>,
    mesh_known: impl Fn(MeshId) -> bool,
    text: impl Fn(TextId, f64) -> Option<(&'a TextLayout, u32)>,
) -> Batches {
    batch_gi_discs(pass, view, region, mesh_known, text, |_| None, |_| None, 0)
}

/// The disc a small glowing `item` becomes, if it does (`DECISIONS.md`, "3b-GI, small glowing
/// shapes"): the whole of an image or a shape whose bounds and art are known, not swaying, not partly
/// transmitting, and small enough in GI texels. It keeps the total light it emits.
fn gi_disc(
    item: &DrawItem,
    node: &Affine,
    view: &Affine,
    role: &crate::gi::internal::Role,
    art_of: &impl Fn(TextureId) -> Option<crate::gi::internal::GiArt>,
    mesh_art_of: &impl Fn(MeshId) -> Option<crate::gi::internal::GiArt>,
) -> Option<LightInstance> {
    use crate::gi::Occlusion;
    use crate::gi::internal::{Emission, gi_glow_as_disc, gi_small_disc, gi_small_opaque_disc};
    let emits = role.emits?;
    if item.sway.is_some() || matches!(role.occludes, Some(Occlusion::Transmittance)) {
        return None;
    }
    // Its rectangle in its own units, its tint, and its art.
    let (x, y, w, h, tint, art) = match item.visual {
        Visual::Sprite(s) => {
            let art = art_of(s.texture)?;
            let whole = s.source.x == 0.0
                && s.source.y == 0.0
                && s.source.width == art.bounds[2] as f64
                && s.source.height == art.bounds[3] as f64;
            if !whole {
                return None;
            }
            let (w, h) = s.size;
            (-s.anchor.0 * w, -s.anchor.1 * h, w, h, s.tint, art)
        }
        Visual::Mesh { mesh, tint } => {
            let art = mesh_art_of(mesh)?;
            let [x, y, w, h] = art.bounds.map(f64::from);
            (x, y, w, h, tint, art)
        }
        _ => return None,
    };
    let [a, b, c, d, _, _] = node.m;
    let radius = match emits {
        Emission::Color(_) => {
            let across = ((a * a + b * b).sqrt() * w) as f32;
            let down = ((c * c + d * d).sqrt() * h) as f32;
            gi_small_opaque_disc(across, down, art.coverage)?
        }
        Emission::Art => gi_small_disc(((a * d - b * c).abs() * w * h) as f32 * art.coverage)?,
    };
    let center = node.apply((x + w / 2.0, y + h / 2.0));
    let color = match emits {
        Emission::Color(color) => [color.r, color.g, color.b],
        Emission::Art => {
            let unit = 1.0 / scale(&view.m) as f32;
            let glow = |e: f32, mean: f32| gi_glow_as_disc(e * mean, radius, unit);
            [
                glow(tint.r, art.mean[0]),
                glow(tint.g, art.mean[1]),
                glow(tint.b, art.mean[2]),
            ]
        }
    };
    if color.iter().all(|v| *v <= 0.0) {
        return None;
    }
    Some(LightInstance {
        center: [center.0 as f32, center.1 as f32],
        radius: 1.0e6,
        // A negative core marks a disc, of that radius.
        core: -radius,
        color: [color[0], color[1], color[2], 0.0],
        cone: [1.0, 0.0, -2.0, -1.0],
    })
}

/// [`batch_gi`], with up to `budget` small glowing shapes becoming analytic discs in
/// [`Batches::gi_lights`], in scene order (`DECISIONS.md`, "3b-GI, small glowing shapes"). They then
/// neither draw into emission nor block light.
#[allow(clippy::too_many_arguments)]
pub fn batch_gi_discs<'a>(
    pass: &PassFrame,
    view: Affine,
    region: impl Fn(TextureId) -> Option<Region>,
    mesh_known: impl Fn(MeshId) -> bool,
    text: impl Fn(TextId, f64) -> Option<(&'a TextLayout, u32)>,
    art_of: impl Fn(TextureId) -> Option<crate::gi::internal::GiArt>,
    mesh_art_of: impl Fn(MeshId) -> Option<crate::gi::internal::GiArt>,
    budget: usize,
) -> Batches {
    batch_gi_with(
        pass,
        view,
        region,
        mesh_known,
        text,
        art_of,
        mesh_art_of,
        budget,
        None,
    )
}

/// What `pass`'s emitters and lights add to another group's GI domain (M11's option D;
/// `DECISIONS.md`, "3b-GI M11, light across layer groups"): only what emits, occluding nothing,
/// through `view` (the other domain's texels, where it appears on screen). Point lights are scaled
/// by `lights`; what draws on the plane (emitting art, emitter nodes, sprite and mesh lights) by
/// `art` ("3b-GI M11, an injection's art strength"). Emitting art reads its strength from
/// fog_ramp.x (emission mode 3); light rays, dust natively, add nothing.
#[allow(clippy::too_many_arguments)]
pub fn batch_gi_injected<'a>(
    pass: &PassFrame,
    view: Affine,
    region: impl Fn(TextureId) -> Option<Region>,
    mesh_known: impl Fn(MeshId) -> bool,
    text: impl Fn(TextId, f64) -> Option<(&'a TextLayout, u32)>,
    lights: f32,
    art: f32,
) -> Batches {
    batch_gi_with(
        pass,
        view,
        region,
        mesh_known,
        text,
        |_| None,
        |_| None,
        0,
        Some(Injected { lights, art }),
    )
}

/// An injection's two strengths (`batch_gi_injected`).
#[derive(Clone, Copy)]
struct Injected {
    lights: f32,
    art: f32,
}

#[allow(clippy::too_many_arguments)]
fn batch_gi_with<'a>(
    pass: &PassFrame,
    view: Affine,
    region: impl Fn(TextureId) -> Option<Region>,
    mesh_known: impl Fn(MeshId) -> bool,
    text: impl Fn(TextId, f64) -> Option<(&'a TextLayout, u32)>,
    art_of: impl Fn(TextureId) -> Option<crate::gi::internal::GiArt>,
    mesh_art_of: impl Fn(MeshId) -> Option<crate::gi::internal::GiArt>,
    budget: usize,
    inject: Option<Injected>,
) -> Batches {
    use crate::gi::Occlusion;
    use crate::gi::internal::{Emission, role};
    let discs = std::cell::RefCell::new(Vec::new());
    let unit = scale(&view.m) as f32;
    let shade = |item: &DrawItem, node: &Affine| {
        // Lights come back from `batch_items`, to emit below; particles draw themselves, the
        // glowing ones emitting (`docs/spec/particles.md`).
        if matches!(item.visual, Visual::Light(_) | Visual::Particles(_)) {
            return Some(Shading::default());
        }
        // Water comes back as its instances, for its mirrored emission's own pass
        // (`docs/spec/water.md`); another group's water isn't injected.
        if matches!(item.visual, Visual::Water(_)) {
            return inject.is_none().then(Shading::default);
        }
        let r = role(item, &pass.gi_layers);
        // Injected (M11's option D): only what emits, scaled, occluding nothing.
        if let Some(Injected { art: strength, .. }) = inject {
            let (emission, color) = match r.emits? {
                Emission::Art => (3.0, [strength, 0.0, 0.0]),
                Emission::Color(c) => (2.0, [c.r * strength, c.g * strength, c.b * strength]),
            };
            let level = match item.visual {
                Visual::Sprite(sprite) => gi_mip_level(&sprite, node),
                _ => 0.0,
            };
            return Some(Shading {
                fog: [0.0, 0.0, emission, 0.0],
                fog_ramp: [color[0], color[1], color[2], level],
                light: [0.0, 0.0, 0.0, -1.0],
            });
        }
        // A node that neither occludes nor emits still goes in with a height, for height-aware
        // domains' receivers (M10); it adds nothing to the other targets.
        if r.occludes.is_none() && r.emits.is_none() && r.height.is_none() {
            return None;
        }
        if discs.borrow().len() < budget
            && let Some(disc) = gi_disc(item, node, &view, &r, &art_of, &mesh_art_of)
        {
            discs.borrow_mut().push(disc);
            return None;
        }
        let (occlusion, threshold) = match r.occludes {
            None => (0.0, 0.0),
            Some(Occlusion::Binary { threshold }) => (1.0, threshold),
            Some(Occlusion::Transmittance) => (2.0, 0.0),
        };
        let (emission, color) = match r.emits {
            None => (0.0, [0.0; 3]),
            Some(Emission::Art) => (1.0, [0.0; 3]),
            Some(Emission::Color(c)) => (2.0, [c.r, c.g, c.b]),
        };
        let straight = |c: crate::color::Color| {
            let a = if c.a > 0.0 { c.a } else { 1.0 };
            [c.r / a, c.g / a, c.b / a, 0.0]
        };
        let level = match item.visual {
            Visual::Sprite(sprite) => gi_mip_level(&sprite, node),
            _ => 0.0,
        };
        let mut light = r.albedo.map_or([0.0; 4], straight);
        light[3] = gi_height(r.height, unit);
        Some(Shading {
            fog: [
                occlusion,
                threshold,
                emission,
                r.albedo.map_or(0.0, |_| 1.0),
            ],
            fog_ramp: [color[0], color[1], color[2], level],
            light,
        })
    };
    let mut out = Batches::default();
    let lights = batch_items(
        &mut out,
        pass,
        view,
        &region,
        &mesh_known,
        &text,
        &shade,
        false,
        PARTICLE_GI_MIN,
        None,
    );
    let unit = scale(&view.m) as f32;
    for &(ref light, node, _, height, time, direct_only) in &lights {
        // A fire's lights are direct only: GI takes its glow from its particles.
        if direct_only {
            continue;
        }
        let height = gi_height(height, unit);
        match inject {
            None => push_gi_light(&mut out, light, node, height, time, &region, &mesh_known),
            Some(strengths) => {
                push_injected_light(&mut out, light, node, strengths, &region, &mesh_known)
            }
        }
    }
    out.gi_lights.extend(discs.into_inner());
    finish_stats(&mut out);
    out
}

/// Adds a light to GI's inject draws, emitting what it draws on any GI layer kind (`DECISIONS.md`,
/// "3b-GI M3, part (b)"). Point lights go to K2's table instead; natively a light ray is dust
/// instead (M9).
fn push_gi_light(
    out: &mut Batches,
    light: &Light,
    node: Affine,
    height: f32,
    time: f64,
    region: &impl Fn(TextureId) -> Option<Region>,
    mesh_known: &impl Fn(MeshId) -> bool,
) {
    let emits = |level| Shading {
        fog: [0.0, 0.0, 1.0, 0.0],
        fog_ramp: [0.0, 0.0, 0.0, level],
        light: [0.0, 0.0, 0.0, height],
    };
    let (source, instance) = match light {
        Light::Point(point) => {
            if point.check().is_err() {
                out.stats.skipped += 1;
            } else {
                out.gi_lights.push(light_instance(point, node));
            }
            return;
        }
        Light::Ray(ray) => {
            if ray.check().is_err() {
                out.stats.skipped += 1;
                return;
            }
            // Natively a light ray is dust, a medium only with density, drawn lit by GI rather
            // than emitting (M9; `DECISIONS.md`, "3b-GI M9, participating media", rays): its
            // color's alpha says so to the inject pass. On the web it emits as before, for now.
            let mut instance = ray_instance(ray, node, time);
            if !cfg!(target_arch = "wasm32") {
                if ray.density <= 0.0 {
                    return;
                }
                instance.color[3] = 1.0;
            }
            let n = out.ray_instances.len() as u32;
            out.ray_instances.push(instance);
            push_draw(&mut out.draws, Source::Rays, n);
            return;
        }
        Light::Sprite(sprite) => {
            let shading = emits(gi_mip_level(sprite, &node));
            match sprite_instance(sprite, node, region, shading, None) {
                Some(drawn) => drawn,
                None => {
                    out.stats.skipped += 1;
                    return;
                }
            }
        }
        Light::Mesh { mesh, tint } => {
            if !mesh_known(*mesh) {
                out.stats.skipped += 1;
                return;
            }
            match mesh_instance(*mesh, *tint, node, emits(0.0)) {
                Some(drawn) => drawn,
                None => return,
            }
        }
    };
    let n = out.instances.len() as u32;
    out.instances.push(instance);
    push_draw(&mut out.draws, source, n);
}

/// A light injected into another group's GI domain at `strength` (M11's option D): a point or
/// spot light into K2's table, its color scaled; a shape light as emitting art (mode 3, the
/// strength in fog_ramp.x). Light rays are dust natively and add nothing.
fn push_injected_light(
    out: &mut Batches,
    light: &Light,
    node: Affine,
    Injected { lights, art }: Injected,
    region: &impl Fn(TextureId) -> Option<Region>,
    mesh_known: &impl Fn(MeshId) -> bool,
) {
    let emits = |level| Shading {
        fog: [0.0, 0.0, 3.0, 0.0],
        fog_ramp: [art, 0.0, 0.0, level],
        light: [0.0, 0.0, 0.0, -1.0],
    };
    let (source, instance) = match light {
        Light::Point(point) => {
            if point.check().is_ok() {
                let mut instance = light_instance(point, node);
                for c in &mut instance.color[..3] {
                    *c *= lights;
                }
                out.gi_lights.push(instance);
            }
            return;
        }
        Light::Ray(_) => return,
        Light::Sprite(sprite) => {
            match sprite_instance(
                sprite,
                node,
                region,
                emits(gi_mip_level(sprite, &node)),
                None,
            ) {
                Some(drawn) => drawn,
                None => return,
            }
        }
        Light::Mesh { mesh, tint } => {
            if !mesh_known(*mesh) {
                return;
            }
            match mesh_instance(*mesh, *tint, node, emits(0.0)) {
                Some(drawn) => drawn,
                None => return,
            }
        }
    };
    let n = out.instances.len() as u32;
    out.instances.push(instance);
    push_draw(&mut out.draws, source, n);
}

/// A GI inject instance's height (M10; `DECISIONS.md`, "3b-GI M10, height-aware occlusion"): a
/// node's [`crate::gi::GiNode::height`] in GI texels (`unit` per world unit), at least 0, or -1 for
/// none, which height-aware domains read as a full-height occluder and a receiver or emitter at 0.
pub fn gi_height(height: Option<f32>, unit: f32) -> f32 {
    match height {
        Some(h) => (h * unit).max(0.0),
        None => -1.0,
    }
}

/// The mip level at which a sprite's art covers one GI texel's footprint: log2 of art texels per
/// GI texel along its longer drawn side, at least 0 (0 for other visuals).
fn gi_mip_level(sprite: &Sprite, node: &Affine) -> f32 {
    let [a, b, c, d, ..] = node.m;
    let (w, h) = sprite.size;
    let across = (a * a + b * b).sqrt() * w;
    let down = (c * c + d * d).sqrt() * h;
    let per = (sprite.source.width / across).max(sprite.source.height / down);
    if per.is_finite() && per > 1.0 {
        engine_core::math::log2(per) as f32
    } else {
        0.0
    }
}

/// A light `batch_items` hands back: the light, its node's transform, its layer, and its node's
/// [`crate::gi::GiNode::height`], its time ([`DrawItem::time`]), and whether it lights directly
/// only (a fire's, `DECISIONS.md`, "3c step 6, fire lights": GI skips it).
pub type ItemLight = (Light, Affine, i32, Option<f32>, f64, bool);

/// Counts a batch's draws and instances into its stats.
/// A sprite's or mesh's halo, drawn just before it, and its silhouette in the mask.
fn push_halo(out: &mut Batches, item: &DrawItem, source: Source, instance: &Instance) {
    let mesh = match source {
        Source::Page(_) => None,
        Source::Mesh { mesh, bucket } => Some((mesh, bucket)),
        _ => return,
    };
    let id = (out.halo_instances.len() + 1) as f32;
    let premultiplied = |c: crate::color::Color| [c.r * c.a, c.g * c.a, c.b * c.a, c.a];
    let (outline, width) = item.outline.map_or(([0.0; 4], 0.0), |o| {
        (premultiplied(o.color), o.width as f32)
    });
    let (glow, radius) = item.glow.map_or(([0.0; 4], 0.0), |g| {
        (premultiplied(g.color), g.radius as f32)
    });
    let n = out.halo_instances.len() as u32;
    out.halo_instances.push(HaloInstance {
        affine: instance.affine,
        bounds: [0.0, 0.0, 1.0, 1.0],
        outline,
        glow,
        params: [id, width, radius, 0.0],
    });
    out.halo_meshes.push(mesh);
    push_draw(&mut out.draws, Source::Halo, n);
    let m = out.mask_instances.len() as u32;
    out.mask_instances.push(Instance {
        tint: [id, 0.0, 0.0, 1.0],
        ..*instance
    });
    push_draw(&mut out.mask_draws, source, m);
}

fn finish_stats(out: &mut Batches) {
    let all = || {
        out.draws
            .iter()
            .chain(&out.light_draws)
            .chain(&out.distortion_draws)
    };
    out.stats.draws = all().count() as u32;
    out.stats.mesh_draws = all()
        .filter(|d| matches!(d.source, Source::Mesh { .. }))
        .count() as u32;
    out.stats.instances = (out.instances.len()
        + out.text_instances.len()
        + out.light_instances.len()
        + out.ray_instances.len()
        + out.particle_instances.len()
        + out.distortion_instances.len()
        + out.ground_instances.len()) as u32;
}

/// Adds a light's instance and light draw, or counts it skipped.
fn push_light(
    out: &mut Batches,
    light: &Light,
    node: Affine,
    ambient: [f32; 4],
    time: f64,
    region: &impl Fn(TextureId) -> Option<Region>,
    mesh_known: &impl Fn(MeshId) -> bool,
) {
    let clear = Shading::default();
    let (source, instance) = match light {
        Light::Point(point) => {
            if point.check().is_err() {
                out.stats.skipped += 1;
                return;
            }
            let n = out.light_instances.len() as u32;
            out.light_instances.push(light_instance(point, node));
            push_draw(&mut out.light_draws, Source::Lights, n);
            return;
        }
        Light::Ray(ray) => {
            if ray.check().is_err() {
                out.stats.skipped += 1;
                return;
            }
            let n = out.ray_instances.len() as u32;
            out.ray_instances.push(RayInstance {
                ambient,
                ..ray_instance(ray, node, time)
            });
            push_draw(&mut out.light_draws, Source::Rays, n);
            return;
        }
        Light::Sprite(sprite) => match sprite_instance(sprite, node, region, clear, None) {
            Some(drawn) => drawn,
            None => {
                out.stats.skipped += 1;
                return;
            }
        },
        Light::Mesh { mesh, tint } => {
            if !mesh_known(*mesh) {
                out.stats.skipped += 1;
                return;
            }
            match mesh_instance(*mesh, *tint, node, clear) {
                Some(drawn) => drawn,
                None => return,
            }
        }
    };
    let n = out.instances.len() as u32;
    out.instances.push(instance);
    push_draw(&mut out.light_draws, source, n);
}

/// A sprite's or mesh's step motion in viewport pixels: through the pass's views and the
/// item's transforms at the previous and current steps.
fn item_motion(pass: &PassFrame, item: &DrawItem) -> [f32; 6] {
    let quad = match item.visual {
        Visual::Sprite(sprite) => {
            let (w, h) = sprite.size;
            Affine {
                m: [w, 0.0, 0.0, h, -sprite.anchor.0 * w, -sprite.anchor.1 * h],
            }
        }
        _ => Affine::IDENTITY,
    };
    let at = |view: Affine, transform: Affine| view.then_local(transform).then_local(quad);
    let previous = at(pass.views.0, item.previous);
    let current = at(pass.views.1, item.current);
    crate::motion::step_motion(previous, current).map(|v| v as f32)
}

/// Adds a distortion's instance and offset-buffer draw, or counts it skipped. Strengths and
/// sizes reach the GPU in viewport pixels through the node's drawn scale.
fn push_distortion(
    out: &mut Batches,
    distortion: &Distortion,
    node: Affine,
    time: f64,
    region: &impl Fn(TextureId) -> Option<Region>,
) {
    if distortion.check().is_err() {
        out.stats.skipped += 1;
        return;
    }
    let drawn = scale(&node.m);
    let (source, instance) = match *distortion {
        Distortion::Texture { sprite, strength } => {
            let Some((Source::Page(page), sprite)) =
                sprite_instance(&sprite, node, region, Shading::default(), None)
            else {
                out.stats.skipped += 1;
                return;
            };
            let instance = DistortionInstance {
                affine: sprite.affine,
                uv: sprite.uv,
                params: [0.0, (strength * drawn) as f32, 0.0, 0.0],
                extra: [0.0; 4],
            };
            (Source::DistortPage(page), instance)
        }
        Distortion::Haze {
            size,
            strength,
            scale: cell,
            speed,
        } => {
            let quad = Affine {
                m: [size.0, 0.0, 0.0, size.1, 0.0, 0.0],
            };
            let instance = DistortionInstance {
                affine: node.then_local(quad).m.map(|v| v as f32),
                uv: [0.0; 4],
                params: [
                    1.0,
                    (strength * drawn) as f32,
                    (size.0 / cell) as f32,
                    (size.1 / cell) as f32,
                ],
                extra: [(time * speed / cell) as f32, 0.0, 0.0, 0.0],
            };
            (Source::Distort, instance)
        }
        Distortion::Ring {
            radius,
            width,
            strength,
        } => {
            let half = radius + width / 2.0;
            let quad = Affine {
                m: [2.0 * half, 0.0, 0.0, 2.0 * half, -half, -half],
            };
            let instance = DistortionInstance {
                affine: node.then_local(quad).m.map(|v| v as f32),
                uv: [0.0; 4],
                params: [
                    2.0,
                    (strength * drawn) as f32,
                    (radius / half) as f32,
                    (width / half) as f32,
                ],
                extra: [0.0; 4],
            };
            (Source::Distort, instance)
        }
    };
    let n = out.distortion_instances.len() as u32;
    out.distortion_instances.push(instance);
    push_draw(&mut out.distortion_draws, source, n);
}
