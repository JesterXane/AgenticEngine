//! The crowd's picture: a dot per row on the field, colored by band, with the camera and its band limits
//! marked; and to the right, each band's rows and rates, the last step's systems in lanes by worker, and
//! the numbers. Everything is made in code.

use crate::sim::{BAND_NAMES, Crowd, DECLARED_HZ, Dot, HALF_FIELD, LOD_HZ, LOD_MARGIN};
use engine_core::world::Handle;
use engine_ecs::lod::Band;
use engine_ecs::schedule::Phase;
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::gpu::Gpu;
use engine_render::image::Image;
use engine_render::renderer::{Corner, Overlay, Renderer};
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextId, TextureId, View, Visual};
use engine_render::text::{Font, FontId, TextSpec};
use engine_render::transform::Transform;

/// The logical view: one world unit a logical pixel.
pub const VIEWPORT: (f64, f64) = (1920.0, 1080.0);
/// Behind everything.
pub const CLEAR: Color = Color {
    r: 0.006,
    g: 0.008,
    b: 0.016,
    a: 1.0,
};
/// Where the panel starts, past the field, and how wide it is.
pub const PANEL_X: f64 = 1420.0;
pub const PANEL_WIDTH: f64 = 480.0;
/// The lanes' place. More lanes are thinner, and a lane is never taller than [`MOST_LANE_HEIGHT`].
const LANES_TOP: f64 = 348.0;
const LANES_HEIGHT: f64 = 200.0;
/// The tallest a lane gets, with its gap, so one thread's lane doesn't fill the whole area.
pub const MOST_LANE_HEIGHT: f64 = 24.0;
/// The narrowest a system's box gets, so one that took almost no time still shows.
pub const MIN_BOX: f64 = 8.0;
/// The gap between boxes in a lane.
const BOX_GAP: f64 = 1.0;
/// A ring mark's size, and its dark outline's, so it stands out on dots of its own color.
const RING_FILL: f64 = 5.0;
const RING_OUTLINE: f64 = 8.0;
/// How tall a line of the panel's 20-point text is, measured on a render at a line height of 1.
const LINE: f64 = 27.3;
const BANDS_TOP: f64 = 62.0;
/// The most boxes the lanes draw.
const MOST_BOXES: usize = 32;

/// Each band's color in linear light and a dot's size, nearest first.
const BAND_COLORS: [[f32; 3]; 4] = [
    [1.0, 0.42, 0.12],
    [0.95, 0.85, 0.2],
    [0.16, 0.55, 1.0],
    [0.3, 0.32, 0.38],
];
const BAND_SIZES: [f64; 4] = [8.0, 6.0, 4.5, 3.5];
/// How bright a band's dots are.
const BAND_GLOW: [f32; 4] = [1.0, 0.75, 0.42, 0.42];
/// Each step phase's color in the lanes.
const PHASE_COLORS: [(Phase, [f32; 3]); 4] = [
    (Phase::Input, [0.75, 0.75, 0.8]),
    (Phase::PrePhysics, [0.25, 0.8, 0.55]),
    (Phase::Physics, [1.0, 0.45, 0.2]),
    (Phase::PostPhysics, [0.45, 0.55, 1.0]),
];

const DOT: TextureId = TextureId(1);
const SOLID: TextureId = TextureId(2);
const FONT: FontId = FontId(0);
const TITLE_TEXT: TextId = TextId(1);
const BANDS_TEXT: TextId = TextId(2);
const LANES_TEXT: TextId = TextId(3);
const HUD_TEXT: TextId = TextId(4);
const KEY_TEXT: TextId = TextId(5);

const METRICS: &str = include_str!("../../../assets/fonts/noto-sans.msdf.txt");
const PAGE: &[u8] = include_bytes!("../../../assets/fonts/noto-sans-0.msdf.png");

