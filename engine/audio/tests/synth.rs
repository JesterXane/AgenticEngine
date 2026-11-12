//! The synth kit: patches as data from a fixed module set, PolyBLEP oscillators, Cookbook
//! biquads and Web Audio's automation curves (part C step 3; `DECISIONS.md`, 2026-11-09,
//! "Track G wave 2, M3 audio parts C and E", M3C-Q1 (a) and M3C-Q2 (b)).
//!
//! The closed-form checks come from the pages the module cites: the Web Audio API Editor's
//! Draft of 6 November 2026 (waveforms, `AudioParam` automation) and the Audio EQ Cookbook
//! (W3C Note, 08 June 2021). The three patches at the end are ports of Meat Grinder's jump
//! whoosh, bone crack and saw loop (reference only: `src/audio.js`, `jump`, `crack` and
//! `makeLoop('saw')`), which prove the module set covers them.

use engine_audio::{
    AudioConfig, BusDesc, Command, ConfigError, Filter, FilterKind, Gain, Layer, Lfo, LfoTarget,
    Param, ParamEvent, Patch, PatchId, Source, VoiceId, Wave, biquad_coefficients,
    q_from_web_audio_db, wave_sample,
};
use engine_testkit::audio::{RecordingSink, max_step, peak};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;
const TAU: f64 = std::f64::consts::TAU;

fn config(patches: Vec<Patch>) -> AudioConfig {
    let mut config = AudioConfig::new(vec![BusDesc::root("master")]);
    config.patches = patches;
    config
}

fn sink(patches: Vec<Patch>) -> RecordingSink {
    RecordingSink::new(&config(patches), RATE).unwrap()
}

/// Plays the config's first patch at unity in the centre from frame 0.
fn play(sink: &mut RecordingSink, seed: u64) -> VoiceId {
    let master = sink.layout().root();
    sink.play(
        Source::Patch {
            patch: PatchId(0),
            seed,
        },
        master,
        Gain::UNITY,
        Some(0),
    )
}

/// Renders the first patch alone for `frames` frames and returns the left channel.
fn render(patch: Patch, frames: usize) -> Vec<f32> {
    let mut sink = sink(vec![patch]);
    play(&mut sink, 1);
    sink.render(frames);
    assert_eq!(sink.graph().stats().invalid, 0);
    sink.left()
}

/// A square wave at 1 Hz holds +1 for the first half second (after its first, smoothed,
/// sample), so a patch built on it plays its gain curve as samples.
fn dc() -> Layer {
    Layer::wave(Wave::Square, Param::constant(1.0))
}

fn tone(wave: Wave, hz: f32) -> Patch {
    Patch::new("tone").layer(Layer::wave(wave, Param::constant(hz)))
}

/// The amplitude of the `hz` component of `samples`, by correlating with a sine and cosine.
/// Exact when `samples` holds whole cycles of every component in it.
fn amplitude_at(samples: &[f64], hz: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (n, &s) in samples.iter().enumerate() {
        let a = TAU * hz * n as f64 / RATE as f64;
        re += s * libm::cos(a);
        im += s * libm::sin(a);
    }
    2.0 * libm::sqrt(re * re + im * im) / samples.len() as f64
}

fn rising_crossings(samples: &[f32]) -> usize {
    samples
        .windows(2)
        .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
        .count()
}

fn near(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance
}

// ---- Oscillators ----

#[test]
fn the_waves_are_the_web_audio_shapes() {
    let bare = |wave, phase| wave_sample(wave, phase, 0.0);
    assert_eq!(bare(Wave::Sine, 0.0), 0.0);
    assert!(near(bare(Wave::Sine, 0.25), 1.0, 1e-12));
    assert!(near(bare(Wave::Sine, 0.75), -1.0, 1e-12));
    // Square: 1 for the first half, -1 for the second.
    assert_eq!(bare(Wave::Square, 0.1), 1.0);
    assert_eq!(bare(Wave::Square, 0.49), 1.0);
    assert_eq!(bare(Wave::Square, 0.5), -1.0);
    assert_eq!(bare(Wave::Square, 0.9), -1.0);
    // Sawtooth: x(t) = t / pi on (-pi, pi], so it rises through 0 at phase 0 and drops at a half.
    assert_eq!(bare(Wave::Saw, 0.0), 0.0);
    assert_eq!(bare(Wave::Saw, 0.25), 0.5);
    assert!(near(bare(Wave::Saw, 0.499), 0.998, 1e-12));
    assert_eq!(bare(Wave::Saw, 0.5), -1.0);
    assert_eq!(bare(Wave::Saw, 0.75), -0.5);
    // Triangle: up to 1 at a quarter, down through 0 at a half to -1 at three quarters.
    assert_eq!(bare(Wave::Triangle, 0.0), 0.0);
    assert_eq!(bare(Wave::Triangle, 0.125), 0.5);
    assert_eq!(bare(Wave::Triangle, 0.25), 1.0);
    assert_eq!(bare(Wave::Triangle, 0.5), 0.0);
    assert_eq!(bare(Wave::Triangle, 0.75), -1.0);
    assert_eq!(bare(Wave::Triangle, 0.875), -0.5);
}

