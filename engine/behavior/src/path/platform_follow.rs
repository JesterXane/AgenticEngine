//! Track I step 2, paths over the platformer graph and a follower that hands back movement intents
//! (`DECISIONS.md`, 2026-11-18, "Track I step 2, planning and following").
//!
//! A path runs between the spans under its two points (the span under the feet, or the nearest
//! within the creature's own height) and ends with a walk to the exact goal. The follower says each
//! step what the creature should do; the game's own controller turns that into motion. It asks for
//! a repath when the creature lands somewhere the plan didn't expect, when it has made no progress
//! for a while, or when the graph has been rebuilt.

use super::astar::{PathError, astar};
use super::platform::{LinkKind, PlatformGraph, SpanKind};
use engine_core::math::sqrt;

/// One move of a path: a link of the graph.
#[derive(Clone, Debug, PartialEq)]
pub struct Leg {
    pub kind: LinkKind,
    pub from: u32,
    pub to: u32,
    /// Where the move leaves `from` (a jump's take-off).
    pub leave: (f64, f64),
    /// Where it arrives on `to` (a jump's landing).
    pub arrive: (f64, f64),
}

/// A planned path: its legs, then a last stretch to `goal`.
#[derive(Clone, Debug, PartialEq)]
pub struct PlatformPath {
    pub legs: Vec<Leg>,
    pub goal: (f64, f64),
    /// The span the path starts on and the one it ends on.
    pub start_span: u32,
    pub goal_span: u32,
    /// Milliseconds, the sum of the legs' costs.
    pub cost: u64,
}

/// Why no path was planned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanError {
    /// No span is under or near the start.
    NoStart,
    /// No span is under or near the goal.
    NoGoal,
    /// The search failed.
    Search(PathError),
}

/// What the creature should do this step. Directions are -1 (left), 0 or 1 (right).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Intent {
    /// Move along the ground.
    Run(f64),
    /// Jump now, moving across this way.
    Jump(f64),
    /// In the air: hold this way.
    Air(f64),
    /// Climb along a wall or ceiling toward this point.
    Climb((f64, f64)),
    /// Fly toward this point.
    Fly((f64, f64)),
    /// Burrow toward this point.
    Burrow((f64, f64)),
    /// At the goal.
    Arrived,
    /// Plan again from here.
    Repath,
}

/// The follower's tuning.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlatformSettings {
    /// Within this distance of the goal the creature has arrived.
    pub arrive_radius: f64,
    /// Within this distance of a leg's take-off or meeting point it acts (jumps, moves on).
    pub point_radius: f64,
    /// A step makes progress when it brings the distance to the current point more than this
    /// below the nearest so far (updated every step, as the grid follower's is).
    pub min_progress: f64,
    /// After this many steps in a row without progress, the follower asks for a repath.
    pub blocked_steps: u32,
}

fn dist(p: (f64, f64), q: (f64, f64)) -> f64 {
    let (dx, dy) = (p.0 - q.0, p.1 - q.1);
    sqrt(dx * dx + dy * dy)
}

/// -1, 0 or 1.
fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// Ends closer than this count as on a span.
const MEET: f64 = 1.0;

