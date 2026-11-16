//! The map assistant's plans (the walkable village, map build 2; `DECISIONS.md`, 2026-11-15,
//! "maps from a brief": the assistant lays out candidate maps from a written brief, shown as
//! small pictures on a sheet; the owner keeps one and fixes details by painting).
//!
//! A map of 256 by 192 cells is too much to write a letter at a time. A **plan** is what the
//! assistant writes instead: a size, the grounds, a ground to fill with, and steps laid in
//! order, each over what came before:
//!
//! ```json
//! {
//!   "size": [256, 192], "tile": 32,
//!   "grounds": [ { "name": "grass", "letter": "g", "walk": true, "rank": 0 } ],
//!   "fill": "grass",
//!   "steps": [
//!     { "do": "rect", "ground": "water", "at": [10, 10], "size": [5, 4] },
//!     { "do": "line", "ground": "path", "width": 2, "points": [[5, 10], [25, 10], [25, 22]] },
//!     { "do": "blob", "ground": "woods", "at": [60, 20], "radius": [18, 9], "seed": 3 },
//!     { "do": "area", "name": "mill", "at": [4, 4], "size": [10, 8] },
//!     { "do": "thing", "kind": "house", "at": [5, 5], "size": [3, 2] }
//!   ]
//! }
//! ```
//!
//! - `rect` lays a rectangle of ground; what falls off the map is left out.
//! - `line` lays a band of ground `width` cells wide through its points (a path, a river).
//! - `blob` lays a ragged oval patch (a wood, a pond); the same `seed` lays the same patch.
//! - `area` marks a rectangle of cells as a named place, adding the place if it is new.
//! - `thing` puts a thing down, named by its kind as the editor names them unless it gives a
//!   `name` of its own; it is one cell and solid unless it says otherwise. A solid thing may
//!   have an inside, `"inside": { "door": ["south", 1] }` (map build 5), refused where a map's
//!   document would refuse it.
//!
//! [`lay_out`] turns a plan into a [`Map`]. [`picture`] draws a map small, a few pixels a
//! cell, and [`sheet`] sets several pictures side by side for the owner to choose from.

use engine_core::json::{self, Json};
use engine_core::math::{atan2, sin};
use engine_map::{Door, Map, MapError, Side, Thing};

use crate::Editor;

fn error(errors: &mut Vec<MapError>, path: impl Into<String>, message: impl Into<String>) {
    errors.push(MapError {
        path: path.into(),
        message: message.into(),
    });
}

fn member<'a>(members: &'a [(String, Json)], key: &str) -> Option<&'a Json> {
    members
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value)
}

/// Two whole numbers, each at least `least`.
fn pair(value: Option<&Json>, least: u64) -> Option<(u32, u32)> {
    let items = value?.as_array().filter(|items| items.len() == 2)?;
    let (a, b) = (items[0].as_u64()?, items[1].as_u64()?);
    (a >= least && b >= least && a <= 1_000_000 && b <= 1_000_000).then_some((a as u32, b as u32))
}

