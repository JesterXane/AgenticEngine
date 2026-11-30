//! The paper and pop-up kit (track F; `DECISIONS.md`, 2026-11-30, "Track F, the paper and pop-up
//! kit" and "Track F: the plan"): the look the storybook family is built on, moved out of
//! bar-test's and lanternfold's game code.
//!
//! Step 1, the pop-up primitive: a [`Piece`] of paper hinged at its box that stands up from its
//! foot, swings down about a hinge at either end, slides, or opens like a page, along a [`Curve`]
//! that springs past and settles (lanternfold's `pop`, the default overshoot by the owner's
//! answer) or eases; it may tremble. [`Piece::pose`] is lanternfold's arithmetic, operation for
//! operation, so its frames stay identical. A piece is one `[[piece]]` TOML entry
//! ([`read_pieces`]).

use engine_agent::doc::{self, Entry, Item, Table};
use engine_core::math::sin;
use engine_core::transform::Transform;

pub mod art;
pub mod book;
pub mod fold;

/// How far up a piece is drawn for how far up it is (both 0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    /// An ease-out-back with this strength: springs past full and settles. [`Curve::POP`] is
    /// lanternfold's, about 8 % past.
    Pop(f64),
    /// A smoothstep: eased in and out, no overshoot (lanternfold's doors).
    Smooth,
}

impl Curve {
    /// lanternfold's spring: an ease-out-back of strength 1.4, about 8 % past.
    pub const POP: Curve = Curve::Pop(1.4);

    /// The drawn amount for `up`, clamped to 0 to 1 first.
    pub fn at(self, up: f64) -> f64 {
        let t = up.clamp(0.0, 1.0);
        match self {
            Curve::Pop(s) => {
                let u = t - 1.0;
                1.0 + u * u * ((s + 1.0) * u + s)
            }
            Curve::Smooth => t * t * (3.0 - 2.0 * t),
        }
    }
}

/// How a piece moves as it comes up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    /// Stands up from its foot (its box's bottom), drawn from its bottom left corner; folded, a
    /// sliver of [`FLAT`] is left.
    Stand,
    /// Upright at its hinge and swinging down flat: `1` hinged at its box's left end, `-1` at its
    /// right (drawn mirrored, out to the left).
    Swing(i8),
    /// Slides by this offset from its box's bottom left corner.
    Slide(f64, f64),
    /// Opens like a page hinged at its left edge, to a tenth of its width.
    Page,
}

/// The least a standing piece is drawn, folded: a sliver (lanternfold's `FOLD_FLAT`).
pub const FLAT: f64 = 0.02;
/// A tremble: its swing in radians and its rate in radians a second (lanternfold's folds).
pub const TREMBLE: (f64, f64) = (0.025, 52.0);

/// A piece of pop-up paper: its box once up (x, y, width, height; y down), its motion, its curve,
/// and whether it trembles when asked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub rect: (f64, f64, f64, f64),
    pub motion: Motion,
    pub curve: Curve,
    pub tremble: bool,
}

impl Piece {
    pub fn new(rect: (f64, f64, f64, f64), motion: Motion, curve: Curve) -> Piece {
        Piece {
            rect,
            motion,
            curve,
            tremble: false,
        }
    }

    /// The same piece, trembling when [`Piece::pose`] is asked to.
    pub fn trembles(mut self) -> Piece {
        self.tremble = true;
        self
    }

    /// Its card's transform when `up` of the way up (0 to 1): `trembling` shakes it, if it
    /// trembles, by [`TREMBLE`] at `time` seconds.
    pub fn pose(&self, up: f64, trembling: bool, time: f64) -> Transform {
        let (x, y, w, h) = self.rect;
        let shown = self.curve.at(up);
        let tremble = if self.tremble && trembling {
            sin(time * TREMBLE.1) * TREMBLE.0
        } else {
            0.0
        };
        match self.motion {
            Motion::Stand => {
                let mut at = Transform::at(x, y + h);
                at.scale = (1.0, shown.max(FLAT));
                at.rotation = tremble;
                at
            }
            Motion::Swing(side) => {
                let side = f64::from(side);
                let hinge = if side > 0.0 { x } else { x + w };
                let mut at = Transform::at(hinge, y + h);
                at.scale = (side, 1.0);
                at.rotation = -side * std::f64::consts::FRAC_PI_2 * (1.0 - shown) + tremble;
                at
            }
            Motion::Slide(dx, dy) => {
                let mut at = Transform::at(x + dx * shown, y + h + dy * shown);
                at.rotation = tremble;
                at
            }
            Motion::Page => {
                let mut at = Transform::at(x, y + h);
                at.scale = (1.0 - 0.9 * shown, 1.0);
                at
            }
        }
    }
}

