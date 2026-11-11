//! Stereo sources, the stereo pan law and per-voice playback rate (part C step 1;
//! `DECISIONS.md`, 2026-11-09, "Track G wave 2, M3 audio parts C and E": "Stereo sources use
//! the spec's stereo law, with per-voice pitch", and "cubic playback rate").

use engine_audio::{AudioConfig, BusDesc, Command, Gain, Source, balance_matrix};
use engine_testkit::audio::{RecordingSink, max_step, peak};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;
/// 5 ms at 48 kHz.
const RAMP: usize = 240;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1e-6
}

fn sink() -> RecordingSink {
    let config = AudioConfig::new(vec![BusDesc::root("master")]);
    RecordingSink::new(&config, RATE).unwrap()
}

/// A stereo buffer holding `left` on one side and `right` on the other for `frames` frames.
fn constant_stereo(sink: &mut RecordingSink, left: f32, right: f32, frames: usize) -> Source {
    let samples = (0..frames).flat_map(|_| [left, right]).collect();
    Source::Pcm {
        buffer: sink.graph_mut().add_pcm_stereo(samples),
    }
}

fn rising_crossings(samples: &[f32]) -> usize {
    samples
        .windows(2)
        .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
        .count()
}

#[test]
fn a_centred_stereo_source_plays_each_side_on_its_own_channel() {
    let mut sink = sink();
    let master = sink.layout().root();
    let source = constant_stereo(&mut sink, 0.5, -0.25, 1000);
    sink.play(source, master, Gain::UNITY, Some(0));
    sink.render(256);
    assert_eq!(sink.left()[0], 0.5);
    assert_eq!(sink.right()[0], -0.25);
    assert_eq!(sink.left()[255], 0.5);
    assert_eq!(sink.right()[255], -0.25);
}

#[test]
fn the_stereo_pan_matches_the_specs_law_at_five_pans() {
    // Web Audio, "StereoPannerNode Panning", stereo input: for pan <= 0, x = pan + 1,
    // outputL = inputL + inputR * gainL and outputR = inputR * gainR; otherwise x = pan,
    // outputL = inputL * gainL and outputR = inputR + inputL * gainR; gainL = cos(x pi / 2),
    // gainR = sin(x pi / 2).
    let (in_l, in_r) = (1.0f32, 0.5f32);
    let cos_sin = |x: f64| {
        let a = x * std::f64::consts::FRAC_PI_2;
        (libm::cos(a) as f32, libm::sin(a) as f32)
    };
    for pan in [-1.0f32, -0.5, 0.0, 0.5, 1.0] {
        let expected = if pan <= 0.0 {
            let (gl, gr) = cos_sin(pan as f64 + 1.0);
            (in_l + in_r * gl, in_r * gr)
        } else {
            let (gl, gr) = cos_sin(pan as f64);
            (in_l * gl, in_r + in_l * gr)
        };
        let mut sink = sink();
        let master = sink.layout().root();
        let source = constant_stereo(&mut sink, in_l, in_r, 1000);
        sink.play_panned(source, master, Gain::UNITY, pan, Some(0));
        sink.render(128);
        let (l, r) = (sink.left()[64], sink.right()[64]);
        assert!(
            close(l, expected.0) && close(r, expected.1),
            "pan {pan}: got ({l}, {r}), the law gives {expected:?}"
        );
        // The same law as a bus's balance.
        let [ll, lr, rl, rr] = balance_matrix(pan);
        assert!(close(l, ll * in_l + lr * in_r) && close(r, rl * in_l + rr * in_r));
    }
}

#[test]
fn hard_pans_of_a_stereo_source_fold_both_sides_onto_one() {
    for (pan, expected) in [(-1.0f32, (1.5f32, 0.0f32)), (1.0, (0.0, 1.5))] {
        let mut sink = sink();
        let master = sink.layout().root();
        let source = constant_stereo(&mut sink, 1.0, 0.5, 1000);
        sink.play_panned(source, master, Gain::UNITY, pan, Some(0));
        sink.render(128);
        assert_eq!((sink.left()[10], sink.right()[10]), expected, "pan {pan}");
    }
}

#[test]
fn a_stereo_voices_gain_scales_both_sides() {
    let mut sink = sink();
    let master = sink.layout().root();
    let source = constant_stereo(&mut sink, 1.0, 0.5, 1000);
    sink.play(source, master, Gain::linear(0.5), Some(0));
    sink.render(128);
    assert_eq!(sink.left()[0], 0.5);
    assert_eq!(sink.right()[0], 0.25);
}

