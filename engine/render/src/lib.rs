//! Rendering (Phase 3a): the retained scene graph games keep their render nodes in, the
//! frames it hands to a render backend, and (from step 2) the wgpu renderer.

pub mod atlas;
pub mod backend;
pub mod batch;
pub mod color;
pub mod glyphs;
pub mod gpu;
pub mod image;
pub mod present;
pub mod renderer;
#[cfg(feature = "runtime-text")]
pub mod runtime_text;
pub mod scale;
pub mod scene;
pub mod shapes;
pub mod text;
pub mod timing;
pub mod transform;

/// The pinned wgpu (`=30.0.1`), for code that talks to the GPU directly.
pub use wgpu;
