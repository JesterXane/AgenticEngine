//! The room lint (track E step 2; `DECISIONS.md`, 2026-11-19, "Track E step 2, the room lint"):
//! findings, each naming its room, line and rule. Loading doesn't refuse a room; a game's test over
//! its rooms asserts there are none.

use engine_assets::{Registry, Texture};

use crate::{Edge, Room, WayEnd};

/// One problem in a room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub room: String,
    pub line: usize,
    pub rule: &'static str,
    pub message: String,
}

/// A solid area, `[x0, x1) × [y0, y1)`, with the line it came from.
fn solid_areas(room: &Room) -> Vec<((i64, i64, i64, i64), usize)> {
    let mut out: Vec<((i64, i64, i64, i64), usize)> = room
        .solids
        .iter()
        .map(|s| {
            let (x, y, w, h) = s.rect;
            let (x, y, w, h) = (x as i64, y as i64, w as i64, h as i64);
            ((x, y, x + w, y + h), s.line)
        })
        .collect();
    if let Some(t) = &room.tiles {
        let (ox, oy) = (t.origin.0 as i64, t.origin.1 as i64);
        let (tw, th) = (t.tile.0 as i64, t.tile.1 as i64);
        for (row, text) in t.rows.iter().enumerate() {
            for (col, c) in text.chars().enumerate() {
                if c == '#' {
                    let (x, y) = (ox + col as i64 * tw, oy + row as i64 * th);
                    out.push(((x, y, x + tw, y + th), t.line));
                }
            }
        }
    }
    out
}

/// One room's findings: solid boxes (and solid tiles) that overlap, entities outside the room,
/// cards whose picture isn't in `textures` (with its near names), and ways from or to an area the
/// room doesn't have or to an exit it doesn't have (track D step 2).
pub fn lint_room(room: &Room, textures: &Registry<Texture>) -> Vec<Finding> {
    let name = room.name.as_str().to_string();
    let mut out = Vec::new();
    let mut find = |line, rule, message: String| {
        out.push(Finding {
            room: name.clone(),
            line,
            rule,
            message,
        })
    };
    let areas = solid_areas(room);
    for (i, (a, la)) in areas.iter().enumerate() {
        for (b, lb) in &areas[i + 1..] {
            if a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3 {
                find(
                    *lb,
                    "overlapping solids",
                    format!("the solid on line {lb} overlaps the one on line {la}"),
                );
            }
        }
    }
    let (w, h) = room.size;
    for e in &room.entities {
        let (x, y) = e.at;
        if !(0.0..=w).contains(&x) || !(0.0..=h).contains(&y) {
            find(
                e.line,
                "entity outside the room",
                format!(
                    "`{}` at ({x}, {y}) is outside the room's {w} by {h}",
                    e.kind
                ),
            );
        }
    }
    for c in &room.cards {
        if let Err(missing) = textures.get(c.picture.as_str()) {
            find(c.line, "missing art", missing.to_string());
        }
    }
    // Track D step 2: every way between areas that are there, or to an exit the room has.
    let areas: Vec<&str> = room.areas.iter().map(|a| a.name.as_str()).collect();
    for w in &room.ways {
        let to_area = match &w.to {
            WayEnd::Area(a) => Some(a.as_str()),
            WayEnd::Exit(_) => None,
        };
        for name in std::iter::once(w.from.as_str()).chain(to_area) {
            if !areas.contains(&name) {
                find(
                    w.line,
                    "unknown area",
                    format!("no area `{name}` (the room has {areas:?})"),
                );
            }
        }
        if let WayEnd::Exit(to) = &w.to
            && !room.exits.iter().any(|x| x.to.as_str() == to)
        {
            find(
                w.line,
                "unknown exit",
                format!("the room has no exit to `{to}`"),
            );
        }
    }
    out
}

fn opposite(edge: Edge) -> Edge {
    match edge {
        Edge::Left => Edge::Right,
        Edge::Right => Edge::Left,
        Edge::Top => Edge::Bottom,
        Edge::Bottom => Edge::Top,
    }
}

/// Findings across rooms: each exit must lead to a room that is there, which has an exit back on
/// the opposite edge over the same span.
pub fn lint_rooms(rooms: &[Room]) -> Vec<Finding> {
    let mut out = Vec::new();
    for room in rooms {
        for exit in &room.exits {
            let back = rooms.iter().find(|r| r.name == exit.to).map(|r| {
                r.exits.iter().any(|x| {
                    x.to == room.name && x.edge == opposite(exit.edge) && x.span == exit.span
                })
            });
            let message = match back {
                None => format!("it leads to `{}`, which isn't among the rooms", exit.to),
                Some(false) => format!(
                    "`{}` has no exit back on its {:?} edge over {:?}",
                    exit.to,
                    opposite(exit.edge),
                    exit.span
                ),
                Some(true) => continue,
            };
            out.push(Finding {
                room: room.name.as_str().to_string(),
                line: exit.line,
                rule: "exit doesn't match",
                message,
            });
        }
    }
    out
}