#[test]
fn polyblep_only_touches_the_sample_each_side_of_a_jump() {
    let dt = 0.01;
    for wave in [Wave::Saw, Wave::Square] {
        for phase in [0.02, 0.2, 0.48, 0.52, 0.7, 0.98] {
            assert_eq!(
                wave_sample(wave, phase, dt),
                wave_sample(wave, phase, 0.0),
                "{wave:?} at {phase}"
            );
        }
    }
    // On the jump itself the smoothed wave is halfway.
    assert!(near(wave_sample(Wave::Saw, 0.5, dt), 0.0, 1e-9));
    assert!(near(wave_sample(Wave::Square, 0.0, dt), 0.0, 1e-9));
    assert!(near(wave_sample(Wave::Square, 0.5, dt), 0.0, 1e-9));
    // Half a sample before the saw's drop: the bare 0.99 less (x + 1)^2 with x = -0.5.
    assert!(near(wave_sample(Wave::Saw, 0.495, dt), 0.99 - 0.25, 1e-9));
    // Half a sample after it: the bare -0.99 less (2x - x^2 - 1) with x = 0.5.
    assert!(near(wave_sample(Wave::Saw, 0.505, dt), -0.99 + 0.25, 1e-9));
}

#[test]
fn oscillators_play_their_frequency_at_full_scale() {
    for wave in [Wave::Sine, Wave::Triangle, Wave::Saw, Wave::Square] {
        let left = render(tone(wave, 480.0), RATE as usize);
        let cycles = rising_crossings(&left);
        assert!((478..=481).contains(&cycles), "{wave:?}: {cycles} cycles");
        let p = peak(&left);
        // A 480 Hz saw's last sample before its drop is 0.98.
        assert!(p > 0.95 && p < 1.05, "{wave:?}: peak {p}");
    }
}

#[test]
fn a_1760_hz_saws_alias_energy_is_below_a_bound() {
    // 1760 Hz at 48 kHz repeats every 300 frames (11 cycles), so a window of 3000 frames
    // holds whole cycles of every harmonic and every alias, and `amplitude_at` is exact.
    let left = render(tone(Wave::Saw, 1760.0), 4096);
    let window: Vec<f64> = left[600..3600].iter().map(|&s| s as f64).collect();

    // The same saw sampled bare, for comparison.
    let bare: Vec<f64> = (600..3600)
        .map(|n| {
            let phase = n as f64 * 1760.0 / RATE as f64;
            wave_sample(Wave::Saw, phase - libm::floor(phase), 0.0)
        })
        .collect();

    // Harmonic 27 (47,520 Hz) folds to 480 Hz, and harmonic 28 (49,280 Hz) to 1,280 Hz;
    // neither is a harmonic of 1760. Bare, harmonic k has amplitude 2 / (pi k).
    let bare_480 = amplitude_at(&bare, 480.0);
    let bare_1280 = amplitude_at(&bare, 1280.0);
    assert!(
        bare_480 > 0.015,
        "the bare saw aliases at 480 Hz: {bare_480}"
    );
    assert!(bare_1280 > 0.015, "and at 1280 Hz: {bare_1280}");

    // PolyBLEP scales harmonic k by sinc^2(f / rate): about 1e-4 and 7e-4 here, which puts
    // these two aliases near 2e-6 and 2e-5. The bound is 1e-4 (-80 dB).
    let alias_480 = amplitude_at(&window, 480.0);
    let alias_1280 = amplitude_at(&window, 1280.0);
    assert!(alias_480 < 1e-4, "alias at 480 Hz: {alias_480}");
    assert!(alias_1280 < 1e-4, "alias at 1280 Hz: {alias_1280}");

    // The fundamental keeps its level: 2 / pi, less 0.4% from the smoothing.
    let fundamental = amplitude_at(&window, 1760.0);
    assert!(near(fundamental, 0.634, 0.003), "fundamental {fundamental}");
}

#[test]
fn the_voices_rate_is_a_patchs_pitch() {
    let mut sink = sink(vec![tone(Wave::Saw, 240.0)]);
    let voice = play(&mut sink, 1);
    sink.send(Command::VoiceRate { voice, rate: 2.0 }, Some(0));
    sink.render(RATE as usize);
    let cycles = rising_crossings(&sink.left());
    assert!((478..=481).contains(&cycles), "{cycles} cycles: 480 Hz");
}

// ---- Filters ----

