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
//!
//! Sub-emitters (`DECISIONS.md`, "3c step 3, sub-emitters"): a burst emitter's particles are
//! born in bursts of [`Burst::count`] where its parent emitter's are born or die. [`plan`] lays
//! out each level's slots (count × the parent's × enough copies that a slot's lives never
//! overlap), and [`particle_in`] finds the life a slot is in from the root's generations.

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

/// When a parent particle bursts a sub-emitter's children.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    /// Where and when the parent is born.
    Birth,
    /// Where and when the parent dies.
    Death,
}

/// A sub-emitter's burst (`DECISIONS.md`, "3c step 3, sub-emitters"): `count` children for each
/// of its parent emitter's particles, at the trigger. The children start at the parent's place
/// then (plus their own spawn area), with their own velocity plus `inherit_velocity` (0 to 1) of
/// the parent's, and with `inherit_color` their colours multiplied by the parent's colour then.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Burst {
    pub trigger: Trigger,
    /// Children per parent particle, at least 1.
    pub count: u32,
    pub inherit_velocity: f64,
    pub inherit_color: bool,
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
    /// A sub-emitter's burst: its particles come from its parent emitter's (the emitter node it
    /// is a child of), and its own rate is ignored. None for an emitter of its own.
    pub burst: Option<Burst>,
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
            burst: None,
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
        if let Some(b) = self.burst
            && !(b.count >= 1 && unit(b.inherit_velocity))
        {
            return Err("a burst needs at least 1 child and an inherited velocity of 0 to 1".into());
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

/// One emitter's place in a chain of sub-emitters (`DECISIONS.md`, "3c step 3, sub-emitters"),
/// worked out once on the CPU and handed to the shader in its row, so the GPU never decides it
/// differently.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    /// Its slots: a rate emitter's own; a burst's count × its parent's slots × its copies.
    pub slots: u32,
    /// How many of its parent's events in turn one slot covers (1 for a rate emitter): enough
    /// that a slot's lives never overlap.
    pub copies: u32,
    /// The least time between one slot's successive births.
    pub spacing: f64,
    /// Its shortest and longest life.
    pub life_min: f64,
    pub life_max: f64,
}

/// The levels of `chain` (the drawn emitter, then its ancestors, nearest first, the last a rate
/// emitter and the others bursts), in the same order; an error for a broken chain, more than
/// [`MAX_DEPTH`] bursts, or more than [`MAX_PARTICLES`] slots at any level.
pub fn plan(chain: &[Emitter]) -> Result<Vec<Level>, String> {
    let Some((root, bursts)) = chain.split_last() else {
        return Err("an empty chain of emitters".into());
    };
    if root.burst.is_some() {
        return Err("a burst emitter needs a parent emitter".into());
    }
    if bursts.len() > MAX_DEPTH {
        return Err(format!(
            "sub-emitters nest at most {MAX_DEPTH} deep, not {}",
            bursts.len()
        ));
    }
    let lives = |e: &Emitter| (e.life * (1.0 - e.life_spread), e.life * (1.0 + e.life_spread));
    let (life_min, life_max) = lives(root);
    let slots = root.slots();
    let mut levels = vec![Level {
        slots,
        copies: 1,
        spacing: slots as f64 / root.rate,
        life_min,
        life_max,
    }];
    for e in bursts.iter().rev() {
        let Some(b) = e.burst else {
            return Err("every emitter below the first in a chain must be a burst".into());
        };
        let parent = *levels.last().unwrap();
        let (life_min, life_max) = lives(e);
        // A death can come as much as the parent's spread of lives sooner after the one before.
        let jitter = match b.trigger {
            Trigger::Birth => 0.0,
            Trigger::Death => parent.life_max - parent.life_min,
        };
        let copies = ((life_max + jitter) / parent.spacing).ceil().max(1.0);
        let slots = b.count as f64 * parent.slots as f64 * copies;
        if slots > MAX_PARTICLES as f64 {
            return Err(format!(
                "a sub-emitter needs {slots} slots, over the {MAX_PARTICLES} cap"
            ));
        }
        levels.push(Level {
            slots: slots as u32,
            copies: copies as u32,
            spacing: copies * parent.spacing - jitter,
            life_min,
            life_max,
        });
    }
    levels.reverse();
    Ok(levels)
}

/// One life of a slot: when it began, the keys of its randomness, how long it lasts, and what
/// its parent gave it (none for a rate emitter's).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Life {
    birth: f64,
    slot: u32,
    occurrence: i64,
    life: f64,
    /// Where its parent was, its parent's velocity × the inherited share, and the colour it
    /// multiplies by.
    from: Option<Inherited>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Inherited {
    place: (f64, f64),
    velocity: (f64, f64),
    color: Option<Color>,
}

/// Slot `slot`'s life number `occurrence` of `chain[0]`, given `levels` (from [`plan`]).
fn life_of(chain: &[Emitter], levels: &[Level], slot: u32, occurrence: i64) -> Life {
    let e = &chain[0];
    // Lives before the first wrap into u32; the hash only needs them distinct.
    let r0 = random(e.seed, slot, occurrence as u32, 0);
    let life = e.life * (1.0 + e.life_spread * (2.0 * r0 - 1.0));
    let Some(b) = e.burst else {
        let first = slot as f64 / e.rate;
        let period = levels[0].slots as f64 / e.rate;
        return Life {
            birth: first + occurrence as f64 * period,
            slot,
            occurrence,
            life,
            from: None,
        };
    };
    // Its slot: a child of parent slot s, covering the parent's lives c, c + copies, ...
    let parent_slots = levels[1].slots;
    let rest = slot / b.count;
    let (s, c) = (rest % parent_slots, rest / parent_slots);
    let m = c as i64 + occurrence * levels[0].copies as i64;
    let parent = life_of(&chain[1..], &levels[1..], s, m);
    let age = match b.trigger {
        Trigger::Birth => 0.0,
        Trigger::Death => parent.life,
    };
    let then = state(&chain[1], &parent, age);
    let v = b.inherit_velocity;
    Life {
        birth: parent.birth + age,
        slot,
        occurrence,
        life,
        from: Some(Inherited {
            place: then.position,
            velocity: (then.velocity.0 * v, then.velocity.1 * v),
            color: b.inherit_color.then_some(then.color),
        }),
    }
}

