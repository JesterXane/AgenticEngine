//! The camera (`DECISIONS.md`, "Camera"), built from all 22 techniques in Itay Keren's
//! "Scroll Back: The Theory and Practice of Cameras in Side-Scrollers" (2015,
//! https://www.gamedeveloper.com/design/scroll-back-the-theory-and-practice-of-cameras-in-side-scrollers).
//! Technique names below are his glossary's.
//!
//! **Mode** ([`CameraMode`], set by the game): *follow* runs the pipeline below;
//! *auto-scroll* moves the goal at a set velocity; *camera-path* sets the goal from a track
//! sampled at the lead's x or y; *cinematic-paths* play a track on their own playhead,
//! ignoring edges, then hand back to following. A new mode only moves the goal, so the axis
//! smoothing carries the camera there.
//!
//! **Follow**, each step:
//! 1. **Focus:** the weighted mean of the targets (*position-averaging*; one target is
//!    *position-locking*), then per axis plus the lead's velocity × `lookahead`
//!    (*projected-focus*), plus `forward` (*static-forward-focus*), plus `dual_forward` × the
//!    lead's facing (*dual-forward-focus*; the lead is the first target, facing 0 keeps the
//!    last side), plus the lead's `aim` × `aim_distance` (*target-focus*). Then *cue-focus*:
//!    each cue pulls
//!    (weight > 0) or pushes (weight < 0) the focus toward itself by `weight × (1 − d/radius)`
//!    of the gap, scaled down so the strengths' magnitudes sum to at most 1. Then
//!    *region-focus*: the focus moves `focus_weight` of the way to the active region's anchor.
//!    Then the playing *gesture-focus* offset is added.
//! 2. **Window** (`window` > 0, a half-size): the goal moves only when the focus leaves
//!    `goal ± window`, just enough to put it on the edge (*camera-window*); `one_sided` limits
//!    which side pushes. *speedup-push-zone*: inside a `push_zone`-wide band at an edge, with
//!    the lead moving toward that edge, the goal moves at the lead's speed times how deep into
//!    the band the focus is. *speedup-pull-zone*: after an edge push, while the lead keeps
//!    moving that way, the goal also closes `1 − e^(−pull_rate·dt)` of its gap to the focus.
//!    Without a window the goal is the focus.
//! 3. **Snapping:** *platform-snapping* moves the goal to the focus whenever the lead is
//!    grounded; *position-snapping* closes `1 − e^(−drift_rate·dt)` of the gap every step.
//!
//! Then, in every mode but cinematic:
//! 4. **Limits** (*edge-snapping*, *region-based-anchors*): the goal is clamped so the view
//!    stays inside the edges; a world smaller than the view is centered. The edges are the
//!    active region's (the highest `priority` containing the lead; ties go to the later one),
//!    else the rig's `bounds`. Changed edges blend linearly over the entered region's
//!    `blend_time` (or the left region's, when leaving); to or from no edges they switch at once.
//! 5. **Smoothing:** *lerp-smoothing* closes `1 − remaining_after_1s^dt` of the gap;
//!    *physics-smoothing* is a critically damped spring with angular frequency `omega`,
//!    integrated exactly, so it eases in and out and never overshoots. The position is clamped
//!    to the edges again, dropping its speed if it moves.
//!
//! **Zoom:** `zoom` (view scale, 1 = the viewport's logical size) is set by the game, or by
//! *zoom-to-fit* when the rig has one: every target plus each attractor cue within its radius
//! of the lead, with a margin, clamped and lerp-smoothed. `offset` is added after everything,
//! unclamped: the hook for shake in the juice layer.
//!
//! Only exactly rounded arithmetic and the engine's libm functions are used, so every target
//! gets the same result.

use crate::math::{exp, exp2, log2, sqrt};
use crate::state_hash::{StateHash, StateHasher};
use crate::timeline::{Lerp, Playhead, Track};

/// Something the camera follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub position: (f64, f64),
    pub velocity: (f64, f64),
    /// Its share of the averaged focus (0 or more).
    pub weight: f64,
    /// Which way it faces along x: above 0 right, below 0 left, 0 unchanged.
    pub facing: f64,
    /// Standing on something (for platform-snapping).
    pub grounded: bool,
    /// Controller aim, usually of length up to 1 (for target-focus).
    pub aim: (f64, f64),
}

