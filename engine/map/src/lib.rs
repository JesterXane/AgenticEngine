//! A game's map as data (the walkable village, map build 2; `DECISIONS.md`, 2026-11-15, "map
//! build 2, the map as data", "named places as areas" and "a new crate, engine-map";
//! `docs/design/minds-village-map.md`).
//!
//! A [`Map`] is a grid of cells. For each cell it says what the ground is and which named
//! place, if any, the cell belongs to; and it lists the things that stand on it. It is a
//! document a game supplies, and the map editor writes:
//!
//! ```json
//! {
//!   "tile": 32,
//!   "grounds": [
//!     { "name": "grass", "letter": "g", "walk": true, "rank": 0 },
//!     { "name": "water", "letter": "w", "walk": false, "rank": 1 }
//!   ],
//!   "ground": ["ggww", "gggg"],
//!   "areas": [ { "name": "mill", "letter": "m" } ],
//!   "area": ["..mm", "..mm"],
//!   "things": [ { "name": "bakery", "kind": "stall", "at": [0, 1], "size": [2, 1] } ]
//! }
//! ```
//!
//! - `tile` is a cell's side in art pixels.
//! - `grounds` are the kinds of ground: a name, the letter the rows use for it, whether it can
//!   be walked on, and its rank (which the renderer's tile layer uses to pick edges). All
//!   ground that can be walked on walks the same (decided Nov 15).
//! - `ground` is the map, a string a row and a letter a cell. Every row is as long as the
//!   first.
//! - `areas` are the named places and `area` says which cells belong to each, in the same
//!   shape as `ground`, with a full stop for a cell that belongs to none. Both may be left out.
//! - `things` stand on the map: a name of its own, a kind (the game's word), the cell of its
//!   top-left corner, its size in cells (one by one if left out) and whether it is solid (it is
//!   unless it says not). Two solid things may not share a cell.
//!
//! This crate reads, changes and writes maps and knows nothing of drawing, collision or minds:
//! those read a map through it.

use engine_core::json::{self, Json};

/// The most kinds of ground, and the most named places, a map can have.
pub const MOST_KINDS: usize = 250;
/// The most cells along a side.
pub const MOST_CELLS: u32 = 4096;

/// A cell that belongs to no named place.
const NOWHERE: u8 = 255;
/// The letter for it in a document's `area` rows.
const NOWHERE_LETTER: char = '.';

/// A problem in a map document: where, as a path into it, and what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapError {
    pub path: String,
    pub message: String,
}

/// A kind of ground.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ground {
    pub name: String,
    /// The letter a document's `ground` rows use for it.
    pub letter: char,
    /// Whether it can be walked on.
    pub walk: bool,
    /// Whether the eyes pass over it: true unless the document says `"see_through": false`
    /// (decided Nov 15, "trees block sight").
    pub see_through: bool,
    /// Where it ranks among the grounds, for picking edges: the higher is cut against the
    /// lower.
    pub rank: u8,
}

/// A named place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Area {
    pub name: String,
    /// The letter a document's `area` rows use for it.
    pub letter: char,
}

/// Something that stands on the map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thing {
    /// Its own name, which no other thing on the map has.
    pub name: String,
    /// What it is, in the game's words.
    pub kind: String,
    /// The cell of its top-left corner.
    pub at: (u32, u32),
    /// How many cells it covers, across and down.
    pub size: (u32, u32),
    /// Whether it blocks walking.
    pub solid: bool,
    /// For a building with an inside (decided Nov 15, `DECISIONS.md`, "map build 5, insides":
    /// "Thin walls along cell edges"), its door: its whole footprint is floor, walled along its
    /// outline but for the door. Nothing for anything else.
    pub inside: Option<Door>,
    /// For a building whose inside is a map of its own (decided Nov 15, "A map document of its
    /// own"), that map's name: `"map": "inn"` in its inside. The building is then solid here, its
    /// door on its outline the way in. Nothing for anything else.
    pub inside_map: Option<String>,
}

/// Where a map that is a building's inside is come into: the floor cell just inside its door,
/// and the side it is gone out by. `"entrance": { "at": [x, y], "side": "south" }`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entrance {
    pub at: (u32, u32),
    pub side: Side,
}

/// A side of a cell or of a building.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    North,
    East,
    South,
    West,
}

impl Side {
    /// Its name in a map document.
    pub fn name(self) -> &'static str {
        match self {
            Side::North => "north",
            Side::East => "east",
            Side::South => "south",
            Side::West => "west",
        }
    }

    /// The side of this name.
    pub fn named(name: &str) -> Option<Side> {
        [Side::North, Side::East, Side::South, Side::West]
            .into_iter()
            .find(|side| side.name() == name)
    }
}

/// A building's door: a gap in one side of its outline, `along` cells from that side's west or
/// north end. Written `"door": ["south", 1]`, so it moves with its building.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Door {
    pub side: Side,
    pub along: u32,
    /// Whether it is open when a world begins (decided Nov 15, "what opens and shuts a door"):
    /// `"open": true` beside the door in a document; closed unless it says so.
    pub open: bool,
}

impl Door {
    /// What is wrong with this door on a building of `size`, if it is further along than its
    /// side is long; nothing if it is on its side.
    pub fn off_side(self, size: (u32, u32)) -> Option<String> {
        let long = match self.side {
            Side::North | Side::South => size.0,
            Side::East | Side::West => size.1,
        };
        (self.along >= long).then(|| {
            format!(
                "is {} cells along its {} side, which is {long} long",
                self.along,
                self.side.name()
            )
        })
    }
}

