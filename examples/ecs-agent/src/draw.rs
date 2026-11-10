//! Agent at the wheel's picture (`DECISIONS.md`, "ECS Phase 4 gate, task suite and showcase, steps 10
//! and 11"). Left: the market floor, as Rewind draws it. Right: the agent panel, with the request log,
//! the newest answer, and, while a request waits for the person, the approval prompt. Along the bottom:
//! the agent's serving time each frame, against its 2 ms budget.

use crate::sim::{AgentScene, STAGES};
use ecs_rewind::draw::{FLOOR, fit, floor_point, role_color, wrap};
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

/// The agent panel.
pub const PANEL: (f64, f64, f64, f64) = (1220.0, 100.0, 680.0, 800.0);
/// The approval prompt, at the panel's foot.
pub const PROMPT: (f64, f64, f64, f64) = (1230.0, 760.0, 660.0, 130.0);
/// The budget strip along the bottom.
pub const STRIP: (f64, f64, f64, f64) = (20.0, 935.0, 1880.0, 125.0);
/// The strip's scale: a bar this many nanoseconds tall fills it.
pub const STRIP_NS: f64 = 4_000_000.0;
/// The agent's budget a frame, the strip's reference line.
pub const BUDGET_NS: f64 = 2_000_000.0;
/// How many frames the strip shows.
pub const STRIP_FRAMES: usize = 300;
/// The panel's text size and lines.
pub const PANEL_SIZE: f32 = 15.0;
pub const PANEL_WRAP: usize = 74;
pub const LOG_LINES: usize = 10;
pub const ANSWER_LINES: usize = 16;

const WALKER: f64 = 6.0;
const GOOD: f64 = 4.0;
const SHADE: [f32; 3] = [0.03, 0.033, 0.045];
/// The prompt's backing: a deep amber, so a waiting approval reads at a glance and white text on it
/// stays readable.
pub const PROMPT_SHADE: [f32; 3] = [0.40, 0.20, 0.0];
/// The goods' colours, brighter and further apart than Rewind's so the three kinds tell apart: tan
/// crates, olive-green sacks, mauve stalls.
pub const GOODS: [[f32; 3]; 3] = [[0.62, 0.42, 0.22], [0.42, 0.52, 0.22], [0.55, 0.30, 0.48]];
/// A frame's serving within budget, and past it.
pub const WITHIN: [f32; 3] = [0.2, 0.75, 0.95];
pub const OVER: [f32; 3] = [1.0, 0.4, 0.1];
const LINE: [f32; 3] = [0.9, 0.9, 0.9];
const OVERLAY_MARGIN: f64 = 20.0;

const DOT: TextureId = TextureId(1);
const SOLID: TextureId = TextureId(2);
const FONT: FontId = FontId(0);
const TITLE_TEXT: TextId = TextId(1);
const CAPTION_TEXT: TextId = TextId(2);
const PANEL_TITLE_TEXT: TextId = TextId(3);
const PANEL_TEXT: TextId = TextId(4);
const PROMPT_TEXT: TextId = TextId(5);
const STRIP_TEXT: TextId = TextId(6);
const LEGEND_TEXT: TextId = TextId(7);

const METRICS: &str = include_str!("../../../assets/fonts/noto-sans.msdf.txt");
const PAGE: &[u8] = include_bytes!("../../../assets/fonts/noto-sans-0.msdf.png");

/// The stage a tick is in, as the caption names it.
pub fn stage_title(tick: u64) -> &'static str {
    let name = STAGES
        .iter()
        .rev()
        .find(|(_, at)| tick >= *at)
        .map_or(STAGES[0].0, |(n, _)| n);
    match name {
        "1-inspect" => "Stage 1, find and inspect",
        "2-preview" => "Stage 2, preview an edit",
        "3-approval" => "Stage 3, the person is asked",
        "4-committed" => "Stage 4, committed",
        "5-undone" => "Stage 5, undone",
        _ => "Stage 6, paused and stepped",
    }
}

/// The caption: the stage, the tick against the market's step, and whether play is paused.
pub fn caption(scene: &AgentScene, mcp: Option<&str>) -> String {
    let play = if scene.service().is_paused() {
        "paused by the agent"
    } else {
        "playing"
    };
    let server = mcp.map_or_else(
        || "MCP server: not running here".to_owned(),
        |url| format!("MCP: {url}"),
    );
    format!(
        "{}: timeline tick {}; market step {}, {play}; {} walkers; {server}",
        stage_title(scene.tick()),
        scene.tick(),
        scene.market().step_number(),
        scene.market().walkers().len()
    )
}

