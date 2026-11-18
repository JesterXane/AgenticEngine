//! Hit and hurt shapes (track H step 1). The builder's own, within the owner's choices: shapes are
//! numbers in their bone's or figure's units, posed in f64 and rounded to whole world units; a box
//! turned or sheared by its bone becomes a polygon; a circle scales by the larger of its bone's
//! axis scales; a polygon that rounding leaves no longer convex falls back to its bounds; a shape
//! with a clip window is on only while that clip plays one of its frames; posed shapes come in
//! file order, the bone shapes before the frame lists.

use engine_agent::doc::{self, Array, Entry, Item, Table};
use engine_core::transform::Affine;
use engine_core::vec::IVec2;
use engine_physics::{Aabb, Circle, ConvexPolygon, TriggerShape};

/// A game's layer list: each name a bit, in order (at most 32).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layers {
    names: Vec<String>,
}

impl Layers {
    /// The layers `names`, the first bit 1, the next 2 and so on. An error for a name given twice,
    /// an empty name or more than 32.
    pub fn new(names: &[&str]) -> Result<Layers, String> {
        if names.len() > 32 {
            return Err(format!("at most 32 layers, not {}", names.len()));
        }
        for (i, name) in names.iter().enumerate() {
            if name.is_empty() {
                return Err("a layer needs a name".into());
            }
            if names[..i].contains(name) {
                return Err(format!("the layer {name:?} is named twice"));
            }
        }
        Ok(Layers {
            names: names.iter().map(|n| n.to_string()).collect(),
        })
    }

    /// The bit of the layer `name`.
    pub fn bit(&self, name: &str) -> Option<u32> {
        self.names.iter().position(|n| n == name).map(|i| 1u32 << i)
    }

    /// The bits of the layers `names`; an error naming the first unknown one.
    pub fn mask(&self, names: &[&str]) -> Result<u32, String> {
        names.iter().try_fold(0, |mask, name| {
            self.bit(name)
                .map(|bit| mask | bit)
                .ok_or_else(|| format!("no layer named {name:?}"))
        })
    }
}

/// What a shape does: a hit hurts the layers in its mask; a hurt is on one layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Hit { mask: u32 },
    Hurt { layer: u32 },
}

/// A shape in its bone's or figure's units.
#[derive(Clone, Debug, PartialEq)]
pub enum Geometry {
    /// Its corner and size.
    Box {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    },
    Circle {
        x: f64,
        y: f64,
        r: f64,
    },
    /// Its corners, convex, in either winding.
    Polygon(Vec<(f64, f64)>),
}

/// The frames of a clip a shape is on during, first to last.
#[derive(Clone, Debug, PartialEq)]
struct Window {
    clip: String,
    first: usize,
    last: usize,
}

/// What a hit does to a target it meets (track H step 2; `DECISIONS.md`, 2026-11-18, "Track H
/// step 2: knock-back, hit-stop and the file keys"). All 0 by default.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HitEffect {
    /// Quarter lanterns.
    pub damage: u32,
    /// Velocity set at once, `[away, up]` in units a second (the wanderer's hurt hop).
    pub impulse: (f64, f64),
    /// A speed away, units a second, dying off by a drag (per second) while stunned (the beetle's
    /// stun push): `[speed, drag]`.
    pub push: (f64, f64),
    /// Seconds stunned.
    pub stun: f64,
    /// The world's hit-stop: `[seconds, time scale]` on the game's `ScaledClock`.
    pub hitstop: (f64, f64),
}

/// A figure as a target: its health (quarter lanterns) and safe time after damage (seconds).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TargetSpec {
    pub health: u32,
    pub safe: f64,
}

/// How a creature answers hits (track H step 4; `DECISIONS.md`, 2026-11-18, "Track H step 4,
/// creature responses"), from its file's `[responses]`: a fixed set of keys the kit enforces.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Responses {
    /// Damage lands only while it's stunned (when the hit arrives; a hit's own stun doesn't count).
    pub only_hurt_while_stunned: bool,
    /// Its own hits and areas don't land while it's stunned.
    pub harmless_while_stunned: bool,
    /// Only these hits' and areas' stun (and push) apply; none: any's; empty: none's.
    pub stunned_by: Option<Vec<String>>,
    /// Hits and areas it ignores entirely, by name.
    pub immune_to: Vec<String>,
}

