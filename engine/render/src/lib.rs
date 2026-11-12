//! Rendering (Phase 3a, and the look from 3b): the retained scene graph games keep their render
//! nodes in, the frames it hands to a render backend, layer groups, fog, lights, and the wgpu
//! renderer.

pub mod atlas;
pub mod backend;
pub mod batch;
pub mod bloom;
pub mod color;
pub mod coverage;
pub mod distortion;
pub mod finish;
pub mod flipbook;
pub mod fog;
pub mod gi;
pub mod glint;
pub mod glyphs;
pub mod gpu;
pub mod groups;
pub mod halo;
pub mod hdr;
pub mod image;
pub mod ktx2;
pub mod letters;
pub mod light;
pub mod lint;
pub mod lut;
pub mod motion;
pub mod packed;
pub mod particles;
pub mod pen;
pub mod present;
pub mod ramp;
pub mod renderer;
#[cfg(feature = "runtime-text")]
pub mod runtime_text;
pub mod scale;
pub mod scene;
pub mod shafts;
pub mod shapes;
pub mod simulation;
pub mod smear;
pub mod sort;
pub mod spectacle;
pub mod sway;
pub mod text;
pub mod timing;
pub mod trail;
pub mod transform;
pub mod water;

/// The pinned wgpu (`=30.0.1`), for code that talks to the GPU directly.
pub use wgpu;
