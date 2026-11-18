//! Track I step 1, the platformer navigation graph (`DECISIONS.md`, 2026-11-18, "Track I step 1,
//! the navigation graph" and "Track I step 1, links and costs").
//!
//! Nodes are surface spans: each stretch of floor, slope or platform top a creature can stand on,
//! and for a creature that clings, the wall faces and ceilings beside open room. A fly zone or a
//! burrow shape, authored by name in the room's map, is one node. Links join spans the creature's
//! own [`MoveProfile`] can cross:
//! - **walk**, between floors that meet end to end;
//! - **jump**, along the jump's real arc (rise to its height, across at its jump speed, down at
//!   its gravity up to its max fall), with its box swept against the solids;
//! - **fall**, the same arc with no rise, walking off a floor's end;
//! - **fly** and **burrow**, between a zone and each floor it overlaps, both ways;
//! - **cling**, between a wall and the floors, ceilings and walls it meets end to end, both ways.
//!
//! A link costs the whole milliseconds its move takes, from the middle of one span to the middle of
//! the next, so A* finds that creature's quickest route.

use super::Graph;
use super::movement::{MoveKind, MoveProfile};
use engine_core::math::sqrt;
use engine_core::state_hash::StateHasher;
use engine_core::vec::IVec2;
use engine_physics::{Aabb, Solids, TriggerShape, walkable};

/// What a span is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpanKind {
    /// A top a creature can stand on: `a` its left end, `b` its right.
    Floor,
    /// A solid's side face, `a` its top end, `b` its bottom; `facing` is -1 for a face looking
    /// left (a solid's left side), 1 for one looking right.
    Wall { facing: i8 },
    /// A solid's underside a clinging creature can hang from: `a` its left end, `b` its right.
    Ceiling,
    /// A fly zone: `a` and `b` its bounds' corners.
    Fly,
    /// A burrow shape: `a` and `b` its bounds' corners.
    Burrow,
}

/// One node of the graph.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub kind: SpanKind,
    pub a: (f64, f64),
    pub b: (f64, f64),
    /// A zone's name in the room's map.
    pub zone: Option<String>,
}

impl Span {
    /// Where its node sits, for costs and the heuristic: its middle.
    pub fn middle(&self) -> (f64, f64) {
        ((self.a.0 + self.b.0) / 2.0, (self.a.1 + self.b.1) / 2.0)
    }

    /// A floor's surface height at `x`, if `x` is over it.
    fn surface(&self, x: f64) -> Option<f64> {
        if x < self.a.0 || x > self.b.0 {
            return None;
        }
        let run = self.b.0 - self.a.0;
        Some(if run <= 0.0 {
            self.a.1
        } else {
            self.a.1 + (self.b.1 - self.a.1) * (x - self.a.0) / run
        })
    }

    fn ends(&self) -> [(f64, f64); 2] {
        [self.a, self.b]
    }
}

/// How a link is crossed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LinkKind {
    Walk,
    Jump,
    Fall,
    Fly,
    Cling,
    Burrow,
}

/// One directed link.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub from: u32,
    pub to: u32,
    pub kind: LinkKind,
    /// Whole milliseconds the move takes, middle to middle; at least 1.
    pub cost: u32,
    /// Where the move leaves `from`: a jump's or fall's take-off, the point where floors meet.
    pub leave: (f64, f64),
    /// Where it arrives on `to`: a jump's or fall's landing.
    pub arrive: (f64, f64),
}

/// A room's authored zones, by name: where a flyer may fly and a burrower dig.
#[derive(Clone, Debug, Default)]
pub struct NavZones {
    pub fly: Vec<(String, TriggerShape)>,
    pub burrow: Vec<(String, TriggerShape)>,
}

/// The navigation graph of one room for one movement profile.
#[derive(Clone, Debug)]
pub struct PlatformGraph {
    spans: Vec<Span>,
    links: Vec<Link>,
    /// Per node, its links' indices, in link order.
    out: Vec<Vec<u32>>,
    top_speed: f64,
    size: (f64, f64),
    fingerprint: u64,
}

/// Ends closer than this meet.
const MEET: f64 = 1.0;
/// Jump take-offs are tried this far apart along a floor, and at both its ends.
const TAKE_OFF_STEP: f64 = 8.0;
/// The arc is checked at least every this many units moved.
const ARC_STEP: f64 = 2.0;
/// An arc that hasn't landed by now lands nowhere.
const ARC_LIMIT: f64 = 10.0;