impl Target {
    /// A still, grounded, unaiming target of weight 1 facing right.
    pub fn at(x: f64, y: f64) -> Self {
        Target {
            position: (x, y),
            velocity: (0.0, 0.0),
            weight: 1.0,
            facing: 1.0,
            grounded: true,
            aim: (0.0, 0.0),
        }
    }
}

/// A point of interest for cue-focus: an attractor (weight > 0) or detractor (weight < 0),
/// felt within `radius` of the focus, at full strength at its center.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cue {
    pub position: (f64, f64),
    pub radius: f64,
    pub weight: f64,
}

/// Which side of the window may push the camera.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OneSided {
    #[default]
    Both,
    /// Only toward +: the camera never scrolls back toward −.
    Positive,
    /// Only toward −.
    Negative,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Smoothing {
    /// The position is the goal.
    #[default]
    None,
    /// The fraction of the gap left after one second, in [0, 1].
    Lerp { remaining_after_1s: f64 },
    /// A critically damped spring of this angular frequency (rad/s, above 0).
    Spring { omega: f64 },
}

/// One axis's settings; the default is position-locking with no smoothing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AxisRig {
    pub lookahead: f64,
    pub forward: f64,
    pub dual_forward: f64,
    pub aim_distance: f64,
    pub window: f64,
    pub one_sided: OneSided,
    pub push_zone: f64,
    pub pull_rate: f64,
    pub platform_snap: bool,
    pub drift_rate: f64,
    pub smoothing: Smoothing,
}

/// A rectangle in world units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: (f64, f64),
    pub max: (f64, f64),
}

impl Bounds {
    fn contains(&self, p: (f64, f64)) -> bool {
        p.0 >= self.min.0 && p.0 <= self.max.0 && p.1 >= self.min.1 && p.1 <= self.max.1
    }
}

impl Lerp for Bounds {
    fn lerp(a: &Self, b: &Self, t: f64) -> Self {
        Bounds {
            min: <(f64, f64)>::lerp(&a.min, &b.min, t),
            max: <(f64, f64)>::lerp(&a.max, &b.max, t),
        }
    }
}

impl StateHash for Bounds {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.min.hash_state(hasher);
        self.max.hash_state(hasher);
    }
}

/// A part of the level with its own camera settings, active while it contains the lead.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub area: Bounds,
    pub priority: i32,
    /// Its edges; `None` uses the rig's.
    pub bounds: Option<Bounds>,
    /// Its focus anchor, for region-focus.
    pub anchor: Option<(f64, f64)>,
    /// How far the focus moves toward the anchor, in [0, 1].
    pub focus_weight: f64,
    /// Seconds over which edges blend when entering it (and when leaving it for none).
    pub blend_time: f64,
}

impl Region {
    /// A region over `area` with priority 0 and no settings of its own.
    pub fn new(area: Bounds) -> Self {
        Region {
            area,
            priority: 0,
            bounds: None,
            anchor: None,
            focus_weight: 0.0,
            blend_time: 0.0,
        }
    }
}

/// Zoom-to-fit settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomFit {
    /// World units kept around the framed points on every side.
    pub margin: f64,
    pub min_zoom: f64,
    pub max_zoom: f64,
    /// Lerp smoothing of the zoom: the fraction left after one second, in [0, 1].
    pub remaining_after_1s: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CameraRig {
    pub x: AxisRig,
    pub y: AxisRig,
    /// The edges outside any region with its own.
    pub bounds: Option<Bounds>,
    pub regions: Vec<Region>,
    pub zoom_fit: Option<ZoomFit>,
}

/// Which coordinate of the lead a camera-path is keyed by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathKey {
    X,
    Y,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum CameraMode {
    #[default]
    Follow,
    AutoScroll {
        velocity: (f64, f64),
    },
    Path {
        track: Track<(f64, f64)>,
        key: PathKey,
    },
    /// Plays until the playhead passes the track's end, then switches back to `Follow`.
    Cinematic {
        track: Track<(f64, f64)>,
        playhead: Playhead,
    },
}

