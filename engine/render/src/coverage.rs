//! The coverage and overdraw report (`DECISIONS.md`, "Coverage and overdraw report"): what each
//! drawn item contributes to the final image (its "visual impact", after Moon's tooling for Will
//! of the Wisps), how many layers each pixel draws, and the items that barely contribute.
//!
//! The frame is rasterized on the CPU at a reduced resolution ([`CoverageSettings::scale`]),
//! through each layer group's view: sprites by their textures' alpha [`Mask`]s, meshes by their
//! [`Triangle`]s, text by its glyph boxes, rays by their box. Lights and distortions draw nothing
//! in the scene and are left out. Front to back, each item's contribution at a pixel is its
//! weight times the light still passing through everything above it; its weight is the larger of
//! its alpha and its brightness (so additive glows count), its alpha what it hides below.

use crate::color::Color;
use crate::groups::{LayerGroup, split};
use crate::image::Image;
use crate::lint::Edges;
use crate::scene::{DrawItem, Frame, MeshId, TextId, TextureId, Visual};
use crate::transform::Affine;
use crate::scene::NodeId;
use std::ops::RangeInclusive;

/// How finely to rasterize, and what counts as barely contributing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoverageSettings {
    /// The grid's size against the viewport, above 0 and at most 1.
    pub scale: f64,
    /// Items contributing less than this share of the screen go on the prune list.
    pub prune_below: f64,
}

impl CoverageSettings {
    /// A quarter of the viewport; prune under 0.1% of the screen.
    pub const DEFAULT: CoverageSettings = CoverageSettings {
        scale: 0.25,
        prune_below: 0.001,
    };
}

/// A texture's alpha at a small size, kept when its atlas loads.
#[derive(Clone, Debug, PartialEq)]
pub struct Mask {
    pub size: (u32, u32),
    /// The texture's own size.
    pub texture_size: (u32, u32),
    /// Row by row, top first.
    pub alpha: Vec<u8>,
}

impl Mask {
    /// The image's alpha, shrunk by averaging whole blocks until its larger side is at most
    /// `max_side`.
    pub fn from_image(image: &Image, max_side: u32) -> Mask {
        let (w, h) = image.size();
        let factor = w.max(h).div_ceil(max_side.max(1)).max(1);
        let size = (w.div_ceil(factor), h.div_ceil(factor));
        let rgba = image.rgba();
        let mut alpha = Vec::with_capacity((size.0 * size.1) as usize);
        for my in 0..size.1 {
            for mx in 0..size.0 {
                let (mut sum, mut n) = (0u32, 0u32);
                for y in my * factor..((my + 1) * factor).min(h) {
                    for x in mx * factor..((mx + 1) * factor).min(w) {
                        sum += rgba[((y * w + x) * 4 + 3) as usize] as u32;
                        n += 1;
                    }
                }
                alpha.push(((sum + n / 2) / n) as u8);
            }
        }
        Mask {
            size,
            texture_size: (w, h),
            alpha,
        }
    }

    /// The alpha at texel (x, y) of the texture, 0 to 1.
    fn at(&self, (x, y): (f64, f64)) -> f64 {
        let mx = ((x * self.size.0 as f64 / self.texture_size.0 as f64) as i64)
            .clamp(0, self.size.0 as i64 - 1) as u32;
        let my = ((y * self.size.1 as f64 / self.texture_size.1 as f64) as i64)
            .clamp(0, self.size.1 as i64 - 1) as u32;
        self.alpha[(my * self.size.0 + mx) as usize] as f64 / 255.0
    }
}

/// A mesh triangle in its shape's units, with its paint's alpha.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Triangle {
    pub points: [[f64; 2]; 3],
    pub alpha: f32,
}

