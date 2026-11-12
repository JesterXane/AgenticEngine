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
    /// Where and when the parent first hits its plane (`DECISIONS.md`, "3c step 4, collision and
    /// splats"), with the velocity it leaves with: none for a stop. A parent that never hits in
    /// a life bursts nothing then.
    Hit,
}

/// What a particle does when it hits its emitter's plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Response {
    /// It stops there and becomes a splat for the rest of its life.
    Stop,
    /// It bounces once: the speed into the plane reversed × `restitution` (0 to 1), the speed
    /// along it × (1 − `friction`) (0 to 1). Its next hit stops it.
    Bounce { restitution: f64, friction: f64 },
}

/// An emitter's plane (`DECISIONS.md`, "3c step 4, collision and splats"): a line through
/// `point` facing `normal` (any length but 0), in the emitter's space. Particles born on its
/// front stop or bounce where they first meet it; those born behind it never do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Collide {
    pub point: (f64, f64),
    pub normal: (f64, f64),
    pub response: Response,
    /// How much a splat flattens: its length along the plane grows by its impact speed ×
    /// `splat` seconds, its width shrinking to keep its area (at least 0).
    pub splat: f64,
}

impl Collide {
    /// A floor at height `y` (particles above it, at smaller y), stopping them with a splat of
    /// 0.02 s.
    pub fn floor(y: f64) -> Collide {
        Collide {
            point: (0.0, y),
            normal: (0.0, -1.0),
            response: Response::Stop,
            splat: 0.02,
        }
    }

    /// Finite numbers, a normal that isn't 0, fractions 0 to 1 and a splat of at least 0.
    pub fn check(&self) -> Result<(), String> {
        let pair = |v: (f64, f64)| v.0.is_finite() && v.1.is_finite();
        let unit = |v: f64| (0.0..=1.0).contains(&v);
        if !(pair(self.point) && pair(self.normal)) || self.normal == (0.0, 0.0) {
            return Err("a particle plane needs a finite point and a normal that isn't 0".into());
        }
        if !(self.splat.is_finite() && self.splat >= 0.0) {
            return Err(format!("a splat must be at least 0, not {}", self.splat));
        }
        if let Response::Bounce {
            restitution,
            friction,
        } = self.response
            && !(unit(restitution) && unit(friction))
        {
            return Err("a bounce's restitution and friction must be 0 to 1".into());
        }
        Ok(())
    }
}

/// How a stopped particle lies on its plane: `along` the plane (a unit direction, the way it
/// was sliding, or the plane's own when it hit straight on) and `stretch`, its impact speed ×
/// [`Collide::splat`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Splat {
    pub along: (f64, f64),
    pub stretch: f64,
}

impl Splat {
    /// Its length along the plane and width across it for a particle `size` across: the
    /// length grows by the stretch and the width shrinks to keep the area.
    pub fn extent(&self, size: f64) -> (f64, f64) {
        let length = size + self.stretch;
        let width = if length > 0.0 {
            size * size / length
        } else {
            0.0
        };
        (length, width)
    }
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
    /// A plane its particles stop or bounce on (`DECISIONS.md`, "3c step 4, collision and
    /// splats"). None for none.
    pub collide: Option<Collide>,
    /// Draw its particles as a ribbon instead of dots (`DECISIONS.md`, "3c step 5, ribbons,
    /// trails and smears"). None for dots. Another emitter with the same seed and settings
    /// draws the same particles, so it can add the heads.
    pub ribbon: Option<Ribbon>,
    /// A few point lights that follow its particles (`DECISIONS.md`, "3c step 6, fire lights"):
    /// [`fire_lights`]. None for none.
    pub lights: Option<FireLights>,
    /// Emit only once, in this window of scene time (`DECISIONS.md`, "3c step 7, spectacle
    /// presets"; my detail): each slot is born once, at `start + slot / rate`, and the emitter
    /// has `rate × duration` slots. None runs always, as if it had always been running.
    pub window: Option<Window>,
    /// Simulate its particles on the GPU where the device has compute (`DECISIONS.md`, "3c step
    /// 8, compute particles on native"; [`crate::simulation`]); elsewhere, and for a burst, it
    /// draws in closed form with this ignored. None for closed form.
    pub simulate: Option<crate::simulation::Simulation>,
}

