//! Rendering (Phase 3a, and the look from 3b): the retained scene graph games keep their render
//! nodes in, the frames it hands to a render backend, layer groups, fog, lights, and the wgpu
//! renderer.

pub mod atlas;
pub mod backend;
pub mod batch;
pub mod bloom;
pub mod color;
pub mod coverage;
#[cfg(feature = "debug-view")]
pub mod debug;
pub mod default_font;
pub mod distortion;
pub mod finish;
pub mod first_person;
pub mod flipbook;
pub mod fog;
pub mod gi;
pub mod glint;
pub mod glyphs;
pub mod gpu;
pub mod ground;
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
pub mod named;
pub mod packed;
pub mod particles;
pub mod pen;
pub mod present;
pub mod probe;
pub mod ramp;
pub mod renderer;
pub mod rig;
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
pub mod tiles;
pub mod timing;
pub mod trail;
/// 2D transforms, in `engine-core` since 3c-A step 2a (`DECISIONS.md`, track G "M6 rest": bones
/// share them); re-exported here so every path stays the same.
pub use engine_core::transform;
pub mod water;

/// The pinned wgpu (`=30.0.1`), for code that talks to the GPU directly.
pub use wgpu;