#[test]
fn moving_a_stereo_voices_pan_ramps_without_a_click() {
    let mut sink = sink();
    let master = sink.layout().root();
    let source = constant_stereo(&mut sink, 1.0, 1.0, 4000);
    let voice = sink.play(source, master, Gain::UNITY, Some(0));
    sink.send(Command::VoicePan { voice, pan: 1.0 }, Some(1000));
    sink.render(2000);
    let (left, right) = (sink.left(), sink.right());
    assert_eq!((left[999], right[999]), (1.0, 1.0));
    assert_eq!(
        (left[1000 + RAMP], right[1000 + RAMP]),
        (0.0, 2.0),
        "hard right: the left side joins the right"
    );
    let bound = 1.0 / RAMP as f32 + 1e-6;
    assert!(max_step(&left) <= bound && max_step(&right) <= bound);
}

#[test]
fn a_stereo_voice_ends_with_its_buffer() {
    let mut sink = sink();
    let master = sink.layout().root();
    let source = constant_stereo(&mut sink, 1.0, 1.0, 50);
    let voice = sink.play(source, master, Gain::UNITY, Some(10));
    sink.render(256);
    let left = sink.left();
    assert_eq!(left[59], 1.0);
    assert_eq!(left[60], 0.0);
    assert!(!sink.graph().is_playing(voice));
}

#[test]
fn an_odd_trailing_sample_of_a_stereo_buffer_is_dropped() {
    let mut sink = sink();
    let master = sink.layout().root();
    let buffer = sink
        .graph_mut()
        .add_pcm_stereo(vec![1.0, 1.0, 1.0, 1.0, 1.0]);
    sink.play(Source::Pcm { buffer }, master, Gain::UNITY, Some(0));
    sink.render(128);
    assert_eq!(sink.left()[..3], [1.0, 1.0, 0.0]);
}

#[test]
fn a_rate_of_two_halves_a_buffers_length() {
    let mut sink = sink();
    let master = sink.layout().root();
    let buffer = sink.graph_mut().add_pcm(vec![1.0; 1000]);
    let voice = sink.play(Source::Pcm { buffer }, master, Gain::UNITY, Some(0));
    sink.send(Command::VoiceRate { voice, rate: 2.0 }, Some(0));
    sink.render(1024);
    let left = sink.left();
    assert_eq!(left[499], 1.0, "frame 499 reads sample 998");
    assert_eq!(left[500], 0.0, "the buffer ended after 500 frames");
    assert!(!sink.graph().is_playing(voice));
}

#[test]
fn a_rate_of_a_half_doubles_a_buffers_length_and_interpolates() {
    let mut sink = sink();
    let master = sink.layout().root();
    // A straight line: cubic interpolation of a line is the line.
    let line: Vec<f32> = (0..100).map(|i| i as f32 / 100.0).collect();
    let buffer = sink.graph_mut().add_pcm(line);
    let voice = sink.play(Source::Pcm { buffer }, master, Gain::UNITY, Some(0));
    sink.send(Command::VoiceRate { voice, rate: 0.5 }, Some(0));
    sink.render(256);
    let left = sink.left();
    assert_eq!(left[20], 0.1, "frame 20 reads sample 10 exactly");
    assert!(close(left[21], 0.105), "frame 21 is halfway: {}", left[21]);
    assert!(close(left[101], 0.505));
    assert!(left[199] != 0.0, "frame 199 reads position 99.5");
    assert_eq!(left[200], 0.0, "the buffer ended after 200 frames");
    assert!(!sink.graph().is_playing(voice));
}

#[test]
fn a_rate_of_two_doubles_a_sines_zero_crossings() {
    let count = |rate: f32| {
        let mut sink = sink();
        let master = sink.layout().root();
        let voice = sink.play(Source::Sine { hz: 480.0 }, master, Gain::UNITY, Some(0));
        sink.send(Command::VoiceRate { voice, rate }, Some(0));
        sink.render(RATE as usize);
        let left = sink.left();
        let p = peak(&left);
        // At 960 Hz a cycle is 50 frames, none of them on the crest: the peak is sin(86.4 deg).
        assert!(p > 0.99 && p <= 1.0, "peak {p} at rate {rate}");
        rising_crossings(&left)
    };
    assert!((479..=480).contains(&count(1.0)));
    assert!((959..=960).contains(&count(2.0)));
    assert!((239..=240).contains(&count(0.5)));
}

