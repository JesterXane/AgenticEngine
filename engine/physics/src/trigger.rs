//! Triggers. Their shapes (track B4a; `DECISIONS.md`, 2026-11-17, "Track B4a, trigger shapes"):
//! boxes, circles and convex polygons in whole world units, tested exactly (in i128) against
//! actors' boxes. A box is inside a shape only where they share area, as solids' boxes overlap:
//! touching an edge or a circle's rim doesn't count, and a box of no size counts only strictly
//! inside. The set of them (track B4b, "Track B4b, the trigger set"): [`Triggers`], reporting
//! actors entering, staying in and leaving each trigger.

use engine_core::vec::IVec2;

use crate::aabb::{Aabb, Span};

/// A circle: an integer centre and a radius of 0 or more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Circle {
    centre: IVec2,
    radius: i32,
}

impl Circle {
    /// An error if `radius` is negative.
    pub fn new(centre: IVec2, radius: i32) -> Result<Circle, String> {
        if radius < 0 {
            return Err(format!("a circle's radius can't be negative: {radius}"));
        }
        Ok(Circle { centre, radius })
    }

    pub fn centre(&self) -> IVec2 {
        self.centre
    }

    pub fn radius(&self) -> i32 {
        self.radius
    }
}

/// A convex polygon: its corners in either winding, checked when made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConvexPolygon {
    corners: Vec<IVec2>,
}

fn cross(a: (i128, i128), b: (i128, i128)) -> i128 {
    a.0 * b.1 - a.1 * b.0
}

fn edge(p: IVec2, q: IVec2) -> (i128, i128) {
    (q.x as i128 - p.x as i128, q.y as i128 - p.y as i128)
}

/// How many times the sign of `values` changes going round once, zeros skipped.
fn sign_changes(values: impl Iterator<Item = i128>) -> usize {
    let signs: Vec<i128> = values.filter(|v| *v != 0).map(i128::signum).collect();
    (0..signs.len())
        .filter(|&i| signs[i] != signs[(i + 1) % signs.len()])
        .count()
}

impl ConvexPolygon {
    /// The polygon through `corners`, clockwise or counter-clockwise. An error unless there are at
    /// least 3, not all in a line, every turn goes the same way (corners in a line along a side
    /// are allowed) and the outline goes round once (a star drawn in one stroke turns one way but
    /// goes round twice).
    pub fn new(corners: Vec<IVec2>) -> Result<ConvexPolygon, String> {
        let n = corners.len();
        if n < 3 {
            return Err(format!("a polygon needs at least 3 corners, not {n}"));
        }
        let edges: Vec<(i128, i128)> = (0..n)
            .map(|i| edge(corners[i], corners[(i + 1) % n]))
            .collect();
        let turns: Vec<i128> = (0..n)
            .map(|i| cross(edges[i], edges[(i + 1) % n]))
            .collect();
        let left = turns.iter().any(|t| *t > 0);
        let right = turns.iter().any(|t| *t < 0);
        if !left && !right {
            return Err(format!(
                "a polygon's corners are all in a line: {corners:?}"
            ));
        }
        if left && right {
            return Err(format!("a polygon must be convex: {corners:?}"));
        }
        let round_once = sign_changes(edges.iter().map(|e| e.0)) <= 2
            && sign_changes(edges.iter().map(|e| e.1)) <= 2;
        if !round_once {
            return Err(format!(
                "a polygon's outline must go round once: {corners:?}"
            ));
        }
        Ok(ConvexPolygon { corners })
    }

    pub fn corners(&self) -> &[IVec2] {
        &self.corners
    }
}

/// A trigger's area.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TriggerShape {
    Box(Aabb),
    Circle(Circle),
    Polygon(ConvexPolygon),
}

/// The box from `min` to `max` (i64), held to what an [`Aabb`] can hold.
fn clamped_box(min: (i64, i64), max: (i64, i64)) -> Aabb {
    let fit = |v: i64| v.clamp(i32::MIN as i64, i32::MAX as i64);
    let (x0, y0) = (fit(min.0), fit(min.1));
    let size = |lo: i64, hi: i64| fit(fit(hi) - lo).max(0) as i32;
    Aabb::new(
        IVec2::new(x0 as i32, y0 as i32),
        IVec2::new(size(x0, max.0), size(y0, max.1)),
    )
}

