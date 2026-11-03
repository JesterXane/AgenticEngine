//! 2D global illumination's settings (`DECISIONS.md`, the "3b-GI M2" rows; `docs/design/2d-gi.md`,
//! sections 2.2 and 7): the renderer's [`Gi`], the scene's per-layer [`GiLayers`] ranges, each
//! node's [`GiNode`] override, and [`role`], what each drawn item does in GI.
//!
//! - Layers occlude by default, and their glows and emitter nodes emit. `occluding` ranges say the
//!   same explicitly, `emissive_only` ranges emit but never occlude, `none` ranges do neither.
//! - Sprites occlude by their art's alpha × tint alpha and meshes by their vertex colors' alpha,
//!   binary at coverage × alpha ≥ 0.5 unless a node says otherwise. Text never occludes or emits
//!   without an override. Lights, rays, distortion and groups never do.
//! - Glows (alpha 0) never occlude, and emit what they draw where their layer emits.
//! - An emitter node emits its color where its art covers, and occludes by its layer's rule.
//! - Overrides win over the layer.

use crate::color::Color;
use crate::scene::{DrawItem, View, Visual};
use std::ops::RangeInclusive;

/// How a GI domain is sized and sampled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GiQuality {
    /// GI texels per output pixel, above 0 and at most 1.
    pub scale: f32,
    /// Cascade 0's probe spacing in GI texels, at least 1 (used from M3).
    pub spacing: u32,
    /// How far the domain reaches past the view on each side, as a share of the view, at least 0.
    pub margin: f32,
}

/// A quality preset (`DECISIONS.md`, "3b-GI design approvals" and "3b-GI M2, part (a)").
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GiPreset {
    /// GI scale 1/4, probes 1 apart.
    Low,
    /// GI scale 1/2, probes 2 apart.
    Medium,
    /// Full scale, probes 1 apart.
    High,
    Custom(GiQuality),
}

impl GiPreset {
    pub fn quality(&self) -> GiQuality {
        let preset = |scale, spacing| GiQuality {
            scale,
            spacing,
            margin: 0.25,
        };
        match *self {
            GiPreset::Low => preset(0.25, 1),
            GiPreset::Medium => preset(0.5, 2),
            GiPreset::High => preset(1.0, 1),
            GiPreset::Custom(quality) => quality,
        }
    }
}

/// Layer groups (by their index in [`crate::renderer::Renderer::set_groups`]) that get GI, each
/// in its own domain (cross-group light is M11's).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GiDomain {
    pub first: usize,
    pub last: usize,
}

impl GiDomain {
    pub fn group(groups: RangeInclusive<usize>) -> GiDomain {
        GiDomain {
            first: *groups.start(),
            last: *groups.end(),
        }
    }
}

/// Where a GI domain lies: its top-left corner and its texel's side in world units, and its size
/// in texels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Domain {
    pub origin: (f64, f64),
    pub texel: f64,
    pub size: (u32, u32),
}

/// The domain for a group seen through `view` in a viewport of `viewport` logical pixels, at
/// `pixels_per_logical` output pixels each (`DECISIONS.md`, "3b-GI M2"; design 4.2). The texel
/// is 1 / (zoom × pixels per logical pixel × scale) world units, with the zoom rounded to a power
/// of two so zooming doesn't move the grid every frame. The domain covers the view plus the
/// quality's margin on each side, its edges snapped outward to whole texels, so panning never
/// moves the grid.
pub fn domain(
    view: View,
    viewport: (f64, f64),
    pixels_per_logical: f64,
    quality: GiQuality,
) -> Domain {
    use engine_core::math::{exp2, log2};
    let zoom = exp2(log2(view.zoom).round());
    let texel = 1.0 / (zoom * pixels_per_logical * quality.scale as f64);
    let reach = 0.5 + quality.margin as f64;
    let axis = |center: f64, extent: f64| {
        let half = extent / view.zoom * reach;
        let start = ((center - half) / texel).floor();
        let end = ((center + half) / texel).ceil();
        (start * texel, (end - start) as u32)
    };
    let (x, w) = axis(view.center.0, viewport.0);
    let (y, h) = axis(view.center.1, viewport.1);
    Domain {
        origin: (x, y),
        texel,
        size: (w, h),
    }
}

