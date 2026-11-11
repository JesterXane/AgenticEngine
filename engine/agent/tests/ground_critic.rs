//! M15 wave 2, the figure-ground rule (`DECISIONS.md`: 2026-11-10, "Track G wave 2, M15 the asset
//! pipeline", Q26, the least OKLab lightness difference between an asset's shape and its
//! place's backdrop; 2026-11-11, "Track G, M15 figure-ground, exemplars, the style critic and
//! audio", each place names its backdrop by recipe, the rule is `figure_ground`, whole sprite
//! against whole backdrop). Every picture here is made up.

use engine_agent::bible::{Bible, Field, Srgb8, Value};
use engine_agent::check::Outcome;
use engine_agent::color::Oklab;
use engine_agent::critic::{GROUND, GROUND_VERSION, ground_report, mean_lightness};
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

/// RGBA bytes from runs of `(grey level, alpha, how many pixels)`.
fn picture(runs: &[(u8, u8, usize)]) -> Vec<u8> {
    let mut rgba = Vec::new();
    for &(grey, alpha, count) in runs {
        for _ in 0..count {
            rgba.extend([grey, grey, grey, alpha]);
        }
    }
    rgba
}

fn lightness(grey: u8) -> f64 {
    Oklab::from_srgb8(Srgb8 {
        r: grey,
        g: grey,
        b: grey,
    })
    .l
}

fn close(got: f64, want: f64) {
    assert!((got - want).abs() < 1e-12, "got {got}, want {want}");
}

#[test]
fn the_critic_has_a_name_and_a_version() {
    assert_eq!((GROUND, GROUND_VERSION), ("ground", 1));
}

#[test]
fn a_places_backdrop_and_the_rule_read_from_the_bible() {
    let read = bible(
        "[palette]\nfigure_ground = { value = 0.15, tolerance = 0.02, status = \"proposed\", check = \"pixel\" }\n[places.woods]\nbackdrop = \"autumn-woods\"\n[places.house]\nscript = { status = \"pending\", check = \"pixel\" }\n",
    );
    assert_eq!(
        read.place("woods").unwrap().backdrop.as_deref(),
        Some("autumn-woods")
    );
    assert_eq!(read.place("house").unwrap().backdrop, None);
    let rule = read.rule(Field::FigureGround).unwrap();
    assert_eq!(rule.value, Some(Value::Number(0.15)));
    assert_eq!(Field::FigureGround.path(), "palette.figure_ground");
    // It is a difference in lightness, so from 0 to 1.
    assert!(Bible::parse(&format!(
        "{HEAD}[palette]\nfigure_ground = {{ value = 1.5, status = \"proposed\", check = \"pixel\" }}\n"
    ))
    .is_err());
    // A backdrop is named as a recipe is.
    assert!(
        Bible::parse(&format!(
            "{HEAD}[places.woods]\nbackdrop = \"Autumn Woods\"\n"
        ))
        .is_err()
    );
}

#[test]
fn mean_lightness_weighs_each_pixel_by_its_alpha() {
    // One opaque dark pixel and one half-clear light one: the light one counts half.
    let rgba = picture(&[(40, 255, 1), (200, 128, 1), (255, 0, 5)]);
    let want = (lightness(40) * 255.0 + lightness(200) * 128.0) / (255.0 + 128.0);
    close(mean_lightness(&rgba).unwrap().unwrap(), want);
    // One flat colour is its own mean, and nothing visible has none.
    close(
        mean_lightness(&picture(&[(90, 255, 7)])).unwrap().unwrap(),
        lightness(90),
    );
    assert_eq!(mean_lightness(&picture(&[(90, 0, 7)])).unwrap(), None);
    assert!(mean_lightness(&[1, 2, 3]).is_err());
}

fn said(bible: &Bible, figure: &[u8], grounds: &[(&str, f64)]) -> Vec<(Outcome, String)> {
    ground_report(bible, &Target::default(), figure, grounds)
        .unwrap()
        .report
        .findings
        .into_iter()
        .map(|f| (f.outcome, f.message))
        .collect()
}

