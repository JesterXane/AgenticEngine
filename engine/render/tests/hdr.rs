//! HDR display output's math and choices (`DECISIONS.md`, "3b-P step 6" rows): the PQ of
//! Rec. ITU-R BT.2100-3, the EETF of Report ITU-R BT.2408-9 Annex 5 applied in maxRGB, the
//! BT.709 to BT.2020 matrix of Rec. ITU-R BT.2087-0, which output a surface gets, and the
//! display's levels.

use engine_render::hdr::{
    BT709_TO_BT2020, Levels, Output, PQ_MAX_NITS, choose_output, eetf, levels, pq_decode,
    pq_encode, tone_map, tone_map_nits,
};
use engine_render::wgpu;
use wgpu::{
    DisplayCoarseRange, DisplayHdrInfo, DisplayHeadroom, DisplayLuminance, SurfaceColorSpaces,
    SurfaceFormatCapabilities, TextureFormat,
};

fn close(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance
}

#[test]
fn pq_maps_0_to_10_000_nits_onto_0_to_1_and_back() {
    assert!(close(pq_encode(PQ_MAX_NITS), 1.0, 1e-12));
    // c1^m2: BT.2100's inverse EOTF leaves a sliver above 0 at 0 nits.
    assert!(pq_encode(0.0) < 1e-6);
    // BT.2408-9 § 2.1: HDR Reference White, 203 cd/m², is the "58%-PQ" level.
    assert!(close(pq_encode(203.0), 0.58, 0.005), "{}", pq_encode(203.0));
    for nits in [0.01, 1.0, 80.0, 100.0, 203.0, 1000.0, 4000.0] {
        assert!(
            close(pq_decode(pq_encode(nits)), nits, nits * 1e-9),
            "{nits}"
        );
    }
    assert_eq!(pq_decode(1.0), PQ_MAX_NITS);
}

#[test]
fn the_eetf_is_one_to_one_below_its_knee_then_rolls_off_to_the_peak() {
    let peak = 1000.0;
    let max_lum = pq_encode(peak);
    let knee = 1.5 * max_lum - 0.5;
    // Below KS: unchanged.
    for e in [0.1, 0.3, knee - 1e-6] {
        assert!(close(eetf(e, peak), e, 1e-9), "{e}");
    }
    // The top of the range lands on the peak.
    assert!(close(eetf(1.0, peak), max_lum, 1e-9));
    // Smooth through the knee (the spline's start tangent is 1) and rising to the top.
    let step = 1e-4;
    let slope = (eetf(knee + step, peak) - eetf(knee, peak)) / step;
    assert!(close(slope, 1.0, 1e-3), "{slope}");
    let mut last = 0.0;
    for i in 0..=1000 {
        let e = i as f64 / 1000.0;
        let out = eetf(e, peak);
        assert!(out >= last && out <= max_lum + 1e-12, "{e}: {out}");
        last = out;
    }
    // A display at PQ's own peak needs no mapping.
    assert_eq!(eetf(0.9, PQ_MAX_NITS), 0.9);
}

#[test]
fn tone_mapping_in_maxrgb_keeps_the_hue_and_brings_highlights_under_the_peak() {
    let (paper, peak) = (200.0, 1000.0);
    // Mid-tones pass through: 0.5 of paper white is 100 nits, under the knee.
    let mid = tone_map([0.5, 0.25, 0.1], paper, peak);
    for (a, b) in mid.iter().zip([0.5, 0.25, 0.1]) {
        assert!(close(*a, b, 1e-9));
    }
    // A highlight 20 times paper white (4000 nits) is scaled as a whole, under the peak.
    let hot = tone_map([20.0, 10.0, 5.0], paper, peak);
    assert!(hot[0] * paper <= peak + 1e-6 && hot[0] > 1.0, "{hot:?}");
    assert!(close(hot[1] / hot[0], 0.5, 1e-9) && close(hot[2] / hot[0], 0.25, 1e-9));
    assert!(close(
        hot[0] * paper,
        tone_map_nits(20.0 * paper, peak),
        1e-6
    ));
    assert_eq!(tone_map([0.0; 3], paper, peak), [0.0; 3]);
}

