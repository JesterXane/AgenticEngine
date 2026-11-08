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
use crate::transform::Affine;
use std::ops::RangeInclusive;

/// How a GI domain is sized and sampled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GiQuality {
    /// GI texels per output pixel, above 0 and at most 4.
    pub scale: f32,
    /// Cascade 0's probe spacing in GI texels, at least 1 (used from M3).
    pub spacing: u32,
    /// How far the domain reaches past the view on each side, as a share of the view, at least 0.
    pub margin: f32,
    /// Rays each direction of each probe averages, at least 1. More soften small emitters' ringing.
    pub rays: u32,
    /// Cascade levels with probe spacing under this use the bilinear fix, the rest a plain merge
    /// ([`GI_FIX_UNDER`] by default). [`GI_FIX_ALWAYS`] fixes every level.
    pub fix_under: u32,
}

/// A quality preset (`DECISIONS.md`, "3b-GI design approvals" and "3b-GI M2, part (a)").
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GiPreset {
    /// GI scale 1/4, probes 1 apart.
    Low,
    /// GI scale 1/2, probes 2 apart.
    Medium,
    /// GI scale 1/2, probes 1 apart (`DECISIONS.md`, "3b-GI, the cost spike").
    High,
    /// Full scale, probes 1 apart: native, for GPUs above the desktop floor (`DECISIONS.md`, "Native
    /// comes first").
    Ultra,
    /// Follows the machine (`DECISIONS.md`, "GI follows the machine"): the renderer starts from the
    /// device's type or a stored level, then climbs into spare frame time and backs off when it runs
    /// over. See [`gi_auto_level`] and [`GiAuto`].
    Auto,
    Custom(GiQuality),
}

impl GiPreset {
    pub fn quality(&self) -> GiQuality {
        let preset = |scale, spacing| GiQuality {
            scale,
            spacing,
            margin: 0.25,
            rays: 1,
            fix_under: GI_FIX_UNDER,
        };
        match *self {
            GiPreset::Low => preset(0.25, 1),
            GiPreset::Medium => preset(0.5, 2),
            GiPreset::High => preset(0.5, 1),
            GiPreset::Ultra => preset(1.0, 1),
            // The renderer replaces Auto with a level as it's set; alone, it reads as Medium.
            GiPreset::Auto => preset(0.5, 2),
            GiPreset::Custom(quality) => quality,
        }
    }
}

/// Layer groups (by their index in [`crate::renderer::Renderer::set_groups`]) that get GI, how
/// the domain treats height, and how light crosses between its groups.
///
/// Light across layer groups (M11; `DECISIONS.md`, "3b-GI M11, light across layer groups"): each
/// group has its own domain, and its light stays in it unless an injection carries it into
/// another's (design 4.7's option D, with depth: the owner's choice after measuring A to D).
/// Natively only, for now.
#[derive(Clone, Debug, PartialEq)]
pub struct GiDomain {
    pub first: usize,
    pub last: usize,
    pub heights: GiHeights,
    /// Each injection adds the light a group's emitters and lights give into another group's
    /// domain, where they appear on screen, at a strength. No shadow crosses.
    pub injections: Vec<GiInjection>,
}

/// One group's emitters and lights reaching another's domain ([`GiDomain::inject`],
/// [`GiDomain::inject_at`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GiInjection {
    pub from: usize,
    pub to: usize,
    /// Finite and at least 0: 1 adds them at their own brightness.
    pub strength: f32,
    /// How far behind or in front of `from`'s plane `to`'s lies, in `to`'s world units, finite and
    /// at least 0 (`DECISIONS.md`, "3b-GI M11", D with depth): a point or spot light then arrives
    /// as a light that far off the plane, spreading smoothly, rather than where it stands. 0 keeps
    /// it on the plane. Emitting art arrives on the plane either way.
    pub gap: f32,
}

impl GiDomain {
    /// Plain 2D GI for these groups, each in its own domain.
    pub fn group(groups: RangeInclusive<usize>) -> GiDomain {
        GiDomain {
            first: *groups.start(),
            last: *groups.end(),
            heights: GiHeights::Flat,
            injections: Vec::new(),
        }
    }

    /// The same groups, treating height as `heights` says.
    pub fn heights(mut self, heights: GiHeights) -> GiDomain {
        self.heights = heights;
        self
    }

    /// The same groups, with group `from`'s emitters and lights also lighting group `to`'s
    /// domain at `strength` (option D).
    pub fn inject(mut self, from: usize, to: usize, strength: f32) -> GiDomain {
        self.injections.push(GiInjection {
            from,
            to,
            strength,
            gap: 0.0,
        });
        self
    }

    /// As [`GiDomain::inject`], with `to`'s plane `gap` world units off `from`'s: its point and
    /// spot lights arrive as lights that far away (D with depth).
    pub fn inject_at(mut self, from: usize, to: usize, strength: f32, gap: f32) -> GiDomain {
        self.injections.push(GiInjection {
            from,
            to,
            strength,
            gap,
        });
        self
    }

    /// Whether `group` is one of the domain's.
    pub fn has(&self, group: usize) -> bool {
        self.first <= group && group <= self.last
    }
}