/// The map from world units to `domain`'s texels, its top-left corner at 0, 0.
pub fn domain_view(domain: &Domain) -> crate::transform::Affine {
    let t = domain.texel;
    crate::transform::Affine {
        m: [
            1.0 / t,
            0.0,
            0.0,
            1.0 / t,
            -domain.origin.0 / t,
            -domain.origin.1 / t,
        ],
    }
}

/// A GI debug view ([`crate::renderer::Renderer::set_gi_debug`]), drawn in place of each GI
/// group's items through its own view (`DECISIONS.md`, "3b-GI M2").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GiDebug {
    /// Albedo where texels occlude, scaled by 1 − transmittance (the albedo target); black where
    /// clear.
    Occlusion,
    /// Emission, through the normal final pass.
    Emission,
    /// The signed distance field: outside, grey rising with distance (saturating at 48 GI
    /// texels) with a darker line every 8; inside, red deepening with depth.
    DistanceField,
}

/// One cascade of a domain (`DECISIONS.md`, "3b-GI M3" rows): its probe spacing in GI texels,
/// the side of each probe's block of direction texels (its 4^(i+1) directions), how many probes
/// across and down, and its interval, start and length in GI texels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cascade {
    pub spacing: u32,
    pub block: u32,
    pub probes: (u32, u32),
    pub start: f64,
    pub length: f64,
}

/// A domain's cascades, cascade 0 first: 4 directions at `spacing`, each level 4× the
/// directions and 2× the spacing, intervals t0 × 4^i end to end with t0 = `spacing`, and N the
/// fewest levels reaching the diagonal; the top may overrun it, and its rays stop at the domain's
/// edge (`DECISIONS.md`, "3b-GI M3, the intervals").
pub fn cascades(size: (u32, u32), spacing: u32) -> Vec<Cascade> {
    let (w, h) = (size.0 as f64, size.1 as f64);
    let diagonal = (w * w + h * h).sqrt();
    let spacing = spacing.max(1);
    let t0 = spacing as f64;
    // 1 + 4 + … + 4^(n−1), the levels' lengths in units of t0.
    let reach = |n: u32| ((1u64 << (2 * n)) - 1) as f64 / 3.0;
    let mut levels = 1u32;
    while t0 * reach(levels) < diagonal {
        levels += 1;
    }
    let mut start = 0.0;
    (0..levels)
        .map(|i| {
            let scale = 1u32 << i;
            let length = t0 * (scale * scale) as f64;
            let cascade = Cascade {
                spacing: spacing * scale,
                block: 2 * scale,
                probes: (
                    size.0.div_ceil(spacing * scale),
                    size.1.div_ceil(spacing * scale),
                ),
                start,
                length,
            };
            start += length;
            cascade
        })
        .collect()
}

/// What rays leaving a domain see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GiSky {
    /// The layer's ambient light (decided; used from M3).
    Ambient,
}

/// The renderer's GI settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Gi {
    pub preset: GiPreset,
    pub domains: Vec<GiDomain>,
    /// How much of bounced light counts, at least 0 (0: direct light only; used from M4).
    pub bounce: f32,
    pub sky: GiSky,
}