/// The most points a particle's trail samples ([`RibbonKind::Trail`]): the shader's loop bound.
pub const MAX_TRAIL_POINTS: u32 = 16;

/// Which ribbon an emitter draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RibbonKind {
    /// Behind each particle, along its own path over the last `seconds` (above 0), sampled at
    /// `points` evenly spaced ages (2 to [`MAX_TRAIL_POINTS`]), reaching back no further than
    /// its birth.
    Trail { seconds: f64, points: u32 },
    /// Through its particles in birth order: a rate emitter's slot to the next born, and a
    /// burst's children in turn, closed into a ring when there are 3 or more.
    Rope,
}

/// How a ribbon's texture runs along it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RibbonTexture {
    /// Once from head to tail (a swipe, a comet): a trail's by its points, a rope's by each
    /// particle's age through its life.
    Stretch,
    /// Repeated every `length` world units (above 0) so it doesn't smear (a rope, a chain): a
    /// trail's by the distance back from its head; a rope's a whole number of times a link, so
    /// its joints meet.
    Tile { length: f64 },
}

/// A ribbon's settings (`DECISIONS.md`, "3c step 5, ribbons, trails and smears").
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ribbon {
    pub kind: RibbonKind,
    /// Its width at the head and at the tail (at least 0).
    pub width: (f64, f64),
    /// How much its colour fades by the tail (0 to 1): the tail's colour × (1 − fade).
    pub fade: f64,
    pub texture: RibbonTexture,
}

impl Ribbon {
    /// Points 2 to [`MAX_TRAIL_POINTS`], seconds and a tile above 0, widths at least 0 and a
    /// fade of 0 to 1, all finite.
    pub fn check(&self) -> Result<(), String> {
        if let RibbonKind::Trail { seconds, points } = self.kind
            && !(seconds.is_finite() && seconds > 0.0 && (2..=MAX_TRAIL_POINTS).contains(&points))
        {
            return Err(format!(
                "a trail needs seconds above 0 and 2 to {MAX_TRAIL_POINTS} points"
            ));
        }
        if let RibbonTexture::Tile { length } = self.texture
            && !(length.is_finite() && length > 0.0)
        {
            return Err("a ribbon's tile length must be above 0".into());
        }
        let (a, b) = self.width;
        if !(a.is_finite() && b.is_finite() && a >= 0.0 && b >= 0.0) {
            return Err("a ribbon's widths must be at least 0".into());
        }
        if !(0.0..=1.0).contains(&self.fade) {
            return Err("a ribbon's fade must be 0 to 1".into());
        }
        Ok(())
    }
}