/// The map from one group's world to another's that keeps things where they appear on screen
/// (M11): `to`'s view undone after `from`'s. Views are scales and shifts, so this is too.
pub fn gi_across(from: Affine, to: Affine) -> Affine {
    let [a, b, c, d, e, f] = to.m;
    let det = a * d - b * c;
    let inverse = Affine {
        m: [
            d / det,
            -b / det,
            -c / det,
            a / det,
            (c * f - d * e) / det,
            (b * e - a * f) / det,
        ],
    };
    inverse.then_local(from)
}

/// How a GI domain treats height (M10; `DECISIONS.md`, "3b-GI M10, height-aware occlusion"), for
/// top-down and isometric games. In a height-aware domain each occluder stands as tall as its
/// [`GiNode::height`], and one with no height set stays full height, blocking at every height; a
/// node's art receives light at its height, the floor and nodes without one at 0; point and spot
/// lights shine from [`crate::light::PointLight::height`], other emitters from their node's
/// height; and the sky comes from above, over walls. Natively only, for now: on the web every
/// domain is flat.
///
/// The owner kept the design's option (a), the height-field march, over height slices after
/// measuring both against the CPU reference (`DECISIONS.md`, "3b-GI M10", 2026-11-08).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GiHeights {
    /// Plain 2D: every occluder blocks at every height (the default).
    #[default]
    Flat,
    /// The height-field march: a ray rises or falls in a straight line from the probe's height
    /// toward what it reaches, and an occluder blocks it only where it stands taller. Exact along
    /// each cascade's own interval and for each point or spot light's own ray; levels merge
    /// through each other's horizon, which is approximate.
    March,
}

impl GiHeights {
    /// What this build does with it: natively as set, on the web always flat, for now.
    pub fn built(self) -> GiHeights {
        if cfg!(target_arch = "wasm32") {
            GiHeights::Flat
        } else {
            self
        }
    }
}

/// The height, in GI texels, that a height-aware domain's inputs give an occluder with no height
/// set: taller than anything, so it blocks at every height. 60000 is exact in a half float.
pub const GI_FULL_HEIGHT: f32 = 60000.0;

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
/// quality's margin on each side, its corner snapped to whole texels and its size the same wherever
/// the view is, so panning never moves the grid or remakes its targets.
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
        // One texel more than the span needs, whatever the camera's position: a size that changed as
        // it panned would drop the domain's targets and bounce history.
        let size = (2.0 * half / texel).ceil() as u32 + 1;
        (start * texel, size)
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
    /// GI's light without albedo: the surface light the group's art reads (M12; `DECISIONS.md`,
    /// "3b-GI M12").
    LightOnly,
    /// One cascade level, 0 the nearest: each texel shows its probe's mean light over the level's
    /// directions. A level past the domain's last shows the last.
    Cascade(u32),
    /// GI's light direction, from cascade 1's directions weighted by their light: red rises to the
    /// right, green downward, grey where light comes evenly from every way.
    Directional,
    /// What surfaces reflect into the next frame's rays: the surface light times albedo times
    /// [`Gi::bounce`].
    Bounce,
    /// Occluders thinner than GI's minimum of 2 texels, which can leak: magenta where an occluding
    /// texel has free texels on both sides along a row, a column or a diagonal; other occluders
    /// dark grey.
    ThinOccluders,
    /// A height-aware domain's heights ([`GiHeights`]), over its tallest: occluder tops in red
    /// (full height white), receiver heights in green, emitter heights in blue; a flat domain
    /// dark grey.
    Heights,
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

impl Cascade {
    /// Where this level's probes sit in `domain`, on a grid fixed in the world (`DECISIONS.md`,
    /// "3b-GI M3, part (d)"): how many texels before the domain's corner the grid's cell around
    /// that corner starts, and how many probes across and down reach the domain's far edges.
    pub fn placed(&self, domain: &Domain) -> ((u32, u32), (u32, u32)) {
        let axis = |origin: f64, size: u32| {
            let texels = (origin / domain.texel).round() as i64;
            let offset = texels.rem_euclid(self.spacing as i64) as u32;
            (offset, (size + offset).div_ceil(self.spacing))
        };
        let (ox, across) = axis(domain.origin.0, domain.size.0);
        let (oy, down) = axis(domain.origin.1, domain.size.1);
        ((ox, oy), (across, down))
    }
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

/// The radius of the disc a point or spot light is to a ray, in GI texels (`DECISIONS.md`, "3b-GI
/// M3, base cascades").
pub const GI_LIGHT_DISC: f32 = 2.0;

/// The most lights a domain's table holds: a mark's index is its row + 1, which a half float
/// holds exactly up to 2048.
pub const GI_MAX_LIGHTS: usize = 2047;

/// How far off its central ray a direction's bin can take a light, at cascade 0's probe `spacing`:
/// the disc, and half a bin's width at the end of an interval (t0 × π/3, with t0 the spacing).
fn gi_light_range(spacing: u32) -> f32 {
    GI_LIGHT_DISC + 1.05 * spacing as f32
}

/// How far a light's mark reaches each way, in GI texels: twice [`gi_light_range`], so a ray taking
/// the light crosses at least [`gi_mark_step`] of the mark (`DECISIONS.md`, "3b-GI M3, part (e)").
pub fn gi_mark_reach(spacing: u32) -> f32 {
    2.0 * gi_light_range(spacing)
}

/// The longest step a ray for K2's lights may take and still land in every mark it should see: the
/// shortest chord of a circle of the mark's half-width at the light's range, 2√3 × the range.
pub fn gi_mark_step(spacing: u32) -> f32 {
    3.4 * gi_light_range(spacing)
}

/// Cascade levels with probe spacing under this many GI texels merge with the bilinear fix, those
/// from it up plainly (`DECISIONS.md`, "3b-GI, the cost spike").
pub const GI_FIX_UNDER: u32 = 8;

/// The JFA's longest jump, in GI texels; what lies further reads as this far (`DECISIONS.md`, "3b-GI,
/// the cost spike").
pub const GI_FIELD_REACH: u32 = 64;

/// The side of a coarse grid's cell, in GI texels (`DECISIONS.md`, "3b-GI M3, part (e)").
pub const GI_GRID_CELL: u32 = 16;

/// The bytes of one [`GiMark`] in its vertex buffer.
pub const GI_MARK_BYTES: u64 = 20;

/// Texels in a row of K2's light table ([`GiLightTable::row_bytes`]).
pub const GI_LIGHT_TEXELS: u32 = 4;

/// Bytes in a row of K2's light table.
pub const GI_LIGHT_ROW_BYTES: usize = GI_LIGHT_TEXELS as usize * 16;

/// A light's square in emission's alpha, in GI texels: left, top, right and bottom, and its
/// cluster's first row + 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GiMark {
    pub rect: [f32; 4],
    pub index: f32,
}

