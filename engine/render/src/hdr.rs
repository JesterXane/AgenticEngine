//! HDR display output (`DECISIONS.md`, "3b-P step 6" rows): which signal a surface gets
//! ([`choose_output`]), the display's levels ([`levels`]), and the CPU reference for the
//! shaders' HDR math: the PQ of Rec. ITU-R BT.2100-3 ([`pq_encode`], [`pq_decode`]), the EETF
//! of Report ITU-R BT.2408-9 Annex 5 ([`eetf`]) applied in maxRGB ([`tone_map`]), and the
//! BT.709 to BT.2020 matrix of Rec. ITU-R BT.2087-0 ([`BT709_TO_BT2020`]).

use engine_core::math::pow;
use wgpu::TextureFormat;
use wgpu::{DisplayHdrInfo, SurfaceColorSpace, SurfaceColorSpaces, SurfaceFormatCapabilities};

/// PQ's top: a signal of 1 is 10 000 cd/m² (BT.2100-3, Table 4).
pub const PQ_MAX_NITS: f64 = 10_000.0;
/// The nits scRGB's 1.0 means on Windows (`DECISIONS.md`, "3b-P step 6" rows: Microsoft's
/// "80 nits nominal").
pub const SCRGB_WHITE_NITS: f64 = 80.0;
/// The paper white the curve assumes on macOS EDR, which reports no nits (owner's choice).
pub const EDR_PAPER_WHITE_NITS: f64 = 100.0;

// BT.2100-3, Table 4, the PQ constants (the shaders use them too).
pub const PQ_M1: f64 = 2610.0 / 16384.0;
pub const PQ_M2: f64 = 2523.0 / 4096.0 * 128.0;
pub const PQ_C1: f64 = 3424.0 / 4096.0;
pub const PQ_C2: f64 = 2413.0 / 4096.0 * 32.0;
pub const PQ_C3: f64 = 2392.0 / 4096.0 * 32.0;
use {PQ_C1 as C1, PQ_C2 as C2, PQ_C3 as C3, PQ_M1 as M1, PQ_M2 as M2};

/// BT.709 linear RGB to BT.2020 linear RGB, rows by output channel (BT.2087-0, § 2, the matrix
/// as printed to 4 decimals).
pub const BT709_TO_BT2020: [[f64; 3]; 3] = [
    [0.6274, 0.3293, 0.0433],
    [0.0691, 0.9195, 0.0114],
    [0.0164, 0.0880, 0.8956],
];

/// Nits to a PQ signal in 0..=1 (BT.2100's inverse EOTF).
pub fn pq_encode(nits: f64) -> f64 {
    let y = pow((nits / PQ_MAX_NITS).clamp(0.0, 1.0), M1);
    pow((C1 + C2 * y) / (1.0 + C3 * y), M2)
}

/// A PQ signal to nits (BT.2100's EOTF).
pub fn pq_decode(signal: f64) -> f64 {
    let e = pow(signal.clamp(0.0, 1.0), 1.0 / M2);
    let y = pow((e - C1).max(0.0) / (C2 - C3 * e), 1.0 / M1);
    y * PQ_MAX_NITS
}

/// BT.2408-9 Annex 5's EETF on a PQ signal, for a display peaking at `peak_nits`: the mastering
/// range is 0 to 10 000 cd/m² (the report's values when it's unknown) and there's no black lift
/// (b = 0); the signal is unchanged below the knee and rolls off by the Hermite spline above it.
pub fn eetf(signal: f64, peak_nits: f64) -> f64 {
    let black = pq_encode(0.0);
    let range = 1.0 - black;
    // Step 1, and maxLum.
    let e1 = ((signal - black) / range).clamp(0.0, 1.0);
    let max_lum = (pq_encode(peak_nits) - black) / range;
    // Step 2.
    let knee = 1.5 * max_lum - 0.5;
    if knee >= 1.0 || e1 < knee {
        return signal;
    }
    // Steps 3 and 4.
    let t = (e1 - knee) / (1.0 - knee);
    let (t2, t3) = (t * t, t * t * t);
    let e2 = (2.0 * t3 - 3.0 * t2 + 1.0) * knee
        + (t3 - 2.0 * t2 + t) * (1.0 - knee)
        + (-2.0 * t3 + 3.0 * t2) * max_lum;
    // Step 5.
    e2 * range + black
}

/// [`eetf`] in nits.
pub fn tone_map_nits(nits: f64, peak_nits: f64) -> f64 {
    pq_decode(eetf(pq_encode(nits), peak_nits))
}

/// An HDR colour (linear, 1.0 = paper white) through [`eetf`] in maxRGB: the three channels
/// scaled by what the curve does to the largest, so hue and saturation are kept.
pub fn tone_map(c: [f64; 3], paper_white_nits: f64, peak_nits: f64) -> [f64; 3] {
    let largest = c[0].max(c[1]).max(c[2]);
    if largest <= 0.0 {
        return c;
    }
    let nits = largest * paper_white_nits;
    let scale = tone_map_nits(nits, peak_nits) / nits;
    c.map(|v| v * scale)
}

