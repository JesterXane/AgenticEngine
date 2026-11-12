//! The `Spatializer` helper and the voice low-pass it drives (part E step 9; `DECISIONS.md`,
//! 2026-11-09, "Track G wave 2, M3 audio parts C and E": "pure functions plus a
//! `Spatializer` helper that sends gain and pan commands", M3E-Q1 (a); the rear cue's and
//! occlusion's low-pass, M3E-Q4 (b) and Q6 (b)).

use engine_audio::{
    AudioConfig, BusDesc, Command, Emitter, FilterKind, Gain, LOWPASS_OPEN, Listener, Sender,
    Source, SpatialSettings, Spatializer, VoiceId, biquad_coefficients, command_queue, spatialize,
};
use engine_testkit::audio::{RecordingSink, max_step};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;
/// 5 ms at 48 kHz.
const RAMP: usize = 240;

fn sink() -> RecordingSink {
    let config = AudioConfig::new(vec![BusDesc::root("master")]);
    RecordingSink::new(&config, RATE).unwrap()
}

/// A long buffer of 1.0, so the output reads as gains.
fn ones(sink: &mut RecordingSink) -> Source {
    Source::Pcm {
        buffer: sink.graph_mut().add_pcm(vec![1.0; 200_000]),
    }
}

fn lowpass(sink: &mut RecordingSink, voice: VoiceId, hz: f32, at: u64) {
    sink.send(Command::VoiceLowpass { voice, hz }, Some(at));
}

/// The amplitude of a settled sine in `samples`: the RMS times root 2.
fn amplitude(samples: &[f32]) -> f64 {
    let mean = samples.iter().map(|&s| s as f64 * s as f64).sum::<f64>() / samples.len() as f64;
    libm::sqrt(2.0 * mean)
}

// ---- The voice low-pass ----

#[test]
fn a_voices_low_pass_is_the_cookbooks_at_q_0_707() {
    for (hz, tone) in [
        (1000.0f32, 1000.0f32),
        (1000.0, 250.0),
        (1000.0, 8000.0),
        (4000.0, 12_000.0),
    ] {
        let mut sink = sink();
        let master = sink.layout().root();
        let voice = sink.play(Source::Sine { hz: tone }, master, Gain::UNITY, Some(0));
        lowpass(&mut sink, voice, hz, 0);
        sink.render(14_400);
        // The Cookbook low-pass's gain at the tone, from its coefficients.
        let q = std::f64::consts::FRAC_1_SQRT_2;
        let [b0, b1, b2, a1, a2] =
            biquad_coefficients(FilterKind::Lowpass, hz as f64, q, RATE as f64);
        let w = std::f64::consts::TAU * tone as f64 / RATE as f64;
        let (c1, s1, c2, s2) = (
            libm::cos(w),
            libm::sin(w),
            libm::cos(2.0 * w),
            libm::sin(2.0 * w),
        );
        let top = (b0 + b1 * c1 + b2 * c2, b1 * s1 + b2 * s2);
        let low = (1.0 + a1 * c1 + a2 * c2, a1 * s1 + a2 * s2);
        let expected =
            libm::sqrt((top.0 * top.0 + top.1 * top.1) / (low.0 * low.0 + low.1 * low.1));
        let got = amplitude(&sink.left()[4800..14_400]);
        assert!(
            (got - expected).abs() < 2e-3,
            "{tone} Hz through {hz} Hz: {got} vs {expected}"
        );
    }
}

#[test]
fn a_low_pass_on_the_first_frame_filters_from_the_start() {
    let mut sink = sink();
    let master = sink.layout().root();
    let source = ones(&mut sink);
    let voice = sink.play(source, master, Gain::UNITY, Some(0));
    lowpass(&mut sink, voice, 1000.0, 0);
    sink.render(4800);
    let left = sink.left();
    // A step into a low-pass: it starts at the filter's b0 and settles on the step's level.
    let q = std::f64::consts::FRAC_1_SQRT_2;
    let b0 = biquad_coefficients(FilterKind::Lowpass, 1000.0, q, RATE as f64)[0];
    assert!((left[0] as f64 - b0).abs() < 1e-6, "{} vs {b0}", left[0]);
    assert!((left[4799] - 1.0).abs() < 1e-4);
    assert_eq!(sink.right(), left, "both sides alike");
}