/// A domain's point and spot lights for K2 (`DECISIONS.md`, "3b-GI M3, part (c), K2"): lights in
/// table order, with touching marks' lights on consecutive rows; each row's cluster's size; the
/// marks to draw; and how many lights the table had no room for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GiLightTable {
    pub lights: Vec<crate::batch::LightInstance>,
    pub counts: Vec<u32>,
    pub marks: Vec<GiMark>,
    pub skipped: usize,
    /// The coarse grid's size in cells, and each cell's Chebyshev distance in cells to the nearest
    /// marked one, row by row (empty without lights).
    pub grid_size: (u32, u32),
    pub grid: Vec<f32>,
}

impl GiLightTable {
    /// The coarse grid's `R32Float` bytes.
    pub fn grid_bytes(&self) -> Vec<u8> {
        self.grid.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    /// The table texture's rows, [`GI_LIGHT_TEXELS`] `Rgba32Float` texels each: centre, core and
    /// radius; colour and the cluster's size (on every row, read at its first); the cone; the
    /// light's height in GI texels (M10, read by height-aware domains).
    pub fn row_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.lights.len() * GI_LIGHT_ROW_BYTES);
        for (l, count) in self.lights.iter().zip(&self.counts) {
            let row = [
                l.center[0],
                l.center[1],
                l.core,
                l.radius,
                l.color[0],
                l.color[1],
                l.color[2],
                *count as f32,
                l.cone[0],
                l.cone[1],
                l.cone[2],
                l.cone[3],
                l.color[3],
                0.0,
                0.0,
                0.0,
            ];
            bytes.extend(row.iter().flat_map(|v| v.to_le_bytes()));
        }
        bytes
    }

    /// The marks' vertex-buffer bytes.
    pub fn mark_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.marks.len() * GI_MARK_BYTES as usize);
        for m in &self.marks {
            let fields = [m.rect[0], m.rect[1], m.rect[2], m.rect[3], m.index];
            bytes.extend(fields.iter().flat_map(|v| v.to_le_bytes()));
        }
        bytes
    }
}