impl TriggerShape {
    /// Whether `aabb` shares area with the shape.
    pub fn overlaps(&self, aabb: &Aabb) -> bool {
        match self {
            TriggerShape::Box(b) => b.overlaps(aabb),
            TriggerShape::Circle(c) => {
                // The box's nearest point to the centre lies strictly inside the rim.
                let s = Span::of(aabb);
                let (cx, cy) = (c.centre.x as i64, c.centre.y as i64);
                let dx = (cx - cx.clamp(s.x0, s.x1)) as i128;
                let dy = (cy - cy.clamp(s.y0, s.y1)) as i128;
                let r = c.radius as i128;
                dx * dx + dy * dy < r * r
            }
            TriggerShape::Polygon(p) => {
                // Separating axes: the box's two and each side's normal. They share area unless
                // some axis's projections meet at most at a point.
                let s = Span::of(aabb);
                let box_corners = [(s.x0, s.y0), (s.x1, s.y0), (s.x1, s.y1), (s.x0, s.y1)];
                let n = p.corners.len();
                let normals = (0..n)
                    .map(|i| {
                        let (ex, ey) = edge(p.corners[i], p.corners[(i + 1) % n]);
                        (-ey, ex)
                    })
                    .filter(|&(x, y)| x != 0 || y != 0)
                    .chain([(1, 0), (0, 1)]);
                let span = |axis: (i128, i128), points: &mut dyn Iterator<Item = (i64, i64)>| {
                    let (mut lo, mut hi) = (i128::MAX, i128::MIN);
                    for (x, y) in points {
                        let d = axis.0 * x as i128 + axis.1 * y as i128;
                        (lo, hi) = (lo.min(d), hi.max(d));
                    }
                    (lo, hi)
                };
                normals.into_iter().all(|axis| {
                    let (a0, a1) = span(axis, &mut box_corners.into_iter());
                    let mut corners = p.corners.iter().map(|c| (c.x as i64, c.y as i64));
                    let (b0, b1) = span(axis, &mut corners);
                    a0 < b1 && b0 < a1
                })
            }
        }
    }

    /// Whether `other` shares area with the shape (track H step 1; `DECISIONS.md`, 2026-11-18,
    /// "Track H step 1: the shape file, layer names and overlap"), by [`TriggerShape::overlaps`]'s
    /// rule: touching an edge, rim or corner doesn't count, and a shape of no size counts only
    /// strictly inside. Exact, in i128.
    pub fn intersects(&self, other: &TriggerShape) -> bool {
        use TriggerShape::{Box, Circle, Polygon};
        match (self, other) {
            (Box(b), shape) | (shape, Box(b)) => shape.overlaps(b),
            (Circle(a), Circle(b)) => {
                let dx = a.centre.x as i128 - b.centre.x as i128;
                let dy = a.centre.y as i128 - b.centre.y as i128;
                let r = a.radius as i128 + b.radius as i128;
                dx * dx + dy * dy < r * r
            }
            (Polygon(a), Polygon(b)) => polygons_meet(&a.corners, &b.corners),
            (Circle(c), Polygon(p)) | (Polygon(p), Circle(c)) => circle_meets_polygon(c, p),
        }
    }

    /// The smallest box holding the shape (held to what an [`Aabb`] can hold).
    pub fn bounds(&self) -> Aabb {
        match self {
            TriggerShape::Box(b) => *b,
            TriggerShape::Circle(c) => {
                let (x, y, r) = (c.centre.x as i64, c.centre.y as i64, c.radius as i64);
                clamped_box((x - r, y - r), (x + r, y + r))
            }
            TriggerShape::Polygon(p) => {
                let xs = p.corners.iter().map(|c| c.x as i64);
                let ys = p.corners.iter().map(|c| c.y as i64);
                let (x0, x1) = (xs.clone().min().unwrap_or(0), xs.max().unwrap_or(0));
                let (y0, y1) = (ys.clone().min().unwrap_or(0), ys.max().unwrap_or(0));
                clamped_box((x0, y0), (x1, y1))
            }
        }
    }
}

/// A trigger's slot: its index in the set, reused once it is removed (see [`TriggerHandle`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TriggerId(pub u32);

/// A trigger's handle (track B4b): its slot and the slot's generation. Once the trigger is
/// removed the handle is stale, and using it is an error: a panic in debug builds, ignored in
/// release.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TriggerHandle {
    id: TriggerId,
    generation: u32,
}

impl TriggerHandle {
    /// The trigger's slot, as events name it.
    pub fn id(self) -> TriggerId {
        self.id
    }
}

/// A trigger: its area, and the actor layers it reports (an actor is seen when its layer meets
/// `mask`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trigger {
    pub shape: TriggerShape,
    pub mask: u32,
}

/// An actor as a step gives it: the game's key for it, its box and its layers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TriggerActor {
    pub key: u64,
    pub aabb: Aabb,
    pub layer: u32,
}