fn dist(p: (f64, f64), q: (f64, f64)) -> f64 {
    let (dx, dy) = (p.0 - q.0, p.1 - q.1);
    sqrt(dx * dx + dy * dy)
}

fn meet(p: (f64, f64), q: (f64, f64)) -> bool {
    dist(p, q) <= MEET
}

/// A whole-unit rectangle, `[x0, x1) × [y0, y1)`.
#[derive(Clone, Copy)]
struct Rect {
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
}

impl Rect {
    fn of(b: &Aabb) -> Rect {
        let max = b.max();
        Rect {
            x0: b.pos.x as i64,
            y0: b.pos.y as i64,
            x1: max.x as i64,
            y1: max.y as i64,
        }
    }
}

/// `pieces` with `[lo, hi]` taken out; touching doesn't cut.
fn cut(pieces: Vec<(i64, i64)>, lo: i64, hi: i64) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    for (l, h) in pieces {
        if lo < h && hi > l {
            if lo > l {
                out.push((l, lo));
            }
            if hi < h {
                out.push((hi, h));
            }
        } else {
            out.push((l, h));
        }
    }
    out
}

/// Intervals at one fixed coordinate, merged where they touch or overlap, in order.
fn merged(mut pieces: Vec<(i64, i64)>) -> Vec<(i64, i64)> {
    pieces.sort();
    let mut out: Vec<(i64, i64)> = Vec::new();
    for (l, h) in pieces {
        match out.last_mut() {
            Some(last) if l <= last.1 => last.1 = last.1.max(h),
            _ => out.push((l, h)),
        }
    }
    out
}

/// Groups `(fixed, lo, hi)` faces by `fixed`, merges each group, then cuts each piece by
/// `blocks(fixed)`'s ranges; faces in `(fixed, lo)` order.
fn faces(
    mut raw: Vec<(i64, i64, i64)>,
    blocks: impl Fn(i64) -> Vec<(i64, i64)>,
) -> Vec<(i64, i64, i64)> {
    raw.sort();
    let mut out = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        let fixed = raw[i].0;
        let mut group = Vec::new();
        while i < raw.len() && raw[i].0 == fixed {
            group.push((raw[i].1, raw[i].2));
            i += 1;
        }
        let mut pieces = merged(group);
        for (lo, hi) in blocks(fixed) {
            pieces = cut(pieces, lo, hi);
        }
        out.extend(
            pieces
                .into_iter()
                .filter(|(l, h)| h > l)
                .map(|(l, h)| (fixed, l, h)),
        );
    }
    out
}