/// What the report needs from the renderer.
pub trait CoverageLookup {
    /// A loaded texture's mask.
    fn mask(&self, id: TextureId) -> Option<&Mask>;
    /// An added mesh's triangles.
    fn triangles(&self, id: MeshId) -> Option<Vec<Triangle>>;
    /// A laid-out text's glyph boxes `[x, y, width, height]` in text units, and its color's
    /// alpha.
    fn glyph_boxes(&self, id: TextId) -> Option<(Vec<[f64; 4]>, f32)>;
    /// A loaded texture's full-size edge profile, for the scene lint.
    fn edges(&self, _id: TextureId) -> Option<&Edges> {
        None
    }
}

/// One drawn item's share of the frame.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemImpact {
    pub node: NodeId,
    pub layer: i32,
    /// "sprite", "mesh", "text" or "ray".
    pub kind: &'static str,
    /// Its layer group (an index into [`CoverageReport::groups`]), or none for the screen pass.
    pub group: Option<usize>,
    /// The share of the screen it draws on.
    pub covered: f64,
    /// The share of the final image it decides.
    pub contribution: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CoverageReport {
    /// The grid's size in cells.
    pub size: (u32, u32),
    /// Every drawn item, in draw order (groups back to front, then the screen pass).
    pub items: Vec<ItemImpact>,
    /// Layers drawn a pixel, over the whole screen and over the pixels anything covers.
    pub mean_layers: f64,
    pub mean_layers_covered: f64,
    pub peak: u32,
    /// Pixels drawing 0, 1, … 7 layers, and 8 or more.
    pub histogram: [u32; 9],
    /// Each layer group's layers and its own layers a pixel over the screen.
    pub groups: Vec<(RangeInclusive<i32>, f64)>,
    /// Indices into `items` contributing under the threshold, least first.
    pub prune: Vec<usize>,
    /// Each cell's layers, row by row, top first.
    pub counts: Vec<u32>,
}

/// One item's coverage of one cell: its alpha (what it hides) and weight (what it decides).
#[derive(Clone, Copy)]
struct Fragment {
    item: usize,
    alpha: f64,
    weight: f64,
}

fn luma(c: Color) -> f64 {
    0.2126 * c.r as f64 + 0.7152 * c.g as f64 + 0.0722 * c.b as f64
}

fn inverse(m: &Affine) -> Option<Affine> {
    let [a, b, c, d, e, f] = m.m;
    let det = a * d - b * c;
    if det == 0.0 || !det.is_finite() {
        return None;
    }
    let (ia, ib, ic, id) = (d / det, -b / det, -c / det, a / det);
    Some(Affine {
        m: [ia, ib, ic, id, -(ia * e + ic * f), -(ib * e + id * f)],
    })
}

/// The grid and where its cell centres fall in viewport pixels.
struct Grid {
    size: (u32, u32),
    scale: f64,
}

impl Grid {
    fn centre(&self, x: u32, y: u32) -> (f64, f64) {
        ((x as f64 + 0.5) / self.scale, (y as f64 + 0.5) / self.scale)
    }

    /// The cells whose centres can fall inside `points` (viewport pixels).
    fn cells(&self, points: &[(f64, f64)]) -> impl Iterator<Item = (u32, u32)> + use<> {
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for &(x, y) in points {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        let cell = |v: f64, limit: u32| ((v * self.scale).floor().max(0.0) as u32).min(limit);
        let (cx0, cy0) = (cell(x0, self.size.0), cell(y0, self.size.1));
        let (cx1, cy1) = (
            cell(x1 + 1.0 / self.scale, self.size.0),
            cell(y1 + 1.0 / self.scale, self.size.1),
        );
        (cy0..cy1).flat_map(move |y| (cx0..cx1).map(move |x| (x, y)))
    }
}

/// The cells inside the unit square through `m`, each with its place in the square.
fn quad_cells(grid: &Grid, m: &Affine) -> Vec<((u32, u32), (f64, f64))> {
    let Some(inv) = inverse(m) else {
        return Vec::new();
    };
    let corners = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].map(|p| m.apply(p));
    grid.cells(&corners)
        .filter_map(|(x, y)| {
            let (u, v) = inv.apply(grid.centre(x, y));
            ((0.0..1.0).contains(&u) && (0.0..1.0).contains(&v)).then_some(((x, y), (u, v)))
        })
        .collect()
}

