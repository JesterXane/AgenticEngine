//! Equal-power pan for mono voices and balance for stereo buses (`DECISIONS.md`, 2026-11-09,
//! "Track G wave 1, the builders' questions" and the owner's follow-up the same day).
//!
//! Both follow the Web Audio `StereoPannerNode` algorithm (Web Audio API Editor's Draft,
//! section 6.3.3 "StereoPannerNode Panning", https://webaudio.github.io/web-audio-api/
//! #stereopanner-algorithm, opened Nov 9, 2026). Pan is clamped to [-1, 1], and
//! `gainL = cos(x * pi / 2)`, `gainR = sin(x * pi / 2)`:
//! - **Mono voices** ([`pan_gains`]): `x = (pan + 1) / 2`, `outputL = input * gainL`,
//!   `outputR = input * gainR`; the owner's choice scales both by the square root of 2, so the
//!   centre is unity on both sides and a hard pan reaches about +3 dB on one side.
//! - **Stereo buses** ([`balance_matrix`]): `x = pan + 1` for `pan <= 0`, else `x = pan`. For
//!   `pan <= 0`, `outputL = inputL + inputR * gainL` and `outputR = inputR * gainR`; otherwise
//!   `outputL = inputL * gainL` and `outputR = inputR + inputL * gainR`. The centre passes
//!   stereo through unchanged.
//!
//! Trig uses the pinned `libm`. At the ends of the quarter turn the gains are exactly 1 and 0
//! (`cos(pi / 2)` is 0, which `libm` gives as about 6e-17), so the centre balance and hard pans
//! are exact. NaN is the centre (my detail, like `Gain`'s rule for bad values).

fn clamped(pan: f32) -> f64 {
    if pan.is_nan() {
        0.0
    } else {
        pan.clamp(-1.0, 1.0) as f64
    }
}

/// `(cos(x * pi / 2), sin(x * pi / 2))` for `x` in [0, 1], exact at both ends.
fn quarter(x: f64) -> (f64, f64) {
    if x <= 0.0 {
        (1.0, 0.0)
    } else if x >= 1.0 {
        (0.0, 1.0)
    } else {
        let angle = x * std::f64::consts::FRAC_PI_2;
        (libm::cos(angle), libm::sin(angle))
    }
}

/// A mono voice's left and right gains for a pan in [-1 (left), 1 (right)]: 1 on both sides
/// at the centre, the square root of 2 on one side at a hard pan.
pub fn pan_gains(pan: f32) -> (f32, f32) {
    let (l, r) = quarter((clamped(pan) + 1.0) / 2.0);
    let s = std::f64::consts::SQRT_2;
    ((l * s) as f32, (r * s) as f32)
}

/// A stereo bus's balance as a matrix `[left from left, left from right, right from left,
/// right from right]`, for a balance in [-1 (left), 1 (right)].
pub fn balance_matrix(balance: f32) -> [f32; 4] {
    let pan = clamped(balance);
    if pan <= 0.0 {
        let (l, r) = quarter(pan + 1.0);
        [1.0, l as f32, 0.0, r as f32]
    } else {
        let (l, r) = quarter(pan);
        [l as f32, 0.0, r as f32, 1.0]
    }
}
