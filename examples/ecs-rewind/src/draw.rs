//! The market's picture (`DECISIONS.md`, "ECS Phase 3 showcase, Rewind, step 13"). Left: the market
//! floor, with the goods as small squares and every walker as a dot in its role's colour. Right: the
//! stage's panel, showing that stage's feature working as text. Along the bottom: the rewind ring as a
//! bar per snapshot, its height the rows the snapshot holds, bases in orange, and the scrub head. The
//! scene is made in code, from pools that grow as walkers do, so a frame only changes visibility,
//! place and size.

use crate::sim::{
    BACK_TICK, Bar, FORWARD_TICK, HALF, LIVE_END, Market, RESUME_TICK, Role, SAVE_TICK, SCRUB_BACK,
    STAGES,
};
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::gpu::Gpu;
use engine_render::image::Image;
use engine_render::renderer::{Corner, Overlay, Renderer};
use engine_render::scene::NodeId;
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextId, TextureId, Visual};
use engine_render::text::{Font, FontId, TextSpec};
use engine_render::transform::Transform;

/// The logical view: one unit a logical pixel, y down.
pub const VIEWPORT: (f64, f64) = (1920.0, 1080.0);
/// Behind everything.
pub const CLEAR: Color = Color {
    r: 0.008,
    g: 0.009,
    b: 0.014,
    a: 1.0,
};

/// The market floor: left, top, width and height, and its middle, where the world's origin is drawn.
/// Both start below the frame-timing overlay in the top right.
pub const FLOOR: (f64, f64, f64, f64) = (20.0, 100.0, 1180.0, 800.0);
pub const FLOOR_CENTER: (f64, f64) = (FLOOR.0 + FLOOR.2 / 2.0, FLOOR.1 + FLOOR.3 / 2.0);
/// The panel beside it.
pub const PANEL: (f64, f64, f64, f64) = (1220.0, 100.0, 680.0, 800.0);
/// The timeline strip along the bottom.
pub const TIMELINE: (f64, f64, f64, f64) = (20.0, 935.0, 1880.0, 125.0);
/// The panel's text: its size, and its widest line in characters, so it stays in the panel.
pub const PANEL_SIZE: f32 = 15.0;
pub const PANEL_WRAP: usize = 74;
/// The room a panel line has: the panel's width less its margins.
pub const PANEL_ROOM: f64 = PANEL.2 - 24.0;
/// The most lines the panel has room for under its title.
pub const PANEL_LINES: usize = 33;

const WALKER: f64 = 6.0;
const GOOD: f64 = 4.0;
/// The panels' shade.
const SHADE: [f32; 3] = [0.03, 0.033, 0.045];
/// Each role's colour, in linear light.
pub const VILLAGER: [f32; 3] = [0.35, 0.85, 0.4];
pub const MERCHANT: [f32; 3] = [1.0, 0.78, 0.15];
pub const GUARD: [f32; 3] = [0.25, 0.65, 1.0];
/// Each kind of good's colour: crate, sack and stall.
pub const GOODS: [[f32; 3]; 3] = [[0.45, 0.30, 0.17], [0.38, 0.36, 0.27], [0.36, 0.22, 0.26]];
/// The timeline's bars: deltas in violet (apart from the guards' blue), bases in orange (apart from
/// the merchants' gold), the head in white.
pub const DELTA_BAR: [f32; 3] = [0.75, 0.4, 1.0];
pub const BASE_BAR: [f32; 3] = [1.0, 0.4, 0.1];
const HEAD: [f32; 3] = [1.0, 1.0, 1.0];
/// The frame-timing overlay's distance from the frame's edges.
const OVERLAY_MARGIN: f64 = 20.0;

const DOT: TextureId = TextureId(1);
const SOLID: TextureId = TextureId(2);
const FONT: FontId = FontId(0);
const TITLE_TEXT: TextId = TextId(1);
const CAPTION_TEXT: TextId = TextId(2);
const PANEL_TITLE_TEXT: TextId = TextId(3);
const PANEL_TEXT: TextId = TextId(4);
const TIMELINE_TEXT: TextId = TextId(5);
const LEGEND_TEXT: TextId = TextId(6);

