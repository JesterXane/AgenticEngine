//! Snapshots: named sets of values, moved to one at a time with a duration and curve (step 5).

use engine_audio::{
    AudioConfig, BusDesc, Command, CompressorDesc, ConfigError, Gain, SnapshotDesc, Source,
};
use engine_core::ease::Ease;
use engine_testkit::audio::{RecordingSink, max_step, to_db};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;
/// Voices play hard left (pan -1), where the left gain is exactly 1, so levels read exactly
/// on the left channel; centred and panned playback is tested in `pan.rs`.
const LEFT: f32 = -1.0;
const RAMP: usize = 240;
/// 40 blocks: block boundaries fall on the move's quarter points.
const MOVE: usize = 5120;
const MOVE_SECONDS: f32 = MOVE as f32 / RATE as f32;

fn config() -> AudioConfig {
    let mut config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("verb", "master"),
        BusDesc::child("music", "master").send("verb", Gain::SILENT),
    ]);
    config.snapshots = vec![
        SnapshotDesc::new("quiet").bus_gain("music", Gain::linear(0.25)),
        SnapshotDesc::new("loud").bus_gain("music", Gain::UNITY),
        SnapshotDesc::new("wet").send_gain("music", "verb", Gain::linear(0.5)),
    ];
    config
}

/// A sink playing 1.0 on the music bus from frame 0.
fn sink_with(config: &AudioConfig) -> RecordingSink {
    let mut sink = RecordingSink::new(config, RATE).unwrap();
    let music = sink.layout().bus("music").unwrap();
    let buffer = sink.graph_mut().add_pcm(vec![1.0; 96_000]);
    sink.play_panned(Source::Pcm { buffer }, music, Gain::UNITY, LEFT, Some(0));
    sink
}

fn snapshot(sink: &mut RecordingSink, name: &str, seconds: f32, curve: Ease, at: u64) {
    let snapshot = sink.layout().snapshot(name).unwrap();
    sink.send(
        Command::Snapshot {
            snapshot,
            seconds,
            curve,
        },
        Some(at),
    );
}

#[test]
fn values_are_reached_at_the_duration() {
    let mut sink = sink_with(&config());
    snapshot(&mut sink, "quiet", MOVE_SECONDS, Ease::Linear, 0);
    sink.render(2 * MOVE);
    let left = sink.left();
    assert!(left[MOVE - 2] > 0.25);
    assert_eq!(left[MOVE - 1], 0.25, "reached at the duration");
    assert!(left[MOVE..].iter().all(|&s| s == 0.25), "and held");
}

#[test]
fn the_curve_shapes_the_move() {
    let half = |curve| {
        let mut sink = sink_with(&config());
        snapshot(&mut sink, "quiet", MOVE_SECONDS, curve, 0);
        sink.render(MOVE);
        sink.left()[MOVE / 2 - 1]
    };
    assert!(
        (half(Ease::Linear) - 0.625).abs() < 1e-5,
        "{}",
        half(Ease::Linear)
    );
    assert!(
        (half(Ease::InQuad) - 0.8125).abs() < 1e-5,
        "{}",
        half(Ease::InQuad)
    );
}

#[test]
fn an_interrupt_starts_from_the_current_values() {
    let mut sink = sink_with(&config());
    snapshot(&mut sink, "quiet", MOVE_SECONDS, Ease::Linear, 0);
    snapshot(
        &mut sink,
        "loud",
        MOVE_SECONDS,
        Ease::Linear,
        MOVE as u64 / 2,
    );
    sink.render(3 * MOVE);
    let left = sink.left();
    // No jump where the second move takes over: steps stay at the moves' own rates.
    let bound = 0.75 / MOVE as f32 + 1e-6;
    assert!(max_step(&left) <= bound, "step {}", max_step(&left));
    let turn = left[MOVE / 2 - 1];
    assert!((turn - 0.625).abs() < 1e-5);
    assert_eq!(
        left[MOVE / 2 + MOVE - 1],
        1.0,
        "the second target at its duration"
    );
}

#[test]
fn a_snapshot_moves_only_the_values_it_names() {
    let mut sink = sink_with(&config());
    snapshot(&mut sink, "wet", MOVE_SECONDS, Ease::Linear, 0);
    sink.render(2 * MOVE);
    // Music stays at 1.0 and its send rises to 0.5.
    assert_eq!(sink.left()[2 * MOVE - 1], 1.5);
}

