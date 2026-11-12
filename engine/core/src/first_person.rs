//! First-person helpers for the simulation (track G, M5; `DECISIONS.md`, 2026-11-09, "Track G
//! wave 2: M2, M5, M6 rest, M7, M9 and M13"; design `docs/design/g-controls-fpview.md`, M5).
//!
//! Angles are on the floor plan: x right, y forward (`engine-render`'s depth), z up (the render's
//! y points down, so up is its -y). A heading or yaw of 0 points along +y, and positive turns
//! toward +x: clockwise seen from above, to the right for the eye.
//!
//! - **Direction views** (M5-Q8, N chosen by the game): which of a node's N painted views to
//!   show, and whether mirrored, from its heading against the eye's yaw ([`direction_view`]).

use std::f64::consts::{PI, TAU};

/// Which of a node's views to draw: `index` 0 faces the eye, and the views go round clockwise
/// (seen from above) in even steps; `mirrored` means drawn flipped across.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirectionView {
    pub index: u32,
    pub mirrored: bool,
}

/// The view a node heading `heading` shows to an eye at yaw `view_yaw` (both in radians, as the
/// module says), out of `count` views evenly round ([`direction_view_at`]). Plane-aligned
/// billboards all face the view plane, so the eye's yaw decides, not the bearing to the node.
pub fn direction_view(heading: f64, view_yaw: f64, count: u32, mirror: bool) -> DirectionView {
    direction_view_at(heading - view_yaw - PI, count, mirror)
}

/// The view at `relative` radians clockwise from facing the eye, out of `count` views evenly round,
/// view `i` centred on `i / count` of a turn. Each view covers the angles nearest it; an angle on
/// the edge between two goes to the next view clockwise.
///
/// With `mirror`, only the views on the near side of the turn are painted (0 to `count / 2`), and
/// a view past `count / 2` is drawn as `count - i` flipped. With one view, mirroring flips it
/// when the node faces the other way across the screen (`relative` past a half turn), so the
/// painted view faces the way a quarter turn clockwise does.
///
/// No views, or an angle that isn't finite, gives view 0 as painted.
pub fn direction_view_at(relative: f64, count: u32, mirror: bool) -> DirectionView {
    let painted = DirectionView {
        index: 0,
        mirrored: false,
    };
    if count == 0 || !relative.is_finite() {
        return painted;
    }
    if count == 1 {
        return DirectionView {
            index: 0,
            mirrored: mirror && relative.rem_euclid(TAU) > PI,
        };
    }
    let width = TAU / count as f64;
    // Shifted by half a view first, so view 0's edges are found without wrapping twice.
    let index = (((relative + width / 2.0).rem_euclid(TAU) / width).floor() as u32).min(count - 1);
    if mirror && index > count / 2 {
        DirectionView {
            index: count - index,
            mirrored: true,
        }
    } else {
        DirectionView {
            index,
            mirrored: false,
        }
    }
}
