//! The village's picture. Left: the tree chart, a column per lineage, with `ChildOf` as elbow lines and
//! `Owes` as dashed gold curves routed around everyone, each name on a plate; under it, the web of
//! `Friends` as chords of a ring of every villager, and beside that what the timeline has done and the
//! key. Right: the village map, with homes, the square,
//! every walker and a ring around each who arrives or leaves; under it, the counters. Everything is made in code, from pools of nodes made on the first
//! sync, so a frame only changes visibility, tint and place.

use crate::sim::{
    BELL_FAMILIES, DUSK_STEP, REPAINT_STEP, RING_STEPS, SQUARE_RADIUS, STAGES, SURNAMES, Village,
    Villager, bell_step,
};
use crate::{DESPAWN_STEP, REFUSE_STEP};
use engine_render::scene::NodeId;
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::gpu::Gpu;
use engine_render::image::Image;
use engine_render::renderer::{Corner, Overlay, Renderer};
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextId, TextureId, Visual};
use engine_render::text::{Font, FontId, TextSpec};
use engine_render::transform::Transform;

/// A rectangle: left, top, width and height.
type Bounds = (f64, f64, f64, f64);
/// A ring showing: where it was made, whether it's an arrival, and its age in steps.
type RingShown = ((f32, f32), bool, u32);

/// The logical view: one unit a logical pixel, y down.
pub const VIEWPORT: (f64, f64) = (1920.0, 1080.0);
/// Behind everything.
pub const CLEAR: Color = Color {
    r: 0.008,
    g: 0.009,
    b: 0.014,
    a: 1.0,
};

/// The tree chart: a column per lineage.
const TREE_LEFT: f64 = 20.0;
const COLUMN: f64 = 290.0;
const TREE_TOP: f64 = 70.0;
const TREE_BOTTOM: f64 = 520.0;
const GENERATION_Y: [f64; 2] = [160.0, 270.0];
const GRANDCHILD_Y: f64 = 340.0;
const GRANDCHILD_GAP: f64 = 60.0;
const CHILD_DX: f64 = 75.0;
const GRANDCHILD_DX: f64 = 18.0;
/// Where the trunk from a parent turns toward its children.
const BAR_Y: f64 = 215.0;

/// The village map, and where its middle, the square, is drawn.
pub const MAP: (f64, f64, f64, f64) = (1220.0, 70.0, 680.0, 490.0);
const MAP_CENTER: (f64, f64) = (MAP.0 + MAP.2 / 2.0, MAP.1 + MAP.3 / 2.0 + 10.0);

/// The text blocks' places.
pub const LOG_AT: (f64, f64) = (560.0, 545.0);
/// The log's size, its widest line in characters, so it stays in its column, and the most lines it has
/// room for above the key.
pub const LOG_SIZE: f32 = 16.0;
pub const LOG_WRAP: usize = 76;
pub const LOG_LINES: usize = 13;
/// A line of text's height, in ems, at a line height of 1: measured on `ecs-crowd`'s renders (20-point
/// lines 27.3 apart).
pub const LINE_EM: f64 = 1.365;
/// The key's size, and where it starts: under the log's lines, with a gap.
pub const KEY_SIZE: f32 = 16.0;
pub const KEY_AT: (f64, f64) = (
    560.0,
    545.0 + LOG_LINES as f64 * LOG_SIZE as f64 * LINE_EM + 10.0,
);

/// The web of friends: a ring of every villager in family order, under the tree, and its panel.
pub const WEB: (f64, f64, f64, f64) = (TREE_LEFT, 540.0, 520.0, 520.0);
const WEB_CENTER: (f64, f64) = (WEB.0 + WEB.2 / 2.0, WEB.1 + WEB.3 / 2.0 + 10.0);
pub const WEB_RADIUS: f64 = 170.0;
pub const WEB_NODE: f64 = 10.0;
/// How far in from the ring a chord's middle reaches, at least.
const CHORD_DEPTH: f64 = 14.0;
/// The size names are drawn at, in the tree and on the ring.
pub const NAME_SIZE: f32 = 15.0;
const COUNTERS_AT: (f64, f64) = (MAP.0, 590.0);

/// The colors for sleep, ghosts, the web and debts, in linear light. Each villager's own is the crest
/// they read through their family's prefab (`crate::sim::CRESTS`).
const ASLEEP: [f32; 3] = [0.32, 0.33, 0.38];
const LINEAGE_LINE: [f32; 3] = [0.55, 0.56, 0.62];
/// Pale cyan, apart from every lineage's color and from the cut friendships' red.
const FRIEND: [f32; 3] = [0.2, 0.85, 1.0];
const CUT: [f32; 3] = [0.95, 0.15, 0.15];
const DEBT: [f32; 3] = [1.0, 0.78, 0.15];
const REFUSED: [f32; 3] = [1.0, 0.2, 0.2];
const ARRIVAL: [f32; 3] = [0.4, 1.0, 0.55];
/// Amber, apart from Ashdown's orange.
const DEPARTURE: [f32; 3] = [1.0, 0.85, 0.4];

const NODE: f64 = 14.0;
const WALKER: f64 = 9.0;
/// How near a live dot's middle may come to a despawn ring's before the ring isn't drawn: its radius
/// plus a dot's white backing.
pub const DESPAWN_REACH: f32 = 24.0;
/// A home's square on the map, its outline included.
const HOME: f64 = 19.0;
/// A friendship's curve: dots this wide, this far apart, so it reads as one line at any length.
pub const ARC_DOT: f64 = 2.5;
const ARC_SPACING: f64 = 2.0;
/// Where a name starts, right of its dot, and its plate, a little before it.
const NAME_DX: f64 = 14.0;
const PLATE_DX: f64 = 12.0;
/// A debt's dashes: each this long, with this gap, along its curve.
const DASH: f64 = 8.0;
const DASH_GAP: f64 = 5.0;
/// A name's plate: how wide per character and how tall, at the names' 15-point size.
const PLATE_PER_CHAR: f64 = 8.6;
const PLATE_HEIGHT: f64 = 20.0;
/// The panels' shade, which name plates share.
const PANEL: [f32; 3] = [0.03, 0.033, 0.045];
/// The frame-timing overlay's distance from the frame's edges, as the text blocks keep theirs.
const OVERLAY_MARGIN: f64 = 20.0;
/// Bram's refusal ring: around his dot, inside where his name's plate starts.
const REFUSED_RING: f64 = 23.0;

const DOT: TextureId = TextureId(1);
const SOLID: TextureId = TextureId(2);
const RING: TextureId = TextureId(3);
const FONT: FontId = FontId(0);
const TITLE_TEXT: TextId = TextId(1);
const LOG_TEXT: TextId = TextId(2);
const KEY_TEXT: TextId = TextId(3);
const COUNTERS_TEXT: TextId = TextId(4);
const MAP_TEXT: TextId = TextId(5);
const REFUSAL_TEXT: TextId = TextId(6);
const WEB_TEXT: TextId = TextId(7);
const SURNAME_TEXT: u32 = 10;
const NAME_TEXT: u32 = 20;

const METRICS: &str = include_str!("../../../assets/fonts/noto-sans.msdf.txt");
const PAGE: &[u8] = include_bytes!("../../../assets/fonts/noto-sans-0.msdf.png");