/// `e`'s particle in life `l`, `age` seconds into it (0 to its life).
fn state(e: &Emitter, l: &Life, age: f64) -> Particle {
    let r = |k| random(e.seed, l.slot, l.occurrence as u32, k);
    let s = age / l.life;
    // Where it's born: in its spawn area, around its parent's place for a burst.
    let mut born = match e.spawn {
        Spawn::Point => (0.0, 0.0),
        Spawn::Line { length } => ((r(1) - 0.5) * length, 0.0),
        Spawn::Box { size } => ((r(1) - 0.5) * size.0, (r(2) - 0.5) * size.1),
    };
    // Its initial velocity: turned by up to the spread, its speed varied, plus its share of its
    // parent's.
    let turn = e.spread * (2.0 * r(3) - 1.0);
    let speed = 1.0 + e.speed_spread * (2.0 * r(4) - 1.0);
    let (c, sn) = (math::cos(turn), math::sin(turn));
    let (vx, vy) = e.velocity;
    let mut v0 = ((vx * c - vy * sn) * speed, (vx * sn + vy * c) * speed);
    if let Some(from) = l.from {
        born = (from.place.0 + born.0, from.place.1 + born.1);
        v0 = (v0.0 + from.velocity.0, v0.1 + from.velocity.1);
    }
    // Drag as exponential decay: F is how far a unit initial velocity carries, G a unit gravity.
    let k = e.drag;
    let (f, g_of) = if k > 0.0 {
        let f = (1.0 - math::exp(-k * age)) / k;
        (f, (age - f) / k)
    } else {
        (age, 0.5 * age * age)
    };
    let decay = if k > 0.0 { math::exp(-k * age) } else { 1.0 };
    let (gx, gy) = e.gravity;
    let mut position = (born.0 + v0.0 * f + gx * g_of, born.1 + v0.1 * f + gy * g_of);
    let velocity = (v0.0 * decay + gx * f, v0.1 * decay + gy * f);
    // The wobble, across the initial direction (across x when still).
    let (amp, freq) = e.wobble;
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
    let size = e.size.0 + (e.size.1 - e.size.0) * s;
    let (a, b) = e.color;
    let mix = |x: f32, y: f32| x + (y - x) * s as f32;
    let mut color = Color {
        r: mix(a.r, b.r),
        g: mix(a.g, b.g),
        b: mix(a.b, b.b),
        a: mix(a.a, b.a),
    };
    if let Some(Inherited { color: Some(t), .. }) = l.from {
        color = Color {
            r: color.r * t.r,
            g: color.g * t.g,
            b: color.b * t.b,
            a: color.a * t.a,
        };
    }
    Particle {
        position,
        velocity,
        life: s,
        size,
        color,
    }
}

/// How many lives back from the newest a search may step (the shader's loop bound too). Each
/// death trigger delays a child by up to its parent's longest life, which is at most its
/// parent's spacing, and so at most one step back (a step is the product of every level's
/// copies root periods). So a chain needs at most one step per level plus one; this allows one
/// more. A rate emitter's search stops at the first.
pub const LIFE_SEARCH: u32 = MAX_DEPTH as u32 + 2;

/// Slot `slot`'s particle of `chain[0]` at scene time `time` (`chain` as [`plan`] takes it, with
/// its `levels`), or none while the slot is between lives.
pub fn particle_in(
    chain: &[Emitter],
    levels: &[Level],
    slot: u32,
    time: f64,
) -> Option<Particle> {
    if slot >= levels[0].slots {
        return None;
    }
    // The root's slot, and the residue its generations take: root generation residue +
    // modulus × n is this slot's life n.
    let (mut s, mut residue, mut modulus) = (slot, 0i64, 1i64);
    for (i, e) in chain.iter().enumerate().take(chain.len() - 1) {
        let b = e.burst.expect("a planned chain");
        let rest = s / b.count;
        let parent_slots = levels[i + 1].slots;
        let c = (rest / parent_slots) as i64;
        s = rest % parent_slots;
        // Life g here is the parent's life c + copies × g.
        residue = c + levels[i].copies as i64 * residue;
        modulus *= levels[i].copies as i64;
    }
    let root = chain.last().unwrap();
    let period = levels.last().unwrap().slots as f64 / root.rate;
    let first = s as f64 / root.rate;
    let newest = ((time - first) / period).floor();
    if newest.is_nan() {
        return None;
    }
    // The newest life that could be born by `time`, then back until one is.
    let mut n = (newest as i64 - residue).div_euclid(modulus);
    for _ in 0..LIFE_SEARCH {
        let l = life_of(chain, levels, slot, n);
        let age = time - l.birth;
        if age >= 0.0 {
            return (age < l.life).then(|| state(&chain[0], &l, age));
        }
        n -= 1;
    }
    None
}

/// Slot `slot`'s particle at scene time `time`, or none while the slot is between lives: an
/// emitter of its own (a burst emitter on its own draws nothing).
pub fn particle_at(emitter: &Emitter, slot: u32, time: f64) -> Option<Particle> {
    let chain = [*emitter];
    let levels = plan(&chain).ok()?;
    particle_in(&chain, &levels, slot, time)
}