/// The `[responses]` table.
fn responses(entry: &Entry) -> Read<Responses> {
    let Item::Table(t) = &entry.item else {
        return Err(at(entry, "responses must be a table"));
    };
    only(
        t,
        &[
            "only_hurt_while_stunned",
            "harmless_while_stunned",
            "stunned_by",
            "immune_to",
        ],
    )?;
    let flag = |key: &str| -> Read<bool> {
        match t.get(key) {
            None => Ok(false),
            Some(e) => match e.item {
                Item::Bool(b) => Ok(b),
                _ => Err(at(e, format!("{key} must be true or false"))),
            },
        }
    };
    let names = |key: &str| -> Read<Option<Vec<String>>> {
        t.get(key)
            .map(|e| {
                let Item::Array(a) = &e.item else {
                    return Err(at(e, format!("{key} must be an array of names")));
                };
                a.items
                    .iter()
                    .map(|n| string(n, key).map(str::to_string))
                    .collect::<Read<Vec<String>>>()
            })
            .transpose()
    };
    Ok(Responses {
        only_hurt_while_stunned: flag("only_hurt_while_stunned")?,
        harmless_while_stunned: flag("harmless_while_stunned")?,
        stunned_by: names("stunned_by")?,
        immune_to: names("immune_to")?.unwrap_or_default(),
    })
}

/// A shape riding a bone, or the figure's root when it names none.
#[derive(Clone, Debug, PartialEq)]
struct BoneShape {
    name: String,
    bone: Option<String>,
    role: Role,
    effect: Option<HitEffect>,
    geometry: Geometry,
    window: Option<Window>,
}

/// A shape listed for one frame of a clip, in the figure's space.
#[derive(Clone, Debug, PartialEq)]
struct FrameShape {
    clip: String,
    index: usize,
    name: String,
    role: Role,
    effect: Option<HitEffect>,
    geometry: Geometry,
}

/// A figure's hit and hurt shapes, as its file gives them, and its part as a target.
#[derive(Clone, Debug, PartialEq)]
pub struct CombatShapes {
    bones: Vec<BoneShape>,
    frames: Vec<FrameShape>,
    target: Option<TargetSpec>,
    responses: Responses,
}

/// A shape posed in the world: its name, what it does and where it is, and a hit's effect.
#[derive(Clone, Debug, PartialEq)]
pub struct Posed {
    pub name: String,
    pub role: Role,
    pub shape: TriggerShape,
    /// A hit's effect (the figure's defaults with its own keys over them); none for a hurt.
    pub effect: Option<HitEffect>,
}

/// The effect keys a hit (or `[defaults]`) may give.
const EFFECT_KEYS: [&str; 5] = ["damage", "impulse", "push", "stun", "hitstop"];

/// `base` with `table`'s effect keys over it.
fn effect(table: &Table, base: HitEffect) -> Read<HitEffect> {
    let mut e = base;
    if let Some(entry) = table.get("damage") {
        e.damage = match entry.item {
            Item::Int(v) if (0..=u32::MAX as i64).contains(&v) => v as u32,
            _ => {
                return Err(at(
                    entry,
                    "damage must be a whole number of quarters, 0 or more",
                ));
            }
        };
    }
    let pair = |key: &str| -> Read<Option<(f64, f64)>> {
        table
            .get(key)
            .map(|entry| numbers(entry, key, 2).map(|v| (v[0], v[1])))
            .transpose()
    };
    if let Some(v) = pair("impulse")? {
        e.impulse = v;
    }
    if let Some(v) = pair("push")? {
        if v.1 < 0.0 {
            return Err(at(
                table.get("push").expect("given"),
                "a push's drag can't be negative",
            ));
        }
        e.push = v;
    }
    if let Some(entry) = table.get("stun") {
        let v = number(entry, "stun")?;
        if v < 0.0 {
            return Err(at(entry, "stun can't be negative"));
        }
        e.stun = v;
    }
    if let Some(v) = pair("hitstop")? {
        if v.0 < 0.0 || v.1 < 0.0 {
            return Err(at(
                table.get("hitstop").expect("given"),
                "a hitstop can't be negative",
            ));
        }
        e.hitstop = v;
    }
    Ok(e)
}

