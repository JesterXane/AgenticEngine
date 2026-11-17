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

use crate::color::Color;
use crate::groups::LayerGroup;
use crate::scene::{DrawItem, View, Visual};
use crate::transform::Affine;
use engine_core::first_person::EyePose;
use engine_core::math::{atan, cos, sin, tan};
use engine_core::timeline::Lerp;
use engine_core::vec::Vec3;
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
    /// The near band (M5-Q10 B), in view depth: a billboard node (or a flat group) at or nearer
    /// than `near.0` isn't drawn, and one between `near.0` and `near.1` fades in from nothing to
    /// full. `(0, 0)`, the default, only drops what is at or behind the eye.
    pub near: (f64, f64),
}

impl Eye {
    /// At `depth` with focal length `focal`, looking straight ahead.
    pub const fn new(depth: f64, focal: f64) -> Eye {
        Eye {
            depth,
            focal,
            yaw: 0.0,
            pitch: 0.0,
            near: (0.0, 0.0),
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
        let (start, full) = self.near;
        if !(start.is_finite() && full.is_finite() && start >= 0.0 && full >= start) {
            return Err(format!(
                "an eye's near band must be finite, from at least 0 and not shrinking, not {:?}",
                self.near
            ));
        }
        Ok(())
    }

    /// The turn and look on screen before the view's roll, in logical pixels: `(-f · tan θ,
    /// f · tan φ)`. Turning right moves the world left; looking up moves it down.
    ///
    /// Within [`HELD_TURN`]'s degree of looking along x (θ near ±π/2, where tan θ runs off to
    /// about 1.6e16), the turn's pan is held at `f · tan(89°)` toward the side turned to, so a flat
    /// backdrop that wide stays in view at every heading (`DECISIONS.md`, 2026-11-17, "Track G:
    /// flat backdrops stay in place at every heading"). It flips side exactly where tan does.
    pub fn pan(&self) -> (f64, f64) {
        (
            0.0 - self.focal * held_tan(self.yaw),
            self.focal * tan(self.pitch),
        )
    }

    /// The zoom a plane at `depth` draws at, `f / (depth - e)`; none at or behind the eye.
    pub fn zoom_at(&self, depth: f64) -> Option<f64> {
        let far = depth - self.depth;
        (far > 0.0).then(|| self.focal / far)
    }
}

/// How far a turn may come toward looking along x before its pan is held: 89°, in radians
/// ([`Eye::pan`]). Short of it the pan is `f · tan θ` exactly, as M5-Q3 B has it.
pub const HELD_TURN: f64 = 89.0 * (PI / 180.0);

/// `tan(yaw)`, held at `tan(HELD_TURN)` (its sign tan's) within a degree of a quarter turn
/// either way.
fn held_tan(yaw: f64) -> f64 {
    let (s, c) = (sin(yaw), cos(yaw));
    if c.abs() >= cos(HELD_TURN) {
        return tan(yaw);
    }
    let side = if (s >= 0.0) == (c >= 0.0) { 1.0 } else { -1.0 };
    side * tan(HELD_TURN)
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
            near: <(f64, f64)>::lerp(&a.near, &b.near, t),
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

/// A depth group's scale under `eye`, against the view's `zoom`: `f / (zoom · (depth - e))`, or 1
/// without a depth. A flat group at or behind the eye has none, so it isn't drawn. A billboard
/// group always has one, since its nodes are placed and culled one by one: behind the eye its
/// plane is taken one unit ahead (see [`group_view`]).
pub fn depth_scale(group: &LayerGroup, eye: Eye, zoom: f64) -> Option<f64> {
    let Some(depth) = group.depth else {
        return Some(1.0);
    };
    match eye.zoom_at(depth) {
        Some(at) => Some(at / zoom),
        None if group.billboard => Some(eye.focal / zoom),
        None => None,
    }
}

/// What a group sees of a `view` with an eye: its center times the parallax, its zoom
/// `f / (depth - e)` times its zoom factor (the view's zoom without a depth; `f` for a billboard
/// group whose plane is at or behind the eye, a plane one unit ahead), and the eye's pan folded in
/// ([`panned`]), so it is flat and has no eye. A billboard group with a depth takes only the
/// look's pan, not the turn's: [`place`] turns each of its nodes exactly.
pub fn group_view(group: &LayerGroup, view: View) -> View {
    let center = (
        view.center.0 * group.parallax.0,
        view.center.1 * group.parallax.1,
    );
    let zoom = match (view.eye, group.depth) {
        (Some(eye), Some(depth)) => eye.zoom_at(depth).unwrap_or(eye.focal),
        _ => view.zoom,
    };
    let seen = panned(View {
        center,
        zoom: zoom * group.zoom,
        ..view
    });
    if group.billboard && group.depth.is_some() && view.eye.is_some() {
        // Carried as a pan, the turn is f · tan(yaw), about 1e19 looking exactly along x; added
        // to each node and taken off again, it lost every node's place (`DECISIONS.md`,
        // 2026-11-17, "Track G: ground and trees vanish when the eye looks exactly along x").
        return View {
            center: (center.0, seen.center.1),
            ..seen
        };
    }
    seen
}

/// How much of a thing at view depth `depth` shows under `eye`'s near band: none at or nearer
/// than its start, all from its end, straight between.
pub fn near_fade(eye: &Eye, depth: f64) -> f64 {
    let (start, full) = eye.near;
    if depth <= start {
        0.0
    } else if depth >= full {
        1.0
    } else {
        (depth - start) / (full - start)
    }
}

/// `visual` faded to `amount` of itself: sprites', meshes' and texts' tints (premultiplied, so
/// every channel); other visuals as they are.
pub fn faded(visual: Visual, amount: f64) -> Visual {
    let fade = |c: Color| Color {
        r: c.r * amount as f32,
        g: c.g * amount as f32,
        b: c.b * amount as f32,
        a: c.a * amount as f32,
    };
    match visual {
        Visual::Sprite(mut sprite) => {
            sprite.tint = fade(sprite.tint);
            Visual::Sprite(sprite)
        }
        Visual::Mesh { mesh, tint } => Visual::Mesh {
            mesh,
            tint: fade(tint),
        },
        Visual::Text { text, tint } => Visual::Text {
            text,
            tint: fade(tint),
        },
        other => other,
    }
}

/// Where a point of a billboard group lies against `view`'s eye: its view depth (along the
/// view direction) and its screen offset from the viewport's middle before the pan and roll,
/// for a point at world `(x, y)` and absolute `depth`, seen by the group's `center` (the eye's
/// times the parallax) with focal length `focal`. None without an eye.
fn eye_space(
    view: View,
    center: (f64, f64),
    focal: f64,
    (x, y): (f64, f64),
    depth: f64,
) -> Option<(f64, (f64, f64))> {
    let eye = view.eye?;
    let (dx, dz) = (x - center.0, depth - eye.depth);
    let (s, c) = (sin(eye.yaw), cos(eye.yaw));
    let across = dx * c - dz * s;
    let ahead = dx * s + dz * c;
    Some((
        ahead,
        (focal * across / ahead, focal * (y - center.1) / ahead),
    ))
}

/// Places a depth group's `item` under the eye (M5 step 2), seen through `views` (interpolated,
/// previous, current); false when it isn't drawn.
///
/// - **A flat group** stays one plane: its items' depth (for depth fog) is their depth from the
///   eye, `depth + z - e`, and the near band fades or drops them by the plane's `depth - e`.
/// - **A billboard group** places each node exactly (M5-Q3 B): its origin's `(x, depth + z)` is
///   turned about the eye into view depth `v`, then projected at `f / v` times the group's zoom
///   factor, still facing the view (plane-aligned, M5-Q8 A). A node without a Z is on the group's
///   plane. The item's map stays a 2D affine (a scale about its origin and a move) in the
///   group's world, so instances and GI's views are unchanged. Its previous and current
///   transforms are placed at their own steps, so motion follows; its depth is `v`, for depth
///   fog (M5-Q9 A); the near band fades or drops it by `v`.
pub(crate) fn place(group: &LayerGroup, item: &mut DrawItem, views: [View; 3]) -> bool {
    let (Some(depth), Some(eye)) = (group.depth, views[0].eye) else {
        return true;
    };
    if !group.billboard {
        let far = depth - eye.depth;
        let fade = near_fade(&eye, far);
        if fade <= 0.0 {
            return false;
        }
        item.depth = Some(depth + item.z.unwrap_or(0.0) - eye.depth);
        if fade < 1.0 {
            item.visual = faded(item.visual, fade);
        }
        return true;
    }
    let project = |view: View, z: Option<f64>, transform: Affine| -> Option<(f64, Affine)> {
        let seen = group_view(group, view);
        let center = (
            view.center.0 * group.parallax.0,
            view.center.1 * group.parallax.1,
        );
        let eye = view.eye?;
        let focal = eye.focal * group.zoom;
        let origin = (transform.m[4], transform.m[5]);
        let (ahead, (x, y)) = eye_space(view, center, focal, origin, depth + z.unwrap_or(0.0))?;
        if ahead <= eye.near.0 || ahead <= 0.0 {
            return None;
        }
        // The node's own zoom over the group's: its scale in the group's world. The group's
        // view takes no pan across ([`group_view`]), since this exact place has the turn; the
        // look's shear stays.
        let r = focal / ahead / seen.zoom;
        let to = (center.0 + x / seen.zoom, center.1 + y / seen.zoom);
        let about = Affine {
            m: [r, 0.0, 0.0, r, to.0 - r * origin.0, to.1 - r * origin.1],
        };
        Some((ahead, about.then_local(transform)))
    };
    let Some((ahead, transform)) = project(views[0], item.z, item.transform) else {
        return false;
    };
    let step = |view: View, z, at| project(view, z, at).map_or(transform, |(_, t)| t);
    item.previous = step(views[1], item.z_previous, item.previous);
    item.current = step(views[2], item.z_current, item.current);
    item.transform = transform;
    item.depth = Some(ahead);
    let fade = near_fade(&eye, ahead);
    if fade < 1.0 {
        item.visual = faded(item.visual, fade);
    }
    true
}

/// A sorted item's key in a view-depth layer (M5-Q9 A): its view depth under `eye` seen from
/// `center`, for its origin's x and its Z (none is the group's plane). The group's depth and
/// parallax add the same to every item in a layer, so they are left out.
pub fn view_depth_key(eye: &Eye, center: (f64, f64), z: Option<f64>, origin: (f64, f64)) -> f64 {
    (origin.0 - center.0) * sin(eye.yaw) + (z.unwrap_or(0.0) - eye.depth) * cos(eye.yaw)
}

/// The view an [`EyePose`] (`engine_core::first_person`) draws through, for a viewport
/// `logical_height` logical pixels tall: its eye at the pose's floor y (the render's depth), its
/// x and height as the center (the render's y is minus the height), its focal length from the
/// pose's field of view ([`focal_for_fov`]), its yaw and pitch, no near band, zoom 1 (for groups
/// without a depth) and level. A game sets a near band or a roll on the result.
pub fn view_from_pose(pose: &EyePose, logical_height: f64) -> View {
    View {
        eye: Some(Eye {
            yaw: pose.yaw,
            pitch: pose.pitch,
            ..Eye::new(pose.position.y, focal_for_fov(pose.fov, logical_height))
        }),
        ..View::new((pose.position.x, 0.0 - pose.position.z), 1.0)
    }
}

/// A screen ray (M5-Q14 A): from `origin` along `direction`, in the render's world axes (x right,
/// y down, depth forward; `engine_core::first_person::render_to_floor` turns them into the floor
/// plan's). `direction` has one unit of view depth per unit, so [`Ray::at`] a view depth is the
/// point there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    pub origin: Vec3,
    pub direction: Vec3,
}

impl Ray {
    /// The point `view_depth` along the view.
    pub fn at(&self, view_depth: f64) -> Vec3 {
        self.origin + self.direction * view_depth
    }
}

/// The eye a view projects through: its own, else M4's distance form (`e = -D`, `f = zoom · D`,
/// straight ahead) where the distance is above 0 and finite; none for a flat view.
pub(crate) fn eye_of(view: &View) -> Option<Eye> {
    view.eye.or_else(|| {
        view.distance
            .filter(|d| *d > 0.0 && d.is_finite())
            .map(|d| Eye::new(0.0 - d, view.zoom * d))
    })
}

/// The view's roll on screen as (cos, sin): a pre-roll offset `(x, y)` lands at
/// `(c x + s y, -s x + c y)`, as [`View::matrix`] turns the world.
fn roll(view: &View) -> (f64, f64) {
    if view.rotation == 0.0 {
        (1.0, 0.0)
    } else {
        (cos(view.rotation), sin(view.rotation))
    }
}

impl View {
    /// Where the world point `point` (x, y down, absolute depth) is drawn in a `viewport` of
    /// logical pixels, and its view depth (M5-Q14 A): the exact pinhole billboards are placed by
    /// (step 2), with the look's shear and the view's roll, for a group with parallax and zoom
    /// factor 1. Under M4's distance it is where billboard Z draws. None for a flat view or a
    /// point at or behind the eye.
    pub fn project(&self, point: Vec3, viewport: (f64, f64)) -> Option<((f64, f64), f64)> {
        let eye = eye_of(self)?;
        let (dx, dz) = (point.x - self.center.0, point.z - eye.depth);
        let (s, c) = (sin(eye.yaw), cos(eye.yaw));
        let across = dx * c - dz * s;
        let ahead = dx * s + dz * c;
        if ahead.is_nan() || ahead <= 0.0 {
            return None;
        }
        let x = eye.focal * across / ahead;
        let y = eye.focal * (point.y - self.center.1) / ahead + eye.focal * tan(eye.pitch);
        let (rc, rs) = roll(self);
        Some((
            (
                viewport.0 / 2.0 + rc * x + rs * y,
                viewport.1 / 2.0 - rs * x + rc * y,
            ),
            ahead,
        ))
    }

    /// The ray from the eye through `screen` (logical pixels of `viewport`), the inverse of
    /// [`View::project`]: every point on it projects back to `screen`, at its view depth. None for
    /// a flat view.
    pub fn ray(&self, screen: (f64, f64), viewport: (f64, f64)) -> Option<Ray> {
        let eye = eye_of(self)?;
        let (ox, oy) = (screen.0 - viewport.0 / 2.0, screen.1 - viewport.1 / 2.0);
        let (rc, rs) = roll(self);
        let (x, y) = (rc * ox - rs * oy, rs * ox + rc * oy);
        let across = x / eye.focal;
        let down = (y - eye.focal * tan(eye.pitch)) / eye.focal;
        let (s, c) = (sin(eye.yaw), cos(eye.yaw));
        Some(Ray {
            origin: Vec3::new(self.center.0, self.center.1, eye.depth),
            direction: Vec3::new(across * c + s, down, c - across * s),
        })
    }
}