/// Builds a domain's table from its lights in GI texels: those whose marks reach a domain `size`
/// texels across, up to [`GI_MAX_LIGHTS`], clustered by touching marks, each cluster in the order
/// of its first light. A mark reaches [`gi_mark_reach`] each way.
pub fn gi_light_table(
    lights: &[crate::batch::LightInstance],
    size: (u32, u32),
    spacing: u32,
) -> GiLightTable {
    let (w, h) = (size.0 as f32, size.1 as f32);
    let reach = gi_mark_reach(spacing);
    let inside: Vec<_> = lights
        .iter()
        .filter(|l| {
            let [x, y] = l.center;
            x + reach > 0.0 && y + reach > 0.0 && x - reach < w && y - reach < h
        })
        .collect();
    let kept = &inside[..inside.len().min(GI_MAX_LIGHTS)];
    // Union-find over a grid of mark-wide cells: touching marks are at most one cell apart.
    let side = 2.0 * reach;
    let cell = |l: &crate::batch::LightInstance| {
        (
            (l.center[0] / side).floor() as i32,
            (l.center[1] / side).floor() as i32,
        )
    };
    let mut parent: Vec<usize> = (0..kept.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut cells: std::collections::HashMap<(i32, i32), Vec<usize>> =
        std::collections::HashMap::new();
    for (i, l) in kept.iter().enumerate() {
        let (cx, cy) = cell(l);
        for ny in cy - 1..=cy + 1 {
            for nx in cx - 1..=cx + 1 {
                for &j in cells.get(&(nx, ny)).map_or(&[][..], |v| &v[..]) {
                    let other = kept[j];
                    let (dx, dy) = (l.center[0] - other.center[0], l.center[1] - other.center[1]);
                    if dx.abs() < side && dy.abs() < side {
                        let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                        // The smaller index leads, so clusters keep their first light's order.
                        parent[a.max(b)] = a.min(b);
                    }
                }
            }
        }
        cells.entry((cx, cy)).or_default().push(i);
    }
    let mut members: Vec<Vec<usize>> = vec![Vec::new(); kept.len()];
    for i in 0..kept.len() {
        let r = root(&mut parent, i);
        members[r].push(i);
    }
    let mut table = GiLightTable {
        skipped: inside.len() - kept.len(),
        grid_size: gi_grid_size(size),
        ..GiLightTable::default()
    };
    for cluster in members.iter().filter(|m| !m.is_empty()) {
        let first = table.lights.len();
        for &i in cluster {
            let l = kept[i];
            table.lights.push(*l);
            table.counts.push(cluster.len() as u32);
            table.marks.push(GiMark {
                rect: [
                    l.center[0] - reach,
                    l.center[1] - reach,
                    l.center[0] + reach,
                    l.center[1] + reach,
                ],
                index: first as f32 + 1.0,
            });
        }
    }
    table.grid = gi_mark_grid(&table.marks, table.grid_size);
    table
}

/// How much of a point or spot light reaches GI, by where it is in a domain `size` texels wide and
/// tall with this margin: all of it anywhere in the view, none at the domain's edge or beyond, and
/// rising smoothly across the margin, so a light with a radius wider than the margin doesn't pop as
/// it enters (`DECISIONS.md`, "3b-GI M5").
pub fn gi_entry_fade(center: [f32; 2], size: (u32, u32), margin: f32) -> f32 {
    if margin <= 0.0 {
        return 1.0;
    }
    let along = |at: f32, side: u32| {
        let side = side as f32;
        let width = side * margin / (1.0 + 2.0 * margin);
        let t = (at.min(side - at) / width).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    along(center[0], size.0).min(along(center[1], size.1))
}

/// A `fix_under` above any probe spacing: the bilinear fix on every level.
pub const GI_FIX_ALWAYS: u32 = 1 << 24;

/// The quality at `level` on the automatic ladder, which has no top (`DECISIONS.md`, "GI follows the
/// machine"). 0 to 3 are Low, Medium, High and Ultra. Above them: the bilinear fix on every level, then
/// 2 and 4 rays per direction, then a wider margin, then rising GI resolution, up to 4 times the
/// output's. What stops a machine is its frame time and [`gi_auto_memory_cap`].
pub fn gi_auto_level(level: usize) -> GiQuality {
    let q = |scale, spacing, margin, rays, fix_under| GiQuality {
        scale,
        spacing,
        margin,
        rays,
        fix_under,
    };
    match level {
        0 => q(0.25, 1, 0.25, 1, GI_FIX_UNDER),
        1 => q(0.5, 2, 0.25, 1, GI_FIX_UNDER),
        2 => q(0.5, 1, 0.25, 1, GI_FIX_UNDER),
        3 => q(1.0, 1, 0.25, 1, GI_FIX_UNDER),
        4 => q(1.0, 1, 0.25, 1, GI_FIX_ALWAYS),
        5 => q(1.0, 1, 0.25, 2, GI_FIX_ALWAYS),
        6 => q(1.0, 1, 0.25, 4, GI_FIX_ALWAYS),
        7 => q(1.0, 1, 0.5, 4, GI_FIX_ALWAYS),
        n => q(
            (1.0 + 0.25 * (n - 7) as f32).min(4.0),
            1,
            0.5,
            4,
            GI_FIX_ALWAYS,
        ),
    }
}

/// A quality's rough GPU cost against others: texels over probes, times rays, times what the bilinear
/// fix on every level adds (about 2.5×, measured in "3b-GI, the cost spike"). Measured on the Arc,
/// High at 1440p costs 6× Medium at 1080p and Ultra 4.8× High; this reads 7.1× and 4×.
pub fn gi_auto_cost(q: GiQuality) -> f32 {
    let reach = q.scale * (1.0 + 2.0 * q.margin) / q.spacing as f32;
    let fix = if q.fix_under >= GI_FIX_ALWAYS {
        2.5
    } else {
        1.0
    };
    reach * reach * q.rays as f32 * fix
}

/// Where a machine with no stored level starts: its type sets a safe level, and it climbs from there.
pub fn gi_auto_start(tier: crate::gpu::Tier, device: wgpu::DeviceType) -> usize {
    use crate::gpu::Tier;
    match (tier, device) {
        (Tier::WebGl2, _) => 0,
        (Tier::WebGpu, _) => 1,
        (Tier::Native, wgpu::DeviceType::Cpu) => 0,
        (Tier::Native, wgpu::DeviceType::DiscreteGpu) => 2,
        (Tier::Native, _) => 1,
    }
}

/// About what GI's targets take at `q` on an output of `size`, in bytes: two cascade targets of
/// 8-byte texels and about 4 directions a probe, and about 45 bytes a texel of inputs and outputs.
/// At Ultra and 1440p this reads 904 MiB, where 945.5 MiB was measured with the frame's other targets.
pub fn gi_auto_memory(q: GiQuality, size: (u32, u32)) -> u64 {
    let across = q.scale as f64 * (1.0 + 2.0 * q.margin as f64);
    let texels = size.0 as f64 * size.1 as f64 * across * across;
    let spacing = q.spacing as f64;
    (texels * (4.0 * 8.0 * 2.0 / (spacing * spacing) + 45.0)) as u64
}

/// The most GI's targets may take on this kind of device. A judgment: wgpu's adapter info has no
/// video-memory figure that was found, so these are cautious guesses by type.
pub fn gi_auto_memory_cap(tier: crate::gpu::Tier, device: wgpu::DeviceType) -> u64 {
    use crate::gpu::Tier;
    const MIB: u64 = 1024 * 1024;
    match (tier, device) {
        (Tier::WebGl2 | Tier::WebGpu, _) | (Tier::Native, wgpu::DeviceType::Cpu) => 512 * MIB,
        (Tier::Native, wgpu::DeviceType::DiscreteGpu) => 8192 * MIB,
        (Tier::Native, _) => 2048 * MIB,
    }
}

/// How much of a frame's period GI may plan to fill: the rest is room for spikes.
const GI_AUTO_USABLE: f32 = 0.9;
/// Frames over or under before a change, normally and during the first run.
const GI_AUTO_DOWN_FRAMES: u32 = 30;
const GI_AUTO_UP_FRAMES: u32 = 120;
const GI_AUTO_FIRST_FRAMES: u32 = 8;
/// Frames to wait after a change, for the timers to catch up and the light to rebuild.
const GI_AUTO_WAIT_FRAMES: u32 = 180;
const GI_AUTO_FIRST_WAIT_FRAMES: u32 = 12;
/// Frames before first trying again a level that ran over. Each time it runs over again this doubles,
/// up to [`GI_AUTO_RETRY_MAX`], so a level that won't hold doesn't rebuild the light every so often.
const GI_AUTO_RETRY_FRAMES: u32 = 1800;
const GI_AUTO_RETRY_MAX: u32 = 1800 * 32;

/// GI's automatic quality: plain logic, with no GPU (`DECISIONS.md`, "GI follows the machine"). Each
/// frame it's told the GPU's time, GI's share of it and the display's period. It climbs when the next
/// level is predicted to fit, and backs off after sustained frames over, then leaves that level alone
/// for a while. A first run climbs quickly until it stops, which is the short first-run measurement,
/// and [`GiAuto::settled`] says when its level is worth storing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GiAuto {
    level: usize,
    first_run: bool,
    settled: bool,
    over: u32,
    spare: u32,
    wait: u32,
    /// A level that ran over, and how many frames before it's tried again.
    blocked: Option<(usize, u32)>,
    /// How long the next block lasts.
    retry: u32,
    /// The level last blocked, so a stretch at it resets the wait.
    last_blocked: usize,
}

impl GiAuto {
    /// From `level`; `first_run` when no level was stored for this machine.
    pub fn new(level: usize, first_run: bool) -> GiAuto {
        GiAuto {
            level,
            first_run,
            settled: !first_run,
            over: 0,
            spare: 0,
            wait: 0,
            blocked: None,
            retry: GI_AUTO_RETRY_FRAMES,
            last_blocked: usize::MAX,
        }
    }

    pub fn level(&self) -> usize {
        self.level
    }

    /// Whether the first run has finished, so the level can be stored.
    pub fn settled(&self) -> bool {
        self.settled
    }

    fn settle(&mut self) {
        self.first_run = false;
        self.settled = true;
    }

    /// One frame's timings, in milliseconds. `fits` says whether a level's memory fits this device.
    /// Returns the new level when it changes.
    pub fn observe(
        &mut self,
        frame_ms: f32,
        gi_ms: f32,
        period_ms: f32,
        fits: impl Fn(usize) -> bool,
    ) -> Option<usize> {
        if let Some((level, left)) = self.blocked {
            self.blocked = (left > 1).then(|| (level, left - 1));
        }
        if self.wait > 0 {
            self.wait -= 1;
            return None;
        }
        let first = self.first_run;
        let change_wait = if first {
            GI_AUTO_FIRST_WAIT_FRAMES
        } else {
            GI_AUTO_WAIT_FRAMES
        };
        if frame_ms > period_ms {
            self.spare = 0;
            self.over += 1;
            let needed = if first {
                GI_AUTO_FIRST_FRAMES
            } else {
                GI_AUTO_DOWN_FRAMES
            };
            if self.over >= needed && self.level > 0 {
                self.retry = if self.last_blocked == self.level {
                    (self.retry * 2).min(GI_AUTO_RETRY_MAX)
                } else {
                    GI_AUTO_RETRY_FRAMES
                };
                self.last_blocked = self.level;
                self.blocked = Some((self.level, self.retry));
                self.level -= 1;
                self.over = 0;
                self.wait = change_wait;
                if first {
                    self.settle();
                }
                return Some(self.level);
            }
            return None;
        }
        self.over = 0;
        let next = self.level + 1;
        let ratio = gi_auto_cost(gi_auto_level(next)) / gi_auto_cost(gi_auto_level(self.level));
        let predicted = frame_ms + gi_ms * (ratio - 1.0);
        let open = self.blocked.is_none_or(|(level, _)| next < level);
        if predicted <= period_ms * GI_AUTO_USABLE && open && fits(next) {
            self.spare += 1;
            let needed = if first {
                GI_AUTO_FIRST_FRAMES
            } else {
                GI_AUTO_UP_FRAMES
            };
            if self.spare >= needed {
                self.level = next;
                self.spare = 0;
                self.wait = change_wait;
                return Some(next);
            }
        } else {
            self.spare = 0;
            if first {
                self.settle();
            }
        }
        None
    }
}

/// How many small glowing shapes become discs per domain by default (`DECISIONS.md`, "3b-GI, small
/// glowing shapes"). A judgment: each costs like a point light, and M6 measures it.
pub const GI_DISC_BUDGET: usize = 256;

/// What an atlas image or a shape holds, for sizing a disc: the share of its bounds it covers, and
/// its mean linear colour where it covers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GiArt {
    /// Its bounds in its own units: x, y, width, height.
    pub bounds: [f32; 4],
    pub coverage: f32,
    pub mean: [f32; 3],
}