/// The `[target]` table: `health` (quarters) and `safe` (seconds), both needed.
fn target(entry: &Entry) -> Read<TargetSpec> {
    let Item::Table(t) = &entry.item else {
        return Err(at(entry, "target must be a table"));
    };
    only(t, &["health", "safe"])?;
    let health = t
        .get("health")
        .ok_or_else(|| at(entry, "a target needs its health"))?;
    let health = match health.item {
        Item::Int(v) if (1..=u32::MAX as i64).contains(&v) => v as u32,
        _ => {
            return Err(at(
                health,
                "health must be a whole number of quarters, 1 or more",
            ));
        }
    };
    let safe = t
        .get("safe")
        .ok_or_else(|| at(entry, "a target needs its safe time"))?;
    let safe_v = number(safe, "safe")?;
    if safe_v < 0.0 {
        return Err(at(safe, "a safe time can't be negative"));
    }
    Ok(TargetSpec {
        health,
        safe: safe_v,
    })
}

/// Whether the hit `hit` meets the hurt `hurt`: `hit` is a hit whose mask holds `hurt`'s layer,
/// and they share area (`TriggerShape::intersects`).
pub fn meets(hit: &Posed, hurt: &Posed) -> bool {
    match (hit.role, hurt.role) {
        (Role::Hit { mask }, Role::Hurt { layer }) => {
            mask & layer != 0 && hit.shape.intersects(&hurt.shape)
        }
        _ => false,
    }
}

type Read<T> = Result<T, String>;

fn at(entry: &Entry, message: impl std::fmt::Display) -> String {
    format!("line {}: {message}", entry.line)
}

fn number(entry: &Entry, what: &str) -> Read<f64> {
    match entry.item {
        Item::Int(v) => Ok(v as f64),
        Item::Float(v) if v.is_finite() => Ok(v),
        _ => Err(at(entry, format!("{what} must be a number"))),
    }
}

fn array<'a>(entry: &'a Entry, what: &str) -> Read<&'a Array> {
    match &entry.item {
        Item::Array(a) if !a.of_tables => Ok(a),
        _ => Err(at(entry, format!("{what} must be an array"))),
    }
}

fn numbers(entry: &Entry, what: &str, count: usize) -> Read<Vec<f64>> {
    let a = array(entry, what)?;
    if a.items.len() != count {
        return Err(at(entry, format!("{what} takes {count} numbers")));
    }
    a.items.iter().map(|e| number(e, what)).collect()
}

fn string<'a>(entry: &'a Entry, what: &str) -> Read<&'a str> {
    match &entry.item {
        Item::Str(s) => Ok(s),
        _ => Err(at(entry, format!("{what} must be a string"))),
    }
}

fn index(entry: &Entry, what: &str) -> Read<usize> {
    match entry.item {
        Item::Int(v) if v >= 0 => Ok(v as usize),
        _ => Err(at(
            entry,
            format!("{what} must be a whole number of 0 or more"),
        )),
    }
}

