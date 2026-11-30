//! The platformer controller (track C step 1; `DECISIONS.md`, 2026-11-18, "Track C, the platformer
//! controller" and "Track C step 1, the port"), ported from lanternfold's `src/movement.rs` with its
//! tests. A box that runs, jumps, and, as each power is learned, double jumps, clings to walls and
//! leaps off them, dashes and glides; on a slope over 30° it slides. It is tight and precise:
//! near-instant speed, a jump whose rise is cut when jump is let go (but not before a tap's floor),
//! a faster fall than rise, coyote time and a buffered press.
//!
//! The box is an `engine_physics::Actor` among `engine_physics::Solids` (boxes, tiles and ground
//! lines). On the ground it walks slopes up to 30° with `Actor::walk_x`; `Actor::ground` tells it
//! when what it stands on is steeper, and it slides.
//!
//! Its numbers are a game's tuning file: lanternfold's flat keys, read with `engine_agent::doc`.
//! The engine ships no default. [`reach`] reports how far the moves reach with a tuning.

use engine_agent::doc::{self, Item};
use engine_core::math::sqrt;
use engine_core::vec::IVec2;
use engine_physics::{Actor, Solids, Surface};

mod moves;
pub use moves::{Move, MoveStep, MoveZone, Moves};
mod preview;
pub use preview::{Arc, ArcKind, preview};
#[cfg(all(feature = "dev-reload", not(target_arch = "wasm32")))]
mod reload;
#[cfg(all(feature = "dev-reload", not(target_arch = "wasm32")))]
pub use reload::TuningFile;

/// The movement's numbers: a game's tuning file, every key required but the assists' ([`OPTIONAL`]),
/// which are 0, off, when left out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning {
    pub run: f64,
    pub ground_accel: f64,
    pub air_accel: f64,
    pub jump_height: f64,
    pub jump_rise: f64,
    pub jump_cut: f64,
    pub tap_time: f64,
    pub fall_gravity: f64,
    pub max_fall: f64,
    pub coyote: f64,
    pub buffer: f64,
    pub double_jump_height: f64,
    pub wall_slide: f64,
    pub wall_jump_up: f64,
    pub wall_jump_away: f64,
    pub wall_lock: f64,
    pub dash_speed: f64,
    pub dash_time: f64,
    pub glide_fall: f64,
    pub glide_run: f64,
    pub slide_accel: f64,
    pub slide_max: f64,
    /// Corner correction (track B5a): the most units a rising head is nudged sideways past a
    /// ceiling's corner, or a dash nudged up past a low step; 0 is off.
    pub corner_correction: f64,
    /// The ledge climb-up (track B5a): the most units the feet may be below a ledge's top for a body
    /// in the air, pressing toward it, to climb on; 0 is off.
    pub ledge_climb: f64,
    /// The least of the body's height, in units, a wall beside it must cover to be clung to (track
    /// B5b); 0 is any.
    pub cling_min_height: f64,
    /// The share of `ground_accel` kept on ground that is all slippery (track B5b); 1, the default,
    /// is no change.
    pub slippery_grip: f64,
}

impl Tuning {
    /// Gravity while rising, from the jump's height and rise time.
    pub fn gravity(&self) -> f64 {
        2.0 * self.jump_height / (self.jump_rise * self.jump_rise)
    }

    /// The jump's take-off speed.
    pub fn jump_speed(&self) -> f64 {
        2.0 * self.jump_height / self.jump_rise
    }

    /// A double jump's take-off speed, for its height under the same gravity.
    pub fn double_jump_speed(&self) -> f64 {
        sqrt(2.0 * self.gravity() * self.double_jump_height)
    }
}

/// The tuning file's keys, in the order [`Tuning`] holds them.
const KEYS: [&str; 22] = [
    "run",
    "ground_accel",
    "air_accel",
    "jump_height",
    "jump_rise",
    "jump_cut",
    "tap_time",
    "fall_gravity",
    "max_fall",
    "coyote",
    "buffer",
    "double_jump_height",
    "wall_slide",
    "wall_jump_up",
    "wall_jump_away",
    "wall_lock",
    "dash_speed",
    "dash_time",
    "glide_fall",
    "glide_run",
    "slide_accel",
    "slide_max",
];