/// A band's dots' tint: its color at its brightness.
pub fn dot_tint(band: Band) -> [f32; 3] {
    let [r, g, b] = BAND_COLORS[band as usize];
    let glow = BAND_GLOW[band as usize];
    [r * glow, g * glow, b * glow]
}

/// A band's swatch beside its line in the panel. Low's and Off's dots are dim enough that their full
/// colors read as other colors, so their swatches are their dots' tints.
pub fn swatch_color(band: Band) -> [f32; 3] {
    match band {
        Band::Low | Band::Off => dot_tint(band),
        _ => BAND_COLORS[band as usize],
    }
}

/// The key under the numbers. A band's maximum count never binds in the showcase's frames, so the key
/// leaves it out.
pub fn key_text() -> String {
    let margin = LOD_MARGIN * 100.0;
    format!(
        "dot color: its band. White square: the camera,\n\
         white marks: where it faces. Rows well behind\n\
         it are out of view and drop one band. Dotted\n\
         rings: each band's limit; a row changes band\n\
         {margin:.0}% past one, and bands are worked out\n\
         {LOD_HZ} times a second. An out of place speck of a\n\
         nearer band: a row three times as important"
    )
}

/// What the lanes are, over them.
pub fn lanes_caption(span_ms: f64) -> String {
    format!(
        "last step's systems, first start to last end\n\
         {span_ms:.2} ms. A lane per thread, main thread on top:\n\
         white input, green pre-physics,\n\
         orange physics, blue post-physics"
    )
}

/// How far apart the heading marks are, and how many.
const HEADING_GAP: f32 = 30.0;
const HEADING_MARKS: usize = 6;

/// Points on a line ahead of the camera, the way it faces.
pub fn heading_points(camera: (f32, f32), facing: (f32, f32)) -> Vec<(f32, f32)> {
    (1..=HEADING_MARKS)
        .map(|mark| {
            let along = mark as f32 * HEADING_GAP;
            (camera.0 + facing.0 * along, camera.1 + facing.1 * along)
        })
        .collect()
}

fn dot_visual(band: usize) -> Visual {
    let [r, g, b] = BAND_COLORS[band];
    let glow = BAND_GLOW[band];
    let size = BAND_SIZES[band];
    Visual::Sprite(Sprite {
        texture: DOT,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 16.0,
            height: 16.0,
        },
        size: (size, size),
        anchor: (0.5, 0.5),
        tint: Color::glow(r * glow, g * glow, b * glow),
    })
}

fn solid_visual(size: (f64, f64), anchor: (f64, f64), tint: Color) -> Visual {
    Visual::Sprite(Sprite {
        texture: SOLID,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 4.0,
            height: 4.0,
        },
        size,
        anchor,
        tint,
    })
}

fn opaque([r, g, b]: [f32; 3]) -> Color {
    Color { r, g, b, a: 1.0 }
}

/// A dot that brightens to the middle, in straight-alpha sRGB.
fn dot_image() -> Result<Image, String> {
    let mut rgba = Vec::with_capacity(16 * 16 * 4);
    for y in 0..16 {
        for x in 0..16 {
            let (dx, dy) = (f64::from(x) - 7.5, f64::from(y) - 7.5);
            let r = (dx * dx + dy * dy).sqrt() / 8.0;
            let a = (1.0 - r).clamp(0.0, 1.0);
            rgba.extend_from_slice(&[255, 255, 255, (a * a * 255.0) as u8]);
        }
    }
    Image::new((16, 16), rgba)
}