/// The one geometry key (`box`, `circle` or `polygon`) of `table`, defined on `line`.
fn geometry(table: &Table, line: usize) -> Read<Geometry> {
    let given: Vec<&str> = ["box", "circle", "polygon"]
        .into_iter()
        .filter(|k| table.get(k).is_some())
        .collect();
    let [key] = given[..] else {
        return Err(format!(
            "line {line}: a shape needs exactly one shape: box, circle or polygon"
        ));
    };
    let entry = table.get(key).expect("given");
    match key {
        "box" => {
            let v = numbers(entry, "box", 4)?;
            if v[2] < 0.0 || v[3] < 0.0 {
                return Err(at(entry, "a box's size can't be negative"));
            }
            Ok(Geometry::Box {
                x: v[0],
                y: v[1],
                w: v[2],
                h: v[3],
            })
        }
        "circle" => {
            let v = numbers(entry, "circle", 3)?;
            if v[2] < 0.0 {
                return Err(at(entry, "a circle's radius can't be negative"));
            }
            Ok(Geometry::Circle {
                x: v[0],
                y: v[1],
                r: v[2],
            })
        }
        _ => {
            let corners: Vec<(f64, f64)> = array(entry, "polygon")?
                .items
                .iter()
                .map(|c| numbers(c, "a polygon corner", 2).map(|v| (v[0], v[1])))
                .collect::<Read<_>>()?;
            if corners.len() < 3 {
                return Err(at(entry, "a polygon needs at least 3 corners"));
            }
            Ok(Geometry::Polygon(corners))
        }
    }
}

/// `table`'s role: a hit's `mask` or a hurt's `layer`, by `layers`.
fn role(table: &Table, hit: bool, layers: &Layers, line: usize) -> Read<Role> {
    if hit {
        let entry = table
            .get("mask")
            .ok_or_else(|| format!("line {line}: a hit needs a mask"))?;
        let names: Vec<&str> = array(entry, "mask")?
            .items
            .iter()
            .map(|e| string(e, "a mask's layer"))
            .collect::<Read<_>>()?;
        let mask = layers.mask(&names).map_err(|e| at(entry, e))?;
        Ok(Role::Hit { mask })
    } else {
        let entry = table
            .get("layer")
            .ok_or_else(|| format!("line {line}: a hurt needs a layer"))?;
        let name = string(entry, "layer")?;
        let layer = layers
            .bit(name)
            .ok_or_else(|| at(entry, format!("no layer named {name:?}")))?;
        Ok(Role::Hurt { layer })
    }
}

/// Refuses any key of `table` not in `known`, naming its line.
fn only(table: &Table, known: &[&str]) -> Read<()> {
    match table.iter().find(|(k, _)| !known.contains(k)) {
        Some((key, entry)) => Err(at(entry, format!("unknown key {key:?}"))),
        None => Ok(()),
    }
}

fn name(table: &Table, line: usize) -> Read<String> {
    let entry = table
        .get("name")
        .ok_or_else(|| format!("line {line}: a shape needs a name"))?;
    Ok(string(entry, "name")?.to_string())
}

/// The tables of the array of tables `key`, each with the line it starts on.
fn tables<'a>(root: &'a Table, key: &str) -> Read<Vec<(&'a Table, usize)>> {
    match root.get(key) {
        None => Ok(Vec::new()),
        Some(entry) => match &entry.item {
            Item::Array(a) => a
                .items
                .iter()
                .map(|e| match &e.item {
                    Item::Table(t) => Ok((t, e.line)),
                    _ => Err(at(e, format!("{key} must hold tables"))),
                })
                .collect(),
            _ => Err(at(entry, format!("{key} must be an array of tables"))),
        },
    }
}

fn bone_shape(
    table: &Table,
    line: usize,
    hit: bool,
    layers: &Layers,
    defaults: HitEffect,
) -> Read<BoneShape> {
    let role_key = if hit { "mask" } else { "layer" };
    let mut known = vec![
        "name", "bone", role_key, "box", "circle", "polygon", "clip", "frames",
    ];
    if hit {
        known.extend(EFFECT_KEYS);
    }
    only(table, &known)?;
    let window = match (table.get("clip"), table.get("frames")) {
        (None, None) => None,
        (Some(clip), Some(frames)) => {
            let v = array(frames, "frames")?;
            let [first, last] = &v.items[..] else {
                return Err(at(frames, "frames takes [first, last]"));
            };
            let (first, last) = (index(first, "a frame")?, index(last, "a frame")?);
            if first > last {
                return Err(at(frames, "frames go first to last"));
            }
            Some(Window {
                clip: string(clip, "clip")?.to_string(),
                first,
                last,
            })
        }
        _ => {
            return Err(format!(
                "line {line}: a shape's clip and frames come together"
            ));
        }
    };
    Ok(BoneShape {
        name: name(table, line)?,
        bone: table
            .get("bone")
            .map(|e| string(e, "bone").map(str::to_string))
            .transpose()?,
        role: role(table, hit, layers, line)?,
        effect: hit.then(|| effect(table, defaults)).transpose()?,
        geometry: geometry(table, line)?,
        window,
    })
}

