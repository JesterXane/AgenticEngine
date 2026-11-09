//! Shapes (`DECISIONS.md`, "Shapes"): vector paths filled or stroked with solid colors or
//! gradients, tessellated into triangle meshes with lyon (`lyon_tessellation`).
//!
//! A [`Shape`] is parts drawn in order, each a [`Path`], a [`Style`] and a [`Paint`]. Meshes
//! are tessellated per zoom bucket: the drawn scale is rounded up to a power of two
//! ([`bucket`]) and curves are flattened within [`TOLERANCE_PX`] screen pixels at that scale
//! ([`bucket_tolerance`]). [`BucketCache`] keeps each bucket's mesh until it goes unused for
//! [`EVICT_AFTER`] frames. Gradients are baked into 256-texel ramp rows ([`ramp`]).

use crate::color::Color;
use crate::pen::Pen;
use crate::scene::MeshId;
use lyon_tessellation::math::{Angle, point, vector};
use lyon_tessellation::path::PathEvent;
use lyon_tessellation::path::iterator::PathIterator;
use lyon_tessellation::{
    BuffersBuilder, FillOptions, FillTessellator, FillVertex, LineCap, LineJoin, StrokeOptions,
    StrokeTessellator, StrokeVertex, VertexBuffers,
};
use std::collections::BTreeMap;

/// Curves stay within this many screen pixels of the true path.
pub const TOLERANCE_PX: f32 = 0.1;
/// The smallest and largest zoom buckets: drawn scales from 1/256 to 256.
pub const MIN_BUCKET: i32 = -8;
pub const MAX_BUCKET: i32 = 8;
/// A bucket's mesh is freed after this many frames unused.
pub const EVICT_AFTER: u64 = 120;
/// Texels in a gradient ramp row.
pub const RAMP_WIDTH: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Command {
    Move(f32, f32),
    Line(f32, f32),
    Quad(f32, f32, f32, f32),
    Cubic(f32, f32, f32, f32, f32, f32),
    Arc {
        center: (f32, f32),
        radii: (f32, f32),
        sweep: f32,
        rotation: f32,
    },
    Close,
}

/// A vector path in shape units, as subpaths of lines, curves and arcs. The y axis points
/// down, so positive angles turn clockwise on screen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    commands: Vec<Command>,
}

/// A flattened subpath.
#[derive(Clone, Debug, PartialEq)]
pub struct Polyline {
    pub points: Vec<(f32, f32)>,
    /// Whether a side runs from the last point back to the first.
    pub closed: bool,
}

impl Path {
    pub fn new() -> Self {
        Path::default()
    }

