//! Equal-power pan for each voice (`DECISIONS.md`, 2026-11-09, "Track G wave 1, the builders'
//! questions": equal-power pan in part A), by the Web Audio `StereoPannerNode` law for a mono
//! input.

use engine_audio::{AudioConfig, BusDesc, Command, Gain, Source, pan_gains};
use engine_testkit::audio::{RecordingSink, max_step};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;
const RAMP: usize = 240;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1e-6
}

fn sink() -> RecordingSink {
    let config = AudioConfig::new(vec![BusDesc::root("master")]);
    RecordingSink::new(&config, RATE).unwrap()
}

fn ones(sink: &mut RecordingSink) -> Source {
    Source::Pcm {
        buffer: sink.graph_mut().add_pcm(vec![1.0; 48_000]),
    }
}

#[test]
fn the_law_is_equal_power() {
    let (l, r) = pan_gains(0.0);
    assert!(close(l, std::f32::consts::FRAC_1_SQRT_2), "centre left {l}");
    assert!(
        close(r, std::f32::consts::FRAC_1_SQRT_2),
        "centre right {r}"
    );
    assert_eq!(pan_gains(-1.0), (1.0, 0.0), "hard left");
    let (l, r) = pan_gains(1.0);
    assert!(l.abs() < 1e-7 && r == 1.0, "hard right ({l}, {r})");
    for i in -10..=10 {
        let (l, r) = pan_gains(i as f32 / 10.0);
        assert!((l * l + r * r - 1.0).abs() < 1e-6, "power at {i}");
    }
    // pan 0.5: x = 0.75, so cos and sin of 3 pi / 8.
    let (l, r) = pan_gains(0.5);
    assert!(
        close(l, 0.382_683_43) && close(r, 0.923_879_5),
        "({l}, {r})"
    );
}

#[test]
fn pan_is_clamped_and_nan_is_centre() {
    assert_eq!(pan_gains(-3.0), pan_gains(-1.0));
    assert_eq!(pan_gains(7.0), pan_gains(1.0));
    assert_eq!(pan_gains(f32::NAN), pan_gains(0.0));
}

#[test]
fn a_voice_plays_centred_by_default() {
    let mut sink = sink();
    let master = sink.layout().root();
    let source = ones(&mut sink);
    sink.play(source, master, Gain::UNITY, Some(0));
    sink.render(128);
    let (l, r) = pan_gains(0.0);
    assert_eq!(sink.left()[0], l);
    assert_eq!(sink.right()[0], r);
}

#[test]
fn a_voice_plays_at_its_pan_from_its_first_frame() {
    let mut sink = sink();
    let master = sink.layout().root();
    let source = ones(&mut sink);
    sink.play_panned(source, master, Gain::UNITY, 0.5, Some(0));
    sink.render(128);
    let (l, r) = pan_gains(0.5);
    assert_eq!(sink.left()[0], l);
    assert_eq!(sink.right()[0], r);
}

#[test]
fn a_pan_change_ramps_without_a_click() {
    let mut sink = sink();
    let master = sink.layout().root();
    let source = ones(&mut sink);
    let voice = sink.play_panned(source, master, Gain::UNITY, -1.0, Some(0));
    sink.send(Command::VoicePan { voice, pan: 1.0 }, Some(1000));
    sink.render(2000);
    let (left, right) = (sink.left(), sink.right());
    assert_eq!((left[999], right[999]), (1.0, 0.0));
    let (l, r) = pan_gains(1.0);
    assert_eq!(left[1000 + RAMP - 1], l, "the new pan after the ramp");
    assert_eq!(right[1000 + RAMP - 1], r);
    let bound = 1.0 / RAMP as f32 + 1e-6;
    assert!(max_step(&left) <= bound && max_step(&right) <= bound);
}

#[test]
fn pan_moves_a_voice_and_not_its_bus() {
    // Two voices on one bus, panned apart, keep their sides.
    let mut sink = sink();
    let master = sink.layout().root();
    let a = ones(&mut sink);
    let b = ones(&mut sink);
    sink.play_panned(a, master, Gain::linear(0.5), -1.0, Some(0));
    sink.play_panned(b, master, Gain::linear(0.25), 1.0, Some(0));
    sink.render(128);
    let hard_right_left = pan_gains(1.0).0;
    assert!(close(sink.left()[0], 0.5 + 0.25 * hard_right_left));
    assert_eq!(sink.right()[0], 0.25);
}

/// GOLDEN: record on first run. Noise and a sine panned apart, with a pan sweep.
const PAN_GOLDEN: u64 = 0;

#[test]
fn pan_golden() {
    let mut sink = sink();
    let master = sink.layout().root();
    let noise = sink.play_panned(
        Source::Noise { seed: 2 },
        master,
        Gain::db(-12.0),
        -0.7,
        Some(0),
    );
    sink.play_panned(
        Source::Sine { hz: 262.0 },
        master,
        Gain::db(-6.0),
        0.4,
        Some(300),
    );
    sink.send(
        Command::VoicePan {
            voice: noise,
            pan: 0.9,
        },
        Some(2400),
    );
    sink.render(4800);
    assert_eq!(sink.hash(), PAN_GOLDEN, "pan golden: {:#018x}", sink.hash());
}
