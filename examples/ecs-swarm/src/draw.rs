//! The swarm's picture: a soft dot per entity on the field, and to its right a cell per chunk, filled
//! to the chunk's occupancy and colored by its flock, above the numbers. Everything is made in code.

use crate::sim::stopwatch;
use crate::{BurstView, Dot, Flock, HALF_FIELD, Swarm};
use engine_core::world::Handle;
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
/// Where the panel starts, past the field.
pub const PANEL_X: f64 = 1420.0;
/// How many chunk cells fit across the panel.
pub const CELL_COLUMNS: u32 = 24;
/// One cell's width and height, with its gap.
pub const CELL_STEP: f64 = 20.0;
/// The most cells the panel holds, past which the numbers still count every chunk.
const MOST_CELLS: usize = 480;
const CELL_SIZE: f64 = 18.0;
const CELLS_TOP: f64 = 158.0;
/// The least a non-empty cell shows, so one row out of many doesn't read as an empty chunk.
const MIN_FILL: f64 = 6.0;
/// A dot's size on screen, a little wider than it looks since its edge is soft. A dot with its
/// enable bit on is bigger as well as brighter, so the two read apart even where dots crowd.
const DOT_SIZE: f64 = 7.0;
const DIM_DOT_SIZE: f64 = 4.0;
const MOST_BURSTS: usize = 2048;

const DOT: TextureId = TextureId(1);
const SOLID: TextureId = TextureId(2);
const FONT: FontId = FontId(0);
const TITLE_TEXT: TextId = TextId(1);
const HUD_TEXT: TextId = TextId(2);

const METRICS: &str = include_str!("../../../assets/fonts/noto-sans.msdf.txt");
const PAGE: &[u8] = include_bytes!("../../../assets/fonts/noto-sans-0.msdf.png");

/// Each flock's color, in linear light.
const FLOCK_COLORS: [[f32; 3]; 3] = [[1.0, 0.32, 0.16], [0.16, 0.62, 1.0], [0.44, 0.95, 0.32]];

fn dot_visual(flock: u32, glow: bool) -> Visual {
    let [r, g, b] = FLOCK_COLORS[flock as usize];
    let strength = if glow { 1.0 } else { 0.16 };
    let size = if glow { DOT_SIZE } else { DIM_DOT_SIZE };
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
        tint: Color::glow(r * strength, g * strength, b * strength),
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
    let mut title = TextSpec::new(
        FONT,
        "one cell per chunk, filled by occupancy,\n\
         colored by flock; first 3 cells: anchors\n\
         bright dot: enable bit on; dim dot: off\n\
         large glow: a sparse burst",
        20.0,
    );
    title.line_height = 1.2;
    renderer.set_text(TITLE_TEXT, title)?;
    renderer.set_text(HUD_TEXT, TextSpec::new(FONT, "", 22.0))?;
    renderer.set_overlay(Some(Overlay {
        font: FONT,
        size: 18.0,
        corner: Corner::BottomRight,
    }))
}

/// The numbers beside the swarm. "Row chunks" leaves out the anchors' chunks, whose much larger
/// capacity would otherwise skew the percentage.
pub fn hud_text(swarm: &Swarm) -> String {
    let world = swarm.world();
    let stats = world.chunk_stats();
    // The swarm's rows hold more data than the anchors, so theirs is the smallest capacity.
    let per_chunk = stats.iter().map(|s| s.capacity).min().unwrap_or(0);
    let row_chunks: Vec<_> = stats.iter().filter(|s| s.capacity == per_chunk).collect();
    let rows: u32 = row_chunks.iter().map(|s| s.len).sum();
    let in_use = row_chunks.iter().filter(|s| s.len > 0).count();
    let fill = if in_use == 0 {
        0.0
    } else {
        f64::from(rows) * 100.0 / (in_use as f64 * f64::from(per_chunk))
    };
    let report = swarm.report();
    let [a, b, c] = [0, 1, 2].map(|flock| swarm.flock_pull(flock));
    format!(
        "{stage}  (step {step})\n\
         entities  {alive}\n\
         row chunks  {total}, {in_use} in use, those {fill:.1}% full\n\
         rows per chunk  {per_chunk}\n\
         archetypes  {archetypes}\n\
         ecs step  {ms:.2} ms (this step)\n\
         chunks that aged  {touched}, skipped {skipped}\n\
         commands  {expired} expired this step\n\
         enable bits flipped  {toggled}, rows moved {moves}\n\
         sparse bursts  {bursts} new, {burst_total} added so far\n\
         shared values  {shared} for {alive} rows\n\
         flock pull (shared)  {a} / {b} / {c}",
        stage = swarm.stage().name(),
        step = swarm.step_number(),
        alive = swarm.alive(),
        total = row_chunks.len(),
        archetypes = world.archetype_count(),
        ms = report.step_ms,
        touched = report.chunks_touched,
        skipped = report.chunks_skipped,
        expired = report.expired,
        toggled = report.toggled,
        moves = report.row_moves,
        bursts = report.bursts,
        burst_total = world.churn::<crate::Burst>().adds,
        shared = world.shared_value_count::<crate::Stats>(),
    )
}