/// The panel's body: the request log, newest last, then the newest answer in full.
pub fn panel_text(scene: &AgentScene) -> String {
    let log = scene.log();
    let first = log.len().saturating_sub(LOG_LINES);
    let mut out = String::from("requests, newest last (sent > answered, in timeline ticks):\n");
    for line in &log[first..] {
        let mark = if line.ok { "ok" } else { "refused" };
        out.push_str(&format!(
            "[t{} > t{}] {} {mark}\n    {}\n",
            line.sent, line.tick, line.op, line.answer
        ));
    }
    for (sent, op) in scene.pending() {
        out.push_str(&format!("[t{sent} > waiting] {op}\n"));
    }
    if let Some(newest) = log.last() {
        let full = scene.last(&newest.op).unwrap_or("");
        let shown: Vec<String> = wrap(full, PANEL_WRAP)
            .into_iter()
            .take(ANSWER_LINES)
            .collect();
        out.push_str(&format!(
            "\nthe newest answer, {}, as given at t{}:\n{}",
            newest.op,
            newest.tick,
            shown.join("\n")
        ));
    }
    fit(&out, LOG_LINES + ANSWER_LINES + 4)
}

/// The prompt's text, while a request waits for the person.
pub fn prompt_text(scene: &AgentScene) -> Option<String> {
    let approvals = scene.approvals();
    let first = approvals.first()?;
    let keys = "Y approve, N deny, A allow this session";
    let more = if approvals.len() > 1 {
        format!(" ({} more waiting)", approvals.len() - 1)
    } else {
        String::new()
    };
    // The asker on one line and the counts on the next, so no number wraps away from its noun.
    let summary = first.summary.replacen(": ", ":\n", 1);
    Some(format!("approval asked{more}:\n{summary}\n{keys}"))
}