/// What happened between a trigger and an actor this step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TriggerPhase {
    /// It was inside and is no longer (or the trigger was removed, disabled or moved away, or
    /// the actor was not given).
    Exit,
    /// It came inside this step.
    Enter,
    /// It was inside and still is.
    Stay,
}

/// One trigger's news about one actor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TriggerEvent {
    pub trigger: TriggerId,
    pub actor: u64,
    pub phase: TriggerPhase,
}

#[derive(Clone, Debug)]
struct TriggerSlot {
    trigger: Trigger,
    generation: u32,
    live: bool,
    enabled: bool,
}

/// The triggers of a level (track B4b; `DECISIONS.md`, 2026-11-17, "Track B4b, the trigger set"):
/// each step, [`Triggers::step`] takes the game's actors and reports who entered, stayed in and
/// left each trigger, every enter matched by an exit.
#[derive(Clone, Debug, Default)]
pub struct Triggers {
    slots: Vec<TriggerSlot>,
    /// Who was inside which trigger after the last step.
    inside: std::collections::BTreeSet<(TriggerId, u64)>,
    /// Exits owed by triggers removed or disabled since the last step.
    owed: Vec<(TriggerId, u64)>,
}

impl Triggers {
    pub fn new() -> Self {
        Triggers::default()
    }

    /// Whether `handle` names a live trigger; an error otherwise (a panic in debug builds).
    fn check(&self, handle: TriggerHandle) -> bool {
        let ok = self.is_live(handle);
        debug_assert!(ok, "a stale trigger handle: {handle:?}");
        ok
    }

    /// Moves everyone inside trigger `id` to the exits owed at the next step.
    fn owe_exits(&mut self, id: TriggerId) {
        let gone: Vec<(TriggerId, u64)> = self
            .inside
            .range((id, 0)..=(id, u64::MAX))
            .copied()
            .collect();
        for pair in gone {
            self.inside.remove(&pair);
            self.owed.push(pair);
        }
    }

    /// Adds `trigger`, enabled, in the lowest free slot (or a new one), and gives its handle.
    pub fn add(&mut self, trigger: Trigger) -> TriggerHandle {
        let i = match self.slots.iter().position(|s| !s.live) {
            Some(i) => {
                let slot = &mut self.slots[i];
                slot.trigger = trigger;
                slot.generation = slot.generation.wrapping_add(1);
                slot.live = true;
                slot.enabled = true;
                i
            }
            None => {
                self.slots.push(TriggerSlot {
                    trigger,
                    generation: 0,
                    live: true,
                    enabled: true,
                });
                self.slots.len() - 1
            }
        };
        TriggerHandle {
            id: TriggerId(i as u32),
            generation: self.slots[i].generation,
        }
    }

    /// Removes a trigger: everyone inside it exits at the next step, and its slot is free.
    pub fn remove(&mut self, handle: TriggerHandle) {
        if !self.check(handle) {
            return;
        }
        self.owe_exits(handle.id);
        self.slots[handle.id.0 as usize].live = false;
    }

    /// Turns a trigger on or off: off, everyone inside exits at the next step and no one enters.
    pub fn set_enabled(&mut self, handle: TriggerHandle, enabled: bool) {
        if !self.check(handle) {
            return;
        }
        if !enabled {
            self.owe_exits(handle.id);
        }
        self.slots[handle.id.0 as usize].enabled = enabled;
    }

    /// Gives a trigger a new area (moving it); who is inside is found again at the next step.
    pub fn set_shape(&mut self, handle: TriggerHandle, shape: TriggerShape) {
        if self.check(handle) {
            self.slots[handle.id.0 as usize].trigger.shape = shape;
        }
    }

    /// Whether `handle` names a trigger that hasn't been removed.
    pub fn is_live(&self, handle: TriggerHandle) -> bool {
        self.slots
            .get(handle.id.0 as usize)
            .is_some_and(|s| s.live && s.generation == handle.generation)
    }

    /// Whether `handle` names a live, enabled trigger.
    pub fn is_enabled(&self, handle: TriggerHandle) -> bool {
        self.is_live(handle) && self.slots[handle.id.0 as usize].enabled
    }

    /// The trigger `handle` names, if it is live.
    pub fn get(&self, handle: TriggerHandle) -> Option<&Trigger> {
        self.is_live(handle)
            .then(|| &self.slots[handle.id.0 as usize].trigger)
    }