/// Where a villager sits in the tree chart, by family and place in its list.
pub fn tree_slot(family: u8, place: usize) -> (f64, f64) {
    let middle = TREE_LEFT + COLUMN * (f64::from(family) + 0.5);
    // Left of middle, so the last grandchild's name ends inside the column.
    let child_x = |child: usize| middle - 105.0 + (child as f64 - 1.0) * CHILD_DX;
    match place {
        0 => (middle, GENERATION_Y[0]),
        1..=3 => (child_x(place), GENERATION_Y[1]),
        _ => {
            let (parent, nth) = match place {
                4..=6 => (1, place - 4),
                7..=9 => (2, place - 7),
                _ => (3, place - 10),
            };
            (
                child_x(parent) + GRANDCHILD_DX,
                GRANDCHILD_Y + nth as f64 * GRANDCHILD_GAP,
            )
        }
    }
}

/// Where a place on the village map is drawn.
pub fn map_point((x, y): (f32, f32)) -> (f64, f64) {
    (MAP_CENTER.0 + f64::from(x), MAP_CENTER.1 + f64::from(y))
}

/// A curve as a fine polyline: 401 points from `t` = 0 to 1.
fn polyline(point: impl Fn(f64) -> (f64, f64)) -> Vec<(f64, f64)> {
    (0..=400).map(|i| point(f64::from(i) / 400.0)).collect()
}

/// A polyline's length.
fn polyline_length(fine: &[(f64, f64)]) -> f64 {
    fine.windows(2)
        .map(|p| {
            ((p[1].0 - p[0].0) * (p[1].0 - p[0].0) + (p[1].1 - p[0].1) * (p[1].1 - p[0].1)).sqrt()
        })
        .sum()
}

/// Points along a polyline, `spacing` apart, between `from` and `to` units along it.
fn walk(fine: &[(f64, f64)], (from, to): (f64, f64), spacing: f64) -> Vec<(f64, f64)> {
    let mut points = Vec::new();
    let mut walked = 0.0;
    let mut next = from;
    for pair in fine.windows(2) {
        let (dx, dy) = (pair[1].0 - pair[0].0, pair[1].1 - pair[0].1);
        let length = (dx * dx + dy * dy).sqrt();
        while next <= walked + length && next <= to {
            let t = if length > 0.0 {
                (next - walked) / length
            } else {
                0.0
            };
            points.push((pair[0].0 + dx * t, pair[0].1 + dy * t));
            next += spacing;
        }
        walked += length;
    }
    points
}

