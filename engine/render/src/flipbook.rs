//! The flipbook sprite helper (`DECISIONS.md`, 2026-11-09, "Track G, ... M6 animation"; M6 step
//! 1c in `docs/design/g-depth-animation.md`): clips play in the simulation
//! ([`engine_core::animation`]), and a render-sync system calls [`show`] each step to set a node's
//! sprite from the frame its player shows.
//!
//! Each frame is one whole atlas image ([`FrameImage`]), with its own size and anchor, so every
//! frame keeps the atlas's mip border and trimmed frames line up by their anchors. Visuals don't
//! blend between steps, so a frame drawn between two steps shows the current step's image.

use crate::color::Color;
use crate::scene::{Rect, Scene, Sprite, TextureId, Visual};
use engine_core::animation::{Clip, Player};
use engine_core::world::Handle;

/// A flipbook frame's image: all of the atlas image `texture`, `texels` big, drawn `size` units
/// big with `anchor` (0 to 1 in each axis) at the node's origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameImage {
    pub texture: TextureId,
    pub texels: (f64, f64),
    pub size: (f64, f64),
    pub anchor: (f64, f64),
}

impl FrameImage {
    /// The sprite drawing it, tinted `tint`.
    pub fn sprite(&self, tint: Color) -> Sprite {
        Sprite {
            texture: self.texture,
            source: Rect {
                x: 0.0,
                y: 0.0,
                width: self.texels.0,
                height: self.texels.1,
            },
            size: self.size,
            anchor: self.anchor,
            tint,
        }
    }
}

/// Sets `node`'s visual to the sprite of the frame `player` shows from `clips`, tinted `tint`.
/// False for a stale handle.
pub fn show<E>(
    scene: &mut Scene,
    node: Handle,
    player: &Player,
    clips: &[Clip<FrameImage, E>],
    tint: Color,
) -> bool {
    scene.set_visual(node, Visual::Sprite(player.image(clips).sprite(tint)))
}
