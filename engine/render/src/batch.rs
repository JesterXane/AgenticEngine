//! Batching (`DECISIONS.md`, "Sprites and atlases" and "Shapes"): a [`Frame`] becomes instances
//! in draw order (the world pass, then the screen pass), with one instanced draw per run of
//! consecutive sprites on the same atlas page, or of the same mesh at the same zoom bucket.
//!
//! Each instance is a 2×3 affine (computed in f64, stored as f32), a UV rectangle, a linear
//! premultiplied tint and its layer's fog ([`crate::fog`]). For a sprite the affine maps the
//! unit quad to logical viewport pixels; for a mesh it maps the shape's own units to them, and
//! the UVs are unused. The fog's heights are mapped into logical viewport pixels through the
//! pass's view, which never rotates (a [`crate::scene::View`] has a center and a zoom).
//!
//! Text goes in its own instances ([`TextInstance`]), one per drawn glyph, and its draws
//! ([`Source::Font`]) index those. A text with a shadow draws all its shadow glyphs first.

use crate::color::Color;
use crate::fog::{Fog, fog_at};
use crate::scene::{Frame, MeshId, PassFrame, TextId, TextureId, Visual};
use crate::shapes::bucket;
use crate::text::TextLayout;
use crate::transform::Affine;
use std::ops::Range;

/// The size of one instance in the vertex buffer (WebGL2 allows strides up to 255).
pub const INSTANCE_BYTES: u64 = 88;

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
}

impl Instance {
    /// The vertex-buffer bytes: every field in order, little-endian f32.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(INSTANCE_BYTES as usize);
        self.write(&mut bytes);
        bytes
    }

    pub(crate) fn write(&self, bytes: &mut Vec<u8>) {
        let fields = [&self.uv, &self.tint, &self.fog, &self.fog_ramp];
        for v in self.affine.iter().chain(fields.into_iter().flatten()) {
            bytes.extend(v.to_le_bytes());
        }
    }
}

/// The size of one text instance in the vertex buffer.
pub const TEXT_INSTANCE_BYTES: u64 = 120;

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
    /// The glyph's fog, as for sprites.
    pub fog: [f32; 4],
    pub fog_ramp: [f32; 4],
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
        ];
        for v in self.affine.iter().chain(fields.into_iter().flatten()) {
            bytes.extend(v.to_le_bytes());
        }
    }
}

/// Where a texture lives: its page, its top-left texel there, and the page's size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub page: u32,
    pub origin: (f64, f64),
    pub page_size: (f64, f64),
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
}

/// One instanced draw: a run of instances with one source.
#[derive(Clone, Debug, PartialEq)]
pub struct Draw {
    pub source: Source,
    pub instances: Range<u32>,
}

/// What a frame drew. `draws` counts every draw, `mesh_draws` those of meshes, `instances`
/// both kinds of instance, and `skipped` the sprites, meshes and texts whose id isn't loaded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub draws: u32,
    pub mesh_draws: u32,
    pub instances: u32,
    pub skipped: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Batches {
    pub instances: Vec<Instance>,
    pub text_instances: Vec<TextInstance>,
    pub draws: Vec<Draw>,
    pub stats: Stats,
}

impl Batches {
    /// Adds `other`'s draws after these, never merged with them (they may go to another
    /// target), with their instance ranges shifted past these instances. Returns the range of
    /// the added draws.
    pub fn append(&mut self, other: Batches) -> Range<usize> {
        let start = self.draws.len();
        let sprites = self.instances.len() as u32;
        let texts = self.text_instances.len() as u32;
        for mut draw in other.draws {
            let base = match draw.source {
                Source::Font(_) => texts,
                Source::Page(_) | Source::Mesh { .. } => sprites,
            };
            draw.instances = draw.instances.start + base..draw.instances.end + base;
            self.draws.push(draw);
        }
        self.instances.extend(other.instances);
        self.text_instances.extend(other.text_instances);
        self.stats.draws += other.stats.draws;
        self.stats.mesh_draws += other.stats.mesh_draws;
        self.stats.instances += other.stats.instances;
        self.stats.skipped += other.stats.skipped;
        start..self.draws.len()
    }
}