/// The point at `t` on a curve from `a` to `b` with handles `c1` and `c2`.
fn cubic(a: (f64, f64), c1: (f64, f64), c2: (f64, f64), b: (f64, f64), t: f64) -> (f64, f64) {
    let u = 1.0 - t;
    let (w0, w1, w2, w3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    (
        w0 * a.0 + w1 * c1.0 + w2 * c2.0 + w3 * b.0,
        w0 * a.1 + w1 * c1.1 + w2 * c2.1 + w3 * b.1,
    )
}

/// A villager's place on the web's ring, by their place in the village's list, and its angle from the
/// ring's middle: the first at the top, the rest clockwise in family order.
pub fn web_slot(index: usize) -> ((f64, f64), f64) {
    let angle = -std::f64::consts::FRAC_PI_2 + (index as f64 + 0.5) / 48.0 * std::f64::consts::TAU;
    (
        (
            WEB_CENTER.0 + engine_core::math::cos(angle) * WEB_RADIUS,
            WEB_CENTER.1 + engine_core::math::sin(angle) * WEB_RADIUS,
        ),
        angle,
    )
}

/// A friendship's chord: points a dot apart along a curve between two villagers' places on the ring,
/// bowed toward its middle, from one node's edge to the other's.
pub fn chord_points(a: usize, b: usize) -> Vec<(f64, f64)> {
    let ((pa, _), (pb, _)) = (web_slot(a), web_slot(b));
    let middle = ((pa.0 + pb.0) / 2.0, (pa.1 + pb.1) / 2.0);
    // The farther apart around the ring, the more a chord bows toward the middle; neighbours' chords
    // stay nearly straight, so they can't fold into a hairpin.
    let apart = a.abs_diff(b).min(48 - a.abs_diff(b)) as f64 / 24.0;
    // But every chord bows in at least CHORD_DEPTH at its middle, so it clears the dots between its ends
    // on the ring.
    let reach = ((middle.0 - WEB_CENTER.0) * (middle.0 - WEB_CENTER.0)
        + (middle.1 - WEB_CENTER.1) * (middle.1 - WEB_CENTER.1))
        .sqrt()
        .max(1.0);
    let keep = (1.0 - 0.65 * apart).min(1.0 - 2.0 * CHORD_DEPTH / reach);
    let control = (
        WEB_CENTER.0 + (middle.0 - WEB_CENTER.0) * keep,
        WEB_CENTER.1 + (middle.1 - WEB_CENTER.1) * keep,
    );
    let c1 = (
        pa.0 + (control.0 - pa.0) * 2.0 / 3.0,
        pa.1 + (control.1 - pa.1) * 2.0 / 3.0,
    );
    let c2 = (
        pb.0 + (control.0 - pb.0) * 2.0 / 3.0,
        pb.1 + (control.1 - pb.1) * 2.0 / 3.0,
    );
    let fine = polyline(|t| cubic(pa, c1, c2, pb, t));
    let length = polyline_length(&fine);
    walk(
        &fine,
        (WEB_NODE / 2.0, length - WEB_NODE / 2.0),
        ARC_SPACING,
    )
}

/// How wide the font lays a line out at a size: each glyph's advance and the kerning between them.
pub fn text_width(text: &str, size: f32) -> f64 {
    static FONT_METRICS: std::sync::OnceLock<Font> = std::sync::OnceLock::new();
    let font = FONT_METRICS.get_or_init(|| Font::parse(METRICS).expect("the baked font parses"));
    let chars: Vec<char> = text.chars().collect();
    let em: f32 = chars
        .iter()
        .enumerate()
        .map(|(i, c)| {
            font.glyph(*c).advance + chars.get(i + 1).map_or(0.0, |n| font.kerning(*c, *n))
        })
        .sum();
    f64::from(em * size)
}

/// Where a name on the ring starts and how it turns: outward along its radius, reading left to right on
/// either side of the ring, its middle on the radius.
pub fn web_name(index: usize, name: &str) -> Transform {
    let ((x, y), angle) = web_slot(index);
    let (c, s) = (engine_core::math::cos(angle), engine_core::math::sin(angle));
    // Measured, so a name with wide letters still ends where it should beside its dot.
    let width = text_width(name, NAME_SIZE);
    // On the left the text turns over, so it starts at its far end and reads back toward the dot.
    let (reach, rotation) = if c >= 0.0 {
        (WEB_NODE / 2.0 + 6.0, angle)
    } else {
        (WEB_NODE / 2.0 + 6.0 + width, angle + std::f64::consts::PI)
    };
    let (down_x, down_y) = (
        -engine_core::math::sin(rotation),
        engine_core::math::cos(rotation),
    );
    Transform {
        translation: (x + c * reach - down_x * 9.0, y + s * reach - down_y * 9.0),
        rotation,
        ..Transform::IDENTITY
    }
}

/// A villager's name plate in the tree chart: left, top, width and height.
pub fn name_plate(villager: &Villager) -> (f64, f64, f64, f64) {
    let (x, y) = tree_slot(villager.family, villager.place);
    let (width, height) = plate(villager.name.len());
    (x + PLATE_DX, y - 10.0, width, height)
}

/// A debt drawn: its dashes, each a (middle, length, angle), and its arrowhead's tip and angle.
#[derive(Clone, Debug, PartialEq)]
pub struct DebtPath {
    pub dashes: Vec<((f64, f64), f64, f64)>,
    pub head: ((f64, f64), f64),
}

/// How far a debt keeps from another villager's dot's middle, and from any name's plate.
pub const DEBT_CLEARANCE: f64 = 18.0;
const PLATE_CLEARANCE: f64 = 8.0;

/// Whether a point keeps clear of every villager but the debt's own two, and of every plate; near its
/// own two dots it may come close to them and their plates (`DECISIONS.md`, "ECS Family tree fixes,
/// second review").
pub fn debt_point_clear(point: (f64, f64), ends: (usize, usize), people: &[Villager]) -> bool {
    people.iter().enumerate().all(|(i, v)| {
        let (x, y) = tree_slot(v.family, v.place);
        let away = ((point.0 - x) * (point.0 - x) + (point.1 - y) * (point.1 - y)).sqrt();
        let own = i == ends.0 || i == ends.1;
        if own && away < NODE + 6.0 {
            return true;
        }
        let (left, top, width, height) = name_plate(v);
        let in_plate = point.0 > left - PLATE_CLEARANCE
            && point.0 < left + width + PLATE_CLEARANCE
            && point.1 > top - PLATE_CLEARANCE
            && point.1 < top + height + PLATE_CLEARANCE;
        (own || away >= DEBT_CLEARANCE) && !in_plate
    })
}

/// The lineage lines' rectangles, child by child, as (left, top, width, height): from a parent's node
/// down to a bar, along it, and down to the child; a grandchild hangs off a trunk beside its parent.
pub fn lineage_rects(
    child: usize,
    parent: usize,
    people: &[Villager],
) -> Vec<(f64, f64, f64, f64)> {
    let (px, py) = tree_slot(people[parent].family, people[parent].place);
    let (cx, cy) = tree_slot(people[child].family, people[child].place);
    if people[child].generation == 1 {
        vec![
            (px - 1.0, py + NODE / 2.0, 2.0, BAR_Y - py - NODE / 2.0),
            (px.min(cx) - 1.0, BAR_Y - 1.0, (cx - px).abs() + 2.0, 2.0),
            (cx - 1.0, BAR_Y, 2.0, cy - BAR_Y - NODE / 2.0),
        ]
    } else {
        let trunk = px + 4.0 - 1.0;
        vec![
            (trunk, py + NODE / 2.0, 2.0, cy - py - NODE / 2.0 + 1.0),
            (trunk, cy - 1.0, cx - trunk - NODE / 2.0, 2.0),
        ]
    }
}

/// How far a debt keeps from another debt, except near their lender, where they all meet.
pub const DEBT_APART: f64 = 14.0;
/// How far an arrowhead keeps from every villager but the debt's own two.
pub const HEAD_ALONE: f64 = 30.0;
/// How far an arrowhead keeps from every lineage line but its debtor's own.
pub const HEAD_OFF_LINES: f64 = 10.0;
const MEETING: f64 = 30.0;

/// The routing grid's cell size.
const CELL: f64 = 3.0;
/// What running beside a lineage line adds to a cell's cost, so a debt crosses one but doesn't follow it.
const BESIDE_LINE: f64 = 40.0;
/// The longest a straight run may lie beside a lineage line other than its debtor's own: a crossing.
const LINE_STREAK: usize = 8;

/// Every debt's path from debtor to lender (`DECISIONS.md`, "ECS Family tree fixes, second and third
/// reviews"), routed in turn as the cheapest path over a grid of the tree panel: a cell is blocked where
/// it comes too close to anyone else's dot or any name, or within [`DEBT_APART`] of a debt routed before
/// it away from their lender, and costs more beside a lineage line other than the debtor's or lender's
/// own. The path is smoothed where smoothing stays clear, then dashed from the debtor's dot to just short
/// of the lender's, with the arrowhead two-thirds along. Panics if a debt has no route.
pub fn debt_paths(debts: &[(usize, usize)], people: &[Villager]) -> Vec<DebtPath> {
    // Each lineage line, with the child and parent it joins.
    let mut lines: Vec<((usize, usize), Bounds)> = Vec::new();
    for (child, v) in people.iter().enumerate() {
        if let (_, Some(place)) = crate::sim::lineage_of(v.place) {
            let parent = child - v.place + place;
            for rect in lineage_rects(child, parent, people) {
                lines.push(((child, parent), rect));
            }
        }
    }
    let far = |p: (f64, f64), q: (f64, f64)| {
        ((p.0 - q.0) * (p.0 - q.0) + (p.1 - q.1) * (p.1 - q.1)).sqrt()
    };
    let (left, top) = (TREE_LEFT, TREE_TOP + 30.0);
    let columns = ((COLUMN * 4.0 - 8.0) / CELL) as usize;
    let rows = ((TREE_BOTTOM - top) / CELL) as usize;
    let center = |c: usize, r: usize| {
        (
            left + (c as f64 + 0.5) * CELL,
            top + (r as f64 + 0.5) * CELL,
        )
    };
    let cell_of = |p: (f64, f64)| {
        (
            (((p.0 - left) / CELL) as usize).min(columns - 1),
            (((p.1 - top) / CELL) as usize).min(rows - 1),
        )
    };
    let mut routed: Vec<(f64, f64)> = Vec::new();
    // The shortest debts are routed first, so the long ones go around them rather than fence them in.
    let span = |&(from, to): &(usize, usize)| {
        let (p, q) = (
            tree_slot(people[from].family, people[from].place),
            tree_slot(people[to].family, people[to].place),
        );
        ((p.0 - q.0) * (p.0 - q.0) + (p.1 - q.1) * (p.1 - q.1)).sqrt()
    };
    let mut order: Vec<usize> = (0..debts.len()).collect();
    order.sort_by(|x, y| span(&debts[*x]).total_cmp(&span(&debts[*y])).then(x.cmp(y)));
    let mut paths: Vec<Option<DebtPath>> = vec![None; debts.len()];
    for which in order {
        let (from, to) = debts[which];
        let a = tree_slot(people[from].family, people[from].place);
        let b = tree_slot(people[to].family, people[to].place);
        let debtor_parent = crate::sim::lineage_of(people[from].place)
            .1
            .map(|place| from - people[from].place + place);
        let open = |p: (f64, f64)| {
            debt_point_clear(p, (from, to), people)
                && (far(p, b) <= MEETING || routed.iter().all(|q| far(p, *q) >= DEBT_APART))
        };
        // Only the debtor's own lines meet it; the lender's are crossed, not followed.
        let beside = |p: (f64, f64)| {
            lines.iter().any(|((child, parent), (l, t, w, h))| {
                // The debtor's own lines, and its siblings', which share its parent's trunk.
                let own = *child == from || *parent == from || Some(*parent) == debtor_parent;
                !own && p.0 > l - 10.0 && p.0 < l + w + 10.0 && p.1 > t - 10.0 && p.1 < t + h + 10.0
            })
        };
        // Dijkstra with a distance heuristic (A*) over the open cells.
        let (start, goal) = (cell_of(a), cell_of(b));
        let index = |(c, r): (usize, usize)| r * columns + c;
        let mut best = vec![f64::INFINITY; columns * rows];
        let mut came = vec![usize::MAX; columns * rows];
        let mut frontier = std::collections::BinaryHeap::new();
        best[index(start)] = 0.0;
        frontier.push(std::cmp::Reverse((0u64, index(start))));
        let estimate = |i: usize| far(center(i % columns, i / columns), b);
        while let Some(std::cmp::Reverse((_, i))) = frontier.pop() {
            if i == index(goal) {
                break;
            }
            let (c, r) = (i % columns, i / columns);
            for (dc, dr) in [
                (-1i64, -1i64),
                (0, -1),
                (1, -1),
                (-1, 0),
                (1, 0),
                (-1, 1),
                (0, 1),
                (1, 1),
            ] {
                let (nc, nr) = (c as i64 + dc, r as i64 + dr);
                if nc < 0 || nr < 0 || nc >= columns as i64 || nr >= rows as i64 {
                    continue;
                }
                let n = index((nc as usize, nr as usize));
                let p = center(nc as usize, nr as usize);
                if n != index(goal) && !open(p) {
                    continue;
                }
                let step = if dc != 0 && dr != 0 {
                    CELL * std::f64::consts::SQRT_2
                } else {
                    CELL
                };
                let cost = best[i] + step + if beside(p) { BESIDE_LINE } else { 0.0 };
                if cost < best[n] {
                    best[n] = cost;
                    came[n] = i;
                    // Whole thousandths order the heap exactly.
                    let priority = ((cost + estimate(n)) * 1000.0) as u64;
                    frontier.push(std::cmp::Reverse((priority, n)));
                }
            }
        }
        assert!(
            came[index(goal)] != usize::MAX,
            "{}'s debt to {} has no clear route",
            people[from].name,
            people[to].name
        );
        let mut cells = vec![index(goal)];
        while *cells.last().expect("the goal") != index(start) {
            cells.push(came[*cells.last().expect("a cell")]);
        }
        cells.reverse();
        let mut points: Vec<(f64, f64)> = vec![a];
        points.extend(
            cells[1..cells.len() - 1]
                .iter()
                .map(|i| center(i % columns, i / columns)),
        );
        points.push(b);
        // Pull the grid's stair-steps straight: from each kept point, jump to the farthest later one the
        // straight run to stays open.
        let follows_line = |run: &[(f64, f64)]| {
            let mut streak = 0;
            for x in run {
                streak = if beside(*x) { streak + 1 } else { 0 };
                if streak > LINE_STREAK {
                    return true;
                }
            }
            false
        };
        let clear_run = |p: (f64, f64), q: (f64, f64)| {
            let run = [p, q];
            let length = polyline_length(&run);
            let points = walk(&run, (0.0, length), 1.0);
            points
                .iter()
                .all(|x| far(*x, a) < NODE + 6.0 || far(*x, b) < NODE + 6.0 || open(*x))
                && !follows_line(&points)
        };
        let mut pulled = vec![points[0]];
        let mut at_point = 0;
        while at_point < points.len() - 1 {
            let next = (at_point + 1..points.len())
                .rev()
                .find(|j| clear_run(points[at_point], points[*j]))
                .unwrap_or(at_point + 1);
            pulled.push(points[next]);
            at_point = next;
        }
        points = pulled;
        // Chaikin's corner cutting, kept only while every point it makes stays open.
        for _ in 0..4 {
            let mut smooth = vec![points[0]];
            for pair in points.windows(2) {
                let (p, q) = (pair[0], pair[1]);
                smooth.push((p.0 * 0.75 + q.0 * 0.25, p.1 * 0.75 + q.1 * 0.25));
                smooth.push((p.0 * 0.25 + q.0 * 0.75, p.1 * 0.25 + q.1 * 0.75));
            }
            smooth.push(*points.last().expect("an end"));
            let length = polyline_length(&smooth);
            let samples = walk(&smooth, (0.0, length), 1.0);
            if samples
                .iter()
                .all(|p| far(*p, a) < NODE + 6.0 || far(*p, b) < NODE + 6.0 || open(*p))
                && !follows_line(&samples)
            {
                points = smooth;
            } else {
                break;
            }
        }
        let length = polyline_length(&points);
        routed.extend(walk(&points, (0.0, length), 2.0));
        let (first, last) = (NODE / 2.0 + 1.0, length - NODE / 2.0 - 3.0);
        let at = |s: f64| walk(&points, (s, s), 1.0).first().copied().unwrap_or(a);
        let mut dashes = Vec::new();
        let mut s = first;
        while s + DASH <= last {
            let (p, q) = (at(s), at(s + DASH));
            dashes.push((
                ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0),
                far(p, q),
                engine_core::math::atan2(q.1 - p.1, q.0 - p.0),
            ));
            s += DASH + DASH_GAP;
        }
        // Two-thirds along, or the first place after it with no one else near, so it can't seem to
        // point at a bystander.
        let bystanders: Vec<(f64, f64)> = people
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != from && *i != to)
            .map(|(_, v)| tree_slot(v.family, v.place))
            .collect();
        let off_lines = |p: (f64, f64)| {
            lines.iter().all(|((child, parent), (l, t, w, h))| {
                // The debtor's own lines, and its siblings', which share its parent's trunk.
                let own = *child == from || *parent == from || Some(*parent) == debtor_parent;
                own || !(p.0 > l - HEAD_OFF_LINES
                    && p.0 < l + w + HEAD_OFF_LINES
                    && p.1 > t - HEAD_OFF_LINES
                    && p.1 < t + h + HEAD_OFF_LINES)
            })
        };
        let head = |s: f64| {
            let (p, q) = (at(s - 2.0), at(s + 2.0));
            (at(s), engine_core::math::atan2(q.1 - p.1, q.0 - p.0))
        };
        let alone = |s: f64| {
            head_points(head(s)).iter().all(|point| {
                bystanders.iter().all(|v| far(*point, *v) >= HEAD_ALONE)
                    && off_lines(*point)
                    && debt_point_clear(*point, (from, to), people)
            })
        };
        let two_thirds = first + (last - first) * 2.0 / 3.0;
        let after = (0..)
            .map(|k| two_thirds + f64::from(k) * 2.0)
            .take_while(|s| *s < last - 16.0);
        let before = (1..)
            .map(|k| two_thirds - f64::from(k) * 2.0)
            .take_while(|s| *s > first + (last - first) * 0.55);
        let head_at = after
            .chain(before)
            .find(|s| alone(*s))
            .unwrap_or(two_thirds);
        let (p, q) = (at(head_at - 2.0), at(head_at + 2.0));
        paths[which] = Some(DebtPath {
            dashes,
            head: (at(head_at), engine_core::math::atan2(q.1 - p.1, q.0 - p.0)),
        });
    }
    paths
        .into_iter()
        .map(|path| path.expect("every debt is routed"))
        .collect()
}