/// One point of a ribbon, in its emitter's space: its place, width and colour (premultiplied),
/// how far back along the ribbon it is (`f`, 0 at the head to 1 at the tail, which sets its width
/// and fade), and its texture coordinate along the ribbon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RibbonPoint {
    pub position: (f64, f64),
    pub width: f64,
    pub f: f64,
    pub color: Color,
    pub u: f64,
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
            collide: None,
            ribbon: None,
            lights: None,
            window: None,
            simulate: None,
        }
    }

    /// How many slots it has: enough that every particle lives out its life, at most
    /// [`MAX_PARTICLES`].
    pub fn slots(&self) -> u32 {
        if let Some(w) = self.window {
            // Each slot is born once, in the window.
            return ((self.rate * w.duration).ceil().max(1.0) as u32).min(MAX_PARTICLES);
        }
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
            return Err(
                "a burst needs at least 1 child and an inherited velocity of 0 to 1".into(),
            );
        }
        if let Some(c) = self.collide {
            c.check()?;
        }
        if let Some(w) = self.window
            && !(w.start.is_finite() && w.duration.is_finite() && w.duration > 0.0)
        {
            return Err("an emitter's window must be finite and last above 0".into());
        }
        if let Some(s) = self.simulate {
            s.check()?;
        }
        if let Some(l) = self.lights {
            l.check()?;
        }
        if let Some(r) = self.ribbon {
            r.check()?;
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
    /// Once it has stopped on its plane, how it lies there; none before.
    pub splat: Option<Splat>,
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
    let lives = |e: &Emitter| {
        (
            e.life * (1.0 - e.life_spread),
            e.life * (1.0 + e.life_spread),
        )
    };
    let (life_min, life_max) = lives(root);
    let slots = root.slots();
    let mut levels = vec![Level {
        slots,
        copies: 1,
        // A windowed emitter's slots never repeat: its bursts need one copy each.
        spacing: if root.window.is_some() {
            f64::INFINITY
        } else {
            slots as f64 / root.rate
        },
        life_min,
        life_max,
    }];
    for e in bursts.iter().rev() {
        let Some(b) = e.burst else {
            return Err("every emitter below the first in a chain must be a burst".into());
        };
        let parent = *levels.last().unwrap();
        let (life_min, life_max) = lives(e);
        // A death can come as much as the parent's spread of lives sooner after the one before;
        // a hit, anywhere in the parent's life.
        let jitter = match b.trigger {
            Trigger::Birth => 0.0,
            Trigger::Death => parent.life_max - parent.life_min,
            Trigger::Hit => parent.life_max,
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
    /// False for a hit burst's life whose parent never hit then (or whose own parent's life was
    /// absent): the slot is empty for it. Its `birth` is then its parent's, which keeps the
    /// slot's lives in order for the search.
    present: bool,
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
        let first = e.window.map_or(0.0, |w| w.start) + slot as f64 / e.rate;
        let period = levels[0].slots as f64 / e.rate;
        return Life {
            birth: first + occurrence as f64 * period,
            slot,
            occurrence,
            life,
            // A windowed emitter's slot is born once, in its window.
            present: e.window.is_none() || occurrence == 0,
            from: None,
        };
    };
    // Its slot: a child of parent slot s, covering the parent's lives c, c + copies, ...
    let parent_slots = levels[1].slots;
    let rest = slot / b.count;
    let (s, c) = (rest % parent_slots, rest / parent_slots);
    let m = c as i64 + occurrence * levels[0].copies as i64;
    let parent = life_of(&chain[1..], &levels[1..], s, m);
    let (age, present) = match b.trigger {
        Trigger::Birth => (0.0, parent.present),
        Trigger::Death => (parent.life, parent.present),
        Trigger::Hit => match hit_age(&chain[1], &parent).filter(|_| parent.present) {
            Some(t) => (t, true),
            None => (0.0, false),
        },
    };
    let then = state(&chain[1], &parent, age);
    let v = b.inherit_velocity;
    Life {
        birth: parent.birth + age,
        slot,
        occurrence,
        life,
        present,
        from: Some(Inherited {
            place: then.position,
            velocity: (then.velocity.0 * v, then.velocity.1 * v),
            color: b.inherit_color.then_some(then.color),
        }),
    }
}

/// How far behind its plane a particle may be born and still count as on it: a hit burst's
/// children are born on their parent's plane, and rounding (in f32 on the GPU) may put them a
/// hair behind it.
pub const HIT_SLACK: f64 = 1e-3;

/// How many halvings find a hit with drag (`DECISIONS.md`, "3c step 4, collision and
/// splats"), the same on the CPU and in the shader.
pub const HIT_STEPS: u32 = 24;

fn dot(a: (f64, f64), b: (f64, f64)) -> f64 {
    a.0 * b.0 + a.1 * b.1
}

/// The first time `t` in 0 to `horizon` that a distance from a plane, `d0` (at least 0) at the
/// start, moving `a` towards the normal and accelerating `b` along it with drag `k`, reaches 0.
/// Without drag it's the smallest positive root of d0 + a t + b t² / 2; with drag, d's slope
/// a e^(−kt) + b (1 − e^(−kt)) / k changes sign at most once, so the root is bracketed where d
/// falls and found by [`HIT_STEPS`] halvings.
fn first_hit(d0: f64, a: f64, b: f64, k: f64, horizon: f64) -> Option<f64> {
    if d0 <= 0.0 && (a < 0.0 || (a == 0.0 && b < 0.0)) {
        return Some(0.0);
    }
    let t = if k > 0.0 {
        let d = |t: f64| {
            let f = (1.0 - math::exp(-k * t)) / k;
            d0 + a * f + b * (t - f) / k
        };
        // Where the slope turns, if it does.
        let ratio = b / (b - a * k);
        let turn = if ratio > 0.0 && ratio < 1.0 {
            -math::ln(ratio) / k
        } else {
            f64::INFINITY
        };
        let (mut lo, mut hi) = if a < 0.0 {
            (0.0, turn.min(horizon))
        } else if b < 0.0 {
            (if turn.is_finite() { turn } else { 0.0 }, horizon)
        } else {
            return None;
        };
        if lo >= hi || d(hi) > 0.0 {
            return None;
        }
        for _ in 0..HIT_STEPS {
            let mid = 0.5 * (lo + hi);
            if d(mid) > 0.0 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        hi
    } else {
        let half = 0.5 * b;
        if half == 0.0 {
            if a >= 0.0 {
                return None;
            }
            -d0 / a
        } else {
            let disc = a * a - 4.0 * half * d0;
            if disc < 0.0 {
                return None;
            }
            let root = disc.sqrt();
            // The two roots, q / half and d0 / q, without cancelling.
            let q = -0.5 * (a + if a >= 0.0 { root } else { -root });
            let r1 = q / half;
            let r2 = if q != 0.0 { d0 / q } else { -1.0 };
            match (r1 > 0.0, r2 > 0.0) {
                (true, true) => r1.min(r2),
                (true, false) => r1,
                (false, true) => r2,
                (false, false) => return None,
            }
        }
    };
    (t <= horizon).then_some(t)
}

/// Where `e`'s particle in life `l` is born and its initial velocity: in its spawn area,
/// around its parent's place for a burst; turned by up to the spread, its speed varied, plus its
/// share of its parent's.
fn launch(e: &Emitter, l: &Life) -> ((f64, f64), (f64, f64)) {
    let r = |k| random(e.seed, l.slot, l.occurrence as u32, k);
    let mut born = match e.spawn {
        Spawn::Point => (0.0, 0.0),
        Spawn::Line { length } => ((r(1) - 0.5) * length, 0.0),
        Spawn::Box { size } => ((r(1) - 0.5) * size.0, (r(2) - 0.5) * size.1),
    };
    let turn = e.spread * (2.0 * r(3) - 1.0);
    let speed = 1.0 + e.speed_spread * (2.0 * r(4) - 1.0);
    let (c, sn) = (math::cos(turn), math::sin(turn));
    let (vx, vy) = e.velocity;
    let mut v0 = ((vx * c - vy * sn) * speed, (vx * sn + vy * c) * speed);
    if let Some(from) = l.from {
        born = (from.place.0 + born.0, from.place.1 + born.1);
        v0 = (v0.0 + from.velocity.0, v0.1 + from.velocity.1);
    }
    (born, v0)
}

/// Free flight from `start` at `v0` for `age` seconds under `e`'s gravity and drag (drag as
/// exponential decay: F is how far a unit initial velocity carries, G a unit gravity): its
/// place and velocity, without the wobble.
fn motion(e: &Emitter, start: (f64, f64), v0: (f64, f64), age: f64) -> ((f64, f64), (f64, f64)) {
    let k = e.drag;
    let (f, g_of) = if k > 0.0 {
        let f = (1.0 - math::exp(-k * age)) / k;
        (f, (age - f) / k)
    } else {
        (age, 0.5 * age * age)
    };
    let decay = if k > 0.0 { math::exp(-k * age) } else { 1.0 };
    let (gx, gy) = e.gravity;
    (
        (
            start.0 + v0.0 * f + gx * g_of,
            start.1 + v0.1 * f + gy * g_of,
        ),
        (v0.0 * decay + gx * f, v0.1 * decay + gy * f),
    )
}

/// The plane's unit normal.
fn unit_normal(c: &Collide) -> (f64, f64) {
    let len = dot(c.normal, c.normal).sqrt();
    (c.normal.0 / len, c.normal.1 / len)
}

/// `p` moved straight onto the plane.
fn onto(c: &Collide, n: (f64, f64), p: (f64, f64)) -> (f64, f64) {
    let d = dot(n, (p.0 - c.point.0, p.1 - c.point.1));
    (p.0 - n.0 * d, p.1 - n.1 * d)
}

/// The first hit of a flight from `start` at `v0` within `horizon` seconds, if it was born on
/// the plane's front.
fn hit_from(
    e: &Emitter,
    c: &Collide,
    start: (f64, f64),
    v0: (f64, f64),
    horizon: f64,
) -> Option<f64> {
    let n = unit_normal(c);
    let d0 = dot(n, (start.0 - c.point.0, start.1 - c.point.1));
    if d0 < -HIT_SLACK {
        return None;
    }
    first_hit(d0.max(0.0), dot(n, v0), dot(n, e.gravity), e.drag, horizon)
}

/// How far into life `l` `e`'s particle first hits its plane, if it does.
fn hit_age(e: &Emitter, l: &Life) -> Option<f64> {
    let c = e.collide?;
    let (born, v0) = launch(e, l);
    hit_from(e, &c, born, v0, l.life)
}

/// A particle stopped at `p` after hitting at velocity `v`: still, lying along its slide (or
/// the plane, when it hit straight on), stretched by its impact speed.
fn stopped(c: &Collide, n: (f64, f64), p: (f64, f64), v: (f64, f64)) -> Flight {
    let vn = dot(n, v);
    let slide = (v.0 - vn * n.0, v.1 - vn * n.1);
    let len = dot(slide, slide).sqrt();
    let along = if len > 0.0 && len > 1e-4 * dot(v, v).sqrt() {
        (slide.0 / len, slide.1 / len)
    } else {
        (-n.1, n.0)
    };
    Flight {
        position: p,
        velocity: (0.0, 0.0),
        splat: Some(Splat {
            along,
            stretch: dot(v, v).sqrt() * c.splat,
        }),
    }
}

/// Where a particle is and how it moves, and its splat once stopped.
struct Flight {
    position: (f64, f64),
    velocity: (f64, f64),
    splat: Option<Splat>,
}

/// `e`'s particle in life `l` `age` seconds in, after its first hit on its plane, or none
/// before (or with no plane). A stop pins it to the plane; a bounce reflects it, and its next hit
/// stops it. The wobble's sway is left out of the hits and stops at the first.
fn after_hit(e: &Emitter, l: &Life, age: f64) -> Option<Flight> {
    let c = e.collide?;
    let (born, v0) = launch(e, l);
    let t1 = hit_from(e, &c, born, v0, l.life)?;
    if age < t1 {
        return None;
    }
    let n = unit_normal(&c);
    let (p1, v1) = motion(e, born, v0, t1);
    let p1 = onto(&c, n, p1);
    let Response::Bounce {
        restitution,
        friction,
    } = c.response
    else {
        return Some(stopped(&c, n, p1, v1));
    };
    let vn = dot(n, v1);
    let slide = (v1.0 - vn * n.0, v1.1 - vn * n.1);
    let v2 = (
        slide.0 * (1.0 - friction) - restitution * vn * n.0,
        slide.1 * (1.0 - friction) - restitution * vn * n.1,
    );
    let rest = age - t1;
    if let Some(t2) = first_hit(0.0, dot(n, v2), dot(n, e.gravity), e.drag, l.life - t1)
        && rest >= t2
    {
        let (p2, v3) = motion(e, p1, v2, t2);
        return Some(stopped(&c, n, onto(&c, n, p2), v3));
    }
    let (position, velocity) = motion(e, p1, v2, rest);
    Some(Flight {
        position,
        velocity,
        splat: None,
    })
}

/// `e`'s particle in life `l`, `age` seconds into it (0 to its life).
fn state(e: &Emitter, l: &Life, age: f64) -> Particle {
    let s = age / l.life;
    let (position, velocity, splat) = match after_hit(e, l, age) {
        Some(f) => (f.position, f.velocity, f.splat),
        None => {
            let (born, v0) = launch(e, l);
            let (position, velocity) = motion(e, born, v0, age);
            (wobbled(e, l, v0, position, age), velocity, None)
        }
    };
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
        splat,
    }
}

/// `position` plus the wobble's sway, across the initial direction (across x when still).
fn wobbled(e: &Emitter, l: &Life, v0: (f64, f64), position: (f64, f64), age: f64) -> (f64, f64) {
    let (amp, freq) = e.wobble;
    if amp == 0.0 {
        return position;
    }
    let len = (v0.0 * v0.0 + v0.1 * v0.1).sqrt();
    let across = if len > 1e-9 {
        (-v0.1 / len, v0.0 / len)
    } else {
        (0.0, 1.0)
    };
    let phase = std::f64::consts::TAU * random(e.seed, l.slot, l.occurrence as u32, 5);
    let w = amp * math::sin(std::f64::consts::TAU * freq * age + phase);
    (position.0 + across.0 * w, position.1 + across.1 * w)
}

/// How many lives back from the newest a search may step (the shader's loop bound too). Each
/// death or hit trigger delays a child by up to its parent's longest life, which is at most its
/// parent's spacing, and so at most one step back (a step is the product of every level's
/// copies root periods). So a chain needs at most one step per level plus one; this allows one
/// more. A rate emitter's search stops at the first.
pub const LIFE_SEARCH: u32 = MAX_DEPTH as u32 + 2;

/// Slot `slot`'s particle of `chain[0]` at scene time `time` (`chain` as [`plan`] takes it, with
/// its `levels`), or none while the slot is between lives.
pub fn particle_in(chain: &[Emitter], levels: &[Level], slot: u32, time: f64) -> Option<Particle> {
    let (l, age) = find(chain, levels, slot, time)?;
    Some(state(&chain[0], &l, age))
}

/// The life slot `slot` is in at `time`, and how far into it, or none between lives.
fn find(chain: &[Emitter], levels: &[Level], slot: u32, time: f64) -> Option<(Life, f64)> {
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
    let first = root.window.map_or(0.0, |w| w.start) + s as f64 / root.rate;
    let newest = ((time - first) / period).floor();
    if newest.is_nan() {
        return None;
    }
    // The newest life that could be born by `time`, then back until one is.
    let mut n = (newest as i64 - residue).div_euclid(modulus);
    // A windowed root lives only its first generation, which may outlive many periods: start
    // there, not at a later (absent) one.
    if root.window.is_some() {
        n = n.min(0);
    }
    for _ in 0..LIFE_SEARCH {
        let l = life_of(chain, levels, slot, n);
        let age = time - l.birth;
        if age >= 0.0 {
            return (l.present && age < l.life).then_some((l, age));
        }
        n -= 1;
    }
    None
}

/// A ribbon point from `e`'s particle in life `l` at `age`: `f` along the ribbon (0 at its head,
/// 1 at its tail) sets its width and fade.
fn ribbon_point(e: &Emitter, r: &Ribbon, l: &Life, age: f64, f: f64, u: f64) -> RibbonPoint {
    let p = state(e, l, age);
    let keep = (1.0 - r.fade * f) as f32;
    RibbonPoint {
        position: p.position,
        width: r.width.0 + (r.width.1 - r.width.0) * f,
        f,
        color: Color {
            r: p.color.r * keep,
            g: p.color.g * keep,
            b: p.color.b * keep,
            a: p.color.a * keep,
        },
        u,
    }
}

/// How many quads one slot of `emitter` draws: a trail's points − 1, else 1 (a dot or a rope
/// link).
pub fn quads_per_slot(emitter: &Emitter) -> u32 {
    match emitter.ribbon.map(|r| r.kind) {
        Some(RibbonKind::Trail { points, .. }) => points.saturating_sub(1).max(1),
        _ => 1,
    }
}

/// Slot `slot`'s piece of `chain[0]`'s ribbon at `time` (`DECISIONS.md`, "3c step 5, ribbons,
/// trails and smears"), or none (no ribbon, or between lives, or a rope link with no next):
///
/// - **A trail:** its points, head first, at ages `age − k × seconds / (points − 1)`, none
///   before its birth; `f` is k / (points − 1); stretched, u is f; tiled, the distance back
///   from the head over the tile length.
/// - **A rope:** the link from this slot's particle to the next born (a rate emitter's next
///   slot, the next generation's first after the last; a burst's next child of the same burst,
///   the last joined to the first when there are 3 or more), the older first. `f` is each
///   end's age through its life; stretched, u is f; tiled, 0 at the older end and a whole number
///   of repeats, the nearest to the link's length over the tile length and at least 1, at the
///   other.
pub fn ribbon_in(
    chain: &[Emitter],
    levels: &[Level],
    slot: u32,
    time: f64,
) -> Option<Vec<RibbonPoint>> {
    let e = &chain[0];
    let r = e.ribbon?;
    let (l, age) = find(chain, levels, slot, time)?;
    match r.kind {
        RibbonKind::Trail { seconds, points } => {
            let last = (points - 1) as f64;
            let mut out: Vec<RibbonPoint> = Vec::with_capacity(points as usize);
            let mut along = 0.0;
            for k in 0..points {
                let f = k as f64 / last;
                let at = (age - seconds * f).max(0.0);
                let mut p = ribbon_point(e, &r, &l, at, f, f);
                if let RibbonTexture::Tile { length } = r.texture {
                    if let Some(prev) = out.last() {
                        let (dx, dy) = (
                            p.position.0 - prev.position.0,
                            p.position.1 - prev.position.1,
                        );
                        along += (dx * dx + dy * dy).sqrt();
                    }
                    p.u = along / length;
                }
                out.push(p);
            }
            Some(out)
        }
        RibbonKind::Rope => {
            let (next, occurrence) = match e.burst {
                None => {
                    if slot + 1 < levels[0].slots {
                        (slot + 1, l.occurrence)
                    } else {
                        (0, l.occurrence + 1)
                    }
                }
                Some(b) => {
                    let (group, child) = (slot / b.count, slot % b.count);
                    if child + 1 < b.count {
                        (slot + 1, l.occurrence)
                    } else if b.count >= 3 {
                        (group * b.count, l.occurrence)
                    } else {
                        return None;
                    }
                }
            };
            let (m, next_age) = find(chain, levels, next, time)?;
            if m.occurrence != occurrence {
                return None;
            }
            let (fa, fb) = (age / l.life, next_age / m.life);
            let mut ends = [
                ribbon_point(e, &r, &l, age, fa, fa),
                ribbon_point(e, &r, &m, next_age, fb, fb),
            ];
            if let RibbonTexture::Tile { length } = r.texture {
                let (a, b) = (ends[0].position, ends[1].position);
                let span = ((b.0 - a.0) * (b.0 - a.0) + (b.1 - a.1) * (b.1 - a.1)).sqrt();
                ends[0].u = 0.0;
                ends[1].u = (span / length + 0.5).floor().max(1.0);
            }
            Some(ends.to_vec())
        }
    }
}

/// Slot `slot`'s particle at scene time `time`, or none while the slot is between lives: an
/// emitter of its own (a burst emitter on its own draws nothing).
pub fn particle_at(emitter: &Emitter, slot: u32, time: f64) -> Option<Particle> {
    let chain = [*emitter];
    let levels = plan(&chain).ok()?;
    particle_in(&chain, &levels, slot, time)
}

/// The most lights an emitter's fire gives ([`FireLights::count`]).
pub const MAX_FIRE_LIGHTS: u32 = 4;

/// An emitter's fire lights (`DECISIONS.md`, "3c step 6, fire lights"): `count` (1 to
/// [`MAX_FIRE_LIGHTS`]) point lights following its particles, each `strength` (at least 0) × the
/// glow it stands for, reaching `radius` world units (above 0). They light directly (crisp,
/// normal-mapped); GI takes the fire's glow from its particles, not from these.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FireLights {
    pub count: u32,
    pub strength: f64,
    pub radius: f64,
}

