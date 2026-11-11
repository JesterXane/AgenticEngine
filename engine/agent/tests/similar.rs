//! M15 wave 2, the near-duplicate check (`DECISIONS.md`: 2026-11-10, "Track G wave 2, M15 the
//! asset pipeline", Q23 C, SSIM on grey thumbnails; 2026-11-11, "Track G, M15 the
//! near-duplicate check"). SSIM is Wang, Bovik, Sheikh and Simoncelli, "Image quality
//! assessment: from error visibility to structural similarity", IEEE Trans. Image Processing
//! 13(4), 2004. Every picture here is made up.

use engine_agent::check::Outcome;
use engine_agent::provenance::CriticOutcome;
use engine_agent::similar::{
    DUPLICATE, DUPLICATE_VERSION, GROUND, Grey, K1, K2, LEVELS, NEAR_DUPLICATE, SIGMA, WINDOW,
    duplicate_report, shrink_factor, ssim,
};

/// A grey picture whose level at `(x, y)` is `level(x, y)`.
fn grey(width: usize, height: usize, level: impl Fn(usize, usize) -> f64) -> Grey {
    let mut levels = Vec::new();
    for y in 0..height {
        for x in 0..width {
            levels.push(level(x, y));
        }
    }
    Grey::new(width, height, levels).unwrap()
}

/// A made-up texture: levels from 0 to 255 that vary in both directions.
fn texture(x: usize, y: usize) -> f64 {
    ((x * 37 + y * 91 + (x * y) % 13 * 17) % 256) as f64
}

fn close(got: f64, want: f64) {
    assert!((got - want).abs() < 1e-12, "got {got}, want {want}");
}

#[test]
fn the_measure_has_the_papers_settings() {
    assert_eq!(
        (WINDOW, SIGMA, K1, K2, LEVELS),
        (11, 1.5, 0.01, 0.03, 255.0)
    );
    assert_eq!((DUPLICATE, DUPLICATE_VERSION), ("duplicate", 1));
    assert_eq!(GROUND, 128);
    assert_eq!(NEAR_DUPLICATE, 0.95);
}

#[test]
fn a_picture_is_exactly_like_itself() {
    let picture = grey(32, 24, texture);
    assert_eq!(ssim(&picture, &picture), Some(1.0));
    let flat = grey(16, 16, |_, _| 77.0);
    assert_eq!(ssim(&flat, &flat), Some(1.0));
}

#[test]
fn two_flat_pictures_differ_only_by_their_levels() {
    // With no variation the structure term is 1, and what is left is the levels' term:
    // (2ab + C1) / (a^2 + b^2 + C1), with C1 = (K1 L)^2.
    let (a, b) = (100.0, 110.0);
    let c1 = (K1 * LEVELS) * (K1 * LEVELS);
    let want = (2.0 * a * b + c1) / (a * a + b * b + c1);
    let got = ssim(&grey(20, 14, |_, _| a), &grey(20, 14, |_, _| b)).unwrap();
    close(got, want);
    assert!(got < 1.0 && got > 0.99);
}

#[test]
fn one_window_matches_the_formula_worked_separately() {
    // Two pictures exactly one window in size: the map is a single value. Worked here from the
    // formula with its own Gaussian weights, apart from the module's code.
    let one = grey(11, 11, texture);
    let two = grey(11, 11, |x, y| texture(y, x) * 0.5 + 40.0);
    let weight = |x: usize, y: usize| {
        let (dx, dy) = (x as f64 - 5.0, y as f64 - 5.0);
        engine_core::math::exp(-(dx * dx + dy * dy) / (2.0 * SIGMA * SIGMA))
    };
    let mut total = 0.0;
    for y in 0..11 {
        for x in 0..11 {
            total += weight(x, y);
        }
    }
    let (mut m1, mut m2, mut s11, mut s22, mut s12) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for y in 0..11 {
        for x in 0..11 {
            let w = weight(x, y) / total;
            let (p, q) = (texture(x, y), texture(y, x) * 0.5 + 40.0);
            m1 += w * p;
            m2 += w * q;
            s11 += w * p * p;
            s22 += w * q * q;
            s12 += w * p * q;
        }
    }
    let (v1, v2, cov) = (s11 - m1 * m1, s22 - m2 * m2, s12 - m1 * m2);
    let c1 = (K1 * LEVELS) * (K1 * LEVELS);
    let c2 = (K2 * LEVELS) * (K2 * LEVELS);
    let want =
        ((2.0 * m1 * m2 + c1) * (2.0 * cov + c2)) / ((m1 * m1 + m2 * m2 + c1) * (v1 + v2 + c2));
    let got = ssim(&one, &two).unwrap();
    // The module adds in another order and takes its exponentials from libm, so not to the bit.
    assert!((got - want).abs() < 1e-9, "got {got}, want {want}");
}