    /// The live, enabled triggers, by slot.
    pub fn live(&self) -> impl Iterator<Item = (TriggerId, &Trigger)> {
        self.slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.live && s.enabled)
            .map(|(i, s)| (TriggerId(i as u32), &s.trigger))
    }

    /// One step: who of `actors` is inside each live, enabled trigger (its mask meeting the
    /// actor's layer, the actor's box sharing area with its shape), as events sorted by trigger,
    /// then actor key, then exit before enter before stay. Panics if a key is given twice.
    pub fn step(&mut self, actors: &[TriggerActor]) -> Vec<TriggerEvent> {
        let mut keys: Vec<u64> = actors.iter().map(|a| a.key).collect();
        keys.sort_unstable();
        if let Some(w) = keys.windows(2).find(|w| w[0] == w[1]) {
            panic!("actor key {} was given twice in one step", w[0]);
        }
        let mut now = std::collections::BTreeSet::new();
        for (id, trigger) in self.live() {
            for actor in actors {
                if actor.layer & trigger.mask != 0 && trigger.shape.overlaps(&actor.aabb) {
                    now.insert((id, actor.key));
                }
            }
        }
        let event = |(trigger, actor): (TriggerId, u64), phase| TriggerEvent {
            trigger,
            actor,
            phase,
        };
        let mut events: Vec<TriggerEvent> = self
            .owed
            .drain(..)
            .map(|pair| event(pair, TriggerPhase::Exit))
            .collect();
        events.extend(
            self.inside
                .difference(&now)
                .map(|&pair| event(pair, TriggerPhase::Exit)),
        );
        events.extend(now.iter().map(|&pair| {
            let phase = if self.inside.contains(&pair) {
                TriggerPhase::Stay
            } else {
                TriggerPhase::Enter
            };
            event(pair, phase)
        }));
        events.sort_by_key(|e| (e.trigger, e.actor, e.phase));
        self.inside = now;
        events
    }
}

/// Each side's outward-or-inward normal of a polygon's corners (zero-length sides left out).
fn side_normals(corners: &[IVec2]) -> impl Iterator<Item = (i128, i128)> + '_ {
    let n = corners.len();
    (0..n)
        .map(move |i| {
            let (ex, ey) = edge(corners[i], corners[(i + 1) % n]);
            (-ey, ex)
        })
        .filter(|&(x, y)| x != 0 || y != 0)
}

/// The span of `points` along `axis`.
fn span_along(axis: (i128, i128), points: &[IVec2]) -> (i128, i128) {
    points.iter().fold((i128::MAX, i128::MIN), |(lo, hi), p| {
        let d = axis.0 * p.x as i128 + axis.1 * p.y as i128;
        (lo.min(d), hi.max(d))
    })
}

/// Whether two convex polygons share area: no side's normal of either separates them, the
/// projections meeting at most at a point counting as separated.
fn polygons_meet(a: &[IVec2], b: &[IVec2]) -> bool {
    side_normals(a).chain(side_normals(b)).all(|axis| {
        let (a0, a1) = span_along(axis, a);
        let (b0, b1) = span_along(axis, b);
        a0 < b1 && b0 < a1
    })
}

/// Whether a circle shares area with a convex polygon: its centre strictly inside, or some side
/// nearer the centre than the radius (squared distances compared exactly).
fn circle_meets_polygon(c: &Circle, p: &ConvexPolygon) -> bool {
    let corners = &p.corners;
    let n = corners.len();
    let (px, py) = (c.centre.x as i128, c.centre.y as i128);
    let r2 = c.radius as i128 * c.radius as i128;
    // Strictly inside: on the same strict side of every side of some length (either winding).
    let sides: Vec<i128> = (0..n)
        .map(|i| (corners[i], edge(corners[i], corners[(i + 1) % n])))
        .filter(|&(_, e)| e != (0, 0))
        .map(|(a, e)| cross(e, (px - a.x as i128, py - a.y as i128)))
        .collect();
    if sides.iter().all(|s| *s > 0) || sides.iter().all(|s| *s < 0) {
        return true;
    }
    (0..n).any(|i| {
        let a = corners[i];
        let b = corners[(i + 1) % n];
        let e = edge(a, b);
        let ap = (px - a.x as i128, py - a.y as i128);
        let along = e.0 * ap.0 + e.1 * ap.1;
        let len2 = e.0 * e.0 + e.1 * e.1;
        if len2 == 0 || along <= 0 {
            ap.0 * ap.0 + ap.1 * ap.1 < r2
        } else if along >= len2 {
            let bp = (px - b.x as i128, py - b.y as i128);
            bp.0 * bp.0 + bp.1 * bp.1 < r2
        } else {
            let c = cross(e, ap);
            c * c < r2 * len2
        }
    })
}