/// The retained scene: pools of nodes that follow the simulation, outside its state.
pub struct SwarmView {
    scene: Scene,
    dots: Vec<Handle>,
    /// What each dot node last showed: its flock and glow, or hidden.
    dot_shown: Vec<Option<(u32, bool)>>,
    visible_dots: usize,
    bursts: Vec<Handle>,
    cells: Vec<(Handle, Handle)>,
    visible_cells: usize,
    dot_list: Vec<Dot>,
    burst_list: Vec<BurstView>,
    /// How long the last sync took, in milliseconds. Not part of the simulation's state.
    sync_ms: f64,
}

impl Default for SwarmView {
    fn default() -> SwarmView {
        SwarmView::new()
    }
}

/// The world position of the view's center, so the field sits left of the panel.
fn view_center() -> (f64, f64) {
    (VIEWPORT.0 / 2.0 - HALF_FIELD.0 - 10.0, 0.0)
}

impl SwarmView {
    pub fn new() -> SwarmView {
        let mut scene = Scene::new();
        scene.teleport_view(View {
            center: view_center(),
            zoom: 1.0,
        });
        scene.add(
            Pass::Screen,
            None,
            0,
            Visual::Text {
                text: TITLE_TEXT,
                tint: Color::WHITE,
            },
            Transform {
                translation: (PANEL_X, 16.0),
                ..Transform::IDENTITY
            },
        );
        let hud_top = CELLS_TOP + (MOST_CELLS as f64 / f64::from(CELL_COLUMNS)) * CELL_STEP + 16.0;
        scene.add(
            Pass::Screen,
            None,
            0,
            Visual::Text {
                text: HUD_TEXT,
                tint: Color::WHITE,
            },
            Transform {
                translation: (PANEL_X, hud_top),
                ..Transform::IDENTITY
            },
        );
        let (w, h) = HALF_FIELD;
        let wall = Color {
            r: 0.1,
            g: 0.11,
            b: 0.14,
            a: 1.0,
        };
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
        SwarmView {
            scene,
            dots: Vec::new(),
            dot_shown: Vec::new(),
            visible_dots: 0,
            bursts: Vec::new(),
            cells: Vec::new(),
            visible_cells: 0,
            dot_list: Vec::new(),
            burst_list: Vec::new(),
            sync_ms: 0.0,
        }
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    pub fn visible_dots(&self) -> usize {
        self.visible_dots
    }

    pub fn pooled_dots(&self) -> usize {
        self.dots.len()
    }

    pub fn visible_cells(&self) -> usize {
        self.visible_cells
    }

    pub fn sync_ms(&self) -> f64 {
        self.sync_ms
    }

    /// Makes the scene match the simulation. Dot nodes are pooled, so a row filling a gap just
    /// takes the next node, and teleport because a node's row can change from step to step.
    pub fn sync(&mut self, swarm: &mut Swarm) {
        let watch = stopwatch();
        swarm.snapshot(&mut self.dot_list, &mut self.burst_list);
        self.sync_dots();
        self.sync_bursts();
        self.sync_cells(swarm);
        self.sync_ms = watch();
    }

    fn sync_dots(&mut self) {
        while self.dots.len() < self.dot_list.len() {
            let handle = self.scene.add(
                Pass::World,
                None,
                0,
                dot_visual(0, false),
                Transform::IDENTITY,
            );
            self.dots.push(handle);
            self.dot_shown.push(None);
        }
        for (i, dot) in self.dot_list.iter().enumerate() {
            let handle = self.dots[i];
            self.scene.teleport(
                handle,
                Transform {
                    translation: (dot.x, dot.y),
                    ..Transform::IDENTITY
                },
            );
            let shown = Some((dot.flock, dot.glow));
            if self.dot_shown[i] != shown {
                if self.dot_shown[i].is_none() {
                    self.scene.set_visible(handle, true);
                }
                self.scene
                    .set_visual(handle, dot_visual(dot.flock, dot.glow));
                self.dot_shown[i] = shown;
            }
        }
        for i in self.dot_list.len()..self.dots.len() {
            if self.dot_shown[i].is_some() {
                self.scene.set_visible(self.dots[i], false);
                self.dot_shown[i] = None;
            }
        }
        self.visible_dots = self.dot_list.len();
    }

    fn sync_bursts(&mut self) {
        while self.bursts.len() < MOST_BURSTS.min(self.burst_list.len()) {
            let handle = self.scene.add(
                Pass::World,
                None,
                1,
                dot_visual(0, true),
                Transform::IDENTITY,
            );
            self.bursts.push(handle);
        }
        for (i, handle) in self.bursts.iter().enumerate() {
            let Some(burst) = self.burst_list.get(i) else {
                self.scene.set_visible(*handle, false);
                continue;
            };
            self.scene.set_visible(*handle, true);
            let [r, g, b] = FLOCK_COLORS[burst.flock as usize];
            let strength = burst.strength.clamp(0.0, 1.0) as f32;
            self.scene.set_visual(
                *handle,
                Visual::Sprite(Sprite {
                    texture: DOT,
                    source: Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 16.0,
                        height: 16.0,
                    },
                    size: (DOT_SIZE * 5.0, DOT_SIZE * 5.0),
                    anchor: (0.5, 0.5),
                    tint: Color::glow(r * strength, g * strength, b * strength),
                }),
            );
            self.scene.teleport(
                *handle,
                Transform {
                    translation: (burst.x, burst.y),
                    ..Transform::IDENTITY
                },
            );
        }
    }

