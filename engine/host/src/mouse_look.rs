//! Mouse look (track G, M5 step 5; `DECISIONS.md`, 2026-11-09, "Track G wave 2: M2, M5, M6
//! rest, M7, M9 and M13": mouse look shares M2's delta kind). A game that wants it
//! ([`crate::Game::mouse_look`]) has the pointer locked on a mouse click, and the window's raw
//! motion reaches its action map as `InputEvent::MouseMotion` (bound with
//! `DeltaSource::MouseMotion`) while the lock holds.
//!
//! The logic is here, without a window, so it can be tested; the window host does what it says.
//! On the web the lock is the page's (`requestPointerLock`, which winit-web asks for with
//! `unadjustedMovement` where the browser has it), granted a little after the request, and the
//! browser lets go on Escape without telling winit, so the host reads `pointerLockElement` each
//! frame. Pointer lock isn't in iOS Safari or Chrome Android, which doesn't matter for touch
//! (design M5.1).

use engine_platform::input::{InputEvent, PointerKind};
use engine_platform::viewport::Viewport;

/// What the window should do with the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grab {
    /// Lock it (and hide it natively).
    Lock,
    /// Let it go (and show it).
    Release,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Off,
    /// Asked for; natively granted at the next frame, on the web once the page has it.
    Requested,
    Locked,
}

/// Whether the pointer is locked for mouse look, and the motion it lets through.
#[derive(Clone, Debug)]
pub struct MouseLook {
    state: State,
    surface_scale: f64,
    /// The locking press not yet swallowed, and the button whose release is still to swallow.
    swallow_press: bool,
    swallow_release: Option<engine_platform::input::MouseButton>,
}

impl Default for MouseLook {
    fn default() -> Self {
        Self::new()
    }
}

impl MouseLook {
    /// Unlocked, with the surface the window's size.
    pub fn new() -> Self {
        MouseLook {
            state: State::Off,
            surface_scale: 1.0,
            swallow_press: false,
            swallow_release: None,
        }
    }

    /// Whether the lock holds, so motion goes through.
    pub fn is_locked(&self) -> bool {
        self.state == State::Locked
    }

    /// The surface's size against the window's in device pixels (below 1 for a clamped web
    /// canvas), as the translator's.
    pub fn set_surface_scale(&mut self, scale: f64) {
        self.surface_scale = scale;
    }

    /// An input event on its way to the game: a mouse button pressed while the game wants mouse
    /// look and the lock doesn't hold asks for it. That click is swallowed, press and release
    /// ([`MouseLook::swallows`]; `DECISIONS.md`, 2026-11-12, "Track G, M5 steps 1 to 5 and 8 as
    /// built"): only later clicks reach the game.
    pub fn pressed(&mut self, event: &InputEvent, wanted: bool) -> Option<Grab> {
        let InputEvent::PointerDown {
            kind: PointerKind::Mouse,
            button,
            ..
        } = *event
        else {
            return None;
        };
        if !(wanted && self.state != State::Locked) {
            return None;
        }
        self.swallow_press = true;
        self.swallow_release = Some(button);
        Some(Grab::Lock)
    }

    /// Whether `event` is kept from the game: the press that asked for the lock, and later the
    /// mouse release of the same button.
    pub fn swallows(&mut self, event: &InputEvent) -> bool {
        match *event {
            InputEvent::PointerDown {
                kind: PointerKind::Mouse,
                ..
            } if self.swallow_press => {
                self.swallow_press = false;
                true
            }
            InputEvent::PointerUp {
                kind: PointerKind::Mouse,
                button,
                ..
            } if self.swallow_release == Some(button) => {
                self.swallow_release = None;
                true
            }
            _ => false,
        }
    }

    /// The window's answer to a lock request: refused, it waits for the next click.
    pub fn lock_result(&mut self, ok: bool) {
        if ok {
            self.state = State::Requested;
        }
    }

    /// Each frame: whether the game still `wanted` mouse look, whether the window is `focused`,
    /// and on the web whether the page has the lock (`None` natively, where the window's answer
    /// is taken). Letting go when either is gone, or when the page lost the lock (Escape).
    pub fn frame(
        &mut self,
        wanted: bool,
        focused: bool,
        page_has_lock: Option<bool>,
    ) -> Option<Grab> {
        if !(wanted && focused) {
            let had = self.state != State::Off;
            self.state = State::Off;
            return had.then_some(Grab::Release);
        }
        match (self.state, page_has_lock) {
            (State::Requested, None | Some(true)) => self.state = State::Locked,
            (State::Locked, Some(false)) => {
                self.state = State::Off;
                return Some(Grab::Release);
            }
            _ => {}
        }
        None
    }

    /// The window's raw pointer motion (device pixels of the window) as a `MouseMotion` in
    /// logical pixels of `viewport`, while the lock holds; motion that isn't finite is dropped.
    pub fn motion(&self, delta: (f64, f64), viewport: &Viewport) -> Option<InputEvent> {
        if !(self.is_locked() && delta.0.is_finite() && delta.1.is_finite()) {
            return None;
        }
        let s = self.surface_scale;
        Some(InputEvent::MouseMotion {
            dx: viewport.length_to_logical(delta.0 * s),
            dy: viewport.length_to_logical(delta.1 * s),
        })
    }
}