#[test]
fn a_low_pass_coming_in_and_going_out_mid_voice_makes_no_click() {
    let mut sink = sink();
    let master = sink.layout().root();
    let source = ones(&mut sink);
    let voice = sink.play(source, master, Gain::UNITY, Some(0));
    lowpass(&mut sink, voice, 1000.0, 2000);
    lowpass(&mut sink, voice, LOWPASS_OPEN, 6000);
    sink.render(9600);
    let left = sink.left();
    assert_eq!(left[1999], 1.0);
    // Cold, the filter alone would jump to its b0 (about 0.004 at 1 kHz): it is faded in.
    assert!(max_step(&left) < 0.01, "largest step {}", max_step(&left));
    assert!((left[5999] - 1.0).abs() < 1e-4, "settled on the same level");
    // Open again: back on the unfiltered signal, exactly, once the fade is over.
    assert!(left[6000 + RAMP..].iter().all(|&s| s == 1.0));
    assert_eq!(sink.graph().stats().invalid, 0);
}

#[test]
fn a_moving_cutoff_glides() {
    // Noise through a low-pass that drops from 8 kHz to 500 Hz: smoother after than before.
    let mut sink = sink();
    let master = sink.layout().root();
    let voice = sink.play(Source::Noise { seed: 4 }, master, Gain::UNITY, Some(0));
    lowpass(&mut sink, voice, 8000.0, 0);
    lowpass(&mut sink, voice, 500.0, 9600);
    sink.render(19_200);
    let left = sink.left();
    let roughness = |s: &[f32]| {
        s.windows(2)
            .map(|w| (w[1] - w[0]).abs() as f64)
            .sum::<f64>()
            / s.len() as f64
    };
    let (before, after) = (roughness(&left[4800..9600]), roughness(&left[14_400..]));
    assert!(after < 0.25 * before, "{before} before, {after} after");
    assert!(left.iter().all(|s| s.is_finite()));
}

#[test]
fn a_stereo_voice_is_filtered_on_both_sides() {
    let mut sink = sink();
    let master = sink.layout().root();
    // 12 kHz on the left, a level on the right.
    let samples: Vec<f32> = (0..20_000)
        .flat_map(|n| [if n % 4 < 2 { 1.0 } else { -1.0 }, 0.5])
        .collect();
    let buffer = sink.graph_mut().add_pcm_stereo(samples);
    let voice = sink.play(Source::Pcm { buffer }, master, Gain::UNITY, Some(0));
    lowpass(&mut sink, voice, 500.0, 0);
    sink.render(9600);
    let (left, right) = (sink.left(), sink.right());
    assert!(
        left[4800..].iter().all(|s| s.abs() < 0.01),
        "12 kHz is gone"
    );
    assert!(
        right[4800..].iter().all(|&s| (s - 0.5).abs() < 1e-4),
        "the level stays"
    );
}

#[test]
fn a_bad_cutoff_is_refused_and_counted() {
    let mut sink = sink();
    let master = sink.layout().root();
    let source = ones(&mut sink);
    let voice = sink.play(source, master, Gain::UNITY, Some(0));
    for hz in [0.0, -100.0, f32::NAN, f32::INFINITY] {
        lowpass(&mut sink, voice, hz, 0);
    }
    sink.render(512);
    assert_eq!(sink.graph().stats().invalid, 4);
    assert!(sink.left().iter().all(|&s| s == 1.0), "unfiltered");
    // Above the open cutoff is just open.
    lowpass(&mut sink, voice, 96_000.0, 512);
    sink.render(512);
    assert_eq!(sink.graph().stats().invalid, 4);
    assert!(sink.left().iter().all(|&s| s == 1.0));
}

#[test]
fn the_sink_describes_a_low_pass() {
    let mut sink = sink();
    sink.send(
        Command::VoiceLowpass {
            voice: VoiceId(3),
            hz: 4000.0,
        },
        None,
    );
    assert_eq!(sink.describe()[0], "frame 0: voice 3 low-pass 4000 Hz now");
}

// ---- The helper ----

/// Sends a spatializer's commands into a sink, and returns how many there were.
fn update(spatializer: &mut Spatializer, sink: &mut RecordingSink) -> usize {
    spatializer.update(&mut |command, at| {
        sink.send(command, at);
        true
    })
}

/// Plays a level at an emitter and tracks it: the voice starts at its placed gain and pan.
fn placed(spatializer: &mut Spatializer, sink: &mut RecordingSink, emitter: Emitter) -> VoiceId {
    let master = sink.layout().root();
    let source = ones(sink);
    let start = spatializer.place(&emitter, Gain::UNITY);
    let voice = sink.play_panned(source, master, Gain::linear(start.gain), start.pan, Some(0));
    spatializer.track(voice, emitter, Gain::UNITY);
    voice
}