impl Thing {
    /// Whether it is solid here: solid, and with no floor of its own on this map.
    fn blocks(&self) -> bool {
        self.solid && (self.inside.is_none() || self.inside_map.is_some())
    }

    /// The cell inside the building that its door opens from, if it has one.
    pub fn door_cell(&self) -> Option<(u32, u32)> {
        let door = self.inside?;
        let (x, y) = self.at;
        let (wide, tall) = self.size;
        Some(match door.side {
            Side::North => (x + door.along, y),
            Side::South => (x + door.along, y + tall - 1),
            Side::West => (x, y + door.along),
            Side::East => (x + wide - 1, y + door.along),
        })
    }

    /// Whether stepping from `from` to the cell beside it, `to`, crosses this building's outline
    /// anywhere but its door. Only a building with an inside has walls.
    fn walls(&self, from: (u32, u32), to: (u32, u32)) -> bool {
        if self.inside.is_none() || self.inside_map.is_some() {
            return false;
        }
        let (a, b) = (self.covers(from.0, from.1), self.covers(to.0, to.1));
        if a == b {
            return false;
        }
        // The cell inside, and the way out of it.
        let (inner, outer) = if a { (from, to) } else { (to, from) };
        let out_by = match (
            i64::from(outer.0) - i64::from(inner.0),
            i64::from(outer.1) - i64::from(inner.1),
        ) {
            (0, -1) => Side::North,
            (1, 0) => Side::East,
            (0, 1) => Side::South,
            _ => Side::West,
        };
        !(self.door_cell() == Some(inner) && self.inside.map(|door| door.side) == Some(out_by))
    }
    fn covers(&self, x: u32, y: u32) -> bool {
        x >= self.at.0
            && y >= self.at.1
            && x < self.at.0 + self.size.0
            && y < self.at.1 + self.size.1
    }

    fn meets(&self, other: &Thing) -> bool {
        self.at.0 < other.at.0 + other.size.0
            && other.at.0 < self.at.0 + self.size.0
            && self.at.1 < other.at.1 + other.size.1
            && other.at.1 < self.at.1 + self.size.1
    }
}

/// A game's map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Map {
    tile: u32,
    cols: u32,
    rows: u32,
    grounds: Vec<Ground>,
    /// Each cell's ground, row by row.
    cells: Vec<u8>,
    areas: Vec<Area>,
    /// Each cell's named place, or [`NOWHERE`].
    named: Vec<u8>,
    things: Vec<Thing>,
    /// Where it is come into from another map, for a map that is a building's inside.
    entrance: Option<Entrance>,
}

fn good_letter(letter: char) -> bool {
    letter != NOWHERE_LETTER && !letter.is_whitespace() && letter != '"' && letter != '\\'
}

/// Collects the problems found while reading.
struct Report {
    errors: Vec<MapError>,
}

impl Report {
    fn error(&mut self, path: impl Into<String>, message: impl Into<String>) {
        self.errors.push(MapError {
            path: path.into(),
            message: message.into(),
        });
    }

    /// Reports the keys of `members` that aren't in `known`.
    fn keys(&mut self, path: &str, members: &[(String, Json)], known: &[&str]) {
        for (key, _) in members {
            if !known.contains(&key.as_str()) {
                self.error(join(path, key), "isn't a key a map has");
            }
        }
    }

    /// A whole number from `least` to `most`.
    fn whole(&mut self, path: &str, value: &Json, least: u64, most: u64) -> Option<u64> {
        match value.as_u64() {
            Some(read) if read >= least && read <= most => Some(read),
            _ => {
                self.error(
                    path,
                    format!(
                        "has to be a whole number from {least} to {most}, and is {}",
                        value.to_text()
                    ),
                );
                None
            }
        }
    }

    /// Two whole numbers, each from `least` to `most`.
    fn pair(&mut self, path: &str, value: &Json, least: u64, most: u64) -> Option<(u32, u32)> {
        let read = value
            .as_array()
            .filter(|items| items.len() == 2)
            .and_then(|items| {
                let both = (items[0].as_u64()?, items[1].as_u64()?);
                let ok = |n: u64| n >= least && n <= most;
                (ok(both.0) && ok(both.1)).then_some((both.0 as u32, both.1 as u32))
            });
        if read.is_none() {
            self.error(
                path,
                format!(
                    "has to be two whole numbers from {least} to {most}, and is {}",
                    value.to_text()
                ),
            );
        }
        read
    }

    /// A single letter that rows can use.
    fn letter(&mut self, path: &str, value: &Json) -> Option<char> {
        let mut letters = value.as_str().unwrap_or("").chars();
        match (letters.next(), letters.next()) {
            (Some(letter), None) if good_letter(letter) => Some(letter),
            _ => {
                self.error(
                    path,
                    format!(
                        "has to be one letter, not a full stop or a space, and is {}",
                        value.to_text()
                    ),
                );
                None
            }
        }
    }

    /// A name: a string that isn't empty.
    fn name(&mut self, path: &str, value: &Json) -> Option<String> {
        match value.as_str() {
            Some(name) if !name.is_empty() => Some(name.to_owned()),
            _ => {
                self.error(
                    path,
                    format!("has to be a name, and is {}", value.to_text()),
                );
                None
            }
        }
    }
}

fn join(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_owned()
    } else {
        format!("{path}.{key}")
    }
}

fn member<'a>(members: &'a [(String, Json)], key: &str) -> Option<&'a Json> {
    members
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value)
}