impl PlatformGraph {
    /// The graph of `solids` (its live boxes, solid tiles, slope tiles and ground lines, on every
    /// layer) and `zones`, for a creature moving as `profile` says.
    pub fn build(solids: &Solids, zones: &NavZones, profile: &MoveProfile) -> PlatformGraph {
        let (w, h) = (profile.size.0 as i64, profile.size.1 as i64);
        let mut rects: Vec<Rect> = solids
            .live_boxes()
            .map(|(_, b)| Rect::of(&b.aabb))
            .collect();
        // Every solid's top, as (y, x0, x1); a solid tile's only where no slope tile sits on it.
        let mut tops: Vec<(i64, i64, i64)> = rects.iter().map(|r| (r.y0, r.x0, r.x1)).collect();
        let mut sloped: Vec<((f64, f64), (f64, f64))> = Vec::new();
        if let Some(tiles) = solids.tiles() {
            for row in 0..tiles.rows() as i32 {
                for col in 0..tiles.cols() as i32 {
                    if tiles.is_solid(col, row) {
                        let r = Rect::of(&tiles.tile_box(col, row));
                        rects.push(r);
                        if tiles.slope(col, row - 1).is_none() {
                            tops.push((r.y0, r.x0, r.x1));
                        }
                    } else if let Some([_, top_a, top_b, _]) = tiles.slope_outline(col, row) {
                        sloped.push((top_a, top_b));
                    }
                }
            }
        }
        for line in solids.lines() {
            for pair in line.points().windows(2) {
                if walkable(pair[1] - pair[0]) {
                    let p = |v: IVec2| (v.x as f64, v.y as f64);
                    sloped.push((p(pair[0]), p(pair[1])));
                }
            }
        }

        // A top is a floor where nothing fills the creature's height above it.
        let floors = faces(tops, |y| {
            rects
                .iter()
                .filter(|r| r.y0 < y && y - h < r.y1)
                .map(|r| (r.x0, r.x1))
                .collect()
        });
        let mut spans: Vec<Span> = floors
            .iter()
            .map(|&(y, l, r)| Span {
                kind: SpanKind::Floor,
                a: (l as f64, y as f64),
                b: (r as f64, y as f64),
                zone: None,
            })
            .collect();
        spans.extend(sloped.iter().map(|&(a, b)| Span {
            kind: SpanKind::Floor,
            a,
            b,
            zone: None,
        }));
        let floor_count = spans.len();

        if profile.can(MoveKind::Cling) {
            for facing in [-1i8, 1] {
                let raw = rects
                    .iter()
                    .map(|r| (if facing < 0 { r.x0 } else { r.x1 }, r.y0, r.y1))
                    .collect();
                let walls = faces(raw, |x| {
                    let (s0, s1) = if facing < 0 { (x - w, x) } else { (x, x + w) };
                    rects
                        .iter()
                        .filter(|r| r.x0 < s1 && s0 < r.x1)
                        .map(|r| (r.y0, r.y1))
                        .collect()
                });
                spans.extend(walls.iter().map(|&(x, t, b)| Span {
                    kind: SpanKind::Wall { facing },
                    a: (x as f64, t as f64),
                    b: (x as f64, b as f64),
                    zone: None,
                }));
            }
            let undersides = rects.iter().map(|r| (r.y1, r.x0, r.x1)).collect();
            let ceilings = faces(undersides, |y| {
                rects
                    .iter()
                    .filter(|r| r.y0 < y + h && y < r.y1)
                    .map(|r| (r.x0, r.x1))
                    .collect()
            });
            spans.extend(ceilings.iter().map(|&(y, l, r)| Span {
                kind: SpanKind::Ceiling,
                a: (l as f64, y as f64),
                b: (r as f64, y as f64),
                zone: None,
            }));
        }
        let mut zone_shapes: Vec<TriggerShape> = Vec::new();
        for (kind, move_kind, list) in [
            (SpanKind::Fly, MoveKind::Fly, &zones.fly),
            (SpanKind::Burrow, MoveKind::Burrow, &zones.burrow),
        ] {
            if !profile.can(move_kind) {
                continue;
            }
            for (name, shape) in list {
                let bounds = shape.bounds();
                let max = bounds.max();
                spans.push(Span {
                    kind,
                    a: (bounds.pos.x as f64, bounds.pos.y as f64),
                    b: (max.x as f64, max.y as f64),
                    zone: Some(name.clone()),
                });
                zone_shapes.push(shape.clone());
            }
        }
        let zone_start = spans.len() - zone_shapes.len();

        let mut builder = Links { links: Vec::new() };
        let walk_time = |p: (f64, f64), q: (f64, f64)| dist(p, q) / profile.walk;

        // Walk: floors that meet end to end.
        if profile.can(MoveKind::Walk) {
            for i in 0..floor_count {
                for j in 0..floor_count {
                    if i == j {
                        continue;
                    }
                    for p in spans[i].ends() {
                        if let Some(&q) = spans[j].ends().iter().find(|&&q| meet(p, q)) {
                            let t =
                                walk_time(spans[i].middle(), p) + walk_time(q, spans[j].middle());
                            builder.add(i, j, LinkKind::Walk, t, p, q);
                        }
                    }
                }
            }
        }

        // Jump and fall: arcs off each floor.
        let arcs = Arcs {
            solids,
            spans: &spans[..floor_count],
            profile,
            bottom: spans[..floor_count]
                .iter()
                .map(|s| s.a.1.max(s.b.1))
                .chain(rects.iter().map(|r| r.y1 as f64))
                .fold(0.0, f64::max)
                + h as f64
                + 1.0,
        };
        for i in 0..floor_count {
            let s = &spans[i];
            if profile.can(MoveKind::Jump) && profile.jump_height > 0.0 {
                let run = s.b.0 - s.a.0;
                let n = (run / TAKE_OFF_STEP).floor() as usize;
                let mut xs: Vec<f64> = (0..=n).map(|k| s.a.0 + k as f64 * TAKE_OFF_STEP).collect();
                if xs.last().is_none_or(|&x| x < s.b.0) {
                    xs.push(s.b.0);
                }
                for x in xs {
                    let start = (x, s.surface(x).unwrap_or(s.a.1));
                    for dir in [-1.0, 1.0] {
                        if let Some((j, land, air)) = arcs.fly(start, dir, true)
                            && j != i
                        {
                            let t = walk_time(s.middle(), start)
                                + air
                                + walk_time(land, spans[j].middle());
                            builder.add(i, j, LinkKind::Jump, t, start, land);
                        }
                    }
                }
            }
            if profile.can(MoveKind::Walk) {
                let half = profile.size.0 as f64 / 2.0;
                for (end, dir) in [(s.a, -1.0), (s.b, 1.0)] {
                    let start = (end.0 + dir * half, end.1);
                    if let Some((j, land, air)) = arcs.fly(start, dir, false)
                        && j != i
                    {
                        let t =
                            walk_time(s.middle(), end) + air + walk_time(land, spans[j].middle());
                        builder.add(i, j, LinkKind::Fall, t, end, land);
                    }
                }
            }
        }

        // Cling: walls and the floors, ceilings and walls they meet.
        for i in floor_count..zone_start {
            for j in 0..zone_start {
                if i == j {
                    continue;
                }
                for p in spans[i].ends() {
                    if let Some(&q) = spans[j].ends().iter().find(|&&q| meet(p, q)) {
                        let t = walk_time(spans[i].middle(), p) + walk_time(q, spans[j].middle());
                        builder.add(i, j, LinkKind::Cling, t, p, q);
                        builder.add(j, i, LinkKind::Cling, t, q, p);
                    }
                }
            }
        }

        // Fly and burrow: each zone and the floors (and same-kind zones) it overlaps.
        for (k, shape) in zone_shapes.iter().enumerate() {
            let z = zone_start + k;
            let kind = match spans[z].kind {
                SpanKind::Fly => LinkKind::Fly,
                _ => LinkKind::Burrow,
            };
            let centre = spans[z].middle();
            for (j, s) in spans[..floor_count].iter().enumerate() {
                let (x0, x1) = (s.a.0.min(s.b.0), s.a.0.max(s.b.0));
                let (y0, y1) = (s.a.1.min(s.b.1), s.a.1.max(s.b.1));
                let strip = Aabb::new(
                    IVec2::new(x0.floor() as i32, y0.floor() as i32 - 1),
                    IVec2::new(
                        ((x1 - x0).ceil() as i32).max(1),
                        (y1 - y0).ceil() as i32 + 2,
                    ),
                );
                if shape.intersects(&TriggerShape::Box(strip)) {
                    let mid = s.middle();
                    builder.add(j, z, kind, walk_time(mid, centre), mid, centre);
                    builder.add(z, j, kind, walk_time(centre, mid), centre, mid);
                }
            }
            for (m, other) in zone_shapes.iter().enumerate() {
                let o = zone_start + m;
                if o != z && spans[o].kind == spans[z].kind && shape.intersects(other) {
                    let to = spans[o].middle();
                    builder.add(z, o, kind, walk_time(centre, to), centre, to);
                }
            }
        }

        let mut links = builder.links;
        links.sort_by_key(|l| (l.from, l.to, l.kind));
        let mut out = vec![Vec::new(); spans.len()];
        for (n, l) in links.iter().enumerate() {
            out[l.from as usize].push(n as u32);
        }
        let mut hasher = StateHasher::new();
        let mut put = |v: f64| hasher.write_bytes(&v.to_bits().to_le_bytes());
        for s in &spans {
            put(match s.kind {
                SpanKind::Floor => 0.0,
                SpanKind::Wall { facing } => 1.0 + facing as f64,
                SpanKind::Ceiling => 3.0,
                SpanKind::Fly => 4.0,
                SpanKind::Burrow => 5.0,
            });
            for v in [s.a.0, s.a.1, s.b.0, s.b.1] {
                put(v);
            }
        }
        for l in &links {
            for v in [
                l.from as f64,
                l.to as f64,
                l.kind as u8 as f64,
                l.cost as f64,
            ] {
                put(v);
            }
        }
        let fingerprint = hasher.finish();
        PlatformGraph {
            spans,
            links,
            out,
            top_speed: profile.top_speed(),
            size: (profile.size.0 as f64, profile.size.1 as f64),
            fingerprint,
        }
    }

