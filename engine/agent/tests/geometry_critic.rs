//! M15 wave 2, the geometry critic (`DECISIONS.md`: 2026-11-10, "Track G wave 2, M15 the asset
//! pipeline", Q27, shape from alpha alone; 2026-11-11, "Track G, M15 the geometry critics", the
//! edge and stray-piece measures, report only). Every shape here is made up, on a small picture.

use engine_agent::bible::Bible;
use engine_agent::check::Outcome;
use engine_agent::critic::{GEOMETRY, GEOMETRY_VERSION, SHAPE_ALPHA, Shape, geometry_report};
use engine_agent::layers::Target;
use engine_agent::provenance::CriticOutcome;

const HEAD: &str = "format = 1\nname = \"test\"\nstyles = [\"hand_painted\"]\n";
const DECIDED: &str = "decided = \"2026-11-11\", decision = \"A test decision\"";

fn bible(body: &str) -> Bible {
    match Bible::parse(&format!("{HEAD}{body}")) {
        Ok(bible) => bible,
        Err(e) => panic!("{e}\n{body}"),
    }
}

/// A picture `width` by `height` whose pixel at `(x, y)` has the alpha `alpha(x, y)`.
fn picture(
    width: usize,
    height: usize,
    alpha: impl Fn(usize, usize) -> u8,
) -> (Vec<u8>, (u32, u32)) {
    let mut rgba = Vec::new();
    for y in 0..height {
        for x in 0..width {
            rgba.extend([90, 60, 30, alpha(x, y)]);
        }
    }
    (rgba, (width as u32, height as u32))
}

/// A 16 by 16 picture that is solid where `inside(x, y)` and clear elsewhere.
fn drawn(inside: impl Fn(usize, usize) -> bool) -> Shape {
    let (rgba, size) = picture(16, 16, |x, y| if inside(x, y) { 255 } else { 0 });
    Shape::from_rgba(&rgba, size).unwrap()
}

fn within(x: usize, y: usize, left: usize, top: usize, right: usize, bottom: usize) -> bool {
    (left..right).contains(&x) && (top..bottom).contains(&y)
}

#[test]
fn the_critic_has_a_name_a_version_and_an_alpha_a_shape_starts_at() {
    assert_eq!(
        (GEOMETRY, GEOMETRY_VERSION, SHAPE_ALPHA),
        ("geometry", 1, 128)
    );
}

#[test]
fn a_shape_is_the_pixels_at_least_half_opaque() {
    // Four columns of alpha 0, 127, 128 and 255.
    let (rgba, size) = picture(4, 2, |x, _| [0, 127, 128, 255][x]);
    let stats = Shape::from_rgba(&rgba, size).unwrap().stats().unwrap();
    assert_eq!(stats.area, 4);
    assert_eq!((stats.left, stats.width), (2, 2));
    // Bytes that aren't the picture's pixels are refused.
    assert!(Shape::from_rgba(&rgba, (4, 3)).is_err());
    assert!(Shape::from_rgba(&rgba[..7], (4, 2)).is_err());
}

#[test]
fn a_rectangle_fills_its_box_and_stands_where_its_lowest_row_ends() {
    // Six wide and ten tall, from (4, 2).
    let stats = drawn(|x, y| within(x, y, 4, 2, 10, 12)).stats().unwrap();
    assert_eq!(stats.area, 60);
    assert_eq!(
        (stats.left, stats.top, stats.width, stats.height),
        (4, 2, 6, 10)
    );
    assert_eq!(stats.fill, 1.0);
    // Its lowest pixels are in row 11, which ends 12 pixels down from the top edge.
    assert_eq!(stats.feet_line, 12);
    assert_eq!(stats.edge_touch, 0.0);
    assert_eq!((stats.stray, stats.pieces), (0.0, 1));
    // A shape that reaches the bottom stands on the picture's last line.
    let low = drawn(|x, y| within(x, y, 4, 8, 10, 16)).stats().unwrap();
    assert_eq!(low.feet_line, 16);
}

#[test]
fn fill_is_how_much_of_its_box_a_shape_covers() {
    // The same rectangle with a corner 3 wide and 5 tall taken out: 45 of 60.
    let stats = drawn(|x, y| within(x, y, 4, 2, 10, 12) && !within(x, y, 7, 2, 10, 7))
        .stats()
        .unwrap();
    assert_eq!(stats.area, 45);
    assert_eq!((stats.width, stats.height), (6, 10));
    assert_eq!(stats.fill, 0.75);
}

#[test]
fn edge_touch_is_how_much_of_the_pictures_edge_a_shape_covers() {
    // The frame of a 16 by 16 picture is 60 pixels. This shape lies on 4 of them, on the left.
    let stats = drawn(|x, y| within(x, y, 0, 6, 5, 10)).stats().unwrap();
    assert_eq!(stats.edge_touch, 4.0 / 60.0);
    // A corner pixel is counted once: 3 along the top and 2 more down the left.
    let corner = drawn(|x, y| within(x, y, 0, 0, 3, 3)).stats().unwrap();
    assert_eq!(corner.edge_touch, 5.0 / 60.0);
    // A picture with nothing cut out is all edge.
    let whole = drawn(|_, _| true).stats().unwrap();
    assert_eq!((whole.edge_touch, whole.fill), (1.0, 1.0));
}

