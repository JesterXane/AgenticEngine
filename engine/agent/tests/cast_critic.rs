//! M15 wave 2, cast distinctness (`DECISIONS.md`: 2026-11-10, "Track G wave 2, M15 the asset
//! pipeline", Q27, silhouettes compared after being brought to one height and one feet line;
//! 2026-11-11, "Track G, M15 the geometry critics", built now and against every kept cut-out).
//! Every shape here is made up.

use engine_agent::bible::Bible;
use engine_agent::check::Outcome;
use engine_agent::critic::{CAST, CAST_HEIGHT, CAST_VERSION, Shape, cast_report};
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

/// A picture `side` pixels square that is solid where `inside(x, y)` and clear elsewhere.
fn drawn(side: usize, inside: impl Fn(usize, usize) -> bool) -> Shape {
    let mut rgba = Vec::new();
    for y in 0..side {
        for x in 0..side {
            rgba.extend([90, 60, 30, if inside(x, y) { 255 } else { 0 }]);
        }
    }
    Shape::from_rgba(&rgba, (side as u32, side as u32)).unwrap()
}

fn within(x: usize, y: usize, left: usize, top: usize, right: usize, bottom: usize) -> bool {
    (left..right).contains(&x) && (top..bottom).contains(&y)
}

#[test]
fn the_critic_has_a_name_a_version_and_a_height_shapes_are_brought_to() {
    assert_eq!((CAST, CAST_VERSION, CAST_HEIGHT), ("cast", 1, 64));
}

#[test]
fn the_same_shape_overlaps_itself_wherever_and_however_large_it_is_drawn() {
    // 4 by 8 near one corner of a small picture, and 8 by 16 in the middle of a larger one.
    let small = drawn(16, |x, y| within(x, y, 2, 2, 6, 10));
    let large = drawn(32, |x, y| within(x, y, 12, 10, 20, 26));
    assert_eq!(small.overlap(&large), Some(1.0));
    assert_eq!(large.overlap(&small), Some(1.0));
    assert_eq!(small.overlap(&small), Some(1.0));
}

#[test]
fn overlap_is_what_two_shapes_share_over_what_either_covers() {
    // A square, and the same square with its top right quarter gone: three quarters shared.
    let square = drawn(16, |x, y| within(x, y, 4, 4, 12, 12));
    let notched = drawn(16, |x, y| {
        within(x, y, 4, 4, 12, 12) && !within(x, y, 8, 4, 12, 8)
    });
    assert_eq!(square.overlap(&notched), Some(0.75));
    assert_eq!(notched.overlap(&square), Some(0.75));
    // A post 2 wide and 16 tall, and a plank 16 wide and 2 tall. Brought to one height the
    // post is 8 wide and the plank 512, and the post sits in the plank's middle: 8 of 512.
    let post = drawn(16, |x, y| within(x, y, 7, 0, 9, 16));
    let plank = drawn(16, |x, y| within(x, y, 0, 7, 16, 9));
    assert_eq!(post.overlap(&plank), Some(8.0 / 512.0));
}

#[test]
fn shapes_are_compared_standing_on_one_line() {
    // Two shapes that differ only at the top: a block, and a block with a narrower head. Their
    // feet meet whatever their heights were.
    let block = drawn(16, |x, y| within(x, y, 4, 8, 12, 16));
    let headed = drawn(32, |x, y| {
        within(x, y, 8, 8, 24, 24) && !(y < 16 && !(12..20).contains(&x))
    });
    // The headed shape is the block with the two top corners (each a quarter wide, half tall)
    // taken off: three quarters of the block.
    assert_eq!(block.overlap(&headed), Some(0.75));
}

#[test]
fn an_empty_shape_overlaps_nothing() {
    let empty = drawn(16, |_, _| false);
    let block = drawn(16, |x, y| within(x, y, 4, 4, 12, 12));
    assert_eq!(empty.overlap(&block), None);
    assert_eq!(block.overlap(&empty), None);
    assert!(block.is_cut_out());
    assert!(!empty.is_cut_out(), "nothing is in it");
    assert!(!drawn(16, |_, _| true).is_cut_out(), "nothing was cut out");
}