fn check(value: f64, what: &str) {
    assert!(
        value >= 0.0 && value.is_finite(),
        "{what} must be 0 or more and finite, got {value}"
    );
}

fn check_unit(value: f64, what: &str) {
    assert!(
        (0.0..=1.0).contains(&value),
        "{what} must be in [0, 1], got {value}"
    );
}

fn check_bounds(b: &Bounds) {
    assert!(
        b.min.0 <= b.max.0 && b.min.1 <= b.max.1,
        "bounds must have min <= max"
    );
}

fn check_axis(axis: &AxisRig) {
    assert!(axis.forward.is_finite() && axis.dual_forward.is_finite());
    check(axis.lookahead, "lookahead");
    check(axis.aim_distance, "aim_distance");
    check(axis.window, "window");
    check(axis.push_zone, "push_zone");
    check(axis.pull_rate, "pull_rate");
    check(axis.drift_rate, "drift_rate");
    match axis.smoothing {
        Smoothing::None => {}
        Smoothing::Lerp { remaining_after_1s } => {
            check_unit(remaining_after_1s, "remaining_after_1s")
        }
        Smoothing::Spring { omega } => assert!(
            omega > 0.0 && omega.is_finite(),
            "omega must be above 0 and finite, got {omega}"
        ),
    }
}

fn check_rig(rig: &CameraRig) {
    check_axis(&rig.x);
    check_axis(&rig.y);
    if let Some(b) = &rig.bounds {
        check_bounds(b);
    }
    for region in &rig.regions {
        check_bounds(&region.area);
        if let Some(b) = &region.bounds {
            check_bounds(b);
        }
        check_unit(region.focus_weight, "a region's focus_weight");
        check(region.blend_time, "a region's blend_time");
    }
    if let Some(fit) = &rig.zoom_fit {
        check(fit.margin, "zoom-to-fit margin");
        assert!(
            fit.min_zoom > 0.0 && fit.min_zoom <= fit.max_zoom && fit.max_zoom.is_finite(),
            "zoom-to-fit needs 0 < min_zoom <= max_zoom"
        );
        check_unit(fit.remaining_after_1s, "zoom-to-fit remaining_after_1s");
    }
}

/// `1 − e^(−rate·dt)`: the fraction of a gap closed in `dt` at `rate` per second.
fn closed(rate: f64, dt: f64) -> f64 {
    1.0 - exp(-rate * dt)
}

/// `remaining^dt`: the fraction of a gap left after `dt` seconds (1 for a zero step).
fn left(remaining: f64, dt: f64) -> f64 {
    if dt == 0.0 {
        1.0
    } else {
        exp2(dt * log2(remaining))
    }
}

/// One axis's state.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct AxisState {
    position: f64,
    velocity: f64,
    goal: f64,
    /// The side of the last edge push still being pulled toward (+1, −1), or 0.
    pulling: f64,
}

impl AxisState {
    fn allows(rig: &AxisRig, side: f64) -> bool {
        match rig.one_sided {
            OneSided::Both => true,
            OneSided::Positive => side > 0.0,
            OneSided::Negative => side < 0.0,
        }
    }

    /// Follow steps 2 and 3: the new goal from the focus.
    fn aim(&mut self, rig: &AxisRig, focus: f64, speed: f64, grounded: bool, dt: f64) {
        let mut goal = self.goal;
        if rig.window <= 0.0 {
            goal = focus;
        } else {
            let (lo, hi) = (goal - rig.window, goal + rig.window);
            let mut pushed = 0.0;
            if focus > hi && Self::allows(rig, 1.0) {
                goal += focus - hi;
                pushed = 1.0;
            } else if focus < lo && Self::allows(rig, -1.0) {
                goal -= lo - focus;
                pushed = -1.0;
            } else if rig.push_zone > 0.0 {
                let into_right = focus - (hi - rig.push_zone);
                let into_left = (lo + rig.push_zone) - focus;
                if into_right > 0.0 && speed > 0.0 && Self::allows(rig, 1.0) {
                    goal += speed * dt * (into_right / rig.push_zone).min(1.0);
                } else if into_left > 0.0 && speed < 0.0 && Self::allows(rig, -1.0) {
                    goal += speed * dt * (into_left / rig.push_zone).min(1.0);
                }
            }
            if rig.pull_rate > 0.0 {
                if pushed != 0.0 {
                    self.pulling = pushed;
                }
                if self.pulling != 0.0 {
                    if speed * self.pulling > 0.0 {
                        goal += (focus - goal) * closed(rig.pull_rate, dt);
                    } else {
                        self.pulling = 0.0;
                    }
                }
            }
        }
        if rig.platform_snap && grounded {
            goal = focus;
        }
        if rig.drift_rate > 0.0 {
            goal += (focus - goal) * closed(rig.drift_rate, dt);
        }
        self.goal = goal;
    }

