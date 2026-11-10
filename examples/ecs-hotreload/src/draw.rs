//! Change the game while it runs: the picture (`DECISIONS.md`, "ECS Phase 5 showcase"). Left: the
//! market floor, as Rewind draws it. Right: what each tier did, and the log.

use crate::sim::{HotScene, STAGES};
use ecs_rewind::draw::{FLOOR, fit, floor_point, role_color};
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::gpu::Gpu;
use engine_render::image::Image;
use engine_render::renderer::{Corner, Overlay, Renderer};
use engine_render::scene::NodeId;
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextId, TextureId, Visual};
use engine_render::text::{Font, FontId, TextSpec};
use engine_render::transform::Transform;

pub use ecs_rewind::draw::{CLEAR, VIEWPORT};

pub const PANEL: (f64, f64, f64, f64) = (1220.0, 100.0, 680.0, 800.0);
pub const PANEL_SIZE: f32 = 17.0;
pub const PANEL_LINES: usize = 38;
const WALKER: f64 = 6.0;
const GOOD: f64 = 4.0;
const SHADE: [f32; 3] = [0.03, 0.033, 0.045];
/// The goods' colours, as Agent at the wheel's: tan crates, olive-green sacks, mauve stalls.
pub const GOODS: [[f32; 3]; 3] = [[0.62, 0.42, 0.22], [0.42, 0.52, 0.22], [0.55, 0.30, 0.48]];

const DOT: TextureId = TextureId(1);
const SOLID: TextureId = TextureId(2);
const FONT: FontId = FontId(0);
const TITLE_TEXT: TextId = TextId(1);
const CAPTION_TEXT: TextId = TextId(2);
const PANEL_TITLE_TEXT: TextId = TextId(3);
const PANEL_TEXT: TextId = TextId(4);
const LEGEND_TEXT: TextId = TextId(5);

const METRICS: &str = include_str!("../../../assets/fonts/noto-sans.msdf.txt");
const PAGE: &[u8] = include_bytes!("../../../assets/fonts/noto-sans-0.msdf.png");

/// The stage a tick is in, as the caption names it.
pub fn stage_title(tick: u64, library: bool) -> &'static str {
    let name = STAGES
        .iter()
        .rev()
        .find(|(_, at)| tick >= *at)
        .map_or(STAGES[0].0, |(n, _)| n);
    match (name, library) {
        ("1-v1-running", true) => "Stage 1, the library's v1 systems running",
        ("2-v2-reloaded", true) => "Stage 2, v2 reloaded while it runs (tier 1)",
        ("1-v1-running", false) => "Stage 1, the market's own systems (tier 1 is desktop-only)",
        ("2-v2-reloaded", false) => "Stage 2, no swap here (tier 1 is desktop-only)",
        ("3-warm-restart", _) => "Stage 3, after a warm restart (tier 3)",
        _ => "Stage 4, a save loaded where a component gained a field (tier 2)",
    }
}

pub fn caption(scene: &HotScene) -> String {
    format!(
        "{}: timeline tick {}; market step {}; systems: {}; {} walkers",
        stage_title(scene.tick(), scene.has_library()),
        scene.tick(),
        scene.market().step_number(),
        scene.variant(),
        scene.market().walkers().len()
    )
}