fn frame_shapes(
    table: &Table,
    line: usize,
    layers: &Layers,
    defaults: HitEffect,
) -> Read<Vec<FrameShape>> {
    only(table, &["clip", "index", "hit", "hurt"])?;
    let clip = string(
        table
            .get("clip")
            .ok_or_else(|| format!("line {line}: a frame needs a clip"))?,
        "clip",
    )?
    .to_string();
    let index = index(
        table
            .get("index")
            .ok_or_else(|| format!("line {line}: a frame needs an index"))?,
        "index",
    )?;
    let mut shapes = Vec::new();
    for (key, hit) in [("hit", true), ("hurt", false)] {
        let Some(entry) = table.get(key) else {
            continue;
        };
        for item in &array(entry, key)?.items {
            let Item::Table(t) = &item.item else {
                return Err(at(item, format!("{key} holds inline tables")));
            };
            let role_key = if hit { "mask" } else { "layer" };
            let mut known = vec!["name", role_key, "box", "circle", "polygon"];
            if hit {
                known.extend(EFFECT_KEYS);
            }
            only(t, &known)?;
            shapes.push(FrameShape {
                clip: clip.clone(),
                index,
                name: name(t, item.line)?,
                role: role(t, hit, layers, item.line)?,
                effect: hit.then(|| effect(t, defaults)).transpose()?,
                geometry: geometry(t, item.line)?,
            });
        }
    }
    Ok(shapes)
}

/// Rounds a posed point to whole world units.
fn whole((x, y): (f64, f64)) -> IVec2 {
    IVec2::new(x.round() as i32, y.round() as i32)
}

/// `geometry` posed through `place`, in whole world units.
fn posed(geometry: &Geometry, place: Affine) -> TriggerShape {
    let [a, b, c, d, ..] = place.m;
    match geometry {
        Geometry::Box { x, y, w, h } => {
            let corners = [(*x, *y), (x + w, *y), (x + w, y + h), (*x, y + h)];
            if b == 0.0 && c == 0.0 {
                let p0 = whole(place.apply(corners[0]));
                let p2 = whole(place.apply(corners[2]));
                let (x0, x1) = (p0.x.min(p2.x), p0.x.max(p2.x));
                let (y0, y1) = (p0.y.min(p2.y), p0.y.max(p2.y));
                TriggerShape::Box(Aabb::new(IVec2::new(x0, y0), IVec2::new(x1 - x0, y1 - y0)))
            } else {
                polygon(corners.iter().map(|&p| place.apply(p)).collect())
            }
        }
        Geometry::Circle { x, y, r } => {
            let scale = (a * a + b * b).sqrt().max((c * c + d * d).sqrt());
            let radius = (r * scale).round() as i32;
            let centre = whole(place.apply((*x, *y)));
            TriggerShape::Circle(Circle::new(centre, radius.max(0)).expect("a radius of 0 or more"))
        }
        Geometry::Polygon(corners) => polygon(corners.iter().map(|&p| place.apply(p)).collect()),
    }
}

