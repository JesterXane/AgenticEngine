//! Bus balance for stereo buses (`DECISIONS.md`, 2026-11-09: the Web Audio `StereoPannerNode`
//! law for a stereo input, ramped like other gains, set by command and by snapshots).

use engine_audio::{
    AudioConfig, BusDesc, Command, ConfigError, Gain, SnapshotDesc, Source, balance_matrix,
};
use engine_core::ease::Ease;
use engine_testkit::audio::{RecordingSink, max_step};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;
const RAMP: usize = 240;
const HALF: f32 = std::f32::consts::FRAC_1_SQRT_2;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1e-6
}

#[test]
fn the_matrix_follows_the_stereo_panner_law() {
    // [left from left, left from right, right from left, right from right]
    assert_eq!(
        balance_matrix(0.0),
        [1.0, 0.0, 0.0, 1.0],
        "the centre passes through"
    );
    assert_eq!(
        balance_matrix(-1.0),
        [1.0, 1.0, 0.0, 0.0],
        "full left folds right in"
    );
    assert_eq!(
        balance_matrix(1.0),
        [0.0, 0.0, 1.0, 1.0],
        "full right folds left in"
    );
    // pan -0.5: x = 0.5, so the right channel's gain is sin(pi / 4) and it gives cos(pi / 4)
    // of itself to the left.
    let [ll, lr, rl, rr] = balance_matrix(-0.5);
    assert!(ll == 1.0 && close(lr, HALF) && rl == 0.0 && close(rr, HALF));
    let [ll, lr, rl, rr] = balance_matrix(0.5);
    assert!(close(ll, HALF) && lr == 0.0 && close(rl, HALF) && rr == 1.0);
    assert_eq!(balance_matrix(5.0), balance_matrix(1.0), "clamped");
    assert_eq!(
        balance_matrix(f32::NAN),
        balance_matrix(0.0),
        "NaN is the centre"
    );
}

/// A sink with a `sfx` bus at `balance`, playing 1.0 hard left at 0.5 and hard right at 0.25.
fn sides(balance: f32) -> RecordingSink {
    let config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("sfx", "master").balance(balance),
    ]);
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let sfx = sink.layout().bus("sfx").unwrap();
    let a = sink.graph_mut().add_pcm(vec![1.0; 48_000]);
    let b = sink.graph_mut().add_pcm(vec![1.0; 48_000]);
    // Hard pans reach the square root of 2: scale it out so the sides are exactly 0.5, 0.25.
    let out = 1.0 / std::f32::consts::SQRT_2;
    sink.play_panned(
        Source::Pcm { buffer: a },
        sfx,
        Gain::linear(0.5 * out),
        -1.0,
        Some(0),
    );
    sink.play_panned(
        Source::Pcm { buffer: b },
        sfx,
        Gain::linear(0.25 * out),
        1.0,
        Some(0),
    );
    sink
}

#[test]
fn a_centred_bus_passes_stereo_through_unchanged() {
    let mut centred = sides(0.0);
    centred.render(128);
    let (l, r) = (centred.left()[0], centred.right()[0]);
    assert!(close(l, 0.5) && close(r, 0.25), "({l}, {r})");
    let mut plain = {
        let config = AudioConfig::new(vec![
            BusDesc::root("master"),
            BusDesc::child("sfx", "master"),
        ]);
        let mut sink = RecordingSink::new(&config, RATE).unwrap();
        let sfx = sink.layout().bus("sfx").unwrap();
        sink.play(Source::Noise { seed: 4 }, sfx, Gain::UNITY, Some(0));
        sink
    };
    plain.render(256);
    let noise: Vec<f32> = plain.left();
    let mut again = {
        let config = AudioConfig::new(vec![
            BusDesc::root("master"),
            BusDesc::child("sfx", "master").balance(0.0),
        ]);
        let mut sink = RecordingSink::new(&config, RATE).unwrap();
        let sfx = sink.layout().bus("sfx").unwrap();
        sink.play(Source::Noise { seed: 4 }, sfx, Gain::UNITY, Some(0));
        sink
    };
    again.render(256);
    assert_eq!(again.left(), noise, "bit for bit");
}

#[test]
fn a_declared_balance_applies_from_the_first_frame() {
    let mut left = sides(-1.0);
    left.render(128);
    assert!(close(left.left()[0], 0.75), "both sides folded left");
    assert_eq!(left.right()[0], 0.0);
    let mut right = sides(1.0);
    right.render(128);
    assert_eq!(right.left()[0], 0.0);
    assert!(close(right.right()[0], 0.75), "both sides folded right");
}

