//! Loudness and true peak (track G, M15 wave 2): how loud a sound is, in LUFS, and how high its
//! wave reaches between the samples, in dB TP.
//!
//! Decided in `DECISIONS.md`: 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q22 (audio
//! with a level critic), and 2026-11-11, "Track G, M15 figure-ground, exemplars, the style
//! critic and audio" (loudness in LUFS plus true peak, by ITU-R BS.1770, written from the
//! published standard and checked against its own test signals).
//!
//! The method and every number in the tables below are from Recommendation ITU-R BS.1770-5
//! (11/2023), "Algorithms to measure audio programme loudness and true-peak audio level",
//! Annex 1 (the K-weighting filters, Tables 1 and 2; the channel weights, Table 3; the gating)
//! and Annex 2 (true peak), read on 2026-11-11. LUFS is the EBU's name for the standard's LKFS:
//! the same number.
//!
//! What the standard leaves to the implementer, and so is the builder's: how the filters for a
//! sampling rate other than 48 kHz are worked out, which channel is which in a file, what a
//! sound shorter than one gating block measures, and how much oversampling a rate other than
//! 48 kHz gets.

use engine_audio_decode::wav::Sound;
use engine_core::math::{atan, log10, sqrt, tan};

/// Stage 1 of the pre-filter at 48 kHz, "to model a spherical head": `b0, b1, b2, a1, a2`
/// (BS.1770-5, Annex 1, Table 1).
pub const K_STAGE_1: [f64; 5] = [
    1.53512485958697,
    -2.69169618940638,
    1.19839281085285,
    -1.69065929318241,
    0.73248077421585,
];

/// Stage 2 of the pre-filter at 48 kHz, the high-pass "RLB" weighting: `b0, b1, b2, a1, a2`
/// (BS.1770-5, Annex 1, Table 2).
pub const K_STAGE_2: [f64; 5] = [1.0, -2.0, 1.0, -1.99004745483398, 0.99007225036621];

/// The interpolating filter for true peak: four phases of twelve coefficients (BS.1770-5,
/// Annex 2, "order 48, 4-phase, FIR interpolating").
pub const TRUE_PEAK_PHASES: [[f64; 12]; 4] = [
    [
        0.0017089843750,
        0.0109863281250,
        -0.0196533203125,
        0.0332031250000,
        -0.0594482421875,
        0.1373291015625,
        0.9721679687500,
        -0.1022949218750,
        0.0476074218750,
        -0.0266113281250,
        0.0148925781250,
        -0.0083007812500,
    ],
    [
        -0.0291748046875,
        0.0292968750000,
        -0.0517578125000,
        0.0891113281250,
        -0.1665039062500,
        0.4650878906250,
        0.7797851562500,
        -0.2003173828125,
        0.1015625000000,
        -0.0582275390625,
        0.0330810546875,
        -0.0189208984375,
    ],
    [
        -0.0189208984375,
        0.0330810546875,
        -0.0582275390625,
        0.1015625000000,
        -0.2003173828125,
        0.7797851562500,
        0.4650878906250,
        -0.1665039062500,
        0.0891113281250,
        -0.0517578125000,
        0.0292968750000,
        -0.0291748046875,
    ],
    [
        -0.0083007812500,
        0.0148925781250,
        -0.0266113281250,
        0.0476074218750,
        -0.1022949218750,
        0.9721679687500,
        0.1373291015625,
        -0.0594482421875,
        0.0332031250000,
        -0.0196533203125,
        0.0109863281250,
        0.0017089843750,
    ],
];

/// The gate below which a block is silence, in LKFS (BS.1770-5, Annex 1).
const ABSOLUTE_GATE: f64 = -70.0;
/// How far under the loudness of what passed the absolute gate the relative gate sits, in LU.
const RELATIVE_GATE: f64 = 10.0;
/// The constant of the standard's loudness formula.
const OFFSET: f64 = -0.691;

/// What a second-order filter of the standard's form is at 48 kHz, seen apart from the
/// sampling rate: `K = tan(pi f0 / rate)`, `K / Q`, and for stage 1 the two gains of its shelf.
struct Shape {
    k: f64,
    k_over_q: f64,
    high: f64,
    band: f64,
}

