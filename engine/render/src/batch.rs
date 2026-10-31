//! Batching (`DECISIONS.md`, "Sprites and atlases" and "Shapes"): a [`Frame`] becomes instances
//! in draw order (the world pass, then the screen pass), with one instanced draw per run of
//! consecutive sprites on the same atlas page, or of the same mesh at the same zoom bucket.
//!
//! Each instance is a 2×3 affine (computed in f64, stored as f32), a UV rectangle and a linear
//! premultiplied tint. For a sprite the affine maps the unit quad to logical viewport pixels;
//! for a mesh it maps the shape's own units to them, and the UVs are unused.

use crate::scene::{Frame, MeshId, TextureId, Visual};
use crate::shapes::bucket;
use crate::transform::Affine;
use std::ops::Range;

/// The size of one instance in the vertex buffer (WebGL2 allows strides up to 255).
pub const INSTANCE_BYTES: u64 = 56;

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
}

impl Instance {
    /// The vertex-buffer bytes: every field in order, little-endian f32.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(INSTANCE_BYTES as usize);
        self.write(&mut bytes);
        bytes
    }

    pub(crate) fn write(&self, bytes: &mut Vec<u8>) {
        for v in self.affine.iter().chain(&self.uv).chain(&self.tint) {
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
}

/// One instanced draw: a run of instances with one source.
#[derive(Clone, Debug, PartialEq)]
pub struct Draw {
    pub source: Source,
    pub instances: Range<u32>,
}

/// What a frame drew. `draws` counts every draw, `mesh_draws` those of meshes, and `skipped`
/// the sprites and meshes whose id isn't loaded.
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
    pub draws: Vec<Draw>,
    pub stats: Stats,
}

/// The larger of the affine's two axis scales.
fn scale(m: &[f64; 6]) -> f64 {
    let [a, b, c, d, ..] = *m;
    (a * a + b * b).sqrt().max((c * c + d * d).sqrt())
}

/// Batches `frame`, looking up textures with `region` and meshes with `mesh_known`. A mesh
/// drawn at zero (or non-finite) scale draws nothing and isn't counted.
pub fn batch(
    frame: &Frame,
    region: impl Fn(TextureId) -> Option<Region>,
    mesh_known: impl Fn(MeshId) -> bool,
) -> Batches {
    let mut out = Batches::default();
    for pass in [&frame.world, &frame.screen] {
        for item in &pass.items {
            let (source, instance) = match item.visual {
                Visual::Group => continue,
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
                    };
                    (Source::Mesh { mesh, bucket }, instance)
                }
            };
            let n = out.instances.len() as u32;
            out.instances.push(instance);
            match out.draws.last_mut() {
                Some(d) if d.source == source => d.instances.end = n + 1,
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
    out.stats.instances = out.instances.len() as u32;
    out
}
