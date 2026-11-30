//! Track D, the reachability checker (`DECISIONS.md`, 2026-11-19, "Track D with Q's play tool" and
//! "Track D's crate, gates and steps"). The system's spec is `docs/spec/reach.md`.
//!
//! [`search`] finds the standing spots a body can reach from its start spots, by running the real
//! platformer controller (engine-platformer) over simulated inputs:
//! - **the coarse grid:** from every spot reached, every sequence of [`grid`] (walks either way,
//!   and jumps standing or running, tapped or held, with a second press for a double or wall jump
//!   and a dash, as the powers allow), each run until it lands;
//! - **then seeded samples:** [`SAMPLES_PER_SPOT`] random sequences from each spot, the same
//!   seed giving the same ones, every new spot found given the grid in turn.
//!
//! Spots are feet positions, keyed to a [`CELL`]-unit column so a floor isn't a spot a pixel. The
//! search counts the controller's steps and stops at the setup's budget, saying so; the same setup
//! always reaches the same spots in the same number of steps. Wherever the body leaves the room's
//! bounds it is noted (the top middle of its box, or the side it left by, a unit of slack allowed
//! at the sides for a body pressed into a wall at the edge).

mod check;
pub use check::{Pieces, Problem, RoomCheck, check, check_room, check_room_bounds, report};

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use engine_physics::Solids;
use engine_platformer::{Body, Controls, Powers, Tuning};

/// A room's budget, in controller steps: about 2 s in a release build (`DECISIONS.md`, 2026-11-19,
/// "Track D with Q's play tool"), counted in steps so it is the same on every machine. Measured on
/// the build machine (an RTX 5070 Ti desktop, its CPU running the search) at about 3.4 million
/// steps a second, so 6 million is about 1.8 s there.
pub const ROOM_BUDGET: u64 = 6_000_000;
/// A spot's column width, in world units (mine).
pub const CELL: i32 = 32;
/// The longest a tapped jump is held, in steps (mine).
pub const TAP: u32 = 4;
/// Random sequences tried from each spot after the grid (mine).
pub const SAMPLES_PER_SPOT: usize = 24;
/// The longest a sequence runs before it is given up, in steps (4 s at 60 a second).
pub const MAX_STEPS: u32 = 240;
const DT: f64 = 1.0 / 60.0;

/// What a search runs on.
#[derive(Clone, Copy)]
pub struct Setup<'a> {
    pub solids: &'a Solids,
    pub tuning: &'a Tuning,
    pub powers: Powers,
    /// The body's size, width and height.
    pub body: (f64, f64),
    /// The room's bounds, x, y, width and height: the body leaving them is noted.
    pub bounds: (f64, f64, f64, f64),
    /// The most controller steps the search may run.
    pub budget: u64,
    /// The random samples' seed.
    pub seed: u64,
    /// Tapped jumps only: held at most [`TAP`] steps (track D step 3, the held-only check).
    pub taps: bool,
}

/// A standing spot: its feet's column (x rounded down to [`CELL`]) and the ground's y.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Spot {
    pub x: i32,
    pub y: i32,
}

/// A side of the room's bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Side {
    Top,
    Left,
    Right,
    Bottom,
}

/// Where the body left the room's bounds: by the top, the top middle of its box; by a side, the
/// middle of the side it crossed; by the bottom (falling out), its feet's x at the bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Escape {
    pub at: (f64, f64),
    pub side: Side,
}

/// What a search reached.
#[derive(Clone, Debug, PartialEq)]
pub struct Reach {
    /// Every standing spot reached, in order.
    pub spots: Vec<Spot>,
    /// Where the body left the room's bounds, one per spot left from and side left by.
    pub escaped: Vec<Escape>,
    /// The controller steps run.
    pub steps: u64,
    /// Whether the budget ran out before the grid and the samples were done.
    pub capped: bool,
}

/// One input sequence: run `run` (−1, 0 or 1) throughout, or for `walk` steps then stand; jump
/// at `jump` held `hold` steps; press jump again `second` steps after the jump; dash `dash` steps
/// after it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sequence {
    pub run: f64,
    pub walk: Option<u32>,
    pub jump: Option<u32>,
    pub hold: u32,
    pub second: Option<u32>,
    pub dash: Option<u32>,
}

