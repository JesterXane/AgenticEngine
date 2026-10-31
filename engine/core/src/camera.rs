//! The camera (`DECISIONS.md`, "Camera"), built from Itay Keren's "Scroll Back: The Theory and
//! Practice of Cameras in Side-Scrollers" (2015,
//! https://www.gamedeveloper.com/design/scroll-back-the-theory-and-practice-of-cameras-in-side-scrollers).
//! Technique names below are his glossary's.
//!
//! Each step, per axis, in this order:
//! 1. **Focus:** the weighted mean of the targets' positions (*position-averaging*; one target
//!    is *position-locking*), plus `forward` (*static-forward-focus*) and `dual_forward` times
//!    the lead target's facing (*dual-forward-focus*; the lead is the first target, and facing
//!    0 keeps the last side).
//! 2. **Window** (`window` > 0, a half-size): the goal moves only when the focus leaves
//!    `goal ± window`, just enough to put it on the edge (*camera-window*); `one_sided` limits
//!    which side pushes. *speedup-push-zone*: inside a `push_zone`-wide band at an edge, with
//!    the lead moving toward that edge, the goal moves at the lead's speed times how deep into
//!    the band the focus is. *speedup-pull-zone*: after an edge push, while the lead keeps
//!    moving that way, the goal also closes `1 − e^(−pull_rate·dt)` of its gap to the focus.
//!    Without a window the goal is the focus.
//! 3. **Snapping:** *platform-snapping* moves the goal to the focus whenever the lead is
//!    grounded; *position-snapping* closes `1 − e^(−drift_rate·dt)` of the gap every step.
//! 4. **Limits:** the goal is clamped so the view stays inside `bounds` (*edge-snapping*); a
//!    world smaller than the view is centered.
//! 5. **Smoothing:** the position follows the goal. *lerp-smoothing* closes
//!    `1 − remaining_after_1s^dt` of the gap; *physics-smoothing* is a critically damped spring
//!    with angular frequency `omega`, integrated exactly, so it eases in and out and never
//!    overshoots. The position is clamped to the bounds again, dropping its speed if it moves.
//!
//! `zoom` (view scale, 1 = the viewport's logical size) and `offset` (added after everything,
//! unclamped: the hook for shake in the juice layer) are set by the game. Only exactly rounded
//! arithmetic and the engine's libm functions are used, so every target gets the same result.

use crate::math::{exp, exp2, log2};
use crate::state_hash::{StateHash, StateHasher};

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
}

impl Target {
    /// A still, grounded target of weight 1 facing right.
    pub fn at(x: f64, y: f64) -> Self {
        Target {
            position: (x, y),
            velocity: (0.0, 0.0),
            weight: 1.0,
            facing: 1.0,
            grounded: true,
        }
    }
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
    pub forward: f64,
    pub dual_forward: f64,
    pub window: f64,
    pub one_sided: OneSided,
    pub push_zone: f64,
    pub pull_rate: f64,
    pub platform_snap: bool,
    pub drift_rate: f64,
    pub smoothing: Smoothing,
}

/// World edges the view stays inside.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: (f64, f64),
    pub max: (f64, f64),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CameraRig {
    pub x: AxisRig,
    pub y: AxisRig,
    pub bounds: Option<Bounds>,
}

fn check(value: f64, what: &str) {
    assert!(
        value >= 0.0 && value.is_finite(),
        "{what} must be 0 or more and finite, got {value}"
    );
}

fn check_axis(axis: &AxisRig) {
    assert!(axis.forward.is_finite() && axis.dual_forward.is_finite());
    check(axis.window, "window");
    check(axis.push_zone, "push_zone");
    check(axis.pull_rate, "pull_rate");
    check(axis.drift_rate, "drift_rate");
    match axis.smoothing {
        Smoothing::None => {}
        Smoothing::Lerp { remaining_after_1s } => assert!(
            (0.0..=1.0).contains(&remaining_after_1s),
            "remaining_after_1s must be in [0, 1], got {remaining_after_1s}"
        ),
        Smoothing::Spring { omega } => assert!(
            omega > 0.0 && omega.is_finite(),
            "omega must be above 0 and finite, got {omega}"
        ),
    }
}

/// `1 − e^(−rate·dt)`: the fraction of a gap closed in `dt` at `rate` per second.
fn closed(rate: f64, dt: f64) -> f64 {
    1.0 - exp(-rate * dt)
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

    /// Steps 2 and 3: the new goal from the focus.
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
                let left = exp2(dt * log2(remaining_after_1s));
                self.position += (self.goal - self.position) * (1.0 - left);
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

/// A 2D camera following targets through a [`CameraRig`].
#[derive(Clone, Debug, PartialEq)]
pub struct Camera {
    rig: CameraRig,
    axes: [AxisState; 2],
    /// The lead target's last nonzero facing, as ±1.
    facing: f64,
    /// View scale: 2 shows half as much of the world. Above 0.
    pub zoom: f64,
    /// Added to the position last, unclamped (for shake).
    pub offset: (f64, f64),
}

impl Camera {
    /// A camera at `start`, facing right, at zoom 1.
    pub fn new(rig: CameraRig, start: (f64, f64)) -> Self {
        check_axis(&rig.x);
        check_axis(&rig.y);
        if let Some(b) = rig.bounds {
            assert!(
                b.min.0 <= b.max.0 && b.min.1 <= b.max.1,
                "bounds must have min <= max"
            );
        }
        let state = |p| AxisState {
            position: p,
            velocity: 0.0,
            goal: p,
            pulling: 0.0,
        };
        Camera {
            rig,
            axes: [state(start.0), state(start.1)],
            facing: 1.0,
            zoom: 1.0,
            offset: (0.0, 0.0),
        }
    }

    pub fn rig(&self) -> &CameraRig {
        &self.rig
    }

    /// One step of `dt` seconds following `targets` (the first is the lead), with a view of
    /// `view` logical units at zoom 1.
    pub fn update(&mut self, dt: f64, targets: &[Target], view: (f64, f64)) {
        assert!(
            self.zoom > 0.0 && self.zoom.is_finite(),
            "zoom must be above 0 and finite, got {}",
            self.zoom
        );
        let mut total = 0.0;
        let mut sum = (0.0, 0.0);
        for t in targets {
            check(t.weight, "a target's weight");
            total += t.weight;
            sum.0 += t.position.0 * t.weight;
            sum.1 += t.position.1 * t.weight;
        }
        let lead = targets.first();
        if let Some(lead) = lead
            && lead.facing != 0.0
        {
            self.facing = lead.facing.signum();
        }
        let rigs = [self.rig.x, self.rig.y];
        let views = [view.0, view.1];
        for i in 0..2 {
            let rig = &rigs[i];
            let axis = &mut self.axes[i];
            if total > 0.0
                && let Some(lead) = lead
            {
                let mean = if i == 0 { sum.0 } else { sum.1 } / total;
                let focus = mean + rig.forward + rig.dual_forward * self.facing;
                let speed = if i == 0 {
                    lead.velocity.0
                } else {
                    lead.velocity.1
                };
                axis.aim(rig, focus, speed, lead.grounded, dt);
            }
            let range = self.rig.bounds.map(|b| {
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

/// The camera's changing state (positions, velocities, goals, pulls, facing, zoom, offset).
/// The rig is configuration and is left out.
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
    }
}
