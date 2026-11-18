//! Physics as the debug overlay's plain shapes (track A step 2; `DECISIONS.md`, 2026-11-17,
//! "Track A step 2"): `engine-render` stays free of `engine-physics`, and this turns a game's
//! [`Solids`] and actors' boxes into [`DebugShape`]s for [`engine_render::scene::Scene::set_debug`].

use engine_physics::{Aabb, Solids, TriggerShape, Triggers};
use engine_render::debug::{DebugKind, DebugShape};
use engine_render::scene::Rect;

fn rect(aabb: &Aabb) -> Rect {
    Rect {
        x: aabb.pos.x as f64,
        y: aabb.pos.y as f64,
        width: aabb.size.x as f64,
        height: aabb.size.y as f64,
    }
}

/// The overlay's shapes for `solids` and the boxes of `actors`, in world units, in this order:
/// live, enabled solid boxes (removed and disabled ones left out, track B1a), the tile map's
/// solid tiles (row by row), its slope tiles' outlines, each ground line's segments, then the
/// actors.
pub fn debug_shapes(solids: &Solids, actors: impl IntoIterator<Item = Aabb>) -> Vec<DebugShape> {
    let mut shapes: Vec<DebugShape> = solids
        .live_boxes()
        .map(|(_, b)| DebugShape::Box {
            kind: DebugKind::Solid,
            rect: rect(&b.aabb),
        })
        .collect();
    if let Some(map) = solids.tiles() {
        let cells =
            || (0..map.rows() as i32).flat_map(|r| (0..map.cols() as i32).map(move |c| (c, r)));
        for (col, row) in cells() {
            if map.is_solid(col, row) {
                shapes.push(DebugShape::Box {
                    kind: DebugKind::Tile,
                    rect: rect(&map.tile_box(col, row)),
                });
            }
        }
        for (col, row) in cells() {
            if let Some(outline) = map.slope_outline(col, row) {
                shapes.push(DebugShape::Polygon {
                    kind: DebugKind::Slope,
                    points: outline.to_vec(),
                });
            }
        }
    }
    for line in solids.lines() {
        for pair in line.points().windows(2) {
            shapes.push(DebugShape::Line {
                kind: DebugKind::GroundLine,
                from: (pair[0].x as f64, pair[0].y as f64),
                to: (pair[1].x as f64, pair[1].y as f64),
            });
        }
    }
    shapes.extend(actors.into_iter().map(|aabb| DebugShape::Box {
        kind: DebugKind::Actor,
        rect: rect(&aabb),
    }));
    shapes
}

/// The overlay's shapes for every live, enabled trigger in `triggers` (track B4c), in slot order,
/// each as its shape: a box, a circle or a closed polygon, of the trigger kind.
pub fn trigger_shapes(triggers: &Triggers) -> Vec<DebugShape> {
    let kind = DebugKind::Trigger;
    triggers
        .live()
        .map(|(_, trigger)| match &trigger.shape {
            TriggerShape::Box(b) => DebugShape::Box {
                kind,
                rect: rect(b),
            },
            TriggerShape::Circle(c) => DebugShape::Circle {
                kind,
                centre: (c.centre().x as f64, c.centre().y as f64),
                radius: c.radius() as f64,
            },
            TriggerShape::Polygon(p) => DebugShape::Polygon {
                kind,
                points: p
                    .corners()
                    .iter()
                    .map(|c| (c.x as f64, c.y as f64))
                    .collect(),
            },
        })
        .collect()
}

/// The arc preview's shapes (track C step 5; `DECISIONS.md`, 2026-11-18, "Track C step 5, the arc
/// preview"): each previewed arc as lines from step to step, for the overlay while F7 has it
/// shown.
pub fn arc_shapes(arcs: &[engine_platformer::Arc]) -> Vec<DebugShape> {
    arcs.iter()
        .flat_map(|arc| {
            arc.points.windows(2).map(|pair| DebugShape::Line {
                kind: DebugKind::Arc,
                from: pair[0],
                to: pair[1],
            })
        })
        .collect()
}