    /// Step 5: the position follows the goal.
    fn smooth(&mut self, rig: &AxisRig, dt: f64) {
        match rig.smoothing {
            Smoothing::None => {
                self.position = self.goal;
                self.velocity = 0.0;
            }
            Smoothing::Lerp { remaining_after_1s } => {
                self.position += (self.goal - self.position) * (1.0 - left(remaining_after_1s, dt));
                self.velocity = 0.0;
            }
            Smoothing::Spring { omega } => {
                // x(t) = g + (c1 + c2 t) e^(−ωt), the critically damped solution.
                let c1 = self.position - self.goal;
                let c2 = self.velocity + omega * c1;
                let decay = exp(-omega * dt);
                self.position = self.goal + (c1 + c2 * dt) * decay;
                self.velocity = (c2 - omega * (c1 + c2 * dt)) * decay;
            }
        }
    }
}

/// The range the view's center may take along one axis; a world smaller than the view gives
/// its middle.
fn center_range(min: f64, max: f64, half_view: f64) -> (f64, f64) {
    let (lo, hi) = (min + half_view, max - half_view);
    if lo > hi {
        let middle = (min + max) / 2.0;
        (middle, middle)
    } else {
        (lo, hi)
    }
}

/// The edges and their blend.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Edges {
    current: Option<Bounds>,
    from: Option<Bounds>,
    to: Option<Bounds>,
    elapsed: f64,
    time: f64,
}

impl Edges {
    fn new(bounds: Option<Bounds>) -> Self {
        Edges {
            current: bounds,
            from: bounds,
            to: bounds,
            elapsed: 0.0,
            time: 0.0,
        }
    }

    /// Heads for `target` (blending over `time` when both ends are edges), then moves on `dt`.
    fn update(&mut self, target: Option<Bounds>, time: f64, dt: f64) {
        if target != self.to {
            match (self.current, target) {
                (Some(_), Some(_)) if time > 0.0 => {
                    self.from = self.current;
                    self.to = target;
                    self.elapsed = 0.0;
                    self.time = time;
                }
                _ => *self = Edges::new(target),
            }
        }
        if self.time > 0.0 && self.current != self.to {
            self.elapsed += dt;
            let t = (self.elapsed / self.time).min(1.0);
            self.current = match (self.from, self.to) {
                (Some(a), Some(b)) if t < 1.0 => Some(Bounds::lerp(&a, &b, t)),
                _ => self.to,
            };
        }
    }
}

/// A 2D camera following targets through a [`CameraRig`].
#[derive(Clone, Debug, PartialEq)]
pub struct Camera {
    rig: CameraRig,
    axes: [AxisState; 2],
    /// The lead target's last nonzero facing, as ±1.
    facing: f64,
    region: Option<usize>,
    edges: Edges,
    gesture: Option<(Track<(f64, f64)>, Playhead)>,
    pub mode: CameraMode,
    /// Attractors and detractors for cue-focus (and zoom-to-fit).
    pub cues: Vec<Cue>,
    /// View scale: 2 shows half as much of the world. Above 0. Set by zoom-to-fit if the rig
    /// has it.
    pub zoom: f64,
    /// Added to the position last, unclamped (for shake).
    pub offset: (f64, f64),
    /// How far the camera is in front of the playfield plane (depth 0), in world units: above 0
    /// and finite, for perspective layer groups (`engine-render`'s `LayerGroup::depth`). None, the
    /// default, is the flat view. Set by the game; changing it is a dolly.
    pub distance: Option<f64>,
}

