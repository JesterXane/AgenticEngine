//! The projective ground (track G, M5 step 6; `DECISIONS.md`, 2026-11-12, "Track G, M5's ground
//! and first-person GI": M5-Q7 B1, "a projective ground draw: a textured floor in perspective, one
//! new draw kind inside the world pass, WebGL2 and WebGPU"; design `docs/design/g-controls-fpview.md`,
//! M5-Q7 and M5.8).
//!
//! A [`Ground`] is a horizontal plane at a world y, textured over a rectangle of the floor plan
//! (x and depth) with a texture of its own that repeats every `tile` world units. The game sets it
//! on a world node ([`crate::scene::Scene::set_ground`]), so it draws in that node's layer and tree
//! order, or by its key in a sorted layer, inside the world pass with everything else, and its
//! layer group's light, fog, blur and bloom apply to it.
//!
//! It is drawn per pixel: each pixel's ray from the eye, by [`View::ray`]'s pinhole, look shear and
//! roll, meets the plane at a floor point, which samples the texture there (mipmapped, with
//! anisotropic filtering where the device has it). [`hit`] and [`horizon_row`] are the same
//! formulas on the CPU. Through a flat view (no eye and no M4 distance) there is no horizon, and a
//! ground draws nothing.
//!
//! **GI** (M5-Q12 B): the floor-plan domain's light read per pixel at the floor point is the GI
//! session's work, after 3b-GI is code complete. Its place is marked `GROUND_GI_HOOK` in
//! [`GROUND_SHADER`]. Until then the ground is lit as a sprite in its group is: its layer's ambient
//! and whatever its group's light buffer holds at the pixel.

use crate::color::Color;
use crate::first_person::Eye;
use crate::fog::Fog;
use crate::groups::LayerGroup;
use crate::scene::View;
use engine_core::math::{cos, sin, tan};

/// Names a ground texture ([`crate::renderer::Renderer::add_ground_texture`]). Ground textures are
/// their own, not atlas images: each has a full mip chain and repeats at its edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GroundTextureId(pub u32);

/// A textured floor in perspective.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ground {
    pub texture: GroundTextureId,
    /// The floor rectangle it covers, from and to: across in world x, and in depth (the axis of
    /// [`crate::groups::LayerGroup::depth`] and the eye's).
    pub x: (f64, f64),
    pub depth: (f64, f64),
    /// The plane's world y (y points down, so it is minus the floor's height; 0 by default).
    pub y: f64,
    /// World units one repeat of the texture covers, across and in depth. The texture's top-left
    /// texel is at the rectangle's far-left corner (x from, depth to), its rows running toward the
    /// eye, as a map of the floor seen from above with the far side at the top; a tile the size of
    /// the rectangle lays the texture over it once.
    pub tile: (f64, f64),
    /// Multiplies the texture (linear, premultiplied).
    pub tint: Color,
}

impl Ground {
    /// `texture` over `x` and `depth` at y 0, repeating every `tile`, untinted.
    pub const fn new(
        texture: GroundTextureId,
        x: (f64, f64),
        depth: (f64, f64),
        tile: (f64, f64),
    ) -> Ground {
        Ground {
            texture,
            x,
            depth,
            y: 0.0,
            tile,
            tint: Color::WHITE,
        }
    }

    /// The rectangle finite and not empty, the plane finite, the tile above 0 and finite, and the
    /// tint finite.
    pub fn check(&self) -> Result<(), String> {
        let span = |(from, to): (f64, f64)| from.is_finite() && to.is_finite() && from < to;
        if !(span(self.x) && span(self.depth)) {
            return Err(format!(
                "a ground's rectangle must be finite and run from less to more, not x {:?} and depth {:?}",
                self.x, self.depth
            ));
        }
        if !self.y.is_finite() {
            return Err(format!("a ground's y must be finite, not {}", self.y));
        }
        let (a, b) = self.tile;
        if !(a.is_finite() && b.is_finite() && a > 0.0 && b > 0.0) {
            return Err(format!(
                "a ground's tile must be above 0 and finite, not {:?}",
                self.tile
            ));
        }
        let t = self.tint;
        if ![t.r, t.g, t.b, t.a].iter().all(|c| c.is_finite()) {
            return Err(format!("a ground's tint must be finite, not {t:?}"));
        }
        Ok(())
    }
}