/// Loads what the view draws with.
pub fn load(gpu: &Gpu, renderer: &mut Renderer) -> Result<(), String> {
    let mut atlas = AtlasBuilder::default();
    atlas.add(DOT, dot_image()?);
    atlas.add(SOLID, Image::new((4, 4), vec![255; 4 * 4 * 4])?);
    renderer.load_atlas(gpu, &atlas)?;
    let page = Image::decode_png(PAGE)?;
    renderer.add_font(gpu, FONT, Font::parse(METRICS)?, &[page])?;
    renderer.set_text(
        TITLE_TEXT,
        TextSpec::new(FONT, "Same frame twice: ECS Phase 1", 28.0),
    )?;
    renderer.set_text(BANDS_TEXT, TextSpec::new(FONT, "", 22.0))?;
    renderer.set_text(LANES_TEXT, TextSpec::new(FONT, "", 20.0))?;
    renderer.set_text(HUD_TEXT, TextSpec::new(FONT, "", 20.0))?;
    let mut key = TextSpec::new(FONT, &key_text(), 20.0);
    key.line_height = 1.0;
    renderer.set_text(KEY_TEXT, key)?;
    set_overlay(renderer, true)
}

/// Shows or hides the frame-timing overlay. A frame meant to compare exactly leaves it out.
pub fn set_overlay(renderer: &mut Renderer, on: bool) -> Result<(), String> {
    renderer.set_overlay(on.then_some(Overlay {
        font: FONT,
        size: 18.0,
        corner: Corner::BottomRight,
    }))
}

/// The bands' table.
pub fn bands_text(crowd: &Crowd) -> String {
    let rows = crowd.band_rows();
    let measured = crowd.measured_hz();
    let mut text = String::from("band: rows, declared, measured\n");
    for band in 0..4 {
        text.push_str(&format!(
            "        {}: {}, {} Hz, {:.1} Hz\n",
            BAND_NAMES[band], rows[band], DECLARED_HZ[band], measured[band]
        ));
    }
    text.push_str(&format!(
        "band changes since start: {}",
        crowd.band_changes()
    ));
    text
}

/// What doesn't change between thread counts: what a frame meant to compare exactly can show.
pub fn fixed_text(crowd: &Crowd) -> String {
    format!(
        "step {}\nentities {}\nworld hash {:016x}",
        crowd.step_number(),
        crowd.world().len(),
        crowd.hash()
    )
}

/// The numbers, including timings.
pub fn hud_text(crowd: &Crowd, sync_ms: f64) -> String {
    let profile = crowd.profile();
    let began = crowd.step_began_ns();
    // Only what ran in the last step: a skipped system's last run is from some earlier one.
    let systems: f64 = profile
        .systems
        .iter()
        .filter(|s| s.phase.is_some_and(|p| Phase::STEP.contains(&p)) && s.last_began_ns >= began)
        .map(|s| s.last_ns as f64 / 1e6)
        .sum();
    let steps = profile.steps.max(1) as f64;
    let fill = profile.occupancy.fill() * 100.0;
    format!(
        "{}\n\
         threads {}, deterministic {}\n\
         chunks {}, {fill:.0}% full\n\
         systems' time summed, last step {systems:.2} ms\n\
         applying commands, mean per step {:.3} ms\n\
         scene sync {sync_ms:.2} ms",
        fixed_text(crowd),
        crowd.world().threads(),
        crowd.world().is_deterministic(),
        profile.occupancy.chunks,
        profile.sync_ns as f64 / 1e6 / steps,
    )
}

/// Which lanes and when: one box for each step system run in the last step, as a fraction across the
/// lanes' width. It's a plain function so its arithmetic can be tested.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaneBox {
    pub worker: u32,
    pub start: f64,
    pub width: f64,
    pub phase: Phase,
}

/// Lays the last step's systems out. Empty if there's nothing with a time to show.
pub fn lane_boxes(crowd: &Crowd) -> (Vec<LaneBox>, f64) {
    let profile = crowd.profile();
    let began = crowd.step_began_ns();
    let current: Vec<_> = profile
        .systems
        .iter()
        .filter(|s| {
            s.phase.is_some_and(|p| Phase::STEP.contains(&p))
                && s.runs > 0
                && s.last_began_ns >= began
        })
        .collect();
    let end = current
        .iter()
        .map(|s| s.last_began_ns + s.last_ns)
        .max()
        .unwrap_or(began);
    let span = (end - began).max(1) as f64;
    let boxes = current
        .iter()
        .map(|s| LaneBox {
            worker: s.last_worker,
            start: (s.last_began_ns - began) as f64 / span,
            width: s.last_ns as f64 / span,
            phase: s.phase.unwrap_or(Phase::Physics),
        })
        .collect();
    (boxes, span / 1e6)
}

