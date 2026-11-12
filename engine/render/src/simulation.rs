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
            // The scene's field is in the pass's space: so must its particles be.
            if !self.world_space {
                return Err("a simulation collides with the scene only in world space".into());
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

/// Texels a row of the simulation state texture holds: two a particle, so 2,048 particles a row.
/// A row is 64 KiB, a multiple of the 256 bytes a buffer-to-texture copy's rows need.
pub const STATE_WIDTH: u32 = 4096;

/// Particles a state row holds.
pub const PER_ROW: u32 = STATE_WIDTH / 2;

/// Bytes of one simulation's step parameters (a uniform block, at a 256-byte dynamic offset).
pub const PARAMS_BYTES: usize = 256;

/// State rows a simulation of `count` takes.
pub fn rows_for(count: u32) -> u32 {
    count.div_ceil(PER_ROW).max(1)
}

/// One simulated node's step on the GPU: what the compute shader needs, worked out on the CPU
/// in f64 so long sessions don't lose the births' arithmetic.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuStep {
    /// Seconds since its last step (0 on its first, when it only starts).
    pub dt: f64,
    /// Whether to empty it first (its first step, or a jump).
    pub clear: bool,
    /// The newest birth by now, `newest`, as `newest / count` and `newest % count`, its age now,
    /// and how many births came since the last step (at most count + 1).
    pub newest_generation: u32,
    pub newest_slot: u32,
    pub newest_age: f64,
    pub births: u32,
    /// The scene time now (turbulence's clock).
    pub time: f64,
}

/// The step from `last` (none on a first step) to `time` for emitter `e`'s simulation `sim`, by
/// [`Simulator::step`]'s rules; none when nothing moves (hitstop).
pub fn gpu_step(e: &Emitter, sim: &Simulation, last: Option<f64>, time: f64) -> Option<GpuStep> {
    let count = sim.count.clamp(1, MAX_SIMULATED) as i64;
    let newest = (time * e.rate).floor() as i64;
    let start = GpuStep {
        dt: 0.0,
        clear: true,
        newest_generation: newest.div_euclid(count) as u32,
        newest_slot: newest.rem_euclid(count) as u32,
        newest_age: time - newest as f64 / e.rate,
        births: 0,
        time,
    };
    let Some(last) = last else {
        return Some(start);
    };
    if time <= last {
        return None;
    }
    if time - last > 1.0 {
        return Some(start);
    }
    let first = (last * e.rate).floor() as i64 + 1;
    Some(GpuStep {
        dt: time - last,
        clear: false,
        births: (newest - first + 1).clamp(0, count + 1) as u32,
        ..start
    })
}

/// The step's uniform block for the compute shader (`SIM_SHADER`'s `SimParams`).
pub fn gpu_params(
    e: &Emitter,
    sim: &Simulation,
    step: &GpuStep,
    node: Affine,
    wind: (f64, f64),
    base_row: u32,
    field: Option<&FieldPlace>,
) -> [u8; PARAMS_BYTES] {
    let (kind, sx, sy) = match e.spawn {
        crate::particles::Spawn::Point => (0.0, 0.0, 0.0),
        crate::particles::Spawn::Line { length } => (1.0, length, 0.0),
        crate::particles::Spawn::Box { size } => (2.0, size.0, size.1),
    };
    let collide = sim.collide;
    let m = node.m;
    let mut floats = vec![
        step.dt,
        step.newest_age,
        e.rate,
        e.life,
        e.life_spread,
        e.spread,
        e.speed_spread,
        e.drag,
        e.velocity.0,
        e.velocity.1,
        e.gravity.0,
        e.gravity.1,
        kind,
        sx,
        sy,
        f64::from(u8::from(sim.world_space)),
        m[0],
        m[1],
        m[2],
        m[3],
        m[4],
        m[5],
        sim.wind * wind.1 * wind.0,
        0.0,
        sim.turbulence.0,
        sim.turbulence.1,
        // The noise's clock, kept small so f32 keeps its fraction.
        step.time.rem_euclid(4096.0),
        collide.map_or(0.0, |c| c.radius),
        collide.map_or(0.0, |c| c.restitution),
        collide.map_or(0.0, |c| c.friction),
        f64::from(u8::from(collide.is_some() && field.is_some())),
        0.0,
    ];
    let mut kinds = 0u32;
    for (i, field) in sim.fields.iter().enumerate() {
        let (k, place, strength, radius) = match field {
            None => (0, (0.0, 0.0), 0.0, 1.0),
            Some(Field::Attractor {
                at,
                strength,
                radius,
            }) => (1, *at, *strength, *radius),
            Some(Field::Vortex {
                at,
                strength,
                radius,
            }) => (2, *at, *strength, *radius),
        };
        kinds |= k << (2 * i);
        floats.extend([place.0, place.1, strength, radius]);
    }
    // The field's place: its top-left corner in the pass, texels a world unit and its texel.
    floats.extend(field.map_or([0.0; 4], |f| {
        [f.origin.0, f.origin.1, 1.0 / f.texel, f.texel]
    }));
    let words = [
        e.seed,
        sim.count.clamp(1, MAX_SIMULATED),
        step.newest_slot,
        step.births,
        step.newest_generation,
        base_row,
        u32::from(step.clear),
        kinds,
        field.map_or(0, |f| f.size.0),
        field.map_or(0, |f| f.size.1),
        0,
        0,
    ];
    let mut out = [0u8; PARAMS_BYTES];
    let bytes = floats
        .iter()
        .flat_map(|v| (*v as f32).to_le_bytes())
        .chain(words.iter().flat_map(|w| w.to_le_bytes()));
    for (o, b) in out.iter_mut().zip(bytes) {
        *o = b;
    }
    out
}