#[test]
fn stray_is_what_lies_outside_the_largest_piece() {
    // A 6 by 6 body and a 2 by 2 speck apart from it: 4 of 40.
    let stats = drawn(|x, y| within(x, y, 2, 2, 8, 8) || within(x, y, 12, 12, 14, 14))
        .stats()
        .unwrap();
    assert_eq!(stats.pieces, 2);
    assert_eq!(stats.stray, 0.1);
    // Pixels that meet only at a corner are separate pieces.
    let diagonal = drawn(|x, y| (x, y) == (3, 3) || (x, y) == (4, 4))
        .stats()
        .unwrap();
    assert_eq!((diagonal.pieces, diagonal.stray), (2, 0.5));
    // Pieces joined by one pixel's side are one.
    let joined = drawn(|x, y| within(x, y, 2, 2, 5, 5) || within(x, y, 5, 4, 9, 5))
        .stats()
        .unwrap();
    assert_eq!((joined.pieces, joined.stray), (1, 0.0));
}

#[test]
fn a_picture_with_nothing_in_it_has_no_shape_to_measure() {
    assert_eq!(drawn(|_, _| false).stats(), None);
    assert_eq!(drawn(|_, _| false).readability(4), None);
}

#[test]
fn readability_is_how_much_of_a_shape_survives_being_made_small() {
    // A body 8 by 8 on two legs one pixel wide and 8 long: 80 pixels, 16 tall.
    let walker = drawn(|x, y| {
        within(x, y, 4, 0, 12, 8) || within(x, y, 5, 8, 6, 16) || within(x, y, 10, 8, 11, 16)
    });
    assert_eq!(walker.stats().unwrap().area, 80);
    // At 4 pixels tall each small pixel covers a 4 by 4 block. The body's blocks are full; a
    // leg fills a quarter of its blocks, under half, so the legs are lost: 64 of 80 is shared.
    assert_eq!(walker.readability(4), Some(0.8));
    // At its own height or more it is unchanged.
    assert_eq!(walker.readability(16), Some(1.0));
    assert_eq!(walker.readability(40), Some(1.0));
    // A solid block survives any size.
    assert_eq!(
        drawn(|x, y| within(x, y, 0, 0, 16, 16)).readability(2),
        Some(1.0)
    );
    // No height is no thumbnail.
    assert_eq!(walker.readability(0), None);
}

fn found(bible: &Bible, shape: impl Fn(usize, usize) -> bool) -> Vec<(Outcome, String, String)> {
    let (rgba, size) = picture(16, 16, |x, y| if shape(x, y) { 255 } else { 0 });
    geometry_report(bible, &Target::default(), &rgba, size)
        .unwrap()
        .report
        .findings
        .into_iter()
        .map(|f| (f.outcome, f.rule, f.message))
        .collect()
}

#[test]
fn pending_rules_report_what_the_shape_measures() {
    let pending = bible(
        "[characters]\ncanvas = { status = \"pending\", check = \"exact\" }\nfeet_line = { status = \"pending\", check = \"geometry\" }\nthumbnail_height = { status = \"pending\", check = \"geometry\" }\nsilhouette_fill = { status = \"pending\", check = \"geometry\" }\n",
    );
    let said = found(&pending, |x, y| within(x, y, 4, 2, 10, 12));
    let said: Vec<(Outcome, &str, &str)> = said
        .iter()
        .map(|(o, r, m)| (*o, r.as_str(), m.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            (
                Outcome::Report,
                "characters.canvas",
                "`characters.canvas` is pending: this image is 16 by 16"
            ),
            (
                Outcome::Report,
                "characters.feet_line",
                "`characters.feet_line` is pending: this shape stands 12 pixels down"
            ),
            (
                Outcome::Report,
                "characters.thumbnail_height",
                "`characters.thumbnail_height` is pending, so how the shape reads small wasn't measured"
            ),
            (
                Outcome::Report,
                "characters.silhouette_fill",
                "`characters.silhouette_fill` is pending: this shape fills 1.000 of its box"
            ),
        ]
    );
    // A bible with no shape rules has nothing to say.
    assert!(found(&bible(""), |x, y| within(x, y, 4, 2, 10, 12)).is_empty());
}

