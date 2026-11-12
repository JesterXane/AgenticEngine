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
//! `GROUND_SHADER`. Until then the ground is lit as a sprite in its group is: its layer's ambient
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
    /// A second texture multiplied in, tiling finer for the ground near the eye; none by default.
    pub detail: Option<GroundDetail>,
}

/// A ground's detail texture (`DECISIONS.md`, 2026-11-12, "Track G, M5 step 6, the projective ground
/// as built": an optional detail texture multiplied in): `texture` repeating every `tile` world
/// units from the same far-left corner, multiplying the ground's own colour by twice its own, so a
/// mid grey (0.5 in linear light) leaves it as it is, as the prototype's detail did. Its alpha is
/// unused. A detail texture that isn't added counts as mid grey.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundDetail {
    pub texture: GroundTextureId,
    pub tile: (f64, f64),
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
            detail: None,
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
        if let Some(GroundDetail { tile: (a, b), .. }) = self.detail
            && !(a.is_finite() && b.is_finite() && a > 0.0 && b > 0.0)
        {
            return Err(format!(
                "a ground's detail tile must be above 0 and finite, not {:?}",
                (a, b)
            ));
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

/// The size of one ground instance in the vertex buffer: 14 four-float attributes.
pub const GROUND_INSTANCE_BYTES: u64 = 224;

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
    /// Detail repeats per repeat of the ground's own texture, across and in depth (its tile over the
    /// detail's); 0 without detail.
    pub detail: [f32; 2],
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
    /// look, the two steps' roll sins and the tile, then the detail's repeats.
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
            &[self.detail[0], self.detail[1], 0.0, 0.0],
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
        detail: g.detail.map_or([0.0; 2], |d| {
            [(g.tile.0 / d.tile.0) as f32, (g.tile.1 / d.tile.1) as f32]
        }),
        tint: [t.r, t.g, t.b, t.a],
        fog: if fog.is_some() { fog_fields } else { [0.0; 4] },
        fog_depth,
        light,
        previous,
        current,
    })
}

