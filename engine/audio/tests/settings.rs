//! Output settings a game passes in: latency and the iOS audio session type.

use engine_audio::{NativeLatency, OutputSettings, SessionType, WebLatency};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn latency_defaults_to_256_frames_natively_and_interactive_on_the_web() {
    let settings = OutputSettings::default();
    assert_eq!(settings.native_latency, NativeLatency::Frames(256));
    assert_eq!(settings.web_latency, WebLatency::Interactive);
    assert_eq!(settings.session, SessionType::Auto);
}

#[test]
fn web_latency_uses_the_latency_hint_names() {
    assert_eq!(WebLatency::Interactive.as_str(), "interactive");
    assert_eq!(WebLatency::Balanced.as_str(), "balanced");
    assert_eq!(WebLatency::Playback.as_str(), "playback");
}

#[test]
fn session_types_use_the_audio_session_names() {
    let names: Vec<_> = SessionType::ALL.iter().map(|s| s.as_str()).collect();
    assert_eq!(
        names,
        [
            "auto",
            "playback",
            "transient",
            "transient-solo",
            "ambient",
            "play-and-record"
        ]
    );
}