/// Rows of letters as a grid of indexes: each row as long as `cols` (the first row's length
/// when `cols` is none), each letter looked up by `index`. Problems are reported a row.
fn read_rows(
    report: &mut Report,
    path: &str,
    value: &Json,
    cols: Option<u32>,
    index: &dyn Fn(char) -> Option<u8>,
) -> Option<(u32, u32, Vec<u8>)> {
    let Some(rows) = value.as_array() else {
        report.error(
            path,
            format!("has to be an array of rows, and is {}", value.kind()),
        );
        return None;
    };
    let mut cells = Vec::new();
    let mut width = cols;
    let mut all = true;
    for (at, row) in rows.iter().enumerate() {
        let at_path = format!("{path}[{at}]");
        let Some(text) = row.as_str() else {
            report.error(
                at_path,
                format!("has to be a string of letters, and is {}", row.kind()),
            );
            all = false;
            continue;
        };
        let letters: Vec<char> = text.chars().collect();
        let wide = *width.get_or_insert(letters.len() as u32);
        if letters.len() as u32 != wide {
            report.error(
                at_path,
                format!(
                    "is {} cells long, and the map is {wide} wide",
                    letters.len()
                ),
            );
            all = false;
            continue;
        }
        for (column, &letter) in letters.iter().enumerate() {
            match index(letter) {
                Some(found) => cells.push(found),
                None => {
                    report.error(
                        at_path.clone(),
                        format!("has the letter {letter:?} at cell {column}, which nothing is written with"),
                    );
                    all = false;
                    break;
                }
            }
        }
    }
    let wide = width.unwrap_or(0);
    if rows.is_empty() || wide == 0 {
        report.error(path, "needs at least one row of at least one cell");
        return None;
    }
    if wide > MOST_CELLS || rows.len() as u32 > MOST_CELLS {
        report.error(
            path,
            format!(
                "is {wide} by {} cells, and a side is at most {MOST_CELLS}",
                rows.len()
            ),
        );
        return None;
    }
    all.then_some((wide, rows.len() as u32, cells))
}

impl Map {
    /// A new map of `cols` by `rows` cells of `tile` art pixels, all of the first ground, with
    /// no named places and nothing standing on it.
    pub fn new(cols: u32, rows: u32, tile: u32, grounds: Vec<Ground>) -> Result<Map, String> {
        if tile == 0 {
            return Err("a tile has to be at least 1 art pixel".into());
        }
        if cols == 0 || rows == 0 || cols > MOST_CELLS || rows > MOST_CELLS {
            return Err(format!(
                "{cols} by {rows} cells, and a side is from 1 to {MOST_CELLS}"
            ));
        }
        if grounds.is_empty() || grounds.len() > MOST_KINDS {
            return Err(format!(
                "{} grounds, and a map has from 1 to {MOST_KINDS}",
                grounds.len()
            ));
        }
        for (at, ground) in grounds.iter().enumerate() {
            if ground.name.is_empty() || !good_letter(ground.letter) {
                return Err(format!(
                    "ground {at} needs a name and a letter that rows can use"
                ));
            }
            if grounds[..at]
                .iter()
                .any(|earlier| earlier.name == ground.name || earlier.letter == ground.letter)
            {
                return Err(format!(
                    "ground {at} shares a name or a letter with an earlier one"
                ));
            }
        }
        let count = cols as usize * rows as usize;
        Ok(Map {
            tile,
            cols,
            rows,
            grounds,
            cells: vec![0; count],
            areas: Vec::new(),
            named: vec![NOWHERE; count],
            things: Vec::new(),
            entrance: None,
        })
    }