/// The ground's shader, before `LIGHT_SHADER`, `FOG_SHADER` and `VELOCITY_SHADER` (in the
/// renderer). A quad over the pass's whole viewport; each pixel's ray from the eye, by
/// [`View::ray`]'s formulas, meets the plane, and the floor point samples the texture with explicit
/// gradients of the unwrapped coordinates, so a tile's seam picks the right mip level. The
/// rectangle's edges are smoothed over a pixel. The light, then the fog: the layer's amount at the
/// plane's height or the depth's at the pixel's view depth, whichever is larger (as
/// [`Fog::at_depth`] raises a sprite's).
pub(crate) const GROUND_SHADER: &str = r#"
struct Globals { viewport: vec2<f32>, ramp_rows: f32, light: f32, up: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> globals: Globals;
@group(1) @binding(0) var ground_texture: texture_2d<f32>;
@group(1) @binding(1) var ground_sampler: sampler;
// The detail texture, or a mid-grey texel (0.5, exactly) where the ground has none.
@group(1) @binding(2) var detail_texture: texture_2d<f32>;

struct Instance {
    @location(0) eye: vec4<f32>,
    @location(1) look: vec4<f32>,
    @location(2) roll: vec4<f32>,
    @location(3) area: vec4<f32>,
    @location(4) tint: vec4<f32>,
    @location(5) fog: vec4<f32>,
    @location(6) fog_depth: vec4<f32>,
    @location(7) light: vec4<f32>,
    @location(8) previous_eye: vec4<f32>,
    @location(9) previous_look: vec4<f32>,
    @location(10) current_eye: vec4<f32>,
    @location(11) current_look: vec4<f32>,
    @location(12) more: vec4<f32>,
    @location(13) detail: vec4<f32>,
};
struct Out {
    @builtin(position) position: vec4<f32>,
    // The logical position, then the detail's repeats per ground repeat (the same at every corner,
    // so it needs no location of its own: WebGL2 has 15).
    @location(0) logical: vec4<f32>,
    @location(1) @interpolate(flat) eye: vec4<f32>,
    @location(2) @interpolate(flat) look: vec4<f32>,
    @location(3) @interpolate(flat) roll: vec4<f32>,
    @location(4) @interpolate(flat) area: vec4<f32>,
    @location(5) @interpolate(flat) tint: vec4<f32>,
    @location(6) @interpolate(flat) fog: vec4<f32>,
    @location(7) @interpolate(flat) fog_depth: vec4<f32>,
    @location(8) @interpolate(flat) light: vec4<f32>,
    @location(9) @interpolate(flat) previous_eye: vec4<f32>,
    @location(10) @interpolate(flat) previous_look: vec4<f32>,
    @location(11) @interpolate(flat) current_eye: vec4<f32>,
    @location(12) @interpolate(flat) current_look: vec4<f32>,
    @location(13) @interpolate(flat) more: vec4<f32>,
};

@vertex fn vs(@builtin(vertex_index) v: u32, i: Instance) -> Out {
    // A triangle strip over the pass's whole viewport: (0, 0), (1, 0), (0, 1), (1, 1).
    let corner = vec2<f32>(f32(v & 1u), f32(v >> 1u));
    var out: Out;
    out.position = vec4(corner.x * 2.0 - 1.0, 1.0 - corner.y * 2.0, 0.0, 1.0);
    out.logical = vec4(corner * globals.viewport, i.detail.xy);
    out.eye = i.eye;
    out.look = i.look;
    out.roll = i.roll;
    out.area = i.area;
    out.tint = i.tint;
    out.fog = i.fog;
    out.fog_depth = i.fog_depth;
    out.light = i.light;
    out.previous_eye = i.previous_eye;
    out.previous_look = i.previous_look;
    out.current_eye = i.current_eye;
    out.current_look = i.current_look;
    out.more = i.more;
    return out;
}

// Where this pixel's ray meets the plane, as View::ray finds the ray: (x, depth, view depth), the
// view depth at most 0 where it doesn't. The view's middle is the pass's, a guard band included
// (it grows the viewport by the same margin on every side).
fn ground_hit(in: Out) -> vec3<f32> {
    let f = in.eye.w;
    let o = in.logical.xy - globals.viewport * 0.5;
    let rc = in.roll.x;
    let rs = in.roll.y;
    let x = rc * o.x - rs * o.y;
    let y = rs * o.x + rc * o.y;
    let across = x / f;
    let down = (y - f * in.look.z) / f;
    let s = in.look.x;
    let c = in.look.y;
    let t = select(-1.0, (in.look.w - in.eye.y) / down, abs(down) > 1e-7);
    return vec3(in.eye.x + (across * c + s) * t, in.eye.z + (c - across * s) * t, t);
}

// Where world point p (x, y, depth) is drawn by an eye at one step, from the view's middle, and
// its view depth, as View::project does.
fn ground_project(eye: vec4<f32>, look: vec4<f32>, roll_sin: f32, p: vec3<f32>) -> vec3<f32> {
    let dx = p.x - eye.x;
    let dz = p.z - eye.z;
    let across = dx * look.y - dz * look.x;
    let ahead = dx * look.x + dz * look.y;
    let x = eye.w * across / ahead;
    let y = eye.w * (p.y - eye.y) / ahead + eye.w * look.z;
    let rc = look.w;
    return vec3(rc * x + roll_sin * y, -roll_sin * x + rc * y, ahead);
}

// The ground's lit and fogged colour at this pixel, transparent off it. Taken in uniform control
// flow (it uses derivatives).
fn ground_color(in: Out) -> vec4<f32> {
    let hit = ground_hit(in);
    let found = hit.z > 0.0;
    let at = select(vec2(0.0), hit.xy, found);
    // The texture's top-left at the rectangle's far-left corner, a tile a repeat.
    let uv = vec2((at.x - in.area.x) / in.more.z, (in.area.w - at.y) / in.more.w);
    let inside = min(min(at.x - in.area.x, in.area.z - at.x), min(at.y - in.area.y, in.area.w - at.y));
    let edge = select(-1.0, inside, found);
    let width = fwidth(edge);
    let own = textureSampleGrad(ground_texture, ground_sampler, uv, dpdx(uv), dpdy(uv));
    // The detail from the same corner, multiplying by twice its own (mid grey keeps the ground).
    let fine = uv * in.logical.zw;
    let detail = textureSampleGrad(detail_texture, ground_sampler, fine, dpdx(fine), dpdy(fine));
    let texel = vec4(own.rgb * detail.rgb * 2.0, own.a);
    let cover = select(0.0, clamp(edge / max(width, 1e-6) + 0.5, 0.0, 1.0), found);
    let color = texel * in.tint * cover;
    // GROUND_GI_HOOK: the floor-plan domain's light at (at.x, at.y), read per pixel (M5-Q12 B;
    // the GI session's work, after 3b-GI is code complete). Until then, lit as a sprite in its
    // group is.
    let shaded = lit(color, in.light, in.position);
    let depth = hit.z + in.roll.z;
    let span = in.fog_depth.y - in.fog_depth.x;
    let k = select(0.0, clamp((depth - in.fog_depth.x) / span, 0.0, 1.0), span != 0.0);
    let amount = max(in.roll.w, mix(in.fog_depth.z, in.fog_depth.w, k));
    return fogged(shaded, in.fog, vec4(0.0, 0.0, amount, amount), 0.0, in.light, in.position);
}

@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    let c = ground_color(in);
    if c.a <= 0.0 {
        discard;
    }
    return c;
}