impl Sequence {
    fn controls(&self, step: u32) -> Controls {
        // Whether `at` steps after the jump is now.
        let after = |at: Option<u32>| self.jump.zip(at).is_some_and(|(j, a)| j + a == step);
        let run = match self.walk {
            Some(w) if step >= w => 0.0,
            _ => self.run,
        };
        let jumping = self.jump.is_some_and(|j| step >= j && step < j + self.hold);
        let second = after(self.second);
        let second_held = self
            .jump
            .zip(self.second)
            .is_some_and(|(j, s)| step >= j + s && step < j + s + self.hold.min(12));
        Controls {
            run,
            jump_pressed: self.jump == Some(step) || second,
            jump_held: jumping || second_held,
            dash_pressed: after(self.dash),
            climb: 0.0,
        }
    }
}

/// The coarse grid's sequences for `powers` (mine): walks either way of 8, 24 and 64 steps; then
/// jumps running left, standing or running right, at once or 10 steps in, tapped (4 steps) or
/// held (24; tapped only, with `taps`), with no second press or one 8 or 20 steps after (with a
/// double or wall jump), held as long as the first up to 12 steps, and
/// with no dash or one 12 steps after (with the dash).
pub fn grid(powers: Powers, taps: bool) -> Vec<Sequence> {
    let holds: &[u32] = if taps { &[TAP] } else { &[TAP, 24] };
    let mut out = Vec::new();
    for run in [-1.0, 1.0] {
        for walk in [8, 24, 64] {
            out.push(Sequence {
                run,
                walk: Some(walk),
                jump: None,
                hold: 0,
                second: None,
                dash: None,
            });
        }
    }
    let seconds: &[Option<u32>] = if powers.double_jump || powers.wall_jump {
        &[None, Some(8), Some(20)]
    } else {
        &[None]
    };
    let dashes: &[Option<u32>] = if powers.dash {
        &[None, Some(12)]
    } else {
        &[None]
    };
    for run in [-1.0, 0.0, 1.0] {
        for jump in [0, 10] {
            for &hold in holds {
                for &second in seconds {
                    for &dash in dashes {
                        out.push(Sequence {
                            run,
                            walk: None,
                            jump: Some(jump),
                            hold,
                            second,
                            dash,
                        });
                    }
                }
            }
        }
    }
    out
}

/// A small deterministic generator (xorshift64*).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: u32) -> u32 {
        (self.next() % u64::from(n)) as u32
    }
}

fn sample(rng: &mut Rng, powers: Powers, taps: bool) -> Sequence {
    let run = [-1.0, 0.0, 1.0][rng.below(3) as usize];
    let jump = Some(rng.below(30));
    let second = (powers.double_jump || powers.wall_jump)
        .then(|| rng.below(40))
        .filter(|_| rng.below(2) == 0);
    let dash = powers
        .dash
        .then(|| rng.below(40))
        .filter(|_| rng.below(2) == 0);
    Sequence {
        run,
        walk: None,
        jump,
        hold: 1 + rng.below(if taps { TAP } else { 30 }),
        second,
        dash,
    }
}

/// What one run of a sequence did: where it stood at the end, if it landed, and where it left
/// the bounds, if it did.
struct Ran {
    landed: Option<(f64, f64)>,
    escaped: Vec<Escape>,
    steps: u32,
}

fn run(setup: &Setup, from: (f64, f64), seq: &Sequence) -> Ran {
    let (w, h) = setup.body;
    let mut body = Body::new((from.0 - w / 2.0, from.1 - h), (w, h));
    let (bx, by, bw, bh) = setup.bounds;
    let mut escaped: Vec<Escape> = Vec::new();
    let mut leave = |side: Side, at: (f64, f64)| {
        if !escaped.iter().any(|e| e.side == side) {
            escaped.push(Escape { at, side });
        }
    };
    let mut airborne = false;
    for step in 0..MAX_STEPS {
        body.step(
            &seq.controls(step),
            setup.powers,
            setup.tuning,
            setup.solids,
            DT,
        );
        let (x, y) = body.pos();
        let feet = (x + w / 2.0, y + h);
        // Above or below counts only within the room's width: beyond it, the body has already left
        // by a side.
        let within = feet.0 >= bx && feet.0 <= bx + bw;
        if y < by && within {
            leave(Side::Top, (feet.0, y));
        }
        if x < bx - 1.0 {
            leave(Side::Left, (x, y + h / 2.0));
        }
        if x + w > bx + bw + 1.0 {
            leave(Side::Right, (x + w, y + h / 2.0));
        }
        if y > by + bh + h {
            // Fell out of the room.
            if within {
                leave(Side::Bottom, (feet.0, by + bh));
            }
            return Ran {
                landed: None,
                escaped,
                steps: step + 1,
            };
        }
        if !body.on_ground {
            airborne = true;
        }
        let walked = seq.walk.is_some_and(|w| step >= w);
        let done = body.on_ground && ((airborne && seq.jump.is_some()) || walked);
        if done && step > 1 {
            return Ran {
                landed: Some(feet),
                escaped,
                steps: step + 1,
            };
        }
    }
    Ran {
        landed: body.on_ground.then(|| {
            let (x, y) = body.pos();
            (x + w / 2.0, y + h)
        }),
        escaped,
        steps: MAX_STEPS,
    }
}

