//! The place-feeling heatmap (`DECISIONS.md`, "Living Minds mind inspector, step 15").
//!
//! Geography is a graph, so a region has no shape of its own. The game gives each region a
//! rectangle in world space, in a [`RegionRects`] resource, and a [`Heatmap`] draws one tinted
//! rectangle a region into a scene's world pass: red for fear, green for fondness, clear for no
//! feeling.

use engine_minds::geography::RegionId;
use engine_render::color::Color;
use engine_render::scene::{NodeId, Pass, Rect, Scene, Sprite, Visual};
use engine_render::transform::Transform;
use engine_ui::SpriteStyle;

/// Where each region is on the map, in world units: a resource the game fills.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RegionRects {
    rects: Vec<Option<Rect>>,
}

impl RegionRects {
    /// Gives a region its rectangle, or moves it.
    pub fn set(&mut self, region: RegionId, rect: Rect) {
        let index = usize::from(region.0);
        if self.rects.len() <= index {
            self.rects.resize(index + 1, None);
        }
        self.rects[index] = Some(rect);
    }

    /// Takes a region's rectangle away.
    pub fn remove(&mut self, region: RegionId) {
        if let Some(rect) = self.rects.get_mut(usize::from(region.0)) {
            *rect = None;
        }
    }

    pub fn get(&self, region: RegionId) -> Option<Rect> {
        self.rects.get(usize::from(region.0)).copied().flatten()
    }

    /// How many regions the list reaches: one past the highest region ever given a rectangle.
    fn reach(&self) -> usize {
        self.rects.len()
    }
}

/// How much of the map the strongest feeling covers. Under 1, so the map shows through.
pub const HEAT_ALPHA: f32 = 0.6;

/// The colour of fear, in straight linear red, green and blue.
const FEAR: [f32; 3] = [1.0, 0.08, 0.05];
/// The colour of fondness.
const FONDNESS: [f32; 3] = [0.1, 0.85, 0.2];

/// The colour of a feeling from −1 to 1: red for fear, green for fondness, and more see-through
/// the weaker it is. No feeling, or a feeling of nothing, is clear.
pub fn heat_color(feeling: Option<f32>) -> Color {
    let Some(feeling) = feeling.filter(|feeling| !feeling.is_nan() && *feeling != 0.0) else {
        return Color::TRANSPARENT;
    };
    let [r, g, b] = if feeling < 0.0 { FEAR } else { FONDNESS };
    let alpha = feeling.abs().min(1.0) * HEAT_ALPHA;
    // A feeling fades toward nothing without ever reaching it. One that would cover less than
    // one step of an 8-bit channel changes no pixel, and is drawn as none.
    if alpha < 1.0 / 255.0 {
        return Color::TRANSPARENT;
    }
    Color::linear(r, g, b, alpha)
}

/// The heatmap's rectangles in a scene.
#[derive(Clone, Debug)]
pub struct Heatmap {
    swatch: SpriteStyle,
    layer: i32,
    /// Each region's node, once it has one.
    nodes: Vec<Option<NodeId>>,
}

impl Heatmap {
    /// A heatmap that tints `swatch`, a flat white piece of one of the game's textures, on
    /// `layer` of the world pass. Nothing is drawn until [`show`](Heatmap::show).
    pub fn new(swatch: SpriteStyle, layer: i32) -> Heatmap {
        Heatmap {
            swatch,
            layer,
            nodes: Vec::new(),
        }
    }

    /// Draws each region's rectangle tinted by `feeling`. A region with no rectangle has none in
    /// the scene; one with no feeling has its rectangle hidden. Called again, it changes the
    /// rectangles that are there.
    pub fn show(
        &mut self,
        scene: &mut Scene,
        rects: &RegionRects,
        feeling: impl Fn(RegionId) -> Option<f32>,
    ) {
        let reach = rects.reach().max(self.nodes.len());
        self.nodes.resize(reach, None);
        for (index, node) in self.nodes.iter_mut().enumerate() {
            let region = RegionId(index as u8);
            let Some(rect) = rects.get(region) else {
                if let Some(gone) = node.take() {
                    scene.remove(gone);
                }
                continue;
            };
            let color = heat_color(feeling(region));
            let visual = Visual::Sprite(Sprite {
                texture: self.swatch.texture,
                source: self.swatch.source,
                size: (rect.width, rect.height),
                anchor: (0.0, 0.0),
                tint: self.swatch.tint.multiply(color),
            });
            let transform = Transform::at(rect.x, rect.y);
            let handle = match *node {
                Some(handle) if scene.contains(handle) => {
                    scene.set_visual(handle, visual);
                    // A debug overlay follows the data at once; it doesn't glide.
                    scene.teleport(handle, transform);
                    handle
                }
                _ => scene.add(Pass::World, None, self.layer, visual, transform),
            };
            scene.set_visible(handle, color != Color::TRANSPARENT);
            *node = Some(handle);
        }
    }

    /// Takes every rectangle out of the scene.
    pub fn clear(&mut self, scene: &mut Scene) {
        for node in self.nodes.drain(..).flatten() {
            scene.remove(node);
        }
    }
}