impl GiArt {
    /// An image's coverage and mean, from at most about 4,096 of its pixels.
    pub fn of_image(image: &crate::image::Image) -> GiArt {
        let (w, h) = image.size();
        let stride = ((w as usize * h as usize) / 4096).max(1);
        let (mut alpha, mut sum, mut n) = (0.0f32, [0.0f32; 3], 0.0f32);
        for pixel in image.rgba().as_chunks::<4>().0.iter().step_by(stride) {
            let c = Color::srgb8(pixel[0], pixel[1], pixel[2], 255);
            let a = pixel[3] as f32 / 255.0;
            alpha += a;
            sum[0] += c.r * a;
            sum[1] += c.g * a;
            sum[2] += c.b * a;
            n += 1.0;
        }
        let mean = if alpha > 0.0 {
            sum.map(|v| v / alpha)
        } else {
            [0.0; 3]
        };
        GiArt {
            bounds: [0.0, 0.0, w as f32, h as f32],
            coverage: alpha / n.max(1.0),
            mean,
        }
    }
}

/// The radius of the disc a small glow becomes, keeping its area, since a glow's light follows its
/// area. In GI texels, and at most [`GI_LIGHT_DISC`], so the marks' reach and walk
/// ([`gi_mark_reach`], [`gi_mark_step`]) hold for it as they do for point lights. None for a shape too
/// big or covering nothing.
pub fn gi_small_disc(area: f32) -> Option<f32> {
    if area <= 0.0 || !area.is_finite() {
        return None;
    }
    let radius = (area / std::f32::consts::PI).sqrt();
    (radius <= GI_LIGHT_DISC).then_some(radius)
}