fn inside(p: (f64, f64), t: &[(f64, f64); 3]) -> bool {
    let edge = |a: (f64, f64), b: (f64, f64)| (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0);
    let (e0, e1, e2) = (edge(t[0], t[1]), edge(t[1], t[2]), edge(t[2], t[0]));
    (e0 > 0.0 && e1 > 0.0 && e2 > 0.0) || (e0 < 0.0 && e1 < 0.0 && e2 < 0.0)
}

/// A cell an item covers, with its alpha and brightness there.
type CellCover = ((u32, u32), f64, f64);

/// An item's cells and its alpha and weight in each (the largest where its parts overlap).
fn item_cells(
    grid: &Grid,
    view: Affine,
    visual: &Visual,
    transform: Affine,
    lookup: &dyn CoverageLookup,
) -> Option<(&'static str, Vec<CellCover>)> {
    let node = view.then_local(transform);
    match visual {
        Visual::Sprite(sprite) => {
            let mask = lookup.mask(sprite.texture)?;
            let (w, h) = sprite.size;
            let quad = Affine {
                m: [w, 0.0, 0.0, h, -sprite.anchor.0 * w, -sprite.anchor.1 * h],
            };
            let (tint_alpha, brightness) = (sprite.tint.a as f64, luma(sprite.tint));
            let src = sprite.source;
            let cells = quad_cells(grid, &node.then_local(quad))
                .into_iter()
                .map(|(cell, (u, v))| {
                    let m = mask.at((src.x + u * src.width, src.y + v * src.height));
                    (cell, m * tint_alpha, m * brightness)
                })
                .collect();
            Some(("sprite", cells))
        }
        Visual::Mesh { mesh, tint } => {
            let triangles = lookup.triangles(*mesh)?;
            let mut cells: Vec<CellCover> = Vec::new();
            for t in &triangles {
                let points = t.points.map(|[x, y]| node.apply((x, y)));
                let alpha = t.alpha as f64 * tint.a as f64;
                let brightness = t.alpha as f64 * luma(*tint);
                for (x, y) in grid.cells(&points) {
                    if inside(grid.centre(x, y), &points) {
                        cells.push(((x, y), alpha, brightness));
                    }
                }
            }
            Some(("mesh", cells))
        }
        Visual::Text { text, tint } => {
            let (boxes, alpha) = lookup.glyph_boxes(*text)?;
            let alpha = alpha as f64 * tint.a as f64;
            let mut cells = Vec::new();
            for [x, y, w, h] in boxes {
                let quad = Affine {
                    m: [w, 0.0, 0.0, h, x, y],
                };
                for (cell, _) in quad_cells(grid, &node.then_local(quad)) {
                    cells.push((cell, alpha, 0.0));
                }
            }
            Some(("text", cells))
        }
        Visual::Ray(ray) => {
            let width = ray.max_width();
            let square = Affine {
                m: [ray.length, 0.0, 0.0, width, 0.0, -width / 2.0],
            };
            let brightness = luma(ray.color).min(1.0);
            let cells = quad_cells(grid, &node.then_local(square))
                .into_iter()
                .map(|(cell, _)| (cell, 0.0, brightness))
                .collect();
            Some(("ray", cells))
        }
        // Particles move every frame and aren't placed on the grid.
        Visual::Group
        | Visual::Light(_)
        | Visual::Distortion(_)
        | Visual::Particles(_)
        | Visual::Water(_)
        | Visual::Glint(_)
        | Visual::Shaft(_) => None,
    }
}

