//! The final pass (`DECISIONS.md`, "Final pass"): `.cube` LUTs, the tone curve, the dither's
//! noise, the vignette, half floats for LUT textures, and the finish settings and their
//! blending.

use engine_render::color::Color;
use engine_render::finish::{Finish, Grade, Vignette, f16_bits, ign, tone_map, vignette_amount};
use engine_render::lut::{Lut, LutId};
use engine_render::scene::Scene;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn close3(a: [f32; 3], b: [f32; 3], tolerance: f32) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= tolerance)
}

// LUTs.

const SWAP: &str = "# Swaps red and blue.
TITLE \"swap\"
LUT_3D_SIZE 2

0 0 0
0 0 1
0 1 0
0 1 1
1 0 0
1 0 1
1 1 0
1 1 1
";

#[test]
fn a_cube_file_parses_with_red_changing_fastest() {
    let lut = Lut::parse_cube(SWAP).unwrap();
    assert_eq!(lut.size(), 2);
    assert_eq!(lut.title(), "swap");
    // Index (r, g, b) = (1, 0, 0) is the second line.
    assert_eq!(lut.entry(1, 0, 0), [0.0, 0.0, 1.0]);
    assert_eq!(lut.entry(0, 0, 1), [1.0, 0.0, 0.0]);
    assert!(close3(
        lut.sample([0.25, 0.5, 0.75]),
        [0.75, 0.5, 0.25],
        1e-6
    ));
}

#[test]
fn the_identity_lut_writes_and_reads_back() {
    let identity = Lut::identity(5);
    for c in [[0.0, 0.0, 0.0], [0.3, 0.6, 0.9], [1.0, 1.0, 1.0]] {
        assert!(close3(identity.sample(c), c, 1e-6), "{c:?}");
    }
    let text = identity.to_cube("identity");
    assert!(text.contains("LUT_3D_SIZE 5"), "{text}");
    let back = Lut::parse_cube(&text).unwrap();
    assert_eq!(back.size(), 5);
    assert!(close3(back.entry(4, 2, 1), [1.0, 0.5, 0.25], 1e-6));
}

#[test]
fn domains_are_folded_in_when_resampling() {
    let half = "LUT_3D_SIZE 2\nDOMAIN_MIN 0 0 0\nDOMAIN_MAX 2 2 2\n".to_string()
        + "0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
    let lut = Lut::parse_cube(&half).unwrap();
    // Input 0.5 is a quarter of the way across a 0 to 2 domain.
    assert!(close3(
        lut.sample([0.5, 0.5, 0.5]),
        [0.25, 0.25, 0.25],
        1e-6
    ));
    let resampled = lut.resample(32);
    assert_eq!(resampled.size(), 32);
    assert!(close3(resampled.entry(31, 31, 31), [0.5, 0.5, 0.5], 1e-6));
    assert!(close3(
        resampled.sample([0.5, 0.5, 0.5]),
        [0.25, 0.25, 0.25],
        1e-3
    ));
}

#[test]
fn bad_cube_files_are_errors() {
    let cases = [
        ("LUT_1D_SIZE 2\n0 0 0\n1 1 1\n", "1D"),
        ("LUT_3D_SIZE 1\n0 0 0\n", "size"),
        ("LUT_3D_SIZE 300\n", "size"),
        ("LUT_3D_SIZE 2\n0 0 0\n", "8"),
        (
            "LUT_3D_SIZE 2\n0 0 x\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n",
            "number",
        ),
        ("LUT_3D_SIZE 2\nCOLOR_SPACE srgb\n", "COLOR_SPACE"),
        ("0 0 0\n", "LUT_3D_SIZE"),
        (
            "LUT_3D_SIZE 2\nDOMAIN_MIN 1 1 1\nDOMAIN_MAX 1 1 1\n",
            "domain",
        ),
    ];
    for (text, word) in cases {
        let error = Lut::parse_cube(text).unwrap_err();
        assert!(error.contains(word), "{text:?}: {error}");
    }
}

