//! Fold-up cards (track F step 3; `DECISIONS.md`, 2026-11-30, "Track F: the plan"): scenery hinged
//! at its base stands up as it comes a band in from either side of the screen and lies down
//! again as it leaves, a sliver when flat so it never vanishes; its shadow falls down and right
//! with it. Moved out of bar-test's and lanternfold's `vignette.rs` unchanged.

use engine_core::transform::Transform;

use crate::Curve;

/// How far down and right a shadow falls on screen: the scenery's, and the characters'.
pub const CARD_SHADOW: (f64, f64) = (26.0, 18.0);
pub const FIGURE_SHADOW: (f64, f64) = (12.0, 8.0);

/// How scenery folds up into a view `view_width` screen pixels wide: over `band` pixels in from
/// either edge, never flatter than `flat`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FoldUp {
    pub view_width: f64,
    pub band: f64,
    pub flat: f64,
}

impl FoldUp {
    /// The games' fold: a band of 300 pixels, a sliver of 0.02.
    pub fn new(view_width: f64) -> FoldUp {
        FoldUp {
            view_width,
            band: 300.0,
            flat: crate::FLAT,
        }
    }

    /// How far up (0 flat, 1 standing) a piece hinged at screen x `x`, `half` screen pixels wide
    /// each way, stands: up as it comes `band` in from either side (its own half width counted),
    /// down again as it leaves, eased.
    pub fn standing_at(&self, x: f64, half: f64) -> f64 {
        let shown = ((x + half) / (half + self.band))
            .min((self.view_width + half - x) / (half + self.band));
        Curve::Smooth.at(shown).max(self.flat)
    }

    /// [`FoldUp::standing_at`] for something on the playfield at world x `x`, the view centred on
    /// world x `cx`.
    pub fn standing(&self, x: f64, half: f64, cx: f64) -> f64 {
        self.standing_at(self.view_width * 0.5 + (x - cx), half)
    }
}

/// A card's transform: at `at`, scaled by `scale`, mirrored in x when `mirror`, stood `up` of the
/// way (its height scaled).
pub fn card_pose(at: (f64, f64), scale: f64, mirror: bool, up: f64) -> Transform {
    let mut t = Transform::at(at.0, at.1);
    t.scale = (if mirror { -scale } else { scale }, scale);
    t.scale.1 *= up;
    t
}

/// A shadow's transform: `at` moved `offset` screen pixels down and right, on a card drawn at
/// `card` screen pixels per unit.
pub fn shadow_of(mut at: Transform, offset: (f64, f64), card: f64) -> Transform {
    at.translation.0 += offset.0 / card;
    at.translation.1 += offset.1 / card;
    at
}
