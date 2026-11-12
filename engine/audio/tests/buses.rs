//! Buses: the gain type, mute, child buses, sends and smoothing ramps (step 3).

use engine_audio::{AudioConfig, BusDesc, Command, Gain, Source};
use engine_testkit::audio::{RecordingSink, max_step};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;
/// Voices play centred, where both pan gains are exactly 1, so levels read exactly; hard pans
/// are tested in `pan.rs`.
const CENTRE: f32 = 0.0;
const RAMP: usize = 240;

fn ones(sink: &mut RecordingSink) -> Source {
    Source::Pcm {
        buffer: sink.graph_mut().add_pcm(vec![1.0; 48_000]),
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1e-5
}

#[test]
fn gains_take_db_or_linear() {
    assert_eq!(Gain::db(0.0), Gain::UNITY);
    assert_eq!(Gain::UNITY.as_linear(), 1.0);
    assert!(close(Gain::db(-6.0).as_linear(), 0.501_187));
    assert!(close(Gain::db(6.0).as_linear(), 1.995_262));
    assert!(close(Gain::linear(0.5).as_db(), -6.020_6));
    assert_eq!(Gain::SILENT.as_db(), f32::NEG_INFINITY);
    assert_eq!(Gain::db(f32::NEG_INFINITY), Gain::SILENT);
    // Values that aren't a finite, non-negative level become silence.
    assert_eq!(Gain::linear(-1.0), Gain::SILENT);
    assert_eq!(Gain::linear(f32::NAN), Gain::SILENT);
    assert_eq!(Gain::linear(f32::INFINITY), Gain::SILENT);
    assert_eq!(Gain::db(f32::NAN), Gain::SILENT);
    assert_eq!(Gain::db(f32::INFINITY), Gain::SILENT);
}

#[test]
fn a_declared_bus_gain_applies_from_the_first_frame() {
    let config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("sfx", "master").gain(Gain::linear(0.25)),
    ]);
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let sfx = sink.layout().bus("sfx").unwrap();
    let source = ones(&mut sink);
    sink.play_panned(source, sfx, Gain::UNITY, CENTRE, Some(0));
    sink.render(256);
    assert_eq!(sink.left()[0], 0.25);
}

#[test]
fn a_gain_change_reaches_its_value_after_the_ramp_without_a_click() {
    let config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("sfx", "master"),
    ]);
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let sfx = sink.layout().bus("sfx").unwrap();
    let source = ones(&mut sink);
    sink.play_panned(source, sfx, Gain::UNITY, CENTRE, Some(0));
    sink.send(
        Command::BusGain {
            bus: sfx,
            gain: Gain::db(-6.0),
        },
        Some(1000),
    );
    sink.render(2000);
    let left = sink.left();
    let target = Gain::db(-6.0).as_linear();
    assert_eq!(left[999], 1.0);
    assert!(left[1000] < 1.0);
    assert_eq!(left[1000 + RAMP - 1], target, "reached after the ramp");
    assert!(left[1000 + RAMP..].iter().all(|&s| s == target));
    let bound = (1.0 - target) / RAMP as f32 + 1e-6;
    assert!(
        max_step(&left) <= bound,
        "step {} above {bound}",
        max_step(&left)
    );
}

#[test]
fn the_ramp_time_is_a_setting() {
    let mut config = AudioConfig::new(vec![BusDesc::root("master")]);
    config.ramp_seconds = 0.01;
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let master = sink.layout().root();
    let source = ones(&mut sink);
    sink.play_panned(source, master, Gain::UNITY, CENTRE, Some(0));
    sink.send(
        Command::BusGain {
            bus: master,
            gain: Gain::SILENT,
        },
        Some(0),
    );
    sink.render(1000);
    let left = sink.left();
    assert!(left[478] > 0.0);
    assert_eq!(left[479], 0.0, "480 frames is 10 ms");
}

#[test]
fn mute_ramps_to_silence_and_back_keeping_the_gain() {
    let config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("sfx", "master").gain(Gain::linear(0.5)),
    ]);
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let sfx = sink.layout().bus("sfx").unwrap();
    let source = ones(&mut sink);
    sink.play_panned(source, sfx, Gain::UNITY, CENTRE, Some(0));
    sink.send(
        Command::BusMute {
            bus: sfx,
            muted: true,
        },
        Some(500),
    );
    sink.send(
        Command::BusMute {
            bus: sfx,
            muted: false,
        },
        Some(1500),
    );
    sink.render(3000);
    let left = sink.left();
    assert_eq!(left[499], 0.5);
    assert_eq!(left[500 + RAMP - 1], 0.0);
    assert_eq!(left[1499], 0.0);
    assert_eq!(left[1500 + RAMP - 1], 0.5);
    assert!(max_step(&left) <= 0.5 / RAMP as f32 + 1e-6);
}

#[test]
fn a_muted_bus_starts_silent() {
    let config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("sfx", "master").muted(),
    ]);
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let sfx = sink.layout().bus("sfx").unwrap();
    let source = ones(&mut sink);
    sink.play_panned(source, sfx, Gain::UNITY, CENTRE, Some(0));
    sink.render(256);
    assert!(sink.left().iter().all(|&s| s == 0.0));
}

