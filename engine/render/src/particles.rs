//! Particles (`DECISIONS.md`, "Particles"; `docs/spec/particles.md`): an emitter node's
//! particles in closed form. Each particle's place, size, colour and age come from the emitter's
//! seed, its slot and the scene's time, with no stored state, so they replay exactly and draw the
//! same on every backend. The GPU evaluates them in the vertex shader; [`particle_at`] is the same
//! formula on the CPU, the reference the shader is checked against.
//!
//! Slots: an emitter has [`Emitter::slots`] of them. Slot `i` gives birth at `i / rate` and then
//! every `slots / rate` seconds, so the emitter has always been running (there's no start-up);
//! each birth is a new particle, its randomness drawn from the seed, the slot and the generation.
//! Particles live in their emitter's space: they move with its node.

use crate::color::Color;
use crate::scene::{Rect, TextureId};
use engine_core::math;

/// The most slots an emitter has: rate × the longest life, capped here.
pub const MAX_PARTICLES: u32 = 8192;

/// The most levels of sub-emitters below a rate emitter (`DECISIONS.md`, "3c step 3,
/// sub-emitters"): the vertex shader's loop bound.
pub const MAX_DEPTH: usize = 8;

/// Where particles are born, in the emitter's space, around its origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spawn {
    Point,
    /// Along the x axis, `length` long, centred.
    Line {
        length: f64,
    },
    /// In a box `size` big, centred.
    Box {
        size: (f64, f64),
    },
}

/// What each particle draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParticleArt {
    /// A soft round dot, brightest at its middle.
    Dot,
    /// A sprite's art from an atlas page, tinted by the particle's colour.
    Sprite { texture: TextureId, source: Rect },
}

/// An emitter's settings. World units and seconds throughout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Emitter {
    /// Picks the randomness; two emitters with the same seed and settings match.
    pub seed: u32,
    pub spawn: Spawn,
    /// Births a second, above 0.
    pub rate: f64,
    /// Seconds each particle lives, above 0, varied by up to `life_spread` of itself (0 to 1).
    pub life: f64,
    pub life_spread: f64,
    /// Initial velocity, turned at random by up to `spread` radians either way (0 to π), its
    /// speed varied by up to `speed_spread` of itself (0 to 1).
    pub velocity: (f64, f64),
    pub spread: f64,
    pub speed_spread: f64,
    /// Constant acceleration: gravity down is positive y; buoyancy negative.
    pub gravity: (f64, f64),
    /// Velocity lost per second as an exponential decay rate, at least 0.
    pub drag: f64,
    /// A sideways sway across the initial direction: amplitude in world units, cycles a second.
    pub wobble: (f64, f64),
    /// Diameter at birth and at death.
    pub size: (f64, f64),
    /// Colour and alpha at birth and at death, as [`Color`] holds them (linear, premultiplied).
    pub color: (Color, Color),
    pub art: ParticleArt,
    /// Added over what's behind (light), rather than blended over it.
    pub glow: bool,
    /// Stretch along the motion: the particle's length grows by its speed × `streak` seconds.
    pub streak: f64,
    /// A glowing particle's emission into GI, × its colour (0 for none).
    pub gi: f64,
}

impl Emitter {
    /// An emitter of soft dots at a point, `rate` a second, each living `life` seconds, still,
    /// white, 4 units across.
    pub fn new(seed: u32, rate: f64, life: f64) -> Emitter {
        Emitter {
            seed,
            spawn: Spawn::Point,
            rate,
            life,
            life_spread: 0.0,
            velocity: (0.0, 0.0),
            spread: 0.0,
            speed_spread: 0.0,
            gravity: (0.0, 0.0),
            drag: 0.0,
            wobble: (0.0, 0.0),
            size: (4.0, 4.0),
            color: (Color::WHITE, Color::WHITE),
            art: ParticleArt::Dot,
            glow: false,
            streak: 0.0,
            gi: 0.0,
        }
    }

    /// How many slots it has: enough that every particle lives out its life, at most
    /// [`MAX_PARTICLES`].
    pub fn slots(&self) -> u32 {
        let longest = self.life * (1.0 + self.life_spread);
        ((self.rate * longest).ceil().max(1.0) as u32).min(MAX_PARTICLES)
    }

    /// Finite numbers in range: rate and life above 0, spreads and fractions 0 to 1 (spread 0 to
    /// π), drag, sizes and GI at least 0, colours finite and at least 0.
    pub fn check(&self) -> Result<(), String> {
        let finite = |v: f64| v.is_finite();
        let pair = |v: (f64, f64)| v.0.is_finite() && v.1.is_finite();
        let unit = |v: f64| (0.0..=1.0).contains(&v);
        if !(finite(self.rate) && self.rate > 0.0) {
            return Err(format!(
                "a particle rate must be above 0, not {}",
                self.rate
            ));
        }
        if !(finite(self.life) && self.life > 0.0) {
            return Err(format!(
                "a particle life must be above 0, not {}",
                self.life
            ));
        }
        if !unit(self.life_spread) || !unit(self.speed_spread) {
            return Err("particle spreads must be 0 to 1".into());
        }
        if !(0.0..=std::f64::consts::PI).contains(&self.spread) {
            return Err(format!(
                "a particle spread must be 0 to π, not {}",
                self.spread
            ));
        }
        if !(pair(self.velocity) && pair(self.gravity) && pair(self.wobble)) {
            return Err("particle velocity, gravity and wobble must be finite".into());
        }
        if !(finite(self.drag) && self.drag >= 0.0) {
            return Err(format!(
                "particle drag must be at least 0, not {}",
                self.drag
            ));
        }
        if !(pair(self.size) && self.size.0 >= 0.0 && self.size.1 >= 0.0) {
            return Err("particle sizes must be at least 0".into());
        }
        if !(finite(self.streak) && self.streak >= 0.0 && finite(self.gi) && self.gi >= 0.0) {
            return Err("particle streak and GI must be at least 0".into());
        }
        let color = |c: Color| {
            [c.r, c.g, c.b, c.a]
                .iter()
                .all(|v| v.is_finite() && *v >= 0.0)
        };
        if !(color(self.color.0) && color(self.color.1)) {
            return Err("particle colours must be finite and at least 0".into());
        }
        match self.spawn {
            Spawn::Point => {}
            Spawn::Line { length } if finite(length) && length >= 0.0 => {}
            Spawn::Box { size } if pair(size) && size.0 >= 0.0 && size.1 >= 0.0 => {}
            _ => return Err("a particle spawn area must be finite and at least 0".into()),
        }
        Ok(())
    }
}

