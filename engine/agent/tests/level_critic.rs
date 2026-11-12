//! M15 wave 2, the level critic (`DECISIONS.md`: 2026-11-10, "Track G wave 2, M15 the asset
//! pipeline", Q22, audio with a level critic; 2026-11-11, "Track G, M15 figure-ground,
//! exemplars, the style critic and audio", loudness in LUFS plus true peak). Every sound here is
//! made in the test.

use engine_agent::bible::{Bible, Field, Value};
use engine_agent::check::Outcome;
use engine_agent::critic::{LEVEL, LEVEL_VERSION, level_report};
use engine_agent::layers::Target;
use engine_agent::provenance::CriticOutcome;
use engine_audio_decode::wav::Sound;
use engine_core::math::{pow, sin};

const HEAD: &str = "format = 1\nname = \"test\"\nstyles = [\"hand_painted\"]\n";
const DECIDED: &str = "decided = \"2026-11-11\", decision = \"A test decision\"";

fn bible(body: &str) -> Bible {
    match Bible::parse(&format!("{HEAD}{body}")) {
        Ok(bible) => bible,
        Err(e) => panic!("{e}\n{body}"),
    }
}

/// Two seconds of a stereo 1 kHz sine with a peak of `db` dBFS at 48 kHz.
fn tone(db: f64) -> Sound {
    let level = pow(10.0, db / 20.0);
    let one: Vec<f64> = (0..96_000)
        .map(|n| level * sin(std::f64::consts::TAU * 1000.0 * f64::from(n) / 48_000.0))
        .collect();
    Sound::new(48_000, vec![one.clone(), one]).unwrap()
}

fn said(bible: &Bible, sound: &Sound) -> Vec<(Outcome, String)> {
    level_report(bible, &Target::default(), sound)
        .unwrap()
        .report
        .findings
        .into_iter()
        .map(|f| (f.outcome, f.message))
        .collect()
}

#[test]
fn the_critic_has_a_name_and_a_version() {
    assert_eq!((LEVEL, LEVEL_VERSION), ("level", 1));
}