/// Lays a plan out as a map, or returns every problem in the plan.
pub fn lay_out(text: &str) -> Result<Map, Vec<MapError>> {
    let mut errors = Vec::new();
    let document = match json::parse(text) {
        Ok(document) => document,
        Err(problem) => {
            error(&mut errors, "", format!("isn't JSON: {problem}"));
            return Err(errors);
        }
    };
    let Some(members) = document.as_object() else {
        error(
            &mut errors,
            "",
            format!("has to be an object, and is {}", document.kind()),
        );
        return Err(errors);
    };
    for (key, _) in members {
        if !["size", "tile", "grounds", "fill", "steps", "entrance"].contains(&key.as_str()) {
            error(&mut errors, key.clone(), "isn't a key a plan has");
        }
    }
    let size = pair(member(members, "size"), 1);
    if size.is_none() {
        error(
            &mut errors,
            "size",
            "has to be two whole numbers of cells, each at least 1",
        );
    }
    let tile = member(members, "tile")
        .and_then(Json::as_u64)
        .filter(|&tile| (1..=4096).contains(&tile));
    if tile.is_none() {
        error(
            &mut errors,
            "tile",
            "has to be a whole number of art pixels from 1 to 4096",
        );
    }

    // The grounds are a map's grounds: a map of one cell reads them, and says what is wrong.
    let grounds = member(members, "grounds");
    let first_letter = grounds
        .and_then(Json::as_array)
        .and_then(|items| items.first())
        .and_then(|first| first.get("letter"))
        .and_then(Json::as_str)
        .unwrap_or("?")
        .to_owned();
    let tiny = format!(
        "{{ \"tile\": 1, \"grounds\": {}, \"ground\": [{}] }}",
        grounds.map_or("null".to_owned(), Json::to_text),
        json::quote(&first_letter)
    );
    let kinds = match Map::parse(&tiny) {
        Ok(read) => Some(read.grounds().to_vec()),
        Err(problems) => {
            let mut any = false;
            for problem in problems {
                if problem.path.starts_with("grounds") {
                    any = true;
                    errors.push(problem);
                }
            }
            if !any {
                error(&mut errors, "grounds", "can't be read as a map's grounds");
            }
            None
        }
    };
    let ground_named = |name: &str| -> Option<u8> {
        kinds
            .as_ref()?
            .iter()
            .position(|ground| ground.name == name)
            .map(|at| at as u8)
    };
    let fill = member(members, "fill")
        .and_then(Json::as_str)
        .and_then(ground_named);
    if fill.is_none() && kinds.is_some() {
        error(
            &mut errors,
            "fill",
            "has to be the name of one of the grounds",
        );
    }
    let steps = member(members, "steps").and_then(Json::as_array);
    if steps.is_none() {
        error(&mut errors, "steps", "has to be an array of steps");
    }
    let (Some((cols, rows)), Some(tile), Some(kinds), Some(fill), Some(steps)) =
        (size, tile, kinds.clone(), fill, steps)
    else {
        return Err(errors);
    };
    let map = match Map::new(cols, rows, tile as u32, kinds) {
        Ok(map) => map,
        Err(problem) => {
            error(&mut errors, "size", problem);
            return Err(errors);
        }
    };
    let mut editor = Editor::new(map);
    for y in 0..rows {
        for x in 0..cols {
            editor.paint(x, y, fill);
        }
    }

    for (at, step) in steps.iter().enumerate() {
        let path = format!("steps[{at}]");
        let Some(entry) = step.as_object() else {
            error(
                &mut errors,
                path,
                format!("has to be an object, and is {}", step.kind()),
            );
            continue;
        };
        let kind = member(entry, "do").and_then(Json::as_str).unwrap_or("");
        let known: &[&str] = match kind {
            "rect" => &["do", "ground", "at", "size"],
            "line" => &["do", "ground", "width", "points"],
            "blob" => &["do", "ground", "at", "radius", "seed"],
            "area" => &["do", "name", "at", "size"],
            "thing" => &["do", "kind", "name", "at", "size", "solid", "inside"],
            _ => {
                error(
                    &mut errors,
                    format!("{path}.do"),
                    "has to be one of rect, line, blob, area and thing",
                );
                continue;
            }
        };
        let before = errors.len();
        for (key, _) in entry {
            if !known.contains(&key.as_str()) {
                error(
                    &mut errors,
                    format!("{path}.{key}"),
                    format!("isn't a key a {kind} has"),
                );
            }
        }
        // The parts steps share, each read where a step has it.
        let mut ground = || {
            let found = member(entry, "ground")
                .and_then(Json::as_str)
                .and_then(ground_named);
            if found.is_none() {
                error(
                    &mut errors,
                    format!("{path}.ground"),
                    "has to be the name of one of the grounds",
                );
            }
            found
        };
        match kind {
            "rect" => {
                let ground = ground();
                let place = pair(member(entry, "at"), 0);
                let size = pair(member(entry, "size"), 1);
                if place.is_none() {
                    error(
                        &mut errors,
                        format!("{path}.at"),
                        "has to be a cell: two whole numbers",
                    );
                }
                if size.is_none() {
                    error(
                        &mut errors,
                        format!("{path}.size"),
                        "has to be two whole numbers of cells, each at least 1",
                    );
                }
                if let (Some(ground), Some((x, y)), Some((wide, tall))) = (ground, place, size) {
                    for cy in y..(y.saturating_add(tall)).min(rows) {
                        for cx in x..(x.saturating_add(wide)).min(cols) {
                            editor.paint(cx, cy, ground);
                        }
                    }
                }
            }
            "line" => {
                let ground = ground();
                let width = member(entry, "width")
                    .and_then(Json::as_u64)
                    .filter(|&width| (1..=64).contains(&width));
                if width.is_none() {
                    error(
                        &mut errors,
                        format!("{path}.width"),
                        "has to be a whole number of cells from 1 to 64",
                    );
                }
                let points: Option<Vec<(u32, u32)>> = member(entry, "points")
                    .and_then(Json::as_array)
                    .filter(|points| !points.is_empty())
                    .and_then(|points| points.iter().map(|point| pair(Some(point), 0)).collect());
                if points.is_none() {
                    error(
                        &mut errors,
                        format!("{path}.points"),
                        "has to be at least one cell, each two whole numbers",
                    );
                }
                if let (Some(ground), Some(width), Some(points)) = (ground, width, points) {
                    band(&mut editor, ground, width as u32, &points);
                }
            }
            "blob" => {
                let ground = ground();
                let place = pair(member(entry, "at"), 0);
                let radius = pair(member(entry, "radius"), 1);
                if place.is_none() {
                    error(
                        &mut errors,
                        format!("{path}.at"),
                        "has to be a cell: two whole numbers",
                    );
                }
                if radius.is_none() {
                    error(
                        &mut errors,
                        format!("{path}.radius"),
                        "has to be two whole numbers of cells, each at least 1",
                    );
                }
                let seed = match member(entry, "seed") {
                    None => Some(0),
                    Some(value) => {
                        let seed = value.as_u64();
                        if seed.is_none() {
                            error(
                                &mut errors,
                                format!("{path}.seed"),
                                "has to be a whole number",
                            );
                        }
                        seed
                    }
                };
                if let (Some(ground), Some(place), Some(radius), Some(seed)) =
                    (ground, place, radius, seed)
                {
                    patch(&mut editor, ground, place, radius, seed);
                }
            }
            "area" => {
                let name = member(entry, "name")
                    .and_then(Json::as_str)
                    .filter(|name| !name.is_empty());
                let place = pair(member(entry, "at"), 0);
                let size = pair(member(entry, "size"), 1);
                if name.is_none() {
                    error(
                        &mut errors,
                        format!("{path}.name"),
                        "has to be the place's name",
                    );
                }
                if place.is_none() {
                    error(
                        &mut errors,
                        format!("{path}.at"),
                        "has to be a cell: two whole numbers",
                    );
                }
                if size.is_none() {
                    error(
                        &mut errors,
                        format!("{path}.size"),
                        "has to be two whole numbers of cells, each at least 1",
                    );
                }
                if let (Some(name), Some((x, y)), Some((wide, tall))) = (name, place, size) {
                    let area = match editor.map().area_named(name) {
                        Some(area) => Ok(area),
                        None => editor.add_area(name),
                    };
                    match area {
                        Err(problem) => error(&mut errors, format!("{path}.name"), problem),
                        Ok(area) => {
                            for cy in y..(y.saturating_add(tall)).min(rows) {
                                for cx in x..(x.saturating_add(wide)).min(cols) {
                                    editor.mark(cx, cy, Some(area));
                                }
                            }
                        }
                    }
                }
            }
            _ => {
                let what = member(entry, "kind")
                    .and_then(Json::as_str)
                    .filter(|kind| !kind.is_empty());
                let place = pair(member(entry, "at"), 0);
                let size = match member(entry, "size") {
                    None => Some((1, 1)),
                    some => pair(some, 1),
                };
                let solid = match member(entry, "solid") {
                    None => Some(true),
                    Some(value) => value.as_bool(),
                };
                // A name of its own, where the game already has one for it.
                let own = match member(entry, "name") {
                    None => Some(None),
                    Some(value) => match value.as_str().filter(|name| !name.is_empty()) {
                        Some(name) if editor.map().thing_named(name).is_none() => Some(Some(name)),
                        Some(name) => {
                            error(
                                &mut errors,
                                format!("{path}.name"),
                                format!("is {name:?}, which an earlier thing is called"),
                            );
                            None
                        }
                        None => {
                            error(&mut errors, format!("{path}.name"), "has to be a name");
                            None
                        }
                    },
                };
                if what.is_none() {
                    error(
                        &mut errors,
                        format!("{path}.kind"),
                        "has to be what the thing is",
                    );
                }
                if place.is_none() {
                    error(
                        &mut errors,
                        format!("{path}.at"),
                        "has to be a cell: two whole numbers",
                    );
                }
                if size.is_none() {
                    error(
                        &mut errors,
                        format!("{path}.size"),
                        "has to be two whole numbers of cells, each at least 1",
                    );
                }
                if solid.is_none() {
                    error(
                        &mut errors,
                        format!("{path}.solid"),
                        "has to be true or false",
                    );
                }
                // A building's inside, refused where a map's document would refuse it.
                let inside = match member(entry, "inside") {
                    None => Some(None),
                    Some(value) => {
                        read_inside(&mut errors, &format!("{path}.inside"), value).map(Some)
                    }
                };
                // The map its inside is, if it is a map of its own (map build 5).
                let elsewhere = member(entry, "inside")
                    .and_then(|inside| inside.as_object())
                    .and_then(|inside| member(inside, "map"))
                    .and_then(|map| map.as_str());
                if let (Some(Some(door)), Some(solid), Some(size)) = (inside, solid, size) {
                    if !solid {
                        error(
                            &mut errors,
                            format!("{path}.inside"),
                            "is for a building, which is solid, and this thing isn't",
                        );
                    } else if let Some(problem) = door.off_side(size) {
                        error(&mut errors, format!("{path}.inside.door"), problem);
                    }
                }
                if let (Some(what), Some(place), Some(size), Some(solid), Some(own), Some(inside)) =
                    (what, place, size, solid, own, inside)
                    && errors.len() == before
                    && let Err(problem) = match (own, inside) {
                        (own, Some(door)) => editor
                            .place_building(own, what, place, size, door, elsewhere)
                            .map(|_| ()),
                        (Some(name), None) => editor.place_named(name, what, place, size, solid),
                        (None, None) => editor.place(what, place, size, solid).map(|_| ()),
                    }
                {
                    error(&mut errors, format!("{path}.at"), problem);
                }
            }
        }
    }
    // Where it is come into from another map, for an inside's plan (map build 5): read as a
    // map's document reads it, on a cell that can be walked once the steps are laid.
    let mut map = editor.map().clone();
    if let Some(value) = member(members, "entrance") {
        match engine_map::read_entrance(value) {
            Ok(entrance) => {
                if let Err(problem) = map.set_entrance(Some(entrance)) {
                    error(&mut errors, "entrance", problem);
                }
            }
            Err(problems) => {
                for (below, message) in problems {
                    let at = if below.is_empty() {
                        "entrance".to_owned()
                    } else {
                        format!("entrance.{below}")
                    };
                    error(&mut errors, at, message);
                }
            }
        }
    }
    if errors.is_empty() {
        Ok(map)
    } else {
        Err(errors)
    }
}

