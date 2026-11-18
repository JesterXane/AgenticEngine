//! The debug overlay's shapes (track A; `DECISIONS.md`, 2026-11-17, "Track A step 2" and "Track
//! A step 3"), behind the `debug-view` feature, which is off by default so release builds never
//! carry it.
//!
//! A game hands the scene the step's shapes in world units ([`crate::scene::Scene::set_debug`]):
//! physics (through the glue crate), hurt and hit boxes, and camera bounds and regions
//! ([`camera_shapes`]). The [`crate::scene::Frame`] carries them, so the recording backend sees
//! them. The renderer adds what the frame itself draws ([`frame_shapes`]: every world-pass point
//! light's radius and core and every world-pass sprite's bounds and anchor, through each one's
//! layer group's view) and draws it all after the world pass's layer groups and before the
//! screen pass, as quads of a white texel it owns ([`DEBUG_TEXTURE`]): faint fills for the boxes
//! of solid things, then 2 px outlines for every shape. They are in neither pass's items, so
//! coverage and the scene lint never count them. Plain shapes keep this crate free of
//! `engine-physics`.

use crate::color::Color;
use crate::light::Light;
use crate::scene::{DrawItem, Pass, PassFrame, Rect, Scene, Sprite, TextureId, Visual};
use crate::transform::{Affine, Transform};
use engine_core::camera::{Bounds, Region};
use engine_core::math;

/// The renderer's own white texel for the overlay's quads, loaded the first time a frame has
/// debug shapes. Games must not use this id while the feature is on.
pub const DEBUG_TEXTURE: TextureId = TextureId(u32::MAX);

/// How wide outlines are, in logical viewport pixels.
pub const OUTLINE_PX: f64 = 2.0;

/// A box's fill's alpha against its outline's.
pub const FILL_ALPHA: f32 = 0.15;

/// How many sides a circle is drawn with.
pub const CIRCLE_SIDES: usize = 32;

/// How long each arm of a cross is, in logical viewport pixels.
pub const CROSS_PX: f64 = 8.0;

/// What a debug shape shows, which sets its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DebugKind {
    /// A solid box.
    Solid,
    /// A solid tile of a tile map.
    Tile,
    /// A moving actor's box.
    Actor,
    /// A slope tile's outline.
    Slope,
    /// A ground line.
    GroundLine,
    /// Where something can be hurt.
    Hurt,
    /// Where an attack hits.
    Hit,
    /// The camera's edges, or a region's own.
    CameraBounds,
    /// A camera region's area.
    CameraRegion,
    /// A point light's radius, where its light ends.
    LightRadius,
    /// A point light's core, where it is half as bright.
    LightCore,
    /// A sprite's quad.
    SpriteBounds,
    /// A sprite's anchor, its node's origin.
    SpriteAnchor,
    /// A trigger's area (track B4c): an outline, never filled (a trigger is not solid).
    Trigger,
    /// A previewed jump's path (track C step 5, F7).
    Arc,
}

/// One shape of the overlay, in world units.
#[derive(Clone, Debug, PartialEq)]
pub enum DebugShape {
    /// A box: its four sides, and a faint fill for the kinds of solid things ([`filled`]).
    Box { kind: DebugKind, rect: Rect },
    /// A segment.
    Line {
        kind: DebugKind,
        from: (f64, f64),
        to: (f64, f64),
    },
    /// A closed outline through `points`, the last joined to the first; no fill.
    Polygon {
        kind: DebugKind,
        points: Vec<(f64, f64)>,
    },
    /// A circle, drawn with [`CIRCLE_SIDES`] sides from the point at angle 0; no fill.
    Circle {
        kind: DebugKind,
        centre: (f64, f64),
        radius: f64,
    },
    /// A cross at a point, its arms [`CROSS_PX`] long on screen at any zoom.
    Cross { kind: DebugKind, at: (f64, f64) },
}

