//! The first-person eye form on [`View`] (track G, M5; `DECISIONS.md`, 2026-11-09, "Track G wave
//! 2: M2, M5, M6 rest, M7, M9 and M13"; design `docs/design/g-controls-fpview.md`, M5).
//!
//! A view with an [`Eye`] looks from an absolute depth `e` (the same axis as
//! [`crate::groups::LayerGroup::depth`]: positive is behind the playfield plane) with a focal
//! length `f` in logical pixels. The eye's x and height are the view's `center` (world x, and
//! world y, which points down).
//!
//! - **Groups:** a group at depth `d` draws at zoom `f / (d - e)` times its zoom factor, scrolling
//!   with it; at or behind the eye it isn't drawn. M4's distance form is the case `e = -D`,
//!   `f = zoom · D`. A group without a depth keeps the view's zoom, as under a distance.
//! - **Turning (yaw θ, positive to the right):** every group pans by `f · tan θ` on screen: a
//!   rotation has no parallax (M5-Q3 B; exact for billboards from step 2, a pan for flat groups).
//! - **Looking up and down (pitch φ, positive up):** a y-shear, moving the horizon down the screen
//!   by `f · tan φ` (M5-Q5 B), so vertical lines stay vertical.
//! - **Field of view:** `f` is in logical pixels, so with a fixed logical height (`Fit::FixedHeight`)
//!   the vertical field of view is fixed and wider screens see more across (Hor+, M5-Q11 A).

use crate::scene::View;
use engine_core::math::{atan, tan};
use engine_core::timeline::Lerp;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// The first-person eye: where it is in depth, its focal length, and where it looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eye {
    /// The eye's depth, absolute, in world units (finite).
    pub depth: f64,
    /// The focal length in logical pixels (above 0 and finite); [`focal_for_fov`] gives it from a
    /// vertical field of view.
    pub focal: f64,
    /// The turn in radians: positive turns right (toward +x), 0 looks along +depth (finite).
    pub yaw: f64,
    /// The look in radians: positive looks up, drawn as a y-shear (finite, inside a quarter turn).
    pub pitch: f64,
}

impl Eye {
    /// At `depth` with focal length `focal`, looking straight ahead.
    pub const fn new(depth: f64, focal: f64) -> Eye {
        Eye {
            depth,
            focal,
            yaw: 0.0,
            pitch: 0.0,
        }
    }

    /// Depth, yaw and pitch finite; focal above 0 and finite; pitch inside a quarter turn.
    pub fn check(&self) -> Result<(), String> {
        if !(self.depth.is_finite() && self.yaw.is_finite()) {
            return Err(format!(
                "an eye's depth and yaw must be finite, not {} and {}",
                self.depth, self.yaw
            ));
        }
        if !(self.focal.is_finite() && self.focal > 0.0) {
            return Err(format!(
                "an eye's focal length must be above 0 and finite, not {}",
                self.focal
            ));
        }
        if !(self.pitch.is_finite() && self.pitch.abs() < FRAC_PI_2) {
            return Err(format!(
                "an eye's pitch must be inside a quarter turn, not {}",
                self.pitch
            ));
        }
        Ok(())
    }

    /// The turn and look on screen before the view's roll, in logical pixels: `(-f · tan θ,
    /// f · tan φ)`. Turning right moves the world left; looking up moves it down.
    pub fn pan(&self) -> (f64, f64) {
        (
            0.0 - self.focal * tan(self.yaw),
            self.focal * tan(self.pitch),
        )
    }

    /// The zoom a plane at `depth` draws at, `f / (depth - e)`; none at or behind the eye.
    pub fn zoom_at(&self, depth: f64) -> Option<f64> {
        let far = depth - self.depth;
        (far > 0.0).then(|| self.focal / far)
    }
}

impl Lerp for Eye {
    /// Depth, focal length and pitch blended straight, yaw the short way round; `t` of 0 and 1
    /// give `a` and `b` exactly.
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        if t <= 0.0 {
            return *a;
        }
        if t >= 1.0 {
            return *b;
        }
        let mut turn = (b.yaw - a.yaw).rem_euclid(TAU);
        if turn > PI {
            turn -= TAU;
        }
        Eye {
            depth: f64::lerp(&a.depth, &b.depth, t),
            focal: f64::lerp(&a.focal, &b.focal, t),
            yaw: a.yaw + turn * t,
            pitch: f64::lerp(&a.pitch, &b.pitch, t),
        }
    }
}

/// The focal length in logical pixels that shows `vertical_fov` radians over `height` logical
/// pixels: `height / (2 · tan(fov / 2))`.
pub fn focal_for_fov(vertical_fov: f64, height: f64) -> f64 {
    height / (2.0 * tan(vertical_fov / 2.0))
}

/// The field of view in radians across `width` logical pixels at focal length `focal`.
pub fn horizontal_fov(focal: f64, width: f64) -> f64 {
    2.0 * atan(width / (2.0 * focal))
}

/// `view` with its eye's turn and look folded into its center (the pan over its zoom), and no
/// eye: the flat view a group without depth, or the camera's own map, draws through. A view
/// without an eye is returned as it is.
pub fn panned(view: View) -> View {
    let Some(eye) = view.eye else {
        return view;
    };
    let (x, y) = eye.pan();
    View {
        center: (view.center.0 - x / view.zoom, view.center.1 - y / view.zoom),
        eye: None,
        ..view
    }
}