#[test]
fn a_zero_duration_moves_in_one_ramp() {
    let mut sink = sink_with(&config());
    snapshot(&mut sink, "quiet", 0.0, Ease::Linear, 128);
    sink.render(1024);
    let left = sink.left();
    assert_eq!(left[127], 1.0);
    assert_eq!(left[128 + RAMP - 1], 0.25);
    assert!(max_step(&left) <= 0.75 / RAMP as f32 + 1e-6);
}

#[test]
fn a_direct_change_takes_its_value_out_of_the_move() {
    let mut sink = sink_with(&config());
    let music = sink.layout().bus("music").unwrap();
    snapshot(&mut sink, "quiet", MOVE_SECONDS, Ease::Linear, 0);
    sink.send(
        Command::BusGain {
            bus: music,
            gain: Gain::linear(0.5),
        },
        Some(1280),
    );
    sink.render(2 * MOVE);
    let left = sink.left();
    assert_eq!(left[1280 + RAMP - 1], 0.5);
    assert_eq!(left[2 * MOVE - 1], 0.5, "the move no longer drives it");
}

#[test]
fn snapshots_move_compressor_values() {
    let mut config = AudioConfig::new(vec![
        BusDesc::root("master").compressor(CompressorDesc::new(-20.0, 4.0, 0.0, 0.01, 0.1, 0.0)),
    ]);
    config.snapshots = vec![
        SnapshotDesc::new("open")
            .threshold("master", 0, 0.0)
            .makeup("master", 0, 0.0),
    ];
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let master = sink.layout().root();
    let buffer = sink.graph_mut().add_pcm(vec![1.0; 96_000]);
    sink.play_panned(Source::Pcm { buffer }, master, Gain::UNITY, LEFT, Some(0));
    snapshot(&mut sink, "open", MOVE_SECONDS, Ease::Linear, 48_000);
    sink.render(96_000);
    let left = sink.left();
    assert!(
        (-to_db(left[47_999]) - 15.0).abs() < 1e-3,
        "compressed first"
    );
    assert!(
        -to_db(left[95_999]) < 0.01,
        "a 0 dB threshold doesn't touch 0 dBFS"
    );
}

#[test]
fn unknown_snapshot_names_are_rejected() {
    let layout = config().layout().unwrap();
    assert!(layout.snapshot("quiet").is_ok());
    assert_eq!(
        layout.snapshot("combat").unwrap_err().to_string(),
        "no snapshot named \"combat\""
    );
}

#[test]
fn snapshots_naming_missing_values_are_rejected() {
    let base = || {
        AudioConfig::new(vec![
            BusDesc::root("master"),
            BusDesc::child("music", "master")
                .compressor(CompressorDesc::new(-20.0, 4.0, 0.0, 0.01, 0.1, 0.0)),
        ])
    };
    let mut bus = base();
    bus.snapshots = vec![SnapshotDesc::new("s").bus_gain("sfx", Gain::UNITY)];
    assert!(matches!(
        bus.layout().unwrap_err(),
        ConfigError::UnknownSnapshotValue { .. }
    ));
    let mut send = base();
    send.snapshots = vec![SnapshotDesc::new("s").send_gain("music", "master", Gain::UNITY)];
    assert!(matches!(
        send.layout().unwrap_err(),
        ConfigError::UnknownSnapshotValue { .. }
    ));
    let mut effect = base();
    effect.snapshots = vec![SnapshotDesc::new("s").ratio("music", 1, 2.0)];
    assert!(matches!(
        effect.layout().unwrap_err(),
        ConfigError::UnknownSnapshotValue { .. }
    ));
    let mut ratio = base();
    ratio.snapshots = vec![SnapshotDesc::new("s").ratio("music", 0, 0.5)];
    assert!(matches!(
        ratio.layout().unwrap_err(),
        ConfigError::BadValue { .. }
    ));
    let mut twice = base();
    twice.snapshots = vec![SnapshotDesc::new("s"), SnapshotDesc::new("s")];
    assert_eq!(
        twice.layout().unwrap_err(),
        ConfigError::DuplicateSnapshot("s".into())
    );
}