/// The compute shader: one invocation a pool slot, following [`Simulator::step`] (turbulence and
/// its hash as `noise` and `noise_hash`; the launch as the closed form's). The state buffer holds
/// two vec4s a particle at its row: place and velocity, then age, life and its generation's
/// bits; life 0 is empty. Collision reads GI's distance field for the emitter's group.
pub const SIM_SHADER: &str = r#"
struct SimParams {
    a: vec4<f32>,       // dt, newest age, rate, life
    b: vec4<f32>,       // life spread, spread, speed spread, drag
    c: vec4<f32>,       // velocity, gravity
    d: vec4<f32>,       // spawn kind, spawn size, world space
    linear: vec4<f32>,  // the node's linear part
    e: vec4<f32>,       // the node's offset, wind force
    turb: vec4<f32>,    // turbulence strength and scale, noise clock, collide radius
    coll: vec4<f32>,    // restitution, friction, collide on
    fields: array<vec4<f32>, 4>, // place, strength, radius
    field: vec4<f32>,   // the distance field's corner, texels a world unit, its texel
    ints: vec4<u32>,    // seed, count, newest slot, births
    ints2: vec4<u32>,   // newest generation, base row, clear, field kinds
    field_size: vec4<u32>, // the distance field's size in texels
};

@group(0) @binding(0) var<uniform> p: SimParams;
@group(0) @binding(1) var<storage, read_write> state: array<vec4<f32>>;
// GI's signed distance field for the emitter's layer group, in GI texels (last frame's; a 1×1
// stand-in where there's none).
@group(0) @binding(2) var field_tex: texture_2d<f32>;

const STATE_WIDTH: u32 = 4096u;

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

fn noise_hash(x: i32, y: i32, z: i32) -> f32 {
    var h = (bitcast<u32>(x) * 0x8da6b343u) ^ (bitcast<u32>(y) * 0xd8163841u)
        ^ (bitcast<u32>(z) * 0xcb1ab31fu);
    h = h ^ (h >> 16u);
    h = h * 0x7feb352du;
    h = h ^ (h >> 15u);
    h = h * 0x846ca68bu;
    h = h ^ (h >> 16u);
    return f32(h >> 8u) / 16777216.0 * 2.0 - 1.0;
}

fn smooth01(f: f32) -> f32 {
    return f * f * (3.0 - 2.0 * f);
}

fn noise_slice(ix: i32, iy: i32, fx: f32, fy: f32, s: i32) -> f32 {
    let c00 = noise_hash(ix, iy, s);
    let c10 = noise_hash(ix + 1, iy, s);
    let c01 = noise_hash(ix, iy + 1, s);
    let c11 = noise_hash(ix + 1, iy + 1, s);
    let top = c00 + (c10 - c00) * fx;
    let bottom = c01 + (c11 - c01) * fx;
    return top + (bottom - top) * fy;
}