/// The tuning keys that may be left out, with their values then: the movement assists and surfaces
/// (track B5; `DECISIONS.md`, 2026-11-30, "Track B2, B3 and B5": each off by default).
pub const OPTIONAL: [(&str, f64); 4] = [
    ("corner_correction", 0.0),
    ("ledge_climb", 0.0),
    ("cling_min_height", 0.0),
    ("slippery_grip", 1.0),
];

/// Reads a tuning from its TOML: every key of [`Tuning`] at the top level. A missing, unknown or
/// non-numeric key is an error naming it.
pub fn read_tuning(text: &str) -> Result<Tuning, String> {
    let root = doc::parse(text).map_err(|e| format!("movement: {e}"))?;
    if let Some((key, entry)) = root
        .iter()
        .find(|(k, _)| !KEYS.contains(k) && !OPTIONAL.iter().any(|(o, _)| o == k))
    {
        return Err(format!(
            "movement: line {}: no key `{key}` in a tuning",
            entry.line
        ));
    }
    let f = |key: &str| -> Result<f64, String> {
        match root.get(key).map(|e| &e.item) {
            Some(Item::Float(v)) => Ok(*v),
            Some(Item::Int(v)) => Ok(*v as f64),
            Some(_) => Err(format!("movement: {key} must be a number")),
            None => match OPTIONAL.iter().find(|(o, _)| *o == key) {
                Some((_, v)) => Ok(*v),
                None => Err(format!("movement: missing {key}")),
            },
        }
    };
    Ok(Tuning {
        run: f("run")?,
        ground_accel: f("ground_accel")?,
        air_accel: f("air_accel")?,
        jump_height: f("jump_height")?,
        jump_rise: f("jump_rise")?,
        jump_cut: f("jump_cut")?,
        tap_time: f("tap_time")?,
        fall_gravity: f("fall_gravity")?,
        max_fall: f("max_fall")?,
        coyote: f("coyote")?,
        buffer: f("buffer")?,
        double_jump_height: f("double_jump_height")?,
        wall_slide: f("wall_slide")?,
        wall_jump_up: f("wall_jump_up")?,
        wall_jump_away: f("wall_jump_away")?,
        wall_lock: f("wall_lock")?,
        dash_speed: f("dash_speed")?,
        dash_time: f("dash_time")?,
        glide_fall: f("glide_fall")?,
        glide_run: f("glide_run")?,
        slide_accel: f("slide_accel")?,
        slide_max: f("slide_max")?,
        corner_correction: f("corner_correction")?,
        ledge_climb: f("ledge_climb")?,
        cling_min_height: f("cling_min_height")?,
        slippery_grip: f("slippery_grip")?,
    })
}

/// The movement powers learned so far (the flare and the paper power aren't movement).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Powers {
    pub double_jump: bool,
    pub wall_jump: bool,
    pub dash: bool,
    pub glide: bool,
}

impl Powers {
    /// Every power.
    pub const ALL: Powers = Powers {
        double_jump: true,
        wall_jump: true,
        dash: true,
        glide: true,
    };
}

/// How far down `Controls::climb` must be for a jump press to drop through a one-way platform (track
/// B2b; mine).
pub const DROP_DOWN: f64 = 0.5;

/// One step's controls: the stick (−1 left to 1 right; `climb`, −1 up to 1 down, is read by
/// takeover moves such as a ladder, and, at [`DROP_DOWN`] or more with a jump press, drops through a
/// one-way platform), and the jump and dash buttons.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Controls {
    pub run: f64,
    pub jump_pressed: bool,
    pub jump_held: bool,
    pub dash_pressed: bool,
    pub climb: f64,
}

