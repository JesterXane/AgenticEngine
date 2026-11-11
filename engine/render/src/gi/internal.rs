//! GI's internals (`DECISIONS.md`, "3b-GI M12"): domains, cascades, K2's light tables, the
//! Auto preset's helpers, the small-disc rules, roles and media. Public so the tests and tools can
//! reach them; not for games, whose API is [`super`].

use super::*;
use crate::color::Color;
use crate::scene::{DrawItem, View, Visual};
use crate::transform::Affine;
use std::ops::RangeInclusive;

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
    // A turned view (3b-C step 5) shows the world box around its turned viewport; the domain
    // covers the viewport's diagonal on both axes, which holds at every angle, so a spinning
    // camera never remakes the domain's targets. Level, the viewport as it is.
    let diagonal = (viewport.0 * viewport.0 + viewport.1 * viewport.1).sqrt();
    let extent = if view.rotation == 0.0 {
        viewport
    } else {
        (diagonal, diagonal)
    };
    let (x, w) = axis(view.center.0, extent.0);
    let (y, h) = axis(view.center.1, extent.1);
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

/// The first cascade level that marches only every other frame, reused between ("3b-GI's cost"):
/// a domain with more levels than this keeps this level's light, merged with those above, for the
/// next frame, while its light is settled ([`GI_SETTLE_FRAMES`]).
pub const GI_KEEP_FROM: usize = 3;

/// How many frames a domain marches every level after its light changes, so bounce builds at full
/// speed and Q8's settle holds ("3b-GI's cost": the owner's settle-aware choice).
pub const GI_SETTLE_FRAMES: u64 = 16;

/// Whether a domain's emitted light changed between frames: its total (`gi_light_power`) moved by
/// more than 1%.
pub fn gi_light_changed(before: f32, now: f32) -> bool {
    (now - before).abs() > 0.01 * now.abs().max(before.abs()) + 1e-6
}

/// A domain's emitted light, to tell when it changes: each emitting instance's colour (its
/// emission's, or its tint for art) × its area (a sprite's quad, or a mesh's own area through
/// `mesh_area`), and each light's colour, summed. Moving a light or an ember keeps it; switching
/// one changes it.
pub fn gi_light_power(
    batches: &crate::batch::Batches,
    mesh_area: impl Fn(crate::scene::MeshId) -> Option<f32>,
    lights: &[crate::batch::LightInstance],
) -> f32 {
    let mut art = 0.0;
    for draw in &batches.draws {
        let own = match draw.source {
            crate::batch::Source::Mesh { mesh, .. } => mesh_area(mesh).unwrap_or(0.0),
            _ => 1.0,
        };
        let range = draw.instances.start as usize..draw.instances.end as usize;
        for i in batches.instances.get(range).unwrap_or(&[]) {
            let mode = i.fog[2];
            if mode < 0.5 {
                continue;
            }
            let a = &i.affine;
            let area = own * (a[0] * a[3] - a[1] * a[2]).abs();
            let rgb = if mode > 2.5 {
                // Injected art: its strength × its tint.
                [
                    i.fog_ramp[0] * i.tint[0],
                    i.fog_ramp[0] * i.tint[1],
                    i.fog_ramp[0] * i.tint[2],
                ]
            } else if mode > 1.5 {
                [i.fog_ramp[0], i.fog_ramp[1], i.fog_ramp[2]]
            } else {
                [i.tint[0], i.tint[1], i.tint[2]]
            };
            art += area * (rgb[0] + rgb[1] + rgb[2]);
        }
    }
    let lit: f32 = lights
        .iter()
        .map(|l| l.color[0] + l.color[1] + l.color[2])
        .sum();
    art + lit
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

/// How far off its central ray a direction's bin can take a light, at cascade 0's probe `spacing`:
/// the disc, and half a bin's width at the end of an interval (t0 × π/3, with t0 the spacing).
fn gi_light_range(spacing: u32) -> f32 {
    GI_LIGHT_DISC + 1.05 * spacing as f32
}

/// How far a light's mark reaches each way, in GI texels: twice `gi_light_range`, so a ray taking
/// the light crosses at least [`gi_mark_step`] of the mark (`DECISIONS.md`, "3b-GI M3, part (e)").
pub fn gi_mark_reach(spacing: u32) -> f32 {
    2.0 * gi_light_range(spacing)
}

/// The longest step a ray for K2's lights may take and still land in every mark it should see: the
/// shortest chord of a circle of the mark's half-width at the light's range, 2√3 × the range.
pub fn gi_mark_step(spacing: u32) -> f32 {
    3.4 * gi_light_range(spacing)
}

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
        Visual::Group
        | Visual::Light(_)
        | Visual::Ray(_)
        | Visual::Distortion(_)
        | Visual::Particles(_)
        | Visual::Water(_)
        | Visual::Glint(_)
        | Visual::Shaft(_) => {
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
