//! The bus tree as data: validation, process order and name lookups (step 1).

use engine_audio::{AudioConfig, BusDesc, CompressorDesc, ConfigError, Gain, Layout};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn names(layout: &Layout) -> Vec<&str> {
    layout.order().iter().map(|&b| layout.name(b)).collect()
}

fn duck(key: &str) -> CompressorDesc {
    CompressorDesc::new(-20.0, 4.0, 6.0, 0.01, 0.1, 0.0).keyed_by(key)
}

#[test]
fn a_tree_builds_with_children_before_their_parents() {
    let config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("music", "master"),
        BusDesc::child("sfx", "master"),
        BusDesc::child("steps", "sfx"),
    ]);
    let layout = config.layout().expect("a valid tree");
    assert_eq!(names(&layout), ["music", "steps", "sfx", "master"]);
    assert_eq!(layout.root(), layout.bus("master").unwrap());
    assert_eq!(layout.bus_count(), 4);
}

#[test]
fn the_defaults_are_a_64_voice_cap_and_5_ms_ramps() {
    let config = AudioConfig::new(vec![BusDesc::root("master")]);
    assert_eq!(config.voice_cap, 64);
    assert_eq!(config.ramp_seconds, 0.005);
}

#[test]
fn duplicate_names_are_rejected() {
    let config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("sfx", "master"),
        BusDesc::child("sfx", "master"),
    ]);
    assert_eq!(
        config.layout().unwrap_err(),
        ConfigError::DuplicateBus("sfx".into())
    );
}

#[test]
fn a_tree_needs_exactly_one_root() {
    assert_eq!(
        AudioConfig::new(vec![]).layout().unwrap_err(),
        ConfigError::NoRoot
    );
    let two = AudioConfig::new(vec![BusDesc::root("a"), BusDesc::root("b")]);
    assert_eq!(
        two.layout().unwrap_err(),
        ConfigError::SeveralRoots("a".into(), "b".into())
    );
}

#[test]
fn unknown_parents_send_targets_and_keys_are_rejected() {
    let parent = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("sfx", "mastr"),
    ]);
    assert_eq!(
        parent.layout().unwrap_err(),
        ConfigError::UnknownParent {
            bus: "sfx".into(),
            parent: "mastr".into()
        }
    );
    let send = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("sfx", "master").send("verb", Gain::UNITY),
    ]);
    assert_eq!(
        send.layout().unwrap_err(),
        ConfigError::UnknownSend {
            bus: "sfx".into(),
            to: "verb".into()
        }
    );
    let key = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("music", "master").compressor(duck("sfx")),
    ]);
    assert_eq!(
        key.layout().unwrap_err(),
        ConfigError::UnknownKey {
            bus: "music".into(),
            key: "sfx".into()
        }
    );
}

#[test]
fn cycles_through_parents_sends_or_keys_are_rejected() {
    let parents = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("a", "b"),
        BusDesc::child("b", "a"),
    ]);
    assert_eq!(
        parents.layout().unwrap_err(),
        ConfigError::Cycle(vec!["a".into(), "b".into()])
    );
    let sends = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("a", "master").send("b", Gain::UNITY),
        BusDesc::child("b", "master").send("a", Gain::UNITY),
    ]);
    assert_eq!(
        sends.layout().unwrap_err(),
        ConfigError::Cycle(vec!["a".into(), "b".into()])
    );
    // A bus keyed by its own parent: the parent needs the child's output first.
    let key = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("music", "master").compressor(duck("master")),
    ]);
    assert_eq!(
        key.layout().unwrap_err(),
        ConfigError::Cycle(vec!["master".into(), "music".into()])
    );
}

#[test]
fn a_send_to_an_ancestor_is_allowed() {
    let config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("sfx", "master").send("master", Gain::db(-6.0)),
    ]);
    assert!(config.layout().is_ok());
}

#[test]
fn key_buses_are_ordered_before_the_buses_they_key() {
    let config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("music", "master").compressor(duck("sfx")),
        BusDesc::child("sfx", "master"),
    ]);
    let layout = config.layout().unwrap();
    assert_eq!(names(&layout), ["sfx", "music", "master"]);
}

#[test]
fn sends_are_ordered_before_their_targets() {
    let config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("verb", "master"),
        BusDesc::child("sfx", "master").send("verb", Gain::UNITY),
    ]);
    let layout = config.layout().unwrap();
    assert_eq!(names(&layout), ["sfx", "verb", "master"]);
}

#[test]
fn bad_values_are_rejected() {
    let ratio = AudioConfig::new(vec![
        BusDesc::root("master").compressor(CompressorDesc::new(-20.0, 0.5, 0.0, 0.01, 0.1, 0.0)),
    ]);
    assert!(matches!(
        ratio.layout().unwrap_err(),
        ConfigError::BadValue { .. }
    ));
    let attack = AudioConfig::new(vec![
        BusDesc::root("master").compressor(CompressorDesc::new(-20.0, 2.0, 0.0, -1.0, 0.1, 0.0)),
    ]);
    assert!(matches!(
        attack.layout().unwrap_err(),
        ConfigError::BadValue { .. }
    ));
    let knee = AudioConfig::new(vec![
        BusDesc::root("master").compressor(CompressorDesc::new(-20.0, 2.0, -3.0, 0.01, 0.1, 0.0)),
    ]);
    assert!(matches!(
        knee.layout().unwrap_err(),
        ConfigError::BadValue { .. }
    ));
    let mut cap = AudioConfig::new(vec![BusDesc::root("master")]);
    cap.voice_cap = 0;
    assert!(matches!(
        cap.layout().unwrap_err(),
        ConfigError::BadValue { .. }
    ));
    let mut ramp = AudioConfig::new(vec![BusDesc::root("master")]);
    ramp.ramp_seconds = f32::NAN;
    assert!(matches!(
        ramp.layout().unwrap_err(),
        ConfigError::BadValue { .. }
    ));
}

#[test]
fn names_are_looked_up_and_unknown_ones_rejected() {
    let config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("sfx", "master").send("master", Gain::UNITY),
    ]);
    let layout = config.layout().unwrap();
    let sfx = layout.bus("sfx").unwrap();
    assert_eq!(layout.name(sfx), "sfx");
    assert!(layout.send("sfx", "master").is_ok());
    assert_eq!(
        layout.bus("music").unwrap_err().to_string(),
        "no bus named \"music\""
    );
    assert!(layout.send("master", "sfx").is_err());
}