/// What happened in a step, for sound, poses and spectacle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Jumped,
    DoubleJumped,
    /// Off a wall on this side (−1 left, 1 right).
    WallJumped(f64),
    Dashed,
    /// Came down, this fast.
    Landed(f64),
    /// Took hold of a wall on this side.
    Clung(f64),
    /// Touched a hazard (track B5b): every step it touches one, on any side, for the game to hurt.
    Hazard(engine_physics::SolidRef),
}

/// The controller's state: everything but the actor, which it steps wherever it is held (track C
/// step 2: the glue keeps the actor in its own `Body`).
#[derive(Clone, Debug, PartialEq)]
pub struct Motion {
    pub vel: (f64, f64),
    /// Standing on ground it can stand on.
    pub on_ground: bool,
    /// 1 facing right, −1 left.
    pub facing: f64,
    /// The wall it clings to: −1 left, 1 right, 0 none.
    pub wall: f64,
    /// Seconds of dash left.
    pub dashing: f64,
    pub gliding: bool,
    /// Down the steep slope it slides on, if it does.
    pub sliding: Option<(f64, f64)>,
    coyote: f64,
    buffer: f64,
    air_jumps: u32,
    dash_ready: bool,
    wall_lock: f64,
    /// Rising from a jump with jump still held: letting go cuts the rise; and seconds since it
    /// left the ground (the cut waits `tap_time`, so a tap still rises a useful height).
    rising: bool,
    rose: f64,
    /// Dropping through a one-way platform (track B2b): its top, until the feet are below it.
    dropping: Option<i32>,
}

impl Default for Motion {
    fn default() -> Self {
        Motion::new()
    }
}

/// Whether a solid is right against `actor` on `side` (−1 left, 1 right) that isn't a walkable
/// slope: a wall to cling to.
pub fn against_wall(actor: &Actor, side: f64, solids: &Solids) -> bool {
    let aabb = actor.aabb().shifted(IVec2::new(side as i32, 0));
    let met = solids.query(&aabb, actor.mask);
    !met.is_empty()
        && met
            .iter()
            .all(|&s| solids.slope(s).is_none_or(|d| !engine_physics::walkable(d)))
}

/// Whether the wall on `side` may be clung to (track B5b): no solid of it tagged no-cling, and it
/// covers at least `Tuning::cling_min_height` units of the body's height (the rows its boxes and
/// whole tiles fill beside the body; mine).
fn can_cling(actor: &Actor, side: f64, t: &Tuning, solids: &Solids) -> bool {
    if !solids.has_surfaces() && t.cling_min_height <= 0.0 {
        return true;
    }
    let met = solids.query(
        &actor.aabb().shifted(IVec2::new(side as i32, 0)),
        actor.mask,
    );
    if met
        .iter()
        .any(|&s| solids.surface_at(s).has(Surface::NO_CLING))
    {
        return false;
    }
    if t.cling_min_height <= 0.0 {
        return true;
    }
    let (y0, y1) = (actor.pos.y, actor.pos.y + actor.size.y);
    let mut rows: Vec<(i32, i32)> = met
        .iter()
        .filter_map(|&s| solids.aabb_of(s))
        .map(|b| (b.pos.y.max(y0), (b.pos.y + b.size.y).min(y1)))
        .filter(|(a, b)| a < b)
        .collect();
    rows.sort_unstable();
    let (mut covered, mut reach) = (0, i32::MIN);
    for (a, b) in rows {
        let a = a.max(reach);
        if b > a {
            covered += b - a;
        }
        reach = reach.max(b);
    }
    f64::from(covered) >= t.cling_min_height
}

/// The hazard-tagged solids touching `actor` on any side (track B5b), sorted.
fn hazards(actor: &Actor, solids: &Solids) -> Vec<engine_physics::SolidRef> {
    if !solids.has_surfaces() {
        return Vec::new();
    }
    let mut found: Vec<_> = [(0, 1), (0, -1), (1, 0), (-1, 0)]
        .iter()
        .flat_map(|&(x, y)| solids.query(&actor.aabb().shifted(IVec2::new(x, y)), actor.mask))
        .filter(|&s| solids.surface_at(s).has(Surface::HAZARD))
        .collect();
    found.sort_unstable();
    found.dedup();
    found
}