#[test]
fn a_figure_is_measured_against_the_backdrop_it_is_nearest_in_lightness() {
    let figure = picture(&[(120, 255, 10), (0, 0, 30)]);
    let (dark, light) = (lightness(60), lightness(150));
    let none = bible("");
    let reading = ground_report(
        &none,
        &Target::default(),
        &figure,
        &[("woods-1.png", dark), ("woods-2.png", light)],
    )
    .unwrap();
    close(reading.figure.unwrap(), lightness(120));
    // 120 is nearer 150 than 60: the least difference is the one that matters.
    let (name, ground, difference) = reading.nearest.clone().unwrap();
    assert_eq!(name, "woods-2.png");
    close(ground, light);
    close(difference, light - lightness(120));
    let keys: Vec<&str> = reading.measures().iter().map(|(key, _)| *key).collect();
    assert_eq!(keys, ["figure", "ground", "difference"]);
    assert!(reading.report.findings.is_empty(), "no rule, nothing said");
    assert_eq!(reading.outcome(), CriticOutcome::Pass);
    // With no backdrop there is the figure's own lightness and nothing to compare.
    let alone = ground_report(&none, &Target::default(), &figure, &[]).unwrap();
    assert_eq!(alone.nearest, None);
    assert_eq!(alone.measures().len(), 1);
}

#[test]
fn the_rule_fails_a_figure_too_near_its_backdrop_only_when_approved() {
    let figure = picture(&[(120, 255, 10)]);
    let ground = [("woods-1.png", lightness(130))];
    let difference = lightness(130) - lightness(120);
    let rule = |status: &str, least: f64, tolerance: f64| {
        let cite = if status == "approved" {
            format!(", {DECIDED}")
        } else {
            String::new()
        };
        bible(&format!(
            "[palette]\nfigure_ground = {{ value = {least:?}, tolerance = {tolerance:?}, status = \"{status}\", check = \"pixel\"{cite} }}\n"
        ))
    };
    let near = format!(
        "the shape's average lightness, {:.3}, is {difference:.3} from its backdrop `woods-1.png`, {:.3}: under `palette.figure_ground`, 0.150 (tolerance 0.010)",
        lightness(120),
        lightness(130)
    );
    assert_eq!(
        said(&rule("approved", 0.15, 0.01), &figure, &ground),
        [(Outcome::Fail, near.clone())]
    );
    assert_eq!(
        said(&rule("proposed", 0.15, 0.01), &figure, &ground),
        [(Outcome::Report, near)]
    );
    // Far enough apart, or within the tolerance of it.
    assert!(said(&rule("approved", 0.02, 0.0), &figure, &ground).is_empty());
    assert!(
        said(
            &rule("approved", difference + 0.005, 0.01),
            &figure,
            &ground
        )
        .is_empty()
    );
}

#[test]
fn a_pending_rule_reports_the_measure_or_why_there_is_none() {
    let figure = picture(&[(120, 255, 10)]);
    let pending = bible("[palette]\nfigure_ground = { status = \"pending\", check = \"pixel\" }\n");
    let difference = lightness(130) - lightness(120);
    assert_eq!(
        said(&pending, &figure, &[("woods-1.png", lightness(130))]),
        [(
            Outcome::Report,
            format!(
                "`palette.figure_ground` is pending: this shape's average lightness is {difference:.3} from its backdrop `woods-1.png`"
            )
        )]
    );
    assert_eq!(
        said(&pending, &figure, &[]),
        [(
            Outcome::Report,
            "`palette.figure_ground` is pending, and wasn't measured: there is no kept backdrop of this asset's place to compare with"
                .to_owned()
        )]
    );
    // A rule with a value and no backdrop says the same, without failing.
    let set = bible(&format!(
        "[palette]\nfigure_ground = {{ value = 0.15, status = \"approved\", check = \"pixel\", {DECIDED} }}\n"
    ));
    assert_eq!(
        said(&set, &figure, &[]),
        [(
            Outcome::Report,
            "`palette.figure_ground` wasn't measured: there is no kept backdrop of this asset's place to compare with"
                .to_owned()
        )]
    );
}
