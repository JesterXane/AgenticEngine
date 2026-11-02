//! Quality tiers (`DECISIONS.md`, the "3b-P gate, traits 33 and 34" rows and "3b-P gate,
//! quality tiers in the API"): High, Medium and Low presets, Auto by backend tier, and per-setting
//! overrides.

use engine_host::GraphicsConfig;
use engine_host::quality::{Quality, QualitySettings};
use engine_render::gpu::Tier;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const HIGH: QualitySettings = QualitySettings {
    samples: 4,
    render_scale: 1.0,
    motion_blur: true,
};
const MEDIUM: QualitySettings = QualitySettings {
    samples: 4,
    render_scale: 0.75,
    motion_blur: true,
};
const LOW: QualitySettings = QualitySettings {
    samples: 1,
    render_scale: 0.75,
    motion_blur: false,
};

#[test]
fn each_tier_has_its_decided_settings() {
    assert_eq!(Quality::High.settings(Tier::WebGl2), HIGH);
    assert_eq!(Quality::Medium.settings(Tier::Native), MEDIUM);
    assert_eq!(Quality::Low.settings(Tier::WebGpu), LOW);
}

#[test]
fn auto_picks_high_natively_medium_on_webgpu_and_low_on_webgl2() {
    assert_eq!(Quality::Auto.settings(Tier::Native), HIGH);
    assert_eq!(Quality::Auto.settings(Tier::WebGpu), MEDIUM);
    assert_eq!(Quality::Auto.settings(Tier::WebGl2), LOW);
}

#[test]
fn games_start_on_auto_and_can_override_each_setting() {
    let config = GraphicsConfig::default();
    assert_eq!(config.quality, Quality::Auto);
    assert_eq!(
        (config.samples, config.render_scale, config.motion_blur),
        (None, None, None)
    );
    assert_eq!(config.quality_settings(Tier::WebGpu), MEDIUM);
    let custom = GraphicsConfig {
        quality: Quality::Low,
        samples: Some(4),
        render_scale: Some(0.5),
        ..GraphicsConfig::default()
    };
    assert_eq!(
        custom.quality_settings(Tier::Native),
        QualitySettings {
            samples: 4,
            render_scale: 0.5,
            motion_blur: false,
        }
    );
    let blur = GraphicsConfig {
        motion_blur: Some(true),
        ..custom
    };
    assert!(blur.quality_settings(Tier::Native).motion_blur);
}