/// The magnitude of a biquad's response at `hz`.
fn response(c: [f64; 5], hz: f64) -> f64 {
    let w = TAU * hz / RATE as f64;
    let [b0, b1, b2, a1, a2] = c;
    let top_re = b0 + b1 * libm::cos(w) + b2 * libm::cos(2.0 * w);
    let top_im = -(b1 * libm::sin(w) + b2 * libm::sin(2.0 * w));
    let low_re = 1.0 + a1 * libm::cos(w) + a2 * libm::cos(2.0 * w);
    let low_im = -(a1 * libm::sin(w) + a2 * libm::sin(2.0 * w));
    libm::sqrt((top_re * top_re + top_im * top_im) / (low_re * low_re + low_im * low_im))
}

#[test]
fn a_lowpass_is_3_db_down_at_its_cutoff_with_q_0_707() {
    let q = std::f64::consts::FRAC_1_SQRT_2;
    let c = biquad_coefficients(FilterKind::Lowpass, 1000.0, q, RATE as f64);
    let at_cutoff = response(c, 1000.0);
    assert!(near(at_cutoff, q, 1e-9), "gain at the cutoff {at_cutoff}");
    let db = 20.0 * libm::log10(at_cutoff);
    assert!(near(db, -3.0103, 1e-3), "{db} dB");
    assert!(near(response(c, 0.001), 1.0, 1e-6), "unity at DC");
    assert!(response(c, 10_000.0) < 0.02, "well down a decade up");
}

#[test]
fn each_filter_kind_has_the_cookbooks_response() {
    let rate = RATE as f64;
    // Lowpass and highpass: the gain at the frequency is Q.
    for q in [0.5, 1.0, 2.0] {
        let low = biquad_coefficients(FilterKind::Lowpass, 2000.0, q, rate);
        let high = biquad_coefficients(FilterKind::Highpass, 2000.0, q, rate);
        assert!(near(response(low, 2000.0), q, 1e-9));
        assert!(near(response(high, 2000.0), q, 1e-9));
        assert!(
            near(response(high, 23_999.0), 1.0, 1e-3),
            "unity near Nyquist"
        );
        assert!(response(high, 20.0) < 1e-3, "nothing at the bottom");
    }
    // Bandpass (constant 0 dB peak): unity at the centre, and -3 dB points a bandwidth of
    // centre / Q apart (to the accuracy of the bilinear warp).
    let band = biquad_coefficients(FilterKind::Bandpass, 1200.0, 2.0, rate);
    assert!(near(response(band, 1200.0), 1.0, 1e-9));
    assert!(response(band, 300.0) < 0.3 && response(band, 4800.0) < 0.3);
    // Notch: nothing at the centre, unity far from it.
    let notch = biquad_coefficients(FilterKind::Notch, 1200.0, 2.0, rate);
    assert!(response(notch, 1200.0) < 1e-9);
    assert!(near(response(notch, 20.0), 1.0, 1e-3));
    assert!(near(response(notch, 20_000.0), 1.0, 0.02));
}

#[test]
fn filter_values_out_of_range_are_clamped_to_a_stable_filter() {
    for (hz, q) in [
        (0.0, 1.0),
        (-50.0, 1.0),
        (1.0e9, 1.0),
        (1000.0, 0.0),
        (1000.0, -3.0),
        (f64::NAN, f64::NAN),
        (f64::INFINITY, f64::INFINITY),
    ] {
        let c = biquad_coefficients(FilterKind::Lowpass, hz, q, RATE as f64);
        assert!(c.iter().all(|v| v.is_finite()), "({hz}, {q}): {c:?}");
        // Stable: the poles are inside the unit circle.
        let [_, _, _, a1, a2] = c;
        assert!(a2.abs() < 1.0 && a1.abs() < 1.0 + a2, "({hz}, {q}): {c:?}");
    }
}

#[test]
fn web_audios_q_in_db_converts_to_the_cookbooks_q() {
    assert_eq!(q_from_web_audio_db(0.0), 1.0);
    assert!(near(q_from_web_audio_db(20.0) as f64, 10.0, 1e-5));
    assert!(near(
        q_from_web_audio_db(-3.0103) as f64,
        std::f64::consts::FRAC_1_SQRT_2,
        1e-4
    ));
}

#[test]
fn a_sine_through_a_lowpass_at_its_cutoff_plays_3_db_down() {
    let patch = Patch::new("filtered").layer(
        Layer::wave(Wave::Sine, Param::constant(1000.0)).filter(Filter::new(
            FilterKind::Lowpass,
            Param::constant(1000.0),
            Param::constant(std::f32::consts::FRAC_1_SQRT_2),
        )),
    );
    let left = render(patch, 9600);
    // Once settled: 4800 frames are 100 whole cycles, so the RMS times root 2 is the amplitude.
    let settled = &left[4800..9600];
    let mean_square =
        settled.iter().map(|&s| s as f64 * s as f64).sum::<f64>() / settled.len() as f64;
    let amplitude = libm::sqrt(2.0 * mean_square);
    assert!(
        near(amplitude, std::f64::consts::FRAC_1_SQRT_2, 1e-3),
        "amplitude {amplitude}"
    );
}

