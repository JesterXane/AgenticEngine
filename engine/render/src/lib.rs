//! Rendering (Phase 3a): the retained scene graph games keep their render nodes in, the
//! frames it hands to a render backend, and (from step 2) the wgpu renderer.

pub mod backend;
pub mod color;
pub mod scene;
pub mod transform;