/// A ground as a frame draws it: the ground, and the views it is seen through, interpolated and at
/// the previous and current steps (for its motion). [`crate::groups::split`] gives them its layer
/// group's parallax and zoom factor ([`group_view`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundDraw {
    pub ground: Ground,
    pub views: [View; 3],
}

/// `view` as a ground in `group` sees it: the eye (its own, or M4's distance form) at the group's
/// center (the eye's times the parallax), its focal length times the group's zoom factor, as
/// billboards are placed ([`crate::first_person`]). A flat view is returned as it is.
pub fn group_view(group: &LayerGroup, view: View) -> View {
    let Some(eye) = crate::first_person::eye_of(&view) else {
        return view;
    };
    View {
        center: (
            view.center.0 * group.parallax.0,
            view.center.1 * group.parallax.1,
        ),
        eye: Some(Eye {
            focal: eye.focal * group.zoom,
            ..eye
        }),
        distance: None,
        ..view
    }
}

/// Where a pixel's ray meets a ground's plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundHit {
    pub x: f64,
    pub depth: f64,
    /// How far ahead along the view it is (the ray's parameter, [`crate::first_person::Ray::at`]).
    pub view_depth: f64,
}

/// Where the ray through `screen` (logical pixels of `viewport`) meets the plane at world `y`, as
/// the ground's shader finds it: none for a flat view, a ray parallel to the plane, or a plane
/// behind the eye along it.
pub fn hit(view: &View, y: f64, screen: (f64, f64), viewport: (f64, f64)) -> Option<GroundHit> {
    let ray = view.ray(screen, viewport)?;
    let t = (y - ray.origin.y) / ray.direction.y;
    if !(t.is_finite() && t > 0.0) {
        return None;
    }
    let at = ray.at(t);
    Some(GroundHit {
        x: at.x,
        depth: at.z,
        view_depth: t,
    })
}

/// The row in `column` (logical pixels of `viewport`) where rays run level, the horizon: the
/// middle row moved down by `f · tan(pitch)` when level, tilted with the view's roll. None for a
/// flat view, or a view rolled a quarter turn (the horizon then runs down the screen).
pub fn horizon_row(view: &View, column: f64, viewport: (f64, f64)) -> Option<f64> {
    let eye = crate::first_person::eye_of(view)?;
    let (rc, rs) = if view.rotation == 0.0 {
        (1.0, 0.0)
    } else {
        (cos(view.rotation), sin(view.rotation))
    };
    if rc.abs() < 1e-12 {
        return None;
    }
    // The ray's rise is 0 where the turned offset's y is f · tan(pitch) (`View::ray`).
    let ox = column - viewport.0 / 2.0;
    let oy = (eye.focal * tan(eye.pitch) - rs * ox) / rc;
    Some(viewport.1 / 2.0 + oy)
}

/// The size of one ground instance in the vertex buffer: 13 four-float attributes.
pub const GROUND_INSTANCE_BYTES: u64 = 208;

/// An eye at one step, for the ground's motion: its x, y, depth and focal length; sin yaw, cos
/// yaw, tan pitch and the roll's cos; and the roll's sin.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GroundStep {
    pub eye: [f32; 4],
    pub look: [f32; 4],
    pub roll_sin: f32,
}

/// One ground as the GPU draws it: a quad over the whole pass, each pixel finding its floor point.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GroundInstance {
    /// The eye it is drawn through: its x, its y, its depth and its focal length in logical
    /// pixels.
    pub eye: [f32; 4],
    /// sin yaw, cos yaw, tan pitch, and the plane's y.
    pub look: [f32; 4],
    /// The roll's cos and sin; what adds to a pixel's view depth for depth fog (0 under an eye, the
    /// eye's depth under M4's distance, whose items fog by absolute depth); and the layer's fog
    /// amount at the plane's height.
    pub roll: [f32; 4],
    /// x from, depth from, x to, depth to.
    pub area: [f32; 4],
    /// World units a repeat, across and in depth.
    pub tile: [f32; 2],
    /// Linear, premultiplied.
    pub tint: [f32; 4],
    /// The layer's fog colour and desaturation (+ 2 where it takes GI's light), as sprites carry
    /// it; all 0 without fog.
    pub fog: [f32; 4],
    /// The fog's two depths and its amounts there ([`Fog::depths`], [`Fog::depth_amounts`]).
    pub fog_depth: [f32; 4],
    /// The layer's ambient and the node's lit amount (all 0 where unlit).
    pub light: [f32; 4],
    /// The eyes at the previous and current steps: the drawn one for both without motion.
    pub previous: GroundStep,
    pub current: GroundStep,
}

