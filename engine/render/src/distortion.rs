//! Distortion (`DECISIONS.md`, "Distortion and sway"): distortion nodes draw signed offsets, in
//! viewport pixels, into their layer group's offset buffer; after the group composites, the
//! scene so far is resampled through them (GPU Gems 2 ch. 19's offset buffer). Its own and
//! earlier groups bend; later groups and the UI don't. HDR only.
//!
//! The functions here are the CPU reference for what the shaders compute.

use crate::scene::Sprite;

/// What a distortion node bends with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Distortion {
    /// A sprite whose red and green (as painted: sRGB-encoded, straight) are offsets across and
    /// down, 128 neutral, masked by its alpha ([`texture_offset`]).
    Texture { sprite: Sprite, strength: f64 },
    /// Drifting value noise over a `size` rectangle from the node's origin, in cells `scale`
    /// world units big, drifting `speed` units a second along x on the scene time, fading out
    /// at its edges ([`haze_fade`]).
    Haze {
        size: (f64, f64),
        strength: f64,
        scale: f64,
        speed: f64,
    },
    /// A shockwave ring around the node's origin pushing outward ([`ring_offset`]).
    Ring {
        radius: f64,
        width: f64,
        strength: f64,
    },
}

impl Distortion {
    /// Strength finite; a haze's size and scale above 0 and speed finite; a ring's radius at
    /// least 0 and width above 0.
    pub fn check(&self) -> Result<(), String> {
        let positive = |v: f64| v.is_finite() && v > 0.0;
        let strength = match *self {
            Distortion::Texture { strength, .. } => strength,
            Distortion::Haze {
                size,
                strength,
                scale,
                speed,
            } => {
                if !(positive(size.0) && positive(size.1)) {
                    return Err(format!("a haze's size must be above 0, not {size:?}"));
                }
                if !positive(scale) {
                    return Err(format!("a haze's scale must be above 0, not {scale}"));
                }
                if !speed.is_finite() {
                    return Err(format!("a haze's speed must be finite, not {speed}"));
                }
                strength
            }
            Distortion::Ring {
                radius,
                width,
                strength,
            } => {
                if !(radius.is_finite() && radius >= 0.0) {
                    return Err(format!("a ring's radius must be at least 0, not {radius}"));
                }
                if !positive(width) {
                    return Err(format!("a ring's width must be above 0, not {width}"));
                }
                strength
            }
        };
        if !strength.is_finite() {
            return Err(format!(
                "a distortion's strength must be finite, not {strength}"
            ));
        }
        Ok(())
    }

    // Refraction presets (`DECISIONS.md`, "3b-C step 6"): ordinary distortions with tuned values,
    // which a game can still change. The values are my choices. `size` and `strength` are as for
    // the kind each returns: world units across and down, and viewport pixels of offset.

    /// Heat shimmer: fine haze cells (6 units) drifting fast (40 a second) along the node's x. Turn
    /// its node by [`RISING`] and it rises, its rectangle reaching up from the node's origin.
    pub fn heat_shimmer(size: (f64, f64), strength: f64) -> Distortion {
        Distortion::Haze {
            size,
            strength,
            scale: 6.0,
            speed: 40.0,
        }
    }

    /// Glass and ice: a still refraction of broad cells (48 units) that doesn't drift.
    pub fn glass(size: (f64, f64), strength: f64) -> Distortion {
        Distortion::Haze {
            size,
            strength,
            scale: 48.0,
            speed: 0.0,
        }
    }

    /// Underwater wobble: large cells (96 units) rolling slowly (12 a second) over a region.
    pub fn underwater(size: (f64, f64), strength: f64) -> Distortion {
        Distortion::Haze {
            size,
            strength,
            scale: 96.0,
            speed: 12.0,
        }
    }

