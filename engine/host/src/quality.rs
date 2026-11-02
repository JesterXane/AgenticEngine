//! Quality tiers (`DECISIONS.md`, the "3b-P gate, traits 33 and 34" rows and "3b-P gate, quality
//! tiers in the API"): High for desktop and the Deck, Medium for phones and WebGPU browsers, Low
//! for WebGL2 browsers and weak devices. `Auto` picks by the backend tier.

use engine_render::gpu::Tier;

/// A quality tier, or `Auto` to pick one by the backend.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    /// High natively, Medium on WebGPU, Low on WebGL2.
    #[default]
    Auto,
    /// 4x MSAA, render scale 1, every effect.
    High,
    /// 4x MSAA, render scale 0.75, every effect.
    Medium,
    /// 1x MSAA, render scale 0.75, no motion blur.
    Low,
}

/// The settings a tier sets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QualitySettings {
    /// MSAA samples.
    pub samples: u32,
    /// The render scale's quality factor (`engine_render::scale`).
    pub render_scale: f64,
    /// Whether scenes' motion blur draws (`Renderer::set_motion_blur`).
    pub motion_blur: bool,
}

impl Quality {
    /// The tier's settings; `Auto` picks the tier for a device of `tier`.
    pub fn settings(self, tier: Tier) -> QualitySettings {
        let chosen = match (self, tier) {
            (Quality::Auto, Tier::Native) => Quality::High,
            (Quality::Auto, Tier::WebGpu) => Quality::Medium,
            (Quality::Auto, Tier::WebGl2) => Quality::Low,
            (q, _) => q,
        };
        match chosen {
            Quality::High | Quality::Auto => QualitySettings {
                samples: 4,
                render_scale: 1.0,
                motion_blur: true,
            },
            Quality::Medium => QualitySettings {
                samples: 4,
                render_scale: 0.75,
                motion_blur: true,
            },
            Quality::Low => QualitySettings {
                samples: 1,
                render_scale: 0.75,
                motion_blur: false,
            },
        }
    }
}