    /// The creature's box, width and height, as built for.
    pub fn size(&self) -> (f64, f64) {
        self.size
    }

    /// A hash of every span and link: two graphs with the same fingerprint plan the same paths. A
    /// follower compares it to ask for a repath when the graph has been rebuilt.
    pub fn fingerprint(&self) -> u64 {
        self.fingerprint
    }

    /// The nodes, by index.
    pub fn spans(&self) -> &[Span] {
        &self.spans
    }

    /// Every link, by `(from, to, kind)`.
    pub fn links(&self) -> &[Link] {
        &self.links
    }

    /// `node`'s links, in order.
    pub fn links_from(&self, node: u32) -> impl Iterator<Item = &Link> {
        self.out[node as usize]
            .iter()
            .map(|&n| &self.links[n as usize])
    }
}

impl Graph for PlatformGraph {
    fn node_count(&self) -> u32 {
        self.spans.len() as u32
    }

    fn neighbors(&self, node: u32, out: &mut Vec<(u32, u32)>) {
        out.extend(self.links_from(node).map(|l| (l.to, l.cost)));
    }

    /// The straight line between the two middles at the creature's top speed, rounded down; no
    /// move is quicker, so it never overestimates.
    fn heuristic(&self, from: u32, to: u32) -> u32 {
        let d = dist(
            self.spans[from as usize].middle(),
            self.spans[to as usize].middle(),
        );
        ((d / self.top_speed) * 1000.0).floor() as u32
    }
}