#[test]
fn a_swept_filter_stays_finite_and_follows_its_frequency() {
    // White noise through a bandpass sweeping 200 Hz to 8 kHz: the zero-crossing rate rises.
    let patch = Patch::new("sweep").layer(Layer::noise().filter(Filter::new(
        FilterKind::Bandpass,
        Param::constant(200.0).exponential_to(8000.0, 1.0),
        Param::constant(4.0),
    )));
    let left = render(patch, RATE as usize);
    assert!(left.iter().all(|s| s.is_finite()));
    let early = rising_crossings(&left[..9600]);
    let late = rising_crossings(&left[38_400..]);
    assert!(late > 4 * early, "{early} crossings early, {late} late");
}

// ---- Automation ----

#[test]
fn an_envelope_has_web_audios_values_at_given_times() {
    // setValueAtTime(0, 0); linearRampToValueAtTime(1, 0.01);
    // exponentialRampToValueAtTime(0.0001, 0.11).
    let envelope = Param::constant(0.0)
        .linear_to(1.0, 0.01)
        .exponential_to(0.0001, 0.11);
    let left = render(Patch::new("env").layer(dc()).gain(envelope), 7200);
    let at = |seconds: f64| left[libm::round(seconds * RATE as f64) as usize] as f64;
    // The linear ramp: v = (t - 0) / 0.01.
    assert!(near(at(0.0025), 0.25, 1e-6));
    assert!(near(at(0.005), 0.5, 1e-6));
    assert!(near(at(0.01), 1.0, 1e-6));
    // The exponential ramp: v = 1 * (0.0001 / 1)^((t - 0.01) / 0.1).
    assert!(near(at(0.035), 0.1, 1e-6), "a quarter in: {}", at(0.035));
    assert!(near(at(0.06), 0.01, 1e-7), "halfway: {}", at(0.06));
    assert!(near(at(0.085), 0.001, 1e-8));
    // Then it holds.
    assert!(near(at(0.11), 0.0001, 1e-9));
    assert!(near(at(0.14), 0.0001, 1e-9));
}

#[test]
fn set_target_approaches_exponentially() {
    // setValueAtTime(1, 0); setTargetAtTime(0.2, 0.01, 0.02):
    // v = 0.2 + (1 - 0.2) e^(-(t - 0.01) / 0.02).
    let curve = Param::constant(0.0).set(0.0, 1.0).target(0.01, 0.2, 0.02);
    let left = render(Patch::new("target").layer(dc()).gain(curve), 9600);
    let at = |seconds: f64| left[libm::round(seconds * RATE as f64) as usize] as f64;
    assert!(near(at(0.005), 1.0, 1e-7));
    assert!(
        near(at(0.01), 1.0, 1e-7),
        "the curve starts from the value there"
    );
    for t in [0.02, 0.03, 0.05, 0.09, 0.15] {
        let expected = 0.2 + 0.8 * libm::exp(-(t - 0.01) / 0.02);
        assert!(
            near(at(t), expected, 1e-6),
            "at {t}: {} vs {expected}",
            at(t)
        );
    }
    assert!(max_step(&left[1..]) < 0.001, "no jump anywhere");
}

#[test]
fn a_set_value_jumps_and_a_zero_time_constant_jumps() {
    let curve = Param::constant(0.25).set(0.01, 0.75).target(0.02, 0.5, 0.0);
    let left = render(Patch::new("steps").layer(dc()).gain(curve), 2048);
    assert_eq!(left[479], 0.25);
    assert_eq!(left[480], 0.75);
    assert_eq!(left[959], 0.75);
    assert_eq!(left[960], 0.5);
    assert_eq!(left[2000], 0.5);
}

#[test]
fn an_exponential_ramp_from_zero_holds_then_jumps() {
    // "If V0 and V1 have opposite signs or if V0 is zero, then v(t) = V0 for T0 <= t < T1."
    let from_zero = Param::constant(0.0).exponential_to(0.5, 0.01);
    let left = render(Patch::new("zero").layer(dc()).gain(from_zero), 1024);
    assert_eq!(left[479], 0.0);
    assert_eq!(left[480], 0.5);

    let across = Param::constant(-0.5).exponential_to(0.5, 0.01);
    let left = render(Patch::new("signs").layer(dc()).gain(across), 1024);
    assert_eq!(left[479], -0.5);
    assert_eq!(left[480], 0.5);
}

#[test]
fn a_ramp_after_a_target_takes_its_place() {
    // The target at 0.01 never runs: the line starts there from the value before it.
    let curve = Param::constant(1.0)
        .target(0.01, 0.0, 0.5)
        .linear_to(0.5, 0.02);
    let left = render(Patch::new("replace").layer(dc()).gain(curve), 2048);
    assert_eq!(left[480], 1.0);
    assert!(near(left[720] as f64, 0.75, 1e-6), "halfway down the line");
    assert_eq!(left[960], 0.5);
    assert_eq!(left[2000], 0.5);
}