const METRICS: &str = include_str!("../../../assets/fonts/noto-sans.msdf.txt");
const PAGE: &[u8] = include_bytes!("../../../assets/fonts/noto-sans-0.msdf.png");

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

/// Where a point on the market floor is drawn.
pub fn floor_point((x, y): (f32, f32)) -> (f64, f64) {
    (FLOOR_CENTER.0 + f64::from(x), FLOOR_CENTER.1 + f64::from(y))
}

/// A role's colour.
pub fn role_color(role: Role) -> [f32; 3] {
    match role {
        Role::Villager => VILLAGER,
        Role::Merchant => MERCHANT,
        Role::Guard => GUARD,
    }
}

/// Each bar's place and size in the timeline: left, top, width and height. Bars fill the strip's
/// width for a full ring, and their height is the rows held against the most any bar holds.
pub fn bar_rects(bars: &[Bar], capacity: usize) -> Vec<(f64, f64, f64, f64)> {
    let inner = (
        TIMELINE.0 + 10.0,
        TIMELINE.1 + 30.0,
        TIMELINE.2 - 20.0,
        TIMELINE.3 - 40.0,
    );
    let width = inner.2 / capacity.max(1) as f64;
    let most = bars.iter().map(|b| b.rows).max().unwrap_or(1).max(1) as f64;
    bars.iter()
        .enumerate()
        .map(|(i, b)| {
            let height = (b.rows as f64 / most * inner.3).max(1.0);
            (
                inner.0 + i as f64 * width,
                inner.1 + inner.3 - height,
                (width - 1.0).max(1.0),
                height,
            )
        })
        .collect()
}

/// Lines no wider than `width` characters: broken at spaces, and a word longer than a line, as JSON
/// often is, broken after a comma.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut out = Vec::new();
    for line in text.lines() {
        let mut current = String::new();
        for word in line.split(' ') {
            let word: Vec<char> = word.chars().collect();
            let used = current.chars().count();
            if used > 0 && used + 1 + word.len() <= width {
                current.push(' ');
                current.extend(word.iter());
                continue;
            }
            if used > 0 {
                out.push(std::mem::take(&mut current));
            }
            // A word longer than a line, as JSON is, breaks after its last comma that fits, so
            // numbers and names stay whole, and only where there's none, at the edge.
            let mut rest: &[char] = &word;
            while rest.len() > width {
                let cut = rest[..width]
                    .iter()
                    .rposition(|c| *c == ',')
                    .map_or(width, |i| i + 1);
                out.push(rest[..cut].iter().collect());
                rest = &rest[cut..];
            }
            current = rest.iter().collect();
        }
        out.push(current);
    }
    out
}

/// At most `lines` of wrapped text, with a last line saying how many more there were.
pub fn fit(text: &str, lines: usize) -> String {
    let wrapped = wrap(text, PANEL_WRAP);
    if wrapped.len() <= lines {
        return wrapped.join("\n");
    }
    let mut kept: Vec<String> = wrapped[..lines - 1].to_vec();
    kept.push(format!(
        "... and {} more lines",
        wrapped.len() - (lines - 1)
    ));
    kept.join("\n")
}

/// The stage a tick is in, by name, or none once the keys drive it.
pub fn stage_at(tick: u64) -> &'static str {
    STAGES
        .iter()
        .rev()
        .find(|(_, at)| tick >= *at)
        .map_or(STAGES[0].0, |(name, _)| name)
}

/// What the diff panel says of a diff: how many components changed and what else did, then the start
/// of the JSON.
pub fn diff_summary(diff: &str) -> String {
    let changed = diff
        .split_once("\"changed\":[")
        .and_then(|(_, rest)| rest.split_once(",\"relations\""))
        .map_or(0, |(entities, _)| entities.matches("\"fields\":").count());
    let empty = |key: &str| diff.contains(&format!("\"{key}\":[]"));
    let resources = diff.split_once("\"resources\":").map_or("", |(_, rest)| {
        rest.split_once(",\"signals\"").map_or(rest, |(r, _)| r)
    });
    format!(
        "{changed} components changed, field by field; spawned {}, despawned {}.\nresources: {resources}\n\nthe JSON, {} bytes:\n{}",
        if empty("spawned") { "none" } else { "some" },
        if empty("despawned") { "none" } else { "some" },
        diff.len(),
        if diff.chars().count() > 1_200 {
            format!("{}...", diff.chars().take(1_200).collect::<String>())
        } else {
            diff.to_owned()
        }
    )
}