/// A drawn item placed on the coverage grid: the item, the view of the pass it's drawn in, its
/// layer group (none for the screen pass), its kind, and its cells (row by row) with its alpha
/// and brightness in each, the strongest of its parts there.
pub(crate) struct Placed {
    pub item: DrawItem,
    pub view: Affine,
    pub group: Option<usize>,
    pub kind: &'static str,
    pub cells: std::collections::BTreeMap<usize, (f64, f64)>,
}

/// The grid's size, every drawn item placed on it in draw order (groups back to front, then the
/// screen pass), and each layer group's layers with the cells its items cover.
pub(crate) struct Raster {
    pub size: (u32, u32),
    pub scale: f64,
    pub placed: Vec<Placed>,
    pub groups: Vec<(RangeInclusive<i32>, usize)>,
}

/// Places `frame`'s items on a grid `scale` of the `viewport`, through `groups`.
pub(crate) fn rasterize(
    frame: &Frame,
    groups: &[LayerGroup],
    viewport: (f64, f64),
    scale: f64,
    lookup: &dyn CoverageLookup,
) -> Raster {
    let scale = scale.clamp(f64::MIN_POSITIVE, 1.0);
    let size = (
        ((viewport.0 * scale).ceil() as u32).max(1),
        ((viewport.1 * scale).ceil() as u32).max(1),
    );
    let grid = Grid { size, scale };
    let mut placed = Vec::new();
    let mut group_cells = Vec::new();
    let group_frames = split(frame, groups, viewport);
    let passes = group_frames
        .iter()
        .enumerate()
        .map(|(i, g)| (Some(i), &g.frame.world))
        .chain(std::iter::once((None, &frame.screen)));
    for (group, pass) in passes {
        let mut drawn = 0usize;
        for item in &pass.items {
            let Some((kind, item_cells)) =
                item_cells(&grid, pass.view, &item.visual, item.transform, lookup)
            else {
                continue;
            };
            let mut cells: std::collections::BTreeMap<usize, (f64, f64)> = Default::default();
            for ((x, y), alpha, brightness) in item_cells {
                if alpha <= 0.0 && brightness <= 0.0 {
                    continue;
                }
                let cell = (y * size.0 + x) as usize;
                let entry = cells.entry(cell).or_insert((0.0, 0.0));
                *entry = (entry.0.max(alpha), entry.1.max(brightness));
            }
            drawn += cells.len();
            placed.push(Placed {
                item: item.clone(),
                view: pass.view,
                group,
                kind,
                cells,
            });
        }
        if let Some(i) = group {
            group_cells.push((group_frames[i].group.layers.clone(), drawn));
        }
    }
    Raster {
        size,
        scale,
        placed,
        groups: group_cells,
    }
}