#[test]
fn bt709_turns_into_bt2020_by_bt2087s_matrix() {
    assert_eq!(BT709_TO_BT2020[0], [0.6274, 0.3293, 0.0433]);
    assert_eq!(BT709_TO_BT2020[1], [0.0691, 0.9195, 0.0114]);
    assert_eq!(BT709_TO_BT2020[2], [0.0164, 0.0880, 0.8956]);
    // White stays white (each row sums to 1 at the matrix's 4 decimals).
    for row in BT709_TO_BT2020 {
        assert!(close(row.iter().sum::<f64>(), 1.0, 1e-4));
    }
}

fn formats(list: &[(TextureFormat, SurfaceColorSpaces)]) -> Vec<SurfaceFormatCapabilities> {
    list.iter()
        .map(|&(format, color_spaces)| SurfaceFormatCapabilities {
            format,
            color_spaces,
        })
        .collect()
}

fn hdr_display() -> DisplayHdrInfo {
    DisplayHdrInfo {
        luminance: Some(DisplayLuminance {
            max_nits: Some(1000.0),
            max_full_frame_nits: Some(600.0),
            min_nits: Some(0.01),
            sdr_white_nits: Some(240.0),
        }),
        coarse: Some(DisplayCoarseRange {
            high_dynamic_range: Some(true),
            gamut: None,
        }),
        ..Default::default()
    }
}

#[test]
fn the_output_is_scrgb_else_hdr10_on_an_hdr_display_and_sdr_otherwise() {
    use SurfaceColorSpaces as C;
    // What DX12 offered on the dev machine (probed Nov 1).
    let dx12 = formats(&[
        (TextureFormat::Bgra8UnormSrgb, C::SRGB),
        (TextureFormat::Rgb10a2Unorm, C::SRGB | C::BT2100_PQ),
        (TextureFormat::Rgba16Float, C::EXTENDED_SRGB_LINEAR),
    ]);
    let hdr10_only = formats(&[
        (TextureFormat::Bgra8UnormSrgb, C::SRGB),
        (TextureFormat::Rgb10a2Unorm, C::SRGB | C::BT2100_PQ),
    ]);
    let sdr_only = formats(&[(TextureFormat::Bgra8UnormSrgb, C::SRGB)]);
    let hdr = hdr_display();
    assert_eq!(choose_output(&dx12, &hdr, true), Output::Scrgb);
    assert_eq!(choose_output(&hdr10_only, &hdr, true), Output::Hdr10);
    assert_eq!(choose_output(&sdr_only, &hdr, true), Output::Sdr);
    // Turned off, or on a display that isn't in HDR (the dev machine's), it's SDR.
    assert_eq!(choose_output(&dx12, &hdr, false), Output::Sdr);
    let sdr = DisplayHdrInfo {
        coarse: Some(DisplayCoarseRange {
            high_dynamic_range: Some(false),
            gamut: None,
        }),
        ..hdr.clone()
    };
    assert_eq!(choose_output(&dx12, &sdr, true), Output::Sdr);
    assert_eq!(
        choose_output(&dx12, &DisplayHdrInfo::default(), true),
        Output::Sdr
    );
    // macOS: EDR headroom above 1 counts as HDR.
    let edr = DisplayHdrInfo {
        headroom: Some(DisplayHeadroom {
            current: Some(1.0),
            potential: Some(16.0),
            reference: None,
        }),
        ..Default::default()
    };
    assert_eq!(choose_output(&dx12, &edr, true), Output::Scrgb);
    // Each output's surface format and colour space.
    assert_eq!(
        Output::Scrgb.surface(),
        Some((
            TextureFormat::Rgba16Float,
            wgpu::SurfaceColorSpace::ExtendedSrgbLinear
        ))
    );
    assert_eq!(
        Output::Hdr10.surface(),
        Some((
            TextureFormat::Rgb10a2Unorm,
            wgpu::SurfaceColorSpace::Bt2100Pq
        ))
    );
    assert_eq!(Output::Sdr.surface(), None);
}

