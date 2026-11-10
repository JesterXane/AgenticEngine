//! The dynamic actor grid: rebuilt each step from the game's actors, it answers which actors
//! overlap a box. Actors never block each other; this is how they find each other.

use crate::aabb::{Aabb, Span};

/// A dense uniform grid over `bounds`, in Meat Grinder's flat `head` and `next` arrays
/// (`engine/gore/solver.js`, `collideParticles`). Actors outside the bounds are kept in the edge
/// cells, so they are still found, only more slowly. Results are sorted by key, so neither
/// insertion order nor cell size changes them.
///
/// `K` names an actor: any copyable, ordered key, so the grid doesn't depend on how a game stores
/// its entities (`DECISIONS.md`, "ECS Phase 6, the engine port": an ECS game uses `Entity`).
#[derive(Clone, Debug)]
pub struct ActorGrid<K> {
    x0: i64,
    y0: i64,
    cell: i64,
    cols: i64,
    rows: i64,
    /// The first entry in each cell, or -1.
    head: Vec<i32>,
    /// The next entry in the same cell, or -1.
    next: Vec<i32>,
    /// Which item each entry lists.
    entry_item: Vec<u32>,
    items: Vec<(K, Span, u32)>,
}

impl<K: Copy + Ord> ActorGrid<K> {
    /// An empty grid. Panics if `cell` is below 1.
    pub fn new(bounds: Aabb, cell: i32) -> Self {
        assert!(cell >= 1, "the grid cell must be at least 1 unit: {cell}");
        let b = Span::of(&bounds);
        let cell = cell as i64;
        let cols = (b.x1 - b.x0).div_euclid(cell) + 1;
        let rows = (b.y1 - b.y0).div_euclid(cell) + 1;
        ActorGrid {
            x0: b.x0,
            y0: b.y0,
            cell,
            cols,
            rows,
            head: vec![-1; (cols * rows) as usize],
            next: Vec::new(),
            entry_item: Vec::new(),
            items: Vec::new(),
        }
    }

    /// Removes every actor, keeping the memory.
    pub fn clear(&mut self) {
        self.head.fill(-1);
        self.next.clear();
        self.entry_item.clear();
        self.items.clear();
    }

    /// The number of actors inserted since the last clear.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Adds an actor's box on the layers in `layer`.
    pub fn insert(&mut self, key: K, aabb: Aabb, layer: u32) {
        let item = self.items.len() as u32;
        let s = Span::of(&aabb);
        self.items.push((key, s, layer));
        let (c0, c1, r0, r1) = self.cells(&s);
        for cy in r0..=r1 {
            for cx in c0..=c1 {
                let c = (cy * self.cols + cx) as usize;
                self.next.push(self.head[c]);
                self.entry_item.push(item);
                self.head[c] = (self.next.len() - 1) as i32;
            }
        }
    }

    /// Every actor on a layer in `mask` whose box overlaps `aabb` (touching doesn't count),
    /// sorted by key, each once.
    pub fn query(&self, aabb: &Aabb, mask: u32) -> Vec<K> {
        let s = Span::of(aabb);
        let (c0, c1, r0, r1) = self.cells(&s);
        let mut found = Vec::new();
        for cy in r0..=r1 {
            for cx in c0..=c1 {
                let mut e = self.head[(cy * self.cols + cx) as usize];
                while e >= 0 {
                    let (key, span, layer) = self.items[self.entry_item[e as usize] as usize];
                    if layer & mask != 0 && span.overlaps(&s) {
                        found.push(key);
                    }
                    e = self.next[e as usize];
                }
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    }

    /// The cells the closed extent of `s` touches, clamped to the grid, inclusive.
    fn cells(&self, s: &Span) -> (i64, i64, i64, i64) {
        let cx = |v: i64| (v - self.x0).div_euclid(self.cell).clamp(0, self.cols - 1);
        let cy = |v: i64| (v - self.y0).div_euclid(self.cell).clamp(0, self.rows - 1);
        (cx(s.x0), cx(s.x1), cy(s.y0), cy(s.y1))
    }
}