/// The report for `frame`, drawn through `groups` (checked by
/// [`crate::groups::validate`]) over a `viewport`, its items' shapes from `lookup`.
pub fn coverage(
    frame: &Frame,
    groups: &[LayerGroup],
    viewport: (f64, f64),
    settings: &CoverageSettings,
    lookup: &dyn CoverageLookup,
) -> CoverageReport {
    let raster = rasterize(frame, groups, viewport, settings.scale, lookup);
    let size = raster.size;
    let cells = (size.0 * size.1) as usize;
    let mut fragments: Vec<Vec<Fragment>> = vec![Vec::new(); cells];
    let mut items = Vec::new();
    for (index, placed) in raster.placed.iter().enumerate() {
        // One fragment a cell: the strongest of the item's parts there.
        for (&cell, &(alpha, brightness)) in &placed.cells {
            fragments[cell].push(Fragment {
                item: index,
                alpha: alpha.min(1.0),
                weight: alpha.max(brightness.min(1.0)).min(1.0),
            });
        }
        items.push(ItemImpact {
            node: placed.item.node,
            layer: placed.item.layer,
            kind: placed.kind,
            group: placed.group,
            covered: placed.cells.len() as f64 / cells as f64,
            contribution: 0.0,
        });
    }
    let group_layers: Vec<(RangeInclusive<i32>, f64)> = raster
        .groups
        .into_iter()
        .map(|(layers, drawn)| (layers, drawn as f64 / cells as f64))
        .collect();

    let mut contribution = vec![0.0; items.len()];
    let mut counts = Vec::with_capacity(cells);
    let mut histogram = [0u32; 9];
    for cell in &fragments {
        let mut light = 1.0;
        for f in cell.iter().rev() {
            contribution[f.item] += f.weight * light;
            light *= 1.0 - f.alpha;
        }
        counts.push(cell.len() as u32);
        histogram[cell.len().min(8)] += 1;
    }
    for (item, c) in items.iter_mut().zip(&contribution) {
        item.contribution = c / cells as f64;
    }
    let total: u32 = counts.iter().sum();
    let covered = counts.iter().filter(|&&c| c > 0).count();
    let mut prune: Vec<usize> = (0..items.len())
        .filter(|&i| items[i].contribution < settings.prune_below)
        .collect();
    prune.sort_by(|&a, &b| items[a].contribution.total_cmp(&items[b].contribution));
    CoverageReport {
        size,
        items,
        mean_layers: total as f64 / cells as f64,
        mean_layers_covered: if covered == 0 {
            0.0
        } else {
            total as f64 / covered as f64
        },
        peak: counts.iter().copied().max().unwrap_or(0),
        histogram,
        groups: group_layers,
        prune,
        counts,
    }
}

impl CoverageReport {
    /// Readable lines: the overdraw, the histogram, each group, then each item (marked if it's
    /// on the prune list).
    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![format!(
            "overdraw: {:.2} layers a pixel, {:.2} where covered, peak {}",
            self.mean_layers, self.mean_layers_covered, self.peak
        )];
        let histogram: Vec<String> = self
            .histogram
            .iter()
            .enumerate()
            .map(|(n, c)| format!("{n}{}: {c}", if n == 8 { "+" } else { "" }))
            .collect();
        lines.push(format!("pixels by layers: {}", histogram.join(", ")));
        for (layers, mean) in &self.groups {
            lines.push(format!("group {layers:?}: {mean:.2} layers a pixel"));
        }
        for (i, item) in self.items.iter().enumerate() {
            let pass = if item.group.is_some() {
                "world"
            } else {
                "screen"
            };
            let prune = if self.prune.contains(&i) {
                " (prune)"
            } else {
                ""
            };
            lines.push(format!(
                "{pass} layer {} {}: covers {:.2}%, contributes {:.2}%{prune}",
                item.layer,
                item.kind,
                item.covered * 100.0,
                item.contribution * 100.0
            ));
        }
        lines
    }

    /// The overdraw as an image, a pixel a cell, colored by [`heat`].
    pub fn heatmap(&self) -> Image {
        let rgba = self.counts.iter().flat_map(|&c| heat(c)).collect();
        Image::new(self.size, rgba).expect("a cell a pixel")
    }
}

/// The heatmap's color stops: layers and linear color.
pub const HEAT_STOPS: [(u32, [f32; 3]); 6] = [
    (0, [0.0, 0.0, 0.0]),
    (1, [0.0, 0.0, 1.0]),
    (4, [0.0, 1.0, 0.0]),
    (8, [1.0, 1.0, 0.0]),
    (16, [1.0, 0.0, 0.0]),
    (32, [1.0, 1.0, 1.0]),
];

/// The heatmap's color for `layers` as sRGB bytes: black, blue at 1, green at 4, yellow at 8,
/// red at 16 and white from 32, blended linearly between.
pub fn heat(layers: u32) -> [u8; 4] {
    let n = layers.min(32);
    let i = HEAT_STOPS.iter().rposition(|(at, _)| *at <= n).unwrap_or(0);
    let (lo, a) = HEAT_STOPS[i];
    let [r, g, b] = match HEAT_STOPS.get(i + 1) {
        Some(&(hi, z)) => {
            let t = (n - lo) as f32 / (hi - lo) as f32;
            std::array::from_fn(|c| a[c] + (z[c] - a[c]) * t)
        }
        None => a,
    };
    Color::linear(r, g, b, 1.0).to_srgb8()
}

