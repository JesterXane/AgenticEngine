//! M15 wave 2, the calibration report's arithmetic (`DECISIONS.md`: 2026-11-10, "Track G wave 2,
//! M15 the asset pipeline", Q29, thresholds by envelope, written as `proposed` rules;
//! 2026-11-11, "Track G, M15 the calibration report", per asset class, the tool rewrites the
//! rule lines). Every sample here is made up.

use engine_agent::bible::{Bible, Field, Status, Value};
use engine_agent::calibrate::{Proposal, Sample, envelope, write_class_rules};
use engine_agent::layers::{Layer, Target};

fn sample(name: &str, size: Option<(u32, u32)>, measures: &[(&str, f64)]) -> Sample {
    Sample {
        name: name.to_owned(),
        class: "animal".to_owned(),
        size,
        measures: measures
            .iter()
            .map(|(key, value)| ((*key).to_owned(), *value))
            .collect(),
    }
}

/// Two cut-outs and an opaque picture.
fn three() -> Vec<Sample> {
    vec![
        sample(
            "deer-1.png",
            Some((1024, 1024)),
            &[
                ("lightness_low", 0.0581),
                ("lightness_high", 0.9651),
                ("chroma_high", 0.1325),
                ("pure_black", 0.0),
                ("pure_white", 0.0),
                ("fill", 0.37),
                ("feet_line", 982.0),
                ("overlap", 0.21),
            ],
        ),
        sample(
            "deer-2.png",
            Some((1024, 1024)),
            &[
                ("lightness_low", 0.1888),
                ("lightness_high", 0.9999),
                ("chroma_high", 0.1931),
                ("pure_black", 0.00617),
                ("pure_white", 0.0),
                ("fill", 0.41),
                ("feet_line", 925.0),
                ("overlap", 0.27),
            ],
        ),
        sample(
            "deer-3.png",
            Some((1024, 1024)),
            &[
                ("lightness_low", 0.4291),
                ("lightness_high", 0.985),
                ("chroma_high", 0.0951),
                ("pure_black", 0.0001),
                ("pure_white", 0.0),
            ],
        ),
    ]
}

fn of(proposals: &[Proposal], field: Field) -> &Proposal {
    proposals
        .iter()
        .find(|p| p.field == field)
        .unwrap_or_else(|| panic!("no proposal for {}", field.path()))
}

#[test]
fn the_envelope_is_the_widest_the_approved_images_measured_rounded_outward() {
    let samples = three();
    let all: Vec<&Sample> = samples.iter().collect();
    let proposals = envelope(&all);
    let fields: Vec<Field> = proposals.iter().map(|p| p.field).collect();
    assert_eq!(
        fields,
        [
            Field::LightnessRange,
            Field::MaxChroma,
            Field::NoPureBlack,
            Field::NoPureWhite,
            Field::Canvas,
            Field::FeetLine,
            Field::SilhouetteFill,
            Field::SilhouetteOverlap,
        ]
    );
    let lightness = of(&proposals, Field::LightnessRange);
    assert_eq!(lightness.value, Value::Range(0.058, 1.0));
    assert_eq!((lightness.tolerance, lightness.from), (None, 3));
    assert_eq!(of(&proposals, Field::MaxChroma).value, Value::Number(0.194));
    // Pure black: the rule stays "none", with the largest share seen as what it allows.
    let black = of(&proposals, Field::NoPureBlack);
    assert_eq!(
        (black.value.clone(), black.tolerance),
        (Value::Flag(true), Some(0.0062))
    );
    let white = of(&proposals, Field::NoPureWhite);
    assert_eq!(
        (white.value.clone(), white.tolerance),
        (Value::Flag(true), None)
    );
    assert_eq!(of(&proposals, Field::Canvas).value, Value::Size(1024, 1024));
    // The feet line is the middle of where the shapes stood, give or take half the spread.
    let feet = of(&proposals, Field::FeetLine);
    assert_eq!(
        (feet.value.clone(), feet.tolerance, feet.from),
        (Value::Count(954), Some(29.0), 2)
    );
    assert_eq!(
        of(&proposals, Field::SilhouetteFill).value,
        Value::Range(0.37, 0.41)
    );
    assert_eq!(
        of(&proposals, Field::SilhouetteOverlap).value,
        Value::Number(0.27)
    );
    assert_eq!(of(&proposals, Field::SilhouetteOverlap).from, 2);
}

