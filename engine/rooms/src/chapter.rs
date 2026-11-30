//! Chapters (track E step 4; `DECISIONS.md`, 2026-11-19, "Track E step 4, chapters"): rooms joined
//! edge to edge and loaded whole under one continuous camera.
//!
//! A chapter file is `[chapter]` with `name`, `first` (a room's name) and `rooms` (their files).
//! The first room sits at (0, 0); each other room's offset comes from walking matching exits from
//! it. One `Solids` holds every room (solid tiles as boxes, slope tiles as ground-line segments);
//! the camera spans the union of the rooms' bounds, with every room's regions.

use std::collections::BTreeMap;

use engine_agent::doc::{self, Item};
use engine_core::vec::IVec2;
use engine_physics::{Aabb, GroundLine, SolidBox, Solids};

use crate::{Edge, Region, Room};

/// A chapter: each room and where it sits.
#[derive(Clone, Debug, PartialEq)]
pub struct Chapter {
    pub name: String,
    pub rooms: Vec<(Room, (f64, f64))>,
}

impl Chapter {
    /// Reads a chapter file, its rooms' files through `read_file`, and places the rooms.
    pub fn read(
        source: &str,
        read_file: impl Fn(&str) -> Result<String, String>,
    ) -> Result<Chapter, String> {
        let root = doc::parse(source).map_err(|e| e.to_string())?;
        let head = match root.get("chapter").map(|e| &e.item) {
            Some(Item::Table(t)) => t,
            _ => return Err("a chapter needs a [chapter] table".into()),
        };
        let text = |key: &str| -> Result<String, String> {
            match head.get(key).map(|e| &e.item) {
                Some(Item::Str(s)) => Ok(s.clone()),
                _ => Err(format!("[chapter] needs `{key}`, a string")),
            }
        };
        let (name, first) = (text("name")?, text("first")?);
        let files: Vec<String> = match head.get("rooms").map(|e| &e.item) {
            Some(Item::Array(a)) => a
                .items
                .iter()
                .map(|e| match &e.item {
                    Item::Str(s) => Ok(s.clone()),
                    _ => Err(format!("line {}: rooms must be file names", e.line)),
                })
                .collect::<Result<_, _>>()?,
            _ => return Err("[chapter] needs `rooms`, a list of files".into()),
        };
        let mut rooms = Vec::new();
        for f in &files {
            let text = read_file(f)?;
            rooms.push(Room::read(&text).map_err(|e| format!("{f}: {e}"))?);
        }
        let index: BTreeMap<&str, usize> = rooms
            .iter()
            .enumerate()
            .map(|(i, r)| (r.name.as_str(), i))
            .collect();
        let start = *index
            .get(first.as_str())
            .ok_or_else(|| format!("the first room `{first}` isn't among the rooms"))?;
        let mut at: Vec<Option<(f64, f64)>> = vec![None; rooms.len()];
        at[start] = Some((0.0, 0.0));
        let mut queue = vec![start];
        while let Some(i) = queue.pop() {
            let here = at[i].expect("queued rooms are placed");
            let room = &rooms[i];
            for exit in &room.exits {
                let Some(&j) = index.get(exit.to.as_str()) else {
                    continue;
                };
                let other = &rooms[j];
                let there = match exit.edge {
                    Edge::Right => (here.0 + room.size.0, here.1),
                    Edge::Left => (here.0 - other.size.0, here.1),
                    Edge::Bottom => (here.0, here.1 + room.size.1),
                    Edge::Top => (here.0, here.1 - other.size.1),
                };
                match at[j] {
                    None => {
                        at[j] = Some(there);
                        queue.push(j);
                    }
                    Some(p) if p == there => {}
                    Some(p) => {
                        return Err(format!(
                            "`{}` is placed at {p:?} by one exit and at {there:?} by the exit of `{}` on line {}",
                            other.name, room.name, exit.line
                        ));
                    }
                }
            }
        }
        if let Some(i) = at.iter().position(Option::is_none) {
            return Err(format!(
                "no exit from `{first}` reaches `{}`",
                rooms[i].name
            ));
        }
        Ok(Chapter {
            name,
            rooms: rooms
                .into_iter()
                .zip(at.into_iter().map(|p| p.expect("all placed")))
                .collect(),
        })
    }
}