impl Camera {
    /// A following camera at `start`, facing right, at zoom 1.
    pub fn new(rig: CameraRig, start: (f64, f64)) -> Self {
        check_rig(&rig);
        let state = |p| AxisState {
            position: p,
            velocity: 0.0,
            goal: p,
            pulling: 0.0,
        };
        Camera {
            edges: Edges::new(rig.bounds),
            rig,
            axes: [state(start.0), state(start.1)],
            facing: 1.0,
            region: None,
            gesture: None,
            mode: CameraMode::Follow,
            cues: Vec::new(),
            zoom: 1.0,
            offset: (0.0, 0.0),
            distance: None,
        }
    }

    pub fn rig(&self) -> &CameraRig {
        &self.rig
    }

    /// Plays `offset` (a track from time 0) on top of the focus: gesture-focus. Replaces any
    /// gesture playing.
    pub fn gesture(&mut self, offset: Track<(f64, f64)>) {
        self.gesture = Some((offset, Playhead::once()));
    }

    pub fn gesturing(&self) -> bool {
        self.gesture.is_some()
    }

    /// The active region's index in the rig's list.
    pub fn region(&self) -> Option<usize> {
        self.region
    }

    /// The edges in effect (blended).
    pub fn edges(&self) -> Option<Bounds> {
        self.edges.current
    }

    fn pick_region(&self, lead: (f64, f64)) -> Option<usize> {
        let mut best: Option<usize> = None;
        for (i, region) in self.rig.regions.iter().enumerate() {
            if region.area.contains(lead)
                && best.is_none_or(|b| region.priority >= self.rig.regions[b].priority)
            {
                best = Some(i);
            }
        }
        best
    }

    /// Every target plus each attractor cue within its radius of the lead.
    fn fit_zoom(
        &mut self,
        fit: &ZoomFit,
        targets: &[Target],
        lead: (f64, f64),
        view: (f64, f64),
        dt: f64,
    ) {
        let mut lo = (f64::INFINITY, f64::INFINITY);
        let mut hi = (f64::NEG_INFINITY, f64::NEG_INFINITY);
        let mut include = |p: (f64, f64)| {
            lo = (lo.0.min(p.0), lo.1.min(p.1));
            hi = (hi.0.max(p.0), hi.1.max(p.1));
        };
        for t in targets.iter().filter(|t| t.weight > 0.0) {
            include(t.position);
        }
        for cue in self.cues.iter().filter(|c| c.weight > 0.0) {
            let (dx, dy) = (cue.position.0 - lead.0, cue.position.1 - lead.1);
            if sqrt(dx * dx + dy * dy) <= cue.radius {
                include(cue.position);
            }
        }
        if lo.0 > hi.0 {
            return;
        }
        let along = |view: f64, extent: f64| view / (extent + 2.0 * fit.margin);
        let goal = along(view.0, hi.0 - lo.0)
            .min(along(view.1, hi.1 - lo.1))
            .clamp(fit.min_zoom, fit.max_zoom);
        self.zoom += (goal - self.zoom) * (1.0 - left(fit.remaining_after_1s, dt));
    }

    /// Follow step 1 in 2D: the focus from the targets, cues, region and gesture.
    fn focus(&self, mean: (f64, f64), lead: &Target, gesture: (f64, f64)) -> (f64, f64) {
        let axis = |rig: &AxisRig, mean: f64, velocity: f64, aim: f64| {
            mean + velocity * rig.lookahead
                + rig.forward
                + rig.dual_forward * self.facing
                + aim * rig.aim_distance
        };
        let mut focus = (
            axis(&self.rig.x, mean.0, lead.velocity.0, lead.aim.0),
            axis(&self.rig.y, mean.1, lead.velocity.1, lead.aim.1),
        );
        let strengths: Vec<f64> = self
            .cues
            .iter()
            .map(|cue| {
                let (dx, dy) = (cue.position.0 - focus.0, cue.position.1 - focus.1);
                let d = sqrt(dx * dx + dy * dy);
                if cue.radius > 0.0 && d < cue.radius {
                    cue.weight * (1.0 - d / cue.radius)
                } else {
                    0.0
                }
            })
            .collect();
        let total: f64 = strengths.iter().map(|s| s.abs()).sum();
        let scale = if total > 1.0 { 1.0 / total } else { 1.0 };
        let mut pull = (0.0, 0.0);
        for (cue, s) in self.cues.iter().zip(&strengths) {
            pull.0 += s * scale * (cue.position.0 - focus.0);
            pull.1 += s * scale * (cue.position.1 - focus.1);
        }
        focus = (focus.0 + pull.0, focus.1 + pull.1);
        if let Some(region) = self.region.map(|i| &self.rig.regions[i])
            && let Some(anchor) = region.anchor
        {
            focus = <(f64, f64)>::lerp(&focus, &anchor, region.focus_weight);
        }
        (focus.0 + gesture.0, focus.1 + gesture.1)
    }

