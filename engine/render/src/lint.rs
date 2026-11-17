//! The scene lint (`DECISIONS.md`, "3b-lint, scene lint" through "3b-lint feet"): automated
//! composition checks for demo scenes, on top of the coverage report.
//!
//! A scene's test declares what it means in a [`LintSpec`]: which items are backdrops, which
//! surfaces, what stands on or is rooted in what, which items may overlap or hide others, and
//! findings accepted on purpose. [`lint`] then checks one frame:
//! - **grounding**, on the art's full-size edges ([`Edges`] for textures, triangles for meshes):
//!   a prop's feet are the columns whose lowest opaque point lies within 4% of the art's height
//!   of its lowest point, each run of them one foot. A standing prop's feet must come within
//!   2 px at 1080p of the surface's top, above or below; a rooted prop's never rise above it;
//! - **crossings**, on the coverage grid: two items whose opaque cells (alpha at least half)
//!   overlap on more than 0.05% of the screen, neither a backdrop nor declared;
//! - **burial**, on the coverage grid: an item more than half hidden by what is drawn in front
//!   of it, leaving out what may hide it;
//! - **off-solid** (`DECISIONS.md`, 2026-11-17, "Track A step 1"), in world units: each side of
//!   a declared picture's opaque bounds against the side of the solid box it pictures.

use crate::coverage::{CoverageLookup, Placed, rasterize};
use crate::groups::LayerGroup;
use crate::image::Image;
use crate::scene::NodeId;
use crate::scene::{DrawItem, Frame, MeshId, Rect, TextId, TextureId, Visual};
use crate::transform::Affine;
use engine_core::math;
use std::collections::BTreeMap;
use std::fmt;

/// A texture's highest and lowest opaque texel (alpha at least 50%) in each column, at full size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edges {
    /// The texture's size.
    pub size: (u32, u32),
    /// Per column, the highest opaque row, or [`Edges::NONE`].
    pub top: Vec<u16>,
    /// Per column, the lowest opaque row, or [`Edges::NONE`].
    pub bottom: Vec<u16>,
}

impl Edges {
    /// A column with no opaque texel.
    pub const NONE: u16 = u16::MAX;

    /// The edges of `image`'s alpha: a texel is opaque from 128 of 255.
    pub fn from_image(image: &Image) -> Edges {
        let (w, h) = image.size();
        let rgba = image.rgba();
        let mut top = vec![Edges::NONE; w as usize];
        let mut bottom = vec![Edges::NONE; w as usize];
        for y in 0..h {
            for x in 0..w {
                if rgba[((y * w + x) * 4 + 3) as usize] >= 128 {
                    let x = x as usize;
                    if top[x] == Edges::NONE {
                        top[x] = y as u16;
                    }
                    bottom[x] = y as u16;
                }
            }
        }
        Edges {
            size: (w, h),
            top,
            bottom,
        }
    }

    /// Column `x`'s highest and lowest opaque rows, or none when it has none (or is past the art).
    pub fn column(&self, x: u32) -> Option<(u16, u16)> {
        let x = x as usize;
        match (self.top.get(x), self.bottom.get(x)) {
            (Some(&top), Some(&bottom)) if top != Edges::NONE => Some((top, bottom)),
            _ => None,
        }
    }
}

/// Which art an item draws: a texture (sprites), a mesh or a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Art {
    Texture(TextureId),
    Mesh(MeshId),
    Text(TextId),
}

impl Art {
    fn of(visual: &Visual) -> Option<Art> {
        match visual {
            Visual::Sprite(sprite) => Some(Art::Texture(sprite.texture)),
            Visual::Mesh { mesh, .. } => Some(Art::Mesh(*mesh)),
            Visual::Text { text, .. } => Some(Art::Text(*text)),
            _ => None,
        }
    }
}

impl fmt::Display for Art {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Art::Texture(id) => write!(f, "texture {}", id.0),
            Art::Mesh(id) => write!(f, "mesh {}", id.0),
            Art::Text(id) => write!(f, "text {}", id.0),
        }
    }
}

/// Names the items drawing one art, on any layer or on one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Select {
    pub art: Art,
    pub layer: Option<i32>,
}

impl Select {
    pub fn texture(id: TextureId) -> Select {
        Select {
            art: Art::Texture(id),
            layer: None,
        }
    }

    pub fn mesh(id: MeshId) -> Select {
        Select {
            art: Art::Mesh(id),
            layer: None,
        }
    }

    pub fn text(id: TextId) -> Select {
        Select {
            art: Art::Text(id),
            layer: None,
        }
    }

    /// Only the items on `layer`.
    pub fn on_layer(self, layer: i32) -> Select {
        Select {
            layer: Some(layer),
            ..self
        }
    }

    pub fn matches(&self, item: &DrawItem) -> bool {
        Art::of(&item.visual) == Some(self.art) && self.layer.is_none_or(|l| l == item.layer)
    }
}