#[test]
fn a_balance_change_ramps_without_a_click() {
    let mut sink = sides(0.0);
    let sfx = sink.layout().bus("sfx").unwrap();
    sink.send(
        Command::BusBalance {
            bus: sfx,
            balance: -1.0,
        },
        Some(1000),
    );
    sink.render(2000);
    let (left, right) = (sink.left(), sink.right());
    assert!(close(left[999], 0.5) && close(right[999], 0.25));
    assert!(close(left[1000 + RAMP - 1], 0.75), "folded after the ramp");
    assert_eq!(right[1000 + RAMP - 1], 0.0);
    let bound = 0.25 / RAMP as f32 + 1e-6;
    assert!(max_step(&left) <= bound && max_step(&right) <= bound);
}

#[test]
fn a_snapshot_moves_the_balance() {
    let mut config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("sfx", "master"),
    ]);
    config.snapshots = vec![SnapshotDesc::new("left").balance("sfx", -1.0)];
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let sfx = sink.layout().bus("sfx").unwrap();
    let left = sink.layout().snapshot("left").unwrap();
    let buffer = sink.graph_mut().add_pcm(vec![1.0; 48_000]);
    sink.play(Source::Pcm { buffer }, sfx, Gain::linear(0.5), Some(0));
    sink.send(
        Command::Snapshot {
            snapshot: left,
            seconds: 5120.0 / RATE as f32,
            curve: Ease::Linear,
        },
        Some(0),
    );
    sink.render(10_240);
    let (l, r) = (sink.left(), sink.right());
    assert!(
        close(l[5119], 1.0) && r[5119] == 0.0,
        "reached at the duration"
    );
    // Halfway the balance is -0.5: left keeps its 0.5 and takes cos(pi / 4) of the right.
    assert!(close(l[2559], 0.5 + 0.5 * HALF), "{}", l[2559]);
    assert!(close(r[2559], 0.5 * HALF), "{}", r[2559]);
}

#[test]
fn a_direct_balance_takes_it_out_of_the_snapshot() {
    let mut config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("sfx", "master"),
    ]);
    config.snapshots = vec![SnapshotDesc::new("left").balance("sfx", -1.0)];
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let sfx = sink.layout().bus("sfx").unwrap();
    let left = sink.layout().snapshot("left").unwrap();
    let buffer = sink.graph_mut().add_pcm(vec![1.0; 48_000]);
    sink.play(Source::Pcm { buffer }, sfx, Gain::linear(0.5), Some(0));
    sink.send(
        Command::Snapshot {
            snapshot: left,
            seconds: 0.1,
            curve: Ease::Linear,
        },
        Some(0),
    );
    sink.send(
        Command::BusBalance {
            bus: sfx,
            balance: 0.0,
        },
        Some(1280),
    );
    sink.render(9600);
    assert_eq!((sink.left()[9599], sink.right()[9599]), (0.5, 0.5));
}

#[test]
fn bad_balances_are_rejected() {
    let config = AudioConfig::new(vec![BusDesc::root("master").balance(f32::NAN)]);
    assert!(matches!(
        config.layout().unwrap_err(),
        ConfigError::BadValue { .. }
    ));
    let mut snapshot = AudioConfig::new(vec![BusDesc::root("master")]);
    snapshot.snapshots = vec![SnapshotDesc::new("s").balance("sfx", 0.5)];
    assert!(matches!(
        snapshot.layout().unwrap_err(),
        ConfigError::UnknownSnapshotValue { .. }
    ));
    let mut infinite = AudioConfig::new(vec![BusDesc::root("master")]);
    infinite.snapshots = vec![SnapshotDesc::new("s").balance("master", f32::INFINITY)];
    assert!(matches!(
        infinite.layout().unwrap_err(),
        ConfigError::BadValue { .. }
    ));
}

/// GOLDEN: recorded natively on 2026-11-12; WebAssembly (in Node) gives the same hash.
/// Two panned voices on a bus whose balance sweeps by command.
const BALANCE_GOLDEN: u64 = 0xe19afa9a0c066efe;

#[test]
fn balance_golden() {
    let config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("sfx", "master").balance(0.3),
    ]);
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let sfx = sink.layout().bus("sfx").unwrap();
    sink.play_panned(
        Source::Noise { seed: 8 },
        sfx,
        Gain::db(-9.0),
        -0.5,
        Some(0),
    );
    sink.play_panned(
        Source::Sine { hz: 196.0 },
        sfx,
        Gain::db(-6.0),
        0.6,
        Some(100),
    );
    sink.send(
        Command::BusBalance {
            bus: sfx,
            balance: -0.8,
        },
        Some(2000),
    );
    sink.render(4800);
    assert_eq!(
        sink.hash(),
        BALANCE_GOLDEN,
        "balance golden: {:#018x}",
        sink.hash()
    );
}
