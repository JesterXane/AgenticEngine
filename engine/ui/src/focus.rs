//! Automatic focus moves (`DECISIONS.md`, "Track G, M1 UI ...": automatic pad focus with
//! overrides, a fixed tie-break, no wrap). My rules, from Godot's "closest Control in that
//! direction" fallback:
//!
//! - A candidate lies that way when its centre is past the current centre in that direction.
//! - Candidates overlapping the current widget across the direction (the same row or column)
//!   come first; among each group, the smallest gap between facing edges along the direction
//!   plus twice the distance across wins.
//! - Ties go to the smaller distance across, then to the earlier widget in tree order.
//! - Wrapping (off unless the screen asks): with nothing that way, the farthest candidate the
//!   other way, overlapping ones first, then by distance across.

use crate::spec::Direction;
use crate::style::Rect;

/// How much centres must differ to count as "that way", in logical pixels.
const EPSILON: f64 = 1e-6;

/// `rect` relative to `from` in `direction`: the signed centre offset along it, the gap
/// between facing edges along it (at least 0), and the distance across (0 when overlapping).
fn measure(from: &Rect, rect: &Rect, direction: Direction) -> (f64, f64, f64) {
    let (fc, rc) = (from.center(), rect.center());
    let rows = span_gap(from.y, from.bottom(), rect.y, rect.bottom());
    let columns = span_gap(from.x, from.right(), rect.x, rect.right());
    let (offset, gap, across) = match direction {
        Direction::Right => (rc.0 - fc.0, rect.x - from.right(), rows),
        Direction::Left => (fc.0 - rc.0, from.x - rect.right(), rows),
        Direction::Down => (rc.1 - fc.1, rect.y - from.bottom(), columns),
        Direction::Up => (fc.1 - rc.1, from.y - rect.bottom(), columns),
    };
    (offset, gap.max(0.0), across)
}

/// The distance between two spans, 0 when they overlap.
fn span_gap(a0: f64, a1: f64, b0: f64, b1: f64) -> f64 {
    (b0 - a1).max(a0 - b1).max(0.0)
}

fn opposite(direction: Direction) -> Direction {
    match direction {
        Direction::Up => Direction::Down,
        Direction::Down => Direction::Up,
        Direction::Left => Direction::Right,
        Direction::Right => Direction::Left,
    }
}

/// (overlapping first, score, distance across, tree order)
type Key = (bool, f64, f64, usize);

fn best(keys: impl Iterator<Item = Key>) -> Option<usize> {
    keys.min_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.total_cmp(&b.1))
            .then(a.2.total_cmp(&b.2))
            .then(a.3.cmp(&b.3))
    })
    .map(|k| k.3)
}

/// The index (into `candidates`, which are in tree order) of the widget a move from `from` in
/// `direction` focuses, or `None`. `candidates` should not include the current widget.
pub fn nearest(
    from: &Rect,
    direction: Direction,
    candidates: &[Rect],
    wrap: bool,
) -> Option<usize> {
    let ahead = best(candidates.iter().enumerate().filter_map(|(i, rect)| {
        let (offset, gap, across) = measure(from, rect, direction);
        (offset > EPSILON).then_some((across > 0.0, gap + 2.0 * across, across, i))
    }));
    if ahead.is_some() || !wrap {
        return ahead;
    }
    // Wrapping: the farthest the other way.
    best(candidates.iter().enumerate().filter_map(|(i, rect)| {
        let (offset, _, across) = measure(from, rect, opposite(direction));
        (offset > EPSILON).then_some((across > 0.0, 2.0 * across - offset, across, i))
    }))
}