/// A polygon through `corners` rounded to whole units; its bounds if rounding leaves it no longer a
/// convex polygon.
fn polygon(corners: Vec<(f64, f64)>) -> TriggerShape {
    let whole_corners: Vec<IVec2> = corners.iter().map(|&p| whole(p)).collect();
    match ConvexPolygon::new(whole_corners.clone()) {
        Ok(p) => TriggerShape::Polygon(p),
        Err(_) => {
            let (x0, x1) = (
                whole_corners.iter().map(|c| c.x).min().unwrap_or(0),
                whole_corners.iter().map(|c| c.x).max().unwrap_or(0),
            );
            let (y0, y1) = (
                whole_corners.iter().map(|c| c.y).min().unwrap_or(0),
                whole_corners.iter().map(|c| c.y).max().unwrap_or(0),
            );
            TriggerShape::Box(Aabb::new(IVec2::new(x0, y0), IVec2::new(x1 - x0, y1 - y0)))
        }
    }
}

impl CombatShapes {
    /// A figure's shapes from its file's `text`, its layer names checked against `layers`. An
    /// error names the line and what's wrong.
    pub fn read(text: &str, layers: &Layers) -> Result<CombatShapes, String> {
        let root = doc::parse(text).map_err(|e| e.to_string())?;
        only(
            &root,
            &["hit", "hurt", "frame", "defaults", "target", "responses"],
        )?;
        let defaults = match root.get("defaults") {
            None => HitEffect::default(),
            Some(entry) => {
                let Item::Table(t) = &entry.item else {
                    return Err(at(entry, "defaults must be a table"));
                };
                only(t, &EFFECT_KEYS)?;
                effect(t, HitEffect::default())?
            }
        };
        let target = root.get("target").map(target).transpose()?;
        let responses = root
            .get("responses")
            .map(responses)
            .transpose()?
            .unwrap_or_default();
        let mut bones = Vec::new();
        // In the file's order: hits and hurts interleaved as written.
        let mut both: Vec<(&Table, usize, bool)> = Vec::new();
        for (key, hit) in [("hit", true), ("hurt", false)] {
            both.extend(tables(&root, key)?.into_iter().map(|(t, l)| (t, l, hit)));
        }
        both.sort_by_key(|&(_, line, _)| line);
        for (table, line, hit) in both {
            bones.push(bone_shape(table, line, hit, layers, defaults)?);
        }
        let mut frames = Vec::new();
        for (table, line) in tables(&root, "frame")? {
            frames.extend(frame_shapes(table, line, layers, defaults)?);
        }
        Ok(CombatShapes {
            bones,
            frames,
            target,
            responses,
        })
    }

    /// How the figure answers hits (its `[responses]` table); the defaults if it has none.
    pub fn responses(&self) -> &Responses {
        &self.responses
    }

    /// The figure as a target (its `[target]` table); none if it has none.
    pub fn target(&self) -> Option<TargetSpec> {
        self.target
    }

    /// The shapes on now, posed: bone shapes through `bone` (each named bone's place in the world;
    /// none named: `root`), on unless their clip window says otherwise for `playing` (the clip
    /// playing and its frame); then the frame lists for `playing`, through `root`. An error names a
    /// bone `bone` doesn't know.
    pub fn pose(
        &self,
        root: Affine,
        bone: impl Fn(&str) -> Option<Affine>,
        playing: Option<(&str, usize)>,
    ) -> Result<Vec<Posed>, String> {
        let mut out = Vec::new();
        for shape in &self.bones {
            if let Some(w) = &shape.window {
                let on = playing.is_some_and(|(clip, frame)| {
                    clip == w.clip && (w.first..=w.last).contains(&frame)
                });
                if !on {
                    continue;
                }
            }
            let place = match &shape.bone {
                None => root,
                Some(name) => {
                    bone(name).ok_or_else(|| format!("{}: no bone named {name:?}", shape.name))?
                }
            };
            out.push(Posed {
                name: shape.name.clone(),
                role: shape.role,
                shape: posed(&shape.geometry, place),
                effect: shape.effect,
            });
        }
        if let Some((clip, frame)) = playing {
            for shape in self
                .frames
                .iter()
                .filter(|s| s.clip == clip && s.index == frame)
            {
                out.push(Posed {
                    name: shape.name.clone(),
                    role: shape.role,
                    shape: posed(&shape.geometry, root),
                    effect: shape.effect,
                });
            }
        }
        Ok(out)
    }
}
