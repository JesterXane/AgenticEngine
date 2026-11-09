//! String-pulling: dropping the waypoints a straight line can skip.

use super::grid::NavGrid;

/// Whether the straight segment between the centres of two cells crosses only passable cells.
/// Every cell the segment passes through is checked; where it passes exactly through a cell
/// corner, both cells beside the corner must be passable too, as with the search's rule
/// against cutting corners. Exact integer arithmetic.
pub fn line_of_sight(grid: &NavGrid, from: u32, to: u32) -> bool {
    let (ax, ay) = grid.cell(from);
    let (bx, by) = grid.cell(to);
    let (mut x, mut y) = (ax as i64, ay as i64);
    let (dx, dy) = (bx as i64 - x, by as i64 - y);
    let (nx, ny) = (dx.abs(), dy.abs());
    let (sx, sy) = (dx.signum(), dy.signum());
    if !grid.passable_at(x, y) {
        return false;
    }
    let (mut ix, mut iy) = (0i64, 0i64);
    while ix < nx || iy < ny {
        // The segment crosses the next vertical edge at (0.5 + ix) / nx of the way and the next
        // horizontal edge at (0.5 + iy) / ny; compare without dividing.
        let vertical = (1 + 2 * ix) * ny;
        let horizontal = (1 + 2 * iy) * nx;
        if vertical == horizontal {
            if !grid.passable_at(x + sx, y) || !grid.passable_at(x, y + sy) {
                return false;
            }
            x += sx;
            y += sy;
            ix += 1;
            iy += 1;
        } else if vertical < horizontal {
            x += sx;
            ix += 1;
        } else {
            y += sy;
            iy += 1;
        }
        if !grid.passable_at(x, y) {
            return false;
        }
    }
    true
}

/// `path` with every waypoint dropped that a straight line from the last kept one can skip
/// ([`line_of_sight`] on `grid`, so on an inflated grid the line keeps that clearance). The
/// first and last nodes are kept. Cell costs are not weighed: a shortcut may cross cells that
/// cost more than the path it replaces.
pub fn smooth(grid: &NavGrid, path: &[u32]) -> Vec<u32> {
    let Some((&first, rest)) = path.split_first() else {
        return Vec::new();
    };
    let mut out = vec![first];
    let mut anchor = first;
    for (k, &node) in rest.iter().enumerate() {
        let Some(&after) = rest.get(k + 1) else {
            break;
        };
        if !line_of_sight(grid, anchor, after) {
            out.push(node);
            anchor = node;
        }
    }
    if let Some(&last) = rest.last() {
        out.push(last);
    }
    out
}
