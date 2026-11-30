//! Room plans (track E step 6; `DECISIONS.md`, 2026-11-19, "Track E step 6, room plans"): the
//! assistant's working file, steps laid in order into a room. A plan is TOML read with
//! `engine_agent::doc`:
//! - `[plan]`: `name`, `chapter`, `size`, and `seed` (for rows' mirroring);
//! - `[[step]]`s, each one of:
//!   - `floor = [x0, x1]`, `at` (its top), optional `depth` (200): a solid box;
//!   - `gap = [x0, x1]`: cuts the floors laid so far;
//!   - `ledge = [x, y]`, `width`, optional `thick` (20): a solid box;
//!   - `wall = x`, `from`, `to`, optional `thick` (20): a solid box from y `from` to `to`;
//!   - `slope = [[x, y], ...]`: a ground line;
//!   - `row = [pictures]`, `depth`, `span = [x0, x1]`, `feet`, `spacing`, optional `scale` (1),
//!     `layer`, `folds`: cards every `spacing` from half a spacing in, the pictures in turn, standing
//!     on `feet` (anchored at their bottom middle), each mirrored or not by the seed;
//!   - `place = kind`, `at`, and any other keys as the entity's properties;
//!   - `exit = room`, `edge`, `span`.
//!
//! [`lay_out`] gives the room's text, or every problem at its step. [`picture`] draws a room small
//! and [`sheet`] sets pictures side by side, for the owner to choose between plans.

use engine_agent::doc::{self, Entry, Item, Table};
use engine_render::image::Image;

use crate::{Card, Edge, Room, Shape, WayEnd};

fn num(e: &Entry) -> Option<f64> {
    match e.item {
        Item::Int(v) => Some(v as f64),
        Item::Float(v) if v.is_finite() => Some(v),
        _ => None,
    }
}

fn nums(e: &Entry) -> Option<Vec<f64>> {
    match &e.item {
        Item::Array(a) if !a.of_tables => a.items.iter().map(num).collect(),
        _ => None,
    }
}

/// A float as the room file writes it: exactly, read back the same.
fn f(v: f64) -> String {
    format!("{v:?}")
}

fn whole(v: f64) -> i64 {
    v.round() as i64
}

/// A mirroring bit for card `k` of a row under `seed`.
fn mirrored(seed: u64, step: usize, k: usize) -> bool {
    let mut h = seed
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        .wrapping_add((step as u64) << 32 | k as u64);
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    h & 1 == 1
}

