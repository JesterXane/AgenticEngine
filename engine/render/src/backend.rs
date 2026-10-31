//! Render backends: what draws a [`Frame`]. The test kit's recording backend logs frames for
//! tests; the wgpu renderer (step 2) draws them.

use crate::scene::Frame;

pub trait RenderBackend {
    /// Draws one frame.
    fn submit(&mut self, frame: &Frame);
}