fn noise(x: f32, y: f32, t: f32, k: i32) -> f32 {
    let x0 = floor(x);
    let y0 = floor(y);
    let t0 = floor(t);
    let fx = smooth01(x - x0);
    let fy = smooth01(y - y0);
    let ft = smooth01(t - t0);
    let it = i32(t0);
    let a = noise_slice(i32(x0), i32(y0), fx, fy, it * 2 + k);
    let b = noise_slice(i32(x0), i32(y0), fx, fy, (it + 1) * 2 + k);
    return a + (b - a) * ft;
}

fn acceleration(pos: vec2<f32>) -> vec2<f32> {
    var acc = p.c.zw + vec2(p.e.z, 0.0);
    for (var i = 0u; i < 4u; i++) {
        let kind = (p.ints2.w >> (2u * i)) & 3u;
        if kind == 0u {
            continue;
        }
        let f = p.fields[i];
        let to = f.xy - pos;
        let d = length(to);
        if d <= 1e-6 || d >= f.w {
            continue;
        }
        let k = f.z * (1.0 - d / f.w) / d;
        if kind == 1u {
            acc = acc + to * k;
        } else {
            acc = acc + vec2(-to.y, to.x) * k;
        }
    }
    if p.turb.x != 0.0 {
        let q = pos / p.turb.y;
        acc = acc + p.turb.x * vec2(noise(q.x, q.y, p.turb.z, 0), noise(q.x, q.y, p.turb.z, 1));
    }
    return acc;
}

// The signed distance to the scene's shapes at `pos` in world units, bilinear between GI texel
// centres; a large distance off the field.
fn scene_distance(pos: vec2<f32>) -> f32 {
    let t = (pos - p.field.xy) * p.field.z - vec2(0.5);
    let size = vec2<i32>(p.field_size.xy);
    let base = vec2<i32>(floor(t));
    if any(base < vec2(0)) || any(base + vec2(1) >= size) {
        return 1e9;
    }
    let f = t - floor(t);
    let d00 = textureLoad(field_tex, base, 0).x;
    let d10 = textureLoad(field_tex, base + vec2(1, 0), 0).x;
    let d01 = textureLoad(field_tex, base + vec2(0, 1), 0).x;
    let d11 = textureLoad(field_tex, base + vec2(1, 1), 0).x;
    let d = mix(mix(d00, d10, f.x), mix(d01, d11, f.x), f.y);
    return d * p.field.w;
}

// `crate::simulation` `advance`: velocity by drag and acceleration, place by velocity, then a
// collision: within its radius of a shape it is pushed out along the field's slope (central
// differences a world unit apart), its speed into the shape reversed × restitution and along it
// × (1 − friction).
fn advance(q: vec4<f32>, dt: f32) -> vec4<f32> {
    var decay = 1.0;
    if p.b.w > 0.0 {
        decay = exp(-p.b.w * dt);
    }
    let acc = acceleration(q.xy);
    var v = q.zw * decay + acc * dt;
    var pos = q.xy + v * dt;
    if p.coll.z > 0.5 {
        let radius = p.turb.w;
        let d = scene_distance(pos);
        if d < radius {
            let g = vec2(
                scene_distance(pos + vec2(1.0, 0.0)) - scene_distance(pos - vec2(1.0, 0.0)),
                scene_distance(pos + vec2(0.0, 1.0)) - scene_distance(pos - vec2(0.0, 1.0)),
            );
            let len = length(g);
            if len > 1e-6 && len < 1e8 {
                let n = g / len;
                pos = pos + n * (radius - d);
                let vn = dot(v, n);
                if vn < 0.0 {
                    let slide = v - vn * n;
                    v = slide * (1.0 - p.coll.y) - p.coll.x * vn * n;
                }
            }
        }
    }
    return vec4(pos, v);
}