/// Whether `actor`'s box, moved by `by`, overlaps nothing it collides with.
fn free(actor: &Actor, by: IVec2, solids: &Solids) -> bool {
    !solids.collides(&actor.aabb().shifted(by), actor.mask)
}

/// Corner correction for a rising head stopped by a ceiling (track B5a; `DECISIONS.md`,
/// 2026-11-30, "Track B2, B3 and B5"): the smallest sideways nudge, up to
/// `Tuning::corner_correction` units, after which the head can rise a unit, toward the facing side
/// first. Whether it nudged (mine: the order and the one-unit test).
fn head_past_corner(actor: &mut Actor, t: &Tuning, solids: &Solids, facing: f64) -> bool {
    let first = if facing < 0.0 { -1 } else { 1 };
    for d in 1..=t.corner_correction.floor() as i32 {
        for side in [first, -first] {
            let by = IVec2::new(side * d, 0);
            if free(actor, by, solids) && free(actor, by + IVec2::new(0, -1), solids) {
                actor.pos.x += side * d;
                return true;
            }
        }
    }
    false
}

impl Motion {
    /// The sideways assists when a move along x is stopped (track B5a): a dash nudged up a step of
    /// at most `Tuning::corner_correction`; or, in the air and pressing that way, the body climbed
    /// onto a ledge whose top is at most `Tuning::ledge_climb` above its feet. Whether one helped.
    fn assist_x(
        &mut self,
        actor: &mut Actor,
        side: i32,
        c: &Controls,
        t: &Tuning,
        solids: &Solids,
        standing: bool,
    ) -> bool {
        let up_onto = |actor: &mut Actor, most: f64| {
            for d in 1..=most.floor() as i32 {
                if free(actor, IVec2::new(0, -d), solids)
                    && free(actor, IVec2::new(side, -d), solids)
                {
                    actor.pos.y -= d;
                    actor.pos.x += side;
                    return true;
                }
            }
            false
        };
        if self.dashing > 0.0 {
            return up_onto(actor, t.corner_correction);
        }
        let pressing = c.run != 0.0 && c.run.signum() as i32 == side;
        if !standing && pressing && up_onto(actor, t.ledge_climb) {
            self.vel.1 = self.vel.1.max(0.0);
            self.rising = false;
            return true;
        }
        false
    }

    /// Ends a drop once the feet are below the top it dropped from.
    fn end_drop(&mut self, actor: &mut Actor) {
        if self
            .dropping
            .is_some_and(|top| actor.pos.y + actor.size.y > top)
        {
            self.dropping = None;
            actor.drop_through = false;
        }
    }

    /// At rest, facing right.
    pub fn new() -> Motion {
        Motion {
            vel: (0.0, 0.0),
            on_ground: false,
            facing: 1.0,
            wall: 0.0,
            dashing: 0.0,
            gliding: false,
            sliding: None,
            coyote: 0.0,
            buffer: 0.0,
            air_jumps: 0,
            dash_ready: false,
            wall_lock: 0.0,
            rising: false,
            rose: 0.0,
            dropping: None,
        }
    }