/// One render pass of a frame: what it draws into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PassCost {
    pub label: &'static str,
    pub size: (u32, u32),
    pub samples: u32,
    /// Color targets written at once.
    pub attachments: u32,
}

impl PassCost {
    /// A pass into one target without MSAA.
    pub fn new(label: &'static str, size: (u32, u32)) -> PassCost {
        PassCost {
            label,
            size,
            samples: 1,
            attachments: 1,
        }
    }

    /// Samples written: every pixel of every target, at every sample.
    pub fn pixels(&self) -> u64 {
        self.size.0 as u64 * self.size.1 as u64 * self.samples as u64 * self.attachments as u64
    }
}

/// The GPU memory a renderer holds, in bytes, by kind (`DECISIONS.md`, "3b-P gate, traits 33 and
/// 34: accounting and API"): every texture at its real format's bytes with its mips, samples and
/// layers ([`crate::gpu::texture_bytes`]), and every buffer at its size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GpuMemory {
    /// Offscreen targets, MSAA targets included (what [`FrameCost::memory`] counts).
    pub targets: u64,
    /// Atlas pages: color and six-way light maps.
    pub atlases: u64,
    /// Font pages, baked and runtime.
    pub fonts: u64,
    /// Grading LUTs.
    pub luts: u64,
    /// The gradient ramp texture.
    pub ramps: u64,
    /// Tessellated shape meshes.
    pub meshes: u64,
    /// Instance and uniform buffers.
    pub buffers: u64,
    /// Fallback textures and small buffers every renderer keeps.
    pub other: u64,
}

impl GpuMemory {
    pub fn total(&self) -> u64 {
        self.targets
            + self.atlases
            + self.fonts
            + self.luts
            + self.ramps
            + self.meshes
            + self.buffers
            + self.other
    }

    /// Readable lines, in MiB: each kind, then the total.
    pub fn lines(&self) -> Vec<String> {
        let mib = |b: u64| b as f64 / (1024.0 * 1024.0);
        [
            ("targets", self.targets),
            ("atlases", self.atlases),
            ("fonts", self.fonts),
            ("LUTs", self.luts),
            ("ramps", self.ramps),
            ("meshes", self.meshes),
            ("buffers", self.buffers),
            ("other", self.other),
            ("total", self.total()),
        ]
        .iter()
        .map(|(kind, b)| format!("{kind}: {:.2} MiB", mib(*b)))
        .collect()
    }
}

/// A rendered frame's passes, the samples they write, and the memory of the offscreen targets
/// the renderer keeps (MSAA targets included).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameCost {
    pub passes: Vec<PassCost>,
    pub pixels: u64,
    /// In bytes.
    pub memory: u64,
}

impl FrameCost {
    pub fn new(passes: Vec<PassCost>, memory: u64) -> FrameCost {
        let pixels = passes.iter().map(PassCost::pixels).sum();
        FrameCost {
            passes,
            pixels,
            memory,
        }
    }

    /// Readable lines: the totals, then each pass.
    pub fn lines(&self) -> Vec<String> {
        let mib = self.memory as f64 / (1024.0 * 1024.0);
        let mut lines = vec![format!(
            "{} passes, {} pixels written, {mib:.2} MiB of targets",
            self.passes.len(),
            self.pixels
        )];
        for p in &self.passes {
            let mut line = format!("{}: {}x{}", p.label, p.size.0, p.size.1);
            if p.samples > 1 {
                line += &format!(", {} samples", p.samples);
            }
            if p.attachments > 1 {
                line += &format!(", {} targets", p.attachments);
            }
            lines.push(line);
        }
        lines
    }
}