@compute @workgroup_size(64)
fn step(@builtin(global_invocation_id) id: vec3<u32>) {
    let j = id.x;
    let count = p.ints.y;
    if j >= count {
        return;
    }
    let at = p.ints2.y * STATE_WIDTH + 2u * j;
    var motion = state[at];
    var life = state[at + 1u];
    if p.ints2.z == 1u {
        life = vec4(0.0);
    }
    let dt = p.a.x;
    if life.y > 0.0 && dt > 0.0 {
        motion = advance(motion, dt);
        life.x = life.x + dt;
        if life.x >= life.y {
            life = vec4(0.0);
        }
    }
    // The latest birth since the last step that takes slot j, if any.
    let delta = (p.ints.z + count - j) % count;
    if delta < p.ints.w {
        var generation = p.ints2.x;
        if j > p.ints.z {
            generation = generation - 1u;
        }
        let seed = p.ints.x;
        let age0 = p.a.y + f32(delta) / p.a.z;
        let r0 = particle_random(seed, j, generation, 0u);
        let lifetime = p.a.w * (1.0 + p.b.x * (2.0 * r0 - 1.0));
        var born = vec2(0.0);
        if p.d.x > 1.5 {
            born = vec2(
                (particle_random(seed, j, generation, 1u) - 0.5) * p.d.y,
                (particle_random(seed, j, generation, 2u) - 0.5) * p.d.z,
            );
        } else if p.d.x > 0.5 {
            born = vec2((particle_random(seed, j, generation, 1u) - 0.5) * p.d.y, 0.0);
        }
        let turn = p.b.y * (2.0 * particle_random(seed, j, generation, 3u) - 1.0);
        let speed = 1.0 + p.b.z * (2.0 * particle_random(seed, j, generation, 4u) - 1.0);
        let c = cos(turn);
        let s = sin(turn);
        var v0 = vec2(p.c.x * c - p.c.y * s, p.c.x * s + p.c.y * c) * speed;
        if p.d.w > 0.5 {
            born = p.linear.xy * born.x + p.linear.zw * born.y + p.e.xy;
            v0 = p.linear.xy * v0.x + p.linear.zw * v0.y;
        }
        motion = advance(vec4(born, v0), age0);
        life = vec4(age0, lifetime, bitcast<f32>(generation), 0.0);
        if life.x >= life.y {
            life = vec4(0.0);
        }
    }
    state[at] = motion;
    state[at + 1u] = life;
}
"#;

/// Where a simulated emitter's particles are, for drawing ([`crate::scene::DrawItem::sim`]):
/// its first state row, its pool and whether they are in its pass's space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimDraw {
    pub row: u32,
    pub count: u32,
    pub world_space: bool,
}

/// One simulated node's place in the state: its rows, pool and clock, and the frame it was last
/// drawn in.
#[derive(Clone, Copy, Debug)]
struct Slot {
    node: crate::scene::NodeId,
    row: u32,
    rows: u32,
    count: u32,
    last: Option<f64>,
    seen: u64,
}

/// The renderer's compute particles (`DECISIONS.md`, "3c step 8, compute particles on native"):
/// a storage buffer of every simulated node's state, each at its own rows, kept across frames;
/// a texture mirroring it for the particle vertex shader to read (a 1×1 stand-in when nothing is
/// simulated, so every backend binds one); and the compute pipeline that steps them.
pub struct SimGpu {
    texture: wgpu::Texture,
    /// The texture's view, for the particle rows' bind group.
    pub view: wgpu::TextureView,
    /// Rows the buffer and texture hold (0 for the stand-in).
    rows: u32,
    buffer: Option<wgpu::Buffer>,
    params: Option<(wgpu::Buffer, usize)>,
    /// A 1×1 stand-in for the distance field where an emitter has none.
    no_field: Option<wgpu::TextureView>,
    pipeline: Option<(wgpu::ComputePipeline, wgpu::BindGroupLayout)>,
    slots: Vec<Slot>,
    frame: u64,
    /// Changes whenever the texture does, so the particle rows' bind group is made again.
    pub version: u64,
}

fn state_texture(gpu: &crate::gpu::Gpu, size: (u32, u32)) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("simulated particles"),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

/// Bytes of one state row.
const ROW_BYTES: u64 = STATE_WIDTH as u64 * 16;

impl SimGpu {
    pub fn new(gpu: &crate::gpu::Gpu) -> SimGpu {
        let texture = state_texture(gpu, (1, 1));
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        SimGpu {
            texture,
            view,
            rows: 0,
            buffer: None,
            params: None,
            no_field: None,
            pipeline: None,
            slots: Vec::new(),
            frame: 0,
            version: 1,
        }
    }