/// What the lint checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Check {
    /// A foot above its surface by more than the tolerance, or with no surface under it.
    Floating,
    /// A standing prop's foot below its surface by more than the tolerance.
    Sunk,
    /// Two items' opaque areas overlapping more than allowed, undeclared.
    Crossing,
    /// An item hidden more than allowed by items in front of it, undeclared.
    Buried,
    /// A visible step where tiled art meets.
    Seam,
    /// Copies of one art in a row at the same size and spacing.
    Repetition,
    /// A side of a solid's picture further than the tolerance from the solid's side.
    OffSolid,
}

impl Check {
    pub fn name(self) -> &'static str {
        match self {
            Check::Floating => "floating",
            Check::Sunk => "sunk",
            Check::Crossing => "crossing",
            Check::Buried => "buried",
            Check::Seam => "seam",
            Check::Repetition => "repetition",
            Check::OffSolid => "off-solid",
        }
    }
}

/// A side of a box, in world units with y down.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Left,
    Top,
    Right,
    Bottom,
}

impl Side {
    pub fn name(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Top => "top",
            Side::Right => "right",
            Side::Bottom => "bottom",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ground {
    /// Feet within the tolerance of the surface, above or below.
    Stands,
    /// Feet at or behind the surface, never above it.
    Rooted,
}

/// What a scene means, for the lint: what may be overlapped or hidden, what stands on what, and
/// findings accepted on purpose.
#[derive(Clone, Debug, Default)]
pub struct LintSpec {
    backdrops: Vec<Select>,
    surfaces: Vec<Select>,
    grounded: Vec<(Ground, Select, Select)>,
    overlaps: Vec<(Select, Select)>,
    hides: Vec<(Select, Select)>,
    accepted: Vec<(Check, Select, String)>,
    pictures: Vec<(NodeId, Rect)>,
}

impl LintSpec {
    pub fn new() -> LintSpec {
        LintSpec::default()
    }

    /// Items anything may overlap or hide (a sky, hills, a near silhouette); never buried.
    pub fn backdrop(mut self, items: Select) -> LintSpec {
        self.backdrops.push(items);
        self
    }

    /// Items props stand on or are rooted in.
    pub fn surface(mut self, items: Select) -> LintSpec {
        self.surfaces.push(items);
        self
    }

    /// `props`' feet come within the tolerance of `surface`'s top (wheels, feet). `surface`
    /// must be declared with [`LintSpec::surface`].
    pub fn stands_on(mut self, props: Select, surface: Select) -> LintSpec {
        self.grounded.push((Ground::Stands, props, surface));
        self
    }

    /// `props`' feet are at or behind `surface`'s top, never above it (posts, legs, roots).
    /// `surface` must be declared with [`LintSpec::surface`].
    pub fn rooted_in(mut self, props: Select, surface: Select) -> LintSpec {
        self.grounded.push((Ground::Rooted, props, surface));
        self
    }

    /// `a` and `b` may overlap, either in front.
    pub fn may_overlap(mut self, a: Select, b: Select) -> LintSpec {
        self.overlaps.push((a, b));
        self
    }

    /// `front` may hide `hidden`.
    pub fn may_hide(mut self, front: Select, hidden: Select) -> LintSpec {
        self.hides.push((front, hidden));
        self
    }

    /// `node`'s drawing is the picture of the solid `solid`, a box in world units: each side of
    /// the picture's opaque bounds must lie within [`LintSettings::solid`] of the box's.
    pub fn pictures(mut self, node: NodeId, solid: Rect) -> LintSpec {
        self.pictures.push((node, solid));
        self
    }

    /// `check`'s findings on `items` are meant, for `reason`.
    pub fn accept(mut self, check: Check, items: Select, reason: &str) -> LintSpec {
        self.accepted.push((check, items, reason.to_string()));
        self
    }

    fn any(list: &[Select], item: &DrawItem) -> bool {
        list.iter().any(|s| s.matches(item))
    }

    /// Whether `a` and `b` are declared as a pair, either way round.
    fn pair(list: &[(Select, Select)], a: &DrawItem, b: &DrawItem) -> bool {
        list.iter()
            .any(|(x, y)| (x.matches(a) && y.matches(b)) || (x.matches(b) && y.matches(a)))
    }

    /// Whether `first` and `second` are declared as a pair in that order.
    fn ordered(list: &[(Select, Select)], first: &DrawItem, second: &DrawItem) -> bool {
        list.iter()
            .any(|(x, y)| x.matches(first) && y.matches(second))
    }
}

/// The lint's thresholds (`DECISIONS.md`, "3b-lint rules" and "3b-lint feet").
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LintSettings {
    /// The coverage grid's size against the viewport, for crossings and burial.
    pub scale: f64,
    /// Grounding's tolerance in pixels at 1080p.
    pub tolerance: f64,
    /// The share of the screen two items may overlap undeclared.
    pub crossing: f64,
    /// The share of an item that may be hidden undeclared.
    pub burial: f64,
    /// Feet are the columns whose lowest point lies within this share of the art's height of
    /// its lowest point.
    pub feet: f64,
    /// How far inside each tile, in rendered pixels, a seam's step is compared.
    pub seam_reach: u32,
    /// How much bigger, in levels of 255, a joint's step may be than the steps inside.
    pub seam_margin: f64,
    /// The share of a joint's rows that may be over the margin.
    pub seam_rows: f64,
    /// How alike copies' sizes and spacings must be to repeat, as a share.
    pub repetition: f64,
    /// How far, in world units, a side of a solid's picture may lie from the solid's side.
    pub solid: f64,
}

impl LintSettings {
    pub const DEFAULT: LintSettings = LintSettings {
        scale: 0.25,
        tolerance: 2.0,
        crossing: 0.0005,
        burial: 0.5,
        feet: 0.04,
        seam_reach: 3,
        seam_margin: 8.0,
        seam_rows: 0.1,
        repetition: 0.02,
        solid: 4.0,
    };
}

/// One problem the lint found.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub check: Check,
    pub node: NodeId,
    pub art: Art,
    pub layer: i32,
    /// The item behind, for a crossing.
    pub other: Option<(NodeId, Art, i32)>,
    /// Floating and sunk: pixels at 1080p (infinite with no surface below); crossing: the share
    /// of the screen; buried: the share of the item hidden; seam: the share of the joint's rows
    /// over the margin; repetition: the copies in the row; off-solid: the side's gap in world
    /// units.
    pub amount: f64,
    /// Where, in viewport pixels; for off-solid, the middle of the picture's side in world units.
    pub at: (f64, f64),
    /// Off-solid: which side; none for the other checks.
    pub side: Option<Side>,
    /// The frame's scene time.
    pub time: f64,
    /// The spec's reason, when it accepts the finding.
    pub accepted: Option<String>,
}

impl Finding {
    /// The finding as one readable line.
    pub fn line(&self) -> String {
        let what = format!("{} on layer {}", self.art, self.layer);
        let amount = match self.check {
            Check::Floating | Check::Sunk if self.amount.is_infinite() => {
                "no surface below".to_string()
            }
            Check::Floating | Check::Sunk => format!("{:.1} px at 1080p", self.amount),
            Check::Crossing => format!("{:.2}% of the screen", self.amount * 100.0),
            Check::Buried => format!("{:.0}% hidden", self.amount * 100.0),
            Check::Seam => format!("{:.0}% of the joint's rows", self.amount * 100.0),
            Check::Repetition => format!("{} copies", self.amount),
            Check::OffSolid => format!(
                "{} side {:.1} units off its solid",
                self.side.map_or("a", Side::name),
                self.amount
            ),
        };
        let other = match self.other {
            Some((_, art, layer)) => format!(" over {art} on layer {layer}"),
            None => String::new(),
        };
        let accepted = match &self.accepted {
            Some(reason) => format!(" (accepted: {reason})"),
            None => String::new(),
        };
        format!(
            "{}: {what}{other}, {amount}, at ({:.0}, {:.0}), t {:.2} s{accepted}",
            self.check.name(),
            self.at.0,
            self.at.1,
            self.time
        )
    }
}

/// Everything the lint found, accepted or not.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Findings {
    pub list: Vec<Finding>,
}