#[test]
fn two_targets_in_a_row_start_from_where_the_first_got_to() {
    let curve = Param::constant(1.0)
        .target(0.0, 0.0, 0.01)
        .target(0.01, 1.0, 0.01);
    let left = render(Patch::new("two").layer(dc()).gain(curve), 2048);
    let turn = libm::exp(-1.0); // the first, one time constant in
    assert!(near(left[480] as f64, turn, 1e-6));
    let expected = 1.0 + (turn - 1.0) * libm::exp(-1.0);
    assert!(near(left[960] as f64, expected, 1e-6));
}

#[test]
fn an_oscillators_frequency_ramps() {
    // 200 Hz to 800 Hz in a straight line over a second: the mean is 500 Hz.
    let patch = Patch::new("glide").layer(Layer::wave(
        Wave::Sine,
        Param::constant(200.0).linear_to(800.0, 1.0),
    ));
    let left = render(patch, RATE as usize);
    let cycles = rising_crossings(&left);
    assert!((498..=501).contains(&cycles), "{cycles} cycles");
    let first = rising_crossings(&left[..12_000]);
    let last = rising_crossings(&left[36_000..]);
    assert!(first < 80 && last > 170, "{first} then {last}");
}

// ---- LFO ----

#[test]
fn an_lfo_into_gain_adds_to_the_layers_gain() {
    // gain = 0.5 + 0.25 sin(2 pi 100 t), as an oscillator connected to a gain's AudioParam.
    let patch = Patch::new("tremolo").layer(dc().gain(Param::constant(0.5)).lfo(Lfo {
        wave: Wave::Sine,
        hz: 100.0,
        depth: 0.25,
        target: LfoTarget::Gain,
    }));
    let left = render(patch, 4800);
    for frame in [1usize, 60, 120, 240, 360, 1000, 4000] {
        let expected = 0.5 + 0.25 * libm::sin(TAU * 100.0 * frame as f64 / RATE as f64);
        assert!(
            near(left[frame] as f64, expected, 1e-6),
            "frame {frame}: {} vs {expected}",
            left[frame]
        );
    }
}

#[test]
fn an_lfo_into_frequency_adds_hertz() {
    // A 1 Hz square LFO of depth 1000 on a 1000 Hz sine: 2000 Hz for the first half second,
    // then 0 Hz.
    let patch = Patch::new("fm").layer(Layer::wave(Wave::Sine, Param::constant(1000.0)).lfo(Lfo {
        wave: Wave::Square,
        hz: 1.0,
        depth: 1000.0,
        target: LfoTarget::Frequency,
    }));
    let left = render(patch, RATE as usize);
    let high = rising_crossings(&left[..19_200]);
    assert!(
        (798..=801).contains(&high),
        "{high} cycles in 0.4 s: 2000 Hz"
    );
    let stopped = rising_crossings(&left[28_800..]);
    assert_eq!(stopped, 0, "at 0 Hz the oscillator stands still");
}

// ---- Noise ----

#[test]
fn patch_noise_is_seeded_and_fills_the_range() {
    let render = |seed: u64| {
        let mut sink = sink(vec![Patch::new("hiss").layer(Layer::noise())]);
        play(&mut sink, seed);
        sink.render(4800);
        sink.left()
    };
    let a = render(5);
    assert_eq!(a, render(5), "the same seed repeats");
    assert_ne!(a, render(6));
    assert!(a.iter().all(|s| (-1.0..=1.0).contains(s)));
    assert!(peak(&a) > 0.9);
}

#[test]
fn two_noise_layers_of_one_voice_differ() {
    let one = render(Patch::new("one").layer(Layer::noise()), 2048);
    let two = render(
        Patch::new("two")
            .layer(Layer::noise())
            .layer(Layer::noise().gain(Param::constant(-1.0))),
        2048,
    );
    assert!(
        two.iter().any(|&s| s.abs() > 0.1),
        "the layers have their own streams, so they don't cancel"
    );
    assert_ne!(one, two);
}

#[test]
fn a_slower_noise_rate_is_smoother() {
    let roughness = |rate: f32| {
        let patch = Patch::new("burst").layer(Layer::noise_at(Param::constant(rate)));
        let left = render(patch, 9600);
        left.windows(2)
            .map(|w| (w[1] - w[0]).abs() as f64)
            .sum::<f64>()
            / 9599.0
    };
    let (full, quarter) = (roughness(1.0), roughness(0.25));
    assert!(full > 0.5, "white noise jumps about: {full}");
    assert!(
        quarter < 0.5 * full,
        "{quarter} at a quarter rate, {full} at 1"
    );
}