impl Gi {
    /// At least one domain, none empty or overlapping; bounce finite and at least 0; a custom
    /// preset's scale above 0 and at most 1, spacing at least 1, margin finite and at least 0.
    pub fn check(&self) -> Result<(), String> {
        if !(self.bounce.is_finite() && self.bounce >= 0.0) {
            return Err(format!(
                "GI bounce {} isn't finite and at least 0",
                self.bounce
            ));
        }
        if self.domains.is_empty() {
            return Err("GI needs at least one domain".into());
        }
        let mut domains = self.domains.clone();
        domains.sort_by_key(|d| d.first);
        for (k, d) in domains.iter().enumerate() {
            if d.first > d.last {
                return Err(format!("GI domain {}..={} is empty", d.first, d.last));
            }
            if k > 0 && d.first <= domains[k - 1].last {
                return Err(format!("GI domains overlap at group {}", d.first));
            }
        }
        let q = self.preset.quality();
        if !(q.scale > 0.0 && q.scale <= 1.0) {
            return Err(format!("GI scale {} isn't above 0 and at most 1", q.scale));
        }
        if q.spacing < 1 {
            return Err("GI probe spacing must be at least 1".into());
        }
        if !(q.margin.is_finite() && q.margin >= 0.0) {
            return Err(format!(
                "GI margin {} isn't finite and at least 0",
                q.margin
            ));
        }
        Ok(())
    }
}

/// How an occluding node turns its coverage × alpha into occlusion (design 2.2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Occlusion {
    /// Opaque where coverage × alpha is at least `threshold` (above 0, at most 1), clear elsewhere.
    Binary { threshold: f32 },
    /// Coverage × alpha as partial transmittance, tinted by the node's color.
    Transmittance,
}

/// What a node does in GI, overriding its layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GiNodeKind {
    Occluder(Occlusion),
    /// Emits this color (linear, at least 0) where its art covers.
    Emitter(Color),
    /// Neither occludes nor emits.
    None,
}

/// A node's GI override: what it does, the albedo it reflects with (else its art's color ×
/// tint), and its height toward the viewer in world units (used from M10).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GiNode {
    pub kind: GiNodeKind,
    pub albedo: Option<Color>,
    pub height: f32,
}

impl GiNode {
    fn of(kind: GiNodeKind) -> GiNode {
        GiNode {
            kind,
            albedo: None,
            height: 0.0,
        }
    }

    pub fn occluder(occlusion: Occlusion) -> GiNode {
        GiNode::of(GiNodeKind::Occluder(occlusion))
    }

    pub fn emitter(color: Color) -> GiNode {
        GiNode::of(GiNodeKind::Emitter(color))
    }

    pub fn none() -> GiNode {
        GiNode::of(GiNodeKind::None)
    }

    pub fn albedo(mut self, albedo: Color) -> GiNode {
        self.albedo = Some(albedo);
        self
    }

    pub fn height(mut self, height: f32) -> GiNode {
        self.height = height;
        self
    }

    /// A binary threshold above 0 and at most 1; an emitter's color finite and at least 0; an
    /// albedo's color 0 to 1; a finite height.
    pub fn check(&self) -> Result<(), String> {
        let rgb = |c: Color| [c.r, c.g, c.b];
        match self.kind {
            GiNodeKind::Occluder(Occlusion::Binary { threshold }) => {
                if !(threshold > 0.0 && threshold <= 1.0) {
                    return Err(format!(
                        "GI threshold {threshold} isn't above 0 and at most 1"
                    ));
                }
            }
            GiNodeKind::Emitter(color) => {
                if !rgb(color).iter().all(|v| v.is_finite() && *v >= 0.0) {
                    return Err(format!("GI emitter {color:?} isn't finite and at least 0"));
                }
            }
            GiNodeKind::Occluder(Occlusion::Transmittance) | GiNodeKind::None => {}
        }
        if let Some(albedo) = self.albedo
            && !rgb(albedo).iter().all(|v| (0.0..=1.0).contains(v))
        {
            return Err(format!("GI albedo {albedo:?} isn't 0 to 1"));
        }
        if !self.height.is_finite() {
            return Err(format!("GI height {} isn't finite", self.height));
        }
        Ok(())
    }
}

/// What a range of layers does in GI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GiLayerKind {
    /// Occludes; glows and emitter nodes emit (also what uncovered layers do).
    Occluding,
    /// Glows and emitter nodes emit; nothing occludes.
    EmissiveOnly,
    /// Neither occludes nor emits.
    None,
}