impl Findings {
    /// The findings the spec doesn't accept: each fails the scene.
    pub fn failing(&self) -> impl Iterator<Item = &Finding> {
        self.list.iter().filter(|f| f.accepted.is_none())
    }

    pub fn is_clean(&self) -> bool {
        self.failing().next().is_none()
    }

    pub fn lines(&self) -> Vec<String> {
        self.list.iter().map(Finding::line).collect()
    }

    /// Adds another frame's findings.
    pub fn extend(&mut self, other: Findings) {
        self.list.extend(other.list);
    }
}

impl fmt::Display for Findings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.lines().join("\n"))
    }
}

/// One column of an art's opaque outline in viewport pixels: its index (a texture column or a
/// mesh sample), its x, and its highest and lowest opaque y.
#[derive(Clone, Copy, Debug)]
struct Column {
    index: i64,
    x: f64,
    top: f64,
    bottom: f64,
}

/// An item's opaque outline, column by column, and the width a column spans, in viewport
/// pixels. Sprites use their texture's [`Edges`]; meshes are sampled every `step` across their
/// opaque triangles. Art drawn under half alpha has none.
fn outline(placed: &Placed, lookup: &dyn CoverageLookup, step: f64) -> (Vec<Column>, f64) {
    let node = placed.view.then_local(placed.item.transform);
    match &placed.item.visual {
        Visual::Sprite(sprite) if sprite.tint.a >= 0.5 => {
            let Some(edges) = lookup.edges(sprite.texture) else {
                return (Vec::new(), 0.0);
            };
            let (w, h) = sprite.size;
            let quad = node.then_local(Affine {
                m: [w, 0.0, 0.0, h, -sprite.anchor.0 * w, -sprite.anchor.1 * h],
            });
            let src = sprite.source;
            let to_v = |row: f64| ((row - src.y) / src.height).clamp(0.0, 1.0);
            let mut columns = Vec::new();
            let first = (src.x.floor() as i64).max(0);
            let last = (src.x + src.width).ceil() as i64;
            for tx in first..last {
                let Some((top, bottom)) = edges.column(tx as u32) else {
                    continue;
                };
                let u = ((tx as f64 + 0.5 - src.x) / src.width).clamp(0.0, 1.0);
                let high = quad.apply((u, to_v(top as f64)));
                let low = quad.apply((u, to_v(bottom as f64 + 1.0)));
                columns.push(Column {
                    index: tx,
                    x: low.0,
                    top: high.1.min(low.1),
                    bottom: high.1.max(low.1),
                });
            }
            let width = (quad.apply((1.0 / src.width, 0.0)).0 - quad.apply((0.0, 0.0)).0).abs();
            (columns, width)
        }
        Visual::Mesh { mesh, tint } if tint.a >= 0.5 => {
            let Some(triangles) = lookup.triangles(*mesh) else {
                return (Vec::new(), 0.0);
            };
            let solid: Vec<[(f64, f64); 3]> = triangles
                .iter()
                .filter(|t| t.alpha as f64 * tint.a as f64 >= 0.5)
                .map(|t| t.points.map(|[x, y]| node.apply((x, y))))
                .collect();
            let (mut x0, mut x1) = (f64::MAX, f64::MIN);
            for p in solid.iter().flatten() {
                (x0, x1) = (x0.min(p.0), x1.max(p.0));
            }
            let mut columns = Vec::new();
            if x0 > x1 {
                return (columns, step);
            }
            let n = ((x1 - x0) / step).ceil() as i64;
            for i in 0..n {
                let x = x0 + (i as f64 + 0.5) * step;
                let (mut top, mut bottom) = (f64::MAX, f64::MIN);
                for t in &solid {
                    if let Some((a, b)) = vertical_span(t, x) {
                        (top, bottom) = (top.min(a), bottom.max(b));
                    }
                }
                if top <= bottom {
                    columns.push(Column {
                        index: i,
                        x,
                        top,
                        bottom,
                    });
                }
            }
            (columns, step)
        }
        _ => (Vec::new(), 0.0),
    }
}