/// The panel's title and body for what the market is doing now.
pub fn panel(market: &Market) -> (String, String) {
    let tick = market.tick();
    let world = market.world();
    let ring = market.rewind();
    let bars = market.bars();
    let bases = bars.iter().filter(|b| b.base).count();
    let base_rows = bars.iter().rev().find(|b| b.base).map_or(0, |b| b.rows);
    let delta_rows = bars.iter().rev().find(|b| !b.base).map_or(0, |b| b.rows);
    let ring_line = format!(
        "ring: {} of {} snapshots, {bases} bases; a base holds {base_rows} rows and a delta {delta_rows}, of {} in the world",
        ring.len(),
        ring.capacity(),
        market.walkers().len() + market.goods().len()
    );
    if market.is_manual() {
        return (
            "Your turn: the keys drive the market".to_owned(),
            format!(
                "left / right: scrub the ring a snapshot at a time\nspace: resume from the scrub head, dropping what came after\nT: spawn {} villagers from their template\nS: save the world; L: load what was saved\n\n{ring_line}",
                crate::sim::BURST
            ),
        );
    }
    if tick < 300 {
        let goods = if tick >= crate::sim::GOODS_TICK {
            format!(
                "{} Goods in one spawn_template call. The tall delta after it holds the goods' new chunks; after that, deltas hold only the walkers' chunks",
                crate::sim::GOODS
            )
        } else {
            "the goods come at tick 60".to_owned()
        };
        let merchant = world.template_json("Merchant").unwrap_or_default();
        let goods_json = world.template_json("Goods").unwrap_or_default();
        return (
            "Templates: the market fills from traits".to_owned(),
            format!(
                "spawned from trait templates: 1600 Villager, 300 Merchant, 100 Guard; {goods}\n\nMerchant inherits from Villager and overrides fields; compiled (template_json):\n{merchant}\n\nGoods:\n{goods_json}"
            ),
        );
    }
    if tick <= LIVE_END {
        return (
            "Live: a snapshot every step".to_owned(),
            format!(
                "{ring_line}\nbases hold every row; deltas hold only the walkers' chunks, since the goods don't move\n\nwalker {} (entity_json):\n{}",
                crate::sim::SHOWN_WALKER,
                market.walker_json().unwrap_or("none")
            ),
        );
    }
    if tick <= FORWARD_TICK {
        let head = market.head().unwrap_or(0);
        let step = ring.step_at(head).unwrap_or(0);
        let recorded = market.recorded_hash(step);
        let hash = market.hash();
        let verdict = match recorded {
            Some(r) if r == hash => "the same",
            Some(_) => "DIFFERENT",
            None => "not recorded",
        };
        let direction = if tick <= BACK_TICK { "back" } else { "forward" };
        return (
            format!("Rewind: scrubbing {direction} through the ring"),
            format!(
                "showing snapshot {head}, step {step}, restored into a fresh world\n\nrestored hash:          {hash:016x}\nrecorded live at {step}: {}\nthey're {verdict}\n\n{ring_line}",
                recorded.map_or("-".to_owned(), |r| format!("{r:016x}"))
            ),
        );
    }
    if tick <= RESUME_TICK {
        let newest = ring.len().saturating_sub(1);
        let (from, to) = (
            ring.step_at(newest.saturating_sub(SCRUB_BACK)).unwrap_or(0),
            ring.step_at(newest).unwrap_or(0),
        );
        return (
            format!("Diff: step {from} to step {to}"),
            format!(
                "the JSON's from and to are places in the ring: {} is step {from}, {newest} is step {to}\n\n{}",
                newest.saturating_sub(SCRUB_BACK),
                diff_summary(market.diff().unwrap_or(""))
            ),
        );
    }
    if tick < SAVE_TICK {
        let Some(resumed) = market.resumed() else {
            return (String::new(), String::new());
        };
        return (
            "Resume: a different future".to_owned(),
            format!(
                "resumed from step {}, dropping the {} snapshots after it\nthe festival is on now: everyone heads for the middle\n\nstep {}, hash {:016x}\nthe first timeline at step {}: {}\nthey {}\n\nthe base at step {} begins the resumed timeline: a restored world lays its chunks out afresh, so its first snapshot is a base\n\n{ring_line}",
                resumed.from_step,
                resumed.dropped,
                market.step_number(),
                market.hash(),
                resumed.from_step + crate::sim::RESUMED_STEPS,
                resumed
                    .original_end
                    .map_or("-".to_owned(), |h| format!("{h:016x}")),
                if resumed.original_end == Some(market.hash()) {
                    "are the same"
                } else {
                    "differ"
                },
                resumed.from_step + 1
            ),
        );
    }
    let Some(checked) = market.checked() else {
        return ("Save, migrate, lint".to_owned(), String::new());
    };
    (
        "Save, migrate, lint".to_owned(),
        format!(
            "save: {} bytes in {:.1} ms; load into a fresh world: {:.1} ms\nhash before {:016x}, after loading {:016x}: {}\n\n{}\n\n{}",
            checked.bytes,
            checked.save_ms,
            checked.load_ms,
            checked.hash_before,
            checked.hash_after,
            if checked.hash_before == checked.hash_after {
                "the same"
            } else {
                "DIFFERENT"
            },
            checked.migrated,
            checked.lint
        ),
    )
}