    /// Reads a map document, or returns every problem in it.
    pub fn parse(text: &str) -> Result<Map, Vec<MapError>> {
        let mut report = Report { errors: Vec::new() };
        let document = match json::parse(text) {
            Ok(document) => document,
            Err(error) => {
                report.error("", format!("isn't JSON: {error}"));
                return Err(report.errors);
            }
        };
        let Some(members) = document.as_object() else {
            report.error(
                "",
                format!("has to be an object, and is {}", document.kind()),
            );
            return Err(report.errors);
        };
        report.keys(
            "",
            members,
            &[
                "tile", "grounds", "ground", "areas", "area", "things", "entrance",
            ],
        );

        let tile = match member(members, "tile") {
            None => {
                report.error("tile", "is missing");
                None
            }
            Some(value) => report.whole("tile", value, 1, 4096),
        };

        // The kinds of ground.
        let mut grounds: Vec<Ground> = Vec::new();
        match member(members, "grounds").map(|value| (value, value.as_array())) {
            None => report.error("grounds", "is missing"),
            Some((value, None)) => {
                report.error(
                    "grounds",
                    format!("has to be an array, and is {}", value.kind()),
                );
            }
            Some((_, Some(items))) => {
                if items.is_empty() || items.len() > MOST_KINDS {
                    report.error("grounds", format!("needs from 1 to {MOST_KINDS} grounds"));
                }
                for (at, item) in items.iter().enumerate() {
                    let path = format!("grounds[{at}]");
                    let Some(entry) = item.as_object() else {
                        report.error(path, format!("has to be an object, and is {}", item.kind()));
                        continue;
                    };
                    report.keys(
                        &path,
                        entry,
                        &["name", "letter", "walk", "rank", "see_through"],
                    );
                    let need = |report: &mut Report, key: &str| {
                        let found = member(entry, key);
                        if found.is_none() {
                            report.error(join(&path, key), "is missing");
                        }
                        found
                    };
                    let name = need(&mut report, "name")
                        .and_then(|value| report.name(&join(&path, "name"), value));
                    let letter = need(&mut report, "letter")
                        .and_then(|value| report.letter(&join(&path, "letter"), value));
                    let walk = need(&mut report, "walk").and_then(|value| {
                        let flag = value.as_bool();
                        if flag.is_none() {
                            report.error(
                                join(&path, "walk"),
                                format!("has to be true or false, and is {}", value.to_text()),
                            );
                        }
                        flag
                    });
                    let see_through = match member(entry, "see_through") {
                        None => Some(true),
                        Some(value) => {
                            let flag = value.as_bool();
                            if flag.is_none() {
                                report.error(
                                    join(&path, "see_through"),
                                    format!("has to be true or false, and is {}", value.to_text()),
                                );
                            }
                            flag
                        }
                    };
                    let rank = need(&mut report, "rank")
                        .and_then(|value| report.whole(&join(&path, "rank"), value, 0, 255));
                    let name = name.filter(|name| {
                        let taken = grounds.iter().any(|earlier| &earlier.name == name);
                        if taken {
                            report.error(
                                join(&path, "name"),
                                format!("is {name:?}, which an earlier ground is called"),
                            );
                        }
                        !taken
                    });
                    let letter = letter.filter(|letter| {
                        let taken = grounds.iter().any(|earlier| earlier.letter == *letter);
                        if taken {
                            report.error(
                                join(&path, "letter"),
                                format!("is {letter:?}, which an earlier ground uses"),
                            );
                        }
                        !taken
                    });
                    if let (Some(name), Some(letter), Some(walk), Some(rank), Some(see_through)) =
                        (name, letter, walk, rank, see_through)
                    {
                        grounds.push(Ground {
                            name,
                            letter,
                            walk,
                            see_through,
                            rank: rank as u8,
                        });
                    }
                }
            }
        }

        // The map itself.
        let ground = match member(members, "ground") {
            None => {
                report.error("ground", "is missing");
                None
            }
            Some(value) => read_rows(&mut report, "ground", value, None, &|letter| {
                grounds
                    .iter()
                    .position(|ground| ground.letter == letter)
                    .map(|at| at as u8)
            }),
        };

        // The named places, and which cells are whose.
        let mut areas: Vec<Area> = Vec::new();
        if let Some(value) = member(members, "areas") {
            match value.as_array() {
                None => report.error(
                    "areas",
                    format!("has to be an array, and is {}", value.kind()),
                ),
                Some(items) => {
                    if items.len() > MOST_KINDS {
                        report.error(
                            "areas",
                            format!(
                                "has {} places, and a map has at most {MOST_KINDS}",
                                items.len()
                            ),
                        );
                    }
                    for (at, item) in items.iter().enumerate() {
                        let path = format!("areas[{at}]");
                        let Some(entry) = item.as_object() else {
                            report.error(
                                path,
                                format!("has to be an object, and is {}", item.kind()),
                            );
                            continue;
                        };
                        report.keys(&path, entry, &["name", "letter"]);
                        let name = match member(entry, "name") {
                            None => {
                                report.error(join(&path, "name"), "is missing");
                                None
                            }
                            Some(value) => report.name(&join(&path, "name"), value),
                        };
                        let letter = match member(entry, "letter") {
                            None => {
                                report.error(join(&path, "letter"), "is missing");
                                None
                            }
                            Some(value) => report.letter(&join(&path, "letter"), value),
                        };
                        if let (Some(name), Some(letter)) = (name, letter) {
                            if areas.iter().any(|earlier| earlier.name == name) {
                                report.error(
                                    join(&path, "name"),
                                    format!("is {name:?}, which an earlier place is called"),
                                );
                            } else if areas.iter().any(|earlier| earlier.letter == letter) {
                                report.error(
                                    join(&path, "letter"),
                                    format!("is {letter:?}, which an earlier place uses"),
                                );
                            } else {
                                areas.push(Area { name, letter });
                            }
                        }
                    }
                }
            }
        }
        let size = ground.as_ref().map(|(cols, rows, _)| (*cols, *rows));
        let named = match (member(members, "area"), size) {
            (None, Some((cols, rows))) => Some(vec![NOWHERE; cols as usize * rows as usize]),
            (None, None) => None,
            (Some(value), size) => {
                let read = read_rows(
                    &mut report,
                    "area",
                    value,
                    size.map(|(cols, _)| cols),
                    &|letter| {
                        if letter == NOWHERE_LETTER {
                            Some(NOWHERE)
                        } else {
                            areas
                                .iter()
                                .position(|area| area.letter == letter)
                                .map(|at| at as u8)
                        }
                    },
                );
                match (read, size) {
                    (Some((_, rows, _)), Some((_, want))) if rows != want => {
                        report.error("area", format!("has {rows} rows, and the map has {want}"));
                        None
                    }
                    (Some((_, _, named)), _) => Some(named),
                    (None, _) => None,
                }
            }
        };

        // What stands on it.
        let mut things: Vec<Thing> = Vec::new();
        if let Some(value) = member(members, "things") {
            match value.as_array() {
                None => report.error(
                    "things",
                    format!("has to be an array, and is {}", value.kind()),
                ),
                Some(items) => {
                    for (at, item) in items.iter().enumerate() {
                        let path = format!("things[{at}]");
                        let Some(entry) = item.as_object() else {
                            report.error(
                                path,
                                format!("has to be an object, and is {}", item.kind()),
                            );
                            continue;
                        };
                        report.keys(
                            &path,
                            entry,
                            &["name", "kind", "at", "size", "solid", "inside"],
                        );
                        let need = |report: &mut Report, key: &str| {
                            let found = member(entry, key);
                            if found.is_none() {
                                report.error(join(&path, key), "is missing");
                            }
                            found
                        };
                        let name = need(&mut report, "name")
                            .and_then(|value| report.name(&join(&path, "name"), value));
                        let kind = need(&mut report, "kind")
                            .and_then(|value| report.name(&join(&path, "kind"), value));
                        let place = need(&mut report, "at").and_then(|value| {
                            report.pair(&join(&path, "at"), value, 0, u64::from(MOST_CELLS))
                        });
                        let size = match member(entry, "size") {
                            None => Some((1, 1)),
                            Some(value) => {
                                report.pair(&join(&path, "size"), value, 1, u64::from(MOST_CELLS))
                            }
                        };
                        let solid = match member(entry, "solid") {
                            None => Some(true),
                            Some(value) => {
                                let flag = value.as_bool();
                                if flag.is_none() {
                                    report.error(
                                        join(&path, "solid"),
                                        format!(
                                            "has to be true or false, and is {}",
                                            value.to_text()
                                        ),
                                    );
                                }
                                flag
                            }
                        };
                        let inside = match member(entry, "inside") {
                            None => Some(None),
                            Some(value) => {
                                report_inside(&mut report, &join(&path, "inside"), value).map(Some)
                            }
                        };
                        let inside_map = match member(entry, "inside")
                            .and_then(|inside| inside.as_object())
                            .and_then(|inside| member(inside, "map"))
                        {
                            None => Some(None),
                            Some(value) => match value.as_str().filter(|name| !name.is_empty()) {
                                Some(name) => Some(Some(name.to_owned())),
                                None => {
                                    report.error(
                                        join(&join(&path, "inside"), "map"),
                                        format!(
                                            "has to be the name of a map, and is {}",
                                            value.to_text()
                                        ),
                                    );
                                    None
                                }
                            },
                        };
                        let name = name.filter(|name| {
                            let taken = things.iter().any(|earlier| &earlier.name == name);
                            if taken {
                                report.error(
                                    join(&path, "name"),
                                    format!("is {name:?}, which an earlier thing is called"),
                                );
                            }
                            !taken
                        });
                        let (
                            Some(kind),
                            Some(at),
                            Some(size),
                            Some(solid),
                            Some(inside),
                            Some(inside_map),
                        ) = (kind, place, size, solid, inside, inside_map)
                        else {
                            continue;
                        };
                        if let Some(door) = inside {
                            if !solid {
                                report.error(
                                    join(&path, "inside"),
                                    "is for a building, which is solid, and this thing isn't",
                                );
                                continue;
                            }
                            if let Some(problem) = door.off_side(size) {
                                report.error(join(&join(&path, "inside"), "door"), problem);
                                continue;
                            }
                        }
                        // Named or not, it has to fit the map and stand clear of the solid.
                        let thing = Thing {
                            name: name.clone().unwrap_or_default(),
                            kind,
                            at,
                            size,
                            solid,
                            inside,
                            inside_map,
                        };
                        if let Some((cols, rows)) = size_of(&ground)
                            && (at.0 + size.0 > cols || at.1 + size.1 > rows)
                        {
                            report.error(
                                join(&path, "at"),
                                format!("puts it off the map, which is {cols} by {rows}"),
                            );
                            continue;
                        }
                        if thing.solid
                            && let Some(other) = things
                                .iter()
                                .find(|other| other.solid && other.meets(&thing))
                        {
                            report.error(
                                join(&path, "at"),
                                format!(
                                    "puts it in {:?}, and two solid things can't share a cell",
                                    other.name
                                ),
                            );
                            continue;
                        }
                        if name.is_some() {
                            things.push(thing);
                        }
                    }
                }
            }
        }

        // Where it is come into from another map, if it is a building's inside: on the map, and
        // on ground that can be walked with nothing solid on it.
        let entrance = match member(members, "entrance") {
            None => None,
            Some(value) => {
                let entrance = report_entrance(&mut report, value);
                if let (Some(entrance), Some((cols, rows, cells))) = (entrance, ground.as_ref()) {
                    let (x, y) = entrance.at;
                    let open = x < *cols
                        && y < *rows
                        && grounds
                            .get(usize::from(cells[(y * cols + x) as usize]))
                            .is_some_and(|ground| ground.walk)
                        && !things
                            .iter()
                            .any(|thing| thing.blocks() && thing.covers(x, y));
                    if !open {
                        report.error(
                            "entrance.at",
                            format!(
                                "is [{x}, {y}], and has to be a cell of the map that can be walked"
                            ),
                        );
                    }
                }
                entrance
            }
        };
        if !report.errors.is_empty() {
            return Err(report.errors);
        }
        let (cols, rows, cells) = ground.expect("no problems, so the ground was read");
        Ok(Map {
            tile: tile.expect("no problems, so the tile was read") as u32,
            cols,
            rows,
            grounds,
            cells,
            areas,
            named: named.expect("no problems, so the places were read"),
            things,
            entrance,
        })
    }