/// Where the vertical line at `x` crosses triangle `t`: its highest and lowest y.
fn vertical_span(t: &[(f64, f64); 3], x: f64) -> Option<(f64, f64)> {
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for i in 0..3 {
        let (a, b) = (t[i], t[(i + 1) % 3]);
        let (left, right) = if a.0 <= b.0 { (a, b) } else { (b, a) };
        if x < left.0 || x > right.0 {
            continue;
        }
        if right.0 == left.0 {
            (lo, hi) = (lo.min(left.1.min(right.1)), hi.max(left.1.max(right.1)));
        } else {
            let y = left.1 + (right.1 - left.1) * (x - left.0) / (right.0 - left.0);
            (lo, hi) = (lo.min(y), hi.max(y));
        }
    }
    (lo <= hi).then_some((lo, hi))
}

/// A surface's top at `x`: that of the column whose span covers `x`, nearest it, if any.
fn top_at((columns, width): &(Vec<Column>, f64), x: f64) -> Option<f64> {
    columns
        .iter()
        .filter(|c| (c.x - x).abs() <= width / 2.0 + 1e-9)
        .min_by(|a, b| (a.x - x).abs().total_cmp(&(b.x - x).abs()))
        .map(|c| c.top)
}

/// A foot's gaps: for each of its columns, how far below it its surface's top lies (negative
/// when the column is below the surface; infinite with no surface under it), and where.
type Gaps = Vec<(f64, (f64, f64))>;

/// The worst amount found so far, and where.
type Worst = Option<(f64, (f64, f64))>;