#[test]
fn levels_come_from_the_display_unless_set() {
    // Windows: paper white is the SDR-white level, the peak the reported peak, scRGB's 1.0 is
    // 80 nits.
    let windows = levels(&hdr_display(), false, None, None);
    assert_eq!(
        windows,
        Levels {
            paper_white_nits: 240.0,
            peak_nits: 1000.0,
            unit_nits: 80.0,
        }
    );
    // Set by the player.
    let set = levels(&hdr_display(), false, Some(160.0), Some(600.0));
    assert_eq!((set.paper_white_nits, set.peak_nits), (160.0, 600.0));
    // macOS EDR: 100 nits assumed for paper white, the peak by the current headroom, and
    // scRGB's 1.0 is EDR white, which is paper white.
    let edr = DisplayHdrInfo {
        headroom: Some(DisplayHeadroom {
            current: Some(4.0),
            potential: Some(16.0),
            reference: None,
        }),
        ..Default::default()
    };
    assert_eq!(
        levels(&edr, true, None, None),
        Levels {
            paper_white_nits: 100.0,
            peak_nits: 400.0,
            unit_nits: 100.0,
        }
    );
    // A peak under paper white can't be: it's raised to paper white.
    let low = levels(&hdr_display(), false, Some(300.0), Some(200.0));
    assert_eq!(low.peak_nits, 300.0);
}

#[test]
fn the_highlight_ratio_is_1_under_neutrals_knee_and_lifts_highlights_to_the_eetfs() {
    use engine_render::finish::tone_map as neutral;
    use engine_render::hdr::highlight_ratio;
    let levels = Levels {
        paper_white_nits: 200.0,
        peak_nits: 1000.0,
        unit_nits: 80.0,
    };
    // Under 0.76 Neutral changes nothing and the EETF (100 nits, under its knee) neither.
    assert!(close(
        highlight_ratio([0.5, 0.2, 0.1], &levels) as f64,
        1.0,
        1e-5
    ));
    assert_eq!(highlight_ratio([0.0; 3], &levels), 1.0);
    // A highlight at 4 times paper white: the EETF's over Neutral's, both in maxRGB.
    let c = [4.0f32, 2.0, 1.0];
    let n = neutral(c);
    let h = tone_map([4.0, 2.0, 1.0], 200.0, 1000.0);
    let expected = h[0] / n[0].max(n[1]).max(n[2]) as f64;
    let ratio = highlight_ratio(c, &levels) as f64;
    assert!(close(ratio, expected, 1e-4), "{ratio} against {expected}");
    assert!(ratio > 2.0, "{ratio}");
    // At SDR levels (peak = paper white) highlights stay at Neutral's white.
    let flat = Levels {
        peak_nits: 200.0,
        ..levels
    };
    assert!(highlight_ratio(c, &flat) <= 1.0 + 1e-5);
}

#[test]
fn scrgb_scales_paper_white_to_its_unit_and_hdr10_is_bt2020_in_pq() {
    use engine_render::hdr::{encode_hdr10, encode_scrgb};
    let windows = Levels {
        paper_white_nits: 200.0,
        peak_nits: 1000.0,
        unit_nits: 80.0,
    };
    // scRGB's 1.0 is 80 nits: paper white (200 nits) is 2.5.
    assert_eq!(encode_scrgb([1.0, 0.5, 0.0], &windows), [2.5, 1.25, 0.0]);
    // macOS EDR: paper white is the unit.
    let edr = Levels {
        unit_nits: 100.0,
        paper_white_nits: 100.0,
        ..windows
    };
    assert_eq!(encode_scrgb([1.0, 4.0, 0.0], &edr), [1.0, 4.0, 0.0]);
    // HDR10: white at 203-nit paper white is BT.2408's 58%-PQ level in every channel.
    let reference = Levels {
        paper_white_nits: 203.0,
        ..windows
    };
    let white = encode_hdr10([1.0; 3], &reference);
    for v in white {
        assert!(close(v, 0.58, 0.005), "{white:?}");
    }
    // Pure BT.709 red is the matrix's first column in BT.2020, each channel in PQ.
    let red = encode_hdr10([1.0, 0.0, 0.0], &windows);
    let expected = [0.6274, 0.0691, 0.0164].map(|v| pq_encode(v * 200.0));
    for (a, b) in red.iter().zip(expected) {
        assert!(close(*a, b, 1e-12), "{red:?}");
    }
    // Negative light (out of gamut) clamps to black.
    assert!(encode_hdr10([-1.0, 0.0, 0.0], &windows)[0] < 1e-6);
}