/// Where a system's box goes in the panel, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaneRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// How far apart lanes are, for this many threads.
fn lane_step(lanes: usize) -> f64 {
    (LANES_HEIGHT / lanes.max(1) as f64).min(MOST_LANE_HEIGHT)
}

/// Places boxes in the panel, in the order given. Each is at least [`MIN_BOX`] wide, and boxes in one
/// lane keep their order without covering each other, so a box can sit a little later than its system
/// began: a short system shows, at the cost of exact placement.
pub fn lane_rects(boxes: &[LaneBox], lanes: usize) -> Vec<LaneRect> {
    let step = lane_step(lanes);
    let mut rects: Vec<LaneRect> = boxes
        .iter()
        .map(|found| LaneRect {
            x: found.start * PANEL_WIDTH,
            y: LANES_TOP + f64::from(found.worker) * step,
            width: (found.width * PANEL_WIDTH).max(MIN_BOX),
            height: (step - 2.0).max(1.0),
        })
        .collect();
    let mut workers: Vec<u32> = boxes.iter().map(|found| found.worker).collect();
    workers.sort_unstable();
    workers.dedup();
    for worker in workers {
        let mut order: Vec<usize> = (0..boxes.len())
            .filter(|&i| boxes[i].worker == worker)
            .collect();
        order.sort_by(|&a, &b| boxes[a].start.total_cmp(&boxes[b].start).then(a.cmp(&b)));
        // A lane can't hold what it needs once short boxes are widened, as one thread's lane, whose
        // systems ran back to back, never can: the long boxes give up the difference, each by how far
        // it's over the narrowest.
        let gaps = BOX_GAP * order.len().saturating_sub(1) as f64;
        let need: f64 = order.iter().map(|&i| rects[i].width).sum::<f64>() + gaps;
        let spare: f64 = order.iter().map(|&i| rects[i].width - MIN_BOX).sum();
        if need > PANEL_WIDTH && spare > 0.0 {
            let shrink = ((need - PANEL_WIDTH) / spare).min(1.0);
            for &i in &order {
                rects[i].width -= (rects[i].width - MIN_BOX) * shrink;
            }
        }
        // Forward, each starts past the last one's end; then back from the panel's end, each ends
        // before the next one starts.
        let mut end = 0.0_f64;
        for &i in &order {
            rects[i].x = rects[i].x.max(end);
            end = rects[i].x + rects[i].width + BOX_GAP;
        }
        let mut limit = PANEL_WIDTH;
        for &i in order.iter().rev() {
            rects[i].x = rects[i].x.min(limit - rects[i].width).max(0.0);
            limit = rects[i].x - BOX_GAP;
        }
    }
    for rect in &mut rects {
        rect.x += PANEL_X;
    }
    rects
}

/// The retained scene: pools of nodes that follow the simulation, outside its state.
pub struct CrowdView {
    scene: Scene,
    dots: Vec<Handle>,
    shown: Vec<Option<usize>>,
    visible_dots: usize,
    camera_marks: Vec<(Handle, f32, f32)>,
    /// How many ring marks there are, each an outline under a fill.
    ring_count: usize,
    /// The marks ahead of the camera, each an outline under a fill.
    heading: Vec<Handle>,
    boxes: Vec<Handle>,
    lane_backs: Vec<Handle>,
    panel: Vec<Handle>,
    sync_ms: f64,
}

impl Default for CrowdView {
    fn default() -> CrowdView {
        CrowdView::new()
    }
}

