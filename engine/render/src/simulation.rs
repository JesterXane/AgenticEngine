//! Compute particles on native (`DECISIONS.md`, "3c step 8, compute particles on native"):
//! stateful particles a compute shader steps each frame, for what closed form can't do: collide
//! with the scene's real shapes (GI's distance field), stay where they were born in the world,
//! feel wind and fields each step, and come in huge numbers. They are visual only: they may
//! differ between GPUs and runs, and gameplay never reads them. Without compute an emitter draws
//! in closed form, its [`Simulation`] ignored.
//!
//! [`Simulator`] is the CPU reference the compute shader follows, step for step: births on the
//! emitter's own schedule (birth k at k / rate seconds of scene time), launched from the same
//! randomness keys as closed form ([`crate::particles::seeded`]), then each frame drag, gravity,
//! wind, fields and turbulence, motion, a collision against a distance function, and ageing.

use crate::color::Color;
use crate::particles::{Emitter, seeded};
use crate::transform::Affine;
use engine_core::math;

/// The most particles one simulated emitter keeps: far past closed form's
/// [`crate::particles::MAX_PARTICLES`].
pub const MAX_SIMULATED: u32 = 1 << 20;

/// The most fields one simulation has ([`Simulation::fields`]).
pub const MAX_FIELDS: usize = 4;

/// A pull toward a point, or a swirl about it (`at` in the simulation's space), `strength` world
/// units a second² at its centre, fading linearly to 0 at `radius`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Field {
    Attractor {
        at: (f64, f64),
        strength: f64,
        radius: f64,
    },
    Vortex {
        at: (f64, f64),
        strength: f64,
        radius: f64,
    },
}

/// How simulated particles meet the scene's shapes (GI's distance field): within `radius` of a
/// shape they are pushed out along the field's slope, their speed into it reversed ×
/// `restitution` and their speed along it × (1 − `friction`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneCollide {
    pub radius: f64,
    pub restitution: f64,
    pub friction: f64,
}

/// An emitter's simulation ([`Emitter::simulate`](crate::particles::Emitter::simulate)).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Simulation {
    /// The pool: how many particles it keeps at most (1 to [`MAX_SIMULATED`]); its births take
    /// the slots in turn, a new one replacing the oldest when it is full.
    pub count: u32,
    /// Born where the emitter is in its pass and staying there when it moves (else they live in
    /// its space, moving with it). Velocity and spawn area turn and scale with the node at birth;
    /// gravity and fields are then in the pass's axes.
    pub world_space: bool,
    pub collide: Option<SceneCollide>,
    /// How hard the scene's wind pushes: sideways, `wind × lean × strength` world units a
    /// second².
    pub wind: f64,
    pub fields: [Option<Field>; MAX_FIELDS],
    /// Turbulence: a smooth noise force of `strength` world units a second², its features
    /// `scale` world units across, changing over a second.
    pub turbulence: (f64, f64),
}

impl Simulation {
    /// A pool of `count`, in the emitter's space, with nothing else.
    pub fn new(count: u32) -> Simulation {
        Simulation {
            count,
            world_space: false,
            collide: None,
            wind: 0.0,
            fields: [None; MAX_FIELDS],
            turbulence: (0.0, 1.0),
        }
    }

    /// A count of 1 to [`MAX_SIMULATED`], finite numbers, radii and a scale above 0, fractions 0
    /// to 1.
    pub fn check(&self) -> Result<(), String> {
        if !(1..=MAX_SIMULATED).contains(&self.count) {
            return Err(format!(
                "a simulation keeps 1 to {MAX_SIMULATED} particles, not {}",
                self.count
            ));
        }
        if let Some(c) = self.collide {
            let unit = |v: f64| (0.0..=1.0).contains(&v);
            if !(c.radius.is_finite() && c.radius >= 0.0 && unit(c.restitution) && unit(c.friction))
            {
                return Err(
                    "a simulation's collision needs a radius of at least 0 and fractions of 0 to 1"
                        .into(),
                );
            }
        }
        let (strength, scale) = self.turbulence;
        if !(self.wind.is_finite() && strength.is_finite() && scale.is_finite() && scale > 0.0) {
            return Err(
                "a simulation's wind and turbulence must be finite, its scale above 0".into(),
            );
        }
        for f in self.fields.iter().flatten() {
            let (Field::Attractor {
                at,
                strength,
                radius,
            }
            | Field::Vortex {
                at,
                strength,
                radius,
            }) = *f;
            if !(at.0.is_finite()
                && at.1.is_finite()
                && strength.is_finite()
                && radius.is_finite()
                && radius > 0.0)
            {
                return Err(
                    "a field needs a finite place and strength and a radius above 0".into(),
                );
            }
        }
        Ok(())
    }
}