/// One particle at a moment, in its emitter's space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Particle {
    pub position: (f64, f64),
    pub velocity: (f64, f64),
    /// 0 at birth to 1 at death.
    pub life: f64,
    pub size: f64,
    /// Colour and alpha, premultiplied as [`Color`] holds them.
    pub color: Color,
}

/// A 32-bit hash of four words, the same on the CPU and in the shader (`lowbias32`-style mixing).
pub fn hash(seed: u32, slot: u32, generation: u32, k: u32) -> u32 {
    let mut h = seed ^ slot.wrapping_mul(0x9e37_79b9) ^ generation.wrapping_mul(0x85eb_ca6b);
    h ^= k.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^= h >> 16;
    h
}

/// [`hash`] as a number from 0 to 1 (24 bits, exact in f32).
pub fn random(seed: u32, slot: u32, generation: u32, k: u32) -> f64 {
    (hash(seed, slot, generation, k) >> 8) as f64 / 16_777_216.0
}

/// Slot `slot`'s particle at scene time `time`, or none while the slot is between lives.
pub fn particle_at(emitter: &Emitter, slot: u32, time: f64) -> Option<Particle> {
    let slots = emitter.slots();
    if slot >= slots {
        return None;
    }
    let period = slots as f64 / emitter.rate;
    let first = slot as f64 / emitter.rate;
    let generation = ((time - first) / period).floor();
    let age = time - (first + generation * period);
    // Generations before 0 wrap into u32; the hash only needs them distinct.
    let g = generation as i64 as u32;
    let r = |k| random(emitter.seed, slot, g, k);
    let life = emitter.life * (1.0 + emitter.life_spread * (2.0 * r(0) - 1.0));
    if age >= life || age.is_nan() {
        return None;
    }
    let s = age / life;
    // Where it's born.
    let born = match emitter.spawn {
        Spawn::Point => (0.0, 0.0),
        Spawn::Line { length } => ((r(1) - 0.5) * length, 0.0),
        Spawn::Box { size } => ((r(1) - 0.5) * size.0, (r(2) - 0.5) * size.1),
    };
    // Its initial velocity: turned by up to the spread, its speed varied.
    let turn = emitter.spread * (2.0 * r(3) - 1.0);
    let speed = 1.0 + emitter.speed_spread * (2.0 * r(4) - 1.0);
    let (c, sn) = (math::cos(turn), math::sin(turn));
    let (vx, vy) = emitter.velocity;
    let v0 = ((vx * c - vy * sn) * speed, (vx * sn + vy * c) * speed);
    // Drag as exponential decay: F is how far a unit initial velocity carries, G a unit gravity.
    let k = emitter.drag;
    let (f, g_of) = if k > 0.0 {
        let f = (1.0 - math::exp(-k * age)) / k;
        (f, (age - f) / k)
    } else {
        (age, 0.5 * age * age)
    };
    let decay = if k > 0.0 { math::exp(-k * age) } else { 1.0 };
    let (gx, gy) = emitter.gravity;
    let mut position = (born.0 + v0.0 * f + gx * g_of, born.1 + v0.1 * f + gy * g_of);
    let velocity = (v0.0 * decay + gx * f, v0.1 * decay + gy * f);
    // The wobble, across the initial direction (across x when still).
    let (amp, freq) = emitter.wobble;
    if amp != 0.0 {
        let len = (v0.0 * v0.0 + v0.1 * v0.1).sqrt();
        let across = if len > 1e-9 {
            (-v0.1 / len, v0.0 / len)
        } else {
            (0.0, 1.0)
        };
        let phase = std::f64::consts::TAU * r(5);
        let w = amp * math::sin(std::f64::consts::TAU * freq * age + phase);
        position = (position.0 + across.0 * w, position.1 + across.1 * w);
    }
    let size = emitter.size.0 + (emitter.size.1 - emitter.size.0) * s;
    let (a, b) = emitter.color;
    let mix = |x: f32, y: f32| x + (y - x) * s as f32;
    let color = Color {
        r: mix(a.r, b.r),
        g: mix(a.g, b.g),
        b: mix(a.b, b.b),
        a: mix(a.a, b.a),
    };
    Some(Particle {
        position,
        velocity,
        life: s,
        size,
        color,
    })
}