/// A slope tile's top edge as two points, left to right, in a tile at (x, y) of `w` by `h`.
fn slope_edge(c: char, x: i32, y: i32, w: i32, h: i32) -> Option<[(i32, i32); 2]> {
    let (x1, y1, mid) = (x + w, y + h, y + h / 2);
    Some(match c {
        'r' => [(x, y1), (x1, y)],
        'f' => [(x, y), (x1, y1)],
        'a' => [(x, y1), (x1, mid)],
        'b' => [(x, mid), (x1, y)],
        'c' => [(x, y), (x1, mid)],
        'd' => [(x, mid), (x1, y1)],
        _ => return None,
    })
}

/// One `Solids` for the whole chapter: every room's boxes and ground lines, its solid tiles as
/// boxes (each row's runs merged), one-way boxes and `=` tiles staying one-way (track B2b), and its slope tiles as two-point ground lines, offset into place.
pub fn chapter_solids(chapter: &Chapter) -> Solids {
    let mut boxes = Vec::new();
    // Which boxes are one-way (track B2b), by slot.
    let mut one_way = Vec::new();
    let mut lines = Vec::new();
    let solid = |x: i32, y: i32, w: i32, h: i32, layer: u32| SolidBox {
        aabb: Aabb::new(IVec2::new(x, y), IVec2::new(w, h)),
        layer,
        height: None,
    };
    for (room, (ox, oy)) in &chapter.rooms {
        let (dx, dy) = (*ox as i32, *oy as i32);
        for s in &room.solids {
            let (x, y, w, h) = s.rect;
            boxes.push(solid(x + dx, y + dy, w, h, s.layer));
            one_way.push(s.one_way);
        }
        for g in &room.grounds {
            let points = g
                .points
                .iter()
                .map(|&(x, y)| IVec2::new(x + dx, y + dy))
                .collect();
            lines.push(GroundLine::new(points, g.layer));
        }
        if let Some(t) = &room.tiles {
            let (tw, th) = t.tile;
            for (row, text) in t.rows.iter().enumerate() {
                let y = t.origin.1 + dy + row as i32 * th;
                let chars: Vec<char> = text.chars().collect();
                let mut col = 0;
                while col < chars.len() {
                    let x = t.origin.0 + dx + col as i32 * tw;
                    let c = chars[col];
                    if c == '#' || c == '=' {
                        let run = chars[col..].iter().take_while(|&&k| k == c).count();
                        boxes.push(solid(x, y, tw * run as i32, th, 1));
                        one_way.push(c == '=');
                        col += run;
                        continue;
                    }
                    if let Some([a, b]) = slope_edge(chars[col], x, y, tw, th) {
                        lines.push(GroundLine::new(
                            vec![IVec2::new(a.0, a.1), IVec2::new(b.0, b.1)],
                            1,
                        ));
                    }
                    col += 1;
                }
            }
        }
    }
    let mut solids = Solids::new(boxes, None, 64).with_lines(lines);
    for (i, &on) in one_way.iter().enumerate() {
        if on && let Some(h) = solids.handle(engine_physics::SolidId(i as u32)) {
            solids.set_one_way(h, true);
        }
    }
    solids
}

/// The chapter's camera: the union of its rooms' bounds (a room's size where it gives none), and
/// every room's regions, offset into place.
pub fn camera(chapter: &Chapter) -> ((f64, f64, f64, f64), Vec<Region>) {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let mut regions = Vec::new();
    for (room, (ox, oy)) in &chapter.rooms {
        let (bx, by, bw, bh) = room.camera.unwrap_or((0.0, 0.0, room.size.0, room.size.1));
        x0 = x0.min(bx + ox);
        y0 = y0.min(by + oy);
        x1 = x1.max(bx + ox + bw);
        y1 = y1.max(by + oy + bh);
        let shift = |(x, y, w, h): (f64, f64, f64, f64)| (x + ox, y + oy, w, h);
        regions.extend(room.regions.iter().map(|r| Region {
            area: shift(r.area),
            bounds: r.bounds.map(shift),
            anchor: r.anchor.map(|(x, y)| (x + ox, y + oy)),
            ..r.clone()
        }));
    }
    ((x0, y0, x1 - x0, y1 - y0), regions)
}
