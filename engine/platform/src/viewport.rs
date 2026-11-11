//! Fitting the game's logical view into a window or canvas surface.
//!
//! The surface is the whole window (or canvas) in device pixels. The game's view is drawn
//! into [`Viewport::rect`], centered, with bars where the aspects differ. Each game picks a
//! [`Fit`] mode (`DECISIONS.md`, "Window host").
//!
//! As in Meat Grinder's `src/display.js`, the game is rendered at the device pixels it covers
//! for a crisp image, but never above `max_scale` times its logical size; past that, the
//! render is stretched to fill the rectangle.

/// How the game's logical view fits the surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fit {
    /// A fixed logical size; the aspect is kept, with bars.
    Fixed {
        width: f64,
        height: f64,
        max_scale: f64,
    },
    /// A fixed logical height. The width follows the surface's aspect, kept between
    /// `min_aspect` and `max_aspect` (width / height); past those, bars appear.
    FixedHeight {
        height: f64,
        min_aspect: f64,
        max_aspect: f64,
        max_scale: f64,
    },
    /// Pixel art (`DECISIONS.md`, "3b-C step 1"): a logical size drawn at the largest whole
    /// scale that fits, rendered at that scale (no cap), so each logical pixel is a whole block of
    /// device pixels. `fill` says what the rest of the surface shows. A surface smaller than the
    /// logical size has no whole scale; it is fitted as [`Fit::Fixed`] at 1x render.
    Integer {
        width: f64,
        height: f64,
        fill: IntegerFill,
    },
}

/// What an integer fit does with the surface its whole scale leaves over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntegerFill {
    /// The logical size stays as given; the rest is bars.
    Bars,
    /// The view grows by whole logical pixels to cover the surface; less than one scale step of
    /// bars remains on each axis.
    Expand,
}

/// A rectangle in device pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Where and how big the game's view is on the surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    /// The view's logical size.
    pub width: f64,
    pub height: f64,
    /// Where the view is drawn on the surface.
    pub rect: Rect,
    /// Device pixels per logical pixel on screen; 0 for an empty surface.
    pub display_scale: f64,
    /// Device pixels per logical pixel in the render, at most the fit's `max_scale`.
    pub render_scale: f64,
    /// How far in from each edge of the view the display is unobstructed (notches, rounded
    /// corners, home bars), in logical pixels: none until the host gives a safe area
    /// ([`Viewport::with_safe_area`]). Art fills the view; UI keeps to [`Viewport::safe_rect`].
    pub safe: Insets,
    /// How many logical pixels a point is (a CSS pixel on the web): 1 until the host gives the
    /// window's scale factor ([`Viewport::with_scale_factor`]). On-screen controls are sized
    /// in points, so they are the same physical size whatever the game's logical size.
    pub point: f64,
}

/// Distances in from each edge, in logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Insets {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

impl Insets {
    pub const ZERO: Insets = Insets {
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    };

    /// The same distance on every side.
    pub fn all(v: f64) -> Insets {
        Insets {
            top: v,
            right: v,
            bottom: v,
            left: v,
        }
    }
}

/// The surface's unobstructed area as the window reports it: device pixels in from each edge
/// of the whole surface (winit's `Window::safe_area`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SafeArea {
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
    pub left: u32,
}

impl SafeArea {
    pub const ZERO: SafeArea = SafeArea {
        top: 0,
        right: 0,
        bottom: 0,
        left: 0,
    };
}

impl Viewport {
    /// This view with the surface's safe area: the part of each inset that reaches into the
    /// view (past any bar), in logical pixels, never covering more than the view.
    /// `surface` is the whole surface's size in device pixels.
    pub fn with_safe_area(self, surface: (u32, u32), area: SafeArea) -> Viewport {
        if self.display_scale <= 0.0 {
            return Viewport {
                safe: Insets::ZERO,
                ..self
            };
        }
        let rect = self.rect;
        let right_bar = surface.0.saturating_sub(rect.x + rect.width);
        let bottom_bar = surface.1.saturating_sub(rect.y + rect.height);
        let inside = |inset: u32, bar: u32| inset.saturating_sub(bar) as f64 / self.display_scale;
        let top = inside(area.top, rect.y).min(self.height);
        let bottom = inside(area.bottom, bottom_bar).min(self.height - top);
        let left = inside(area.left, rect.x).min(self.width);
        let right = inside(area.right, right_bar).min(self.width - left);
        Viewport {
            safe: Insets {
                top,
                right,
                bottom,
                left,
            },
            ..self
        }
    }