/// Works a filter's shape back from its 48 kHz coefficients. A filter designed by the bilinear
/// transform has `a1 = 2(K^2 - 1)/a0` and `a2 = (1 - K/Q + K^2)/a0` with `a0 = 1 + K/Q + K^2`,
/// which give `K` and `K/Q`; a shelf has `b0 = (Vh + Vb K/Q + K^2)/a0`, `b1 = 2(K^2 - Vh)/a0`
/// and `b2 = (Vh - Vb K/Q + K^2)/a0`, which give its gains.
fn shape_of([b0, b1, b2, a1, a2]: [f64; 5]) -> Shape {
    let r = (1.0 + a2) / a1;
    let k2 = (r + 1.0) / (r - 1.0);
    let a0 = 2.0 * (k2 - 1.0) / a1;
    let k_over_q = a0 - 1.0 - k2;
    Shape {
        k: sqrt(k2),
        k_over_q,
        high: k2 - b1 * a0 / 2.0,
        band: (b0 - b2) * a0 / (2.0 * k_over_q),
    }
}

/// The two K-weighting filters for any sampling rate, each `b0, b1, b2, a1, a2`: the 48 kHz
/// filters' shapes, with their corner frequencies kept, redesigned for `rate`. The standard
/// says only that other rates "will require different coefficient values, which should be
/// chosen to provide the same frequency response"; this way of choosing them is the builder's.
/// At 48 kHz it gives the tables back to within rounding.
pub fn k_weighting_for(rate: f64) -> [[f64; 5]; 2] {
    let at = |shape: &Shape| {
        // The corner frequency the shape has at 48 kHz, carried to the new rate.
        let hz = 48_000.0 * atan(shape.k) / std::f64::consts::PI;
        let k = tan(std::f64::consts::PI * hz / rate);
        let k_over_q = k * shape.k_over_q / shape.k;
        (k, k_over_q, 1.0 + k_over_q + k * k)
    };
    let one = shape_of(K_STAGE_1);
    let (k, kq, a0) = at(&one);
    let stage_1 = [
        (one.high + one.band * kq + k * k) / a0,
        2.0 * (k * k - one.high) / a0,
        (one.high - one.band * kq + k * k) / a0,
        2.0 * (k * k - 1.0) / a0,
        (1.0 - kq + k * k) / a0,
    ];
    let two = shape_of(K_STAGE_2);
    let (k, kq, a0) = at(&two);
    // The standard's second stage keeps its numerator as 1, -2, 1.
    let stage_2 = [
        1.0,
        -2.0,
        1.0,
        2.0 * (k * k - 1.0) / a0,
        (1.0 - kq + k * k) / a0,
    ];
    [stage_1, stage_2]
}

/// The two K-weighting filters for a sampling rate: the standard's own tables at 48 kHz, and
/// [`k_weighting_for`] at any other.
pub fn k_weighting(rate: u32) -> [[f64; 5]; 2] {
    if rate == 48_000 {
        [K_STAGE_1, K_STAGE_2]
    } else {
        k_weighting_for(f64::from(rate))
    }
}

/// A channel through both K-weighting filters, squared, as running sums: `sums[n]` is the sum
/// of the first `n` squared samples.
fn weighted_sums(samples: &[f64], filters: &[[f64; 5]; 2]) -> Vec<f64> {
    let mut sums = Vec::with_capacity(samples.len() + 1);
    sums.push(0.0);
    // Each filter's last two inputs and outputs.
    let mut state = [[0.0f64; 4]; 2];
    let mut total = 0.0;
    for &sample in samples {
        let mut x = sample;
        for (filter, s) in filters.iter().zip(&mut state) {
            let [b0, b1, b2, a1, a2] = *filter;
            let y = b0 * x + b1 * s[0] + b2 * s[1] - a1 * s[2] - a2 * s[3];
            *s = [x, s[0], y, s[2]];
            x = y;
        }
        total += x * x;
        sums.push(total);
    }
    sums
}