/// One simulated particle: its place and velocity in the simulation's space, its age and life,
/// and its randomness keys (its pool slot and generation).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimParticle {
    pub position: (f64, f64),
    pub velocity: (f64, f64),
    pub age: f64,
    pub life: f64,
    pub slot: u32,
    pub generation: u32,
}

impl SimParticle {
    /// Its size and colour now, from the emitter's settings over its life.
    pub fn look(&self, e: &Emitter) -> (f64, Color) {
        let s = (self.age / self.life).clamp(0.0, 1.0);
        let (a, b) = e.color;
        let mix = |x: f32, y: f32| x + (y - x) * s as f32;
        (
            e.size.0 + (e.size.1 - e.size.0) * s,
            Color {
                r: mix(a.r, b.r),
                g: mix(a.g, b.g),
                b: mix(a.b, b.b),
                a: mix(a.a, b.a),
            },
        )
    }
}

/// What a step sees of the scene: its wind (strength and lean) and, for collision, the distance
/// from a place in the simulation's space to the nearest shape (none: nothing to collide with).
pub struct Surroundings<'a> {
    pub wind: (f64, f64),
    pub distance: Option<&'a dyn Fn((f64, f64)) -> f64>,
}

/// A 32-bit hash of three words for the turbulence, the same in the shader.
fn noise_hash(x: i32, y: i32, z: i32) -> f64 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (y as u32).wrapping_mul(0xd816_3841)
        ^ (z as u32).wrapping_mul(0xcb1a_b31f);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^= h >> 16;
    (h >> 8) as f64 / 16_777_216.0 * 2.0 - 1.0
}

/// Smooth value noise in -1 to 1 at `(x, y)` in time slice `t`, channel `k`: corner values
/// mixed with smoothstep, then the two time slices either side mixed the same way.
fn noise(x: f64, y: f64, t: f64, k: i32) -> f64 {
    let smooth = |f: f64| f * f * (3.0 - 2.0 * f);
    let (x0, y0, t0) = (x.floor(), y.floor(), t.floor());
    let (fx, fy, ft) = (smooth(x - x0), smooth(y - y0), smooth(t - t0));
    let (ix, iy, it) = (x0 as i32, y0 as i32, t0 as i32);
    let slice = |s: i32| {
        let c = |dx: i32, dy: i32| noise_hash(ix + dx, iy + dy, s * 2 + k);
        let top = c(0, 0) + (c(1, 0) - c(0, 0)) * fx;
        let bottom = c(0, 1) + (c(1, 1) - c(0, 1)) * fx;
        top + (bottom - top) * fy
    };
    let a = slice(it);
    a + (slice(it + 1) - a) * ft
}

/// One particle's acceleration at `p` moving at `v` at scene time `time`: gravity, wind, fields
/// and turbulence (drag is applied apart, as exponential decay).
fn acceleration(
    e: &Emitter,
    sim: &Simulation,
    around: &Surroundings,
    p: (f64, f64),
    time: f64,
) -> (f64, f64) {
    let mut a = e.gravity;
    a.0 += sim.wind * around.wind.1 * around.wind.0;
    for f in sim.fields.iter().flatten() {
        let (Field::Attractor {
            at,
            strength,
            radius,
        }
        | Field::Vortex {
            at,
            strength,
            radius,
        }) = *f;
        let (dx, dy) = (at.0 - p.0, at.1 - p.1);
        let d = (dx * dx + dy * dy).sqrt();
        if d <= 1e-9 || d >= radius {
            continue;
        }
        let k = strength * (1.0 - d / radius) / d;
        match f {
            Field::Attractor { .. } => a = (a.0 + dx * k, a.1 + dy * k),
            // Across the line to the centre: a swirl (positive turns x toward y).
            Field::Vortex { .. } => a = (a.0 - dy * k, a.1 + dx * k),
        }
    }
    let (strength, scale) = sim.turbulence;
    if strength != 0.0 {
        let (x, y) = (p.0 / scale, p.1 / scale);
        a.0 += strength * noise(x, y, time, 0);
        a.1 += strength * noise(x, y, time, 1);
    }
    a
}

