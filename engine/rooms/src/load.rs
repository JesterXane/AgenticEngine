//! The room loader (track E step 3; `DECISIONS.md`, 2026-11-19, "Track E step 3, the room
//! loader"): a room's solids for the physics, its cards as sprites in the scene, and its entities
//! through the game's spawners, each moved by the room's offset (where a chapter places it).

use std::collections::BTreeMap;

use engine_assets::{Registry, Texture};
use engine_core::transform::Transform;
use engine_core::vec::IVec2;
use engine_physics::{Aabb, GroundLine, SlopeTile, SolidBox, Solids, TileMap};
use engine_render::color::Color;
use engine_render::scene::{NodeId, Pass, Rect, Scene, Sprite, TextureId, Visual};

use crate::{Entity, Room};

/// The physics' grid cell for a room's solids.
const CELL: i32 = 64;

/// The room's solids, moved by `offset`: its boxes, its tiles (a solid `#`, the slope letters as
/// slope tiles) and its ground lines.
pub fn solids(room: &Room, offset: (i32, i32)) -> Solids {
    let (dx, dy) = offset;
    let boxes = room
        .solids
        .iter()
        .map(|s| {
            let (x, y, w, h) = s.rect;
            SolidBox {
                aabb: Aabb::new(IVec2::new(x + dx, y + dy), IVec2::new(w, h)),
                layer: s.layer,
                height: None,
            }
        })
        .collect();
    let tiles = room.tiles.as_ref().map(|t| {
        let cols = t.rows.first().map_or(0, |r| r.len()) as u32;
        let mut map = TileMap::new(
            IVec2::new(t.origin.0 + dx, t.origin.1 + dy),
            IVec2::new(t.tile.0, t.tile.1),
            cols,
            t.rows.len() as u32,
            1,
        );
        for (row, text) in t.rows.iter().enumerate() {
            for (col, c) in text.chars().enumerate() {
                let (col, row) = (col as i32, row as i32);
                let slope = match c {
                    '#' => {
                        map.set(col, row, true);
                        None
                    }
                    '=' => {
                        map.set(col, row, true);
                        map.set_one_way(col, row, true);
                        None
                    }
                    'r' => Some(SlopeTile::Rise45),
                    'f' => Some(SlopeTile::Fall45),
                    'a' => Some(SlopeTile::Rise2Low),
                    'b' => Some(SlopeTile::Rise2High),
                    'c' => Some(SlopeTile::Fall2High),
                    'd' => Some(SlopeTile::Fall2Low),
                    _ => None,
                };
                if let Some(s) = slope {
                    map.set_slope(col, row, s);
                }
            }
        }
        map
    });
    let lines = room
        .grounds
        .iter()
        .map(|g| {
            GroundLine::new(
                g.points
                    .iter()
                    .map(|&(x, y)| IVec2::new(x + dx, y + dy))
                    .collect(),
                g.layer,
            )
        })
        .collect();
    let mut solids = Solids::new(boxes, tiles, CELL).with_lines(lines);
    // One-way boxes (track B2b), by slot: a box's slot is its place in the room's list.
    for (i, s) in room.solids.iter().enumerate() {
        if s.one_way
            && let Some(h) = solids.handle(engine_physics::SolidId(i as u32))
        {
            solids.set_one_way(h, true);
        }
    }
    solids
}

/// A card as placed: its node, the layer it went on, its sprite and its transform.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub node: NodeId,
    pub layer: i32,
    pub sprite: Sprite,
    pub transform: Transform,
}

/// Adds the room's cards to `scene`, moved by `offset`: each a world sprite of its picture (its
/// texture by name from `textures`, its size in texels from `sizes`), cropped if given, scaled,
/// mirrored, on the layer `layer_of` gives its depth. A card with a hinge hangs from it (the node
/// sits at the hinge, the sprite anchored there); one without sits at its corner. A picture
/// missing from either is an error naming the card's line.
pub fn add_cards(
    room: &Room,
    scene: &mut Scene,
    textures: &Registry<Texture>,
    sizes: impl Fn(&str) -> Option<(f64, f64)>,
    layer_of: impl Fn(f64) -> i32,
    offset: (f64, f64),
) -> Result<Vec<Placed>, String> {
    let mut out = Vec::new();
    for card in &room.cards {
        let name = card.picture.as_str();
        let at_line = |e: String| format!("line {}: {e}", card.line);
        let texture = textures.get(name).map_err(|e| at_line(e.to_string()))?;
        let (w, h) = sizes(name).ok_or_else(|| at_line(format!("no size for `{name}`")))?;
        let (sx, sy, sw, sh) = card.crop.unwrap_or((0.0, 0.0, w, h));
        let size = card.size.unwrap_or((sw * card.scale, sh * card.scale));
        let (anchor, place) = match (card.anchor, card.hinge) {
            (Some(anchor), _) => (anchor, card.at),
            (None, hinge) => match hinge {
                Some((hx, hy)) => (
                    ((hx - card.at.0) / size.0, (hy - card.at.1) / size.1),
                    (hx, hy),
                ),
                None => ((0.0, 0.0), card.at),
            },
        };
        let sprite = Sprite {
            texture: TextureId(texture.id()),
            source: Rect {
                x: sx,
                y: sy,
                width: sw,
                height: sh,
            },
            size,
            anchor,
            tint: card.tint.map_or(Color::WHITE, |[r, g, b, a]| {
                Color::linear(r as f32, g as f32, b as f32, a as f32)
            }),
        };
        let mut transform = Transform::at(place.0 + offset.0, place.1 + offset.1);
        if card.mirror {
            transform.scale = (-1.0, 1.0);
        }
        let layer = card.layer.unwrap_or_else(|| layer_of(card.depth));
        let node = scene.add(Pass::World, None, layer, Visual::Sprite(sprite), transform);
        out.push(Placed {
            node,
            layer,
            sprite,
            transform,
        });
    }
    Ok(out)
}

/// A spawner: makes an entity in the game's context `C`, given the room's offset.
pub type Spawner<C> = fn(&mut C, &Entity, (f64, f64)) -> Result<(), String>;

/// The game's spawners, by entity kind.
pub struct Spawners<C> {
    by_kind: BTreeMap<String, Spawner<C>>,
}

impl<C> Default for Spawners<C> {
    fn default() -> Self {
        Spawners {
            by_kind: BTreeMap::new(),
        }
    }
}

impl<C> Spawners<C> {
    pub fn new() -> Self {
        Spawners::default()
    }

    /// Sets the spawner for `kind`.
    pub fn add(&mut self, kind: &str, spawner: Spawner<C>) {
        self.by_kind.insert(kind.to_string(), spawner);
    }

    /// Spawns every entity of `room` in file order, moved by `offset`. A kind with no spawner, or a
    /// spawner's error, stops it with an error naming the entity's line.
    pub fn spawn(&self, room: &Room, ctx: &mut C, offset: (f64, f64)) -> Result<(), String> {
        for e in &room.entities {
            let spawner = self
                .by_kind
                .get(e.kind.as_str())
                .ok_or_else(|| format!("line {}: no spawner for the kind `{}`", e.line, e.kind))?;
            spawner(ctx, e, offset)
                .map_err(|err| format!("line {}: `{}`: {err}", e.line, e.kind))?;
        }
        Ok(())
    }
}