#[test]
fn half_floats_round_to_nearest() {
    assert_eq!(f16_bits(0.0), 0x0000);
    assert_eq!(f16_bits(1.0), 0x3c00);
    assert_eq!(f16_bits(0.5), 0x3800);
    assert_eq!(f16_bits(-2.0), 0xc000);
    assert_eq!(f16_bits(65504.0), 0x7bff);
    // 1 + 2^-11 is halfway between 1 and the next half; ties go to even.
    assert_eq!(f16_bits(1.0 + 1.0 / 2048.0), 0x3c00);
    assert_eq!(f16_bits(1.0 + 3.0 / 2048.0), 0x3c02);
    assert_eq!(f16_bits(0.333_333), 0x3555);
}

#[test]
fn half_floats_read_back_to_their_values() {
    use engine_render::finish::f16_value;
    assert_eq!(f16_value(0x3c00), 1.0);
    assert_eq!(f16_value(0x3800), 0.5);
    assert_eq!(f16_value(0xc000), -2.0);
    assert_eq!(f16_value(0x7bff), 65504.0);
    assert_eq!(f16_value(0x3555), 0.333_251_95);
    assert_eq!(f16_value(0x0001), 1.0 / 16_777_216.0);
    assert_eq!(f16_value(0x7c00), f32::INFINITY);
    assert!(f16_value(0x7e00).is_nan());
    for bits in [0x0000u16, 0x0400, 0x3c01, 0x5640, 0x8001] {
        assert_eq!(f16_bits(f16_value(bits)), bits, "{bits:#06x}");
    }
}

// The tone curve, the dither and the vignette.

#[test]
fn the_tone_curve_is_pbr_neutral_without_its_offset() {
    // Khronos PBR Neutral with F90 = 0 in the offset: Ks = 0.76, Kd = 0.15.
    let khronos = |c: [f32; 3]| {
        let (ks, kd) = (0.76_f32, 0.15_f32);
        let p = c[0].max(c[1]).max(c[2]);
        if p <= ks {
            return c;
        }
        let pn = 1.0 - (1.0 - ks) * (1.0 - ks) / (p + 1.0 - 2.0 * ks);
        let g = 1.0 / (kd * (p - pn) + 1.0);
        c.map(|v| v * pn / p * g + pn * (1.0 - g))
    };
    for c in [
        [0.1, 0.5, 0.76],
        [1.0, 1.0, 1.0],
        [4.0, 1.0, 0.5],
        [0.8, 0.0, 0.0],
        [20.0; 3],
    ] {
        assert!(close3(tone_map(c), khronos(c), 1e-6), "{c:?}");
    }
    assert_eq!(
        tone_map([0.2, 0.4, 0.7]),
        [0.2, 0.4, 0.7],
        "painted colors pass through"
    );
    let bright = tone_map([100.0, 100.0, 100.0]);
    assert!(bright[0] < 1.0 && bright[0] > 0.99, "{bright:?}");
}

#[test]
#[expect(
    clippy::excessive_precision,
    reason = "Jimenez's constants as published; f32 rounds them"
)]
fn the_dither_noise_is_jimenezs_interleaved_gradient_noise() {
    let reference = |x: f32, y: f32| {
        let inner = 0.06711056 * x + 0.00583715 * y;
        let f = 52.9829189 * (inner - inner.floor());
        f - f.floor()
    };
    for (x, y) in [(0, 0), (1, 0), (0, 1), (17, 33), (1919, 1079)] {
        let got = ign(x, y);
        assert!(
            (got - reference(x as f32, y as f32)).abs() < 1e-5,
            "{x} {y}"
        );
        assert!((0.0..1.0).contains(&got));
    }
}

