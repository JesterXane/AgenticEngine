//! M15 wave 2, the pixel critics (`DECISIONS.md`: 2026-11-10, "Track G wave 2, M15 the asset
//! pipeline", Q23 and Q28; 2026-11-11, "Track G, M15 the pixel critics"). One made-up image per
//! measure. Pixels are weighted by their alpha, the lightness range and the chroma ceiling leave
//! out the extreme 1%, and only an approved rule can fail.

use engine_agent::bible::{Bible, Metric, Srgb8};
use engine_agent::check::Outcome;
use engine_agent::color::Oklab;
use engine_agent::critic::{TRIM_PERCENT, pixel_report, pixel_stats, share_near};
use engine_agent::layers::Target;

const BLACK: [u8; 3] = [0, 0, 0];
const WHITE: [u8; 3] = [255, 255, 255];
const GREY: [u8; 3] = [128, 128, 128];
const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];
const GREEN: [u8; 3] = [0, 255, 0];

/// An RGBA8 image from runs of `(colour, alpha, how many pixels)`.
fn image(runs: &[([u8; 3], u8, usize)]) -> Vec<u8> {
    let mut rgba = Vec::new();
    for &([r, g, b], a, count) in runs {
        for _ in 0..count {
            rgba.extend([r, g, b, a]);
        }
    }
    rgba
}

fn lab([r, g, b]: [u8; 3]) -> Oklab {
    Oklab::from_srgb8(Srgb8 { r, g, b })
}

fn srgb([r, g, b]: [u8; 3]) -> Srgb8 {
    Srgb8 { r, g, b }
}

const HEAD: &str = "format = 1\nname = \"test\"\nstyles = [\"hand_painted\"]\n";
const DECIDED: &str = "decided = \"2026-11-11\", decision = \"A test decision\"";

fn bible(body: &str) -> Bible {
    match Bible::parse(&format!("{HEAD}{body}")) {
        Ok(bible) => bible,
        Err(e) => panic!("{e}\n{body}"),
    }
}

#[test]
fn the_trim_is_one_percent() {
    assert_eq!(TRIM_PERCENT, 1);
}

#[test]
fn lightness_leaves_out_the_darkest_and_lightest_one_percent() {
    // One black and one white pixel in a hundred are each exactly 1%: left out.
    let strays = image(&[(BLACK, 255, 1), (GREY, 255, 98), (WHITE, 255, 1)]);
    let stats = pixel_stats(&strays).unwrap().unwrap();
    assert_eq!(stats.lightness_low, lab(GREY).l);
    assert_eq!(stats.lightness_high, lab(GREY).l);
    assert_eq!(stats.weight, 100 * 255);

    // Two in a hundred are more than 1%: they count.
    let more = image(&[(BLACK, 255, 2), (GREY, 255, 96), (WHITE, 255, 2)]);
    let stats = pixel_stats(&more).unwrap().unwrap();
    assert_eq!(stats.lightness_low, 0.0);
    assert_eq!(stats.lightness_high, lab(WHITE).l);

    // One flat colour is its own low and high.
    let flat = pixel_stats(&image(&[(RED, 255, 7)])).unwrap().unwrap();
    assert_eq!(
        (flat.lightness_low, flat.lightness_high),
        (lab(RED).l, lab(RED).l)
    );
}

#[test]
fn chroma_leaves_out_the_most_colourful_one_percent() {
    let one = image(&[(GREY, 255, 99), (RED, 255, 1)]);
    assert_eq!(
        pixel_stats(&one).unwrap().unwrap().chroma_high,
        lab(GREY).chroma()
    );
    let two = image(&[(GREY, 255, 98), (RED, 255, 2)]);
    assert_eq!(
        pixel_stats(&two).unwrap().unwrap().chroma_high,
        lab(RED).chroma()
    );
}

#[test]
fn a_pixel_counts_by_its_alpha() {
    // One opaque black pixel among 99 half-clear greys is 255 of 12,927: nearly 2%, so it
    // counts, though it is one pixel in a hundred.
    let faint = image(&[(BLACK, 255, 1), (GREY, 128, 99)]);
    let stats = pixel_stats(&faint).unwrap().unwrap();
    assert_eq!(stats.weight, 255 + 99 * 128);
    assert_eq!(stats.lightness_low, 0.0);

    // A clear pixel counts for nothing, whatever colour is under it.
    let hidden = image(&[(WHITE, 0, 50), (GREY, 255, 10), (BLACK, 0, 50)]);
    let stats = pixel_stats(&hidden).unwrap().unwrap();
    assert_eq!(stats.weight, 10 * 255);
    assert_eq!((stats.pure_black, stats.pure_white), (0.0, 0.0));
    assert_eq!(stats.lightness_low, lab(GREY).l);
}