#[test]
fn a_changed_picture_scores_below_itself_and_an_unlike_one_lower_still() {
    let picture = grey(48, 48, texture);
    // The same picture a little brighter: still nearly itself.
    let brighter = grey(48, 48, |x, y| (texture(x, y) + 6.0).min(255.0));
    // The same picture moved two pixels along.
    let shifted = grey(48, 48, |x, y| texture(x + 2, y));
    // Another picture altogether: broad bands.
    let bands = grey(48, 48, |_, y| if (y / 8) % 2 == 0 { 30.0 } else { 220.0 });
    let brighter = ssim(&picture, &brighter).unwrap();
    let shifted = ssim(&picture, &shifted).unwrap();
    let bands = ssim(&picture, &bands).unwrap();
    assert!(brighter < 1.0 && brighter > 0.95, "{brighter}");
    assert!(
        shifted < brighter,
        "moving a picture costs more than brightening it"
    );
    assert!(bands < 0.2, "{bands}");
    // Which is first makes no difference.
    let other = grey(48, 48, |x, y| texture(x + 2, y));
    assert_eq!(ssim(&other, &picture), Some(shifted));
}

#[test]
fn pictures_of_different_sizes_or_under_one_window_are_not_compared() {
    let small = grey(10, 20, texture);
    assert_eq!(ssim(&small, &small), None);
    assert_eq!(ssim(&grey(16, 16, texture), &grey(16, 17, texture)), None);
    // Levels that don't fill the picture are refused.
    assert!(Grey::new(4, 4, vec![0.0; 15]).is_err());
}

#[test]
fn a_picture_is_shrunk_as_the_authors_suggest() {
    // F = max(1, round(N / 256)), N the shorter side.
    assert_eq!(shrink_factor(256, 256), 1);
    assert_eq!(shrink_factor(383, 900), 1);
    assert_eq!(shrink_factor(384, 900), 2);
    assert_eq!(shrink_factor(512, 512), 2);
    assert_eq!(shrink_factor(1024, 1024), 4);
    assert_eq!(shrink_factor(1344, 768), 3);
    assert_eq!(shrink_factor(8, 8), 1);
}

#[test]
fn grey_comes_from_colour_over_a_mid_grey_ground_and_is_averaged_down() {
    // Four pixels: red, green, clear, and half-clear white.
    let rgba = [
        255, 0, 0, 255, 0, 255, 0, 255, 9, 9, 9, 0, 255, 255, 255, 128,
    ];
    let small = Grey::from_rgba(&rgba, (4, 1)).unwrap();
    assert_eq!(small.size(), (4, 1));
    let levels = small.levels();
    close(levels[0], 0.299 * 255.0);
    close(levels[1], 0.587 * 255.0);
    // What is clear shows the ground, whatever colour sits under it.
    close(levels[2], f64::from(GROUND));
    close(levels[3], (255.0 * 128.0 + 128.0 * 127.0) / 255.0);

    // 512 pixels square shrinks by 2: each new pixel is the mean of a 2 by 2 block.
    let mut big = Vec::new();
    for y in 0..512usize {
        for x in 0..512usize {
            let v = if (x / 2 + y / 2) % 2 == 0 { 255 } else { 0 };
            // Within a block, one pixel in four is black.
            let v = if v == 255 && x % 2 == 0 && y % 2 == 0 {
                0
            } else {
                v
            };
            big.extend([v as u8, v as u8, v as u8, 255]);
        }
    }
    let shrunk = Grey::from_rgba(&big, (512, 512)).unwrap();
    assert_eq!(shrunk.size(), (256, 256));
    close(shrunk.levels()[0], 255.0 * 0.75);
    close(shrunk.levels()[1], 0.0);
    // Bytes that aren't the picture's pixels are refused.
    assert!(Grey::from_rgba(&rgba, (2, 1)).is_err());
}

