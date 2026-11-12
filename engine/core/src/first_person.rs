//! First-person helpers for the simulation (track G, M5; `DECISIONS.md`, 2026-11-09, "Track G
//! wave 2: M2, M5, M6 rest, M7, M9 and M13"; design `docs/design/g-controls-fpview.md`, M5).
//!
//! Angles are on the floor plan: x right, y forward (`engine-render`'s depth), z up (the render's
//! y points down, so up is its -y). A heading or yaw of 0 points along +y, and positive turns
//! toward +x: clockwise seen from above, to the right for the eye.
//!
//! - **Direction views** (M5-Q8, N chosen by the game): which of a node's N painted views to
//!   show, and whether mirrored, from its heading against the eye's yaw ([`direction_view`]).
//! - **The eye pose** (M5-Q1 A): [`EyePose`], hashed with the game's state, with its forward,
//!   right and aim; [`Look`] turns it from deltas and sticks by the game's settings.

use crate::math::{cos, sin, tan};
use crate::state_hash::{StateHash, StateHasher};
use crate::vec::{Vec2, Vec3};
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

/// The default vertical field of view, 50° (M5-Q11: Hor+, 79° across at 16:9).
pub const DEFAULT_FOV: f64 = 50.0 * PI / 180.0;
/// The narrowest field of view the player setting offers, 40° (M5-Q11).
pub const MIN_FOV: f64 = 40.0 * PI / 180.0;
/// The widest field of view the player setting offers, 70° (M5-Q11).
pub const MAX_FOV: f64 = 70.0 * PI / 180.0;
/// The default look up and down, ±20° (M5-Q5 B).
pub const DEFAULT_PITCH_LIMIT: f64 = 20.0 * PI / 180.0;

/// A floor-plan point or direction (x right, y forward, z up) in the render's axes (x right, y
/// down, depth forward): `(x, -z, y)`.
pub fn floor_to_render(v: Vec3) -> Vec3 {
    Vec3::new(v.x, 0.0 - v.z, v.y)
}

/// A render-axes point or direction (x right, y down, depth forward) on the floor plan (x right,
/// y forward, z up): `(x, depth, -y)`.
pub fn render_to_floor(v: Vec3) -> Vec3 {
    Vec3::new(v.x, v.z, 0.0 - v.y)
}

/// The first-person eye in the simulation (M5-Q1 A), hashed with the game's state: where it is
/// on the floor plan (z is the eye's height, set by the game each step, M5-Q6 B), its turn and
/// look in radians, and its vertical field of view. The game moves it (with M8's collision);
/// [`Look`] turns it. `engine-render`'s `first_person::view_from_pose` draws through it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EyePose {
    pub position: Vec3,
    /// Positive turns right (toward +x); 0 looks along +y.
    pub yaw: f64,
    /// Positive looks up, drawn as a y-shear.
    pub pitch: f64,
    /// The vertical field of view in radians (a player setting the game passes in and saves;
    /// [`MIN_FOV`] to [`MAX_FOV`] is the offered range).
    pub fov: f64,
}

impl EyePose {
    /// At `position`, looking along +y, level, at [`DEFAULT_FOV`].
    pub const fn new(position: Vec3) -> EyePose {
        EyePose {
            position,
            yaw: 0.0,
            pitch: 0.0,
            fov: DEFAULT_FOV,
        }
    }

    /// Position and yaw finite; pitch inside a quarter turn; field of view above 0 and below a
    /// half turn.
    pub fn check(&self) -> Result<(), String> {
        let p = self.position;
        if !(p.x.is_finite() && p.y.is_finite() && p.z.is_finite() && self.yaw.is_finite()) {
            return Err(format!(
                "an eye pose's position and yaw must be finite, not {p:?} and {}",
                self.yaw
            ));
        }
        if !(self.pitch.is_finite() && self.pitch.abs() < PI / 2.0) {
            return Err(format!(
                "an eye pose's pitch must be inside a quarter turn, not {}",
                self.pitch
            ));
        }
        if !(self.fov > 0.0 && self.fov < PI) {
            return Err(format!(
                "an eye pose's field of view must be above 0 and below a half turn, not {}",
                self.fov
            ));
        }
        Ok(())
    }