#[test]
fn child_buses_sum_into_their_parent_through_its_gain() {
    let config = AudioConfig::new(vec![
        BusDesc::root("master").gain(Gain::linear(0.5)),
        BusDesc::child("music", "master").gain(Gain::linear(0.5)),
        BusDesc::child("sfx", "master"),
        BusDesc::child("steps", "sfx").gain(Gain::linear(0.25)),
    ]);
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let music = sink.layout().bus("music").unwrap();
    let steps = sink.layout().bus("steps").unwrap();
    let a = ones(&mut sink);
    let b = ones(&mut sink);
    sink.play_panned(a, music, Gain::UNITY, CENTRE, Some(0));
    sink.play_panned(b, steps, Gain::UNITY, CENTRE, Some(0));
    sink.render(128);
    // (1 * 0.5 + 1 * 0.25) * 0.5
    assert_eq!(sink.left()[0], 0.375);
}

#[test]
fn send_levels_add_up() {
    let config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("verb", "master").gain(Gain::linear(0.5)),
        BusDesc::child("sfx", "master").send("verb", Gain::linear(0.5)),
    ]);
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let sfx = sink.layout().bus("sfx").unwrap();
    let source = ones(&mut sink);
    sink.play_panned(source, sfx, Gain::linear(0.5), CENTRE, Some(0));
    sink.render(128);
    // Direct 0.5, plus 0.5 sent at 0.5 through verb at 0.5.
    assert_eq!(sink.left()[0], 0.625);
}

#[test]
fn sends_are_taken_after_the_bus_gain_and_mute() {
    let config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("verb", "master"),
        BusDesc::child("sfx", "master")
            .gain(Gain::linear(0.5))
            .send("verb", Gain::UNITY),
    ]);
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let sfx = sink.layout().bus("sfx").unwrap();
    let source = ones(&mut sink);
    sink.play_panned(source, sfx, Gain::UNITY, CENTRE, Some(0));
    sink.send(
        Command::BusMute {
            bus: sfx,
            muted: true,
        },
        Some(128),
    );
    sink.render(1024);
    let left = sink.left();
    assert_eq!(left[0], 1.0, "0.5 direct and 0.5 sent");
    assert_eq!(left[1000], 0.0, "muting the bus mutes its sends");
}

#[test]
fn send_gain_changes_ramp() {
    let config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("verb", "master"),
        BusDesc::child("sfx", "master")
            .gain(Gain::SILENT)
            .send("verb", Gain::SILENT),
    ]);
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let sfx = sink.layout().bus("sfx").unwrap();
    let send = sink.layout().send("sfx", "verb").unwrap();
    sink.send(
        Command::BusGain {
            bus: sfx,
            gain: Gain::UNITY,
        },
        Some(0),
    );
    let source = ones(&mut sink);
    sink.play_panned(source, sfx, Gain::UNITY, CENTRE, Some(0));
    sink.send(
        Command::SendGain {
            send,
            gain: Gain::UNITY,
        },
        Some(1000),
    );
    sink.render(2000);
    let left = sink.left();
    assert_eq!(left[999], 1.0, "direct only");
    assert_eq!(left[1000 + RAMP - 1], 2.0, "direct plus the send");
    assert!(max_step(&left[300..]) <= 1.0 / RAMP as f32 + 1e-6);
}

#[test]
fn bad_bus_ids_are_counted_and_ignored() {
    let config = AudioConfig::new(vec![BusDesc::root("master")]);
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let source = ones(&mut sink);
    sink.play_panned(source, engine_audio::BusId(9), Gain::UNITY, CENTRE, Some(0));
    sink.render(128);
    assert!(sink.left().iter().all(|&s| s == 0.0));
    assert_eq!(sink.graph().stats().invalid, 1);
}

/// GOLDEN: recorded natively on 2026-11-12; WebAssembly (in Node) gives the same hash.
/// A three-level tree with a send, gain and mute changes: any
/// change to bus mixing or ramps changes it.
const BUSES_GOLDEN: u64 = 0x01da79249c1d1a9c;

#[test]
fn buses_golden() {
    let config = AudioConfig::new(vec![
        BusDesc::root("master").gain(Gain::db(-1.0)),
        BusDesc::child("verb", "master").gain(Gain::db(-9.0)),
        BusDesc::child("music", "master").gain(Gain::db(-4.0)),
        BusDesc::child("sfx", "master").send("verb", Gain::db(-6.0)),
        BusDesc::child("steps", "sfx"),
    ]);
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let music = sink.layout().bus("music").unwrap();
    let sfx = sink.layout().bus("sfx").unwrap();
    let steps = sink.layout().bus("steps").unwrap();
    sink.play(Source::Sine { hz: 220.0 }, music, Gain::UNITY, Some(0));
    sink.play(Source::Noise { seed: 5 }, steps, Gain::db(-10.0), Some(400));
    sink.send(
        Command::BusGain {
            bus: music,
            gain: Gain::db(-12.0),
        },
        Some(2000),
    );
    sink.send(
        Command::BusMute {
            bus: sfx,
            muted: true,
        },
        Some(6000),
    );
    sink.render(9600);
    assert_eq!(
        sink.hash(),
        BUSES_GOLDEN,
        "buses golden: {:#018x}",
        sink.hash()
    );
}