/// Sweeps an emitter along x from -5 to 5 at `z`, for a listener facing `forward`, updating
/// every 480 frames, and returns the two sides.
fn sweep(forward: [f32; 3], z: f32) -> (Vec<f32>, Vec<f32>) {
    let mut sink = sink();
    let mut spatializer = Spatializer::new(SpatialSettings::default());
    spatializer.set_listener(Listener::new([0.0; 3], forward, [0.0, 1.0, 0.0]));
    let voice = placed(&mut spatializer, &mut sink, Emitter::at([-5.0, 0.0, z]));
    for step in 0..=100 {
        let x = -5.0 + step as f32 * 0.1;
        assert!(spatializer.set_emitter(voice, Emitter::at([x, 0.0, z])));
        update(&mut spatializer, &mut sink);
        sink.render(480);
    }
    (sink.left(), sink.right())
}

fn energy(samples: &[f32]) -> f64 {
    samples.iter().map(|&s| s as f64 * s as f64).sum()
}

#[test]
fn an_emitter_sweeping_left_to_right_moves_energy_from_left_to_right() {
    let (left, right) = sweep([0.0, 0.0, -1.0], -1.0);
    let third = left.len() / 3;
    assert!(
        energy(&left[..third]) > 4.0 * energy(&right[..third]),
        "it starts on the left"
    );
    assert!(
        energy(&right[2 * third..]) > 4.0 * energy(&left[2 * third..]),
        "and ends on the right"
    );
    // Passing in front, at its nearest, it is in the centre at about its full level.
    let middle = left.len() / 2 + 240;
    assert!((left[middle] - right[middle]).abs() < 0.2);
    assert!(left[middle] > 0.8);
    // Every change is ramped: no step is larger than a full swing over the ramp.
    let bound = std::f32::consts::SQRT_2 / RAMP as f32;
    assert!(max_step(&left) <= bound && max_step(&right) <= bound);
}

#[test]
fn a_turn_of_the_listener_mirrors_it() {
    let (left, right) = sweep([0.0, 0.0, -1.0], -1.0);
    // Turned right round, with the path in front of it again: left and right change places.
    let (turned_left, turned_right) = sweep([0.0, 0.0, 1.0], 1.0);
    // (To within the size of a change the helper doesn't send: the two runs round their
    // angles separately.)
    assert_eq!(turned_left.len(), right.len());
    for n in 0..left.len() {
        assert!((turned_left[n] - right[n]).abs() < 0.02, "frame {n}");
        assert!((turned_right[n] - left[n]).abs() < 0.02, "frame {n}");
    }
}

#[test]
fn only_changes_are_sent() {
    let mut sink = sink();
    let mut spatializer = Spatializer::new(SpatialSettings::default());
    let voice = placed(&mut spatializer, &mut sink, Emitter::at([2.0, 0.0, -2.0]));
    assert_eq!(
        update(&mut spatializer, &mut sink),
        0,
        "it started where it is"
    );
    assert_eq!(update(&mut spatializer, &mut sink), 0);
    // A move too small to hear sends nothing.
    spatializer.set_emitter(voice, Emitter::at([2.0001, 0.0, -2.0]));
    assert_eq!(update(&mut spatializer, &mut sink), 0);
    // A real move sends its gain and pan; the low-pass is still open, so it isn't sent.
    spatializer.set_emitter(voice, Emitter::at([4.0, 0.0, -1.0]));
    assert_eq!(update(&mut spatializer, &mut sink), 2);
    assert_eq!(update(&mut spatializer, &mut sink), 0);
    // Moving the listener changes every voice.
    spatializer.set_listener(Listener::new(
        [4.0, 0.0, 3.0],
        [0.0, 0.0, -1.0],
        [0.0, 1.0, 0.0],
    ));
    assert_eq!(update(&mut spatializer, &mut sink), 2);
    // Behind the listener and to one side, the rear cue closes the low-pass: three commands.
    spatializer.set_emitter(voice, Emitter::at([6.0, 0.0, 8.0]));
    assert_eq!(update(&mut spatializer, &mut sink), 3);
    let last = sink.log.last().unwrap().command;
    let expected = spatialize(
        spatializer.listener(),
        &Emitter::at([6.0, 0.0, 8.0]),
        spatializer.settings(),
    );
    assert_eq!(
        last,
        Command::VoiceLowpass {
            voice,
            hz: expected.lowpass_hz
        }
    );
}

