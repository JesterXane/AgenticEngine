//! Side-on rooms as data (track E; `DECISIONS.md`, 2026-11-18, "Track E, side-on rooms as data"
//! and "Track E step 1, the room format").
//!
//! A room is TOML read with `engine_agent::doc`, in world units with y growing downward from the
//! room's top-left:
//! - `[room]`: `name` (a `kind/name`), `chapter`, `size = [w, h]`;
//! - `[camera]`: `bounds = [x, y, w, h]`; `[[region]]`: `area`, and optionally `priority`,
//!   `bounds`, `anchor`, `focus_weight`, `blend_time` (as `engine_core::camera::Region`);
//! - `[sound]`: `music` and `ambience` (names), both optional;
//! - `[[card]]`: `picture` (a texture name), `depth`, `at`, and optionally `scale` (1), `mirror`,
//!   `crop = [x, y, w, h]`, and the pop-up fields `hinge = [x, y]` and `folds`;
//! - `[[solid]]`: `box = [x, y, w, h]`, optional `layer` (1) and `one_way` (false); `[[ground]]`: `points`, optional
//!   `layer`; `[tiles]`: `origin`, `tile`, `rows` (`.` empty, `#` solid, `r` `f` the 45° rise and
//!   fall, `a` `b` the 1-in-2 rise's low and high tiles, `c` `d` the 1-in-2 fall's high and low, `=` a
//!   one-way solid tile);
//! - `[[entity]]`: `kind` (a `kind/name`), `at`, and any other keys as its properties, kept as read
//!   for the game's spawner;
//! - `[[trigger]]`: `name`, and one of `box`, `circle = [x, y, r]` or `polygon = [[x, y], ...]`;
//! - `[[exit]]`: `to` (a room's name), `edge` (`left`, `right`, `top`, `bottom`), `span = [from,
//!   to]` along that edge.
//!
//! Every error names its line. Each item keeps its line, for the lint and the spawners.

use engine_agent::doc::{self, Entry, Item, Table};

mod lint;
use engine_assets::Name;
pub use lint::{Finding, lint_room, lint_rooms};
mod chapter;
pub use chapter::{Chapter, camera, chapter_solids};
mod load;
mod plan;
pub use load::{Placed, Spawner, Spawners, add_cards, solids};
pub use plan::{lay_out, picture, sheet, write_room};

type Read<T> = Result<T, String>;

fn at(line: usize, message: impl std::fmt::Display) -> String {
    format!("line {line}: {message}")
}

fn number(e: &Entry, key: &str) -> Read<f64> {
    match e.item {
        Item::Int(v) => Ok(v as f64),
        Item::Float(v) if v.is_finite() => Ok(v),
        _ => Err(at(e.line, format!("{key} must be a number"))),
    }
}

fn numbers(e: &Entry, key: &str, count: usize) -> Read<Vec<f64>> {
    match &e.item {
        Item::Array(a) if !a.of_tables && a.items.len() == count => {
            a.items.iter().map(|x| number(x, key)).collect()
        }
        _ => Err(at(e.line, format!("{key} must be {count} numbers"))),
    }
}

fn pair(e: &Entry, key: &str) -> Read<(f64, f64)> {
    let v = numbers(e, key, 2)?;
    Ok((v[0], v[1]))
}

fn quad(e: &Entry, key: &str) -> Read<(f64, f64, f64, f64)> {
    let v = numbers(e, key, 4)?;
    Ok((v[0], v[1], v[2], v[3]))
}

fn whole(e: &Entry, key: &str) -> Read<i32> {
    match e.item {
        Item::Int(v) if i32::try_from(v).is_ok() => Ok(v as i32),
        _ => Err(at(e.line, format!("{key} must be a whole number"))),
    }
}

fn wholes(e: &Entry, key: &str, count: usize) -> Read<Vec<i32>> {
    match &e.item {
        Item::Array(a) if !a.of_tables && a.items.len() == count => {
            a.items.iter().map(|x| whole(x, key)).collect()
        }
        _ => Err(at(e.line, format!("{key} must be {count} whole numbers"))),
    }
}

