//! M15 wave 2, audio level (`DECISIONS.md`: 2026-11-10, "Track G wave 2, M15 the asset
//! pipeline", Q22, audio with a level critic; 2026-11-11, "Track G, M15 figure-ground,
//! exemplars, the style critic and audio", loudness in LUFS plus true peak by ITU-R BS.1770,
//! checked against the standard's own test signals).
//!
//! The filter numbers are Recommendation ITU-R BS.1770-5 (11/2023), Annex 1, Tables 1 and 2, and
//! Annex 2. The test signals are EBU Tech 3341 (2023), Table 1, cases 1 to 6 and 15 to 19, and
//! BS.1770-5's own statement about a 997 Hz sine. Both documents were read on 2026-11-11.

use engine_agent::loudness::{
    K_STAGE_1, K_STAGE_2, TRUE_PEAK_PHASES, integrated, k_weighting, true_peak,
};
use engine_audio_decode::wav::Sound;
use engine_core::math::{pow, sin};

const TAU: f64 = std::f64::consts::TAU;

/// The amplitude of a level in dB relative to full scale.
fn amplitude(db: f64) -> f64 {
    pow(10.0, db / 20.0)
}

/// A sine of `hz` at `rate`, in runs of `(seconds, peak level in dBFS)`, the phase running on
/// from one run to the next.
fn tone(rate: u32, hz: f64, runs: &[(f64, f64)]) -> Vec<f64> {
    let mut out = Vec::new();
    for &(seconds, db) in runs {
        let count = (seconds * f64::from(rate)).round() as usize;
        let level = amplitude(db);
        for _ in 0..count {
            let n = out.len() as f64;
            out.push(level * sin(TAU * hz * n / f64::from(rate)));
        }
    }
    out
}

fn stereo(rate: u32, one: Vec<f64>) -> Sound {
    Sound::new(rate, vec![one.clone(), one]).unwrap()
}

fn within(got: f64, want: f64, tolerance: f64) {
    assert!(
        (got - want).abs() <= tolerance,
        "got {got}, want {want} within {tolerance}"
    );
}

#[test]
fn the_filters_are_the_standards_at_48_khz() {
    // BS.1770-5, Annex 1, Table 1 (b0, b1, b2, a1, a2) and Table 2.
    assert_eq!(
        K_STAGE_1,
        [
            1.53512485958697,
            -2.69169618940638,
            1.19839281085285,
            -1.69065929318241,
            0.73248077421585
        ]
    );
    assert_eq!(
        K_STAGE_2,
        [1.0, -2.0, 1.0, -1.99004745483398, 0.99007225036621]
    );
    assert_eq!(k_weighting(48_000), [K_STAGE_1, K_STAGE_2]);
    // Annex 2: four phases of twelve, each the reverse of its opposite.
    assert_eq!(TRUE_PEAK_PHASES[0][0], 0.0017089843750);
    assert_eq!(TRUE_PEAK_PHASES[1][5], 0.4650878906250);
    assert_eq!(TRUE_PEAK_PHASES[3][5], 0.9721679687500);
    for k in 0..12 {
        assert_eq!(TRUE_PEAK_PHASES[0][k], TRUE_PEAK_PHASES[3][11 - k]);
        assert_eq!(TRUE_PEAK_PHASES[1][k], TRUE_PEAK_PHASES[2][11 - k]);
    }
}

#[test]
fn another_sampling_rate_gets_filters_of_the_same_response() {
    // "Implementations at other sampling rates will require different coefficient values,
    // which should be chosen to provide the same frequency response" (Annex 1). The filters
    // for another rate are worked from the 48 kHz ones; worked back at 48 kHz they must be the
    // table again.
    let again = engine_agent::loudness::k_weighting_for(48_000.0);
    for (stage, table) in [K_STAGE_1, K_STAGE_2].iter().enumerate() {
        for (k, want) in table.iter().enumerate() {
            assert!(
                (again[stage][k] - want).abs() < 1e-9,
                "stage {stage}, coefficient {k}: {} against {want}",
                again[stage][k]
            );
        }
    }
    assert_ne!(k_weighting(44_100), k_weighting(48_000));
    // The same tone reads the same at either rate.
    let at = |rate: u32| integrated(&stereo(rate, tone(rate, 1000.0, &[(5.0, -23.0)]))).unwrap();
    within(at(44_100), at(48_000), 0.02);
    within(at(96_000), at(48_000), 0.02);
}

#[test]
fn a_full_scale_997_hz_sine_in_one_channel_reads_minus_3_01() {
    // BS.1770-5, Annex 1: "If a 0 dB FS, 1 kHz (997 Hz to be exact ...) sine wave is applied to
    // the left, centre, or right channel input, the indicated loudness will equal -3.01 LKFS."
    let left = tone(48_000, 997.0, &[(10.0, 0.0)]);
    let silent = vec![0.0; left.len()];
    let sound = Sound::new(48_000, vec![left, silent]).unwrap();
    within(integrated(&sound).unwrap(), -3.01, 0.01);
}