#[test]
fn the_voices_own_gain_scales_the_placed_gain() {
    let mut sink = sink();
    let mut spatializer = Spatializer::new(SpatialSettings::default());
    let voice = placed(&mut spatializer, &mut sink, Emitter::at([0.0, 0.0, -4.0]));
    sink.render(128);
    assert_eq!(sink.left()[0], 0.25, "distance 4 under the inverse model");
    assert!(spatializer.set_gain(voice, Gain::linear(0.5)));
    assert_eq!(update(&mut spatializer, &mut sink), 1);
    sink.render(1024);
    assert_eq!(sink.left()[1000], 0.125);
    assert!(
        !spatializer.set_gain(VoiceId(99), Gain::UNITY),
        "not tracked"
    );
}

#[test]
fn occlusion_reaches_the_voice() {
    let mut sink = sink();
    let mut spatializer = Spatializer::new(SpatialSettings::default());
    let voice = placed(&mut spatializer, &mut sink, Emitter::at([0.0, 0.0, -1.0]));
    sink.render(128);
    spatializer.set_emitter(voice, Emitter::at([0.0, 0.0, -1.0]).occluded(1.0));
    assert_eq!(
        update(&mut spatializer, &mut sink),
        2,
        "a gain and a low-pass"
    );
    sink.render(9600);
    let left = sink.left();
    let expected = spatializer.settings().occlusion_gain.as_linear();
    assert!(
        (left[9000] - expected).abs() < 1e-3,
        "{} vs {expected}",
        left[9000]
    );
    assert!(max_step(&left) < 0.02, "no click");
}

#[test]
fn forgotten_voices_get_no_more_commands() {
    let mut sink = sink();
    let mut spatializer = Spatializer::new(SpatialSettings::default());
    let voice = placed(&mut spatializer, &mut sink, Emitter::at([1.0, 0.0, -1.0]));
    assert_eq!(spatializer.len(), 1);
    assert!(spatializer.forget(voice));
    assert!(!spatializer.forget(voice));
    assert!(spatializer.is_empty());
    assert!(!spatializer.set_emitter(voice, Emitter::at([9.0, 0.0, 0.0])));
    spatializer.set_listener(Listener::new(
        [50.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
    ));
    assert_eq!(update(&mut spatializer, &mut sink), 0);
}

#[test]
fn play_through_a_sender_starts_the_voice_in_place() {
    let mut sink = sink();
    let master = sink.layout().root();
    let source = ones(&mut sink);
    let (producer, mut consumer) = command_queue(64);
    let mut sender = Sender::new(producer);
    let mut spatializer = Spatializer::new(SpatialSettings::default());
    // Behind and to the right: quieter, panned and low-passed from its first frame.
    let emitter = Emitter::at([2.0, 0.0, 2.0]);
    let voice = spatializer.play(&mut sender, source, master, Gain::UNITY, emitter, Some(0));
    assert_eq!(voice, VoiceId(1));
    assert_eq!(spatializer.len(), 1);
    sink.graph_mut().drain(&mut consumer);
    sink.render(9600);
    let placed = spatialize(spatializer.listener(), &emitter, spatializer.settings());
    assert!(placed.lowpass_hz < LOWPASS_OPEN && placed.pan > 0.0);
    let (left, right) = (sink.left(), sink.right());
    assert!(right[9000] > left[9000], "on the right");
    let power = left[9000] * left[9000] + right[9000] * right[9000];
    assert!((power.sqrt() - placed.gain * std::f32::consts::SQRT_2).abs() < 1e-3);
    // Nothing more to send: the helper knows what the voice started with.
    assert_eq!(spatializer.update(&mut sender), 0);
    assert_eq!(sender.dropped(), 0);
}

#[test]
fn a_dropped_command_is_sent_again_next_time() {
    let mut sink = sink();
    let mut spatializer = Spatializer::new(SpatialSettings::default());
    let voice = placed(&mut spatializer, &mut sink, Emitter::at([2.0, 0.0, -2.0]));
    spatializer.set_emitter(voice, Emitter::at([-4.0, 0.0, -1.0]));
    // A full queue takes nothing.
    assert_eq!(spatializer.update(&mut |_, _| false), 0);
    assert_eq!(
        update(&mut spatializer, &mut sink),
        2,
        "both go once there is room"
    );
}