#[test]
fn only_an_approved_rule_fails_a_shape() {
    let rules = |status: &str| {
        let cite = if status == "approved" {
            format!(", {DECIDED}")
        } else {
            String::new()
        };
        bible(&format!(
            "[characters]\ncanvas = {{ value = [72, 72], status = \"{status}\", check = \"exact\"{cite} }}\nfeet_line = {{ value = 9, tolerance = 2.0, status = \"{status}\", check = \"geometry\"{cite} }}\nsilhouette_fill = {{ value = [0.3, 0.6], tolerance = 0.05, status = \"{status}\", check = \"geometry\"{cite} }}\n"
        ))
    };
    let shape = |x: usize, y: usize| within(x, y, 4, 2, 10, 12);
    let messages = [
        "this image is 16 by 16, not `characters.canvas`, 72 by 72",
        "the shape stands 12 pixels down, not `characters.feet_line`, 9 (tolerance 2.000)",
        "the shape fills 1.000 of its box, above `characters.silhouette_fill`, 0.300 to 0.600 (tolerance 0.050)",
    ];
    for (status, outcome) in [("approved", Outcome::Fail), ("proposed", Outcome::Report)] {
        let said = found(&rules(status), shape);
        let said: Vec<(Outcome, &str)> = said.iter().map(|(o, _, m)| (*o, m.as_str())).collect();
        assert_eq!(
            said,
            [
                (outcome, messages[0]),
                (outcome, messages[1]),
                (outcome, messages[2])
            ]
        );
    }
    let (rgba, size) = picture(16, 16, |x, y| if shape(x, y) { 255 } else { 0 });
    let failed = geometry_report(&rules("approved"), &Target::default(), &rgba, size).unwrap();
    assert_eq!(failed.outcome(), CriticOutcome::Fail);
    assert_eq!(
        failed.finding_lines()[0],
        "fail characters.canvas: this image is 16 by 16, not `characters.canvas`, 72 by 72"
    );
}

#[test]
fn a_shape_within_its_rules_and_their_tolerances_passes() {
    let rules = bible(&format!(
        "[characters]\ncanvas = {{ value = [16, 16], status = \"approved\", check = \"exact\", {DECIDED} }}\nfeet_line = {{ value = 10, tolerance = 2.0, status = \"approved\", check = \"geometry\", {DECIDED} }}\nsilhouette_fill = {{ value = [0.8, 0.9], tolerance = 0.1, status = \"approved\", check = \"geometry\", {DECIDED} }}\nthumbnail_height = {{ value = 4, status = \"approved\", check = \"geometry\", {DECIDED} }}\n"
    ));
    let (rgba, size) = picture(
        16,
        16,
        |x, y| {
            if within(x, y, 4, 2, 10, 12) { 255 } else { 0 }
        },
    );
    let reading = geometry_report(&rules, &Target::default(), &rgba, size).unwrap();
    assert!(reading.report.findings.is_empty(), "{:?}", reading.report);
    assert_eq!(reading.outcome(), CriticOutcome::Pass);
    // With a thumbnail height, how the shape reads at it is measured.
    assert!(reading.readability.is_some());
    // A fill under the range fails from below.
    let thin = found(&rules, |x, y| {
        within(x, y, 4, 2, 10, 12) && (x == 4 || y == 11)
    });
    assert_eq!(
        thin[0].2,
        "the shape fills 0.250 of its box, below `characters.silhouette_fill`, 0.800 to 0.900 (tolerance 0.100)"
    );
}

#[test]
fn the_edge_and_stray_measures_are_recorded_and_fail_nothing() {
    let none = bible("");
    // A body cut off by the left edge, and a speck.
    let (rgba, size) = picture(16, 16, |x, y| {
        if within(x, y, 0, 4, 6, 10) || within(x, y, 12, 12, 14, 14) {
            255
        } else {
            0
        }
    });
    let reading = geometry_report(&none, &Target::default(), &rgba, size).unwrap();
    assert!(reading.report.findings.is_empty());
    let measures = reading.measures();
    let keys: Vec<&str> = measures.iter().map(|(key, _)| *key).collect();
    assert_eq!(
        keys,
        [
            "area",
            "box_width",
            "box_height",
            "fill",
            "feet_line",
            "edge_touch",
            "stray",
            "pieces"
        ]
    );
    let value = |key: &str| measures.iter().find(|(k, _)| *k == key).unwrap().1;
    assert_eq!(value("area"), 40.0);
    assert_eq!(value("edge_touch"), 6.0 / 60.0);
    assert_eq!(value("stray"), 0.1);
    assert_eq!(value("pieces"), 2.0);
    assert_eq!(value("feet_line"), 14.0);

    // With a thumbnail height in the bible, readability is a measure too.
    let small = bible(
        "[characters]\nthumbnail_height = { value = 4, status = \"proposed\", check = \"geometry\" }\n",
    );
    let reading = geometry_report(&small, &Target::default(), &rgba, size).unwrap();
    assert_eq!(reading.measures().last().unwrap().0, "readability");
    assert!(reading.report.findings.is_empty());
}

#[test]
fn a_picture_with_nothing_in_it_is_checked_for_its_size_only() {
    let rules = bible(
        "[characters]\ncanvas = { status = \"pending\", check = \"exact\" }\nfeet_line = { status = \"pending\", check = \"geometry\" }\n",
    );
    let (rgba, size) = picture(16, 16, |_, _| 0);
    let reading = geometry_report(&rules, &Target::default(), &rgba, size).unwrap();
    assert_eq!(reading.stats, None);
    assert!(reading.measures().is_empty());
    let rules_said: Vec<&str> = reading
        .report
        .findings
        .iter()
        .map(|f| f.rule.as_str())
        .collect();
    assert_eq!(rules_said, ["characters.canvas"]);
}