#[test]
fn pure_black_and_white_are_shares_of_what_is_visible() {
    let stats = pixel_stats(&image(&[(BLACK, 255, 3), (GREY, 255, 6), (WHITE, 255, 1)]))
        .unwrap()
        .unwrap();
    assert_eq!((stats.pure_black, stats.pure_white), (0.3, 0.1));
    // A fifth-visible black beside a four-fifths-visible grey is a fifth of the image.
    let soft = pixel_stats(&image(&[(BLACK, 51, 1), (GREY, 204, 1)]))
        .unwrap()
        .unwrap();
    assert_eq!(soft.pure_black, 0.2);
    // Nearly black isn't pure black.
    let near = pixel_stats(&image(&[([0, 0, 1], 255, 4)]))
        .unwrap()
        .unwrap();
    assert_eq!(near.pure_black, 0.0);
}

#[test]
fn an_image_with_nothing_visible_has_no_stats() {
    assert_eq!(pixel_stats(&image(&[(RED, 0, 12)])), Ok(None));
    assert_eq!(pixel_stats(&[]), Ok(None));
    assert_eq!(
        share_near(&image(&[(RED, 0, 12)]), &[srgb(RED)], 0.1, Metric::DeltaEOk),
        Ok(None)
    );
    // Bytes that aren't whole pixels are refused.
    assert!(pixel_stats(&[1, 2, 3, 4, 5]).is_err());
    assert!(share_near(&[1, 2, 3], &[srgb(RED)], 0.1, Metric::DeltaEOk).is_err());
}

#[test]
fn the_palette_share_counts_pixels_near_any_palette_colour() {
    let palette = [srgb(RED), srgb(BLUE)];
    // Five reds, three a step off red, a blue and a green.
    let picture = image(&[
        (RED, 255, 5),
        ([254, 0, 0], 255, 3),
        (BLUE, 255, 1),
        (GREEN, 255, 1),
    ]);
    let step = Metric::DeltaEOk.distance(srgb(RED), srgb([254, 0, 0]));
    assert!(step > 0.0 && step < 0.02, "{step}");
    assert_eq!(
        share_near(&picture, &palette, 0.02, Metric::DeltaEOk),
        Ok(Some(0.9))
    );
    // A distance of 0 takes exact matches only.
    assert_eq!(
        share_near(&picture, &palette, 0.0, Metric::DeltaEOk),
        Ok(Some(0.6))
    );
    // By alpha: the green is the only opaque pixel among fifth-visible reds.
    let soft = image(&[(RED, 51, 5), (GREEN, 255, 1)]);
    assert_eq!(
        share_near(&soft, &palette, 0.02, Metric::DeltaEOk),
        Ok(Some(0.5))
    );
    // No palette, no share.
    assert_eq!(share_near(&picture, &[], 0.02, Metric::DeltaEOk), Ok(None));
}

/// Grey with two reds in a hundred: lightness from grey to grey, chroma red's.
fn grey_with_red() -> Vec<u8> {
    image(&[(GREY, 255, 98), (RED, 255, 2)])
}

#[test]
fn pending_rules_report_what_was_measured_and_never_fail() {
    let bible = bible(
        "[palette]\nnear = { status = \"pending\", check = \"pixel\" }\nshare_within = { status = \"pending\", check = \"pixel\" }\nlightness_range = { status = \"pending\", check = \"pixel\" }\nmax_chroma = { status = \"pending\", check = \"pixel\" }\nno_pure_black = { status = \"pending\", check = \"pixel\" }\nno_pure_white = { status = \"pending\", check = \"pixel\" }\n",
    );
    let reading = pixel_report(&bible, &Target::default(), &grey_with_red()).unwrap();
    assert!(!reading.report.failed());
    assert!(
        reading
            .report
            .findings
            .iter()
            .all(|f| f.outcome == Outcome::Report)
    );
    let rules: Vec<&str> = reading
        .report
        .findings
        .iter()
        .map(|f| f.rule.as_str())
        .collect();
    // In the file's line order.
    assert_eq!(
        rules,
        [
            "palette.share_within",
            "palette.lightness_range",
            "palette.max_chroma",
            "palette.no_pure_black",
            "palette.no_pure_white"
        ]
    );
    let chroma = &reading.report.findings[2];
    assert_eq!(chroma.line, 8);
    assert_eq!(
        chroma.message,
        "`palette.max_chroma` is pending: this image measures 0.258"
    );
    assert_eq!(
        reading.report.findings[0].message,
        "`palette.share_within` is pending, and wasn't measured: `palette.near` has no value"
    );
    assert_eq!(reading.share, None);
    assert_eq!(reading.stats.chroma_high, lab(RED).chroma());
}