fn spot_of((x, y): (f64, f64)) -> Spot {
    Spot {
        x: (x.floor() as i32).div_euclid(CELL) * CELL,
        y: y.round() as i32,
    }
}

/// Something a search found: a new standing spot, or the body leaving the bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Found {
    Spot(Spot),
    Escape(Escape),
}

/// The standing spots `setup` lets a body reach from `starts` (feet positions): see the module's
/// notes.
pub fn search(setup: &Setup, starts: &[(f64, f64)]) -> Reach {
    search_until(setup, starts, &|_| false)
}

/// [`search`], stopped as soon as `stop` says so of something it found (track D, `DECISIONS.md`,
/// 2026-11-30, "Track D, the checker's speed": a crossing search ends when it crosses). What it
/// found by then is kept; a stopped search isn't capped.
pub fn search_until(setup: &Setup, starts: &[(f64, f64)], stop: &dyn Fn(Found) -> bool) -> Reach {
    let grid = grid(setup.powers, setup.taps);
    let mut at: BTreeMap<Spot, (f64, f64)> = BTreeMap::new();
    let mut order: Vec<Spot> = Vec::new();
    let mut escaped_from: BTreeSet<(Spot, Side)> = BTreeSet::new();
    let mut reach = Reach {
        spots: Vec::new(),
        escaped: Vec::new(),
        steps: 0,
        capped: false,
    };
    let mut queue: VecDeque<Spot> = VecDeque::new();
    // Each start settles where it stands first (a start in the air falls to its ground).
    let still = Sequence {
        run: 0.0,
        walk: Some(0),
        jump: None,
        hold: 0,
        second: None,
        dash: None,
    };
    let mut add = |reach: &mut Reach,
                   queue: &mut VecDeque<Spot>,
                   at: &mut BTreeMap<Spot, (f64, f64)>,
                   order: &mut Vec<Spot>,
                   from: Spot,
                   ran: Ran|
     -> bool {
        let mut done = false;
        reach.steps += u64::from(ran.steps);
        for e in ran.escaped {
            if escaped_from.insert((from, e.side)) {
                reach.escaped.push(e);
                done |= stop(Found::Escape(e));
            }
        }
        if let Some(feet) = ran.landed {
            let spot = spot_of(feet);
            if let std::collections::btree_map::Entry::Vacant(e) = at.entry(spot) {
                e.insert(feet);
                order.push(spot);
                queue.push_back(spot);
                done |= stop(Found::Spot(spot));
            }
        }
        done
    };
    let mut rng = Rng::new(setup.seed);
    let mut sampled = 0;
    let mut stopped = false;
    for &s in starts {
        let ran = run(setup, s, &still);
        if add(&mut reach, &mut queue, &mut at, &mut order, spot_of(s), ran) {
            stopped = true;
            break;
        }
    }
    'search: loop {
        if stopped {
            break;
        }
        // The grid over every spot waiting for it.
        while let Some(spot) = queue.pop_front() {
            let from = at[&spot];
            for seq in &grid {
                if reach.steps >= setup.budget {
                    reach.capped = true;
                    break 'search;
                }
                let ran = run(setup, from, seq);
                if add(&mut reach, &mut queue, &mut at, &mut order, spot, ran) {
                    break 'search;
                }
            }
        }
        // Then the samples, spot by spot in the order reached; a new spot goes back to the grid.
        if sampled >= order.len() {
            break;
        }
        let spot = order[sampled];
        sampled += 1;
        let from = at[&spot];
        for _ in 0..SAMPLES_PER_SPOT {
            if reach.steps >= setup.budget {
                reach.capped = true;
                break 'search;
            }
            let seq = sample(&mut rng, setup.powers, setup.taps);
            let ran = run(setup, from, &seq);
            if add(&mut reach, &mut queue, &mut at, &mut order, spot, ran) {
                break 'search;
            }
        }
    }
    reach.spots = order;
    reach
}