// ---- Patches as voices ----

#[test]
fn a_patch_with_a_length_ends_by_itself_and_one_without_holds() {
    let timed = Patch::new("blip")
        .layer(Layer::wave(Wave::Sine, Param::constant(440.0)))
        .seconds(0.01);
    let mut sink = sink(vec![timed]);
    let voice = play(&mut sink, 1);
    sink.render(1024);
    let left = sink.left();
    assert!(left[479] != 0.0);
    assert!(left[480..].iter().all(|&s| s == 0.0), "480 frames long");
    assert!(!sink.graph().is_playing(voice));
    assert_eq!(sink.graph().voices(), 0);

    let mut sink = self::sink(vec![tone(Wave::Sine, 440.0)]);
    let voice = play(&mut sink, 1);
    sink.render(48_000);
    assert!(sink.graph().is_playing(voice), "held until stopped");
    sink.send(Command::Stop { voice }, None);
    sink.render(1024);
    assert!(!sink.graph().is_playing(voice));
    assert_eq!(sink.graph().voices(), 0);
}

#[test]
fn layers_mix_through_their_gains_and_the_patchs_envelope() {
    // Two "DC" layers at 0.5 and 0.25, through a patch gain of 0.5.
    let patch = Patch::new("mix")
        .layer(dc().gain(Param::constant(0.5)))
        .layer(dc().gain(Param::constant(0.25)))
        .gain(Param::constant(0.5));
    let left = render(patch, 256);
    assert_eq!(left[100], 0.375);
}

#[test]
fn a_patch_voice_takes_gain_pan_and_stop_like_any_other() {
    let mut sink = sink(vec![Patch::new("dc").layer(dc())]);
    let master = sink.layout().root();
    let voice = sink.play_panned(
        Source::Patch {
            patch: PatchId(0),
            seed: 0,
        },
        master,
        Gain::linear(0.5),
        -1.0,
        Some(0),
    );
    sink.send(Command::Stop { voice }, Some(1000));
    sink.render(2048);
    let (left, right) = (sink.left(), sink.right());
    assert_eq!(left[500], 0.5 * std::f32::consts::SQRT_2);
    assert_eq!(right[500], 0.0);
    assert_eq!(left[1000 + 240], 0.0, "stopped over the ramp");
}

#[test]
fn layout_finds_patches_by_name() {
    let config = config(vec![tone(Wave::Sine, 1.0), Patch::new("b").layer(dc())]);
    let layout = config.layout().unwrap();
    assert_eq!(layout.patch("tone"), Ok(PatchId(0)));
    assert_eq!(layout.patch("b"), Ok(PatchId(1)));
    assert!(layout.patch("c").is_err());
    assert_eq!(layout.patch_count(), 2);
}

#[test]
fn an_unknown_patch_is_invalid() {
    let mut sink = sink(vec![tone(Wave::Sine, 440.0)]);
    let master = sink.layout().root();
    sink.play(
        Source::Patch {
            patch: PatchId(1),
            seed: 0,
        },
        master,
        Gain::UNITY,
        Some(0),
    );
    sink.render(128);
    assert_eq!(sink.graph().stats().invalid, 1);
    assert_eq!(sink.graph().voices(), 0);
}

#[test]
fn bad_patches_are_refused() {
    let refused = |patch: Patch| {
        matches!(
            config(vec![patch]).layout(),
            Err(ConfigError::BadValue { .. })
        )
    };
    let sine = || Layer::wave(Wave::Sine, Param::constant(440.0));
    assert!(refused(Patch::new("empty")), "no layers");
    assert!(refused(Patch::new("len").layer(sine()).seconds(0.0)));
    assert!(refused(Patch::new("len").layer(sine()).seconds(f32::NAN)));
    assert!(refused(
        Patch::new("nan").layer(Layer::wave(Wave::Sine, Param::constant(f32::NAN)))
    ));
    assert!(refused(
        Patch::new("order")
            .layer(sine())
            .gain(Param::constant(1.0).set(0.5, 0.0).set(0.25, 1.0))
    ));
    assert!(refused(
        Patch::new("negative")
            .layer(sine())
            .gain(Param::constant(1.0).set(-0.1, 0.0))
    ));
    assert!(refused(
        Patch::new("to zero")
            .layer(sine())
            .gain(Param::constant(1.0).exponential_to(0.0, 0.1))
    ));
    assert!(refused(
        Patch::new("tau")
            .layer(sine())
            .gain(Param::constant(1.0).target(0.0, 0.0, -1.0))
    ));
    assert!(refused(Patch::new("lfo").layer(sine().lfo(Lfo {
        wave: Wave::Sine,
        hz: f32::INFINITY,
        depth: 1.0,
        target: LfoTarget::Gain,
    }))));
    assert!(
        refused(Patch::new("noise fm").layer(Layer::noise().lfo(Lfo {
            wave: Wave::Sine,
            hz: 2.0,
            depth: 1.0,
            target: LfoTarget::Frequency,
        }))),
        "noise has no frequency for an LFO to move"
    );
    // Two patches of one name.
    assert_eq!(
        config(vec![tone(Wave::Sine, 1.0), tone(Wave::Saw, 2.0)]).layout(),
        Err(ConfigError::DuplicatePatch("tone".into()))
    );
    // A good one, to show the helper can pass.
    assert!(!refused(Patch::new("ok").layer(sine()).seconds(0.5)));
}