    /// One step of `dt` seconds, moving `actor`.
    pub fn step(
        &mut self,
        actor: &mut Actor,
        c: &Controls,
        powers: Powers,
        t: &Tuning,
        solids: &Solids,
        dt: f64,
    ) -> Vec<Event> {
        let mut events = Vec::new();
        // A drop through a one-way platform (track B2b) lasts until the feet are below its top; till
        // then nothing is ground.
        self.end_drop(actor);
        let ground = actor
            .ground(solids)
            .filter(|_| self.vel.1 >= 0.0 && self.dropping.is_none());
        let mut standing = ground.as_ref().is_some_and(|g| g.steep.is_none());
        let steep = ground.as_ref().and_then(|g| g.steep);
        if standing {
            self.coyote = t.coyote;
            self.air_jumps = u32::from(powers.double_jump);
            self.dash_ready = true;
            self.wall = 0.0;
        } else {
            self.coyote = (self.coyote - dt).max(0.0);
        }
        self.buffer = if c.jump_pressed {
            t.buffer
        } else {
            (self.buffer - dt).max(0.0)
        };
        self.wall_lock = (self.wall_lock - dt).max(0.0);

        // Clinging: in the air, falling, pressing toward a wall.
        let side = c.run.signum();
        let was_on_wall = self.wall;
        self.wall = if powers.wall_jump
            && !standing
            && steep.is_none()
            && c.run != 0.0
            && self.vel.1 >= 0.0
            && self.dashing <= 0.0
            && against_wall(actor, side, solids)
            && can_cling(actor, side, t, solids)
        {
            side
        } else {
            0.0
        };
        if self.wall != 0.0 {
            self.air_jumps = u32::from(powers.double_jump);
            self.dash_ready = true;
            self.facing = self.wall;
            if was_on_wall != self.wall {
                events.push(Event::Clung(self.wall));
            }
        }

        // Dash: along the facing (away from a wall it clings to), once in the air.
        if powers.dash && c.dash_pressed && self.dash_ready && self.dashing <= 0.0 {
            if self.wall != 0.0 {
                self.facing = -self.wall;
                self.wall = 0.0;
            }
            self.dashing = t.dash_time;
            self.dash_ready = false;
            self.rising = false;
            events.push(Event::Dashed);
        }

        // Down and jump on ground that is all one-way (track B2b; `DECISIONS.md`, 2026-11-30, "Track B2,
        // B3 and B5"): a drop through it, not a jump.
        let one_way = ground
            .as_ref()
            .is_some_and(|g| g.solids.iter().all(|&s| solids.is_one_way_at(s)));
        if standing && one_way && c.jump_pressed && c.climb >= DROP_DOWN && self.dashing <= 0.0 {
            self.dropping = Some(actor.pos.y + actor.size.y);
            actor.drop_through = true;
            standing = false;
            self.buffer = 0.0;
            self.coyote = 0.0;
        }

        // Jumps: from the ground (or just off it, or a steep slope), off a wall, or in the air.
        if self.buffer > 0.0 && self.dashing <= 0.0 {
            if standing || self.coyote > 0.0 || steep.is_some() {
                self.vel.1 = -t.jump_speed();
                self.rising = true;
                self.rose = 0.0;
                events.push(Event::Jumped);
                self.buffer = 0.0;
                self.coyote = 0.0;
            } else if self.wall != 0.0 {
                self.vel = (-self.wall * t.wall_jump_away, -t.wall_jump_up);
                self.facing = -self.wall;
                self.wall_lock = t.wall_lock;
                self.rising = true;
                self.rose = 0.0;
                events.push(Event::WallJumped(self.wall));
                self.wall = 0.0;
                self.buffer = 0.0;
            } else if self.air_jumps > 0 {
                self.air_jumps -= 1;
                self.vel.1 = -t.double_jump_speed();
                self.rising = true;
                self.rose = 0.0;
                events.push(Event::DoubleJumped);
                self.buffer = 0.0;
            }
        }

        // Along: a dash's burst, or the stick's speed, reached quickly; a wall jump's leap holds.
        if self.dashing > 0.0 {
            self.dashing -= dt;
            self.vel = (self.facing * t.dash_speed, 0.0);
            if self.dashing <= 0.0 {
                self.vel.0 = self.facing * t.run;
            }
        } else if self.wall_lock <= 0.0 && steep.is_none() {
            // (On a slope too steep to stand on the slide owns the motion, below: the stick braking it
            // each step held the slide to a crawl.)
            if c.run != 0.0 {
                self.facing = side;
            }
            let top = if self.gliding { t.glide_run } else { t.run };
            // Ground that is all slippery keeps only its grip (track B5b).
            let slippery = solids.has_surfaces()
                && ground.as_ref().is_some_and(|g| {
                    g.solids
                        .iter()
                        .all(|&s| solids.surface_at(s).has(Surface::SLIPPERY))
                });
            let accel = if standing && slippery {
                t.ground_accel * t.slippery_grip
            } else if standing {
                t.ground_accel
            } else {
                t.air_accel
            };
            let want = c.run * top;
            self.vel.0 += (want - self.vel.0).clamp(-accel * dt, accel * dt);
        }

        // Up and down.
        self.gliding = false;
        self.sliding = None;
        if self.dashing <= 0.0 {
            self.rose += dt;
            let cut = !c.jump_held && self.rose >= t.tap_time;
            if self.rising && (cut || self.vel.1 >= 0.0) {
                if self.vel.1 < 0.0 {
                    self.vel.1 *= t.jump_cut;
                }
                self.rising = false;
            }
            let g = t.gravity();
            if let Some(d) = steep.filter(|_| self.vel.1 >= 0.0) {
                let (x, y) = (f64::from(d.x), f64::from(d.y));
                let len = sqrt(x * x + y * y);
                let dir = (f64::from(d.x) / len, f64::from(d.y) / len);
                let speed = (self.vel.0 * dir.0 + self.vel.1 * dir.1).max(0.0);
                let speed = (speed + t.slide_accel * dt).min(t.slide_max);
                self.vel = (dir.0 * speed, dir.1 * speed);
                self.sliding = Some(dir);
            } else {
                self.vel.1 += if self.vel.1 < 0.0 {
                    g
                } else {
                    g * t.fall_gravity
                } * dt;
                if self.wall != 0.0 {
                    self.vel.1 = self.vel.1.min(t.wall_slide);
                } else if powers.glide && c.jump_held && self.vel.1 > 0.0 && !standing {
                    self.gliding = true;
                    self.vel.1 = self.vel.1.min(t.glide_fall);
                }
                self.vel.1 = self.vel.1.min(t.max_fall);
            }
        }

        // Move: walking slopes on the ground, plain moves in the air.
        let dx = self.vel.0 * dt;
        let mut hit_x = if standing && self.vel.1 >= 0.0 {
            actor.walk_x(dx, solids)
        } else {
            actor.move_x(dx, solids)
        };
        // The assists (track B5a): a dash nudged up a low step, a missed ledge climbed.
        if hit_x.is_some()
            && dx != 0.0
            && self.assist_x(actor, dx.signum() as i32, c, t, solids, standing)
        {
            hit_x = None;
        }
        if hit_x.is_some() {
            self.vel.0 = 0.0;
            actor.remainder.x = 0.0;
            if self.dashing > 0.0 {
                self.dashing = 0.0;
            }
        }
        // A slide stays on its slope: moving across then down leaves the box above a steep slope by
        // about the slope's drop over the step, so it follows the slope down that far, as
        // `Actor::walk_x` steps down walkable ones. Without this the body was in the air every
        // other step and the slide never gathered speed. Past the slope's end it stays in the air.
        if let Some(dir) = self.sliding
            && hit_x.is_none()
            && actor.ground(solids).is_none()
        {
            let drop = (dx.abs() * dir.1 / dir.0.abs().max(1e-9)).ceil() + 1.0;
            let mut onto = *actor;
            if onto.move_y(drop, solids).is_some() {
                onto.remainder.y = 0.0;
                *actor = onto;
            }
        }
        let falling = self.vel.1;
        let mut hit_y = actor.move_y(self.vel.1 * dt, solids);
        // Corner correction (track B5a): a rising head nudged sideways past a ceiling's corner.
        if hit_y.is_some() && falling < 0.0 && head_past_corner(actor, t, solids, self.facing) {
            hit_y = None;
        }
        if hit_y.is_some() {
            if self.sliding.is_some() {
                // Meeting the slope it slides on: still sliding, its speed kept.
                actor.remainder.y = 0.0;
            } else {
                if falling > 0.0 {
                    events.push(Event::Landed(falling));
                }
                self.vel.1 = 0.0;
                actor.remainder.y = 0.0;
                self.rising = false;
            }
        }
        self.end_drop(actor);
        self.on_ground = self.dropping.is_none()
            && actor
                .ground(solids)
                .is_some_and(|g| g.steep.is_none() && self.vel.1 >= 0.0);
        events.extend(hazards(actor, solids).into_iter().map(Event::Hazard));
        events
    }
}