    /// Steps every simulated emitter in `frame` once (each by its own clock) and gives back a
    /// copy marked for drawing ([`crate::scene::DrawItem::sim`]), with the bursts under them
    /// left out; none when nothing is simulated or the device has no compute (it then draws in
    /// closed form). A burst emitter, or one that fails its checks, stays closed form. A node
    /// not drawn this frame gives its rows up.
    pub fn step(
        &mut self,
        gpu: &crate::gpu::Gpu,
        frame: &crate::scene::Frame,
        fields: &[FieldSource],
    ) -> Option<crate::scene::Frame> {
        use crate::scene::Visual;
        let simulated = |e: &Emitter| {
            e.burst.is_none() && e.simulate.is_some_and(|s| s.check().is_ok()) && e.check().is_ok()
        };
        let any = |items: &[crate::scene::DrawItem]| {
            items
                .iter()
                .any(|i| matches!(i.visual, Visual::Particles(e) if simulated(&e)))
        };
        if !(any(&frame.world.items) || any(&frame.screen.items)) {
            self.slots.clear();
            return None;
        }
        if !gpu.capabilities().compute {
            return None;
        }
        self.frame += 1;
        let mut frame = frame.clone();
        let wind = (frame.world.wind.strength, frame.world.wind.lean);
        // Each job: its slot index and its step's parameters.
        let mut jobs: Vec<(usize, [u8; PARAMS_BYTES], Option<usize>)> = Vec::new();
        for pass in [&mut frame.world, &mut frame.screen] {
            for item in pass.items.iter_mut() {
                let Visual::Particles(e) = item.visual else {
                    continue;
                };
                if !simulated(&e) {
                    continue;
                }
                let sim = e.simulate.expect("checked");
                let count = sim.count;
                let rows = rows_for(count);
                let index = match self.slots.iter().position(|s| s.node == item.node) {
                    Some(i) if self.slots[i].count == count => i,
                    found => {
                        if let Some(i) = found {
                            self.slots.remove(i);
                        }
                        let row = self.free_row(rows);
                        self.slots.push(Slot {
                            node: item.node,
                            row,
                            rows,
                            count,
                            last: None,
                            seen: 0,
                        });
                        self.slots.len() - 1
                    }
                };
                let slot = &mut self.slots[index];
                slot.seen = self.frame;
                if let Some(step) = gpu_step(&e, &sim, slot.last, item.time) {
                    // Its layer group's distance field, if GI has one (last frame's).
                    let field = fields.iter().position(|f| f.layers.contains(&item.layer));
                    let place = field.map(|f| &fields[f].place);
                    let params = gpu_params(&e, &sim, &step, item.transform, wind, slot.row, place);
                    slot.last = Some(item.time);
                    jobs.push((index, params, field));
                }
                item.sim = Some(SimDraw {
                    row: slot.row,
                    count,
                    world_space: sim.world_space,
                });
            }
            // A burst under a simulated emitter: its parent's lives aren't closed form here.
            pass.items.retain(|i| match i.visual {
                Visual::Particles(e) if e.burst.is_some() => {
                    !i.ancestors.first().is_some_and(simulated)
                }
                _ => true,
            });
        }
        let frame_now = self.frame;
        self.slots.retain(|s| s.seen == frame_now);
        self.grow(gpu);
        self.dispatch(gpu, &jobs, fields);
        Some(frame)
    }

    /// The first row of a gap `rows` long between the kept slots (or after the last).
    fn free_row(&self, rows: u32) -> u32 {
        let mut taken: Vec<(u32, u32)> = self.slots.iter().map(|s| (s.row, s.rows)).collect();
        taken.sort_unstable();
        let mut at = 0;
        for (row, n) in taken {
            if row >= at + rows {
                break;
            }
            at = at.max(row + n);
        }
        at
    }

    /// Grows the buffer and texture to hold every slot (to the next power of two of rows),
    /// keeping the buffer's state.
    fn grow(&mut self, gpu: &crate::gpu::Gpu) {
        let needed = self.slots.iter().map(|s| s.row + s.rows).max().unwrap_or(0);
        if needed <= self.rows {
            return;
        }
        let rows = needed.next_power_of_two();
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("simulated particles"),
            size: rows as u64 * ROW_BYTES,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        if let Some(old) = &self.buffer {
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            encoder.copy_buffer_to_buffer(old, 0, &buffer, 0, self.rows as u64 * ROW_BYTES);
            gpu.queue.submit([encoder.finish()]);
        }
        self.buffer = Some(buffer);
        self.texture = state_texture(gpu, (STATE_WIDTH, rows));
        self.view = self
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        self.rows = rows;
        self.version += 1;
    }