#[test]
fn the_level_rules_read_from_the_bibles_sound_domain() {
    let read = bible(
        "[sound]\nloudness = { value = [-24.0, -16.0], tolerance = 1.0, status = \"proposed\", check = \"sound\" }\nmax_true_peak = { value = -1.0, status = \"pending\", check = \"sound\" }\n[classes.sfx]\nstyle = \"hand_painted\"\n[classes.sfx.sound]\nloudness = { value = [-20.0, -12.0], status = \"proposed\", check = \"sound\" }\n",
    );
    assert_eq!(
        read.rule(Field::Loudness).unwrap().value,
        Some(Value::Range(-24.0, -16.0))
    );
    assert_eq!(
        read.rule(Field::MaxTruePeak).unwrap().value,
        Some(Value::Number(-1.0))
    );
    assert_eq!(Field::Loudness.path(), "sound.loudness");
    assert_eq!(Field::MaxTruePeak.path(), "sound.max_true_peak");
    // A class may set its own.
    let sfx = read
        .resolve(
            Field::Loudness,
            &Target {
                class: Some("sfx"),
                ..Target::default()
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(sfx.rule.value, Some(Value::Range(-20.0, -12.0)));
    // The quieter end comes first.
    assert!(Bible::parse(&format!(
        "{HEAD}[sound]\nloudness = {{ value = [-16.0, -24.0], status = \"proposed\", check = \"sound\" }}\n"
    ))
    .is_err());
}

#[test]
fn a_sound_is_measured_for_loudness_true_peak_and_length() {
    let reading = level_report(&bible(""), &Target::default(), &tone(-23.0)).unwrap();
    assert!((reading.loudness.unwrap() + 23.0).abs() < 0.05);
    assert!((reading.true_peak.unwrap() + 23.0).abs() < 0.05);
    assert_eq!(reading.seconds, 2.0);
    let keys: Vec<&str> = reading.measures().iter().map(|(key, _)| *key).collect();
    assert_eq!(keys, ["loudness", "true_peak", "seconds"]);
    assert!(reading.report.findings.is_empty(), "no rule, nothing said");
    assert_eq!(reading.outcome(), CriticOutcome::Pass);
}

#[test]
fn pending_rules_report_what_the_sound_measures() {
    let pending = bible(
        "[sound]\nloudness = { status = \"pending\", check = \"sound\" }\nmax_true_peak = { status = \"pending\", check = \"sound\" }\n",
    );
    assert_eq!(
        said(&pending, &tone(-23.0)),
        [
            (
                Outcome::Report,
                "`sound.loudness` is pending: this sound measures -23.0 LUFS".to_owned()
            ),
            (
                Outcome::Report,
                "`sound.max_true_peak` is pending: this sound peaks at -23.0 dB TP".to_owned()
            ),
        ]
    );
}

#[test]
fn only_an_approved_rule_fails_a_sound() {
    let rules = |status: &str| {
        let cite = if status == "approved" {
            format!(", {DECIDED}")
        } else {
            String::new()
        };
        bible(&format!(
            "[sound]\nloudness = {{ value = [-20.0, -14.0], tolerance = 1.0, status = \"{status}\", check = \"sound\"{cite} }}\nmax_true_peak = {{ value = -30.0, status = \"{status}\", check = \"sound\"{cite} }}\n"
        ))
    };
    let quiet = "loudness is -23.0 LUFS, below `sound.loudness`, -20.0 to -14.0 (tolerance 1.000)";
    let peaky = "true peak reaches -23.0 dB TP, above `sound.max_true_peak`, -30.0";
    assert_eq!(
        said(&rules("approved"), &tone(-23.0)),
        [
            (Outcome::Fail, quiet.to_owned()),
            (Outcome::Fail, peaky.to_owned())
        ]
    );
    assert_eq!(
        said(&rules("proposed"), &tone(-23.0)),
        [
            (Outcome::Report, quiet.to_owned()),
            (Outcome::Report, peaky.to_owned())
        ]
    );
    // Too loud is the other end.
    let loud = said(&rules("approved"), &tone(-6.0));
    assert_eq!(
        loud[0].1,
        "loudness is -6.0 LUFS, above `sound.loudness`, -20.0 to -14.0 (tolerance 1.000)"
    );
    // Within the range widened by its tolerance, and under the peak: nothing.
    let fits = bible(&format!(
        "[sound]\nloudness = {{ value = [-22.5, -14.0], tolerance = 1.0, status = \"approved\", check = \"sound\", {DECIDED} }}\nmax_true_peak = {{ value = -20.0, status = \"approved\", check = \"sound\", {DECIDED} }}\n"
    ));
    assert!(said(&fits, &tone(-23.0)).is_empty());
    let failed = level_report(&rules("approved"), &Target::default(), &tone(-23.0)).unwrap();
    assert_eq!(failed.outcome(), CriticOutcome::Fail);
    assert_eq!(
        failed.finding_lines()[0],
        format!("fail sound.loudness: {quiet}")
    );
}

#[test]
fn a_silent_sound_is_not_measured_and_says_so() {
    let silent = Sound::new(48_000, vec![vec![0.0; 48_000]]).unwrap();
    let pending = bible(
        "[sound]\nloudness = { status = \"pending\", check = \"sound\" }\nmax_true_peak = { status = \"pending\", check = \"sound\" }\n",
    );
    let reading = level_report(&pending, &Target::default(), &silent).unwrap();
    assert_eq!((reading.loudness, reading.true_peak), (None, None));
    assert_eq!(reading.measures(), [("seconds", 1.0)]);
    let messages: Vec<&str> = reading
        .report
        .findings
        .iter()
        .map(|f| f.message.as_str())
        .collect();
    assert_eq!(
        messages,
        [
            "`sound.loudness` is pending, and wasn't measured: the sound is silent",
            "`sound.max_true_peak` is pending, and wasn't measured: the sound is silent",
        ]
    );
}