// With its motion: where its floor point was drawn at the previous step against the current one.
@fragment fn fs_velocity(in: Out) -> WithVelocity {
    let c = ground_color(in);
    if c.a <= 0.0 {
        discard;
    }
    let hit = ground_hit(in);
    let p = vec3(hit.x, in.look.w, hit.y);
    let before = ground_project(in.previous_eye, in.previous_look, in.more.x, p);
    let after = ground_project(in.current_eye, in.current_look, in.more.y, p);
    let moved = select(vec2(0.0), after.xy - before.xy, before.z > 0.0 && after.z > 0.0);
    return with_velocity(c, moved);
}

// The overdraw view's count, where the ground draws.
@fragment fn fs_count(in: Out) -> @location(0) vec4<f32> {
    if ground_color(in).a <= 0.0 {
        discard;
    }
    return vec4<f32>(1.0 / 32.0);
}
"#;

/// The renderer's ground textures and this frame's ground instances on the GPU
/// ([`crate::renderer::Renderer::add_ground_texture`]).
#[derive(Default)]
pub(crate) struct GroundGpu {
    /// Each texture and its view.
    pub(crate) textures:
        std::collections::HashMap<GroundTextureId, (wgpu::Texture, wgpu::TextureView)>,
    /// Each drawn pair's bind group (its texture, [`GroundGpu::sampler`], and its detail texture or
    /// the mid-grey texel), by the draw's texture and detail; made before a frame draws, emptied
    /// when a texture is added or removed.
    pub(crate) binds:
        std::collections::HashMap<(GroundTextureId, Option<GroundTextureId>), wgpu::BindGroup>,
    /// Trilinear, repeating, with up to 16× anisotropic filtering where the device has it; made
    /// with the first texture.
    pub(crate) sampler: Option<wgpu::Sampler>,
    /// One texel of exactly 0.5 (half floats), the detail of a ground without one.
    pub(crate) neutral: Option<(wgpu::Texture, wgpu::TextureView)>,
    pub(crate) instances: Option<wgpu::Buffer>,
}

/// The bind group layout of a ground draw's textures: its texture, the sampler, its detail.
pub(crate) fn layout(gpu: &crate::gpu::Gpu) -> wgpu::BindGroupLayout {
    let texture = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    gpu.bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("ground textures"),
        entries: &[
            texture(0),
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            texture(2),
        ],
    })
}

impl GroundGpu {
    /// Makes the bind group of each ground draw in `draws` whose texture is added, unless made.
    pub(crate) fn bind(&mut self, gpu: &crate::gpu::Gpu, draws: &[crate::batch::Draw]) {
        for draw in draws {
            let crate::batch::Source::Ground { texture, detail } = draw.source else {
                continue;
            };
            if self.binds.contains_key(&(texture, detail)) {
                continue;
            }
            let (Some((_, own)), Some(sampler)) = (self.textures.get(&texture), &self.sampler)
            else {
                continue;
            };
            let neutral = &self
                .neutral
                .get_or_insert_with(|| {
                    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("ground detail, none"),
                        size: wgpu::Extent3d {
                            width: 1,
                            height: 1,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Rgba16Float,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                        view_formats: &[],
                    });
                    // 0.5 in half floats is 0x3800.
                    let half: Vec<u8> = [0x3800u16; 4]
                        .iter()
                        .flat_map(|h| h.to_le_bytes())
                        .collect();
                    gpu.queue.write_texture(
                        texture.as_image_copy(),
                        &half,
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(8),
                            rows_per_image: None,
                        },
                        texture.size(),
                    );
                    let view = texture.create_view(&Default::default());
                    (texture, view)
                })
                .1;
            let fine = detail
                .and_then(|d| self.textures.get(&d))
                .map_or(neutral, |(_, view)| view);
            let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
            let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("ground textures"),
                layout: &layout(gpu),
                entries: &[
                    entry(0, wgpu::BindingResource::TextureView(own)),
                    entry(1, wgpu::BindingResource::Sampler(sampler)),
                    entry(2, wgpu::BindingResource::TextureView(fine)),
                ],
            });
            self.binds.insert((texture, detail), bind);
        }
    }
}
