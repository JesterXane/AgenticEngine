//! Sample-rate conversion at load: our own windowed-sinc resampler (part C step 5;
//! `DECISIONS.md`, 2026-11-09, "Track G wave 2, M3 audio parts C and E": "our own
//! windowed-sinc resampler at load", M3C-Q8 (a)).
//!
//! The error bounds here are loose on purpose: none of these tests had been run when they
//! were written. The filter's design figures (`engine/audio/src/resample.rs`) put the error
//! of a tone well inside the pass band near 1e-4 or better; the tests ask for 1e-3 (-60 dB),
//! to be tightened once measured.

use engine_audio::{Resampler, resample, resample_i16, resampled_frames};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const TAU: f64 = std::f64::consts::TAU;
/// Frames at each end of a converted buffer that the tests skip: there the filter reaches
/// past the buffer, where it reads silence.
const EDGE: usize = 80;

fn sine(hz: f64, rate: u32, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|n| libm::sin(TAU * hz * n as f64 / rate as f64) as f32)
        .collect()
}

/// The largest difference between `got` and a unit sine of `hz` at `rate`, away from the ends.
fn worst_error(got: &[f32], hz: f64, rate: u32) -> f64 {
    (EDGE..got.len() - EDGE)
        .map(|n| (got[n] as f64 - libm::sin(TAU * hz * n as f64 / rate as f64)).abs())
        .fold(0.0, f64::max)
}

fn rising_crossings(samples: &[f32]) -> usize {
    samples
        .windows(2)
        .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
        .count()
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |p, s| p.max(s.abs()))
}

#[test]
fn the_same_rate_is_the_identity() {
    let input: Vec<f32> = (0..1000).map(|i| (i as f32 * 0.37).wobble()).collect();
    assert_eq!(resample(&input, 1, 48_000, 48_000), input);
    assert_eq!(resample(&input, 2, 44_100, 44_100), input);
    let ints: Vec<i16> = (0..1000).map(|i| (i * 31 % 2000 - 1000) as i16).collect();
    assert_eq!(resample_i16(&ints, 1, 48_000, 48_000), ints);
}

/// A cheap wobble that needs no trig: the tests' inputs only have to be varied.
trait Wobble {
    fn wobble(self) -> f32;
}

impl Wobble for f32 {
    fn wobble(self) -> f32 {
        let t = self - libm::floorf(self);
        4.0 * (t - 0.5).abs() - 1.0
    }
}

#[test]
fn the_length_is_the_rounded_ratio() {
    for frames in [0usize, 1, 2, 100, 441, 12_345, 44_100] {
        let input = vec![0.25f32; frames];
        let out = resample(&input, 1, 44_100, 48_000);
        let expected = libm::round(frames as f64 * 48_000.0 / 44_100.0) as usize;
        assert_eq!(out.len(), expected, "{frames} frames up");
        assert_eq!(
            resampled_frames(frames as u64, 44_100, 48_000),
            expected as u64
        );

        let down = resample(&input, 1, 48_000, 44_100);
        let expected = libm::round(frames as f64 * 44_100.0 / 48_000.0) as usize;
        assert_eq!(down.len(), expected, "{frames} frames down");
    }
    // 44.1 kHz to 48 kHz is exactly 160 frames out for every 147 in.
    assert_eq!(resampled_frames(147, 44_100, 48_000), 160);
    assert_eq!(resampled_frames(44_100, 44_100, 48_000), 48_000);
    assert_eq!(resampled_frames(48_000, 48_000, 44_100), 44_100);
    assert_eq!(resampled_frames(1, 8_000, 48_000), 6);
    // Halves round up.
    assert_eq!(resampled_frames(1, 48_000, 24_000), 1);
    assert_eq!(resampled_frames(3, 48_000, 24_000), 2);
}

#[test]
fn a_1_khz_sine_keeps_its_frequency_from_44100_to_48000() {
    let input = sine(1000.0, 44_100, 44_100);
    let out = resample(&input, 1, 44_100, 48_000);
    assert_eq!(out.len(), 48_000);
    let cycles = rising_crossings(&out);
    assert!(
        (999..=1000).contains(&cycles),
        "{cycles} cycles in a second"
    );
    let error = worst_error(&out, 1000.0, 48_000);
    assert!(error < 1e-3, "the noise floor: worst error {error}");
}

#[test]
fn a_1_khz_sine_keeps_its_frequency_from_48000_to_44100() {
    let input = sine(1000.0, 48_000, 48_000);
    let out = resample(&input, 1, 48_000, 44_100);
    assert_eq!(out.len(), 44_100);
    let error = worst_error(&out, 1000.0, 44_100);
    assert!(error < 1e-3, "worst error {error}");
}

#[test]
fn tones_across_the_band_survive_going_up() {
    for hz in [50.0, 440.0, 5000.0, 12_000.0, 16_000.0] {
        let input = sine(hz, 44_100, 8820);
        let out = resample(&input, 1, 44_100, 48_000);
        let error = worst_error(&out, hz, 48_000);
        assert!(error < 2e-3, "{hz} Hz: worst error {error}");
    }
}

#[test]
fn going_down_removes_what_the_new_rate_cannot_hold() {
    // 23 kHz is above half of 44.1 kHz: it must not come through (or fold back) audibly.
    let input = sine(23_000.0, 48_000, 9600);
    let out = resample(&input, 1, 48_000, 44_100);
    let left = peak(&out[EDGE..out.len() - EDGE]);
    assert!(left < 1e-3, "{left} of a 23 kHz tone is left");
}