    fn sync_cells(&mut self, swarm: &Swarm) {
        let world = swarm.world();
        let stats = world.chunk_stats();
        let shown = stats.len().min(MOST_CELLS);
        while self.cells.len() < shown {
            let i = self.cells.len() as u32;
            let (column, row) = (i % CELL_COLUMNS, i / CELL_COLUMNS);
            let at = (
                PANEL_X + f64::from(column) * CELL_STEP,
                CELLS_TOP + f64::from(row) * CELL_STEP + CELL_SIZE,
            );
            let place = Transform {
                translation: at,
                ..Transform::IDENTITY
            };
            let back = self.scene.add(
                Pass::Screen,
                None,
                1,
                solid_visual(
                    (CELL_SIZE, CELL_SIZE),
                    (0.0, 1.0),
                    Color {
                        r: 0.035,
                        g: 0.04,
                        b: 0.055,
                        a: 1.0,
                    },
                ),
                place,
            );
            let fill = self.scene.add(
                Pass::Screen,
                None,
                2,
                solid_visual((CELL_SIZE, CELL_SIZE), (0.0, 1.0), Color::WHITE),
                place,
            );
            self.cells.push((back, fill));
        }
        for (i, stat) in stats.iter().take(shown).enumerate() {
            let (back, fill) = self.cells[i];
            self.scene.set_visible(back, true);
            self.scene.set_visible(fill, stat.len > 0);
            let [r, g, b] = world
                .chunk_const_shared::<Flock>(stat.archetype, stat.chunk)
                .map_or([0.5, 0.5, 0.5], |flock| FLOCK_COLORS[flock.0 as usize]);
            let height = (CELL_SIZE * f64::from(stat.len) / f64::from(stat.capacity)).max(MIN_FILL);
            self.scene.set_visual(
                fill,
                solid_visual((CELL_SIZE, height), (0.0, 1.0), Color { r, g, b, a: 1.0 }),
            );
        }
        for (back, fill) in self.cells.iter().skip(shown) {
            self.scene.set_visible(*back, false);
            self.scene.set_visible(*fill, false);
        }
        self.visible_cells = shown;
    }

    /// Writes the numbers. It needs the renderer, so it happens where the host offers one.
    pub fn set_hud(&mut self, renderer: &mut Renderer, swarm: &Swarm) -> Result<(), String> {
        let text = format!("{}\nscene sync  {:.2} ms", hud_text(swarm), self.sync_ms);
        let mut spec = TextSpec::new(FONT, &text, 20.0);
        spec.line_height = 1.1;
        renderer.set_text(HUD_TEXT, spec)
    }
}