/// The scene lint on one frame: grounding, crossings and burial (`DECISIONS.md`, "3b-lint
/// rules"), the frame drawn through `groups` (checked by [`crate::groups::validate`]) over a
/// `viewport`, its art from `lookup`. Findings the spec accepts carry its reason.
///
/// # Panics
///
/// If `spec` grounds props on a surface it doesn't declare with [`LintSpec::surface`].
pub fn lint(
    frame: &Frame,
    groups: &[LayerGroup],
    viewport: (f64, f64),
    spec: &LintSpec,
    settings: &LintSettings,
    lookup: &dyn CoverageLookup,
) -> Findings {
    for (_, _, surface) in &spec.grounded {
        assert!(
            spec.surfaces.contains(surface),
            "{surface:?} grounds props but isn't declared a surface"
        );
    }
    let raster = rasterize(frame, groups, viewport, settings.scale, lookup);
    // Viewport pixels to pixels at 1080p.
    let px = 1080.0 / viewport.1;
    let tolerance = settings.tolerance / px;
    let finding = |check, placed: &Placed, amount, at| Finding {
        check,
        node: placed.item.node,
        art: Art::of(&placed.item.visual).expect("drawn art"),
        layer: placed.item.layer,
        other: None,
        amount,
        at,
        side: None,
        time: frame.time,
        accepted: None,
    };
    let drawn: Vec<&Placed> = raster
        .placed
        .iter()
        .filter(|p| Art::of(&p.item.visual).is_some())
        .collect();
    let mut list = Vec::new();

    // Grounding.
    for (ground, props, surface) in &spec.grounded {
        let surfaces: Vec<(Vec<Column>, f64)> = drawn
            .iter()
            .filter(|p| surface.matches(&p.item))
            .map(|p| outline(p, lookup, 1.0 / px))
            .collect();
        for placed in drawn.iter().filter(|p| props.matches(&p.item)) {
            let (columns, _) = outline(placed, lookup, 1.0 / px);
            let Some(lowest) = columns.iter().map(|c| c.bottom).reduce(f64::max) else {
                continue;
            };
            let highest = columns.iter().map(|c| c.top).fold(f64::MAX, f64::min);
            let band = settings.feet * (lowest - highest);
            // Each run of adjacent foot columns is one foot.
            let mut feet: Vec<Gaps> = Vec::new();
            let mut previous: Option<i64> = None;
            for column in columns.iter().filter(|c| c.bottom >= lowest - band) {
                if previous.is_none_or(|p| column.index != p + 1) {
                    feet.push(Vec::new());
                }
                previous = Some(column.index);
                let top = surfaces
                    .iter()
                    .filter_map(|s| top_at(s, column.x))
                    .min_by(|a, b| {
                        (a - column.bottom)
                            .abs()
                            .total_cmp(&(b - column.bottom).abs())
                    });
                let gap = top.map_or(f64::INFINITY, |t| t - column.bottom);
                if let Some(foot) = feet.last_mut() {
                    foot.push((gap, (column.x, column.bottom)));
                }
            }
            let (mut float, mut sink): (Worst, Worst) = (None, None);
            let worse = |slot: &mut Worst, amount: f64, at| {
                if slot.is_none_or(|(worst, _)| amount > worst) {
                    *slot = Some((amount, at));
                }
            };
            for foot in &feet {
                let closest = foot
                    .iter()
                    .copied()
                    .reduce(|a, b| if b.0 < a.0 { b } else { a });
                let farthest = foot
                    .iter()
                    .copied()
                    .reduce(|a, b| if b.0 > a.0 { b } else { a });
                match (ground, closest, farthest) {
                    // A standing foot is judged by where it comes closest to its surface.
                    (Ground::Stands, Some((gap, at)), _) if gap > tolerance => {
                        worse(&mut float, gap, at)
                    }
                    (Ground::Stands, Some((gap, at)), _) if gap < -tolerance => {
                        worse(&mut sink, -gap, at)
                    }
                    // A rooted foot never rises above its surface anywhere.
                    (Ground::Rooted, _, Some((gap, at))) if gap > tolerance => {
                        worse(&mut float, gap, at)
                    }
                    _ => {}
                }
            }
            if let Some((gap, at)) = float {
                list.push(finding(Check::Floating, placed, gap * px, at));
            }
            if let Some((depth, at)) = sink {
                list.push(finding(Check::Sunk, placed, depth * px, at));
            }
        }
    }

    // Crossings and burial, on the grid.
    let cells = (raster.size.0 * raster.size.1) as usize;
    let centre = |cell: usize| {
        let (x, y) = (cell as u32 % raster.size.0, cell as u32 / raster.size.0);
        (
            (x as f64 + 0.5) / raster.scale,
            (y as f64 + 0.5) / raster.scale,
        )
    };
    // Each cell's drawn items back to front, with their alpha there.
    let mut by_cell: Vec<Vec<(usize, f64)>> = vec![Vec::new(); cells];
    for (i, placed) in raster.placed.iter().enumerate() {
        if Art::of(&placed.item.visual).is_none() {
            continue;
        }
        for (&cell, &(alpha, _)) in &placed.cells {
            by_cell[cell].push((i, alpha.min(1.0)));
        }
    }
    let item = |i: usize| &raster.placed[i].item;
    let exempt = |a: &DrawItem, b: &DrawItem| {
        LintSpec::any(&spec.backdrops, a)
            || LintSpec::any(&spec.backdrops, b)
            || LintSpec::pair(&spec.overlaps, a, b)
            || spec.grounded.iter().any(|(_, props, surface)| {
                (props.matches(a) && surface.matches(b)) || (props.matches(b) && surface.matches(a))
            })
    };
    let mut overlaps: BTreeMap<(usize, usize), (usize, (f64, f64))> = BTreeMap::new();
    for (cell, fragments) in by_cell.iter().enumerate() {
        let opaque: Vec<usize> = fragments
            .iter()
            .filter(|f| f.1 >= 0.5)
            .map(|f| f.0)
            .collect();
        let c = centre(cell);
        for (k, &back) in opaque.iter().enumerate() {
            for &front in &opaque[k + 1..] {
                let entry = overlaps.entry((back, front)).or_insert((0, (0.0, 0.0)));
                entry.0 += 1;
                entry.1 = (entry.1.0 + c.0, entry.1.1 + c.1);
            }
        }
    }
    for (&(back, front), &(count, sum)) in &overlaps {
        let share = count as f64 / cells as f64;
        if share <= settings.crossing || exempt(item(back), item(front)) {
            continue;
        }
        let at = (sum.0 / count as f64, sum.1 / count as f64);
        let mut f = finding(Check::Crossing, &raster.placed[front], share, at);
        let behind = item(back);
        f.other = Some((
            behind.node,
            Art::of(&behind.visual).expect("drawn art"),
            behind.layer,
        ));
        list.push(f);
    }
    for (i, placed) in raster.placed.iter().enumerate() {
        if Art::of(&placed.item.visual).is_none()
            || placed.cells.is_empty()
            || LintSpec::any(&spec.backdrops, &placed.item)
        {
            continue;
        }
        let (mut hidden, mut sum) = (0usize, (0.0, 0.0));
        for &cell in placed.cells.keys() {
            let mut light = 1.0;
            for &(j, alpha) in by_cell[cell].iter().filter(|f| f.0 > i) {
                if !LintSpec::ordered(&spec.hides, item(j), &placed.item) {
                    light *= 1.0 - alpha;
                }
            }
            if light < 0.5 {
                hidden += 1;
                let c = centre(cell);
                sum = (sum.0 + c.0, sum.1 + c.1);
            }
        }
        let share = hidden as f64 / placed.cells.len() as f64;
        if share > settings.burial {
            let at = (sum.0 / hidden as f64, sum.1 / hidden as f64);
            list.push(finding(Check::Buried, placed, share, at));
        }
    }

    // Pictures against their solids, in world units.
    for &(node, solid) in &spec.pictures {
        let item = frame
            .world
            .items
            .iter()
            .find(|item| item.node == node)
            .unwrap_or_else(|| {
                panic!("{node:?} is declared a solid's picture but isn't drawn in the world pass")
            });
        let Some([x0, y0, x1, y1]) = opaque_bounds(item, lookup) else {
            panic!("{node:?} is declared a solid's picture but has no opaque sprite or mesh art");
        };
        let (mid_x, mid_y) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let sides = [
            (Side::Left, x0, solid.x, (x0, mid_y)),
            (Side::Top, y0, solid.y, (mid_x, y0)),
            (Side::Right, x1, solid.x + solid.width, (x1, mid_y)),
            (Side::Bottom, y1, solid.y + solid.height, (mid_x, y1)),
        ];
        for (side, drawn, wanted, at) in sides {
            let gap = (drawn - wanted).abs();
            if gap > settings.solid {
                list.push(Finding {
                    check: Check::OffSolid,
                    node,
                    art: Art::of(&item.visual).expect("drawn art"),
                    layer: item.layer,
                    other: None,
                    amount: gap,
                    at,
                    side: Some(side),
                    time: frame.time,
                    accepted: None,
                });
            }
        }
    }

    let placed = raster.placed.iter().map(|p| &p.item);
    accept(&mut list, spec, placed.chain(&frame.world.items));
    Findings { list }
}