/// What the stills are of, by step: the caption over the log.
pub fn caption(step: u64) -> &'static str {
    let at = |stage: usize| STAGES[stage].1;
    if step < at(1) - 60 {
        "Four lineages (ChildOf), debts to Bram (Owes), and below, a web of friends (Friends)."
    } else if step <= DESPAWN_STEP {
        "Day: villagers walk to the square, and a reactive query rings each arrival and departure."
    } else if step <= REFUSE_STEP {
        "Alder is despawned: ChildOf takes the lineage, Friends cuts their friendships."
    } else if step <= REPAINT_STEP {
        "Despawning Bram is refused: Owes keeps a lender while anyone owes him."
    } else if step <= DUSK_STEP {
        "Coldridge's prefab gets a new crest: every member reads it through IsA."
    } else if step < bell_step(0) {
        "Night: everyone sleeps, and every query that doesn't name Asleep skips them."
    } else {
        "Dawn: delayed signals ring the bell, waking each family in turn."
    }
}

/// The key under the log.
pub fn key_text() -> String {
    "Tree: a column per lineage, the head on top, grey lines down to each\n\
     child. Dashed gold path: a debt, its arrowhead pointing toward the\n\
     lender; faint gold: gone with its debtor. Red ring around Bram: his\n\
     refused despawn. Web: every villager around a ring, by family crest;\n\
     a cyan chord joins friends, a red chord is a friendship the despawn cut.\n\
     Despawned: faint dot, name and home, lineage lines gone. Grey: asleep.\n\
     Map: homes are outlined boxes, the village square the dotted circle;\n\
     a plain dot is walking or home, white behind it: in the square. Rings,\n\
     fading as they age: green, just arrived; amber, just left; red, no dot:\n\
     despawned while in the square."
        .to_owned()
}