/// An instance's fog fields for `fog` seen through `view` (all 0 without fog).
pub(crate) fn fog_fields(fog: Option<Fog>, view: &Affine) -> ([f32; 4], [f32; 4]) {
    let Some(fog) = fog else {
        return ([0.0; 4], [0.0; 4]);
    };
    // A view has no rotation: world y lands on d y + f.
    let [_, _, _, d, _, f] = view.m;
    let (y0, y1) = (d * fog.heights.0 + f, d * fog.heights.1 + f);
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

/// Adds a text's glyph instances (shadows first) and their draws.
pub(crate) fn push_text(
    out: &mut Batches,
    text: &TextLayout,
    first_page: u32,
    node: Affine,
    drawn: f64,
    tint: Color,
    (fog, fog_ramp): ([f32; 4], [f32; 4]),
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
                fog,
                fog_ramp,
            });
            let source = Source::Font(first_page + g.page);
            match out.draws.last_mut() {
                Some(d) if d.source == source && d.instances.end == n => d.instances.end = n + 1,
                _ => out.draws.push(Draw {
                    source,
                    instances: n..n + 1,
                }),
            }
        }
    }
}

/// The larger of the affine's two axis scales: how many viewport pixels a unit is drawn.
pub(crate) fn scale(m: &[f64; 6]) -> f64 {
    let [a, b, c, d, ..] = *m;
    (a * a + b * b).sqrt().max((c * c + d * d).sqrt())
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

/// Batches `passes` in order, as [`batch`] does a frame's two passes.
pub fn batch_passes<'a>(
    passes: &[&PassFrame],
    region: impl Fn(TextureId) -> Option<Region>,
    mesh_known: impl Fn(MeshId) -> bool,
    text: impl Fn(TextId, f64) -> Option<(&'a TextLayout, u32)>,
) -> Batches {
    let mut out = Batches::default();
    for &pass in passes {
        for item in &pass.items {
            let fog = fog_fields(fog_at(&pass.fog, item.layer), &pass.view);
            let (source, instance) = match item.visual {
                Visual::Group => continue,
                Visual::Text { text: id, tint } => {
                    let node = pass.view.then_local(item.transform);
                    let drawn = scale(&node.m);
                    let Some((laid_out, first_page)) = text(id, drawn) else {
                        out.stats.skipped += 1;
                        continue;
                    };
                    if !(drawn.is_finite() && drawn > 0.0) {
                        continue;
                    }
                    push_text(&mut out, laid_out, first_page, node, drawn, tint, fog);
                    continue;
                }
                Visual::Sprite(sprite) => {
                    let Some(r) = region(sprite.texture) else {
                        out.stats.skipped += 1;
                        continue;
                    };
                    let (w, h) = sprite.size;
                    let quad = Affine {
                        m: [w, 0.0, 0.0, h, -sprite.anchor.0 * w, -sprite.anchor.1 * h],
                    };
                    let m = pass.view.then_local(item.transform).then_local(quad).m;
                    let src = sprite.source;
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
                        fog: fog.0,
                        fog_ramp: fog.1,
                    };
                    (Source::Page(r.page), instance)
                }
                Visual::Mesh { mesh, tint } => {
                    if !mesh_known(mesh) {
                        out.stats.skipped += 1;
                        continue;
                    }
                    let m = pass.view.then_local(item.transform).m;
                    let Some(bucket) = bucket(scale(&m)) else {
                        continue;
                    };
                    let instance = Instance {
                        affine: m.map(|x| x as f32),
                        uv: [0.0; 4],
                        tint: [tint.r, tint.g, tint.b, tint.a],
                        fog: fog.0,
                        fog_ramp: fog.1,
                    };
                    (Source::Mesh { mesh, bucket }, instance)
                }
            };
            let n = out.instances.len() as u32;
            out.instances.push(instance);
            match out.draws.last_mut() {
                Some(d) if d.source == source && d.instances.end == n => d.instances.end = n + 1,
                _ => out.draws.push(Draw {
                    source,
                    instances: n..n + 1,
                }),
            }
        }
    }
    out.stats.draws = out.draws.len() as u32;
    out.stats.mesh_draws = out
        .draws
        .iter()
        .filter(|d| matches!(d.source, Source::Mesh { .. }))
        .count() as u32;
    out.stats.instances = (out.instances.len() + out.text_instances.len()) as u32;
    out
}