    /// This view with the window's scale factor (device pixels per point: the browser's
    /// `devicePixelRatio`, winit's scale factor): a point is that many device pixels, so
    /// `scale_factor / display_scale` logical pixels. A factor that isn't above 0 and finite,
    /// or an empty surface, leaves a point at 1 logical pixel.
    pub fn with_scale_factor(self, scale_factor: f64) -> Viewport {
        let usable = scale_factor.is_finite() && scale_factor > 0.0 && self.display_scale > 0.0;
        Viewport {
            point: if usable {
                scale_factor / self.display_scale
            } else {
                1.0
            },
            ..self
        }
    }

    /// The safe part of the view, in logical pixels: (x, y, width, height).
    pub fn safe_rect(&self) -> (f64, f64, f64, f64) {
        let s = self.safe;
        (
            s.left,
            s.top,
            (self.width - s.left - s.right).max(0.0),
            (self.height - s.top - s.bottom).max(0.0),
        )
    }

    /// The size to render at, in device pixels: at least 1x1.
    pub fn render_size(&self) -> (u32, u32) {
        (
            round_size(self.width * self.render_scale).max(1),
            round_size(self.height * self.render_scale).max(1),
        )
    }

    /// A surface position in device pixels, in logical coordinates (top-left origin, y down).
    /// Positions on a bar fall outside the view and are not clamped.
    pub fn to_logical(&self, x: f64, y: f64) -> (f64, f64) {
        if self.display_scale <= 0.0 {
            return (0.0, 0.0);
        }
        (
            (x - self.rect.x as f64) / self.display_scale,
            (y - self.rect.y as f64) / self.display_scale,
        )
    }

    /// A length in device pixels, in logical pixels.
    pub fn length_to_logical(&self, length: f64) -> f64 {
        if self.display_scale <= 0.0 {
            return 0.0;
        }
        length / self.display_scale
    }
}

fn round_size(v: f64) -> u32 {
    v.round().clamp(0.0, u32::MAX as f64) as u32
}

/// Fits `fit`'s view into a `surface_width` x `surface_height` surface (device pixels).
pub fn fit(fit: Fit, surface_width: u32, surface_height: u32) -> Viewport {
    let (sw, sh) = (surface_width as f64, surface_height as f64);
    let (width, height, max_scale) = match fit {
        Fit::Integer {
            width,
            height,
            fill,
        } => return integer_fit(width, height, fill, surface_width, surface_height),
        Fit::Fixed {
            width,
            height,
            max_scale,
        } => (width, height, max_scale),
        Fit::FixedHeight {
            height,
            min_aspect,
            max_aspect,
            max_scale,
        } => {
            assert!(
                min_aspect > 0.0 && min_aspect <= max_aspect,
                "aspect limits must satisfy 0 < min_aspect <= max_aspect"
            );
            let aspect = sw / sh;
            let aspect = if aspect.is_finite() && aspect > 0.0 {
                aspect.clamp(min_aspect, max_aspect)
            } else {
                min_aspect
            };
            (height * aspect, height, max_scale)
        }
    };
    let display_scale = f64::min(sw / width, sh / height);
    let w = round_size(width * display_scale).min(surface_width);
    let h = round_size(height * display_scale).min(surface_height);
    let rect = Rect {
        x: (surface_width - w) / 2,
        y: (surface_height - h) / 2,
        width: w,
        height: h,
    };
    // An empty surface renders at 1x, as in Meat Grinder.
    let render_scale = max_scale.min(if display_scale > 0.0 {
        display_scale
    } else {
        1.0
    });
    Viewport {
        width,
        height,
        rect,
        display_scale,
        render_scale,
        safe: Insets::ZERO,
        point: 1.0,
    }
}

/// [`Fit::Integer`]: the largest whole scale `k` at which `width` x `height` fits, the view
/// `width` x `height` (bars) or the surface's size in whole blocks of `k` (expand), centered.
fn integer_fit(
    width: f64,
    height: f64,
    fill: IntegerFill,
    surface_width: u32,
    surface_height: u32,
) -> Viewport {
    assert!(
        width >= 1.0 && height >= 1.0,
        "an integer fit's logical size must be at least 1x1"
    );
    let (sw, sh) = (surface_width as f64, surface_height as f64);
    let k = f64::min(sw / width, sh / height).floor();
    if k < 1.0 {
        return fit(
            Fit::Fixed {
                width,
                height,
                max_scale: 1.0,
            },
            surface_width,
            surface_height,
        );
    }
    let (width, height) = match fill {
        IntegerFill::Bars => (width, height),
        IntegerFill::Expand => ((sw / k).floor(), (sh / k).floor()),
    };
    let w = round_size(width * k).min(surface_width);
    let h = round_size(height * k).min(surface_height);
    Viewport {
        width,
        height,
        rect: Rect {
            x: (surface_width - w) / 2,
            y: (surface_height - h) / 2,
            width: w,
            height: h,
        },
        display_scale: k,
        render_scale: k,
        safe: Insets::ZERO,
        point: 1.0,
    }
}