/// Moves `q` on by `dt` seconds ending at scene time `time`: velocity decays by drag and gains
/// the acceleration, then the place moves by it (semi-implicit Euler); then a collision pushes it
/// out of any shape within its radius, reflecting its speed into the shape; then it ages.
fn advance(
    e: &Emitter,
    sim: &Simulation,
    around: &Surroundings,
    q: &mut SimParticle,
    dt: f64,
    time: f64,
) {
    let decay = if e.drag > 0.0 {
        math::exp(-e.drag * dt)
    } else {
        1.0
    };
    let a = acceleration(e, sim, around, q.position, time);
    q.velocity = (
        q.velocity.0 * decay + a.0 * dt,
        q.velocity.1 * decay + a.1 * dt,
    );
    q.position = (
        q.position.0 + q.velocity.0 * dt,
        q.position.1 + q.velocity.1 * dt,
    );
    if let (Some(c), Some(distance)) = (sim.collide, around.distance) {
        let d = distance(q.position);
        if d < c.radius {
            // The field's slope by central differences one world unit apart.
            let (x, y) = q.position;
            let g = (
                distance((x + 1.0, y)) - distance((x - 1.0, y)),
                distance((x, y + 1.0)) - distance((x, y - 1.0)),
            );
            let len = (g.0 * g.0 + g.1 * g.1).sqrt();
            if len > 1e-9 {
                let n = (g.0 / len, g.1 / len);
                q.position = (x + n.0 * (c.radius - d), y + n.1 * (c.radius - d));
                let vn = q.velocity.0 * n.0 + q.velocity.1 * n.1;
                if vn < 0.0 {
                    let slide = (q.velocity.0 - vn * n.0, q.velocity.1 - vn * n.1);
                    q.velocity = (
                        slide.0 * (1.0 - c.friction) - c.restitution * vn * n.0,
                        slide.1 * (1.0 - c.friction) - c.restitution * vn * n.1,
                    );
                }
            }
        }
    }
    q.age += dt;
}

/// The CPU reference of one simulated emitter's particles.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Simulator {
    pool: Vec<Option<SimParticle>>,
    /// The scene time it last stepped to; none before its first step.
    time: Option<f64>,
}

impl Simulator {
    pub fn new() -> Simulator {
        Simulator::default()
    }

    /// Its live particles.
    pub fn particles(&self) -> impl Iterator<Item = &SimParticle> {
        self.pool.iter().flatten()
    }

    /// Steps to scene time `time`, `node` mapping the emitter's space to its pass's (used for
    /// births in world space). The first step only starts the clock: a simulation starts
    /// empty. A time not after the last one changes nothing (hitstop holds it); a time more than a
    /// second on starts again (a jump). Then every live particle moves on, those past their life
    /// go, and the births since the last step (birth k at k / rate) take their slots in turn,
    /// each launched from the closed form's keys (slot, generation) and moved on from its birth.
    pub fn step(
        &mut self,
        e: &Emitter,
        sim: &Simulation,
        around: &Surroundings,
        node: Affine,
        time: f64,
    ) {
        let count = sim.count.clamp(1, MAX_SIMULATED) as usize;
        if self.pool.len() != count {
            self.pool = vec![None; count];
        }
        let Some(last) = self.time else {
            self.time = Some(time);
            return;
        };
        if time <= last {
            return;
        }
        if time - last > 1.0 {
            self.pool.iter_mut().for_each(|q| *q = None);
            self.time = Some(time);
            return;
        }
        let dt = time - last;
        for q in self.pool.iter_mut() {
            if let Some(p) = q {
                advance(e, sim, around, p, dt, time);
                if p.age >= p.life {
                    *q = None;
                }
            }
        }
        let first = (last * e.rate).floor() as i64 + 1;
        let newest = (time * e.rate).floor() as i64;
        for k in first..=newest {
            let born_at = k as f64 / e.rate;
            let slot = k.rem_euclid(count as i64) as u32;
            let generation = k.div_euclid(count as i64) as u32;
            let (mut born, mut v0, life) = seeded(e, slot, generation);
            if sim.world_space {
                let [a, b, c, d, ox, oy] = node.m;
                born = (a * born.0 + c * born.1 + ox, b * born.0 + d * born.1 + oy);
                v0 = (a * v0.0 + c * v0.1, b * v0.0 + d * v0.1);
            }
            let mut q = SimParticle {
                position: born,
                velocity: v0,
                age: 0.0,
                life,
                slot,
                generation,
            };
            advance(e, sim, around, &mut q, time - born_at, time);
            self.pool[slot as usize] = (q.age < q.life).then_some(q);
        }
        self.time = Some(time);
    }
}
