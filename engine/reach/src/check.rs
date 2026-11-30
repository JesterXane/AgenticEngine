//! A room's ways proved (track D steps 2 and 3; `DECISIONS.md`, 2026-11-19, "Track D step 2, areas
//! and ways" and "Track D step 3, lanternfold's checks"). For each `[[way]]`:
//! - **the crossing:** searched with the moves it is reached with (`with`) and the ones it needs
//!   (`needs`), from every standing spot in its from-area; it must reach a standing spot in its
//!   to-area, or leave by its exit's span, else it is a [`Problem::Softlock`]; it stops as soon as
//!   it crosses (`DECISIONS.md`, 2026-11-30, "Track D, the checker's speed"), as the tapped one
//!   does; only the break searches explore everything;
//! - **tapped:** searched again with tapped jumps only; if only held jumps cross it, it is
//!   [`Problem::HeldOnly`], unless the way says `held = true`;
//! - **each need:** searched again without that one; reaching the other side is a
//!   [`Problem::Break`].
//!
//! A move is a controller power (`double-jump`, `wall-jump`, `dash`, `glide`) or one of the game's
//! own ([`Pieces::knows`]), which opens or unfolds pieces: each search runs over
//! [`Pieces::solids`] for the game's moves it holds. The crossings' searches also report where the
//! body leaves the room's bounds other than by an exit's span ([`Problem::Escape`]). A move
//! neither knows, a from-area with no standing spot, and a room whose searches ran out of budget
//! are reported too. The budget is the room's, pooled: each search gets what is left of it over
//! the searches still to run, so one that ends early or never runs leaves its share to the rest.
//! The seed is the room's name's hash, so a room always checks the same.

use engine_physics::Solids;
use engine_platformer::{Powers, Tuning};
use engine_rooms::{Edge, Room, WayEnd};

use crate::{CELL, Escape, Found, Reach, Sequence, Setup, Side, Spot, run, search, search_until};

/// A room's pieces as the game's own moves leave them (track D step 3): lanternfold's flare opens
/// its light-sealed doors, its paper power unfolds its folds.
pub trait Pieces {
    /// Whether `name` is one of the game's own moves.
    fn knows(&self, name: &str) -> bool;
    /// The room's solids with the game's moves `held`: their pieces opened or unfolded, the rest
    /// shut or folded.
    fn solids(&self, held: &[String]) -> Solids;
}

/// Fixed solids: no moves of the game's own.
impl Pieces for Solids {
    fn knows(&self, _: &str) -> bool {
        false
    }

    fn solids(&self, _: &[String]) -> Solids {
        self.clone()
    }
}

/// One problem a room's check found.
#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    /// The way can't be crossed with what it needs and what is held by then.
    Softlock {
        line: usize,
        from: String,
        to: String,
    },
    /// Only a held jump crosses the way: a player who taps can't.
    HeldOnly {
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
    /// A move name neither the controller nor the game knows.
    UnknownMove { line: usize, name: String },
    /// The way's from-area has no standing spot to start from.
    NoStart { line: usize, area: String },
    /// A search stopped at its share of the budget, so a result may be missing.
    Capped { steps: u64 },
}

/// Adds the power for a move's name, if it is a controller power.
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

/// A set of moves split into the controller's powers and the game's own.
fn split(moves: &[&String]) -> (Powers, Vec<String>) {
    let mut powers = Powers::default();
    let mut own = Vec::new();
    for m in moves {
        if !add_power(&mut powers, m) {
            own.push((*m).clone());
        }
    }
    (powers, own)
}