    /// The map as a document: [`parse`](Map::parse) reads it back the same. A row of the map
    /// is a line.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "{{\n  \"tile\": {},\n  \"grounds\": [\n",
            self.tile
        ));
        for (at, ground) in self.grounds.iter().enumerate() {
            out.push_str(&format!(
                "    {{ \"name\": {}, \"letter\": {}, \"walk\": {}, \"rank\": {}{} }}{}\n",
                json::quote(&ground.name),
                json::quote(&ground.letter.to_string()),
                ground.walk,
                ground.rank,
                // Written only where it isn't the usual.
                if ground.see_through {
                    ""
                } else {
                    ", \"see_through\": false"
                },
                if at + 1 < self.grounds.len() { "," } else { "" }
            ));
        }
        out.push_str("  ],\n  \"ground\": [\n");
        self.write_rows(&mut out, &self.cells, &|index| {
            self.grounds[usize::from(index)].letter
        });
        out.push_str("  ],\n  \"areas\": [");
        for (at, area) in self.areas.iter().enumerate() {
            out.push_str(&format!(
                "{}\n    {{ \"name\": {}, \"letter\": {} }}",
                if at > 0 { "," } else { "" },
                json::quote(&area.name),
                json::quote(&area.letter.to_string())
            ));
        }
        out.push_str(if self.areas.is_empty() {
            "],\n"
        } else {
            "\n  ],\n"
        });
        if !self.areas.is_empty() {
            out.push_str("  \"area\": [\n");
            self.write_rows(&mut out, &self.named, &|index| {
                if index == NOWHERE {
                    NOWHERE_LETTER
                } else {
                    self.areas[usize::from(index)].letter
                }
            });
            out.push_str("  ],\n");
        }
        out.push_str("  \"things\": [");
        for (at, thing) in self.things.iter().enumerate() {
            out.push_str(&format!(
                "{}\n    {{ \"name\": {}, \"kind\": {}, \"at\": [{}, {}], \"size\": [{}, {}], \"solid\": {}{} }}",
                if at > 0 { "," } else { "" },
                json::quote(&thing.name),
                json::quote(&thing.kind),
                thing.at.0,
                thing.at.1,
                thing.size.0,
                thing.size.1,
                thing.solid,
                // Written only for a building with an inside.
                thing.inside.map_or(String::new(), |door| format!(
                    ", \"inside\": {{ \"door\": [\"{}\", {}]{}{} }}",
                    door.side.name(),
                    door.along,
                    if door.open { ", \"open\": true" } else { "" },
                    thing
                        .inside_map
                        .as_ref()
                        .map_or(String::new(), |map| format!(", \"map\": {}", json::quote(map)))
                ))
            ));
        }
        out.push_str(if self.things.is_empty() { "]" } else { "\n  ]" });
        if let Some(entrance) = self.entrance {
            out.push_str(&format!(
                ",\n  \"entrance\": {{ \"at\": [{}, {}], \"side\": \"{}\" }}",
                entrance.at.0,
                entrance.at.1,
                entrance.side.name()
            ));
        }
        out.push_str("\n}\n");
        out
    }

    fn write_rows(&self, out: &mut String, cells: &[u8], letter: &dyn Fn(u8) -> char) {
        for row in 0..self.rows as usize {
            let start = row * self.cols as usize;
            let text: String = cells[start..start + self.cols as usize]
                .iter()
                .map(|&index| letter(index))
                .collect();
            out.push_str("    ");
            out.push_str(&json::quote(&text));
            out.push_str(if row + 1 < self.rows as usize {
                ",\n"
            } else {
                "\n"
            });
        }
    }

    /// How many cells across.
    pub fn cols(&self) -> u32 {
        self.cols
    }

    /// How many cells down.
    pub fn rows(&self) -> u32 {
        self.rows
    }

    /// A cell's side, in art pixels.
    pub fn tile(&self) -> u32 {
        self.tile
    }

    /// The kinds of ground, by their index.
    pub fn grounds(&self) -> &[Ground] {
        &self.grounds
    }

    /// The named places, by their index.
    pub fn areas(&self) -> &[Area] {
        &self.areas
    }

    /// What stands on the map, by index.
    pub fn things(&self) -> &[Thing] {
        &self.things
    }

    fn cell(&self, x: u32, y: u32) -> Option<usize> {
        (x < self.cols && y < self.rows).then(|| y as usize * self.cols as usize + x as usize)
    }

    /// The ground at a cell, or nothing off the map.
    pub fn ground_at(&self, x: u32, y: u32) -> Option<u8> {
        self.cell(x, y).map(|at| self.cells[at])
    }

    /// The named place a cell belongs to, if it belongs to one.
    pub fn area_at(&self, x: u32, y: u32) -> Option<u8> {
        self.cell(x, y)
            .map(|at| self.named[at])
            .filter(|&area| area != NOWHERE)
    }

    /// The named place called `name`.
    pub fn area_named(&self, name: &str) -> Option<u8> {
        self.areas
            .iter()
            .position(|area| area.name == name)
            .map(|at| at as u8)
    }

    /// The thing covering a cell: the first in the map's list that does.
    pub fn thing_at(&self, x: u32, y: u32) -> Option<usize> {
        self.things.iter().position(|thing| thing.covers(x, y))
    }

    /// The thing called `name`.
    pub fn thing_named(&self, name: &str) -> Option<usize> {
        self.things.iter().position(|thing| thing.name == name)
    }

    /// Whether a cell can be walked on: its ground can be, and no solid thing covers it. Off
    /// the map nothing can.
    pub fn walkable(&self, x: u32, y: u32) -> bool {
        self.ground_at(x, y)
            .is_some_and(|ground| self.grounds[usize::from(ground)].walk)
            && !self
                .things
                .iter()
                .any(|thing| thing.blocks() && thing.covers(x, y))
    }

    /// Whether a thin wall stands between two cells side by side (decided Nov 15, "thin walls
    /// along cell edges"): one is inside a building with an inside and the other outside it, and
    /// the step between them isn't its door. Nothing between cells that aren't side by side.
    pub fn wall_between(&self, from: (u32, u32), to: (u32, u32)) -> bool {
        let across = from.0.abs_diff(to.0) + from.1.abs_diff(to.1);
        across == 1 && self.things.iter().any(|thing| thing.walls(from, to))
    }

    /// Where it is come into from another map, if it is a building's inside.
    pub fn entrance(&self) -> Option<Entrance> {
        self.entrance
    }

    /// Says where it is come into from another map, or that it isn't. Refused, and unchanged,
    /// for a cell off the map or one that can't be walked.
    pub fn set_entrance(&mut self, entrance: Option<Entrance>) -> Result<(), String> {
        if let Some(Entrance { at: (x, y), .. }) = entrance
            && !self.walkable(x, y)
        {
            return Err(format!(
                "an entrance at [{x}, {y}], which isn't a cell of the map that can be walked"
            ));
        }
        self.entrance = entrance;
        Ok(())
    }

    /// The cell inside a thing that its door opens from, if it is a building with an inside.
    pub fn door_cell(&self, index: usize) -> Option<(u32, u32)> {
        self.things.get(index)?.door_cell()
    }

    /// Whether a cell stops the eyes: its ground can't be seen through, or a solid thing
    /// stands on it. Off the map nothing is there to.
    pub fn blocks_sight(&self, x: u32, y: u32) -> bool {
        self.ground_at(x, y)
            .is_some_and(|ground| !self.grounds[usize::from(ground)].see_through)
            || self
                .things
                .iter()
                .any(|thing| thing.blocks() && thing.covers(x, y))
    }

    /// Changes a cell's ground. False, and nothing changed, off the map or for a ground the
    /// map doesn't have.
    pub fn set_ground(&mut self, x: u32, y: u32, ground: u8) -> bool {
        match self.cell(x, y) {
            Some(at) if usize::from(ground) < self.grounds.len() => {
                self.cells[at] = ground;
                true
            }
            _ => false,
        }
    }

    /// Puts a cell in a named place, or in none. False, and nothing changed, off the map or
    /// for a place the map doesn't have.
    pub fn set_area(&mut self, x: u32, y: u32, area: Option<u8>) -> bool {
        match (self.cell(x, y), area) {
            (Some(at), None) => {
                self.named[at] = NOWHERE;
                true
            }
            (Some(at), Some(area)) if usize::from(area) < self.areas.len() => {
                self.named[at] = area;
                true
            }
            _ => false,
        }
    }

    /// Adds a named place, and gives its index. Refused if the name or the letter is taken, the
    /// letter can't be used in rows, or the map has its fill of places.
    pub fn add_area(&mut self, name: &str, letter: char) -> Result<u8, String> {
        if name.is_empty() || !good_letter(letter) {
            return Err("a place needs a name and a letter that rows can use".into());
        }
        if self
            .areas
            .iter()
            .any(|area| area.name == name || area.letter == letter)
        {
            return Err(format!("{name:?} or {letter:?} is already a place's"));
        }
        if self.areas.len() >= MOST_KINDS {
            return Err(format!("the map has its {MOST_KINDS} places"));
        }
        self.areas.push(Area {
            name: name.to_owned(),
            letter,
        });
        Ok((self.areas.len() - 1) as u8)
    }

    /// Whether `thing` can stand on the map, leaving the thing at `but` out of the reckoning.
    fn fits(&self, thing: &Thing, but: Option<usize>) -> Result<(), String> {
        if thing.name.is_empty() || thing.kind.is_empty() || thing.size.0 == 0 || thing.size.1 == 0
        {
            return Err("a thing needs a name, a kind and a size".into());
        }
        if let Some(door) = thing.inside {
            if !thing.solid {
                return Err(format!(
                    "{:?} has an inside, which is for a building, and isn't solid",
                    thing.name
                ));
            }
            if let Some(problem) = door.off_side(thing.size) {
                return Err(format!("{:?}'s door {problem}", thing.name));
            }
        }
        if thing.at.0 + thing.size.0 > self.cols || thing.at.1 + thing.size.1 > self.rows {
            return Err(format!("{:?} would be off the map", thing.name));
        }
        for (at, other) in self.things.iter().enumerate() {
            if Some(at) == but {
                continue;
            }
            if other.name == thing.name {
                return Err(format!("there is already a {:?}", thing.name));
            }
            if thing.solid && other.solid && other.meets(thing) {
                return Err(format!("{:?} would stand in {:?}", thing.name, other.name));
            }
        }
        Ok(())
    }

    /// Puts a thing on the map, and gives its index. Refused if its name is taken, it would be
    /// off the map, or it is solid and would share a cell with another solid thing, or it
    /// has an inside that isn't a solid building's or a door off its side.
    pub fn add_thing(&mut self, thing: Thing) -> Result<usize, String> {
        self.fits(&thing, None)?;
        self.things.push(thing);
        Ok(self.things.len() - 1)
    }

    /// Moves a thing so its top-left corner is at `to`. False, and nothing moved, if there is
    /// no such thing or it wouldn't fit there.
    pub fn move_thing(&mut self, index: usize, to: (u32, u32)) -> bool {
        let Some(thing) = self.things.get(index) else {
            return false;
        };
        let moved = Thing {
            at: to,
            ..thing.clone()
        };
        if self.fits(&moved, Some(index)).is_err() {
            return false;
        }
        self.things[index] = moved;
        true
    }

    /// Takes a thing off the map and hands it back. The things after it move up one.
    pub fn remove_thing(&mut self, index: usize) -> Option<Thing> {
        (index < self.things.len()).then(|| self.things.remove(index))
    }
}