/// A kind's outline colour, opaque (`DECISIONS.md`, "Track A step 2" and "Track A step 3").
pub fn colour(kind: DebugKind) -> Color {
    match kind {
        DebugKind::Solid => Color::linear(0.1, 0.9, 0.2, 1.0),
        DebugKind::Tile => Color::linear(0.05, 0.45, 0.1, 1.0),
        DebugKind::Actor => Color::linear(0.0, 0.8, 0.9, 1.0),
        DebugKind::Slope | DebugKind::GroundLine => Color::linear(0.95, 0.85, 0.1, 1.0),
        DebugKind::Hurt => Color::linear(0.95, 0.15, 0.15, 1.0),
        DebugKind::Hit => Color::linear(1.0, 0.55, 0.05, 1.0),
        DebugKind::CameraBounds => Color::WHITE,
        DebugKind::CameraRegion => Color::linear(0.45, 0.7, 1.0, 1.0),
        DebugKind::LightRadius => Color::linear(0.9, 0.6, 0.15, 1.0),
        DebugKind::LightCore => Color::linear(1.0, 0.8, 0.35, 1.0),
        DebugKind::SpriteBounds | DebugKind::SpriteAnchor => Color::linear(0.9, 0.1, 0.9, 1.0),
        DebugKind::Trigger => Color::linear(0.7, 0.55, 1.0, 1.0),
        DebugKind::Arc => Color::linear(1.0, 0.55, 0.8, 1.0),
    }
}

/// Whether a kind's boxes get a faint fill: solid things (solids, tiles, actors, hurt and hit
/// boxes), not the camera's, whose fill would cover the screen.
pub fn filled(kind: DebugKind) -> bool {
    matches!(
        kind,
        DebugKind::Solid | DebugKind::Tile | DebugKind::Actor | DebugKind::Hurt | DebugKind::Hit
    )
}

/// The camera's shapes: its edges, then each region's area and, where it has them, its own
/// edges.
pub fn camera_shapes(bounds: Option<Bounds>, regions: &[Region]) -> Vec<DebugShape> {
    let rect = |b: &Bounds| Rect {
        x: b.min.0,
        y: b.min.1,
        width: b.max.0 - b.min.0,
        height: b.max.1 - b.min.1,
    };
    let mut shapes: Vec<DebugShape> = bounds
        .iter()
        .map(|b| DebugShape::Box {
            kind: DebugKind::CameraBounds,
            rect: rect(b),
        })
        .collect();
    for region in regions {
        shapes.push(DebugShape::Box {
            kind: DebugKind::CameraRegion,
            rect: rect(&region.area),
        });
        if let Some(own) = &region.bounds {
            shapes.push(DebugShape::Box {
                kind: DebugKind::CameraBounds,
                rect: rect(own),
            });
        }
    }
    shapes
}

/// What `items` draw, as shapes in their pass's units: each point light's radius and core
/// (world units whatever its node's scale, track O step 1), and each sprite's quad and its
/// anchor (the node's origin). Other items add nothing.
pub fn frame_shapes(items: &[DrawItem]) -> Vec<DebugShape> {
    let mut shapes = Vec::new();
    for item in items {
        let node = item.transform;
        let origin = node.apply((0.0, 0.0));
        match &item.visual {
            Visual::Light(Light::Point(light)) => {
                for (kind, radius) in [
                    (DebugKind::LightRadius, light.radius),
                    (DebugKind::LightCore, light.core),
                ] {
                    shapes.push(DebugShape::Circle {
                        kind,
                        centre: origin,
                        radius,
                    });
                }
            }
            Visual::Sprite(sprite) => {
                let (w, h) = sprite.size;
                let quad = node.then_local(Affine {
                    m: [w, 0.0, 0.0, h, -sprite.anchor.0 * w, -sprite.anchor.1 * h],
                });
                let points =
                    [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].map(|p| quad.apply(p));
                shapes.push(DebugShape::Polygon {
                    kind: DebugKind::SpriteBounds,
                    points: points.to_vec(),
                });
                shapes.push(DebugShape::Cross {
                    kind: DebugKind::SpriteAnchor,
                    at: origin,
                });
            }
            _ => {}
        }
    }
    shapes
}

/// [`screen_pass_runs`] for one run of shapes through one view.
pub fn screen_pass(shapes: &[DebugShape], view: Affine, viewport: (f64, f64)) -> PassFrame {
    screen_pass_runs(&[(shapes, view)], viewport)
}