/// Reads a thing's `inside` with the map document's own reader, each problem at its path.
fn read_inside(errors: &mut Vec<MapError>, path: &str, value: &Json) -> Option<Door> {
    match engine_map::read_inside(value) {
        Ok(door) => Some(door),
        Err(problems) => {
            for (below, message) in problems {
                let at = if below.is_empty() {
                    path.to_owned()
                } else {
                    format!("{path}.{below}")
                };
                error(errors, at, message);
            }
            None
        }
    }
}

/// How far a point is from the segment between two others.
fn distance(point: (f64, f64), from: (f64, f64), to: (f64, f64)) -> f64 {
    let (across, down) = (to.0 - from.0, to.1 - from.1);
    let length = across * across + down * down;
    let along = if length == 0.0 {
        0.0
    } else {
        (((point.0 - from.0) * across + (point.1 - from.1) * down) / length).clamp(0.0, 1.0)
    };
    let (dx, dy) = (
        point.0 - (from.0 + across * along),
        point.1 - (from.1 + down * along),
    );
    (dx * dx + dy * dy).sqrt()
}

/// Lays a band of ground `width` cells wide through the points. A band of even width takes
/// its extra row and column to the south and east, as a brush does.
fn band(editor: &mut Editor, ground: u8, width: u32, points: &[(u32, u32)]) {
    let shift = if width.is_multiple_of(2) { 1.0 } else { 0.5 };
    let centres: Vec<(f64, f64)> = points
        .iter()
        .map(|&(x, y)| (f64::from(x) + shift, f64::from(y) + shift))
        .collect();
    let reach = f64::from(width) / 2.0 - 1.0e-6;
    let (cols, rows) = (editor.map().cols(), editor.map().rows());
    for leg in 0..centres.len() {
        let (from, to) = (centres[leg], centres[(leg + 1).min(centres.len() - 1)]);
        if leg + 1 == centres.len() && centres.len() > 1 {
            break;
        }
        let pad = f64::from(width) / 2.0 + 1.0;
        let low = |a: f64, b: f64| (a.min(b) - pad).floor().max(0.0) as u32;
        let high = |a: f64, b: f64, most: u32| ((a.max(b) + pad).ceil().max(0.0) as u32).min(most);
        for cy in low(from.1, to.1)..high(from.1, to.1, rows) {
            for cx in low(from.0, to.0)..high(from.0, to.0, cols) {
                let centre = (f64::from(cx) + 0.5, f64::from(cy) + 0.5);
                if distance(centre, from, to) <= reach {
                    editor.paint(cx, cy, ground);
                }
            }
        }
    }
}