/// What the timeline's caption says.
pub fn timeline_text(market: &Market) -> String {
    let bars = market.bars();
    let (first, last) = (
        bars.first().map_or(0, |b| b.step),
        bars.last().map_or(0, |b| b.step),
    );
    let head = market
        .head()
        .and_then(|i| bars.get(i))
        .map_or("live".to_owned(), |b| format!("step {}", b.step));
    format!(
        "rewind ring: steps {first} to {last}, a bar per snapshot, its height the rows held (violet: deltas; orange: bases; white: the scrub head); head: {head}"
    )
}

/// What the caption under the title says: the stage, and what's shown.
pub fn caption(market: &Market) -> String {
    let step = market.shown_step();
    let shown = if market.head().is_some() {
        format!("showing step {step}, restored from the ring")
    } else if market.is_holding() {
        format!("the live market, held at step {step}")
    } else {
        format!("the live market at step {step}")
    };
    format!(
        "{}: timeline tick {}; {shown}; {} walkers, {} goods",
        stage_title(market.tick()),
        market.tick(),
        market.walkers().len(),
        market.goods().len()
    )
}

/// A stage's name as the caption gives it.
pub fn stage_title(tick: u64) -> &'static str {
    match stage_at(tick) {
        "1-market-fills" => "Stage 1, the market fills",
        "2-live" => "Stage 2, live",
        "3-scrubbed-back" => "Stage 3, scrubbed back",
        "4-scrubbed-forward" => "Stage 4, scrubbed forward",
        "5-diff" => "Stage 5, diff",
        "6-resumed" => "Stage 6, resumed",
        _ => "Stage 7, save, migrate, lint",
    }
}

/// What the line under the floor says the colours are.
pub fn legend_text() -> &'static str {
    "walkers: green villagers, gold merchants, blue guards; goods (squares): tan crates, olive sacks, mauve stalls"
}