#[test]
fn every_sample_it_was_made_from_is_inside_an_envelope() {
    let samples = three();
    let all: Vec<&Sample> = samples.iter().collect();
    for proposal in envelope(&all) {
        for sample in &samples {
            let inside = proposal.admits(sample);
            assert_ne!(
                inside,
                Some(false),
                "{} and {}",
                proposal.field.path(),
                sample.name
            );
        }
    }
}

#[test]
fn a_sample_outside_an_envelope_is_told_apart() {
    let samples = three();
    let all: Vec<&Sample> = samples.iter().collect();
    let proposals = envelope(&all);
    let odd = sample(
        "odd.png",
        Some((512, 512)),
        &[
            ("lightness_low", 0.01),
            ("lightness_high", 0.9),
            ("chroma_high", 0.25),
            ("pure_black", 0.02),
            ("pure_white", 0.0),
            ("fill", 0.6),
            ("feet_line", 1024.0),
            ("overlap", 0.5),
        ],
    );
    let outside: Vec<Field> = proposals
        .iter()
        .filter(|p| p.admits(&odd) == Some(false))
        .map(|p| p.field)
        .collect();
    assert_eq!(
        outside,
        [
            Field::LightnessRange,
            Field::MaxChroma,
            Field::NoPureBlack,
            Field::Canvas,
            Field::FeetLine,
            Field::SilhouetteFill,
            Field::SilhouetteOverlap,
        ]
    );
    assert_eq!(of(&proposals, Field::NoPureWhite).admits(&odd), Some(true));
    // A sample that was never measured for a rule is neither in nor out.
    let bare = sample("bare.png", None, &[]);
    assert!(proposals.iter().all(|p| p.admits(&bare).is_none()));
}

#[test]
fn nothing_is_proposed_from_nothing_and_no_canvas_from_mixed_sizes() {
    assert!(envelope(&[]).is_empty());
    let mut samples = three();
    samples[2].size = Some((1344, 768));
    let all: Vec<&Sample> = samples.iter().collect();
    assert!(envelope(&all).iter().all(|p| p.field != Field::Canvas));
}

#[test]
fn a_proposal_reads_in_words_and_as_a_rule_line() {
    let samples = three();
    let all: Vec<&Sample> = samples.iter().collect();
    let proposals = envelope(&all);
    let says = |field: Field| of(&proposals, field).says();
    assert_eq!(says(Field::LightnessRange), "0.058 to 1.000");
    assert_eq!(says(Field::MaxChroma), "0.194");
    assert_eq!(
        says(Field::NoPureBlack),
        "none, but for up to 0.62% of the image"
    );
    assert_eq!(says(Field::NoPureWhite), "none");
    assert_eq!(says(Field::Canvas), "1024 by 1024");
    assert_eq!(says(Field::FeetLine), "954 pixels down, give or take 29");
    assert_eq!(says(Field::SilhouetteFill), "0.370 to 0.410");

    let why = "The envelope of 3 kept masters of class `animal`, 2026-11-11 (asset-calibrate).";
    let line = |field: Field| of(&proposals, field).line(why);
    assert_eq!(
        line(Field::LightnessRange),
        format!(
            "lightness_range = {{ value = [0.058, 1.0], status = \"proposed\", check = \"pixel\", rationale = \"{why}\" }}"
        )
    );
    assert_eq!(
        line(Field::NoPureBlack),
        format!(
            "no_pure_black = {{ value = true, tolerance = 0.0062, status = \"proposed\", check = \"pixel\", rationale = \"{why}\" }}"
        )
    );
    assert_eq!(
        line(Field::NoPureWhite),
        format!(
            "no_pure_white = {{ value = true, status = \"proposed\", check = \"pixel\", rationale = \"{why}\" }}"
        )
    );
    assert_eq!(
        line(Field::Canvas),
        format!(
            "canvas = {{ value = [1024, 1024], status = \"proposed\", check = \"exact\", rationale = \"{why}\" }}"
        )
    );
    assert_eq!(
        line(Field::FeetLine),
        format!(
            "feet_line = {{ value = 954, tolerance = 29.0, status = \"proposed\", check = \"geometry\", rationale = \"{why}\" }}"
        )
    );
}