/// A range of layers, `first` to `last` inclusive, and what they do in GI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GiLayers {
    pub kind: GiLayerKind,
    pub first: i32,
    pub last: i32,
}

impl GiLayers {
    fn of(kind: GiLayerKind, layers: RangeInclusive<i32>) -> GiLayers {
        GiLayers {
            kind,
            first: *layers.start(),
            last: *layers.end(),
        }
    }

    pub fn occluding(layers: RangeInclusive<i32>) -> GiLayers {
        GiLayers::of(GiLayerKind::Occluding, layers)
    }

    pub fn emissive_only(layers: RangeInclusive<i32>) -> GiLayers {
        GiLayers::of(GiLayerKind::EmissiveOnly, layers)
    }

    pub fn none(layers: RangeInclusive<i32>) -> GiLayers {
        GiLayers::of(GiLayerKind::None, layers)
    }
}

/// The ranges sorted by their first layer; an empty or overlapping range is refused.
pub fn validate(ranges: &[GiLayers]) -> Result<Vec<GiLayers>, String> {
    let mut sorted = ranges.to_vec();
    sorted.sort_by_key(|r| r.first);
    for (k, r) in sorted.iter().enumerate() {
        if r.first > r.last {
            return Err(format!("GI layers {}..={} are empty", r.first, r.last));
        }
        if k > 0 && r.first <= sorted[k - 1].last {
            return Err(format!("GI layer ranges overlap at layer {}", r.first));
        }
    }
    Ok(sorted)
}

/// What `layer` does under `ranges` (sorted): its range's kind, occluding if none covers it.
pub fn kind_at(ranges: &[GiLayers], layer: i32) -> GiLayerKind {
    ranges
        .iter()
        .find(|r| r.first <= layer && layer <= r.last)
        .map_or(GiLayerKind::Occluding, |r| r.kind)
}

/// What an item emits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Emission {
    /// What it draws (a glow).
    Art,
    /// This color where its art covers (an emitter node).
    Color(Color),
}

/// What an item does in GI: how it occludes, what it emits, and an albedo overriding its art's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Role {
    pub occludes: Option<Occlusion>,
    pub emits: Option<Emission>,
    pub albedo: Option<Color>,
}

impl Role {
    pub const NONE: Role = Role {
        occludes: None,
        emits: None,
        albedo: None,
    };
}

/// The occlusion layers apply by default (design 2.2).
const DEFAULT: Occlusion = Occlusion::Binary { threshold: 0.5 };

/// What `item` does in GI under the world's `ranges` (sorted), by the rules in this module's
/// documentation.
pub fn role(item: &DrawItem, ranges: &[GiLayers]) -> Role {
    let (drawn, glow) = match item.visual {
        Visual::Sprite(s) => (true, s.tint.a == 0.0),
        Visual::Mesh { tint, .. } => (true, tint.a == 0.0),
        Visual::Text { .. } => (false, false),
        Visual::Group | Visual::Light(_) | Visual::Ray(_) | Visual::Distortion(_) => {
            return Role::NONE;
        }
    };
    let kind = kind_at(ranges, item.layer);
    let occludes_here = drawn && !glow && kind == GiLayerKind::Occluding;
    let emits_here = drawn && glow && kind != GiLayerKind::None;
    let layer_role = Role {
        occludes: occludes_here.then_some(DEFAULT),
        emits: emits_here.then_some(Emission::Art),
        albedo: None,
    };
    let Some(node) = item.gi else {
        return layer_role;
    };
    let albedo = node.albedo;
    match node.kind {
        GiNodeKind::None => Role::NONE,
        GiNodeKind::Occluder(occlusion) => Role {
            occludes: Some(occlusion),
            emits: layer_role.emits,
            albedo,
        },
        GiNodeKind::Emitter(color) => Role {
            occludes: (kind == GiLayerKind::Occluding).then_some(DEFAULT),
            emits: Some(Emission::Color(color)),
            albedo,
        },
    }
}