    /// One step of `dt` seconds following `targets` (the first is the lead), with a view of
    /// `view` logical units at zoom 1.
    pub fn update(&mut self, dt: f64, targets: &[Target], view: (f64, f64)) {
        if let Some(distance) = self.distance {
            assert!(
                distance > 0.0 && distance.is_finite(),
                "a camera's distance must be above 0 and finite, got {distance}"
            );
        }
        assert!(
            self.zoom > 0.0 && self.zoom.is_finite(),
            "zoom must be above 0 and finite, got {}",
            self.zoom
        );
        for cue in &self.cues {
            check(cue.radius, "a cue's radius");
            assert!(cue.weight.is_finite(), "a cue's weight must be finite");
        }
        let mut total = 0.0;
        let mut sum = (0.0, 0.0);
        for t in targets {
            check(t.weight, "a target's weight");
            total += t.weight;
            sum.0 += t.position.0 * t.weight;
            sum.1 += t.position.1 * t.weight;
        }
        let lead = targets.first().copied();
        if let Some(lead) = lead {
            if lead.facing != 0.0 {
                self.facing = lead.facing.signum();
            }
            let before = self.region;
            self.region = self.pick_region(lead.position);
            let edges = self
                .region
                .and_then(|i| self.rig.regions[i].bounds)
                .or(self.rig.bounds);
            let blend = match (self.region, before) {
                (Some(i), _) => self.rig.regions[i].blend_time,
                (None, Some(i)) => self.rig.regions[i].blend_time,
                (None, None) => 0.0,
            };
            self.edges.update(edges, blend, dt);
            if let Some(fit) = self.rig.zoom_fit {
                self.fit_zoom(&fit, targets, lead.position, view, dt);
            }
        } else {
            self.edges.update(self.edges.to, 0.0, dt);
        }

        let mut gesture = (0.0, 0.0);
        if let Some((track, playhead)) = &mut self.gesture {
            playhead.advance(dt);
            if playhead.total() > track.duration() {
                self.gesture = None;
            } else {
                gesture = playhead.sample(track);
            }
        }

        if let CameraMode::Cinematic { track, playhead } = &mut self.mode {
            playhead.advance(dt);
            if playhead.total() <= track.duration() {
                let goal = playhead.sample(track);
                for (axis, (g, rig)) in self
                    .axes
                    .iter_mut()
                    .zip([(goal.0, self.rig.x), (goal.1, self.rig.y)])
                {
                    axis.goal = g;
                    axis.smooth(&rig, dt);
                }
                return;
            }
            self.mode = CameraMode::Follow;
        }

        let goals: Option<(f64, f64)> = match &self.mode {
            CameraMode::Follow | CameraMode::Cinematic { .. } => None,
            CameraMode::AutoScroll { velocity } => Some((
                self.axes[0].goal + velocity.0 * dt,
                self.axes[1].goal + velocity.1 * dt,
            )),
            CameraMode::Path { track, key } => lead.map(|lead| {
                track.sample(match key {
                    PathKey::X => lead.position.0,
                    PathKey::Y => lead.position.1,
                })
            }),
        };
        let following = matches!(self.mode, CameraMode::Follow);
        let focus = match lead {
            Some(lead) if following && total > 0.0 => {
                Some(self.focus((sum.0 / total, sum.1 / total), &lead, gesture))
            }
            _ => None,
        };

        let rigs = [self.rig.x, self.rig.y];
        let views = [view.0, view.1];
        for i in 0..2 {
            let rig = &rigs[i];
            let axis = &mut self.axes[i];
            if let (Some(focus), Some(lead)) = (focus, lead) {
                let pick = |p: (f64, f64)| if i == 0 { p.0 } else { p.1 };
                axis.aim(rig, pick(focus), pick(lead.velocity), lead.grounded, dt);
            } else if let Some(goals) = goals {
                axis.goal = if i == 0 { goals.0 } else { goals.1 };
            }
            let range = self.edges.current.map(|b| {
                let (min, max) = if i == 0 {
                    (b.min.0, b.max.0)
                } else {
                    (b.min.1, b.max.1)
                };
                center_range(min, max, views[i] / (2.0 * self.zoom))
            });
            if let Some((lo, hi)) = range {
                axis.goal = axis.goal.clamp(lo, hi);
            }
            axis.smooth(rig, dt);
            if let Some((lo, hi)) = range {
                let clamped = axis.position.clamp(lo, hi);
                if clamped != axis.position {
                    axis.position = clamped;
                    axis.velocity = 0.0;
                }
            }
        }
    }