    /// Runs the jobs' steps, then copies every kept slot's rows into the texture.
    fn dispatch(
        &mut self,
        gpu: &crate::gpu::Gpu,
        jobs: &[(usize, [u8; PARAMS_BYTES], Option<usize>)],
        fields: &[FieldSource],
    ) {
        let Some(buffer) = &self.buffer else {
            return;
        };
        let stride =
            (gpu.device.limits().min_uniform_buffer_offset_alignment as usize).max(PARAMS_BYTES);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        if !jobs.is_empty() {
            let (pipeline, layout) = self.pipeline.get_or_insert_with(|| pipeline(gpu));
            let needed = jobs.len() * stride;
            if self.params.as_ref().is_none_or(|(_, have)| *have < needed) {
                let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("simulation steps"),
                    size: needed.next_power_of_two() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.params = Some((buffer, needed.next_power_of_two()));
            }
            let (params, _) = self.params.as_ref().unwrap();
            let mut bytes = vec![0u8; jobs.len() * stride];
            for (k, (_, p, _)) in jobs.iter().enumerate() {
                bytes[k * stride..k * stride + PARAMS_BYTES].copy_from_slice(p);
            }
            gpu.queue.write_buffer(params, 0, &bytes);
            // One bind group a distance field the jobs use, and one with the stand-in.
            let stand_in = self
                .no_field
                .get_or_insert_with(|| {
                    let t = gpu.device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("no distance field"),
                        size: wgpu::Extent3d {
                            width: 1,
                            height: 1,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::R16Float,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    });
                    t.create_view(&wgpu::TextureViewDescriptor::default())
                })
                .clone();
            let bind = |view: &wgpu::TextureView| {
                gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("simulation step"),
                    layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: params,
                                offset: 0,
                                size: std::num::NonZeroU64::new(PARAMS_BYTES as u64),
                            }),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(view),
                        },
                    ],
                })
            };
            let binds: Vec<wgpu::BindGroup> = fields.iter().map(|f| bind(&f.view)).collect();
            let unfielded = bind(&stand_in);
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("simulate particles"),
                timestamp_writes: None,
            });
            pass.set_pipeline(pipeline);
            for (k, (index, _, field)) in jobs.iter().enumerate() {
                let group = field.map_or(&unfielded, |f| &binds[f]);
                pass.set_bind_group(0, group, &[(k * stride) as u32]);
                pass.dispatch_workgroups(self.slots[*index].count.div_ceil(64), 1, 1);
            }
        }
        for s in &self.slots {
            encoder.copy_buffer_to_texture(
                wgpu::TexelCopyBufferInfo {
                    buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: s.row as u64 * ROW_BYTES,
                        bytes_per_row: Some(ROW_BYTES as u32),
                        rows_per_image: Some(s.rows),
                    },
                },
                wgpu::TexelCopyTextureInfo {
                    texture: &self.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: s.row,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::Extent3d {
                    width: STATE_WIDTH,
                    height: s.rows,
                    depth_or_array_layers: 1,
                },
            );
        }
        gpu.queue.submit([encoder.finish()]);
    }
}

/// The compute pipeline and its bind group layout: the step's parameters at a dynamic offset,
/// and the state buffer.
fn pipeline(gpu: &crate::gpu::Gpu) -> (wgpu::ComputePipeline, wgpu::BindGroupLayout) {
    let layout = gpu.bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("simulation step"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: std::num::NonZeroU64::new(PARAMS_BYTES as u64),
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ],
    });
    let module = gpu
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("simulate particles"),
            source: wgpu::ShaderSource::Wgsl(SIM_SHADER.into()),
        });
    let pipeline_layout = gpu
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("simulate particles"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
    let pipeline = gpu
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("simulate particles"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("step"),
            compilation_options: Default::default(),
            cache: None,
        });
    (pipeline, layout)
}

/// Where a GI domain's distance field lies (`crate::gi::internal::Domain`): its top-left corner
/// in its pass, its texel's side in world units, and its size in texels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FieldPlace {
    pub origin: (f64, f64),
    pub texel: f64,
    pub size: (u32, u32),
}

/// A GI distance field a simulation may collide with: the layers of its group, where it lies,
/// and its texture (signed distance in GI texels, `R16Float`).
pub struct FieldSource {
    pub layers: std::ops::RangeInclusive<i32>,
    pub place: FieldPlace,
    pub view: wgpu::TextureView,
}