/// The counters under the map.
pub fn counters_text(village: &Village) -> String {
    let people = village.villagers();
    let tally = village.tally();
    let inside = people.iter().filter(|v| v.in_square).count();
    let asleep = people.iter().filter(|v| v.alive && v.asleep).count();
    let woken: Vec<&str> = tally.woken.iter().map(|f| SURNAMES[*f as usize]).collect();
    let alive = people.iter().filter(|v| v.alive).count();
    let (taken, freed) = village.homes();
    format!(
        "step {}, {}\n\
         villagers {alive} of 48, asleep {asleep}\n\
         friendships {}, cut {}\n\
         debts {}, gone with their debtors {}\n\
         square: {inside} in, {} arrived, {} gone (Removed<InSquare>)\n\
         walk system reached {} rows last step\n\
         Changed<Position>: {} moved this step\n\
         Added<InSquare>: {} arrived in the last 30 steps, {} in all\n\
         Home hooks: {taken} homes taken, {freed} freed\n\
         crests read through IsA from 4 family prefabs\n\
         Up<ChildOf> read {} surnames this step (sleepers skipped)\n\
         cascade visited {} villagers, parents first (sleepers skipped)\n\
         query 'Name, (Owes, $l), $l: InSquare': {}\n\
         bell: {} woken{}{}\n\
         world hash {:016x}",
        village.step_number(),
        village.time_of_day(),
        village.friendships().len(),
        village.cut_friendships().len(),
        village.debts().len(),
        village.cleared_debts().len(),
        tally.arrivals,
        tally.departures,
        tally.walked_last_step,
        tally.moved_last_step,
        tally.arrived_recently(),
        tally.added_arrivals,
        people.iter().filter(|v| v.surname.is_some()).count(),
        village.cascade_order().len(),
        village.debtors_query_count(),
        tally.wakes,
        if woken.is_empty() { "" } else { ": " },
        woken.join(", "),
        village.hash()
    )
}

/// What the timeline has done, under the caption.
pub fn log_text(village: &Village) -> String {
    let mut text = format!("{}\n", wrap(caption(village.step_number()), LOG_WRAP));
    for line in village.log() {
        text.push_str(&wrap(line, LOG_WRAP));
        text.push('\n');
    }
    let pending: Vec<String> = BELL_FAMILIES
        .iter()
        .enumerate()
        .filter(|(turn, _)| {
            village.step_number() >= DUSK_STEP && village.step_number() < bell_step(*turn)
        })
        .map(|(turn, f)| {
            format!(
                "{} as step {} begins",
                SURNAMES[*f as usize],
                bell_step(turn)
            )
        })
        .collect();
    if !pending.is_empty() {
        let line = format!("bell still to ring: {}", pending.join(", "));
        text.push_str(&wrap(&line, LOG_WRAP));
        text.push('\n');
    }
    text
}

/// Breaks a line at spaces to at most `width` characters, indenting what follows.
fn wrap(line: &str, width: usize) -> String {
    let mut out = String::new();
    let mut length = 0;
    for word in line.split(' ') {
        if length + word.len() + 1 > width && length > 0 {
            out.push_str("\n    ");
            length = 4;
        } else if length > 0 {
            out.push(' ');
            length += 1;
        }
        out.push_str(word);
        length += word.len();
    }
    out
}

fn sprite(texture: TextureId, size: (f64, f64), anchor: (f64, f64), tint: Color) -> Visual {
    let side = match texture {
        DOT => 16.0,
        RING => 32.0,
        _ => 4.0,
    };
    Visual::Sprite(Sprite {
        texture,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: side,
            height: side,
        },
        size,
        anchor,
        tint,
    })
}

/// A tint at an opacity. The renderer blends tints premultiplied, so the color is scaled by it.
fn color([r, g, b]: [f32; 3], a: f32) -> Color {
    Color {
        r: r * a,
        g: g * a,
        b: b * a,
        a,
    }
}

fn at(x: f64, y: f64) -> Transform {
    Transform {
        translation: (x, y),
        ..Transform::IDENTITY
    }
}

/// A hollow circle, about three texels thick, in straight-alpha sRGB.
fn ring_image() -> Result<Image, String> {
    let mut rgba = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32 {
        for x in 0..32 {
            let (dx, dy) = (f64::from(x) - 15.5, f64::from(y) - 15.5);
            let r = (dx * dx + dy * dy).sqrt();
            let a = (1.5 - (r - 14.0).abs()).clamp(0.0, 1.0);
            rgba.extend_from_slice(&[255, 255, 255, (a * 255.0) as u8]);
        }
    }
    Image::new((32, 32), rgba)
}

/// A disc that's solid to its edge, then soft, in straight-alpha sRGB.
fn dot_image() -> Result<Image, String> {
    let mut rgba = Vec::with_capacity(16 * 16 * 4);
    for y in 0..16 {
        for x in 0..16 {
            let (dx, dy) = (f64::from(x) - 7.5, f64::from(y) - 7.5);
            let r = (dx * dx + dy * dy).sqrt();
            let a = (8.0 - r).clamp(0.0, 1.0);
            rgba.extend_from_slice(&[255, 255, 255, (a * 255.0) as u8]);
        }
    }
    Image::new((16, 16), rgba)
}

/// Loads what the view draws with, and the names, which never change.
pub fn load(gpu: &Gpu, renderer: &mut Renderer) -> Result<(), String> {
    let mut atlas = AtlasBuilder::default();
    atlas.add(DOT, dot_image()?);
    atlas.add(SOLID, Image::new((4, 4), vec![255; 4 * 4 * 4])?);
    atlas.add(RING, ring_image()?);
    renderer.load_atlas(gpu, &atlas)?;
    renderer.set_overlay_margin(OVERLAY_MARGIN);
    let page = Image::decode_png(PAGE)?;
    renderer.add_font(gpu, FONT, Font::parse(METRICS)?, &[page])?;
    renderer.set_text(
        TITLE_TEXT,
        TextSpec::new(FONT, "Family tree: ECS Phase 2", 28.0),
    )?;
    renderer.set_text(
        WEB_TEXT,
        TextSpec::new(FONT, "friends (Friends): a ring of every villager", 18.0),
    )?;
    renderer.set_text(
        MAP_TEXT,
        TextSpec::new(FONT, "the village: homes and the square", 18.0),
    )?;
    let mut key = TextSpec::new(FONT, &key_text(), KEY_SIZE);
    key.line_height = 1.0;
    renderer.set_text(KEY_TEXT, key)?;
    for (family, names) in crate::sim::FIRST_NAMES.iter().enumerate() {
        for (place, name) in names.iter().enumerate() {
            let id = TextId(NAME_TEXT + (family * 12 + place) as u32);
            renderer.set_text(id, TextSpec::new(FONT, name, NAME_SIZE))?;
        }
    }
    renderer.set_text(REFUSAL_TEXT, TextSpec::new(FONT, &refusal_label(), 16.0))?;
    set_overlay(renderer, true)
}