#[test]
fn the_ebu_tone_cases_read_what_the_ebu_says() {
    // EBU Tech 3341, Table 1. Each expects the integrated loudness within 0.1 LU.
    let case =
        |runs: &[(f64, f64)]| integrated(&stereo(48_000, tone(48_000, 1000.0, runs))).unwrap();
    // 1: stereo sine, 1000 Hz, -23.0 dBFS, 20 s.
    within(case(&[(20.0, -23.0)]), -23.0, 0.1);
    // 2: as 1 at -33.0 dBFS.
    within(case(&[(20.0, -33.0)]), -33.0, 0.1);
    // 3: 10 s at -36.0, 60 s at -23.0, 10 s at -36.0: the quiet ends are gated out.
    within(
        case(&[(10.0, -36.0), (60.0, -23.0), (10.0, -36.0)]),
        -23.0,
        0.1,
    );
    // 4: as 3 with 10 s at -72.0 before and after, under the absolute gate.
    within(
        case(&[
            (10.0, -72.0),
            (10.0, -36.0),
            (60.0, -23.0),
            (10.0, -36.0),
            (10.0, -72.0),
        ]),
        -23.0,
        0.1,
    );
    // 5: 20 s at -26.0, 20.1 s at -20.0, 20 s at -26.0: nothing is gated out.
    within(
        case(&[(20.0, -26.0), (20.1, -20.0), (20.0, -26.0)]),
        -23.0,
        0.1,
    );
}

#[test]
fn five_channels_weigh_the_surrounds_as_the_standard_does() {
    // EBU Tech 3341, Table 1, case 6: a 5.0 channel 1000 Hz sine for 20 s, -28.0 dBFS in L and
    // R, -24.0 in C, -30.0 in Ls and Rs, reads -23.0 LUFS within 0.1.
    let channel = |db: f64| tone(48_000, 1000.0, &[(20.0, db)]);
    let sound = Sound::new(
        48_000,
        vec![
            channel(-28.0),
            channel(-28.0),
            channel(-24.0),
            channel(-30.0),
            channel(-30.0),
        ],
    )
    .unwrap();
    within(integrated(&sound).unwrap(), -23.0, 0.1);
}

#[test]
fn silence_and_nothing_have_no_loudness() {
    assert_eq!(integrated(&stereo(48_000, vec![0.0; 96_000])), None);
    assert_eq!(integrated(&stereo(48_000, Vec::new())), None);
    // Under the absolute gate of -70 LKFS all through: nothing is left to measure.
    assert_eq!(
        integrated(&stereo(48_000, tone(48_000, 1000.0, &[(2.0, -80.0)]))),
        None
    );
}

#[test]
fn a_sound_shorter_than_one_gating_block_is_measured_whole() {
    // The builder's rule for short effects: under 400 ms there is no gating block, so the
    // loudness is that of the whole sound, by the standard's formula without the gate.
    let short = stereo(48_000, tone(48_000, 1000.0, &[(0.25, -23.0)]));
    within(integrated(&short).unwrap(), -23.0, 0.15);
}

/// A stereo sine at `rate / divisor` with a peak of `peak` and a starting phase in degrees, one
/// second long, "tapered with a 10 ms fade-in and fade-out" as the EBU's table asks.
fn phased(rate: u32, divisor: f64, peak: f64, degrees: f64) -> Sound {
    let count = rate as usize;
    let fade = count / 100;
    let one: Vec<f64> = (0..count)
        .map(|n| {
            let edge = n.min(count - 1 - n);
            let taper = if edge < fade {
                edge as f64 / fade as f64
            } else {
                1.0
            };
            taper * peak * sin(TAU * (n as f64) / divisor + degrees.to_radians())
        })
        .collect();
    stereo(rate, one)
}

#[test]
fn true_peak_finds_the_peaks_between_the_samples() {
    // EBU Tech 3341, Table 1, cases 15 to 19: each expects the true peak within +0.2 and -0.4
    // dB of the stated level.
    let reads = |sound: &Sound, want: f64| {
        let got = true_peak(sound).unwrap();
        assert!(
            got <= want + 0.2 && got >= want - 0.4,
            "got {got}, want {want}"
        );
    };
    // 15: fs/4, amplitude 0.50, phase 0 degrees.
    reads(&phased(48_000, 4.0, 0.5, 0.0), -6.0);
    // 16: fs/4, 0.50, 45 degrees: every sample sits at 0.354, well under the true peak.
    let sixteen = phased(48_000, 4.0, 0.5, 45.0);
    reads(&sixteen, -6.0);
    let sample_peak = sixteen.channels()[0]
        .iter()
        .fold(0.0f64, |m, v| m.max(v.abs()));
    assert!(sample_peak < 0.36, "{sample_peak}");
    // 17: fs/6, 0.50, 60 degrees. 18: fs/8, 0.50, 67.5 degrees.
    reads(&phased(48_000, 6.0, 0.5, 60.0), -6.0);
    reads(&phased(48_000, 8.0, 0.5, 67.5), -6.0);
    // 19: fs/4, amplitude 1.41, 45 degrees: the samples reach only 1.0, the wave +3 dB.
    reads(&phased(48_000, 4.0, 1.41, 45.0), 3.0);
    // Silence has no peak to give in decibels.
    assert_eq!(true_peak(&stereo(48_000, vec![0.0; 4800])), None);
}

#[test]
fn true_peak_is_never_under_the_highest_sample() {
    // The builder's addition: the interpolating filter passes a little less than all of a
    // high tone, so the samples themselves are looked at too. A sine at a quarter of the rate
    // starting at 0 has its peaks exactly on samples of 0.5: -6.02 dB.
    let on_samples = phased(48_000, 4.0, 0.5, 0.0);
    within(true_peak(&on_samples).unwrap(), -6.0206, 0.001);
    // One sample at full scale in silence peaks at 0 dB or just over, never under.
    let mut click = vec![0.0; 100];
    click[50] = 1.0;
    assert!(true_peak(&stereo(48_000, click)).unwrap() >= 0.0);
}

#[test]
fn true_peak_is_the_loudest_channels() {
    let quiet = tone(48_000, 1000.0, &[(1.0, -20.0)]);
    let loud = tone(48_000, 1000.0, &[(1.0, -6.0)]);
    let sound = Sound::new(48_000, vec![quiet, loud]).unwrap();
    within(true_peak(&sound).unwrap(), -6.0, 0.1);
}
