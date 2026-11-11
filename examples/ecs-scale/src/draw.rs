//! Every target, every tier: the picture (`DECISIONS.md`, "ECS Phase 7 steps 6, 7 and 9"). Left, every
//! entity as an instanced dot (the owner's choice, even at 1M). Right, the frame times, the ECS's share and
//! the scene's counts.

use crate::Scene;
use crate::show::{Dot, Kind, Show};
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::gpu::Gpu;
use engine_render::image::Image;
use engine_render::renderer::{Corner, Overlay, Renderer};
use engine_render::scene::NodeId;
use engine_render::scene::{Pass, Rect, Scene as Drawn, Sprite, TextId, TextureId, Visual};
use engine_render::text::{Font, FontId, TextSpec};
use engine_render::transform::Transform;

pub const VIEWPORT: (f64, f64) = (1920.0, 1080.0);
pub const CLEAR: Color = Color {
    r: 0.07,
    g: 0.075,
    b: 0.09,
    a: 1.0,
};
/// Where the entities are drawn: left, top, width, height.
pub const FLOOR: (f64, f64, f64, f64) = (20.0, 100.0, 1180.0, 900.0);
pub const PANEL: (f64, f64, f64, f64) = (1220.0, 100.0, 680.0, 900.0);
const SHADE: [f32; 3] = [0.03, 0.033, 0.045];
const DOT_SIZE: f64 = 3.0;

const SOLID: TextureId = TextureId(1);
const FONT: FontId = FontId(0);
const TITLE_TEXT: TextId = TextId(1);
const CAPTION_TEXT: TextId = TextId(2);
const PANEL_TEXT: TextId = TextId(3);
const LEGEND_TEXT: TextId = TextId(4);

const METRICS: &str = include_str!("../../../assets/fonts/noto-sans.msdf.txt");
const PAGE: &[u8] = include_bytes!("../../../assets/fonts/noto-sans-0.msdf.png");

/// Each kind's colour: Near gold, Mid green, Far awake blue, Far asleep dim blue, particles orange.
pub fn color_of(kind: Kind) -> [f32; 3] {
    match kind {
        Kind::Near => [0.95, 0.78, 0.25],
        Kind::Mid => [0.45, 0.80, 0.45],
        Kind::FarAwake => [0.45, 0.65, 0.95],
        Kind::FarAsleep => [0.22, 0.30, 0.48],
        Kind::Particle => [0.98, 0.55, 0.20],
        Kind::Camera => [1.0, 1.0, 1.0],
    }
}

/// A scene point on the floor. The village is centred and scaled by its reach; particles by their
/// emitters' span.
pub fn floor_point(scene: Scene, at: (f32, f32), reach: f32) -> (f64, f64) {
    let (left, top, width, height) = FLOOR;
    let (u, v) = match scene {
        // One scale for both axes, so the round village and its distance tiers stay round.
        Scene::Village => {
            let r = f64::from(reach.max(1.0)) * 1.05;
            let squeeze = height / width;
            (
                f64::from(at.0) / r * 0.5 * squeeze + 0.5,
                0.5 - f64::from(at.1) / r * 0.5,
            )
        }
        // The emitters' ring is at y 100 to 300; this centres it.
        _ => (
            (f64::from(at.0) + 600.0) / 1200.0,
            1.0 - (f64::from(at.1) + 150.0) / 600.0,
        ),
    };
    (
        left + u.clamp(0.0, 1.0) * width,
        top + v.clamp(0.0, 1.0) * height,
    )
}

pub fn caption(show: &Show) -> String {
    let note = match show.scene {
        Scene::ParticlesPooled => "; the same particles as churn, only reused by enable bits",
        Scene::ParticlesChurn => "; dead particles despawned and new ones spawned",
        Scene::Village => "; white bar: the camera the tiers follow",
    };
    format!(
        "{} build: {} at {} entities, every one drawn; step {}{note}",
        show.build,
        show.scene.name(),
        show.size,
        show.frames()
    )
}

/// The legend for a scene, naming colours as they render.
pub fn legend(scene: Scene) -> &'static str {
    match scene {
        Scene::Village => {
            "villagers: pale yellow Near (10 Hz), light green Mid (1 Hz), grey-blue Far asleep, pale blue Far awake (a moment, rarely seen)"
        }
        _ => "particles: peach, one dot each",
    }
}