const BIBLE: &str = "format = 1\nname = \"test\"\nstyles = [\"hand_painted\"]\n\n[palette]\nmax_chroma = { status = \"pending\", check = \"pixel\" }\n\n[classes.animal]\nstyle = \"hand_painted\"\n\n[classes.prop]\nstyle = \"hand_painted\"\n";

fn lines(samples: &[Sample], fields: &[Field]) -> Vec<(Field, String)> {
    let all: Vec<&Sample> = samples.iter().collect();
    envelope(&all)
        .into_iter()
        .filter(|p| fields.contains(&p.field))
        .map(|p| (p.field, p.line("A test.")))
        .collect()
}

fn class_rule(text: &str, class: &str, field: Field) -> (Option<Value>, Status, bool) {
    let bible = Bible::parse(text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    let found = bible
        .resolve(
            field,
            &Target {
                class: Some(class),
                ..Target::default()
            },
        )
        .unwrap()
        .expect("a rule");
    (
        found.rule.value.clone(),
        found.rule.record.status,
        matches!(found.layer, Layer::Class(_)),
    )
}

#[test]
fn a_classes_proposals_are_written_into_the_bible_as_proposed_rules() {
    let rules = lines(
        &three(),
        &[Field::MaxChroma, Field::Canvas, Field::FeetLine],
    );
    let (text, notes) = write_class_rules(BIBLE, "animal", &rules).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    // What was there is still there, to the byte, and the new tables follow it.
    assert!(text.starts_with(BIBLE), "{text}");
    assert!(text.contains(
        "\n[classes.animal.palette]\nmax_chroma = { value = 0.194, status = \"proposed\""
    ));
    assert!(text.contains(
        "\n[classes.animal.characters]\ncanvas = { value = [1024, 1024], status = \"proposed\""
    ));
    assert_eq!(
        class_rule(&text, "animal", Field::MaxChroma),
        (Some(Value::Number(0.194)), Status::Proposed, true)
    );
    assert_eq!(
        class_rule(&text, "animal", Field::FeetLine),
        (Some(Value::Count(954)), Status::Proposed, true)
    );
    // The other class still has only the game-wide rule.
    assert_eq!(
        class_rule(&text, "prop", Field::MaxChroma),
        (None, Status::Pending, false)
    );
    // A class the bible doesn't have is refused.
    assert!(write_class_rules(BIBLE, "fish", &rules).is_err());
}

#[test]
fn a_rerun_replaces_its_own_lines_and_leaves_an_approved_rule_alone() {
    let first = lines(&three(), &[Field::MaxChroma, Field::LightnessRange]);
    let (text, _) = write_class_rules(BIBLE, "animal", &first).unwrap();
    // The owner approves the chroma rule by hand.
    let approved = text.replace(
        "max_chroma = { value = 0.194, status = \"proposed\", check = \"pixel\", rationale = \"A test.\" }",
        "max_chroma = { value = 0.2, status = \"approved\", check = \"pixel\", decided = \"2026-11-11\", decision = \"A test decision\" }",
    );
    assert_ne!(approved, text);
    // More masters arrive and widen everything.
    let mut more = three();
    more[0].measures[0].1 = 0.02;
    more[0].measures[2].1 = 0.3;
    let second = lines(
        &more,
        &[Field::MaxChroma, Field::LightnessRange, Field::NoPureBlack],
    );
    let (text, notes) = write_class_rules(&approved, "animal", &second).unwrap();
    assert_eq!(
        notes,
        ["`classes.animal.palette.max_chroma` is approved, so it was left as it is"]
    );
    assert_eq!(
        class_rule(&text, "animal", Field::MaxChroma),
        (Some(Value::Number(0.2)), Status::Approved, true)
    );
    assert_eq!(
        class_rule(&text, "animal", Field::LightnessRange),
        (Some(Value::Range(0.02, 1.0)), Status::Proposed, true)
    );
    assert_eq!(
        text.matches("lightness_range = ").count(),
        1,
        "replaced, not added again"
    );
    assert_eq!(text.matches("[classes.animal.palette]").count(), 1);
    // The new rule joins the class's table.
    assert_eq!(
        class_rule(&text, "animal", Field::NoPureBlack).1,
        Status::Proposed
    );
    let table = text.split("[classes.animal.palette]").nth(1).unwrap();
    assert!(table.contains("no_pure_black = "), "{text}");
}

#[test]
fn a_bibles_line_endings_are_kept() {
    let windows = BIBLE.replace('\n', "\r\n");
    let rules = lines(&three(), &[Field::MaxChroma]);
    let (text, _) = write_class_rules(&windows, "animal", &rules).unwrap();
    assert!(text.starts_with(&windows));
    assert!(
        !text.replace("\r\n", "").contains('\n'),
        "every line ends the same way"
    );
    assert!(Bible::parse(&text).is_ok());
}

#[test]
fn figure_ground_is_proposed_as_the_least_any_kept_sprite_stood_from_its_backdrop() {
    let samples = [
        sample("deer-1.png", None, &[("difference", 0.2104)]),
        sample("deer-2.png", None, &[("difference", 0.1537)]),
        sample(
            "woods-1.png",
            None,
            &[("lightness_low", 0.2), ("lightness_high", 0.9)],
        ),
    ];
    let all: Vec<&Sample> = samples.iter().collect();
    let proposals = envelope(&all);
    let ground = of(&proposals, Field::FigureGround);
    // Rounded down: the nearest kept sprite must still be inside it.
    assert_eq!(
        (ground.value.clone(), ground.from),
        (Value::Number(0.153), 2)
    );
    assert_eq!(ground.says(), "at least 0.153 apart");
    assert_eq!(
        ground.line("A test."),
        "figure_ground = { value = 0.153, status = \"proposed\", check = \"pixel\", rationale = \"A test.\" }"
    );
    assert_eq!(ground.admits(&samples[0]), Some(true));
    assert_eq!(ground.admits(&samples[1]), Some(true));
    assert_eq!(
        ground.admits(&samples[2]),
        None,
        "a backdrop has no backdrop"
    );
    let near = sample("fawn-1.png", None, &[("difference", 0.05)]);
    assert_eq!(ground.admits(&near), Some(false));
}

#[test]
fn the_level_rules_are_proposed_from_the_kept_sounds() {
    let samples = [
        sample(
            "chime-1.wav",
            None,
            &[("loudness", -22.96), ("true_peak", -3.42)],
        ),
        sample(
            "thud-1.wav",
            None,
            &[("loudness", -17.31), ("true_peak", -1.08)],
        ),
    ];
    let all: Vec<&Sample> = samples.iter().collect();
    let proposals = envelope(&all);
    let fields: Vec<Field> = proposals.iter().map(|p| p.field).collect();
    assert_eq!(fields, [Field::Loudness, Field::MaxTruePeak]);
    // To one decimal, outward: quieter than the quietest, louder than the loudest.
    let loudness = of(&proposals, Field::Loudness);
    assert_eq!(loudness.value, Value::Range(-23.0, -17.3));
    assert_eq!(loudness.says(), "-23.0 to -17.3 LUFS");
    assert_eq!(
        loudness.line("A test."),
        "loudness = { value = [-23.0, -17.3], status = \"proposed\", check = \"sound\", rationale = \"A test.\" }"
    );
    let peak = of(&proposals, Field::MaxTruePeak);
    assert_eq!(peak.value, Value::Number(-1.0));
    assert_eq!(peak.says(), "at most -1.0 dB TP");
    for sample in &samples {
        assert_eq!(loudness.admits(sample), Some(true));
        assert_eq!(peak.admits(sample), Some(true));
    }
    let hot = sample(
        "bang-1.wav",
        None,
        &[("loudness", -9.0), ("true_peak", 0.4)],
    );
    assert_eq!(
        (loudness.admits(&hot), peak.admits(&hot)),
        (Some(false), Some(false))
    );
}
