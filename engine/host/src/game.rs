//! What a game gives the host.

use engine_platform::input::{ActionMap, InputFrame};
use engine_platform::viewport::{Fit, Viewport};

/// The game's host settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// The window title.
    pub title: String,
    /// Simulation steps per second.
    pub rate_hz: u32,
    /// Longest frame counted, in nanoseconds; longer stalls drop the excess.
    pub max_frame_ns: u64,
    /// Most steps run in one frame.
    pub max_steps: u32,
    pub fit: Fit,
    /// Logical pixels per wheel line step, for wheels that report lines rather than pixels.
    pub wheel_line_px: f64,
}

/// A game run by the host. The host owns the window, clock and loop.
pub trait Game: 'static {
    /// The game's own action enum.
    type Action: Copy + Ord;

    fn config(&self) -> Config;

    /// Binds the game's actions, once, before the first frame.
    fn bind(&self, map: &mut ActionMap<Self::Action>);

    /// One fixed simulation step.
    fn step(&mut self, input: &InputFrame<Self::Action>);

    /// Draws `alpha` (in [0, 1)) of the way from the last step toward the next.
    fn draw(&mut self, alpha: f64, viewport: &Viewport);

    /// Focus was lost (blur, hidden page, minimize) or regained. While it is lost the host
    /// runs no steps but keeps drawing, so the game can show its pause screen.
    fn focus_changed(&mut self, focused: bool);

    /// True to close the window (native) or stop the loop (web).
    fn wants_quit(&self) -> bool {
        false
    }
}