#[test]
fn the_nearest_master_is_named_and_labelled_only_from_the_line_up() {
    let picture = grey(32, 32, texture);
    let twin = grey(32, 32, |x, y| (texture(x, y) + 2.0).min(255.0));
    let bands = grey(32, 32, |_, y| if (y / 8) % 2 == 0 { 30.0 } else { 220.0 });
    let other_size = grey(40, 32, texture);
    let masters = [
        ("bands-1.png", &bands),
        ("wide-1.png", &other_size),
        ("twin-1.png", &twin),
    ];
    let reading = duplicate_report(&picture, &masters);
    let (name, score) = reading.nearest.clone().unwrap();
    assert_eq!(name, "twin-1.png");
    assert!(score >= NEAR_DUPLICATE, "{score}");
    assert_eq!(reading.measures(), [("ssim", score)]);
    assert_eq!(reading.outcome(), CriticOutcome::Report);
    assert_eq!(reading.report.findings.len(), 1);
    let finding = &reading.report.findings[0];
    assert_eq!(
        (finding.outcome, finding.rule.as_str()),
        (Outcome::Report, "near_duplicate")
    );
    assert_eq!(
        finding.message,
        format!(
            "nearly the same as `twin-1.png`: similarity {score:.3}, at or above {NEAR_DUPLICATE:.3}, a starting line that is the builder's guess"
        )
    );
    assert!(
        reading.finding_lines()[0]
            .starts_with("report near_duplicate: nearly the same as `twin-1.png`")
    );

    // Against only an unlike picture, the nearest is recorded and nothing is said.
    let unlike = duplicate_report(&picture, &[("bands-1.png", &bands)]);
    assert_eq!(unlike.nearest.as_ref().unwrap().0, "bands-1.png");
    assert!(unlike.report.findings.is_empty());
    assert_eq!(unlike.outcome(), CriticOutcome::Pass);
    // With nothing of its size to compare with, there is no measure.
    let alone = duplicate_report(&picture, &[("wide-1.png", &other_size)]);
    assert_eq!(alone.nearest, None);
    assert!(alone.measures().is_empty());
}

/// A 64 by 64 cut-out: clear but for a 16 by 16 block at (24, 24) whose grey is `level(x, y)`.
fn small_subject(level: impl Fn(usize, usize) -> u8) -> Grey {
    let mut rgba = Vec::new();
    for y in 0..64usize {
        for x in 0..64usize {
            if (24..40).contains(&x) && (24..40).contains(&y) {
                let v = level(x, y);
                rgba.extend([v, v, v, 255]);
            } else {
                // Whatever colour sits under clear pixels, it isn't seen.
                rgba.extend([200, 10, 10, 0]);
            }
        }
    }
    Grey::from_rgba(&rgba, (64, 64)).unwrap()
}

#[test]
fn two_cut_outs_are_not_alike_for_sharing_empty_ground() {
    // The builder's addition to the paper's mean: a window that is clear ground in both
    // pictures is left out. Fifteen sixteenths of each of these pictures is clear.
    let textured = small_subject(|x, y| texture(x, y) as u8);
    let banded = small_subject(|_, y| if (y / 4) % 2 == 0 { 20 } else { 230 });
    let unlike = ssim(&textured, &banded).unwrap();
    assert!(
        unlike < 0.5,
        "two unlike subjects on shared emptiness: {unlike}"
    );
    // The same subject is still exactly itself, and a touch lighter still nearly itself.
    assert_eq!(ssim(&textured, &textured), Some(1.0));
    let lighter = small_subject(|x, y| (texture(x, y) as u8).saturating_add(3));
    assert!(ssim(&textured, &lighter).unwrap() > 0.95);
    // Two pictures with nothing in them have nothing to compare.
    let empty = small_subject(|_, _| 0);
    let nothing = Grey::from_rgba(&[0u8; 64 * 64 * 4], (64, 64)).unwrap();
    assert_eq!(ssim(&nothing, &nothing), None);
    assert!(
        ssim(&empty, &nothing).is_some(),
        "one of them has a subject"
    );
}