/// An item's opaque bounds in world units, `[x0, y0, x1, y1]`: a sprite's opaque texels (alpha
/// at least half, from its texture's [`Edges`]) or a mesh's opaque triangles, through the item's
/// world transform. None for other art, art drawn under half alpha, or art with nothing opaque.
fn opaque_bounds(item: &DrawItem, lookup: &dyn CoverageLookup) -> Option<[f64; 4]> {
    let corners: Vec<(f64, f64)> = match &item.visual {
        Visual::Sprite(sprite) if sprite.tint.a >= 0.5 => {
            let edges = lookup.edges(sprite.texture)?;
            let src = sprite.source;
            let (mut c0, mut c1, mut r0, mut r1) = (i64::MAX, i64::MIN, f64::MAX, f64::MIN);
            for tx in (src.x.floor() as i64).max(0)..(src.x + src.width).ceil() as i64 {
                if let Some((top, bottom)) = edges.column(tx as u32) {
                    (c0, c1) = (c0.min(tx), c1.max(tx));
                    (r0, r1) = (r0.min(top as f64), r1.max(bottom as f64 + 1.0));
                }
            }
            if c0 > c1 {
                return None;
            }
            let (w, h) = sprite.size;
            let quad = item.transform.then_local(Affine {
                m: [w, 0.0, 0.0, h, -sprite.anchor.0 * w, -sprite.anchor.1 * h],
            });
            let u = |col: f64| ((col - src.x) / src.width).clamp(0.0, 1.0);
            let v = |row: f64| ((row - src.y) / src.height).clamp(0.0, 1.0);
            let (u0, u1) = (u(c0 as f64), u(c1 as f64 + 1.0));
            let (v0, v1) = (v(r0), v(r1));
            [(u0, v0), (u1, v0), (u0, v1), (u1, v1)]
                .map(|p| quad.apply(p))
                .to_vec()
        }
        Visual::Mesh { mesh, tint } if tint.a >= 0.5 => lookup
            .triangles(*mesh)?
            .iter()
            .filter(|t| t.alpha as f64 * tint.a as f64 >= 0.5)
            .flat_map(|t| t.points.map(|[x, y]| item.transform.apply((x, y))))
            .collect(),
        _ => return None,
    };
    corners.iter().fold(None, |bounds, &(x, y)| {
        let [x0, y0, x1, y1] = bounds.unwrap_or([x, y, x, y]);
        Some([x0.min(x), y0.min(y), x1.max(x), y1.max(y)])
    })
}