fn text<'a>(e: &'a Entry, key: &str) -> Read<&'a str> {
    match &e.item {
        Item::Str(s) => Ok(s),
        _ => Err(at(e.line, format!("{key} must be a string"))),
    }
}

fn flag(e: &Entry, key: &str) -> Read<bool> {
    match e.item {
        Item::Bool(b) => Ok(b),
        _ => Err(at(e.line, format!("{key} must be true or false"))),
    }
}

fn name(e: &Entry, key: &str) -> Read<Name> {
    Name::new(text(e, key)?).map_err(|err| at(e.line, err))
}

/// A table's keys checked against `allowed`; `need` reads one that must be there.
struct Fields<'a> {
    table: &'a Table,
    what: &'a str,
    line: usize,
}

impl<'a> Fields<'a> {
    fn new(table: &'a Table, what: &'a str, line: usize, allowed: &[&str]) -> Read<Fields<'a>> {
        if let Some((key, e)) = table.iter().find(|(k, _)| !allowed.contains(k)) {
            return Err(at(e.line, format!("{what} has no key `{key}`")));
        }
        Ok(Fields { table, what, line })
    }

    fn need(&self, key: &str) -> Read<&'a Entry> {
        self.table
            .get(key)
            .ok_or_else(|| at(self.line, format!("{} needs `{key}`", self.what)))
    }

    fn may(&self, key: &str) -> Option<&'a Entry> {
        self.table.get(key)
    }
}

/// The tables of an array of tables `key` in `root`, each with its line.
fn tables<'a>(root: &'a Table, key: &str) -> Read<Vec<(&'a Table, usize)>> {
    match root.get(key).map(|e| (&e.item, e.line)) {
        None => Ok(Vec::new()),
        Some((Item::Array(a), _)) if a.of_tables => a
            .items
            .iter()
            .map(|e| match &e.item {
                Item::Table(t) => Ok((t, e.line)),
                _ => Err(at(e.line, format!("`{key}` must be [[{key}]] tables"))),
            })
            .collect(),
        Some((_, line)) => Err(at(line, format!("`{key}` must be [[{key}]] tables"))),
    }
}

fn table<'a>(root: &'a Table, key: &str) -> Read<Option<(&'a Table, usize)>> {
    match root.get(key) {
        None => Ok(None),
        Some(e) => match &e.item {
            Item::Table(t) => Ok(Some((t, e.line))),
            _ => Err(at(e.line, format!("`{key}` must be a [{key}] table"))),
        },
    }
}

/// A camera region (as `engine_core::camera::Region`).
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    pub area: (f64, f64, f64, f64),
    pub priority: i32,
    pub bounds: Option<(f64, f64, f64, f64)>,
    pub anchor: Option<(f64, f64)>,
    pub focus_weight: f64,
    pub blend_time: f64,
    pub line: usize,
}

/// The room's music and ambience, by name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sound {
    pub music: Option<String>,
    pub ambience: Option<String>,
}

/// A picture standing on a depth layer.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub picture: Name,
    pub depth: f64,
    pub at: (f64, f64),
    pub scale: f64,
    pub mirror: bool,
    pub crop: Option<(f64, f64, f64, f64)>,
    /// The base point it stands on, for the paper kit's folding.
    pub hinge: Option<(f64, f64)>,
    /// Whether it folds up into view.
    pub folds: bool,
    /// Its scene layer, when given, in place of the depth's (track E step 5).
    pub layer: Option<i32>,
    /// Its size in world units, when given, in place of its crop times `scale`: it stretches.
    pub size: Option<(f64, f64)>,
    /// Its tint, linear RGBA; white when not given.
    pub tint: Option<[f64; 4]>,
    /// Its anchor, fractions of the card, when given: the node sits at `at`, the sprite anchored
    /// there exactly (track E step 5).
    pub anchor: Option<(f64, f64)>,
    pub line: usize,
}