    /// A shockwave `age` seconds into its `duration`: a ring growing to `reach` units, fast at
    /// first and easing out (1 − (1 − t)²), its band narrowing from 15% of the reach to half that
    /// and its strength fading as (1 − t)². None before it starts or once it's over, or for a
    /// duration or reach that isn't above 0.
    pub fn shockwave(reach: f64, strength: f64, age: f64, duration: f64) -> Option<Distortion> {
        if !(duration > 0.0 && reach > 0.0 && duration.is_finite() && reach.is_finite()) {
            return None;
        }
        let t = age / duration;
        if !(0.0..1.0).contains(&t) {
            return None;
        }
        let left = 1.0 - t;
        Some(Distortion::Ring {
            radius: reach * (1.0 - left * left),
            width: reach * 0.15 * (1.0 - 0.5 * t),
            strength: strength * left * left,
        })
    }
}

/// The node rotation that turns a haze's drift from along its x to straight up the screen (a
/// quarter turn back), for [`Distortion::heat_shimmer`].
pub const RISING: f64 = -std::f64::consts::FRAC_PI_2;

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A ring's offset at `p` from its center: outward, `strength` times a smoothstep of how close
/// `p` is to the radius (1 on it, 0 half a width away).
pub fn ring_offset(radius: f32, width: f32, strength: f32, p: (f32, f32)) -> (f32, f32) {
    let d = (p.0 * p.0 + p.1 * p.1).sqrt();
    if d == 0.0 {
        return (0.0, 0.0);
    }
    let amount = strength * smoothstep(1.0 - (d - radius).abs() / (width / 2.0));
    if amount == 0.0 {
        return (0.0, 0.0);
    }
    (p.0 / d * amount, p.1 / d * amount)
}

/// A texture distortion's offset from a texel as painted (sRGB bytes, straight alpha): red and
/// green `(v - 128) / 127` times `strength`, times alpha.
pub fn texture_offset(texel: [u8; 4], strength: f32) -> (f32, f32) {
    let alpha = texel[3] as f32 / 255.0;
    let axis = |v: u8| (v as f32 - 128.0) / 127.0 * strength * alpha;
    (axis(texel[0]), axis(texel[1]))
}

/// [`texture_offset`] on screen through a view whose world up on screen is `up` (unit; (0, 1)
/// level, `crate::batch::up_on_screen`): red along the world's x, green along its y, so a painted
/// offset turns with the world (`DECISIONS.md`, "3b-C step 5"). Level, the offset as painted.
pub fn texture_offset_on_screen(texel: [u8; 4], strength: f32, up: (f32, f32)) -> (f32, f32) {
    let (x, y) = texture_offset(texel, strength);
    let right = (up.1, -up.0);
    (x * right.0 + y * up.0, x * right.1 + y * up.1)
}

/// How much of a haze's offset reaches `uv` across it (0 to 1 each way): a smoothstep over the
/// outer fifth on every side.
pub fn haze_fade((u, v): (f32, f32)) -> f32 {
    smoothstep(u.min(1.0 - u) / 0.2) * smoothstep(v.min(1.0 - v) / 0.2)
}

/// The size of one distortion instance in the vertex buffer.
pub const DISTORTION_INSTANCE_BYTES: u64 = 72;

/// One distortion as the GPU draws it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DistortionInstance {
    /// Maps the unit quad to logical viewport pixels.
    pub affine: [f32; 6],
    /// A texture's page UVs (left, top, right, bottom).
    pub uv: [f32; 4],
    /// The kind (0 texture, 1 haze, 2 ring) and strength in viewport pixels; for a haze its
    /// cells across and down, for a ring its radius and width over its half-side.
    pub params: [f32; 4],
    /// A haze's drift in cells.
    pub extra: [f32; 4],
}

impl DistortionInstance {
    /// The vertex-buffer bytes: every field in order, little-endian f32.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(DISTORTION_INSTANCE_BYTES as usize);
        self.write(&mut bytes);
        bytes
    }

    pub(crate) fn write(&self, bytes: &mut Vec<u8>) {
        let fields = [&self.uv, &self.params, &self.extra];
        for v in self.affine.iter().chain(fields.into_iter().flatten()) {
            bytes.extend(v.to_le_bytes());
        }
    }
}