/// Links as they're found, the cheapest kept per `(from, to, kind)`.
struct Links {
    links: Vec<Link>,
}

impl Links {
    fn add(
        &mut self,
        from: usize,
        to: usize,
        kind: LinkKind,
        seconds: f64,
        leave: (f64, f64),
        arrive: (f64, f64),
    ) {
        let cost = ((seconds * 1000.0).ceil() as u32).max(1);
        let (from, to) = (from as u32, to as u32);
        match self
            .links
            .iter_mut()
            .find(|l| l.from == from && l.to == to && l.kind == kind)
        {
            Some(l) if cost < l.cost => {
                l.cost = cost;
                l.leave = leave;
                l.arrive = arrive;
            }
            Some(_) => {}
            None => self.links.push(Link {
                from,
                to,
                kind,
                cost,
                leave,
                arrive,
            }),
        }
    }
}

/// Jump and fall arcs over a room's floors.
struct Arcs<'a> {
    solids: &'a Solids,
    spans: &'a [Span],
    profile: &'a MoveProfile,
    /// Below this, nothing is left to land on.
    bottom: f64,
}

impl Arcs<'_> {
    /// Where the arc from feet at `start`, across at the jump speed toward `dir`, rising first if
    /// `rise`, first lands: the floor, the landing point and the seconds in the air. None if the
    /// creature's box hits a solid on the way or nothing is below.
    fn fly(&self, start: (f64, f64), dir: f64, rise: bool) -> Option<(usize, (f64, f64), f64)> {
        let p = self.profile;
        let vx = dir * p.jump_speed;
        let vy0 = if rise { -p.jump_launch() } else { 0.0 };
        let cap = (p.max_fall - vy0) / p.gravity;
        let at = |t: f64| -> (f64, f64, f64) {
            let x = start.0 + vx * t;
            if t <= cap {
                (
                    x,
                    start.1 + vy0 * t + p.gravity * t * t / 2.0,
                    vy0 + p.gravity * t,
                )
            } else {
                let y = start.1 + vy0 * cap + p.gravity * cap * cap / 2.0;
                (x, y + p.max_fall * (t - cap), p.max_fall)
            }
        };
        let dt = ARC_STEP / p.top_speed();
        let (w, h) = p.size;
        let blocked = |x: f64, y: f64| {
            let b = Aabb::new(
                IVec2::new(
                    (x - w as f64 / 2.0).round() as i32,
                    (y - h as f64).round() as i32,
                ),
                IVec2::new(w, h),
            );
            self.solids.collides(&b, u32::MAX)
        };
        let mut prev = start;
        let mut t = 0.0;
        while t < ARC_LIMIT {
            t += dt;
            let (x, y, v) = at(t);
            if v > 0.0 {
                let landing = self
                    .spans
                    .iter()
                    .enumerate()
                    .filter_map(|(j, s)| {
                        let now = s.surface(x)?;
                        let before = s.surface(prev.0.clamp(s.a.0, s.b.0))?;
                        (prev.1 <= before && y >= now).then_some((j, now))
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((j, surface)) = landing {
                    return (!blocked(x, surface)).then_some((j, (x, surface), t));
                }
            }
            if blocked(x, y) || y > self.bottom {
                return None;
            }
            prev = (x, y);
        }
        None
    }
}