/// The overlay as a screen pass over `viewport`: each run's shapes through its view (world units
/// to logical viewport pixels), every run's box fills first, then every outline in order, each
/// side a quad [`OUTLINE_PX`] wide centred on it. Sides of zero length draw nothing. A view that
/// turns or zooms evenly (as world and group views do) keeps boxes square.
pub fn screen_pass_runs(runs: &[(&[DebugShape], Affine)], viewport: (f64, f64)) -> PassFrame {
    let mut scene = Scene::default();
    let mut quad = |at: (f64, f64), along: (f64, f64), size: (f64, f64), anchor, tint: Color| {
        let rotation = if along.1 == 0.0 && along.0 >= 0.0 {
            0.0
        } else {
            math::atan2(along.1, along.0)
        };
        let sprite = Sprite {
            texture: DEBUG_TEXTURE,
            source: Rect {
                x: 1.0,
                y: 1.0,
                width: 1.0,
                height: 1.0,
            },
            size,
            anchor,
            tint,
        };
        let transform = Transform {
            translation: at,
            rotation,
            scale: (1.0, 1.0),
        };
        scene.add(Pass::Screen, None, 0, Visual::Sprite(sprite), transform);
    };
    let length = |v: (f64, f64)| math::sqrt(v.0 * v.0 + v.1 * v.1);
    for &(shapes, view) in runs {
        for shape in shapes {
            if let DebugShape::Box { kind, rect } = shape
                && filled(*kind)
            {
                let origin = view.apply((rect.x, rect.y));
                let right = view.apply((rect.x + rect.width, rect.y));
                let down = view.apply((rect.x, rect.y + rect.height));
                let u = (right.0 - origin.0, right.1 - origin.1);
                let v = (down.0 - origin.0, down.1 - origin.1);
                // The outline's colour (opaque, so premultiplying changed nothing), made faint.
                let c = colour(*kind);
                let fill = Color::linear(c.r, c.g, c.b, FILL_ALPHA);
                quad(origin, u, (length(u), length(v)), (0.0, 0.0), fill);
            }
        }
    }
    for &(shapes, view) in runs {
        for shape in shapes {
            let (kind, points, closed) = match shape {
                DebugShape::Box { kind, rect } => {
                    let (x0, y0) = (rect.x, rect.y);
                    let (x1, y1) = (rect.x + rect.width, rect.y + rect.height);
                    (*kind, vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)], true)
                }
                DebugShape::Line { kind, from, to } => (*kind, vec![*from, *to], false),
                DebugShape::Polygon { kind, points } => (*kind, points.clone(), true),
                DebugShape::Circle {
                    kind,
                    centre,
                    radius,
                } => {
                    let points = (0..CIRCLE_SIDES)
                        .map(|k| {
                            let a = std::f64::consts::TAU * k as f64 / CIRCLE_SIDES as f64;
                            let (cos, sin) = if k == 0 {
                                (1.0, 0.0)
                            } else {
                                (math::cos(a), math::sin(a))
                            };
                            (centre.0 + radius * cos, centre.1 + radius * sin)
                        })
                        .collect();
                    (*kind, points, true)
                }
                DebugShape::Cross { kind, at } => {
                    // Its arms are a size on screen, so they are made after the view.
                    let (x, y) = view.apply(*at);
                    let half = CROSS_PX / 2.0;
                    for (a, b) in [
                        ((x - half, y), (x + half, y)),
                        ((x, y - half), (x, y + half)),
                    ] {
                        let along = (b.0 - a.0, b.1 - a.1);
                        quad(
                            a,
                            along,
                            (length(along), OUTLINE_PX),
                            (0.0, 0.5),
                            colour(*kind),
                        );
                    }
                    continue;
                }
            };
            let screen: Vec<(f64, f64)> = points.iter().map(|&p| view.apply(p)).collect();
            let sides = if closed {
                screen.len()
            } else {
                screen.len().saturating_sub(1)
            };
            for i in 0..sides {
                let (a, b) = (screen[i], screen[(i + 1) % screen.len()]);
                let along = (b.0 - a.0, b.1 - a.1);
                let long = length(along);
                if long > 0.0 {
                    quad(a, along, (long, OUTLINE_PX), (0.0, 0.5), colour(kind));
                }
            }
        }
    }
    scene.frame(1.0, viewport).screen
}