/// The standard's weight for each channel of a sound with this many (BS.1770-5, Annex 1,
/// Table 3: left, right and centre 1.0, the surrounds 1.41, and no low-frequency channel).
/// Which channel is which is the builder's reading of the usual file orders: one or two
/// channels are front channels; five are L, R, C, Ls, Rs; six are L, R, C, LFE, Ls, Rs. Any
/// other count is weighed 1.0 throughout.
fn weights(channels: usize) -> Vec<f64> {
    match channels {
        5 => vec![1.0, 1.0, 1.0, 1.41, 1.41],
        6 => vec![1.0, 1.0, 1.0, 0.0, 1.41, 1.41],
        n => vec![1.0; n],
    }
}

fn loudness_of(power: f64) -> f64 {
    OFFSET + 10.0 * log10(power)
}

/// A sound's integrated loudness in LUFS, gated as the standard gates it: over 400 ms blocks
/// that overlap by 75%, leaving out the blocks under -70 LKFS and then those more than 10 LU
/// under the loudness of the rest. None for a sound with nothing over the absolute gate.
///
/// The builder's rule for a sound shorter than one block, which the standard doesn't cover: it
/// is measured whole, by the same formula with no gate.
pub fn integrated(sound: &Sound) -> Option<f64> {
    let frames = sound.frames();
    if frames == 0 {
        return None;
    }
    let filters = k_weighting(sound.rate());
    let weights = weights(sound.channels().len());
    let sums: Vec<Vec<f64>> = sound
        .channels()
        .iter()
        .map(|channel| weighted_sums(channel, &filters))
        .collect();
    // The weighted power of all channels over the samples from `from` to `to`.
    let power = |from: usize, to: usize| -> f64 {
        sums.iter()
            .zip(&weights)
            .map(|(sums, weight)| weight * (sums[to] - sums[from]) / (to - from) as f64)
            .sum()
    };
    let rate = f64::from(sound.rate());
    let block = (0.4 * rate).round() as usize;
    let step = (0.1 * rate).round() as usize;
    if frames < block || step == 0 {
        let whole = power(0, frames);
        return (whole > 0.0)
            .then(|| loudness_of(whole))
            .filter(|l| *l > ABSOLUTE_GATE);
    }
    let blocks: Vec<f64> = (0..=(frames - block) / step)
        .map(|j| power(j * step, j * step + block))
        .collect();
    let mean = |kept: &[f64]| kept.iter().sum::<f64>() / kept.len() as f64;
    let over_absolute: Vec<f64> = blocks
        .iter()
        .copied()
        .filter(|p| *p > 0.0 && loudness_of(*p) > ABSOLUTE_GATE)
        .collect();
    if over_absolute.is_empty() {
        return None;
    }
    let relative = loudness_of(mean(&over_absolute)) - RELATIVE_GATE;
    let kept: Vec<f64> = over_absolute
        .into_iter()
        .filter(|p| loudness_of(*p) > relative)
        .collect();
    if kept.is_empty() {
        return None;
    }
    Some(loudness_of(mean(&kept)))
}

/// A sound's true peak in dB TP: the highest its wave reaches in any channel, between the
/// samples as well as at them, found by raising the sampling rate with the standard's
/// interpolating filter (BS.1770-5, Annex 2). None for silence.
///
/// The builder's addition: the highest sample counts too, since the filter passes slightly less
/// than all of a tone near the top of the band and the wave is never lower than its samples.
///
/// The standard's filter raises 48 kHz four times. The builder's choice for other rates: under
/// 88 kHz all four phases are used, under 176 kHz every other one (twice the rate), and above
/// that the samples themselves.
pub fn true_peak(sound: &Sound) -> Option<f64> {
    let phases: &[usize] = match sound.rate() {
        0..88_000 => &[0, 1, 2, 3],
        88_000..176_000 => &[0, 2],
        _ => &[],
    };
    let mut peak = 0.0f64;
    for channel in sound.channels() {
        // The samples themselves always count: the wave is at least as high as they are.
        peak = channel.iter().fold(peak, |most, v| most.max(v.abs()));
        // Past the end by the filter's length, so the last samples' ringing is seen.
        for n in 0..channel.len() + 11 {
            for &phase in phases {
                let mut sum = 0.0;
                for (k, coefficient) in TRUE_PEAK_PHASES[phase].iter().enumerate() {
                    if n >= k && n - k < channel.len() {
                        sum += coefficient * channel[n - k];
                    }
                }
                peak = peak.max(sum.abs());
            }
        }
    }
    (peak > 0.0).then(|| 20.0 * log10(peak))
}