fn solid(size: (f64, f64), tint: Color) -> Visual {
    Visual::Sprite(Sprite {
        texture: SOLID,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 4.0,
            height: 4.0,
        },
        size,
        anchor: (0.0, 0.0),
        tint,
    })
}

fn color([r, g, b]: [f32; 3]) -> Color {
    Color { r, g, b, a: 1.0 }
}

fn at(x: f64, y: f64) -> Transform {
    Transform {
        translation: (x, y),
        ..Transform::IDENTITY
    }
}

pub fn load(gpu: &Gpu, renderer: &mut Renderer) -> Result<(), String> {
    let mut atlas = AtlasBuilder::default();
    atlas.add(SOLID, Image::new((4, 4), vec![255; 4 * 4 * 4])?);
    renderer.load_atlas(gpu, &atlas)?;
    renderer.set_overlay_margin(20.0);
    renderer.add_font(
        gpu,
        FONT,
        Font::parse(METRICS)?,
        &[Image::decode_png(PAGE)?],
    )?;
    renderer.set_text(
        TITLE_TEXT,
        TextSpec::new(FONT, "Every target, every tier: ECS Phase 7", 28.0),
    )?;
    renderer.set_overlay(Some(Overlay {
        font: FONT,
        size: 16.0,
        corner: Corner::TopRight,
    }))
}

pub struct ScaleView {
    drawn: Drawn,
    dots: Vec<NodeId>,
}

impl Default for ScaleView {
    fn default() -> ScaleView {
        ScaleView::new()
    }
}

impl ScaleView {
    pub fn new() -> ScaleView {
        let mut drawn = Drawn::new();
        for (text, (x, y)) in [
            (TITLE_TEXT, (FLOOR.0, 16.0)),
            (CAPTION_TEXT, (FLOOR.0, 60.0)),
            (PANEL_TEXT, (PANEL.0 + 12.0, PANEL.1 + 12.0)),
            (LEGEND_TEXT, (FLOOR.0 + 10.0, FLOOR.1 + FLOOR.3 + 10.0)),
        ] {
            drawn.add(
                Pass::Screen,
                None,
                4,
                Visual::Text {
                    text,
                    tint: Color::WHITE,
                },
                at(x, y),
            );
        }
        for (left, top, width, height) in [FLOOR, PANEL] {
            drawn.add(
                Pass::Screen,
                None,
                0,
                solid((width, height), color(SHADE)),
                at(left, top),
            );
        }
        ScaleView {
            drawn,
            dots: Vec::new(),
        }
    }

    pub fn scene(&self) -> &Drawn {
        &self.drawn
    }

    /// Places a dot for every entity: 3 px up to 100K, 1 px beyond, where 3 px dots would cover each
    /// other almost entirely. The camera is a larger cross.
    pub fn sync(&mut self, scene: Scene, dots: &[Dot], reach: f32) {
        let dot = if dots.len() > 200_000 { 1.0 } else { DOT_SIZE };
        while self.dots.len() < dots.len() {
            self.dots.push(self.drawn.add(
                Pass::Screen,
                None,
                2,
                solid((DOT_SIZE, DOT_SIZE), Color::WHITE),
                Transform::IDENTITY,
            ));
        }
        for (i, handle) in self.dots.iter().enumerate() {
            match dots.get(i) {
                Some(d) => {
                    let (x, y) = floor_point(scene, d.at, reach);
                    let size = if d.kind == Kind::Camera {
                        (24.0, 4.0)
                    } else {
                        (dot, dot)
                    };
                    self.drawn
                        .set_visual(*handle, solid(size, color(color_of(d.kind))));
                    self.drawn
                        .teleport(*handle, at(x - size.0 / 2.0, y - size.1 / 2.0));
                    self.drawn.set_visible(*handle, true);
                }
                None => {
                    self.drawn.set_visible(*handle, false);
                }
            }
        }
    }

    pub fn set_text(
        &self,
        renderer: &mut Renderer,
        scene: Scene,
        caption: &str,
        panel: &str,
    ) -> Result<(), String> {
        renderer.set_text(LEGEND_TEXT, TextSpec::new(FONT, legend(scene), 16.0))?;
        renderer.set_text(CAPTION_TEXT, TextSpec::new(FONT, caption, 18.0))?;
        renderer.set_text(PANEL_TEXT, TextSpec::new(FONT, panel, 18.0))?;
        Ok(())
    }
}