    /// The camera's center, before the offset.
    pub fn position(&self) -> (f64, f64) {
        (self.axes[0].position, self.axes[1].position)
    }

    /// Where the camera is heading, before smoothing.
    pub fn goal(&self) -> (f64, f64) {
        (self.axes[0].goal, self.axes[1].goal)
    }

    /// The spring's velocity (0 without physics-smoothing).
    pub fn velocity(&self) -> (f64, f64) {
        (self.axes[0].velocity, self.axes[1].velocity)
    }

    /// The view's center: the position plus the offset.
    pub fn view_center(&self) -> (f64, f64) {
        (
            self.axes[0].position + self.offset.0,
            self.axes[1].position + self.offset.1,
        )
    }
}

fn hash_option<T: StateHash>(value: &Option<T>, hasher: &mut StateHasher) {
    value.is_some().hash_state(hasher);
    if let Some(v) = value {
        v.hash_state(hasher);
    }
}

/// The camera's changing state: per-axis positions, velocities, goals and pulls, facing, zoom,
/// offset, mode, cues, gesture, active region and edge blend. The rig is configuration and is
/// left out.
impl StateHash for Camera {
    fn hash_state(&self, hasher: &mut StateHasher) {
        for axis in &self.axes {
            axis.position.hash_state(hasher);
            axis.velocity.hash_state(hasher);
            axis.goal.hash_state(hasher);
            axis.pulling.hash_state(hasher);
        }
        self.facing.hash_state(hasher);
        self.zoom.hash_state(hasher);
        self.offset.hash_state(hasher);
        match &self.mode {
            CameraMode::Follow => 0u8.hash_state(hasher),
            CameraMode::AutoScroll { velocity } => {
                1u8.hash_state(hasher);
                velocity.hash_state(hasher);
            }
            CameraMode::Path { track, key } => {
                2u8.hash_state(hasher);
                track.hash_state(hasher);
                (*key == PathKey::Y).hash_state(hasher);
            }
            CameraMode::Cinematic { track, playhead } => {
                3u8.hash_state(hasher);
                track.hash_state(hasher);
                playhead.hash_state(hasher);
            }
        }
        (self.cues.len() as u64).hash_state(hasher);
        for cue in &self.cues {
            cue.position.hash_state(hasher);
            cue.radius.hash_state(hasher);
            cue.weight.hash_state(hasher);
        }
        self.gesture.is_some().hash_state(hasher);
        if let Some((track, playhead)) = &self.gesture {
            track.hash_state(hasher);
            playhead.hash_state(hasher);
        }
        hash_option(&self.region.map(|i| i as u64), hasher);
        hash_option(&self.edges.current, hasher);
        hash_option(&self.edges.from, hasher);
        hash_option(&self.edges.to, hasher);
        self.edges.elapsed.hash_state(hasher);
        self.edges.time.hash_state(hasher);
        // Last, and only when set, so a camera without one hashes as it did before distances.
        if let Some(distance) = self.distance {
            1u8.hash_state(hasher);
            distance.hash_state(hasher);
        }
    }
}