/// The label beside Bram once his despawn is refused.
pub fn refusal_label() -> String {
    format!("despawn refused at step {REFUSE_STEP}")
}

/// Where the refusal's label and its plate sit, as left, top, width and height: the first of a few
/// spots around the lender, inside his column, that no debt's dashes, no name and no dot comes near.
pub fn refusal_label_rect(
    lender: (f64, f64),
    paths: &[DebtPath],
    people: &[Villager],
) -> (f64, f64, f64, f64) {
    let (width, height) = plate(refusal_label().len());
    let column_left = TREE_LEFT + COLUMN * ((lender.0 - TREE_LEFT) / COLUMN).floor();
    let spots = [
        (lender.0 - 128.0, lender.1 - 38.0),
        (column_left + 8.0, TREE_TOP + 34.0),
        (column_left + 8.0, lender.1 + 24.0),
        (lender.0 - width - 14.0, lender.1 - 10.0),
    ];
    let clear = |(left, top): (f64, f64)| {
        let inside = |p: (f64, f64), margin: f64| {
            p.0 > left - margin
                && p.0 < left + width + margin
                && p.1 > top - margin
                && p.1 < top + height + margin
        };
        let fits = left >= column_left
            && left + width <= column_left + COLUMN - 8.0
            && top >= TREE_TOP + 30.0;
        fits && paths.iter().all(|path| {
            path.dashes
                .iter()
                .all(|(middle, _, _)| !inside(*middle, 6.0))
                && head_points(path.head).iter().all(|p| !inside(*p, 6.0))
        }) && people.iter().all(|v| {
            let (x, y) = tree_slot(v.family, v.place);
            let (pl, pt, pw, ph) = name_plate(v);
            !inside((x, y), NODE)
                && !(pl < left + width && pl + pw > left && pt < top + height && pt + ph > top)
        })
    };
    let (left, top) = spots
        .iter()
        .copied()
        .find(|spot| clear(*spot))
        .unwrap_or(spots[0]);
    (left, top, width, height)
}

/// An arrowhead's tip and the far ends of its two strokes: every point that must keep clear.
pub fn head_points(((tip_x, tip_y), angle): ((f64, f64), f64)) -> [(f64, f64); 3] {
    let stroke = |side: f64| {
        let back = angle + std::f64::consts::PI + side;
        (
            tip_x + engine_core::math::cos(back) * 12.0,
            tip_y + engine_core::math::sin(back) * 12.0,
        )
    };
    [(tip_x, tip_y), stroke(-0.6), stroke(0.6)]
}

/// A plate's size for a name of this many characters.
fn plate(chars: usize) -> (f64, f64) {
    (chars as f64 * PLATE_PER_CHAR + 6.0, PLATE_HEIGHT)
}

/// Shows or hides the frame-timing overlay.
pub fn set_overlay(renderer: &mut Renderer, on: bool) -> Result<(), String> {
    renderer.set_overlay(on.then_some(Overlay {
        font: FONT,
        size: 18.0,
        corner: Corner::BottomRight,
    }))
}

/// One relation drawn between two villagers, as the nodes it's made of.
struct Link {
    ends: (usize, usize),
    nodes: Vec<NodeId>,
    /// Each node's size, to remake its sprite with another tint.
    sizes: Vec<(f64, f64)>,
}

/// The retained scene, in pools made on the first sync.
pub struct FamilyView {
    scene: Scene,
    made: bool,
    nodes: Vec<NodeId>,
    names: Vec<NodeId>,
    lineage: Vec<(usize, Vec<NodeId>)>,
    friends: Vec<Link>,
    /// The debts' routes, kept to place the refusal's label clear of them.
    debt_routes: Vec<DebtPath>,
    /// Each villager's dot and name on the web's ring.
    web: Vec<(NodeId, NodeId)>,
    debts: Vec<Link>,
    refused: NodeId,
    walkers: Vec<(NodeId, NodeId)>,
    /// Each villager's home, as its outline then its inside.
    homes: Vec<NodeId>,
    /// The refusal's plate and label.
    refusal_label: [NodeId; 2],
    /// A ring per villager, shown while they've just arrived or left.
    rings: Vec<NodeId>,
}

impl Default for FamilyView {
    fn default() -> FamilyView {
        FamilyView::new()
    }
}