#[test]
fn a_level_stays_exactly_level() {
    // Every phase of the filter adds up to 1, so a constant comes out the same constant.
    for (from, to) in [(44_100, 48_000), (48_000, 44_100), (22_050, 48_000)] {
        let out = resample(&vec![0.5f32; 4000], 1, from, to);
        for &s in &out[EDGE..out.len() - EDGE] {
            assert!((s - 0.5).abs() < 1e-6, "{from} to {to}: {s}");
        }
    }
}

#[test]
fn chunks_give_the_same_samples_as_one_call() {
    let input: Vec<f32> = (0..5000).map(|i| (i as f32 * 0.013).wobble()).collect();
    let whole = resample(&input, 1, 44_100, 48_000);

    let mut resampler = Resampler::new(1, 44_100, 48_000).unwrap();
    let mut out = Vec::new();
    let mut at = 0;
    for size in [1usize, 2, 3, 50, 0, 147, 1000, 31, 5000] {
        let end = (at + size).min(input.len());
        resampler.process(&input[at..end], &mut out);
        at = end;
    }
    assert_eq!(at, input.len());
    resampler.finish(&mut out);
    assert_eq!(out, whole);
}

#[test]
fn output_keeps_pace_with_input() {
    // A stream must not wait for its end: after a chunk, all but the filter's reach is out.
    let mut resampler = Resampler::new(1, 44_100, 48_000).unwrap();
    let mut out = Vec::new();
    resampler.process(&vec![0.1f32; 4410], &mut out);
    assert!(
        out.len() > 4800 - 100 && out.len() < 4800,
        "{} frames out",
        out.len()
    );
    resampler.finish(&mut out);
    assert_eq!(out.len(), 4800);
}

#[test]
fn stereo_channels_are_converted_side_by_side() {
    let left = sine(1000.0, 44_100, 4410);
    let right = vec![0.5f32; 4410];
    let interleaved: Vec<f32> = left
        .iter()
        .zip(&right)
        .flat_map(|(&l, &r)| [l, r])
        .collect();
    let out = resample(&interleaved, 2, 44_100, 48_000);
    assert_eq!(out.len(), 2 * 4800);
    let out_left: Vec<f32> = out.iter().step_by(2).copied().collect();
    let out_right: Vec<f32> = out.iter().skip(1).step_by(2).copied().collect();
    assert_eq!(out_left, resample(&left, 1, 44_100, 48_000));
    assert_eq!(out_right, resample(&right, 1, 44_100, 48_000));
    // A trailing sample that is not a whole frame is dropped.
    let odd = resample(&interleaved[..interleaved.len() - 1], 2, 44_100, 48_000);
    assert_eq!(
        odd.len(),
        2 * resampled_frames(4409, 44_100, 48_000) as usize
    );
}

#[test]
fn a_ratio_with_many_phases_takes_the_slow_path_and_still_converts() {
    // 44,101 to 48,000 has 48,000 filter phases: too many to tabulate.
    let input = sine(1000.0, 44_101, 4410);
    let out = resample(&input, 1, 44_101, 48_000);
    assert_eq!(out.len(), resampled_frames(4410, 44_101, 48_000) as usize);
    let error = worst_error(&out, 1000.0, 48_000);
    assert!(error < 1e-3, "worst error {error}");
}

#[test]
fn i16_samples_convert_through_the_same_filter() {
    let input: Vec<i16> = sine(1000.0, 44_100, 4410)
        .iter()
        .map(|&s| libm::roundf(s * 16_384.0) as i16)
        .collect();
    let out = resample_i16(&input, 1, 44_100, 48_000);
    assert_eq!(out.len(), 4800);
    for (n, &got) in out.iter().enumerate().take(out.len() - EDGE).skip(EDGE) {
        let ideal = 16_384.0 * libm::sin(TAU * 1000.0 * n as f64 / 48_000.0);
        assert!(
            (got as f64 - ideal).abs() < 20.0,
            "frame {n}: {got} vs {ideal}"
        );
    }
    // Full-scale input can overshoot between samples: it clamps, and never wraps.
    let loud: Vec<i16> = (0..2000)
        .map(|i| if i / 20 % 2 == 0 { i16::MAX } else { i16::MIN })
        .collect();
    let out = resample_i16(&loud, 1, 44_100, 48_000);
    let agree = (EDGE..out.len() - EDGE)
        .filter(|&n| {
            // The input square wave's sign at this output frame, away from its edges.
            let at = n as f64 * 44_100.0 / 48_000.0;
            let into = at - 20.0 * libm::floor(at / 20.0);
            if !(4.0..16.0).contains(&into) {
                return true;
            }
            let high = (at as usize / 20).is_multiple_of(2);
            (out[n] > 0) == high
        })
        .count();
    assert_eq!(
        agree,
        out.len() - 2 * EDGE,
        "no sample wrapped to the other sign"
    );
}

#[test]
fn bad_arguments_give_nothing() {
    assert!(Resampler::new(0, 44_100, 48_000).is_none());
    assert!(Resampler::new(1, 0, 48_000).is_none());
    assert!(Resampler::new(1, 44_100, 0).is_none());
    assert!(resample(&[0.5; 10], 0, 44_100, 48_000).is_empty());
    assert!(resample(&[0.5; 10], 1, 0, 48_000).is_empty());
    assert!(resample_i16(&[5; 10], 1, 44_100, 0).is_empty());
    assert_eq!(resampled_frames(100, 0, 48_000), 0);
}