/// The radius of the disc a small opaque emitter becomes, keeping its mean width, since an opaque
/// shape's light follows how wide it looks, on average perimeter / π for a convex shape. From a
/// rectangle `w` by `h` in GI texels, scaled for the share of it `coverage` fills. As
/// [`gi_small_disc`], at most [`GI_LIGHT_DISC`].
pub fn gi_small_opaque_disc(w: f32, h: f32, coverage: f32) -> Option<f32> {
    let radius = (w + h) / std::f32::consts::PI * coverage.max(0.0).sqrt();
    (radius > 0.0 && radius.is_finite() && radius <= GI_LIGHT_DISC).then_some(radius)
}

/// A glow's radiance as a disc: a glow adds emission × the length through it × `world_per_texel`, and
/// a disc of this radius has a mean chord of π × radius / 2 texels, so the two emit the same total.
pub fn gi_glow_as_disc(emission: f32, radius: f32, world_per_texel: f32) -> f32 {
    emission * std::f32::consts::FRAC_PI_2 * radius * world_per_texel
}

/// A domain's coarse grid, in cells.
pub fn gi_grid_size(size: (u32, u32)) -> (u32, u32) {
    (size.0.div_ceil(GI_GRID_CELL), size.1.div_ceil(GI_GRID_CELL))
}

/// Each cell's Chebyshev distance in cells to the nearest cell a mark touches, by a forward and a
/// backward sweep; empty without marks.
fn gi_mark_grid(marks: &[GiMark], (w, h): (u32, u32)) -> Vec<f32> {
    if marks.is_empty() {
        return Vec::new();
    }
    let (w, h) = (w as i32, h as i32);
    let cell = GI_GRID_CELL as f32;
    let far = (w + h) as f32;
    let mut grid = vec![far; (w * h) as usize];
    for m in marks {
        // The cells its square's texels fall in, clipped to the grid.
        let low = |v: f32, n: i32| ((v / cell).floor() as i32).clamp(0, n - 1);
        let high = |v: f32, n: i32| (((v - 1e-3) / cell).floor() as i32).clamp(0, n - 1);
        for y in low(m.rect[1], h)..=high(m.rect[3], h) {
            for x in low(m.rect[0], w)..=high(m.rect[2], w) {
                grid[(y * w + x) as usize] = 0.0;
            }
        }
    }
    let at = |x: i32, y: i32| (y * w + x) as usize;
    let mut relax = |x: i32, y: i32, neighbours: [(i32, i32); 4]| {
        let mut best = grid[at(x, y)];
        for (dx, dy) in neighbours {
            let (nx, ny) = (x + dx, y + dy);
            if nx >= 0 && ny >= 0 && nx < w && ny < h {
                best = best.min(grid[at(nx, ny)] + 1.0);
            }
        }
        grid[at(x, y)] = best;
    };
    for y in 0..h {
        for x in 0..w {
            relax(x, y, [(-1, -1), (0, -1), (1, -1), (-1, 0)]);
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            relax(x, y, [(1, 1), (0, 1), (-1, 1), (1, 0)]);
        }
    }
    grid
}

