//! M15 wave 2, OKLab and ΔEOK (`DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the asset
//! pipeline", Q24 and Q25).
//!
//! Sources:
//! - Björn Ottosson, "A perceptual color space for image processing"
//!   (https://bottosson.github.io/posts/oklab/, read 2026-11-10): the constants, and the table
//!   of example pairs whose first row is D65 white at L 1.000, a 0.000, b 0.000.
//! - The values for red, green, blue, yellow and the fixture's ink were worked on 2026-11-10 in
//!   Node from those constants with `Math.cbrt` and `Math.pow`: a second implementation, not a
//!   published table.
//! - CSS Color 4 (https://www.w3.org/TR/css-color-4/) gives sRGB blue as
//!   `oklch(0.452 0.313 264.1)` and sRGB yellow as `oklch(0.968 0.211 109.8)`. That came from a
//!   summary of the page, not its text read word for word: not confirmed.

use engine_agent::bible::{Metric, Srgb8};
use engine_agent::color::{Oklab, delta_e_ok, linear};
use engine_core::math;
use engine_core::state_hash::state_hash;

fn rgb(r: u8, g: u8, b: u8) -> Srgb8 {
    Srgb8 { r, g, b }
}

fn close(got: Oklab, want: (f64, f64, f64), within: f64) {
    let off = (got.l - want.0)
        .abs()
        .max((got.a - want.1).abs())
        .max((got.b - want.2).abs());
    assert!(off <= within, "{got:?} isn't {want:?} within {within:e}");
}

#[test]
fn the_table_follows_the_srgb_transfer_function() {
    assert_eq!(linear(0), 0.0);
    assert_eq!(linear(255), 1.0);
    for byte in 0..=255u8 {
        let c = f64::from(byte) / 255.0;
        let want = if c <= 0.04045 {
            c / 12.92
        } else {
            math::pow((c + 0.055) / 1.055, 2.4)
        };
        assert_eq!(linear(byte).to_bits(), want.to_bits(), "byte {byte}");
        if byte > 0 {
            assert!(linear(byte) > linear(byte - 1), "byte {byte}");
        }
    }
    // 10 is on the straight part and 11 on the curve: 10/255 is below 0.04045, 11/255 above.
    assert_eq!(linear(10), 10.0 / 255.0 / 12.92);
    assert!((linear(11) - 0.003346535763899161).abs() < 1e-15);
    assert!((linear(128) - 0.21586050011389926).abs() < 1e-15);
}

#[test]
fn white_black_and_greys_have_no_chroma() {
    // Ottosson's table: D65 white is L 1.000, a 0.000, b 0.000 at three decimals. The
    // ten-digit constants leave white a few parts in a hundred million off that.
    let white = Oklab::from_srgb8(rgb(255, 255, 255));
    close(white, (1.0, 0.0, 0.0), 1e-7);
    let black = Oklab::from_srgb8(rgb(0, 0, 0));
    assert_eq!((black.l, black.a, black.b), (0.0, 0.0, 0.0));
    let mut last = -1.0;
    for level in 0..=255u8 {
        let grey = Oklab::from_srgb8(rgb(level, level, level));
        assert!(grey.chroma() < 1e-7, "grey {level}: {grey:?}");
        assert!(grey.l > last, "grey {level} is lighter than the one before");
        last = grey.l;
    }
}

#[test]
fn colours_match_values_worked_from_the_published_constants() {
    let cases = [
        (
            (255, 0, 0),
            (0.627955360615, 0.224863061066, 0.125846298531),
        ),
        (
            (0, 255, 0),
            (0.866439611536, -0.233887574188, 0.179498479897),
        ),
        (
            (0, 0, 255),
            (0.452013718385, -0.032456984169, -0.311528147678),
        ),
        (
            (255, 255, 0),
            (0.967982720327, -0.071369080368, 0.198569754652),
        ),
        (
            (30, 26, 36),
            (0.226954248111, 0.010880462881, -0.016703241782),
        ),
        (
            (128, 128, 128),
            (0.599870801707, 0.000000000049, 0.000000022360),
        ),
    ];
    for ((r, g, b), want) in cases {
        close(Oklab::from_srgb8(rgb(r, g, b)), want, 1e-11);
    }
}

#[test]
fn blue_and_yellow_match_css_color_4s_lightness_and_chroma() {
    let blue = Oklab::from_srgb8(rgb(0, 0, 255));
    assert!((blue.l - 0.452).abs() < 5e-4 && (blue.chroma() - 0.313).abs() < 5e-4);
    let yellow = Oklab::from_srgb8(rgb(255, 255, 0));
    assert!((yellow.l - 0.968).abs() < 5e-4 && (yellow.chroma() - 0.211).abs() < 5e-4);
}

#[test]
fn linear_light_goes_through_the_same_matrices() {
    let from_bytes = Oklab::from_srgb8(rgb(255, 128, 10));
    let from_linear = Oklab::from_linear(linear(255), linear(128), linear(10));
    assert_eq!(from_bytes, from_linear);
    // Linear white, whatever its bytes were.
    close(Oklab::from_linear(1.0, 1.0, 1.0), (1.0, 0.0, 0.0), 1e-7);
}

#[test]
fn chroma_is_the_length_of_a_and_b() {
    let colour = Oklab {
        l: 0.7,
        a: 0.3,
        b: -0.4,
    };
    assert!((colour.chroma() - 0.5).abs() < 1e-15);
}

#[test]
fn delta_e_ok_is_the_straight_line_distance() {
    let one = Oklab {
        l: 0.5,
        a: 0.1,
        b: 0.0,
    };
    // A 3-4-5 triangle a hundredth the size, with a step in lightness: 0.03, 0.04 and 0.12
    // make 0.13.
    let other = Oklab {
        l: 0.62,
        a: 0.13,
        b: 0.04,
    };
    assert!((delta_e_ok(one, other) - 0.13).abs() < 1e-15);
    assert_eq!(delta_e_ok(one, other), delta_e_ok(other, one));
    assert_eq!(delta_e_ok(one, one), 0.0);
    // Black to white is the whole lightness axis.
    let black = Oklab::from_srgb8(rgb(0, 0, 0));
    let white = Oklab::from_srgb8(rgb(255, 255, 255));
    assert!((delta_e_ok(black, white) - 1.0).abs() < 1e-7);
}

#[test]
fn the_bibles_metric_measures_two_colours() {
    let ink = rgb(30, 26, 36);
    let red = rgb(255, 0, 0);
    assert_eq!(
        Metric::DeltaEOk.distance(ink, red),
        delta_e_ok(Oklab::from_srgb8(ink), Oklab::from_srgb8(red))
    );
    assert_eq!(Metric::DeltaEOk.distance(ink, ink), 0.0);
    // One step of one channel is a small distance, not none.
    let step = Metric::DeltaEOk.distance(ink, rgb(30, 27, 36));
    assert!(step > 0.0 && step < 0.01, "{step}");
}

/// A hash of OKLab over every colour whose channels are multiples of 17 (4,096 colours).
/// Recorded from the native build on 2026-11-10. A WebAssembly run of this test would check that
/// both builds agree bit for bit; it has not been made.
#[test]
fn the_conversion_is_the_same_bits_everywhere() {
    let mut values = Vec::with_capacity(4096 * 3);
    for r in 0..16u8 {
        for g in 0..16u8 {
            for b in 0..16u8 {
                let c = Oklab::from_srgb8(rgb(r * 17, g * 17, b * 17));
                values.extend([c.l, c.a, c.b]);
            }
        }
    }
    assert_eq!(state_hash(&values), 0x9bf5eb5e3de8b98f);
}