/// A solid box, in whole units.
#[derive(Clone, Debug, PartialEq)]
pub struct Solid {
    pub rect: (i32, i32, i32, i32),
    pub layer: u32,
    /// Solid from above only (track B2b; `one_way = true`).
    pub one_way: bool,
    pub line: usize,
}

/// A ground line through whole-unit points, left to right.
#[derive(Clone, Debug, PartialEq)]
pub struct Ground {
    pub points: Vec<(i32, i32)>,
    pub layer: u32,
    pub line: usize,
}

/// A tile grid: rows top first, each a character a tile (see the crate's notes).
#[derive(Clone, Debug, PartialEq)]
pub struct Tiles {
    pub origin: (i32, i32),
    pub tile: (i32, i32),
    pub rows: Vec<String>,
    pub line: usize,
}

/// Something the game spawns: its kind, where, and its other keys as read.
#[derive(Clone, Debug, PartialEq)]
pub struct Entity {
    pub kind: Name,
    pub at: (f64, f64),
    pub props: Props,
    pub line: usize,
}

/// An entity's properties: every key but `kind` and `at`, as read, in key order.
#[derive(Clone, Debug, PartialEq)]
pub struct Props(pub Vec<(String, Entry)>);

impl Props {
    /// The property `key`, if given.
    pub fn get(&self, key: &str) -> Option<&Entry> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, e)| e)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &Entry)> {
        self.0.iter().map(|(k, e)| (k.as_str(), e))
    }
}

/// A trigger's area.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Box { x: f64, y: f64, w: f64, h: f64 },
    Circle { x: f64, y: f64, r: f64 },
    Polygon(Vec<(f64, f64)>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Trigger {
    pub name: String,
    pub shape: Shape,
    pub line: usize,
}

/// A room edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

/// A way to a neighbouring room: along `edge`, from `span.0` to `span.1`.
#[derive(Clone, Debug, PartialEq)]
pub struct Exit {
    pub to: Name,
    pub edge: Edge,
    pub span: (f64, f64),
    pub line: usize,
}

/// A named part of a room, for the ways between them (track D step 2; `DECISIONS.md`, 2026-11-19,
/// "Track D step 2, areas and ways").
#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    pub name: String,
    pub rect: (f64, f64, f64, f64),
    pub line: usize,
}

/// Where a way leads: an area, or an exit by the room it leads to (`exit:<room>`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WayEnd {
    Area(String),
    Exit(String),
}

/// A way from an area to an area or an exit: the moves it needs, and the moves held by the time
/// it is reached.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    pub from: String,
    pub to: WayEnd,
    pub needs: Vec<String>,
    pub with: Vec<String>,
    /// Accepted as crossed only by a held jump (track D step 3, `DECISIONS.md`, 2026-11-19, "Track D
    /// step 3, lanternfold's checks"): the checker doesn't report it held-only.
    pub held: bool,
    pub line: usize,
}

/// A side-on room, as read.
#[derive(Clone, Debug, PartialEq)]
pub struct Room {
    pub name: Name,
    pub chapter: String,
    pub size: (f64, f64),
    pub camera: Option<(f64, f64, f64, f64)>,
    pub regions: Vec<Region>,
    pub sound: Sound,
    pub cards: Vec<Card>,
    pub solids: Vec<Solid>,
    pub grounds: Vec<Ground>,
    pub tiles: Option<Tiles>,
    pub entities: Vec<Entity>,
    pub triggers: Vec<Trigger>,
    pub exits: Vec<Exit>,
    pub areas: Vec<Area>,
    pub ways: Vec<Way>,
}

const SECTIONS: [&str; 13] = [
    "room", "camera", "region", "sound", "card", "solid", "ground", "tiles", "entity", "trigger",
    "exit", "area", "way",
];