#[test]
fn the_vignette_hugs_the_edges_from_its_radius() {
    let v = Vignette {
        strength: 0.8,
        radius: 0.5,
        softness: 0.5,
        color: Color::BLACK,
    };
    assert_eq!(vignette_amount((0.5, 0.5), &v), 0.0, "the middle");
    assert_eq!(vignette_amount((0.6, 0.5), &v), 0.0, "inside the radius");
    // The edge's middle is at 1 in the ellipse: a smoothstep from 0.5 over 0.5, fully.
    assert!((vignette_amount((1.0, 0.5), &v) - 0.8).abs() < 1e-6);
    assert!(
        (vignette_amount((0.5, 0.0), &v) - 0.8).abs() < 1e-6,
        "every edge alike"
    );
    let halfway = vignette_amount((0.875, 0.5), &v);
    assert!((halfway - 0.4).abs() < 1e-6, "{halfway}");
}

#[test]
fn the_dither_is_triangular_from_minus_1_to_1_level_and_uniform_at_black_and_white() {
    use engine_render::finish::dither_offset;
    // Gjøl, "Banding in Games", rev. 5: triangular noise on [-1, 1) levels, blending to ±0.5
    // uniform noise within half a level of black and white (`DECISIONS.md`, "3b-P gate, the
    // triangular dither"). Here over an even spread of the noise value u.
    let n = 10_000;
    let us: Vec<f32> = (0..n).map(|i| (i as f32 + 0.5) / n as f32).collect();
    let mid: Vec<f32> = us.iter().map(|&u| dither_offset(u, 0.5, 255.0)).collect();
    assert!(mid.iter().all(|d| (-1.0..1.0).contains(d)), "range");
    let mean = mid.iter().sum::<f32>() / n as f32;
    assert!(mean.abs() < 1e-4, "{mean}");
    // A triangle on [-1, 1] holds 75% of its mass within ±0.5 (uniform noise would hold 100%).
    let inner = mid.iter().filter(|d| d.abs() < 0.5).count() as f32 / n as f32;
    assert!((inner - 0.75).abs() < 0.01, "{inner}");
    // Monotonic in u: it's the triangle's inverse CDF.
    assert!(mid.windows(2).all(|w| w[0] <= w[1]));
    assert_eq!(dither_offset(0.5, 0.5, 255.0), 0.0);
    // At black and white, uniform: u - 0.5.
    for u in [0.0, 0.25, 0.9] {
        assert_eq!(dither_offset(u, 0.0, 255.0), u - 0.5);
        assert_eq!(dither_offset(u, 1.0, 255.0), u - 0.5);
        assert_eq!(dither_offset(u, 1.0, 1023.0), u - 0.5);
    }
    // Black and white stay exact once rounded to a level and clamped.
    let level = |v: f32, d: f32, levels: f32| (v * levels + d).round().clamp(0.0, levels);
    for &u in &us {
        assert_eq!(level(0.0, dither_offset(u, 0.0, 255.0), 255.0), 0.0);
        assert_eq!(level(1.0, dither_offset(u, 1.0, 255.0), 255.0), 255.0);
    }
    // Unbiased between levels: a value 0.3 of the way from level 100 averages to it.
    let v = (100.0 + 0.3) / 255.0;
    let avg = us
        .iter()
        .map(|&u| level(v, dither_offset(u, v, 255.0), 255.0))
        .sum::<f32>()
        / n as f32;
    assert!((avg - 100.3).abs() < 0.01, "{avg}");
    // Every value is noisy, not only those near half a level (the "noise modulation" fix): a
    // value right on a level still rounds away from it a quarter of the time... at least.
    let on = 100.0 / 255.0;
    let moved = us
        .iter()
        .filter(|&&u| level(on, dither_offset(u, on, 255.0), 255.0) != 100.0)
        .count() as f32
        / n as f32;
    assert!(moved > 0.2, "{moved}");
}

// Settings.

