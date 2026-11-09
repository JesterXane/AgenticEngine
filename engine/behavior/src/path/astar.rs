//! A* over any [`Graph`], with integer costs and a total-order queue key.

use core::cmp::Reverse;
use std::collections::BinaryHeap;

use engine_core::state_hash::{StateHash, StateHasher};

use super::Graph;

/// An open-list entry. Keys compare by `f`, then `h`, then `node`, so no two different nodes
/// ever tie, and any correct priority queue pops them in the same order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    pub f: u64,
    pub h: u64,
    pub node: u32,
}

/// A priority queue that pops the smallest [`Key`].
pub trait OpenList {
    fn clear(&mut self);
    fn push(&mut self, key: Key);
    fn pop(&mut self) -> Option<Key>;
}

/// std's binary heap as an [`OpenList`].
#[derive(Clone, Debug, Default)]
pub struct BinaryHeapList(BinaryHeap<Reverse<Key>>);

impl OpenList for BinaryHeapList {
    fn clear(&mut self) {
        self.0.clear();
    }

    fn push(&mut self, key: Key) {
        self.0.push(Reverse(key));
    }

    fn pop(&mut self) -> Option<Key> {
        self.0.pop().map(|Reverse(k)| k)
    }
}

/// A found path: every node from start to goal, and its total cost.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Path {
    pub nodes: Vec<u32>,
    pub cost: u64,
}

impl StateHash for Path {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.nodes.hash_state(hasher);
        self.cost.hash_state(hasher);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathError {
    /// No path exists, or the start or goal can't be stood on.
    Unreachable,
    /// The search expanded `node_cap` nodes without reaching the goal.
    TooFar,
    /// The start or goal isn't a node of the graph.
    OutOfRange,
}

/// The cheapest path from `start` to `goal`, expanding at most `node_cap` nodes.
pub fn astar<G: Graph>(graph: &G, start: u32, goal: u32, node_cap: u32) -> Result<Path, PathError> {
    astar_with(graph, start, goal, node_cap, &mut BinaryHeapList::default())
}

/// [`astar`] with a given queue, cleared first.
pub fn astar_with<G: Graph, Q: OpenList>(
    graph: &G,
    start: u32,
    goal: u32,
    node_cap: u32,
    open: &mut Q,
) -> Result<Path, PathError> {
    let n = graph.node_count();
    if start >= n || goal >= n {
        return Err(PathError::OutOfRange);
    }
    if !graph.passable(start) || !graph.passable(goal) {
        return Err(PathError::Unreachable);
    }
    let mut g = vec![u64::MAX; n as usize];
    let mut parent = vec![u32::MAX; n as usize];
    let mut closed = vec![false; n as usize];
    let mut neighbors = Vec::new();
    let mut expanded = 0u32;
    open.clear();
    g[start as usize] = 0;
    let h = graph.heuristic(start, goal) as u64;
    open.push(Key {
        f: h,
        h,
        node: start,
    });
    while let Some(Key { node, .. }) = open.pop() {
        let at = node as usize;
        if closed[at] {
            continue;
        }
        if node == goal {
            let mut nodes = vec![goal];
            let mut back = goal;
            while back != start {
                back = parent[back as usize];
                nodes.push(back);
            }
            nodes.reverse();
            return Ok(Path { nodes, cost: g[at] });
        }
        if expanded == node_cap {
            return Err(PathError::TooFar);
        }
        expanded += 1;
        closed[at] = true;
        neighbors.clear();
        graph.neighbors(node, &mut neighbors);
        for &(next, step) in &neighbors {
            let to = next as usize;
            if closed[to] {
                continue;
            }
            let cost = g[at] + step as u64;
            if cost < g[to] {
                g[to] = cost;
                parent[to] = node;
                let h = graph.heuristic(next, goal) as u64;
                open.push(Key {
                    f: cost + h,
                    h,
                    node: next,
                });
            }
        }
    }
    Err(PathError::Unreachable)
}