    /// Starts a subpath.
    pub fn move_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.commands.push(Command::Move(x, y));
        self
    }

    pub fn line_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.commands.push(Command::Line(x, y));
        self
    }

    /// A quadratic Bézier curve through control point (cx, cy).
    pub fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) -> &mut Self {
        self.commands.push(Command::Quad(cx, cy, x, y));
        self
    }

    /// A cubic Bézier curve through control points (c1x, c1y) and (c2x, c2y).
    pub fn cubic_to(
        &mut self,
        c1x: f32,
        c1y: f32,
        c2x: f32,
        c2y: f32,
        x: f32,
        y: f32,
    ) -> &mut Self {
        self.commands.push(Command::Cubic(c1x, c1y, c2x, c2y, x, y));
        self
    }

    /// An elliptical arc around (cx, cy) with radii (rx, ry), its axes turned by `rotation`,
    /// sweeping `sweep` radians from the current point (lyon's `arc`).
    pub fn arc(
        &mut self,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        sweep: f32,
        rotation: f32,
    ) -> &mut Self {
        self.commands.push(Command::Arc {
            center: (cx, cy),
            radii: (rx, ry),
            sweep,
            rotation,
        });
        self
    }

    /// Closes the subpath with a side back to its start.
    pub fn close(&mut self) -> &mut Self {
        self.commands.push(Command::Close);
        self
    }

    /// Appends `other`'s subpaths.
    pub fn extend(&mut self, other: &Path) -> &mut Self {
        self.commands.extend_from_slice(&other.commands);
        self
    }

    pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Path {
        Path::polygon(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)])
    }

    /// A rectangle with quarter-circle corners of radius `r` (at most half the shorter side).
    pub fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
        let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
        let q = std::f32::consts::FRAC_PI_2;
        let mut p = Path::new();
        p.move_to(x + r, y)
            .line_to(x + w - r, y)
            .arc(x + w - r, y + r, r, r, q, 0.0)
            .line_to(x + w, y + h - r)
            .arc(x + w - r, y + h - r, r, r, q, 0.0)
            .line_to(x + r, y + h)
            .arc(x + r, y + h - r, r, r, q, 0.0)
            .line_to(x, y + r)
            .arc(x + r, y + r, r, r, q, 0.0)
            .close();
        p
    }

    pub fn circle(cx: f32, cy: f32, r: f32) -> Path {
        Path::ellipse(cx, cy, r, r)
    }

    pub fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32) -> Path {
        let mut p = Path::new();
        p.move_to(cx + rx, cy)
            .arc(cx, cy, rx, ry, std::f32::consts::TAU, 0.0)
            .close();
        p
    }

    /// A closed subpath through `points`.
    pub fn polygon(points: &[(f32, f32)]) -> Path {
        let mut p = Path::polyline(points);
        if !points.is_empty() {
            p.close();
        }
        p
    }

    /// An open subpath through `points`.
    pub fn polyline(points: &[(f32, f32)]) -> Path {
        let mut p = Path::new();
        for (i, &(x, y)) in points.iter().enumerate() {
            if i == 0 {
                p.move_to(x, y);
            } else {
                p.line_to(x, y);
            }
        }
        p
    }

    pub(crate) fn points(&self) -> impl Iterator<Item = f32> + '_ {
        self.commands.iter().flat_map(|c| match *c {
            Command::Move(x, y) | Command::Line(x, y) => vec![x, y],
            Command::Quad(a, b, c, d) => vec![a, b, c, d],
            Command::Cubic(a, b, c, d, e, f) => vec![a, b, c, d, e, f],
            Command::Arc {
                center,
                radii,
                sweep,
                rotation,
            } => vec![center.0, center.1, radii.0, radii.1, sweep, rotation],
            Command::Close => vec![],
        })
    }

    fn to_lyon(&self) -> lyon_tessellation::path::Path {
        let mut b = lyon_tessellation::path::Path::builder().with_svg();
        for c in &self.commands {
            match *c {
                Command::Move(x, y) => {
                    b.move_to(point(x, y));
                }
                Command::Line(x, y) => {
                    b.line_to(point(x, y));
                }
                Command::Quad(cx, cy, x, y) => {
                    b.quadratic_bezier_to(point(cx, cy), point(x, y));
                }
                Command::Cubic(ax, ay, bx, by, x, y) => {
                    b.cubic_bezier_to(point(ax, ay), point(bx, by), point(x, y));
                }
                Command::Arc {
                    center,
                    radii,
                    sweep,
                    rotation,
                } => b.arc(
                    point(center.0, center.1),
                    vector(radii.0, radii.1),
                    Angle::radians(sweep),
                    Angle::radians(rotation),
                ),
                Command::Close => b.close(),
            }
        }
        b.build()
    }

    /// The subpaths as straight lines within `tolerance` of the curves.
    pub fn flatten(&self, tolerance: f32) -> Vec<Polyline> {
        let mut lines: Vec<Polyline> = Vec::new();
        for event in self.to_lyon().iter().flattened(tolerance) {
            match event {
                PathEvent::Begin { at } => lines.push(Polyline {
                    points: vec![(at.x, at.y)],
                    closed: false,
                }),
                PathEvent::Line { to, .. } => {
                    if let Some(line) = lines.last_mut() {
                        line.points.push((to.x, to.y));
                    }
                }
                PathEvent::End { close, .. } => {
                    if let Some(line) = lines.last_mut() {
                        line.closed = close;
                    }
                }
                PathEvent::Quadratic { .. } | PathEvent::Cubic { .. } => {
                    unreachable!("flattened paths have only lines")
                }
            }
        }
        lines
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillRule {
    NonZero,
    EvenOdd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join {
    Miter,
    Round,
    Bevel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cap {
    Butt,
    Square,
    Round,
}

/// On and off lengths in shape units, repeated along each subpath from its start, shifted by
/// `offset`. An odd-length pattern repeats to even, as in SVG.
#[derive(Clone, Debug, PartialEq)]
pub struct Dash {
    pub pattern: Vec<f32>,
    pub offset: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub width: f32,
    pub join: Join,
    pub cap: Cap,
    pub miter_limit: f32,
    pub dash: Option<Dash>,
}

impl Stroke {
    /// Miter joins, butt caps and a miter limit of 4 (lyon's defaults), undashed.
    pub fn new(width: f32) -> Self {
        Stroke {
            width,
            join: Join::Miter,
            cap: Cap::Butt,
            miter_limit: StrokeOptions::DEFAULT_MITER_LIMIT,
            dash: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Style {
    Fill(FillRule),
    Stroke(Stroke),
}

/// A gradient stop: `offset` from 0 to 1 along the gradient.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stop {
    pub offset: f32,
    pub color: Color,
}

/// What a gradient does past its ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spread {
    Pad,
    Repeat,
    Reflect,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    Solid(Color),
    /// 0 at `start`, 1 at `end`, constant across.
    Linear {
        start: (f32, f32),
        end: (f32, f32),
        stops: Vec<Stop>,
        spread: Spread,
    },
    /// 0 at `center`, 1 at `radius` from it.
    Radial {
        center: (f32, f32),
        radius: f32,
        stops: Vec<Stop>,
        spread: Spread,
    },
}

impl Paint {
    /// A gradient's stops; none for a solid color.
    pub fn stops(&self) -> Option<&[Stop]> {
        match self {
            Paint::Solid(_) => None,
            Paint::Linear { stops, .. } | Paint::Radial { stops, .. } => Some(stops),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub path: Path,
    pub style: Style,
    pub paint: Paint,
}

impl Part {
    /// A non-zero fill.
    pub fn fill(path: Path, paint: Paint) -> Part {
        Part {
            path,
            style: Style::Fill(FillRule::NonZero),
            paint,
        }
    }

    pub fn stroke(path: Path, stroke: Stroke, paint: Paint) -> Part {
        Part {
            path,
            style: Style::Stroke(stroke),
            paint,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    pub parts: Vec<Part>,
    /// Drawn by hand with this pen ([`crate::pen`]), or exactly.
    pub pen: Option<Pen>,
}

impl Shape {
    /// Checks the numbers lyon and the shaders rely on.
    pub fn validate(&self) -> Result<(), String> {
        if let Some(pen) = &self.pen {
            pen.check()?;
        }
        for (i, part) in self.parts.iter().enumerate() {
            let err = |e: String| Err(format!("part {i}: {e}"));
            if part.path.points().any(|v| !v.is_finite()) {
                return err("path numbers must be finite".into());
            }
            if let Style::Stroke(s) = &part.style {
                if !(s.width.is_finite() && s.width > 0.0) {
                    return err(format!("stroke width must be positive, not {}", s.width));
                }
                if !(s.miter_limit.is_finite() && s.miter_limit >= 1.0) {
                    return err(format!(
                        "miter limit must be at least 1, not {}",
                        s.miter_limit
                    ));
                }
                if let Some(d) = &s.dash {
                    let bad = d.pattern.iter().any(|v| !(v.is_finite() && *v >= 0.0));
                    let total: f32 = d.pattern.iter().sum();
                    if d.pattern.is_empty() || bad || total <= 0.0 || !d.offset.is_finite() {
                        return err(format!(
                            "a dash pattern needs lengths of at least 0 with a positive sum, \
                             not {:?} (offset {})",
                            d.pattern, d.offset
                        ));
                    }
                }
            }
            if let Some(stops) = part.paint.stops() {
                if stops.is_empty() {
                    return err("a gradient needs at least one stop".into());
                }
                if stops.iter().any(|s| !(0.0..=1.0).contains(&s.offset)) {
                    return err("stop offsets must be from 0 to 1".into());
                }
                if stops.windows(2).any(|w| w[1].offset < w[0].offset) {
                    return err("stop offsets must not decrease".into());
                }
            }
            match part.paint {
                Paint::Linear { start, end, .. } => {
                    let finite = [start.0, start.1, end.0, end.1]
                        .iter()
                        .all(|v| v.is_finite());
                    if !finite || start == end {
                        return err("a linear gradient needs distinct, finite ends".into());
                    }
                }
                Paint::Radial { center, radius, .. } => {
                    let finite = center.0.is_finite() && center.1.is_finite();
                    if !finite || !(radius.is_finite() && radius > 0.0) {
                        return err(format!(
                            "a radial gradient's radius must be positive, not {radius}"
                        ));
                    }
                }
                Paint::Solid(_) => {}
            }
        }
        Ok(())
    }
}

/// Cuts flattened subpaths into dashes, each an open polyline. Each subpath starts the
/// pattern again; a closed one dashes its closing side too. Zero-length dashes are dropped.
pub fn dash(lines: &[Polyline], dash: &Dash) -> Vec<Vec<(f32, f32)>> {
    let mut pattern = dash.pattern.clone();
    if pattern.len() % 2 == 1 {
        pattern.extend_from_within(..);
    }
    let total: f32 = pattern.iter().sum();
    let mut out = Vec::new();
    if pattern.is_empty() || total.is_nan() || total <= 0.0 {
        return out;
    }
    let mut finish = |dash: Vec<(f32, f32)>| {
        if dash.windows(2).any(|w| w[0] != w[1]) {
            out.push(dash);
        }
    };
    for line in lines {
        let mut points = line.points.clone();
        if line.closed && points.len() > 1 {
            points.push(points[0]);
        }
        let Some(&first) = points.first() else {
            continue;
        };
        let mut index = 0;
        let mut phase = dash.offset.rem_euclid(total);
        while phase >= pattern[index] {
            phase -= pattern[index];
            index = (index + 1) % pattern.len();
        }
        let mut remaining = pattern[index] - phase;
        let mut current = if index % 2 == 0 { vec![first] } else { vec![] };
        for w in points.windows(2) {
            let (a, b) = (w[0], w[1]);
            let length = ((b.0 - a.0) * (b.0 - a.0) + (b.1 - a.1) * (b.1 - a.1)).sqrt();
            let mut at = 0.0;
            while length - at > remaining {
                at += remaining;
                let f = at / length;
                let p = (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f);
                if index % 2 == 0 {
                    current.push(p);
                    finish(std::mem::take(&mut current));
                } else {
                    current = vec![p];
                }
                index = (index + 1) % pattern.len();
                remaining = pattern[index];
            }
            remaining -= length - at;
            if index % 2 == 0 {
                current.push(b);
            }
        }
        if index % 2 == 0 {
            finish(current);
        }
    }
    out
}

fn lerp(a: Color, b: Color, f: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * f,
        g: a.g + (b.g - a.g) * f,
        b: a.b + (b.b - a.b) * f,
        a: a.a + (b.a - a.a) * f,
    }
}

/// A gradient's ramp row: [`RAMP_WIDTH`] texels, texel i sampled at (i + 0.5) / 256,
/// interpolated in linear light and stored as premultiplied sRGB RGBA8. Past the first and
/// last stops the ramp holds their colors; equal offsets make a hard stop.
pub fn ramp(stops: &[Stop]) -> Vec<u8> {
    let mut row = Vec::with_capacity(RAMP_WIDTH * 4);
    for i in 0..RAMP_WIDTH {
        let t = (i as f32 + 0.5) / RAMP_WIDTH as f32;
        let color = match stops {
            [] => Color::TRANSPARENT,
            [first, ..] if t <= first.offset => first.color,
            [.., last] if t >= last.offset => last.color,
            _ => stops
                .windows(2)
                .find(|w| t < w[1].offset)
                .map(|w| {
                    let f = (t - w[0].offset) / (w[1].offset - w[0].offset);
                    lerp(w[0].color, w[1].color, f)
                })
                .unwrap_or(Color::TRANSPARENT),
        };
        row.extend(color.to_srgb8_premultiplied());
    }
    row
}

/// One mesh vertex: its position in shape units; for a solid color the color and mode
/// `[0, 0]`; for a gradient its gradient coordinates, ramp row and mode `[kind, spread]`
/// (kind 1 linear, 2 radial; spread 0 pad, 1 repeat, 2 reflect).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MeshVertex {
    pub position: [f32; 2],
    pub paint: [f32; 4],
    pub mode: [f32; 2],
}

/// The size of one mesh vertex in the vertex buffer.
pub const MESH_VERTEX_BYTES: u64 = 32;

impl MeshVertex {
    pub(crate) fn write(&self, bytes: &mut Vec<u8>) {
        for v in self.position.iter().chain(&self.paint).chain(&self.mode) {
            bytes.extend(v.to_le_bytes());
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshData {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
}

impl MeshData {
    /// The area its triangles cover, in the shape's units (overlaps count twice).
    pub fn area(&self) -> f32 {
        self.indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| self.vertices[i as usize].position);
                ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0
            })
            .sum()
    }
}

fn spread_mode(spread: Spread) -> f32 {
    match spread {
        Spread::Pad => 0.0,
        Spread::Repeat => 1.0,
        Spread::Reflect => 2.0,
    }
}

/// The vertex for a point of a part painted with `paint`, whose gradient uses ramp `row`.
fn vertex(paint: &Paint, row: f32, (x, y): (f32, f32)) -> MeshVertex {
    let (paint, mode) = match *paint {
        Paint::Solid(c) => ([c.r, c.g, c.b, c.a], [0.0, 0.0]),
        Paint::Linear {
            start, end, spread, ..
        } => {
            let (dx, dy) = (end.0 - start.0, end.1 - start.1);
            let t = ((x - start.0) * dx + (y - start.1) * dy) / (dx * dx + dy * dy);
            ([t, 0.0, row, 0.0], [1.0, spread_mode(spread)])
        }
        Paint::Radial {
            center,
            radius,
            spread,
            ..
        } => {
            let g = [(x - center.0) / radius, (y - center.1) / radius];
            ([g[0], g[1], row, 0.0], [2.0, spread_mode(spread)])
        }
    };
    MeshVertex {
        position: [x, y],
        paint,
        mode,
    }
}

/// Tessellates every part into one mesh, flattening curves within `tolerance` shape units.
/// `ramp_rows[i]` is part i's ramp row (ignored for solid colors).
pub fn tessellate(shape: &Shape, ramp_rows: &[u32], tolerance: f32) -> Result<MeshData, String> {
    let mut buffers: VertexBuffers<MeshVertex, u32> = VertexBuffers::new();
    for (i, part) in shape.parts.iter().enumerate() {
        let row = ramp_rows.get(i).copied().unwrap_or(0) as f32;
        let paint = &part.paint;
        let error = |e: lyon_tessellation::TessellationError| format!("part {i}: {e:?}");
        match &part.style {
            Style::Fill(rule) => {
                let rule = match rule {
                    FillRule::NonZero => lyon_tessellation::FillRule::NonZero,
                    FillRule::EvenOdd => lyon_tessellation::FillRule::EvenOdd,
                };
                let options = FillOptions::tolerance(tolerance).with_fill_rule(rule);
                let mut out = BuffersBuilder::new(&mut buffers, |v: FillVertex| {
                    vertex(paint, row, v.position().to_tuple())
                });
                FillTessellator::new()
                    .tessellate_path(&part.path.to_lyon(), &options, &mut out)
                    .map_err(error)?;
            }
            Style::Stroke(stroke) => {
                let options = StrokeOptions::tolerance(tolerance)
                    .with_line_width(stroke.width)
                    .with_miter_limit(stroke.miter_limit)
                    .with_line_join(match stroke.join {
                        Join::Miter => LineJoin::Miter,
                        Join::Round => LineJoin::Round,
                        Join::Bevel => LineJoin::Bevel,
                    })
                    .with_line_cap(match stroke.cap {
                        Cap::Butt => LineCap::Butt,
                        Cap::Square => LineCap::Square,
                        Cap::Round => LineCap::Round,
                    });
                let path = match &stroke.dash {
                    None => part.path.to_lyon(),
                    Some(d) => {
                        let mut b = lyon_tessellation::path::Path::builder();
                        for dash in dash(&part.path.flatten(tolerance), d) {
                            b.begin(point(dash[0].0, dash[0].1));
                            for &(x, y) in &dash[1..] {
                                b.line_to(point(x, y));
                            }
                            b.end(false);
                        }
                        b.build()
                    }
                };
                let mut out = BuffersBuilder::new(&mut buffers, |v: StrokeVertex| {
                    vertex(paint, row, v.position().to_tuple())
                });
                StrokeTessellator::new()
                    .tessellate_path(&path, &options, &mut out)
                    .map_err(error)?;
            }
        }
    }
    Ok(MeshData {
        vertices: buffers.vertices,
        indices: buffers.indices,
    })
}

fn power_of_two(k: i32) -> f64 {
    if k >= 0 {
        (1u64 << k) as f64
    } else {
        1.0 / (1u64 << -k) as f64
    }
}

/// The zoom bucket for a drawn scale: the smallest k with 2^k at or above it, from
/// [`MIN_BUCKET`] to [`MAX_BUCKET`]. None for zero, negative or non-finite scales.
pub fn bucket(scale: f64) -> Option<i32> {
    if !(scale.is_finite() && scale > 0.0) {
        return None;
    }
    let mut k = MIN_BUCKET;
    while k < MAX_BUCKET && power_of_two(k) < scale {
        k += 1;
    }
    Some(k)
}

/// A bucket's scale: 2^bucket pixels a shape unit.
pub fn bucket_scale(bucket: i32) -> f64 {
    power_of_two(bucket)
}

/// The tolerance in shape units that keeps curves within [`TOLERANCE_PX`] at a bucket's scale.
pub fn bucket_tolerance(bucket: i32) -> f32 {
    TOLERANCE_PX / power_of_two(bucket) as f32
}

/// Values per mesh and zoom bucket, each freed after [`EVICT_AFTER`] frames unused.
#[derive(Debug)]
pub struct BucketCache<T> {
    entries: BTreeMap<(u32, i32), (T, u64)>,
    frame: u64,
}

impl<T> Default for BucketCache<T> {
    fn default() -> Self {
        BucketCache {
            entries: BTreeMap::new(),
            frame: 0,
        }
    }
}

impl<T> BucketCache<T> {
    /// The value for `(mesh, bucket)`, made by `make` if it isn't cached. Marks it used.
    pub fn get_or_insert_with(
        &mut self,
        mesh: MeshId,
        bucket: i32,
        make: impl FnOnce() -> T,
    ) -> &T {
        let frame = self.frame;
        let entry = self
            .entries
            .entry((mesh.0, bucket))
            .or_insert_with(|| (make(), frame));
        entry.1 = frame;
        &entry.0
    }

    /// Sets the value for `(mesh, bucket)`, replacing any there. Marks it used.
    pub fn insert(&mut self, mesh: MeshId, bucket: i32, value: T) {
        self.entries.insert((mesh.0, bucket), (value, self.frame));
    }

    pub fn get(&self, mesh: MeshId, bucket: i32) -> Option<&T> {
        self.entries.get(&(mesh.0, bucket)).map(|e| &e.0)
    }

    /// Ends a frame, freeing what went unused for [`EVICT_AFTER`] frames.
    pub fn end_frame(&mut self) {
        self.frame += 1;
        let frame = self.frame;
        self.entries
            .retain(|_, (_, used)| frame - *used < EVICT_AFTER);
    }

    pub fn remove_mesh(&mut self, mesh: MeshId) {
        self.entries.retain(|key, _| key.0 != mesh.0);
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Every cached value.
    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.entries.values().map(|(value, _)| value)
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
