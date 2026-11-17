//! The debug overlay's shapes (track A; `DECISIONS.md`, 2026-11-17, "Track A step 2"), behind
//! the `debug-view` feature, which is off by default so release builds never carry it.
//!
//! A game hands the scene the step's shapes in world units ([`crate::scene::Scene::set_debug`]);
//! the [`crate::scene::Frame`] carries them, so the recording backend sees them; and the
//! renderer draws them after the world pass's layer groups and before the screen pass, through
//! the world view, as quads of a white texel it owns ([`DEBUG_TEXTURE`]): a faint fill for each
//! box, then 2 px outlines for every shape. They are in neither pass's items, so coverage and
//! the scene lint never count them. Plain shapes keep this crate free of `engine-physics`; the
//! glue crate turns physics into them.

use crate::color::Color;
use crate::scene::{Pass, PassFrame, Rect, Scene, Sprite, TextureId, Visual};
use crate::transform::{Affine, Transform};
use engine_core::math;

/// The renderer's own white texel for the overlay's quads, loaded the first time a frame has
/// debug shapes. Games must not use this id while the feature is on.
pub const DEBUG_TEXTURE: TextureId = TextureId(u32::MAX);

/// How wide outlines are, in logical viewport pixels.
pub const OUTLINE_PX: f64 = 2.0;

/// A box's fill's alpha against its outline's.
pub const FILL_ALPHA: f32 = 0.15;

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
}

/// One shape of the overlay, in world units.
#[derive(Clone, Debug, PartialEq)]
pub enum DebugShape {
    /// A box: a faint fill and its four sides.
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
}

/// A kind's outline colour, opaque (`DECISIONS.md`, "Track A step 2": solids green, tiles a
/// dimmer green, actors cyan, slope tiles and ground lines yellow).
pub fn colour(kind: DebugKind) -> Color {
    match kind {
        DebugKind::Solid => Color::linear(0.1, 0.9, 0.2, 1.0),
        DebugKind::Tile => Color::linear(0.05, 0.45, 0.1, 1.0),
        DebugKind::Actor => Color::linear(0.0, 0.8, 0.9, 1.0),
        DebugKind::Slope | DebugKind::GroundLine => Color::linear(0.95, 0.85, 0.1, 1.0),
    }
}

/// The overlay as a screen pass: `shapes` through `view` (the frame's world view, world units
/// to logical viewport pixels) over `viewport`, every box's fill first, then every outline in
/// the shapes' order, each side a quad [`OUTLINE_PX`] wide centred on it. Sides of zero length
/// draw nothing. A view that turns or zooms evenly (as the world view does) keeps boxes square.
pub fn screen_pass(shapes: &[DebugShape], view: Affine, viewport: (f64, f64)) -> PassFrame {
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
    for shape in shapes {
        if let DebugShape::Box { kind, rect } = shape {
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
    for shape in shapes {
        let (kind, points, closed) = match shape {
            DebugShape::Box { kind, rect } => {
                let (x0, y0) = (rect.x, rect.y);
                let (x1, y1) = (rect.x + rect.width, rect.y + rect.height);
                (*kind, vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)], true)
            }
            DebugShape::Line { kind, from, to } => (*kind, vec![*from, *to], false),
            DebugShape::Polygon { kind, points } => (*kind, points.clone(), true),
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
    scene.frame(1.0, viewport).screen
}