impl PlatformGraph {
    /// The span under feet at `p`: a floor whose surface is at the feet or below them within the
    /// creature's height, its ends widened by half the creature's width (it stands on a floor until
    /// its box is clear of it); the nearest such. Otherwise the nearest other span (a wall, a
    /// ceiling, a zone) within the creature's height.
    pub fn span_under(&self, p: (f64, f64)) -> Option<u32> {
        let (w, h) = self.size();
        let half = w / 2.0;
        let mut best: Option<(f64, u32)> = None;
        for (i, s) in self.spans().iter().enumerate() {
            if s.kind != SpanKind::Floor || p.0 < s.a.0 - half || p.0 > s.b.0 + half {
                continue;
            }
            let x = p.0.clamp(s.a.0, s.b.0);
            let run = s.b.0 - s.a.0;
            let surface = if run <= 0.0 {
                s.a.1
            } else {
                s.a.1 + (s.b.1 - s.a.1) * (x - s.a.0) / run
            };
            let below = surface - p.1;
            if (-MEET..=h).contains(&below) && best.is_none_or(|(d, _)| below.abs() < d) {
                best = Some((below.abs(), i as u32));
            }
        }
        if let Some((_, i)) = best {
            return Some(i);
        }
        for (i, s) in self.spans().iter().enumerate() {
            let d = match s.kind {
                SpanKind::Floor => continue,
                SpanKind::Fly | SpanKind::Burrow => {
                    let dx = (s.a.0 - p.0).max(p.0 - s.b.0).max(0.0);
                    let dy = (s.a.1 - p.1).max(p.1 - s.b.1).max(0.0);
                    sqrt(dx * dx + dy * dy)
                }
                SpanKind::Wall { .. } | SpanKind::Ceiling => {
                    let (vx, vy) = (s.b.0 - s.a.0, s.b.1 - s.a.1);
                    let len2 = vx * vx + vy * vy;
                    let t = if len2 > 0.0 {
                        (((p.0 - s.a.0) * vx + (p.1 - s.a.1) * vy) / len2).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    dist(p, (s.a.0 + vx * t, s.a.1 + vy * t))
                }
            };
            if d <= h && best.is_none_or(|(b, _)| d < b) {
                best = Some((d, i as u32));
            }
        }
        best.map(|(_, i)| i)
    }

    /// The quickest path from feet at `from` to `to`, searching at most `node_cap` nodes.
    pub fn plan(
        &self,
        from: (f64, f64),
        to: (f64, f64),
        node_cap: u32,
    ) -> Result<PlatformPath, PlanError> {
        let start = self.span_under(from).ok_or(PlanError::NoStart)?;
        let goal = self.span_under(to).ok_or(PlanError::NoGoal)?;
        let found = astar(self, start, goal, node_cap).map_err(PlanError::Search)?;
        let legs = found
            .nodes
            .windows(2)
            .map(|pair| {
                let link = self
                    .links_from(pair[0])
                    .filter(|l| l.to == pair[1])
                    .min_by_key(|l| l.cost)
                    .expect("A* only steps along links");
                Leg {
                    kind: link.kind,
                    from: link.from,
                    to: link.to,
                    leave: link.leave,
                    arrive: link.arrive,
                }
            })
            .collect();
        Ok(PlatformPath {
            legs,
            goal: to,
            start_span: start,
            goal_span: goal,
            cost: found.cost,
        })
    }
}

/// Follows a [`PlatformPath`], one intent a step.
#[derive(Clone, Debug)]
pub struct PlatformFollower {
    path: PlatformPath,
    settings: PlatformSettings,
    fingerprint: u64,
    /// The leg being followed; `legs.len()` is the last stretch to the goal.
    leg: usize,
    /// In the air on the current leg, and whether it has left the ground yet.
    air: Option<bool>,
    /// What the progress count is measured against: the leg and whether in the air.
    watching: (usize, bool),
    nearest: f64,
    stalled: u32,
}

impl PlatformFollower {
    /// A follower of `path`, planned over `graph`.
    pub fn new(
        path: PlatformPath,
        settings: PlatformSettings,
        graph: &PlatformGraph,
    ) -> PlatformFollower {
        PlatformFollower {
            path,
            settings,
            fingerprint: graph.fingerprint(),
            leg: 0,
            air: None,
            watching: (0, false),
            nearest: f64::INFINITY,
            stalled: 0,
        }
    }

    /// The path being followed.
    pub fn path(&self) -> &PlatformPath {
        &self.path
    }

    /// The leg being followed, by index; the legs' count once on the last stretch.
    pub fn leg(&self) -> usize {
        self.leg
    }

