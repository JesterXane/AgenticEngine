//! The GPU renderer for sprites and shapes (`DECISIONS.md`, "Sprites and atlases" and
//! "Shapes").
//!
//! - **Atlases:** pages uploaded as `Rgba8UnormSrgb`, with mip levels rendered on the GPU by a
//!   2×2 box filter in linear light.
//! - **Shapes:** registered by id, tessellated per zoom bucket on first use, and freed after
//!   120 frames unused. Gradients sample 256-texel rows of a ramp texture.
//! - **Text:** baked MSDF fonts ([`crate::text`]) with their pages as `Rgba8Unorm` textures
//!   (distances, never premultiplied), and laid-out texts by id. With the `runtime-text`
//!   feature, runtime fonts too ([`crate::runtime_text`]): their glyphs become distance fields
//!   per size bucket, packed into runtime glyph pages, and each text keeps a layout per bucket
//!   it is drawn at.
//! - **Timing:** CPU timings from the engine's `Clock` when the game gives one, GPU timings
//!   from wgpu-profiler where the adapter has timestamps ([`crate::timing`]), and an optional
//!   on-screen overlay drawn last.
//! - **Frames:** [`Renderer::render`] clears the frame, draws the batches in the decided order
//!   with premultiplied "over" blending, and, with 4 MSAA samples, resolves into the target.
//! - **Layer groups and HDR** (`DECISIONS.md`, "Layer groups and HDR"): with layer groups set or
//!   HDR on, each group ([`crate::groups`]) draws into its own offscreen target at its own scale
//!   (MSAA only at full scale), cleared transparent. In HDR the groups are
//!   [`HDR_GROUP_FORMAT`] and composite back to front, upscaled linearly, into one
//!   [`HDR_SCENE_FORMAT`] scene target cleared to the clear color, which is then copied to the
//!   output through the final pass. In 8-bit the groups composite straight over the
//!   cleared output. The screen pass draws last, onto the output. In 8-bit without groups the
//!   frame draws straight into the target, as before groups.
//! - **Blur and fog** (`DECISIONS.md`, "Per-group blur and per-layer fog"): a blurred group's
//!   target grows by its guard band, its pass sees a viewport grown to match, and after its
//!   MSAA resolve it is blurred across into a scratch target and back down
//!   ([`crate::groups::blur_taps`]); its composite reads the inner part. Fog is per instance,
//!   applied in the sprite, mesh and text shaders ([`crate::fog`]).
//! - **Lighting** (`DECISIONS.md`, "Lighting I"): a layer group with lights gets a light buffer
//!   of its target's size, cleared black, into which its point lights, shape lights and light
//!   rays add ([`LIGHT_FORMAT_8BIT`] stores light / 2 in 8-bit). The group's sprite, mesh and
//!   text shaders then read it at their pixel: `rgb *= mix(1, ambient + light, lit)`, before
//!   fog. A lit frame always draws through layer groups (an implicit one at least), so 8-bit
//!   never draws it straight. A group with GI has no light pass: its light target holds GI's light
//!   on surfaces, with what the pixel can't see of the sky in alpha (`DECISIONS.md`, "3b-GI M3, the
//!   read pass").
//! - **Six-way light maps** (`DECISIONS.md`, "Six-way painted light maps"): atlas pages with
//!   lit art carry two map pages, bound beside the color page. A group with point lights that
//!   draws such a page renders four light targets at once: undirected light, the point lights'
//!   color and intensity, and their intensity along the six half-axes. The sprite shader
//!   shades mapped texels by their pseudo-normal ([`crate::light::six_way_light`]); other
//!   art, and groups without both, light as before.
//! - **Bloom** (`DECISIONS.md`, "Bloom"; HDR only, when the frame's bloom is on): the scene
//!   composite also writes a bloom source, each group's color times its bloom amount; the
//!   source is soft-thresholded and downsampled (with a Karis average) into the first of a
//!   chain of half-size mips, downsampled down the chain and tent-upsampled back up, each
//!   added into the next larger mip ([`crate::bloom`]); the output pass adds `strength` times
//!   the first mip over the mip count to the scene.
//! - **Distortion and sway** (`DECISIONS.md`, "Distortion and sway"): in HDR, a group with
//!   distortion nodes draws their offsets into a half-size `Rg16Float` buffer; the scene
//!   composite stops after that group, and the scene so far is resampled through the offsets
//!   into the other scene target before the rest composite there. Swaying sprites draw as
//!   strips (`Source::SwayPage`), bent in the sprite shader.
//! - **Water** (`docs/spec/water.md`): a group with water draws its ripples into a half-size
//!   `Rg16Float` ripple buffer (in HDR with float targets); the scene composite stops after the
//!   group, the scene so far is refracted through the ripples into the other scene target, and
//!   the water's mirror is drawn over it from the scene before. Frames with water always have a
//!   scene target, in 8-bit too.
//! - **Motion blur** (`DECISIONS.md`, "Motion blur"; backends other than GL): a layer group
//!   with moving sprites or meshes writes each pixel's step motion into an `Rg16Float` velocity
//!   target beside its color (the item pipelines' velocity variants). Its 8×8 tiles' largest
//!   motion, then each tile's neighbourhood's, picks the direction each pixel is blurred along
//!   into the group's scratch target, before any depth-of-field blur ([`crate::motion`]).
//! - **Final pass** (`DECISIONS.md`, "Final pass"): in HDR, and in 8-bit when the frame's finish
//!   asks for exposure, a grade or a vignette (through an 8-bit scene target), the output pass
//!   draws the scene through one shader: bloom added, exposure, tone mapping, a mix of two LUTs,
//!   the vignette and the dither ([`crate::finish`]). Then the screen pass draws on top.
//! - **Uniforms:** each pass's globals (its viewport and light scale) and each offscreen pass's parameters (the
//!   part of the target it reads, and blur taps) are slots of one buffer each, bound with
//!   dynamic offsets.

use crate::atlas::{AtlasBuilder, MAX_PAGE, Sampling};
use crate::batch::{
    Batches, Draw, INSTANCE_BYTES, LIGHT_INSTANCE_BYTES, RAY_INSTANCE_BYTES, Region, Source, Stats,
    TEXT_INSTANCE_BYTES, batch_passes_at,
};
use crate::bloom::{DOWNSAMPLE_WEIGHTS, TENT_WEIGHTS, mip_sizes};
use crate::color::Color;
use crate::coverage::{
    CoverageLookup, CoverageReport, CoverageSettings, FrameCost, GpuMemory, HEAT_STOPS, Mask,
    PassCost, Triangle,
};
use crate::distortion::DISTORTION_INSTANCE_BYTES;
use crate::finish::{COMPRESSION_START, DESATURATION, Finish, f16_bits};
use crate::gpu::{Gpu, HDR_OUTPUT_FORMAT, TARGET_FORMAT, Target, Tier};
use crate::groups::{LayerGroup, blur_taps, guard_band, split, validate};
use crate::hdr::Levels;
use crate::lint::Edges;
use crate::lut::{LUT_SIZE, Lut, LutId};
use crate::motion::MOTION_TILE;
use crate::packed::{AtlasLayout, PageFile, PageFormat};
use crate::pen::{boil_frame, hand, pen_seed};
use crate::scene::{Frame, MeshId, PassFrame, TextId, TextureId, Visual};
use crate::shapes::{
    BucketCache, MESH_VERTEX_BYTES, RAMP_WIDTH, Shape, bucket_scale, bucket_tolerance, ramp,
    tessellate,
};
use crate::text::{Font, FontId, TextLayout, TextSpec, layout};
use crate::transform::Affine;
use crate::water::WATER_INSTANCE_BYTES;
#[cfg(feature = "runtime-text")]
use crate::{
    glyphs::{ShelfPacker, size_bucket},
    runtime_text::{GlyphKey, RuntimeFonts, ShapedText},
    shapes::EVICT_AFTER,
    text::PlacedGlyph,
};
use std::collections::HashMap;

pub use crate::timing::{FrameTimings, GpuTimings};
use crate::timing::{GpuTimer, Query};
use engine_platform::timing::Clock;
use std::collections::VecDeque;

/// Where the overlay sits, 4 logical pixels in from the viewport's edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// The on-screen timing overlay: a baked font, its size in logical pixels per em, and a corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Overlay {
    pub font: FontId,
    pub size: f32,
    pub corner: Corner,
}

/// The timing overlay's distance from the frame's edges, in logical pixels, unless a game sets another.
pub const DEFAULT_OVERLAY_MARGIN: f64 = 4.0;

/// MSAA samples unless the game picks 1.
pub const DEFAULT_SAMPLES: u32 = 4;

/// What layer groups render into in HDR: half floats with premultiplied alpha, so groups can
/// composite over each other.
pub const HDR_GROUP_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// What the groups composite into in HDR: opaque packed floats, for the later post passes.
pub const HDR_SCENE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg11b10Ufloat;
/// Light buffers in 8-bit, storing light / 2 (light from 0 to 2). In HDR they are
/// [`HDR_GROUP_FORMAT`], storing light as it is.
pub const LIGHT_FORMAT_8BIT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Whether `gpu` can render HDR with `samples` MSAA samples: both HDR formats must be
/// renderable, blendable and filterable, and the group format must take the samples. On WebGL2
/// that needs the color-buffer-float extensions (wgpu-hal's GL adapter checks them); on WebGPU
/// backends the scene format needs the `RG11B10UFLOAT_RENDERABLE` feature too, which
/// [`Gpu::new`] asks for where the adapter has it.
pub fn hdr_support(gpu: &Gpu, samples: u32) -> Result<(), String> {
    use wgpu::{TextureFormatFeatureFlags as Flags, TextureUsages as Usages};
    for (format, samples) in [(HDR_GROUP_FORMAT, samples), (HDR_SCENE_FORMAT, 1)] {
        let features = gpu.adapter.get_texture_format_features(format);
        let usable = features
            .allowed_usages
            .contains(Usages::RENDER_ATTACHMENT | Usages::TEXTURE_BINDING)
            && features
                .flags
                .contains(Flags::FILTERABLE | Flags::BLENDABLE)
            && features.flags.sample_count_supported(samples);
        if !usable {
            return Err(format!(
                "this adapter can't render, blend and filter {format:?} with {samples} samples"
            ));
        }
    }
    let downlevel = !gpu
        .adapter
        .get_downlevel_capabilities()
        .flags
        .contains(wgpu::DownlevelFlags::WEBGPU_TEXTURE_FORMAT_SUPPORT);
    let feature = wgpu::Features::RG11B10UFLOAT_RENDERABLE;
    if !downlevel && !gpu.device.features().contains(feature) {
        return Err(format!("the device was opened without {feature:?}"));
    }
    Ok(())
}

const SPRITE_SHADER: &str = r#"
struct Globals { viewport: vec2<f32>, ramp_rows: f32, light: f32, up: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> globals: Globals;
@group(1) @binding(0) var page: texture_2d<f32>;
@group(1) @binding(1) var page_sampler: sampler;
@group(1) @binding(2) var map_a: texture_2d<f32>;
@group(1) @binding(3) var map_b: texture_2d<f32>;
// x: whether the page's color is straight (compressed pages: `crate::packed`) rather than
// premultiplied; its color is premultiplied after sampling then. y: whether it is pixel art,
// sampled sharp-bilinear (`DECISIONS.md`, "3b-C step 3").
@group(1) @binding(4) var<uniform> page_alpha: vec4<f32>;

// Sharp-bilinear: each texel solid, blended over one device pixel at its edges, through the
// linear sampler. At a whole number of device pixels per texel on the texel grid it lands on
// texel centers, the nearest result. Taken in uniform control flow (it uses derivatives).
fn sharp_uv(uv: vec2<f32>) -> vec2<f32> {
    let size = vec2<f32>(textureDimensions(page, 0));
    let t = uv * size;
    let pixels_per_texel = 1.0 / max(fwidth(t), vec2(1e-6));
    let f = fract(t - 0.5);
    let inside = clamp((f - 0.5) * pixels_per_texel + 0.5, vec2(0.0), vec2(1.0));
    return (floor(t - 0.5) + 0.5 + inside) / size;
}

fn page_color(uv: vec2<f32>) -> vec4<f32> {
    let plain = textureSample(page, page_sampler, uv);
    let crisp = textureSampleGrad(page, page_sampler, sharp_uv(uv), dpdx(uv), dpdy(uv));
    let c = select(plain, crisp, page_alpha.y > 0.5);
    return select(c, vec4(c.rgb * c.a, c.a), page_alpha.x > 0.5);
}

struct Instance {
    @location(0) linear: vec4<f32>,
    @location(1) offset: vec2<f32>,
    @location(2) uv: vec4<f32>,
    @location(3) tint: vec4<f32>,
    @location(4) fog: vec4<f32>,
    @location(5) fog_ramp: vec4<f32>,
    @location(6) light: vec4<f32>,
    @location(7) sway: vec4<f32>,
    @location(8) motion_linear: vec4<f32>,
    @location(9) motion_offset: vec2<f32>,
    @location(10) gloss: vec2<f32>,
    @location(12) response: vec4<f32>,
    @location(11) flash: vec4<f32>,
};
struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec4<f32>,
    @location(2) y: f32,
    @location(3) fog: vec4<f32>,
    @location(4) fog_ramp: vec4<f32>,
    @location(5) light: vec4<f32>,
    @location(6) velocity: vec2<f32>,
    @location(7) @interpolate(flat) gloss: vec2<f32>,
    @location(8) @interpolate(flat) flash: vec4<f32>,
    @location(9) @interpolate(flat) response: vec4<f32>,
};

@vertex fn vs(@builtin(vertex_index) v: u32, i: Instance) -> Out {
    // A triangle strip over the unit quad's corners: (0, 0), (1, 0), (0, 1), (1, 1); or, for a
    // swaying sprite, over the rows of its strip (extra vertices collapse onto the last row),
    // each shifted by the free end's shift times its distance from the anchor to the power of
    // the stiffness.
    var corner = vec2<f32>(f32(v & 1u), f32(v >> 1u));
    var bent = corner;
    if i.sway.z > 0.0 {
        corner = vec2(f32(v & 1u), min(f32(v >> 1u), i.sway.z) / i.sway.z);
        let t = select(corner.y, 1.0 - corner.y, i.sway.w > 0.5);
        bent = vec2(corner.x + i.sway.x * pow(t, i.sway.y), corner.y);
    }
    let p = i.linear.xy * bent.x + i.linear.zw * bent.y + i.offset;
    var out: Out;
    out.position = vec4(
        p.x / globals.viewport.x * 2.0 - 1.0,
        1.0 - p.y / globals.viewport.y * 2.0,
        0.0,
        1.0,
    );
    out.uv = mix(i.uv.xy, i.uv.zw, corner);
    out.tint = i.tint;
    // Along the world's up on screen, so fog bands stay level in the world as the view turns.
    out.y = dot(p, globals.up);
    out.fog = i.fog;
    out.fog_ramp = i.fog_ramp;
    out.light = i.light;
    out.velocity = i.motion_linear.xy * corner.x + i.motion_linear.zw * corner.y
        + i.motion_offset;
    out.gloss = i.gloss;
    out.response = i.response;
    out.flash = i.flash;
    return out;
}

fn shade(in: Out) -> vec4<f32> {
    // Taken here, in uniform control flow, so the maps can be sampled where lit.
    let dx = dpdx(in.uv);
    let dy = dpdy(in.uv);
    let color = page_color(in.uv) * in.tint;
    let lit = lit_mapped(color, in.light, in.position, in.uv, dx, dy, in.gloss, in.response);
    return flashed(fogged(lit, in.fog, in.fog_ramp, in.y, in.light, in.position), in.flash);
}

@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    return shade(in);
}

@fragment fn fs_velocity(in: Out) -> WithVelocity {
    return with_velocity(shade(in), in.velocity);
}

// The highlight of light from `l` on a texel facing `n`, seen straight on
// (crate::light::highlight).
fn highlight(n: vec3<f32>, l: vec3<f32>, sharpness: f32) -> f32 {
    let h = vec3(l.xy, l.z + 1.0);
    let size = length(h);
    if size < 1e-6 {
        return 0.0;
    }
    let d = dot(n, h) / size;
    if d <= 0.0 {
        return 0.0;
    }
    return pow(d, sharpness);
}

// The point lights' highlight on a mapped texel (crate::light::point_specular): their colour ×
// the gloss's strength × the highlight along their mean direction, where there are maps and
// it isn't emissive.
fn point_glint(l: Lights, n: vec3<f32>, gloss: vec2<f32>, a: vec4<f32>, b: vec4<f32>) -> vec3<f32> {
    if gloss.x <= 0.0 || a.a <= 0.0 || l.c.a <= 0.0 {
        return vec3(0.0);
    }
    let toward = l.plus.rgb - l.minus.rgb;
    let size = length(toward);
    let d = select(vec3(0.0, 0.0, 1.0), toward / size, size >= 1e-6);
    return l.c.rgb * gloss.x * highlight(n, d, gloss.y) * a.a * (1.0 - b.a * a.a);
}

// Lighting with six-way maps (crate::light::six_way_light): mapped texels (A's alpha 1) are
// shaded by their pseudo-normal against the point lights' half-axis weights, and take
// undirected light through their front map; other texels light as `lit` does. B's alpha masks
// the lit amount (emissive).
// The view turns the art with the world (3b-C step 5): a vector in the world's axes (y down) in the
// screen's (y down), through `globals.up`, the world's +y on screen. Level, as it is.
fn world_to_screen(v: vec2<f32>) -> vec2<f32> {
    let up = globals.up;
    return v.x * vec2(up.y, -up.x) + v.y * up;
}

// An art normal (x right, y up in the art) in the light buffers' axes (x right, y up on screen).
fn normal_on_screen(n: vec3<f32>) -> vec3<f32> {
    let up = globals.up;
    return vec3(n.x * up.y - n.y * up.x, n.x * up.x + n.y * up.y, n.z);
}

fn lit_mapped(
    c: vec4<f32>,
    light: vec4<f32>,
    position: vec4<f32>,
    uv: vec2<f32>,
    dx: vec2<f32>,
    dy: vec2<f32>,
    gloss: vec2<f32>,
    response: vec4<f32>,
) -> vec4<f32> {
    if light.w == 0.0 {
        return c;
    }
    // A negative lit amount marks normal art, whose A blue holds a height, not back light: −lit, or
    // −(lit + 2) with a height map.
    let normal_art = light.w < 0.0;
    let lit_amount = select(abs(light.w), -light.w - 2.0, light.w < -1.5);
    let a = textureSampleGrad(map_a, page_sampler, uv, dx, dy);
    let b = textureSampleGrad(map_b, page_sampler, uv, dx, dy);
    let l = lights_at(position);
    let undirected = ambient_seen(light.rgb, l) + l.u.rgb;
    let flat = undirected + l.c.rgb;
    var n = vec3(a.r - b.r, a.g - b.g, select(b.b - a.b, b.b, normal_art));
    let size = length(n);
    if size < 1e-4 {
        n = vec3(0.0, 0.0, 1.0);
    } else {
        n = n / size;
    }
    // The point lights' buffers are in the screen's axes; GI's direction is in the world's, as the
    // art is.
    let ns = normal_on_screen(n);
    // GI_DIRECTION_HOOK
    let shade = dot(max(ns, vec3(0.0)), l.plus.rgb) + dot(max(-ns, vec3(0.0)), l.minus.rgb);
    var directional = vec3(0.0);
    if l.c.a > 0.0 {
        directional = l.c.rgb * shade / l.c.a;
    }
    let mapped = undirected * b.b + directional;
    let sum = flat + (mapped - flat) * a.a;
    let amount = lit_amount * (1.0 - b.a * a.a);
    // Glints (`docs/spec/glints.md`): the highlight over the lit colour, by coverage.
    let glint = point_glint(l, ns, gloss, a, b) * lit_amount * c.a;
    let art = responded(c.rgb, l.u.rgb + l.c.rgb, response);
    return vec4(art * mix(vec3(1.0), sum, amount) + glint, c.a);
}

// A light-reactive material (crate::light::respond, track O step 5): the art's colour mixed toward
// the response's colour, scaled to the art's luminance, by strength × the luminance of the light
// on the pixel (ambient left out), clamped to 1. Without a response the colour is untouched.
fn responded(c: vec3<f32>, light: vec3<f32>, response: vec4<f32>) -> vec3<f32> {
    if response.w <= 0.0 {
        return c;
    }
    let weights = vec3(0.2126, 0.7152, 0.0722);
    let t = clamp(response.w * dot(light, weights), 0.0, 1.0);
    let lr = dot(response.rgb, weights);
    if t <= 0.0 || lr <= 0.0 {
        return c;
    }
    return mix(c, response.rgb * (dot(c, weights) / lr), t);
}

// A shape light: its color added into the light buffer.
@fragment fn fs_light(in: Out) -> @location(0) vec4<f32> {
    let color = page_color(in.uv) * in.tint;
    return vec4(color.rgb * globals.light, 0.0);
}

// The same into the six-way light targets: undirected.
@fragment fn fs_light_six(in: Out) -> SixOut {
    return undirected(page_color(in.uv).rgb * in.tint.rgb);
}
"#;

/// Solid colors pass through; gradients look up their ramp row at a position along the
/// gradient (linear: interpolated from the vertices; radial: the distance from the center),
/// after the spread mode folds it into 0 to 1.
const MESH_SHADER: &str = r#"
struct Globals { viewport: vec2<f32>, ramp_rows: f32, light: f32, up: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> globals: Globals;
@group(1) @binding(0) var ramp: texture_2d<f32>;
@group(1) @binding(1) var ramp_sampler: sampler;

struct Vertex {
    @location(0) position: vec2<f32>,
    @location(1) paint: vec4<f32>,
    @location(2) mode: vec2<f32>,
};
struct Instance {
    @location(3) linear: vec4<f32>,
    @location(4) offset: vec2<f32>,
    @location(5) tint: vec4<f32>,
    @location(6) fog: vec4<f32>,
    @location(7) fog_ramp: vec4<f32>,
    @location(8) light: vec4<f32>,
    @location(9) motion_linear: vec4<f32>,
    @location(10) motion_offset: vec2<f32>,
    @location(11) flash: vec4<f32>,
};
struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) paint: vec4<f32>,
    @location(1) mode: vec2<f32>,
    @location(2) tint: vec4<f32>,
    @location(3) y: f32,
    @location(4) fog: vec4<f32>,
    @location(5) fog_ramp: vec4<f32>,
    @location(6) light: vec4<f32>,
    @location(7) velocity: vec2<f32>,
    @location(8) @interpolate(flat) flash: vec4<f32>,
};

@vertex fn vs(v: Vertex, i: Instance) -> Out {
    let p = i.linear.xy * v.position.x + i.linear.zw * v.position.y + i.offset;
    var out: Out;
    out.position = vec4(
        p.x / globals.viewport.x * 2.0 - 1.0,
        1.0 - p.y / globals.viewport.y * 2.0,
        0.0,
        1.0,
    );
    out.paint = v.paint;
    out.mode = v.mode;
    out.tint = i.tint;
    // Along the world's up on screen, so fog bands stay level in the world as the view turns.
    out.y = dot(p, globals.up);
    out.fog = i.fog;
    out.fog_ramp = i.fog_ramp;
    out.light = i.light;
    out.velocity = i.motion_linear.xy * v.position.x + i.motion_linear.zw * v.position.y
        + i.motion_offset;
    out.flash = i.flash;
    return out;
}

fn spread(t: f32, mode: f32) -> f32 {
    if mode < 0.5 {
        return clamp(t, 0.0, 1.0);
    }
    if mode < 1.5 {
        return fract(t);
    }
    return 1.0 - abs(fract(t * 0.5) * 2.0 - 1.0);
}

fn paint(in: Out) -> vec4<f32> {
    // Every vertex of a part has the same mode; rounding undoes interpolation error.
    let kind = round(in.mode.x);
    var color = in.paint;
    if kind > 0.5 {
        var t = in.paint.x;
        if kind > 1.5 {
            t = length(in.paint.xy);
        }
        let s = spread(t, round(in.mode.y));
        let uv = vec2((s * 255.0 + 0.5) / 256.0, (in.paint.z + 0.5) / globals.ramp_rows);
        color = textureSampleLevel(ramp, ramp_sampler, uv, 0.0);
    }
    return color * in.tint;
}

fn shade(in: Out) -> vec4<f32> {
    let c = fogged(
        lit(paint(in), in.light, in.position),
        in.fog,
        in.fog_ramp,
        in.y,
        in.light,
        in.position,
    );
    return flashed(c, in.flash);
}

@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    return shade(in);
}

@fragment fn fs_velocity(in: Out) -> WithVelocity {
    return with_velocity(shade(in), in.velocity);
}

// A shape light: its color added into the light buffer.
@fragment fn fs_light(in: Out) -> @location(0) vec4<f32> {
    return vec4(paint(in).rgb * globals.light, 0.0);
}

@fragment fn fs_light_six(in: Out) -> SixOut {
    return undirected(paint(in).rgb);
}
"#;

/// MSDF glyphs: the median of the three channels is the signed distance (positive inside),
/// turned into coverage over one screen pixel, or over the blur for a shadow. The outline is
/// the same edge moved out by its width, under the fill.
const TEXT_SHADER: &str = r#"
struct Globals { viewport: vec2<f32>, ramp_rows: f32, light: f32, up: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> globals: Globals;
@group(1) @binding(0) var page: texture_2d<f32>;
@group(1) @binding(1) var page_sampler: sampler;

struct Instance {
    @location(0) linear: vec4<f32>,
    @location(1) offset: vec2<f32>,
    @location(2) uv: vec4<f32>,
    @location(3) color: vec4<f32>,
    @location(4) outline: vec4<f32>,
    @location(5) params: vec4<f32>,
    @location(6) fog: vec4<f32>,
    @location(7) fog_ramp: vec4<f32>,
    @location(8) light: vec4<f32>,
    @location(9) flash: vec4<f32>,
};
struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) outline: vec4<f32>,
    @location(3) params: vec4<f32>,
    @location(4) y: f32,
    @location(5) fog: vec4<f32>,
    @location(6) fog_ramp: vec4<f32>,
    @location(7) light: vec4<f32>,
    @location(8) @interpolate(flat) flash: vec4<f32>,
};

@vertex fn vs(@builtin(vertex_index) v: u32, i: Instance) -> Out {
    let corner = vec2<f32>(f32(v & 1u), f32(v >> 1u));
    let p = i.linear.xy * corner.x + i.linear.zw * corner.y + i.offset;
    var out: Out;
    out.position = vec4(
        p.x / globals.viewport.x * 2.0 - 1.0,
        1.0 - p.y / globals.viewport.y * 2.0,
        0.0,
        1.0,
    );
    out.uv = mix(i.uv.xy, i.uv.zw, corner);
    out.color = i.color;
    out.outline = i.outline;
    out.params = i.params;
    // Along the world's up on screen, so fog bands stay level in the world as the view turns.
    out.y = dot(p, globals.up);
    out.fog = i.fog;
    out.fog_ramp = i.fog_ramp;
    out.light = i.light;
    out.flash = i.flash;
    return out;
}

fn median(a: f32, b: f32, c: f32) -> f32 {
    return max(min(a, b), min(max(a, b), c));
}

// What the glyph draws, before lighting and fog.
fn drawn(in: Out) -> vec4<f32> {
    let m = textureSample(page, page_sampler, in.uv).rgb;
    // params: range in texels, screen pixels per texel, outline width and blur in texels.
    let d = (median(m.r, m.g, m.b) - 0.5) * in.params.x;
    let slope = 1.0 / max(in.params.w, 1.0 / in.params.y);
    let fill = clamp(d * slope + 0.5, 0.0, 1.0);
    let edge = clamp((d + in.params.z) * slope + 0.5, 0.0, 1.0);
    return in.color * fill + in.outline * edge * (1.0 - in.color.a * fill);
}

fn shade(in: Out) -> vec4<f32> {
    let c = fogged(
        lit(drawn(in), in.light, in.position),
        in.fog,
        in.fog_ramp,
        in.y,
        in.light,
        in.position,
    );
    return flashed(c, in.flash);
}

@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    return shade(in);
}

@fragment fn fs_velocity(in: Out) -> WithVelocity {
    return with_velocity(shade(in), vec2(0.0));
}
"#;

/// GI's debug views ([`Renderer::set_gi_debug`]): one of a group's GI targets over its domain,
/// mapped through the group's view by the params' rect, scaled by `amount` (an 8-bit emission
/// target stores emission / 8), opaque.
const GI_VIEW_FS: &str = r#"
@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    let c = textureSampleLevel(source, source_sampler, in.uv, 0.0);
    return vec4(c.rgb * params.amount, 1.0);
}
"#;

/// GI's distance field (`DECISIONS.md`, "3b-GI M2, part (c)"): a full-screen triangle with the
/// offscreen params, the seeds' scalar type `{S}` (u32 in `Rg16Uint`, f32 in `Rg32Float`), and
/// `NONE`, no seed. Inside means occluding (opacity, 1 − mean transmittance, ≥ 0.5) or emitting
/// (`DECISIONS.md`, "3b-GI M3, the march"), so the march stops at emitters too.
fn gi_field_shader(s: &str, stage: &str) -> String {
    let none = if s == "u32" { "65535u" } else { "65535.0" };
    format!(
        r#"
struct Params {{
    rect: vec4<f32>,
    step: vec2<f32>,
    count: f32,
    amount: f32,
    taps: array<vec4<f32>, 9>,
}};
@group(1) @binding(0) var<uniform> params: Params;
struct Out {{
    @builtin(position) position: vec4<f32>,
}};
@vertex fn vs(@builtin(vertex_index) v: u32) -> Out {{
    let p = vec2<f32>(f32((v << 1u) & 2u), f32(v & 2u));
    var out: Out;
    out.position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
    return out;
}}
const NONE: {s} = {none};
fn solid(t: vec4<f32>, e: vec4<f32>) -> bool {{
    // Anything that dims light (M9: media and glass too) or emits, so the march walks it.
    return any(t.rgb < vec3(1.0 - 1.0 / 512.0)) || any(e.rgb > vec3(0.0));
}}
{stage}
"#
    )
}

/// Height-aware domains (M10; `DECISIONS.md`, "3b-GI M10, height-aware occlusion"): each texel's
/// (occluder top, receiver height, emitter height) in GI texels, in group 2 beside the field, and
/// whether an opaque texel stops light where `h` = (mode: 0 flat, 1 the height-field march) says:
/// flat, always; the march, only at full height, since a probe on a lower occluder sits on its
/// top.
const GI_HEIGHTS_WGSL: &str = r#"
@group(2) @binding(5) var gi_heights: texture_2d<f32>;

// Half of `crate::gi::internal::GI_FULL_HEIGHT`: an occluder's top at least this tall is full height.
const GI_FULL: f32 = 30000.0;

fn height_stops(p: vec2<i32>, h: vec4<f32>) -> bool {
    if h.x < 0.5 {
        return true;
    }
    return textureLoad(gi_heights, p, 0).r >= GI_FULL;
}
"#;

/// P2: inside texels with a free 8-neighbour (outside the domain counts as free) seed
/// themselves; others hold no seed.
const GI_SEED_FS: &str = r#"
@group(0) @binding(0) var transmittance: texture_2d<f32>;
@group(2) @binding(0) var emission: texture_2d<f32>;
fn inside(p: vec2<i32>, size: vec2<i32>) -> bool {
    if p.x < 0 || p.y < 0 || p.x >= size.x || p.y >= size.y {
        return false;
    }
    return solid(textureLoad(transmittance, p, 0), textureLoad(emission, p, 0));
}
@fragment fn fs(in: Out) -> @location(0) vec4<SEED> {
    let p = vec2<i32>(in.position.xy);
    let size = vec2<i32>(textureDimensions(transmittance));
    if inside(p, size) {
        for (var dy = -1; dy <= 1; dy++) {
            for (var dx = -1; dx <= 1; dx++) {
                if !inside(p + vec2(dx, dy), size) {
                    return vec4<SEED>(SEED(p.x), SEED(p.y), SEED(0), SEED(0));
                }
            }
        }
    }
    return vec4<SEED>(NONE, NONE, SEED(0), SEED(0));
}
"#;

/// P3: one JFA step, `params.amount` texels: the nearest of the seeds at the 9 offsets.
const GI_JUMP_FS: &str = r#"
@group(0) @binding(0) var seeds: texture_2d<SEED>;
@fragment fn fs(in: Out) -> @location(0) vec4<SEED> {
    let p = vec2<i32>(in.position.xy);
    let size = vec2<i32>(textureDimensions(seeds));
    let k = i32(params.amount);
    var best = vec2<SEED>(NONE, NONE);
    var nearest = 1e30;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let q = p + vec2(dx, dy) * k;
            if q.x >= 0 && q.y >= 0 && q.x < size.x && q.y < size.y {
                let seed = textureLoad(seeds, q, 0).xy;
                if seed.x != NONE {
                    let d = distance(vec2<f32>(p), vec2<f32>(seed));
                    if d < nearest {
                        nearest = d;
                        best = seed;
                    }
                }
            }
        }
    }
    return vec4<SEED>(best, SEED(0), SEED(0));
}
"#;

/// P4: the signed distance in GI texels, the edge halfway between a seed and its free
/// neighbour: outside |p − seed| − 0.5, inside −(|p − seed| + 0.5).
const GI_DISTANCE_FS: &str = r#"
@group(0) @binding(0) var seeds: texture_2d<SEED>;
@group(2) @binding(0) var transmittance: texture_2d<f32>;
@group(3) @binding(0) var emission: texture_2d<f32>;
@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    let p = vec2<i32>(in.position.xy);
    let seed = textureLoad(seeds, p, 0).xy;
    var d = JFA_FAR;
    if seed.x != NONE {
        d = min(distance(vec2<f32>(p), vec2<f32>(seed)), JFA_FAR);
    }
    if solid(textureLoad(transmittance, p, 0), textureLoad(emission, p, 0)) {
        return vec4(-(d + 0.5), 0.0, 0.0, 1.0);
    }
    return vec4(d - 0.5, 0.0, 0.0, 1.0);
}
"#;

/// M12's debug views (`DECISIONS.md`, "3b-GI M12"), after the offscreen shader and the heights'
/// declaration: `in.uv` is the domain's UV, params.step its size in texels; group 2 the cascade
/// inputs, group 3 the albedo. Outside the domain, black.
const GI_DEBUG_FS: &str = r#"
@group(2) @binding(0) var field: texture_2d<f32>;
@group(2) @binding(1) var emission: texture_2d<f32>;
@group(2) @binding(2) var transmittance: texture_2d<f32>;
@group(3) @binding(0) var albedo: texture_2d<f32>;
@group(3) @binding(1) var albedo_sampler: sampler;

fn outside(uv: vec2<f32>) -> bool {
    return any(uv < vec2(0.0)) || any(uv > vec2(1.0));
}

fn view_texel(uv: vec2<f32>) -> vec2<i32> {
    let size = vec2<i32>(params.step);
    return clamp(vec2<i32>(floor(uv * params.step)), vec2(0), size - 1);
}

// Bounce: the surface light (source) times the straight albedo times the bounce (amount).
@fragment fn fs_bounce(in: Out) -> @location(0) vec4<f32> {
    if outside(in.uv) {
        return vec4(0.0, 0.0, 0.0, 1.0);
    }
    let p = view_texel(in.uv);
    let light = textureLoad(source, p, 0).rgb;
    let a = textureLoad(albedo, p, 0);
    let straight = select(vec3(0.0), a.rgb / max(a.a, 1e-6), a.a > 0.0);
    return vec4(light * straight * params.amount, 1.0);
}

// The probe of a level (taps[0] = spacing, block, the grid's offset; taps[1].xy its probes) at a
// texel.
fn view_probe(p: vec2<i32>) -> vec2<i32> {
    let g = params.taps[0];
    let probes = vec2<i32>(params.taps[1].xy);
    let at = vec2<i32>(floor((vec2<f32>(p) + 0.5 + g.zw) / g.x));
    return clamp(at, vec2(0), probes - 1);
}

// Cascade(i): the level (source, copied as it was drawn), each texel its probe's mean light.
@fragment fn fs_cascade(in: Out) -> @location(0) vec4<f32> {
    if outside(in.uv) {
        return vec4(0.0, 0.0, 0.0, 1.0);
    }
    let probe = view_probe(view_texel(in.uv));
    let b = i32(params.taps[0].y);
    var sum = vec3(0.0);
    for (var j = 0; j < b * b; j++) {
        sum += textureLoad(source, probe * b + vec2(j % b, j / b), 0).rgb;
    }
    return vec4(sum / f32(b * b) * params.amount, 1.0);
}

// Directional: cascade 1 (source), each texel its probe's directions weighted by their light.
@fragment fn fs_direction(in: Out) -> @location(0) vec4<f32> {
    if outside(in.uv) {
        return vec4(0.0, 0.0, 0.0, 1.0);
    }
    let probe = view_probe(view_texel(in.uv));
    let b = i32(params.taps[0].y);
    var toward = vec2(0.0);
    var total = 0.0;
    for (var j = 0; j < b * b; j++) {
        let angle = (f32(j) + 0.5) * 6.283185307179586 / f32(b * b);
        let c = textureLoad(source, probe * b + vec2(j % b, j / b), 0).rgb;
        let l = dot(c, vec3(0.2126, 0.7152, 0.0722));
        toward += l * vec2(cos(angle), sin(angle));
        total += l;
    }
    let d = select(vec2(0.0), toward / total, total > 0.0);
    return vec4(0.5 + 0.5 * d.x, 0.5 + 0.5 * d.y, 0.5, 1.0);
}

fn view_opaque(p: vec2<i32>) -> bool {
    let size = vec2<i32>(params.step);
    if any(p < vec2(0)) || any(p >= size) {
        return false;
    }
    let t = textureLoad(transmittance, p, 0);
    return 1.0 - (t.r + t.g + t.b) / 3.0 >= 0.5;
}

// ThinOccluders: an occluding texel with free texels on both sides along a row, a column or a
// diagonal is under 2 texels thick there.
@fragment fn fs_thin(in: Out) -> @location(0) vec4<f32> {
    if outside(in.uv) {
        return vec4(0.0, 0.0, 0.0, 1.0);
    }
    let p = view_texel(in.uv);
    if !view_opaque(p) {
        return vec4(0.0, 0.0, 0.0, 1.0);
    }
    let axes = array(vec2(1, 0), vec2(0, 1), vec2(1, 1), vec2(1, -1));
    for (var k = 0; k < 4; k++) {
        if !view_opaque(p + axes[k]) && !view_opaque(p - axes[k]) {
            return vec4(1.0, 0.0, 1.0, 1.0);
        }
    }
    return vec4(0.25, 0.25, 0.25, 1.0);
}

// Heights: taps[0] = (1 in a height-aware domain, its tallest height in GI texels).
@fragment fn fs_heights(in: Out) -> @location(0) vec4<f32> {
    if outside(in.uv) {
        return vec4(0.0, 0.0, 0.0, 1.0);
    }
    if params.taps[0].x < 0.5 {
        return vec4(0.1, 0.1, 0.1, 1.0);
    }
    let h = textureLoad(gi_heights, view_texel(in.uv), 0);
    if h.r >= GI_FULL {
        return vec4(1.0, 1.0, 1.0, 1.0);
    }
    let tallest = max(params.taps[0].y, 1e-3);
    return vec4(clamp(h.rgb / tallest, vec3(0.0), vec3(1.0)), 1.0);
}
"#;

/// A plain copy of `source`, texel for texel: Cascade(i)'s level, kept as it was drawn.
const GI_COPY_FS: &str = r#"
@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    return textureLoad(source, vec2<i32>(in.position.xy), 0);
}
"#;

/// The DistanceField view (`DECISIONS.md`, "3b-GI M2, part (c)"): outside occluders, grey rising
/// with distance, saturating at 48 GI texels, with a darker line every 8; inside, red deepening
/// with depth (over 16 texels).
const GI_FIELD_VIEW_FS: &str = r#"
@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    let d = textureSampleLevel(source, source_sampler, in.uv, 0.0).r;
    if d < 0.0 {
        let depth = min(-d / 16.0, 1.0);
        return vec4(0.3 + 0.6 * depth, 0.05, 0.05, 1.0);
    }
    var grey = min(d / 48.0, 1.0);
    if fract(d / 8.0) < 0.1 {
        grey = grey * 0.5;
    }
    return vec4(vec3(grey), 1.0);
}
"#;

/// P5: one cascade (`DECISIONS.md`, "3b-GI M3" rows), probe-first: each texel is one direction
/// of one probe. Params: rect = (probe spacing, block side, interval start, interval length);
/// step = the domain's size; count = probes across; amount = 1 where a cascade lies above;
/// taps[0] = (probes down, emission scale, the upper cascade's probes across and down);
/// taps[1] = (world units per GI texel, so a glow's light counts per world unit crossed; 0; how far
/// this level's world-fixed probe grid lies before the domain's corner); taps[2] = (the same for
/// the upper level; 0; the longest step that can't pass a mark unseen). K2's lights, taken along
/// their own rays by `cluster_light`, draw in their own pass, `fs_lights`. A ray
/// marches through the field: far from anything it steps by the distance (less a texel's
/// half-diagonal); within 1.5 texels it steps texel by texel along the grid, so it crosses every
/// texel the CPU reference's traversal would; an opaque texel returns its emission and shows what it
/// reflects (`reflected`), and blocks; a partly see-through one passes its transmittance per world
/// unit crossed and shows what it reflects in what it doesn't pass (M9); a glow adds emission × the
/// length inside it. taps[5] and taps[6] are the domain's fog as a medium, if any (`fog_integral`).
/// With the sky only above (taps[1].y), a ray leaving by any other side passes nothing.
/// A merge leaves out upper probes inside occluders. Levels from FIX_UNDER up merge plainly
/// (`DECISIONS.md`, "3b-GI, the cost spike"), marching the step from where the ray ended to where
/// each upper probe's ray starts ("3b-GI M5": without this, 63% of the light passed a wall). Below it, with a cascade above, the bilinear fix
/// (`DECISIONS.md`, "3b-GI M3, the bilinear fix"; R A.2): for each of the four upper probes the
/// merge blends, the ray runs from this probe's interval start to where that probe's interval
/// begins, and that probe's four child directions are merged through it. Out: rgb light, a the
/// transmittance to the sky beyond.
const GI_CASCADE_FS: &str = r#"
@group(2) @binding(0) var field: texture_2d<f32>;
@group(2) @binding(1) var emission: texture_2d<f32>;
@group(2) @binding(2) var transmittance: texture_2d<f32>;
@group(2) @binding(3) var light_table: texture_2d<f32>;
@group(2) @binding(4) var mark_grid: texture_2d<f32>;
@group(3) @binding(0) var last_surface: texture_2d<f32>;
@group(3) @binding(1) var gi_albedo: texture_2d<f32>;

var<private> own_light: f32 = 1.0;

fn children(probe: vec2<i32>, j: i32, b: i32) -> vec4<f32> {
    let ub = 2 * b;
    var sum = vec4(0.0);
    for (var k = 0; k < 4; k++) {
        let jj = 4 * j + k;
        sum += textureLoad(source, probe * ub + vec2(jj % ub, jj / ub), 0);
    }
    return sum * 0.25;
}

// Fog as a medium (M9; `DECISIONS.md`, "fog as a medium"): taps[5] = (its heights as the domain's
// rows, its densities per world unit there), taps[6] = (its color as an albedo, 1 where there is
// fog). The density ramps between the heights and holds beyond them, so a step's optical depth is
// exact from the ramp's integral.
fn fog_integral(y: f32) -> f32 {
    let f = params.taps[5];
    let lo = min(f.x, f.y);
    let hi = max(f.x, f.y);
    var at_lo = select(f.w, f.z, f.x <= f.y);
    var at_hi = select(f.z, f.w, f.x <= f.y);
    if hi <= lo {
        at_lo = f.z;
        at_hi = f.z;
    }
    let u = clamp(y, lo, hi) - lo;
    let ramp = u * at_lo + (at_hi - at_lo) * u * u / (2.0 * max(hi - lo, 1e-6));
    return min(y, lo) * at_lo + ramp + max(y - hi, 0.0) * at_hi;
}

fn fog_density(y: f32) -> f32 {
    let f = params.taps[5];
    if f.y == f.x {
        return f.z;
    }
    return mix(f.z, f.w, clamp((y - f.x) / (f.y - f.x), 0.0, 1.0));
}

// The optical depth from row `y0` to row `y1` over `length` texels.
fn fog_depth(y0: f32, y1: f32, length: f32) -> f32 {
    let dy = y1 - y0;
    var mean = fog_density(0.5 * (y0 + y1));
    if abs(dy) > 1e-3 {
        mean = (fog_integral(y1) - fog_integral(y0)) / dy;
    }
    return max(mean, 0.0) * length * params.taps[1].x;
}

// What passes per channel: the fog's color tints it, the channels it has least of lost up to twice
// as fast. Grey or black fog passes grey.
fn fog_passed(depth: f32) -> vec3<f32> {
    let c = params.taps[6].rgb;
    let most = max(c.r, max(c.g, c.b));
    let hue = select(vec3(1.0), c / max(most, 1e-6), most > 0.0);
    return exp(-depth * (2.0 - hue));
}

// What fog at `texel` shows: last frame's light there times its color (as `reflected`).
fn fog_lit(texel: vec2<i32>) -> vec3<f32> {
    if params.taps[3].w < 0.5 {
        return vec3(0.0);
    }
    let size = vec2<i32>(params.step);
    let last = texel + vec2<i32>(params.taps[3].xy);
    if last.x < 0 || last.y < 0 || last.x >= size.x || last.y >= size.y {
        return vec3(0.0);
    }
    return textureLoad(last_surface, last, 0).rgb * params.taps[6].rgb * params.taps[3].z;
}

// The longest step through fog, in texels, so what it shows follows the light along the ray: at
// least FOG_STEP, and the level's probe spacing twice over, so each level samples the fog's light
// at its own resolution rather than every few texels out to its far interval (`DECISIONS.md`,
// "3b-GI M11", the fog's cost).
const FOG_STEP: f32 = 4.0;

fn fog_step() -> f32 {
    return max(FOG_STEP, 2.0 * params.rect.x);
}

fn fogged_domain() -> bool {
    return params.taps[6].w > 0.5;
}

// A step of `length` texels from `q`, local to `base`, through fog: what passes, and what it shows.
fn through_fog(
    light: ptr<function, vec3<f32>>,
    through: ptr<function, vec3<f32>>,
    base: vec2<i32>,
    q: vec2<f32>,
    dir: vec2<f32>,
    length: f32,
) {
    if !fogged_domain() || length <= 0.0 {
        return;
    }
    let y0 = f32(base.y) + q.y;
    let passed = fog_passed(fog_depth(y0, y0 + dir.y * length, length));
    let mid = base + vec2<i32>(floor(q + dir * (0.5 * length)));
    *light += *through * fog_lit(mid) * (1.0 - passed);
    *through *= passed;
}

// Height-aware domains (M10; `DECISIONS.md`, "3b-GI M10, height-aware occlusion"): taps[7].x is 0
// flat, 1 the height-field march, heights in GI texels. In the march a ray to a light rises or falls
// in a straight line from `line_from` at its probe to `line_to` over `line_length` texels.
fn height_mode() -> f32 {
    return params.taps[7].x;
}

var<private> line_from: f32 = 0.0;
var<private> line_to: f32 = 0.0;
var<private> line_length: f32 = 1.0;

fn line_height(t: f32) -> f32 {
    return mix(line_from, line_to, clamp(t / max(line_length, 1e-4), 0.0, 1.0));
}

// The probe a march runs from, local to its base, and the height it receives at (the march).
var<private> probe_at: vec2<f32> = vec2(0.0);
var<private> probe_height: f32 = 0.0;

// What the march has seen so far: the horizon, the steepest rise (height over distance) of what it
// passed, and its light's luminance weighted by the rise it came from, and the luminance, so a
// level below can tell what passes over its own horizon.
var<private> horizon: f32 = -1000.0;
var<private> seen_rise: f32 = 0.0;
var<private> seen_light: f32 = 0.0;

// Rises are kept within ±1000, so their sums fit in half floats.
fn rise(height: f32, apart: f32) -> f32 {
    return clamp((height - probe_height) / max(apart, 0.5), -1000.0, 1000.0);
}

fn luminance(c: vec3<f32>) -> f32 {
    return dot(c, vec3(0.2126, 0.7152, 0.0722));
}

fn note_seen(c: vec3<f32>, slope: f32) {
    let l = luminance(c);
    seen_rise += l * slope;
    seen_light += l;
}

// The receiver height at a probe's texel, local to `base` (0 outside the domain).
fn receiver_height(texel: vec2<i32>) -> f32 {
    let size = vec2<i32>(params.step);
    if texel.x < 0 || texel.y < 0 || texel.x >= size.x || texel.y >= size.y {
        return 0.0;
    }
    return textureLoad(gi_heights, texel, 0).g;
}

// The share of the sky above a horizon rising `h` (the march; the cosine-weighted share of a
// quarter circle of elevations, 1 - sin(atan(h))).
fn sky_share(h: f32) -> f32 {
    if h <= 0.0 {
        return 1.0;
    }
    return 1.0 - h / sqrt(1.0 + h * h);
}

// What gets through on the ray from `a`, local to `base`, from `from_t` to `to_t` along it, per
// channel: each texel that dims passes its transmittance to the power of the world length crossed,
// and fog its own (M9). In a height-aware domain a texel the ray passes over is no obstacle.
fn passed_along(base: vec2<i32>, a: vec2<f32>, dir: vec2<f32>, from_t: f32, to_t: f32) -> vec3<f32> {
    let size = vec2<i32>(params.step);
    let toward = select(vec2(0.0), vec2(1.0), dir > vec2(0.0));
    var t = from_t;
    var through = vec3(1.0);
    for (var n = 0; n < 4096; n++) {
        if t >= to_t {
            return through;
        }
        let q = a + dir * t;
        let texel = base + vec2<i32>(floor(q));
        if texel.x < 0 || texel.y < 0 || texel.x >= size.x || texel.y >= size.y {
            return through;
        }
        let d = textureLoad(field, texel, 0).r;
        if d >= 1.5 {
            let next = t + d - 0.71;
            // What fog passes over a step is exact at any length: no cap here.
            if fogged_domain() {
                let y0 = f32(base.y) + q.y;
                let length = min(next, to_t) - t;
                through *= fog_passed(fog_depth(y0, y0 + dir.y * length, length));
            }
            t = next;
            continue;
        }
        let edge = (floor(q) + toward - q) / dir;
        let exit = t + max(
            min(select(1e9, edge.x, dir.x != 0.0), select(1e9, edge.y, dir.y != 0.0)),
            1e-4,
        );
        let crossed = min(exit, to_t) - t;
        let over = height_mode() > 0.5
            && textureLoad(gi_heights, texel, 0).r <= line_height(t + 0.5 * crossed);
        if d < 0.0 && !over {
            // Each texel passes its transmittance to the power of the length crossed, in world
            // units (M9).
            let tr = textureLoad(transmittance, texel, 0).rgb;
            through *= pow(tr, vec3(crossed * params.taps[1].x));
        }
        if fogged_domain() {
            let y0 = f32(base.y) + q.y;
            through *= fog_passed(fog_depth(y0, y0 + dir.y * crossed, crossed));
        }
        if all(through < vec3(1e-4)) {
            return vec3(0.0);
        }
        t = exit + 1e-4;
    }
    return through;
}

// K2 (`DECISIONS.md`, "3b-GI M3, K2's rays and bars" and "the cost spike"): what one direction of a
// probe takes from a cluster. Each light gives color × falloff × cone at the probe × the share of
// this direction's bin its disc covers × 2π / the disc's angle, so the bins average to 3b's light
// exactly, if nothing blocks the ray on its way to the light. Levels hand a light over along ramps of
// RAMP × the upper level's spacing around each interval's boundary: an upper probe isn't where the
// point it lights is, and bilinear reproduces a ramp, so the levels' shares still sum to 1 there.
fn cluster_light(
    first: i32,
    base: vec2<i32>,
    from_base: vec2<f32>,
    dir: vec2<f32>,
    theta: f32,
    bin: f32,
) -> vec3<f32> {
    let tau = 6.283185307179586;
    let spacing = params.rect.x;
    let start = params.rect.z;
    let end = start + params.rect.w;
    let count = i32(textureLoad(light_table, vec2(1, first), 0).a);
    var sum = vec3(0.0);
    for (var k = 0; k < count; k++) {
        let row = first + k;
        let place = textureLoad(light_table, vec2(0, row), 0);
        let to_light = (place.xy - vec2<f32>(base)) - from_base;
        let d = length(to_light);
        var level = 1.0;
        if start > 0.0 {
            level = clamp((d - (start - RAMP * spacing)) / (2.0 * RAMP * spacing), 0.0, 1.0);
        }
        if params.amount > 0.5 {
            level -= clamp((d - (end - 2.0 * RAMP * spacing)) / (4.0 * RAMP * spacing), 0.0, 1.0);
        }
        if level <= 0.0 {
            continue;
        }
        // A negative core marks a small glowing shape's disc, of that radius: each direction takes
        // the share of its bin the disc covers, as a disc of that radiance, with no falloff
        // (`DECISIONS.md`, "3b-GI, small glowing shapes").
        let is_disc = place.z < 0.0;
        let disc = select(DISC, -place.z, is_disc);
        var half = tau / 2.0;
        if d > disc {
            half = asin(disc / d);
        }
        var delta = atan2(to_light.y, to_light.x) - theta;
        delta -= tau * round(delta / tau);
        let overlap = min(bin / 2.0, delta + half) - max(-bin / 2.0, delta - half);
        if overlap <= 0.0 {
            continue;
        }
        let q = d / place.w;
        let e = d / place.z;
        let w = clamp(1.0 - q * q * q * q, 0.0, 1.0);
        var f = select(w * w / (e * e + 1.0), 1.0, is_disc);
        let cone = textureLoad(light_table, vec2(2, row), 0);
        if d > 0.0 {
            let c = dot(-to_light / d, cone.xy);
            if c <= cone.z {
                f = 0.0;
            } else if c < cone.w {
                f *= smoothstep(cone.z, cone.w, c);
            }
        }
        if f <= 0.0 {
            continue;
        }
        let along = max(dot(to_light, dir), 0.0);
        let light_height = textureLoad(light_table, vec2(3, row), 0).x;
        line_from = probe_height;
        line_to = light_height;
        line_length = along;
        let through = passed_along(base, from_base, dir, 0.0, along);
        if all(through <= vec3(0.0)) {
            continue;
        }
        let c = textureLoad(light_table, vec2(1, row), 0).rgb * through * f * level * (overlap / bin)
            * select(tau / (2.0 * half), 1.0, is_disc);
        sum += c;
        if height_mode() > 0.5 {
            note_seen(c, rise(light_height, d));
        }
    }
    return sum;
}

// A probe's direction's light from K2's lights: through this interval and its ramps it walks only
// the coarse grid and the marks, taking each cluster the first time it reaches its marks, so a ray
// near no light reads no field. No mark lies within the grid's distance, less the cell the ray is
// in; past that a step of taps[2].w can't cross a mark it should see unseen.
fn lights_along(
    base: vec2<i32>,
    from_base: vec2<f32>,
    dir: vec2<f32>,
    theta: f32,
    bin: f32,
) -> vec3<f32> {
    let size = vec2<i32>(params.step);
    let from_t = max(params.rect.z - RAMP * params.rect.x, 0.0);
    let a = from_base + dir * from_t;
    let end = params.rect.z + params.rect.w + 2.0 * RAMP * params.rect.x - from_t;
    let last = end - 1e-3;
    var sum = vec3(0.0);
    var seen = -1;
    var t = 0.0;
    for (var n = 0; n < 4096; n++) {
        if t >= end {
            break;
        }
        let texel = base + vec2<i32>(floor(a + dir * t));
        if texel.x < 0 || texel.y < 0 || texel.x >= size.x || texel.y >= size.y {
            break;
        }
        let mark = textureLoad(emission, texel, 0).a;
        if mark > 0.5 {
            let first = i32(mark + 0.5) - 1;
            if first != seen {
                sum += cluster_light(first, base, from_base, dir, theta, bin);
                seen = first;
            }
        }
        let cells = textureLoad(mark_grid, texel / GRID_CELL, 0).r;
        let clear = max(params.taps[2].w, (cells - 1.0) * f32(GRID_CELL));
        // Always a last look at the interval's end, for a mark just before it.
        t = select(min(t + clear, last), end, t >= last);
    }
    return sum;
}

// What an occluder's texel reflects, from last frame's light on it (`DECISIONS.md`, "3b-GI M4"):
// taps[3] = (how far last frame's texels lie from this frame's, the bounce amount, 1 with history).
fn reflected(texel: vec2<i32>) -> vec3<f32> {
    if params.taps[3].w < 0.5 {
        return vec3(0.0);
    }
    let size = vec2<i32>(params.step);
    let last = texel + vec2<i32>(params.taps[3].xy);
    if last.x < 0 || last.y < 0 || last.x >= size.x || last.y >= size.y {
        return vec3(0.0);
    }
    let albedo = textureLoad(gi_albedo, texel, 0);
    if albedo.a <= 0.0 {
        return vec3(0.0);
    }
    return textureLoad(last_surface, last, 0).rgb * albedo.rgb / albedo.a * params.taps[3].z;
}

// The light along a ray in coordinates local to `base`, a whole texel near its probe, from `a` to
// `a + span`, and how much passes. Local coordinates keep its arithmetic the same wherever the
// domain has moved (`DECISIONS.md`, "3b-GI M3, part (d)").
// What the last march let through, per channel (its alpha is the mean).
var<private> marched_through: vec3<f32> = vec3(1.0);

fn march(base: vec2<i32>, a: vec2<f32>, span: vec2<f32>) -> vec4<f32> {
    let size = vec2<i32>(params.step);
    let end = length(span);
    if end <= 0.0 {
        return vec4(0.0, 0.0, 0.0, 1.0);
    }
    let dir = span / end;
    // Where the ray leaves a texel: the nearer of its next x and y boundaries.
    let toward = select(vec2(0.0), vec2(1.0), dir > vec2(0.0));
    var light = vec3(0.0);
    var through = vec3(1.0);
    var t = 0.0;
    for (var n = 0; n < 4096; n++) {
        if t >= end {
            break;
        }
        let q = a + dir * t;
        let local = vec2<i32>(floor(q));
        let texel = base + local;
        if texel.x < 0 || texel.y < 0 || texel.x >= size.x || texel.y >= size.y {
            // With the sky only above (taps[1].y), one leaving by any other side finds none.
            if params.taps[1].y > 0.5 && texel.y >= 0 {
                through = vec3(0.0);
            }
            break;
        }
        // Height-aware (M10): past where anything as tall as the domain's tallest could still rise
        // over the horizon, nothing further shows.
        if height_mode() > 0.5
            && horizon * length(q - probe_at) >= params.taps[7].y - probe_height
        {
            break;
        }
        let d = textureLoad(field, texel, 0).r;
        // Far from anything, step by the distance; near, texel by texel along the grid, so no
        // texel the ray crosses is missed (as the CPU reference's traversal). Fog dims and shows
        // along every step, at most `fog_step()` long.
        if d >= 1.5 {
            var next = t + d - 0.71;
            if fogged_domain() {
                next = min(next, t + fog_step());
            }
            through_fog(&light, &through, base, q, dir, min(next, end) - t);
            t = next;
            continue;
        }
        let edge = (floor(q) + toward - q) / dir;
        let exit = t + max(
            min(select(1e9, edge.x, dir.x != 0.0), select(1e9, edge.y, dir.y != 0.0)),
            1e-4,
        );
        if d >= 0.0 {
            through_fog(&light, &through, base, q, dir, min(exit, end) - t);
            t = exit + 1e-4;
            continue;
        }
        let tr = textureLoad(transmittance, texel, 0).rgb;
        // The step between a plain merge's ray and an upper probe's isn't on any direction's own ray,
        // so what glows there isn't this direction's light, and an emitter there leaves that probe
        // merging plainly. A wall that doesn't glow still blocks and reflects.
        let glow = textureLoad(emission, texel, 0).rgb * params.taps[0].y;
        let e = glow * own_light;
        let crossed = min(exit, end) - t;
        let opaque = all(tr < vec3(1.0 / 512.0));
        // Height-aware domains (M10): what the ray passes by.
        let mode = height_mode();
        if mode > 0.5 {
            let h = textureLoad(gi_heights, texel, 0);
            // The march: below full height, a column or a glow shows only above the horizon,
            // and a column raises it; what lies under the horizon is passed by, unseen.
            let top = max(h.r, h.b);
            if top < GI_FULL {
                let slope = rise(top, length(q + dir * (0.5 * crossed) - probe_at));
                if slope <= horizon {
                    through_fog(&light, &through, base, q, dir, crossed);
                    t = exit + 1e-4;
                    continue;
                }
                if opaque {
                    if own_light < 0.5 && max(glow.r, max(glow.g, glow.b)) > 0.0 {
                        return vec4(0.0, 0.0, 0.0, 1.0);
                    }
                    let shown = through * (e + reflected(texel));
                    light += shown;
                    note_seen(shown, slope);
                    horizon = slope;
                    through_fog(&light, &through, base, q, dir, crossed);
                    t = exit + 1e-4;
                    continue;
                }
                let passed = pow(tr, vec3(crossed * params.taps[1].x));
                let shown = through * (e * crossed * params.taps[1].x + reflected(texel) * (1.0 - passed));
                light += shown;
                note_seen(shown, slope);
                through *= passed;
                through_fog(&light, &through, base, q, dir, crossed);
                if all(through < vec3(1e-4)) {
                    through = vec3(0.0);
                    break;
                }
                t = exit + 1e-4;
                continue;
            }
            // Full height: as a flat domain's, and nothing beyond shows.
            if opaque {
                if own_light < 0.5 && max(glow.r, max(glow.g, glow.b)) > 0.0 {
                    return vec4(0.0, 0.0, 0.0, 1.0);
                }
                let shown = through * (e + reflected(texel));
                light += shown;
                note_seen(shown, 1000.0);
                horizon = 1000.0;
                through = vec3(0.0);
                break;
            }
        }
        if opaque {
            if own_light < 0.5 && max(glow.r, max(glow.g, glow.b)) > 0.0 {
                return vec4(0.0, 0.0, 0.0, 1.0);
            }
            light += through * (e + reflected(texel));
            through = vec3(0.0);
            break;
        }
        // Partly see-through (M9; `DECISIONS.md`, "3b-GI M9, participating media"): as the CPU
        // reference, it passes its transmittance to the power of the length crossed, per channel,
        // and shows what it reflects in what it doesn't pass. The length is in world units
        // (taps[1].x per texel), as a glow's, so presets agree.
        let passed = pow(tr, vec3(crossed * params.taps[1].x));
        light += through * (e * crossed * params.taps[1].x + reflected(texel) * (1.0 - passed));
        through *= passed;
        through_fog(&light, &through, base, q, dir, crossed);
        if all(through < vec3(1e-4)) {
            through = vec3(0.0);
            break;
        }
        t = exit + 1e-4;
    }
    marched_through = through;
    return vec4(light, (through.r + through.g + through.b) / 3.0);
}

// What a level's direction lets through, per channel, once `cascade` has run: tinted domains write it
// to a second target, which the level below reads (`DECISIONS.md`, "colour through media").
var<private> out_through: vec3<f32> = vec3(0.0);
var<private> rays_through: vec3<f32> = vec3(1.0);

@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    return cascade(in);
}

struct Tinted {
    @location(0) light: vec4<f32>,
    @location(1) through: vec4<f32>,
};

@fragment fn fs_tinted(in: Out) -> Tinted {
    var out: Tinted;
    out.light = cascade(in);
    out.through = vec4(clamp(out_through, vec3(0.0), vec3(1.0)), 1.0);
    return out;
}

fn cascade(in: Out) -> vec4<f32> {
    let c = vec2<i32>(in.position.xy);
    let s = params.rect.x;
    let b = i32(params.rect.y);
    let start = params.rect.z;
    let end = start + params.rect.w;
    let probes = vec2<i32>(i32(params.count), i32(params.taps[0].x));
    let probe = c / b;
    if probe.x >= probes.x || probe.y >= probes.y {
        return vec4(0.0);
    }
    let local = c - probe * b;
    let j = local.y * b + local.x;
    let angle = (f32(j) + 0.5) * 6.283185307179586 / f32(b * b);
    let dir = vec2(cos(angle), sin(angle));
    // Probes sit on a grid fixed in the world: taps[1].zw is how far this level's grid lies before
    // the domain's corner, in texels.
    let offset = params.taps[1].zw;
    let origin = (vec2<f32>(probe) + 0.5) * s - offset;
    let base = vec2<i32>(floor(origin));
    let from_base = origin - vec2<f32>(base);
    if params.amount < 0.5 {
        let top = near_rays(base, from_base, dir, angle, 6.283185307179586 / f32(b * b), start, end - start, vec2(0.0));
        out_through = tint(rays_through, top.a);
        return top;
    }
    let up = vec2<i32>(i32(params.taps[0].z), i32(params.taps[0].w));
    let up_offset = params.taps[2].xy;
    let g = (origin + up_offset) / (2.0 * s) - 0.5;
    let at = vec2<i32>(floor(g));
    let f = g - floor(g);
    let up_spacing = 2.0 * s;
    var w = vec4(0.0);
    var kept = 0.0;
    var plain = vec4(0.0);
    for (var k = 0; k < 4; k++) {
        let o = vec2(k % 2, k / 2);
        let p = clamp(at + o, vec2(0), up - 1);
        let weight = select(1.0 - f.x, f.x, o.x == 1) * select(1.0 - f.y, f.y, o.y == 1);
        plain[k] = weight;
        // An upper probe inside an occluder sees only that occluder.
        let center = (vec2<f32>(p) + 0.5) * up_spacing - up_offset;
        if !opaque_near(center) {
            w[k] = weight;
            kept += weight;
        }
    }
    if kept > 0.0001 {
        w /= kept;
    } else {
        w = plain;
    }
    // From FIX_UNDER up, a plain merge: one ray, the upper probes' average through it.
    if s >= params.taps[4].x {
        let near = near_rays(base, from_base, dir, angle, 6.283185307179586 / f32(b * b), start, end - start, vec2(0.0));
        let near_through = tint(rays_through, near.a);
        if near.a <= 0.0 {
            out_through = vec3(0.0);
            return near;
        }
        // An upper probe's ray starts away from where this one ends. A wall between the two would let
        // light through, so that step is marched too, and a wall on it shows what it reflects, as the
        // bilinear fix's rays do. With nothing within reach of where this ray ends there can be no
        // such wall, and no more to read.
        let ended = from_base + dir * end;
        let ended_texel = base + vec2<i32>(floor(ended));
        let size = vec2<i32>(params.step);
        var clear = true;
        if ended_texel.x >= 0 && ended_texel.y >= 0 && ended_texel.x < size.x && ended_texel.y < size.y {
            clear = textureLoad(field, ended_texel, 0).r >= 1.5 * up_spacing;
        }
        var far = vec4(0.0);
        var far_through = vec3(0.0);
        for (var k = 0; k < 4; k++) {
            if w[k] <= 0.0 {
                continue;
            }
            let p = clamp(at + vec2(k % 2, k / 2), vec2(0), up - 1);
            let above = children(p, j, b);
            let above_through = children_through(p, j, b, above.a);
            if clear {
                far += w[k] * above;
                far_through += w[k] * above_through;
            } else {
                let across = (vec2<f32>(p) + 0.5) * up_spacing - up_offset - origin;
                own_light = 0.0;
                let step = march(base, ended, across);
                own_light = 1.0;
                let step_through = tint(marched_through, step.a);
                far += w[k] * vec4(step.rgb + step_through * above.rgb, step.a * above.a);
                far_through += w[k] * step_through * above_through;
            }
        }
        out_through = near_through * far_through;
        return vec4(near.rgb + near_through * far.rgb, near.a * far.a);
    }
    var sum = vec4(0.0);
    var sum_through = vec3(0.0);
    for (var k = 0; k < 4; k++) {
        if w[k] <= 0.0 {
            continue;
        }
        let p = clamp(at + vec2(k % 2, k / 2), vec2(0), up - 1);
        let above = (vec2<f32>(p) + 0.5) * up_spacing - up_offset;
        let near = near_rays(base, from_base, dir, angle, 6.283185307179586 / f32(b * b), start, end - start, above - origin);
        let near_through = tint(rays_through, near.a);
        let far = children(p, j, b);
        sum += w[k] * vec4(near.rgb + near_through * far.rgb, near.a * far.a);
        sum_through += w[k] * near_through * children_through(p, j, b, far.a);
    }
    out_through = sum_through;
    return sum;
}

// This direction's ray over its interval; at more than 1 ray a direction (taps[4].y), their mean,
// spread evenly across its bin.
fn near_rays(
    base: vec2<i32>,
    from_base: vec2<f32>,
    dir: vec2<f32>,
    angle: f32,
    bin: f32,
    start: f32,
    length: f32,
    extra: vec2<f32>,
) -> vec4<f32> {
    let rays = i32(params.taps[4].y);
    if rays <= 1 {
        let m = march(base, from_base + dir * start, extra + dir * length);
        rays_through = marched_through;
        return m;
    }
    var sum = vec4(0.0);
    var through = vec3(0.0);
    for (var i = 0; i < rays; i++) {
        let a = angle + bin * ((f32(i) + 0.5) / f32(rays) - 0.5);
        let d = vec2(cos(a), sin(a));
        sum += march(base, from_base + d * start, extra + d * length);
        through += marched_through;
    }
    rays_through = through / f32(rays);
    return sum / f32(rays);
}

// K2's lights alone, added over a level the main pass has drawn (`DECISIONS.md`, "3b-GI M6, lights in
// their own pass"). A separate entry, so the main pass carries none of this code: having it there cost
// about 2.9 ms at Medium 1080p on the Arc even with no lights.
@fragment fn fs_lights(in: Out) -> @location(0) vec4<f32> {
    let c = vec2<i32>(in.position.xy);
    let s = params.rect.x;
    let b = i32(params.rect.y);
    let probes = vec2<i32>(i32(params.count), i32(params.taps[0].x));
    let probe = c / b;
    if probe.x >= probes.x || probe.y >= probes.y {
        return vec4(0.0);
    }
    let local = c - probe * b;
    let j = local.y * b + local.x;
    let bin = 6.283185307179586 / f32(b * b);
    let angle = (f32(j) + 0.5) * bin;
    let dir = vec2(cos(angle), sin(angle));
    let origin = (vec2<f32>(probe) + 0.5) * s - params.taps[1].zw;
    let base = vec2<i32>(floor(origin));
    return vec4(lights_along(base, origin - vec2<f32>(base), dir, angle, bin), 0.0);
}

fn opaque_near(q: vec2<f32>) -> bool {
    let t = vec2<i32>(floor(q));
    let size = vec2<i32>(params.step);
    return t.x >= 0 && t.y >= 0 && t.x < size.x && t.y < size.y && opaque_at(t);
}

fn opaque_at(texel: vec2<i32>) -> bool {
    let tr = textureLoad(transmittance, texel, 0);
    return 1.0 - (tr.r + tr.g + tr.b) / 3.0 >= 0.5 && height_stops(texel, params.taps[7]);
}
"#;

/// A height-field march level (M10), after the cascade: its upper level's second target beside
/// its light in group 0, and its own entries.
const GI_HEIGHTS_CASCADE_FS: &str = r#"
@group(0) @binding(2) var source_heights: texture_2d<f32>;

// The height-field march's level (M10; `DECISIONS.md`, "3b-GI M10, height-aware occlusion"): light,
// and in a second target the horizon, the light's luminance weighted by the rise it came from, the
// luminance, and what passes. Every level merges plainly: what an upper probe saw passes over this
// ray's horizon by its mean rise, and the sky shows over the steepest horizon.
struct Heighted {
    @location(0) light: vec4<f32>,
    @location(1) heights: vec4<f32>,
};

fn children_heights(probe: vec2<i32>, j: i32, b: i32) -> vec4<f32> {
    let ub = 2 * b;
    var sum = vec4(0.0);
    for (var k = 0; k < 4; k++) {
        let jj = 4 * j + k;
        sum += textureLoad(source_heights, probe * ub + vec2(jj % ub, jj / ub), 0);
    }
    return sum * 0.25;
}

@fragment fn fs_heights(in: Out) -> Heighted {
    var out: Heighted;
    out.light = vec4(0.0);
    out.heights = vec4(0.0);
    let c = vec2<i32>(in.position.xy);
    let s = params.rect.x;
    let b = i32(params.rect.y);
    let start = params.rect.z;
    let end = start + params.rect.w;
    let probes = vec2<i32>(i32(params.count), i32(params.taps[0].x));
    let probe = c / b;
    if probe.x >= probes.x || probe.y >= probes.y {
        return out;
    }
    let local = c - probe * b;
    let j = local.y * b + local.x;
    let angle = (f32(j) + 0.5) * 6.283185307179586 / f32(b * b);
    let dir = vec2(cos(angle), sin(angle));
    let origin = (vec2<f32>(probe) + 0.5) * s - params.taps[1].zw;
    let base = vec2<i32>(floor(origin));
    let from_base = origin - vec2<f32>(base);
    probe_at = from_base;
    probe_height = receiver_height(base);
    horizon = -1000.0;
    seen_rise = 0.0;
    seen_light = 0.0;
    let near = march(base, from_base + dir * start, dir * (end - start));
    let near_through = near.a;
    let near_horizon = horizon;
    let near_rise = seen_rise;
    let near_light = seen_light;
    if params.amount < 0.5 {
        out.light = vec4(near.rgb, near_through * sky_share(near_horizon));
        out.heights = vec4(near_horizon, near_rise, near_light, near_through);
        return out;
    }
    let up = vec2<i32>(i32(params.taps[0].z), i32(params.taps[0].w));
    let up_offset = params.taps[2].xy;
    let g = (origin + up_offset) / (2.0 * s) - 0.5;
    let at = vec2<i32>(floor(g));
    let f = g - floor(g);
    let up_spacing = 2.0 * s;
    var w = vec4(0.0);
    var kept = 0.0;
    var plain = vec4(0.0);
    for (var k = 0; k < 4; k++) {
        let o = vec2(k % 2, k / 2);
        let p = clamp(at + o, vec2(0), up - 1);
        let weight = select(1.0 - f.x, f.x, o.x == 1) * select(1.0 - f.y, f.y, o.y == 1);
        plain[k] = weight;
        let center = (vec2<f32>(p) + 0.5) * up_spacing - up_offset;
        if !opaque_near(center) {
            w[k] = weight;
            kept += weight;
        }
    }
    if kept > 0.0001 {
        w /= kept;
    } else {
        w = plain;
    }
    if near_through <= 0.0 {
        out.light = vec4(near.rgb, 0.0);
        out.heights = vec4(near_horizon, near_rise, near_light, 0.0);
        return out;
    }
    let ended = from_base + dir * end;
    let ended_texel = base + vec2<i32>(floor(ended));
    let size = vec2<i32>(params.step);
    var clear = true;
    if ended_texel.x >= 0 && ended_texel.y >= 0 && ended_texel.x < size.x && ended_texel.y < size.y {
        clear = textureLoad(field, ended_texel, 0).r >= 1.5 * up_spacing;
    }
    var far = vec3(0.0);
    var far_rise = 0.0;
    var far_light = 0.0;
    var far_horizon = 0.0;
    var far_through = 0.0;
    for (var k = 0; k < 4; k++) {
        if w[k] <= 0.0 {
            continue;
        }
        let p = clamp(at + vec2(k % 2, k / 2), vec2(0), up - 1);
        let above = children(p, j, b);
        let above_heights = children_heights(p, j, b);
        var step_light = vec3(0.0);
        var step_through = 1.0;
        var step_horizon = near_horizon;
        var step_rise = 0.0;
        var step_seen = 0.0;
        if !clear {
            let across = (vec2<f32>(p) + 0.5) * up_spacing - up_offset - origin;
            horizon = near_horizon;
            seen_rise = 0.0;
            seen_light = 0.0;
            own_light = 0.0;
            let step = march(base, ended, across);
            own_light = 1.0;
            step_light = step.rgb;
            step_through = step.a;
            step_horizon = horizon;
            step_rise = seen_rise;
            step_seen = seen_light;
        }
        // What the upper probe saw passes over this ray's horizon by its mean rise.
        var passes = 1.0;
        if above_heights.z > 1e-6 {
            let mean = above_heights.y / above_heights.z;
            passes = smoothstep(step_horizon - 0.05, step_horizon + 0.05, mean);
        }
        far += w[k] * (step_light + step_through * passes * above.rgb);
        far_rise += w[k] * (step_rise + step_through * passes * above_heights.y);
        far_light += w[k] * (step_seen + step_through * passes * above_heights.z);
        far_horizon += w[k] * max(step_horizon, above_heights.x);
        far_through += w[k] * step_through * above_heights.w;
    }
    let through = near_through * far_through;
    out.light = vec4(near.rgb + near_through * far, through * sky_share(far_horizon));
    out.heights = vec4(
        far_horizon,
        near_rise + near_through * far_rise,
        near_light + near_through * far_light,
        through,
    );
    return out;
}

// K2's lights over a height-field march level: their light, and in the second target their
// luminance weighted by the rise to each light, adding to the main pass's.
@fragment fn fs_lights_heights(in: Out) -> Heighted {
    var out: Heighted;
    out.light = vec4(0.0);
    out.heights = vec4(0.0);
    let c = vec2<i32>(in.position.xy);
    let s = params.rect.x;
    let b = i32(params.rect.y);
    let probes = vec2<i32>(i32(params.count), i32(params.taps[0].x));
    let probe = c / b;
    if probe.x >= probes.x || probe.y >= probes.y {
        return out;
    }
    let local = c - probe * b;
    let j = local.y * b + local.x;
    let bin = 6.283185307179586 / f32(b * b);
    let angle = (f32(j) + 0.5) * bin;
    let dir = vec2(cos(angle), sin(angle));
    let origin = (vec2<f32>(probe) + 0.5) * s - params.taps[1].zw;
    let base = vec2<i32>(floor(origin));
    probe_height = receiver_height(base);
    seen_rise = 0.0;
    seen_light = 0.0;
    out.light = vec4(lights_along(base, origin - vec2<f32>(base), dir, angle, bin), 0.0);
    out.heights = vec4(0.0, seen_rise, seen_light, 0.0);
    return out;
}
"#;

/// The cascades' colour through media (M9; `DECISIONS.md`, "colour through media"), where a domain
/// has tinted media or glass: the upper level's colour transmittance, beside its light in group 0.
const GI_TINTED_FS: &str = r#"
@group(0) @binding(2) var source_through: texture_2d<f32>;

fn tint(through: vec3<f32>, mean: f32) -> vec3<f32> {
    return through;
}

fn children_through(probe: vec2<i32>, j: i32, b: i32, mean: f32) -> vec3<f32> {
    // "3b-GI's cost": where the children's mean passes all or nothing, so does every channel (none
    // is below 0 or above 1), and their colour needn't be read.
    if mean >= 1.0 || mean <= 0.0 {
        return vec3(clamp(mean, 0.0, 1.0));
    }
    let ub = 2 * b;
    var sum = vec3(0.0);
    for (var k = 0; k < 4; k++) {
        let jj = 4 * j + k;
        sum += textureLoad(source_through, probe * ub + vec2(jj % ub, jj / ub), 0).rgb;
    }
    return sum * 0.25;
}
"#;

/// Elsewhere one grey transmittance, the cascades' alpha, as before M9.
const GI_GREY_FS: &str = r#"
fn tint(through: vec3<f32>, mean: f32) -> vec3<f32> {
    return vec3(mean);
}

fn children_through(probe: vec2<i32>, j: i32, b: i32, mean: f32) -> vec3<f32> {
    return vec3(mean);
}
"#;

/// P6: each GI texel's irradiance from cascade 0, the mean of a probe's 4 directions,
/// bilinear between probes, leaving out those inside occluders: rgb the mean light, a the sky's visibility. Params: rect.xy = (probe
/// spacing, block side); count, amount = probes across and down; taps[0].xy how far the probe grid
/// lies before the domain's corner.
const GI_INTEGRATE_FS: &str = r#"
@group(2) @binding(0) var field: texture_2d<f32>;
@group(2) @binding(1) var emission: texture_2d<f32>;
@group(2) @binding(2) var transmittance: texture_2d<f32>;

fn blocked(p: vec2<i32>) -> bool {
    let t = textureLoad(transmittance, p, 0);
    return 1.0 - (t.r + t.g + t.b) / 3.0 >= 0.5 && height_stops(p, params.taps[1]);
}

fn probe_mean(p: vec2<i32>, b: i32) -> vec4<f32> {
    var sum = vec4(0.0);
    for (var k = 0; k < 4; k++) {
        sum += textureLoad(source, p * b + vec2(k % b, k / b), 0);
    }
    return sum * 0.25;
}

@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    let s = params.rect.x;
    let b = i32(params.rect.y);
    let probes = vec2<i32>(i32(params.count), i32(params.amount));
    let g = (in.position.xy + params.taps[0].xy) / s - 0.5;
    let base = vec2<i32>(floor(g));
    let f = g - floor(g);
    let size = vec2<i32>(params.step);
    var sum = vec4(0.0);
    var kept = 0.0;
    var plain = vec4(0.0);
    for (var k = 0; k < 4; k++) {
        let o = vec2(k % 2, k / 2);
        let p = clamp(base + o, vec2(0), probes - 1);
        let w = select(1.0 - f.x, f.x, o.x == 1) * select(1.0 - f.y, f.y, o.y == 1);
        let m = probe_mean(p, b);
        plain += w * m;
        let t = vec2<i32>(floor((vec2<f32>(p) + 0.5) * s - params.taps[0].xy));
        let inside = t.x >= 0 && t.y >= 0 && t.x < size.x && t.y < size.y && blocked(t);
        if !inside {
            sum += w * m;
            kept += w;
        }
    }
    if kept > 0.0001 {
        return sum / kept;
    }
    return plain;
}
"#;

/// K2's marks: a square per point or spot light, its cluster's first table row + 1 in emission's
/// alpha, blended by max (`DECISIONS.md`, "3b-GI M3, part (c), K2").
const GI_MARK_SHADER: &str = r#"
struct Globals { viewport: vec2<f32>, ramp_rows: f32, light: f32, up: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> globals: Globals;

struct Instance {
    @location(0) rect: vec4<f32>,
    @location(1) index: f32,
};
struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) index: f32,
};

@vertex fn vs(@builtin(vertex_index) v: u32, i: Instance) -> Out {
    let corner = vec2<f32>(f32(v & 1u), f32(v >> 1u));
    let p = mix(i.rect.xy, i.rect.zw, corner);
    var out: Out;
    out.position = vec4(
        p.x / globals.viewport.x * 2.0 - 1.0,
        1.0 - p.y / globals.viewport.y * 2.0,
        0.0,
        1.0,
    );
    out.index = i.index;
    return out;
}

@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    return vec4(0.0, 0.0, 0.0, in.index);
}
"#;

/// P7 (`DECISIONS.md`, "3b-GI M3, part (b)" and "wall speckle", and "3b-GI M4"; design 4.5): free
/// texels keep their irradiance. Inside an occluder a probe sees nothing, so its texels walk out along
/// the field's gradient by the depth, and gather from the free texels in the 5×5 around where they
/// land: each probe's directions from cascade 0 (group 3), weighted by the cosine to the way out, the
/// 2D Lambertian rule, so what looks back at the wall doesn't feed it. A walk leaving the domain sees
/// what a ray leaving it does, no light and the sky if it's there. Light fades with depth into the
/// rock, leaving a lit rim (`DECISIONS.md`, "3b-GI, rock and sky"). Params as P6's, with taps[1] =
/// (where the fade begins and ends in texels, the emission's scale, 1 with the sky only above).
const GI_SURFACE_FS: &str = r#"
@group(2) @binding(0) var field: texture_2d<f32>;
@group(2) @binding(1) var emission: texture_2d<f32>;
@group(2) @binding(2) var transmittance: texture_2d<f32>;
@group(3) @binding(0) var cascade: texture_2d<f32>;
@group(3) @binding(1) var cascade_sampler: sampler;

fn blocked(p: vec2<i32>) -> bool {
    let t = textureLoad(transmittance, p, 0);
    return 1.0 - (t.r + t.g + t.b) / 3.0 >= 0.5 && height_stops(p, params.taps[2]);
}

fn depth(p: vec2<i32>, size: vec2<i32>) -> f32 {
    return textureLoad(field, clamp(p, vec2(0), size - 1), 0).r;
}

// The light a surface facing `n` takes from cascade 1's `probe`: its 16 directions by their cosines,
// over the cosines' sum, so even light L gathers L. With no way out known, the plain mean.
fn gather(probe: vec2<i32>, n: vec2<f32>) -> vec4<f32> {
    let b = i32(params.rect.y);
    var sum = vec4(0.0);
    var weight = 0.0;
    for (var j = 0; j < b * b; j++) {
        let angle = (f32(j) + 0.5) * 6.283185307179586 / f32(b * b);
        var w = 1.0;
        if dot(n, n) > 0.0 {
            w = max(dot(n, vec2(cos(angle), sin(angle))), 0.0);
        }
        sum += w * textureLoad(cascade, probe * b + vec2(j % b, j / b), 0);
        weight += w;
    }
    return sum / weight;
}

// Cascade 1's probes around `q`, bilinear, leaving out those in occluders, each gathered facing `out`.
fn gathered(q: vec2<f32>, out: vec2<f32>, size: vec2<i32>) -> vec4<f32> {
    let spacing = params.rect.x;
    let probes = vec2<i32>(i32(params.count), i32(params.amount));
    let g = (q + params.taps[0].xy) / spacing - 0.5;
    let at = vec2<i32>(floor(g));
    let f = g - floor(g);
    var sum = vec4(0.0);
    var kept = 0.0;
    for (var k = 0; k < 4; k++) {
        let o = vec2(k % 2, k / 2);
        let probe = clamp(at + o, vec2(0), probes - 1);
        let w = select(1.0 - f.x, f.x, o.x == 1) * select(1.0 - f.y, f.y, o.y == 1);
        let t = vec2<i32>(floor((vec2<f32>(probe) + 0.5) * spacing - params.taps[0].xy));
        let inside = t.x >= 0 && t.y >= 0 && t.x < size.x && t.y < size.y && blocked(t);
        if !inside && w > 0.0 {
            sum += w * gather(probe, out);
            kept += w;
        }
    }
    if kept > 0.0001 {
        return sum / kept;
    }
    return gather(clamp(vec2<i32>(round(g)), vec2(0), probes - 1), out);
}

// The light on an occluder's texel, gathered where it walks out to.
fn walked(start: vec2<i32>, size: vec2<i32>) -> vec4<f32> {
    var p = start;
    var q = vec2<f32>(p) + 0.5;
    var out = vec2(0.0);
    // Whether the edge here is stairs: its one-texel gradient leaning off the wider one.
    var stairs = false;
    for (var k = 0; k < 8; k++) {
        var n = vec2(
            depth(p + vec2(1, 0), size) - depth(p - vec2(1, 0), size),
            depth(p + vec2(0, 1), size) - depth(p - vec2(0, 1), size),
        );
        let g = length(n);
        if g > 0.0 {
            n /= g;
            // The first texel's gradient is the surface's way out, unless wider spans have one: next
            // to it a sloped edge is stairs, whose risers would face only one side of the room.
            if k == 0 {
                var wide = vec2(0.0);
                for (var s = 3; s <= 9; s += 3) {
                    let right = depth(p + vec2(s, 0), size);
                    let left = depth(p - vec2(s, 0), size);
                    let below = depth(p + vec2(0, s), size);
                    let above = depth(p - vec2(0, s), size);
                    // Open on both sides means the rock is thinner than this span, and says nothing.
                    if (right > 0.0 && left > 0.0) || (below > 0.0 && above > 0.0) {
                        break;
                    }
                    wide += vec2(right - left, below - above) / f32(s);
                }
                let w = length(wide);
                // Only on the same side as the one-texel gradient: at a room's inner corner a span can
                // reach through the wall to the open air outside, facing the corner away from the room.
                out = select(n, wide / max(w, 1e-4), w > 0.0 && dot(wide, n) > 0.0);
                stairs = dot(n, out) < 0.999;
            }
        } else {
            n = vec2(1.0, 0.0);
        }
        q += n * (max(-depth(p, size), 0.0) + 0.5);
        p = vec2<i32>(floor(q));
        if p.x < 0 || p.y < 0 || p.x >= size.x || p.y >= size.y {
            // With the sky only above (taps[1].w), one leaving by any other side finds none.
            if params.taps[1].w > 0.5 && p.y >= 0 {
                return vec4(0.0);
            }
            return vec4(0.0, 0.0, 0.0, 1.0);
        }
        if !blocked(p) {
            // On stairs, also up to 3 texels on, a step at a time so it can't cross a thin wall, keeping
            // the brighter: a probe tucked into a stair's corner can miss what the open air beyond sees.
            // A flat face stays as it was, since gathering further from it reads it brighter than Q9's
            // reference.
            if !stairs {
                return gathered(q, out, size);
            }
            var further = q;
            for (var clear = 0; clear < 3; clear++) {
                let next = further + out;
                let c = vec2<i32>(floor(next));
                if any(c < vec2(0)) || any(c >= size) || blocked(c) {
                    break;
                }
                further = next;
            }
            return max(gathered(q, out, size), gathered(further, out, size));
        }
    }
    return vec4(0.0);
}

// Light reaches a rim into rock, fading with depth from taps[1].x to taps[1].y texels; what lies
// deeper has no light and no sky but what it emits itself (`DECISIONS.md`, "3b-GI, rock and sky").
@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(field));
    let p = vec2<i32>(in.position.xy);
    if !blocked(p) {
        return textureLoad(source, p, 0);
    }
    let fade = 1.0 - smoothstep(params.taps[1].x, params.taps[1].y, -depth(p, size));
    let own = vec4(textureLoad(emission, p, 0).rgb * params.taps[1].z, 0.0);
    if fade <= 0.0 {
        return own;
    }
    return walked(p, size) * fade + own * (1.0 - fade);
}
"#;

/// P8's upsample (`DECISIONS.md`, "3b-GI M3, the read pass"): the surface light at each pixel of a
/// group's target, bilinear between GI texels, dropping samples inside an occluder (opacity ≥ 0.5)
/// the pixel isn't in (design 3.2). `source` is the surface light; `in.uv` the domain's
/// UV (rect, as a debug view); step the domain's size; amount what the light target stores of
/// light (1 / 2 in 8-bit). Out: rgb the light, a 1 − sky visibility, so a target of 3b's lights,
/// whose alpha stays 0, reads as the whole sky.
const GI_READ_FS: &str = r#"
@group(2) @binding(0) var field: texture_2d<f32>;
@group(2) @binding(1) var emission: texture_2d<f32>;
@group(2) @binding(2) var transmittance: texture_2d<f32>;

fn opaque(p: vec2<i32>) -> bool {
    let t = textureLoad(transmittance, p, 0);
    return 1.0 - (t.r + t.g + t.b) / 3.0 >= 0.5;
}

fn blocked(p: vec2<i32>) -> bool {
    return opaque(p) && height_stops(p, params.taps[1]);
}

// Ambient occlusion (M8): the share of rock around `at` (in GI texels) at 8 directions on 2 rings
// out to `radius` texels, each sample's cover smoothed over half the gap between its ring's samples
// (at least a texel), so a sample crossing a rock edge fades in rather than stepping, at any radius
// ("3b-GI's cost", AO banding). A pixel in rock counts from half cover, so a flat face isn't
// darkened, only a crevice or corner.
fn occlusion(at: vec2<f32>, size: vec2<i32>, inside: bool, radius: f32) -> f32 {
    var covered = 0.0;
    for (var ring = 1; ring <= 2; ring++) {
        let r = radius * f32(ring) / 2.0;
        // Half the arc between neighbouring samples, 2 pi r / 8 / 2.
        let soft = max(1.0, 0.39269908 * r);
        for (var k = 0; k < 8; k++) {
            let angle = (f32(k) + 0.5 * f32(ring)) * 0.7853981633974483;
            let s = vec2<i32>(floor(at + r * vec2(cos(angle), sin(angle))));
            let at_sample = clamp(s, vec2(0), size - 1);
            let d = textureLoad(field, at_sample, 0).r;
            // Rock covers; media and glass, also in the field (M9), only as much as they're opaque.
            let tr = textureLoad(transmittance, at_sample, 0).rgb;
            covered += clamp(0.5 - d / soft, 0.0, 1.0) * (1.0 - (tr.r + tr.g + tr.b) / 3.0);
        }
    }
    covered /= 16.0;
    let base = select(0.0, 0.5, inside);
    return clamp((covered - base) / (1.0 - base), 0.0, 1.0);
}

// The surface light at `at`, bilinear, dropping samples inside an occluder the pixel isn't in, by
// the height rule `h` (`height_stops`).
fn read_from(at: vec2<f32>, size: vec2<i32>, h: vec4<f32>) -> vec4<f32> {
    let here = clamp(vec2<i32>(floor(at)), vec2(0), size - 1);
    let inside = opaque(here) && height_stops(here, h);
    let g = at - 0.5;
    let base = vec2<i32>(floor(g));
    let f = g - floor(g);
    var kept = vec4(0.0);
    var weight = 0.0;
    var plain = vec4(0.0);
    for (var k = 0; k < 4; k++) {
        let o = vec2(k % 2, k / 2);
        let p = clamp(base + o, vec2(0), size - 1);
        let w = select(1.0 - f.x, f.x, o.x == 1) * select(1.0 - f.y, f.y, o.y == 1);
        let c = textureLoad(source, p, 0);
        plain += w * c;
        if inside || !(opaque(p) && height_stops(p, h)) {
            kept += w * c;
            weight += w;
        }
    }
    return select(plain, kept / max(weight, 1e-4), weight > 1e-4);
}

// Ambient occlusion over `c`, then the light as the light target stores it.
fn finished(c_in: vec4<f32>, at: vec2<f32>, size: vec2<i32>) -> vec4<f32> {
    var c = c_in;
    let here = clamp(vec2<i32>(floor(at)), vec2(0), size - 1);
    let inside = blocked(here);
    // taps[0]: ambient occlusion's strength and radius in GI texels; 0 strength for none.
    let ao = params.taps[0];
    if ao.x > 0.0 && ao.y > 0.0 {
        c *= 1.0 - ao.x * occlusion(at, size, inside, ao.y);
    }
    return vec4(c.rgb, 1.0 - c.a) * params.amount;
}

@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    let size = vec2<i32>(params.step);
    let at = in.uv * params.step;
    return finished(read_from(at, size, params.taps[1]), at, size);
}
"#;

/// What a sprite draws for GI's inject pass: its art at the mip level matching a GI texel's
/// footprint (the instance's fog ramp's w), premultiplied, times its tint.
const SPRITE_GI: &str = r#"
fn gi_color(in: Out) -> vec4<f32> {
    let c = textureSampleLevel(page, page_sampler, in.uv, in.fog_ramp.w);
    return select(c, vec4(c.rgb * c.a, c.a), page_alpha.x > 0.5) * in.tint;
}
"#;

/// What a mesh draws for GI's inject pass: its paint times its tint.
const MESH_GI: &str = r#"
fn gi_color(in: Out) -> vec4<f32> {
    return paint(in);
}
"#;

/// What a glyph draws for GI's inject pass.
const TEXT_GI: &str = r#"
fn gi_color(in: Out) -> vec4<f32> {
    return drawn(in);
}
"#;

/// GI's inject pass (`DECISIONS.md`, the "3b-GI M2" rows), after a kind's `gi_color` (what it
/// draws, premultiplied, weighted by its coverage). The instance's fog fields carry its role
/// ([`crate::batch::batch_gi`]): fog = [occlusion 0/1/2, threshold, emission 0/1/2, albedo
/// overridden]; fog_ramp = [emitted color, mip level]; light = [albedo, 0]. Emission adds;
/// transmittance multiplies (binary: 0 at coverage × alpha ≥ the threshold; fractional:
/// (1 − a) × mix(1, the straight color, a)); albedo goes over, weighted by opacity, the mean
/// of 1 − transmittance. `globals.light` scales emission (1/8 into an 8-bit target).
/// What a ray draws for GI's inject pass. Natively (color.a 1; M9, `DECISIONS.md`, "3b-GI M9,
/// participating media", rays) dust: transmittance e^(-density × its intensity) per world unit,
/// grey, with its color's hue as albedo, and no emission. On the web (color.a 0) its light, into
/// emission alone, as before.
const RAY_GI_FS: &str = r#"
struct GiOut {
    @location(0) emission: vec4<f32>,
    @location(1) albedo: vec4<f32>,
    @location(2) transmittance: vec4<f32>,
};

fn ray_gi(in: Out) -> GiOut {
    var out: GiOut;
    if in.color.a < 0.5 {
        out.emission = vec4(in.color.rgb * intensity(in) * globals.light, 0.0);
        out.albedo = vec4(0.0);
        out.transmittance = vec4(1.0);
        return out;
    }
    let t = exp(-in.dust.w * intensity(in));
    let opacity = 1.0 - t;
    let c = in.color.rgb;
    let most = max(c.r, max(c.g, c.b));
    let hue = select(vec3(0.0), c / max(most, 1e-6), most > 0.0);
    out.emission = vec4(0.0);
    out.albedo = vec4(hue * opacity, opacity);
    out.transmittance = vec4(vec3(t), 1.0);
    return out;
}

@fragment fn fs_gi(in: Out) -> GiOut {
    return ray_gi(in);
}

@fragment fn fs_gi_emission(in: Out) -> @location(0) vec4<f32> {
    return ray_gi(in).emission;
}

@fragment fn fs_gi_albedo(in: Out) -> @location(0) vec4<f32> {
    return ray_gi(in).albedo;
}

@fragment fn fs_gi_transmittance(in: Out) -> @location(0) vec4<f32> {
    return ray_gi(in).transmittance;
}

// A height-aware domain's heights (M10): dust has no node height, so it stands full height.
@fragment fn fs_gi_heights(in: Out) -> @location(0) vec4<f32> {
    var out = vec4(0.0);
    if ray_gi(in).albedo.a > 0.0 {
        out.r = 60000.0;
    }
    return out;
}
"#;

/// A light ray in a GI group, natively (M9; `DECISIONS.md`, "3b-GI M9, participating media",
/// rays): drawn over the GI read into the group's light target, each pixel its color × its
/// intensity × GI's light there, from the surface light through the read's map (params' rect),
/// plus its layer's ambient as much as it sees the sky, as art takes it, and scaled as the read
/// stores light (params' amount).
const RAY_GI_LIT_FS: &str = r#"
struct GiMap {
    rect: vec4<f32>,
    step: vec2<f32>,
    count: f32,
    amount: f32,
    taps: array<vec4<f32>, 9>,
};
@group(1) @binding(0) var<uniform> gi_map: GiMap;
@group(2) @binding(0) var gi_surface: texture_2d<f32>;
@group(2) @binding(1) var gi_surface_sampler: sampler;

@fragment fn fs_gi_lit(in: Out) -> @location(0) vec4<f32> {
    let uv = gi_map.rect.xy + in.target_uv * gi_map.rect.zw;
    let gi = textureSampleLevel(gi_surface, gi_surface_sampler, uv, 0.0);
    let light = gi.rgb + in.ambient.rgb * gi.a;
    return vec4(in.color.rgb * intensity(in) * light * gi_map.amount, 0.0);
}
"#;

const GI_FS: &str = r#"
struct GiOut {
    @location(0) emission: vec4<f32>,
    @location(1) albedo: vec4<f32>,
    @location(2) transmittance: vec4<f32>,
};

fn gi(in: Out) -> GiOut {
    let c = gi_color(in);
    let a = c.a;
    let occlusion = round(in.fog.x);
    let emits = round(in.fog.z);
    var emission = vec3(0.0);
    if emits == 1.0 {
        emission = c.rgb;
    } else if emits == 2.0 {
        emission = in.fog_ramp.rgb * a;
    } else if emits == 3.0 {
        // Injected from another group (M11's option D): its art at a strength.
        emission = c.rgb * in.fog_ramp.x;
    }
    var straight = vec3(0.0);
    if a > 0.0 {
        straight = c.rgb / a;
    }
    var t = vec3(1.0);
    if occlusion == 1.0 && a >= in.fog.y {
        t = vec3(0.0);
    } else if occlusion == 2.0 && a > 0.0 {
        t = (1.0 - a) * mix(vec3(1.0), straight, a);
    }
    let opacity = 1.0 - (t.r + t.g + t.b) / 3.0;
    let albedo = select(straight, in.light.rgb, in.fog.w > 0.5);
    var out: GiOut;
    out.emission = vec4(emission * globals.light, 0.0);
    out.albedo = vec4(albedo * opacity, opacity);
    out.transmittance = vec4(t, 1.0);
    return out;
}

@fragment fn fs_gi(in: Out) -> GiOut {
    return gi(in);
}

@fragment fn fs_gi_emission(in: Out) -> @location(0) vec4<f32> {
    return gi(in).emission;
}

@fragment fn fs_gi_albedo(in: Out) -> @location(0) vec4<f32> {
    return gi(in).albedo;
}

@fragment fn fs_gi_transmittance(in: Out) -> @location(0) vec4<f32> {
    return gi(in).transmittance;
}

// A height-aware domain's heights, blended by max (M10; `DECISIONS.md`, "3b-GI M10, height-aware
// occlusion"): r the occluder's top where it dims light, full height (`crate::gi::internal::GI_FULL_HEIGHT`)
// for one with no height; g the receiver's height where its art covers at least half; b the
// emitter's height where it emits. in.light.w is the node's height in GI texels, or -1 for none.
@fragment fn fs_gi_heights(in: Out) -> @location(0) vec4<f32> {
    let g = gi(in);
    let given = in.light.w >= 0.0;
    let h = max(in.light.w, 0.0);
    var out = vec4(0.0);
    if g.albedo.a > 0.0 {
        out.r = select(60000.0, h, given);
    }
    if gi_color(in).a >= 0.5 {
        out.g = h;
    }
    if any(g.emission.rgb > vec3(0.0)) {
        out.b = h;
    }
    return out;
}
"#;

/// What a mapped sprite in a GI group reads for GI's direction (`DECISIONS.md`, "3b-GI M7, reading
/// cascade 1"): cascade 1's directions, between its probes, per pixel. A pixel in an occluder
/// walks out along the field first, as the surface pass does. Each direction's share of the light,
/// per colour, times the art's response to it, is the ratio to flat light (design 6.1, "3b-GI M1
/// step 2b").
const HOOK_WGSL: &str = r#"
    if a.a <= 0.0 {
        return vec4(c.rgb * mix(vec3(1.0), flat, lit_amount), c.a);
    }
    let gd = gi_directed(position, n, normal_art, HAS_HEIGHT, uv, dx, dy, a.b, gloss.y);
    let seen = ambient_seen(light.rgb, l) * b.b + l.u.rgb * gd.ratio;
    let toward = flat + (seen - flat) * a.a;
    // Glints (`docs/spec/glints.md`): GI's light × its mean highlight, and the point lights'.
    var gi_glint = point_glint(l, ns, gloss, a, b);
    if gloss.x > 0.0 {
        gi_glint += l.u.rgb * gd.glint * gloss.x * a.a * (1.0 - b.a * a.a);
    }
    let lit_color = c.rgb * mix(vec3(1.0), toward, lit_amount * (1.0 - b.a * a.a));
    return vec4(lit_color + gi_glint * lit_amount * c.a, c.a);
"#;

/// A halo's silhouette in its group's mask ([`crate::halo`]): where a sprite covers at least half,
/// its halo's id (the mask instance's tint red).
const HALO_MASK_SPRITE_FS: &str = r#"
@fragment fn fs_mask(in: Out) -> @location(0) vec4<f32> {
    if textureSample(page, page_sampler, in.uv).a < 0.5 {
        discard;
    }
    return vec4(in.tint.r, 0.0, 0.0, 1.0);
}
"#;

/// The same for a mesh, by its paint's coverage.
const HALO_MASK_MESH_FS: &str = r#"
@fragment fn fs_mask(in: Out) -> @location(0) vec4<f32> {
    if paint(in).a < 0.5 {
        discard;
    }
    return vec4(in.tint.r, 0.0, 0.0, 1.0);
}
"#;

/// The halo mask's jump flood, in target pixels: each texel holds the offset to its nearest
/// silhouette texel, that silhouette's id, and 1 once it has one (offsets, not positions, so half
/// floats hold them exactly within the reach). Seeds are the mask's covered texels; each jump
/// takes the nearest of its 3×3 neighbours `params.amount` apart.
const HALO_JFA_FS: &str = r#"
@fragment fn fs_seed(in: Out) -> @location(0) vec4<f32> {
    let m = textureLoad(source, vec2<i32>(in.position.xy), 0);
    if m.a > 0.5 {
        return vec4(0.0, 0.0, m.r, 1.0);
    }
    return vec4(0.0);
}

@fragment fn fs_jump(in: Out) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(source));
    let p = vec2<i32>(in.position.xy);
    let step = i32(params.amount);
    var best = textureLoad(source, p, 0);
    var far = select(1e9, dot(best.xy, best.xy), best.w > 0.5);
    for (var k = 0; k < 9; k++) {
        let q = p + vec2(k % 3 - 1, k / 3 - 1) * step;
        if any(q < vec2(0)) || any(q >= size) || (k == 4) {
            continue;
        }
        let s = textureLoad(source, q, 0);
        if s.w > 0.5 {
            let offset = vec2<f32>(q - p) + s.xy;
            let d = dot(offset, offset);
            if d < far {
                far = d;
                best = vec4(offset, s.z, 1.0);
            }
        }
    }
    return best;
}
"#;

/// Outlines and glows ([`crate::halo`]): an instanced quad over a node's extent grown by its reach,
/// drawn just before the node. Each pixel whose nearest silhouette is its own node's takes the
/// outline (`width` logical pixels from the edge) over the glow (fading to 0 at `radius`, added).
const HALO_SHADER: &str = r#"
struct Globals { viewport: vec2<f32>, ramp_rows: f32, light: f32, up: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> globals: Globals;
@group(1) @binding(0) var nearest: texture_2d<f32>;
@group(1) @binding(1) var nearest_sampler: sampler;

struct Halo {
    @location(0) linear: vec4<f32>,
    @location(1) offset: vec2<f32>,
    @location(2) bounds: vec4<f32>,
    @location(3) outline: vec4<f32>,
    @location(4) glow: vec4<f32>,
    @location(5) params: vec4<f32>,
};
struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) px: vec2<f32>,
    @location(1) outline: vec4<f32>,
    @location(2) glow: vec4<f32>,
    @location(3) params: vec4<f32>,
};

@vertex fn vs(@builtin(vertex_index) v: u32, i: Halo) -> Out {
    let corners = array(i.bounds.xy, i.bounds.zy, i.bounds.xw, i.bounds.zw);
    var low = vec2(1e9);
    var high = vec2(-1e9);
    for (var k = 0; k < 4; k++) {
        let c = corners[k];
        let p = i.linear.xy * c.x + i.linear.zw * c.y + i.offset;
        low = min(low, p);
        high = max(high, p);
    }
    let reach = max(i.params.y, i.params.z) + 2.0;
    let corner = vec2<f32>(f32(v & 1u), f32(v >> 1u));
    let p = mix(low - reach, high + reach, corner);
    var out: Out;
    out.position = vec4(
        p.x / globals.viewport.x * 2.0 - 1.0,
        1.0 - p.y / globals.viewport.y * 2.0,
        0.0,
        1.0,
    );
    out.px = p;
    out.outline = i.outline;
    out.glow = i.glow;
    out.params = i.params;
    return out;
}

fn halo(in: Out) -> vec4<f32> {
    // Target pixels per logical pixel, from how far the logical position moves a target pixel.
    let per = 1.0 / max(length(vec2(dpdx(in.px.x), dpdy(in.px.y))) / sqrt(2.0), 1e-6);
    let n = textureLoad(nearest, vec2<i32>(in.position.xy), 0);
    if n.w < 0.5 || abs(n.z - in.params.x) > 0.5 {
        return vec4(0.0);
    }
    let away = length(n.xy);
    if away < 0.5 {
        return vec4(0.0);
    }
    // From the silhouette's edge, half a texel short of its nearest texel's centre.
    let edge = (away - 0.5) / per;
    let line = select(0.0, clamp(in.params.y + 0.5 - edge, 0.0, 1.0), in.params.y > 0.0);
    let fade = select(0.0, clamp(1.0 - edge / max(in.params.z, 1e-4), 0.0, 1.0), in.params.z > 0.0);
    let glow = in.glow.rgb * fade * fade;
    let a = in.outline.a * line;
    return vec4(in.outline.rgb * line + glow * (1.0 - a), a);
}

@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    return halo(in);
}

struct WithVelocity {
    @location(0) color: vec4<f32>,
    @location(1) velocity: vec4<f32>,
};

@fragment fn fs_velocity(in: Out) -> WithVelocity {
    var out: WithVelocity;
    out.color = halo(in);
    out.velocity = vec4(0.0);
    return out;
}
"#;

const GI_DIRECTION_FS: &str = r#"
struct GiDirection {
    rect: vec4<f32>,
    size: vec2<f32>,
    spacing: f32,
    block: f32,
    probes: vec2<f32>,
    offset: vec2<f32>,
    elevation: vec2<f32>,
    unused: vec2<f32>,
    // The screen-to-domain UV map's linear part, two columns (3b-C step 5): `rect.zw` on the
    // diagonal when level.
    linear: vec4<f32>,
};
@group(3) @binding(0) var dir_cascade: texture_2d<f32>;
@group(3) @binding(1) var dir_field: texture_2d<f32>;
@group(3) @binding(2) var dir_transmittance: texture_2d<f32>;
@group(3) @binding(3) var<uniform> dir: GiDirection;

fn dir_blocked(p: vec2<i32>) -> bool {
    let t = textureLoad(dir_transmittance, p, 0);
    return 1.0 - (t.r + t.g + t.b) / 3.0 >= 0.5;
}

fn dir_depth(p: vec2<i32>, size: vec2<i32>) -> f32 {
    return textureLoad(dir_field, clamp(p, vec2(0), size - 1), 0).r;
}

// Where a pixel in an occluder walks out to, or a negative position if it doesn't.
fn dir_walk(start: vec2<i32>, size: vec2<i32>) -> vec2<f32> {
    var p = start;
    var q = vec2<f32>(p) + 0.5;
    for (var k = 0; k < 8; k++) {
        var n = vec2(
            dir_depth(p + vec2(1, 0), size) - dir_depth(p - vec2(1, 0), size),
            dir_depth(p + vec2(0, 1), size) - dir_depth(p - vec2(0, 1), size),
        );
        let g = length(n);
        if g > 0.0 {
            n /= g;
        } else {
            n = vec2(1.0, 0.0);
        }
        q += n * (max(-dir_depth(p, size), 0.0) + 0.5);
        p = vec2<i32>(floor(q));
        if p.x < 0 || p.y < 0 || p.x >= size.x || p.y >= size.y {
            return vec2(-1.0);
        }
        if !dir_blocked(p) {
            return q;
        }
    }
    return vec2(-1.0);
}

// The art's response to light from `d`: Lambert for normal art, the half-axis rule for six-way art.
fn dir_response(n: vec3<f32>, d: vec3<f32>, normal_art: bool) -> f32 {
    if normal_art {
        return max(dot(n, d), 0.0);
    }
    return dot(max(n, vec3(0.0)), max(d, vec3(0.0))) + dot(max(-n, vec3(0.0)), max(-d, vec3(0.0)));
}


// How much light from `toward` (in the screen's axes, y down) reaches a texel of art at height
// `here`, by walking 8 steps across the height map toward it (`DECISIONS.md`, "3b-GI M7, height
// self-shadowing"): 1 clear, 0 behind taller art, with a soft edge.
fn dir_shadow(uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, here: f32, toward: vec2<f32>) -> f32 {
    if dir.elevation.x <= 0.0 {
        return 1.0;
    }
    let tall = dir.unused.x * f32(textureDimensions(light_u).x) / (length(dir.linear.xy) * dir.size.x);
    let rise = dir.elevation.y / dir.elevation.x / tall;
    if rise <= 0.0 {
        return 0.0;
    }
    let reach = (1.0 - here) / rise;
    let across = toward.x * dx + toward.y * dy;
    var over = 0.0;
    for (var i = 1; i <= 8; i++) {
        let s = reach * f32(i) / 8.0;
        let sample = textureSampleGrad(map_a, page_sampler, uv + across * s, dx, dy);
        if sample.a < 0.5 {
            break;
        }
        over = max(over, sample.b - (here + s * rise));
    }
    return 1.0 - smoothstep(0.0, 2.0 / tall, over);
}

// This pixel's light as a ratio to flat, per colour, and (`docs/spec/glints.md`) the mean of
// each direction's highlight at `sharpness` weighted by its light (0 for no gloss). With no
// direction known, 1 and no highlight. With a height map, each of 4 sectors of direction has its
// own shadow, from its light's mean direction, over both.
struct GiDirected {
    ratio: vec3<f32>,
    glint: vec3<f32>,
};

fn gi_directed(
    position: vec4<f32>,
    n: vec3<f32>,
    normal_art: bool,
    has_height: bool,
    art_uv: vec2<f32>,
    dx: vec2<f32>,
    dy: vec2<f32>,
    here_height: f32,
    sharpness: f32,
) -> GiDirected {
    let none = GiDirected(vec3(1.0), vec3(0.0));
    let size = vec2<i32>(dir.size);
    let screen_uv = position.xy / vec2<f32>(textureDimensions(light_u));
    let uv = dir.rect.xy + mat2x2<f32>(dir.linear.xy, dir.linear.zw) * screen_uv;
    var q = uv * dir.size;
    let here = vec2<i32>(floor(q));
    if here.x < 0 || here.y < 0 || here.x >= size.x || here.y >= size.y {
        return none;
    }
    if dir_blocked(here) {
        q = dir_walk(here, size);
        if q.x < 0.0 {
            return none;
        }
    }
    let g = (q + dir.offset) / dir.spacing - 0.5;
    let at = vec2<i32>(floor(g));
    let f = g - floor(g);
    let probes = vec2<i32>(dir.probes);
    let b = i32(dir.block);
    var weights = vec4(0.0);
    var places: array<vec2<i32>, 4>;
    var kept = 0.0;
    for (var k = 0; k < 4; k++) {
        let o = vec2(k % 2, k / 2);
        let probe = clamp(at + o, vec2(0), probes - 1);
        places[k] = probe * b;
        let w = select(1.0 - f.x, f.x, o.x == 1) * select(1.0 - f.y, f.y, o.y == 1);
        let t = vec2<i32>(floor((vec2<f32>(probe) + 0.5) * dir.spacing - dir.offset));
        let inside = t.x >= 0 && t.y >= 0 && t.x < size.x && t.y < size.y && dir_blocked(t);
        if !inside {
            weights[k] = w;
            kept += w;
        }
    }
    if kept <= 0.0001 {
        return none;
    }
    // Sector by sector, with no arrays: indexing one by a loop's counter tripled this read's cost on
    // an Intel Arc, as arrays can sit in slow memory. A sector's light and direction are whole when
    // its own directions are, so its shadow applies then. Cascade 1 has 16 directions, 4 a sector.
    let count = b * b;
    let per = max(count / 4, 1);
    var total = vec3(0.0);
    var shaded = vec3(0.0);
    var glints = vec3(0.0);
    for (var s = 0; s < 4; s++) {
        var part = vec3(0.0);
        var shine = vec3(0.0);
        var toward = vec2(0.0);
        for (var i = 0; i < per; i++) {
            let j = s * per + i;
            if j >= count {
                break;
            }
            let angle = (f32(j) + 0.5) * 6.283185307179586 / f32(count);
            let d = vec3(
                dir.elevation.x * cos(angle),
                -dir.elevation.x * sin(angle),
                dir.elevation.y,
            );
            let texel = vec2(j % b, j / b);
            var light = vec3(0.0);
            for (var k = 0; k < 4; k++) {
                if weights[k] > 0.0 {
                    light += weights[k] * textureLoad(dir_cascade, places[k] + texel, 0).rgb;
                }
            }
            total += light;
            part += light * dir_response(n, d, normal_art);
            if sharpness > 0.0 {
                shine += light * highlight(n, d, sharpness);
            }
            if has_height {
                toward += (light.r + light.g + light.b) * vec2(cos(angle), sin(angle));
            }
        }
        var shadow = 1.0;
        if has_height {
            let size = length(toward);
            if size > 1e-6 {
                shadow = dir_shadow(art_uv, dx, dy, here_height, world_to_screen(toward / size));
            }
        }
        shaded += part * shadow;
        glints += shine * shadow;
    }
    let lit = total > vec3(1e-6);
    let ratio = select(vec3(1.0), shaded / max(total, vec3(1e-6)), lit);
    let glint = select(vec3(0.0), glints / max(total, vec3(1e-6)), lit);
    return GiDirected(ratio, glint);
}
"#;

/// Lighting ([`crate::light`]), appended to the sprite, mesh and text shaders: `light` is the
/// layer's ambient and the node's lit amount, and the group's light buffer (at the pass's
/// target size) holds the lights' sum, scaled by `globals.light`. Unlit, the color is returned
/// as it was.
const LIGHT_SHADER: &str = r#"
@group(2) @binding(0) var light_u: texture_2d<f32>;
@group(2) @binding(1) var light_c: texture_2d<f32>;
@group(2) @binding(2) var light_plus: texture_2d<f32>;
@group(2) @binding(3) var light_minus: texture_2d<f32>;

// The light buffers at a pixel, scaled: undirected light, the point lights' color and
// intensity, and their half-axis weights (the last three black outside six-way groups).
struct Lights {
    u: vec4<f32>,
    c: vec4<f32>,
    plus: vec4<f32>,
    minus: vec4<f32>,
};

fn lights_at(position: vec4<f32>) -> Lights {
    let p = vec2<i32>(position.xy);
    var l: Lights;
    l.u = textureLoad(light_u, min(p, vec2<i32>(textureDimensions(light_u)) - 1), 0) * globals.light;
    l.c = textureLoad(light_c, min(p, vec2<i32>(textureDimensions(light_c)) - 1), 0) * globals.light;
    l.plus = textureLoad(light_plus, min(p, vec2<i32>(textureDimensions(light_plus)) - 1), 0)
        * globals.light;
    l.minus = textureLoad(light_minus, min(p, vec2<i32>(textureDimensions(light_minus)) - 1), 0)
        * globals.light;
    return l;
}

// The layer's ambient, as much as this pixel sees the sky: the light target's alpha is what it
// doesn't see, 0 for 3b's lights (`DECISIONS.md`, "3b-GI M3, the read pass").
fn ambient_seen(ambient: vec3<f32>, l: Lights) -> vec3<f32> {
    return ambient * (1.0 - l.u.a);
}

fn lit(c: vec4<f32>, light: vec4<f32>, position: vec4<f32>) -> vec4<f32> {
    if light.w == 0.0 {
        return c;
    }
    let l = lights_at(position);
    let sum = ambient_seen(light.rgb, l) + l.u.rgb + l.c.rgb;
    return vec4(c.rgb * mix(vec3(1.0), sum, light.w), c.a);
}
"#;

/// The six-way light targets a light pass writes: undirected light, the point lights' color
/// and intensity, and their intensity along +x, +y, +z and -x, -y, -z (x right, y up, z toward
/// the viewer). Appended to the shaders with six-way light entry points.
const SIX_OUT_SHADER: &str = r#"
struct SixOut {
    @location(0) u: vec4<f32>,
    @location(1) c: vec4<f32>,
    @location(2) plus: vec4<f32>,
    @location(3) minus: vec4<f32>,
};

fn undirected(rgb: vec3<f32>) -> SixOut {
    var out: SixOut;
    out.u = vec4(rgb * globals.light, 0.0);
    out.c = vec4(0.0);
    out.plus = vec4(0.0);
    out.minus = vec4(0.0);
    return out;
}
"#;

/// Point and spot lights, added into the light buffer: each a quad over its radius, with
/// Karis's windowed inverse-square falloff over its core ([`crate::light::falloff`]) and a
/// spot's smooth edge between its cone's cosines ([`crate::light::cone_factor`]).
const POINT_LIGHT_SHADER: &str = r#"
struct Globals { viewport: vec2<f32>, ramp_rows: f32, light: f32, up: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> globals: Globals;

struct Instance {
    @location(0) at: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) cone: vec4<f32>,
};
struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) p: vec2<f32>,
    @location(1) at: vec4<f32>,
    @location(2) color: vec4<f32>,
    @location(3) cone: vec4<f32>,
};

@vertex fn vs(@builtin(vertex_index) v: u32, i: Instance) -> Out {
    let corner = vec2<f32>(f32(v & 1u), f32(v >> 1u));
    let p = i.at.xy + (corner * 2.0 - 1.0) * i.at.z;
    var out: Out;
    out.position = vec4(
        p.x / globals.viewport.x * 2.0 - 1.0,
        1.0 - p.y / globals.viewport.y * 2.0,
        0.0,
        1.0,
    );
    out.p = p;
    out.at = i.at;
    out.color = i.color;
    out.cone = i.cone;
    return out;
}

// The falloff and cone at this pixel.
fn strength(in: Out) -> f32 {
    let offset = in.p - in.at.xy;
    let d = length(offset);
    let q = d / in.at.z;
    let e = d / in.at.w;
    let w = clamp(1.0 - q * q * q * q, 0.0, 1.0);
    var f = w * w / (e * e + 1.0);
    if d > 0.0 {
        let c = dot(offset / d, in.cone.xy);
        if c <= in.cone.z {
            f = 0.0;
        } else if c < in.cone.w {
            f *= smoothstep(in.cone.z, in.cone.w, c);
        }
    }
    return f;
}

@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    let f = strength(in);
    return vec4(in.color.rgb * f * globals.light, 0.0);
}

// A light from another layer group, a depth gap (color.a, in the same units) off this group's plane
// (M11, D with depth; `DECISIONS.md`, "3b-GI M11"): 3b's falloff at the distance through the gap,
// √(r² + Δ²), as GI's light is fluence, light from every way (with the cosine onto the plane the
// layered reference's leaf read 4 times low). No cone; nothing in this group occludes it.
@fragment fn fs_depth(in: Out) -> @location(0) vec4<f32> {
    let r = length(in.p - in.at.xy);
    let gap = in.color.a;
    let d = sqrt(r * r + gap * gap);
    let q = d / in.at.z;
    let e = d / in.at.w;
    let w = clamp(1.0 - q * q * q * q, 0.0, 1.0);
    return vec4(in.color.rgb * (w * w / (e * e + 1.0)) * globals.light, 0.0);
}

// Into the six-way targets: the color and intensity, and the intensity along the half-axes of
// the direction to the light (its height, in color.a, toward the viewer).
@fragment fn fs_six(in: Out) -> SixOut {
    let f = strength(in) * globals.light;
    let to = vec3(in.at.x - in.p.x, in.p.y - in.at.y, in.color.a);
    let size = length(to);
    var l = vec3(0.0, 0.0, 1.0);
    if size > 0.0 {
        l = to / size;
    }
    var out: SixOut;
    out.u = vec4(0.0);
    out.c = vec4(in.color.rgb * f, f);
    out.plus = vec4(max(l, vec3(0.0)) * f, 0.0);
    out.minus = vec4(max(-l, vec3(0.0)) * f, 0.0);
    return out;
}
"#;

/// Rays: a shaft over the unit square (x along, y across), narrowing or widening from its
/// start to its end, soft at its sides, fading in over its first tenth and out as the square
/// of what is left, broken up by value noise scrolled along it. `fs` adds it over the scene
/// (premultiplied with alpha 0); `fs_light` adds it into the light buffer.
/// Particles (`docs/spec/particles.md`): one instance per emitter, six vertices per slot. The
/// vertex shader evaluates each slot's particle in closed form, as `particles::particle_at` does;
/// a slot between lives, or past the emitter's own, draws nothing.
const PARTICLE_SHADER: &str = r#"
struct Globals { viewport: vec2<f32>, ramp_rows: f32, light: f32, up: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> globals: Globals;
@group(1) @binding(0) var art: texture_2d<f32>;
@group(1) @binding(1) var art_sampler: sampler;
// Each instance's settings (`crate::batch::ParticleRow`): a row of texels, floats as their bits.
@group(3) @binding(0) var particle_rows: texture_2d<u32>;
// Simulated particles' state (`crate::simulation`): two texels a particle (place and velocity;
// age, life and generation), 4096 texels a row. A 1×1 stand-in where nothing is simulated.
@group(3) @binding(1) var sim_state: texture_2d<f32>;

// `crate::batch::EMITTER_TEXELS`.
const EMITTER_TEXELS: i32 = 13;

struct Instance {
    @location(0) linear: vec4<f32>,
    @location(1) offset: vec2<f32>,
    @location(2) ids: vec4<u32>,
    @location(3) uv: vec4<f32>,
    @location(4) light: vec4<f32>,
    @location(5) extra: vec4<f32>,
};

// One emitter's settings (`crate::batch::emitter_texels`); level 0 is the drawn emitter, the
// levels above its ancestors (`DECISIONS.md`, "3c step 3, sub-emitters").
struct Settings {
    timing: vec4<f32>,
    velocity: vec4<f32>,
    gravity: vec4<f32>,
    wobble: vec4<f32>,
    color0: vec4<f32>,
    color1: vec4<f32>,
    spawn: vec4<f32>,
    seed: u32,
    // Its plan (`crate::particles::Level`) and burst: 0 copies and trigger 0 for a rate emitter.
    copies: u32,
    trigger: u32,
    count: u32,
    inherit_velocity: f32,
    inherit_color: bool,
    // Its plane (`DECISIONS.md`, "3c step 4, collision and splats"): 0 none, 1 stop, 2 bounce.
    collide: u32,
    splat: f32,
    point: vec2<f32>,
    normal: vec2<f32>,
    restitution: f32,
    friction: f32,
    // Its ribbon: 0 none, 1 trail, 2 rope; a trail's points and seconds; its head and tail
    // widths, fade, and tile length (0 to stretch).
    ribbon: u32,
    points: u32,
    seconds: f32,
    width: vec2<f32>,
    fade: f32,
    tile: f32,
    // A one-shot window's start and duration (0 for none; `crate::particles::Window`).
    start: f32,
    duration: f32,
};

fn row_texel(row: u32, level: u32, k: i32) -> vec4<u32> {
    return textureLoad(particle_rows, vec2(i32(level) * EMITTER_TEXELS + k, i32(row)), 0);
}

fn settings_at(row: u32, level: u32) -> Settings {
    var s: Settings;
    s.timing = bitcast<vec4<f32>>(row_texel(row, level, 0));
    s.velocity = bitcast<vec4<f32>>(row_texel(row, level, 1));
    s.gravity = bitcast<vec4<f32>>(row_texel(row, level, 2));
    s.wobble = bitcast<vec4<f32>>(row_texel(row, level, 3));
    s.color0 = bitcast<vec4<f32>>(row_texel(row, level, 4));
    s.color1 = bitcast<vec4<f32>>(row_texel(row, level, 5));
    s.spawn = bitcast<vec4<f32>>(row_texel(row, level, 6));
    let plan = row_texel(row, level, 7);
    s.seed = plan.x;
    s.copies = plan.y;
    s.trigger = plan.z;
    s.count = plan.w;
    let burst = row_texel(row, level, 8);
    s.inherit_velocity = bitcast<f32>(burst.x);
    s.inherit_color = burst.y == 1u;
    s.collide = burst.z;
    s.splat = bitcast<f32>(burst.w);
    let plane = bitcast<vec4<f32>>(row_texel(row, level, 9));
    s.point = plane.xy;
    s.normal = plane.zw;
    let bounce = bitcast<vec4<f32>>(row_texel(row, level, 10));
    s.restitution = bounce.x;
    s.friction = bounce.y;
    // Its ribbon (`DECISIONS.md`, "3c step 5, ribbons, trails and smears").
    let ribbon = row_texel(row, level, 10);
    s.ribbon = ribbon.z;
    s.points = ribbon.w;
    let look = bitcast<vec4<f32>>(row_texel(row, level, 11));
    s.seconds = look.x;
    s.width = look.yz;
    s.fade = look.w;
    let texel12 = bitcast<vec4<f32>>(row_texel(row, level, 12));
    s.tile = texel12.x;
    s.start = texel12.y;
    s.duration = texel12.z;
    return s;
}

// A level's slots (the row keeps them as a float, exact up to the cap).
fn level_slots(row: u32, level: u32) -> u32 {
    return u32(bitcast<f32>(row_texel(row, level, 0).w));
}

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) light: vec4<f32>,
    @location(3) @interpolate(flat) flags: vec4<u32>,
    @location(4) uv: vec4<f32>,
    @location(5) gi: f32,
};

fn particle_hash(seed: u32, slot: u32, generation: u32, k: u32) -> u32 {
    var h = seed ^ (slot * 0x9e3779b9u) ^ (generation * 0x85ebca6bu);
    h = h ^ (k * 0xc2b2ae35u);
    h = h ^ (h >> 16u);
    h = h * 0x7feb352du;
    h = h ^ (h >> 15u);
    h = h * 0x846ca68bu;
    h = h ^ (h >> 16u);
    return h;
}

fn particle_random(seed: u32, slot: u32, generation: u32, k: u32) -> f32 {
    return f32(particle_hash(seed, slot, generation, k) >> 8u) / 16777216.0;
}

const TAU: f32 = 6.283185307179586;
// `crate::particles::MAX_DEPTH` and `LIFE_SEARCH`.
const MAX_DEPTH: u32 = 8u;
const LIFE_SEARCH: u32 = 10u;

// One life of a slot (`crate::particles` `Life`): when it began, its randomness keys, how long it
// lasts, and for a burst what its parent gave it.
struct Life {
    birth: f32,
    slot: u32,
    occurrence: i32,
    life: f32,
    // False for a hit burst's life whose parent never hit then: the slot is empty for it.
    present: bool,
    from_parent: bool,
    place: vec2<f32>,
    velocity: vec2<f32>,
    tint: vec4<f32>,
};

struct State {
    position: vec2<f32>,
    velocity: vec2<f32>,
    s: f32,
    size: f32,
    color: vec4<f32>,
    // Once stopped on its plane (`crate::particles::Splat`): along the plane, and its stretch.
    splat: bool,
    along: vec2<f32>,
    stretch: f32,
};

fn lifetime(e: Settings, slot: u32, occurrence: i32) -> f32 {
    let r0 = particle_random(e.seed, slot, bitcast<u32>(occurrence), 0u);
    return e.timing.y * (1.0 + e.timing.z * (2.0 * r0 - 1.0));
}

// `crate::particles::HIT_SLACK` and `HIT_STEPS`.
const HIT_SLACK: f32 = 0.001;
const HIT_STEPS: u32 = 24u;

// The distance from the plane `t` seconds in, with drag `k` above 0.
fn plane_distance(d0: f32, a: f32, b: f32, k: f32, t: f32) -> f32 {
    let f = (1.0 - exp(-k * t)) / k;
    return d0 + a * f + b * (t - f) / k;
}

// `crate::particles` `first_hit`: the first time in 0 to `horizon` that a distance `d0` (at
// least 0), moving `a` and accelerating `b` along the normal with drag `k`, reaches 0; or -1.
// FXC with optimization off (wgpu's debug builds on Direct3D 12 without DXC, so WARP in tests)
// aborts on this shader when the no-drag root is chosen by an if-else chain, so it is chosen with
// `select`, giving the same values (`DECISIONS.md`, "Track G, the modules' test runs: WARP and
// the Wasm runner"). The single exits here and in `hit_from`, `hit_age` and `across_of` clear
// FXC's uninitialized-result warnings; each bail-out is the exact negation of the old early
// return, NaNs included.
fn first_hit(d0: f32, a: f32, b: f32, k: f32, horizon: f32) -> f32 {
    var t = -1.0;
    let at_once = d0 <= 0.0 && (a < 0.0 || (a == 0.0 && b < 0.0));
    if at_once {
        t = 0.0;
    } else if k > 0.0 {
        // Where the slope turns, if it does (-1 for never).
        let ratio = b / (b - a * k);
        var turn = -1.0;
        if ratio > 0.0 && ratio < 1.0 {
            turn = -log(ratio) / k;
        }
        var lo = 0.0;
        var hi = horizon;
        var bracketed = true;
        if a < 0.0 {
            if turn >= 0.0 {
                hi = min(turn, horizon);
            }
        } else if b < 0.0 {
            if turn >= 0.0 {
                lo = turn;
            }
        } else {
            bracketed = false;
        }
        if bracketed && !(lo >= hi || plane_distance(d0, a, b, k, hi) > 0.0) {
            for (var i = 0u; i < HIT_STEPS; i++) {
                let mid = 0.5 * (lo + hi);
                if plane_distance(d0, a, b, k, mid) > 0.0 {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            t = hi;
        }
    } else {
        let half = 0.5 * b;
        if half == 0.0 {
            if !(a >= 0.0) {
                t = -d0 / a;
            }
        } else {
            let disc = a * a - 4.0 * half * d0;
            if !(disc < 0.0) {
                let root = sqrt(disc);
                let q = select(-0.5 * (a + root), -0.5 * (a - root), a < 0.0);
                let r1 = q / half;
                let r2 = select(-1.0, d0 / q, q != 0.0);
                // The positive root, the smaller if both are: in order, so the last that
                // holds wins.
                t = select(t, r2, r2 > 0.0);
                t = select(t, r1, r1 > 0.0);
                t = select(t, min(r1, r2), r1 > 0.0 && r2 > 0.0);
            }
        }
    }
    if !at_once && t > horizon {
        t = -1.0;
    }
    return t;
}

// `crate::particles` `launch`: where the particle is born and its initial velocity.
struct Launch {
    born: vec2<f32>,
    v0: vec2<f32>,
};

fn launch(e: Settings, l: Life) -> Launch {
    let seed = e.seed;
    let slot = l.slot;
    let generation = bitcast<u32>(l.occurrence);
    var born = vec2(0.0);
    if e.spawn.x > 1.5 {
        born = vec2(
            (particle_random(seed, slot, generation, 1u) - 0.5) * e.spawn.y,
            (particle_random(seed, slot, generation, 2u) - 0.5) * e.spawn.z,
        );
    } else if e.spawn.x > 0.5 {
        born = vec2((particle_random(seed, slot, generation, 1u) - 0.5) * e.spawn.y, 0.0);
    }
    let turn = e.velocity.z * (2.0 * particle_random(seed, slot, generation, 3u) - 1.0);
    let speed = 1.0 + e.velocity.w * (2.0 * particle_random(seed, slot, generation, 4u) - 1.0);
    let c = cos(turn);
    let sn = sin(turn);
    var v0 = vec2(e.velocity.x * c - e.velocity.y * sn, e.velocity.x * sn + e.velocity.y * c) * speed;
    if l.from_parent {
        born = l.place + born;
        v0 = v0 + l.velocity;
    }
    var out: Launch;
    out.born = born;
    out.v0 = v0;
    return out;
}

// `crate::particles` `motion`: free flight from `start` at `v0` for `age` seconds, no wobble.
struct Motion {
    position: vec2<f32>,
    velocity: vec2<f32>,
};

fn motion(e: Settings, start: vec2<f32>, v0: vec2<f32>, age: f32) -> Motion {
    let k = e.gravity.z;
    var f = age;
    var g_of = 0.5 * age * age;
    var decay = 1.0;
    if k > 0.0 {
        decay = exp(-k * age);
        f = (1.0 - decay) / k;
        g_of = (age - f) / k;
    }
    let g = e.gravity.xy;
    var out: Motion;
    out.position = start + v0 * f + g * g_of;
    out.velocity = v0 * decay + g * f;
    return out;
}

// `crate::particles` `hit_from`: the first hit of a flight within `horizon`, or -1.
fn hit_from(e: Settings, start: vec2<f32>, v0: vec2<f32>, horizon: f32) -> f32 {
    let d0 = dot(e.normal, start - e.point);
    var t = -1.0;
    if !(d0 < -HIT_SLACK) {
        t = first_hit(max(d0, 0.0), dot(e.normal, v0), dot(e.normal, e.gravity.xy), e.gravity.z, horizon);
    }
    return t;
}

// `crate::particles` `hit_age`: how far into life `l` its particle first hits, or -1.
fn hit_age(e: Settings, l: Life) -> f32 {
    var t = -1.0;
    if e.collide != 0u {
        let start = launch(e, l);
        t = hit_from(e, start.born, start.v0, l.life);
    }
    return t;
}

fn onto(e: Settings, p: vec2<f32>) -> vec2<f32> {
    return p - e.normal * dot(e.normal, p - e.point);
}

// `crate::particles` `state`: emitter `e`'s particle in life `l`, `age` seconds in.
fn particle_state(e: Settings, l: Life, age: f32) -> State {
    let seed = e.seed;
    let slot = l.slot;
    let generation = bitcast<u32>(l.occurrence);
    let start = launch(e, l);
    var out: State;
    out.splat = false;
    out.along = vec2(1.0, 0.0);
    out.stretch = 0.0;
    var t1 = -1.0;
    if e.collide != 0u {
        t1 = hit_from(e, start.born, start.v0, l.life);
    }
    if t1 >= 0.0 && age >= t1 {
        // `crate::particles` `after_hit`: pinned by a stop; a bounce flies on until its next hit.
        let n = e.normal;
        let m1 = motion(e, start.born, start.v0, t1);
        let p1 = onto(e, m1.position);
        var stop_at = p1;
        var stop_v = m1.velocity;
        var stops = true;
        if e.collide == 2u {
            let vn = dot(n, m1.velocity);
            let v2 = (m1.velocity - vn * n) * (1.0 - e.friction) - e.restitution * vn * n;
            let rest = age - t1;
            let t2 = first_hit(0.0, dot(n, v2), dot(n, e.gravity.xy), e.gravity.z, l.life - t1);
            if t2 >= 0.0 && rest >= t2 {
                let m2 = motion(e, p1, v2, t2);
                stop_at = onto(e, m2.position);
                stop_v = m2.velocity;
            } else {
                stops = false;
                let m = motion(e, p1, v2, rest);
                out.position = m.position;
                out.velocity = m.velocity;
            }
        }
        if stops {
            // `crate::particles` `stopped`: still, along its slide, stretched by its speed.
            out.position = stop_at;
            out.velocity = vec2(0.0);
            out.splat = true;
            let slide = stop_v - dot(n, stop_v) * n;
            let len = length(slide);
            out.along = vec2(-n.y, n.x);
            if len > 0.0 && len > 1e-4 * length(stop_v) {
                out.along = slide / len;
            }
            out.stretch = length(stop_v) * e.splat;
        }
    } else {
        let m = motion(e, start.born, start.v0, age);
        out.position = m.position;
        out.velocity = m.velocity;
        if e.wobble.x != 0.0 {
            let v0 = start.v0;
            let len = length(v0);
            var across = vec2(0.0, 1.0);
            if len > 1e-9 {
                across = vec2(-v0.y, v0.x) / len;
            }
            let phase = TAU * particle_random(seed, slot, generation, 5u);
            out.position = out.position + across * e.wobble.x * sin(TAU * e.wobble.y * age + phase);
        }
    }
    out.s = age / l.life;
    out.size = mix(e.wobble.z, e.wobble.w, out.s);
    out.color = mix(e.color0, e.color1, out.s);
    if l.from_parent {
        out.color = out.color * l.tint;
    }
    return out;
}

// `crate::particles` `life_of`, unrolled: the life `n` of the drawn emitter's slot, from the
// root's life down through each burst. `slots` holds each level's slot, `cs` which of its
// parent's lives in turn it covers.
fn leaf_life(
    row: u32,
    depth: u32,
    slots: array<u32, 9>,
    cs: array<i32, 9>,
    n: i32,
) -> Life {
    // Copied into variables, so they can be indexed at run time on every backend.
    var level_slot = slots;
    var level_c = cs;
    var occurrences: array<i32, 9>;
    occurrences[0] = n;
    for (var level = 0u; level < depth; level++) {
        let copies = i32(row_texel(row, level, 7).y);
        occurrences[level + 1u] = level_c[level] + copies * occurrences[level];
    }
    let root = settings_at(row, depth);
    let rate = root.timing.x;
    let period = f32(level_slots(row, depth)) / rate;
    let first = root.start + f32(level_slot[depth]) / rate;
    var l: Life;
    l.slot = level_slot[depth];
    l.occurrence = occurrences[depth];
    l.birth = first + f32(l.occurrence) * period;
    l.life = lifetime(root, l.slot, l.occurrence);
    // A windowed root's slot is born once (`crate::particles::Window`).
    l.present = root.duration <= 0.0 || l.occurrence == 0;
    l.from_parent = false;
    l.place = vec2(0.0);
    l.velocity = vec2(0.0);
    l.tint = vec4(1.0);
    var parent = root;
    for (var level = depth; level > 0u; level--) {
        let child = settings_at(row, level - 1u);
        var age = 0.0;
        var present = l.present;
        if child.trigger == 2u {
            age = l.life;
        } else if child.trigger == 3u {
            // A hit: where the parent first hits; none if it doesn't this life.
            var hit = -1.0;
            if l.present {
                hit = hit_age(parent, l);
            }
            if hit >= 0.0 {
                age = hit;
            } else {
                present = false;
            }
        }
        let then = particle_state(parent, l, age);
        var c: Life;
        c.birth = l.birth + age;
        c.slot = level_slot[level - 1u];
        c.occurrence = occurrences[level - 1u];
        c.life = lifetime(child, c.slot, c.occurrence);
        c.present = present;
        c.from_parent = true;
        c.place = then.position;
        c.velocity = then.velocity * child.inherit_velocity;
        c.tint = vec4(1.0);
        if child.inherit_color {
            c.tint = then.color;
        }
        l = c;
        parent = child;
    }
    return l;
}

// Floor division, as Rust's `div_euclid` for a positive modulus.
fn floor_div(a: i32, m: i32) -> i32 {
    let r = ((a % m) + m) % m;
    return (a - r) / m;
}

// `crate::particles` `find`: the life `slot` is in at `time` and how far in, if it holds a
// particle then.
struct Found {
    ok: bool,
    l: Life,
    age: f32,
};

fn find_life(row: u32, slot: u32, time: f32) -> Found {
    var out: Found;
    out.ok = false;
    out.age = 0.0;
    // Up the chain to the root's slot, and the residue its generations take for this slot's
    // lives.
    var depth = 0u;
    for (var level = 0u; level < MAX_DEPTH; level++) {
        if row_texel(row, level, 7).z == 0u {
            break;
        }
        depth = level + 1u;
    }
    var slots: array<u32, 9>;
    var cs: array<i32, 9>;
    slots[0] = slot;
    var s = slot;
    var residue = 0;
    var modulus = 1;
    for (var level = 0u; level < depth; level++) {
        let plan = row_texel(row, level, 7);
        let rest = s / plan.w;
        let parent_slots = level_slots(row, level + 1u);
        let c = rest / parent_slots;
        s = rest % parent_slots;
        cs[level] = i32(c);
        slots[level + 1u] = s;
        residue = i32(c) + i32(plan.y) * residue;
        modulus = modulus * i32(plan.y);
    }
    let root = settings_at(row, depth);
    let rate = root.timing.x;
    let period = f32(level_slots(row, depth)) / rate;
    let first = root.start + f32(s) / rate;
    let newest = floor((time - first) / period);
    var n = floor_div(i32(newest) - residue, modulus);
    // A windowed root lives only its first generation (`crate::particles::Window`).
    if root.duration > 0.0 {
        n = min(n, 0);
    }
    for (var step = 0u; step < LIFE_SEARCH; step++) {
        let l = leaf_life(row, depth, slots, cs, n);
        let age = time - l.birth;
        if age >= 0.0 {
            out.l = l;
            out.age = age;
            out.ok = l.present && age < l.life;
            return out;
        }
        n = n - 1;
    }
    return out;
}

// `crate::particles` `ribbon_point`: the particle's place and colour at `age`, the colour faded
// by `f` along the ribbon.
struct RibbonPoint {
    position: vec2<f32>,
    width: f32,
    color: vec4<f32>,
};

fn ribbon_point(e: Settings, l: Life, age: f32, f: f32) -> RibbonPoint {
    let st = particle_state(e, l, age);
    var out: RibbonPoint;
    out.position = st.position;
    out.width = mix(e.width.x, e.width.y, f);
    out.color = st.color * (1.0 - e.fade * f);
    return out;
}

// A node trail's stored point `k` (`crate::batch::TRAIL_POINT_TEXEL`): its place, f and u.
fn stored_point(row: u32, k: u32) -> vec4<f32> {
    return bitcast<vec4<f32>>(row_texel(row, 0u, EMITTER_TEXELS + i32(k)));
}

// A trail point's age: k of `points`, evenly back over `seconds`, none before birth.
fn trail_age(e: Settings, age: f32, k: u32) -> f32 {
    return max(age - e.seconds * f32(k) / f32(e.points - 1u), 0.0);
}

// The unit direction across a ribbon at a point whose path runs `along` (any length), or across
// x when it doesn't move.
fn across_of(along: vec2<f32>) -> vec2<f32> {
    let len = length(along);
    var across = vec2(0.0, 1.0);
    if len > 1e-6 {
        across = vec2(-along.y, along.x) / len;
    }
    return across;
}

@vertex fn vs(@builtin(vertex_index) v: u32, i: Instance) -> Out {
    var out: Out;
    // Off screen and empty unless the slot holds a particle.
    out.position = vec4(2.0, 2.0, 2.0, 1.0);
    out.local = vec2(0.0);
    out.color = vec4(0.0);
    out.light = vec4(0.0);
    out.flags = vec4(i.ids.z, i.ids.w, 0u, 0u);
    out.uv = i.uv;
    out.gi = 0.0;
    let row = i.ids.x;
    let e = settings_at(row, 0u);
    let time = i.extra.y;
    // A trail draws points − 1 quads a slot (`crate::particles::quads_per_slot`), as does a
    // node trail's one slot (`crate::batch::trail_instance`).
    var per_slot = 1u;
    if e.ribbon == 1u || e.ribbon == 3u {
        per_slot = max(e.points, 2u) - 1u;
    }
    let quad = v / 6u;
    let slot = quad / per_slot;
    let segment = quad % per_slot;
    let corner_index = v % 6u;
    if slot >= i.ids.y {
        return out;
    }
    // The particle cap (`crate::particles::kept`): past it, each emitter keeps the same share of
    // its slots, by each slot's own hash. Node trails are kept whole.
    let keep = 1.0 - globals.pad.x;
    if e.ribbon != 3u && keep < 1.0 && particle_random(e.seed, slot, 0u, 99u) >= keep {
        return out;
    }
    if e.ribbon == 3u {
        // A node trail (`crate::batch::trail_instance`): its points, stored in its row with their
        // f and u, joined as a particle trail's are, in its pass's space.
        let last = e.points - 1u;
        let pa = stored_point(row, segment);
        let pb = stored_point(row, segment + 1u);
        let before = stored_point(row, max(segment, 1u) - 1u).xy;
        let after = stored_point(row, min(segment + 2u, last)).xy;
        var across_a = across_of(before - pb.xy);
        if length(before - pb.xy) <= 1e-6 {
            across_a = across_of(pa.xy - pb.xy);
        }
        var across_b = across_of(pa.xy - after);
        if length(pa.xy - after) <= 1e-6 {
            across_b = across_a;
        }
        var corners = array<vec2<f32>, 6>(
            vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0),
            vec2(0.0, 1.0), vec2(1.0, 0.0), vec2(1.0, 1.0),
        );
        let corner = corners[corner_index];
        let side = corner.y - 0.5;
        var at = pa;
        var across = across_a;
        if corner.x > 0.5 {
            at = pb;
            across = across_b;
        }
        let local = at.xy + across * side * mix(e.width.x, e.width.y, at.z);
        out.color = e.color0 * (1.0 - e.fade * at.z);
        out.local = vec2(at.w, corner.y);
        out.flags.z = 1u;
        out.flags.w = select(0u, 1u, e.tile > 0.0);
        out.gi = e.spawn.w;
        let p = i.linear.xy * local.x + i.linear.zw * local.y + i.offset;
        out.position = vec4(
            p.x / globals.viewport.x * 2.0 - 1.0,
            1.0 - p.y / globals.viewport.y * 2.0,
            0.0,
            1.0,
        );
        out.light = i.light;
        return out;
    }
    // A simulated particle (`crate::simulation`; `DECISIONS.md`, "3c step 8, compute particles on
    // native"): its place, velocity, age and life from the state texture, two texels a particle
    // from its emitter's first row; its size and colour by age over life, as closed form's.
    var simulated = false;
    var sim_st: State;
    if i.extra.w > 0.5 {
        let y = i32(u32(i.extra.z) + slot / 2048u);
        let x = i32(2u * (slot % 2048u));
        let motion = textureLoad(sim_state, vec2(x, y), 0);
        let aged = textureLoad(sim_state, vec2(x + 1, y), 0);
        if aged.y <= 0.0 || aged.x >= aged.y {
            return out;
        }
        sim_st.position = motion.xy;
        sim_st.velocity = motion.zw;
        sim_st.s = aged.x / aged.y;
        sim_st.size = mix(e.wobble.z, e.wobble.w, sim_st.s);
        sim_st.color = mix(e.color0, e.color1, sim_st.s);
        sim_st.splat = false;
        sim_st.along = vec2(1.0, 0.0);
        sim_st.stretch = 0.0;
        simulated = true;
    }
    var found: Found;
    if !simulated {
        found = find_life(row, slot, time);
        if !found.ok {
            return out;
        }
    }
    let l = found.l;
    let age = found.age;
    var corners = array<vec2<f32>, 6>(
        vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0),
        vec2(0.0, 1.0), vec2(1.0, 0.0), vec2(1.0, 1.0),
    );
    let corner = corners[corner_index];
    var local = vec2(0.0);
    // A simulated emitter draws its particles as dots (ribbons are closed form's).
    if e.ribbon != 0u && !simulated {
        // `crate::particles::ribbon_in` (`DECISIONS.md`, "3c step 5, ribbons, trails and
        // smears"): this quad joins ribbon point a to point b; corner.x picks the end, corner.y
        // the side.
        var a: RibbonPoint;
        var b: RibbonPoint;
        var across_a = vec2(0.0, 1.0);
        var across_b = vec2(0.0, 1.0);
        var u_a = 0.0;
        var u_b = 0.0;
        if e.ribbon == 1u {
            // A trail: its points from the head back to one past b, for the distance along it
            // and each end's direction (from its neighbours, so quads meet at their joints).
            let last = e.points - 1u;
            let end = min(segment + 2u, last);
            var at: array<vec2<f32>, 16>;
            var distance = 0.0;
            for (var k = 0u; k <= end; k++) {
                at[k] = particle_state(e, l, trail_age(e, age, k)).position;
                if k > 0u && k <= segment + 1u {
                    distance = distance + length(at[k] - at[k - 1u]);
                }
                if k == segment {
                    u_a = distance;
                }
            }
            u_b = distance;
            let fa = f32(segment) / f32(last);
            let fb = f32(segment + 1u) / f32(last);
            a = ribbon_point(e, l, trail_age(e, age, segment), fa);
            b = ribbon_point(e, l, trail_age(e, age, segment + 1u), fb);
            let before = at[max(segment, 1u) - 1u];
            across_a = across_of(before - at[segment + 1u]);
            across_b = across_of(at[segment] - at[end]);
            if length(before - at[segment + 1u]) <= 1e-6 {
                across_a = across_of(at[segment] - at[segment + 1u]);
            }
            if length(at[segment] - at[end]) <= 1e-6 {
                across_b = across_a;
            }
            if e.tile > 0.0 {
                u_a = u_a / e.tile;
                u_b = u_b / e.tile;
            } else {
                u_a = fa;
                u_b = fb;
            }
        } else {
            // A rope: from this particle to the next born.
            var next = slot + 1u;
            var occurrence = l.occurrence;
            if e.trigger == 0u {
                if next >= i.ids.y {
                    next = 0u;
                    occurrence = occurrence + 1;
                }
            } else {
                let child = slot % e.count;
                if child + 1u >= e.count {
                    if e.count < 3u {
                        return out;
                    }
                    next = slot - child;
                }
            }
            let other = find_life(row, next, time);
            if !other.ok || other.l.occurrence != occurrence {
                return out;
            }
            let fa = age / l.life;
            let fb = other.age / other.l.life;
            a = ribbon_point(e, l, age, fa);
            b = ribbon_point(e, other.l, other.age, fb);
            across_a = across_of(b.position - a.position);
            across_b = across_a;
            if e.tile > 0.0 {
                u_b = max(floor(length(b.position - a.position) / e.tile + 0.5), 1.0);
            } else {
                u_a = fa;
                u_b = fb;
            }
        }
        let side = corner.y - 0.5;
        if corner.x < 0.5 {
            local = a.position + across_a * side * a.width;
            out.color = a.color;
            out.local = vec2(u_a, corner.y);
        } else {
            local = b.position + across_b * side * b.width;
            out.color = b.color;
            out.local = vec2(u_b, corner.y);
        }
        out.flags.z = 1u;
        out.flags.w = select(0u, 1u, e.tile > 0.0);
        out.gi = e.spawn.w;
    } else {
        var st = sim_st;
        if !simulated {
            st = particle_state(e, l, age);
        }
        let size = st.size;
        let velocity = st.velocity;
        // Its quad: along its motion when it streaks, stretched by speed × streak.
        var dir = vec2(1.0, 0.0);
        let moving = length(velocity);
        if e.gravity.w > 0.0 && moving > 1e-6 {
            dir = velocity / moving;
        }
        var along = size + moving * e.gravity.w;
        var across_size = size;
        // A splat lies along its plane, longer by its stretch and narrower to keep its area
        // (`crate::particles::Splat::extent`).
        if st.splat {
            dir = st.along;
            along = size + st.stretch;
            across_size = 0.0;
            if along > 0.0 {
                across_size = size * size / along;
            }
        }
        // At least the smallest drawn size (GI's inject pass), keeping its total.
        let scale = length(i.linear.xy);
        var gi_scale = 1.0;
        if i.extra.x > 0.0 && size * scale < i.extra.x && size > 0.0 {
            let grow = i.extra.x / (size * scale);
            along = along * grow;
            across_size = across_size * grow;
            gi_scale = 1.0 / (grow * grow);
        }
        let q = corner - vec2(0.5);
        let side = vec2(-dir.y, dir.x);
        local = st.position + dir * q.x * along + side * q.y * across_size;
        out.local = corner;
        out.color = st.color;
        out.gi = e.spawn.w * gi_scale;
    }
    let p = i.linear.xy * local.x + i.linear.zw * local.y + i.offset;
    out.position = vec4(
        p.x / globals.viewport.x * 2.0 - 1.0,
        1.0 - p.y / globals.viewport.y * 2.0,
        0.0,
        1.0,
    );
    out.light = i.light;
    return out;
}

// Its art's coverage and colour: a soft dot, or the sprite (premultiplied). A ribbon's dot is
// soft across it only; its sprite runs along it by u, once (clamped) or repeating.
fn particle_art(in: Out) -> vec4<f32> {
    var at = in.local;
    if in.flags.z == 1u {
        if in.flags.x == 0u {
            let d = in.local.y * 2.0 - 1.0;
            let a = clamp(1.0 - d * d, 0.0, 1.0);
            return vec4(a * a);
        }
        if in.flags.w == 1u {
            at.x = fract(at.x);
        } else {
            at.x = clamp(at.x, 0.0, 1.0);
        }
    } else if in.flags.x == 0u {
        let d = length(in.local * 2.0 - 1.0);
        let a = clamp(1.0 - d * d, 0.0, 1.0);
        return vec4(a * a);
    }
    return textureSampleLevel(art, art_sampler, mix(in.uv.xy, in.uv.zw, at), 0.0);
}

// Premultiplied: its colour × its art; a glow adds, its alpha 0.
fn particle_color(in: Out) -> vec4<f32> {
    let a = particle_art(in);
    var c = vec4(in.color.rgb * a.rgb, in.color.a * a.a);
    if in.flags.y == 1u {
        c.a = 0.0;
    }
    return c;
}

@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    return lit(particle_color(in), in.light, in.position);
}

@fragment fn fs_velocity(in: Out) -> WithVelocity {
    return with_velocity(lit(particle_color(in), in.light, in.position), vec2(0.0));
}
"#;
/// Glint sprites ([`crate::glint`], `docs/spec/glints.md`): each a square over the glint, its
/// shape ([`crate::glint::glint_shape`]) × its twinkled colour, lit by `lit` (the light where it
/// stands), added (alpha 0). They write no motion.
fn glint_shader() -> String {
    format!(
        r#"
struct Globals {{ viewport: vec2<f32>, ramp_rows: f32, light: f32, up: vec2<f32>, pad: vec2<f32> }};
@group(0) @binding(0) var<uniform> globals: Globals;

const GLINT_CORE: f32 = {core:?};
const GLINT_RAY: f32 = {ray:?};

struct Instance {{
    @location(0) linear: vec4<f32>,
    @location(1) offset: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) light: vec4<f32>,
}};
struct Out {{
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) color: vec4<f32>,
    @location(2) @interpolate(flat) light: vec4<f32>,
}};

@vertex fn vs(@builtin(vertex_index) v: u32, i: Instance) -> Out {{
    let corner = vec2<f32>(f32(v & 1u), f32(v >> 1u));
    let p = i.linear.xy * corner.x + i.linear.zw * corner.y + i.offset;
    var out: Out;
    out.position = vec4(p.x / globals.viewport.x * 2.0 - 1.0, 1.0 - p.y / globals.viewport.y * 2.0, 0.0, 1.0);
    out.local = corner * 2.0 - 1.0;
    out.color = i.color;
    out.light = i.light;
    return out;
}}

fn glint_ray(along: f32, across: f32) -> f32 {{
    let length = max(1.0 - abs(along), 0.0);
    let width = GLINT_RAY * length;
    if width <= 0.0 {{
        return 0.0;
    }}
    return length * length * smoothstep(0.0, 1.0, 1.0 - abs(across) / width);
}}

fn glint_shape(p: vec2<f32>) -> f32 {{
    let r2 = dot(p, p) / (GLINT_CORE * GLINT_CORE);
    let core = select(0.0, (1.0 - r2) * (1.0 - r2), r2 < 1.0);
    return max(core, max(glint_ray(p.x, p.y), glint_ray(p.y, p.x)));
}}

fn glint_color(in: Out) -> vec4<f32> {{
    let c = lit(vec4(in.color.rgb * glint_shape(in.local), 1.0), in.light, in.position);
    return vec4(c.rgb, 0.0);
}}

@fragment fn fs(in: Out) -> @location(0) vec4<f32> {{
    return glint_color(in);
}}

@fragment fn fs_velocity(in: Out) -> WithVelocity {{
    return with_velocity(glint_color(in), vec2(0.0));
}}
"#,
        core = crate::glint::GLINT_CORE as f32,
        ray = crate::glint::GLINT_RAY as f32,
    )
}

/// Glowing particles in GI's inject pass: what they add, scaled by their GI strength; they block
/// nothing.
const PARTICLE_GI_FS: &str = r#"
struct GiOut {
    @location(0) emission: vec4<f32>,
    @location(1) albedo: vec4<f32>,
    @location(2) transmittance: vec4<f32>,
};

fn particle_gi(in: Out) -> GiOut {
    var out: GiOut;
    out.emission = vec4(0.0);
    if in.flags.y == 1u {
        let a = particle_art(in);
        out.emission = vec4(in.color.rgb * a.rgb * in.gi * globals.light, 0.0);
    }
    out.albedo = vec4(0.0);
    out.transmittance = vec4(1.0);
    return out;
}

@fragment fn fs_gi(in: Out) -> GiOut {
    return particle_gi(in);
}

@fragment fn fs_gi_emission(in: Out) -> @location(0) vec4<f32> {
    return particle_gi(in).emission;
}

@fragment fn fs_gi_albedo(in: Out) -> @location(0) vec4<f32> {
    return particle_gi(in).albedo;
}

@fragment fn fs_gi_transmittance(in: Out) -> @location(0) vec4<f32> {
    return particle_gi(in).transmittance;
}

@fragment fn fs_gi_heights(in: Out) -> @location(0) vec4<f32> {
    return vec4(-1.0);
}
"#;
const RAY_SHADER: &str = r#"
struct Globals { viewport: vec2<f32>, ramp_rows: f32, light: f32, up: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> globals: Globals;

struct Instance {
    @location(0) linear: vec4<f32>,
    @location(1) offset: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) shape: vec4<f32>,
    @location(4) dust: vec4<f32>,
    @location(5) ambient: vec4<f32>,
};
struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) shape: vec4<f32>,
    @location(3) dust: vec4<f32>,
    // Where on its target, 0 to 1 from the top left.
    @location(4) target_uv: vec2<f32>,
    @location(5) ambient: vec4<f32>,
};

@vertex fn vs(@builtin(vertex_index) v: u32, i: Instance) -> Out {
    let corner = vec2<f32>(f32(v & 1u), f32(v >> 1u));
    let p = i.linear.xy * corner.x + i.linear.zw * corner.y + i.offset;
    var out: Out;
    out.position = vec4(
        p.x / globals.viewport.x * 2.0 - 1.0,
        1.0 - p.y / globals.viewport.y * 2.0,
        0.0,
        1.0,
    );
    out.target_uv = p / globals.viewport;
    out.ambient = i.ambient;
    out.local = corner;
    out.color = i.color;
    out.shape = i.shape;
    out.dust = i.dust;
    return out;
}

// 0 at or below lo, 1 at or above hi, smooth between (a hard step when they meet).
fn soft_step(lo: f32, hi: f32, x: f32) -> f32 {
    if x >= hi {
        return 1.0;
    }
    if x <= lo {
        return 0.0;
    }
    return smoothstep(lo, hi, x);
}

fn intensity(in: Out) -> f32 {
    let along = in.local.x;
    let across = abs(in.local.y * 2.0 - 1.0);
    let width = mix(in.shape.x, in.shape.y, along);
    let side = 1.0 - soft_step(width * (1.0 - in.shape.z), width, across);
    let rest = 1.0 - along;
    let fade = soft_step(0.0, 0.1, along) * rest * rest;
    let dust = value_noise(vec2(along * in.dust.x - in.dust.z, in.local.y * in.dust.y));
    return side * fade * mix(1.0, dust, in.shape.w);
}

@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    return vec4(in.color.rgb * intensity(in), 0.0);
}

@fragment fn fs_light(in: Out) -> @location(0) vec4<f32> {
    return vec4(in.color.rgb * intensity(in) * globals.light, 0.0);
}

@fragment fn fs_light_six(in: Out) -> SixOut {
    return undirected(in.color.rgb * intensity(in));
}

@fragment fn fs_velocity(in: Out) -> WithVelocity {
    return with_velocity(vec4(in.color.rgb * intensity(in), 0.0), vec2(0.0));
}
"#;

/// The velocity target beside a blurred group's color: each pixel's step motion times its
/// coverage, with its coverage as alpha, so blending it "over" lets the top item's motion win.
/// Appended to the item shaders.
const VELOCITY_SHADER: &str = r#"
struct WithVelocity {
    @location(0) color: vec4<f32>,
    @location(1) velocity: vec4<f32>,
};

fn with_velocity(color: vec4<f32>, velocity: vec2<f32>) -> WithVelocity {
    var out: WithVelocity;
    out.color = color;
    out.velocity = vec4(velocity * color.a, 0.0, color.a);
    return out;
}
"#;

/// The largest motion among a tile's pixels (`MOTION_TILE` a side), or among a tile and its
/// eight neighbours (`reach` 1): the velocity each pixel blurs along.
fn motion_max_fs(tile: u32, reach: i32) -> String {
    format!(
        r#"
@fragment fn fs(in: Out) -> @location(0) vec4<f32> {{
    let size = vec2<i32>(textureDimensions(source));
    let base = vec2<i32>(in.position.xy) * {tile};
    var best = vec2(0.0);
    for (var y = -{reach}; y < {tile} + {reach}; y++) {{
        for (var x = -{reach}; x < {tile} + {reach}; x++) {{
            let p = clamp(base + vec2(x, y), vec2(0), size - 1);
            let v = textureLoad(source, p, 0).rg;
            if dot(v, v) > dot(best, best) {{
                best = v;
            }}
        }}
    }}
    return vec4(best, 0.0, 0.0);
}}
"#
    )
}

/// The blur along each pixel's dilated motion: `2 × count + 1` equal taps from -0.5 to 0.5 of
/// `amount` (the shutter) times the motion, `step` the UV per viewport pixel. Still pixels copy
/// exactly.
const MOTION_BLUR_FS: &str = r#"
@group(2) @binding(0) var tiles: texture_2d<f32>;
@group(2) @binding(1) var tiles_sampler: sampler;

@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    let tile = vec2<i32>(in.position.xy) / TILE;
    let last = vec2<i32>(textureDimensions(tiles)) - 1;
    let v = textureLoad(tiles, min(tile, last), 0).rg * params.amount;
    if dot(v, v) < 1.0 / 4096.0 {
        return textureSampleLevel(source, source_sampler, in.uv, 0.0);
    }
    let n = i32(params.count);
    var sum = vec4(0.0);
    for (var i = -n; i <= n; i++) {
        let t = f32(i) / f32(2 * n);
        sum += textureSampleLevel(source, source_sampler, in.uv + v * t * params.step, 0.0);
    }
    return sum / f32(2 * n + 1);
}
"#;

/// The motion blur's parameters: the group's UV per viewport pixel, the samples and the
/// shutter.
fn motion_params(viewport: (f64, f64), samples: u32, shutter: f64) -> Vec<u8> {
    let mut values: Vec<f32> = ALL.to_vec();
    values.extend([
        1.0 / viewport.0 as f32,
        1.0 / viewport.1 as f32,
        samples as f32,
        shutter as f32,
    ]);
    values.resize((PARAMS_BYTES / 4) as usize, 0.0);
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// Value noise, appended to the ray and distortion shaders: an integer hash per cell, 0 to 1,
/// blended smoothly between cells.
const NOISE_SHADER: &str = r#"
fn cell_hash(cell: vec2<i32>) -> f32 {
    // WGSL needs the parentheses: Chrome's compiler rejects `*` mixed with `^` without them.
    var h = (bitcast<u32>(cell.x) * 0x8da6b343u) ^ (bitcast<u32>(cell.y) * 0xd8163841u);
    h = (h ^ (h >> 13u)) * 0x5bd1e995u;
    h = h ^ (h >> 15u);
    return f32(h & 0xffffu) / 65535.0;
}

fn value_noise(p: vec2<f32>) -> f32 {
    let cell = vec2<i32>(floor(p));
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = mix(cell_hash(cell), cell_hash(cell + vec2(1, 0)), u.x);
    let b = mix(cell_hash(cell + vec2(0, 1)), cell_hash(cell + vec2(1, 1)), u.x);
    return mix(a, b, u.y);
}
"#;

/// Distortions ([`crate::distortion`]), added into a group's offset buffer as viewport-pixel
/// offsets. `fs`: a haze (two channels of drifting value noise, faded over the outer fifth on
/// every side) or a ring (pushing outward from the quad's middle, a smoothstep of the distance
/// to its radius over half its width, in screen space so rotation doesn't turn it).
/// `fs_texture`: a texture's red and green as painted (encoded back to sRGB, unpremultiplied),
/// 128 neutral, times its alpha.
const DISTORTION_SHADER: &str = r#"
struct Globals { viewport: vec2<f32>, ramp_rows: f32, light: f32, up: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> globals: Globals;
@group(1) @binding(0) var page: texture_2d<f32>;
@group(1) @binding(1) var page_sampler: sampler;
@group(1) @binding(4) var<uniform> page_alpha: vec4<f32>;

fn page_color(uv: vec2<f32>) -> vec4<f32> {
    let c = textureSample(page, page_sampler, uv);
    return select(c, vec4(c.rgb * c.a, c.a), page_alpha.x > 0.5);
}

struct Instance {
    @location(0) linear: vec4<f32>,
    @location(1) offset: vec2<f32>,
    @location(2) uv: vec4<f32>,
    @location(3) params: vec4<f32>,
    @location(4) extra: vec4<f32>,
};
struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) params: vec4<f32>,
    @location(3) extra: vec4<f32>,
    @location(4) screen: vec2<f32>,
    @location(5) center: vec2<f32>,
    @location(6) half_side: f32,
};

@vertex fn vs(@builtin(vertex_index) v: u32, i: Instance) -> Out {
    let corner = vec2<f32>(f32(v & 1u), f32(v >> 1u));
    let p = i.linear.xy * corner.x + i.linear.zw * corner.y + i.offset;
    var out: Out;
    out.position = vec4(
        p.x / globals.viewport.x * 2.0 - 1.0,
        1.0 - p.y / globals.viewport.y * 2.0,
        0.0,
        1.0,
    );
    out.local = corner;
    out.uv = mix(i.uv.xy, i.uv.zw, corner);
    out.params = i.params;
    out.extra = i.extra;
    out.screen = p;
    out.center = (i.linear.xy + i.linear.zw) * 0.5 + i.offset;
    out.half_side = length(i.linear.xy) * 0.5;
    return out;
}

fn fade(x: f32) -> f32 {
    let t = clamp(x / 0.2, 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    let strength = in.params.y;
    if in.params.x > 1.5 {
        let to = in.screen - in.center;
        let distance = length(to);
        if distance == 0.0 {
            return vec4(0.0);
        }
        let d = distance / in.half_side;
        let s = clamp(1.0 - abs(d - in.params.z) / (in.params.w * 0.5), 0.0, 1.0);
        let amount = strength * s * s * (3.0 - 2.0 * s);
        return vec4(to / distance * amount, 0.0, 0.0);
    }
    let cells = in.local * in.params.zw - vec2(in.extra.x, 0.0);
    let n = vec2(value_noise(cells), value_noise(cells + vec2(31.7, 17.3)));
    let edges = fade(min(in.local.x, 1.0 - in.local.x)) * fade(min(in.local.y, 1.0 - in.local.y));
    return vec4((n * 2.0 - 1.0) * strength * edges, 0.0, 0.0);
}

fn encode(c: vec3<f32>) -> vec3<f32> {
    let low = c * 12.92;
    let high = 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055;
    return select(high, low, c <= vec3(0.0031308));
}

@fragment fn fs_texture(in: Out) -> @location(0) vec4<f32> {
    let c = page_color(in.uv);
    let painted = encode(clamp(c.rgb / max(c.a, 0.00001), vec3(0.0), vec3(1.0)));
    let offset = (painted.rg * 255.0 - 128.0) / 127.0 * in.params.y * c.a;
    // Red along the world's x on screen, green along its up, so it turns with the world (3b-C
    // step 5; `distortion::texture_offset_on_screen`). Level, as painted.
    let up = globals.up;
    let turned = offset.x * vec2(up.y, -up.x) + offset.y * up;
    return vec4(turned, 0.0, 0.0);
}
"#;

/// Bends the scene so far through a group's offsets: `taps[0]` is the group's inside of its
/// guard band in its offset buffer, `step` the scene's UV per viewport pixel. Shifts under 1/64
/// of a pixel are ignored, so undistorted pixels copy exactly.
const DISTORT_FS: &str = r#"
@group(2) @binding(0) var offsets: texture_2d<f32>;
@group(2) @binding(1) var offsets_sampler: sampler;

@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    let r = params.taps[0];
    let o = textureSampleLevel(offsets, offsets_sampler, r.xy + in.uv * r.zw, 0.0).rg;
    var uv = in.uv;
    if length(o) >= 1.0 / 64.0 {
        uv = in.uv + o * params.step;
    }
    return textureSampleLevel(source, source_sampler, uv, 0.0);
}
"#;

/// The distortion apply pass's parameters: the scene's UV per viewport pixel, and the group's
/// rectangle in its offset buffer.
fn distort_params(viewport: (f64, f64), rect: [f32; 4]) -> Vec<u8> {
    let mut values: Vec<f32> = ALL.to_vec();
    values.extend([1.0 / viewport.0 as f32, 1.0 / viewport.1 as f32, 0.0, 0.0]);
    values.extend(rect);
    values.resize((PARAMS_BYTES / 4) as usize, 0.0);
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// Water (`docs/spec/water.md`): its instance's attributes, a strip over its quad, and the
/// ripples in closed form as [`crate::water::ripple_offset`] computes them, carried to viewport
/// pixels by the node's linear part. `fs_ripples` writes them into the group's ripple buffer.
/// Positions are in the group's viewport (its guard band's margin included).
fn water_shader() -> String {
    format!(
        r#"
const RIPPLE_DEPTH: f32 = {depth:?};

struct WaterInstance {{
    @location(0) linear: vec4<f32>,
    @location(1) offset: vec2<f32>,
    @location(2) wave0: vec4<f32>,
    @location(3) wave1: vec4<f32>,
    @location(4) wave2: vec4<f32>,
    @location(5) node: vec4<f32>,
    @location(6) look: vec4<f32>,
    @location(7) tint: vec4<f32>,
    @location(8) size: vec4<f32>,
}};
struct WaterOut {{
    @builtin(position) position: vec4<f32>,
    // The water's space: across, and depth below the line.
    @location(0) local: vec2<f32>,
    // Where it is, and the point on the mirror line straight up the water from it, in the pass's
    // logical pixels.
    @location(1) screen: vec2<f32>,
    @location(2) edge: vec2<f32>,
    @location(3) @interpolate(flat) wave0: vec4<f32>,
    @location(4) @interpolate(flat) wave1: vec4<f32>,
    @location(5) @interpolate(flat) wave2: vec4<f32>,
    @location(6) @interpolate(flat) node: vec4<f32>,
    @location(7) @interpolate(flat) look: vec4<f32>,
    @location(8) @interpolate(flat) tint: vec4<f32>,
    // Down the water on screen, a unit vector: (0, 1) level, turned with the view (3b-C step 5).
    @location(9) @interpolate(flat) down: vec2<f32>,
}};

// `q` moved back onto the mirror line through `edge` wherever it falls below it (down `down`).
fn above_line(q: vec2<f32>, edge: vec2<f32>, down: vec2<f32>) -> vec2<f32> {{
    return q - down * max(dot(q - edge, down), 0.0);
}}

// Whether a mirrored point's scene UV `at` has nothing to read: above the scene when level, off
// any side when turned.
fn off_scene(at: vec2<f32>, down: vec2<f32>) -> bool {{
    let off = any(at < vec2(0.0)) || any(at > vec2(1.0));
    return at.y < 0.0 || (down.x != 0.0 && off);
}}

// The strip's corner `v` at `p`, the pass's logical pixel `p` maps to clip space by `viewport`.
fn water_out(v: u32, i: WaterInstance, shift: vec2<f32>, viewport: vec2<f32>) -> WaterOut {{
    let corner = vec2<f32>(f32(v & 1u), f32(v >> 1u));
    let p = i.linear.xy * corner.x + i.linear.zw * corner.y + i.offset - shift;
    var out: WaterOut;
    out.position = vec4(p.x / viewport.x * 2.0 - 1.0, 1.0 - p.y / viewport.y * 2.0, 0.0, 1.0);
    out.local = corner * i.size.xy;
    out.screen = p;
    // The top edge's point straight up the quad from this one; the mirror is across it.
    out.edge = p - i.linear.zw * corner.y;
    let along = length(i.linear.zw);
    out.down = select(vec2(0.0, 1.0), i.linear.zw / along, along > 0.0);
    out.wave0 = i.wave0;
    out.wave1 = i.wave1;
    out.wave2 = i.wave2;
    out.node = i.node;
    out.look = i.look;
    out.tint = i.tint;
    return out;
}}

fn wave(w: vec4<f32>, local: vec2<f32>) -> vec2<f32> {{
    let theta = w.x * local.x - w.y + RIPPLE_DEPTH * w.x * local.y;
    return vec2(0.5 * w.z * cos(theta), w.z * sin(theta));
}}

// The ripples' offset in the pass's pixels: the waves, faded in below the line.
fn ripples(in: WaterOut) -> vec2<f32> {{
    if in.look.w <= 0.0 {{
        return vec2(0.0);
    }}
    let edge = smoothstep(0.0, 1.0, in.local.y / in.look.w);
    let d = (wave(in.wave0, in.local) + wave(in.wave1, in.local) + wave(in.wave2, in.local)) * edge;
    return in.node.xy * d.x + in.node.zw * d.y;
}}
"#,
        depth = crate::water::RIPPLE_DEPTH as f32,
    )
}

/// A group's water into its ripple buffer, through the group's globals.
const RIPPLES_SHADER: &str = r#"
struct Globals { viewport: vec2<f32>, ramp_rows: f32, light: f32, up: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> globals: Globals;

@vertex fn vs(@builtin(vertex_index) v: u32, i: WaterInstance) -> WaterOut {
    return water_out(v, i, vec2(0.0), globals.viewport);
}

@fragment fn fs(in: WaterOut) -> @location(0) vec4<f32> {
    return vec4(ripples(in), 0.0, 0.0);
}
"#;

/// The largest gloss blur, in viewport pixels. My choice: past it the eight taps spread too
/// thin to read as blur.
pub const WATER_MAX_BLUR: f32 = 24.0;

/// A group's water mirrored over the scene ([`crate::water::shade`]): the scene so far before the
/// water's refraction (`source`), mirrored about each pixel's line and bent by the ripple buffer,
/// gloss-blurred by eight taps around it plus its middle, faded with depth and tinted, drawn
/// "over" the refracted scene with the reflectance as its alpha. A source above the screen
/// reflects nothing. `params.step` is the scene's UV per viewport pixel, `taps[0]` the group's
/// inside of its guard band in its ripple buffer, `taps[1].xy` its margin, in logical pixels.
fn water_mirror_shader() -> String {
    format!(
        r#"
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;

struct Params {{
    rect: vec4<f32>,
    step: vec2<f32>,
    count: f32,
    amount: f32,
    taps: array<vec4<f32>, 9>,
}};
@group(1) @binding(0) var<uniform> params: Params;
@group(2) @binding(0) var ripple_buffer: texture_2d<f32>;
@group(2) @binding(1) var ripple_sampler: sampler;

const MAX_BLUR: f32 = {max_blur:?};

@vertex fn vs(@builtin(vertex_index) v: u32, i: WaterInstance) -> WaterOut {{
    return water_out(v, i, params.taps[1].xy, 1.0 / params.step);
}}

@fragment fn fs(in: WaterOut) -> @location(0) vec4<f32> {{
    let uv = in.screen * params.step;
    let r = params.taps[0];
    let o = textureSampleLevel(ripple_buffer, ripple_sampler, r.xy + uv * r.zw, 0.0).rg;
    // Across the line through `edge`, bent by the ripples, never below the line.
    let mirrored = above_line(2.0 * in.edge - in.screen + o, in.edge, in.down);
    let at = mirrored * params.step;
    if off_scene(at, in.down) {{
        return vec4(0.0);
    }}
    var c = textureSampleLevel(source, source_sampler, at, 0.0);
    let blur = min(in.look.z * in.local.y, MAX_BLUR);
    if blur >= 0.5 {{
        for (var k = 0; k < 8; k++) {{
            let angle = f32(k) * 0.78539816;
            let p = above_line(mirrored + vec2(cos(angle), sin(angle)) * blur, in.edge, in.down);
            c += textureSampleLevel(source, source_sampler, max(p * params.step, vec2(0.0)), 0.0);
        }}
        c = c / 9.0;
    }}
    let w = in.look.x * exp(-in.local.y * in.look.y);
    return vec4(c.rgb * in.tint.rgb * w, w);
}}
"#,
        max_blur = WATER_MAX_BLUR,
    )
}

/// Water's mirrored emission in GI (`DECISIONS.md`, "Water reflections and refraction"; step 3 of
/// `docs/spec/water.md`): over each water quad in the domain's texels, the emission (`source`, a
/// copy taken after the inject pass) mirrored about its line, times the reflectance (strength
/// faded with depth) and the tint, added to emission's colour; alpha, K2's marks, is left as it
/// is. No ripples or gloss in GI. `params.step` is a texel's UV.
const GI_WATER_SHADER: &str = r#"
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;

struct Params {
    rect: vec4<f32>,
    step: vec2<f32>,
    count: f32,
    amount: f32,
    taps: array<vec4<f32>, 9>,
};
@group(1) @binding(0) var<uniform> params: Params;

@vertex fn vs(@builtin(vertex_index) v: u32, i: WaterInstance) -> WaterOut {
    return water_out(v, i, vec2(0.0), 1.0 / params.step);
}

@fragment fn fs(in: WaterOut) -> @location(0) vec4<f32> {
    let mirrored = 2.0 * in.edge - in.screen;
    if off_scene(mirrored * params.step, in.down) {
        return vec4(0.0);
    }
    let e = textureSampleLevel(source, source_sampler, mirrored * params.step, 0.0).rgb;
    let w = in.look.x * exp(-in.local.y * in.look.y);
    return vec4(e * in.tint.rgb * w, 0.0);
}
"#;

/// Light shafts (`docs/spec/shafts.md`), each pass over a half-size target in the scene's UV:
/// `fs_disc` draws a shaft's source disc ([`crate::shafts::shaft_disc`]) × its colour, cut by
/// the mask's coverage (`source`); `fs_blur` blurs the disc radially toward its centre
/// ([`crate::shafts::radial_shaft`]), added into the group's result; `fs_add` adds the result to
/// the scene. `taps[0]` is the centre and radius in UV, `taps[1]` the colour × strength,
/// `taps[2]` the reach and decay; `count` the taps.
const SHAFT_FS: &str = r#"
@fragment fn fs_disc(in: Out) -> @location(0) vec4<f32> {
    let d = (in.uv - params.taps[0].xy) / params.taps[0].zw;
    let d2 = dot(d, d);
    if d2 >= 1.0 {
        return vec4(0.0);
    }
    let cover = textureSampleLevel(source, source_sampler, in.uv, 0.0).a;
    return vec4(params.taps[1].rgb * (1.0 - d2) * (1.0 - d2) * (1.0 - cover), 0.0);
}

@fragment fn fs_blur(in: Out) -> @location(0) vec4<f32> {
    let reach = params.taps[2].x;
    let decay = params.taps[2].y;
    let n = max(i32(params.count), 1);
    let step = (in.uv - params.taps[0].xy) * reach / f32(n);
    var p = in.uv;
    var weight = 1.0;
    var sum = vec3(0.0);
    for (var k = 0; k < n; k++) {
        p -= step;
        sum += textureSampleLevel(source, source_sampler, p, 0.0).rgb * weight;
        weight *= decay;
    }
    return vec4(sum / f32(n), 0.0);
}

@fragment fn fs_add(in: Out) -> @location(0) vec4<f32> {
    return vec4(textureSampleLevel(source, source_sampler, in.uv, 0.0).rgb, 0.0);
}
"#;

/// A shaft's parameters for its disc and blur passes, in the scene's UV: its centre and radius,
/// its colour × strength, its reach and decay, and its taps.
fn shaft_params(
    center: (f64, f64),
    radius: (f64, f64),
    color: [f32; 3],
    reach: f64,
    decay: f64,
    taps: u32,
) -> Vec<u8> {
    let mut values: Vec<f32> = ALL.to_vec();
    values.extend([0.0, 0.0, taps as f32, 0.0]);
    values.extend([
        center.0 as f32,
        center.1 as f32,
        radius.0 as f32,
        radius.1 as f32,
    ]);
    values.extend([color[0], color[1], color[2], 0.0]);
    values.extend([reach as f32, decay as f32, 0.0, 0.0]);
    values.resize((PARAMS_BYTES / 4) as usize, 0.0);
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// A shaft in a frame: its layer, its settings, and its centre and radius in the scene's UV.
type ShaftAt = (i32, crate::shafts::Shaft, (f64, f64), (f64, f64));

/// A shaft group's coverage mask, which cuts its shafts.
const SHAFT_MASK_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The water mirror's parameters: the scene's UV per viewport pixel, the group's rectangle in
/// its ripple buffer, and its guard band's margin in logical pixels.
fn water_params(viewport: (f64, f64), rect: [f32; 4], margin: (f64, f64)) -> Vec<u8> {
    let mut values: Vec<f32> = ALL.to_vec();
    values.extend([1.0 / viewport.0 as f32, 1.0 / viewport.1 as f32, 0.0, 0.0]);
    values.extend(rect);
    values.extend([margin.0 as f32, margin.1 as f32, 0.0, 0.0]);
    values.resize((PARAMS_BYTES / 4) as usize, 0.0);
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// Distortion offset buffers: signed viewport-pixel offsets.
pub const OFFSET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;

/// Per-layer fog ([`crate::fog`]), appended to the sprite, mesh and text shaders after
/// [`LIGHT_SHADER`]: `fog` is the color and desaturation, `ramp` the two heights in logical
/// viewport pixels and the amounts there. Without fog the color is returned as it was. In a GI
/// group, fog that is also a medium (desaturation + 2) takes its color times the light GI gives
/// the pixel, plus the layer's ambient (M9; `DECISIONS.md`, "fog as a medium").
const FOG_SHADER: &str = r#"
// A node's hit flash (`DECISIONS.md`, "3c step 2, flash"): the finished, premultiplied colour
// mixed toward the flash colour (rgb, straight) by its amount (a), keeping its alpha.
fn flashed(c: vec4<f32>, flash: vec4<f32>) -> vec4<f32> {
    return vec4(mix(c.rgb, flash.rgb * c.a, flash.a), c.a);
}

fn fogged(
    c: vec4<f32>,
    fog: vec4<f32>,
    ramp: vec4<f32>,
    y: f32,
    light: vec4<f32>,
    position: vec4<f32>,
) -> vec4<f32> {
    if fog.w == 0.0 && ramp.z == 0.0 && ramp.w == 0.0 {
        return c;
    }
    let gi_lit = fog.w >= 2.0;
    let desaturate = fog.w - select(0.0, 2.0, gi_lit);
    var color = fog.rgb;
    if gi_lit {
        let l = lights_at(position);
        color *= ambient_seen(light.rgb, l) + l.u.rgb + l.c.rgb;
    }
    let span = ramp.y - ramp.x;
    var t = 0.0;
    if span != 0.0 {
        t = clamp((y - ramp.x) / span, 0.0, 1.0);
    }
    let amount = mix(ramp.z, ramp.w, t);
    // Rec. 709 luma of linear RGB.
    let grey = dot(c.rgb, vec3(0.2126, 0.7152, 0.0722));
    let rgb = mix(c.rgb, vec3(grey), desaturate);
    return vec4(mix(rgb, color * c.a, amount), c.a);
}
"#;

/// Each texel of a mip level is the average of the 2×2 texels above it, in linear light
/// (the sRGB format decodes on load and encodes on store) and premultiplied.
const MIP_SHADER: &str = r#"
@group(0) @binding(0) var source: texture_2d<f32>;

@vertex fn vs(@builtin(vertex_index) v: u32) -> @builtin(position) vec4<f32> {
    // One triangle covering the target.
    let p = vec2<f32>(f32((v << 1u) & 2u), f32(v & 2u));
    return vec4(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment fn fs(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let c = vec2<i32>(p.xy) * 2;
    let sum = textureLoad(source, c, 0) + textureLoad(source, c + vec2(1, 0), 0)
        + textureLoad(source, c + vec2(0, 1), 0) + textureLoad(source, c + vec2(1, 1), 0);
    return sum * 0.25;
}
"#;

/// A cascade level's colour transmittance in a tinted domain (M9): 0 to 1, so 8 bits.
const GI_THROUGH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Halo masks and jump floods ([`crate::halo`]): ids and offsets exact in half floats.
const HALO_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// One triangle over the whole pass, reading the part of an offscreen target given by the
/// parameters' `rect` (UV origin and size: all of it, or a group's inside of its guard band).
const OFFSCREEN_SHADER: &str = r#"
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;

struct Params {
    rect: vec4<f32>,
    step: vec2<f32>,
    count: f32,
    amount: f32,
    taps: array<vec4<f32>, 9>,
};
@group(1) @binding(0) var<uniform> params: Params;

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex fn vs(@builtin(vertex_index) v: u32) -> Out {
    // One triangle covering the target.
    let p = vec2<f32>(f32((v << 1u) & 2u), f32(v & 2u));
    var out: Out;
    out.position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
    out.uv = params.rect.xy + vec2(p.x, 1.0 - p.y) * params.rect.zw;
    return out;
}
"#;

/// The offscreen vertex mapping, with the UV map's linear part taken whole from `taps[8]` (its two
/// columns) rather than as `rect.zw`'s scale: for passes that read GI's world-aligned domain
/// through a turned view (3b-C step 5). Level, `taps[8]` is the scale on the diagonal.
fn turned_offscreen() -> String {
    let level = "out.uv = params.rect.xy + vec2(p.x, 1.0 - p.y) * params.rect.zw;";
    let turned = "out.uv = params.rect.xy
        + mat2x2<f32>(params.taps[8].xy, params.taps[8].zw) * vec2(p.x, 1.0 - p.y);";
    assert!(
        OFFSCREEN_SHADER.contains(level),
        "the offscreen mapping moved"
    );
    OFFSCREEN_SHADER.replace(level, turned)
}

/// The overdraw view's count target: each drawn fragment adds 1/32 ([`COUNT_FS`]), so 8 bits
/// count to 32.
pub const COUNT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The overdraw view's item entry point: a fragment counted, whatever it draws.
const COUNT_FS: &str = r#"
@fragment fn fs_count() -> @location(0) vec4<f32> {
    return vec4<f32>(1.0 / 32.0);
}
"#;

/// Colors the count target's layers by [`HEAT_STOPS`] (linear, blended between stops), as
/// [`crate::coverage::heat`] does.
fn heat_fs() -> String {
    let mut body = String::new();
    for pair in HEAT_STOPS.windows(2) {
        let ((lo, a), (hi, z)) = (pair[0], pair[1]);
        body += &format!(
            "    if n >= {lo}.0 {{ c = mix(vec3<f32>({:?}, {:?}, {:?}), vec3<f32>({:?}, {:?}, {:?}), clamp((n - {lo}.0) / {}.0, 0.0, 1.0)); }}\n",
            a[0],
            a[1],
            a[2],
            z[0],
            z[1],
            z[2],
            hi - lo
        );
    }
    format!(
        r#"
@fragment fn fs(in: Out) -> @location(0) vec4<f32> {{
    let count = textureLoad(source, vec2<i32>(in.position.xy), 0).r;
    let n = min(round(count * 32.0), 32.0);
    var c = vec3<f32>(0.0);
{body}    return vec4<f32>(c, 1.0);
}}
"#
    )
}

/// Draws the target as it is, sampled linearly (upscaling smaller group targets):
/// premultiplied.
const COMPOSITE_FS: &str = r#"
@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    return textureSample(source, source_sampler, in.uv);
}
"#;

/// One direction of a separable Gaussian: the center tap, then each `(offset, weight)` tap on
/// both sides, `step` apart in UV per texel.
const BLUR_FS: &str = r#"
@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    var sum = textureSampleLevel(source, source_sampler, in.uv, 0.0) * params.taps[0].y;
    for (var i = 1u; i < u32(params.count); i++) {
        let o = params.step * params.taps[i].x;
        let pair = textureSampleLevel(source, source_sampler, in.uv + o, 0.0)
            + textureSampleLevel(source, source_sampler, in.uv - o, 0.0);
        sum += pair * params.taps[i].y;
    }
    return sum;
}
"#;

/// The scene composite with bloom: the group as it is into the scene, and its color times its
/// bloom amount (with its own alpha) into the bloom source.
const COMPOSITE_BLOOM_FS: &str = r#"
struct Both {
    @location(0) scene: vec4<f32>,
    @location(1) bloom: vec4<f32>,
};

@fragment fn fs(in: Out) -> Both {
    let c = textureSample(source, source_sampler, in.uv);
    var out: Both;
    out.scene = c;
    out.bloom = vec4(c.rgb * params.amount, c.a);
    return out;
}
"#;

/// What the bloom passes share: a tap `o` source texels from `uv` (plus the screen flash's light
/// in the first downsample's second tap, 0 in the others; `DECISIONS.md`, "3c step 2, flash"), Flick's soft threshold
/// ([`crate::bloom::prefilter`]) and the Karis weight ([`crate::bloom::karis_weight`]).
const BLOOM_COMMON: &str = r#"
fn bloom_tap(uv: vec2<f32>, o: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(source, source_sampler, uv + o * params.step, 0.0).rgb + params.taps[1].rgb;
}

fn soft_threshold(c: vec3<f32>) -> vec3<f32> {
    let threshold = params.taps[0].x;
    let knee = threshold * params.taps[0].y;
    let brightness = max(c.r, max(c.g, c.b));
    var s = clamp(brightness - threshold + knee, 0.0, 2.0 * knee);
    s = s * s / (4.0 * knee + 0.00001);
    let contribution = max(s, brightness - threshold) / max(brightness, 0.00001);
    return c * contribution;
}

fn karis(c: vec3<f32>) -> f32 {
    return 1.0 / (1.0 + dot(c, vec3(0.2126, 0.7152, 0.0722)));
}
"#;

/// The first downsample: the 13 taps soft-thresholded, in LearnOpenGL's five groups (the four
/// quadrants of the outer taps and the inner four), each weighted by its Karis weight.
const BLOOM_FIRST_FS: &str = r#"
@fragment fn fs(in: Out) -> @location(0) vec4<f32> {
    let a = soft_threshold(bloom_tap(in.uv, vec2(-2.0, -2.0)));
    let b = soft_threshold(bloom_tap(in.uv, vec2(0.0, -2.0)));
    let c = soft_threshold(bloom_tap(in.uv, vec2(2.0, -2.0)));
    let d = soft_threshold(bloom_tap(in.uv, vec2(-2.0, 0.0)));
    let e = soft_threshold(bloom_tap(in.uv, vec2(0.0, 0.0)));
    let f = soft_threshold(bloom_tap(in.uv, vec2(2.0, 0.0)));
    let g = soft_threshold(bloom_tap(in.uv, vec2(-2.0, 2.0)));
    let h = soft_threshold(bloom_tap(in.uv, vec2(0.0, 2.0)));
    let i = soft_threshold(bloom_tap(in.uv, vec2(2.0, 2.0)));
    let j = soft_threshold(bloom_tap(in.uv, vec2(-1.0, -1.0)));
    let k = soft_threshold(bloom_tap(in.uv, vec2(1.0, -1.0)));
    let l = soft_threshold(bloom_tap(in.uv, vec2(-1.0, 1.0)));
    let m = soft_threshold(bloom_tap(in.uv, vec2(1.0, 1.0)));
    let g0 = (a + b + d + e) * (0.125 / 4.0);
    let g1 = (b + c + e + f) * (0.125 / 4.0);
    let g2 = (d + e + g + h) * (0.125 / 4.0);
    let g3 = (e + f + h + i) * (0.125 / 4.0);
    let g4 = (j + k + l + m) * (0.5 / 4.0);
    let sum = g0 * karis(g0) + g1 * karis(g1) + g2 * karis(g2) + g3 * karis(g3) + g4 * karis(g4);
    return vec4(sum, 1.0);
}
"#;

/// The 13-tap downsample ([`DOWNSAMPLE_WEIGHTS`]).
fn bloom_down_fs() -> String {
    let taps: String = DOWNSAMPLE_WEIGHTS
        .iter()
        .map(|((x, y), w)| format!("    sum += bloom_tap(in.uv, vec2({x:?}, {y:?})) * {w:?};\n"))
        .collect();
    format!(
        "@fragment fn fs(in: Out) -> @location(0) vec4<f32> {{\n    var sum = vec3(0.0);\n{taps}    return vec4(sum, 1.0);\n}}\n"
    )
}

/// The 3×3 tent upsample ([`TENT_WEIGHTS`]), its offsets the radius (in texture coordinates)
/// apart; added into the next larger mip.
fn bloom_up_fs() -> String {
    let taps: String = TENT_WEIGHTS
        .iter()
        .map(|((x, y), w)| {
            format!(
                "    sum += textureSampleLevel(source, source_sampler, in.uv + vec2({x:?}, {y:?}) * params.taps[0].x, 0.0).rgb * {w:?};\n"
            )
        })
        .collect();
    format!(
        "@fragment fn fs(in: Out) -> @location(0) vec4<f32> {{\n    var sum = vec3(0.0);\n{taps}    return vec4(sum, 1.0);\n}}\n"
    )
}

/// The final pass ([`crate::finish`]): the scene plus the first bloom mip times the amount
/// (bloom's strength over its mips), times the exposure, tone mapped (Khronos PBR Neutral
/// without its offset), encoded to sRGB and graded by a mix of two LUTs (sampled at texel
/// centers), vignetted toward its color, and dithered in encoded space by the triangular dither
/// (`crate::finish::dither_offset`) on interleaved gradient noise. `taps[0]` holds the exposure factor and the tone map, dither and grade switches;
/// `taps[1]` the mix and the vignette's strength, radius and softness; `taps[2]` its color;
/// `taps[3]` HDR output's switch, paper white and peak in nits. With HDR output the graded
/// colour is lifted by the highlight ratio ([`crate::hdr::highlight_ratio`]: the EETF of
/// BT.2408-9 Annex 5 in maxRGB over Neutral) before the vignette, and isn't dithered.
fn final_fs() -> String {
    let lut = LUT_SIZE as f32;
    format!(
        r#"
@group(2) @binding(0) var bloom_map: texture_2d<f32>;
@group(2) @binding(1) var bloom_sampler: sampler;
@group(3) @binding(0) var lut_from: texture_3d<f32>;
@group(3) @binding(1) var lut_to: texture_3d<f32>;
@group(3) @binding(2) var lut_sampler: sampler;

fn encode(c: vec3<f32>) -> vec3<f32> {{
    let low = c * 12.92;
    let high = 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055;
    return select(high, low, c <= vec3(0.0031308));
}}

fn decode(c: vec3<f32>) -> vec3<f32> {{
    let low = c / 12.92;
    let high = pow((c + 0.055) / 1.055, vec3(2.4));
    return select(high, low, c <= vec3(0.04045));
}}

fn neutral(c: vec3<f32>) -> vec3<f32> {{
    let ks = {ks:?};
    let kd = {kd:?};
    let p = max(c.r, max(c.g, c.b));
    if p <= ks {{
        return c;
    }}
    let pn = 1.0 - (1.0 - ks) * (1.0 - ks) / (p + 1.0 - 2.0 * ks);
    let g = 1.0 / (kd * (p - pn) + 1.0);
    return c * pn / p * g + vec3(pn * (1.0 - g));
}}

// PQ (Rec. ITU-R BT.2100-3) and the EETF (Report ITU-R BT.2408-9 Annex 5): see `crate::hdr`.
fn pq_encode(nits: f32) -> f32 {{
    let y = pow(clamp(nits / 10000.0, 0.0, 1.0), {m1:?});
    return pow(({c1:?} + {c2:?} * y) / (1.0 + {c3:?} * y), {m2:?});
}}

fn pq_decode(signal: f32) -> f32 {{
    let e = pow(clamp(signal, 0.0, 1.0), 1.0 / {m2:?});
    return pow(max(e - {c1:?}, 0.0) / ({c2:?} - {c3:?} * e), 1.0 / {m1:?}) * 10000.0;
}}

fn eetf(signal: f32, peak: f32) -> f32 {{
    let black = pq_encode(0.0);
    let range = 1.0 - black;
    let e1 = clamp((signal - black) / range, 0.0, 1.0);
    let max_lum = (pq_encode(peak) - black) / range;
    let knee = 1.5 * max_lum - 0.5;
    if knee >= 1.0 || e1 < knee {{
        return signal;
    }}
    let t = (e1 - knee) / (1.0 - knee);
    let t2 = t * t;
    let t3 = t2 * t;
    let e2 = (2.0 * t3 - 3.0 * t2 + 1.0) * knee + (t3 - 2.0 * t2 + t) * (1.0 - knee)
        + (-2.0 * t3 + 3.0 * t2) * max_lum;
    return e2 * range + black;
}}

fn highlight_ratio(c: vec3<f32>, n: vec3<f32>, paper: f32, peak: f32) -> f32 {{
    let n_max = max(n.r, max(n.g, n.b));
    let c_max = max(c.r, max(c.g, c.b));
    if n_max <= 0.0 || c_max <= 0.0 {{
        return 1.0;
    }}
    let nits = c_max * paper;
    let h_max = pq_decode(eetf(pq_encode(nits), peak)) / paper;
    return h_max / n_max;
}}

fn ign(p: vec2<f32>) -> f32 {{
    let inner = 0.06711056 * floor(p.x) + 0.00583715 * floor(p.y);
    return fract(52.9829189 * fract(inner));
}}

// The triangular dither (`crate::finish::dither_offset`): levels of offset for `v` from `u`.
fn dither(u: f32, v: vec3<f32>, levels: f32) -> vec3<f32> {{
    let tri = select(1.0 - sqrt(2.0 - 2.0 * u), sqrt(2.0 * u) - 1.0, u < 0.5);
    let half = 0.5 / levels;
    let low = clamp(v / half, vec3(0.0), vec3(1.0));
    let high = 1.0 - clamp((v - (1.0 - half)) / half, vec3(0.0), vec3(1.0));
    return mix(vec3(u - 0.5), vec3(tri), min(low, high));
}}

@fragment fn fs(in: Out) -> @location(0) vec4<f32> {{
    let scene = textureSample(source, source_sampler, in.uv);
    let glow = textureSample(bloom_map, bloom_sampler, in.uv).rgb;
    let f = params.taps[0];
    let g = params.taps[1];
    let hdr = params.taps[3];
    // The screen flash's light (3c step 2) is added to the scene before bloom and exposure.
    let exposed = (scene.rgb + params.taps[4].rgb + glow * params.amount) * f.x;
    var c = exposed;
    var ratio = 1.0;
    if f.y > 0.5 {{
        c = neutral(c);
        if hdr.x > 0.5 {{
            ratio = highlight_ratio(exposed, c, hdr.y, hdr.z);
        }}
    }}
    if f.w > 0.5 {{
        let coord = encode(clamp(c, vec3(0.0), vec3(1.0))) * ({lut:?} - 1.0) / {lut:?} + 0.5 / {lut:?};
        let a = textureSampleLevel(lut_from, lut_sampler, coord, 0.0).rgb;
        let b = textureSampleLevel(lut_to, lut_sampler, coord, 0.0).rgb;
        c = decode(a + (b - a) * g.x);
    }}
    c = c * ratio;
    if g.y > 0.0 {{
        let d = length((in.uv - 0.5) * 2.0);
        let t = clamp((d - g.z) / g.w, 0.0, 1.0);
        c = mix(c, params.taps[2].rgb, g.y * t * t * (3.0 - 2.0 * t));
    }}
    if f.z > 0.5 && hdr.x < 0.5 {{
        let e = encode(clamp(c, vec3(0.0), vec3(1.0)));
        let n = dither(ign(in.position.xy), e, 255.0) / 255.0;
        c = decode(clamp(e + n, vec3(0.0), vec3(1.0)));
    }}
    return vec4(c, scene.a);
}}
"#,
        ks = COMPRESSION_START,
        kd = DESATURATION,
        lut = lut,
        m1 = crate::hdr::PQ_M1 as f32,
        m2 = crate::hdr::PQ_M2 as f32,
        c1 = crate::hdr::PQ_C1 as f32,
        c2 = crate::hdr::PQ_C2 as f32,
        c3 = crate::hdr::PQ_C3 as f32,
    )
}

/// The final pass's parameters: the bloom amount, the finish's settings, HDR output's levels and
/// the screen flash's light (tap 4).
fn final_params(
    finish: &Finish,
    bloom: f32,
    grade: bool,
    hdr: Option<&Levels>,
    flash: [f32; 3],
) -> Vec<u8> {
    let exposure = engine_core::math::exp2(finish.exposure) as f32;
    let switch = |on: bool| if on { 1.0 } else { 0.0 };
    let mix = finish.grade.map_or(0.0, |g| g.mix as f32);
    let (vignette, color) = match finish.vignette {
        Some(v) => (
            [v.strength as f32, v.radius as f32, v.softness as f32],
            [v.color.r, v.color.g, v.color.b],
        ),
        None => ([0.0; 3], [0.0; 3]),
    };
    let mut values: Vec<f32> = ALL.to_vec();
    values.extend([0.0, 0.0, 0.0, bloom]);
    values.extend([
        exposure,
        switch(finish.tone_map),
        switch(finish.dither),
        switch(grade),
    ]);
    values.extend([mix, vignette[0], vignette[1], vignette[2]]);
    values.extend([color[0], color[1], color[2], 0.0]);
    values.extend(match hdr {
        Some(l) => [1.0, l.paper_white_nits as f32, l.peak_nits as f32, 0.0],
        None => [0.0; 4],
    });
    values.extend([flash[0], flash[1], flash[2], 0.0]);
    values.resize((PARAMS_BYTES / 4) as usize, 0.0);
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// The bytes of one pass's globals: its viewport in logical pixels, the ramp rows, the light
/// scale, and the world's up on screen (unit; (0, 1) level, 3b-C step 5).
const GLOBALS_BYTES: u64 = 32;
/// The bytes of one offscreen pass's parameters: `rect`, `step`, `count`, and 9 taps.
const PARAMS_BYTES: u64 = 176;
/// The most blur taps: the center and [`crate::groups::MAX_BLUR_TEXELS`] texels in pairs.
const BLUR_TAPS: usize = 9;

/// An offscreen pass's parameters: the part of the source it reads, for a blur the UV step per
/// texel and the taps, and an amount (a group's bloom, or bloom's strength over its mips). The
/// bloom passes put their threshold and softness, or their radius, in the first tap.
fn params(rect: [f32; 4], step: [f32; 2], amount: f32, taps: &[(f64, f64)]) -> Vec<u8> {
    assert!(taps.len() <= BLUR_TAPS, "at most {BLUR_TAPS} blur taps");
    let mut values: Vec<f32> = rect.to_vec();
    values.extend(step);
    values.extend([taps.len() as f32, amount]);
    for i in 0..BLUR_TAPS {
        let (offset, weight) = taps.get(i).copied().unwrap_or((0.0, 0.0));
        values.extend([offset as f32, weight as f32, 0.0, 0.0]);
    }
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

const ALL: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

/// An offscreen params slot for GI's passes: as [`params`], with the first four taps' values
/// given whole.
/// A shape's art for GI's discs: its bounds, the share of them its triangles cover (overlapping
/// parts count twice, a judgment for small shapes), and its parts' mean colour.
fn gi_mesh_art(shape: &Shape, mesh: &crate::shapes::MeshData) -> crate::gi::internal::GiArt {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for v in &mesh.vertices {
        x0 = x0.min(v.position[0]);
        y0 = y0.min(v.position[1]);
        x1 = x1.max(v.position[0]);
        y1 = y1.max(v.position[1]);
    }
    let mut area = 0.0;
    for tri in mesh.indices.as_chunks::<3>().0 {
        let at = |i: u32| mesh.vertices[i as usize].position;
        let (a, b, c) = (at(tri[0]), at(tri[1]), at(tri[2]));
        area += ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0;
    }
    let (w, h) = ((x1 - x0).max(0.0), (y1 - y0).max(0.0));
    let mut sum = [0.0f32; 3];
    let mut n = 0.0f32;
    for part in &shape.parts {
        let mut add = |c: Color| {
            let a = if c.a > 0.0 { c.a } else { 1.0 };
            sum[0] += c.r / a;
            sum[1] += c.g / a;
            sum[2] += c.b / a;
            n += 1.0;
        };
        match &part.paint {
            crate::shapes::Paint::Solid(c) => add(*c),
            crate::shapes::Paint::Linear { stops, .. }
            | crate::shapes::Paint::Radial { stops, .. } => {
                for stop in stops {
                    add(stop.color);
                }
            }
        }
    }
    crate::gi::internal::GiArt {
        bounds: [x0, y0, w, h],
        coverage: if w * h > 0.0 {
            (area / (w * h)).min(1.0)
        } else {
            0.0
        },
        mean: sum.map(|v| v / n.max(1.0)),
    }
}

fn gi_params(
    rect: [f32; 4],
    step: [f32; 2],
    count: f32,
    amount: f32,
    taps: [[f32; 4]; 4],
) -> Vec<u8> {
    gi_params_more(rect, step, count, amount, taps, &[])
}

/// [`gi_params`], with taps from the fifth on.
fn gi_params_more(
    rect: [f32; 4],
    step: [f32; 2],
    count: f32,
    amount: f32,
    taps: [[f32; 4]; 4],
    more: &[[f32; 4]],
) -> Vec<u8> {
    assert!(4 + more.len() <= BLUR_TAPS, "{} taps", 4 + more.len());
    let mut values: Vec<f32> = rect.to_vec();
    values.extend(step);
    values.extend([count, amount]);
    values.extend(taps.into_iter().flatten());
    values.extend(more.iter().flatten());
    values.extend(std::iter::repeat_n(0.0, 4 * (BLUR_TAPS - 4 - more.len())));
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// A uniform buffer of equal slots, one bound at a time with a dynamic offset; it grows to fit.
struct Slots {
    size: u64,
    stride: u64,
    buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

impl Slots {
    fn new(gpu: &Gpu, layout: &wgpu::BindGroupLayout, size: u64, count: u64) -> Self {
        let alignment = gpu.device.limits().min_uniform_buffer_offset_alignment as u64;
        let stride = size.div_ceil(alignment) * alignment;
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("uniform slots"),
            size: stride * count.max(1),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("uniform slots"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &buffer,
                    offset: 0,
                    size: wgpu::BufferSize::new(size),
                }),
            }],
        });
        Slots {
            size,
            stride,
            buffer,
            bind_group,
        }
    }

    /// Writes `slots`, each [`Self::size`] bytes or fewer, growing the buffer to the next power
    /// of two slots when needed.
    fn write(&mut self, gpu: &Gpu, layout: &wgpu::BindGroupLayout, slots: &[Vec<u8>]) {
        let count = slots.len() as u64;
        if self.buffer.size() < self.stride * count {
            *self = Slots::new(gpu, layout, self.size, count.next_power_of_two());
        }
        let mut bytes = vec![0; (self.stride * count) as usize];
        for (i, slot) in slots.iter().enumerate() {
            let start = i * self.stride as usize;
            bytes[start..start + slot.len()].copy_from_slice(slot);
        }
        if !bytes.is_empty() {
            gpu.queue.write_buffer(&self.buffer, 0, &bytes);
        }
    }

    fn offset(&self, slot: usize) -> u32 {
        (slot as u64 * self.stride) as u32
    }
}

fn slots_layout(gpu: &Gpu, label: &str, size: u64) -> wgpu::BindGroupLayout {
    gpu.bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: true,
                min_binding_size: wgpu::BufferSize::new(size),
            },
            count: None,
        }],
    })
}

/// A group's target: its size at its scale, its guard band in texels on each side, and the
/// viewport its pass sees (grown by the band).
struct GroupLayout {
    inner: (u32, u32),
    band: (u32, u32),
    viewport: (f64, f64),
}

impl GroupLayout {
    fn size(&self) -> (u32, u32) {
        (
            self.inner.0 + 2 * self.band.0,
            self.inner.1 + 2 * self.band.1,
        )
    }

    /// The inside of the band in UV.
    fn rect(&self) -> [f32; 4] {
        let (w, h) = self.size();
        let (w, h) = (w as f32, h as f32);
        [
            self.band.0 as f32 / w,
            self.band.1 as f32 / h,
            self.inner.0 as f32 / w,
            self.inner.1 as f32 / h,
        ]
    }
}

/// A loaded atlas, for [`Renderer::unload_atlas`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtlasHandle(usize);

struct Page {
    bind_group: wgpu::BindGroup,
    /// Whether the page has six-way light maps.
    maps: bool,
    /// Whether any of its images has a height map.
    heights: bool,
    /// A page with maps, bound with none, as a GI group draws it until M7 (`DECISIONS.md`, "3b-GI
    /// M3, part (b)").
    flat: Option<wgpu::BindGroup>,
    /// Its textures (color, then any maps), for [`Renderer::gpu_memory`].
    textures: Vec<wgpu::Texture>,
    /// Whether its color is straight rather than premultiplied, and how it is sampled: kept so
    /// [`Renderer::set_atlas_sampling`] can bind it again.
    straight: bool,
    sampling: Sampling,
}

struct LoadedAtlas {
    pages: Vec<u32>,
    ids: Vec<TextureId>,
}

struct StoredShape {
    shape: Shape,
    /// Each part's ramp row (0 for solid colors).
    rows: Vec<u32>,
}

/// A pipeline's job. Pipelines are made per kind, target format and sample count on first use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Kind {
    Sprites,
    Meshes,
    Text,
    Rays,
    /// Shape lights, point lights and light rays, added into a light buffer.
    LightSprites,
    LightMeshes,
    PointLights,
    LightRays,
    /// The same into a group's four six-way light targets.
    SixLightSprites,
    SixLightMeshes,
    SixPointLights,
    SixLightRays,
    /// An offscreen target drawn over the pass with premultiplied "over" blending.
    Over,
    /// One direction of a group's blur, from one offscreen target into another.
    Blur,
    /// The scene composite into the scene and the bloom source.
    OverBloom,
    /// Bloom's first downsample, its downsamples down the chain, and its upsamples back.
    BloomFirst,
    BloomDown,
    BloomUp,
    /// The output pass from the scene target: the finish.
    Final,
    /// Haze and ring distortions, and texture distortions, into an offset buffer.
    DistortProcedural,
    DistortTexture,
    /// The scene so far resampled through a group's offsets.
    Distort,
    /// A group's water (`docs/spec/water.md`): its ripples into its ripple buffer, and its
    /// mirror over the scene.
    Ripples,
    Mirror,
    /// Water's mirrored emission, added into a GI domain's emission.
    GiMirror,
    /// Light shafts (`docs/spec/shafts.md`): a source disc cut by its mask, its radial blur
    /// added into the group's result, and the result added to the scene.
    ShaftDisc,
    ShaftBlur,
    ShaftAdd,
    /// The item kinds writing a velocity target beside their color.
    VelSprites,
    VelMeshes,
    VelText,
    VelRays,
    /// The velocity's tile maxima, their neighbourhood maxima, and the blur along them.
    MotionTiles,
    MotionNeighbors,
    MotionBlur,
    /// The item kinds counting fragments for the overdraw view, and its heat map.
    CountSprites,
    CountMeshes,
    CountText,
    CountRays,
    Heat,
    /// The item kinds into GI's inject targets: all three at once, or one where a pipeline's
    /// targets can't blend differently.
    GiSprites(GiTarget),
    GiMeshes(GiTarget),
    GiText(GiTarget),
    GiRays(GiTarget),
    /// Particles and their velocity, count and GI kinds (`docs/spec/particles.md`).
    Particles,
    VelParticles,
    CountParticles,
    GiParticles(GiTarget),
    /// Glint sprites and their velocity and count kinds (`docs/spec/glints.md`); they add
    /// nothing to GI.
    Glints,
    VelGlints,
    CountGlints,
    /// The projective ground and its velocity and count kinds (track G, M5 step 6,
    /// [`crate::ground`]); made only once a frame draws a ground.
    Ground,
    VelGround,
    CountGround,
    /// A GI debug view in place of a group's items: a target as it is, or the distance field.
    GiView,
    GiFieldView,
    /// The distance field: seeds, a JFA step, and the signed distance.
    GiSeed,
    GiJump,
    GiDistance,
    /// The cascades, one level a pass, and their integration into irradiance.
    GiCascade,
    /// Sprites with maps in a GI group, reading GI's direction; and writing velocity too.
    DirSprites,
    VelDirSprites,
    /// The same for a page with height maps, which alone compile height's shadows: on an Intel
    /// Arc, having them in the shader at all doubled every mapped sprite's cost.
    HeightDirSprites,
    VelHeightDirSprites,
    /// Halos ([`crate::halo`]): silhouettes into a group's mask, its jump flood, and the
    /// outlines and glows themselves (and writing velocity too).
    HaloMaskSprites,
    HaloMaskMeshes,
    HaloSeed,
    HaloJump,
    Halos,
    VelHalos,
    /// K2's lights over a cascade level, additively.
    GiCascadeLights,
    /// A level of a domain with tinted media or glass, writing its colour transmittance too.
    GiCascadeTinted,
    GiIntegrate,
    /// Occluder texels take the light just past their surface.
    GiSurface,
    /// The surface light upsampled into a group's light target.
    GiRead,
    /// Light rays over a GI group's read, lit by GI (M9).
    GiLitRays,
    /// K2's marks in emission's alpha.
    GiMarks,
    /// A height-field march level (M10), writing its horizon and the rise of its light too; and
    /// K2's lights over one, adding to both.
    GiCascadeHeights,
    GiCascadeLightsHeights,
    /// Lights injected from another group across a depth gap, into a group's surface light (M11,
    /// D with depth).
    GiDepthLights,
    /// M12's debug views ([`GI_DEBUG_FS`]), and the copy that keeps a cascade level to view.
    GiBounceView,
    GiCascadeView,
    GiDirectionView,
    GiThinView,
    GiHeightsView,
    GiCopy,
}

/// Which of GI's inject targets a pipeline writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum GiTarget {
    All,
    Emission,
    Albedo,
    Transmittance,
    /// A height-aware domain's heights (M10), a pass of its own.
    Heights,
}

/// A height-aware domain's heights target, and a height-field march level's second target (M10).
const GI_HEIGHTS_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// GI's albedo and transmittance targets, and its emission where `Rgba16Float` doesn't render.
const GI_8BIT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

const ITEM_KINDS: [Kind; 6] = [
    Kind::Sprites,
    Kind::Meshes,
    Kind::Text,
    Kind::Rays,
    Kind::Particles,
    Kind::Glints,
];
const VELOCITY_KINDS: [Kind; 6] = [
    Kind::VelSprites,
    Kind::VelMeshes,
    Kind::VelText,
    Kind::VelRays,
    Kind::VelParticles,
    Kind::VelGlints,
];
const COUNT_KINDS: [Kind; 6] = [
    Kind::CountSprites,
    Kind::CountMeshes,
    Kind::CountText,
    Kind::CountRays,
    Kind::CountParticles,
    Kind::CountGlints,
];
const LIGHT_KINDS: [Kind; 4] = [
    Kind::LightSprites,
    Kind::LightMeshes,
    Kind::PointLights,
    Kind::LightRays,
];
const SIX_LIGHT_KINDS: [Kind; 4] = [
    Kind::SixLightSprites,
    Kind::SixLightMeshes,
    Kind::SixPointLights,
    Kind::SixLightRays,
];

/// A texture's coverage mask is at most this many texels a side.
const MASK_SIDE: u32 = 64;

/// The six-way light targets a group writes at once.
const SIX_TARGETS: usize = 4;

/// A swaying sprite's strip: two vertices for each of up to 17 rows (16 segments).
const SWAY_VERTICES: u32 = 34;

/// Adds the source to the target.
const ADD: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
};

/// Adds color and keeps the larger alpha (K2's marks, in GI's emission).
const ADD_MAX_ALPHA: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Max,
    },
};

/// Multiplies the target by the source (GI's transmittance).
/// The larger of the two, per channel: heights (M10).
const MAX: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Max,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Max,
    },
};

const MULTIPLY: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::Src,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::SrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
};

type PipelineKey = (Kind, wgpu::TextureFormat, u32);

/// A depth pass's variants (M4 step 8): sprite and mesh pipelines, keyed by their mode too.
type DepthPipelineKey = (Kind, wgpu::TextureFormat, u32, DepthMode);

/// How a depth pass variant uses depth (M4 step 8; `DECISIONS.md`, "M4 step 8, the opt-in depth
/// pass"): marked nodes write it (with alpha to coverage at 4 samples, or an alpha test at 0.5 at 1
/// sample), everything else tests against it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum DepthMode {
    Test,
    Write,
}

/// The shared depth target's format (`DECISIONS.md`, "The kitchen's GI, M4's depth format").
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth16Unorm;

/// An offscreen color target, with a bind group to composite it.
struct Offscreen {
    format: wgpu::TextureFormat,
    size: (u32, u32),
    view: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
}

/// Makes `slot` a `format` target of `size`, keeping the one there when it already is.
fn fit_offscreen(
    slot: &mut Option<Offscreen>,
    gpu: &Gpu,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    format: wgpu::TextureFormat,
    size: (u32, u32),
) {
    if slot
        .as_ref()
        .is_some_and(|t| t.format == format && t.size == size)
    {
        return;
    }
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("offscreen layer"),
        size: extent(size),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("offscreen layer"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    });
    *slot = Some(Offscreen {
        format,
        size,
        view,
        bind_group,
    });
}

/// A layer group's light buffers (one, or the four six-way targets), with a bind group for its
/// item shaders to read them.
struct LightTarget {
    format: wgpu::TextureFormat,
    size: (u32, u32),
    six: bool,
    views: Vec<wgpu::TextureView>,
    bind_group: wgpu::BindGroup,
}

/// `format` light buffers of `size`: four for a six-way group, else one, and a bind group
/// (`layout`) reading them, with `black` for the ones not made.
fn light_targets(
    gpu: &Gpu,
    layout: &wgpu::BindGroupLayout,
    black: &wgpu::TextureView,
    format: wgpu::TextureFormat,
    size: (u32, u32),
    six: bool,
) -> LightTarget {
    let count = if six { SIX_TARGETS } else { 1 };
    let views: Vec<wgpu::TextureView> = (0..count)
        .map(|_| {
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("light buffer"),
                size: extent(size),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            texture.create_view(&Default::default())
        })
        .collect();
    let entries: Vec<wgpu::BindGroupEntry> = (0..SIX_TARGETS)
        .map(|i| wgpu::BindGroupEntry {
            binding: i as u32,
            resource: wgpu::BindingResource::TextureView(views.get(i).unwrap_or(black)),
        })
        .collect();
    let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("light buffer"),
        layout,
        entries: &entries,
    });
    LightTarget {
        format,
        size,
        six,
        views,
        bind_group,
    }
}

/// A LUT as a [`LUT_SIZE`]³ `Rgba16Float` 3D texture (red along x, green y, blue z).
fn lut_texture(gpu: &Gpu, lut: &Lut) -> wgpu::TextureView {
    let table = lut.resample(LUT_SIZE);
    let n = LUT_SIZE as u32;
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("grading lut"),
        size: wgpu::Extent3d {
            width: n,
            height: n,
            depth_or_array_layers: n,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let bytes: Vec<u8> = table
        .entries()
        .iter()
        .flat_map(|[r, g, b]| [*r, *g, *b, 1.0])
        .flat_map(|v| f16_bits(v).to_le_bytes())
        .collect();
    gpu.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(n * 8),
            rows_per_image: Some(n),
        },
        wgpu::Extent3d {
            width: n,
            height: n,
            depth_or_array_layers: n,
        },
    );
    texture.create_view(&Default::default())
}

/// A 1×1 `Rgba8Unorm` texture of zeros: no light, no maps.
fn black_texture(gpu: &Gpu) -> wgpu::TextureView {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("black"),
        size: extent((1, 1)),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: LIGHT_FORMAT_8BIT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    texture.create_view(&Default::default())
}

/// Which of [`Renderer`]'s page alpha buffers a page binds: x 1 for straight color, y 1 for
/// pixel art read sharp-bilinear (`DECISIONS.md`, "3b-C step 3").
fn page_alpha_index(straight: bool, sampling: Sampling) -> usize {
    straight as usize + 2 * (sampling == Sampling::Nearest) as usize
}

/// A target's size at a group's scale, at least one pixel.
fn scaled((width, height): (u32, u32), scale: f64) -> (u32, u32) {
    let side = |v: u32| ((v as f64 * scale).round() as u32).max(1);
    (side(width), side(height))
}

/// Begins a pass into `view`, through `msaa` when given (resolved into `view`).
fn begin_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    label: &str,
    view: &wgpu::TextureView,
    msaa: Option<&wgpu::TextureView>,
    load: wgpu::LoadOp<wgpu::Color>,
    query: &Query,
) -> wgpu::RenderPass<'e> {
    let (view, resolve_target, store) = match msaa {
        Some(msaa) => (msaa, Some(view), wgpu::StoreOp::Discard),
        None => (view, None, wgpu::StoreOp::Store),
    };
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        timestamp_writes: GpuTimer::pass_writes(query),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target,
            ops: wgpu::Operations { load, store },
        })],
        ..Default::default()
    })
}

/// Begins the scene composite into `scene` and the bloom source: the `first` pass clears them
/// (to `clear` and black), later ones load them.
fn begin_scene_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    scene: &Offscreen,
    bloom: &Offscreen,
    clear: wgpu::Color,
    first: bool,
    query: &Query,
) -> wgpu::RenderPass<'e> {
    let attachment = |view, color| {
        let load = if first {
            wgpu::LoadOp::Clear(color)
        } else {
            wgpu::LoadOp::Load
        };
        Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        })
    };
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("scene"),
        timestamp_writes: GpuTimer::pass_writes(query),
        color_attachments: &[
            attachment(&scene.view, clear),
            attachment(&bloom.view, wgpu::Color::TRANSPARENT),
        ],
        ..Default::default()
    })
}

/// Begins a moving group's pass into its color and velocity targets (each through its MSAA
/// target when given), both cleared transparent.
fn begin_velocity_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    (color, color_msaa): (&wgpu::TextureView, Option<&wgpu::TextureView>),
    (velocity, velocity_msaa): (&wgpu::TextureView, Option<&wgpu::TextureView>),
    query: &Query,
) -> wgpu::RenderPass<'e> {
    fn attachment<'a>(
        view: &'a wgpu::TextureView,
        msaa: Option<&'a wgpu::TextureView>,
    ) -> Option<wgpu::RenderPassColorAttachment<'a>> {
        let (view, resolve_target, store) = match msaa {
            Some(msaa) => (msaa, Some(view), wgpu::StoreOp::Discard),
            None => (view, None, wgpu::StoreOp::Store),
        };
        Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store,
            },
        })
    }
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("layer group"),
        timestamp_writes: GpuTimer::pass_writes(query),
        color_attachments: &[
            attachment(color, color_msaa),
            attachment(velocity, velocity_msaa),
        ],
        ..Default::default()
    })
}

/// A depth-pass group's shared depth target (M4 step 8): [`DEPTH_FORMAT`], `size`, `samples`.
fn depth_target(gpu: &Gpu, size: (u32, u32), samples: u32) -> wgpu::TextureView {
    gpu.device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("depth pass"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

/// Begins a depth-pass group's pass (M4 step 8) into its color target, and its velocity target
/// when moving, each through its MSAA view where it has one. With `depth` it is the first pass:
/// targets cleared, the depth target cleared to 1 and discarded after; `keep` stores the MSAA
/// samples for the after pass, which loads them (`depth` none).
fn begin_depth_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    color: (&'e wgpu::TextureView, Option<&'e wgpu::TextureView>),
    velocity: Option<(&'e wgpu::TextureView, Option<&'e wgpu::TextureView>)>,
    depth: Option<&'e wgpu::TextureView>,
    keep: bool,
    query: Option<&Query>,
) -> wgpu::RenderPass<'e> {
    let first = depth.is_some();
    let attachment = |(view, msaa): (&'e wgpu::TextureView, Option<&'e wgpu::TextureView>)| {
        let load = if first {
            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
        } else {
            wgpu::LoadOp::Load
        };
        let (target, resolve_target, store) = match msaa {
            Some(msaa) if keep => (msaa, Some(view), wgpu::StoreOp::Store),
            Some(msaa) => (msaa, Some(view), wgpu::StoreOp::Discard),
            None => (view, None, wgpu::StoreOp::Store),
        };
        Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target,
            ops: wgpu::Operations { load, store },
        })
    };
    let mut attachments = vec![attachment(color)];
    if let Some(v) = velocity {
        attachments.push(attachment(v));
    }
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("layer group"),
        timestamp_writes: query.and_then(GpuTimer::pass_writes),
        color_attachments: &attachments,
        depth_stencil_attachment: depth.map(|view| wgpu::RenderPassDepthStencilAttachment {
            view,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(1.0),
                store: wgpu::StoreOp::Discard,
            }),
            stencil_ops: None,
        }),
        ..Default::default()
    })
}

/// Begins a light pass into `views`, each cleared black.
fn begin_light_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    views: &[wgpu::TextureView],
    query: &Query,
) -> wgpu::RenderPass<'e> {
    let attachments: Vec<_> = views
        .iter()
        .map(|view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })
        })
        .collect();
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("lights"),
        timestamp_writes: GpuTimer::pass_writes(query),
        color_attachments: &attachments,
        ..Default::default()
    })
}

/// GI's inject targets for one layer group over its domain (`DECISIONS.md`, the "3b-GI M2"
/// rows): emission (`Rgba16Float`, or `Rgba8Unorm` storing emission / 8), albedo weighted by
/// opacity, and transmittance (`Rgba8Unorm`).
struct GiInputs {
    /// The group's index in [`Renderer::set_groups`].
    group: usize,
    domain: crate::gi::internal::Domain,
    emission: Target,
    albedo: Target,
    transmittance: Target,
    /// The emission and albedo targets bound to be drawn (the debug views).
    emission_bind: wgpu::BindGroup,
    albedo_bind: wgpu::BindGroup,
    /// The transmittance bound to be read (the distance field's passes).
    transmittance_bind: wgpu::BindGroup,
    /// The JFA's two seed targets, each bound to be read, and the signed distance in GI texels,
    /// bound to be drawn.
    seeds: [Target; 2],
    seed_binds: [wgpu::BindGroup; 2],
    distance: Target,
    distance_bind: wgpu::BindGroup,
    /// The field, emission and transmittance bound for the cascades; the two cascade targets
    /// (each the next's upper cascade), bound to be read; and the irradiance, bound to be read.
    field_bind: wgpu::BindGroup,
    /// What mapped sprites read for GI's direction, with either cascade target as cascade 1.
    direction_binds: [wgpu::BindGroup; 2],
    direction_params: wgpu::Buffer,
    /// How many levels the domain has, so which target holds cascade 1.
    levels: usize,
    cascades: [Target; 2],
    cascade_binds: [wgpu::BindGroup; 2],
    /// Where the domain has tinted media or glass (natively): each cascade's colour transmittance,
    /// and each cascade bound with its own as the level below's upper level.
    through: Option<([Target; 2], [wgpu::BindGroup; 2])>,
    irradiance: Target,
    irradiance_bind: wgpu::BindGroup,
    /// The light on surfaces: irradiance, with occluders' texels taken from just outside.
    surface: Target,
    surface_bind: wgpu::BindGroup,
    /// Last frame's surface light and this frame's albedo, for the cascades' bounce.
    bounce_bind: wgpu::BindGroup,
    /// K2's light table, [`crate::gi::internal::GI_LIGHT_TEXELS`] texels a row, its coarse grid of marks,
    /// and this frame's marks.
    light_table: wgpu::Texture,
    mark_grid: wgpu::Texture,
    marks: Option<wgpu::Buffer>,
    mark_count: u32,
    /// How the domain treats height (M10; `DECISIONS.md`, "3b-GI M10, height-aware occlusion"),
    /// and its heights target: (occluder top, receiver height, emitter height) per texel, or one
    /// texel standing in where the domain is flat.
    heights_mode: crate::gi::GiHeights,
    heights: Target,
    /// A height-field march domain's second cascade targets (horizon, the rise of its light, its
    /// luminance, what passes), each bound with its level's light as the level below's upper level.
    march: Option<([Target; 2], [wgpu::BindGroup; 2])>,
    /// Lights injected from other groups across a depth gap (M11, D with depth), and how many.
    depth_lights: Option<wgpu::Buffer>,
    depth_count: u32,
    /// The cascade level the `Cascade(i)` debug view shows, copied as it was drawn (M12).
    debug_cascade: Option<(Target, wgpu::BindGroup)>,
    /// Levels from [`crate::gi::internal::GI_KEEP_FROM`] up as last marched, for the next frame.
    kept: Option<GiKept>,
    /// The domain's emitted light last frame, and the frame until which it marches every level
    /// since that last changed ([`crate::gi::internal::GI_SETTLE_FRAMES`]).
    power: f32,
    settle_until: u64,
}

/// A domain's levels from [`crate::gi::internal::GI_KEEP_FROM`] up, as its last marched frame
/// left them ("3b-GI's cost"): that level's light and, where tinted, its colour transmittance,
/// each bound to be copied back, with the cascade's transmittance targets bound to be copied in;
/// and where its grid lay then.
struct GiKept {
    light: Target,
    light_bind: wgpu::BindGroup,
    through: Option<(Target, wgpu::BindGroup, [wgpu::BindGroup; 2])>,
    /// The level's grid offset and probes across and down, the domain's origin, texel and size,
    /// and the frame it marched.
    offset: (u32, u32),
    probes: (u32, u32),
    origin: (f64, f64),
    texel: f64,
    size: (u32, u32),
    frame: u64,
}

impl GiInputs {
    /// Which cascade target holds cascade 1 once the levels have drawn, top first from target 0, so
    /// that cascade 0 lands in the other. A domain of one level has only cascade 0.
    fn direction_cascade(&self) -> usize {
        if self.levels <= 1 { 0 } else { self.levels % 2 }
    }

    fn new(
        gpu: &Gpu,
        size: (u32, u32),
        (emission, heights_mode): (wgpu::TextureFormat, crate::gi::GiHeights),
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        (seed_format, seed_layout): (wgpu::TextureFormat, &wgpu::BindGroupLayout),
        (cascade_size, cascade_layout, bounce_layout, direction_layout): (
            (u32, u32),
            &wgpu::BindGroupLayout,
            &wgpu::BindGroupLayout,
            &wgpu::BindGroupLayout,
        ),
    ) -> GiInputs {
        let emission = Target::with_format(gpu, size, emission);
        let albedo = Target::with_format(gpu, size, GI_8BIT_FORMAT);
        let bind = |target: &Target| {
            gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("gi view"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&target.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ],
            })
        };
        let (emission_bind, albedo_bind) = (bind(&emission), bind(&albedo));
        let transmittance = Target::with_format(gpu, size, GI_8BIT_FORMAT);
        let transmittance_bind = bind(&transmittance);
        let seeds = [0, 1].map(|_| Target::with_format(gpu, size, seed_format));
        let seed_binds = [0, 1].map(|k| {
            gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("gi seeds"),
                layout: seed_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&seeds[k].view),
                }],
            })
        });
        let distance = Target::with_format(gpu, size, wgpu::TextureFormat::R16Float);
        let distance_bind = bind(&distance);
        let light_table = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("gi light table"),
            size: extent((
                crate::gi::internal::GI_LIGHT_TEXELS,
                crate::gi::GI_MAX_LIGHTS as u32,
            )),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let table_view = light_table.create_view(&Default::default());
        let mark_grid = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("gi mark grid"),
            size: extent(crate::gi::internal::gi_grid_size(size)),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let grid_view = mark_grid.create_view(&Default::default());
        let heights_size = if heights_mode == crate::gi::GiHeights::Flat {
            (1, 1)
        } else {
            size
        };
        let heights = Target::with_format(gpu, heights_size, GI_HEIGHTS_FORMAT);
        let field_bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gi cascade inputs"),
            layout: cascade_layout,
            entries: &[
                &distance.view,
                &emission.view,
                &transmittance.view,
                &table_view,
                &grid_view,
                &heights.view,
            ]
            .iter()
            .enumerate()
            .map(|(k, view)| wgpu::BindGroupEntry {
                binding: k as u32,
                resource: wgpu::BindingResource::TextureView(view),
            })
            .collect::<Vec<_>>(),
        });
        let half = wgpu::TextureFormat::Rgba16Float;
        let cascades = [0, 1].map(|_| Target::with_format(gpu, cascade_size, half));
        let cascade_binds = [0, 1].map(|k| bind(&cascades[k]));
        let through = None;
        let direction_params = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("gi direction"),
            size: 80,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let direction_binds = [0, 1].map(|k: usize| {
            gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("gi direction"),
                layout: direction_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&cascades[k].view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&distance.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&transmittance.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: direction_params.as_entire_binding(),
                    },
                ],
            })
        });
        let irradiance = Target::with_format(gpu, size, half);
        let irradiance_bind = bind(&irradiance);
        let surface = Target::with_format(gpu, size, half);
        let surface_bind = bind(&surface);
        let bounce_bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gi bounce inputs"),
            layout: bounce_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&surface.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&albedo.view),
                },
            ],
        });
        GiInputs {
            group: 0,
            domain: crate::gi::internal::Domain {
                origin: (0.0, 0.0),
                texel: 1.0,
                size,
            },
            emission,
            albedo,
            transmittance,
            emission_bind,
            albedo_bind,
            transmittance_bind,
            seeds,
            seed_binds,
            distance,
            distance_bind,
            field_bind,
            direction_binds,
            direction_params,
            levels: 0,
            cascades,
            cascade_binds,
            through,
            irradiance,
            irradiance_bind,
            surface,
            surface_bind,
            bounce_bind,
            light_table,
            mark_grid,
            marks: None,
            mark_count: 0,
            heights_mode,
            heights,
            march: None,
            depth_lights: None,
            depth_count: 0,
            debug_cascade: None,
            kept: None,
            power: 0.0,
            settle_until: u64::MAX,
        }
    }
}

/// A group's GI inputs read back ([`Renderer::read_gi_inputs`]): its domain, and per texel,
/// top row first, its emission, its albedo premultiplied by its weight (in alpha), and its
/// transmittance.
#[derive(Clone, Debug, PartialEq)]
pub struct GiInputData {
    pub domain: crate::gi::internal::Domain,
    pub emission: Vec<[f32; 4]>,
    pub albedo: Vec<[f32; 4]>,
    pub transmittance: Vec<[f32; 4]>,
}

/// The pipeline kind that draws a GI debug view.
fn gi_view_kind(view: crate::gi::GiDebug) -> Kind {
    use crate::gi::GiDebug;
    match view {
        GiDebug::Occlusion | GiDebug::Emission | GiDebug::LightOnly => Kind::GiView,
        GiDebug::DistanceField => Kind::GiFieldView,
        GiDebug::Bounce => Kind::GiBounceView,
        GiDebug::Cascade(_) => Kind::GiCascadeView,
        GiDebug::Directional => Kind::GiDirectionView,
        GiDebug::ThinOccluders => Kind::GiThinView,
        GiDebug::Heights => Kind::GiHeightsView,
    }
}

/// Starts GI's inject pass into `targets`, each cleared to its color.
fn begin_gi_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    targets: &[(&wgpu::TextureView, wgpu::Color)],
    query: &Query,
) -> wgpu::RenderPass<'e> {
    let attachments: Vec<_> = targets
        .iter()
        .map(|&(view, clear)| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(clear),
                    store: wgpu::StoreOp::Store,
                },
            })
        })
        .collect();
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("gi inject"),
        timestamp_writes: GpuTimer::pass_writes(query),
        color_attachments: &attachments,
        ..Default::default()
    })
}

/// What drawing a batch's draws reads.
struct Resources<'a> {
    pipelines: &'a HashMap<PipelineKey, wgpu::RenderPipeline>,
    depth_pipelines: &'a HashMap<DepthPipelineKey, wgpu::RenderPipeline>,
    instance_depths: &'a wgpu::Buffer,
    globals: &'a wgpu::BindGroup,
    pages: &'a [Option<Page>],
    font_pages: &'a [Page],
    meshes: &'a BucketCache<(i64, Option<GpuMesh>)>,
    ramps: &'a wgpu::BindGroup,
    instances: &'a wgpu::Buffer,
    text_instances: &'a wgpu::Buffer,
    light_instances: &'a wgpu::Buffer,
    ray_instances: &'a wgpu::Buffer,
    distortion_instances: &'a wgpu::Buffer,
    halo_instances: &'a wgpu::Buffer,
    mask_instances: &'a wgpu::Buffer,
    /// Particle emitters, each one's slots, and their art: a page's bind group (texture and
    /// sampler) by page, or the white texel for dots.
    particle_instances: &'a wgpu::Buffer,
    particle_rows: &'a wgpu::BindGroup,
    particle_slots: &'a [u32],
    /// Glint sprites (`docs/spec/glints.md`).
    glint_instances: &'a wgpu::Buffer,
    particle_pages: &'a HashMap<u32, wgpu::BindGroup>,
    particle_dots: &'a wgpu::BindGroup,
    /// The projective grounds' textures and instances (track G, M5 step 6).
    ground: &'a crate::ground::GroundGpu,
}

/// A pass's pipelines (`format`, `samples`), its globals slot, and either the light buffer its
/// items read or none for a light pass (which adds lights instead).
struct Setup<'a> {
    /// A depth pass's mode (M4 step 8): page and mesh draws only, through the depth variants.
    depth: Option<DepthMode>,
    format: wgpu::TextureFormat,
    samples: u32,
    globals: u32,
    light: Option<&'a wgpu::BindGroup>,
    /// A light pass into the four six-way targets.
    six: bool,
    /// An item pass writing a velocity target beside its color.
    velocity: bool,
    /// An item pass counting fragments (the overdraw view).
    count: bool,
    /// GI's inject pass, into these targets.
    gi: Option<GiTarget>,
    /// Draw pages with maps without them: an item pass in a GI group.
    flat_maps: bool,
    /// What a page with maps reads for GI's direction. Then it draws with them.
    direction: Option<&'a wgpu::BindGroup>,
    /// The group's halo jump flood, which its outlines and glows read; none draws no halos.
    halo: Option<&'a wgpu::BindGroup>,
    /// The halo mask pass: sprites and meshes draw their silhouettes from the mask instances.
    mask: bool,
}

impl Resources<'_> {
    /// Draws `draws` into `pass` as `setup` says, timing each draw by kind under `parent`.
    fn draw(
        &self,
        pass: &mut wgpu::RenderPass,
        draws: &[Draw],
        setup: &Setup,
        timer: &mut GpuTimer,
        parent: &Query,
    ) {
        let mut bound = None;
        let mut bind = |pass: &mut wgpu::RenderPass, kind: Kind| {
            if bound != Some(kind) {
                let pipeline = match setup.depth {
                    Some(mode) => &self.depth_pipelines[&(kind, setup.format, setup.samples, mode)],
                    None => &self.pipelines[&(kind, setup.format, setup.samples)],
                };
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, self.globals, &[setup.globals]);
                let reads_light = matches!(
                    kind,
                    Kind::Sprites
                        | Kind::Meshes
                        | Kind::Text
                        | Kind::VelSprites
                        | Kind::VelMeshes
                        | Kind::VelText
                        | Kind::DirSprites
                        | Kind::VelDirSprites
                        | Kind::HeightDirSprites
                        | Kind::VelHeightDirSprites
                        | Kind::CountSprites
                        | Kind::CountMeshes
                        | Kind::CountText
                        | Kind::GiSprites(_)
                        | Kind::GiMeshes(_)
                        | Kind::GiText(_)
                        | Kind::Particles
                        | Kind::VelParticles
                        | Kind::CountParticles
                        | Kind::GiParticles(_)
                        | Kind::Glints
                        | Kind::VelGlints
                        | Kind::CountGlints
                        | Kind::Ground
                        | Kind::VelGround
                        | Kind::CountGround
                );
                if let (Some(light), true) = (setup.light, reads_light) {
                    pass.set_bind_group(2, light, &[]);
                }
                if let (
                    Some(direction),
                    Kind::DirSprites
                    | Kind::VelDirSprites
                    | Kind::HeightDirSprites
                    | Kind::VelHeightDirSprites,
                ) = (setup.direction, kind)
                {
                    pass.set_bind_group(3, direction, &[]);
                }
                bound = Some(kind);
                true
            } else {
                false
            }
        };
        let items = setup.light.is_some();
        let moving = |kind: Kind| match (setup.count, setup.velocity, kind) {
            (true, _, Kind::Sprites) => Kind::CountSprites,
            (true, _, Kind::Meshes) => Kind::CountMeshes,
            (true, _, Kind::Text) => Kind::CountText,
            (true, _, Kind::Rays) => Kind::CountRays,
            (true, _, Kind::Particles) => Kind::CountParticles,
            (true, _, Kind::Glints) => Kind::CountGlints,
            (true, _, Kind::Ground) => Kind::CountGround,
            (_, true, Kind::Sprites) => Kind::VelSprites,
            (_, true, Kind::Meshes) => Kind::VelMeshes,
            (_, true, Kind::Text) => Kind::VelText,
            (_, true, Kind::Rays) => Kind::VelRays,
            (_, true, Kind::Particles) => Kind::VelParticles,
            (_, true, Kind::Glints) => Kind::VelGlints,
            (_, true, Kind::Ground) => Kind::VelGround,
            (_, _, kind) => kind,
        };
        let gi = |kind: Kind| match (setup.gi, kind) {
            (Some(t), Kind::Sprites) => Kind::GiSprites(t),
            (Some(t), Kind::Meshes) => Kind::GiMeshes(t),
            (Some(t), Kind::Text) => Kind::GiText(t),
            (Some(t), Kind::Rays) => Kind::GiRays(t),
            (Some(t), Kind::Particles) => Kind::GiParticles(t),
            (_, kind) => kind,
        };
        let pick = |item: Kind, light: Kind, six: Kind| match (items, setup.six) {
            (true, _) => gi(moving(item)),
            (false, false) => light,
            (false, true) => six,
        };
        for draw in draws {
            let count = draw.instances.len() as u32;
            // Each draw's instances start at its buffer offset, so draws don't rely on a base
            // instance.
            let label = match draw.source {
                Source::Page(_) => "sprites",
                Source::Mesh { .. } => "meshes",
                Source::Font(_) => "text",
                Source::Lights => "lights",
                Source::Rays => "rays",
                Source::SwayPage(_) => "sprites",
                Source::Distort | Source::DistortPage(_) => "distortion",
                Source::Halo => "halos",
                Source::Particles(_) => "particles",
                Source::Glints => "glints",
                Source::Ground { .. } => "ground",
            };
            let query = timer.begin(label, pass, parent);
            match draw.source {
                Source::Page(page) if setup.mask => {
                    let page = self.pages[page as usize].as_ref().expect("a loaded page");
                    bind(pass, Kind::HaloMaskSprites);
                    pass.set_bind_group(1, &page.bind_group, &[]);
                    let slice =
                        instance_slice(self.mask_instances, &draw.instances, INSTANCE_BYTES);
                    pass.set_vertex_buffer(0, slice);
                    pass.draw(0..4, 0..count);
                }
                Source::Mesh { mesh, bucket } if setup.mask => {
                    if let Some((_, Some(gpu_mesh))) = self.meshes.get(mesh, bucket) {
                        bind(pass, Kind::HaloMaskMeshes);
                        pass.set_bind_group(1, self.ramps, &[]);
                        pass.set_vertex_buffer(0, gpu_mesh.vertices.slice(..));
                        let slice =
                            instance_slice(self.mask_instances, &draw.instances, INSTANCE_BYTES);
                        pass.set_vertex_buffer(1, slice);
                        pass.set_index_buffer(
                            gpu_mesh.indices.slice(..),
                            wgpu::IndexFormat::Uint32,
                        );
                        pass.draw_indexed(0..gpu_mesh.count, 0, 0..count);
                    }
                }
                Source::Page(page) | Source::SwayPage(page) => {
                    let page = self.pages[page as usize].as_ref().expect("a loaded page");
                    let directed = page.maps && setup.direction.is_some() && !setup.count;
                    bind(
                        pass,
                        match (directed, setup.velocity, page.heights) {
                            (true, true, false) => Kind::VelDirSprites,
                            (true, false, false) => Kind::DirSprites,
                            (true, true, true) => Kind::VelHeightDirSprites,
                            (true, false, true) => Kind::HeightDirSprites,
                            _ => pick(Kind::Sprites, Kind::LightSprites, Kind::SixLightSprites),
                        },
                    );
                    let flat = page.flat.as_ref().filter(|_| setup.flat_maps && !directed);
                    pass.set_bind_group(1, flat.unwrap_or(&page.bind_group), &[]);
                    pass.set_vertex_buffer(
                        0,
                        instance_slice(self.instances, &draw.instances, INSTANCE_BYTES),
                    );
                    if setup.depth.is_some() {
                        let depths = instance_slice(self.instance_depths, &draw.instances, 16);
                        pass.set_vertex_buffer(1, depths);
                    }
                    // A swaying sprite's strip: two vertices for each of up to 17 rows.
                    let vertices = if matches!(draw.source, Source::SwayPage(_)) {
                        SWAY_VERTICES
                    } else {
                        4
                    };
                    pass.draw(0..vertices, 0..count);
                }
                Source::Halo => {
                    if let (Some(halo), false) = (setup.halo, setup.count) {
                        bind(
                            pass,
                            if setup.velocity {
                                Kind::VelHalos
                            } else {
                                Kind::Halos
                            },
                        );
                        pass.set_bind_group(1, halo, &[]);
                        let stride = crate::batch::HALO_INSTANCE_BYTES;
                        let slice = instance_slice(self.halo_instances, &draw.instances, stride);
                        pass.set_vertex_buffer(0, slice);
                        pass.draw(0..4, 0..count);
                    }
                }
                Source::Distort | Source::DistortPage(_) => {
                    let stride = DISTORTION_INSTANCE_BYTES;
                    let slice = instance_slice(self.distortion_instances, &draw.instances, stride);
                    match draw.source {
                        Source::DistortPage(page) => {
                            bind(pass, Kind::DistortTexture);
                            let page = self.pages[page as usize].as_ref().expect("a loaded page");
                            pass.set_bind_group(1, &page.bind_group, &[]);
                        }
                        _ => {
                            bind(pass, Kind::DistortProcedural);
                        }
                    }
                    pass.set_vertex_buffer(0, slice);
                    pass.draw(0..4, 0..count);
                }
                Source::Font(page) => {
                    if items {
                        bind(pass, moving(Kind::Text));
                        let page = &self.font_pages[page as usize];
                        pass.set_bind_group(1, &page.bind_group, &[]);
                        let stride = TEXT_INSTANCE_BYTES;
                        let slice = instance_slice(self.text_instances, &draw.instances, stride);
                        pass.set_vertex_buffer(0, slice);
                        pass.draw(0..4, 0..count);
                    }
                }
                Source::Mesh { mesh, bucket } => {
                    let Some((_, Some(gpu_mesh))) = self.meshes.get(mesh, bucket) else {
                        timer.end_in_pass(pass, query);
                        continue;
                    };
                    let kinds = (Kind::Meshes, Kind::LightMeshes, Kind::SixLightMeshes);
                    if bind(pass, pick(kinds.0, kinds.1, kinds.2)) {
                        pass.set_bind_group(1, self.ramps, &[]);
                    }
                    pass.set_vertex_buffer(0, gpu_mesh.vertices.slice(..));
                    pass.set_vertex_buffer(
                        1,
                        instance_slice(self.instances, &draw.instances, INSTANCE_BYTES),
                    );
                    if setup.depth.is_some() {
                        let depths = instance_slice(self.instance_depths, &draw.instances, 16);
                        pass.set_vertex_buffer(2, depths);
                    }
                    pass.set_index_buffer(gpu_mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..gpu_mesh.count, 0, 0..count);
                }
                Source::Lights => {
                    if !items {
                        bind(
                            pass,
                            pick(Kind::PointLights, Kind::PointLights, Kind::SixPointLights),
                        );
                        let stride = LIGHT_INSTANCE_BYTES;
                        let slice = instance_slice(self.light_instances, &draw.instances, stride);
                        pass.set_vertex_buffer(0, slice);
                        pass.draw(0..4, 0..count);
                    }
                }
                Source::Glints => {
                    // Glints aren't lights; light passes skip them. They read no art: the
                    // white texel stands in for the page.
                    if items {
                        bind(pass, gi(moving(Kind::Glints)));
                        pass.set_bind_group(1, self.particle_dots, &[]);
                        let stride = crate::glint::GLINT_INSTANCE_BYTES;
                        let slice = instance_slice(self.glint_instances, &draw.instances, stride);
                        pass.set_vertex_buffer(0, slice);
                        pass.draw(0..4, 0..count);
                    }
                }
                Source::Particles(page) => {
                    // Particles aren't lights; light passes skip them.
                    if items {
                        bind(pass, gi(moving(Kind::Particles)));
                        let art = if page == crate::batch::PARTICLE_DOTS {
                            Some(self.particle_dots)
                        } else {
                            self.particle_pages.get(&page)
                        };
                        if let Some(art) = art {
                            pass.set_bind_group(1, art, &[]);
                            pass.set_bind_group(3, self.particle_rows, &[]);
                            let stride = crate::batch::PARTICLE_INSTANCE_BYTES;
                            let slice =
                                instance_slice(self.particle_instances, &draw.instances, stride);
                            pass.set_vertex_buffer(0, slice);
                            let range = draw.instances.start as usize..draw.instances.end as usize;
                            let slots = self.particle_slots[range]
                                .iter()
                                .copied()
                                .max()
                                .unwrap_or(0);
                            pass.draw(0..6 * slots, 0..count);
                        }
                    }
                }
                Source::Rays => {
                    bind(pass, pick(Kind::Rays, Kind::LightRays, Kind::SixLightRays));
                    let stride = RAY_INSTANCE_BYTES;
                    let slice = instance_slice(self.ray_instances, &draw.instances, stride);
                    pass.set_vertex_buffer(0, slice);
                    pass.draw(0..4, 0..count);
                }
                // The projective ground (track G, M5 step 6): a quad over the pass, its textures
                // bound beside the globals and the light buffer. Not a light; a texture that isn't
                // added draws nothing (its bind group isn't made).
                Source::Ground { texture, detail } => {
                    let kind = moving(Kind::Ground);
                    let made = self
                        .pipelines
                        .contains_key(&(kind, setup.format, setup.samples));
                    if let (true, true, Some(textures), Some(instances)) = (
                        items,
                        made,
                        self.ground.binds.get(&(texture, detail)),
                        self.ground.instances.as_ref(),
                    ) {
                        bind(pass, kind);
                        pass.set_bind_group(1, textures, &[]);
                        let stride = crate::ground::GROUND_INSTANCE_BYTES;
                        let slice = instance_slice(instances, &draw.instances, stride);
                        pass.set_vertex_buffer(0, slice);
                        pass.draw(0..4, 0..count);
                    }
                }
            }
            timer.end_in_pass(pass, query);
        }
    }
}

/// A runtime glyph's place: its font page (an index into the renderer's font pages), atlas
/// rectangle and plane rectangle in em.
#[cfg(feature = "runtime-text")]
#[derive(Clone, Copy)]
struct RuntimeGlyph {
    page: u32,
    atlas: [u32; 4],
    plane: [f32; 4],
}

/// Runtime fonts, texts, glyph pages and per-bucket layouts.
#[cfg(feature = "runtime-text")]
struct RuntimeText {
    fonts: RuntimeFonts,
    families: HashMap<FontId, String>,
    texts: HashMap<TextId, (TextSpec, ShapedText)>,
    glyphs: HashMap<(GlyphKey, u32), Option<RuntimeGlyph>>,
    packer: ShelfPacker,
    page_size: u32,
    /// Each runtime page's index in the font pages, its texture and that texture's size.
    pages: Vec<(u32, wgpu::Texture, u32)>,
    layouts: HashMap<(TextId, u32), (TextLayout, u64)>,
    frame: u64,
    resets: u32,
}

#[cfg(feature = "runtime-text")]
impl RuntimeText {
    fn new() -> Self {
        RuntimeText {
            fonts: RuntimeFonts::new(),
            families: HashMap::new(),
            texts: HashMap::new(),
            glyphs: HashMap::new(),
            packer: ShelfPacker::new(1024, 4),
            page_size: 1024,
            pages: Vec::new(),
            layouts: HashMap::new(),
            frame: 0,
            resets: 0,
        }
    }

    /// Forgets every glyph's place and every layout; pages are filled again from the top.
    fn clear_glyphs(&mut self) {
        self.glyphs.clear();
        self.packer.reset();
        self.layouts.clear();
    }

    fn layout(&self, id: TextId, drawn: f64) -> Option<(&TextLayout, u32)> {
        let (spec, _) = self.texts.get(&id)?;
        let bucket = size_bucket(spec.size as f64 * drawn)?;
        self.layouts.get(&(id, bucket)).map(|(t, _)| (t, 0))
    }
}

struct GpuMesh {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
    /// Its vertices' bounds in the shape's own units: min x, min y, max x, max y.
    bounds: [f32; 4],
}

/// Gradient ramp rows in one texture, [`RAMP_WIDTH`] texels wide, grown by doubling.
struct Ramps {
    rows: Vec<Option<Vec<u8>>>,
    capacity: u32,
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
}

pub struct Renderer {
    samples: u32,
    pipelines: HashMap<PipelineKey, wgpu::RenderPipeline>,
    depth_pipelines: HashMap<DepthPipelineKey, wgpu::RenderPipeline>,
    mip_pipeline: wgpu::RenderPipeline,
    globals_layout: wgpu::BindGroupLayout,
    page_layout: wgpu::BindGroupLayout,
    /// The particle data texture's layout: one unsigned texture, read in the vertex stage.
    particle_rows_layout: wgpu::BindGroupLayout,
    mip_layout: wgpu::BindGroupLayout,
    ramp_layout: wgpu::BindGroupLayout,
    composite_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    ramp_sampler: wgpu::Sampler,
    composite_sampler: wgpu::Sampler,
    /// GI's JFA seed format and the layout binding a seed target.
    gi_seed_format: wgpu::TextureFormat,
    gi_seed_layout: wgpu::BindGroupLayout,
    /// The layout binding a domain's field, emission and transmittance for its cascades.
    gi_cascade_layout: wgpu::BindGroupLayout,
    /// A tinted level's upper cascade and its colour transmittance.
    gi_tinted_layout: wgpu::BindGroupLayout,
    gi_direction_layout: wgpu::BindGroupLayout,
    /// The layout binding a domain's last surface light and its albedo, for bounce.
    gi_bounce_layout: wgpu::BindGroupLayout,
    /// Whether this device renders `Rgba16Float`, which GI's cascades need (until M6).
    gi_supported: bool,
    params_layout: wgpu::BindGroupLayout,
    light_layout: wgpu::BindGroupLayout,
    /// Read where a pass has no light buffer (all black).
    no_light: LightTarget,
    /// A 1×1 black texture: missing light buffers and map pages.
    black: wgpu::TextureView,
    /// Each atlas page reads one ([`page_alpha_index`]): whether its color is straight (compressed
    /// pages), premultiplied after sampling, and whether it is pixel art, sampled sharp-bilinear.
    page_alpha: [wgpu::Buffer; 4],
    /// Atlas pages: color, sampler, and six-way maps A and B.
    sprite_page_layout: wgpu::BindGroupLayout,
    /// Renders map pages' mip levels (linear `Rgba8Unorm`).
    map_mip_pipeline: wgpu::RenderPipeline,
    /// Each pass's globals: the output's, each group's, then each group's light pass.
    globals: Slots,
    /// Each offscreen pass's parameters.
    params: Slots,
    instances: Option<wgpu::Buffer>,
    text_instances: Option<wgpu::Buffer>,
    light_instances: Option<wgpu::Buffer>,
    ray_instances: Option<wgpu::Buffer>,
    /// Particle emitters' instances and slots, and their art's bind groups (`docs/spec/particles.md`).
    particle_instances: Option<wgpu::Buffer>,
    /// The particle data texture (`crate::batch::ParticleRow`s), its bind group and its rows.
    particle_rows: Option<(wgpu::Texture, wgpu::BindGroup, u32)>,
    /// Compute particles' GPU state (`DECISIONS.md`, "3c step 8, compute particles on native").
    sims: crate::simulation::SimGpu,
    /// The [`crate::simulation::SimGpu::version`] the particle rows' bind group was made with.
    particle_rows_sims: u64,
    /// A game's own particle cap ([`Renderer::set_particle_cap`]); none for its tier's.
    particle_cap: Option<u32>,
    /// This frame's share of particles every emitter keeps under the cap.
    particle_keep: f32,
    particle_slots: Vec<u32>,
    particle_pages: HashMap<u32, wgpu::BindGroup>,
    glint_instances: Option<wgpu::Buffer>,
    particle_dots: Option<wgpu::BindGroup>,
    /// Projective grounds' textures and instances (track G, M5 step 6).
    ground: crate::ground::GroundGpu,
    hdr: bool,
    /// HDR display output's levels, when on: the output target is then `HDR_OUTPUT_FORMAT`.
    hdr_output: Option<Levels>,
    groups: Vec<LayerGroup>,
    /// Each drawn group's target, by its place in the frame's groups; kept between frames.
    group_targets: Vec<Option<Offscreen>>,
    /// Each blurred group's scratch target, between its blur's two directions.
    group_scratch: Vec<Option<Offscreen>>,
    /// Each group's light buffer, for groups with lights.
    group_lights: Vec<Option<LightTarget>>,
    /// Each distorting group's offset buffer, at half its target's size.
    group_offsets: Vec<Option<Offscreen>>,
    /// Each rippling water group's ripple buffer, at half its target's size
    /// (`docs/spec/water.md`).
    group_ripples: Vec<Option<Offscreen>>,
    /// Each GI group with water: a copy of its domain's emission, which the water mirrors.
    gi_water: Vec<Option<Offscreen>>,
    /// Each group with light shafts: its mask, a shaft's disc and the group's result, at half
    /// the target's size (`docs/spec/shafts.md`).
    shaft_targets: Vec<Option<[Offscreen; 3]>>,
    /// Each moving group's velocity target, its tile maxima and their neighbourhood maxima.
    group_motion: Vec<Option<[Offscreen; 3]>>,
    /// Whether the device has motion blur: not the WebGL2 tier, with float targets and two
    /// color attachments.
    motion_blur: bool,
    /// Whether motion blur is turned on (`Renderer::set_motion_blur`); only where supported.
    motion_blur_on: bool,
    /// The second scene target, which distortion resamples the scene into.
    scene_target_b: Option<Offscreen>,
    /// Whether the device renders, blends and filters offset buffers ([`OFFSET_FORMAT`], the
    /// float targets of [`crate::gpu::Capabilities`]).
    distortion: bool,
    distortion_instances: Option<wgpu::Buffer>,
    water_instances: Option<wgpu::Buffer>,
    /// Outlines and glows, and the silhouettes they're measured from ([`crate::halo`]).
    halo_instances: Option<wgpu::Buffer>,
    mask_instances: Option<wgpu::Buffer>,
    /// Each group with halos: its mask and the jump flood's two targets.
    group_halos: Vec<Option<[Offscreen; 3]>>,
    scene_target: Option<Offscreen>,
    /// Grading LUTs by id, as 3D textures; the layout and sampler that read two of them.
    luts: HashMap<LutId, wgpu::TextureView>,
    lut_layout: wgpu::BindGroupLayout,
    lut_sampler: wgpu::Sampler,
    /// Read in the final pass where there is no grade or bloom.
    no_lut: wgpu::TextureView,
    no_bloom: wgpu::BindGroup,
    /// Bloom's source (the scene's blooming part) and its chain of mips.
    bloom_source: Option<Offscreen>,
    bloom_mips: Vec<Option<Offscreen>>,
    fonts: HashMap<FontId, (Font, u32)>,
    font_pages: Vec<Page>,
    texts: HashMap<TextId, (TextLayout, u32)>,
    #[cfg(feature = "runtime-text")]
    runtime: RuntimeText,
    pages: Vec<Option<Page>>,
    atlases: Vec<Option<LoadedAtlas>>,
    regions: HashMap<TextureId, Region>,
    shapes: HashMap<MeshId, StoredShape>,
    /// Images' and shapes' art, for sizing GI's discs. Packed pages' images aren't known here.
    /// GI's automatic quality, when its preset is Auto; its current level is in `gi`'s preset.
    gi_auto: Option<crate::gi::internal::GiAuto>,
    /// A level stored for this machine by an earlier run.
    gi_auto_stored: Option<usize>,
    gi_device: (Tier, wgpu::DeviceType),
    gi_max_side: u32,
    /// The display's frame period, for GI's automatic quality.
    frame_period_ms: f32,
    gi_art: HashMap<TextureId, crate::gi::internal::GiArt>,
    gi_mesh_art: HashMap<MeshId, crate::gi::internal::GiArt>,
    /// Each shape's area, for weighing a mesh's light ("3b-GI's cost").
    mesh_areas: HashMap<MeshId, f32>,
    /// Each shape's mesh per zoom bucket, with the boil frame a pen shape was drawn for.
    meshes: BucketCache<(i64, Option<GpuMesh>)>,
    ramps: Ramps,
    /// One MSAA color target per format and size, shared by the passes that draw into that
    /// format and size; those a frame doesn't use are dropped.
    msaa: HashMap<(wgpu::TextureFormat, (u32, u32)), wgpu::TextureView>,
    /// Depth-pass groups' shared depth targets by size and samples (M4 step 8).
    depth_targets: HashMap<((u32, u32), u32), wgpu::TextureView>,
    /// Each instance's depth record, normalized for its group (M4 step 8).
    instance_depths: Option<wgpu::Buffer>,
    clock: Option<Box<dyn Clock>>,
    timings: Option<FrameTimings>,
    last_start: Option<u64>,
    gpu_timer: GpuTimer,
    /// The last 30 frames' CPU totals and GPU frame times, for the overlay.
    cpu_history: VecDeque<f64>,
    gpu_history: VecDeque<f64>,
    overlay: Option<Overlay>,
    /// How far the overlay sits from the frame's edges, in logical pixels.
    overlay_margin: f64,
    overlay_text: Option<String>,
    /// Each loaded texture's alpha mask, for the coverage report.
    masks: HashMap<TextureId, Mask>,
    /// Each loaded texture's full-size edge profile, for the scene lint.
    edges: HashMap<TextureId, Edges>,
    /// Whether frames draw as the overdraw heat map, and its count target.
    overdraw: bool,
    /// 2D global illumination's settings ([`crate::gi`]); none: off.
    gi: Option<crate::gi::Gi>,
    /// Each layer group's GI inject targets, by its place in the frame.
    gi_inputs: Vec<Option<GiInputs>>,
    /// Frames rendered, for the cascades' upper levels marching every other one.
    gi_frame: u64,
    /// The GI debug view drawn in place of GI groups' items, if any.
    gi_debug: Option<crate::gi::GiDebug>,
    overdraw_target: Option<Offscreen>,
    /// The last rendered frame's passes and target memory.
    frame_cost: Option<FrameCost>,
    /// Whether [`Renderer::compile_pipelines`] has run: from then on a change of HDR or HDR
    /// output compiles everything for the new formats at once too (`DECISIONS.md`, "Track G,
    /// the first-hit stall: shaders compile at game load").
    compile_all: bool,
    /// GI was set after [`Renderer::compile_pipelines`]: the next frame compiles first.
    compile_pending: bool,
    /// Whether a frame is being drawn, and how many pipelines frames have had to make.
    in_frame: bool,
    frame_pipelines: usize,
    /// Whether frames' debug overlay shapes are drawn (track A); hidden until set otherwise.
    #[cfg(feature = "debug-view")]
    debug_shown: bool,
}

/// How many frames the overlay averages.
const OVERLAY_FRAMES: usize = 30;

fn push_history(history: &mut VecDeque<f64>, value: f64) {
    history.push_back(value);
    if history.len() > OVERLAY_FRAMES {
        history.pop_front();
    }
}

fn mean(history: &VecDeque<f64>) -> Option<f64> {
    (!history.is_empty()).then(|| history.iter().sum::<f64>() / history.len() as f64)
}

fn texture_entry(binding: u32, filterable: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

struct PipelineDesc<'a> {
    label: &'a str,
    /// The fragment entry point.
    entry: &'a str,
    format: wgpu::TextureFormat,
    source: &'a str,
    layouts: &'a [Option<&'a wgpu::BindGroupLayout>],
    buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    topology: wgpu::PrimitiveTopology,
    blend: Option<wgpu::BlendState>,
    samples: u32,
    /// A depth pass variant (M4 step 8): sprites and meshes only; none for everything else.
    depth: Option<DepthMode>,
}

fn create_pipeline(gpu: &Gpu, desc: PipelineDesc) -> wgpu::RenderPipeline {
    create_pipeline_into(gpu, desc, 1)
}

/// A pipeline writing `targets` color targets of the same format and blend.
fn create_pipeline_into(gpu: &Gpu, desc: PipelineDesc, targets: usize) -> wgpu::RenderPipeline {
    let target = wgpu::ColorTargetState {
        format: desc.format,
        blend: desc.blend,
        write_mask: wgpu::ColorWrites::ALL,
    };
    create_pipeline_with(gpu, desc, vec![Some(target); targets])
}

/// A pipeline writing `targets`.
fn create_pipeline_with(
    gpu: &Gpu,
    desc: PipelineDesc,
    targets: Vec<Option<wgpu::ColorTargetState>>,
) -> wgpu::RenderPipeline {
    // A depth pass variant (M4 step 8): its shader takes each instance's depth record from a
    // second instance buffer and writes clip-space z from it.
    let depth_attributes = wgpu::vertex_attr_array![15 => Float32x4];
    let (source, buffers);
    let desc = match desc.depth {
        Some(mode) => {
            source = depth_source(desc.source, mode, desc.samples);
            let mut all = desc.buffers.to_vec();
            all.push(Some(wgpu::VertexBufferLayout {
                array_stride: 16,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &depth_attributes,
            }));
            buffers = all;
            PipelineDesc {
                source: &source,
                buffers: &buffers,
                ..desc
            }
        }
        None => desc,
    };
    // Made once per device and shared by its renderers (`DECISIONS.md`, "Test speed").
    let key = crate::gpu::PipelineKey {
        source: desc.source.into(),
        label: desc.label.to_string(),
        entry: desc.entry.to_string(),
        layouts: desc.layouts.iter().map(|l| l.cloned()).collect(),
        buffers: desc
            .buffers
            .iter()
            .map(|b| {
                b.as_ref()
                    .map(|b| (b.array_stride, b.step_mode, b.attributes.to_vec()))
            })
            .collect(),
        topology: desc.topology,
        targets: targets.clone(),
        samples: desc.samples,
        depth: match desc.depth {
            None => 0,
            Some(DepthMode::Test) => 1,
            Some(DepthMode::Write) => 2,
        },
    };
    gpu.render_pipeline(key, || compile_pipeline(gpu, desc, targets))
}

/// A sprite or mesh shader's depth pass variant (M4 step 8): each instance's depth record
/// (`batch::Batches::instance_depth`, normalized for its group: depth at the quad's (0, 0) corner or
/// the mesh's origin, its change across and down, flags) at location 15, and clip-space z from it;
/// unkeyed instances (flags 0) at 0, in front. A marked sprite at 1 sample alpha-tests at 0.5.
fn depth_source(source: &str, mode: DepthMode, samples: u32) -> String {
    let local = if source.contains("fn vs(v: Vertex") {
        "v.position"
    } else {
        "corner"
    };
    // The instance struct (the first, the item shader's own) gains the record.
    let flash = "    @location(11) flash: vec4<f32>,\n};";
    let with_depth = "    @location(11) flash: vec4<f32>,\n    @location(15) depth: vec4<f32>,\n};";
    // The vertex stage's clip-space z, 0 today, comes from it.
    let flat_z = "        0.0,\n        1.0,\n    );";
    let depth_z = format!("        depth_z(i.depth, {local}),\n        1.0,\n    );");
    let mut s = source
        .replacen(flash, with_depth, 1)
        .replacen(flat_z, &depth_z, 1);
    if mode == DepthMode::Write && samples == 1 {
        let plain = "    return select(c, vec4(c.rgb * c.a, c.a), page_alpha.x > 0.5);\n}";
        let tested = "    let color = select(c, vec4(c.rgb * c.a, c.a), page_alpha.x > 0.5);\n    \
                      if color.a < 0.5 {\n        discard;\n    }\n    return color;\n}";
        s = s.replacen(plain, tested, 1);
    }
    s + "\nfn depth_z(d: vec4<f32>, p: vec2<f32>) -> f32 {\n    if d.w < 0.5 {\n        return 0.0;\n    }\n    \
         return clamp(d.x + d.y * p.x + d.z * p.y, 0.0, 1.0);\n}\n"
}

/// Compiles a pipeline writing `targets`.
fn compile_pipeline(
    gpu: &Gpu,
    desc: PipelineDesc,
    targets: Vec<Option<wgpu::ColorTargetState>>,
) -> wgpu::RenderPipeline {
    let device = &gpu.device;
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(desc.label),
        source: wgpu::ShaderSource::Wgsl(desc.source.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(desc.label),
        bind_group_layouts: desc.layouts,
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(desc.label),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: desc.buffers,
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some(desc.entry),
            compilation_options: Default::default(),
            targets: &targets,
        }),
        primitive: wgpu::PrimitiveState {
            topology: desc.topology,
            ..Default::default()
        },
        depth_stencil: desc.depth.map(|mode| wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(mode == DepthMode::Write),
            depth_compare: Some(match mode {
                DepthMode::Write => wgpu::CompareFunction::Less,
                DepthMode::Test => wgpu::CompareFunction::LessEqual,
            }),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: desc.samples,
            // Marked nodes' soft edges at 4 samples (`DECISIONS.md`, track G "M4 depth").
            alpha_to_coverage_enabled: desc.depth == Some(DepthMode::Write) && desc.samples > 1,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}

fn extent((width, height): (u32, u32)) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    }
}

impl Renderer {
    /// A renderer with [`DEFAULT_SAMPLES`] MSAA samples.
    pub fn new(gpu: &Gpu) -> Self {
        Renderer::with_samples(gpu, DEFAULT_SAMPLES).expect("4x MSAA on the render target")
    }

    /// A renderer with 1 or 4 MSAA samples.
    pub fn with_samples(gpu: &Gpu, samples: u32) -> Result<Self, String> {
        if samples != 1 && samples != 4 {
            return Err(format!("the sample count must be 1 or 4, not {samples}"));
        }
        let features = gpu.adapter.get_texture_format_features(TARGET_FORMAT);
        if !features.flags.sample_count_supported(samples) {
            return Err(format!("this adapter can't draw {samples}x MSAA targets"));
        }
        let device = &gpu.device;
        let globals_layout = slots_layout(gpu, "globals", GLOBALS_BYTES);
        let params_layout = slots_layout(gpu, "offscreen pass", PARAMS_BYTES);
        let light_layout = gpu.bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("light buffer"),
            entries: &[
                texture_entry(0, false),
                texture_entry(1, false),
                texture_entry(2, false),
                texture_entry(3, false),
            ],
        });
        let black = black_texture(gpu);
        let page_alpha =
            [(0.0f32, 0.0f32), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].map(|(straight, sharp)| {
                let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("page alpha"),
                    size: 16,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let bytes: Vec<u8> = [straight, sharp, 0.0, 0.0]
                    .iter()
                    .flat_map(|v| v.to_le_bytes())
                    .collect();
                gpu.queue.write_buffer(&buffer, 0, &bytes);
                buffer
            });
        let lut_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D3,
                multisampled: false,
            },
            count: None,
        };
        let lut_layout = gpu.bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("grading luts"),
            entries: &[lut_entry(0), lut_entry(1), sampler_entry(2)],
        });
        let lut_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("grading luts"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let no_lut = lut_texture(gpu, &Lut::identity(2));
        let no_light = light_targets(gpu, &light_layout, &black, LIGHT_FORMAT_8BIT, (1, 1), false);
        let sprite_page_layout = gpu.bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("atlas page"),
            entries: &[
                texture_entry(0, true),
                sampler_entry(1),
                texture_entry(2, true),
                texture_entry(3, true),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let page_layout = gpu.bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("atlas page"),
            entries: &[texture_entry(0, true), sampler_entry(1)],
        });
        let particle_rows_layout = gpu.bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("particle rows"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // Simulated particles' state (`crate::simulation`), read with textureLoad.
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let ramp_layout = gpu.bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gradient ramps"),
            entries: &[texture_entry(0, true), sampler_entry(1)],
        });
        let mip_layout = gpu.bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mip source"),
            entries: &[texture_entry(0, false)],
        });
        let composite_layout = gpu.bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("offscreen layer"),
            entries: &[texture_entry(0, true), sampler_entry(1)],
        });
        let gi_tinted_layout = gpu.bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gi tinted cascade"),
            entries: &[
                texture_entry(0, true),
                sampler_entry(1),
                texture_entry(2, true),
            ],
        });
        let mip_pipeline = create_pipeline(
            gpu,
            PipelineDesc {
                label: "mip levels",
                entry: "fs",
                format: TARGET_FORMAT,
                source: MIP_SHADER,
                layouts: &[Some(&mip_layout)],
                buffers: &[],
                topology: wgpu::PrimitiveTopology::TriangleList,
                blend: None,
                samples: 1,
                depth: None,
            },
        );
        let map_mip_pipeline = create_pipeline(
            gpu,
            PipelineDesc {
                label: "mip levels",
                entry: "fs",
                format: LIGHT_FORMAT_8BIT,
                source: MIP_SHADER,
                layouts: &[Some(&mip_layout)],
                buffers: &[],
                topology: wgpu::PrimitiveTopology::TriangleList,
                blend: None,
                samples: 1,
                depth: None,
            },
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("atlas pages"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let ramp_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("gradient ramps"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let composite_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("offscreen layers"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        // GI's JFA seeds: integer texel coordinates where `Rg16Uint` renders, else `Rg32Float`
        // (`DECISIONS.md`, "3b-GI M2").
        let uint = gpu
            .adapter
            .get_texture_format_features(wgpu::TextureFormat::Rg16Uint);
        let usages = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let gi_seed_format = if uint.allowed_usages.contains(usages) {
            wgpu::TextureFormat::Rg16Uint
        } else {
            wgpu::TextureFormat::Rg32Float
        };
        // The cascades read the field, emission and transmittance together.
        let gi_texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let gi_cascade_layout = gpu.bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gi cascade inputs"),
            entries: &[
                gi_texture(0),
                gi_texture(1),
                gi_texture(2),
                gi_texture(3),
                gi_texture(4),
                // A height-aware domain's heights (M10), else a texel standing in.
                gi_texture(5),
            ],
        });
        let gi_direction_layout = gpu.bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gi direction"),
            entries: &[
                gi_texture(0),
                gi_texture(1),
                gi_texture(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let gi_bounce_layout = gpu.bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gi bounce inputs"),
            entries: &[gi_texture(0), gi_texture(1)],
        });
        let gi_seed_layout = gpu.bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gi seeds"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: if gi_seed_format == wgpu::TextureFormat::Rg16Uint {
                        wgpu::TextureSampleType::Uint
                    } else {
                        wgpu::TextureSampleType::Float { filterable: false }
                    },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let no_bloom = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("no bloom"),
            layout: &composite_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&black),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&composite_sampler),
                },
            ],
        });
        let globals = Slots::new(gpu, &globals_layout, GLOBALS_BYTES, 1);
        let params = Slots::new(gpu, &params_layout, PARAMS_BYTES, 1);
        let ramps = Ramps::new(gpu, &ramp_layout, &ramp_sampler, 1);
        let caps = gpu.capabilities();
        let mut renderer = Renderer {
            samples,
            pipelines: HashMap::new(),
            depth_pipelines: HashMap::new(),
            mip_pipeline,
            globals_layout,
            page_layout,
            particle_rows_layout,
            mip_layout,
            ramp_layout,
            composite_layout,
            sampler,
            ramp_sampler,
            composite_sampler,
            gi_seed_format,
            gi_seed_layout,
            gi_cascade_layout,
            gi_tinted_layout,
            gi_direction_layout,
            gi_bounce_layout,
            gi_supported: caps.half_float_targets,
            params_layout,
            light_layout,
            no_light,
            black,
            page_alpha,
            sprite_page_layout,
            map_mip_pipeline,
            globals,
            params,
            instances: None,
            text_instances: None,
            light_instances: None,
            ray_instances: None,
            particle_instances: None,
            particle_rows: None,
            sims: crate::simulation::SimGpu::new(gpu),
            particle_rows_sims: 0,
            particle_cap: None,
            particle_keep: 1.0,
            particle_slots: Vec::new(),
            glint_instances: None,
            particle_pages: HashMap::new(),
            ground: crate::ground::GroundGpu::default(),
            particle_dots: None,
            hdr: hdr_support(gpu, samples).is_ok(),
            hdr_output: None,
            groups: Vec::new(),
            group_targets: Vec::new(),
            group_scratch: Vec::new(),
            group_lights: Vec::new(),
            group_offsets: Vec::new(),
            group_ripples: Vec::new(),
            gi_water: Vec::new(),
            shaft_targets: Vec::new(),
            group_motion: Vec::new(),
            // Motion blur skips the WebGL2 tier (`DECISIONS.md`, "Motion blur"); its velocity
            // target is an `Rg16Float` buffer written beside the color one.
            motion_blur: caps.tier != Tier::WebGl2
                && caps.float_targets
                && caps.color_attachments >= 2,
            motion_blur_on: true,
            scene_target_b: None,
            distortion: caps.float_targets,
            distortion_instances: None,
            water_instances: None,
            halo_instances: None,
            mask_instances: None,
            group_halos: Vec::new(),
            scene_target: None,
            bloom_source: None,
            bloom_mips: Vec::new(),
            luts: HashMap::new(),
            lut_layout,
            lut_sampler,
            no_lut,
            no_bloom,
            fonts: HashMap::new(),
            font_pages: Vec::new(),
            texts: HashMap::new(),
            #[cfg(feature = "runtime-text")]
            runtime: RuntimeText::new(),
            pages: Vec::new(),
            atlases: Vec::new(),
            regions: HashMap::new(),
            shapes: HashMap::new(),
            gi_auto: None,
            gi_auto_stored: None,
            gi_device: (caps.tier, gpu.adapter.get_info().device_type),
            gi_max_side: gpu.device.limits().max_texture_dimension_2d,
            frame_period_ms: 1000.0 / 60.0,
            gi_art: HashMap::new(),
            gi_mesh_art: HashMap::new(),
            mesh_areas: HashMap::new(),
            meshes: BucketCache::default(),
            ramps,
            msaa: HashMap::new(),
            depth_targets: HashMap::new(),
            instance_depths: None,
            clock: None,
            timings: None,
            last_start: None,
            gpu_timer: GpuTimer::new(gpu),
            cpu_history: VecDeque::new(),
            gpu_history: VecDeque::new(),
            overlay: None,
            overlay_margin: DEFAULT_OVERLAY_MARGIN,
            overlay_text: None,
            masks: HashMap::new(),
            edges: HashMap::new(),
            overdraw: false,
            gi: None,
            gi_inputs: Vec::new(),
            gi_frame: 0,
            gi_debug: None,
            overdraw_target: None,
            frame_cost: None,
            compile_all: false,
            compile_pending: false,
            in_frame: false,
            frame_pipelines: 0,
            #[cfg(feature = "debug-view")]
            debug_shown: false,
        };
        for kind in ITEM_KINDS {
            renderer.pipeline(gpu, kind, TARGET_FORMAT, samples);
        }
        Ok(renderer)
    }

    pub fn samples(&self) -> u32 {
        self.samples
    }

    /// Whether motion blur draws: on backends other than GL (WebGL2 is the baseline tier).
    pub fn motion_blur_supported(&self) -> bool {
        self.motion_blur
    }

    /// Whether scenes' motion blur draws: supported and not turned off.
    pub fn motion_blur(&self) -> bool {
        self.motion_blur && self.motion_blur_on
    }

    /// Turns motion blur on or off for every scene (`DECISIONS.md`, "3b-P gate, quality tiers in
    /// the API"): off, scenes' motion blur settings are ignored and its passes and targets aren't
    /// made. Turning it on fails where it isn't supported ([`Renderer::motion_blur_supported`]).
    pub fn set_motion_blur(&mut self, on: bool) -> Result<(), String> {
        if on && !self.motion_blur {
            return Err("motion blur isn't supported on this device".into());
        }
        self.motion_blur_on = on;
        Ok(())
    }

    /// Whether frames render in HDR. A new renderer does where the device can
    /// ([`hdr_support`]).
    pub fn hdr(&self) -> bool {
        self.hdr
    }

    /// Turns HDR on or off. Turning it on fails, leaving it off, where the device can't render
    /// the HDR formats with this renderer's samples.
    pub fn set_hdr(&mut self, gpu: &Gpu, on: bool) -> Result<(), String> {
        if on {
            hdr_support(gpu, self.samples)?;
        } else if self.hdr_output.is_some() {
            return Err("HDR output needs HDR rendering: turn HDR output off first".into());
        }
        self.hdr = on;
        if self.compile_all {
            self.compile_pipelines(gpu);
        }
        Ok(())
    }

    /// HDR display output's levels, when it's on.
    pub fn hdr_output(&self) -> Option<Levels> {
        self.hdr_output
    }

    /// Turns HDR display output on at `levels`, or off (`DECISIONS.md`, "3b-P step 6 plan").
    /// While on, frames render into `HDR_OUTPUT_FORMAT` targets: linear, 1.0 = paper white,
    /// highlights lifted toward the peak by the EETF, the UI at paper white. It needs HDR
    /// rendering ([`Renderer::hdr`]).
    pub fn set_hdr_output(&mut self, gpu: &Gpu, levels: Option<Levels>) -> Result<(), String> {
        if levels.is_some() {
            if !self.hdr {
                return Err("HDR output needs HDR rendering, which is off on this renderer".into());
            }
            for kind in ITEM_KINDS {
                self.pipeline(gpu, kind, HDR_OUTPUT_FORMAT, self.samples);
            }
        }
        self.hdr_output = levels;
        if self.compile_all {
            self.compile_pipelines(gpu);
        }
        Ok(())
    }

    /// The output target's format: `HDR_OUTPUT_FORMAT` with HDR output on, else `TARGET_FORMAT`.
    pub fn output_format(&self) -> wgpu::TextureFormat {
        if self.hdr_output.is_some() {
            HDR_OUTPUT_FORMAT
        } else {
            TARGET_FORMAT
        }
    }

    /// The layer groups, back to front.
    pub fn groups(&self) -> &[LayerGroup] {
        &self.groups
    }

    /// Sets the layer groups (checked, sorted and rounded by [`validate`]); none draws the
    /// whole world as one.
    pub fn set_groups(&mut self, groups: Vec<LayerGroup>) -> Result<(), String> {
        self.groups = validate(&groups)?;
        Ok(())
    }

    /// Makes the pipeline for `kind` into `format` with `samples` samples on first use.
    fn pipeline(&mut self, gpu: &Gpu, kind: Kind, format: wgpu::TextureFormat, samples: u32) {
        self.pipeline_depth(gpu, kind, format, samples, None);
    }

    /// [`Self::pipeline`], or with `depth` its depth pass variant (M4 step 8: sprites and meshes).
    fn pipeline_depth(
        &mut self,
        gpu: &Gpu,
        kind: Kind,
        format: wgpu::TextureFormat,
        samples: u32,
        depth: Option<DepthMode>,
    ) {
        let made = match depth {
            None => self.pipelines.contains_key(&(kind, format, samples)),
            Some(mode) => self
                .depth_pipelines
                .contains_key(&(kind, format, samples, mode)),
        };
        if made {
            return;
        }
        let sprite_attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4,
            5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4, 9 => Float32x2,
            10 => Float32x2, 11 => Float32x4, 12 => Float32x4
        ];
        let distortion_attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4
        ];
        let gi_mark_attributes = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32];
        let glint_attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4
        ];
        let ground_attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4,
            5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4, 9 => Float32x4,
            10 => Float32x4, 11 => Float32x4, 12 => Float32x4, 13 => Float32x4
        ];
        let ground_layout = crate::ground::layout(gpu);
        let water_attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4,
            5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4
        ];
        let point_light_attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x4, 2 => Float32x4
        ];
        let particle_attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x2, 2 => Uint32x4, 3 => Float32x4, 4 => Float32x4,
            5 => Float32x4
        ];
        let ray_attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4,
            5 => Float32x4
        ];
        let vertex_attributes = wgpu::vertex_attr_array![
            0 => Float32x2, 1 => Float32x4, 2 => Float32x2
        ];
        // The instance's UV rectangle (bytes 24 to 40) is unused by meshes.
        let instance_attributes = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 0,
                shader_location: 3,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 16,
                shader_location: 4,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 40,
                shader_location: 5,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 56,
                shader_location: 6,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 72,
                shader_location: 7,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 88,
                shader_location: 8,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 120,
                shader_location: 9,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 136,
                shader_location: 10,
            },
            // The flash (bytes 152 to 168), after the gloss meshes don't read.
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 152,
                shader_location: 11,
            },
        ];
        let halo_attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4,
            5 => Float32x4
        ];
        let text_attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4,
            5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4, 9 => Float32x4
        ];
        let over = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let item_layouts = |second| {
            [
                Some(&self.globals_layout),
                Some(second),
                Some(&self.light_layout),
            ]
        };
        let light_layouts = |second| [Some(&self.globals_layout), Some(second)];
        // A six-way kind is its light kind into four targets, through its six-way entry point.
        // A velocity kind is its item kind writing a velocity target too. A count kind is its
        // item kind adding a count.
        let asked = kind;
        // Some(whether it has height maps) for a kind reading GI's direction.
        let (kind, direction) = match kind {
            Kind::DirSprites => (Kind::Sprites, Some(false)),
            Kind::VelDirSprites => (Kind::VelSprites, Some(false)),
            Kind::HeightDirSprites => (Kind::Sprites, Some(true)),
            Kind::VelHeightDirSprites => (Kind::VelSprites, Some(true)),
            other => (other, None),
        };
        let (kind, gi) = match kind {
            Kind::GiSprites(t) => (Kind::Sprites, Some(t)),
            Kind::GiMeshes(t) => (Kind::Meshes, Some(t)),
            Kind::GiText(t) => (Kind::Text, Some(t)),
            Kind::GiRays(t) => (Kind::Rays, Some(t)),
            Kind::GiParticles(t) => (Kind::Particles, Some(t)),
            other => (other, None),
        };
        let (kind, count) = match kind {
            Kind::CountSprites => (Kind::Sprites, true),
            Kind::CountMeshes => (Kind::Meshes, true),
            Kind::CountText => (Kind::Text, true),
            Kind::CountRays => (Kind::Rays, true),
            Kind::CountParticles => (Kind::Particles, true),
            Kind::CountGlints => (Kind::Glints, true),
            Kind::CountGround => (Kind::Ground, true),
            other => (other, false),
        };
        let (kind, velocity) = match kind {
            Kind::VelSprites => (Kind::Sprites, true),
            Kind::VelMeshes => (Kind::Meshes, true),
            Kind::VelText => (Kind::Text, true),
            Kind::VelRays => (Kind::Rays, true),
            Kind::VelHalos => (Kind::Halos, true),
            Kind::VelParticles => (Kind::Particles, true),
            Kind::VelGlints => (Kind::Glints, true),
            Kind::VelGround => (Kind::Ground, true),
            other => (other, false),
        };
        let requested = match (velocity, kind) {
            (true, Kind::Sprites) => Kind::VelSprites,
            (true, Kind::Meshes) => Kind::VelMeshes,
            (true, Kind::Text) => Kind::VelText,
            (true, Kind::Halos) => Kind::VelHalos,
            (true, Kind::Particles) => Kind::VelParticles,
            (true, Kind::Glints) => Kind::VelGlints,
            (true, Kind::Ground) => Kind::VelGround,
            (true, _) => Kind::VelRays,
            (false, other) => other,
        };
        let (kind, six) = match kind {
            Kind::SixLightSprites => (Kind::LightSprites, true),
            Kind::SixLightMeshes => (Kind::LightMeshes, true),
            Kind::SixPointLights => (Kind::PointLights, true),
            Kind::SixLightRays => (Kind::LightRays, true),
            other => (other, false),
        };
        let key = if count || gi.is_some() || direction.is_some() {
            asked
        } else if velocity {
            requested
        } else if six {
            match kind {
                Kind::LightSprites => Kind::SixLightSprites,
                Kind::LightMeshes => Kind::SixLightMeshes,
                Kind::PointLights => Kind::SixPointLights,
                _ => Kind::SixLightRays,
            }
        } else {
            kind
        };
        let source = match kind {
            Kind::Sprites | Kind::LightSprites => format!(
                "{SPRITE_SHADER}{LIGHT_SHADER}{SIX_OUT_SHADER}{FOG_SHADER}{VELOCITY_SHADER}{COUNT_FS}"
            ),
            Kind::Meshes | Kind::LightMeshes => format!(
                "{MESH_SHADER}{LIGHT_SHADER}{SIX_OUT_SHADER}{FOG_SHADER}{VELOCITY_SHADER}{COUNT_FS}"
            ),
            Kind::Text => {
                format!("{TEXT_SHADER}{LIGHT_SHADER}{FOG_SHADER}{VELOCITY_SHADER}{COUNT_FS}")
            }
            Kind::PointLights | Kind::GiDepthLights => {
                format!("{POINT_LIGHT_SHADER}{SIX_OUT_SHADER}")
            }
            Kind::Rays | Kind::LightRays => {
                format!("{RAY_SHADER}{NOISE_SHADER}{SIX_OUT_SHADER}{VELOCITY_SHADER}{COUNT_FS}")
            }
            Kind::Particles => {
                format!("{PARTICLE_SHADER}{LIGHT_SHADER}{VELOCITY_SHADER}{COUNT_FS}")
            }
            Kind::Glints => format!(
                "{}{LIGHT_SHADER}{VELOCITY_SHADER}{COUNT_FS}",
                glint_shader()
            ),
            Kind::Ground => format!(
                "{}{LIGHT_SHADER}{FOG_SHADER}{VELOCITY_SHADER}",
                crate::ground::GROUND_SHADER
            ),
            Kind::Heat => format!("{OFFSCREEN_SHADER}{}", heat_fs()),
            Kind::MotionTiles => format!("{OFFSCREEN_SHADER}{}", motion_max_fs(MOTION_TILE, 0)),
            Kind::MotionNeighbors => format!("{OFFSCREEN_SHADER}{}", motion_max_fs(1, 1)),
            Kind::MotionBlur => {
                format!("const TILE: i32 = {MOTION_TILE};\n{OFFSCREEN_SHADER}{MOTION_BLUR_FS}")
            }
            Kind::DistortProcedural | Kind::DistortTexture => {
                format!("{DISTORTION_SHADER}{NOISE_SHADER}")
            }
            Kind::Distort => format!("{OFFSCREEN_SHADER}{DISTORT_FS}"),
            Kind::Ripples => format!("{}{RIPPLES_SHADER}", water_shader()),
            Kind::Mirror => format!("{}{}", water_shader(), water_mirror_shader()),
            Kind::GiMirror => format!("{}{GI_WATER_SHADER}", water_shader()),
            Kind::ShaftDisc | Kind::ShaftBlur | Kind::ShaftAdd => {
                format!("{OFFSCREEN_SHADER}{SHAFT_FS}")
            }
            Kind::HaloMaskSprites => format!(
                "{SPRITE_SHADER}{LIGHT_SHADER}{SIX_OUT_SHADER}{FOG_SHADER}{VELOCITY_SHADER}{COUNT_FS}{HALO_MASK_SPRITE_FS}"
            ),
            Kind::HaloMaskMeshes => format!(
                "{MESH_SHADER}{LIGHT_SHADER}{SIX_OUT_SHADER}{FOG_SHADER}{VELOCITY_SHADER}{COUNT_FS}{HALO_MASK_MESH_FS}"
            ),
            Kind::HaloSeed | Kind::HaloJump => format!("{OFFSCREEN_SHADER}{HALO_JFA_FS}"),
            Kind::Halos | Kind::VelHalos => HALO_SHADER.to_string(),
            Kind::SixLightSprites
            | Kind::SixLightMeshes
            | Kind::SixPointLights
            | Kind::SixLightRays
            | Kind::DirSprites
            | Kind::VelDirSprites
            | Kind::HeightDirSprites
            | Kind::VelHeightDirSprites
            | Kind::VelSprites
            | Kind::VelMeshes
            | Kind::VelText
            | Kind::VelRays
            | Kind::CountSprites
            | Kind::CountMeshes
            | Kind::CountText
            | Kind::CountRays
            | Kind::GiSprites(_)
            | Kind::GiMeshes(_)
            | Kind::GiText(_)
            | Kind::GiRays(_)
            | Kind::VelParticles
            | Kind::CountParticles
            | Kind::GiParticles(_)
            | Kind::VelGlints
            | Kind::CountGlints
            | Kind::VelGround
            | Kind::CountGround => {
                unreachable!("six-way, velocity, count and GI kinds map to their base kinds")
            }
            Kind::Over => format!("{OFFSCREEN_SHADER}{COMPOSITE_FS}"),
            Kind::GiView => format!("{}{GI_VIEW_FS}", turned_offscreen()),
            Kind::GiCascade
            | Kind::GiCascadeLights
            | Kind::GiCascadeTinted
            | Kind::GiCascadeHeights
            | Kind::GiCascadeLightsHeights => format!(
                "const DISC: f32 = {:?};\nconst RAMP: f32 = 2.0;\nconst GRID_CELL: i32 = {};\n{OFFSCREEN_SHADER}{GI_HEIGHTS_WGSL}{GI_CASCADE_FS}{}{}",
                crate::gi::internal::GI_LIGHT_DISC,
                crate::gi::internal::GI_GRID_CELL,
                if kind == Kind::GiCascadeTinted {
                    GI_TINTED_FS
                } else {
                    GI_GREY_FS
                },
                if matches!(kind, Kind::GiCascadeHeights | Kind::GiCascadeLightsHeights) {
                    GI_HEIGHTS_CASCADE_FS
                } else {
                    ""
                }
            ),
            Kind::GiIntegrate => format!("{OFFSCREEN_SHADER}{GI_HEIGHTS_WGSL}{GI_INTEGRATE_FS}"),
            Kind::GiSurface => format!("{OFFSCREEN_SHADER}{GI_HEIGHTS_WGSL}{GI_SURFACE_FS}"),
            Kind::GiRead => format!("{}{GI_HEIGHTS_WGSL}{GI_READ_FS}", turned_offscreen()),
            Kind::GiLitRays => format!(
                "{RAY_SHADER}{NOISE_SHADER}{SIX_OUT_SHADER}{VELOCITY_SHADER}{COUNT_FS}{RAY_GI_LIT_FS}"
            ),
            Kind::GiMarks => GI_MARK_SHADER.to_string(),
            Kind::GiFieldView => format!("{}{GI_FIELD_VIEW_FS}", turned_offscreen()),
            Kind::GiBounceView
            | Kind::GiCascadeView
            | Kind::GiDirectionView
            | Kind::GiThinView
            | Kind::GiHeightsView => {
                format!("{}{GI_HEIGHTS_WGSL}{GI_DEBUG_FS}", turned_offscreen())
            }
            Kind::GiCopy => format!("{OFFSCREEN_SHADER}{GI_COPY_FS}"),
            Kind::GiSeed | Kind::GiJump | Kind::GiDistance => {
                let s = if self.gi_seed_format == wgpu::TextureFormat::Rg16Uint {
                    "u32"
                } else {
                    "f32"
                };
                let stage = match kind {
                    Kind::GiSeed => GI_SEED_FS,
                    Kind::GiJump => GI_JUMP_FS,
                    _ => GI_DISTANCE_FS,
                };
                let far = format!("{:?}", crate::gi::internal::GI_FIELD_REACH as f32);
                gi_field_shader(s, &stage.replace("SEED", s).replace("JFA_FAR", &far))
            }
            Kind::Blur => format!("{OFFSCREEN_SHADER}{BLUR_FS}"),
            Kind::OverBloom => format!("{OFFSCREEN_SHADER}{COMPOSITE_BLOOM_FS}"),
            Kind::BloomFirst => format!("{OFFSCREEN_SHADER}{BLOOM_COMMON}{BLOOM_FIRST_FS}"),
            Kind::BloomDown => format!("{OFFSCREEN_SHADER}{BLOOM_COMMON}{}", bloom_down_fs()),
            Kind::BloomUp => format!("{OFFSCREEN_SHADER}{}", bloom_up_fs()),
            Kind::Final => format!("{OFFSCREEN_SHADER}{}", final_fs()),
        };
        let source = match gi {
            Some(_) => match kind {
                Kind::Sprites => format!("{source}{SPRITE_GI}{GI_FS}"),
                Kind::Meshes => format!("{source}{MESH_GI}{GI_FS}"),
                Kind::Rays => format!("{source}{RAY_GI_FS}"),
                Kind::Particles => format!("{source}{PARTICLE_GI_FS}"),
                _ => format!("{source}{TEXT_GI}{GI_FS}"),
            },
            None => source,
        };
        let source = match direction {
            Some(height) => {
                // Without height maps, a constant: the shader then has no shadow walk at all.
                let has = if height { "light.w < -1.5" } else { "false" };
                format!(
                    "{}{GI_DIRECTION_FS}",
                    source.replace(
                        "// GI_DIRECTION_HOOK",
                        &HOOK_WGSL.replace("HAS_HEIGHT", has)
                    )
                )
            }
            None => source,
        };
        let desc = match kind {
            Kind::Sprites | Kind::LightSprites => PipelineDesc {
                label: "sprites",
                entry: if kind == Kind::Sprites {
                    "fs"
                } else {
                    "fs_light"
                },
                format,
                source: &source,
                layouts: if kind == Kind::Sprites {
                    &item_layouts(&self.sprite_page_layout)
                } else {
                    &light_layouts(&self.sprite_page_layout)
                },
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: INSTANCE_BYTES,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &sprite_attributes,
                })],
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                blend: if kind == Kind::Sprites {
                    over
                } else {
                    Some(ADD)
                },
                samples,
                depth: if kind == Kind::Sprites { depth } else { None },
            },
            Kind::HaloMaskSprites => PipelineDesc {
                label: "halo mask",
                entry: "fs_mask",
                format,
                source: &source,
                layouts: &[Some(&self.globals_layout), Some(&self.sprite_page_layout)],
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: INSTANCE_BYTES,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &sprite_attributes,
                })],
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                blend: None,
                samples,
                depth: None,
            },
            Kind::HaloMaskMeshes => PipelineDesc {
                label: "halo mask",
                entry: "fs_mask",
                format,
                source: &source,
                layouts: &[Some(&self.globals_layout), Some(&self.ramp_layout)],
                buffers: &[
                    Some(wgpu::VertexBufferLayout {
                        array_stride: MESH_VERTEX_BYTES,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &vertex_attributes,
                    }),
                    Some(wgpu::VertexBufferLayout {
                        array_stride: INSTANCE_BYTES,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &instance_attributes,
                    }),
                ],
                topology: wgpu::PrimitiveTopology::TriangleList,
                blend: None,
                samples,
                depth: None,
            },
            Kind::HaloSeed | Kind::HaloJump => PipelineDesc {
                label: if kind == Kind::HaloSeed {
                    "halo seed"
                } else {
                    "halo jfa"
                },
                entry: if kind == Kind::HaloSeed {
                    "fs_seed"
                } else {
                    "fs_jump"
                },
                format,
                source: &source,
                layouts: &[Some(&self.composite_layout), Some(&self.params_layout)],
                buffers: &[],
                topology: wgpu::PrimitiveTopology::TriangleList,
                blend: None,
                samples,
                depth: None,
            },
            Kind::Halos => PipelineDesc {
                label: "halos",
                entry: "fs",
                format,
                source: &source,
                layouts: &[Some(&self.globals_layout), Some(&self.composite_layout)],
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: crate::batch::HALO_INSTANCE_BYTES,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &halo_attributes,
                })],
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                blend: over,
                samples,
                depth: None,
            },
            Kind::Meshes | Kind::LightMeshes => PipelineDesc {
                label: "meshes",
                entry: if kind == Kind::Meshes {
                    "fs"
                } else {
                    "fs_light"
                },
                format,
                source: &source,
                layouts: if kind == Kind::Meshes {
                    &item_layouts(&self.ramp_layout)
                } else {
                    &light_layouts(&self.ramp_layout)
                },
                buffers: &[
                    Some(wgpu::VertexBufferLayout {
                        array_stride: MESH_VERTEX_BYTES,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &vertex_attributes,
                    }),
                    Some(wgpu::VertexBufferLayout {
                        array_stride: INSTANCE_BYTES,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &instance_attributes,
                    }),
                ],
                topology: wgpu::PrimitiveTopology::TriangleList,
                blend: if kind == Kind::Meshes {
                    over
                } else {
                    Some(ADD)
                },
                samples,
                depth: if kind == Kind::Meshes { depth } else { None },
            },
            Kind::Text => PipelineDesc {
                label: "text",
                entry: "fs",
                format,
                source: &source,
                layouts: &item_layouts(&self.page_layout),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: TEXT_INSTANCE_BYTES,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &text_attributes,
                })],
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                blend: over,
                samples,
                depth: None,
            },
            Kind::GiMarks => PipelineDesc {
                label: "gi marks",
                entry: "fs",
                format,
                source: &source,
                layouts: &[Some(&self.globals_layout)],
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: crate::gi::internal::GI_MARK_BYTES,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &gi_mark_attributes,
                })],
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                blend: Some(ADD_MAX_ALPHA),
                samples,
                depth: None,
            },
            Kind::GiBounceView
            | Kind::GiCascadeView
            | Kind::GiDirectionView
            | Kind::GiThinView
            | Kind::GiHeightsView => PipelineDesc {
                label: "gi view",
                entry: match kind {
                    Kind::GiBounceView => "fs_bounce",
                    Kind::GiCascadeView => "fs_cascade",
                    Kind::GiDirectionView => "fs_direction",
                    Kind::GiThinView => "fs_thin",
                    _ => "fs_heights",
                },
                format,
                source: &source,
                layouts: &[
                    Some(&self.composite_layout),
                    Some(&self.params_layout),
                    Some(&self.gi_cascade_layout),
                    Some(&self.composite_layout),
                ],
                buffers: &[],
                topology: wgpu::PrimitiveTopology::TriangleList,
                blend: None,
                samples,
                depth: None,
            },
            Kind::GiCopy => PipelineDesc {
                label: "gi debug copy",
                entry: "fs",
                format,
                source: &source,
                layouts: &[Some(&self.composite_layout), Some(&self.params_layout)],
                buffers: &[],
                topology: wgpu::PrimitiveTopology::TriangleList,
                blend: None,
                samples,
                depth: None,
            },
            Kind::GiDepthLights => PipelineDesc {
                label: "gi depth lights",
                entry: "fs_depth",
                format,
                source: &source,
                layouts: &[Some(&self.globals_layout)],
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: LIGHT_INSTANCE_BYTES,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &point_light_attributes,
                })],
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                blend: Some(ADD),
                samples,
                depth: None,
            },
            Kind::PointLights => PipelineDesc {
                label: "point lights",
                entry: "fs",
                format,
                source: &source,
                layouts: &[Some(&self.globals_layout)],
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: LIGHT_INSTANCE_BYTES,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &point_light_attributes,
                })],
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                blend: Some(ADD),
                samples,
                depth: None,
            },
            Kind::GiLitRays => PipelineDesc {
                label: "gi lit rays",
                entry: "fs_gi_lit",
                format,
                source: &source,
                layouts: &[
                    Some(&self.globals_layout),
                    Some(&self.params_layout),
                    Some(&self.composite_layout),
                ],
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: RAY_INSTANCE_BYTES,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &ray_attributes,
                })],
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                blend: Some(ADD),
                samples,
                depth: None,
            },
            Kind::Glints => PipelineDesc {
                label: "glints",
                entry: "fs",
                format,
                source: &source,
                layouts: &item_layouts(&self.page_layout),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: crate::glint::GLINT_INSTANCE_BYTES,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &glint_attributes,
                })],
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                blend: over,
                samples,
                depth: None,
            },
            Kind::Ground => PipelineDesc {
                label: "ground",
                entry: "fs",
                format,
                source: &source,
                layouts: &item_layouts(&ground_layout),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: crate::ground::GROUND_INSTANCE_BYTES,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &ground_attributes,
                })],
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                blend: over,
                samples,
                // The depth pass (M4 step 8) is for sprites and meshes only.
                depth: None,
            },
            Kind::Particles => PipelineDesc {
                label: "particles",
                entry: "fs",
                format,
                source: &source,
                layouts: &[
                    Some(&self.globals_layout),
                    Some(&self.page_layout),
                    Some(&self.light_layout),
                    Some(&self.particle_rows_layout),
                ],
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: crate::batch::PARTICLE_INSTANCE_BYTES,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &particle_attributes,
                })],
                topology: wgpu::PrimitiveTopology::TriangleList,
                blend: over,
                samples,
                depth: None,
            },
            Kind::Rays | Kind::LightRays => PipelineDesc {
                label: "rays",
                entry: if kind == Kind::Rays { "fs" } else { "fs_light" },
                format,
                source: &source,
                layouts: &[Some(&self.globals_layout)],
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: RAY_INSTANCE_BYTES,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &ray_attributes,
                })],
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                blend: if kind == Kind::Rays { over } else { Some(ADD) },
                samples,
                depth: None,
            },
            Kind::SixLightSprites
            | Kind::SixLightMeshes
            | Kind::SixPointLights
            | Kind::SixLightRays
            | Kind::DirSprites
            | Kind::VelDirSprites
            | Kind::HeightDirSprites
            | Kind::VelHeightDirSprites
            | Kind::VelSprites
            | Kind::VelMeshes
            | Kind::VelText
            | Kind::VelRays
            | Kind::VelHalos
            | Kind::CountSprites
            | Kind::CountMeshes
            | Kind::CountText
            | Kind::CountRays
            | Kind::GiSprites(_)
            | Kind::GiMeshes(_)
            | Kind::GiText(_)
            | Kind::GiRays(_)
            | Kind::VelParticles
            | Kind::CountParticles
            | Kind::GiParticles(_)
            | Kind::VelGlints
            | Kind::CountGlints
            | Kind::VelGround
            | Kind::CountGround => {
                unreachable!("six-way, velocity, count and GI kinds map to their base kinds")
            }
            Kind::DistortProcedural | Kind::DistortTexture => PipelineDesc {
                label: "distortion",
                entry: if kind == Kind::DistortTexture {
                    "fs_texture"
                } else {
                    "fs"
                },
                format,
                source: &source,
                layouts: if kind == Kind::DistortTexture {
                    &light_layouts(&self.sprite_page_layout)
                } else {
                    &[Some(&self.globals_layout)]
                },
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: DISTORTION_INSTANCE_BYTES,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &distortion_attributes,
                })],
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                blend: Some(ADD),
                samples,
                depth: None,
            },
            Kind::MotionTiles | Kind::MotionNeighbors | Kind::MotionBlur => PipelineDesc {
                label: "motion blur",
                entry: "fs",
                format,
                source: &source,
                layouts: if kind == Kind::MotionBlur {
                    &[
                        Some(&self.composite_layout),
                        Some(&self.params_layout),
                        Some(&self.composite_layout),
                    ]
                } else {
                    &[Some(&self.composite_layout), Some(&self.params_layout)]
                },
                buffers: &[],
                topology: wgpu::PrimitiveTopology::TriangleList,
                blend: None,
                samples,
                depth: None,
            },
            Kind::Distort => PipelineDesc {
                label: "distort",
                entry: "fs",
                format,
                source: &source,
                layouts: &[
                    Some(&self.composite_layout),
                    Some(&self.params_layout),
                    Some(&self.composite_layout),
                ],
                buffers: &[],
                topology: wgpu::PrimitiveTopology::TriangleList,
                blend: None,
                samples,
                depth: None,
            },
            Kind::ShaftDisc | Kind::ShaftBlur | Kind::ShaftAdd => PipelineDesc {
                label: "shafts",
                entry: match kind {
                    Kind::ShaftDisc => "fs_disc",
                    Kind::ShaftBlur => "fs_blur",
                    _ => "fs_add",
                },
                format,
                source: &source,
                layouts: &[Some(&self.composite_layout), Some(&self.params_layout)],
                buffers: &[],
                topology: wgpu::PrimitiveTopology::TriangleList,
                blend: if kind == Kind::ShaftDisc {
                    None
                } else {
                    Some(ADD)
                },
                samples,
                depth: None,
            },
            Kind::Ripples | Kind::Mirror | Kind::GiMirror => PipelineDesc {
                label: "water",
                entry: "fs",
                format,
                source: &source,
                layouts: match kind {
                    Kind::Ripples => &[Some(&self.globals_layout)],
                    Kind::GiMirror => &[Some(&self.composite_layout), Some(&self.params_layout)],
                    _ => &[
                        Some(&self.composite_layout),
                        Some(&self.params_layout),
                        Some(&self.composite_layout),
                    ],
                },
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: WATER_INSTANCE_BYTES,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &water_attributes,
                })],
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                blend: Some(if kind == Kind::Mirror {
                    wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING
                } else {
                    ADD
                }),
                samples,
                depth: None,
            },
            Kind::OverBloom | Kind::BloomFirst | Kind::BloomDown | Kind::BloomUp | Kind::Final => {
                PipelineDesc {
                    label: if kind == Kind::Final {
                        "final"
                    } else {
                        "bloom"
                    },
                    entry: "fs",
                    format,
                    source: &source,
                    layouts: if kind == Kind::Final {
                        &[
                            Some(&self.composite_layout),
                            Some(&self.params_layout),
                            Some(&self.composite_layout),
                            Some(&self.lut_layout),
                        ]
                    } else {
                        &[Some(&self.composite_layout), Some(&self.params_layout)]
                    },
                    buffers: &[],
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    blend: match kind {
                        Kind::OverBloom => over,
                        Kind::BloomUp => Some(ADD),
                        _ => None,
                    },
                    samples,
                    depth: None,
                }
            }
            Kind::Heat => PipelineDesc {
                label: "overdraw",
                entry: "fs",
                format,
                source: &source,
                layouts: &[Some(&self.composite_layout), Some(&self.params_layout)],
                buffers: &[],
                topology: wgpu::PrimitiveTopology::TriangleList,
                blend: None,
                samples,
                depth: None,
            },
            Kind::GiCascadeLights => PipelineDesc {
                label: "gi lights",
                entry: "fs_lights",
                format,
                source: &source,
                layouts: &[
                    Some(&self.composite_layout),
                    Some(&self.params_layout),
                    Some(&self.gi_cascade_layout),
                    Some(&self.gi_bounce_layout),
                ],
                buffers: &[],
                topology: wgpu::PrimitiveTopology::TriangleList,
                blend: Some(ADD),
                samples,
                depth: None,
            },
            Kind::GiCascadeHeights | Kind::GiCascadeLightsHeights => PipelineDesc {
                label: if kind == Kind::GiCascadeHeights {
                    "gi cascade"
                } else {
                    "gi lights"
                },
                entry: if kind == Kind::GiCascadeHeights {
                    "fs_heights"
                } else {
                    "fs_lights_heights"
                },
                format,
                source: &source,
                layouts: &[
                    Some(&self.gi_tinted_layout),
                    Some(&self.params_layout),
                    Some(&self.gi_cascade_layout),
                    Some(&self.gi_bounce_layout),
                ],
                buffers: &[],
                topology: wgpu::PrimitiveTopology::TriangleList,
                blend: if kind == Kind::GiCascadeHeights {
                    None
                } else {
                    Some(ADD)
                },
                samples,
                depth: None,
            },
            Kind::GiCascadeTinted => PipelineDesc {
                label: "gi cascade",
                entry: "fs_tinted",
                format,
                source: &source,
                layouts: &[
                    Some(&self.gi_tinted_layout),
                    Some(&self.params_layout),
                    Some(&self.gi_cascade_layout),
                    Some(&self.gi_bounce_layout),
                ],
                buffers: &[],
                topology: wgpu::PrimitiveTopology::TriangleList,
                blend: None,
                samples,
                depth: None,
            },
            Kind::GiCascade | Kind::GiIntegrate => PipelineDesc {
                label: if kind == Kind::GiCascade {
                    "gi cascade"
                } else {
                    "gi integrate"
                },
                entry: "fs",
                format,
                source: &source,
                layouts: if kind == Kind::GiCascade {
                    &[
                        Some(&self.composite_layout),
                        Some(&self.params_layout),
                        Some(&self.gi_cascade_layout),
                        Some(&self.gi_bounce_layout),
                    ]
                } else {
                    &[
                        Some(&self.composite_layout),
                        Some(&self.params_layout),
                        Some(&self.gi_cascade_layout),
                    ]
                },
                buffers: &[],
                topology: wgpu::PrimitiveTopology::TriangleList,
                blend: None,
                samples,
                depth: None,
            },
            Kind::GiSurface | Kind::GiRead => PipelineDesc {
                label: if kind == Kind::GiRead {
                    "gi read"
                } else {
                    "gi surface"
                },
                entry: "fs",
                format,
                source: &source,
                layouts: if kind == Kind::GiRead {
                    &[
                        Some(&self.composite_layout),
                        Some(&self.params_layout),
                        Some(&self.gi_cascade_layout),
                    ]
                } else {
                    &[
                        Some(&self.composite_layout),
                        Some(&self.params_layout),
                        Some(&self.gi_cascade_layout),
                        Some(&self.composite_layout),
                    ]
                },
                buffers: &[],
                topology: wgpu::PrimitiveTopology::TriangleList,
                blend: None,
                samples,
                depth: None,
            },
            Kind::GiSeed | Kind::GiJump | Kind::GiDistance => PipelineDesc {
                label: match kind {
                    Kind::GiSeed => "gi seed",
                    Kind::GiJump => "gi jfa",
                    _ => "gi distance",
                },
                entry: "fs",
                format,
                source: &source,
                layouts: match kind {
                    Kind::GiSeed => &[
                        Some(&self.composite_layout),
                        Some(&self.params_layout),
                        Some(&self.composite_layout),
                    ],
                    Kind::GiJump => &[Some(&self.gi_seed_layout), Some(&self.params_layout)],
                    _ => &[
                        Some(&self.gi_seed_layout),
                        Some(&self.params_layout),
                        Some(&self.composite_layout),
                        Some(&self.composite_layout),
                    ],
                },
                buffers: &[],
                topology: wgpu::PrimitiveTopology::TriangleList,
                blend: None,
                samples,
                depth: None,
            },
            Kind::Over | Kind::Blur | Kind::GiView | Kind::GiFieldView => PipelineDesc {
                label: match kind {
                    Kind::Blur => "blur",
                    Kind::GiView | Kind::GiFieldView => "gi view",
                    _ => "composite",
                },
                entry: "fs",
                format,
                source: &source,
                layouts: &[Some(&self.composite_layout), Some(&self.params_layout)],
                buffers: &[],
                topology: wgpu::PrimitiveTopology::TriangleList,
                blend: if kind == Kind::Over { over } else { None },
                samples,
                depth: None,
            },
        };
        let direction_layouts = [
            Some(&self.globals_layout),
            Some(&self.sprite_page_layout),
            Some(&self.light_layout),
            Some(&self.gi_direction_layout),
        ];
        let desc = if direction.is_some() {
            PipelineDesc {
                layouts: &direction_layouts,
                ..desc
            }
        } else {
            desc
        };
        let desc = if count {
            PipelineDesc {
                entry: "fs_count",
                blend: Some(ADD),
                ..desc
            }
        } else {
            desc
        };
        let pipeline = if let Some(target) = gi {
            let state = |format, blend| {
                Some(wgpu::ColorTargetState {
                    format,
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })
            };
            let (entry, targets) = match target {
                GiTarget::All => (
                    "fs_gi",
                    vec![
                        state(format, Some(ADD)),
                        state(GI_8BIT_FORMAT, over),
                        state(GI_8BIT_FORMAT, Some(MULTIPLY)),
                    ],
                ),
                GiTarget::Emission => ("fs_gi_emission", vec![state(format, Some(ADD))]),
                GiTarget::Albedo => ("fs_gi_albedo", vec![state(format, over)]),
                GiTarget::Transmittance => {
                    ("fs_gi_transmittance", vec![state(format, Some(MULTIPLY))])
                }
                GiTarget::Heights => ("fs_gi_heights", vec![state(format, Some(MAX))]),
            };
            create_pipeline_with(gpu, PipelineDesc { entry, ..desc }, targets)
        } else if velocity {
            let velocity_target = wgpu::ColorTargetState {
                format: OFFSET_FORMAT,
                blend: over,
                write_mask: wgpu::ColorWrites::ALL,
            };
            let color = wgpu::ColorTargetState {
                format: desc.format,
                blend: desc.blend,
                write_mask: wgpu::ColorWrites::ALL,
            };
            let desc = PipelineDesc {
                entry: "fs_velocity",
                ..desc
            };
            create_pipeline_with(gpu, desc, vec![Some(color), Some(velocity_target)])
        } else if six {
            let entry = if kind == Kind::PointLights {
                "fs_six"
            } else {
                "fs_light_six"
            };
            create_pipeline_into(gpu, PipelineDesc { entry, ..desc }, SIX_TARGETS)
        } else if kind == Kind::OverBloom {
            create_pipeline_into(gpu, desc, 2)
        } else if kind == Kind::GiCascadeTinted {
            let target = |format| {
                Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })
            };
            let light = desc.format;
            create_pipeline_with(gpu, desc, vec![target(light), target(GI_THROUGH_FORMAT)])
        } else if matches!(kind, Kind::GiCascadeHeights | Kind::GiCascadeLightsHeights) {
            let blend = desc.blend;
            let target = |format| {
                Some(wgpu::ColorTargetState {
                    format,
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })
            };
            let light = desc.format;
            create_pipeline_with(gpu, desc, vec![target(light), target(GI_HEIGHTS_FORMAT)])
        } else {
            create_pipeline(gpu, desc)
        };
        if self.in_frame {
            self.frame_pipelines += 1;
        }
        match depth {
            None => {
                self.pipelines.insert((key, format, samples), pipeline);
            }
            Some(mode) => {
                self.depth_pipelines
                    .insert((key, format, samples, mode), pipeline);
            }
        }
    }

    /// Compiles every pipeline a frame can use with this renderer's samples, HDR and HDR output
    /// on this device, so no frame compiles a shader (`DECISIONS.md`, "Track G, the first-hit
    /// stall: shaders compile at game load"): the host calls it once the game has loaded, and from
    /// then on [`Renderer::set_hdr`] and [`Renderer::set_hdr_output`] compile for their new
    /// formats at once too, and [`Renderer::set_gi`] on the next frame, before it draws. It
    /// mirrors what [`Renderer::render`] asks for, with every feature on; GI's only with GI set
    /// (its cascades alone take about 18 s in FXC), and not the debug views (the overdraw view
    /// and GI's). A renderer that never calls it makes each pipeline on first use.
    pub fn compile_pipelines(&mut self, gpu: &Gpu) {
        self.compile_all = true;
        self.compile_pending = false;
        let caps = gpu.capabilities();
        let wasm = cfg!(target_arch = "wasm32");
        let gi = self.gi_supported && self.gi.is_some();
        let (hdr, samples) = (self.hdr, self.samples);
        let group_format = if hdr { HDR_GROUP_FORMAT } else { TARGET_FORMAT };
        let light_format = if hdr {
            HDR_GROUP_FORMAT
        } else {
            LIGHT_FORMAT_8BIT
        };
        let scene_format = if hdr { HDR_SCENE_FORMAT } else { TARGET_FORMAT };
        let output_format = self.output_format();
        // Motion blur's kinds wherever it's supported, so turning it on later compiles nothing.
        let moving = self.motion_blur;
        let halos = !wasm && caps.half_float_targets;
        let distorts = hdr && self.distortion;
        // Straight into the output (and the screen pass), and the composites into it.
        for kind in ITEM_KINDS {
            self.pipeline(gpu, kind, output_format, samples);
        }
        self.pipeline(gpu, Kind::Over, output_format, samples);
        self.pipeline(gpu, Kind::Final, output_format, samples);
        // Each layer group's: full-scale groups have the renderer's samples, others one.
        let mut group_samples = vec![samples];
        if samples != 1 {
            group_samples.push(1);
        }
        for &s in &group_samples {
            let mut kinds = ITEM_KINDS.to_vec();
            let mut depth_kinds = vec![Kind::Sprites, Kind::Meshes];
            if moving {
                kinds.extend(VELOCITY_KINDS);
                depth_kinds.extend([Kind::VelSprites, Kind::VelMeshes]);
            }
            if halos {
                kinds.push(Kind::Halos);
                if moving {
                    kinds.push(Kind::VelHalos);
                }
            }
            if gi {
                let mut dir = vec![Kind::DirSprites, Kind::HeightDirSprites];
                if moving {
                    dir.extend([Kind::VelDirSprites, Kind::VelHeightDirSprites]);
                }
                kinds.extend(&dir);
                depth_kinds.extend(dir);
            }
            for kind in kinds {
                self.pipeline(gpu, kind, group_format, s);
            }
            for kind in depth_kinds {
                for mode in [DepthMode::Test, DepthMode::Write] {
                    self.pipeline_depth(gpu, kind, group_format, s, Some(mode));
                }
            }
        }
        self.pipeline(gpu, Kind::Blur, group_format, 1);
        if halos {
            for kind in [
                Kind::HaloMaskSprites,
                Kind::HaloMaskMeshes,
                Kind::HaloSeed,
                Kind::HaloJump,
            ] {
                self.pipeline(gpu, kind, HALO_FORMAT, 1);
            }
        }
        if moving {
            for kind in [Kind::MotionTiles, Kind::MotionNeighbors] {
                self.pipeline(gpu, kind, OFFSET_FORMAT, 1);
            }
            self.pipeline(gpu, Kind::MotionBlur, group_format, 1);
        }
        for kind in LIGHT_KINDS.into_iter().chain(SIX_LIGHT_KINDS) {
            self.pipeline(gpu, kind, light_format, 1);
        }
        if distorts {
            for kind in [Kind::DistortProcedural, Kind::DistortTexture, Kind::Ripples] {
                self.pipeline(gpu, kind, OFFSET_FORMAT, 1);
            }
        }
        // Distortion and water's resampling, and water's mirror.
        self.pipeline(gpu, Kind::Distort, scene_format, 1);
        self.pipeline(gpu, Kind::Mirror, scene_format, 1);
        // Light shafts.
        for kind in ITEM_KINDS.into_iter().chain([Kind::Over]) {
            self.pipeline(gpu, kind, SHAFT_MASK_FORMAT, 1);
        }
        for kind in [Kind::ShaftDisc, Kind::ShaftBlur] {
            self.pipeline(gpu, kind, group_format, 1);
        }
        self.pipeline(gpu, Kind::ShaftAdd, scene_format, 1);
        // The finish, and bloom.
        self.pipeline(gpu, Kind::Over, scene_format, 1);
        if hdr {
            for kind in [
                Kind::OverBloom,
                Kind::BloomFirst,
                Kind::BloomDown,
                Kind::BloomUp,
            ] {
                self.pipeline(gpu, kind, HDR_SCENE_FORMAT, 1);
            }
        }
        if gi {
            self.gi_pipelines(gpu, light_format);
        }
        // The projective ground wherever sprites draw.
        self.ground_pipelines(gpu);
    }

    /// GI's own pipelines, for [`Renderer::compile_pipelines`]: its inject kinds, distance field,
    /// cascades and their variants, and its reads into a group's light.
    fn gi_pipelines(&mut self, gpu: &Gpu, light_format: wgpu::TextureFormat) {
        let caps = gpu.capabilities();
        let half = wgpu::TextureFormat::Rgba16Float;
        let gi_emission = if caps.half_float_targets {
            half
        } else {
            GI_8BIT_FORMAT
        };
        let mut targets = if caps.independent_blend {
            vec![(GiTarget::All, gi_emission)]
        } else {
            vec![
                (GiTarget::Emission, gi_emission),
                (GiTarget::Albedo, GI_8BIT_FORMAT),
                (GiTarget::Transmittance, GI_8BIT_FORMAT),
            ]
        };
        // Height-aware domains' kinds only where a domain is set to march heights.
        let march = self.gi.as_ref().is_some_and(|g| {
            g.domains
                .iter()
                .any(|d| d.heights.built() != crate::gi::GiHeights::Flat)
        });
        if march {
            targets.push((GiTarget::Heights, GI_HEIGHTS_FORMAT));
        }
        for (t, format) in targets {
            for kind in [
                Kind::GiSprites(t),
                Kind::GiMeshes(t),
                Kind::GiText(t),
                Kind::GiRays(t),
                Kind::GiParticles(t),
            ] {
                self.pipeline(gpu, kind, format, 1);
            }
        }
        for kind in [Kind::Distort, Kind::GiMirror, Kind::GiMarks] {
            self.pipeline(gpu, kind, gi_emission, 1);
        }
        let seeds = self.gi_seed_format;
        self.pipeline(gpu, Kind::GiSeed, seeds, 1);
        self.pipeline(gpu, Kind::GiJump, seeds, 1);
        self.pipeline(gpu, Kind::GiDistance, wgpu::TextureFormat::R16Float, 1);
        for kind in [
            Kind::GiCascade,
            Kind::GiCascadeTinted,
            Kind::GiCascadeLights,
            Kind::GiIntegrate,
            Kind::GiSurface,
            Kind::GiDepthLights,
            Kind::GiCopy,
        ] {
            self.pipeline(gpu, kind, half, 1);
        }
        if march {
            for kind in [Kind::GiCascadeHeights, Kind::GiCascadeLightsHeights] {
                self.pipeline(gpu, kind, half, 1);
            }
        }
        self.pipeline(gpu, Kind::GiCopy, GI_THROUGH_FORMAT, 1);
        self.pipeline(gpu, Kind::GiRead, light_format, 1);
        if !cfg!(target_arch = "wasm32") {
            self.pipeline(gpu, Kind::GiLitRays, light_format, 1);
        }
    }

    /// The projective ground's pipelines (track G, M5 step 6) for every format and sample count
    /// sprites have them for, with velocity where sprites have it: a ground draws in any pass a
    /// sprite does.
    fn ground_pipelines(&mut self, gpu: &Gpu) {
        let wanted: Vec<(Kind, wgpu::TextureFormat, u32)> = self
            .pipelines
            .keys()
            .filter_map(|&(kind, format, samples)| match kind {
                Kind::Sprites => Some((Kind::Ground, format, samples)),
                Kind::VelSprites => Some((Kind::VelGround, format, samples)),
                _ => None,
            })
            .collect();
        for (kind, format, samples) in wanted {
            self.pipeline(gpu, kind, format, samples);
        }
    }

    /// Adds a ground texture (track G, M5 step 6, [`crate::ground`]) for grounds to draw with:
    /// `image` premultiplied and uploaded as an atlas page is (sRGB), with every mip level down to
    /// one texel, each the average of the 2×2 texels above it in linear light. It is sampled
    /// trilinearly with up to 16× anisotropic filtering where the device has it, and repeats at
    /// its edges. Fails if the id is taken or the image is bigger than the device's textures.
    pub fn add_ground_texture(
        &mut self,
        gpu: &Gpu,
        id: crate::ground::GroundTextureId,
        image: &crate::image::Image,
    ) -> Result<(), String> {
        if self.ground.textures.contains_key(&id) {
            return Err(format!("{id:?} is already added"));
        }
        let (width, height) = image.size();
        let limit = gpu.device.limits().max_texture_dimension_2d;
        if width > limit || height > limit {
            return Err(format!(
                "a ground texture of {width}×{height} is bigger than this device's {limit}"
            ));
        }
        let rgba: Vec<u8> = image
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| crate::image::premultiply(*p))
            .collect();
        let levels = u32::BITS - width.max(height).leading_zeros();
        let texture = self.upload_texture(gpu, &rgba, (width, height), levels, TARGET_FORMAT);
        self.ground.sampler.get_or_insert_with(|| {
            gpu.device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("ground textures"),
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::Repeat,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                anisotropy_clamp: 16,
                ..Default::default()
            })
        });
        let view = texture.create_view(&Default::default());
        self.ground.textures.insert(id, (texture, view));
        // Grounds whose detail texture was missing take it up now.
        self.ground.binds.clear();
        Ok(())
    }

    /// Frees a ground texture; grounds on it draw nothing until it is added again. A ground whose
    /// detail texture it was draws without detail. False if it
    /// wasn't added.
    pub fn remove_ground_texture(&mut self, id: crate::ground::GroundTextureId) -> bool {
        self.ground.binds.clear();
        self.ground.textures.remove(&id).is_some()
    }

    /// The largest page this device takes: natively its own limit; on the web [`MAX_PAGE`], or less if the device's textures are
    /// smaller.
    pub fn page_limit(gpu: &Gpu) -> u32 {
        let device = gpu.device.limits().max_texture_dimension_2d;
        match gpu.capabilities().tier {
            Tier::Native => device,
            Tier::WebGl2 | Tier::WebGpu => MAX_PAGE.min(device),
        }
    }

    /// Packs and uploads `builder`'s images, with pages capped at [`Self::page_limit`].
    /// Fails if an id is already loaded from another atlas.
    pub fn load_atlas(&mut self, gpu: &Gpu, builder: &AtlasBuilder) -> Result<AtlasHandle, String> {
        let layout = builder.layout_within(Self::page_limit(gpu))?;
        for place in &layout.places {
            if self.regions.contains_key(&place.id) {
                return Err(format!("{:?} is already loaded", place.id));
            }
        }
        let levels = builder.mip_levels() + 1;
        let mut page_ids = Vec::new();
        for (index, page) in builder.pages(&layout).into_iter().enumerate() {
            page_ids.push(self.pages.len() as u32);
            let color = self.upload_texture(gpu, &page.rgba, page.size, levels, TARGET_FORMAT);
            let maps = page.maps.as_ref().map(|maps| {
                maps.each_ref()
                    .map(|m| self.upload_texture(gpu, m, page.size, levels, LIGHT_FORMAT_8BIT))
            });
            let mut uploaded =
                self.atlas_page(gpu, &color, maps.as_ref(), false, builder.sampling());
            uploaded.heights = layout.places.iter().any(|p| p.page == index && p.height);
            self.pages.push(Some(uploaded));
        }
        for place in &layout.places {
            let size = layout.pages[place.page];
            self.regions.insert(
                place.id,
                Region {
                    page: page_ids[place.page],
                    origin: (place.origin.0 as f64, place.origin.1 as f64),
                    page_size: (size.0 as f64, size.1 as f64),
                    normal: place.normal,
                    height: place.height,
                    nearest: builder.sampling() == Sampling::Nearest,
                },
            );
        }
        for (id, image) in builder.images() {
            self.gi_art
                .insert(id, crate::gi::internal::GiArt::of_image(image));
            self.masks.insert(id, Mask::from_image(image, MASK_SIDE));
            self.edges.insert(id, Edges::from_image(image));
        }
        self.atlases.push(Some(LoadedAtlas {
            pages: page_ids,
            ids: layout.places.iter().map(|p| p.id).collect(),
        }));
        Ok(AtlasHandle(self.atlases.len() - 1))
    }

    /// Loads an atlas packed by `cargo xtask pack-atlas`, its pages in the best format the
    /// device takes ([`PageFormat::choose`]); `files` gives each page file's bytes by name.
    pub fn load_packed_atlas(
        &mut self,
        gpu: &Gpu,
        layout: &AtlasLayout,
        files: &dyn Fn(&str) -> Option<Vec<u8>>,
    ) -> Result<AtlasHandle, String> {
        let format = PageFormat::choose(gpu.device.features(), layout.raw);
        self.load_packed_atlas_as(gpu, layout, format, files)
    }

    /// [`Self::load_packed_atlas`] in `format`; fails if the device doesn't take it or a file
    /// is missing or doesn't match the layout. Nothing is loaded on a failure.
    pub fn load_packed_atlas_as(
        &mut self,
        gpu: &Gpu,
        layout: &AtlasLayout,
        format: PageFormat,
        files: &dyn Fn(&str) -> Option<Vec<u8>>,
    ) -> Result<AtlasHandle, String> {
        let needs = format.feature();
        if needs.is_some_and(|f| !gpu.device.features().contains(f)) {
            return Err(format!("this device doesn't take {format:?} pages"));
        }
        if layout.raw && format != PageFormat::Png {
            return Err(format!("{} is raw: it has PNG pages only", layout.name));
        }
        for place in &layout.places {
            if self.regions.contains_key(&place.id) {
                return Err(format!("{:?} is already loaded", place.id));
            }
        }
        let levels = layout.mip_levels + 1;
        // Every page's textures first, so a bad file leaves nothing behind.
        let mut textures = Vec::with_capacity(layout.pages.len());
        for (i, page) in layout.pages.iter().enumerate() {
            let read = |which: PageFile| -> Result<wgpu::Texture, String> {
                let name = layout.file(i, which, format);
                let bytes = files(&name).ok_or_else(|| format!("{name} is missing"))?;
                let srgb = which == PageFile::Color;
                let at = |e: String| format!("{name}: {e}");
                if format == PageFormat::Png {
                    let image = crate::image::Image::decode_png(&bytes).map_err(at)?;
                    if image.size() != page.size {
                        return Err(at(format!("{:?}, not {:?}", image.size(), page.size)));
                    }
                    let texture_format = if srgb {
                        TARGET_FORMAT
                    } else {
                        LIGHT_FORMAT_8BIT
                    };
                    return Ok(self.upload_texture(
                        gpu,
                        image.rgba(),
                        page.size,
                        levels,
                        texture_format,
                    ));
                }
                let ktx2 = crate::ktx2::parse(&bytes).map_err(at)?;
                if ktx2.size != page.size {
                    return Err(at(format!("{:?}, not {:?}", ktx2.size, page.size)));
                }
                if !format.holds(ktx2.format) {
                    return Err(at(format!("{:?}, not {format:?}", ktx2.format)));
                }
                if ktx2.format.is_srgb() != srgb {
                    let wanted = if srgb { "sRGB" } else { "linear" };
                    return Err(at(format!("{:?} where {wanted} belongs", ktx2.format)));
                }
                Ok(upload_compressed(gpu, &ktx2))
            };
            let color = read(PageFile::Color)?;
            let maps = if page.maps {
                Some([read(PageFile::MapA)?, read(PageFile::MapB)?])
            } else {
                None
            };
            textures.push((color, maps));
        }
        let mut page_ids = Vec::with_capacity(textures.len());
        for (color, maps) in &textures {
            page_ids.push(self.pages.len() as u32);
            // Compressed pages store straight color (`DECISIONS.md`, "Texture compression,
            // two follow-ups"); PNG pages are premultiplied, like runtime ones.
            let straight = format != PageFormat::Png;
            let uploaded = self.atlas_page(gpu, color, maps.as_ref(), straight, Sampling::Linear);
            self.pages.push(Some(uploaded));
        }
        for place in &layout.places {
            let size = layout.pages[place.page].size;
            self.regions.insert(
                place.id,
                Region {
                    page: page_ids[place.page],
                    origin: (place.origin.0 as f64, place.origin.1 as f64),
                    page_size: (size.0 as f64, size.1 as f64),
                    normal: place.normal,
                    height: place.height,
                    nearest: false,
                },
            );
        }
        for (id, mask) in &layout.masks {
            self.masks.insert(*id, mask.clone());
        }
        for (id, edges) in &layout.edges {
            self.edges.insert(*id, edges.clone());
        }
        self.atlases.push(Some(LoadedAtlas {
            pages: page_ids,
            ids: layout.places.iter().map(|p| p.id).collect(),
        }));
        Ok(AtlasHandle(self.atlases.len() - 1))
    }

    /// Frees an atlas's pages; its ids draw nothing until loaded again. False if it was
    /// already unloaded.
    /// Samples a loaded atlas's pages `sampling` from now on (`DECISIONS.md`, "3b-C step 1"): for
    /// atlases loaded packed, or to change one built with [`AtlasBuilder::set_sampling`]. False
    /// if the atlas isn't loaded.
    pub fn set_atlas_sampling(
        &mut self,
        gpu: &Gpu,
        atlas: AtlasHandle,
        sampling: Sampling,
    ) -> bool {
        let Some(Some(loaded)) = self.atlases.get(atlas.0) else {
            return false;
        };
        for id in loaded.pages.clone() {
            let Some(Some(page)) = self.pages.get(id as usize) else {
                continue;
            };
            if page.sampling == sampling {
                continue;
            }
            let color = page.textures[0].clone();
            let maps = page
                .maps
                .then(|| [page.textures[1].clone(), page.textures[2].clone()]);
            let (straight, heights) = (page.straight, page.heights);
            let mut rebound = self.atlas_page(gpu, &color, maps.as_ref(), straight, sampling);
            rebound.heights = heights;
            self.pages[id as usize] = Some(rebound);
        }
        // Its sprites snap as pixel art while it samples nearest (3b-C step 2).
        let ids = self.atlases[atlas.0]
            .as_ref()
            .map_or_else(Vec::new, |loaded| loaded.ids.clone());
        for id in ids {
            if let Some(region) = self.regions.get_mut(&id) {
                region.nearest = sampling == Sampling::Nearest;
            }
        }
        true
    }

    pub fn unload_atlas(&mut self, atlas: AtlasHandle) -> bool {
        let Some(loaded) = self.atlases.get_mut(atlas.0).and_then(Option::take) else {
            return false;
        };
        for page in loaded.pages {
            self.pages[page as usize] = None;
        }
        for id in loaded.ids {
            self.gi_art.remove(&id);
            self.regions.remove(&id);
            self.masks.remove(&id);
            self.edges.remove(&id);
        }
        true
    }

    pub fn region(&self, id: TextureId) -> Option<Region> {
        self.regions.get(&id).copied()
    }

    /// Registers a grading LUT, resampled to [`LUT_SIZE`]³, for finishes' grades. Fails if
    /// `id` is taken.
    pub fn add_lut(&mut self, gpu: &Gpu, id: LutId, lut: &Lut) -> Result<(), String> {
        if self.luts.contains_key(&id) {
            return Err(format!("{id:?} is already added"));
        }
        self.luts.insert(id, lut_texture(gpu, lut));
        Ok(())
    }

    /// Frees a LUT; grades using it draw ungraded. False if it wasn't added.
    pub fn remove_lut(&mut self, id: LutId) -> bool {
        self.luts.remove(&id).is_some()
    }

    /// Registers a shape for the scene's `Mesh` visuals. Fails if it doesn't validate or
    /// tessellate, or if `id` is taken.
    pub fn add_shape(&mut self, gpu: &Gpu, id: MeshId, shape: Shape) -> Result<(), String> {
        if self.shapes.contains_key(&id) {
            return Err(format!("{id:?} is already added"));
        }
        shape.validate()?;
        let mesh = tessellate(&shape, &[], bucket_tolerance(0))?;
        self.gi_mesh_art.insert(id, gi_mesh_art(&shape, &mesh));
        self.mesh_areas.insert(id, mesh.area());
        let mut rows = Vec::new();
        for part in &shape.parts {
            rows.push(match part.paint.stops() {
                Some(stops) => {
                    let row = ramp(stops);
                    self.ramps
                        .add(gpu, &self.ramp_layout, &self.ramp_sampler, row)?
                }
                None => 0,
            });
        }
        self.shapes.insert(id, StoredShape { shape, rows });
        Ok(())
    }

    /// Frees a shape and its meshes. False if there was none.
    pub fn remove_shape(&mut self, id: MeshId) -> bool {
        let Some(stored) = self.shapes.remove(&id) else {
            return false;
        };
        self.gi_mesh_art.remove(&id);
        self.mesh_areas.remove(&id);
        for (part, row) in stored.shape.parts.iter().zip(stored.rows) {
            if part.paint.stops().is_some() {
                self.ramps.rows[row as usize] = None;
            }
        }
        self.meshes.remove_mesh(id);
        true
    }

    /// Registers a baked font with its decoded page images, in the order its metrics list
    /// them. Fails if the id is taken or the pages don't match the metrics.
    pub fn add_font(
        &mut self,
        gpu: &Gpu,
        id: FontId,
        font: Font,
        pages: &[crate::image::Image],
    ) -> Result<(), String> {
        if self.font_taken(id) {
            return Err(format!("{id:?} is already added"));
        }
        if pages.len() != font.pages.len() {
            return Err(format!(
                "the font lists {} pages, but {} page images were given",
                font.pages.len(),
                pages.len()
            ));
        }
        for (i, (image, (name, w, h))) in pages.iter().zip(&font.pages).enumerate() {
            if image.size() != (*w, *h) {
                let (iw, ih) = image.size();
                return Err(format!("page {i} ({name}) is {iw}x{ih}, not {w}x{h}"));
            }
        }
        let first = self.font_pages.len() as u32;
        for image in pages {
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("font page"),
                size: extent(image.size()),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            write_rows(gpu, &texture, (0, 0), image.rgba(), image.size());
            let page = self.font_page(gpu, &texture);
            self.font_pages.push(page);
        }
        self.fonts.insert(id, (font, first));
        Ok(())
    }

    /// Lays out a text for the scene's `Text` visuals, replacing any text with this id. Fails
    /// if its font isn't added or the layout fails ([`crate::text::layout`]).
    pub fn set_text(&mut self, id: TextId, spec: TextSpec) -> Result<(), String> {
        if let Some((font, first)) = self.fonts.get(&spec.font) {
            let (laid_out, first) = (layout(font, &spec)?, *first);
            self.remove_text(id);
            self.texts.insert(id, (laid_out, first));
            return Ok(());
        }
        #[cfg(feature = "runtime-text")]
        if let Some(family) = self.runtime.families.get(&spec.font) {
            let shaped = self.runtime.fonts.shape(family, &spec)?;
            self.remove_text(id);
            self.runtime.texts.insert(id, (spec, shaped));
            return Ok(());
        }
        Err(format!("{:?} isn't added", spec.font))
    }

    /// Forgets a text. False if there was none.
    pub fn remove_text(&mut self, id: TextId) -> bool {
        let removed = self.texts.remove(&id).is_some();
        #[cfg(feature = "runtime-text")]
        let removed = {
            self.runtime.layouts.retain(|(text, _), _| *text != id);
            self.runtime.texts.remove(&id).is_some() || removed
        };
        removed
    }

    fn font_taken(&self, id: FontId) -> bool {
        #[cfg(feature = "runtime-text")]
        if self.runtime.families.contains_key(&id) {
            return true;
        }
        self.fonts.contains_key(&id)
    }

    /// Registers a TTF or OTF font for runtime text. Fails if the id is taken or cosmic-text
    /// can't read the bytes.
    #[cfg(feature = "runtime-text")]
    pub fn add_runtime_font(&mut self, id: FontId, data: Vec<u8>) -> Result<(), String> {
        if self.font_taken(id) {
            return Err(format!("{id:?} is already added"));
        }
        let family = self.runtime.fonts.add(data)?;
        self.runtime.families.insert(id, family);
        Ok(())
    }

    /// Sets the runtime glyph pages' size and count (default 1024 texels, 4 pages), clearing
    /// every runtime glyph.
    #[cfg(feature = "runtime-text")]
    pub fn set_runtime_glyph_pages(&mut self, page: u32, max_pages: usize) {
        self.runtime.page_size = page;
        self.runtime.packer = ShelfPacker::new(page, max_pages);
        self.runtime.clear_glyphs();
    }

    /// How many times full runtime glyph pages have been cleared.
    #[cfg(feature = "runtime-text")]
    pub fn runtime_glyph_resets(&self) -> u32 {
        self.runtime.resets
    }

    /// How many per-bucket runtime text layouts are cached.
    #[cfg(feature = "runtime-text")]
    pub fn cached_text_layouts(&self) -> usize {
        self.runtime.layouts.len()
    }

    /// A runtime glyph's place at a bucket, rendering and packing it if needed. Err when the
    /// pages are full.
    #[cfg(feature = "runtime-text")]
    fn runtime_glyph(
        &mut self,
        gpu: &Gpu,
        key: GlyphKey,
        bucket: u32,
    ) -> Result<Option<RuntimeGlyph>, ()> {
        if let Some(glyph) = self.runtime.glyphs.get(&(key, bucket)) {
            return Ok(*glyph);
        }
        let Some(field) = self.runtime.fonts.rasterize(key, bucket) else {
            self.runtime.glyphs.insert((key, bucket), None);
            return Ok(None);
        };
        let (index, (x, y)) = self.runtime.packer.allocate(field.size).ok_or(())?;
        let size = self.runtime.page_size;
        if self.runtime.pages.get(index).is_none_or(|p| p.2 != size) {
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("runtime glyph page"),
                size: extent((size, size)),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let page = self.font_page(gpu, &texture);
            match self.runtime.pages.get_mut(index) {
                Some(slot) => {
                    self.font_pages[slot.0 as usize] = page;
                    slot.1 = texture;
                    slot.2 = size;
                }
                None => {
                    self.font_pages.push(page);
                    let global = self.font_pages.len() as u32 - 1;
                    self.runtime.pages.push((global, texture, size));
                }
            }
        }
        let (global, texture, _) = &self.runtime.pages[index];
        write_rows(gpu, texture, (x, y), &field.rgba, field.size);
        let glyph = RuntimeGlyph {
            page: *global,
            atlas: [x, y, field.size.0, field.size.1],
            plane: field.plane,
        };
        self.runtime.glyphs.insert((key, bucket), Some(glyph));
        Ok(Some(glyph))
    }

    /// Makes sure a runtime text has its layout at `bucket`. Err when the glyph pages fill up
    /// and `may_reset`; otherwise glyphs that don't fit are left out.
    #[cfg(feature = "runtime-text")]
    fn runtime_layout(
        &mut self,
        gpu: &Gpu,
        id: TextId,
        bucket: u32,
        may_reset: bool,
    ) -> Result<(), ()> {
        let frame = self.runtime.frame;
        if let Some(entry) = self.runtime.layouts.get_mut(&(id, bucket)) {
            entry.1 = frame;
            return Ok(());
        }
        let Some((spec, shaped)) = self.runtime.texts.get(&id).cloned() else {
            return Ok(());
        };
        let page_size = self.runtime.page_size as f32;
        let size = spec.size;
        let mut glyphs = Vec::new();
        for g in &shaped.glyphs {
            let glyph = match self.runtime_glyph(gpu, g.key, bucket) {
                Ok(Some(glyph)) => glyph,
                Ok(None) => continue,
                Err(()) if may_reset => return Err(()),
                Err(()) => continue,
            };
            let [l, t, r, b] = glyph.plane;
            let [x, y, w, h] = glyph.atlas.map(|v| v as f32);
            glyphs.push(PlacedGlyph {
                ch: g.ch,
                rect: [
                    g.origin.0 + l * size,
                    g.origin.1 + t * size,
                    (r - l) * size,
                    (b - t) * size,
                ],
                page: glyph.page,
                uv: [
                    x / page_size,
                    y / page_size,
                    (x + w) / page_size,
                    (y + h) / page_size,
                ],
            });
        }
        let texels_per_unit = bucket as f32 / size;
        let laid_out = TextLayout {
            glyphs,
            size: shaped.size,
            lines: shaped.lines,
            color: spec.color,
            outline: spec.outline.map(|o| (o.color, o.width * texels_per_unit)),
            shadow: spec
                .shadow
                .map(|s| (s.color, s.offset, s.blur * texels_per_unit)),
            texels_per_unit,
            range: bucket as f32 / 6.0,
        };
        self.runtime.layouts.insert((id, bucket), (laid_out, frame));
        Ok(())
    }

    /// Lays out every runtime text in `frame` at the bucket it's drawn at. If the glyph pages
    /// fill up, they are cleared once and everything is laid out again.
    #[cfg(feature = "runtime-text")]
    fn prepare_runtime_text(&mut self, gpu: &Gpu, passes: &[&PassFrame]) {
        let mut needed = Vec::new();
        for &pass in passes {
            for item in &pass.items {
                let Visual::Text { text, .. } = item.visual else {
                    continue;
                };
                let Some((spec, _)) = self.runtime.texts.get(&text) else {
                    continue;
                };
                let drawn = crate::batch::scale(&pass.view.then_local(item.transform).m);
                if let Some(bucket) = size_bucket(spec.size as f64 * drawn)
                    && !needed.contains(&(text, bucket))
                {
                    needed.push((text, bucket));
                }
            }
        }
        for may_reset in [true, false] {
            let full = needed
                .iter()
                .any(|&(text, bucket)| self.runtime_layout(gpu, text, bucket, may_reset).is_err());
            if !full {
                break;
            }
            self.runtime.clear_glyphs();
            self.runtime.resets += 1;
        }
    }

    /// A bind group for a font page texture.
    fn font_page(&self, gpu: &Gpu, texture: &wgpu::Texture) -> Page {
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("font page"),
            layout: &self.page_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &texture.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        Page {
            bind_group,
            maps: false,
            heights: false,
            flat: None,
            textures: vec![texture.clone()],
            straight: false,
            sampling: Sampling::Linear,
        }
    }

    /// Times each frame on the CPU with `clock` (usually the host's).
    pub fn set_clock(&mut self, clock: Box<dyn Clock>) {
        self.clock = Some(clock);
        self.last_start = None;
    }

    /// The last frame's CPU timings; none without a clock.
    pub fn timings(&self) -> Option<FrameTimings> {
        self.timings
    }

    /// The latest finished frame's GPU timings (a few frames late); none on WebGL2, on
    /// adapters without timestamps, or with GPU timing off.
    /// Every finished frame's GPU timings since the last call, oldest first (at most 4096 wait;
    /// none where there is no GPU timing), for benchmarks.
    pub fn take_gpu_timings(&mut self) -> Vec<GpuTimings> {
        self.gpu_timer.take()
    }

    pub fn gpu_timings(&self) -> Option<GpuTimings> {
        self.gpu_timer.latest()
    }

    /// The cost to feed dynamic resolution ([`crate::scale::RenderScale::observe`]): the GPU
    /// frame time where there is one, else the CPU frame interval.
    pub fn frame_cost_ms(&self) -> Option<f64> {
        self.gpu_timings()
            .map(|g| g.frame_ms)
            .or_else(|| self.timings.and_then(|t| t.interval_ms))
    }

    /// Layer group `group`'s GI inputs (its index in [`Renderer::set_groups`]) as the last frame
    /// left them, for tests and debugging.
    pub async fn read_gi_inputs(&self, gpu: &Gpu, group: usize) -> Result<GiInputData, String> {
        let inputs = self
            .gi_inputs
            .iter()
            .flatten()
            .find(|g| g.group == group)
            .ok_or_else(|| format!("layer group {group} has no GI inputs"))?;
        let unorm = |bytes: Vec<u8>| -> Vec<[f32; 4]> {
            bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|c| c.map(|v| v as f32 / 255.0))
                .collect()
        };
        let emission_bytes = crate::gpu::read_pixels(gpu, &inputs.emission).await?;
        let emission = if inputs.emission.texture.format() == GI_8BIT_FORMAT {
            unorm(emission_bytes)
                .into_iter()
                .map(|e| e.map(|v| v * 8.0))
                .collect()
        } else {
            emission_bytes
                .as_chunks::<8>()
                .0
                .iter()
                .map(|c| {
                    [0, 1, 2, 3].map(|k| {
                        crate::finish::f16_value(u16::from_le_bytes([c[2 * k], c[2 * k + 1]]))
                    })
                })
                .collect()
        };
        Ok(GiInputData {
            domain: inputs.domain,
            emission,
            albedo: unorm(crate::gpu::read_pixels(gpu, &inputs.albedo).await?),
            transmittance: unorm(crate::gpu::read_pixels(gpu, &inputs.transmittance).await?),
        })
    }

    /// The GI debug view, if one is on.
    pub fn gi_debug(&self) -> Option<crate::gi::GiDebug> {
        self.gi_debug
    }

    /// Draws each layer group with GI as one of its GI inputs, through its own view, in place
    /// of its items (`DECISIONS.md`, "3b-GI M2"), or normally. Groups without GI draw as usual.
    pub fn set_gi_debug(&mut self, view: Option<crate::gi::GiDebug>) {
        self.gi_debug = view;
    }

    /// Layer group `group`'s GI irradiance (its index in [`Renderer::set_groups`]) as the last
    /// frame left it, per GI texel, row by row: rgb the mean light over directions, a the sky's
    /// visibility. For tests and debugging.
    pub async fn read_gi_irradiance(
        &self,
        gpu: &Gpu,
        group: usize,
    ) -> Result<Vec<[f32; 4]>, String> {
        self.read_gi_half(gpu, group, |g| &g.irradiance).await
    }

    /// Layer group `group`'s GI light on surfaces, as [`Renderer::read_gi_irradiance`]: free
    /// texels' irradiance, and at an occluder's texels that of a free texel just past its surface.
    pub async fn read_gi_surface(&self, gpu: &Gpu, group: usize) -> Result<Vec<[f32; 4]>, String> {
        self.read_gi_half(gpu, group, |g| &g.surface).await
    }

    /// One of a group's `Rgba16Float` GI targets, read back.
    async fn read_gi_half(
        &self,
        gpu: &Gpu,
        group: usize,
        target: impl Fn(&GiInputs) -> &Target,
    ) -> Result<Vec<[f32; 4]>, String> {
        let inputs = self
            .gi_inputs
            .iter()
            .flatten()
            .find(|g| g.group == group)
            .ok_or_else(|| format!("layer group {group} has no GI inputs"))?;
        let bytes = crate::gpu::read_pixels(gpu, target(inputs)).await?;
        Ok(bytes
            .as_chunks::<8>()
            .0
            .iter()
            .map(|c| {
                [0, 1, 2, 3]
                    .map(|k| crate::finish::f16_value(u16::from_le_bytes([c[2 * k], c[2 * k + 1]])))
            })
            .collect())
    }

    /// Puts GI's JFA seeds in `Rg32Float`, the fallback where `Rg16Uint` doesn't render, so tests
    /// can reach it on devices where it does.
    #[doc(hidden)]
    pub fn use_float_gi_seeds(&mut self, gpu: &Gpu) {
        self.gi_seed_format = wgpu::TextureFormat::Rg32Float;
        self.gi_seed_layout = gpu.bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gi seeds"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        self.pipelines.retain(|(kind, ..), _| {
            !matches!(kind, Kind::GiSeed | Kind::GiJump | Kind::GiDistance)
        });
        self.gi_inputs.clear();
    }

    /// Layer group `group`'s signed distance field (its index in [`Renderer::set_groups`]) as the
    /// last frame left it, in GI texels, row by row: positive outside occluders, negative
    /// inside. For tests and debugging.
    pub async fn read_gi_distance(&self, gpu: &Gpu, group: usize) -> Result<Vec<f32>, String> {
        let inputs = self
            .gi_inputs
            .iter()
            .flatten()
            .find(|g| g.group == group)
            .ok_or_else(|| format!("layer group {group} has no GI inputs"))?;
        let bytes = crate::gpu::read_pixels(gpu, &inputs.distance).await?;
        Ok(bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| crate::finish::f16_value(u16::from_le_bytes(*b)))
            .collect())
    }

    /// 2D global illumination's settings, if it's on.
    pub fn gi(&self) -> Option<&crate::gi::Gi> {
        self.gi.as_ref()
    }

    /// Caps the particle slots a frame draws (`DECISIONS.md`, "M7's per-tier particle cap"):
    /// past it, every emitter keeps the same share of its particles. None uses the device tier's
    /// provisional cap ([`crate::particles::tier_cap`]); a game may set a lower one.
    pub fn set_particle_cap(&mut self, cap: Option<u32>) {
        self.particle_cap = cap;
    }

    /// The share of its particles every emitter keeps this frame: the frame's particle slots
    /// (simulated pools' counts where simulated) against the cap.
    fn particle_keep(&self, gpu: &Gpu, frame: &Frame) -> f32 {
        let cap = self
            .particle_cap
            .unwrap_or_else(|| crate::particles::tier_cap(gpu.capabilities().tier));
        let total: u64 = [&frame.world, &frame.screen]
            .iter()
            .flat_map(|p| p.items.iter())
            .map(|item| match item.visual {
                Visual::Particles(e) => match item.sim {
                    Some(sim) => sim.count as u64,
                    None => {
                        let chain: Vec<_> = std::iter::once(e)
                            .chain(item.ancestors.iter().copied())
                            .collect();
                        crate::particles::plan(&chain).map_or(0, |l| l[0].slots as u64)
                    }
                },
                _ => 0,
            })
            .sum();
        crate::particles::keep_share(total, cap)
    }

    /// Turns 2D global illumination on with `gi` (checked by [`crate::gi::Gi::check`]), or
    /// off. A bad setting is refused and changes nothing.
    pub fn set_gi(&mut self, gi: Option<crate::gi::Gi>) -> Result<(), String> {
        if let Some(gi) = &gi {
            gi.check()?;
            if !self.gi_supported {
                return Err(
                    "GI needs Rgba16Float targets, which this device can't render \
                            (`DECISIONS.md`, \"3b-GI M3\")"
                        .into(),
                );
            }
        }
        let mut gi = gi;
        self.gi_auto = None;
        if let Some(settings) = &mut gi
            && settings.preset == crate::gi::GiPreset::Auto
        {
            let start = self.gi_auto_stored.unwrap_or_else(|| {
                crate::gi::internal::gi_auto_start(self.gi_device.0, self.gi_device.1)
            });
            settings.preset =
                crate::gi::GiPreset::Custom(crate::gi::internal::gi_auto_level(start));
            self.gi_auto = Some(crate::gi::internal::GiAuto::new(
                start,
                self.gi_auto_stored.is_none(),
            ));
            // It steers by GPU time. Where there are no timers it stays where it started.
            self.gpu_timer.set_enabled(true);
        }
        self.compile_pending = self.compile_all && gi.is_some();
        self.gi = gi;
        Ok(())
    }

    /// The quality GI is using now.
    pub fn gi_quality(&self) -> Option<crate::gi::GiQuality> {
        self.gi.as_ref().map(|g| g.preset.quality())
    }

    /// The automatic level GI is at, if its preset is Auto.
    pub fn gi_auto_level(&self) -> Option<usize> {
        self.gi_auto.map(|a| a.level())
    }

    /// The level to store for this machine, once a first run has settled.
    pub fn gi_auto_level_to_store(&self) -> Option<usize> {
        self.gi_auto.filter(|a| a.settled()).map(|a| a.level())
    }

    /// A level stored by an earlier run on this machine: GI's Auto starts there, with no first run.
    /// Takes effect at the next [`Renderer::set_gi`].
    pub fn set_gi_auto_stored(&mut self, level: Option<usize>) {
        self.gi_auto_stored = level;
    }

    /// The display's frame period, which GI's Auto fills up to. Above 0, else ignored.
    pub fn set_frame_period_ms(&mut self, period_ms: f64) {
        if period_ms.is_finite() && period_ms > 0.0 {
            self.frame_period_ms = period_ms as f32;
        }
    }

    /// Feeds GI's Auto one frame's timings on a target of `size`, and applies any change of level.
    /// `Renderer::render` does this from its own GPU timers.
    pub fn gi_auto_observe(&mut self, frame_ms: f32, gi_ms: f32, size: (u32, u32)) {
        let Some(auto) = &mut self.gi_auto else {
            return;
        };
        let (tier, device) = self.gi_device;
        let (cap, max_side) = (
            crate::gi::internal::gi_auto_memory_cap(tier, device),
            self.gi_max_side,
        );
        let fits = |level: usize| {
            let q = crate::gi::internal::gi_auto_level(level);
            let longest = size.0.max(size.1) as f32 * q.scale * (1.0 + 2.0 * q.margin);
            // A cascade target is about twice the domain across, over its spacing.
            crate::gi::internal::gi_auto_memory(q, size) <= cap
                && 2.0 * longest / q.spacing as f32 <= max_side as f32
        };
        if let Some(level) = auto.observe(frame_ms, gi_ms, self.frame_period_ms, fits)
            && let Some(gi) = &mut self.gi
        {
            gi.preset = crate::gi::GiPreset::Custom(crate::gi::internal::gi_auto_level(level));
        }
    }

    /// Makes this renderer act as if `Rgba16Float` didn't render, so tests can reach GI's
    /// refusal on devices where it does.
    #[doc(hidden)]
    pub fn pretend_no_half_float_targets(&mut self) {
        self.gi_supported = false;
    }

    /// Whether frames draw as the overdraw heat map.
    pub fn overdraw_view(&self) -> bool {
        self.overdraw
    }

    /// Draws frames as the overdraw heat map, or normally: every item (each layer group's
    /// through its own view, then the screen pass) counted, then each pixel colored by its
    /// layers ([`crate::coverage::heat`]). Lights and distortions aren't counted.
    pub fn set_overdraw_view(&mut self, on: bool) {
        self.overdraw = on;
    }

    /// The last rendered frame's passes, the samples they wrote, and the memory of the
    /// offscreen targets kept; none before the first frame.
    pub fn last_frame_cost(&self) -> Option<&FrameCost> {
        self.frame_cost.as_ref()
    }

    /// The coverage and overdraw report for `frame` through this renderer's layer groups, its
    /// items' shapes from the loaded textures' masks, the added shapes and the laid-out texts.
    pub fn coverage(
        &self,
        frame: &Frame,
        viewport: (f64, f64),
        settings: &CoverageSettings,
    ) -> CoverageReport {
        crate::coverage::coverage(frame, &self.groups, viewport, settings, self)
    }

    /// The scene lint on `frame` (`crate::lint`), through the renderer's layer groups, with its
    /// loaded art's edges and shapes.
    pub fn lint(
        &self,
        frame: &Frame,
        viewport: (f64, f64),
        spec: &crate::lint::LintSpec,
        settings: &crate::lint::LintSettings,
    ) -> crate::lint::Findings {
        crate::lint::lint(frame, &self.groups, viewport, spec, settings, self)
    }

    /// The scene lint's pixel checks (`crate::lint::pixels`) on `frame` rendered as `rgba` at
    /// `size`, through the renderer's layer groups.
    pub fn lint_pixels(
        &self,
        rgba: &[u8],
        size: (u32, u32),
        frame: &Frame,
        viewport: (f64, f64),
        spec: &crate::lint::LintSpec,
        settings: &crate::lint::LintSettings,
    ) -> crate::lint::Findings {
        crate::lint::pixels(
            rgba,
            size,
            frame,
            &self.groups,
            viewport,
            spec,
            settings,
            self,
        )
    }

    /// The bytes of every offscreen target kept, MSAA targets included.
    /// The GPU memory this renderer holds, by kind (`DECISIONS.md`, "3b-P gate, traits 33 and
    /// 34: accounting and API"). The output target it renders into is the caller's.
    pub fn gpu_memory(&self) -> GpuMemory {
        let pages = |pages: &mut dyn Iterator<Item = &Page>| -> u64 {
            pages
                .flat_map(|p| &p.textures)
                .map(crate::gpu::texture_bytes)
                .sum()
        };
        let buffer = |b: &Option<wgpu::Buffer>| b.as_ref().map_or(0, wgpu::Buffer::size);
        let meshes = self
            .meshes
            .values()
            .filter_map(|(_, mesh)| mesh.as_ref())
            .map(|m| m.vertices.size() + m.indices.size())
            .sum();
        let view = |v: &wgpu::TextureView| crate::gpu::texture_bytes(v.texture());
        let other = view(&self.black)
            + view(&self.no_lut)
            + self.no_light.views.iter().map(view).sum::<u64>()
            + self.page_alpha.iter().map(wgpu::Buffer::size).sum::<u64>();
        GpuMemory {
            targets: self.target_memory(),
            atlases: pages(&mut self.pages.iter().flatten())
                + self
                    .ground
                    .textures
                    .values()
                    .map(|(t, _)| crate::gpu::texture_bytes(t))
                    .sum::<u64>(),
            fonts: pages(&mut self.font_pages.iter()),
            luts: self.luts.values().map(view).sum(),
            ramps: crate::gpu::texture_bytes(&self.ramps.texture),
            meshes,
            buffers: buffer(&self.instances)
                + buffer(&self.instance_depths)
                + buffer(&self.text_instances)
                + buffer(&self.light_instances)
                + buffer(&self.ray_instances)
                + buffer(&self.distortion_instances)
                + buffer(&self.water_instances)
                + buffer(&self.ground.instances)
                + self
                    .gi_inputs
                    .iter()
                    .flatten()
                    .map(|g| buffer(&g.marks))
                    .sum::<u64>()
                + self.globals.buffer.size()
                + self.params.buffer.size(),
            other,
        }
    }

    /// The part of `gpu_memory().targets` that is GI's alone, what design 3.4's budgets count.
    pub fn gi_target_memory(&self) -> u64 {
        let bytes = |format: wgpu::TextureFormat, (w, h): (u32, u32), layers: u32| {
            let texel = format.block_copy_size(None).unwrap_or(0) as u64;
            w as u64 * h as u64 * layers as u64 * texel
        };
        let mut total = 0;
        for copy in self.gi_water.iter().flatten() {
            total += bytes(copy.format, copy.size, 1);
        }
        for inputs in self.gi_inputs.iter().flatten() {
            let field = [
                &inputs.seeds[0],
                &inputs.seeds[1],
                &inputs.distance,
                &inputs.cascades[0],
                &inputs.cascades[1],
                &inputs.irradiance,
                &inputs.surface,
            ];
            for t in [&inputs.emission, &inputs.albedo, &inputs.transmittance]
                .into_iter()
                .chain(field)
            {
                total += bytes(t.texture.format(), t.size, 1);
            }
            total += crate::gpu::texture_bytes(&inputs.light_table);
            total += crate::gpu::texture_bytes(&inputs.mark_grid);
            for t in inputs.through.iter().flat_map(|(t, _)| t) {
                total += bytes(t.texture.format(), t.size, 1);
            }
            total += bytes(inputs.heights.texture.format(), inputs.heights.size, 1);
            for t in inputs.march.iter().flat_map(|(t, _)| t) {
                total += bytes(t.texture.format(), t.size, 1);
            }
        }
        total
    }

    fn target_memory(&self) -> u64 {
        let bytes = |format: wgpu::TextureFormat, (w, h): (u32, u32), layers: u32| {
            let texel = format.block_copy_size(None).unwrap_or(0) as u64;
            w as u64 * h as u64 * layers as u64 * texel
        };
        let singles = [
            &self.scene_target,
            &self.scene_target_b,
            &self.bloom_source,
            &self.overdraw_target,
        ];
        let offscreens = self
            .group_targets
            .iter()
            .chain(&self.group_scratch)
            .chain(&self.group_offsets)
            .chain(&self.group_ripples)
            .chain(&self.bloom_mips)
            .chain(singles)
            .flatten()
            .chain(self.shaft_targets.iter().flatten().flatten())
            .chain(self.group_motion.iter().flatten().flatten());
        let mut total: u64 = offscreens.map(|t| bytes(t.format, t.size, 1)).sum();
        for light in self.group_lights.iter().flatten() {
            total += bytes(light.format, light.size, light.views.len() as u32);
        }
        for &(format, size) in self.msaa.keys() {
            total += bytes(format, size, self.samples);
        }
        for &(size, samples) in self.depth_targets.keys() {
            total += crate::gpu::format_bytes(DEPTH_FORMAT, size, 1, samples);
        }
        total += self.gi_target_memory();
        total
    }

    /// Turns GPU timing on (the default where the adapter can) or off.
    pub fn set_gpu_timing(&mut self, enabled: bool) {
        self.gpu_timer.set_enabled(enabled);
        if !enabled {
            self.gpu_history.clear();
        }
    }

    /// How far the timing overlay sits from the frame's edges, in logical pixels:
    /// [`DEFAULT_OVERLAY_MARGIN`] until a game sets another (`DECISIONS.md`, "ECS Family tree fixes").
    pub fn set_overlay_margin(&mut self, margin: f64) {
        self.overlay_margin = margin;
    }

    /// Whether frames' debug overlay shapes are drawn (track A; [`crate::debug`]): hidden until
    /// set otherwise (track A step 3); the window host sets it from F3 every frame. Hidden,
    /// frames draw as if they had no shapes.
    #[cfg(feature = "debug-view")]
    pub fn set_debug_shown(&mut self, shown: bool) {
        self.debug_shown = shown;
    }

    /// Shows or hides the timing overlay. Its font must be a baked MSDF font.
    pub fn set_overlay(&mut self, overlay: Option<Overlay>) -> Result<(), String> {
        if let Some(o) = &overlay
            && !self.fonts.contains_key(&o.font)
        {
            return Err(if self.font_taken(o.font) {
                format!(
                    "the overlay needs a baked MSDF font, and {:?} is a runtime font",
                    o.font
                )
            } else {
                format!("{:?} isn't added", o.font)
            });
        }
        self.overlay = overlay;
        if overlay.is_none() {
            self.overlay_text = None;
        }
        Ok(())
    }

    /// The overlay's text in the last frame.
    pub fn overlay_text(&self) -> Option<&str> {
        self.overlay_text.as_deref()
    }

    /// Lays the overlay out and adds its glyphs to `batches`, last.
    fn push_overlay(
        &mut self,
        batches: &mut crate::batch::Batches,
        viewport: (f64, f64),
        target: (u32, u32),
    ) {
        let Some(overlay) = self.overlay else {
            return;
        };
        let Some((font, first)) = self.fonts.get(&overlay.font) else {
            return;
        };
        let mut line = match mean(&self.cpu_history) {
            Some(cpu) => format!("cpu {cpu:.2} ms"),
            None => "cpu -- ms".to_string(),
        };
        if let Some(gpu) = mean(&self.gpu_history) {
            line += &format!("  gpu {gpu:.2} ms");
        }
        let stats = batches.stats;
        let text = format!(
            "{line}\ndraws {}  instances {}\ntarget {}x{}",
            stats.draws, stats.instances, target.0, target.1
        );
        let (right, bottom) = match overlay.corner {
            Corner::TopLeft => (false, false),
            Corner::TopRight => (true, false),
            Corner::BottomLeft => (false, true),
            Corner::BottomRight => (true, true),
        };
        let mut spec = TextSpec::new(overlay.font, &text, overlay.size);
        spec.anchor = (right as u8 as f32, bottom as u8 as f32);
        spec.align = if right {
            crate::text::Align::Right
        } else {
            crate::text::Align::Left
        };
        spec.outline = Some(crate::text::Outline {
            width: overlay.size * font.reach() / 2.0,
            color: Color::BLACK,
        });
        if let Ok(laid_out) = layout(font, &spec) {
            let margin = self.overlay_margin;
            let x = if right { viewport.0 - margin } else { margin };
            let y = if bottom { viewport.1 - margin } else { margin };
            let node = crate::transform::Affine {
                m: [1.0, 0.0, 0.0, 1.0, x, y],
            };
            let clear = crate::batch::Shading::default();
            crate::batch::push_text(batches, &laid_out, *first, node, 1.0, Color::WHITE, clear);
        }
        self.overlay_text = Some(text);
    }

    /// A baked text's layout (runtime texts are laid out per drawn size, at render time).
    pub fn text_layout(&self, id: TextId) -> Option<&TextLayout> {
        self.texts.get(&id).map(|(t, _)| t)
    }

    /// How many mesh tessellations (shape and zoom bucket) are cached.
    pub fn cached_meshes(&self) -> usize {
        self.meshes.len()
    }

    /// How many render pipelines are made, depth pass variants included (each on first use, or
    /// all by [`Renderer::compile_pipelines`]).
    pub fn pipeline_count(&self) -> usize {
        self.pipelines.len() + self.depth_pipelines.len()
    }

    /// How many pipelines frames ([`Renderer::render`] and [`Renderer::prewarm`]) have had to
    /// make: none after [`Renderer::compile_pipelines`] (`DECISIONS.md`, "Track G, the first-hit
    /// stall: shaders compile at game load").
    pub fn frame_pipelines(&self) -> usize {
        self.frame_pipelines
    }

    /// Makes every pipeline and target `frame` needs at `size`, by drawing it once into a
    /// temporary target of the output format (`DECISIONS.md`, "3b-P gate, prewarming and the
    /// switch"), so its first real frame has nothing to make. Call it ahead of a scene change,
    /// with the layer groups the scene will use set. Timings, GPU timings and the frame cost are
    /// left as they were, so dynamic resolution and benchmarks don't see it.
    pub fn prewarm(&mut self, gpu: &Gpu, frame: &Frame, viewport: (f64, f64), size: (u32, u32)) {
        let target = Target::with_format(gpu, size, self.output_format());
        let clock = self.clock.take();
        let kept = (self.timings, self.last_start, self.frame_cost.clone());
        self.gpu_timer.set_paused(true);
        self.render(gpu, frame, viewport, &target, Color::BLACK);
        self.gpu_timer.set_paused(false);
        self.clock = clock;
        (self.timings, self.last_start, self.frame_cost) = kept;
    }

    /// Uploads a `format` page's full-size level and renders its mip levels from it (2×2 box
    /// filtered: in linear light for sRGB color, as stored for linear maps).
    fn upload_texture(
        &self,
        gpu: &Gpu,
        rgba: &[u8],
        size: (u32, u32),
        levels: u32,
        format: wgpu::TextureFormat,
    ) -> wgpu::Texture {
        let mip_pipeline = if format == TARGET_FORMAT {
            &self.mip_pipeline
        } else {
            &self.map_mip_pipeline
        };
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("atlas page"),
            size: extent(size),
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        write_rows(gpu, &texture, (0, 0), rgba, size);
        let level = |base_mip_level| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        for target_level in 1..levels {
            let source = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("mip source"),
                layout: &self.mip_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&level(target_level - 1)),
                }],
            });
            let target = level(target_level);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mip level"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(mip_pipeline);
            pass.set_bind_group(0, &source, &[]);
            pass.draw(0..3, 0..1);
        }
        gpu.queue.submit([encoder.finish()]);
        texture
    }

    /// An atlas page's bind group: its color, the sampler, and its maps (black without).
    /// An atlas page's bind group: its color (`straight` when unpremultiplied, as compressed
    /// pages are), sampler and maps. A page sampled [`Sampling::Nearest`] is pixel art: the
    /// sprite shader reads it sharp-bilinear through the same linear sampler (3b-C step 3).
    fn atlas_page(
        &self,
        gpu: &Gpu,
        color: &wgpu::Texture,
        maps: Option<&[wgpu::Texture; 2]>,
        straight: bool,
        sampling: Sampling,
    ) -> Page {
        let sampler = &self.sampler;
        let mut textures = vec![color.clone()];
        textures.extend(maps.into_iter().flatten().cloned());
        let view = |t: &wgpu::Texture| t.create_view(&Default::default());
        let color = view(color);
        let maps_views = maps.map(|[a, b]| [view(a), view(b)]);
        let [a, b] = match &maps_views {
            Some([a, b]) => [a, b],
            None => [&self.black, &self.black],
        };
        let bind = |a: &wgpu::TextureView, b: &wgpu::TextureView| {
            gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("atlas page"),
                layout: &self.sprite_page_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&color),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(a),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(b),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: self.page_alpha[page_alpha_index(straight, sampling)]
                            .as_entire_binding(),
                    },
                ],
            })
        };
        Page {
            bind_group: bind(a, b),
            maps: maps.is_some(),
            heights: false,
            flat: maps.is_some().then(|| bind(&self.black, &self.black)),
            textures,
            straight,
            sampling,
        }
    }

    /// Makes the MSAA color target for `format` `size` big unless it is made.
    fn msaa_view(&mut self, gpu: &Gpu, format: wgpu::TextureFormat, size: (u32, u32)) {
        if !self.msaa.contains_key(&(format, size)) {
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("msaa target"),
                size: extent(size),
                mip_level_count: 1,
                sample_count: self.samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            self.msaa
                .insert((format, size), texture.create_view(&Default::default()));
        }
    }

    /// Clears `target` to `clear` (linear, premultiplied) and draws `frame` over it. `viewport`
    /// is the logical size the frame was made for; it is stretched over the whole target.
    pub fn render(
        &mut self,
        gpu: &Gpu,
        frame: &Frame,
        viewport: (f64, f64),
        target: &Target,
        clear: Color,
    ) -> Stats {
        if self.compile_pending {
            self.compile_pipelines(gpu);
        }
        // The debug overlay's white texel, loaded the first frame it is shown (it draws the
        // frame's own lights and sprites too, so any frame may need it).
        #[cfg(feature = "debug-view")]
        if self.debug_shown && !self.regions.contains_key(&crate::debug::DEBUG_TEXTURE) {
            let mut white = AtlasBuilder::new(0);
            let image = crate::image::Image::new((3, 3), vec![255; 36]).expect("a 3×3 image");
            white.add(crate::debug::DEBUG_TEXTURE, image);
            if let Err(e) = self.load_atlas(gpu, &white) {
                panic!("the debug overlay's white texel didn't load: {e}");
            }
        }
        self.in_frame = true;
        let stats = self.render_marked(gpu, frame, viewport, target, clear);
        self.in_frame = false;
        stats
    }

    /// [`Renderer::render`], its pipelines counted as a frame's.
    fn render_marked(
        &mut self,
        gpu: &Gpu,
        frame: &Frame,
        viewport: (f64, f64),
        target: &Target,
        clear: Color,
    ) -> Stats {
        if self.overdraw {
            return self.render_overdraw(gpu, frame, viewport, target);
        }
        // Compute particles step once a frame, before anything draws them (`DECISIONS.md`, "3c
        // step 8, compute particles on native"); the frame drawn is marked where they are.
        // Each GI group's distance field from last frame, for simulations to collide with.
        let fields: Vec<crate::simulation::FieldSource> = self
            .gi_inputs
            .iter()
            .flatten()
            .filter_map(|g| {
                let layers = self.groups.get(g.group)?.layers.clone();
                Some(crate::simulation::FieldSource {
                    layers,
                    place: crate::simulation::FieldPlace {
                        origin: g.domain.origin,
                        texel: g.domain.texel,
                        size: g.domain.size,
                    },
                    view: g.distance.view.clone(),
                })
            })
            .collect();
        let simulated = self.sims.step(gpu, frame, &fields);
        let frame = simulated.as_ref().unwrap_or(frame);
        // The particle cap's share for this frame, for the particle shader's globals.
        self.particle_keep = self.particle_keep(gpu, frame);
        let now = |clock: &Option<Box<dyn Clock>>| clock.as_ref().map(|c| c.now_ns());
        let start = now(&self.clock);
        // Without HDR, groups or lighting the frame draws straight into the target, as before
        // groups.
        let lit = !frame.world.lighting.is_empty()
            || frame
                .world
                .items
                .iter()
                .any(|i| matches!(i.visual, Visual::Light(_)));
        let finish = frame.finish;
        // 8-bit runs the final pass only when the finish asks for more than tone mapping, or
        // when there's water, whose mirror reads a scene target (`docs/spec/water.md`).
        let watery = frame
            .world
            .items
            .iter()
            .any(|i| matches!(i.visual, Visual::Water(_)));
        // Light shafts add to a scene target too (`docs/spec/shafts.md`).
        let shafty = frame
            .world
            .items
            .iter()
            .any(|i| matches!(i.visual, Visual::Shaft(_)));
        // A screen flash adds its light in the final pass, in 8-bit too.
        let flashing = frame.screen_flash.is_on();
        let finished = self.hdr || finish.needs_8_bit_pass() || watery || shafty || flashing;
        let output_format = self.output_format();
        let direct = !self.hdr && self.groups.is_empty() && !lit && !finished;
        let mut groups = if direct {
            Vec::new()
        } else {
            split(frame, &self.groups, viewport)
        };
        // Each group's view before a blurred group's guard band shifts it: the debug overlay
        // draws the group's lights and sprites through it (track A step 3).
        #[cfg(feature = "debug-view")]
        let group_views: Vec<Affine> = groups.iter().map(|g| g.frame.world.view).collect();
        // A blurred group's pass sees past the viewport by its guard band: its view moves by
        // the band, in logical pixels, and its viewport grows by it on each side.
        let layouts: Vec<GroupLayout> = groups
            .iter_mut()
            .map(|g| {
                let inner = scaled(target.size, g.group.scale);
                let band = guard_band(g.group.blur, inner, viewport);
                let margin = (
                    band.0 as f64 * viewport.0 / inner.0 as f64,
                    band.1 as f64 * viewport.1 / inner.1 as f64,
                );
                let shift = Affine {
                    m: [1.0, 0.0, 0.0, 1.0, margin.0, margin.1],
                };
                g.frame.world.view = shift.then_local(g.frame.world.view);
                GroupLayout {
                    inner,
                    band,
                    viewport: (viewport.0 + 2.0 * margin.0, viewport.1 + 2.0 * margin.1),
                }
            })
            .collect();
        // Each group a GI domain names gets its own domain, from its own view (`crate::gi`).
        let caps = gpu.capabilities();
        // Each group's index among the renderer's groups, if GI may name it.
        let gi_index: Vec<Option<usize>> = groups
            .iter()
            .map(|g| {
                self.gi.as_ref()?;
                if g.implicit {
                    return None;
                }
                self.groups.iter().position(|l| l.layers == g.group.layers)
            })
            .collect();
        // The GI domains' settings, so the frame can borrow the renderer mutably meanwhile.
        let gi_specs: Vec<crate::gi::GiDomain> =
            self.gi.as_ref().map_or(Vec::new(), |g| g.domains.clone());
        let gi_spec = |index: usize| gi_specs.iter().find(|d| d.has(index));
        self.gi_frame = self.gi_frame.wrapping_add(1);
        // Each group's GI quality: the game's, under its domain's cap if it has one ("3b-GI's cost").
        let gi_game = self
            .gi
            .as_ref()
            .map_or(crate::gi::GiPreset::Medium.quality(), |g| {
                g.preset.quality()
            });
        let gi_qualities: Vec<crate::gi::GiQuality> = gi_index
            .iter()
            .map(|index| {
                index
                    .and_then(|index| gi_spec(index).map(|d| d.quality(index, gi_game)))
                    .unwrap_or(gi_game)
            })
            .collect();
        // Each GI group reads its own domain (M11 kept each group's own domain).
        let gi_source: Vec<Option<usize>> = (0..groups.len())
            .map(|i| gi_spec(gi_index[i]?).map(|_| i))
            .collect();
        let gi_domains: Vec<Option<(usize, crate::gi::internal::Domain)>> = groups
            .iter()
            .enumerate()
            .map(|(i, g)| {
                self.gi.as_ref()?;
                let index = gi_index[i]?;
                let named = gi_source[i] == Some(i);
                let per_logical = target.size.0 as f64 / viewport.0;
                let view = g.group.view(frame.view);
                named.then(|| {
                    let quality = gi_qualities[i];
                    (
                        index,
                        crate::gi::internal::domain(view, viewport, per_logical, quality),
                    )
                })
            })
            .collect();
        // How each domain treats height (M10; `DECISIONS.md`, "3b-GI M10, height-aware occlusion").
        let gi_heights: Vec<crate::gi::GiHeights> = gi_domains
            .iter()
            .map(|d| {
                let Some((index, _)) = d else {
                    return crate::gi::GiHeights::Flat;
                };
                self.gi
                    .as_ref()
                    .and_then(|gi| {
                        gi.domains
                            .iter()
                            .find(|g| g.first <= *index && *index <= g.last)
                    })
                    .map_or(crate::gi::GiHeights::Flat, |g| g.heights.built())
            })
            .collect();
        // Fog as a medium (M9; `DECISIONS.md`, "fog as a medium"), natively for now: each domain's
        // fog, and fog on its group's art taking GI's light.
        let gi_media: Vec<Option<crate::fog::Fog>> = groups
            .iter()
            .zip(&gi_domains)
            .map(|(g, d)| {
                d.as_ref()?;
                if cfg!(target_arch = "wasm32") {
                    return None;
                }
                let world = &g.frame.world;
                crate::gi::internal::domain_fog(
                    &world.fog,
                    &world.gi_layers,
                    g.group.layers.clone(),
                )
            })
            .collect();
        for (g, source) in groups.iter_mut().zip(&gi_source) {
            g.frame.world.gi_lit_fog = source.is_some() && !cfg!(target_arch = "wasm32");
        }
        #[cfg(feature = "runtime-text")]
        {
            let mut passes: Vec<&PassFrame> = groups.iter().map(|g| &g.frame.world).collect();
            if direct {
                passes.push(&frame.world);
            }
            passes.push(&frame.screen);
            self.prepare_runtime_text(gpu, &passes);
        }
        let after_text = now(&self.clock);
        // One run of draws per group, then the screen pass's (the whole frame's when direct).
        // Pixel art's grid starts on a whole device pixel of the target (3b-C step 2).
        let device_scale = target.size.0 as f64 / viewport.0;
        let mut batches = Batches::default();
        let mut runs = Vec::with_capacity(groups.len() + 1);
        let mut light_runs = Vec::with_capacity(groups.len() + 1);
        let mut distortion_runs = Vec::with_capacity(groups.len() + 1);
        let mut water_runs = Vec::with_capacity(groups.len() + 1);
        {
            let region = |id: TextureId| self.regions.get(&id).copied();
            let mesh_known = |id: MeshId| self.shapes.contains_key(&id);
            let text = |id: TextId, drawn: f64| {
                let baked = self.texts.get(&id).map(|(t, first)| (t, *first));
                #[cfg(feature = "runtime-text")]
                let baked = baked.or_else(|| self.runtime.layout(id, drawn));
                let _ = drawn;
                baked
            };
            let mut add = |passes: &[&PassFrame]| {
                let added = batch_passes_at(passes, device_scale, region, mesh_known, text);
                let lights = batches.light_draws.len();
                let distortions = batches.distortion_draws.len();
                let waters = batches.water_instances.len() as u32;
                runs.push(batches.append(added));
                light_runs.push(lights..batches.light_draws.len());
                distortion_runs.push(distortions..batches.distortion_draws.len());
                water_runs.push(waters..batches.water_instances.len() as u32);
            };
            // The debug overlay (track A, `crate::debug`) draws before the screen pass, in its run.
            // What each group (or the straight world pass) draws, through its own view, then the
            // game's shapes through the world view on top, so a sprite's quad never hides the
            // collision box under it (track A step 3; the order changed at step 5's review).
            #[cfg(feature = "debug-view")]
            let drawn: Vec<(Vec<crate::debug::DebugShape>, Affine)> = if !self.debug_shown {
                Vec::new()
            } else if direct {
                let shapes = crate::debug::frame_shapes(&frame.world.items);
                vec![(shapes, frame.world.view)]
            } else {
                groups
                    .iter()
                    .zip(&group_views)
                    .map(|(g, view)| (crate::debug::frame_shapes(&g.frame.world.items), *view))
                    .collect()
            };
            #[cfg(feature = "debug-view")]
            let debug = {
                let mut runs: Vec<(&[crate::debug::DebugShape], Affine)> = drawn
                    .iter()
                    .map(|(shapes, view)| (shapes.as_slice(), *view))
                    .collect();
                if self.debug_shown {
                    runs.push((&frame.debug, frame.world.view));
                }
                crate::debug::screen_pass_runs(&runs, viewport)
            };
            let mut screen: Vec<&PassFrame> = Vec::with_capacity(2);
            #[cfg(feature = "debug-view")]
            screen.push(&debug);
            screen.push(&frame.screen);
            if direct {
                let mut all = vec![&frame.world];
                all.extend(screen);
                add(&all);
            } else {
                for group in &groups {
                    add(&[&group.frame.world]);
                }
                add(&screen);
            }
        }
        self.push_overlay(&mut batches, viewport, target.size);
        if let Some(last) = runs.last_mut() {
            if self.gi_auto.is_some()
                && let Some(timings) = self.gpu_timer.latest()
            {
                let gi_ms: f64 = timings
                    .passes
                    .iter()
                    .filter(|(label, _)| label.starts_with("gi "))
                    .map(|(_, ms)| *ms)
                    .sum();
                self.gi_auto_observe(timings.frame_ms as f32, gi_ms as f32, target.size);
            }
            last.end = batches.draws.len();
        }
        // Light shafts (`docs/spec/shafts.md`): each group's checked shafts (at most
        // `MAX_SHAFTS`, by layer), each with its centre and radius in the scene's UV; and for each
        // shaft layer, the group's items on layers in front of it, batched again in the scene's
        // view (without the guard band's margin, outlines or glows) to draw its mask.
        let mut shaft_lists: Vec<Vec<ShaftAt>> = vec![Vec::new(); groups.len()];
        let mut shaft_masks: Vec<Vec<(i32, std::ops::Range<usize>)>> =
            vec![Vec::new(); groups.len()];
        if !direct {
            let region = |id: TextureId| self.regions.get(&id).copied();
            let mesh_known = |id: MeshId| self.shapes.contains_key(&id);
            let text = |id: TextId, drawn: f64| {
                let baked = self.texts.get(&id).map(|(t, first)| (t, *first));
                #[cfg(feature = "runtime-text")]
                let baked = baked.or_else(|| self.runtime.layout(id, drawn));
                let _ = drawn;
                baked
            };
            for (i, group) in groups.iter().enumerate() {
                let world = &group.frame.world;
                let margin = (
                    (layouts[i].viewport.0 - viewport.0) / 2.0,
                    (layouts[i].viewport.1 - viewport.1) / 2.0,
                );
                let unshift = Affine {
                    m: [1.0, 0.0, 0.0, 1.0, -margin.0, -margin.1],
                };
                let mut list: Vec<_> = world
                    .items
                    .iter()
                    .filter_map(|item| match item.visual {
                        Visual::Shaft(s) if s.check().is_ok() => {
                            let node = unshift.then_local(world.view.then_local(item.transform));
                            let (x, y) = node.apply((0.0, 0.0));
                            let r = s.radius * crate::batch::scale(&node.m);
                            let center = (x / viewport.0, y / viewport.1);
                            Some((item.layer, s, center, (r / viewport.0, r / viewport.1)))
                        }
                        _ => None,
                    })
                    .collect();
                if list.is_empty() {
                    continue;
                }
                list.sort_by_key(|s| s.0);
                list.truncate(crate::shafts::MAX_SHAFTS);
                let mut layers: Vec<i32> = list.iter().map(|s| s.0).collect();
                layers.dedup();
                for layer in layers {
                    let mut front = world.clone();
                    front.view = unshift.then_local(world.view);
                    front.views = (
                        unshift.then_local(world.views.0),
                        unshift.then_local(world.views.1),
                    );
                    front.items.retain(|item| item.layer > layer);
                    for item in &mut front.items {
                        item.outline = None;
                        item.glow = None;
                    }
                    let added = batch_passes_at(&[&front], device_scale, region, mesh_known, text);
                    shaft_masks[i].push((layer, batches.append(added)));
                }
                shaft_lists[i] = list;
            }
        }
        let shafts: Vec<bool> = shaft_lists.iter().map(|l| !l.is_empty()).collect();
        // GI's inject draws, after every pass's own.
        let mut gi_runs: Vec<Option<std::ops::Range<usize>>> = vec![None; groups.len()];
        // Each GI group's own water, in its domain's texels (`docs/spec/water.md`).
        let mut gi_water_runs: Vec<std::ops::Range<u32>> = vec![0..0; groups.len()];
        let mut gi_tables: Vec<crate::gi::internal::GiLightTable> =
            vec![Default::default(); groups.len()];
        // Lights injected across a depth gap, per group (M11, D with depth).
        let mut gi_depth: Vec<Vec<crate::batch::LightInstance>> = vec![Vec::new(); groups.len()];
        // Groups skipping their field and cascades this frame ("3b-GI's cost").
        let mut gi_skip = vec![false; groups.len()];
        // Each domain's emitted light this frame, to tell when it changes ("3b-GI's cost").
        let mut gi_power = vec![0.0f32; groups.len()];
        {
            let region = |id: TextureId| self.regions.get(&id).copied();
            let mesh_known = |id: MeshId| self.shapes.contains_key(&id);
            let text = |id: TextId, drawn: f64| {
                let baked = self.texts.get(&id).map(|(t, first)| (t, *first));
                #[cfg(feature = "runtime-text")]
                let baked = baked.or_else(|| self.runtime.layout(id, drawn));
                let _ = drawn;
                baked
            };
            for (i, group) in groups.iter().enumerate() {
                if let Some((_, domain)) = gi_domains[i] {
                    let view = crate::gi::internal::domain_view(&domain);
                    let budget = self.gi.as_ref().map_or(0, |g| g.disc_budget);
                    let mut added = crate::batch::batch_gi_discs(
                        &group.frame.world,
                        view,
                        region,
                        mesh_known,
                        text,
                        |id| self.gi_art.get(&id).copied(),
                        |id| self.gi_mesh_art.get(&id).copied(),
                        budget,
                    );
                    // M11: what other groups add, where it appears on screen.
                    let into = |k: usize| {
                        let across = crate::gi::internal::gi_across(
                            groups[k].frame.world.view,
                            group.frame.world.view,
                        );
                        view.then_local(across)
                    };
                    let mut more = Vec::new();
                    // Whether it may skip its field and cascades: nothing of its own in GI, and
                    // what comes in only lights across a gap and art below the threshold.
                    let skip_below = gi_index[i]
                        .and_then(|index| gi_spec(index).and_then(|s| s.skip_below(index)));
                    let own_empty = added.instances.is_empty() && added.gi_lights.is_empty();
                    let mut faint = true;
                    // Option D: other groups' emitters and lights injected at a strength.
                    let injections = gi_index[i]
                        .and_then(gi_spec)
                        .filter(|_| !cfg!(target_arch = "wasm32"))
                        .map_or(&[][..], |spec| &spec.injections[..]);
                    for injection in injections.iter().filter(|j| Some(j.to) == gi_index[i]) {
                        let Some(k) =
                            (0..groups.len()).find(|&k| gi_index[k] == Some(injection.from))
                        else {
                            continue;
                        };
                        let mut extra = crate::batch::batch_gi_injected(
                            &groups[k].frame.world,
                            into(k),
                            region,
                            mesh_known,
                            text,
                            injection.strength,
                            injection.art,
                        );
                        // The game's gap, or the groups' depth difference (track G M4).
                        let across = injection.gap_between(&groups[k].group, &group.group);
                        faint &= across > 0.0
                            && (extra.instances.is_empty()
                                || skip_below.is_some_and(|below| injection.art < below));
                        // Across a gap, its point and spot lights light this group from that far
                        // off its plane, in GI texels.
                        if across > 0.0 {
                            let gap = (across as f64 / domain.texel) as f32;
                            for mut light in extra.gi_lights.drain(..) {
                                light.color[3] = gap;
                                gi_depth[i].push(light);
                            }
                        }
                        more.push(extra);
                    }
                    if skip_below.is_some()
                        && own_empty
                        && faint
                        && gi_media[i].is_none()
                        && gi_heights[i] == crate::gi::GiHeights::Flat
                    {
                        gi_skip[i] = true;
                        more.clear();
                    }
                    for extra in &mut more {
                        added.gi_lights.append(&mut extra.gi_lights);
                    }
                    let quality = self.gi.as_ref().map(|_| gi_qualities[i]);
                    let spacing = quality.map_or(1, |q| q.spacing);
                    let margin = quality.map_or(0.0, |q| q.margin);
                    // Lights fade in across the margin, so none pops as it enters.
                    let lights: Vec<_> = added
                        .gi_lights
                        .iter()
                        .map(|light| {
                            let fade = crate::gi::internal::gi_entry_fade(
                                light.center,
                                domain.size,
                                margin,
                            );
                            let mut light = *light;
                            light.color[0] *= fade;
                            light.color[1] *= fade;
                            light.color[2] *= fade;
                            light
                        })
                        .collect();
                    gi_tables[i] =
                        crate::gi::internal::gi_light_table(&lights, domain.size, spacing);
                    let area = |id: MeshId| self.mesh_areas.get(&id).copied();
                    gi_power[i] = crate::gi::internal::gi_light_power(&added, area, &lights)
                        + more
                            .iter()
                            .map(|m| crate::gi::internal::gi_light_power(m, area, &[]))
                            .sum::<f32>();
                    let waters = batches.water_instances.len() as u32;
                    let run = batches.append(added);
                    gi_water_runs[i] = waters..batches.water_instances.len() as u32;
                    let end = more
                        .into_iter()
                        .fold(run.end, |_, extra| batches.append(extra).end);
                    gi_runs[i] = Some(run.start..end);
                }
            }
        }
        // Domains with tinted media or glass (transmittance occluders) carry colour through their
        // cascades, natively for now (`DECISIONS.md`, "3b-GI M9, participating media").
        let gi_tinted: Vec<bool> = gi_runs
            .iter()
            .zip(&gi_media)
            .zip(&gi_heights)
            .map(|((run, medium), heights)| {
                let tinted_fog = medium.is_some_and(|f| crate::gi::internal::medium_tints(f.color));
                // A height-aware domain carries one grey transmittance, for now (M10).
                !cfg!(target_arch = "wasm32")
                    && *heights == crate::gi::GiHeights::Flat
                    && run.is_some()
                    && (tinted_fog
                        || run.as_ref().is_some_and(|run| {
                            batches.draws[run.clone()].iter().any(|d| {
                                matches!(
                                    d.source,
                                    Source::Page(_) | Source::SwayPage(_) | Source::Mesh { .. }
                                ) && batches.instances
                                    [d.instances.start as usize..d.instances.end as usize]
                                    .iter()
                                    .any(|i| i.fog[0] == 2.0)
                            })
                        }))
            })
            .collect();
        // Each domain's passes' height rule (M10): 0 flat; 1 the height-field march, with the
        // tallest height anything in the domain has, in GI texels, past which nothing shows over a
        // horizon.
        let gi_tallest: Vec<f32> = gi_runs
            .iter()
            .zip(&gi_heights)
            .map(|(run, heights)| match run {
                Some(run) if *heights == crate::gi::GiHeights::March => {
                    let mut tallest = 0.0f32;
                    for d in &batches.draws[run.clone()] {
                        let range = d.instances.start as usize..d.instances.end as usize;
                        match d.source {
                            Source::Page(_) | Source::SwayPage(_) | Source::Mesh { .. } => {
                                for i in &batches.instances[range] {
                                    tallest = tallest.max(i.light[3]);
                                }
                            }
                            Source::Font(_) => {
                                for i in &batches.text_instances[range] {
                                    tallest = tallest.max(i.light[3]);
                                }
                            }
                            _ => {}
                        }
                    }
                    tallest
                }
                _ => 0.0,
            })
            .collect();
        let height_taps = |i: usize| -> [f32; 4] {
            match gi_heights[i] {
                crate::gi::GiHeights::Flat => [0.0; 4],
                crate::gi::GiHeights::March => [1.0, gi_tallest[i], 0.0, 0.0],
            }
        };
        let after_batch = now(&self.clock);
        self.upload_meshes(gpu, &batches, frame.time);

        // Globals: the output's in slot 0, then each group's, then each group's light pass. Item
        // passes scale the light they read; light passes the light they write (8-bit light
        // buffers store light / 2).
        let rows = self.ramps.capacity as f32;
        let (read, write) = if self.hdr { (1.0, 1.0) } else { (2.0, 0.5) };
        // Every world pass turns by the camera's rotation alike, so they share its up on screen
        // (3b-C step 5); the screen pass has no fog, and GI's passes are level in their domains.
        let world_up = crate::batch::up_on_screen(&frame.view.matrix(viewport));
        // The particle cap (`DECISIONS.md`, "M7's per-tier particle cap"): the share dropped,
        // so 0, as every other pass writes it, keeps all.
        let thin = 1.0 - self.particle_keep;
        let slot_up = |(w, h): (f64, f64), light: f32, (ux, uy): (f64, f64)| -> Vec<u8> {
            [
                w as f32, h as f32, rows, light, ux as f32, uy as f32, thin, 0.0,
            ]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect()
        };
        let slot = |size: (f64, f64), light: f32| slot_up(size, light, world_up);
        // Then each group's GI inject pass, over its domain's texels, scaling emission into an
        // 8-bit target.
        let gi_scale = if caps.half_float_targets { 1.0 } else { 0.125 };
        let gi_slot = |d: &Option<(usize, crate::gi::internal::Domain)>| match d {
            Some((_, d)) => slot_up((d.size.0 as f64, d.size.1 as f64), gi_scale, (0.0, 1.0)),
            None => slot_up((1.0, 1.0), gi_scale, (0.0, 1.0)),
        };
        let globals: Vec<Vec<u8>> = std::iter::once(slot(viewport, read))
            .chain(layouts.iter().map(|l| slot(l.viewport, read)))
            .chain(layouts.iter().map(|l| slot(l.viewport, write)))
            .chain(gi_domains.iter().map(gi_slot))
            .collect();
        self.globals.write(gpu, &self.globals_layout, &globals);
        // Offscreen parameters: the whole source in slot 0, then each group's composite and,
        // when blurred, its blur across and down.
        let mut params_slots = vec![params(ALL, [0.0; 2], 0.0, &[])];
        let mut composite_slots = Vec::with_capacity(groups.len());
        let mut blur_slots = Vec::with_capacity(groups.len());
        for (group, layout) in groups.iter().zip(&layouts) {
            composite_slots.push(params_slots.len());
            let amount = group.group.bloom as f32;
            params_slots.push(params(layout.rect(), [0.0; 2], amount, &[]));
            let blur = group.group.blur;
            if blur > 0.0 {
                let (w, h) = layout.size();
                let across = blur_taps(blur * layout.inner.0 as f64 / viewport.0);
                let down = blur_taps(blur * layout.inner.1 as f64 / viewport.1);
                blur_slots.push(Some(params_slots.len()));
                params_slots.push(params(ALL, [1.0 / w as f32, 0.0], 0.0, &across));
                params_slots.push(params(ALL, [0.0, 1.0 / h as f32], 0.0, &down));
            } else {
                blur_slots.push(None);
            }
        }
        // The JFA's steps for each GI group: log2(max(W, H)) halving jumps, then one more at 1
        // ("JFA+1"), each its own slot.
        let gi_jumps: Vec<Vec<usize>> = gi_domains
            .iter()
            .map(|d| {
                let Some((_, domain)) = d else {
                    return Vec::new();
                };
                let side = domain.size.0.max(domain.size.1).max(2);
                let mut k = (side.next_power_of_two() / 2).min(crate::gi::internal::GI_FIELD_REACH);
                let mut slots = Vec::new();
                while k >= 1 {
                    params_slots.push(params(ALL, [0.0; 2], k as f32, &[]));
                    slots.push(params_slots.len() - 1);
                    k /= 2;
                }
                params_slots.push(params(ALL, [0.0; 2], 1.0, &[]));
                slots.push(params_slots.len() - 1);
                slots
            })
            .collect();
        // "3b-GI's cost": levels from GI_KEEP_FROM up march every other frame. Between, a flat
        // domain reuses them where it marched the frame before, kept its size and texel, moved no
        // further than its margin and isn't showing a cascade: level GI_KEEP_FROM - 1 then reads
        // the kept grid where it lies now (its offset and probes across and down).
        let keep_from = crate::gi::internal::GI_KEEP_FROM;
        let gi_reuse: Vec<Option<[f32; 4]>> = gi_domains
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let (_, domain) = d.as_ref()?;
                let showing = matches!(self.gi_debug, Some(crate::gi::GiDebug::Cascade(_)));
                if self.gi_frame.is_multiple_of(2)
                    || showing
                    || gi_heights[i] != crate::gi::GiHeights::Flat
                    || crate::gi::internal::cascades(domain.size, gi_qualities[i].spacing).len()
                        <= keep_from
                {
                    return None;
                }
                let inputs = self.gi_inputs.get(i)?.as_ref()?;
                let kept = inputs.kept.as_ref()?;
                // Settling: every level marches for a while after the light changes.
                if inputs.settle_until >= self.gi_frame
                    || crate::gi::internal::gi_light_changed(inputs.power, gi_power[i])
                {
                    return None;
                }
                if kept.frame.wrapping_add(1) != self.gi_frame
                    || kept.size != domain.size
                    || kept.texel != domain.texel
                    || kept.through.is_some() != gi_tinted[i]
                {
                    return None;
                }
                let margin =
                    gi_qualities[i].margin as f64 / (1.0 + 2.0 * gi_qualities[i].margin as f64);
                let moved = (
                    (domain.origin.0 - kept.origin.0) / domain.texel,
                    (domain.origin.1 - kept.origin.1) / domain.texel,
                );
                if moved.0.abs() > domain.size.0 as f64 * margin
                    || moved.1.abs() > domain.size.1 as f64 * margin
                {
                    return None;
                }
                Some([
                    (kept.offset.0 as f64 + moved.0) as f32,
                    (kept.offset.1 as f64 + moved.1) as f32,
                    kept.probes.0 as f32,
                    kept.probes.1 as f32,
                ])
            })
            .collect();
        // Each GI group's cascades, top first, and its integration (`DECISIONS.md`, "3b-GI M3").
        let gi_emission_scale = if caps.half_float_targets { 1.0 } else { 8.0 };
        let gi_cascade_slots: Vec<(Vec<usize>, usize, usize)> = gi_domains
            .iter()
            .enumerate()
            .map(|(group, d)| {
                let i = &group;
                let Some((_, domain)) = d else {
                    return (Vec::new(), 0, 0);
                };
                {
                    let heights = height_taps(group);
                    let gi_spacing = gi_qualities[group].spacing;
                    let levels = crate::gi::internal::cascades(domain.size, gi_spacing);
                    let size = [domain.size.0 as f32, domain.size.1 as f32];
                    let placed = |c: &crate::gi::internal::Cascade| c.placed(domain);
                    // Bounce reads last frame's surface light, where the domain only moved.
                    let amount = self.gi.as_ref().map_or(0.0, |g| g.bounce);
                    let last =
                        self.gi_inputs.get(*i).and_then(|g| g.as_ref()).filter(|g| {
                            g.domain.size == domain.size && g.domain.texel == domain.texel
                        });
                    let bounce = match last {
                        Some(g) if amount > 0.0 => [
                            ((domain.origin.0 - g.domain.origin.0) / domain.texel).round() as f32,
                            ((domain.origin.1 - g.domain.origin.1) / domain.texel).round() as f32,
                            amount,
                            1.0,
                        ],
                        _ => [0.0; 4],
                    };
                    // A height-aware domain's sky comes from above, over walls (M10).
                    let sky_above = match self.gi.as_ref().map(|g| g.sky) {
                        Some(crate::gi::GiSky::Above) if heights[0] == 0.0 => 1.0,
                        _ => 0.0,
                    };
                    let knobs = self.gi.as_ref().map_or(
                        [crate::gi::GI_FIX_UNDER as f32, 1.0, 0.0, 0.0],
                        |_| {
                            let q = gi_qualities[group];
                            [q.fix_under as f32, q.rays as f32, 0.0, 0.0]
                        },
                    );
                    let [fog_ramp, fog_color] =
                        crate::gi::internal::medium_taps(gi_media[group], *domain);
                    let mut slots = Vec::new();
                    for (i, c) in levels.iter().enumerate().rev() {
                        let above = levels.get(i + 1);
                        let (offset, probes) = placed(c);
                        let (up_offset, up) = above.map_or(((0, 0), (0, 0)), placed);
                        let rect = [
                            c.spacing as f32,
                            c.block as f32,
                            c.start as f32,
                            c.length as f32,
                        ];
                        let mut tap =
                            [probes.1 as f32, gi_emission_scale, up.0 as f32, up.1 as f32];
                        let amount = if above.is_some() { 1.0 } else { 0.0 };
                        let unit = [
                            domain.texel as f32,
                            sky_above,
                            offset.0 as f32,
                            offset.1 as f32,
                        ];
                        let step = crate::gi::internal::gi_mark_step(gi_spacing);
                        let mut up_tap = [up_offset.0 as f32, up_offset.1 as f32, 0.0, step];
                        // Reading the kept levels where they lie now.
                        if let Some(kept) = gi_reuse[group].filter(|_| i + 1 == keep_from) {
                            up_tap[0] = kept[0];
                            up_tap[1] = kept[1];
                            tap[2] = kept[2];
                            tap[3] = kept[3];
                        }
                        params_slots.push(gi_params_more(
                            rect,
                            size,
                            probes.0 as f32,
                            amount,
                            [tap, unit, up_tap, bounce],
                            &[knobs, fog_ramp, fog_color, heights],
                        ));
                        slots.push(params_slots.len() - 1);
                    }
                    let c = levels[0];
                    let (offset, probes) = placed(&c);
                    let rect = [c.spacing as f32, c.block as f32, 0.0, 0.0];
                    let (across, down) = (probes.0 as f32, probes.1 as f32);
                    let tap = [offset.0 as f32, offset.1 as f32, 0.0, 0.0];
                    params_slots.push(gi_params(
                        rect,
                        size,
                        across,
                        down,
                        [tap, heights, [0.0; 4], [0.0; 4]],
                    ));
                    let integrate = params_slots.len() - 1;
                    // The surface pass gathers from cascade 1 (the one level there's always above 0's
                    // own short interval, so a domain of one level gathers from 0).
                    let c = levels.get(1).copied().unwrap_or(levels[0]);
                    let (offset, probes) = placed(&c);
                    let rect = [c.spacing as f32, c.block as f32, 0.0, 0.0];
                    let tap = [offset.0 as f32, offset.1 as f32, 0.0, 0.0];
                    let rim = self.gi.as_ref().map_or(crate::gi::GI_RIM, |g| g.rim);
                    let (fade_from, fade_to) =
                        crate::gi::internal::gi_rim_texels(rim, domain.texel);
                    let fade = [fade_from, fade_to, gi_emission_scale, sky_above];
                    params_slots.push(gi_params(
                        rect,
                        size,
                        probes.0 as f32,
                        probes.1 as f32,
                        [tap, fade, heights, [0.0; 4]],
                    ));
                    (slots, integrate, params_slots.len() - 1)
                }
            })
            .collect();
        // A GI debug view's slot: the map from the group target's UV to its domain's, through
        // the group's view (a scale and a shift), and the view's scale.
        // A group sharing another's domain (M11's option B) maps through that group's view, so it
        // reads its light where it appears on screen.
        // Each is the shift (`rect.xy`, with the scale's diagonal in `rect.zw`) and the whole
        // linear part (`taps[8]`, two columns), so a turned view maps too (3b-C step 5; see
        // [`turned_offscreen`]). Level, the linear part is the diagonal scale.
        let gi_maps: Vec<Option<([f32; 4], [f32; 4])>> = layouts
            .iter()
            .zip(&gi_source)
            .map(|(layout, source)| {
                let source = (*source)?;
                let (_, domain) = gi_domains[source].as_ref()?;
                let extent = |n: u32| domain.texel * n as f64;
                let (w, h) = (extent(domain.size.0), extent(domain.size.1));
                // Group UV to its viewport's pixels, back through its view to the world, then
                // into the domain's UV.
                let to_pixels = Affine {
                    m: [layout.viewport.0, 0.0, 0.0, layout.viewport.1, 0.0, 0.0],
                };
                let to_world =
                    crate::gi::internal::gi_across(to_pixels, groups[source].frame.world.view);
                let to_domain = Affine {
                    m: [
                        1.0 / w,
                        0.0,
                        0.0,
                        1.0 / h,
                        -domain.origin.0 / w,
                        -domain.origin.1 / h,
                    ],
                };
                let [a, b, c, d, e, f] = to_domain.then_local(to_world).m;
                Some((
                    [e, f, a, d].map(|v| v as f32),
                    [a, b, c, d].map(|v| v as f32),
                ))
            })
            .collect();
        let gi_view_slots: Vec<Option<usize>> = gi_maps
            .iter()
            .enumerate()
            .map(|(i, rect)| {
                use crate::gi::GiDebug;
                let (view, (rect, linear)) = (self.gi_debug?, (*rect)?);
                let amount = match view {
                    GiDebug::Emission if !caps.half_float_targets => 8.0,
                    GiDebug::Bounce => self.gi.as_ref().map_or(0.0, |g| g.bounce),
                    _ => 1.0,
                };
                // M12's views: the domain's size, and a level's geometry or the heights' rule.
                let (_, domain) = gi_domains[gi_source[i]?]?;
                let size = [domain.size.0 as f32, domain.size.1 as f32];
                let gi_spacing = gi_qualities[gi_source[i]?].spacing;
                let levels = crate::gi::internal::cascades(domain.size, gi_spacing);
                let level = |k: usize| {
                    let c = levels[k.min(levels.len() - 1)];
                    let (offset, probes) = c.placed(&domain);
                    [
                        [
                            c.spacing as f32,
                            c.block as f32,
                            offset.0 as f32,
                            offset.1 as f32,
                        ],
                        [probes.0 as f32, probes.1 as f32, 0.0, 0.0],
                    ]
                };
                params_slots.push(gi_params_more(
                    rect,
                    size,
                    0.0,
                    amount,
                    [
                        match view {
                            GiDebug::Cascade(k) => level(k as usize)[0],
                            GiDebug::Directional => level(1)[0],
                            GiDebug::Heights => height_taps(gi_source[i]?),
                            _ => [0.0; 4],
                        },
                        match view {
                            GiDebug::Cascade(k) => level(k as usize)[1],
                            GiDebug::Directional => level(1)[1],
                            _ => [0.0; 4],
                        },
                        [0.0; 4],
                        [0.0; 4],
                    ],
                    &[[0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4], linear],
                ));
                Some(params_slots.len() - 1)
            })
            .collect();
        // Each GI group's read of the surface light into its light target, with its ambient
        // occlusion (native only for now: `DECISIONS.md`, "3b-GI M8, shared distance-field
        // effects").
        let gi_read_slots: Vec<Option<usize>> = gi_maps
            .iter()
            .zip(groups.iter())
            .enumerate()
            .map(|(i, (rect, g))| {
                let source = gi_source[i]?;
                let ((rect, linear), (_, domain)) = ((*rect)?, gi_domains[source].as_ref()?);
                let size = [domain.size.0 as f32, domain.size.1 as f32];
                let ao = g.group.ambient_occlusion;
                let strength = if cfg!(target_arch = "wasm32") {
                    0.0
                } else {
                    ao.strength as f32
                };
                let mut taps = [[0.0; 4]; 4];
                taps[0] = [strength, (ao.radius / domain.texel) as f32, 0.0, 0.0];
                taps[1] = height_taps(source);
                let more = [[0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4], linear];
                params_slots.push(gi_params_more(rect, size, 0.0, write, taps, &more));
                Some(params_slots.len() - 1)
            })
            .collect();
        // Bloom: its first downsample, the downsamples down the chain, the upsamples back up
        // (from the smallest), and the output copy.
        let bloom = frame.bloom;
        let bloom_on = self.hdr && bloom.is_on();
        let bloom_sizes = if bloom_on {
            mip_sizes(target.size, bloom.mips)
        } else {
            Vec::new()
        };
        let bloom_first = params_slots.len();
        if bloom_on {
            let texel = |(w, h): (u32, u32)| [1.0 / w as f32, 1.0 / h as f32];
            let threshold = [(bloom.threshold, bloom.soft)];
            let mut first = params(ALL, texel(target.size), 0.0, &threshold);
            // The screen flash's light, added to every tap (3c step 2): the second tap's xyz.
            let light = frame.screen_flash.light();
            for (k, v) in light.iter().enumerate() {
                let at = 48 + 4 * k;
                first[at..at + 4].copy_from_slice(&v.to_le_bytes());
            }
            params_slots.push(first);
            for &size in &bloom_sizes[..bloom_sizes.len() - 1] {
                params_slots.push(params(ALL, texel(size), 0.0, &[]));
            }
            params_slots.push(params(ALL, [0.0; 2], 0.0, &[(bloom.radius, 0.0)]));
        }
        let bloom_up = bloom_first + bloom_sizes.len();
        // The final pass: the bloom amount (strength over the mips) and the finish. A grade
        // whose LUTs aren't added draws ungraded.
        let graded = finish
            .grade
            .filter(|g| self.luts.contains_key(&g.from) && self.luts.contains_key(&g.to));
        let bloom_amount = if bloom_on {
            (bloom.strength / bloom_sizes.len() as f64) as f32
        } else {
            0.0
        };
        // Distortion: which groups bend what's behind them, and their apply passes' slots.
        let distorts: Vec<bool> = (0..groups.len())
            .map(|i| self.hdr && self.distortion && !distortion_runs[i].is_empty())
            .collect();
        let mut distort_slots = vec![0; groups.len()];
        for (i, layout) in layouts.iter().enumerate() {
            if distorts[i] {
                distort_slots[i] = params_slots.len();
                params_slots.push(distort_params(viewport, layout.rect()));
            }
        }
        // Water (`docs/spec/water.md`): which groups mirror, which of those ripple (as
        // distortion, in HDR with float targets), and the slots of their refraction and mirror.
        let waters: Vec<bool> = (0..groups.len())
            .map(|i| !water_runs[i].is_empty())
            .collect();
        let ripples: Vec<bool> = (0..groups.len())
            .map(|i| waters[i] && self.hdr && self.distortion)
            .collect();
        let mut water_slots = vec![(0, 0); groups.len()];
        for (i, layout) in layouts.iter().enumerate() {
            if waters[i] {
                let margin = (
                    (layout.viewport.0 - viewport.0) / 2.0,
                    (layout.viewport.1 - viewport.1) / 2.0,
                );
                water_slots[i] = (params_slots.len(), params_slots.len() + 1);
                params_slots.push(distort_params(viewport, layout.rect()));
                params_slots.push(water_params(viewport, layout.rect(), margin));
            }
        }
        // Light shafts: each shaft's slot, for its disc and its blur.
        let taps = if cfg!(target_arch = "wasm32") {
            crate::shafts::SHAFT_TAPS_WEB
        } else {
            crate::shafts::SHAFT_TAPS
        };
        let shaft_slots: Vec<Vec<usize>> = shaft_lists
            .iter()
            .map(|list| {
                list.iter()
                    .map(|(_, s, center, radius)| {
                        let k = s.strength as f32;
                        let color = [s.color.r * k, s.color.g * k, s.color.b * k];
                        params_slots.push(shaft_params(
                            *center, *radius, color, s.length, s.decay, taps,
                        ));
                        params_slots.len() - 1
                    })
                    .collect()
            })
            .collect();
        // GI's mirrored emission: the groups with a domain and water, and the slots of their
        // emission's copy and mirror, over the domain.
        let gi_waters: Vec<bool> = (0..groups.len())
            .map(|i| gi_domains[i].is_some() && !gi_water_runs[i].is_empty())
            .collect();
        let mut gi_water_slots = vec![(0, 0); groups.len()];
        for (i, d) in gi_domains.iter().enumerate() {
            if let (true, Some((_, domain))) = (gi_waters[i], d) {
                let size = (domain.size.0 as f64, domain.size.1 as f64);
                gi_water_slots[i] = (params_slots.len(), params_slots.len() + 1);
                params_slots.push(distort_params(size, ALL));
                params_slots.push(water_params(size, ALL, (0.0, 0.0)));
            }
        }
        // Motion blur: the groups whose sprites or meshes moved over the step, or whose ground's
        // eye did (its previous and current steps' eyes differ; the same with object-only motion).
        let blur = frame.motion_blur;
        let moving: Vec<bool> = (0..groups.len())
            .map(|i| {
                let draws = &batches.draws[runs[i].clone()];
                let viewed = self.gi_debug.is_some() && gi_source[i].is_some();
                !viewed
                    && self.motion_blur()
                    && blur.is_on()
                    && draws.iter().any(|d| {
                        let range = d.instances.start as usize..d.instances.end as usize;
                        match d.source {
                            Source::Page(_) | Source::SwayPage(_) | Source::Mesh { .. } => batches
                                .instances[range]
                                .iter()
                                .any(|i| i.motion != [0.0; 6]),
                            Source::Ground { .. } => batches.ground_instances[range]
                                .iter()
                                .any(|g| g.previous != g.current),
                            _ => false,
                        }
                    })
            })
            .collect();
        // Each group with halos (natively only, for now): its jump flood's steps' slots, from the
        // widest reach in target pixels down to 1, then 1 again.
        let halo_groups: Vec<bool> = (0..groups.len())
            .map(|i| {
                !cfg!(target_arch = "wasm32")
                    && caps.half_float_targets
                    && batches.mask_runs.get(i).is_some_and(|r| !r.is_empty())
            })
            .collect();
        // Each group's halo passes keep to this box, in target pixels, where it's known.
        let mut halo_boxes: Vec<Option<(u32, u32, u32, u32)>> = vec![None; groups.len()];
        let halo_jumps: Vec<Vec<usize>> = (0..groups.len())
            .map(|i| {
                if !halo_groups[i] {
                    return Vec::new();
                }
                let layout = &layouts[i];
                let per = layout.inner.0 as f64 / layout.viewport.0.max(1.0);
                let reach = batches.draws[runs[i].clone()]
                    .iter()
                    .filter(|d| d.source == Source::Halo)
                    .flat_map(|d| {
                        &batches.halo_instances
                            [d.instances.start as usize..d.instances.end as usize]
                    })
                    .map(|h| h.params[1].max(h.params[2]) as f64)
                    .fold(0.0, f64::max);
                let far = ((reach + 2.0) * per).ceil().max(1.0) as u32;
                // The halos' box in target pixels, when the group has no guard band to offset it.
                if layout.band == (0, 0) {
                    let mut low = (f64::MAX, f64::MAX);
                    let mut high = (f64::MIN, f64::MIN);
                    let draws = batches.draws[runs[i].clone()]
                        .iter()
                        .filter(|d| d.source == Source::Halo);
                    for d in draws {
                        for k in d.instances.clone() {
                            let h = batches.halo_instances[k as usize];
                            let bounds = match batches.halo_meshes[k as usize] {
                                Some((mesh, bucket)) => match self.meshes.get(mesh, bucket) {
                                    Some((_, Some(m))) => m.bounds,
                                    _ => [
                                        f32::MIN / 4.0,
                                        f32::MIN / 4.0,
                                        f32::MAX / 4.0,
                                        f32::MAX / 4.0,
                                    ],
                                },
                                None => h.bounds,
                            };
                            let a = h.affine.map(|v| v as f64);
                            let grow = h.params[1].max(h.params[2]) as f64 + 2.0;
                            for (x, y) in [
                                (bounds[0], bounds[1]),
                                (bounds[2], bounds[1]),
                                (bounds[0], bounds[3]),
                                (bounds[2], bounds[3]),
                            ] {
                                let (x, y) = (x as f64, y as f64);
                                let p = (a[0] * x + a[2] * y + a[4], a[1] * x + a[3] * y + a[5]);
                                low = (low.0.min(p.0 - grow), low.1.min(p.1 - grow));
                                high = (high.0.max(p.0 + grow), high.1.max(p.1 + grow));
                            }
                        }
                    }
                    let size = layout.size();
                    let clamp = |v: f64, n: u32| (v * per).floor().clamp(0.0, n as f64) as u32;
                    let (x0, y0) = (clamp(low.0, size.0), clamp(low.1, size.1));
                    let x1 = ((high.0 * per).ceil().clamp(0.0, size.0 as f64)) as u32;
                    let y1 = ((high.1 * per).ceil().clamp(0.0, size.1 as f64)) as u32;
                    if x1 > x0 && y1 > y0 {
                        halo_boxes[i] = Some((x0, y0, x1 - x0, y1 - y0));
                    }
                }
                let mut step = far.next_power_of_two() / 2;
                let mut slots = Vec::new();
                while step >= 1 {
                    params_slots.push(params(ALL, [0.0; 2], step as f32, &[]));
                    slots.push(params_slots.len() - 1);
                    step /= 2;
                }
                params_slots.push(params(ALL, [0.0; 2], 1.0, &[]));
                slots.push(params_slots.len() - 1);
                slots
            })
            .collect();
        let mut motion_slots = vec![0; groups.len()];
        for (i, layout) in layouts.iter().enumerate() {
            if moving[i] {
                motion_slots[i] = params_slots.len();
                params_slots.push(motion_params(layout.viewport, blur.samples, blur.shutter));
            }
        }
        let final_slot = params_slots.len();
        params_slots.push(final_params(
            &finish,
            bloom_amount,
            graded.is_some(),
            self.hdr_output.as_ref(),
            frame.screen_flash.light(),
        ));
        self.params.write(gpu, &self.params_layout, &params_slots);
        self.upload_batches(gpu, &batches);
        self.upload_depths(gpu, &batches, &groups, &runs);
        let after_upload = now(&self.clock);

        let clear = wgpu::Color {
            r: clear.r as f64,
            g: clear.g as f64,
            b: clear.b as f64,
            a: clear.a as f64,
        };
        // The targets and pipelines this frame needs.
        let group_format = if self.hdr {
            HDR_GROUP_FORMAT
        } else {
            TARGET_FORMAT
        };
        for slots in [&mut self.group_targets, &mut self.group_scratch] {
            if slots.len() < groups.len() {
                slots.resize_with(groups.len(), || None);
            }
        }
        if self.group_lights.len() < groups.len() {
            self.group_lights.resize_with(groups.len(), || None);
        }
        if self.group_offsets.len() < groups.len() {
            self.group_offsets.resize_with(groups.len(), || None);
        }
        if self.group_ripples.len() < groups.len() {
            self.group_ripples.resize_with(groups.len(), || None);
        }
        if self.group_motion.len() < groups.len() {
            self.group_motion.resize_with(groups.len(), || None);
        }
        if self.group_halos.len() < groups.len() {
            self.group_halos.resize_with(groups.len(), || None);
        }
        let light_format = if self.hdr {
            HDR_GROUP_FORMAT
        } else {
            LIGHT_FORMAT_8BIT
        };
        // GI's inject targets and pipelines: one pass where targets blend independently, else
        // one pass per target (`DECISIONS.md`, "3b-GI M2, part (b) plan").
        if self.gi_inputs.len() < groups.len() {
            self.gi_inputs.resize_with(groups.len(), || None);
        }
        let gi_emission = if caps.half_float_targets {
            wgpu::TextureFormat::Rgba16Float
        } else {
            GI_8BIT_FORMAT
        };
        let gi_targets: &[GiTarget] = if caps.independent_blend {
            &[GiTarget::All]
        } else {
            &[
                GiTarget::Emission,
                GiTarget::Albedo,
                GiTarget::Transmittance,
            ]
        };
        let gi_format = |t: GiTarget| match t {
            GiTarget::All | GiTarget::Emission => gi_emission,
            GiTarget::Albedo | GiTarget::Transmittance => GI_8BIT_FORMAT,
            GiTarget::Heights => GI_HEIGHTS_FORMAT,
        };
        if self.gi_water.len() < groups.len() {
            self.gi_water.resize_with(groups.len(), || None);
        }
        for (i, d) in gi_domains.iter().enumerate() {
            if let (true, Some((_, domain))) = (gi_waters[i], d) {
                let (layout, sampler) = (&self.composite_layout, &self.composite_sampler);
                let slot = &mut self.gi_water[i];
                fit_offscreen(slot, gpu, layout, sampler, gi_emission, domain.size);
                self.pipeline(gpu, Kind::Distort, gi_emission, 1);
                self.pipeline(gpu, Kind::GiMirror, gi_emission, 1);
            }
        }
        for (i, d) in gi_domains.iter().enumerate() {
            let Some((index, domain)) = d else {
                self.gi_inputs[i] = None;
                continue;
            };
            let spacing = gi_qualities[i].spacing;
            let levels = crate::gi::internal::cascades(domain.size, spacing);
            let cascade_size = levels.iter().fold((1, 1), |(w, h), c| {
                // A level's grid can lie part of a probe before the domain's corner.
                let (across, down) = (c.probes.0 + 1, c.probes.1 + 1);
                (w.max(across * c.block), h.max(down * c.block))
            });
            let fits = self.gi_inputs[i].as_ref().is_some_and(|g| {
                g.emission.size == domain.size
                    && g.emission.texture.format() == gi_emission
                    && g.cascades[0].size == cascade_size
                    && g.heights_mode == gi_heights[i]
            });
            if !fits {
                let (layout, sampler) = (&self.composite_layout, &self.composite_sampler);
                let seeds = (self.gi_seed_format, &self.gi_seed_layout);
                let cascade = (
                    cascade_size,
                    &self.gi_cascade_layout,
                    &self.gi_bounce_layout,
                    &self.gi_direction_layout,
                );
                let mut inputs = GiInputs::new(
                    gpu,
                    domain.size,
                    (gi_emission, gi_heights[i]),
                    layout,
                    sampler,
                    seeds,
                    cascade,
                );
                match gi_heights[i] {
                    crate::gi::GiHeights::Flat => {}
                    crate::gi::GiHeights::March => {
                        let march = [0, 1]
                            .map(|_| Target::with_format(gpu, cascade_size, GI_HEIGHTS_FORMAT));
                        let binds = [0, 1].map(|k| {
                            gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                                label: Some("gi march cascade"),
                                layout: &self.gi_tinted_layout,
                                entries: &[
                                    wgpu::BindGroupEntry {
                                        binding: 0,
                                        resource: wgpu::BindingResource::TextureView(
                                            &inputs.cascades[k].view,
                                        ),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 1,
                                        resource: wgpu::BindingResource::Sampler(sampler),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 2,
                                        resource: wgpu::BindingResource::TextureView(
                                            &march[k].view,
                                        ),
                                    },
                                ],
                            })
                        });
                        inputs.march = Some((march, binds));
                    }
                }
                self.gi_inputs[i] = Some(inputs);
            }
            if let Some(inputs) = self.gi_inputs[i].as_mut() {
                inputs.group = *index;
                inputs.domain = *domain;
                let levels = crate::gi::internal::cascades(domain.size, gi_qualities[i].spacing);
                inputs.levels = levels.len();
                let changed = crate::gi::internal::gi_light_changed(inputs.power, gi_power[i]);
                if changed || inputs.settle_until == u64::MAX {
                    inputs.settle_until = self.gi_frame + crate::gi::internal::GI_SETTLE_FRAMES;
                }
                inputs.power = gi_power[i];
                let keeps = gi_heights[i] == crate::gi::GiHeights::Flat && levels.len() > keep_from;
                if !keeps {
                    inputs.kept = None;
                } else if gi_reuse[i].is_none() {
                    let size = inputs.cascades[0].size;
                    let tinted = gi_tinted[i] && inputs.through.is_some();
                    let bind = |target: &Target| {
                        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("gi kept"),
                            layout: &self.composite_layout,
                            entries: &[
                                wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: wgpu::BindingResource::TextureView(&target.view),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 1,
                                    resource: wgpu::BindingResource::Sampler(
                                        &self.composite_sampler,
                                    ),
                                },
                            ],
                        })
                    };
                    if inputs
                        .kept
                        .as_ref()
                        .is_none_or(|k| k.light.size != size || k.through.is_some() != tinted)
                    {
                        let light =
                            Target::with_format(gpu, size, wgpu::TextureFormat::Rgba16Float);
                        let light_bind = bind(&light);
                        let through = inputs.through.as_ref().filter(|_| tinted).map(|(t, _)| {
                            let kept = Target::with_format(gpu, size, GI_THROUGH_FORMAT);
                            let kept_bind = bind(&kept);
                            (kept, kept_bind, [bind(&t[0]), bind(&t[1])])
                        });
                        inputs.kept = Some(GiKept {
                            light,
                            light_bind,
                            through,
                            offset: (0, 0),
                            probes: (0, 0),
                            origin: (0.0, 0.0),
                            texel: 0.0,
                            size: (0, 0),
                            frame: 0,
                        });
                    }
                    let (offset, probes) = levels[keep_from].placed(domain);
                    let frame = self.gi_frame;
                    if let Some(kept) = inputs.kept.as_mut() {
                        kept.offset = offset;
                        kept.probes = probes;
                        kept.origin = domain.origin;
                        kept.texel = domain.texel;
                        kept.size = domain.size;
                        kept.frame = frame;
                    }
                }
                let c = levels.get(1).copied().unwrap_or(levels[0]);
                let (offset, probes) = c.placed(domain);
                let elevation = self
                    .gi
                    .as_ref()
                    .map_or(crate::gi::GI_ELEVATION, |g| g.elevation)
                    .to_radians() as f64;
                // The map's shift and diagonal scale, then (at the end) its whole linear part, for a
                // turned view (3b-C step 5).
                let (rect, linear) = gi_maps[i].unwrap_or(([0.0; 4], [0.0; 4]));
                let direction: [f32; 20] = [
                    rect[0],
                    rect[1],
                    rect[2],
                    rect[3],
                    domain.size.0 as f32,
                    domain.size.1 as f32,
                    c.spacing as f32,
                    c.block as f32,
                    probes.0 as f32,
                    probes.1 as f32,
                    offset.0 as f32,
                    offset.1 as f32,
                    engine_core::math::cos(elevation) as f32,
                    engine_core::math::sin(elevation) as f32,
                    self.gi
                        .as_ref()
                        .map_or(crate::gi::GI_HEIGHT_SCALE, |g| g.height_scale)
                        / domain.texel as f32,
                    0.0,
                    linear[0],
                    linear[1],
                    linear[2],
                    linear[3],
                ];
                let bytes: Vec<u8> = direction.iter().flat_map(|v| v.to_le_bytes()).collect();
                gpu.queue.write_buffer(&inputs.direction_params, 0, &bytes);
                let depth: Vec<u8> = gi_depth[i].iter().flat_map(|l| l.to_bytes()).collect();
                inputs.depth_count = gi_depth[i].len() as u32;
                upload_instances(gpu, &mut inputs.depth_lights, &depth, LIGHT_INSTANCE_BYTES);
                let table = &gi_tables[i];
                inputs.mark_count = table.marks.len() as u32;
                let stride = crate::gi::internal::GI_MARK_BYTES;
                upload_instances(gpu, &mut inputs.marks, &table.mark_bytes(), stride);
                if !table.lights.is_empty() {
                    gpu.queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &inputs.light_table,
                            mip_level: 0,
                            origin: wgpu::Origin3d::ZERO,
                            aspect: wgpu::TextureAspect::All,
                        },
                        &table.row_bytes(),
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(crate::gi::internal::GI_LIGHT_ROW_BYTES as u32),
                            rows_per_image: None,
                        },
                        extent((
                            crate::gi::internal::GI_LIGHT_TEXELS,
                            table.lights.len() as u32,
                        )),
                    );
                    gpu.queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &inputs.mark_grid,
                            mip_level: 0,
                            origin: wgpu::Origin3d::ZERO,
                            aspect: wgpu::TextureAspect::All,
                        },
                        &table.grid_bytes(),
                        wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(table.grid_size.0 * 4),
                            rows_per_image: None,
                        },
                        extent(table.grid_size),
                    );
                }
            }
            for &t in gi_targets {
                for kind in [
                    Kind::GiSprites(t),
                    Kind::GiMeshes(t),
                    Kind::GiText(t),
                    Kind::GiRays(t),
                    Kind::GiParticles(t),
                ] {
                    self.pipeline(gpu, kind, gi_format(t), 1);
                }
            }
            if gi_heights[i] != crate::gi::GiHeights::Flat {
                let t = GiTarget::Heights;
                for kind in [
                    Kind::GiSprites(t),
                    Kind::GiMeshes(t),
                    Kind::GiText(t),
                    Kind::GiRays(t),
                    Kind::GiParticles(t),
                ] {
                    self.pipeline(gpu, kind, GI_HEIGHTS_FORMAT, 1);
                }
            }
            if gi_heights[i] == crate::gi::GiHeights::March {
                let half = wgpu::TextureFormat::Rgba16Float;
                self.pipeline(gpu, Kind::GiCascadeHeights, half, 1);
                self.pipeline(gpu, Kind::GiCascadeLightsHeights, half, 1);
            }
            if !gi_depth[i].is_empty() {
                self.pipeline(
                    gpu,
                    Kind::GiDepthLights,
                    wgpu::TextureFormat::Rgba16Float,
                    1,
                );
            }
            // The Cascade(i) view's copy of its level (M12).
            if let Some(crate::gi::GiDebug::Cascade(_)) = self.gi_debug {
                self.pipeline(gpu, Kind::GiCopy, wgpu::TextureFormat::Rgba16Float, 1);
                let inputs = self.gi_inputs[i].as_mut().expect("the domain's inputs");
                let size = inputs.cascades[0].size;
                if inputs
                    .debug_cascade
                    .as_ref()
                    .is_none_or(|(t, _)| t.size != size)
                {
                    let target = Target::with_format(gpu, size, wgpu::TextureFormat::Rgba16Float);
                    let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("gi debug cascade"),
                        layout: &self.composite_layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(&target.view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::Sampler(&self.composite_sampler),
                            },
                        ],
                    });
                    inputs.debug_cascade = Some((target, bind));
                }
            }
            if self.gi_inputs[i].as_ref().is_some_and(|g| g.kept.is_some()) {
                self.pipeline(gpu, Kind::GiCopy, wgpu::TextureFormat::Rgba16Float, 1);
                self.pipeline(gpu, Kind::GiCopy, GI_THROUGH_FORMAT, 1);
            }
            self.pipeline(gpu, Kind::GiMarks, gi_emission, 1);
            self.pipeline(gpu, Kind::GiSeed, self.gi_seed_format, 1);
            self.pipeline(gpu, Kind::GiJump, self.gi_seed_format, 1);
            self.pipeline(gpu, Kind::GiDistance, wgpu::TextureFormat::R16Float, 1);
            self.pipeline(gpu, Kind::GiCascade, wgpu::TextureFormat::Rgba16Float, 1);
            if gi_tinted[i] {
                self.pipeline(
                    gpu,
                    Kind::GiCascadeTinted,
                    wgpu::TextureFormat::Rgba16Float,
                    1,
                );
                let inputs = self.gi_inputs[i].as_mut().expect("the domain's inputs");
                let size = inputs.cascades[0].size;
                if inputs
                    .through
                    .as_ref()
                    .is_none_or(|(t, _)| t[0].size != size)
                {
                    let through = [0, 1].map(|_| Target::with_format(gpu, size, GI_THROUGH_FORMAT));
                    let binds = [0, 1].map(|k| {
                        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("gi tinted cascade"),
                            layout: &self.gi_tinted_layout,
                            entries: &[
                                wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: wgpu::BindingResource::TextureView(
                                        &inputs.cascades[k].view,
                                    ),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 1,
                                    resource: wgpu::BindingResource::Sampler(
                                        &self.composite_sampler,
                                    ),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 2,
                                    resource: wgpu::BindingResource::TextureView(&through[k].view),
                                },
                            ],
                        })
                    });
                    inputs.through = Some((through, binds));
                }
            }
            self.pipeline(
                gpu,
                Kind::GiCascadeLights,
                wgpu::TextureFormat::Rgba16Float,
                1,
            );
            self.pipeline(gpu, Kind::GiIntegrate, wgpu::TextureFormat::Rgba16Float, 1);
            self.pipeline(gpu, Kind::GiSurface, wgpu::TextureFormat::Rgba16Float, 1);
        }
        let mut msaa_used = Vec::new();
        let mut group_samples = Vec::with_capacity(groups.len());
        for (i, (group, layout)) in groups.iter().zip(&layouts).enumerate() {
            let size = layout.size();
            // Only full-scale groups get MSAA.
            let samples = if group.group.scale == 1.0 {
                self.samples
            } else {
                1
            };
            let (layout, sampler) = (&self.composite_layout, &self.composite_sampler);
            fit_offscreen(
                &mut self.group_targets[i],
                gpu,
                layout,
                sampler,
                group_format,
                size,
            );
            if halo_groups[i] {
                let made = self.group_halos[i]
                    .as_ref()
                    .is_some_and(|[mask, _, _]| mask.size == size);
                if !made {
                    let fit = || {
                        let mut slot = None;
                        fit_offscreen(&mut slot, gpu, layout, sampler, HALO_FORMAT, size);
                        slot.expect("an offscreen target")
                    };
                    self.group_halos[i] = Some([fit(), fit(), fit()]);
                }
            }
            if moving[i] {
                let tiles = (size.0.div_ceil(MOTION_TILE), size.1.div_ceil(MOTION_TILE));
                let made = self.group_motion[i]
                    .as_ref()
                    .is_some_and(|[v, t, _]| v.size == size && t.size == tiles);
                if !made {
                    let fit = |size| {
                        let mut slot = None;
                        fit_offscreen(&mut slot, gpu, layout, sampler, OFFSET_FORMAT, size);
                        slot.expect("an offscreen target")
                    };
                    self.group_motion[i] = Some([fit(size), fit(tiles), fit(tiles)]);
                }
            }
            if blur_slots[i].is_some() || moving[i] {
                fit_offscreen(
                    &mut self.group_scratch[i],
                    gpu,
                    layout,
                    sampler,
                    group_format,
                    size,
                );
                self.pipeline(gpu, Kind::Blur, group_format, 1);
            }
            if samples > 1 {
                self.msaa_view(gpu, group_format, size);
                msaa_used.push((group_format, size));
                if moving[i] {
                    self.msaa_view(gpu, OFFSET_FORMAT, size);
                    msaa_used.push((OFFSET_FORMAT, size));
                }
            }
            if halo_groups[i] {
                for kind in [
                    Kind::HaloMaskSprites,
                    Kind::HaloMaskMeshes,
                    Kind::HaloSeed,
                    Kind::HaloJump,
                ] {
                    self.pipeline(gpu, kind, HALO_FORMAT, 1);
                }
                self.pipeline(gpu, Kind::Halos, group_format, samples);
                if moving[i] {
                    self.pipeline(gpu, Kind::VelHalos, group_format, samples);
                }
            }
            if gi_source[i].is_some() {
                self.pipeline(gpu, Kind::DirSprites, group_format, samples);
                if moving[i] {
                    self.pipeline(gpu, Kind::VelDirSprites, group_format, samples);
                }
                // Only once a page with height maps is loaded, as most games may have none.
                if self.pages.iter().flatten().any(|p| p.heights) {
                    self.pipeline(gpu, Kind::HeightDirSprites, group_format, samples);
                    if moving[i] {
                        self.pipeline(gpu, Kind::VelHeightDirSprites, group_format, samples);
                    }
                }
            }
            if moving[i] {
                for kind in VELOCITY_KINDS {
                    self.pipeline(gpu, kind, group_format, samples);
                }
                for kind in [Kind::MotionTiles, Kind::MotionNeighbors] {
                    self.pipeline(gpu, kind, OFFSET_FORMAT, 1);
                }
                self.pipeline(gpu, Kind::MotionBlur, group_format, 1);
            }
            for kind in ITEM_KINDS {
                self.pipeline(gpu, kind, group_format, samples);
            }
            if group.group.depth_pass {
                let mut kinds = vec![Kind::Sprites, Kind::Meshes];
                if moving[i] {
                    kinds.extend([Kind::VelSprites, Kind::VelMeshes]);
                }
                if gi_source[i].is_some() {
                    kinds.push(Kind::DirSprites);
                    if moving[i] {
                        kinds.push(Kind::VelDirSprites);
                    }
                    if self.pages.iter().flatten().any(|p| p.heights) {
                        kinds.push(Kind::HeightDirSprites);
                        if moving[i] {
                            kinds.push(Kind::VelHeightDirSprites);
                        }
                    }
                }
                for kind in kinds {
                    for mode in [DepthMode::Test, DepthMode::Write] {
                        self.pipeline_depth(gpu, kind, group_format, samples, Some(mode));
                    }
                }
                self.depth_targets
                    .entry((size, samples))
                    .or_insert_with(|| depth_target(gpu, size, samples));
            }
            if gi_source[i].is_some()
                && let Some(view) = self.gi_debug
            {
                self.pipeline(gpu, gi_view_kind(view), group_format, samples);
            }
            let reads_gi = gi_source[i].is_some();
            if reads_gi || !light_runs[i].is_empty() {
                // Six-way when the group has point lights and draws a page with maps.
                let points = batches.light_draws[light_runs[i].clone()]
                    .iter()
                    .any(|d| d.source == Source::Lights);
                let mapped = batches.draws[runs[i].clone()]
                    .iter()
                    .any(|d| match d.source {
                        Source::Page(page) => {
                            self.pages[page as usize].as_ref().is_some_and(|p| p.maps)
                        }
                        _ => false,
                    });
                let six = points && mapped && !reads_gi;
                let slot = &mut self.group_lights[i];
                if slot
                    .as_ref()
                    .is_none_or(|t| t.format != light_format || t.size != size || t.six != six)
                {
                    let (layout, black) = (&self.light_layout, &self.black);
                    *slot = Some(light_targets(gpu, layout, black, light_format, size, six));
                }
                if reads_gi {
                    self.pipeline(gpu, Kind::GiRead, light_format, 1);
                    if !cfg!(target_arch = "wasm32") {
                        self.pipeline(gpu, Kind::GiLitRays, light_format, 1);
                    }
                } else {
                    for kind in if six { SIX_LIGHT_KINDS } else { LIGHT_KINDS } {
                        self.pipeline(gpu, kind, light_format, 1);
                    }
                }
            }
            if distorts[i] {
                let half = (size.0.div_ceil(2), size.1.div_ceil(2));
                let (layout, sampler) = (&self.composite_layout, &self.composite_sampler);
                let slot = &mut self.group_offsets[i];
                fit_offscreen(slot, gpu, layout, sampler, OFFSET_FORMAT, half);
                for kind in [Kind::DistortProcedural, Kind::DistortTexture] {
                    self.pipeline(gpu, kind, OFFSET_FORMAT, 1);
                }
            }
            if ripples[i] {
                let half = (size.0.div_ceil(2), size.1.div_ceil(2));
                let (layout, sampler) = (&self.composite_layout, &self.composite_sampler);
                let slot = &mut self.group_ripples[i];
                fit_offscreen(slot, gpu, layout, sampler, OFFSET_FORMAT, half);
                self.pipeline(gpu, Kind::Ripples, OFFSET_FORMAT, 1);
            }
            group_samples.push(samples);
        }
        let scene_format = if self.hdr {
            HDR_SCENE_FORMAT
        } else {
            TARGET_FORMAT
        };
        // Distortion and water resample the scene into the other scene target (in 8-bit only
        // water does, so the pair is 8-bit there).
        if distorts.contains(&true) || waters.contains(&true) {
            let (layout, sampler) = (&self.composite_layout, &self.composite_sampler);
            let slot = &mut self.scene_target_b;
            fit_offscreen(slot, gpu, layout, sampler, scene_format, target.size);
            self.pipeline(gpu, Kind::Distort, scene_format, 1);
        }
        if waters.contains(&true) {
            self.pipeline(gpu, Kind::Mirror, scene_format, 1);
        }
        // Light shafts: a group's mask, a disc and its result at half size; the item kinds and
        // the composite into the mask, and the shaft passes.
        if self.shaft_targets.len() < groups.len() {
            self.shaft_targets.resize_with(groups.len(), || None);
        }
        let shaft_format = if self.hdr {
            HDR_GROUP_FORMAT
        } else {
            TARGET_FORMAT
        };
        let half = (target.size.0.div_ceil(2), target.size.1.div_ceil(2));
        for (i, &on) in shafts.iter().enumerate() {
            if !on {
                continue;
            }
            let (layout, sampler) = (&self.composite_layout, &self.composite_sampler);
            let fits = self.shaft_targets[i].as_ref().is_some_and(|t| {
                t[0].size == half && t[1].size == half && t[1].format == shaft_format
            });
            if !fits {
                let mut made = [None, None, None];
                for (k, slot) in made.iter_mut().enumerate() {
                    let format = if k == 0 {
                        SHAFT_MASK_FORMAT
                    } else {
                        shaft_format
                    };
                    fit_offscreen(slot, gpu, layout, sampler, format, half);
                }
                self.shaft_targets[i] = Some(made.map(|t| t.expect("made")));
            }
        }
        if shafts.contains(&true) {
            for kind in ITEM_KINDS.into_iter().chain([Kind::Over]) {
                self.pipeline(gpu, kind, SHAFT_MASK_FORMAT, 1);
            }
            for kind in [Kind::ShaftDisc, Kind::ShaftBlur] {
                self.pipeline(gpu, kind, shaft_format, 1);
            }
            self.pipeline(gpu, Kind::ShaftAdd, scene_format, 1);
        }
        if finished {
            let (layout, sampler) = (&self.composite_layout, &self.composite_sampler);
            let size = target.size;
            fit_offscreen(
                &mut self.scene_target,
                gpu,
                layout,
                sampler,
                scene_format,
                size,
            );
            self.pipeline(gpu, Kind::Over, scene_format, 1);
            self.pipeline(gpu, Kind::Final, output_format, self.samples);
            if bloom_on {
                let (layout, sampler) = (&self.composite_layout, &self.composite_sampler);
                fit_offscreen(
                    &mut self.bloom_source,
                    gpu,
                    layout,
                    sampler,
                    HDR_SCENE_FORMAT,
                    size,
                );
                if self.bloom_mips.len() < bloom_sizes.len() {
                    self.bloom_mips.resize_with(bloom_sizes.len(), || None);
                }
                for (slot, &size) in self.bloom_mips.iter_mut().zip(&bloom_sizes) {
                    fit_offscreen(slot, gpu, layout, sampler, HDR_SCENE_FORMAT, size);
                }
                for kind in [
                    Kind::OverBloom,
                    Kind::BloomFirst,
                    Kind::BloomDown,
                    Kind::BloomUp,
                ] {
                    self.pipeline(gpu, kind, HDR_SCENE_FORMAT, 1);
                }
            }
        } else if !direct {
            self.pipeline(gpu, Kind::Over, output_format, self.samples);
        }
        if self.samples > 1 {
            self.msaa_view(gpu, output_format, target.size);
            msaa_used.push((output_format, target.size));
        }
        self.msaa.retain(|key, _| msaa_used.contains(key));
        // The projective ground's pipelines (track G, M5 step 6), only once a frame draws one:
        // wherever this frame's sprites can draw, with velocity where theirs has it.
        if !batches.ground_instances.is_empty() {
            self.ground_pipelines(gpu);
            self.ground.bind(gpu, &batches.draws);
        }

        let resources = Resources {
            pipelines: &self.pipelines,
            depth_pipelines: &self.depth_pipelines,
            instance_depths: self.instance_depths.as_ref().unwrap(),
            globals: &self.globals.bind_group,
            pages: &self.pages,
            font_pages: &self.font_pages,
            meshes: &self.meshes,
            ramps: &self.ramps.bind_group,
            instances: self.instances.as_ref().unwrap(),
            text_instances: self.text_instances.as_ref().unwrap(),
            light_instances: self.light_instances.as_ref().unwrap(),
            ray_instances: self.ray_instances.as_ref().unwrap(),
            distortion_instances: self.distortion_instances.as_ref().unwrap(),
            halo_instances: self.halo_instances.as_ref().unwrap(),
            mask_instances: self.mask_instances.as_ref().unwrap(),
            particle_instances: self.particle_instances.as_ref().unwrap(),
            particle_rows: &self.particle_rows.as_ref().unwrap().1,
            particle_slots: &self.particle_slots,
            glint_instances: self.glint_instances.as_ref().unwrap(),
            ground: &self.ground,
            particle_pages: &self.particle_pages,
            particle_dots: self.particle_dots.as_ref().unwrap(),
        };
        let slots = &self.params;
        let timer = &mut self.gpu_timer;
        let mut costs = Vec::new();
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let group_targets = || self.group_targets[..groups.len()].iter().flatten();
        let transparent = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        let mut results: Vec<&Offscreen> = Vec::with_capacity(groups.len());
        for (i, (offscreen, samples)) in group_targets().zip(&group_samples).enumerate() {
            let size = layouts[i].size();
            // GI's inject pass: the group's GI items into its domain's targets, cleared to no
            // emission, no albedo and full transmittance.
            if let (Some(inputs), Some(run)) = (self.gi_inputs[i].as_ref(), gi_runs[i].clone()) {
                let draws = &batches.draws[run];
                let globals = self.globals.offset(1 + 2 * layouts.len() + i);
                let all = [
                    (&inputs.emission.view, wgpu::Color::TRANSPARENT),
                    (&inputs.albedo.view, wgpu::Color::TRANSPARENT),
                    (&inputs.transmittance.view, wgpu::Color::WHITE),
                ];
                for &t in gi_targets {
                    let views = match t {
                        GiTarget::All => &all[..],
                        GiTarget::Emission => &all[0..1],
                        GiTarget::Albedo => &all[1..2],
                        GiTarget::Transmittance => &all[2..3],
                        GiTarget::Heights => unreachable!("heights are a pass of their own"),
                    };
                    costs.push(PassCost {
                        attachments: views.len() as u32,
                        ..PassCost::new("gi inject", inputs.emission.size)
                    });
                    let query = timer.begin_pass("gi inject", &mut encoder);
                    {
                        let mut pass = begin_gi_pass(&mut encoder, views, &query);
                        let setup = Setup {
                            depth: None,
                            format: gi_format(t),
                            samples: 1,
                            globals,
                            light: Some(&self.no_light.bind_group),
                            six: false,
                            velocity: false,
                            count: false,
                            gi: Some(t),
                            flat_maps: false,
                            direction: None,
                            halo: None,
                            mask: false,
                        };
                        resources.draw(&mut pass, draws, &setup, timer, &query);
                    }
                    timer.end_in_encoder(&mut encoder, query);
                }
                // Water's mirrored emission (`docs/spec/water.md`): emission copied, then each
                // water quad adds what's above its line, mirrored, before the field and cascades.
                if let Some(copy) = self.gi_water[i].as_ref().filter(|_| gi_waters[i]) {
                    let format = inputs.emission.texture.format();
                    let (copied, mirror) = gi_water_slots[i];
                    costs.push(PassCost::new("gi water", inputs.emission.size));
                    let query = timer.begin_pass("gi water", &mut encoder);
                    {
                        let mut pass = begin_pass(
                            &mut encoder,
                            "gi water",
                            &copy.view,
                            None,
                            transparent,
                            &query,
                        );
                        pass.set_pipeline(&self.pipelines[&(Kind::Distort, format, 1)]);
                        pass.set_bind_group(0, &inputs.emission_bind, &[]);
                        pass.set_bind_group(1, &slots.bind_group, &[slots.offset(copied)]);
                        pass.set_bind_group(2, &self.no_bloom, &[]);
                        pass.draw(0..3, 0..1);
                    }
                    timer.end_in_encoder(&mut encoder, query);
                    costs.push(PassCost::new("gi water", inputs.emission.size));
                    let query = timer.begin_pass("gi water", &mut encoder);
                    {
                        let load = wgpu::LoadOp::Load;
                        let view = &inputs.emission.view;
                        let mut pass =
                            begin_pass(&mut encoder, "gi water", view, None, load, &query);
                        pass.set_pipeline(&self.pipelines[&(Kind::GiMirror, format, 1)]);
                        pass.set_bind_group(0, &copy.bind_group, &[]);
                        pass.set_bind_group(1, &slots.bind_group, &[slots.offset(mirror)]);
                        let instances = self.water_instances.as_ref().expect("water instances");
                        pass.set_vertex_buffer(0, instances.slice(..));
                        pass.draw(0..4, gi_water_runs[i].clone());
                    }
                    timer.end_in_encoder(&mut encoder, query);
                }
                // A height-aware domain's heights (M10), a pass of their own, cleared to 0.
                if inputs.heights_mode != crate::gi::GiHeights::Flat {
                    let views = [(&inputs.heights.view, wgpu::Color::TRANSPARENT)];
                    costs.push(PassCost::new("gi heights", inputs.heights.size));
                    let query = timer.begin_pass("gi heights", &mut encoder);
                    {
                        let mut pass = begin_gi_pass(&mut encoder, &views, &query);
                        let setup = Setup {
                            depth: None,
                            format: GI_HEIGHTS_FORMAT,
                            samples: 1,
                            globals,
                            light: Some(&self.no_light.bind_group),
                            six: false,
                            velocity: false,
                            count: false,
                            gi: Some(GiTarget::Heights),
                            flat_maps: false,
                            direction: None,
                            halo: None,
                            mask: false,
                        };
                        resources.draw(&mut pass, draws, &setup, timer, &query);
                    }
                    timer.end_in_encoder(&mut encoder, query);
                }
                // K2's marks, into emission's alpha.
                if let (Some(marks), n @ 1..) = (&inputs.marks, inputs.mark_count) {
                    costs.push(PassCost::new("gi marks", inputs.emission.size));
                    let query = timer.begin_pass("gi marks", &mut encoder);
                    {
                        let load = wgpu::LoadOp::Load;
                        let view = &inputs.emission.view;
                        let mut pass =
                            begin_pass(&mut encoder, "gi marks", view, None, load, &query);
                        let format = inputs.emission.texture.format();
                        pass.set_pipeline(&self.pipelines[&(Kind::GiMarks, format, 1)]);
                        pass.set_bind_group(0, &self.globals.bind_group, &[globals]);
                        let bytes = n as u64 * crate::gi::internal::GI_MARK_BYTES;
                        pass.set_vertex_buffer(0, marks.slice(0..bytes));
                        pass.draw(0..4, 0..n);
                    }
                    timer.end_in_encoder(&mut encoder, query);
                }
                // A skipping group ("3b-GI's cost"): no field, no light of its own, the whole sky.
                if gi_skip[i] {
                    let far = wgpu::Color {
                        r: 1024.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.0,
                    };
                    let open = wgpu::Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 1.0,
                    };
                    for (t, color) in [
                        (&inputs.distance, far),
                        (&inputs.irradiance, open),
                        (&inputs.surface, open),
                    ] {
                        costs.push(PassCost::new("gi clear", t.size));
                        let query = timer.begin_pass("gi clear", &mut encoder);
                        {
                            let clear = wgpu::LoadOp::Clear(color);
                            let _pass =
                                begin_pass(&mut encoder, "gi clear", &t.view, None, clear, &query);
                        }
                        timer.end_in_encoder(&mut encoder, query);
                    }
                }
                // The distance field: seeds, the JFA's steps between the two seed targets, then
                // the signed distance.
                let mut field_pass = |label: &'static str,
                                      into: &Target,
                                      kind: Kind,
                                      binds: &[&wgpu::BindGroup],
                                      slot: usize,
                                      also: Option<&Target>| {
                    costs.push(PassCost {
                        attachments: if also.is_some() { 2 } else { 1 },
                        ..PassCost::new(label, into.size)
                    });
                    let query = timer.begin_pass(label, &mut encoder);
                    {
                        // Lights add over the level the main pass just drew.
                        let load =
                            if matches!(kind, Kind::GiCascadeLights | Kind::GiCascadeLightsHeights)
                            {
                                wgpu::LoadOp::Load
                            } else {
                                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                            };
                        let mut pass = match also {
                            // A tinted level also writes its colour transmittance (M9).
                            Some(also) => {
                                let attachment = |view| {
                                    Some(wgpu::RenderPassColorAttachment {
                                        view,
                                        depth_slice: None,
                                        resolve_target: None,
                                        ops: wgpu::Operations {
                                            load,
                                            store: wgpu::StoreOp::Store,
                                        },
                                    })
                                };
                                encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                                    label: Some(label),
                                    color_attachments: &[
                                        attachment(&into.view),
                                        attachment(&also.view),
                                    ],
                                    timestamp_writes: GpuTimer::pass_writes(&query),
                                    ..Default::default()
                                })
                            }
                            None => begin_pass(&mut encoder, label, &into.view, None, load, &query),
                        };
                        let format = into.texture.format();
                        pass.set_pipeline(&self.pipelines[&(kind, format, 1)]);
                        pass.set_bind_group(0, binds[0], &[]);
                        pass.set_bind_group(1, &slots.bind_group, &[slots.offset(slot)]);
                        for (k, bind) in binds.iter().enumerate().skip(1) {
                            pass.set_bind_group(k as u32 + 1, *bind, &[]);
                        }
                        pass.draw(0..3, 0..1);
                    }
                    timer.end_in_encoder(&mut encoder, query);
                };
                let trans = &inputs.transmittance_bind;
                let emits = &inputs.emission_bind;
                let skip = gi_skip[i];
                if !skip {
                    field_pass(
                        "gi seed",
                        &inputs.seeds[0],
                        Kind::GiSeed,
                        &[trans, emits],
                        0,
                        None,
                    );
                    let mut current = 0;
                    for &slot in &gi_jumps[i] {
                        let (from, into) =
                            (&inputs.seed_binds[current], &inputs.seeds[1 - current]);
                        field_pass("gi jfa", into, Kind::GiJump, &[from], slot, None);
                        current = 1 - current;
                    }
                    let seeds = &inputs.seed_binds[current];
                    let binds = [seeds, trans, emits];
                    field_pass(
                        "gi distance",
                        &inputs.distance,
                        Kind::GiDistance,
                        &binds,
                        0,
                        None,
                    );
                }
                // The cascades, top first, each reading the one above from the other target;
                // then the irradiance from cascade 0.
                {
                    let (slots_down, integrate, gather) = &gi_cascade_slots[i];
                    let (
                        cascades,
                        cascade_binds,
                        irradiance,
                        irradiance_bind,
                        surface,
                        bounce_bind,
                    ) = (
                        &inputs.cascades,
                        &inputs.cascade_binds,
                        &inputs.irradiance,
                        &inputs.irradiance_bind,
                        &inputs.surface,
                        &inputs.bounce_bind,
                    );
                    if !skip {
                        let mut written = 1;
                        let tinted = inputs.through.as_ref().filter(|_| gi_tinted[i]);
                        // The level the Cascade(i) view shows, top first as the levels draw.
                        let viewed = match self.gi_debug {
                            Some(crate::gi::GiDebug::Cascade(k)) => {
                                Some((k as usize).min(slots_down.len().saturating_sub(1)))
                            }
                            _ => None,
                        };
                        for (n, &slot) in slots_down.iter().enumerate() {
                            let level = slots_down.len() - 1 - n;
                            let kept = inputs.kept.as_ref();
                            if let (Some(_), Some(kept)) = (gi_reuse[i], kept) {
                                if level >= keep_from {
                                    continue;
                                }
                                if level + 1 == keep_from {
                                    // Where the kept level would have been drawn, top first.
                                    let at = (slots_down.len() - 1 - keep_from) % 2;
                                    let binds = [&kept.light_bind];
                                    field_pass(
                                        "gi keep",
                                        &cascades[at],
                                        Kind::GiCopy,
                                        &binds,
                                        0,
                                        None,
                                    );
                                    if let (Some((through, _)), Some((_, kept_bind, _))) =
                                        (tinted, &kept.through)
                                    {
                                        let binds = [kept_bind];
                                        field_pass(
                                            "gi keep",
                                            &through[at],
                                            Kind::GiCopy,
                                            &binds,
                                            0,
                                            None,
                                        );
                                    }
                                    written = at;
                                }
                            }
                            let into = 1 - written;
                            let above = &cascade_binds[written];
                            let binds = [above, &inputs.field_bind, bounce_bind];
                            if let Some((march, march_binds)) = &inputs.march {
                                // The height-field march (M10): each level's light and its second target.
                                let binds =
                                    [&march_binds[written], &inputs.field_bind, bounce_bind];
                                field_pass(
                                    "gi cascade",
                                    &cascades[into],
                                    Kind::GiCascadeHeights,
                                    &binds,
                                    slot,
                                    Some(&march[into]),
                                );
                                if !gi_tables[i].lights.is_empty() {
                                    field_pass(
                                        "gi lights",
                                        &cascades[into],
                                        Kind::GiCascadeLightsHeights,
                                        &binds,
                                        slot,
                                        Some(&march[into]),
                                    );
                                }
                                if let (Some(k), Some((copy, _))) = (viewed, &inputs.debug_cascade)
                                    && k == level
                                {
                                    let binds = [&cascade_binds[into]];
                                    field_pass(
                                        "gi debug copy",
                                        copy,
                                        Kind::GiCopy,
                                        &binds,
                                        0,
                                        None,
                                    );
                                }
                                written = into;
                                continue;
                            }
                            match tinted {
                                // Two targets: the level's light, and its colour transmittance.
                                Some((through, tinted_binds)) => {
                                    let binds =
                                        [&tinted_binds[written], &inputs.field_bind, bounce_bind];
                                    field_pass(
                                        "gi cascade",
                                        &cascades[into],
                                        Kind::GiCascadeTinted,
                                        &binds,
                                        slot,
                                        Some(&through[into]),
                                    );
                                }
                                None => field_pass(
                                    "gi cascade",
                                    &cascades[into],
                                    Kind::GiCascade,
                                    &binds,
                                    slot,
                                    None,
                                ),
                            }
                            if !gi_tables[i].lights.is_empty() {
                                field_pass(
                                    "gi lights",
                                    &cascades[into],
                                    Kind::GiCascadeLights,
                                    &binds,
                                    slot,
                                    None,
                                );
                            }
                            if let (Some(k), Some((copy, _))) = (viewed, &inputs.debug_cascade)
                                && k == level
                            {
                                let binds = [&cascade_binds[into]];
                                field_pass("gi debug copy", copy, Kind::GiCopy, &binds, 0, None);
                            }
                            // On a frame that marches them, the kept levels for the next.
                            if let (None, Some(kept)) = (gi_reuse[i], kept)
                                && level == keep_from
                            {
                                let binds = [&cascade_binds[into]];
                                field_pass("gi keep", &kept.light, Kind::GiCopy, &binds, 0, None);
                                if let (Some(_), Some((kept_through, _, sources))) =
                                    (tinted, &kept.through)
                                {
                                    let binds = [&sources[into]];
                                    field_pass(
                                        "gi keep",
                                        kept_through,
                                        Kind::GiCopy,
                                        &binds,
                                        0,
                                        None,
                                    );
                                }
                            }
                            written = into;
                        }
                        let below = &cascade_binds[written];
                        let binds = [below, &inputs.field_bind];
                        field_pass(
                            "gi integrate",
                            irradiance,
                            Kind::GiIntegrate,
                            &binds,
                            *integrate,
                            None,
                        );
                        // Cascade 1 is in the other target: the pass wrote cascade 0 last.
                        let upper = &cascade_binds[1 - written];
                        let binds = [irradiance_bind, &inputs.field_bind, upper];
                        field_pass(
                            "gi surface",
                            surface,
                            Kind::GiSurface,
                            &binds,
                            *gather,
                            None,
                        );
                    }
                    // M11, D with depth: lights from other groups across a gap.
                    if let (Some(buffer), n @ 1..) = (&inputs.depth_lights, inputs.depth_count) {
                        costs.push(PassCost::new("gi depth lights", surface.size));
                        let query = timer.begin_pass("gi depth lights", &mut encoder);
                        {
                            let load = wgpu::LoadOp::Load;
                            let view = &surface.view;
                            let mut pass = begin_pass(
                                &mut encoder,
                                "gi depth lights",
                                view,
                                None,
                                load,
                                &query,
                            );
                            let format = surface.texture.format();
                            pass.set_pipeline(&self.pipelines[&(Kind::GiDepthLights, format, 1)]);
                            pass.set_bind_group(0, &self.globals.bind_group, &[globals]);
                            let bytes = n as u64 * LIGHT_INSTANCE_BYTES;
                            pass.set_vertex_buffer(0, buffer.slice(0..bytes));
                            pass.draw(0..4, 0..n);
                        }
                        timer.end_in_encoder(&mut encoder, query);
                    }
                }
            }
            // A GI group's light target holds the surface light, read once per pixel; another
            // group's lights add into its light buffer.
            let source_inputs = gi_source[i].and_then(|s| self.gi_inputs[s].as_ref());
            let gi_read = match (source_inputs, gi_read_slots[i]) {
                (Some(inputs), Some(slot)) => Some((inputs, slot)),
                _ => None,
            };
            let light = match self.group_lights[i]
                .as_ref()
                .filter(|_| gi_read.is_some() || !light_runs[i].is_empty())
            {
                Some(light) if gi_read.is_some() => {
                    let (inputs, slot) = gi_read.unwrap();
                    costs.push(PassCost::new("gi read", light.size));
                    let query = timer.begin_pass("gi read", &mut encoder);
                    {
                        let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
                        let view = &light.views[0];
                        let mut pass =
                            begin_pass(&mut encoder, "gi read", view, None, clear, &query);
                        let key = (Kind::GiRead, light_format, 1);
                        pass.set_pipeline(&self.pipelines[&key]);
                        pass.set_bind_group(0, &inputs.surface_bind, &[]);
                        pass.set_bind_group(1, &slots.bind_group, &[slots.offset(slot)]);
                        pass.set_bind_group(2, &inputs.field_bind, &[]);
                        pass.draw(0..3, 0..1);
                        // Light rays, natively: dust lit by GI (M9), in the same pass.
                        let rays = batches.light_draws[light_runs[i].clone()]
                            .iter()
                            .filter(|d| d.source == Source::Rays && !cfg!(target_arch = "wasm32"));
                        let mut bound = false;
                        for draw in rays {
                            if !bound {
                                let key = (Kind::GiLitRays, light_format, 1);
                                pass.set_pipeline(&self.pipelines[&key]);
                                let globals = self.globals.offset(1 + layouts.len() + i);
                                pass.set_bind_group(0, &self.globals.bind_group, &[globals]);
                                pass.set_bind_group(1, &slots.bind_group, &[slots.offset(slot)]);
                                pass.set_bind_group(2, &inputs.surface_bind, &[]);
                                bound = true;
                            }
                            let buffer = self.ray_instances.as_ref().unwrap();
                            let slice = instance_slice(buffer, &draw.instances, RAY_INSTANCE_BYTES);
                            pass.set_vertex_buffer(0, slice);
                            pass.draw(0..4, 0..draw.instances.end - draw.instances.start);
                        }
                    }
                    timer.end_in_encoder(&mut encoder, query);
                    &light.bind_group
                }
                Some(light) => {
                    costs.push(PassCost {
                        attachments: light.views.len() as u32,
                        ..PassCost::new("light", light.size)
                    });
                    let query = timer.begin_pass("light", &mut encoder);
                    {
                        let mut pass = begin_light_pass(&mut encoder, &light.views, &query);
                        let setup = Setup {
                            depth: None,
                            format: light_format,
                            samples: 1,
                            globals: self.globals.offset(1 + layouts.len() + i),
                            light: None,
                            six: light.six,
                            velocity: false,
                            count: false,
                            gi: None,
                            flat_maps: false,
                            direction: None,
                            halo: None,
                            mask: false,
                        };
                        let draws = &batches.light_draws[light_runs[i].clone()];
                        resources.draw(&mut pass, draws, &setup, timer, &query);
                    }
                    timer.end_in_encoder(&mut encoder, query);
                    &light.bind_group
                }
                None => &self.no_light.bind_group,
            };
            // Halos: the silhouettes into the mask, seeds, then the jump flood's steps.
            let halo_bind = match self.group_halos[i].as_ref().filter(|_| halo_groups[i]) {
                Some(halo) => {
                    let [mask, a, b] = halo;
                    costs.push(PassCost::new("halo mask", mask.size));
                    let query = timer.begin_pass("halo mask", &mut encoder);
                    {
                        let mut pass = begin_pass(
                            &mut encoder,
                            "halo mask",
                            &mask.view,
                            None,
                            transparent,
                            &query,
                        );
                        if let Some((x, y, w, h)) = halo_boxes[i] {
                            pass.set_scissor_rect(x, y, w, h);
                        }
                        let setup = Setup {
                            depth: None,
                            format: HALO_FORMAT,
                            samples: 1,
                            globals: self.globals.offset(1 + i),
                            light: None,
                            six: false,
                            velocity: false,
                            count: false,
                            gi: None,
                            flat_maps: false,
                            direction: None,
                            halo: None,
                            mask: true,
                        };
                        let draws = &batches.mask_draws[batches.mask_runs[i].clone()];
                        resources.draw(&mut pass, draws, &setup, timer, &query);
                    }
                    timer.end_in_encoder(&mut encoder, query);
                    let mut flood =
                        |label: &'static str, kind, from: &Offscreen, into: &Offscreen, slot| {
                            costs.push(PassCost::new(label, into.size));
                            let query = timer.begin_pass(label, &mut encoder);
                            {
                                let mut pass = begin_pass(
                                    &mut encoder,
                                    label,
                                    &into.view,
                                    None,
                                    transparent,
                                    &query,
                                );
                                if let Some((x, y, w, h)) = halo_boxes[i] {
                                    pass.set_scissor_rect(x, y, w, h);
                                }
                                pass.set_pipeline(&self.pipelines[&(kind, HALO_FORMAT, 1)]);
                                pass.set_bind_group(0, &from.bind_group, &[]);
                                pass.set_bind_group(1, &slots.bind_group, &[slots.offset(slot)]);
                                pass.draw(0..3, 0..1);
                            }
                            timer.end_in_encoder(&mut encoder, query);
                        };
                    flood("halo seed", Kind::HaloSeed, mask, a, halo_jumps[i][0]);
                    let mut from = a;
                    for &slot in &halo_jumps[i] {
                        let into = if std::ptr::eq(from, a) { b } else { a };
                        flood("halo jfa", Kind::HaloJump, from, into, slot);
                        from = into;
                    }
                    Some(&from.bind_group)
                }
                None => None,
            };
            let msaa = (*samples > 1).then(|| &self.msaa[&(group_format, size)]);
            let motion = self.group_motion[i].as_ref().filter(|_| moving[i]);
            costs.push(PassCost {
                label: "layer group",
                size,
                samples: *samples,
                attachments: if motion.is_some() { 2 } else { 1 },
            });
            let query = timer.begin_pass("layer group", &mut encoder);
            // A depth-pass group (M4 step 8): its sprites and meshes draw with the depth target, the
            // rest after, in a pass of their own.
            let depth_view = groups[i]
                .group
                .depth_pass
                .then(|| self.depth_targets.get(&(size, *samples)))
                .flatten();
            let all = &batches.draws[runs[i].clone()];
            let is_item = |d: &&Draw| {
                matches!(
                    d.source,
                    Source::Page(_) | Source::SwayPage(_) | Source::Mesh { .. }
                )
            };
            let after: Vec<Draw> = match depth_view {
                Some(_) => all.iter().filter(|d| !is_item(d)).cloned().collect(),
                None => Vec::new(),
            };
            let velocity_pair = motion.map(|[velocity, _, _]| {
                let velocity_msaa = (*samples > 1).then(|| &self.msaa[&(OFFSET_FORMAT, size)]);
                (&velocity.view, velocity_msaa)
            });
            {
                let label = "layer group";
                let mut pass = match (depth_view, motion) {
                    (Some(depth), _) => begin_depth_pass(
                        &mut encoder,
                        (&offscreen.view, msaa),
                        velocity_pair,
                        Some(depth),
                        !after.is_empty(),
                        Some(&query),
                    ),
                    (None, Some([velocity, _, _])) => {
                        let velocity_msaa =
                            (*samples > 1).then(|| &self.msaa[&(OFFSET_FORMAT, size)]);
                        let color = (&offscreen.view, msaa);
                        let velocity = (&velocity.view, velocity_msaa);
                        begin_velocity_pass(&mut encoder, color, velocity, &query)
                    }
                    (None, None) => begin_pass(
                        &mut encoder,
                        label,
                        &offscreen.view,
                        msaa,
                        transparent,
                        &query,
                    ),
                };
                let draws = &batches.draws[runs[i].clone()];
                let setup = Setup {
                    depth: None,
                    format: group_format,
                    samples: *samples,
                    globals: self.globals.offset(1 + i),
                    light: Some(light),
                    six: false,
                    velocity: motion.is_some(),
                    count: false,
                    gi: None,
                    flat_maps: gi_read.is_some(),
                    halo: halo_bind,
                    mask: false,
                    direction: match gi_read {
                        Some((inputs, _)) => {
                            Some(&inputs.direction_binds[inputs.direction_cascade()])
                        }
                        None => None,
                    },
                };
                let inputs = gi_source[i].and_then(|s| self.gi_inputs[s].as_ref());
                match (self.gi_debug, inputs, gi_view_slots[i]) {
                    (Some(view), Some(inputs), Some(slot)) => {
                        use crate::gi::GiDebug;
                        let kind = gi_view_kind(view);
                        let source = match view {
                            GiDebug::Occlusion => &inputs.albedo_bind,
                            GiDebug::Emission => &inputs.emission_bind,
                            GiDebug::DistanceField => &inputs.distance_bind,
                            GiDebug::Cascade(_) => inputs
                                .debug_cascade
                                .as_ref()
                                .map_or(&inputs.surface_bind, |(_, bind)| bind),
                            GiDebug::Directional => {
                                &inputs.cascade_binds[inputs.direction_cascade()]
                            }
                            GiDebug::LightOnly
                            | GiDebug::Bounce
                            | GiDebug::ThinOccluders
                            | GiDebug::Heights => &inputs.surface_bind,
                        };
                        pass.set_pipeline(&self.pipelines[&(kind, group_format, *samples)]);
                        pass.set_bind_group(0, source, &[]);
                        pass.set_bind_group(1, &slots.bind_group, &[slots.offset(slot)]);
                        // M12's views read the cascade inputs and the albedo too.
                        if !matches!(kind, Kind::GiView | Kind::GiFieldView) {
                            pass.set_bind_group(2, &inputs.field_bind, &[]);
                            pass.set_bind_group(3, &inputs.albedo_bind, &[]);
                        }
                        pass.draw(0..3, 0..1);
                    }
                    _ => match depth_view {
                        None => resources.draw(&mut pass, draws, &setup, timer, &query),
                        Some(_) => {
                            // Layer by layer, in painter's order: each layer's marked draws first,
                            // reversed (roughly front to back), writing depth; then its other
                            // sprites and meshes in their order, testing it. Draws split where
                            // their instances' layer changes.
                            let layer_of = |n: u32| {
                                batches.instance_layer.get(n as usize).copied().unwrap_or(0)
                            };
                            let marked = |d: &Draw| {
                                batches
                                    .instance_depth
                                    .get(d.instances.start as usize)
                                    .is_some_and(|r| r[3] >= 2.0)
                            };
                            let mut layers: Vec<(i32, Vec<Draw>, Vec<Draw>)> = Vec::new();
                            for d in all.iter().filter(|d| is_item(d)) {
                                let mut start = d.instances.start;
                                while start < d.instances.end {
                                    let layer = layer_of(start);
                                    let mut end = start + 1;
                                    while end < d.instances.end && layer_of(end) == layer {
                                        end += 1;
                                    }
                                    let part = Draw {
                                        source: d.source,
                                        instances: start..end,
                                    };
                                    if layers.last().is_none_or(|l| l.0 != layer) {
                                        layers.push((layer, Vec::new(), Vec::new()));
                                    }
                                    let current = layers.last_mut().expect("just pushed");
                                    if marked(&part) {
                                        current.1.push(part);
                                    } else {
                                        current.2.push(part);
                                    }
                                    start = end;
                                }
                            }
                            let write = Setup {
                                depth: Some(DepthMode::Write),
                                ..setup
                            };
                            let test = Setup {
                                depth: Some(DepthMode::Test),
                                ..setup
                            };
                            for (_, mut opaque, tested) in layers {
                                opaque.reverse();
                                resources.draw(&mut pass, &opaque, &write, timer, &query);
                                resources.draw(&mut pass, &tested, &test, timer, &query);
                            }
                            drop(pass);
                            if !after.is_empty() {
                                let color = (&offscreen.view, msaa);
                                let mut pass = begin_depth_pass(
                                    &mut encoder,
                                    color,
                                    velocity_pair,
                                    None,
                                    false,
                                    None,
                                );
                                resources.draw(&mut pass, &after, &setup, timer, &query);
                            }
                        }
                    },
                }
            }
            timer.end_in_encoder(&mut encoder, query);
            // The group's result: its target, or its scratch after a motion blur.
            let mut current = offscreen;
            // Motion blur: tile maxima, their neighbourhoods', then along them into the scratch.
            if let Some([velocity, tiles, neighbors]) = motion {
                let scratch = self.group_scratch[i]
                    .as_ref()
                    .expect("a moving group's scratch");
                let slot = slots.offset(motion_slots[i]);
                let passes = [
                    (velocity, tiles, Kind::MotionTiles, None),
                    (tiles, neighbors, Kind::MotionNeighbors, None),
                    (offscreen, scratch, Kind::MotionBlur, Some(neighbors)),
                ];
                for (from, into, kind, tiles) in passes {
                    let format = if kind == Kind::MotionBlur {
                        group_format
                    } else {
                        OFFSET_FORMAT
                    };
                    costs.push(PassCost::new("motion", into.size));
                    let query = timer.begin_pass("motion", &mut encoder);
                    {
                        let mut pass = begin_pass(
                            &mut encoder,
                            "motion",
                            &into.view,
                            None,
                            transparent,
                            &query,
                        );
                        pass.set_pipeline(&self.pipelines[&(kind, format, 1)]);
                        pass.set_bind_group(0, &from.bind_group, &[]);
                        pass.set_bind_group(1, &slots.bind_group, &[slot]);
                        if let Some(tiles) = tiles {
                            pass.set_bind_group(2, &tiles.bind_group, &[]);
                        }
                        pass.draw(0..3, 0..1);
                    }
                    timer.end_in_encoder(&mut encoder, query);
                }
                current = scratch;
            }
            // The blur: across into the other target, then down back.
            if let Some(slot) = blur_slots[i] {
                let scratch = self.group_scratch[i]
                    .as_ref()
                    .expect("a blurred group's scratch");
                let other = if std::ptr::eq(current, offscreen) {
                    scratch
                } else {
                    offscreen
                };
                let blur = &self.pipelines[&(Kind::Blur, group_format, 1)];
                let directions = [(current, other, slot), (other, current, slot + 1)];
                for (from, into, slot) in directions {
                    costs.push(PassCost::new("blur", into.size));
                    let query = timer.begin_pass("blur", &mut encoder);
                    {
                        let mut pass =
                            begin_pass(&mut encoder, "blur", &into.view, None, transparent, &query);
                        pass.set_pipeline(blur);
                        pass.set_bind_group(0, &from.bind_group, &[]);
                        pass.set_bind_group(1, &slots.bind_group, &[slots.offset(slot)]);
                        pass.draw(0..3, 0..1);
                    }
                    timer.end_in_encoder(&mut encoder, query);
                }
            }
            // The group's distortions, added into its offset buffer.
            if let Some(offsets) = self.group_offsets[i].as_ref().filter(|_| distorts[i]) {
                costs.push(PassCost::new("offsets", offsets.size));
                let query = timer.begin_pass("offsets", &mut encoder);
                {
                    let mut pass = begin_pass(
                        &mut encoder,
                        "offsets",
                        &offsets.view,
                        None,
                        transparent,
                        &query,
                    );
                    let setup = Setup {
                        depth: None,
                        format: OFFSET_FORMAT,
                        samples: 1,
                        globals: self.globals.offset(1 + i),
                        light: None,
                        six: false,
                        velocity: false,
                        count: false,
                        gi: None,
                        flat_maps: false,
                        direction: None,
                        halo: None,
                        mask: false,
                    };
                    let draws = &batches.distortion_draws[distortion_runs[i].clone()];
                    resources.draw(&mut pass, draws, &setup, timer, &query);
                }
                timer.end_in_encoder(&mut encoder, query);
            }
            // The group's water's ripples, into its ripple buffer (`docs/spec/water.md`).
            if let Some(buffer) = self.group_ripples[i].as_ref().filter(|_| ripples[i]) {
                costs.push(PassCost::new("ripples", buffer.size));
                let query = timer.begin_pass("ripples", &mut encoder);
                {
                    let mut pass = begin_pass(
                        &mut encoder,
                        "ripples",
                        &buffer.view,
                        None,
                        transparent,
                        &query,
                    );
                    pass.set_pipeline(&self.pipelines[&(Kind::Ripples, OFFSET_FORMAT, 1)]);
                    let globals = self.globals.offset(1 + i);
                    pass.set_bind_group(0, &self.globals.bind_group, &[globals]);
                    let instances = self.water_instances.as_ref().expect("water instances");
                    pass.set_vertex_buffer(0, instances.slice(..));
                    pass.draw(0..4, water_runs[i].clone());
                }
                timer.end_in_encoder(&mut encoder, query);
            }
            results.push(current);
        }
        // Draws groups `range`'s results (the inside of their guard bands) over the pass.
        let composite = |pass: &mut wgpu::RenderPass, range: std::ops::Range<usize>| {
            let targets = results.iter().copied().zip(&composite_slots);
            for (offscreen, slot) in targets.skip(range.start).take(range.len()) {
                pass.set_bind_group(0, &offscreen.bind_group, &[]);
                pass.set_bind_group(1, &slots.bind_group, &[slots.offset(*slot)]);
                pass.draw(0..3, 0..1);
            }
        };
        // Light shafts (`docs/spec/shafts.md`), each shaft group's result, from what every group
        // drew: for each shaft layer, a mask of the group's items in front of it and the groups in
        // front; then each shaft's disc cut by the mask, blurred radially into the result.
        for (i, list) in shaft_lists.iter().enumerate() {
            let Some([mask, disc, result]) = self.shaft_targets[i].as_ref().filter(|_| shafts[i])
            else {
                continue;
            };
            let mut cleared = false;
            for (layer, draws) in &shaft_masks[i] {
                costs.push(PassCost::new("shaft mask", mask.size));
                let query = timer.begin_pass("shaft mask", &mut encoder);
                {
                    let mut pass = begin_pass(
                        &mut encoder,
                        "shaft mask",
                        &mask.view,
                        None,
                        transparent,
                        &query,
                    );
                    let setup = Setup {
                        depth: None,
                        format: SHAFT_MASK_FORMAT,
                        samples: 1,
                        globals: self.globals.offset(0),
                        light: Some(&self.no_light.bind_group),
                        six: false,
                        velocity: false,
                        count: false,
                        gi: None,
                        flat_maps: false,
                        direction: None,
                        halo: None,
                        mask: false,
                    };
                    resources.draw(
                        &mut pass,
                        &batches.draws[draws.clone()],
                        &setup,
                        timer,
                        &query,
                    );
                    pass.set_pipeline(&self.pipelines[&(Kind::Over, SHAFT_MASK_FORMAT, 1)]);
                    composite(&mut pass, i + 1..groups.len());
                }
                timer.end_in_encoder(&mut encoder, query);
                let at_layer = list
                    .iter()
                    .zip(&shaft_slots[i])
                    .filter(|(s, _)| s.0 == *layer);
                for (_, &slot) in at_layer {
                    for (kind, from, into) in [
                        (Kind::ShaftDisc, mask, disc),
                        (Kind::ShaftBlur, disc, result),
                    ] {
                        let load = if kind == Kind::ShaftDisc || !cleared {
                            transparent
                        } else {
                            wgpu::LoadOp::Load
                        };
                        costs.push(PassCost::new("shafts", into.size));
                        let query = timer.begin_pass("shafts", &mut encoder);
                        {
                            let mut pass =
                                begin_pass(&mut encoder, "shafts", &into.view, None, load, &query);
                            let format = into.format;
                            pass.set_pipeline(&self.pipelines[&(kind, format, 1)]);
                            pass.set_bind_group(0, &from.bind_group, &[]);
                            pass.set_bind_group(1, &slots.bind_group, &[slots.offset(slot)]);
                            pass.draw(0..3, 0..1);
                        }
                        timer.end_in_encoder(&mut encoder, query);
                    }
                    cleared = true;
                }
            }
        }
        let bloom_source = self.bloom_source.as_ref().filter(|_| bloom_on);
        // The scene: groups composite back to front; after a distorting group, the scene so
        // far is resampled through its offsets into the other scene target, where the rest
        // composite. `scene_index` ends on the target holding the scene.
        let scenes = [self.scene_target.as_ref(), self.scene_target_b.as_ref()];
        let mut scene_index = 0;
        if finished {
            let (mut start, mut first) = (0, true);
            loop {
                let end = (start..groups.len())
                    .find(|&i| distorts[i] || waters[i] || shafts[i])
                    .map_or(groups.len(), |i| i + 1);
                let scene = scenes[scene_index].expect("the scene target");
                costs.push(PassCost {
                    attachments: if bloom_source.is_some() { 2 } else { 1 },
                    ..PassCost::new("scene", scene.size)
                });
                let query = timer.begin_pass("scene", &mut encoder);
                {
                    let load = if first {
                        wgpu::LoadOp::Clear(clear)
                    } else {
                        wgpu::LoadOp::Load
                    };
                    let mut pass = match bloom_source {
                        Some(source) => {
                            let mut pass =
                                begin_scene_pass(&mut encoder, scene, source, clear, first, &query);
                            let over = &self.pipelines[&(Kind::OverBloom, HDR_SCENE_FORMAT, 1)];
                            pass.set_pipeline(over);
                            pass
                        }
                        None => {
                            let mut pass =
                                begin_pass(&mut encoder, "scene", &scene.view, None, load, &query);
                            pass.set_pipeline(&self.pipelines[&(Kind::Over, scene_format, 1)]);
                            pass
                        }
                    };
                    composite(&mut pass, start..end);
                }
                timer.end_in_encoder(&mut encoder, query);
                first = false;
                if end > start && distorts[end - 1] {
                    let group = end - 1;
                    let offsets = self.group_offsets[group].as_ref().expect("its offsets");
                    let into = scenes[1 - scene_index].expect("the second scene target");
                    costs.push(PassCost::new("distort", into.size));
                    let query = timer.begin_pass("distort", &mut encoder);
                    {
                        let mut pass = begin_pass(
                            &mut encoder,
                            "distort",
                            &into.view,
                            None,
                            transparent,
                            &query,
                        );
                        pass.set_pipeline(&self.pipelines[&(Kind::Distort, scene_format, 1)]);
                        pass.set_bind_group(0, &scene.bind_group, &[]);
                        let slot = slots.offset(distort_slots[group]);
                        pass.set_bind_group(1, &slots.bind_group, &[slot]);
                        pass.set_bind_group(2, &offsets.bind_group, &[]);
                        pass.draw(0..3, 0..1);
                    }
                    timer.end_in_encoder(&mut encoder, query);
                    scene_index = 1 - scene_index;
                }
                // After a water group, the scene so far is refracted through its ripples into
                // the other scene target (a copy where it has none), and its water's mirror is
                // drawn over that from the scene before (`docs/spec/water.md`).
                if end > start && waters[end - 1] {
                    let group = end - 1;
                    let from = scenes[scene_index].expect("the scene target");
                    let into = scenes[1 - scene_index].expect("the second scene target");
                    let rippled = self.group_ripples[group]
                        .as_ref()
                        .filter(|_| ripples[group]);
                    let ripple_buffer = rippled.map_or(&self.no_bloom, |b| &b.bind_group);
                    let (refraction, mirror) = water_slots[group];
                    costs.push(PassCost::new("water", into.size));
                    let query = timer.begin_pass("water", &mut encoder);
                    {
                        let mut pass = begin_pass(
                            &mut encoder,
                            "water",
                            &into.view,
                            None,
                            transparent,
                            &query,
                        );
                        pass.set_pipeline(&self.pipelines[&(Kind::Distort, scene_format, 1)]);
                        pass.set_bind_group(0, &from.bind_group, &[]);
                        pass.set_bind_group(1, &slots.bind_group, &[slots.offset(refraction)]);
                        pass.set_bind_group(2, ripple_buffer, &[]);
                        pass.draw(0..3, 0..1);
                        pass.set_pipeline(&self.pipelines[&(Kind::Mirror, scene_format, 1)]);
                        pass.set_bind_group(1, &slots.bind_group, &[slots.offset(mirror)]);
                        let instances = self.water_instances.as_ref().expect("water instances");
                        pass.set_vertex_buffer(0, instances.slice(..));
                        pass.draw(0..4, water_runs[group].clone());
                    }
                    timer.end_in_encoder(&mut encoder, query);
                    scene_index = 1 - scene_index;
                }
                // After a shaft group, its shafts are added to the scene (`docs/spec/shafts.md`).
                if let Some([_, _, result]) = (end > start && shafts[end - 1])
                    .then(|| self.shaft_targets[end - 1].as_ref())
                    .flatten()
                {
                    let scene = scenes[scene_index].expect("the scene target");
                    costs.push(PassCost::new("shafts", scene.size));
                    let query = timer.begin_pass("shafts", &mut encoder);
                    {
                        let load = wgpu::LoadOp::Load;
                        let mut pass =
                            begin_pass(&mut encoder, "shafts", &scene.view, None, load, &query);
                        pass.set_pipeline(&self.pipelines[&(Kind::ShaftAdd, scene_format, 1)]);
                        pass.set_bind_group(0, &result.bind_group, &[]);
                        pass.set_bind_group(1, &slots.bind_group, &[slots.offset(0)]);
                        pass.draw(0..3, 0..1);
                    }
                    timer.end_in_encoder(&mut encoder, query);
                }
                if end >= groups.len() {
                    break;
                }
                start = end;
            }
        }
        if let Some(source) = bloom_source {
            let mips: Vec<&Offscreen> = self.bloom_mips[..bloom_sizes.len()]
                .iter()
                .flatten()
                .collect();
            let mut bloom_pass = |from: &Offscreen, into: &Offscreen, kind: Kind, slot: usize| {
                costs.push(PassCost::new("bloom", into.size));
                let query = timer.begin_pass("bloom", &mut encoder);
                {
                    let load = if kind == Kind::BloomUp {
                        wgpu::LoadOp::Load
                    } else {
                        transparent
                    };
                    let mut pass =
                        begin_pass(&mut encoder, "bloom", &into.view, None, load, &query);
                    pass.set_pipeline(&self.pipelines[&(kind, HDR_SCENE_FORMAT, 1)]);
                    pass.set_bind_group(0, &from.bind_group, &[]);
                    pass.set_bind_group(1, &slots.bind_group, &[slots.offset(slot)]);
                    pass.draw(0..3, 0..1);
                }
                timer.end_in_encoder(&mut encoder, query);
            };
            bloom_pass(source, mips[0], Kind::BloomFirst, bloom_first);
            for i in 1..mips.len() {
                bloom_pass(mips[i - 1], mips[i], Kind::BloomDown, bloom_first + i);
            }
            for i in (1..mips.len()).rev() {
                bloom_pass(mips[i], mips[i - 1], Kind::BloomUp, bloom_up);
            }
        }
        // The output: the scene copied in HDR, the groups composited over the clear color in
        // 8-bit, or the whole frame drawn straight; then the screen pass.
        let msaa = (self.samples > 1).then(|| &self.msaa[&(output_format, target.size)]);
        let output = Setup {
            depth: None,
            format: output_format,
            samples: self.samples,
            globals: self.globals.offset(0),
            light: Some(&self.no_light.bind_group),
            six: false,
            velocity: false,
            count: false,
            gi: None,
            flat_maps: false,
            direction: None,
            halo: None,
            mask: false,
        };
        costs.push(PassCost {
            samples: self.samples,
            ..PassCost::new("frame", target.size)
        });
        let frame_query = timer.begin_pass("frame", &mut encoder);
        {
            let load = wgpu::LoadOp::Clear(clear);
            let mut pass = begin_pass(
                &mut encoder,
                "frame",
                &target.view,
                msaa,
                load,
                &frame_query,
            );
            if finished {
                let scene = scenes[scene_index].expect("the scene target");
                let first_mip = self.bloom_mips.first().and_then(Option::as_ref);
                let glow = match first_mip.filter(|_| bloom_on) {
                    Some(mip) => &mip.bind_group,
                    None => &self.no_bloom,
                };
                let (from, to) = match graded {
                    Some(g) => (&self.luts[&g.from], &self.luts[&g.to]),
                    None => (&self.no_lut, &self.no_lut),
                };
                let luts = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("grading luts"),
                    layout: &self.lut_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(from),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(to),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(&self.lut_sampler),
                        },
                    ],
                });
                pass.set_pipeline(&self.pipelines[&(Kind::Final, output_format, self.samples)]);
                pass.set_bind_group(0, &scene.bind_group, &[]);
                pass.set_bind_group(1, &slots.bind_group, &[slots.offset(final_slot)]);
                pass.set_bind_group(2, glow, &[]);
                pass.set_bind_group(3, &luts, &[]);
                pass.draw(0..3, 0..1);
            } else if !direct {
                pass.set_pipeline(&self.pipelines[&(Kind::Over, output_format, self.samples)]);
                composite(&mut pass, 0..groups.len());
            }
            let draws = &batches.draws[runs.last().cloned().unwrap_or_default()];
            resources.draw(&mut pass, draws, &output, timer, &frame_query);
        }
        timer.end_in_encoder(&mut encoder, frame_query);
        timer.resolve(&mut encoder);
        gpu.queue.submit([encoder.finish()]);
        self.frame_cost = Some(FrameCost::new(costs, self.target_memory()));
        self.gpu_timer.end_frame(gpu);
        if let Some(g) = self.gpu_timer.latest() {
            push_history(&mut self.gpu_history, g.frame_ms);
        }
        let end = now(&self.clock);
        if let (Some(t0), Some(t1), Some(t2), Some(t3), Some(t4)) =
            (start, after_text, after_batch, after_upload, end)
        {
            let ms = |a: u64, b: u64| b.saturating_sub(a) as f64 / 1e6;
            let timings = FrameTimings {
                text_ms: ms(t0, t1),
                batch_ms: ms(t1, t2),
                upload_ms: ms(t2, t3),
                submit_ms: ms(t3, t4),
                total_ms: ms(t0, t4),
                interval_ms: self.last_start.map(|last| ms(last, t0)),
            };
            push_history(&mut self.cpu_history, timings.total_ms);
            self.timings = Some(timings);
            self.last_start = Some(t0);
        }
        self.age_caches();
        batches.stats
    }

    /// Uploads the meshes `batches` draws that aren't uploaded at their buckets, and pen shapes
    /// whose boil has moved on at scene `time` (drawn by hand at the bucket's scale).
    fn upload_meshes(&mut self, gpu: &Gpu, batches: &Batches, time: f64) {
        for draw in batches.draws.iter().chain(&batches.light_draws) {
            if let Source::Mesh { mesh, bucket } = draw.source {
                let stored = &self.shapes[&mesh];
                let boil = stored
                    .shape
                    .pen
                    .map_or(0, |pen| boil_frame(mesh.0, time, pen.boil));
                if let Some((made, _)) = self.meshes.get(mesh, bucket)
                    && *made == boil
                {
                    self.meshes
                        .get_or_insert_with(mesh, bucket, || unreachable!("cached"));
                    continue;
                }
                let tolerance = bucket_tolerance(bucket);
                let data = match &stored.shape.pen {
                    Some(pen) => {
                        let seed = pen_seed(mesh.0, boil);
                        let (shape, from) = hand(&stored.shape, pen, seed, bucket_scale(bucket));
                        let rows: Vec<u32> = from.iter().map(|&i| stored.rows[i]).collect();
                        tessellate(&shape, &rows, tolerance)
                    }
                    None => tessellate(&stored.shape, &stored.rows, tolerance),
                };
                let uploaded = data
                    .ok()
                    .and_then(|data| upload_mesh(gpu, &data.vertices, &data.indices));
                self.meshes.insert(mesh, bucket, (boil, uploaded));
            }
        }
    }

    /// Writes the frame's particle rows into the particle data texture (`DECISIONS.md`, "3c step
    /// 3, sub-emitters"), one texture row each, growing it (to the next power of two) when it
    /// has too few; it always has at least one row, so the bind group exists.
    /// The particle rows' bind group: the settings rows, and the simulated particles' state
    /// (`DECISIONS.md`, "3c step 8, compute particles on native"; a 1×1 stand-in when none).
    fn particle_bind(&mut self, gpu: &Gpu, rows: &wgpu::Texture) -> wgpu::BindGroup {
        let view = rows.create_view(&wgpu::TextureViewDescriptor::default());
        self.particle_rows_sims = self.sims.version;
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("particle rows"),
            layout: &self.particle_rows_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&self.sims.view),
                },
            ],
        })
    }

    fn upload_particle_rows(&mut self, gpu: &Gpu, rows: &[crate::batch::ParticleRow]) {
        use crate::batch::PARTICLE_ROW_TEXELS;
        let needed = (rows.len() as u32).max(1);
        if self
            .particle_rows
            .as_ref()
            .is_none_or(|(_, _, have)| *have < needed)
        {
            let limit = gpu.device.limits().max_texture_dimension_2d;
            let height = needed.next_power_of_two().min(limit);
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("particle rows"),
                size: wgpu::Extent3d {
                    width: PARTICLE_ROW_TEXELS as u32,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba32Uint,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let bind = self.particle_bind(gpu, &texture);
            self.particle_rows = Some((texture, bind, height));
        } else if self.particle_rows_sims != self.sims.version {
            // The simulated particles' texture changed: the bind group again, with it.
            let (texture, _, height) = self.particle_rows.take().unwrap();
            let bind = self.particle_bind(gpu, &texture);
            self.particle_rows = Some((texture, bind, height));
        }
        if rows.is_empty() {
            return;
        }
        let bytes: Vec<u8> = rows
            .iter()
            .flatten()
            .flatten()
            .flat_map(|w| w.to_le_bytes())
            .collect();
        let (texture, _, _) = self.particle_rows.as_ref().unwrap();
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(PARTICLE_ROW_TEXELS as u32 * 16),
                rows_per_image: Some(rows.len() as u32),
            },
            wgpu::Extent3d {
                width: PARTICLE_ROW_TEXELS as u32,
                height: rows.len() as u32,
                depth_or_array_layers: 1,
            },
        );
    }

    /// Uploads each instance's depth record normalized for its group (M4 step 8). A depth-pass
    /// group's layers keep painter's order between them: each layer of its sprites and meshes
    /// gets its own band of depths, later layers nearer, splitting 0.02 to 0.98. Inside a band the
    /// layer's keys map their span (each sprite's four corners; a lying mesh's plane at its local
    /// origin and one unit along), farther keys deeper; its unkeyed items sit at the band's front.
    fn upload_depths(
        &mut self,
        gpu: &Gpu,
        batches: &Batches,
        groups: &[crate::groups::GroupFrame],
        runs: &[std::ops::Range<usize>],
    ) {
        let mut out = vec![[0.0f32; 4]; batches.instances.len()];
        let layer_of = |n: u32| batches.instance_layer.get(n as usize).copied().unwrap_or(0);
        let record = |n: u32| {
            batches
                .instance_depth
                .get(n as usize)
                .copied()
                .unwrap_or([0.0; 4])
        };
        for (g, run) in groups.iter().zip(runs) {
            if !g.group.depth_pass {
                continue;
            }
            let items: Vec<u32> = batches.draws[run.clone()]
                .iter()
                .filter(|d| {
                    matches!(
                        d.source,
                        Source::Page(_) | Source::SwayPage(_) | Source::Mesh { .. }
                    )
                })
                .flat_map(|d| d.instances.clone())
                .collect();
            let mut layers: Vec<i32> = items.iter().map(|&n| layer_of(n)).collect();
            layers.sort_unstable();
            layers.dedup();
            let bands = layers.len() as f64;
            for (j, &layer) in layers.iter().enumerate() {
                // This layer's band: the first (drawn first) is the farthest.
                let far = 0.02 + 0.96 * (bands - j as f64) / bands;
                let near = 0.02 + 0.96 * (bands - 1.0 - j as f64) / bands;
                let inset = (far - near) * 0.02;
                let mine = || items.iter().copied().filter(|&n| layer_of(n) == layer);
                let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
                for n in mine().filter(|&n| record(n)[3] >= 1.0) {
                    let [k, du, dv, _] = record(n);
                    for k in [k, k + du, k + dv, k + du + dv] {
                        lo = lo.min(k as f64);
                        hi = hi.max(k as f64);
                    }
                }
                let (a, b) = if hi > lo {
                    let b = (far - near - 2.0 * inset) / (hi - lo);
                    (near + inset - b * lo, b)
                } else {
                    ((near + far) / 2.0, 0.0)
                };
                for n in mine() {
                    let [k, du, dv, flags] = record(n);
                    let scale = |v: f32| (b * v as f64) as f32;
                    out[n as usize] = if flags >= 1.0 {
                        [(a + b * k as f64) as f32, scale(du), scale(dv), flags]
                    } else {
                        // Unkeyed: at the front of its layer's band.
                        [near as f32, 0.0, 0.0, 1.0]
                    };
                }
            }
        }
        let bytes: Vec<u8> = out.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        upload_instances(gpu, &mut self.instance_depths, &bytes, 16);
    }

    /// Uploads `batches`' instances into the instance buffers.
    fn upload_batches(&mut self, gpu: &Gpu, batches: &Batches) {
        // Every instance's depth record, zero until a depth-pass group normalizes them.
        let zeros = vec![0u8; batches.instances.len() * 16];
        upload_instances(gpu, &mut self.instance_depths, &zeros, 16);
        let mut bytes = Vec::with_capacity(batches.instances.len() * INSTANCE_BYTES as usize);
        for instance in &batches.instances {
            instance.write(&mut bytes);
        }
        upload_instances(gpu, &mut self.instances, &bytes, INSTANCE_BYTES);
        let mut bytes =
            Vec::with_capacity(batches.text_instances.len() * TEXT_INSTANCE_BYTES as usize);
        for instance in &batches.text_instances {
            instance.write(&mut bytes);
        }
        upload_instances(gpu, &mut self.text_instances, &bytes, TEXT_INSTANCE_BYTES);
        let mut bytes = Vec::new();
        for instance in &batches.light_instances {
            instance.write(&mut bytes);
        }
        upload_instances(gpu, &mut self.light_instances, &bytes, LIGHT_INSTANCE_BYTES);
        let mut bytes = Vec::new();
        for instance in &batches.ray_instances {
            instance.write(&mut bytes);
        }
        upload_instances(gpu, &mut self.ray_instances, &bytes, RAY_INSTANCE_BYTES);
        let mut bytes = Vec::new();
        // Each instance reads its settings from its own row: its index in the frame. Past the
        // texture's height limit (2048 rows on WebGL2) an emitter has no row and draws nothing.
        let max_rows = gpu.device.limits().max_texture_dimension_2d as usize;
        for (row, instance) in batches.particle_instances.iter().enumerate() {
            let mut instance = *instance;
            instance.ids[0] = row as u32;
            if row >= max_rows {
                instance.ids[1] = 0;
            }
            instance.write(&mut bytes);
        }
        let stride = crate::batch::PARTICLE_INSTANCE_BYTES;
        upload_instances(gpu, &mut self.particle_instances, &bytes, stride);
        self.particle_slots.clone_from(&batches.particle_slots);
        let kept = batches.particle_rows.len().min(max_rows);
        self.upload_particle_rows(gpu, &batches.particle_rows[..kept]);
        let mut bytes = Vec::new();
        for instance in &batches.glint_instances {
            instance.write(&mut bytes);
        }
        let stride = crate::glint::GLINT_INSTANCE_BYTES;
        upload_instances(gpu, &mut self.glint_instances, &bytes, stride);
        let mut bytes = Vec::new();
        for instance in &batches.ground_instances {
            instance.write(&mut bytes);
        }
        let stride = crate::ground::GROUND_INSTANCE_BYTES;
        upload_instances(gpu, &mut self.ground.instances, &bytes, stride);
        self.particle_art(gpu, batches);
        let mut bytes = Vec::new();
        for instance in &batches.distortion_instances {
            instance.write(&mut bytes);
        }
        let stride = DISTORTION_INSTANCE_BYTES;
        upload_instances(gpu, &mut self.distortion_instances, &bytes, stride);
        let mut bytes = Vec::new();
        for instance in &batches.water_instances {
            instance.write(&mut bytes);
        }
        upload_instances(gpu, &mut self.water_instances, &bytes, WATER_INSTANCE_BYTES);
        // A mesh's halo spans its bounds at the bucket it draws at.
        let mut bytes = Vec::new();
        for (halo, mesh) in batches.halo_instances.iter().zip(&batches.halo_meshes) {
            let mut halo = *halo;
            if let Some((mesh, bucket)) = mesh
                && let Some((_, Some(gpu_mesh))) = self.meshes.get(*mesh, *bucket)
            {
                halo.bounds = gpu_mesh.bounds;
            }
            bytes.extend(halo.to_bytes());
        }
        let stride = crate::batch::HALO_INSTANCE_BYTES;
        upload_instances(gpu, &mut self.halo_instances, &bytes, stride);
        let mut bytes = Vec::new();
        for instance in &batches.mask_instances {
            instance.write(&mut bytes);
        }
        upload_instances(gpu, &mut self.mask_instances, &bytes, INSTANCE_BYTES);
    }

    /// Ends a frame for the caches: meshes not drawn lately, and runtime text layouts.
    fn age_caches(&mut self) {
        self.meshes.end_frame();
        #[cfg(feature = "runtime-text")]
        {
            let runtime = &mut self.runtime;
            runtime.frame += 1;
            let now = runtime.frame;
            runtime
                .layouts
                .retain(|_, (_, used)| now - *used < EVICT_AFTER);
        }
    }

    /// The overdraw view ([`Self::set_overdraw_view`]): every item counted into
    /// [`COUNT_FORMAT`] without MSAA, then colored by its layers into `target`.
    fn render_overdraw(
        &mut self,
        gpu: &Gpu,
        frame: &Frame,
        viewport: (f64, f64),
        target: &Target,
    ) -> Stats {
        let groups = if self.groups.is_empty() {
            Vec::new()
        } else {
            split(frame, &self.groups, viewport)
        };
        let mut passes: Vec<&PassFrame> = groups.iter().map(|g| &g.frame.world).collect();
        if groups.is_empty() {
            passes.push(&frame.world);
        }
        passes.push(&frame.screen);
        #[cfg(feature = "runtime-text")]
        self.prepare_runtime_text(gpu, &passes);
        let device_scale = target.size.0 as f64 / viewport.0;
        let mut batches = Batches::default();
        {
            let region = |id: TextureId| self.regions.get(&id).copied();
            let mesh_known = |id: MeshId| self.shapes.contains_key(&id);
            let text = |id: TextId, drawn: f64| {
                let baked = self.texts.get(&id).map(|(t, first)| (t, *first));
                #[cfg(feature = "runtime-text")]
                let baked = baked.or_else(|| self.runtime.layout(id, drawn));
                let _ = drawn;
                baked
            };
            let added = batch_passes_at(&passes, device_scale, region, mesh_known, text);
            batches.append(added);
        }
        self.push_overlay(&mut batches, viewport, target.size);
        self.upload_meshes(gpu, &batches, frame.time);
        let rows = self.ramps.capacity as f32;
        let world_up = crate::batch::up_on_screen(&frame.view.matrix(viewport));
        let globals: Vec<u8> = [
            viewport.0 as f32,
            viewport.1 as f32,
            rows,
            1.0,
            world_up.0 as f32,
            world_up.1 as f32,
            1.0 - self.particle_keep,
            0.0,
        ]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
        self.globals.write(gpu, &self.globals_layout, &[globals]);
        let whole = params(ALL, [0.0; 2], 0.0, &[]);
        self.params.write(gpu, &self.params_layout, &[whole]);
        self.upload_batches(gpu, &batches);
        let (layout, sampler) = (&self.composite_layout, &self.composite_sampler);
        let slot = &mut self.overdraw_target;
        fit_offscreen(slot, gpu, layout, sampler, COUNT_FORMAT, target.size);
        for kind in COUNT_KINDS {
            self.pipeline(gpu, kind, COUNT_FORMAT, 1);
        }
        if !batches.ground_instances.is_empty() {
            self.pipeline(gpu, Kind::CountGround, COUNT_FORMAT, 1);
            self.ground.bind(gpu, &batches.draws);
        }
        self.pipeline(gpu, Kind::Heat, TARGET_FORMAT, 1);

        let resources = Resources {
            pipelines: &self.pipelines,
            depth_pipelines: &self.depth_pipelines,
            instance_depths: self.instance_depths.as_ref().unwrap(),
            globals: &self.globals.bind_group,
            pages: &self.pages,
            font_pages: &self.font_pages,
            meshes: &self.meshes,
            ramps: &self.ramps.bind_group,
            instances: self.instances.as_ref().unwrap(),
            text_instances: self.text_instances.as_ref().unwrap(),
            light_instances: self.light_instances.as_ref().unwrap(),
            ray_instances: self.ray_instances.as_ref().unwrap(),
            distortion_instances: self.distortion_instances.as_ref().unwrap(),
            halo_instances: self.halo_instances.as_ref().unwrap(),
            mask_instances: self.mask_instances.as_ref().unwrap(),
            particle_instances: self.particle_instances.as_ref().unwrap(),
            particle_rows: &self.particle_rows.as_ref().unwrap().1,
            particle_slots: &self.particle_slots,
            glint_instances: self.glint_instances.as_ref().unwrap(),
            ground: &self.ground,
            particle_pages: &self.particle_pages,
            particle_dots: self.particle_dots.as_ref().unwrap(),
        };
        let counts = self.overdraw_target.as_ref().expect("the count target");
        let timer = &mut self.gpu_timer;
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        let query = timer.begin_pass("overdraw", &mut encoder);
        {
            let mut pass = begin_pass(&mut encoder, "overdraw", &counts.view, None, clear, &query);
            let setup = Setup {
                depth: None,
                format: COUNT_FORMAT,
                samples: 1,
                globals: self.globals.offset(0),
                light: Some(&self.no_light.bind_group),
                six: false,
                velocity: false,
                count: true,
                gi: None,
                flat_maps: false,
                direction: None,
                halo: None,
                mask: false,
            };
            resources.draw(&mut pass, &batches.draws, &setup, timer, &query);
        }
        timer.end_in_encoder(&mut encoder, query);
        let query = timer.begin_pass("frame", &mut encoder);
        {
            let mut pass = begin_pass(&mut encoder, "frame", &target.view, None, clear, &query);
            pass.set_pipeline(&self.pipelines[&(Kind::Heat, TARGET_FORMAT, 1)]);
            pass.set_bind_group(0, &counts.bind_group, &[]);
            pass.set_bind_group(1, &self.params.bind_group, &[self.params.offset(0)]);
            pass.draw(0..3, 0..1);
        }
        timer.end_in_encoder(&mut encoder, query);
        timer.resolve(&mut encoder);
        gpu.queue.submit([encoder.finish()]);
        let costs = vec![
            PassCost::new("overdraw", target.size),
            PassCost::new("frame", target.size),
        ];
        self.frame_cost = Some(FrameCost::new(costs, self.target_memory()));
        self.gpu_timer.end_frame(gpu);
        self.age_caches();
        batches.stats
    }
}

/// The coverage report's shapes: loaded textures' masks, added shapes' triangles (solid paint
/// alpha; a gradient counts as opaque) and laid-out texts' glyph boxes.
impl CoverageLookup for Renderer {
    fn mask(&self, id: TextureId) -> Option<&Mask> {
        self.masks.get(&id)
    }

    fn edges(&self, id: TextureId) -> Option<&Edges> {
        self.edges.get(&id)
    }

    fn triangles(&self, id: MeshId) -> Option<Vec<Triangle>> {
        let stored = self.shapes.get(&id)?;
        let data = tessellate(&stored.shape, &stored.rows, bucket_tolerance(0)).ok()?;
        let (corners, _) = data.indices.as_chunks::<3>();
        let triangles = corners.iter().map(|t| {
            let v = t.map(|i| data.vertices[i as usize]);
            let solid = v[0].mode[0] == 0.0;
            Triangle {
                points: v.map(|v| [v.position[0] as f64, v.position[1] as f64]),
                alpha: if solid { v[0].paint[3] } else { 1.0 },
            }
        });
        Some(triangles.collect())
    }

    fn glyph_boxes(&self, id: TextId) -> Option<(Vec<[f64; 4]>, f32)> {
        let baked = self.texts.get(&id).map(|(t, _)| t);
        // A runtime text's glyph boxes are the same at every size bucket.
        #[cfg(feature = "runtime-text")]
        let baked = baked.or_else(|| {
            let runtime = &self.runtime.layouts;
            runtime
                .iter()
                .find(|((text, _), _)| *text == id)
                .map(|(_, (t, _))| t)
        });
        let layout = baked?;
        let boxes = layout
            .glyphs
            .iter()
            .map(|g| g.rect.map(|v| v as f64))
            .collect();
        Some((boxes, layout.color.a))
    }
}

/// A KTX2 page's texture, its levels written as they are (4×4 blocks of 16 bytes).
fn upload_compressed(gpu: &Gpu, ktx2: &crate::ktx2::Ktx2) -> wgpu::Texture {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("packed atlas page"),
        size: extent(ktx2.size),
        mip_level_count: ktx2.levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: ktx2.format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (level, data) in ktx2.levels.iter().enumerate() {
        let level = level as u32;
        let size = texture
            .size()
            .mip_level_size(level, wgpu::TextureDimension::D2)
            .physical_size(ktx2.format);
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: level,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size.width / 4 * 16),
                rows_per_image: Some(size.height / 4),
            },
            size,
        );
    }
    texture
}

/// The part of an instance buffer holding a draw's instances.
fn instance_slice<'a>(
    buffer: &'a wgpu::Buffer,
    instances: &std::ops::Range<u32>,
    stride: u64,
) -> wgpu::BufferSlice<'a> {
    buffer.slice(instances.start as u64 * stride..instances.end as u64 * stride)
}

/// Writes instance bytes into `buffer`, growing it to the next power of two when needed (and
/// to at least one instance, so a buffer always exists to bind).
impl Renderer {
    /// Makes the bind groups particle draws read: a white texel for dots, and each atlas page
    /// their sprite art is on (its colour texture and a linear sampler).
    fn particle_art(&mut self, gpu: &Gpu, batches: &Batches) {
        let bind = |view: &wgpu::TextureView| {
            gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("particle art"),
                layout: &self.page_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.composite_sampler),
                    },
                ],
            })
        };
        if self.particle_dots.is_none() {
            let white = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("particle dots"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            write_rows(gpu, &white, (0, 0), &[255; 4], (1, 1));
            self.particle_dots = Some(bind(&white.create_view(&Default::default())));
        }
        let pages: Vec<u32> = batches
            .draws
            .iter()
            .filter_map(|d| match d.source {
                Source::Particles(page) if page != crate::batch::PARTICLE_DOTS => Some(page),
                _ => None,
            })
            .filter(|page| !self.particle_pages.contains_key(page))
            .collect();
        for page in pages {
            let texture = self
                .pages
                .get(page as usize)
                .and_then(|p| p.as_ref())
                .and_then(|p| p.textures.first());
            if let Some(texture) = texture {
                let group = bind(&texture.create_view(&Default::default()));
                self.particle_pages.insert(page, group);
            }
        }
    }
}

fn upload_instances(gpu: &Gpu, buffer: &mut Option<wgpu::Buffer>, bytes: &[u8], stride: u64) {
    let needed = (bytes.len() as u64).max(stride);
    if buffer.as_ref().is_none_or(|b| b.size() < needed) {
        *buffer = Some(gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("instances"),
            size: needed.next_power_of_two(),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));
    }
    if !bytes.is_empty() {
        gpu.queue.write_buffer(buffer.as_ref().unwrap(), 0, bytes);
    }
}

/// Writes rows of RGBA8 texels into a texture's top-left corner, from row `y`.
fn write_rows(
    gpu: &Gpu,
    texture: &wgpu::Texture,
    (x, y): (u32, u32),
    rgba: &[u8],
    size: (u32, u32),
) {
    gpu.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d { x, y, z: 0 },
            aspect: wgpu::TextureAspect::All,
        },
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size.0 * 4),
            rows_per_image: Some(size.1),
        },
        extent(size),
    );
}

/// A mesh's vertex and index buffers; none for an empty mesh.
fn upload_mesh(
    gpu: &Gpu,
    vertices: &[crate::shapes::MeshVertex],
    indices: &[u32],
) -> Option<GpuMesh> {
    use wgpu::util::DeviceExt;
    if indices.is_empty() {
        return None;
    }
    let mut vertex_bytes = Vec::with_capacity(vertices.len() * MESH_VERTEX_BYTES as usize);
    for v in vertices {
        v.write(&mut vertex_bytes);
    }
    let index_bytes: Vec<u8> = indices.iter().flat_map(|i| i.to_le_bytes()).collect();
    let bounds = vertices.iter().fold(
        [f32::MAX, f32::MAX, f32::MIN, f32::MIN],
        |[x0, y0, x1, y1], v| {
            let [x, y] = v.position;
            [x0.min(x), y0.min(y), x1.max(x), y1.max(y)]
        },
    );
    let device = &gpu.device;
    Some(GpuMesh {
        bounds,
        vertices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mesh vertices"),
            contents: &vertex_bytes,
            usage: wgpu::BufferUsages::VERTEX,
        }),
        indices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mesh indices"),
            contents: &index_bytes,
            usage: wgpu::BufferUsages::INDEX,
        }),
        count: indices.len() as u32,
    })
}

impl Ramps {
    fn new(
        gpu: &Gpu,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        capacity: u32,
    ) -> Ramps {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("gradient ramps"),
            size: extent((RAMP_WIDTH as u32, capacity)),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: TARGET_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gradient ramps"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &texture.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        });
        Ramps {
            rows: Vec::new(),
            capacity,
            texture,
            bind_group,
        }
    }

    /// Stores a ramp row, reusing a freed one or doubling the texture (and uploading every
    /// row again), and returns its index.
    fn add(
        &mut self,
        gpu: &Gpu,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        row: Vec<u8>,
    ) -> Result<u32, String> {
        let index = match self.rows.iter().position(Option::is_none) {
            Some(free) => free,
            None => {
                self.rows.push(None);
                self.rows.len() - 1
            }
        };
        if index as u32 >= self.capacity {
            let limit = gpu.device.limits().max_texture_dimension_2d;
            let capacity = (self.capacity * 2).min(limit);
            if index as u32 >= capacity {
                self.rows.pop();
                return Err(format!("more than {limit} gradients"));
            }
            let mut grown = Ramps::new(gpu, layout, sampler, capacity);
            for (y, old) in self.rows.iter().enumerate() {
                if let Some(old) = old {
                    write_rows(
                        gpu,
                        &grown.texture,
                        (0, y as u32),
                        old,
                        (RAMP_WIDTH as u32, 1),
                    );
                }
            }
            grown.rows = std::mem::take(&mut self.rows);
            *self = grown;
        }
        write_rows(
            gpu,
            &self.texture,
            (0, index as u32),
            &row,
            (RAMP_WIDTH as u32, 1),
        );
        self.rows[index] = Some(row);
        Ok(index as u32)
    }
}