/// Lays a ragged oval patch of ground: an ellipse whose edge wanders in and out by a fifth or
/// so, the same way for the same seed.
fn patch(editor: &mut Editor, ground: u8, at: (u32, u32), radius: (u32, u32), seed: u64) {
    let centre = (f64::from(at.0) + 0.5, f64::from(at.1) + 0.5);
    let (rx, ry) = (f64::from(radius.0), f64::from(radius.1));
    let turn = (seed % 1_000) as f64;
    let (cols, rows) = (editor.map().cols(), editor.map().rows());
    let reach = 1.3;
    let low = |middle: f64, radius: f64| (middle - radius * reach).floor().max(0.0) as u32;
    let high = |middle: f64, radius: f64, most: u32| {
        (((middle + radius * reach).ceil()).max(0.0) as u32).min(most)
    };
    for cy in low(centre.1, ry)..high(centre.1, ry, rows) {
        for cx in low(centre.0, rx)..high(centre.0, rx, cols) {
            let (dx, dy) = (
                (f64::from(cx) + 0.5 - centre.0) / rx,
                (f64::from(cy) + 0.5 - centre.1) / ry,
            );
            let angle = atan2(dy, dx);
            let edge = 1.0 + 0.18 * sin(3.0 * angle + turn) + 0.09 * sin(7.0 * angle + 2.3 * turn);
            if dx * dx + dy * dy <= edge * edge {
                editor.paint(cx, cy, ground);
            }
        }
    }
}