/// Marks the findings `spec` accepts with its reason.
fn accept<'a>(list: &mut [Finding], spec: &LintSpec, items: impl Iterator<Item = &'a DrawItem>) {
    let by_node: BTreeMap<NodeId, &DrawItem> = items.map(|item| (item.node, item)).collect();
    for f in list {
        if let Some(item) = by_node.get(&f.node) {
            f.accepted = spec
                .accepted
                .iter()
                .find(|(check, items, _)| *check == f.check && items.matches(item))
                .map(|(_, _, reason)| reason.clone());
        }
    }
}

/// An item's origin and size in viewport pixels.
fn footprint(placed: &Placed) -> Option<((f64, f64), (f64, f64))> {
    let node = placed.view.then_local(placed.item.transform);
    let [a, b, c, d, ..] = node.m;
    let (sx, sy) = (math::sqrt(a * a + b * b), math::sqrt(c * c + d * d));
    let size = match &placed.item.visual {
        Visual::Sprite(sprite) => (sprite.size.0 * sx, sprite.size.1 * sy),
        Visual::Mesh { .. } | Visual::Text { .. } => (sx, sy),
        _ => return None,
    };
    Some((node.apply((0.0, 0.0)), size))
}

/// Whether `a` and `b` differ by at most `share` of the larger.
fn near(a: f64, b: f64, share: f64) -> bool {
    (a - b).abs() <= share * a.abs().max(b.abs())
}

/// An upright, opaque sprite's bounds in viewport pixels, and its first and last columns'
/// opaque spans.
struct Tile<'a> {
    placed: &'a Placed,
    texture: TextureId,
    x: (f64, f64),
    y: (f64, f64),
    first: Option<(f64, f64)>,
    last: Option<(f64, f64)>,
}

fn tile<'a>(placed: &'a Placed, lookup: &dyn CoverageLookup) -> Option<Tile<'a>> {
    let Visual::Sprite(sprite) = &placed.item.visual else {
        return None;
    };
    let node = placed.view.then_local(placed.item.transform);
    if sprite.tint.a < 0.5 || node.m[1] != 0.0 || node.m[2] != 0.0 {
        return None;
    }
    let (columns, _) = outline(placed, lookup, 1.0);
    let span = |c: Option<&Column>| c.map(|c| (c.top, c.bottom));
    let (w, h) = sprite.size;
    let quad = node.then_local(Affine {
        m: [w, 0.0, 0.0, h, -sprite.anchor.0 * w, -sprite.anchor.1 * h],
    });
    let (p, q) = (quad.apply((0.0, 0.0)), quad.apply((1.0, 1.0)));
    Some(Tile {
        placed,
        texture: sprite.texture,
        x: (p.0.min(q.0), p.0.max(q.0)),
        y: (p.1.min(q.1), p.1.max(q.1)),
        first: span(columns.first()),
        last: span(columns.last()),
    })
}