#[test]
fn the_default_finish_tone_maps_and_dithers_and_nothing_else() {
    let f = Finish::DEFAULT;
    assert_eq!((f.exposure, f.tone_map, f.dither), (0.0, true, true));
    assert!(f.grade.is_none() && f.vignette.is_none());
    // The dither alone runs 8-bit's final pass (`DECISIONS.md`, "3b-P gate, 8-bit with the
    // dither alone"): before, 8-bit with the default finish drew undithered.
    assert!(f.needs_8_bit_pass());
    let plain = Finish {
        tone_map: false,
        dither: false,
        ..Finish::DEFAULT
    };
    assert!(!plain.needs_8_bit_pass());
    let tone_only = Finish {
        dither: false,
        ..Finish::DEFAULT
    };
    assert!(!tone_only.needs_8_bit_pass());
    assert!(Finish { exposure: 1.0, ..f }.needs_8_bit_pass());
    let graded = Finish {
        grade: Some(Grade::one(LutId(1))),
        ..f
    };
    assert!(graded.needs_8_bit_pass());
    assert_eq!(Scene::default().finish(), Finish::DEFAULT);
}

#[test]
fn bad_finishes_are_errors() {
    let bad = |f: Finish, word: &str| {
        let e = f.check().unwrap_err();
        assert!(e.contains(word), "{e}");
    };
    bad(
        Finish {
            exposure: f64::NAN,
            ..Finish::DEFAULT
        },
        "exposure",
    );
    let grade = Grade {
        from: LutId(1),
        to: LutId(2),
        mix: 1.5,
    };
    bad(
        Finish {
            grade: Some(grade),
            ..Finish::DEFAULT
        },
        "mix",
    );
    let v = Vignette {
        strength: 0.5,
        radius: 0.5,
        softness: 0.5,
        color: Color::BLACK,
    };
    for (vignette, word) in [
        (Vignette { strength: 2.0, ..v }, "strength"),
        (Vignette { radius: -0.1, ..v }, "radius"),
        (Vignette { softness: 0.0, ..v }, "softness"),
        (
            Vignette {
                color: Color::linear(-1.0, 0.0, 0.0, 1.0),
                ..v
            },
            "color",
        ),
    ] {
        bad(
            Finish {
                vignette: Some(vignette),
                ..Finish::DEFAULT
            },
            word,
        );
    }
}

#[test]
fn the_scene_blends_the_finish_and_cuts_changed_luts() {
    let mut scene = Scene::default();
    let v = Vignette {
        strength: 0.0,
        radius: 0.5,
        softness: 0.5,
        color: Color::BLACK,
    };
    let grade = |mix| Grade {
        from: LutId(1),
        to: LutId(2),
        mix,
    };
    scene
        .teleport_finish(Finish {
            grade: Some(grade(0.0)),
            vignette: Some(v),
            ..Finish::DEFAULT
        })
        .unwrap();
    scene.begin_step();
    scene
        .set_finish(Finish {
            exposure: 2.0,
            grade: Some(grade(1.0)),
            vignette: Some(Vignette { strength: 0.6, ..v }),
            ..Finish::DEFAULT
        })
        .unwrap();
    let f = scene.frame(0.5, (10.0, 10.0)).finish;
    assert_eq!(f.exposure, 1.0);
    assert_eq!(f.grade.unwrap().mix, 0.5);
    assert!((f.vignette.unwrap().strength - 0.3).abs() < 1e-12);

    let other = Grade {
        from: LutId(3),
        ..grade(1.0)
    };
    scene
        .set_finish(Finish {
            grade: Some(other),
            ..Finish::DEFAULT
        })
        .unwrap();
    let f = scene.frame(0.5, (10.0, 10.0)).finish;
    assert_eq!(f.grade, Some(other), "other LUTs cut");
    assert!(f.vignette.is_none(), "a vignette removed is gone");
    assert!(
        scene
            .set_finish(Finish {
                exposure: f64::INFINITY,
                ..Finish::DEFAULT
            })
            .is_err()
    );
}