/// A picture: `width` by `height` pixels of red, green, blue and alpha, row by row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The colour a ground is drawn in, in small pictures and before its art exists: by what its
/// name says it is, and otherwise by its place among the grounds.
pub fn ground_colour(name: &str, index: usize) -> [u8; 3] {
    let named: [(&[&str], [u8; 3]); 9] = [
        (&["grass", "meadow", "green"], [96, 160, 72]),
        (&["water", "river", "pond", "stream"], [64, 112, 200]),
        (&["path", "road", "lane", "track"], [196, 170, 120]),
        (&["wood", "tree", "forest"], [40, 96, 56]),
        (&["floor", "boards"], [150, 110, 80]),
        (&["field", "crop", "barley", "wheat"], [208, 184, 88]),
        (&["sand", "shore"], [222, 206, 150]),
        (&["stone", "rock", "cobble", "yard"], [136, 136, 140]),
        (&["earth", "soil", "mud"], [120, 88, 60]),
    ];
    for (words, colour) in named {
        if words.iter().any(|word| name.contains(word)) {
            return colour;
        }
    }
    const OTHERS: [[u8; 3]; 6] = [
        [180, 120, 160],
        [120, 180, 180],
        [200, 140, 90],
        [150, 150, 90],
        [110, 130, 190],
        [190, 190, 190],
    ];
    OTHERS[index % OTHERS.len()]
}

/// The colour of a solid thing (and of a building's walls), of one that isn't, and of a named
/// place's edge. A building's floor is the colour of a ground called floor.
const SOLID: [u8; 3] = [92, 60, 44];
const LOOSE: [u8; 3] = [170, 130, 100];
const EDGE: [u8; 3] = [246, 240, 220];
/// A sheet's own ground.
const SHEET: [u8; 3] = [24, 26, 34];