#[test]
fn only_an_approved_rule_fails_an_image() {
    let rule = |status: &str| {
        let cite = if status == "approved" {
            format!(", {DECIDED}")
        } else {
            String::new()
        };
        bible(&format!(
            "[palette]\nmax_chroma = {{ value = 0.2, status = \"{status}\", check = \"pixel\"{cite} }}\n"
        ))
    };
    let proposed = pixel_report(&rule("proposed"), &Target::default(), &grey_with_red()).unwrap();
    assert!(!proposed.report.failed());
    assert_eq!(proposed.report.findings.len(), 1);
    assert_eq!(proposed.report.findings[0].outcome, Outcome::Report);
    assert_eq!(
        proposed.report.findings[0].message,
        "chroma reaches 0.258, above `palette.max_chroma`, 0.200"
    );

    let approved = pixel_report(&rule("approved"), &Target::default(), &grey_with_red()).unwrap();
    assert!(approved.report.failed());
    assert_eq!(approved.report.findings[0].outcome, Outcome::Fail);
    assert_eq!(approved.report.findings[0].rule, "palette.max_chroma");
    assert_eq!(approved.report.findings[0].line, 5);

    // An image inside the rule has nothing to say about it.
    let calm = pixel_report(
        &rule("approved"),
        &Target::default(),
        &image(&[(GREY, 255, 9)]),
    )
    .unwrap();
    assert_eq!(calm.report.findings, []);
}

#[test]
fn a_tolerance_widens_a_rule() {
    let with = |tolerance: &str| {
        bible(&format!(
            "[palette]\nmax_chroma = {{ value = 0.2, tolerance = {tolerance}, status = \"approved\", check = \"pixel\", {DECIDED} }}\nlightness_range = {{ value = [0.61, 0.9], tolerance = {tolerance}, status = \"approved\", check = \"pixel\", {DECIDED} }}\n"
        ))
    };
    // Red's chroma is 0.258 and grey's lightness 0.600: 0.06 covers both, 0.005 neither.
    let wide = pixel_report(&with("0.06"), &Target::default(), &grey_with_red()).unwrap();
    assert_eq!(wide.report.findings, []);
    let tight = pixel_report(&with("0.005"), &Target::default(), &grey_with_red()).unwrap();
    let messages: Vec<&str> = tight
        .report
        .findings
        .iter()
        .map(|f| f.message.as_str())
        .collect();
    assert_eq!(
        messages,
        [
            "chroma reaches 0.258, above `palette.max_chroma`, 0.200 (tolerance 0.005)",
            "lightness goes down to 0.600, below `palette.lightness_range`, 0.610 to 0.900 (tolerance 0.005)"
        ]
    );
}

#[test]
fn lightness_is_held_at_both_ends() {
    let bible = bible(&format!(
        "[palette]\nlightness_range = {{ value = [0.2, 0.8], status = \"approved\", check = \"pixel\", {DECIDED} }}\n"
    ));
    let both = image(&[(BLACK, 255, 5), (GREY, 255, 5), (WHITE, 255, 5)]);
    let reading = pixel_report(&bible, &Target::default(), &both).unwrap();
    let messages: Vec<&str> = reading
        .report
        .findings
        .iter()
        .map(|f| f.message.as_str())
        .collect();
    assert_eq!(
        messages,
        [
            "lightness goes down to 0.000, below `palette.lightness_range`, 0.200 to 0.800",
            "lightness goes up to 1.000, above `palette.lightness_range`, 0.200 to 0.800"
        ]
    );
}

#[test]
fn pure_black_and_white_fail_only_where_the_rule_says_none() {
    let rules = |black: bool| {
        bible(&format!(
            "[palette]\nno_pure_black = {{ value = {black}, status = \"approved\", check = \"pixel\", {DECIDED} }}\nno_pure_white = {{ value = true, status = \"proposed\", check = \"pixel\" }}\n"
        ))
    };
    let picture = image(&[(BLACK, 255, 1), (GREY, 255, 198), (WHITE, 255, 1)]);
    let reading = pixel_report(&rules(true), &Target::default(), &picture).unwrap();
    assert!(reading.report.failed());
    let found: Vec<(Outcome, &str)> = reading
        .report
        .findings
        .iter()
        .map(|f| (f.outcome, f.message.as_str()))
        .collect();
    // Half a percent of the image: under the trim, but any pure black at all counts here.
    assert_eq!(
        found,
        [
            (
                Outcome::Fail,
                "0.50% of the image is pure black (#000000), which `palette.no_pure_black` rules out"
            ),
            (
                Outcome::Report,
                "0.50% of the image is pure white (#ffffff), which `palette.no_pure_white` rules out"
            )
        ]
    );
    // `false` allows it.
    let allowed = pixel_report(&rules(false), &Target::default(), &picture).unwrap();
    assert!(!allowed.report.failed());
    assert_eq!(allowed.report.findings.len(), 1);
}