fn size_of(ground: &Option<(u32, u32, Vec<u8>)>) -> Option<(u32, u32)> {
    ground.as_ref().map(|(cols, rows, _)| (*cols, *rows))
}

/// Reads a building's `inside` as a map document writes it, `{ "door": [side, along] }`: the
/// door, or every problem in it, each at a path below the inside's own ("" for the inside
/// itself, `door`, or a key it doesn't know) with what is wrong. Whether the door is on its
/// building's side is [`Door::off_side`]. For the map document and for anything that reads an
/// inside the same way, such as the map editor's plans.
pub fn read_inside(value: &Json) -> Result<Door, Vec<(String, String)>> {
    let Some(entry) = value.as_object() else {
        return Err(vec![(
            String::new(),
            format!("has to be an object, and is {}", value.kind()),
        )]);
    };
    let mut problems: Vec<(String, String)> = entry
        .iter()
        .filter(|(key, _)| key != "door" && key != "open" && key != "map")
        .map(|(key, _)| (key.clone(), "isn't a key an inside has".to_owned()))
        .collect();
    let Some(door) = member(entry, "door") else {
        problems.push(("door".into(), "is missing".into()));
        return Err(problems);
    };
    let parts = door.as_array().filter(|parts| parts.len() == 2);
    let side = parts
        .and_then(|parts| parts[0].as_str())
        .and_then(Side::named);
    let along = parts
        .and_then(|parts| parts[1].as_u64())
        .filter(|along| *along < u64::from(MOST_CELLS))
        .map(|along| along as u32);
    match (side, along) {
        (Some(side), Some(along)) if problems.is_empty() => match member(entry, "open") {
            None => Ok(Door {
                side,
                along,
                open: false,
            }),
            Some(value) => match value.as_bool() {
                Some(open) => Ok(Door { side, along, open }),
                None => Err(vec![(
                    "open".into(),
                    format!("has to be true or false, and is {}", value.to_text()),
                )]),
            },
        },
        (Some(_), Some(_)) => Err(problems),
        _ => {
            problems.push((
                "door".into(),
                format!(
                    "has to be a side (north, east, south or west) and how many cells along it, such as [\"south\", 1], and is {}",
                    door.to_text()
                ),
            ));
            Err(problems)
        }
    }
}