    /// The way the eye faces on the floor, unit length: `(sin yaw, cos yaw)`.
    pub fn forward(&self) -> Vec2 {
        Vec2::new(sin(self.yaw), cos(self.yaw))
    }

    /// Its right on the floor, unit length: forward × up, `(cos yaw, -sin yaw)`.
    pub fn right(&self) -> Vec2 {
        Vec2::new(cos(self.yaw), 0.0 - sin(self.yaw))
    }

    /// The ray through the middle of the screen: forward on the floor, rising `tan pitch` per unit
    /// (the y-shear's), so it has unit length along the floor.
    pub fn aim(&self) -> Vec3 {
        Vec3::from_plane(self.forward(), tan(self.pitch))
    }
}

impl StateHash for EyePose {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.position.hash_state(hasher);
        self.yaw.hash_state(hasher);
        self.pitch.hash_state(hasher);
        self.fov.hash_state(hasher);
    }
}

/// How look input turns an [`EyePose`] (M5-Q1 A: settings passed in, so the game keeps the
/// player's sensitivity and invert; M2-Q4's deltas and the sticks are turned into angles here).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Radians per logical pixel of delta (mouse look and drag look).
    pub mouse: f64,
    /// Radians per second with a stick held fully over.
    pub stick: f64,
    /// Up on the mouse or stick looks down.
    pub invert_y: bool,
    /// The arc the yaw is held inside (M5-Q2 B), min to max; none turns all the way round, the
    /// yaw kept inside a half turn either way.
    pub yaw_limits: Option<(f64, f64)>,
    /// The look up and down is held within ± this, 0 to below a quarter turn.
    pub pitch_limit: f64,
}

impl Look {
    /// `mouse` radians per logical pixel and `stick` radians per second, not inverted, any yaw,
    /// ±[`DEFAULT_PITCH_LIMIT`].
    pub const fn new(mouse: f64, stick: f64) -> Look {
        Look {
            mouse,
            stick,
            invert_y: false,
            yaw_limits: None,
            pitch_limit: DEFAULT_PITCH_LIMIT,
        }
    }

    /// Rates finite; the pitch limit 0 to below a quarter turn; yaw limits finite and in order.
    pub fn check(&self) -> Result<(), String> {
        if !(self.mouse.is_finite() && self.stick.is_finite()) {
            return Err(format!(
                "a look's rates must be finite, not {} and {}",
                self.mouse, self.stick
            ));
        }
        if !(self.pitch_limit >= 0.0 && self.pitch_limit < PI / 2.0) {
            return Err(format!(
                "a look's pitch limit must be 0 to below a quarter turn, not {}",
                self.pitch_limit
            ));
        }
        if let Some((min, max)) = self.yaw_limits
            && !(min.is_finite() && max.is_finite() && min <= max)
        {
            return Err(format!(
                "a look's yaw limits must be finite and in order, not {min} and {max}"
            ));
        }
        Ok(())
    }

    /// Turns `pose` by a step's look: `delta` (logical pixels, x right and y down, from
    /// `InputFrame::delta`) times [`Look::mouse`], plus `stick` (x right, up negative) times
    /// [`Look::stick`] times `dt`. Right turns right and up looks up (unless inverted); the pitch
    /// and yaw are then held inside their limits. Input that isn't finite is ignored.
    pub fn apply(&self, pose: &mut EyePose, delta: (f64, f64), stick: (f64, f64), dt: f64) {
        let turn = delta.0 * self.mouse + stick.0 * self.stick * dt;
        let rise = 0.0 - (delta.1 * self.mouse + stick.1 * self.stick * dt);
        if !(turn.is_finite() && rise.is_finite()) {
            return;
        }
        let rise = if self.invert_y { 0.0 - rise } else { rise };
        let yaw = pose.yaw + turn;
        pose.yaw = match self.yaw_limits {
            Some((min, max)) => yaw.clamp(min, max),
            None => {
                // Into (-π, π].
                let wrapped = (yaw + PI).rem_euclid(TAU) - PI;
                if wrapped == -PI { PI } else { wrapped }
            }
        };
        pose.pitch = (pose.pitch + rise).clamp(0.0 - self.pitch_limit, self.pitch_limit);
    }
}