/// The world position of the view's center, so the field sits left of the panel.
fn view_center() -> (f64, f64) {
    (VIEWPORT.0 / 2.0 - f64::from(HALF_FIELD.0) - 10.0, 0.0)
}

impl CrowdView {
    pub fn new() -> CrowdView {
        let mut scene = Scene::new();
        scene.teleport_view(View {
            center: view_center(),
            zoom: 1.0,
        });
        let mut panel = Vec::new();
        let texts = [
            (TITLE_TEXT, (PANEL_X, 16.0)),
            (BANDS_TEXT, (PANEL_X, BANDS_TOP)),
            (LANES_TEXT, (PANEL_X, 234.0)),
            (HUD_TEXT, (PANEL_X, 556.0)),
            (KEY_TEXT, (PANEL_X, 790.0)),
        ];
        for (text, at) in texts {
            panel.push(scene.add(
                Pass::Screen,
                None,
                3,
                Visual::Text {
                    text,
                    tint: Color::WHITE,
                },
                Transform {
                    translation: at,
                    ..Transform::IDENTITY
                },
            ));
        }
        // A swatch beside each band's line.
        for (row, band) in [Band::High, Band::Medium, Band::Low, Band::Off]
            .into_iter()
            .enumerate()
        {
            let at = (PANEL_X + 2.0, BANDS_TOP + (row as f64 + 1.5) * LINE + 2.0);
            panel.push(scene.add(
                Pass::Screen,
                None,
                3,
                solid_visual((22.0, 14.0), (0.0, 0.5), opaque(swatch_color(band))),
                Transform {
                    translation: at,
                    ..Transform::IDENTITY
                },
            ));
        }
        let (w, h) = (f64::from(HALF_FIELD.0), f64::from(HALF_FIELD.1));
        let wall = opaque([0.1, 0.11, 0.14]);
        let walls = [
            ((w * 2.0 + 2.0, 2.0), (-w - 1.0, -h - 1.0), (0.0, 1.0)),
            ((w * 2.0 + 2.0, 2.0), (-w - 1.0, h + 1.0), (0.0, 0.0)),
            ((2.0, h * 2.0 + 2.0), (-w - 1.0, -h - 1.0), (1.0, 0.0)),
            ((2.0, h * 2.0 + 2.0), (w + 1.0, -h - 1.0), (0.0, 0.0)),
        ];
        for (size, at, anchor) in walls {
            scene.add(
                Pass::World,
                None,
                -1,
                solid_visual(size, anchor, wall),
                Transform {
                    translation: at,
                    ..Transform::IDENTITY
                },
            );
        }
        let mut boxes = Vec::new();
        for _ in 0..MOST_BOXES {
            let handle = scene.add(
                Pass::Screen,
                None,
                3,
                solid_visual((1.0, 1.0), (0.0, 0.0), Color::WHITE),
                Transform::IDENTITY,
            );
            scene.set_visible(handle, false);
            boxes.push(handle);
        }
        CrowdView {
            scene,
            dots: Vec::new(),
            shown: Vec::new(),
            visible_dots: 0,
            camera_marks: Vec::new(),
            ring_count: 0,
            heading: Vec::new(),
            boxes,
            lane_backs: Vec::new(),
            panel,
            sync_ms: 0.0,
        }
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    pub fn visible_dots(&self) -> usize {
        self.visible_dots
    }

    pub fn sync_ms(&self) -> f64 {
        self.sync_ms
    }

    /// Each ring mark's outline and fill size, for tests.
    pub fn ring_marks(&self) -> Vec<(f64, f64)> {
        vec![(RING_OUTLINE, RING_FILL); self.ring_count]
    }

    /// Makes the scene match what the crowd gathered for this frame.
    pub fn sync(&mut self, crowd: &Crowd) {
        let began = engine_ecs::profile::now_ns();
        self.sync_dots(crowd.dots());
        self.sync_camera(crowd);
        self.sync_lanes(crowd);
        self.sync_ms = engine_ecs::profile::now_ns().saturating_sub(began) as f64 / 1e6;
    }

    fn sync_dots(&mut self, list: &[Dot]) {
        while self.dots.len() < list.len() {
            let handle = self
                .scene
                .add(Pass::World, None, 0, dot_visual(0), Transform::IDENTITY);
            self.dots.push(handle);
            self.shown.push(None);
        }
        for (i, dot) in list.iter().enumerate() {
            let handle = self.dots[i];
            self.scene.teleport(
                handle,
                Transform {
                    translation: (f64::from(dot.x), f64::from(dot.y)),
                    ..Transform::IDENTITY
                },
            );
            let band = dot.band as usize;
            if self.shown[i] != Some(band) {
                if self.shown[i].is_none() {
                    self.scene.set_visible(handle, true);
                }
                self.scene.set_visual(handle, dot_visual(band));
                self.shown[i] = Some(band);
            }
        }
        for i in list.len()..self.dots.len() {
            if self.shown[i].is_some() {
                self.scene.set_visible(self.dots[i], false);
                self.shown[i] = None;
            }
        }
        self.visible_dots = list.len();
    }

    /// Rings at each band's limit around the camera, and a line of marks ahead of it.
    fn sync_camera(&mut self, crowd: &Crowd) {
        let camera = crowd.camera();
        if self.camera_marks.is_empty() {
            let limits = crowd.settings().limits;
            for (band, limit) in limits.iter().enumerate() {
                let marks = 96;
                for mark in 0..marks {
                    let angle = f64::from(mark as f32 / marks as f32 * std::f32::consts::TAU);
                    let at = (
                        engine_core::math::cos(angle) as f32 * limit,
                        engine_core::math::sin(angle) as f32 * limit,
                    );
                    let layers = [
                        (2, RING_OUTLINE, opaque([0.0, 0.0, 0.0])),
                        (3, RING_FILL, opaque(BAND_COLORS[band])),
                    ];
                    for (layer, size, tint) in layers {
                        let handle = self.scene.add(
                            Pass::World,
                            None,
                            layer,
                            solid_visual((size, size), (0.5, 0.5), tint),
                            Transform::IDENTITY,
                        );
                        self.camera_marks.push((handle, at.0, at.1));
                    }
                    self.ring_count += 1;
                }
            }
            let center = self.scene.add(
                Pass::World,
                None,
                3,
                solid_visual((12.0, 12.0), (0.5, 0.5), Color::WHITE),
                Transform::IDENTITY,
            );
            self.camera_marks.push((center, 0.0, 0.0));
            for _ in 0..HEADING_MARKS {
                let layers = [
                    (2, RING_OUTLINE, opaque([0.0, 0.0, 0.0])),
                    (3, RING_FILL, Color::WHITE),
                ];
                for (layer, size, tint) in layers {
                    let handle = self.scene.add(
                        Pass::World,
                        None,
                        layer,
                        solid_visual((size, size), (0.5, 0.5), tint),
                        Transform::IDENTITY,
                    );
                    self.heading.push(handle);
                }
            }
        }
        let ahead = heading_points((camera.x, camera.y), (camera.facing_x, camera.facing_y));
        for (pair, (x, y)) in self.heading.chunks(2).zip(ahead) {
            let on_field = x.abs() <= HALF_FIELD.0 && y.abs() <= HALF_FIELD.1;
            for handle in pair {
                self.scene.set_visible(*handle, on_field);
                self.scene.teleport(
                    *handle,
                    Transform {
                        translation: (f64::from(x), f64::from(y)),
                        ..Transform::IDENTITY
                    },
                );
            }
        }
        for (handle, dx, dy) in &self.camera_marks {
            let (x, y) = (camera.x + dx, camera.y + dy);
            // A ring can reach past the field, where the frame has no room for it.
            let on_field = x.abs() <= HALF_FIELD.0 && y.abs() <= HALF_FIELD.1;
            self.scene.set_visible(*handle, on_field);
            self.scene.teleport(
                *handle,
                Transform {
                    translation: (f64::from(x), f64::from(y)),
                    ..Transform::IDENTITY
                },
            );
        }
    }

    fn sync_lanes(&mut self, crowd: &Crowd) {
        let lanes = crowd.world().threads().max(1) as usize;
        let step = lane_step(lanes);
        while self.lane_backs.len() < lanes {
            let i = self.lane_backs.len();
            self.lane_backs.push(self.scene.add(
                Pass::Screen,
                None,
                2,
                solid_visual(
                    (PANEL_WIDTH, (step - 2.0).max(1.0)),
                    (0.0, 0.0),
                    opaque([0.035, 0.04, 0.055]),
                ),
                Transform {
                    translation: (PANEL_X, LANES_TOP + i as f64 * step),
                    ..Transform::IDENTITY
                },
            ));
        }
        let (boxes, _) = lane_boxes(crowd);
        let rects = lane_rects(&boxes, lanes);
        for (i, handle) in self.boxes.iter().enumerate() {
            let (Some(found), Some(rect)) = (boxes.get(i), rects.get(i)) else {
                self.scene.set_visible(*handle, false);
                continue;
            };
            let color = PHASE_COLORS
                .iter()
                .find(|(phase, _)| *phase == found.phase)
                .map_or([1.0, 1.0, 1.0], |(_, color)| *color);
            self.scene.set_visible(*handle, true);
            self.scene.set_visual(
                *handle,
                solid_visual((rect.width, rect.height), (0.0, 0.0), opaque(color)),
            );
            self.scene.teleport(
                *handle,
                Transform {
                    translation: (rect.x, rect.y),
                    ..Transform::IDENTITY
                },
            );
        }
    }

    /// Hides the lanes and timing numbers, for a frame meant to compare exactly.
    pub fn hide_timings(&mut self) {
        for handle in self.boxes.iter().chain(&self.lane_backs) {
            self.scene.set_visible(*handle, false);
        }
    }

    /// Writes the panel's text. It needs the renderer, so it happens where the host offers one.
    pub fn set_text(&mut self, renderer: &mut Renderer, crowd: &Crowd) -> Result<(), String> {
        self.set_bands(renderer, crowd)?;
        let (_, span_ms) = lane_boxes(crowd);
        let mut lanes = TextSpec::new(FONT, &lanes_caption(span_ms), 20.0);
        lanes.line_height = 1.0;
        renderer.set_text(LANES_TEXT, lanes)?;
        let mut hud = TextSpec::new(FONT, &hud_text(crowd, self.sync_ms), 20.0);
        hud.line_height = 1.0;
        renderer.set_text(HUD_TEXT, hud)
    }

    /// Writes only what's the same on any thread count, for a frame meant to compare exactly.
    pub fn set_fixed_text(&mut self, renderer: &mut Renderer, crowd: &Crowd) -> Result<(), String> {
        self.set_bands(renderer, crowd)?;
        renderer.set_text(LANES_TEXT, TextSpec::new(FONT, "", 20.0))?;
        let mut hud = TextSpec::new(FONT, &fixed_text(crowd), 20.0);
        hud.line_height = 1.0;
        renderer.set_text(HUD_TEXT, hud)
    }

    fn set_bands(&self, renderer: &mut Renderer, crowd: &Crowd) -> Result<(), String> {
        let mut spec = TextSpec::new(FONT, &bands_text(crowd), 20.0);
        spec.line_height = 1.0;
        renderer.set_text(BANDS_TEXT, spec)
    }

    /// How many nodes the panel holds, for tests.
    pub fn panel_nodes(&self) -> usize {
        self.panel.len() + self.boxes.len() + self.lane_backs.len()
    }
}

/// Which color a band is drawn in, for tests.
pub fn band_color(band: Band) -> [f32; 3] {
    BAND_COLORS[band as usize]
}