impl FireLights {
    pub fn check(&self) -> Result<(), String> {
        if !(1..=MAX_FIRE_LIGHTS).contains(&self.count) {
            return Err(format!(
                "a fire gives 1 to {MAX_FIRE_LIGHTS} lights, not {}",
                self.count
            ));
        }
        if !(self.strength.is_finite() && self.strength >= 0.0) {
            return Err("a fire light's strength must be at least 0".into());
        }
        if !(self.radius.is_finite() && self.radius > 0.0) {
            return Err("a fire light's radius must be above 0".into());
        }
        Ok(())
    }
}

/// One fire light, in its emitter's space: where it is and its colour (linear; its brightness).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FireLight {
    pub position: (f64, f64),
    pub color: Color,
}

/// `chain[0]`'s fire lights at `time` (`chain` and `levels` as [`particle_in`] takes them), none
/// without [`Emitter::lights`] or live particles. Its live particles, ordered along the axis they
/// spread most on (ties by slot), are split into `count` runs of as near equal size as can be
/// (fewer when there are fewer particles); each run's light sits at its particles' centre
/// weighted by their glow (their colour's luminance), with their colours summed × the
/// strength. Their flicker is the fire's own: births, deaths and motion.
pub fn fire_lights(chain: &[Emitter], levels: &[Level], time: f64) -> Vec<FireLight> {
    let Some(settings) = chain[0].lights else {
        return Vec::new();
    };
    let mut live: Vec<Particle> = (0..levels[0].slots)
        .filter_map(|slot| particle_in(chain, levels, slot, time))
        .collect();
    if live.is_empty() {
        return Vec::new();
    }
    let weight = |p: &Particle| {
        let c = p.color;
        (0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b).max(0.0) as f64
    };
    // The axis they spread most on.
    let n = live.len() as f64;
    let mean = live.iter().fold((0.0, 0.0), |(x, y), p| {
        (x + p.position.0 / n, y + p.position.1 / n)
    });
    let spread = live.iter().fold((0.0, 0.0), |(x, y), p| {
        let (dx, dy) = (p.position.0 - mean.0, p.position.1 - mean.1);
        (x + dx * dx, y + dy * dy)
    });
    let along = |p: &Particle| {
        if spread.0 >= spread.1 {
            p.position.0
        } else {
            p.position.1
        }
    };
    live.sort_by(|a, b| along(a).total_cmp(&along(b)));
    let runs = (settings.count as usize).min(live.len());
    let mut lights = Vec::with_capacity(runs);
    let mut start = 0;
    for k in 0..runs {
        // As near equal as can be: the first `live % runs` runs take one more.
        let size = live.len() / runs + usize::from(k < live.len() % runs);
        let run = &live[start..start + size];
        start += size;
        let total: f64 = run.iter().map(weight).sum();
        let position = if total > 0.0 {
            run.iter().fold((0.0, 0.0), |(x, y), p| {
                let w = weight(p) / total;
                (x + p.position.0 * w, y + p.position.1 * w)
            })
        } else {
            let m = run.len() as f64;
            run.iter().fold((0.0, 0.0), |(x, y), p| {
                (x + p.position.0 / m, y + p.position.1 / m)
            })
        };
        let s = settings.strength as f32;
        let sum = run.iter().fold([0.0f32; 3], |c, p| {
            [c[0] + p.color.r, c[1] + p.color.g, c[2] + p.color.b]
        });
        lights.push(FireLight {
            position,
            color: Color {
                r: sum[0] * s,
                g: sum[1] * s,
                b: sum[2] * s,
                a: 1.0,
            },
        });
    }
    lights
}