impl FamilyView {
    pub fn new() -> FamilyView {
        let mut scene = Scene::new();
        let text = |scene: &mut Scene, text: TextId, (x, y): (f64, f64)| {
            scene.add(
                Pass::Screen,
                None,
                4,
                Visual::Text {
                    text,
                    tint: Color::WHITE,
                },
                at(x, y),
            )
        };
        text(&mut scene, TITLE_TEXT, (TREE_LEFT, 16.0));
        text(&mut scene, LOG_TEXT, LOG_AT);
        text(&mut scene, KEY_TEXT, KEY_AT);
        text(&mut scene, COUNTERS_TEXT, COUNTERS_AT);
        text(&mut scene, MAP_TEXT, (MAP.0 + 10.0, MAP.1 + 8.0));
        text(&mut scene, WEB_TEXT, (WEB.0 + 12.0, WEB.1 + 8.0));
        for family in 0..4u32 {
            let x = TREE_LEFT + COLUMN * f64::from(family) + 12.0;
            text(
                &mut scene,
                TextId(SURNAME_TEXT + family),
                (x, TREE_TOP + 8.0),
            );
        }
        // Panels: the tree chart's columns and the map, a shade lighter than the background.
        let panel = color(PANEL, 1.0);
        for family in 0..4 {
            let x = TREE_LEFT + COLUMN * f64::from(family);
            scene.add(
                Pass::Screen,
                None,
                0,
                sprite(
                    SOLID,
                    (COLUMN - 8.0, TREE_BOTTOM - TREE_TOP),
                    (0.0, 0.0),
                    panel,
                ),
                at(x, TREE_TOP),
            );
        }
        for (left, top, width, height) in [MAP, WEB] {
            scene.add(
                Pass::Screen,
                None,
                0,
                sprite(SOLID, (width, height), (0.0, 0.0), panel),
                at(left, top),
            );
        }
        // The square: a dotted circle.
        for mark in 0..64 {
            let angle = mark as f64 / 64.0 * std::f64::consts::TAU;
            let r = f64::from(SQUARE_RADIUS);
            scene.add(
                Pass::Screen,
                None,
                1,
                sprite(SOLID, (4.0, 4.0), (0.5, 0.5), color([0.75, 0.75, 0.8], 1.0)),
                at(
                    MAP_CENTER.0 + engine_core::math::cos(angle) * r,
                    MAP_CENTER.1 + engine_core::math::sin(angle) * r,
                ),
            );
        }
        let refused = scene.add(
            Pass::Screen,
            None,
            5,
            sprite(
                RING,
                (REFUSED_RING, REFUSED_RING),
                (0.5, 0.5),
                color(REFUSED, 1.0),
            ),
            Transform::IDENTITY,
        );
        scene.set_visible(refused, false);
        let label_plate = scene.add(
            Pass::Screen,
            None,
            4,
            sprite(SOLID, plate(refusal_label().len()), (0.0, 0.0), panel),
            Transform::IDENTITY,
        );
        let label = scene.add(
            Pass::Screen,
            None,
            5,
            Visual::Text {
                text: REFUSAL_TEXT,
                tint: color(REFUSED, 1.0),
            },
            Transform::IDENTITY,
        );
        let refusal_label = [label_plate, label];
        for handle in refusal_label {
            scene.set_visible(handle, false);
        }
        let rings = (0..48)
            .map(|_| {
                let handle = scene.add(
                    Pass::Screen,
                    None,
                    2,
                    sprite(
                        RING,
                        (WALKER + 14.0, WALKER + 14.0),
                        (0.5, 0.5),
                        Color::WHITE,
                    ),
                    Transform::IDENTITY,
                );
                scene.set_visible(handle, false);
                handle
            })
            .collect();
        FamilyView {
            scene,
            made: false,
            nodes: Vec::new(),
            names: Vec::new(),
            lineage: Vec::new(),
            friends: Vec::new(),
            debt_routes: Vec::new(),
            web: Vec::new(),
            debts: Vec::new(),
            refused,
            walkers: Vec::new(),
            homes: Vec::new(),
            refusal_label,
            rings,
        }
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Makes the pools from the village as it starts: every villager, and every pair it began with.
    fn make(&mut self, village: &Village) {
        let people = village.villagers();
        let scene = &mut self.scene;
        let slot = |v: &Villager| tree_slot(v.family, v.place);
        let homes = &mut self.homes;
        for (i, v) in people.iter().enumerate() {
            let (x, y) = slot(v);
            let tint = color(v.crest, 1.0);
            self.nodes.push(scene.add(
                Pass::Screen,
                None,
                3,
                sprite(DOT, (NODE, NODE), (0.5, 0.5), tint),
                at(x, y),
            ));
            let text = TextId(NAME_TEXT + i as u32);
            // A plate under the name, over the lines, so a line passes under it, not through it.
            scene.add(
                Pass::Screen,
                None,
                4,
                sprite(SOLID, plate(v.name.len()), (0.0, 0.0), color(PANEL, 1.0)),
                at(x + PLATE_DX, y - 10.0),
            );
            self.names.push(scene.add(
                Pass::Screen,
                None,
                5,
                Visual::Text {
                    text,
                    tint: Color::WHITE,
                },
                at(x + NAME_DX, y - 10.0),
            ));
            // A home: a dark square in a thin outline of its lineage's color, under its walker's dot.
            let (hx, hy) = map_point(v.home);
            let outline = color(v.crest, 0.6);
            let inside = color([0.06, 0.065, 0.08], 1.0);
            for (size, tint) in [(HOME, outline), (HOME - 4.0, inside)] {
                homes.push(scene.add(
                    Pass::Screen,
                    None,
                    1,
                    sprite(SOLID, (size, size), (0.5, 0.5), tint),
                    at(hx, hy),
                ));
            }
            let ring = scene.add(
                Pass::Screen,
                None,
                2,
                sprite(DOT, (WALKER + 5.0, WALKER + 5.0), (0.5, 0.5), Color::WHITE),
                Transform::IDENTITY,
            );
            let walker = scene.add(
                Pass::Screen,
                None,
                3,
                sprite(DOT, (WALKER, WALKER), (0.5, 0.5), tint),
                Transform::IDENTITY,
            );
            self.walkers.push((ring, walker));
        }
        // Lineage lines: from a parent's node down to a bar, along it, and down to the child; a
        // grandchild hangs off a trunk beside its parent.
        let line = color(LINEAGE_LINE, 1.0);
        let parents: std::collections::HashMap<usize, usize> =
            village.lineage().into_iter().collect();
        let parents_first = village
            .cascade_order()
            .iter()
            .filter_map(|child| Some((*child, *parents.get(child)?)));
        for (child, parent) in parents_first {
            let handles = lineage_rects(child, parent, &people)
                .into_iter()
                .map(|(x, y, width, height)| {
                    scene.add(
                        Pass::Screen,
                        None,
                        2,
                        sprite(SOLID, (width, height), (0.0, 0.0), line),
                        at(x, y),
                    )
                })
                .collect();
            self.lineage.push((child, handles));
        }
        // The web: each villager on the ring, their name outward, and a chord per friendship.
        for (i, v) in people.iter().enumerate() {
            let ((x, y), _) = web_slot(i);
            let tint = color(v.crest, 1.0);
            let dot = scene.add(
                Pass::Screen,
                None,
                3,
                sprite(DOT, (WEB_NODE, WEB_NODE), (0.5, 0.5), tint),
                at(x, y),
            );
            let name = scene.add(
                Pass::Screen,
                None,
                5,
                Visual::Text {
                    text: TextId(NAME_TEXT + i as u32),
                    tint: Color::WHITE,
                },
                web_name(i, v.name),
            );
            self.web.push((dot, name));
        }
        for (a, b) in village.friendships() {
            let points = chord_points(a, b);
            let count = points.len();
            let nodes = points
                .into_iter()
                .map(|(x, y)| {
                    scene.add(
                        Pass::Screen,
                        None,
                        1,
                        sprite(DOT, (ARC_DOT, ARC_DOT), (0.5, 0.5), color(FRIEND, 0.8)),
                        at(x, y),
                    )
                })
                .collect();
            let sizes = vec![(ARC_DOT, ARC_DOT); count];
            self.friends.push(Link {
                ends: (a, b),
                nodes,
                sizes,
            });
        }
        let debts = village.debts();
        self.debt_routes = debt_paths(&debts, &people);
        for (&(from, to), path) in debts.iter().zip(self.debt_routes.clone()) {
            let mut sizes = Vec::new();
            let mut nodes: Vec<NodeId> = path
                .dashes
                .iter()
                .map(|&((x, y), length, angle)| {
                    sizes.push((length, 3.0));
                    scene.add(
                        Pass::Screen,
                        None,
                        2,
                        sprite(SOLID, (length, 3.0), (0.5, 0.5), color(DEBT, 1.0)),
                        Transform {
                            translation: (x, y),
                            rotation: angle,
                            ..Transform::IDENTITY
                        },
                    )
                })
                .collect();
            // The arrowhead: two strokes back from its tip, pointing along the curve toward the lender.
            let (tip, angle) = path.head;
            for side in [-0.6, 0.6] {
                let back = angle + std::f64::consts::PI + side;
                let middle = (
                    tip.0 + engine_core::math::cos(back) * 6.0,
                    tip.1 + engine_core::math::sin(back) * 6.0,
                );
                sizes.push((12.0, 3.0));
                nodes.push(scene.add(
                    Pass::Screen,
                    None,
                    2,
                    sprite(SOLID, (12.0, 3.0), (0.5, 0.5), color(DEBT, 1.0)),
                    Transform {
                        translation: middle,
                        rotation: back,
                        ..Transform::IDENTITY
                    },
                ));
            }
            self.debts.push(Link {
                ends: (from, to),
                nodes,
                sizes,
            });
        }
        self.made = true;
    }

    /// Makes the scene match the village.
    pub fn sync(&mut self, village: &Village) {
        if !self.made {
            self.make(village);
        }
        let people = village.villagers();
        for (i, v) in people.iter().enumerate() {
            let base = v.crest;
            let (node, name, walker) = match (v.alive, v.asleep) {
                (false, _) => (color(base, 0.18), color([0.6, 0.6, 0.65], 0.35), None),
                (true, true) => (
                    color(ASLEEP, 1.0),
                    color([0.55, 0.55, 0.6], 1.0),
                    Some(color(ASLEEP, 1.0)),
                ),
                (true, false) => (color(base, 1.0), Color::WHITE, Some(color(base, 1.0))),
            };
            let (x, y) = tree_slot(v.family, v.place);
            self.scene
                .set_visual(self.nodes[i], sprite(DOT, (NODE, NODE), (0.5, 0.5), node));
            self.scene.set_visual(
                self.names[i],
                Visual::Text {
                    text: TextId(NAME_TEXT + i as u32),
                    tint: name,
                },
            );
            self.scene
                .teleport(self.names[i], at(x + NAME_DX, y - 10.0));
            let (web_dot, web_name) = self.web[i];
            self.scene
                .set_visual(web_dot, sprite(DOT, (WEB_NODE, WEB_NODE), (0.5, 0.5), node));
            self.scene.set_visual(
                web_name,
                Visual::Text {
                    text: TextId(NAME_TEXT + i as u32),
                    tint: name,
                },
            );
            let (ring, dot) = self.walkers[i];
            self.scene.set_visible(dot, walker.is_some());
            self.scene.set_visible(ring, v.alive && v.in_square);
            if let Some(tint) = walker {
                let (mx, my) = map_point(v.at);
                self.scene
                    .set_visual(dot, sprite(DOT, (WALKER, WALKER), (0.5, 0.5), tint));
                self.scene.teleport(dot, at(mx, my));
                self.scene.teleport(ring, at(mx, my));
            }
        }
        for (child, handles) in &self.lineage {
            for handle in handles {
                self.scene.set_visible(*handle, people[*child].alive);
            }
        }
        let live = village.friendships();
        let cut = village.cut_friendships();
        for link in &self.friends {
            let tint = if live.contains(&link.ends) {
                Some(color(FRIEND, 0.8))
            } else if cut.contains(&link.ends) {
                Some(color(CUT, 0.85))
            } else {
                None
            };
            for node in &link.nodes {
                self.scene.set_visible(*node, tint.is_some());
                if let Some(tint) = tint {
                    self.scene
                        .set_visual(*node, sprite(DOT, (ARC_DOT, ARC_DOT), (0.5, 0.5), tint));
                }
            }
        }
        let debts = village.debts();
        for link in &self.debts {
            let alpha = if debts.contains(&link.ends) {
                1.0
            } else {
                0.22
            };
            for (node, size) in link.nodes.iter().zip(&link.sizes) {
                self.scene
                    .set_visual(*node, sprite(SOLID, *size, (0.5, 0.5), color(DEBT, alpha)));
            }
        }
        let refused = village.step_number() > REFUSE_STEP && village.refusal().is_some();
        self.scene.set_visible(self.refused, refused);
        let lender = &people[village.lender()];
        let (lx, ly) = tree_slot(lender.family, lender.place);
        self.scene.teleport(self.refused, at(lx, ly));
        // Over and left of Bram, inside his column.
        for handle in self.refusal_label {
            self.scene.set_visible(handle, refused);
        }
        self.scene.teleport(self.refusal_label[0], {
            let (left, top, _, _) = refusal_label_rect((lx, ly), &self.debt_routes, &people);
            at(left, top)
        });
        self.scene.teleport(self.refusal_label[1], {
            let (left, top, _, _) = refusal_label_rect((lx, ly), &self.debt_routes, &people);
            at(left + 3.0, top)
        });
        // A despawned villager's home fades with them.
        for (i, v) in people.iter().enumerate() {
            let fade = if v.alive { 1.0 } else { 0.25 };
            let outline = color(v.crest, 0.6 * fade);
            self.scene.set_visual(
                self.homes[2 * i],
                sprite(SOLID, (HOME, HOME), (0.5, 0.5), outline),
            );
        }
        self.sync_rings(village, &people);
    }

    /// A ring around each villager who just arrived or left, fading over its half second; a despawned
    /// villager's stays where they were.
    fn sync_rings(&mut self, village: &Village, people: &[Villager]) {
        let mut showing: Vec<Option<RingShown>> = vec![None; self.rings.len()];
        for (i, made_at, arrival, age) in village.rings() {
            // The newest ring of each villager wins.
            if showing[i].is_none_or(|(_, _, older)| age < older) {
                showing[i] = Some((made_at, arrival, age));
            }
        }
        for (i, handle) in self.rings.iter().enumerate() {
            let Some((made_at, arrival, age)) = showing[i] else {
                self.scene.set_visible(*handle, false);
                continue;
            };
            // A despawn ring that a live dot would touch isn't drawn; the counters still count it.
            let crowded = !people[i].alive
                && people.iter().any(|v| {
                    let (dx, dy) = (v.at.0 - made_at.0, v.at.1 - made_at.1);
                    v.alive && dx * dx + dy * dy < DESPAWN_REACH * DESPAWN_REACH
                });
            if crowded {
                self.scene.set_visible(*handle, false);
                continue;
            }
            // Full strength for most of its life, fading over the last fifth.
            let life = age as f32 / RING_STEPS as f32;
            let fade = ((1.0 - life) / 0.2).min(1.0);
            // A villager despawned in the square leaves a red ring where they were, with no dot.
            let kind = match (arrival, people[i].alive) {
                (true, _) => ARRIVAL,
                (false, true) => DEPARTURE,
                (false, false) => CUT,
            };
            let tint = color(kind, fade.max(0.0));
            let place = if people[i].alive {
                people[i].at
            } else {
                made_at
            };
            let (x, y) = map_point(place);
            let size = if people[i].alive {
                WALKER + 14.0
            } else {
                WALKER + 16.0
            };
            self.scene.set_visible(*handle, true);
            self.scene
                .set_visual(*handle, sprite(RING, (size, size), (0.5, 0.5), tint));
            self.scene.teleport(*handle, at(x, y));
        }
    }

    /// Writes the text that changes. It needs the renderer, so it happens where the host offers one.
    pub fn set_text(&self, renderer: &mut Renderer, village: &Village) -> Result<(), String> {
        let mut log = TextSpec::new(FONT, &log_text(village), LOG_SIZE);
        log.line_height = 1.0;
        renderer.set_text(LOG_TEXT, log)?;
        let mut counters = TextSpec::new(FONT, &counters_text(village), 20.0);
        counters.line_height = 1.1;
        renderer.set_text(COUNTERS_TEXT, counters)?;
        // Each column's title is its lineage's surname as `Up<ChildOf, &Surname>` read it.
        for family in 0..crate::sim::FAMILIES {
            renderer.set_text(
                TextId(SURNAME_TEXT + u32::from(family)),
                TextSpec::new(FONT, village.surname_of(family).unwrap_or("?"), 20.0),
            )?;
        }
        Ok(())
    }
}

/// Which color a lineage starts in, its prefab's crest, for tests.
pub fn family_color(family: u8) -> [f32; 3] {
    crate::sim::CRESTS[family as usize]
}