/// The characters a tile row may hold.
pub const TILE_CHARS: &str = ".#rfabcd=";

impl Room {
    /// Reads a room. Errors name their line.
    pub fn read(source: &str) -> Result<Room, String> {
        let root = doc::parse(source).map_err(|e| e.to_string())?;
        if let Some((key, e)) = root.iter().find(|(k, _)| !SECTIONS.contains(k)) {
            return Err(at(e.line, format!("a room has no section `{key}`")));
        }
        let (head, line) = table(&root, "room")?.ok_or("a room needs a [room] table")?;
        let f = Fields::new(head, "[room]", line, &["name", "chapter", "size"])?;
        let name_ = name(f.need("name")?, "name")?;
        let chapter = text(f.need("chapter")?, "chapter")?.to_string();
        let size = pair(f.need("size")?, "size")?;

        let camera = match table(&root, "camera")? {
            Some((t, line)) => {
                let f = Fields::new(t, "[camera]", line, &["bounds"])?;
                Some(quad(f.need("bounds")?, "bounds")?)
            }
            None => None,
        };
        let mut regions = Vec::new();
        for (t, line) in tables(&root, "region")? {
            let f = Fields::new(
                t,
                "a region",
                line,
                &[
                    "area",
                    "priority",
                    "bounds",
                    "anchor",
                    "focus_weight",
                    "blend_time",
                ],
            )?;
            regions.push(Region {
                area: quad(f.need("area")?, "area")?,
                priority: f
                    .may("priority")
                    .map(|e| whole(e, "priority"))
                    .transpose()?
                    .unwrap_or(0),
                bounds: f.may("bounds").map(|e| quad(e, "bounds")).transpose()?,
                anchor: f.may("anchor").map(|e| pair(e, "anchor")).transpose()?,
                focus_weight: f
                    .may("focus_weight")
                    .map(|e| number(e, "focus_weight"))
                    .transpose()?
                    .unwrap_or(0.0),
                blend_time: f
                    .may("blend_time")
                    .map(|e| number(e, "blend_time"))
                    .transpose()?
                    .unwrap_or(0.0),
                line,
            });
        }
        let sound = match table(&root, "sound")? {
            Some((t, line)) => {
                let f = Fields::new(t, "[sound]", line, &["music", "ambience"])?;
                Sound {
                    music: f
                        .may("music")
                        .map(|e| name(e, "music").map(|n| n.as_str().to_string()))
                        .transpose()?,
                    ambience: f
                        .may("ambience")
                        .map(|e| name(e, "ambience").map(|n| n.as_str().to_string()))
                        .transpose()?,
                }
            }
            None => Sound::default(),
        };
        let mut cards = Vec::new();
        for (t, line) in tables(&root, "card")? {
            let f = Fields::new(
                t,
                "a card",
                line,
                &[
                    "picture", "depth", "at", "scale", "mirror", "crop", "hinge", "folds", "layer",
                    "anchor", "size", "tint",
                ],
            )?;
            cards.push(Card {
                picture: name(f.need("picture")?, "picture")?,
                depth: number(f.need("depth")?, "depth")?,
                at: pair(f.need("at")?, "at")?,
                scale: f
                    .may("scale")
                    .map(|e| number(e, "scale"))
                    .transpose()?
                    .unwrap_or(1.0),
                mirror: f
                    .may("mirror")
                    .map(|e| flag(e, "mirror"))
                    .transpose()?
                    .unwrap_or(false),
                crop: f.may("crop").map(|e| quad(e, "crop")).transpose()?,
                hinge: f.may("hinge").map(|e| pair(e, "hinge")).transpose()?,
                folds: f
                    .may("folds")
                    .map(|e| flag(e, "folds"))
                    .transpose()?
                    .unwrap_or(false),
                layer: f.may("layer").map(|e| whole(e, "layer")).transpose()?,
                size: f.may("size").map(|e| pair(e, "size")).transpose()?,
                anchor: f.may("anchor").map(|e| pair(e, "anchor")).transpose()?,
                tint: f
                    .may("tint")
                    .map(|e| numbers(e, "tint", 4).map(|v| [v[0], v[1], v[2], v[3]]))
                    .transpose()?,
                line,
            });
        }
        let layer = |f: &Fields| -> Read<u32> {
            match f.may("layer") {
                None => Ok(1),
                Some(e) => match e.item {
                    Item::Int(v) if (0..=u32::MAX as i64).contains(&v) => Ok(v as u32),
                    _ => Err(at(e.line, "layer must be a whole number of 0 or more")),
                },
            }
        };
        let mut solids = Vec::new();
        for (t, line) in tables(&root, "solid")? {
            let f = Fields::new(t, "a solid", line, &["box", "layer", "one_way"])?;
            let b = wholes(f.need("box")?, "box", 4)?;
            solids.push(Solid {
                rect: (b[0], b[1], b[2], b[3]),
                layer: layer(&f)?,
                one_way: f
                    .may("one_way")
                    .map(|e| flag(e, "one_way"))
                    .transpose()?
                    .unwrap_or(false),
                line,
            });
        }
        let mut grounds = Vec::new();
        for (t, line) in tables(&root, "ground")? {
            let f = Fields::new(t, "a ground line", line, &["points", "layer"])?;
            let e = f.need("points")?;
            let points = match &e.item {
                Item::Array(a) if !a.of_tables && a.items.len() >= 2 => a
                    .items
                    .iter()
                    .map(|p| wholes(p, "points", 2).map(|v| (v[0], v[1])))
                    .collect::<Read<Vec<_>>>()?,
                _ => return Err(at(e.line, "points must be two or more [x, y] pairs")),
            };
            if points.windows(2).any(|w| w[1].0 <= w[0].0) {
                return Err(at(e.line, "a ground line's points go left to right"));
            }
            grounds.push(Ground {
                points,
                layer: layer(&f)?,
                line,
            });
        }
        let tiles = match table(&root, "tiles")? {
            Some((t, line)) => {
                let f = Fields::new(t, "[tiles]", line, &["origin", "tile", "rows"])?;
                let o = wholes(f.need("origin")?, "origin", 2)?;
                let s = wholes(f.need("tile")?, "tile", 2)?;
                let e = f.need("rows")?;
                let rows: Vec<String> = match &e.item {
                    Item::Array(a) if !a.of_tables => a
                        .items
                        .iter()
                        .map(|r| text(r, "rows").map(str::to_string))
                        .collect::<Read<_>>()?,
                    _ => return Err(at(e.line, "rows must be strings")),
                };
                if let Some(c) = rows
                    .iter()
                    .flat_map(|r| r.chars())
                    .find(|c| !TILE_CHARS.contains(*c))
                {
                    return Err(at(
                        e.line,
                        format!("a tile row holds `{c}`, not one of `{TILE_CHARS}`"),
                    ));
                }
                if rows.windows(2).any(|w| w[0].len() != w[1].len()) {
                    return Err(at(e.line, "tile rows must be the same length"));
                }
                Some(Tiles {
                    origin: (o[0], o[1]),
                    tile: (s[0], s[1]),
                    rows,
                    line,
                })
            }
            None => None,
        };
        let mut entities = Vec::new();
        for (t, line) in tables(&root, "entity")? {
            let kind = t
                .get("kind")
                .ok_or_else(|| at(line, "an entity needs `kind`"))?;
            let place = t
                .get("at")
                .ok_or_else(|| at(line, "an entity needs `at`"))?;
            let props = Props(
                t.iter()
                    .filter(|(k, _)| *k != "kind" && *k != "at")
                    .map(|(k, e)| (k.to_string(), e.clone()))
                    .collect(),
            );
            entities.push(Entity {
                kind: name(kind, "kind")?,
                at: pair(place, "at")?,
                props,
                line,
            });
        }
        let mut triggers = Vec::new();
        for (t, line) in tables(&root, "trigger")? {
            let f = Fields::new(t, "a trigger", line, &["name", "box", "circle", "polygon"])?;
            let shape = match (f.may("box"), f.may("circle"), f.may("polygon")) {
                (Some(e), None, None) => {
                    let (x, y, w, h) = quad(e, "box")?;
                    Shape::Box { x, y, w, h }
                }
                (None, Some(e), None) => {
                    let v = numbers(e, "circle", 3)?;
                    Shape::Circle {
                        x: v[0],
                        y: v[1],
                        r: v[2],
                    }
                }
                (None, None, Some(e)) => match &e.item {
                    Item::Array(a) if !a.of_tables && a.items.len() >= 3 => Shape::Polygon(
                        a.items
                            .iter()
                            .map(|p| pair(p, "polygon"))
                            .collect::<Read<_>>()?,
                    ),
                    _ => return Err(at(e.line, "polygon must be three or more [x, y] pairs")),
                },
                _ => {
                    return Err(at(
                        line,
                        "a trigger needs one of `box`, `circle` or `polygon`",
                    ));
                }
            };
            triggers.push(Trigger {
                name: text(f.need("name")?, "name")?.to_string(),
                shape,
                line,
            });
        }
        let mut exits = Vec::new();
        for (t, line) in tables(&root, "exit")? {
            let f = Fields::new(t, "an exit", line, &["to", "edge", "span"])?;
            let e = f.need("edge")?;
            let edge = match text(e, "edge")? {
                "left" => Edge::Left,
                "right" => Edge::Right,
                "top" => Edge::Top,
                "bottom" => Edge::Bottom,
                other => {
                    return Err(at(
                        e.line,
                        format!("edge `{other}` isn't one of left, right, top, bottom"),
                    ));
                }
            };
            exits.push(Exit {
                to: name(f.need("to")?, "to")?,
                edge,
                span: pair(f.need("span")?, "span")?,
                line,
            });
        }
        let mut areas = Vec::new();
        for (t, line) in tables(&root, "area")? {
            let f = Fields::new(t, "an area", line, &["name", "box"])?;
            areas.push(Area {
                name: text(f.need("name")?, "name")?.to_string(),
                rect: quad(f.need("box")?, "box")?,
                line,
            });
        }
        let mut ways = Vec::new();
        for (t, line) in tables(&root, "way")? {
            let f = Fields::new(t, "a way", line, &["from", "to", "needs", "with", "held"])?;
            let to_entry = f.need("to")?;
            let to = text(to_entry, "to")?;
            let to = match to.strip_prefix("exit:") {
                Some(room) => {
                    Name::new(room).map_err(|e| at(to_entry.line, format!("`to`: {e}")))?;
                    WayEnd::Exit(room.to_string())
                }
                None => WayEnd::Area(to.to_string()),
            };
            let list = |key: &str| -> Read<Vec<String>> {
                match f.may(key) {
                    None => Ok(Vec::new()),
                    Some(e) => match &e.item {
                        Item::Array(a) if !a.of_tables => a
                            .items
                            .iter()
                            .map(|m| match &m.item {
                                Item::Str(s) => Ok(s.clone()),
                                _ => Err(at(e.line, format!("`{key}` must be move names"))),
                            })
                            .collect(),
                        _ => Err(at(e.line, format!("`{key}` must be move names"))),
                    },
                }
            };
            ways.push(Way {
                from: text(f.need("from")?, "from")?.to_string(),
                to,
                needs: list("needs")?,
                with: list("with")?,
                held: match f.may("held") {
                    Some(e) => flag(e, "held")?,
                    None => false,
                },
                line,
            });
        }
        Ok(Room {
            name: name_,
            chapter,
            size,
            camera,
            regions,
            sound,
            cards,
            solids,
            grounds,
            tiles,
            entities,
            triggers,
            exits,
            areas,
            ways,
        })
    }
}