/// Which sides of a cell of a building with an inside its wall runs along (north, east, south,
/// west): those on its outline, but for its door.
fn walls_of(thing: &Thing, (x, y): (u32, u32)) -> [bool; 4] {
    let (left, top) = thing.at;
    let (right, bottom) = (left + thing.size.0 - 1, top + thing.size.1 - 1);
    let door = thing.inside.map(|door| door.side);
    let gap = |side: Side| thing.door_cell() == Some((x, y)) && door == Some(side);
    [
        y == top && !gap(Side::North),
        x == right && !gap(Side::East),
        y == bottom && !gap(Side::South),
        x == left && !gap(Side::West),
    ]
}

/// Draws a map small, `scale` pixels a cell: each ground in its colour, things over it, and a
/// pale edge round each named place. A building with an inside is its floor with a dark line
/// along each walled edge of its outline, and a gap at its door.
pub fn picture(map: &Map, scale: u32) -> Picture {
    let scale = scale.max(1);
    let (width, height) = (map.cols() * scale, map.rows() * scale);
    let mut rgba = vec![255; width as usize * height as usize * 4];
    for y in 0..map.rows() {
        for x in 0..map.cols() {
            let ground = usize::from(map.ground_at(x, y).unwrap_or(0));
            let mut colour = ground_colour(&map.grounds()[ground].name, ground);
            let area = map.area_at(x, y);
            if area.is_some() {
                let other = |nx: i64, ny: i64| {
                    nx < 0 || ny < 0 || map.area_at(nx as u32, ny as u32) != area
                };
                let (ix, iy) = (i64::from(x), i64::from(y));
                if other(ix - 1, iy) || other(ix + 1, iy) || other(ix, iy - 1) || other(ix, iy + 1)
                {
                    colour = EDGE;
                }
            }
            // The sides of the cell a building's wall runs along: north, east, south, west.
            let mut walled = [false; 4];
            if let Some(thing) = map.thing_at(x, y) {
                let thing = &map.things()[thing];
                colour = if !thing.solid {
                    LOOSE
                } else if thing.inside.is_some() {
                    walled = walls_of(thing, (x, y));
                    ground_colour("floor", 0)
                } else {
                    SOLID
                };
            }
            let thick = (scale / 4).max(1);
            for py in y * scale..(y + 1) * scale {
                for px in x * scale..(x + 1) * scale {
                    let (across, down) = (px - x * scale, py - y * scale);
                    let wall = (walled[0] && down < thick)
                        || (walled[1] && across >= scale - thick)
                        || (walled[2] && down >= scale - thick)
                        || (walled[3] && across < thick);
                    let at = ((py * width + px) * 4) as usize;
                    rgba[at..at + 3].copy_from_slice(if wall { &SOLID } else { &colour });
                }
            }
        }
    }
    Picture {
        width,
        height,
        rgba,
    }
}

/// Sets pictures side by side, `across` to a row, with `gap` pixels between them and round
/// the sheet, on the sheet's own dark ground. They are placed in order, left to right and then
/// down, each in a space the size of the largest.
pub fn sheet(pictures: &[Picture], across: u32, gap: u32) -> Picture {
    let across = across.max(1);
    let wide = pictures
        .iter()
        .map(|picture| picture.width)
        .max()
        .unwrap_or(0);
    let tall = pictures
        .iter()
        .map(|picture| picture.height)
        .max()
        .unwrap_or(0);
    let down = (pictures.len() as u32).div_ceil(across);
    let (width, height) = (gap + across * (wide + gap), gap + down * (tall + gap));
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    for _ in 0..width as usize * height as usize {
        rgba.extend_from_slice(&[SHEET[0], SHEET[1], SHEET[2], 255]);
    }
    for (at, picture) in pictures.iter().enumerate() {
        let (col, row) = (at as u32 % across, at as u32 / across);
        let (left, top) = (gap + col * (wide + gap), gap + row * (tall + gap));
        for y in 0..picture.height {
            let from = (y * picture.width * 4) as usize;
            let to = (((top + y) * width + left) * 4) as usize;
            let bytes = (picture.width * 4) as usize;
            rgba[to..to + bytes].copy_from_slice(&picture.rgba[from..from + bytes]);
        }
    }
    Picture {
        width,
        height,
        rgba,
    }
}