/// The strip's caption: the newest frame's serving and the most in view.
pub fn strip_text(scene: &AgentScene) -> String {
    let frames = scene.frames();
    let shown = &frames[frames.len().saturating_sub(STRIP_FRAMES)..];
    let most = shown.iter().map(|f| f.used_ns).max().unwrap_or(0);
    let over = shown.iter().filter(|f| f.over_budget_ns > 0).count();
    let frames_word = if over == 1 { "frame" } else { "frames" };
    format!(
        "agent serving per frame, last {} frames; full height 4 ms, taller bars capped; line: the 2 ms budget; orange: past it. Most {:.2} ms; {over} {frames_word} past budget",
        shown.len(),
        most as f64 / 1e6
    )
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

/// Loads what the view draws with, and the title.
pub fn load(gpu: &Gpu, renderer: &mut Renderer) -> Result<(), String> {
    let mut atlas = AtlasBuilder::default();
    atlas.add(DOT, dot_image()?);
    atlas.add(SOLID, Image::new((4, 4), vec![255; 4 * 4 * 4])?);
    renderer.load_atlas(gpu, &atlas)?;
    renderer.set_overlay_margin(OVERLAY_MARGIN);
    let page = Image::decode_png(PAGE)?;
    renderer.add_font(gpu, FONT, Font::parse(METRICS)?, &[page])?;
    renderer.set_text(
        TITLE_TEXT,
        TextSpec::new(FONT, "Agent at the wheel: ECS Phase 4", 28.0),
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

/// The retained scene.
pub struct AgentView {
    scene: Scene,
    walkers: Vec<NodeId>,
    goods: Vec<NodeId>,
    goods_placed: usize,
    bars: Vec<NodeId>,
    prompt: [NodeId; 2],
}

impl Default for AgentView {
    fn default() -> AgentView {
        AgentView::new()
    }
}

impl AgentView {
    pub fn new() -> AgentView {
        let mut scene = Scene::new();
        let text = |scene: &mut Scene, text: TextId, (x, y): (f64, f64), layer: i32| {
            scene.add(
                Pass::Screen,
                None,
                layer,
                Visual::Text {
                    text,
                    tint: Color::WHITE,
                },
                at(x, y),
            )
        };
        text(&mut scene, TITLE_TEXT, (FLOOR.0, 16.0), 4);
        text(&mut scene, CAPTION_TEXT, (FLOOR.0 + 460.0, 24.0), 4);
        text(
            &mut scene,
            PANEL_TITLE_TEXT,
            (PANEL.0 + 12.0, PANEL.1 + 10.0),
            4,
        );
        text(&mut scene, PANEL_TEXT, (PANEL.0 + 12.0, PANEL.1 + 44.0), 4);
        text(&mut scene, STRIP_TEXT, (STRIP.0 + 10.0, STRIP.1 + 6.0), 4);
        text(
            &mut scene,
            LEGEND_TEXT,
            (FLOOR.0 + 10.0, FLOOR.1 + FLOOR.3 + 8.0),
            4,
        );
        let shade = color(SHADE, 1.0);
        for (left, top, width, height) in [FLOOR, PANEL, STRIP] {
            scene.add(
                Pass::Screen,
                None,
                0,
                sprite(SOLID, (width, height), (0.0, 0.0), shade),
                at(left, top),
            );
        }
        // The budget line, at 2 ms of the strip's 4.
        let inner = strip_inner();
        let line_y = inner.1 + inner.3 - BUDGET_NS / STRIP_NS * inner.3;
        scene.add(
            Pass::Screen,
            None,
            3,
            sprite(SOLID, (inner.2, 1.0), (0.0, 0.5), color(LINE, 0.8)),
            at(inner.0, line_y),
        );
        let prompt = [
            scene.add(
                Pass::Screen,
                None,
                5,
                sprite(
                    SOLID,
                    (PROMPT.2, PROMPT.3),
                    (0.0, 0.0),
                    color(PROMPT_SHADE, 1.0),
                ),
                at(PROMPT.0, PROMPT.1),
            ),
            text(
                &mut scene,
                PROMPT_TEXT,
                (PROMPT.0 + 10.0, PROMPT.1 + 10.0),
                6,
            ),
        ];
        for handle in prompt {
            scene.set_visible(handle, false);
        }
        AgentView {
            scene,
            walkers: Vec::new(),
            goods: Vec::new(),
            goods_placed: usize::MAX,
            bars: Vec::new(),
            prompt,
        }
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Places everything as the scene is now.
    pub fn sync(&mut self, agent: &AgentScene) {
        let market = agent.market();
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
        let frames = agent.frames();
        let shown = &frames[frames.len().saturating_sub(STRIP_FRAMES)..];
        let rects = budget_rects(shown);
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
            match (rects.get(i), shown.get(i)) {
                (Some((x, y, w, h)), Some(frame)) => {
                    let tint = if frame.over_budget_ns > 0 {
                        OVER
                    } else {
                        WITHIN
                    };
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
        let asking = agent.is_asking();
        for handle in self.prompt {
            scene.set_visible(handle, asking);
        }
    }

    /// Writes the text that changes.
    pub fn set_text(
        &self,
        renderer: &mut Renderer,
        agent: &AgentScene,
        mcp: Option<&str>,
    ) -> Result<(), String> {
        renderer.set_text(
            CAPTION_TEXT,
            TextSpec::new(FONT, &caption(agent, mcp), 18.0),
        )?;
        renderer.set_text(
            PANEL_TITLE_TEXT,
            TextSpec::new(FONT, "The agent, through the agent API", 22.0),
        )?;
        let mut body = TextSpec::new(FONT, &panel_text(agent), PANEL_SIZE);
        body.line_height = 1.0;
        renderer.set_text(PANEL_TEXT, body)?;
        let mut prompt = TextSpec::new(FONT, &prompt_text(agent).unwrap_or_default(), 16.0);
        prompt.line_height = 1.0;
        renderer.set_text(PROMPT_TEXT, prompt)?;
        renderer.set_text(STRIP_TEXT, TextSpec::new(FONT, &strip_text(agent), 16.0))?;
        Ok(())
    }
}

/// The strip's room for bars: below its caption.
fn strip_inner() -> (f64, f64, f64, f64) {
    (
        STRIP.0 + 10.0,
        STRIP.1 + 30.0,
        STRIP.2 - 20.0,
        STRIP.3 - 40.0,
    )
}

/// Each frame's bar: left, top, width and height, its height the serving time against 4 ms, capped
/// at the strip's top.
pub fn budget_rects(frames: &[engine_ecs_agent::ServeReport]) -> Vec<(f64, f64, f64, f64)> {
    let inner = strip_inner();
    let width = inner.2 / STRIP_FRAMES as f64;
    frames
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let h = (f.used_ns as f64 / STRIP_NS).min(1.0) * inner.3;
            // At least 2 px, so a quiet frame still shows as a bar.
            let h = h.max(2.0);
            (
                inner.0 + i as f64 * width,
                inner.1 + inner.3 - h,
                (width - 1.0).max(1.0),
                h,
            )
        })
        .collect()
}
