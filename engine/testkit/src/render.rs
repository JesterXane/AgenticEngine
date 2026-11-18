//! A recording render backend: the drawing stand-in of CLAUDE.md rule 5. It keeps every frame
//! submitted, so tests can check what would be drawn without a GPU, and [`describe`] turns a
//! frame into readable lines for asserts and for agents.

use engine_render::backend::RenderBackend;
use engine_render::color::Color;
use engine_render::light::Light;
use engine_render::scene::{Frame, PassFrame, Visual};

/// Keeps every frame it is given.
#[derive(Debug, Default)]
pub struct RecordingBackend {
    pub frames: Vec<Frame>,
}

impl RenderBackend for RecordingBackend {
    fn submit(&mut self, frame: &Frame) {
        self.frames.push(frame.clone());
    }
}

fn tint(color: Color) -> String {
    if color == Color::WHITE {
        String::new()
    } else {
        format!(
            " tint ({:.2}, {:.2}, {:.2}, {:.2})",
            color.r, color.g, color.b, color.a
        )
    }
}

fn distortion_kind(d: &engine_render::distortion::Distortion) -> &'static str {
    use engine_render::distortion::Distortion;
    match d {
        Distortion::Texture { .. } => "texture",
        Distortion::Haze { .. } => "haze",
        Distortion::Ring { .. } => "ring",
    }
}

fn describe_pass(name: &str, pass: &PassFrame, lines: &mut Vec<String>) {
    for item in &pass.items {
        let (x, y) = pass.view.apply(item.transform.apply((0.0, 0.0)));
        // A projective ground (track G, M5 step 6) has no place on screen of its own: its floor
        // rectangle, plane and tile instead. A ground node draws only its ground.
        if let Some(draw) = &item.ground {
            let g = draw.ground;
            let detail = g.detail.map_or(String::new(), |d| {
                format!(
                    ", detail texture {} tiles {:.2} by {:.2}",
                    d.texture.0, d.tile.0, d.tile.1
                )
            });
            lines.push(format!(
                "{name} layer {}: ground texture {} over x {:.2} to {:.2}, depth {:.2} to {:.2} at y {:.2}, tiles {:.2} by {:.2}{detail}{}",
                item.layer,
                g.texture.0,
                g.x.0,
                g.x.1,
                g.depth.0,
                g.depth.1,
                g.y,
                g.tile.0,
                g.tile.1,
                tint(g.tint)
            ));
            continue;
        }
        let (kind, color) = match &item.visual {
            Visual::Group => continue,
            Visual::Sprite(s) => (format!("sprite texture {}", s.texture.0), s.tint),
            Visual::Mesh { mesh, tint } => (format!("mesh {}", mesh.0), *tint),
            Visual::Text { text, tint } => (format!("text {}", text.0), *tint),
            Visual::Ray(r) => (format!("ray {:.2} long", r.length), r.color),
            Visual::Light(Light::Point(l)) => (format!("light radius {:.2}", l.radius), l.color),
            Visual::Light(Light::Sprite(s)) => {
                (format!("light sprite texture {}", s.texture.0), s.tint)
            }
            Visual::Light(Light::Mesh { mesh, tint }) => (format!("light mesh {}", mesh.0), *tint),
            Visual::Light(Light::Ray(r)) => (format!("light ray {:.2} long", r.length), r.color),
            Visual::Distortion(d) => (format!("distortion {}", distortion_kind(d)), Color::WHITE),
            Visual::Particles(e) => (
                format!("particles seed {} slots {}", e.seed, e.slots()),
                e.color.0,
            ),
            Visual::Water(w) => (format!("water {:.2} x {:.2}", w.size.0, w.size.1), w.tint),
            Visual::Glint(g) => (format!("glint {:.2} seed {}", g.size, g.seed), g.color),
            Visual::Shaft(s) => (format!("shaft radius {:.2}", s.radius), s.color),
        };
        let tinted = tint(color);
        lines.push(format!(
            "{name} layer {}: {kind} at ({x:.2}, {y:.2}){tinted}",
            item.layer
        ));
    }
}

/// One line per item in draw order (world pass, then screen pass): its pass, layer, what it
/// draws, where its origin lands in logical viewport pixels, and any tint other than white.
/// With the `debug-view` feature, then one line per debug overlay shape, in world units.
pub fn describe(frame: &Frame) -> Vec<String> {
    let mut lines = Vec::new();
    describe_pass("world", &frame.world, &mut lines);
    describe_pass("screen", &frame.screen, &mut lines);
    #[cfg(feature = "debug-view")]
    describe_debug(&frame.debug, &mut lines);
    lines
}

#[cfg(feature = "debug-view")]
fn describe_debug(shapes: &[engine_render::debug::DebugShape], lines: &mut Vec<String>) {
    use engine_render::debug::{DebugKind, DebugShape};
    let name = |kind: DebugKind| match kind {
        DebugKind::Solid => "solid",
        DebugKind::Tile => "tile",
        DebugKind::Actor => "actor",
        DebugKind::Slope => "slope",
        DebugKind::GroundLine => "ground line",
        DebugKind::Hurt => "hurt",
        DebugKind::Hit => "hit",
        DebugKind::CameraBounds => "camera bounds",
        DebugKind::CameraRegion => "camera region",
        DebugKind::LightRadius => "light radius",
        DebugKind::LightCore => "light core",
        DebugKind::SpriteBounds => "sprite bounds",
        DebugKind::SpriteAnchor => "sprite anchor",
        DebugKind::Trigger => "trigger",
        DebugKind::Arc => "arc",
    };
    let point = |(x, y): (f64, f64)| format!("({x:.2}, {y:.2})");
    for shape in shapes {
        lines.push(match shape {
            DebugShape::Box { kind, rect } => format!(
                "debug {}: box {} to {}",
                name(*kind),
                point((rect.x, rect.y)),
                point((rect.x + rect.width, rect.y + rect.height))
            ),
            DebugShape::Line { kind, from, to } => format!(
                "debug {}: line {} to {}",
                name(*kind),
                point(*from),
                point(*to)
            ),
            DebugShape::Polygon { kind, points } => {
                let points: Vec<String> = points.iter().map(|&p| point(p)).collect();
                format!("debug {}: polygon {}", name(*kind), points.join(" "))
            }
            DebugShape::Circle {
                kind,
                centre,
                radius,
            } => format!(
                "debug {}: circle at {} radius {radius:.2}",
                name(*kind),
                point(*centre)
            ),
            DebugShape::Cross { kind, at } => {
                format!("debug {}: cross at {}", name(*kind), point(*at))
            }
        });
    }
}