/// A controlled body: an actor and its [`Motion`], read through as one (`body.vel` is its
/// motion's).
#[derive(Clone, Debug, PartialEq)]
pub struct Body {
    pub actor: Actor,
    pub motion: Motion,
}

impl std::ops::Deref for Body {
    type Target = Motion;
    fn deref(&self) -> &Motion {
        &self.motion
    }
}

impl std::ops::DerefMut for Body {
    fn deref_mut(&mut self) -> &mut Motion {
        &mut self.motion
    }
}

impl Body {
    /// A body with its box's top-left at `pos` and of `size`, at rest.
    pub fn new(pos: (f64, f64), size: (f64, f64)) -> Body {
        Body {
            actor: Actor::new(
                IVec2::new(pos.0.floor() as i32, pos.1.floor() as i32),
                IVec2::new(size.0 as i32, size.1 as i32),
                1,
                u32::MAX,
            ),
            motion: Motion::new(),
        }
    }

    /// Its box's top-left, with the part of a unit not yet moved.
    pub fn pos(&self) -> (f64, f64) {
        (
            f64::from(self.actor.pos.x) + self.actor.remainder.x,
            f64::from(self.actor.pos.y) + self.actor.remainder.y,
        )
    }

    /// Whether a solid is right against it on `side` that isn't a walkable slope.
    pub fn against_wall(&self, side: f64, solids: &Solids) -> bool {
        against_wall(&self.actor, side, solids)
    }