#[test]
fn param_events_report_their_time() {
    let p = Param::constant(1.0)
        .set(0.1, 2.0)
        .linear_to(3.0, 0.2)
        .exponential_to(4.0, 0.3)
        .target(0.4, 5.0, 0.05);
    assert_eq!(p.start, 1.0);
    assert_eq!(
        p.events,
        vec![
            ParamEvent::Set {
                at: 0.1,
                value: 2.0
            },
            ParamEvent::Linear {
                end: 0.2,
                value: 3.0
            },
            ParamEvent::Exponential {
                end: 0.3,
                value: 4.0
            },
            ParamEvent::Target {
                at: 0.4,
                value: 5.0,
                time_constant: 0.05
            },
        ]
    );
}

#[test]
fn the_sink_describes_a_patch_voice() {
    let mut sink = sink(vec![tone(Wave::Sine, 440.0)]);
    play(&mut sink, 7);
    assert_eq!(
        sink.describe()[0],
        "frame 0: play voice 1 patch 0 seed 7 on bus 0 at 0.00 dB pan 0.00 at frame 0"
    );
}

// ---- Meat Grinder's sounds as patches ----

/// Meat Grinder's `envelope(peak, attack, end)`: up to the peak in a straight line, then an
/// exponential fall to 0.0001.
fn envelope(peak: f32, attack: f32, end: f32) -> Param {
    Param::constant(0.0)
        .linear_to(peak, attack)
        .exponential_to(0.0001, end)
}

/// The jump: "a cartoon whoosh, rising". A triangle tone gliding 320 to 900 Hz in 0.16 s and
/// 0.18 s of noise through a 1200 Hz bandpass, both under one envelope.
fn whoosh() -> Patch {
    Patch::new("whoosh")
        .layer(
            Layer::wave(
                Wave::Triangle,
                Param::constant(320.0).exponential_to(900.0, 0.16),
            )
            .gain(Param::constant(1.0).set(0.21, 0.0)),
        )
        .layer(
            Layer::noise()
                .filter(Filter::new(
                    FilterKind::Bandpass,
                    Param::constant(1200.0),
                    Param::constant(2.0),
                ))
                .gain(Param::constant(1.0).set(0.23, 0.0)),
        )
        .gain(envelope(0.35, 0.01, 0.22))
        .seconds(0.25)
}

/// "A sharp crack of bone (or blade): a click of high noise": noise through a 3 kHz highpass
/// (Web Audio Q 2, which is in dB for a highpass), up in 2 ms and gone by 30 ms.
fn crack() -> Patch {
    Patch::new("crack")
        .layer(Layer::noise().filter(Filter::new(
            FilterKind::Highpass,
            Param::constant(3000.0),
            Param::constant(q_from_web_audio_db(2.0)),
        )))
        .gain(envelope(1.0, 0.002, 0.03))
        .seconds(0.05)
}

/// The saw's held whine: "two detuned tones a fifth apart, and the hiss of the blade".
fn saw_loop() -> Patch {
    let band = || {
        Filter::new(
            FilterKind::Bandpass,
            Param::constant(1500.0),
            Param::constant(2.0),
        )
    };
    Patch::new("saw loop")
        .layer(Layer::wave(Wave::Saw, Param::constant(1200.0)).filter(band()))
        .layer(
            Layer::wave(Wave::Saw, Param::constant(1800.0))
                .filter(band())
                .gain(Param::constant(0.5)),
        )
        .layer(
            Layer::noise()
                .filter(Filter::new(
                    FilterKind::Highpass,
                    Param::constant(5000.0),
                    Param::constant(q_from_web_audio_db(0.7)),
                ))
                .gain(Param::constant(0.25)),
        )
}

/// Renders a patch for `frames` and checks it is sound: finite, audible and not clipping wildly.
fn checked(patch: Patch, frames: usize) -> RecordingSink {
    let mut sink = sink(vec![patch]);
    play(&mut sink, 22_222);
    sink.render(frames);
    assert_eq!(sink.graph().stats().invalid, 0);
    assert!(sink.samples.iter().all(|s| s.is_finite()));
    let p = peak(&sink.samples);
    assert!(p > 0.01 && p < 4.0, "peak {p}");
    sink
}

