//! A room's ways proved (track D step 2; `DECISIONS.md`, 2026-11-19, "Track D step 2, areas and
//! ways"). For each `[[way]]`:
//! - **the crossing:** searched with the powers it is reached with (`with`) and the ones it needs
//!   (`needs`), from every standing spot in its from-area; it must reach a standing spot in its
//!   to-area, or leave by its exit's span, else it is a [`Problem::Softlock`];
//! - **each need:** searched again without that one; reaching the other side is a
//!   [`Problem::Break`].
//!
//! The crossings' searches also report where the body leaves the room's bounds other than by an
//! exit's span ([`Problem::Escape`]). A move name the controller doesn't know, a from-area with no
//! standing spot, and a room whose searches ran out of budget are reported too. The budget is the
//! room's, shared evenly between its searches; the seed is the room's name's hash, so a room
//! always checks the same.

use engine_physics::Solids;
use engine_platformer::{Powers, Tuning};
use engine_rooms::{Edge, Room, WayEnd};

use crate::{CELL, Escape, Reach, Sequence, Setup, Side, run, search};

/// One problem a room's check found.
#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    /// The way can't be crossed with what it needs and what is held by then.
    Softlock {
        line: usize,
        from: String,
        to: String,
    },
    /// The way can be crossed without `without`, one of its needs.
    Break {
        line: usize,
        from: String,
        to: String,
        without: String,
    },
    /// The body left the room's bounds other than by an exit.
    Escape { at: (f64, f64), side: Side },
    /// A move name the controller has no power for.
    UnknownMove { line: usize, name: String },
    /// The way's from-area has no standing spot to start from.
    NoStart { line: usize, area: String },
    /// A search stopped at its share of the budget, so a result may be missing.
    Capped { steps: u64 },
}

/// The power for a move's name, as the room file gives it.
fn add_power(powers: &mut Powers, name: &str) -> bool {
    match name {
        "double-jump" => powers.double_jump = true,
        "wall-jump" => powers.wall_jump = true,
        "dash" => powers.dash = true,
        "glide" => powers.glide = true,
        _ => return false,
    }
    true
}