    /// One step of `dt` seconds.
    pub fn step(
        &mut self,
        c: &Controls,
        powers: Powers,
        t: &Tuning,
        solids: &Solids,
        dt: f64,
    ) -> Vec<Event> {
        self.motion.step(&mut self.actor, c, powers, t, solids, dt)
    }
}

/// How far the moves reach with a tuning, for checking that an obstacle needs what its room says
/// (`docs/plan.md`, step 3): heights the box's bottom rises, and gaps it clears running flat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    /// A full jump's rise.
    pub jump: f64,
    /// A full jump and a double jump at its top.
    pub double_jump: f64,
    /// A gap crossed by a full jump at run speed, landing at the same height.
    pub jump_gap: f64,
    /// With a double jump at the top.
    pub double_jump_gap: f64,
    /// With a dash at the top of a jump (no double jump).
    pub dash_gap: f64,
    /// Gliding from a jump's top until it has sunk back to its start.
    pub glide_gap: f64,
}

/// The reach of `t`'s moves, in closed form (no slopes, no air acceleration).
pub fn reach(t: &Tuning) -> Reach {
    let g = t.gravity();
    let fall = |h: f64| sqrt(2.0 * h / (g * t.fall_gravity));
    let jump = t.jump_height;
    let double_jump = jump + t.double_jump_height;
    let rise_double = t.double_jump_speed() / g;
    let jump_gap = t.run * (t.jump_rise + fall(jump));
    let double_jump_gap = t.run * (t.jump_rise + rise_double + fall(double_jump));
    let dash = t.dash_speed * t.dash_time;
    let dash_gap = t.run * (t.jump_rise + fall(jump)) + dash;
    let glide_gap = t.run * t.jump_rise + t.glide_run * (jump / t.glide_fall);
    Reach {
        jump,
        double_jump,
        jump_gap,
        double_jump_gap,
        dash_gap,
        glide_gap,
    }
}