/// What rays leaving a domain see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GiSky {
    /// The layer's ambient light, through every side of the domain (decided; used from M3).
    Ambient,
    /// The layer's ambient light, only for rays leaving through the domain's top: for caves, whose
    /// off-screen ends would otherwise let sky in (`DECISIONS.md`, "3b-GI, rock and sky"). A cave
    /// taller than the view still takes sky from above until its roof comes into range.
    Above,
}

/// How far light reaches into rock by default, in world units (`DECISIONS.md`, "3b-GI, rock and sky").
pub const GI_RIM: f32 = 10.0;

/// How many GI texels in from a surface light starts to fade: the surface texels rays and bounce
/// read keep their value.
pub const GI_RIM_START: f32 = 2.0;

/// Where surface light begins and ends its fade into rock, in GI texels, for a rim of `rim` world
/// units on texels `texel` world units wide. The end is past the start, and inside the distance
/// field's reach, which can't tell depths beyond it apart.
pub fn gi_rim_texels(rim: f32, texel: f64) -> (f32, f32) {
    let reach = GI_FIELD_REACH as f32 - 1.0;
    (
        GI_RIM_START,
        (rim / texel as f32).clamp(GI_RIM_START + 1.0, reach),
    )
}

/// The renderer's GI settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Gi {
    pub preset: GiPreset,
    pub domains: Vec<GiDomain>,
    /// How much of bounced light counts, at least 0 (0: direct light only; used from M4).
    pub bounce: f32,
    /// How far light reaches into rock, in world units, at least 0. Rock keeps a lit edge this wide
    /// and is dark inside it.
    pub rim: f32,
    /// How many small glowing shapes per domain become analytic discs each frame
    /// ([`gi_small_disc`]), in scene order; past it they draw into emission, where they can ring. 0
    /// turns discs off. See [`GI_DISC_BUDGET`].
    pub disc_budget: usize,
    /// How far above the sprite's plane GI's light comes from on mapped art, in degrees from 0 to
    /// 90: each direction's light comes from (cos e × its direction, sin e). See [`GI_ELEVATION`].
    pub elevation: f32,
    /// How tall a height map's 1 is, in world units, above 0. See [`GI_HEIGHT_SCALE`].
    pub height_scale: f32,
    pub sky: GiSky,
}

/// [`Gi::elevation`]'s default: art facing the viewer keeps 71% of plain art's light (`DECISIONS.md`,
/// "3b-GI M7, reading cascade 1").
pub const GI_ELEVATION: f32 = 45.0;

/// [`Gi::height_scale`]'s default (`DECISIONS.md`, "3b-GI M7, height self-shadowing"): a judgment.
pub const GI_HEIGHT_SCALE: f32 = 16.0;