/// FNV-1a of `text`, the room's seed.
fn seed_of(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The standing spots in `rect` a body dropped along its top settles on (every [`CELL`] across).
fn starts_in(setup: &Setup, rect: (f64, f64, f64, f64)) -> Vec<(f64, f64)> {
    let (x, y, w, h) = rect;
    let still = Sequence {
        run: 0.0,
        walk: Some(0),
        jump: None,
        hold: 0,
        second: None,
        dash: None,
    };
    let mut out = Vec::new();
    // The body wholly inside the area's width, so no start overlaps a wall at its edge.
    let half = setup.body.0 / 2.0;
    let mut at = x + half + 1.0;
    while at <= x + w - half - 1.0 {
        let ran = run(setup, (at, y), &still);
        if let Some(feet) = ran.landed
            && feet.1 >= y
            && feet.1 <= y + h
        {
            out.push(feet);
        }
        at += CELL as f64;
    }
    out
}

fn inside(rect: (f64, f64, f64, f64), reach: &Reach) -> bool {
    let (x, y, w, h) = rect;
    reach.spots.iter().any(|s| {
        let (sx, sy) = (f64::from(s.x), f64::from(s.y));
        sx + CELL as f64 > x && sx < x + w && sy >= y && sy <= y + h
    })
}

/// Whether `e` is the body leaving by `exit`'s span on its edge.
fn by_exit(e: &Escape, edge: Edge, span: (f64, f64)) -> bool {
    let (along, side) = match edge {
        Edge::Left => (e.at.1, Side::Left),
        Edge::Right => (e.at.1, Side::Right),
        Edge::Top => (e.at.0, Side::Top),
        Edge::Bottom => (e.at.0, Side::Bottom),
    };
    e.side == side && along >= span.0 && along <= span.1
}

/// Checks `room`'s ways over `solids` with `tuning` and a body of `body`, in the room's own bounds,
/// within `budget` steps: every problem found.
pub fn check_room(
    room: &Room,
    solids: &Solids,
    tuning: &Tuning,
    body: (f64, f64),
    budget: u64,
) -> Vec<Problem> {
    let bounds = (0.0, 0.0, room.size.0, room.size.1);
    check_room_bounds(room, solids, tuning, body, bounds, budget)
}

/// [`check_room`] in `bounds` (x, y, width, height) rather than the room's own.
pub fn check_room_bounds(
    room: &Room,
    solids: &Solids,
    tuning: &Tuning,
    body: (f64, f64),
    bounds: (f64, f64, f64, f64),
    budget: u64,
) -> Vec<Problem> {
    let mut problems = Vec::new();
    let searches: usize = room.ways.iter().map(|w| 1 + w.needs.len()).sum();
    let share = budget / searches.max(1) as u64;
    let seed = seed_of(room.name.as_str());
    let mut escapes: Vec<Escape> = Vec::new();
    let mut capped = 0;
    for way in &room.ways {
        // The powers held and needed, by name.
        let (mut with, mut all) = (Powers::default(), Powers::default());
        let mut known = true;
        for n in way.with.iter().chain(&way.needs) {
            if !add_power(&mut Powers::default(), n) {
                known = false;
                problems.push(Problem::UnknownMove {
                    line: way.line,
                    name: n.clone(),
                });
            }
        }
        if !known {
            continue;
        }
        for n in &way.with {
            add_power(&mut with, n);
            add_power(&mut all, n);
        }
        for n in &way.needs {
            add_power(&mut all, n);
        }
        let Some(from) = room.areas.iter().find(|a| a.name == way.from) else {
            continue;
        };
        let to_name = match &way.to {
            WayEnd::Area(a) => a.clone(),
            WayEnd::Exit(r) => format!("exit:{r}"),
        };
        let crossed = |reach: &Reach| match &way.to {
            WayEnd::Area(name) => room
                .areas
                .iter()
                .find(|a| &a.name == name)
                .is_some_and(|a| inside(a.rect, reach)),
            WayEnd::Exit(to) => room
                .exits
                .iter()
                .filter(|x| x.to.as_str() == to)
                .any(|x| reach.escaped.iter().any(|e| by_exit(e, x.edge, x.span))),
        };
        let setup = |powers: Powers| Setup {
            solids,
            tuning,
            powers,
            body,
            bounds,
            budget: share,
            seed,
        };
        let starts = starts_in(&setup(all), from.rect);
        if starts.is_empty() {
            problems.push(Problem::NoStart {
                line: way.line,
                area: way.from.clone(),
            });
            continue;
        }
        // The crossing with everything it is meant to have.
        let reach = search(&setup(all), &starts);
        capped += u64::from(reach.capped) * reach.steps;
        escapes.extend(reach.escaped.iter().copied());
        if !crossed(&reach) {
            problems.push(Problem::Softlock {
                line: way.line,
                from: way.from.clone(),
                to: to_name.clone(),
            });
        }
        // Without each need in turn.
        for (i, need) in way.needs.iter().enumerate() {
            let mut fewer = with;
            for (j, n) in way.needs.iter().enumerate() {
                if j != i {
                    add_power(&mut fewer, n);
                }
            }
            // A need also held already (in `with`) can't be taken away.
            if way.with.contains(need) {
                continue;
            }
            let reach = search(&setup(fewer), &starts);
            capped += u64::from(reach.capped) * reach.steps;
            if crossed(&reach) {
                problems.push(Problem::Break {
                    line: way.line,
                    from: way.from.clone(),
                    to: to_name.clone(),
                    without: need.clone(),
                });
            }
        }
    }
    // Leaving the bounds other than by an exit: one report a cell and side.
    let mut seen = std::collections::BTreeSet::new();
    for e in escapes {
        if room.exits.iter().any(|x| by_exit(&e, x.edge, x.span)) {
            continue;
        }
        let key = (
            e.side,
            (e.at.0 as i64).div_euclid(i64::from(CELL)),
            (e.at.1 as i64).div_euclid(i64::from(CELL)),
        );
        if seen.insert(key) {
            problems.push(Problem::Escape {
                at: e.at,
                side: e.side,
            });
        }
    }
    if capped > 0 {
        problems.push(Problem::Capped { steps: capped });
    }
    problems
}