#[test]
fn a_buffered_sine_played_at_twice_the_rate_sounds_an_octave_up() {
    let mut sink = sink();
    let master = sink.layout().root();
    // One second of 100 Hz.
    let sine: Vec<f32> = (0..RATE)
        .map(|i| libm::sin(std::f64::consts::TAU * 100.0 * i as f64 / RATE as f64) as f32)
        .collect();
    let buffer = sink.graph_mut().add_pcm(sine);
    let voice = sink.play(Source::Pcm { buffer }, master, Gain::UNITY, Some(0));
    sink.send(Command::VoiceRate { voice, rate: 2.0 }, Some(0));
    sink.render(RATE as usize);
    let left = sink.left();
    let half = RATE as usize / 2;
    let crossings = rising_crossings(&left[..half]);
    assert!(
        (99..=100).contains(&crossings),
        "{crossings} cycles in half a second: 200 Hz"
    );
    assert!(left[half..].iter().all(|&s| s == 0.0), "then it has ended");
}

#[test]
fn a_fractional_rate_reads_a_sine_buffer_closely() {
    // Cubic interpolation of a slow sine: at 100 Hz the error is far below 1e-4.
    let mut sink = sink();
    let master = sink.layout().root();
    let sine: Vec<f32> = (0..RATE)
        .map(|i| libm::sin(std::f64::consts::TAU * 100.0 * i as f64 / RATE as f64) as f32)
        .collect();
    let buffer = sink.graph_mut().add_pcm(sine);
    let voice = sink.play(Source::Pcm { buffer }, master, Gain::UNITY, Some(0));
    sink.send(Command::VoiceRate { voice, rate: 1.25 }, Some(0));
    sink.render(4096);
    let left = sink.left();
    for (frame, &got) in left.iter().enumerate().take(4000).skip(8) {
        let at = frame as f64 * 1.25;
        let ideal = libm::sin(std::f64::consts::TAU * 100.0 * at / RATE as f64) as f32;
        assert!(
            (got - ideal).abs() < 1e-4,
            "frame {frame}: {got} vs {ideal}"
        );
    }
}

#[test]
fn a_rate_at_the_voices_first_frame_applies_at_once_and_a_later_one_ramps() {
    let mut sink = sink();
    let master = sink.layout().root();
    let line: Vec<f32> = (0..40_000).map(|i| i as f32).collect();
    let buffer = sink.graph_mut().add_pcm(line);
    let voice = sink.play(Source::Pcm { buffer }, master, Gain::UNITY, Some(0));
    sink.send(Command::VoiceRate { voice, rate: 2.0 }, Some(0));
    sink.send(Command::VoiceRate { voice, rate: 4.0 }, Some(1000));
    sink.render(2048);
    let left = sink.left();
    assert_eq!(left[1], 2.0, "rate 2 from the first frame");
    assert_eq!(left[1000], 2000.0);
    // The rate climbs from 2 to 4 over the ramp, so the first step after it is between.
    let first = left[1001] - left[1000];
    assert!(first > 2.0 && first < 2.1, "first ramped step {first}");
    let after = left[1000 + RAMP + 2] - left[1000 + RAMP + 1];
    assert!((after - 4.0).abs() < 0.01, "rate 4 after the ramp: {after}");
}

#[test]
fn a_bad_rate_is_refused_and_counted() {
    let mut sink = sink();
    let master = sink.layout().root();
    let buffer = sink.graph_mut().add_pcm(vec![1.0; 300]);
    let voice = sink.play(Source::Pcm { buffer }, master, Gain::UNITY, Some(0));
    for rate in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        sink.send(Command::VoiceRate { voice, rate }, Some(0));
    }
    sink.render(512);
    assert_eq!(sink.graph().stats().invalid, 4);
    let left = sink.left();
    assert_eq!(left[299], 1.0, "the voice kept its rate of 1");
    assert_eq!(left[300], 0.0);
}

#[test]
fn rate_leaves_noise_alone() {
    let render = |rate: Option<f32>| {
        let mut sink = sink();
        let master = sink.layout().root();
        let voice = sink.play(Source::Noise { seed: 9 }, master, Gain::UNITY, Some(0));
        if let Some(rate) = rate {
            sink.send(Command::VoiceRate { voice, rate }, Some(0));
        }
        sink.render(512);
        sink.left()
    };
    assert_eq!(render(None), render(Some(3.0)));
}

#[test]
fn the_sink_describes_a_rate_change() {
    let mut sink = sink();
    let master = sink.layout().root();
    let voice = sink.play(Source::Sine { hz: 440.0 }, master, Gain::UNITY, Some(0));
    sink.send(Command::VoiceRate { voice, rate: 1.5 }, None);
    assert_eq!(sink.describe()[1], "frame 0: voice 1 rate 1.50 now");
}