/// An entry written as TOML.
fn value(item: &Item) -> String {
    match item {
        Item::Str(s) => doc::quote(s),
        Item::Int(v) => v.to_string(),
        Item::Float(v) => f(*v),
        Item::Bool(b) => b.to_string(),
        Item::Array(a) => format!(
            "[{}]",
            a.items
                .iter()
                .map(|e| value(&e.item))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Item::Table(_) => "{}".into(),
    }
}

/// A room written as its file's text; `Room::read` reads it back the same.
pub fn write_room(room: &Room) -> String {
    let pair = |(a, b): (f64, f64)| format!("[{}, {}]", f(a), f(b));
    let quad =
        |(a, b, c, d): (f64, f64, f64, f64)| format!("[{}, {}, {}, {}]", f(a), f(b), f(c), f(d));
    let mut out = format!(
        "[room]\nname = {}\nchapter = {}\nsize = {}\n",
        doc::quote(room.name.as_str()),
        doc::quote(&room.chapter),
        pair(room.size)
    );
    if let Some(b) = room.camera {
        out += &format!("\n[camera]\nbounds = {}\n", quad(b));
    }
    for r in &room.regions {
        out += &format!(
            "\n[[region]]\narea = {}\npriority = {}\n",
            quad(r.area),
            r.priority
        );
        if let Some(b) = r.bounds {
            out += &format!("bounds = {}\n", quad(b));
        }
        if let Some(a) = r.anchor {
            out += &format!("anchor = {}\n", pair(a));
        }
        out += &format!(
            "focus_weight = {}\nblend_time = {}\n",
            f(r.focus_weight),
            f(r.blend_time)
        );
    }
    if room.sound.music.is_some() || room.sound.ambience.is_some() {
        out += "\n[sound]\n";
        if let Some(m) = &room.sound.music {
            out += &format!("music = {}\n", doc::quote(m));
        }
        if let Some(a) = &room.sound.ambience {
            out += &format!("ambience = {}\n", doc::quote(a));
        }
    }
    for c in &room.cards {
        out += &card_text(c, &pair, &quad);
    }
    for s in &room.solids {
        let (x, y, w, h) = s.rect;
        out += &format!(
            "\n[[solid]]\nbox = [{x}, {y}, {w}, {h}]\nlayer = {}\n{}",
            s.layer,
            if s.one_way { "one_way = true\n" } else { "" }
        );
    }
    for g in &room.grounds {
        let points: Vec<String> = g
            .points
            .iter()
            .map(|(x, y)| format!("[{x}, {y}]"))
            .collect();
        out += &format!(
            "\n[[ground]]\npoints = [{}]\nlayer = {}\n",
            points.join(", "),
            g.layer
        );
    }
    if let Some(t) = &room.tiles {
        let rows: Vec<String> = t.rows.iter().map(|r| doc::quote(r)).collect();
        out += &format!(
            "\n[tiles]\norigin = [{}, {}]\ntile = [{}, {}]\nrows = [{}]\n",
            t.origin.0,
            t.origin.1,
            t.tile.0,
            t.tile.1,
            rows.join(", ")
        );
    }
    for e in &room.entities {
        out += &format!(
            "\n[[entity]]\nkind = {}\nat = {}\n",
            doc::quote(e.kind.as_str()),
            pair(e.at)
        );
        for (k, v) in e.props.iter() {
            out += &format!("{k} = {}\n", value(&v.item));
        }
    }
    for t in &room.triggers {
        out += &format!("\n[[trigger]]\nname = {}\n", doc::quote(&t.name));
        out += &match &t.shape {
            Shape::Box { x, y, w, h } => format!("box = {}\n", quad((*x, *y, *w, *h))),
            Shape::Circle { x, y, r } => format!("circle = [{}, {}, {}]\n", f(*x), f(*y), f(*r)),
            Shape::Polygon(points) => format!(
                "polygon = [{}]\n",
                points
                    .iter()
                    .map(|p| pair(*p))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        };
    }
    for x in &room.exits {
        let edge = match x.edge {
            Edge::Left => "left",
            Edge::Right => "right",
            Edge::Top => "top",
            Edge::Bottom => "bottom",
        };
        out += &format!(
            "\n[[exit]]\nto = {}\nedge = \"{edge}\"\nspan = {}\n",
            doc::quote(x.to.as_str()),
            pair(x.span)
        );
    }
    for a in &room.areas {
        out += &format!(
            "\n[[area]]\nname = {}\nbox = {}\n",
            doc::quote(&a.name),
            quad(a.rect)
        );
    }
    for w in &room.ways {
        let to = match &w.to {
            WayEnd::Area(a) => a.clone(),
            WayEnd::Exit(r) => format!("exit:{r}"),
        };
        let list = |v: &[String]| {
            v.iter()
                .map(|m| doc::quote(m))
                .collect::<Vec<_>>()
                .join(", ")
        };
        out += &format!(
            "\n[[way]]\nfrom = {}\nto = {}\nneeds = [{}]\n",
            doc::quote(&w.from),
            doc::quote(&to),
            list(&w.needs)
        );
        if !w.with.is_empty() {
            out += &format!("with = [{}]\n", list(&w.with));
        }
        if w.held {
            out += "held = true\n";
        }
    }
    out
}

fn card_text(
    c: &Card,
    pair: &dyn Fn((f64, f64)) -> String,
    quad: &dyn Fn((f64, f64, f64, f64)) -> String,
) -> String {
    let mut out = format!(
        "\n[[card]]\npicture = {}\ndepth = {}\nat = {}\nscale = {}\nmirror = {}\nfolds = {}\n",
        doc::quote(c.picture.as_str()),
        f(c.depth),
        pair(c.at),
        f(c.scale),
        c.mirror,
        c.folds
    );
    if let Some(a) = c.anchor {
        out += &format!("anchor = {}\n", pair(a));
    }
    if let Some(h) = c.hinge {
        out += &format!("hinge = {}\n", pair(h));
    }
    if let Some(cr) = c.crop {
        out += &format!("crop = {}\n", quad(cr));
    }
    if let Some(l) = c.layer {
        out += &format!("layer = {l}\n");
    }
    if let Some(s) = c.size {
        out += &format!("size = {}\n", pair(s));
    }
    if let Some([r, g, b, a]) = c.tint {
        out += &format!("tint = [{}, {}, {}, {}]\n", f(r), f(g), f(b), f(a));
    }
    out
}

/// Lays a plan out into its room's text, or every problem, each at its step (`step 3: ...`).
pub fn lay_out(plan: &str) -> Result<String, String> {
    let root = doc::parse(plan).map_err(|e| e.to_string())?;
    let head = match root.get("plan").map(|e| &e.item) {
        Some(Item::Table(t)) => t,
        _ => return Err("a plan needs a [plan] table".into()),
    };
    let get_str = |t: &Table, k: &str| match t.get(k).map(|e| &e.item) {
        Some(Item::Str(s)) => Some(s.clone()),
        _ => None,
    };
    let name = get_str(head, "name").ok_or("[plan] needs `name`")?;
    let chapter = get_str(head, "chapter").ok_or("[plan] needs `chapter`")?;
    let size = head
        .get("size")
        .and_then(nums)
        .filter(|v| v.len() == 2)
        .ok_or("[plan] needs `size = [w, h]`")?;
    let seed = head.get("seed").and_then(num).unwrap_or(0.0) as u64;
    let steps: Vec<&Table> = match root.get("step").map(|e| &e.item) {
        None => Vec::new(),
        Some(Item::Array(a)) => a
            .items
            .iter()
            .filter_map(|e| match &e.item {
                Item::Table(t) => Some(t),
                _ => None,
            })
            .collect(),
        Some(_) => return Err("`step` must be [[step]] tables".into()),
    };

    let mut problems = Vec::new();
    // The room's sections as text, gathered in kind order.
    let mut floors: Vec<(i64, i64, i64, i64)> = Vec::new();
    let mut solids: Vec<(i64, i64, i64, i64)> = Vec::new();
    let mut grounds = String::new();
    let mut cards = String::new();
    let mut entities = String::new();
    let mut exits = String::new();
    for (i, t) in steps.iter().enumerate() {
        let at = |m: String| format!("step {}: {m}", i + 1);
        let need = |k: &str| t.get(k).ok_or_else(|| at(format!("needs `{k}`")));
        let need_num = |k: &str| {
            need(k).and_then(|e| num(e).ok_or_else(|| at(format!("{k} must be a number"))))
        };
        let need_pair = |k: &str| {
            need(k).and_then(|e| {
                nums(e)
                    .filter(|v| v.len() == 2)
                    .map(|v| (v[0], v[1]))
                    .ok_or_else(|| at(format!("{k} must be two numbers")))
            })
        };
        let opt = |k: &str, default: f64| t.get(k).and_then(num).unwrap_or(default);
        let allow = |keys: &[&str]| -> Result<(), String> {
            match t.iter().find(|(k, _)| !keys.contains(k)) {
                Some((k, _)) => Err(at(format!("a step of this kind has no key `{k}`"))),
                None => Ok(()),
            }
        };
        let result: Result<(), String> = (|| {
            if t.get("floor").is_some() {
                allow(&["floor", "at", "depth"])?;
                let (x0, x1) = need_pair("floor")?;
                let y = need_num("at")?;
                floors.push((
                    whole(x0),
                    whole(y),
                    whole(x1 - x0),
                    whole(opt("depth", 200.0)),
                ));
            } else if t.get("gap").is_some() {
                allow(&["gap"])?;
                let (g0, g1) = need_pair("gap")?;
                let (g0, g1) = (whole(g0), whole(g1));
                floors = floors
                    .iter()
                    .flat_map(|&(x, y, w, h)| {
                        let mut out = Vec::new();
                        if g0 > x && g0 < x + w {
                            out.push((x, y, g0 - x, h));
                        } else if g0 >= x + w || g1 <= x {
                            out.push((x, y, w, h));
                            return out;
                        }
                        if g1 < x + w {
                            out.push((g1, y, x + w - g1, h));
                        }
                        out
                    })
                    .collect();
            } else if t.get("ledge").is_some() {
                allow(&["ledge", "width", "thick"])?;
                let (x, y) = need_pair("ledge")?;
                let w = need_num("width")?;
                solids.push((whole(x), whole(y), whole(w), whole(opt("thick", 20.0))));
            } else if t.get("wall").is_some() {
                allow(&["wall", "from", "to", "thick"])?;
                let x = need_num("wall")?;
                let (y0, y1) = (need_num("from")?, need_num("to")?);
                solids.push((
                    whole(x),
                    whole(y0),
                    whole(opt("thick", 20.0)),
                    whole(y1 - y0),
                ));
            } else if let Some(e) = t.get("slope") {
                allow(&["slope"])?;
                let points: Option<Vec<String>> = match &e.item {
                    Item::Array(a) if a.items.len() >= 2 => a
                        .items
                        .iter()
                        .map(|p| {
                            nums(p)
                                .filter(|v| v.len() == 2)
                                .map(|v| format!("[{}, {}]", whole(v[0]), whole(v[1])))
                        })
                        .collect(),
                    _ => None,
                };
                let points = points.ok_or_else(|| at("slope must be [x, y] points".into()))?;
                grounds += &format!("\n[[ground]]\npoints = [{}]\n", points.join(", "));
            } else if let Some(e) = t.get("row") {
                allow(&[
                    "row", "depth", "span", "feet", "spacing", "scale", "layer", "folds",
                ])?;
                let pictures: Vec<String> = match &e.item {
                    Item::Array(a) if !a.items.is_empty() => a
                        .items
                        .iter()
                        .map(|p| match &p.item {
                            Item::Str(s) => Ok(s.clone()),
                            _ => Err(at("row must be picture names".into())),
                        })
                        .collect::<Result<_, _>>()?,
                    _ => return Err(at("row must be picture names".into())),
                };
                let depth = need_num("depth")?;
                let (x0, x1) = need_pair("span")?;
                let feet = need_num("feet")?;
                let spacing = need_num("spacing")?;
                if spacing <= 0.0 {
                    return Err(at("spacing must be above 0".into()));
                }
                let scale = opt("scale", 1.0);
                let folds = matches!(t.get("folds").map(|e| &e.item), Some(Item::Bool(true)));
                let layer = t.get("layer").and_then(num);
                let mut k = 0;
                let mut x = x0 + spacing * 0.5;
                while x < x1 {
                    let p = &pictures[k % pictures.len()];
                    cards += &format!(
                        "\n[[card]]\npicture = {}\ndepth = {}\nat = [{}, {}]\nanchor = [0.5, 1.0]\n\
                         hinge = [{}, {}]\nscale = {}\nmirror = {}\nfolds = {folds}\n",
                        doc::quote(p),
                        f(depth),
                        f(x),
                        f(feet),
                        f(x),
                        f(feet),
                        f(scale),
                        mirrored(seed, i, k)
                    );
                    if let Some(l) = layer {
                        cards += &format!("layer = {}\n", l as i64);
                    }
                    k += 1;
                    x += spacing;
                }
            } else if let Some(e) = t.get("place") {
                let kind = match &e.item {
                    Item::Str(s) => s.clone(),
                    _ => return Err(at("place must be a kind's name".into())),
                };
                let (x, y) = need_pair("at")?;
                entities += &format!(
                    "\n[[entity]]\nkind = {}\nat = [{}, {}]\n",
                    doc::quote(&kind),
                    f(x),
                    f(y)
                );
                for (k, v) in t.iter().filter(|(k, _)| *k != "place" && *k != "at") {
                    entities += &format!("{k} = {}\n", value(&v.item));
                }
            } else if let Some(e) = t.get("exit") {
                allow(&["exit", "edge", "span"])?;
                let to = match &e.item {
                    Item::Str(s) => s.clone(),
                    _ => return Err(at("exit must be a room's name".into())),
                };
                let edge = match t.get("edge").map(|e| &e.item) {
                    Some(Item::Str(s)) => s.clone(),
                    _ => return Err(at("needs `edge`".into())),
                };
                if !["left", "right", "top", "bottom"].contains(&edge.as_str()) {
                    return Err(at(format!(
                        "edge `{edge}` must be left, right, top or bottom"
                    )));
                }
                let (s0, s1) = need_pair("span")?;
                exits += &format!(
                    "\n[[exit]]\nto = {}\nedge = {}\nspan = [{}, {}]\n",
                    doc::quote(&to),
                    doc::quote(&edge),
                    f(s0),
                    f(s1)
                );
            } else {
                let keys: Vec<&str> = t.iter().map(|(k, _)| k).collect();
                return Err(at(format!("no step kind among {keys:?}")));
            }
            Ok(())
        })();
        if let Err(e) = result {
            problems.push(e);
        }
    }
    let mut text = format!(
        "# Laid out from a plan (engine-rooms `lay_out`): edit the plan, not this file.\n\n\
         [room]\nname = {}\nchapter = {}\nsize = [{}, {}]\n",
        doc::quote(&name),
        doc::quote(&chapter),
        f(size[0]),
        f(size[1])
    );
    text += &cards;
    for (x, y, w, h) in floors.iter().chain(&solids) {
        text += &format!("\n[[solid]]\nbox = [{x}, {y}, {w}, {h}]\n");
    }
    text += &grounds;
    text += &entities;
    text += &exits;
    // What the plan's steps can't catch alone (a bad kind, a bad edge) the room's reader does, at
    // the step that wrote it.
    if let Err(e) = Room::read(&text) {
        let line: usize = e
            .strip_prefix("line ")
            .and_then(|s| s.split(':').next())
            .and_then(|n| n.parse().ok())
            .unwrap_or(0);
        problems.push(format!(
            "{}: {e}",
            step_of_line(&steps, &text, line).unwrap_or_else(|| "the room".into())
        ));
    }
    if problems.is_empty() {
        Ok(text)
    } else {
        Err(problems.join("\n"))
    }
}

/// Which step wrote line `line` of the laid-out text: the place or exit whose name it carries.
fn step_of_line(steps: &[&Table], text: &str, line: usize) -> Option<String> {
    // Walk back to the table the line belongs to and the name it carries.
    let lines: Vec<&str> = text.lines().take(line).collect();
    let start = lines.iter().rposition(|l| l.starts_with("[["))?;
    let block = &lines[start..];
    let named = block
        .iter()
        .find_map(|l| {
            l.strip_prefix("kind = ")
                .or_else(|| l.strip_prefix("to = "))
        })
        .map(|v| v.trim_matches('"').to_string())?;
    steps
        .iter()
        .position(|t| {
            ["place", "exit"]
                .iter()
                .any(|k| matches!(t.get(k).map(|e| &e.item), Some(Item::Str(s)) if *s == named))
        })
        .map(|i| format!("step {}", i + 1))
}

/// A room drawn small, `scale` world units a pixel: sky, solids, the ground lines, each card as a
/// tick at its foot in blue (paler the nearer), entities as red marks five pixels across and exits as
/// green bars.
pub fn picture(room: &Room, scale: f64) -> Image {
    let w = (room.size.0 * scale).round().max(1.0) as u32;
    let h = (room.size.1 * scale).round().max(1.0) as u32;
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    let mut put = |x: i64, y: i64, c: [u8; 3]| {
        if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
            let i = ((y as u32 * w + x as u32) * 4) as usize;
            rgba[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
    };
    for y in 0..h as i64 {
        for x in 0..w as i64 {
            put(x, y, [206, 212, 224]);
        }
    }
    let px = |v: f64| (v * scale).floor() as i64;
    for s in &room.solids {
        let (x, y, sw, sh) = s.rect;
        let (x0, y0) = (px(x as f64), px(y as f64));
        let (x1, y1) = (px((x + sw) as f64), px((y + sh) as f64));
        for yy in y0..y1.max(y0 + 1) {
            for xx in x0..x1.max(x0 + 1) {
                put(xx, yy, [96, 80, 64]);
            }
        }
    }
    for g in &room.grounds {
        for pair in g.points.windows(2) {
            let ((ax, ay), (bx, by)) = (pair[0], pair[1]);
            let steps = ((bx - ax).abs().max((by - ay).abs()) as f64 * scale)
                .ceil()
                .max(1.0) as i64;
            for k in 0..=steps {
                let t = k as f64 / steps as f64;
                put(
                    px(ax as f64 + (bx - ax) as f64 * t),
                    px(ay as f64 + (by - ay) as f64 * t),
                    [60, 44, 34],
                );
            }
        }
    }
    for c in &room.cards {
        let shade = (255.0 - (c.depth.clamp(-1000.0, 3000.0) + 1000.0) / 4000.0 * 180.0) as u8;
        let (x, y) = (px(c.hinge.unwrap_or(c.at).0), px(c.hinge.unwrap_or(c.at).1));
        for k in 0..4 {
            put(x, y - k, [50, 60, shade]);
        }
    }
    for e in &room.entities {
        let (x, y) = (px(e.at.0), px(e.at.1));
        for dy in -2..=2 {
            for dx in -2..=2 {
                put(x + dx, y + dy, [200, 40, 40]);
            }
        }
    }
    for x in &room.exits {
        let (a, b) = (px(x.span.0), px(x.span.1));
        for v in a..=b {
            let (xx, yy) = match x.edge {
                Edge::Left => (0, v),
                Edge::Right => (w as i64 - 1, v),
                Edge::Top => (v, 0),
                Edge::Bottom => (v, h as i64 - 1),
            };
            put(xx, yy, [40, 170, 60]);
        }
    }
    Image::new((w, h), rgba).expect("a picture's size matches its pixels")
}

/// Pictures side by side, `gap` pixels apart, on white; as tall as the tallest.
pub fn sheet(pictures: &[Image], gap: u32) -> Image {
    let w: u32 = pictures.iter().map(|p| p.size().0).sum::<u32>()
        + gap * pictures.len().saturating_sub(1) as u32;
    let h = pictures.iter().map(|p| p.size().1).max().unwrap_or(1);
    let mut rgba = vec![255u8; (w.max(1) * h * 4) as usize];
    let mut x0 = 0;
    for p in pictures {
        let (pw, ph) = p.size();
        for y in 0..ph {
            let from = (y * pw * 4) as usize;
            let to = ((y * w + x0) * 4) as usize;
            rgba[to..to + (pw * 4) as usize]
                .copy_from_slice(&p.rgba()[from..from + (pw * 4) as usize]);
        }
        x0 += pw + gap;
    }
    Image::new((w.max(1), h), rgba).expect("a sheet's size matches its pixels")
}