impl GroundInstance {
    /// The vertex-buffer bytes, little-endian f32, in the shader's attribute order: eye, look,
    /// roll, area, tint, fog, fog depth, light, the previous eye and look, the current eye and
    /// look, then the two steps' roll sins and the tile.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(GROUND_INSTANCE_BYTES as usize);
        self.write(&mut bytes);
        bytes
    }

    pub(crate) fn write(&self, bytes: &mut Vec<u8>) {
        let more = [
            self.previous.roll_sin,
            self.current.roll_sin,
            self.tile[0],
            self.tile[1],
        ];
        let fields = [
            &self.eye,
            &self.look,
            &self.roll,
            &self.area,
            &self.tint,
            &self.fog,
            &self.fog_depth,
            &self.light,
            &self.previous.eye,
            &self.previous.look,
            &self.current.eye,
            &self.current.look,
            &more,
        ];
        for v in fields.into_iter().flatten() {
            bytes.extend(v.to_le_bytes());
        }
    }
}

/// `view`'s eye at one step, none for a flat view.
fn step(view: &View) -> Option<GroundStep> {
    let eye = crate::first_person::eye_of(view)?;
    let (rc, rs) = if view.rotation == 0.0 {
        (1.0, 0.0)
    } else {
        (cos(view.rotation), sin(view.rotation))
    };
    Some(GroundStep {
        eye: [
            view.center.0 as f32,
            view.center.1 as f32,
            eye.depth as f32,
            eye.focal as f32,
        ],
        look: [
            sin(eye.yaw) as f32,
            cos(eye.yaw) as f32,
            tan(eye.pitch) as f32,
            rc as f32,
        ],
        roll_sin: rs as f32,
    })
}

/// `draw`'s instance, with its layer's `fog` (and the fog and light fields sprites on its layer
/// carry, `fog_fields` and `light`), its motion from its step views when `moving`; none through a
/// flat view.
pub(crate) fn instance(
    draw: &GroundDraw,
    fog: Option<Fog>,
    fog_fields: [f32; 4],
    light: [f32; 4],
    moving: bool,
) -> Option<GroundInstance> {
    let [view, previous, current] = &draw.views;
    let drawn = step(view)?;
    let (previous, current) = if moving {
        (
            step(previous).unwrap_or(drawn),
            step(current).unwrap_or(drawn),
        )
    } else {
        (drawn, drawn)
    };
    let g = &draw.ground;
    // Under M4's distance items fog by absolute depth, which is the eye's plus the view depth.
    let fog_from = if view.eye.is_some() {
        0.0
    } else {
        drawn.eye[2]
    };
    let (fog_depth, at_plane) = match fog {
        Some(f) => (
            [
                f.depths.0 as f32,
                f.depths.1 as f32,
                f.depth_amounts.0 as f32,
                f.depth_amounts.1 as f32,
            ],
            f.amount_at(g.y) as f32,
        ),
        None => ([0.0; 4], 0.0),
    };
    let t = g.tint;
    Some(GroundInstance {
        eye: drawn.eye,
        look: [drawn.look[0], drawn.look[1], drawn.look[2], g.y as f32],
        roll: [drawn.look[3], drawn.roll_sin, fog_from, at_plane],
        area: [
            g.x.0 as f32,
            g.depth.0 as f32,
            g.x.1 as f32,
            g.depth.1 as f32,
        ],
        tile: [g.tile.0 as f32, g.tile.1 as f32],
        tint: [t.r, t.g, t.b, t.a],
        fog: if fog.is_some() { fog_fields } else { [0.0; 4] },
        fog_depth,
        light,
        previous,
        current,
    })
}
