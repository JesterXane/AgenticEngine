//! Outlines and glows (3b-GI M8; `DECISIONS.md`, "3b-GI M8, shared distance-field effects"): per-node
//! effects shaped by a sprite's or mesh's own coverage at its group's resolution, not by GI's
//! field. Widths and radii are in screen pixels, so they look the same at any zoom. A node's
//! outline and glow draw just before the node, so they sit behind it and over what's behind it.
//! A glow also emits into GI. Native only for now; the web build doesn't draw them yet.

use crate::color::Color;

/// The widest outline and the largest glow radius, in screen pixels (my judgment): the jump flood
/// that measures distance from a silhouette reaches this far.
pub const HALO_REACH: f64 = 32.0;

/// A line of `color` around a node's silhouette, `width` screen pixels wide.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outline {
    pub color: Color,
    pub width: f64,
}

impl Outline {
    pub fn new(color: Color, width: f64) -> Self {
        Outline { color, width }
    }

    /// A finite color, and a width above 0 and at most [`HALO_REACH`].
    pub fn check(&self) -> Result<(), String> {
        check_color("an outline's", self.color)?;
        if !(self.width > 0.0 && self.width <= HALO_REACH) {
            return Err(format!(
                "an outline's width must be above 0 and at most {HALO_REACH}, not {}",
                self.width
            ));
        }
        Ok(())
    }
}

/// A soft halo of `color` around a node's silhouette, fading out over `radius` screen pixels. It
/// adds light, and emits into GI where the node's group has GI.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glow {
    pub color: Color,
    pub radius: f64,
}

impl Glow {
    pub fn new(color: Color, radius: f64) -> Self {
        Glow { color, radius }
    }

    /// A finite color, and a radius above 0 and at most [`HALO_REACH`].
    pub fn check(&self) -> Result<(), String> {
        check_color("a glow's", self.color)?;
        if !(self.radius > 0.0 && self.radius <= HALO_REACH) {
            return Err(format!(
                "a glow's radius must be above 0 and at most {HALO_REACH}, not {}",
                self.radius
            ));
        }
        Ok(())
    }
}

fn check_color(whose: &str, c: Color) -> Result<(), String> {
    if [c.r, c.g, c.b, c.a].iter().all(|v| v.is_finite()) {
        Ok(())
    } else {
        Err(format!("{whose} color must be finite, not {c:?}"))
    }
}