#[test]
fn a_pure_black_or_white_rule_with_a_tolerance_allows_that_share_of_the_image() {
    // `DECISIONS.md`, 2026-11-11, "Track G, M15 open points": the two rules allow a share of
    // the image in place of none. The share is the rule's tolerance.
    let rules = |black: f64, white: f64| {
        bible(&format!(
            "[palette]\nno_pure_black = {{ value = true, tolerance = {black:?}, status = \"approved\", check = \"pixel\", {DECIDED} }}\nno_pure_white = {{ value = true, tolerance = {white:?}, status = \"approved\", check = \"pixel\", {DECIDED} }}\n"
        ))
    };
    // Half a percent of each.
    let picture = image(&[(BLACK, 255, 1), (GREY, 255, 198), (WHITE, 255, 1)]);
    let within = pixel_report(&rules(0.006, 0.006), &Target::default(), &picture).unwrap();
    assert!(within.report.findings.is_empty(), "{:?}", within.report);
    assert_eq!(within.stats.pure_black, 0.005);

    let over = pixel_report(&rules(0.004, 0.006), &Target::default(), &picture).unwrap();
    let found: Vec<(Outcome, &str)> = over
        .report
        .findings
        .iter()
        .map(|f| (f.outcome, f.message.as_str()))
        .collect();
    assert_eq!(
        found,
        [(
            Outcome::Fail,
            "0.50% of the image is pure black (#000000), above the 0.40% `palette.no_pure_black` allows"
        )]
    );
    let over = pixel_report(&rules(0.006, 0.001), &Target::default(), &picture).unwrap();
    assert_eq!(
        over.report.findings[0].message,
        "0.50% of the image is pure white (#ffffff), above the 0.10% `palette.no_pure_white` allows"
    );
    // A tolerance of nothing is the old rule, in the old words.
    let none = pixel_report(&rules(0.0, 0.006), &Target::default(), &picture).unwrap();
    assert_eq!(
        none.report.findings[0].message,
        "0.50% of the image is pure black (#000000), which `palette.no_pure_black` rules out"
    );
}

#[test]
fn the_palette_share_is_measured_against_the_palette_or_the_places_script() {
    let text = format!(
        "[palette]\nnear = {{ value = 0.02, status = \"proposed\", check = \"pixel\" }}\nshare_within = {{ value = 0.9, tolerance = 0.03, status = \"approved\", check = \"pixel\", {DECIDED} }}\n\n[[palette.color]]\nid = \"red\"\nvalue = \"#ff0000\"\nstatus = \"proposed\"\ncheck = \"exact\"\n\n[places.sea]\nscript = {{ value = [\"#0000ff\"], status = \"proposed\", check = \"pixel\" }}\n\n[places.shore]\nscript = {{ status = \"pending\", check = \"pixel\" }}\n"
    );
    let bible = bible(&text);
    // 86 reds in a hundred: under 0.9 less the tolerance.
    let mostly_red = image(&[(RED, 255, 86), (BLUE, 255, 14)]);
    let reading = pixel_report(&bible, &Target::default(), &mostly_red).unwrap();
    assert_eq!(reading.share, Some(0.86));
    assert_eq!(
        reading.report.findings[0].message,
        "0.860 of the image is within 0.020 of the palette, below `palette.share_within`, 0.900 (tolerance 0.030)"
    );
    assert!(reading.report.failed());

    // At the sea, the place's colour script is what counts, not the palette.
    let sea = Target {
        place: Some("sea"),
        ..Target::default()
    };
    let reading = pixel_report(&bible, &sea, &mostly_red).unwrap();
    assert_eq!(reading.share, Some(0.14));
    assert!(
        reading.report.findings[0]
            .message
            .contains("of the place's colour script")
    );
    // A place whose script has no colours yet falls back to the palette.
    let shore = Target {
        place: Some("shore"),
        ..Target::default()
    };
    assert_eq!(
        pixel_report(&bible, &shore, &mostly_red).unwrap().share,
        Some(0.86)
    );
    // Ninety in a hundred is enough.
    let enough = image(&[(RED, 255, 90), (BLUE, 255, 10)]);
    let reading = pixel_report(&bible, &Target::default(), &enough).unwrap();
    assert_eq!(reading.report.findings, []);
}