    /// This step's intent for a creature with feet at `feet`, `grounded` if it stands on
    /// something, in `graph`.
    pub fn step(&mut self, graph: &PlatformGraph, feet: (f64, f64), grounded: bool) -> Intent {
        if graph.fingerprint() != self.fingerprint {
            return Intent::Repath;
        }
        let s = self.settings;
        if let Some(left) = self.air {
            let leg = &self.path.legs[self.leg];
            let dir = sign(leg.arrive.0 - leg.leave.0);
            if !grounded || !left {
                self.air = Some(left || !grounded);
                let arrive = leg.arrive;
                return self.watch(feet, arrive, Intent::Air(dir));
            }
            if graph.span_under(feet) != Some(leg.to) {
                return Intent::Repath;
            }
            self.air = None;
            self.leg += 1;
        }
        while self.leg < self.path.legs.len() {
            let leg = self.path.legs[self.leg].clone();
            let on_from = graph.spans()[leg.from as usize].kind;
            match leg.kind {
                LinkKind::Walk => {
                    if graph.span_under(feet) == Some(leg.to)
                        || (feet.0 - leg.leave.0).abs() <= s.point_radius
                    {
                        self.leg += 1;
                        continue;
                    }
                    return self.watch(feet, leg.leave, Intent::Run(sign(leg.leave.0 - feet.0)));
                }
                LinkKind::Jump => {
                    let dir = sign(leg.arrive.0 - leg.leave.0);
                    if grounded && (feet.0 - leg.leave.0).abs() <= s.point_radius {
                        self.air = Some(false);
                        return Intent::Jump(dir);
                    }
                    return self.watch(feet, leg.leave, Intent::Run(sign(leg.leave.0 - feet.0)));
                }
                LinkKind::Fall => {
                    let dir = sign(leg.arrive.0 - leg.leave.0);
                    if !grounded {
                        self.air = Some(true);
                        return self.watch(feet, leg.arrive, Intent::Air(dir));
                    }
                    let past = (feet.0 - leg.leave.0) * dir >= -s.point_radius;
                    let way = if past {
                        dir
                    } else {
                        sign(leg.leave.0 - feet.0)
                    };
                    return self.watch(feet, leg.leave, Intent::Run(way));
                }
                LinkKind::Cling => {
                    if dist(feet, leg.leave) <= s.point_radius {
                        self.leg += 1;
                        continue;
                    }
                    let intent = if on_from == SpanKind::Floor {
                        Intent::Run(sign(leg.leave.0 - feet.0))
                    } else {
                        Intent::Climb(leg.leave)
                    };
                    return self.watch(feet, leg.leave, intent);
                }
                LinkKind::Fly | LinkKind::Burrow => {
                    if dist(feet, leg.arrive) <= s.point_radius {
                        self.leg += 1;
                        continue;
                    }
                    let intent = if leg.kind == LinkKind::Fly {
                        Intent::Fly(leg.arrive)
                    } else {
                        Intent::Burrow(leg.arrive)
                    };
                    return self.watch(feet, leg.arrive, intent);
                }
            }
        }
        // The last stretch, on the goal's span.
        let goal = self.path.goal;
        let on = graph.spans()[self.path.goal_span as usize].kind;
        let arrived = match on {
            SpanKind::Floor => (feet.0 - goal.0).abs() <= s.arrive_radius,
            _ => dist(feet, goal) <= s.arrive_radius,
        };
        if arrived {
            return Intent::Arrived;
        }
        let intent = match on {
            SpanKind::Floor => Intent::Run(sign(goal.0 - feet.0)),
            SpanKind::Wall { .. } | SpanKind::Ceiling => Intent::Climb(goal),
            SpanKind::Fly => Intent::Fly(goal),
            SpanKind::Burrow => Intent::Burrow(goal),
        };
        self.watch(feet, goal, intent)
    }

    /// `intent`, unless the creature has made no progress toward `point` for too long.
    fn watch(&mut self, feet: (f64, f64), point: (f64, f64), intent: Intent) -> Intent {
        let now = (self.leg, self.air.is_some());
        if now != self.watching {
            self.watching = now;
            self.nearest = f64::INFINITY;
            self.stalled = 0;
        }
        let d = dist(feet, point);
        if d < self.nearest - self.settings.min_progress {
            self.stalled = 0;
        } else {
            self.stalled += 1;
        }
        self.nearest = self.nearest.min(d);
        if self.stalled >= self.settings.blocked_steps {
            return Intent::Repath;
        }
        intent
    }
}

impl PlatformGraph {
    /// Every span reachable from `start` at a cost of at most `limit` milliseconds, with its
    /// cheapest cost, by span index (Dijkstra; ties settle by node).
    pub fn reachable(&self, start: u32, limit: u64) -> Vec<(u32, u64)> {
        use std::cmp::Reverse;
        use std::collections::BinaryHeap;
        let mut best = vec![u64::MAX; self.spans().len()];
        let mut heap = BinaryHeap::new();
        best[start as usize] = 0;
        heap.push(Reverse((0u64, start)));
        while let Some(Reverse((cost, node))) = heap.pop() {
            if cost > best[node as usize] {
                continue;
            }
            for link in self.links_from(node) {
                let next = cost.saturating_add(link.cost as u64);
                if next <= limit && next < best[link.to as usize] {
                    best[link.to as usize] = next;
                    heap.push(Reverse((next, link.to)));
                }
            }
        }
        best.iter()
            .enumerate()
            .filter(|(_, c)| **c != u64::MAX)
            .map(|(i, &c)| (i as u32, c))
            .collect()
    }
}