fn sprite(texture: TextureId, size: (f64, f64), anchor: (f64, f64), tint: Color) -> Visual {
    let side = if texture == DOT { 16.0 } else { 4.0 };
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

/// A tint at an opacity. The renderer blends tints premultiplied, so the colour is scaled by it.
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

/// Loads what the view draws with, and the title.
pub fn load(gpu: &Gpu, renderer: &mut Renderer) -> Result<(), String> {
    let mut atlas = AtlasBuilder::default();
    atlas.add(DOT, dot_image()?);
    atlas.add(SOLID, Image::new((4, 4), vec![255; 4 * 4 * 4])?);
    renderer.load_atlas(gpu, &atlas)?;
    renderer.set_overlay_margin(OVERLAY_MARGIN);
    let page = Image::decode_png(PAGE)?;
    renderer.add_font(gpu, FONT, Font::parse(METRICS)?, &[page])?;
    renderer.set_text(TITLE_TEXT, TextSpec::new(FONT, "Rewind: ECS Phase 3", 28.0))?;
    set_overlay(renderer, true)
}

/// Shows or hides the frame-timing overlay, in the top right, clear of the timeline.
pub fn set_overlay(renderer: &mut Renderer, on: bool) -> Result<(), String> {
    renderer.set_overlay(on.then_some(Overlay {
        font: FONT,
        size: 16.0,
        corner: Corner::TopRight,
    }))
}

/// The retained scene, in pools that grow as they need to.
pub struct RewindView {
    scene: Scene,
    walkers: Vec<NodeId>,
    goods: Vec<NodeId>,
    /// How many goods were last placed, so they're placed again only when that changes.
    goods_placed: usize,
    bars: Vec<NodeId>,
    /// The scrub head: a line through the bars, and a dot under them.
    head: [NodeId; 2],
}

impl Default for RewindView {
    fn default() -> RewindView {
        RewindView::new()
    }
}

impl RewindView {
    pub fn new() -> RewindView {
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
        text(&mut scene, TITLE_TEXT, (FLOOR.0, 16.0));
        text(&mut scene, CAPTION_TEXT, (FLOOR.0 + 330.0, 24.0));
        text(
            &mut scene,
            PANEL_TITLE_TEXT,
            (PANEL.0 + 12.0, PANEL.1 + 10.0),
        );
        text(&mut scene, PANEL_TEXT, (PANEL.0 + 12.0, PANEL.1 + 44.0));
        text(
            &mut scene,
            TIMELINE_TEXT,
            (TIMELINE.0 + 10.0, TIMELINE.1 + 6.0),
        );
        let shade = color(SHADE, 1.0);
        for (left, top, width, height) in [FLOOR, PANEL, TIMELINE] {
            scene.add(
                Pass::Screen,
                None,
                0,
                sprite(SOLID, (width, height), (0.0, 0.0), shade),
                at(left, top),
            );
        }
        let head = [
            scene.add(
                Pass::Screen,
                None,
                3,
                sprite(
                    SOLID,
                    (3.0, TIMELINE.3 - 40.0),
                    (0.5, 0.0),
                    color(HEAD, 1.0),
                ),
                Transform::IDENTITY,
            ),
            scene.add(
                Pass::Screen,
                None,
                3,
                sprite(DOT, (9.0, 9.0), (0.5, 0.5), color(HEAD, 1.0)),
                Transform::IDENTITY,
            ),
        ];
        for handle in head {
            scene.set_visible(handle, false);
        }
        text(
            &mut scene,
            LEGEND_TEXT,
            (FLOOR.0 + 10.0, FLOOR.1 + FLOOR.3 + 8.0),
        );
        RewindView {
            scene,
            walkers: Vec::new(),
            goods: Vec::new(),
            goods_placed: usize::MAX,
            bars: Vec::new(),
            head,
        }
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Places everything as the market shows it now.
    pub fn sync(&mut self, market: &Market) {
        let scene = &mut self.scene;
        // Walkers: a dot each, in its role's colour.
        let shown = market.walkers();
        while self.walkers.len() < shown.len() {
            self.walkers.push(scene.add(
                Pass::Screen,
                None,
                2,
                sprite(DOT, (WALKER, WALKER), (0.5, 0.5), Color::WHITE),
                Transform::IDENTITY,
            ));
        }
        for (i, handle) in self.walkers.iter().enumerate() {
            match shown.get(i) {
                Some(w) => {
                    let (x, y) = floor_point(w.at);
                    scene.set_visual(
                        *handle,
                        sprite(
                            DOT,
                            (WALKER, WALKER),
                            (0.5, 0.5),
                            color(role_color(w.role), 1.0),
                        ),
                    );
                    scene.teleport(*handle, at(x, y));
                    scene.set_visible(*handle, true);
                }
                None => {
                    scene.set_visible(*handle, false);
                }
            }
        }
        // Goods: placed again only when how many there are changes, since they never move.
        let goods = market.goods();
        if goods.len() != self.goods_placed {
            while self.goods.len() < goods.len() {
                self.goods.push(scene.add(
                    Pass::Screen,
                    None,
                    1,
                    sprite(SOLID, (GOOD, GOOD), (0.5, 0.5), Color::WHITE),
                    Transform::IDENTITY,
                ));
            }
            for (i, handle) in self.goods.iter().enumerate() {
                match goods.get(i) {
                    Some(g) => {
                        let (x, y) = floor_point(g.at);
                        scene.set_visual(
                            *handle,
                            sprite(
                                SOLID,
                                (GOOD, GOOD),
                                (0.5, 0.5),
                                color(GOODS[usize::from(g.kind) % 3], 1.0),
                            ),
                        );
                        scene.teleport(*handle, at(x, y));
                        scene.set_visible(*handle, true);
                    }
                    None => {
                        scene.set_visible(*handle, false);
                    }
                }
            }
            self.goods_placed = goods.len();
        }
        // The timeline: a bar per snapshot, and the head.
        let bars = market.bars();
        let rects = bar_rects(&bars, market.rewind().capacity());
        while self.bars.len() < rects.len() {
            self.bars.push(scene.add(
                Pass::Screen,
                None,
                2,
                sprite(SOLID, (1.0, 1.0), (0.0, 0.0), Color::WHITE),
                Transform::IDENTITY,
            ));
        }
        for (i, handle) in self.bars.iter().enumerate() {
            match (rects.get(i), bars.get(i)) {
                (Some((x, y, w, h)), Some(bar)) => {
                    let tint = if bar.base { BASE_BAR } else { DELTA_BAR };
                    scene.set_visual(
                        *handle,
                        sprite(SOLID, (*w, *h), (0.0, 0.0), color(tint, 1.0)),
                    );
                    scene.teleport(*handle, at(*x, *y));
                    scene.set_visible(*handle, true);
                }
                _ => {
                    scene.set_visible(*handle, false);
                }
            }
        }
        match market.head().and_then(|i| rects.get(i)) {
            Some((x, _, w, _)) => {
                let middle = x + w / 2.0;
                scene.teleport(self.head[0], at(middle, TIMELINE.1 + 30.0));
                scene.teleport(self.head[1], at(middle, TIMELINE.1 + TIMELINE.3 - 5.0));
                for handle in self.head {
                    scene.set_visible(handle, true);
                }
            }
            None => {
                for handle in self.head {
                    scene.set_visible(handle, false);
                }
            }
        }
    }

    /// Writes the text that changes. It needs the renderer, so it happens where the host offers one.
    pub fn set_text(&self, renderer: &mut Renderer, market: &Market) -> Result<(), String> {
        let (title, body) = panel(market);
        renderer.set_text(PANEL_TITLE_TEXT, TextSpec::new(FONT, &title, 22.0))?;
        let mut body = TextSpec::new(FONT, &fit(&body, PANEL_LINES), PANEL_SIZE);
        body.line_height = 1.0;
        renderer.set_text(PANEL_TEXT, body)?;
        renderer.set_text(
            TIMELINE_TEXT,
            TextSpec::new(FONT, &timeline_text(market), 16.0),
        )?;
        renderer.set_text(CAPTION_TEXT, TextSpec::new(FONT, &caption(market), 18.0))?;
        renderer.set_text(LEGEND_TEXT, TextSpec::new(FONT, legend_text(), 15.0))?;
        Ok(())
    }
}

/// The floor's extent, for tests: where the market's corners are drawn.
pub fn floor_corners() -> [(f64, f64); 2] {
    [
        floor_point((-HALF.0, -HALF.1)),
        floor_point((HALF.0, HALF.1)),
    ]
}