/// [`read_inside`], each problem reported at its path.
fn report_inside(report: &mut Report, path: &str, value: &Json) -> Option<Door> {
    match read_inside(value) {
        Ok(door) => Some(door),
        Err(problems) => {
            for (below, message) in problems {
                let at = if below.is_empty() {
                    path.to_owned()
                } else {
                    join(path, &below)
                };
                report.error(at, message);
            }
            None
        }
    }
}

/// Reads a map's `entrance` as a document writes it, `{ "at": [x, y], "side": "south" }`: the
/// entrance, or every problem in it, each at a path below the entrance's own ("" for itself,
/// `at`, `side`, or a key it doesn't know). Whether it can be walked is the map's to say
/// ([`Map::set_entrance`]). For the map document and the map editor's plans.
pub fn read_entrance(value: &Json) -> Result<Entrance, Vec<(String, String)>> {
    let Some(entry) = value.as_object() else {
        return Err(vec![(
            String::new(),
            format!("has to be an object, and is {}", value.kind()),
        )]);
    };
    let mut problems: Vec<(String, String)> = entry
        .iter()
        .filter(|(key, _)| key != "at" && key != "side")
        .map(|(key, _)| (key.clone(), "isn't a key an entrance has".to_owned()))
        .collect();
    let at = match member(entry, "at") {
        None => {
            problems.push(("at".into(), "is missing".into()));
            None
        }
        Some(value) => {
            let at = value
                .as_array()
                .filter(|parts| parts.len() == 2)
                .and_then(|parts| Some((parts[0].as_u64()?, parts[1].as_u64()?)))
                .filter(|&(x, y)| x < u64::from(MOST_CELLS) && y < u64::from(MOST_CELLS))
                .map(|(x, y)| (x as u32, y as u32));
            if at.is_none() {
                problems.push((
                    "at".into(),
                    format!("has to be a cell, [x, y], and is {}", value.to_text()),
                ));
            }
            at
        }
    };
    let side = match member(entry, "side") {
        None => {
            problems.push(("side".into(), "is missing".into()));
            None
        }
        Some(value) => {
            let side = value.as_str().and_then(Side::named);
            if side.is_none() {
                problems.push((
                    "side".into(),
                    format!(
                        "has to be north, east, south or west, and is {}",
                        value.to_text()
                    ),
                ));
            }
            side
        }
    };
    match (at, side) {
        (Some(at), Some(side)) if problems.is_empty() => Ok(Entrance { at, side }),
        _ => Err(problems),
    }
}

/// [`read_entrance`], each problem reported at its path.
fn report_entrance(report: &mut Report, value: &Json) -> Option<Entrance> {
    match read_entrance(value) {
        Ok(entrance) => Some(entrance),
        Err(problems) => {
            for (below, message) in problems {
                let at = if below.is_empty() {
                    "entrance".to_owned()
                } else {
                    join("entrance", &below)
                };
                report.error(at, message);
            }
            None
        }
    }
}