fn said(bible: &Bible, shape: &Shape, cast: &[(&str, &Shape)]) -> Vec<(Outcome, String)> {
    cast_report(bible, &Target::default(), shape, cast)
        .unwrap()
        .report
        .findings
        .into_iter()
        .map(|f| (f.outcome, f.message))
        .collect()
}

#[test]
fn the_nearest_of_the_cast_is_the_one_a_shape_overlaps_most() {
    let square = drawn(16, |x, y| within(x, y, 4, 4, 12, 12));
    let notched = drawn(16, |x, y| {
        within(x, y, 4, 4, 12, 12) && !within(x, y, 8, 4, 12, 8)
    });
    let post = drawn(16, |x, y| within(x, y, 7, 0, 9, 16));
    let cast = [("post-1.png", &post), ("notched-1.png", &notched)];
    let none = bible("");
    let reading = cast_report(&none, &Target::default(), &square, &cast).unwrap();
    assert_eq!(reading.nearest, Some(("notched-1.png".to_owned(), 0.75)));
    assert_eq!(reading.measures(), [("overlap", 0.75)]);
    assert!(reading.report.findings.is_empty(), "no rule, nothing said");
    assert_eq!(reading.outcome(), CriticOutcome::Pass);

    // With nobody to compare with, or nothing to compare, there is no measure.
    let alone = cast_report(&none, &Target::default(), &square, &[]).unwrap();
    assert_eq!(alone.nearest, None);
    assert!(alone.measures().is_empty());
    let empty = drawn(16, |_, _| false);
    let nothing = cast_report(&none, &Target::default(), &empty, &cast).unwrap();
    assert_eq!(nothing.nearest, None);
}

#[test]
fn the_overlap_rule_fails_only_when_approved_and_reports_while_pending() {
    let square = drawn(16, |x, y| within(x, y, 4, 4, 12, 12));
    let notched = drawn(16, |x, y| {
        within(x, y, 4, 4, 12, 12) && !within(x, y, 8, 4, 12, 8)
    });
    let cast = [("notched-1.png", &notched)];
    let rule = |status: &str, most: f64, tolerance: f64| {
        let cite = if status == "approved" {
            format!(", {DECIDED}")
        } else {
            String::new()
        };
        bible(&format!(
            "[characters]\nsilhouette_overlap = {{ value = {most:?}, tolerance = {tolerance:?}, status = \"{status}\", check = \"geometry\"{cite} }}\n"
        ))
    };
    let over = "the shape overlaps `notched-1.png` by 0.750, above `characters.silhouette_overlap`, 0.600 (tolerance 0.100)";
    assert_eq!(
        said(&rule("approved", 0.6, 0.1), &square, &cast),
        [(Outcome::Fail, over.to_owned())]
    );
    assert_eq!(
        said(&rule("proposed", 0.6, 0.1), &square, &cast),
        [(Outcome::Report, over.to_owned())]
    );
    // Within the rule and its tolerance.
    assert!(said(&rule("approved", 0.7, 0.05), &square, &cast).is_empty());
    let failed = cast_report(
        &rule("approved", 0.6, 0.1),
        &Target::default(),
        &square,
        &cast,
    )
    .unwrap();
    assert_eq!(failed.outcome(), CriticOutcome::Fail);
    assert_eq!(
        failed.finding_lines(),
        [format!("fail characters.silhouette_overlap: {over}")]
    );

    let pending = bible(
        "[characters]\nsilhouette_overlap = { status = \"pending\", check = \"geometry\" }\n",
    );
    assert_eq!(
        said(&pending, &square, &cast),
        [(
            Outcome::Report,
            "`characters.silhouette_overlap` is pending: this shape overlaps `notched-1.png` most, by 0.750"
                .to_owned()
        )]
    );
    assert_eq!(
        said(&pending, &square, &[]),
        [(
            Outcome::Report,
            "`characters.silhouette_overlap` is pending, and wasn't measured: there is no other kept cut-out to compare with"
                .to_owned()
        )]
    );
    // A rule with a value and nobody to compare with has nothing to say.
    assert!(said(&rule("approved", 0.6, 0.1), &square, &[]).is_empty());
}