/// FNV-1a of `text`, the room's seed.
fn seed_of(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The standing spots in `rect` a body dropped along its top settles on (every [`CELL`] across,
/// the body wholly inside the area's width so no start overlaps a wall at its edge, and none begun
/// inside a solid).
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
    let half = setup.body.0 / 2.0;
    let mut out = Vec::new();
    let mut at = x + half + 1.0;
    while at <= x + w - half - 1.0 {
        // A body that would begin inside a solid (the area overlapping a wall or a door) isn't a
        // start.
        let (bw, bh) = setup.body;
        let placed = engine_physics::Aabb::new(
            engine_core::vec::IVec2::new((at - half).floor() as i32, (y - bh).floor() as i32),
            engine_core::vec::IVec2::new(bw as i32, bh as i32),
        );
        if setup.solids.collides(&placed, u32::MAX) {
            at += CELL as f64;
            continue;
        }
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

/// Whether standing spot `s` is in `rect`: its column meets the rect's width, its ground within its
/// height.
fn spot_in(rect: (f64, f64, f64, f64), s: Spot) -> bool {
    let (x, y, w, h) = rect;
    let (sx, sy) = (f64::from(s.x), f64::from(s.y));
    sx + CELL as f64 > x && sx < x + w && sy >= y && sy <= y + h
}

fn inside(rect: (f64, f64, f64, f64), reach: &Reach) -> bool {
    reach.spots.iter().any(|&s| spot_in(rect, s))
}

/// Whether `e` is the body leaving by an exit's `span` on its `edge`.
fn by_exit(e: &Escape, edge: Edge, span: (f64, f64)) -> bool {
    let (along, side) = match edge {
        Edge::Left => (e.at.1, Side::Left),
        Edge::Right => (e.at.1, Side::Right),
        Edge::Top => (e.at.0, Side::Top),
        Edge::Bottom => (e.at.0, Side::Bottom),
    };
    e.side == side && along >= span.0 && along <= span.1
}

/// Checks `room`'s ways over `pieces` with `tuning` and a body of `body`, in the room's own
/// bounds, within `budget` steps: every problem found.
pub fn check_room(
    room: &Room,
    pieces: &dyn Pieces,
    tuning: &Tuning,
    body: (f64, f64),
    budget: u64,
) -> Vec<Problem> {
    let bounds = (0.0, 0.0, room.size.0, room.size.1);
    check_room_bounds(room, pieces, tuning, body, bounds, budget)
}

/// [`check_room`] in `bounds` (x, y, width, height) rather than the room's own.
pub fn check_room_bounds(
    room: &Room,
    pieces: &dyn Pieces,
    tuning: &Tuning,
    body: (f64, f64),
    bounds: (f64, f64, f64, f64),
    budget: u64,
) -> Vec<Problem> {
    check(room, pieces, tuning, body, bounds, budget).problems
}

/// A room's check: its problems, and the steps its searches used of its budget.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomCheck {
    pub problems: Vec<Problem>,
    pub steps: u64,
    pub budget: u64,
}

/// [`check_room_bounds`], with the steps used (track D step 4, for the report).
pub fn check(
    room: &Room,
    pieces: &dyn Pieces,
    tuning: &Tuning,
    body: (f64, f64),
    bounds: (f64, f64, f64, f64),
    budget: u64,
) -> RoomCheck {
    let mut problems = Vec::new();
    // The budget is pooled: each search gets what is left over the searches still to run, so one
    // that ends early or never runs leaves its share to the rest.
    let mut later: usize = room.ways.iter().map(|w| 2 + w.needs.len()).sum();
    let mut left = budget;
    let seed = seed_of(room.name.as_str());
    let mut escapes: Vec<Escape> = Vec::new();
    let mut capped = 0;
    for way in &room.ways {
        let mut pending = 2 + way.needs.len();
        later -= pending;
        let unknown: Vec<&String> = way
            .with
            .iter()
            .chain(&way.needs)
            .filter(|n| !add_power(&mut Powers::default(), n) && !pieces.knows(n))
            .collect();
        if !unknown.is_empty() {
            problems.extend(unknown.into_iter().map(|n| Problem::UnknownMove {
                line: way.line,
                name: n.clone(),
            }));
            continue;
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
        // Whether something a search found is the way crossed: a spot in the to-area, or leaving by
        // the exit.
        let hits = |found: Found| match (found, &way.to) {
            (Found::Spot(s), WayEnd::Area(name)) => room
                .areas
                .iter()
                .find(|a| &a.name == name)
                .is_some_and(|a| spot_in(a.rect, s)),
            (Found::Escape(e), WayEnd::Exit(to)) => room
                .exits
                .iter()
                .filter(|x| x.to.as_str() == to)
                .any(|x| by_exit(&e, x.edge, x.span)),
            _ => false,
        };
        // One search: with `moves` held, tapped only or not; a crossing search (`until`) stops
        // when it crosses.
        let mut look = |moves: &[&String], taps: bool, until: bool| -> Option<Reach> {
            let share = left / (later + pending).max(1) as u64;
            pending = pending.saturating_sub(1);
            let (powers, own) = split(moves);
            let solids = pieces.solids(&own);
            let setup = Setup {
                solids: &solids,
                tuning,
                powers,
                body,
                bounds,
                budget: share,
                seed,
                taps,
            };
            let starts = starts_in(&setup, from.rect);
            if starts.is_empty() {
                return None;
            }
            let reach = if until {
                search_until(&setup, &starts, &hits)
            } else {
                search(&setup, &starts)
            };
            left = left.saturating_sub(reach.steps);
            capped += u64::from(reach.capped) * reach.steps;
            Some(reach)
        };
        let all: Vec<&String> = way.with.iter().chain(&way.needs).collect();
        let Some(reach) = look(&all, false, true) else {
            problems.push(Problem::NoStart {
                line: way.line,
                area: way.from.clone(),
            });
            continue;
        };
        escapes.extend(reach.escaped.iter().copied());
        if !crossed(&reach) {
            problems.push(Problem::Softlock {
                line: way.line,
                from: way.from.clone(),
                to: to_name.clone(),
            });
        } else if !way.held && !look(&all, true, true).is_some_and(|r| crossed(&r)) {
            problems.push(Problem::HeldOnly {
                line: way.line,
                from: way.from.clone(),
                to: to_name.clone(),
            });
        }
        // Without each need in turn (a need also held already can't be taken away).
        for need in way.needs.iter().filter(|n| !way.with.contains(n)) {
            let fewer: Vec<&String> = all.iter().copied().filter(|m| *m != need).collect();
            if look(&fewer, false, false).is_some_and(|r| crossed(&r)) {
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
    RoomCheck {
        problems,
        steps: budget - left,
        budget,
    }
}

/// A room's check printed (track D step 4; `DECISIONS.md`, 2026-11-30, "Track D step 4, the reach
/// report"): a line for the room, then each way with its result (proved, or each problem), then the
/// escapes and the steps used of the budget.
pub fn report(room: &Room, c: &RoomCheck) -> String {
    let list = |v: &[String]| {
        if v.is_empty() {
            "nothing".to_string()
        } else {
            v.join(", ")
        }
    };
    let mut lines = Vec::new();
    let mut with_problems = 0;
    for way in &room.ways {
        let to = match &way.to {
            WayEnd::Area(a) => a.clone(),
            WayEnd::Exit(r) => format!("exit:{r}"),
        };
        let mut head = format!(
            "  line {}, {} -> {to}, needs {}",
            way.line,
            way.from,
            list(&way.needs)
        );
        if !way.with.is_empty() {
            head += &format!(", with {}", list(&way.with));
        }
        let found: Vec<String> = c
            .problems
            .iter()
            .filter_map(|p| match p {
                Problem::Softlock { line, .. } if *line == way.line => {
                    Some("can't be crossed with what it needs (a softlock)".to_string())
                }
                Problem::HeldOnly { line, .. } if *line == way.line => {
                    Some("only a held jump crosses it (held-only)".to_string())
                }
                Problem::Break { line, without, .. } if *line == way.line => {
                    Some(format!("crossed without {without} (a sequence break)"))
                }
                Problem::UnknownMove { line, name } if *line == way.line => {
                    Some(format!("no move named {name}"))
                }
                Problem::NoStart { line, area } if *line == way.line => {
                    Some(format!("no standing spot in {area} to start from"))
                }
                _ => None,
            })
            .collect();
        if found.is_empty() {
            lines.push(format!("{head}: proved"));
        } else {
            with_problems += 1;
            lines.push(format!("{head}:"));
            lines.extend(found.iter().map(|f| format!("    - {f}")));
        }
    }
    let mut out = vec![format!(
        "{}: {} ways, {with_problems} with problems",
        room.name.as_str(),
        room.ways.len()
    )];
    out.extend(lines);
    let escapes: Vec<String> = c
        .problems
        .iter()
        .filter_map(|p| match p {
            Problem::Escape { at, side } => Some(format!(
                "  - out by the {} at ({:.0}, {:.0})",
                format!("{side:?}").to_lowercase(),
                at.0,
                at.1
            )),
            _ => None,
        })
        .collect();
    if escapes.is_empty() {
        out.push("escapes: none".into());
    } else {
        out.push(format!("escapes: {}", escapes.len()));
        out.extend(escapes);
    }
    let capped = c
        .problems
        .iter()
        .any(|p| matches!(p, Problem::Capped { .. }));
    out.push(format!(
        "steps: {} of {}{}",
        c.steps,
        c.budget,
        if capped { " (a search ran out)" } else { "" }
    ));
    out.join(
        "
",
    ) + "
"
}