fn at(line: usize, message: impl std::fmt::Display) -> String {
    format!("line {line}: {message}")
}

fn number(e: &Entry, key: &str) -> Result<f64, String> {
    match e.item {
        Item::Int(v) => Ok(v as f64),
        Item::Float(v) => Ok(v),
        _ => Err(at(e.line, format!("{key} must be a number"))),
    }
}

fn numbers(e: &Entry, key: &str, n: usize) -> Result<Vec<f64>, String> {
    match &e.item {
        Item::Array(a) if a.items.len() == n => a.items.iter().map(|x| number(x, key)).collect(),
        _ => Err(at(e.line, format!("{key} must be {n} numbers"))),
    }
}

fn text<'a>(e: &'a Entry, key: &str) -> Result<&'a str, String> {
    match &e.item {
        Item::Str(s) => Ok(s),
        _ => Err(at(e.line, format!("{key} must be a string"))),
    }
}

fn piece(t: &Table, line: usize) -> Result<Piece, String> {
    const KEYS: [&str; 6] = ["box", "motion", "hinge", "by", "curve", "tremble"];
    if let Some((k, e)) = t.iter().find(|(k, _)| !KEYS.contains(k)) {
        return Err(at(e.line, format!("a piece has no key `{k}`")));
    }
    let need = |k: &str| {
        t.get(k)
            .ok_or_else(|| at(line, format!("a piece needs `{k}`")))
    };
    let b = numbers(need("box")?, "box", 4)?;
    let m = need("motion")?;
    let motion = match text(m, "motion")? {
        "stand" => Motion::Stand,
        "swing" => match t.get("hinge").map(|e| text(e, "hinge")).transpose()? {
            None | Some("left") => Motion::Swing(1),
            Some("right") => Motion::Swing(-1),
            Some(other) => return Err(at(line, format!("hinge `{other}` is not left or right"))),
        },
        "slide" => {
            let by = numbers(need("by")?, "by", 2)?;
            Motion::Slide(by[0], by[1])
        }
        "page" => Motion::Page,
        other => {
            return Err(at(
                m.line,
                format!("motion `{other}` is not stand, swing, slide or page"),
            ));
        }
    };
    let curve = match t.get("curve").map(|e| text(e, "curve")).transpose()? {
        None | Some("pop") => Curve::POP,
        Some("smooth") => Curve::Smooth,
        Some(other) => return Err(at(line, format!("curve `{other}` is not pop or smooth"))),
    };
    let tremble = match t.get("tremble").map(|e| &e.item) {
        None => false,
        Some(Item::Bool(v)) => *v,
        Some(_) => return Err(at(line, "tremble must be true or false")),
    };
    Ok(Piece {
        rect: (b[0], b[1], b[2], b[3]),
        motion,
        curve,
        tremble,
    })
}

/// Reads `[[piece]]` entries: `box = [x, y, w, h]`, `motion` (`stand`, `swing` with `hinge` left
/// or right, `slide` with `by = [dx, dy]`, or `page`), optional `curve` (`pop`, the default, or
/// `smooth`) and `tremble` (false). Errors name their line.
pub fn read_pieces(source: &str) -> Result<Vec<Piece>, String> {
    let root = doc::parse(source).map_err(|e| format!("{e:?}"))?;
    let Some(entry) = root.get("piece") else {
        return Ok(Vec::new());
    };
    match &entry.item {
        Item::Array(a) if a.of_tables => a
            .items
            .iter()
            .map(|e| match &e.item {
                Item::Table(t) => piece(t, e.line),
                _ => Err(at(e.line, "a piece must be a table")),
            })
            .collect(),
        _ => Err(at(entry.line, "`piece` must be [[piece]] tables")),
    }
}