/// The lint's checks on a rendered frame (`DECISIONS.md`, "3b-lint plan"): **seams**, where
/// two sprites of one texture on one layer meet edge to edge, the step across the joint against
/// the largest step up to [`LintSettings::seam_reach`] pixels inside either tile, on each row
/// both are opaque; and **repetition**, three or more copies of one art on one layer in a row,
/// found from the frame's placements. `rgba` is the frame rendered at `size` over `viewport`.
#[allow(clippy::too_many_arguments)]
pub fn pixels(
    rgba: &[u8],
    size: (u32, u32),
    frame: &Frame,
    groups: &[LayerGroup],
    viewport: (f64, f64),
    spec: &LintSpec,
    settings: &LintSettings,
    lookup: &dyn CoverageLookup,
) -> Findings {
    let raster = rasterize(frame, groups, viewport, settings.scale, lookup);
    let scale = (size.0 as f64 / viewport.0, size.1 as f64 / viewport.1);
    let finding = |check, placed: &Placed, amount, at| Finding {
        check,
        node: placed.item.node,
        art: Art::of(&placed.item.visual).expect("drawn art"),
        layer: placed.item.layer,
        other: None,
        amount,
        at,
        side: None,
        time: frame.time,
        accepted: None,
    };
    let mut list = Vec::new();

    // Seams.
    let tiles: Vec<Tile> = raster
        .placed
        .iter()
        .filter_map(|p| tile(p, lookup))
        .collect();
    let pixel = |x: i64, y: i64| -> [i32; 3] {
        let i = ((y * size.0 as i64 + x) * 4) as usize;
        [rgba[i] as i32, rgba[i + 1] as i32, rgba[i + 2] as i32]
    };
    // The step between pixels x - 1 and x on row y: the largest channel difference.
    let step = |x: i64, y: i64| -> i32 {
        let (a, b) = (pixel(x - 1, y), pixel(x, y));
        (0..3).map(|c| (a[c] - b[c]).abs()).max().unwrap_or(0)
    };
    let reach = settings.seam_reach as i64;
    for left in &tiles {
        for right in &tiles {
            let same =
                left.texture == right.texture && left.placed.item.layer == right.placed.item.layer;
            if !same || (left.x.1 - right.x.0).abs() * scale.0 > 0.5 {
                continue;
            }
            let (Some(a), Some(b)) = (left.last, right.first) else {
                continue;
            };
            let top = a.0.max(b.0).max(left.y.0).max(right.y.0);
            let bottom = a.1.min(b.1).min(left.y.1).min(right.y.1);
            let joint = (right.x.0 * scale.0).round() as i64;
            if joint - reach < 1 || joint + reach >= size.0 as i64 || top >= bottom {
                continue;
            }
            let rows = ((top * scale.1).ceil().max(0.0) as i64)
                ..((bottom * scale.1).floor().min(size.1 as f64) as i64);
            let (mut all, mut bad) = (0usize, 0usize);
            for y in rows {
                let inside = (1..=reach)
                    .flat_map(|k| [step(joint - k, y), step(joint + k, y)])
                    .max()
                    .unwrap_or(0);
                all += 1;
                if (step(joint, y) - inside) as f64 > settings.seam_margin {
                    bad += 1;
                }
            }
            let share = bad as f64 / all.max(1) as f64;
            if all > 0 && share > settings.seam_rows {
                let at = (right.x.0, (top + bottom) / 2.0);
                let mut f = finding(Check::Seam, right.placed, share, at);
                let other = &left.placed.item;
                let art = Art::of(&other.visual).expect("drawn art");
                f.other = Some((other.node, art, other.layer));
                list.push(f);
            }
        }
    }

    // Repetition: copies of one art on one layer, left to right.
    type Copy<'a> = (&'a Placed, (f64, f64), (f64, f64));
    let mut kinds: BTreeMap<(i32, String), Vec<Copy>> = BTreeMap::new();
    for placed in &raster.placed {
        if let (Some(art), Some((at, extent))) = (Art::of(&placed.item.visual), footprint(placed)) {
            kinds
                .entry((placed.item.layer, art.to_string()))
                .or_default()
                .push((placed, at, extent));
        }
    }
    let share = settings.repetition;
    for copies in kinds.values_mut() {
        copies.sort_by(|a, b| a.1.0.total_cmp(&b.1.0));
        let mut start = 0;
        while start + 2 < copies.len() {
            let (_, first, extent) = copies[start];
            let spacing = copies[start + 1].1.0 - first.0;
            let mut end = start + 1;
            while end < copies.len() {
                let (_, at, size) = copies[end];
                let gap = at.0 - copies[end - 1].1.0;
                let alike = near(size.0, extent.0, share)
                    && near(size.1, extent.1, share)
                    && (at.1 - first.1).abs() <= share * extent.1
                    && spacing > 0.0
                    && near(gap, spacing, share);
                if !alike {
                    break;
                }
                end += 1;
            }
            if end - start >= 3 {
                let placed = copies[start].0;
                let count = (end - start) as f64;
                list.push(finding(Check::Repetition, placed, count, first));
                start = end;
            } else {
                start += 1;
            }
        }
    }
    accept(&mut list, spec, raster.placed.iter().map(|p| &p.item));
    Findings { list }
}