/// A one-shot emitter's window ([`Emitter::window`]): births from `start` (seconds of scene time)
/// for `duration` (above 0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    pub start: f64,
    pub duration: f64,
}

/// Where `e`'s particle with randomness keys `slot` and `generation` is born (in its spawn area
/// about the origin), its initial velocity and its life: as the closed form launches its
/// particles, for the compute simulation (`DECISIONS.md`, "3c step 8, compute particles on
/// native"), which spawns from the same keys.
pub fn seeded(e: &Emitter, slot: u32, generation: u32) -> ((f64, f64), (f64, f64), f64) {
    let r0 = random(e.seed, slot, generation, 0);
    let life = e.life * (1.0 + e.life_spread * (2.0 * r0 - 1.0));
    let l = Life {
        birth: 0.0,
        slot,
        occurrence: generation as i64,
        life,
        present: true,
        from: None,
    };
    let (born, v0) = launch(e, &l);
    (born, v0, life)
}

/// The particle slots a frame may draw on `tier` before every emitter is thinned
/// (`DECISIONS.md`, "M7's per-tier particle cap"): provisional, from trait 17's measurements on
/// one GPU, until a phone and a weaker GPU are measured.
pub fn tier_cap(tier: crate::gpu::Tier) -> u32 {
    match tier {
        crate::gpu::Tier::Native => 200_000,
        crate::gpu::Tier::WebGpu => 100_000,
        crate::gpu::Tier::WebGl2 => 50_000,
    }
}

/// The share of its particles every emitter keeps when a frame's emitters have `total` slots
/// against a cap of `cap`: all of them at or under it, else cap / total.
pub fn keep_share(total: u64, cap: u32) -> f32 {
    if total <= cap as u64 {
        1.0
    } else {
        (cap as f64 / total as f64) as f32
    }
}

/// Whether slot `slot` of an emitter seeded `seed` draws when emitters keep the share `keep`:
/// always at 1, else when its own hash falls under the share, so a lower share only drops slots
/// (the shader's test too).
pub fn kept(seed: u32, slot: u32, keep: f32) -> bool {
    keep >= 1.0 || (random(seed, slot, 0, 99) as f32) < keep
}