impl Gi {
    /// At least one domain, none empty or overlapping; bounce and rim finite and at least 0; a custom
    /// preset's scale above 0 and at most 1, spacing at least 1, margin finite and at least 0.
    pub fn check(&self) -> Result<(), String> {
        if !(self.height_scale.is_finite() && self.height_scale > 0.0) {
            return Err(format!(
                "GI height scale {} isn't finite and above 0",
                self.height_scale
            ));
        }
        if !(0.0..=90.0).contains(&self.elevation) {
            return Err(format!(
                "GI elevation {} isn't from 0 to 90 degrees",
                self.elevation
            ));
        }
        if !(self.bounce.is_finite() && self.bounce >= 0.0) {
            return Err(format!(
                "GI bounce {} isn't finite and at least 0",
                self.bounce
            ));
        }
        if !(self.rim.is_finite() && self.rim >= 0.0) {
            return Err(format!("GI rim {} isn't finite and at least 0", self.rim));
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
            for i in &d.injections {
                if !(d.has(i.from) && d.has(i.to)) || i.from == i.to {
                    return Err(format!(
                        "GI injection {} to {} isn't between two of the domain's groups",
                        i.from, i.to
                    ));
                }
                if !(i.strength.is_finite() && i.strength >= 0.0) {
                    return Err(format!(
                        "GI injection strength {} isn't finite and at least 0",
                        i.strength
                    ));
                }
                if !(i.gap.is_finite() && i.gap >= 0.0) {
                    return Err(format!(
                        "GI injection gap {} isn't finite and at least 0",
                        i.gap
                    ));
                }
            }
        }
        let q = self.preset.quality();
        if !(q.scale > 0.0 && q.scale <= 4.0) {
            return Err(format!("GI scale {} isn't above 0 and at most 4", q.scale));
        }
        if q.rays < 1 {
            return Err("GI needs at least 1 ray per direction".into());
        }
        if q.fix_under < 1 {
            return Err("GI's fix_under must be at least 1".into());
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
/// tint), and its height toward the viewer in world units, used by height-aware domains
/// ([`GiHeights`]; with none, an occluder is full height and a receiver or emitter at 0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GiNode {
    pub kind: GiNodeKind,
    pub albedo: Option<Color>,
    pub height: Option<f32>,
}

impl GiNode {
    fn of(kind: GiNodeKind) -> GiNode {
        GiNode {
            kind,
            albedo: None,
            height: None,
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

    /// A participating medium (M9; `DECISIONS.md`, "3b-GI M9, participating media"): smoke, mist or
    /// dust whose coverage is its density. Light through it loses some of itself, tinted by its art
    /// and tint, per world unit crossed; what it catches it scatters as `color`.
    pub fn medium(color: Color) -> GiNode {
        GiNode::occluder(Occlusion::Transmittance).albedo(color)
    }

    pub fn albedo(mut self, albedo: Color) -> GiNode {
        self.albedo = Some(albedo);
        self
    }

    pub fn height(mut self, height: f32) -> GiNode {
        self.height = Some(height);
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
        if let Some(height) = self.height
            && !height.is_finite()
        {
            return Err(format!("GI height {height} isn't finite"));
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

/// The medium fog makes in a GI domain over a group's `layers` (M9; `DECISIONS.md`, "fog as a
/// medium"): the fog of the layers that occlude, the densest where they differ, by its peak
/// density; `None` where none has density.
pub fn domain_fog(
    fog: &[crate::fog::FogRange],
    gi_layers: &[GiLayers],
    layers: RangeInclusive<i32>,
) -> Option<crate::fog::Fog> {
    let (first, last) = (*layers.start(), *layers.end());
    // A fog range's density is linear in the layer, so over a run of occluding layers its peak is
    // at the run's ends: every range's and every GI range's ends (and the layers just beyond),
    // and the group's.
    let mut candidates = vec![first, last];
    for r in fog {
        candidates.extend([*r.layers.start(), *r.layers.end()]);
    }
    for g in gi_layers {
        candidates.extend([
            g.first,
            g.last,
            g.first.saturating_sub(1),
            g.last.saturating_add(1),
        ]);
    }
    candidates
        .into_iter()
        .filter(|&l| first <= l && l <= last && kind_at(gi_layers, l) == GiLayerKind::Occluding)
        .filter_map(|l| crate::fog::fog_at(fog, l))
        .filter(|f| f.is_medium())
        .max_by(|a, b| {
            let peak = |f: &crate::fog::Fog| f.densities.0.max(f.densities.1);
            peak(a).total_cmp(&peak(b))
        })
}

/// The march's two fog taps for `fog` over `domain` (M9): its heights as rows of the domain and
/// its densities per world unit there; its color as an albedo (each channel 0 to 1), and 1. All 0
/// without fog.
pub fn medium_taps(fog: Option<crate::fog::Fog>, domain: Domain) -> [[f32; 4]; 2] {
    let Some(f) = fog else {
        return [[0.0; 4]; 2];
    };
    let row = |y: f64| ((y - domain.origin.1) / domain.texel) as f32;
    let unit = |v: f32| v.clamp(0.0, 1.0);
    [
        [
            row(f.heights.0),
            row(f.heights.1),
            f.densities.0 as f32,
            f.densities.1 as f32,
        ],
        [unit(f.color.r), unit(f.color.g), unit(f.color.b), 1.0],
    ]
}

/// Whether fog of `color` tints the light it passes, so its domain carries colour through its
/// cascades (M9): when its channels differ.
pub fn medium_tints(color: crate::color::Color) -> bool {
    let most = color.r.max(color.g).max(color.b);
    let least = color.r.min(color.g).min(color.b);
    most > 0.0 && least < most * 0.999
}

/// What an item does in GI: how it occludes, what it emits, and an albedo overriding its art's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Role {
    pub occludes: Option<Occlusion>,
    pub emits: Option<Emission>,
    pub albedo: Option<Color>,
    /// The node's [`GiNode::height`], in world units.
    pub height: Option<f32>,
}

impl Role {
    pub const NONE: Role = Role {
        occludes: None,
        emits: None,
        albedo: None,
        height: None,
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
    // A node's glow (`crate::halo`) emits its color over the node, as an emitter node's color
    // does, on any layer (`DECISIONS.md`, "3b-GI M8, shared distance-field effects").
    let glows = item
        .glow
        .filter(|_| drawn)
        .map(|g| Emission::Color(g.color));
    let layer_role = Role {
        occludes: occludes_here.then_some(DEFAULT),
        emits: emits_here.then_some(Emission::Art).or(glows),
        albedo: None,
        height: None,
    };
    let Some(node) = item.gi else {
        return layer_role;
    };
    let (albedo, height) = (node.albedo, node.height);
    match node.kind {
        // With a height it still receives at it (M10), so it goes to the inject's heights.
        GiNodeKind::None => Role {
            height,
            ..Role::NONE
        },
        GiNodeKind::Occluder(occlusion) => Role {
            occludes: Some(occlusion),
            emits: layer_role.emits,
            albedo,
            height,
        },
        GiNodeKind::Emitter(color) => Role {
            occludes: (kind == GiLayerKind::Occluding).then_some(DEFAULT),
            emits: Some(Emission::Color(color)),
            albedo,
            height,
        },
    }
}
