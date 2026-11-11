//! Glint sprites (`DECISIONS.md`, "Glint sprites"; `docs/spec/glints.md`): small code-drawn
//! sparkles, a soft core and thin cross rays drawn additively, each twinkling on its own seeded
//! rhythm from the scene time in closed form, as bright as the light where it stands. They add
//! nothing to GI. The functions here are the CPU reference the shader follows.

use crate::color::Color;
use crate::particles::random;
use crate::transform::Affine;
use engine_core::math;
use std::f64::consts::TAU;

/// The core's radius over the glint's half-size. My choice.
pub const GLINT_CORE: f64 = 0.2;
/// A ray's half-width over the glint's half-size, where it meets the core. My choice.
pub const GLINT_RAY: f64 = 0.12;
/// How much a glint's own rate may vary, either way, by its seed. My choice.
pub const GLINT_RATE_SPREAD: f64 = 0.3;

/// A glint's settings. World units and seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glint {
    /// Its rays' reach from tip to tip, above 0.
    pub size: f64,
    /// Its colour at full twinkle, linear, times the light where it stands.
    pub color: Color,
    /// Twinkles a second, above 0, varied by up to [`GLINT_RATE_SPREAD`] by the seed.
    pub rate: f64,
    /// Its brightness between twinkles, 0 to 1.
    pub low: f64,
    /// Picks its rhythm's phase and rate.
    pub seed: u32,
}

impl Glint {
    /// A white glint `size` across, twinkling once a second, dark between.
    pub fn new(size: f64, seed: u32) -> Glint {
        Glint {
            size,
            color: Color::WHITE,
            rate: 1.0,
            low: 0.0,
            seed,
        }
    }

    /// Size and rate above 0 and finite; low 0 to 1; colour finite and at least 0.
    pub fn check(&self) -> Result<(), String> {
        if !(self.size.is_finite() && self.size > 0.0) {
            return Err(format!("a glint's size must be above 0, not {}", self.size));
        }
        if !(self.rate.is_finite() && self.rate > 0.0) {
            return Err(format!("a glint's rate must be above 0, not {}", self.rate));
        }
        if !(0.0..=1.0).contains(&self.low) {
            return Err(format!("a glint's low must be 0 to 1, not {}", self.low));
        }
        let c = self.color;
        if ![c.r, c.g, c.b, c.a]
            .iter()
            .all(|v| v.is_finite() && *v >= 0.0)
        {
            return Err(format!(
                "a glint's colour must be finite and at least 0, not {c:?}"
            ));
        }
        Ok(())
    }
}

/// Its brightness at `time`, `low` to 1: the phase runs at its rate (varied by the seed) from a
/// seeded start, and each cycle's pulse is ((1 − cos 2πf) / 2)³, sharp at its peak mid-cycle.
pub fn twinkle(g: &Glint, time: f64) -> f64 {
    let rate = g.rate * (1.0 + GLINT_RATE_SPREAD * (2.0 * random(g.seed, 0, 0, 0) - 1.0));
    let phase = time * rate + random(g.seed, 0, 0, 1);
    let f = phase - phase.floor();
    let rise = 0.5 - 0.5 * math::cos(TAU * f);
    let pulse = rise * rise * rise;
    g.low + (1.0 - g.low) * pulse
}

fn smoothstep(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Its shape at `p`, in its half-size from its middle (−1 to 1 each way), 0 to 1: the larger of a
/// soft core, (1 − (r / [`GLINT_CORE`])²)², and two cross rays, each fading along its length as
/// (1 − |along|)² and across it within [`GLINT_RAY`] × that.
pub fn glint_shape((x, y): (f64, f64)) -> f64 {
    let r2 = (x * x + y * y) / (GLINT_CORE * GLINT_CORE);
    let core = if r2 < 1.0 {
        (1.0 - r2) * (1.0 - r2)
    } else {
        0.0
    };
    let ray = |along: f64, across: f64| {
        let length = (1.0 - along.abs()).max(0.0);
        let width = GLINT_RAY * length;
        if width <= 0.0 {
            return 0.0;
        }
        length * length * smoothstep(1.0 - across.abs() / width)
    };
    core.max(ray(x, y)).max(ray(y, x))
}

/// The size of one glint instance in the vertex buffer.
pub const GLINT_INSTANCE_BYTES: u64 = 56;

/// One glint as the GPU draws it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GlintInstance {
    /// Maps the unit square to logical viewport pixels, centred on the glint.
    pub affine: [f32; 6],
    /// Its colour × its twinkle at the frame's time; alpha 0 (it adds).
    pub color: [f32; 4],
    /// Its layer's ambient and its node's lit amount, as other items carry them (all 0 where
    /// unlit: it then shines at its own colour).
    pub light: [f32; 4],
}

impl GlintInstance {
    /// The vertex-buffer bytes: every field in order, little-endian f32.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(GLINT_INSTANCE_BYTES as usize);
        self.write(&mut bytes);
        bytes
    }

    pub(crate) fn write(&self, bytes: &mut Vec<u8>) {
        let values = self.affine.iter().chain(&self.color).chain(&self.light);
        for v in values {
            bytes.extend(v.to_le_bytes());
        }
    }
}

/// A glint's instance through `node` at `time`, with its layer's `light` (ambient and lit
/// amount).
pub fn glint_instance(g: &Glint, node: Affine, time: f64, light: [f32; 4]) -> GlintInstance {
    let s = g.size;
    let square = Affine {
        m: [s, 0.0, 0.0, s, -s / 2.0, -s / 2.0],
    };
    let k = twinkle(g, time) as f32;
    let c = g.color;
    GlintInstance {
        affine: node.then_local(square).m.map(|v| v as f32),
        color: [c.r * k, c.g * k, c.b * k, 0.0],
        light,
    }
}