/// GOLDEN: recorded natively on 2026-11-12; WebAssembly (in Node) gives the same hash.
/// Meat Grinder's jump whoosh as a patch: a gliding triangle and
/// band-passed noise under one envelope.
const WHOOSH_GOLDEN: u64 = 0x2a748096f3a5d304;
/// GOLDEN: recorded natively on 2026-11-12; WebAssembly (in Node) gives the same hash.
/// Meat Grinder's bone crack as a patch: high-passed noise
/// under a 2 ms attack.
const CRACK_GOLDEN: u64 = 0xa75bb0fe1a62458c;
/// GOLDEN: recorded natively on 2026-11-12; WebAssembly (in Node) gives the same hash.
/// Meat Grinder's saw whine as a held patch: two PolyBLEP saws
/// through a bandpass, and high-passed noise.
const SAW_LOOP_GOLDEN: u64 = 0x2d44b8811004e898;

#[test]
fn whoosh_golden() {
    let sink = checked(whoosh(), 14_400);
    let left = sink.left();
    assert!(left[12_000..].iter().all(|&s| s == 0.0), "over in 0.25 s");
    // The envelope peaks 10 ms in and has fallen far by 0.2 s.
    assert!(peak(&left[..2400]) > 10.0 * peak(&left[9600..12_000]));
    assert_eq!(
        sink.hash(),
        WHOOSH_GOLDEN,
        "whoosh golden: {:#018x}",
        sink.hash()
    );
}

#[test]
fn crack_golden() {
    let sink = checked(crack(), 4800);
    let left = sink.left();
    assert!(left[2400..].iter().all(|&s| s == 0.0), "over in 0.05 s");
    assert!(
        peak(&left[..480]) > 10.0 * peak(&left[1200..2400]),
        "a click"
    );
    assert_eq!(
        sink.hash(),
        CRACK_GOLDEN,
        "crack golden: {:#018x}",
        sink.hash()
    );
}

#[test]
fn saw_loop_golden() {
    let sink = checked(saw_loop(), 9600);
    assert_eq!(sink.graph().voices(), 1, "held");
    assert_eq!(
        sink.hash(),
        SAW_LOOP_GOLDEN,
        "saw loop golden: {:#018x}",
        sink.hash()
    );
}

/// The saw loop at a playback rate, from 0.1 s to 0.3 s (whole cycles of 300 Hz), and the
/// amplitude of each multiple of 300 Hz up to 6 kHz: every line of its saws at rate 1 and 0.5.
fn saw_lines(rate: f32) -> Vec<(f64, f64)> {
    let mut sink = sink(vec![saw_loop()]);
    let voice = play(&mut sink, 22_222);
    sink.send(Command::VoiceRate { voice, rate }, Some(0));
    sink.render(14_400);
    assert_eq!(sink.graph().stats().invalid, 0);
    let window: Vec<f64> = sink.left()[4800..14_400]
        .iter()
        .map(|&s| s as f64)
        .collect();
    (1..=20)
        .map(|k| {
            let hz = 300.0 * k as f64;
            (hz, amplitude_at(&window, hz))
        })
        .collect()
}

fn strongest(lines: &[(f64, f64)]) -> (f64, f64) {
    lines.iter().copied().fold(
        (0.0, 0.0),
        |best, line| if line.1 > best.1 { line } else { best },
    )
}

/// `DECISIONS.md`, 2026-11-12, "Track G, M3's demo: music prefill and rate on filters": a
/// patch's playback rate scales its filters' cutoffs too, so a slowed patch is the same sound
/// played slower. The saw loop's strongest line is its 1200 Hz saw's, under the 1.5 kHz
/// band-pass; at rate 0.5 it moves down an octave, to 600 Hz under a 750 Hz band-pass. (When
/// rate moved only the oscillators, the band stayed at 1.5 kHz and the strongest line stayed
/// at 1200 Hz: the slower saw's second harmonic.)
#[test]
fn a_patchs_rate_moves_its_filters_too() {
    let normal = saw_lines(1.0);
    let slow = saw_lines(0.5);
    assert_eq!(strongest(&normal).0, 1200.0, "{normal:?}");
    assert_eq!(strongest(&slow).0, 600.0, "{slow:?}");
    // The two saws keep their balance through the moved band: the 1800 Hz saw's level over
    // the 1200 Hz saw's at rate 1 is the 900 Hz's over the 600 Hz's at rate 0.5, to within
    // the bilinear transform's warping (a few per cent this far below the Nyquist frequency).
    let at = |lines: &[(f64, f64)], hz: f64| lines.iter().find(|l| l.0 == hz).unwrap().1;
    let normal_balance = at(&normal, 1800.0) / at(&normal, 1200.0);
    let slow_balance = at(&slow, 900.0) / at(&slow, 600.0);
    assert!(
        near(slow_balance / normal_balance, 1.0, 0.05),
        "balance {normal_balance} at rate 1, {slow_balance} at rate 0.5"
    );
}