#[test]
fn a_share_rule_with_nothing_to_measure_against_reports_and_does_not_fail() {
    let no_colours = bible(&format!(
        "[palette]\nnear = {{ value = 0.02, status = \"proposed\", check = \"pixel\" }}\nshare_within = {{ value = 0.9, status = \"approved\", check = \"pixel\", {DECIDED} }}\n"
    ));
    let reading = pixel_report(&no_colours, &Target::default(), &grey_with_red()).unwrap();
    assert!(!reading.report.failed());
    assert_eq!(
        reading.report.findings[0].message,
        "`palette.share_within` wasn't measured: the bible has no palette colours and this place has no colour script"
    );
    assert_eq!(reading.report.findings[0].outcome, Outcome::Report);
}

#[test]
fn rules_come_from_the_assets_own_layers() {
    let bible = bible(&format!(
        "[palette]\nmax_chroma = {{ value = 0.1, status = \"approved\", check = \"pixel\", {DECIDED} }}\n\n[classes.fx]\nstyle = \"hand_painted\"\n[classes.fx.palette]\nmax_chroma = {{ value = 0.3, status = \"approved\", check = \"pixel\", {DECIDED} }}\n"
    ));
    let plain = pixel_report(&bible, &Target::default(), &grey_with_red()).unwrap();
    assert!(plain.report.failed());
    let fx = Target {
        class: Some("fx"),
        ..Target::default()
    };
    assert!(
        !pixel_report(&bible, &fx, &grey_with_red())
            .unwrap()
            .report
            .failed()
    );
    // A class the bible doesn't have is an error, and so is an image with nothing to see.
    let unknown = Target {
        class: Some("nope"),
        ..Target::default()
    };
    assert!(pixel_report(&bible, &unknown, &grey_with_red()).is_err());
    assert_eq!(
        pixel_report(&bible, &Target::default(), &image(&[(RED, 0, 4)])).unwrap_err(),
        "nothing in the image is visible"
    );
}

#[test]
fn a_reading_becomes_a_record_for_the_log() {
    use engine_agent::critic::{PIXEL, PIXEL_VERSION};
    use engine_agent::provenance::CriticOutcome;
    assert_eq!((PIXEL, PIXEL_VERSION), ("pixel", 1));
    let rules = |status: &str, cite: &str| {
        bible(&format!(
            "[palette]\nnear = {{ value = 0.02, status = \"proposed\", check = \"pixel\" }}\nshare_within = {{ status = \"pending\", check = \"pixel\" }}\nmax_chroma = {{ value = 0.2, status = \"{status}\", check = \"pixel\"{cite} }}\n\n[[palette.color]]\nid = \"red\"\nvalue = \"#ff0000\"\nstatus = \"proposed\"\ncheck = \"exact\"\n"
        ))
    };
    let reading = pixel_report(
        &rules("approved", &format!(", {DECIDED}")),
        &Target::default(),
        &grey_with_red(),
    )
    .unwrap();
    assert_eq!(reading.outcome(), CriticOutcome::Fail);
    assert_eq!(
        reading.finding_lines(),
        [
            "report palette.share_within: `palette.share_within` is pending: this image measures 0.020 within 0.020 of the palette",
            "fail palette.max_chroma: chroma reaches 0.258, above `palette.max_chroma`, 0.200"
        ]
    );
    let measures = reading.measures();
    let names: Vec<&str> = measures.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        names,
        [
            "weight",
            "lightness_low",
            "lightness_high",
            "chroma_high",
            "pure_black",
            "pure_white",
            "share_within"
        ]
    );
    assert_eq!(measures[0].1, 25500.0);
    assert_eq!(measures[3].1, lab(RED).chroma());
    assert_eq!(measures[6].1, 0.02);

    // Nothing failing is a report; nothing found at all is a pass, with no share to record.
    let proposed = pixel_report(&rules("proposed", ""), &Target::default(), &grey_with_red());
    assert_eq!(proposed.unwrap().outcome(), CriticOutcome::Report);
    let none = pixel_report(&bible(""), &Target::default(), &grey_with_red()).unwrap();
    assert_eq!(none.outcome(), CriticOutcome::Pass);
    assert_eq!(none.finding_lines(), [] as [String; 0]);
    assert_eq!(none.measures().len(), 6);
}