/// The panel: each tier's report so far, then the log.
pub fn panel_text(scene: &HotScene) -> String {
    let mut out = String::new();
    let (start, swap) = scene.money_marks();
    let now = scene.money();
    let stretch = |from: crate::sim::Money, to: crate::sim::Money| {
        format!(
            "{} trades, merchants gained {} coins",
            to.trades - from.trades,
            to.merchant_coins as i64 - from.merchant_coins as i64
        )
    };
    out.push_str("tiers, in the order the timeline runs them: 1 swaps code, 3 restarts with the world, 2 loads a save into an edited type\n\n");
    match (scene.reloaded(), scene.has_library()) {
        (Some(r), _) => out.push_str(&format!(
            "tier 1, code: {} reloaded in {:.1} ms;\nits systems {} replaced the old ones by name.\nv2: walkers turn twice as often, merchants are paid double\n",
            r.variant,
            r.ms,
            r.systems.join(" and ")
        )),
        (None, true) => out.push_str("tier 1, code: v1 loaded, not yet swapped\n"),
        (None, false) => out.push_str("tier 1, code: desktop only; the market's own systems run here\n"),
    }
    match swap {
        Some(swap) => out.push_str(&format!(
            "before the swap: {}\nsince the swap: {}\n\n",
            stretch(start, swap),
            stretch(swap, now)
        )),
        None => out.push_str(&format!("so far: {}\n\n", stretch(start, now))),
    }
    match scene.restarted() {
        Some(r) => {
            let verdict = if r.hash_before == r.hash_after {
                "the same"
            } else {
                "DIFFERENT"
            };
            let route = if r.through_file {
                "in this process, through the file a relaunch reads"
            } else {
                "in the page, through bytes"
            };
            let saves = if r.save_same {
                "the same bytes, but for the change counter a load raises"
            } else {
                "DIFFERENT bytes"
            };
            let systems = r
                .systems_ms
                .map(|ms| format!("; systems back in {ms:.1} ms"))
                .unwrap_or_default();
            out.push_str(&format!(
                "tier 3, warm restart {route}:\na {}-byte save written in {:.1} ms;\nthe world restored in {:.1} ms{systems}\nview hash before {:016x}, after {:016x}: {verdict}\nsaved again after: {saves}\n\n",
                r.bytes, r.save_ms, r.restore_ms, r.hash_before, r.hash_after
            ));
        }
        None => out.push_str("tier 3, warm restart: not yet\n\n"),
    }
    match scene.field() {
        Some(f) => out.push_str(&format!(
            "tier 2, a field added: guard {}'s Stride in the running game\n{}\nthe same save loaded beside it, where Stride was edited\nto gain `boost` (StrideNext, same id ecs_rewind::sim::Stride):\n{}\nspeed 2 came from the save; boost 1 from Default (its speed is 1.2)\n\n",
            f.walker, f.before, f.after
        )),
        None => out.push_str("tier 2, a field added: not yet\n\n"),
    }
    out.push_str("log:\n");
    out.push_str(&scene.log().join("\n"));
    fit(&out, PANEL_LINES)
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

fn dot_image() -> Result<Image, String> {
    let mut rgba = Vec::with_capacity(16 * 16 * 4);
    for y in 0..16 {
        for x in 0..16 {
            let (dx, dy) = (f64::from(x) - 7.5, f64::from(y) - 7.5);
            let a = (8.0 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
            rgba.extend_from_slice(&[255, 255, 255, (a * 255.0) as u8]);
        }
    }
    Image::new((16, 16), rgba)
}

pub fn load(gpu: &Gpu, renderer: &mut Renderer) -> Result<(), String> {
    let mut atlas = AtlasBuilder::default();
    atlas.add(DOT, dot_image()?);
    atlas.add(SOLID, Image::new((4, 4), vec![255; 4 * 4 * 4])?);
    renderer.load_atlas(gpu, &atlas)?;
    renderer.set_overlay_margin(20.0);
    let page = Image::decode_png(PAGE)?;
    renderer.add_font(gpu, FONT, Font::parse(METRICS)?, &[page])?;
    renderer.set_text(
        TITLE_TEXT,
        TextSpec::new(FONT, "Change the game while it runs: ECS Phase 5", 28.0),
    )?;
    renderer.set_text(
        PANEL_TITLE_TEXT,
        TextSpec::new(FONT, "Hot reload, three tiers", 22.0),
    )?;
    renderer.set_text(
        LEGEND_TEXT,
        TextSpec::new(
            FONT,
            "walkers: green villagers, gold merchants, blue guards; goods (squares): tan crates, olive sacks, mauve stalls",
            15.0,
        ),
    )?;
    renderer.set_overlay(Some(Overlay {
        font: FONT,
        size: 16.0,
        corner: Corner::TopRight,
    }))
}

pub struct HotView {
    scene: Scene,
    walkers: Vec<NodeId>,
    goods: Vec<NodeId>,
    goods_placed: usize,
}

impl Default for HotView {
    fn default() -> HotView {
        HotView::new()
    }
}

impl HotView {
    pub fn new() -> HotView {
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
        text(&mut scene, CAPTION_TEXT, (FLOOR.0, 60.0));
        text(
            &mut scene,
            PANEL_TITLE_TEXT,
            (PANEL.0 + 12.0, PANEL.1 + 10.0),
        );
        text(&mut scene, PANEL_TEXT, (PANEL.0 + 12.0, PANEL.1 + 44.0));
        text(
            &mut scene,
            LEGEND_TEXT,
            (FLOOR.0 + 10.0, FLOOR.1 + FLOOR.3 + 8.0),
        );
        for (left, top, width, height) in [FLOOR, PANEL] {
            scene.add(
                Pass::Screen,
                None,
                0,
                sprite(SOLID, (width, height), (0.0, 0.0), color(SHADE, 1.0)),
                at(left, top),
            );
        }
        HotView {
            scene,
            walkers: Vec::new(),
            goods: Vec::new(),
            goods_placed: usize::MAX,
        }
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    pub fn sync(&mut self, hot: &HotScene) {
        let market = hot.market();
        let scene = &mut self.scene;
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
    }

    pub fn set_text(&self, renderer: &mut Renderer, hot: &HotScene) -> Result<(), String> {
        renderer.set_text(CAPTION_TEXT, TextSpec::new(FONT, &caption(hot), 18.0))?;
        let mut body = TextSpec::new(FONT, &panel_text(hot), PANEL_SIZE);
        body.line_height = 1.0;
        renderer.set_text(PANEL_TEXT, body)?;
        Ok(())
    }
}