/// How much brighter HDR output shows `c` (linear, exposed, 1.0 = paper white) than SDR's
/// Neutral does at `levels`: the EETF's largest channel over Neutral's ([`crate::finish::tone_map`]).
/// The final pass multiplies the graded SDR colour by it (`DECISIONS.md`, "3b-P step 6 plan"),
/// so under Neutral's knee, where both leave the colour alone, it's 1.
pub fn highlight_ratio(c: [f32; 3], levels: &Levels) -> f32 {
    let n = crate::finish::tone_map(c);
    let n_max = n[0].max(n[1]).max(n[2]);
    if n_max <= 0.0 {
        return 1.0;
    }
    let h = tone_map(c.map(f64::from), levels.paper_white_nits, levels.peak_nits);
    (h[0].max(h[1]).max(h[2]) / f64::from(n_max)) as f32
}

/// A colour (linear BT.709, 1.0 = paper white) as scRGB: 1.0 is `levels.unit_nits`.
pub fn encode_scrgb(c: [f64; 3], levels: &Levels) -> [f64; 3] {
    let scale = levels.paper_white_nits / levels.unit_nits;
    c.map(|v| v * scale)
}

/// A colour (linear BT.709, 1.0 = paper white) as HDR10: into BT.2020 by
/// [`BT709_TO_BT2020`], to nits at paper white, then PQ; light below 0 is black. The presenter
/// adds its dither after this.
pub fn encode_hdr10(c: [f64; 3], levels: &Levels) -> [f64; 3] {
    BT709_TO_BT2020.map(|row| {
        let v = row[0] * c[0] + row[1] * c[1] + row[2] * c[2];
        pq_encode(v.max(0.0) * levels.paper_white_nits)
    })
}

/// What the surface carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    /// Standard dynamic range, in the surface's preferred 8-bit format.
    Sdr,
    /// Linear extended sRGB in `Rgba16Float`.
    Scrgb,
    /// HDR10: PQ in BT.2020, in `Rgb10a2Unorm`.
    Hdr10,
}

impl Output {
    /// The surface format and colour space an HDR output needs; none for SDR.
    pub fn surface(self) -> Option<(TextureFormat, SurfaceColorSpace)> {
        match self {
            Output::Sdr => None,
            Output::Scrgb => Some((
                TextureFormat::Rgba16Float,
                SurfaceColorSpace::ExtendedSrgbLinear,
            )),
            Output::Hdr10 => Some((TextureFormat::Rgb10a2Unorm, SurfaceColorSpace::Bt2100Pq)),
        }
    }
}

/// Whether the display is showing HDR now: Windows and the web say so in the coarse range,
/// macOS by EDR headroom it can reach above SDR white.
fn display_is_hdr(info: &DisplayHdrInfo) -> bool {
    let coarse = info.coarse.and_then(|c| c.high_dynamic_range) == Some(true);
    let edr = info
        .headroom
        .and_then(|h| h.potential)
        .is_some_and(|p| p > 1.0);
    coarse || edr
}

/// The output for a surface offering `formats` on a display described by `info`, HDR output
/// turned `on` or not: scRGB where offered, else HDR10, on an HDR display; else SDR.
pub fn choose_output(
    formats: &[SurfaceFormatCapabilities],
    info: &DisplayHdrInfo,
    on: bool,
) -> Output {
    if !on || !display_is_hdr(info) {
        return Output::Sdr;
    }
    let offers = |format: TextureFormat, space: SurfaceColorSpaces| {
        formats
            .iter()
            .any(|f| f.format == format && f.color_spaces.contains(space))
    };
    if offers(
        TextureFormat::Rgba16Float,
        SurfaceColorSpaces::EXTENDED_SRGB_LINEAR,
    ) {
        Output::Scrgb
    } else if offers(TextureFormat::Rgb10a2Unorm, SurfaceColorSpaces::BT2100_PQ) {
        Output::Hdr10
    } else {
        Output::Sdr
    }
}

/// The levels HDR output works to, in nits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Levels {
    /// Where the scene's and the UI's 1.0 lands.
    pub paper_white_nits: f64,
    /// The brightest the curve goes; never under paper white.
    pub peak_nits: f64,
    /// What an scRGB 1.0 means: 80 nits on Windows, paper white on macOS EDR.
    pub unit_nits: f64,
}

/// The display's levels, `paper_white` and `peak` overriding them where set. `edr` is macOS's
/// extended dynamic range, where scRGB's 1.0 is the OS's white and no nits are reported.
pub fn levels(
    info: &DisplayHdrInfo,
    edr: bool,
    paper_white: Option<f64>,
    peak: Option<f64>,
) -> Levels {
    let luminance = info.luminance.unwrap_or_default();
    let paper = paper_white.unwrap_or(if edr {
        EDR_PAPER_WHITE_NITS
    } else {
        luminance.sdr_white_nits.map_or(SCRGB_WHITE_NITS, f64::from)
    });
    let reported = luminance.max_nits.map(f64::from).or_else(|| {
        info.headroom
            .and_then(|h| h.current)
            .map(|h| f64::from(h) * paper)
    });
    let peak = peak.or(reported).unwrap_or(paper).max(paper);
    Levels {
        paper_white_nits: paper,
        peak_nits: peak,
        unit_nits: if edr { paper } else { SCRGB_WHITE_NITS },
    }
}
