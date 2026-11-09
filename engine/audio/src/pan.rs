//! Equal-power pan for mono sources (`DECISIONS.md`, 2026-11-09, "Track G wave 1, the
//! builders' questions": equal-power pan in part A).
//!
//! The law is the Web Audio `StereoPannerNode`'s for a mono input (Web Audio API Editor's
//! Draft, section 6.3.3 "StereoPannerNode Panning", https://webaudio.github.io/web-audio-api/
//! #stereopanner-algorithm, opened Nov 9, 2026): pan is clamped to [-1, 1],
//! `x = (pan + 1) / 2`, `gainL = cos(x * pi / 2)` and `gainR = sin(x * pi / 2)`. The centre is
//! about -3 dB on each side, and `gainL^2 + gainR^2 = 1` everywhere. Trig uses the pinned `libm`.

/// The left and right gains for a pan in [-1 (left), 1 (right)]. Values past the ends are
/// clamped; NaN is the centre (my detail, like `Gain`'s rule for bad values).
pub fn pan_gains(pan: f32) -> (f32, f32) {
    let pan = if pan.is_nan() {
        0.0
    } else {
        pan.clamp(-1.0, 1.0)
    };
    let x = (pan as f64 + 1.0) / 2.0;
    let angle = x * std::f64::consts::FRAC_PI_2;
    (libm::cos(angle) as f32, libm::sin(angle) as f32)
}
