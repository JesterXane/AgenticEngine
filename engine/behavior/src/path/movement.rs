//! A creature's movement profile, its `[movement]` table (`DECISIONS.md`, 2026-11-18, "Track I
//! step 1, the navigation graph"): a TOML table beside its combat file, read with the same reader
//! (`engine_agent::doc`). The navigation graph builds a link only where this profile can make it.

use engine_agent::doc::{self, Entry, Item};
use engine_core::math::sqrt;

/// One way a creature can move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveKind {
    Walk,
    Jump,
    Fly,
    Cling,
    Burrow,
}

impl MoveKind {
    fn named(name: &str) -> Option<MoveKind> {
        Some(match name {
            "walk" => MoveKind::Walk,
            "jump" => MoveKind::Jump,
            "fly" => MoveKind::Fly,
            "cling" => MoveKind::Cling,
            "burrow" => MoveKind::Burrow,
            _ => return None,
        })
    }
}

/// How a creature moves, in world units and seconds; y grows downward.
#[derive(Clone, Debug, PartialEq)]
pub struct MoveProfile {
    /// Walk speed, units a second; also its speed climbing, flying and burrowing.
    pub walk: f64,
    /// How high a jump rises, in units.
    pub jump_height: f64,
    /// How fast a jump or a fall moves across, units a second.
    pub jump_speed: f64,
    /// Units a second, each second.
    pub gravity: f64,
    /// The fastest it falls, units a second.
    pub max_fall: f64,
    /// Its box, width and height, in whole units; its feet are the bottom middle.
    pub size: (i32, i32),
    /// The ways it can move, in the file's order.
    pub kinds: Vec<MoveKind>,
}

const KEYS: [&str; 7] = [
    "walk",
    "jump_height",
    "jump_speed",
    "gravity",
    "max_fall",
    "size",
    "kinds",
];

impl MoveProfile {
    /// The profile in `text`'s `[movement]` table; other tables in the file are left alone. An
    /// error names the key at fault and its line.
    pub fn read(text: &str) -> Result<MoveProfile, String> {
        let root = doc::parse(text).map_err(|e| e.to_string())?;
        let table = match root.get("movement").map(|e| &e.item) {
            Some(Item::Table(t)) => t,
            Some(_) => return Err("movement must be a table".into()),
            None => return Err("there is no [movement] table".into()),
        };
        if let Some((key, entry)) = table.iter().find(|(k, _)| !KEYS.contains(k)) {
            return Err(at(entry, format!("[movement] has no key `{key}`")));
        }
        let get = |key: &str| -> Result<&Entry, String> {
            table
                .get(key)
                .ok_or_else(|| format!("[movement] needs `{key}`"))
        };
        let positive = |key: &str| -> Result<f64, String> {
            let e = get(key)?;
            let v = number(e, key)?;
            if v > 0.0 {
                Ok(v)
            } else {
                Err(at(e, format!("{key} must be above 0")))
            }
        };
        let at_least_zero = |key: &str| -> Result<f64, String> {
            let e = get(key)?;
            let v = number(e, key)?;
            if v >= 0.0 {
                Ok(v)
            } else {
                Err(at(e, format!("{key} must be 0 or more")))
            }
        };
        let walk = positive("walk")?;
        let jump_height = at_least_zero("jump_height")?;
        let jump_speed = at_least_zero("jump_speed")?;
        let gravity = positive("gravity")?;
        let max_fall = positive("max_fall")?;
        let size = size(get("size")?)?;
        let kinds = kinds(get("kinds")?)?;
        Ok(MoveProfile {
            walk,
            jump_height,
            jump_speed,
            gravity,
            max_fall,
            size,
            kinds,
        })
    }

    /// Whether it can move `kind`.
    pub fn can(&self, kind: MoveKind) -> bool {
        self.kinds.contains(&kind)
    }

    /// A jump's upward speed at take-off, units a second.
    pub fn jump_launch(&self) -> f64 {
        sqrt(2.0 * self.gravity * self.jump_height)
    }

    /// The fastest it ever moves, units a second: walking, or across and up or down in the air.
    pub fn top_speed(&self) -> f64 {
        let up_down = self.jump_launch().max(self.max_fall);
        self.walk
            .max(sqrt(self.jump_speed * self.jump_speed + up_down * up_down))
    }
}

fn at(entry: &Entry, message: impl std::fmt::Display) -> String {
    format!("line {}: {message}", entry.line)
}

fn number(entry: &Entry, key: &str) -> Result<f64, String> {
    match entry.item {
        Item::Int(v) => Ok(v as f64),
        Item::Float(v) if v.is_finite() => Ok(v),
        _ => Err(at(entry, format!("{key} must be a number"))),
    }
}

fn size(entry: &Entry) -> Result<(i32, i32), String> {
    let bad = || at(entry, "size must be two whole numbers of 1 or more");
    let Item::Array(a) = &entry.item else {
        return Err(bad());
    };
    let sides: Vec<i32> = a
        .items
        .iter()
        .map(|e| match e.item {
            Item::Int(v) if (1..=i32::MAX as i64).contains(&v) => Ok(v as i32),
            _ => Err(bad()),
        })
        .collect::<Result<_, _>>()?;
    match sides[..] {
        [w, h] => Ok((w, h)),
        _ => Err(bad()),
    }
}

fn kinds(entry: &Entry) -> Result<Vec<MoveKind>, String> {
    let Item::Array(a) = &entry.item else {
        return Err(at(entry, "kinds must be an array of names"));
    };
    let mut out = Vec::new();
    for e in &a.items {
        let Item::Str(name) = &e.item else {
            return Err(at(e, "kinds must be an array of names"));
        };
        let kind = MoveKind::named(name).ok_or_else(|| {
            at(
                e,
                format!("`{name}` isn't a movement kind (walk, jump, fly, cling, burrow)"),
            )
        })?;
        if !out.contains(&kind) {
            out.push(kind);
        }
    }
    Ok(out)
}
