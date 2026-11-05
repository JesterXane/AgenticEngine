//! Render scale (`DECISIONS.md`, "Camera, render scale and timing"): a quality factor times the
//! viewport's render size, and dynamic resolution that lowers it when frames run over budget.
//!
//! Factors move in 1/16 steps, so a target is reallocated only when the factor really
//! changes. With dynamic resolution, the game feeds each frame's cost ([`RenderScale::observe`],
//! usually [`crate::renderer::Renderer::frame_cost_ms`]): over 95% of the budget on average
//! over 30 frames multiplies the factor by 0.9 (rounded down); under 75% over 120 frames adds
//! 1/16. The factor stays between the floor and the quality factor, and each change starts the
//! history again.

use std::collections::VecDeque;

/// The lowest factor dynamic resolution goes to, unless the game sets another.
pub const DEFAULT_FLOOR: f64 = 0.5;

/// The longest side a render target or a web canvas may have (`DECISIONS.md`, "3b-P step 4").
pub const MAX_SIDE: u32 = 4096;

/// The largest quality factor: native may supersample (`DECISIONS.md`, "Web-era caps come off native").
pub const MAX_QUALITY: f64 = 2.0;

/// `size` scaled down, keeping its shape, so its longer side is at most [`MAX_SIDE`]; each side
/// rounded down and at least 1. For the web; natively the device's own limit applies, through
/// [`clamp_side_to`].
pub fn clamp_side(size: (u32, u32)) -> (u32, u32) {
    clamp_side_to(size, MAX_SIDE)
}

/// `size` scaled down, keeping its shape, so its longer side is at most `limit`; each side rounded
/// down and at least 1.
pub fn clamp_side_to((w, h): (u32, u32), limit: u32) -> (u32, u32) {
    let longer = w.max(h);
    if longer <= limit {
        return (w, h);
    }
    let scaled = |v: u32| ((v as u64 * limit as u64 / longer as u64) as u32).max(1);
    (scaled(w), scaled(h))
}

const STEP: f64 = 1.0 / 16.0;
const DROP_FRAMES: usize = 30;
const RAISE_FRAMES: usize = 120;

fn sixteenths_down(v: f64) -> f64 {
    (v / STEP).floor() * STEP
}

fn sixteenths_nearest(v: f64) -> f64 {
    (v / STEP).round() * STEP
}

#[derive(Clone, Debug)]
struct Dynamic {
    budget_ms: f64,
    floor: f64,
    costs: VecDeque<f64>,
}

#[derive(Clone, Debug)]
pub struct RenderScale {
    quality: f64,
    factor: f64,
    dynamic: Option<Dynamic>,
}

impl RenderScale {
    /// A fixed factor: `quality` rounded to 1/16 and kept from 0.5 to [`MAX_QUALITY`] (1 if it isn't a
    /// number).
    pub fn new(quality: f64) -> Self {
        let quality = if quality.is_finite() {
            sixteenths_nearest(quality.clamp(0.5, MAX_QUALITY))
        } else {
            1.0
        };
        RenderScale {
            quality,
            factor: quality,
            dynamic: None,
        }
    }

    /// Turns on dynamic resolution for a frame budget in milliseconds.
    pub fn with_dynamic(mut self, budget_ms: f64) -> Self {
        self.dynamic = Some(Dynamic {
            budget_ms,
            floor: DEFAULT_FLOOR.min(self.quality),
            costs: VecDeque::new(),
        });
        self
    }

    /// The lowest factor dynamic resolution may reach, rounded to 1/16 and kept from 1/16 to
    /// the quality factor.
    pub fn set_floor(&mut self, floor: f64) {
        let quality = self.quality;
        if let Some(d) = &mut self.dynamic {
            d.floor = sixteenths_nearest(floor.clamp(STEP, quality));
            self.factor = self.factor.max(d.floor);
        }
    }

    pub fn quality(&self) -> f64 {
        self.quality
    }

    /// The factor to render at now.
    pub fn factor(&self) -> f64 {
        self.factor
    }

    /// The render target's size for a viewport's render size: at least 1x1.
    pub fn target_size(&self, (w, h): (u32, u32)) -> (u32, u32) {
        let scaled = |v: u32| ((v as f64 * self.factor).round() as u32).max(1);
        (scaled(w), scaled(h))
    }

    /// Feeds one frame's cost in milliseconds. Costs that aren't positive numbers are ignored.
    pub fn observe(&mut self, cost_ms: f64) {
        let Some(d) = &mut self.dynamic else {
            return;
        };
        if !(cost_ms.is_finite() && cost_ms >= 0.0) {
            return;
        }
        d.costs.push_back(cost_ms);
        if d.costs.len() > RAISE_FRAMES {
            d.costs.pop_front();
        }
        let mean = |n: usize| d.costs.iter().rev().take(n).sum::<f64>() / n as f64;
        let new = if d.costs.len() >= DROP_FRAMES && mean(DROP_FRAMES) > 0.95 * d.budget_ms {
            sixteenths_down(self.factor * 0.9).max(d.floor)
        } else if d.costs.len() >= RAISE_FRAMES && mean(RAISE_FRAMES) < 0.75 * d.budget_ms {
            (self.factor + STEP).min(self.quality)
        } else {
            return;
        };
        if new != self.factor {
            self.factor = new;
            d.costs.clear();
        }
    }
}
