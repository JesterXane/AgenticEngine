//! Step 1 of `docs/design/g-style-bible.md`: the bible's types. Domains (M15-Q1 C), the rule
//! record (Q2 C) and sRGB hex colours (Q6). A bible is only built by reading its file, so the
//! domain tests go through `Bible::parse`.

use engine_agent::bible::{
    Bible, Check, Date, Domain, Field, Kind, Metric, Srgb8, Status, Style, Term, TextKind, Value,
};

const HEAD: &str = "format = 1\nname = \"test\"\nstyles = [\"vector\"]\n";

/// `body` after a valid header of three lines, so body line 1 is file line 4.
fn load(body: &str) -> Result<Bible, engine_agent::Error> {
    Bible::parse(&format!("{HEAD}{body}"))
}

fn error(body: &str) -> engine_agent::Error {
    match load(body) {
        Ok(_) => panic!("expected an error for:\n{body}"),
        Err(e) => e,
    }
}

#[test]
fn hex_colours_parse_in_either_case_and_print_lowercase() {
    let c = Srgb8::from_hex("#7A3b2a").unwrap();
    assert_eq!(
        c,
        Srgb8 {
            r: 0x7a,
            g: 0x3b,
            b: 0x2a
        }
    );
    assert_eq!(c.to_hex(), "#7a3b2a");
    assert_eq!(Srgb8::from_hex("#000000").unwrap().to_hex(), "#000000");
    assert_eq!(Srgb8::from_hex("#ffffff").unwrap().to_hex(), "#ffffff");
}

#[test]
fn bad_hex_is_rejected() {
    for bad in [
        "",
        "#",
        "7a3b2a",
        "#7a3b2",
        "#7a3b2a0",
        "#7a3b2aff",
        "#fff",
        "#7a3b2g",
        "#+1+1+1",
        " #7a3b2a",
        "#７a3b2a",
    ] {
        assert!(Srgb8::from_hex(bad).is_err(), "{bad:?} should be rejected");
    }
}

#[test]
fn names_round_trip() {
    for s in [Status::Proposed, Status::Approved, Status::Pending] {
        assert_eq!(Status::from_name(s.name()), Some(s));
    }
    for c in [
        Check::Exact,
        Check::Pixel,
        Check::Geometry,
        Check::Critic,
        Check::Owner,
        Check::Text,
    ] {
        assert_eq!(Check::from_name(c.name()), Some(c));
    }
    assert_eq!(Metric::from_name("deltaE_ok"), Some(Metric::DeltaEOk));
    assert_eq!(Metric::DeltaEOk.name(), "deltaE_ok");
    for s in [
        Style::Pixel,
        Style::Vector,
        Style::HandPainted,
        Style::Rendered3d,
    ] {
        assert_eq!(Style::from_name(s.name()), Some(s));
    }
    for &d in Domain::ALL {
        assert_eq!(Domain::from_name(d.name()), Some(d));
    }
    for k in [TextKind::Brief, TextKind::Prompt, TextKind::AssetName] {
        assert_eq!(TextKind::from_name(k.name()), Some(k));
    }
    for &f in Field::ALL {
        assert_eq!(Field::from_key(f.domain(), f.key()), Some(f));
        assert_eq!(f.path(), format!("{}.{}", f.domain().name(), f.key()));
    }
}

#[test]
fn the_domain_names_are_the_decided_set() {
    let names: Vec<&str> = Domain::ALL.iter().map(|d| d.name()).collect();
    assert_eq!(
        names,
        [
            "palette",
            "line_shape",
            "characters",
            "places",
            "motion",
            "sound",
            "humor_tone",
            "never_do",
            "subjects",
            "ui"
        ]
    );
}

#[test]
fn unknown_names_are_rejected() {
    assert_eq!(Status::from_name("Approved"), None);
    assert_eq!(Status::from_name("rejected"), None);
    assert_eq!(Check::from_name("eye"), None);
    assert_eq!(Metric::from_name("deltaE_2000"), None);
    assert_eq!(Style::from_name("watercolour"), None);
    assert_eq!(Domain::from_name("lighting"), None);
    assert_eq!(TextKind::from_name("asset_name"), None);
    assert_eq!(Field::from_key(Domain::Palette, "line_weight"), None);
}

#[test]
fn dates_parse_and_impossible_days_are_rejected() {
    let d = Date::parse("2026-11-09").unwrap();
    assert_eq!((d.year, d.month, d.day), (2026, 11, 9));
    assert_eq!(d.to_string(), "2026-11-09");
    assert!(Date::parse("2028-02-29").is_ok());
    for bad in [
        "2026-02-29",
        "2100-02-29",
        "2026-13-01",
        "2026-00-10",
        "2026-04-31",
        "2026-1-09",
        "26-11-09",
        "2026/11/09",
        "2026-11-09 ",
        "",
    ] {
        assert!(Date::parse(bad).is_err(), "{bad:?} should be rejected");
    }
    assert!(Date::parse("2000-02-29").is_ok());
}

#[test]
fn every_domain_builds() {
    let bible = load(
        r##"
[palette]
max_chroma = { value = 0.12, tolerance = 0.01, status = "pending", check = "pixel" }
no_pure_black = { value = true, status = "proposed", check = "pixel", source = "Wesnoth" }

[[palette.color]]
id = "brick"
value = "#7A3B2A"
status = "proposed"
check = "exact"

[[palette.note]]
id = "light-from-upper-right"
text = "Light comes from the upper right."
status = "proposed"
check = "owner"

[line_shape]
line_weight = { value = [1.5, 3.0], status = "proposed", check = "geometry" }

[characters]
canvas = { value = [72, 72], status = "proposed", check = "exact" }
feet_line = { value = 55, status = "proposed", check = "exact" }
thumbnail_height = { value = 24, status = "pending", check = "geometry" }
silhouette_fill = { value = [0.3, 0.8], status = "pending", check = "geometry" }
silhouette_overlap = { status = "pending", check = "geometry" }

[[motion.note]]
id = "attack-frames"
text = "Attacks have at least 4 frames."
status = "proposed"
check = "owner"

[[sound.note]]
id = "no-voices"
text = "Music and sound effects, no voices."
status = "proposed"
check = "owner"

[[humor_tone.note]]
id = "over-the-top"
text = "Over the top, never mean."
status = "proposed"
check = "owner"

[[never_do.rule]]
id = "no-gore-words"
applies_to = ["prompt"]
forbid = ["gore"]
status = "proposed"

[[subjects.rule]]
id = "no-tepees"
applies_to = ["brief", "prompt", "asset-name"]
forbid = ["tepee", "teepee", "tipi"]
source = "harvest-1621 CLAUDE.md rule 8"
status = "proposed"

[ui]
"##,
    )
    .unwrap();

    let chroma = bible.rule(Field::MaxChroma).unwrap();
    assert_eq!(chroma.value, Some(Value::Number(0.12)));
    assert_eq!(chroma.tolerance, Some(0.01));
    assert_eq!(chroma.record.status, Status::Pending);
    assert_eq!(chroma.record.check, Check::Pixel);
    assert_eq!(chroma.record.id, "max_chroma");
    assert_eq!(chroma.metric, None);
    assert_eq!(
        bible.rule(Field::NoPureBlack).unwrap().value,
        Some(Value::Flag(true))
    );
    assert_eq!(
        bible.rule(Field::NoPureBlack).unwrap().record.source,
        "Wesnoth"
    );

    assert_eq!(bible.colors().len(), 1);
    assert_eq!(bible.colors()[0].record.id, "brick");
    assert_eq!(
        bible.color("brick"),
        Some(Srgb8 {
            r: 0x7a,
            g: 0x3b,
            b: 0x2a
        })
    );
    assert_eq!(bible.colors()[0].metric, Some(Metric::DeltaEOk));

    assert_eq!(
        bible.rule(Field::LineWeight).unwrap().value,
        Some(Value::Range(1.5, 3.0))
    );
    assert_eq!(
        bible.rule(Field::Canvas).unwrap().value,
        Some(Value::Size(72, 72))
    );
    assert_eq!(
        bible.rule(Field::FeetLine).unwrap().value,
        Some(Value::Count(55))
    );
    assert_eq!(bible.rule(Field::SilhouetteOverlap).unwrap().value, None);

    let notes: Vec<(Domain, &str)> = bible
        .notes()
        .iter()
        .map(|n| (n.domain, n.record.id.as_str()))
        .collect();
    assert_eq!(
        notes,
        [
            (Domain::Palette, "light-from-upper-right"),
            (Domain::Motion, "attack-frames"),
            (Domain::Sound, "no-voices"),
            (Domain::HumorTone, "over-the-top"),
        ]
    );

    let text: Vec<(Domain, &str)> = bible
        .text_rules()
        .iter()
        .map(|r| (r.domain, r.record.id.as_str()))
        .collect();
    assert_eq!(
        text,
        [
            (Domain::NeverDo, "no-gore-words"),
            (Domain::Subjects, "no-tepees")
        ]
    );
    let tepees = &bible.text_rules()[1];
    assert_eq!(
        tepees.applies_to,
        [TextKind::Brief, TextKind::Prompt, TextKind::AssetName]
    );
    assert_eq!(tepees.forbid.len(), 3);
    assert_eq!(tepees.record.check, Check::Text);
    assert_eq!(bible.styles(), [Style::Vector]);
    assert_eq!(bible.name(), "test");
    assert_eq!(bible.format(), 1);
}

#[test]
fn a_rule_may_be_a_table_or_an_inline_table() {
    let a =
        load("[palette]\nmax_chroma = { value = 0.2, status = \"proposed\", check = \"pixel\" }\n")
            .unwrap();
    let b = load("[palette.max_chroma]\nvalue = 0.2\nstatus = \"proposed\"\ncheck = \"pixel\"\n")
        .unwrap();
    assert_eq!(
        a.rule(Field::MaxChroma).unwrap().value,
        b.rule(Field::MaxChroma).unwrap().value
    );
}

#[test]
fn integers_are_accepted_where_numbers_are_expected() {
    let bible =
        load("[palette]\nshare_within = { value = 1, status = \"proposed\", check = \"pixel\" }\n")
            .unwrap();
    assert_eq!(
        bible.rule(Field::ShareWithin).unwrap().value,
        Some(Value::Number(1.0))
    );
}

#[test]
fn field_kinds_are_fixed() {
    assert_eq!(Field::ShareWithin.kind(), Kind::Fraction);
    assert_eq!(Field::Near.kind(), Kind::Distance);
    assert_eq!(Field::Canvas.kind(), Kind::Size);
    assert!(Kind::Distance.takes_metric());
    assert!(Kind::Color.takes_metric());
    assert!(Kind::Colors.takes_metric());
    assert!(!Kind::Fraction.takes_metric());
    // The sound domain gained its two level rules on 2026-11-11 (`DECISIONS.md`, "Track G, M15
    // figure-ground, exemplars, the style critic and audio"); the other domains hold notes.
    for f in Field::ALL {
        assert!(
            matches!(
                f.domain(),
                Domain::Palette | Domain::LineShape | Domain::Characters | Domain::Sound
            ),
            "{f:?}"
        );
    }
    assert_eq!(Field::Loudness.kind(), Kind::AnyRange);
    assert_eq!(Field::MaxTruePeak.kind(), Kind::AnyNumber);
}

#[test]
fn notes_only_domains_take_no_value_rules() {
    let e =
        error("[motion]\nmax_chroma = { value = 0.2, status = \"proposed\", check = \"pixel\" }\n");
    assert_eq!(e.line, 5);
    assert!(e.message.contains("unknown key `max_chroma`"), "{e}");
    assert!(e.message.contains("[motion]"), "{e}");
}

#[test]
fn a_note_needs_text() {
    let e = error("[[sound.note]]\nid = \"x\"\nstatus = \"proposed\"\ncheck = \"owner\"\n");
    assert_eq!(e.line, 4);
    assert!(e.message.contains("text"), "{e}");
    let e = error(
        "[[sound.note]]\nid = \"x\"\ntext = \"  \"\nstatus = \"proposed\"\ncheck = \"owner\"\n",
    );
    assert!(e.message.contains("text"), "{e}");
}

#[test]
fn the_ui_domain_is_reserved() {
    assert!(load("[ui]\n").is_ok());
    let e = error("[ui]\nfont = \"serif\"\n");
    assert_eq!(e.line, 5);
    assert!(e.message.contains("reserved"), "{e}");
}

#[test]
fn ids_are_unique_per_domain() {
    let e = error(
        r##"[[palette.color]]
id = "brick"
value = "#7a3b2a"
status = "proposed"
check = "exact"

[[palette.note]]
id = "brick"
text = "Bricks are warm."
status = "proposed"
check = "owner"
"##,
    );
    assert_eq!(e.line, 11);
    assert!(e.message.contains("`brick`"), "{e}");
    assert!(e.message.contains("line 5"), "{e}");

    // The same id in two domains is fine.
    assert!(
        load(
            r##"[[palette.note]]
id = "warm"
text = "Warm light."
status = "proposed"
check = "owner"

[[motion.note]]
id = "warm"
text = "Warm-ups before a jump."
status = "proposed"
check = "owner"
"##
        )
        .is_ok()
    );
}

#[test]
fn an_id_may_not_reuse_a_field_name() {
    let e = error(
        "[[palette.color]]\nid = \"max_chroma\"\nvalue = \"#000000\"\nstatus = \"proposed\"\ncheck = \"exact\"\n",
    );
    assert!(e.message.contains("max_chroma"), "{e}");
}

#[test]
fn ids_are_lowercase_words() {
    for bad in ["", "Brick", "brick wall", "-brick", "brick.wall"] {
        let body = format!(
            "[[palette.note]]\nid = \"{bad}\"\ntext = \"t\"\nstatus = \"proposed\"\ncheck = \"owner\"\n"
        );
        assert!(load(&body).is_err(), "{bad:?} should be rejected");
    }
    for good in ["brick", "brick-wall", "brick_2", "2nd"] {
        let body = format!(
            "[[palette.note]]\nid = \"{good}\"\ntext = \"t\"\nstatus = \"proposed\"\ncheck = \"owner\"\n"
        );
        assert!(load(&body).is_ok(), "{good:?} should be accepted");
    }
}

#[test]
fn bad_hex_in_a_bible_names_its_line() {
    let e = error(
        "[[palette.color]]\nid = \"brick\"\nvalue = \"#7a3b2\"\nstatus = \"proposed\"\ncheck = \"exact\"\n",
    );
    assert_eq!(e.line, 6);
    assert!(e.message.contains("#7a3b2"), "{e}");
}

#[test]
fn tolerances_must_be_in_range() {
    let rule = |body: &str| format!("[palette]\n{body}\n");
    // Negative.
    let e = error(&rule(
        "max_chroma = { value = 0.2, tolerance = -0.1, status = \"proposed\", check = \"pixel\" }",
    ));
    assert_eq!(e.line, 5);
    assert!(e.message.contains("tolerance"), "{e}");
    // Above 1 on a fraction.
    assert!(load(&rule(
        "share_within = { value = 0.9, tolerance = 1.5, status = \"proposed\", check = \"pixel\" }"
    ))
    .is_err());
    // Above 1 on a lightness range.
    assert!(load(&rule(
        "lightness_range = { value = [0.1, 0.9], tolerance = 2.0, status = \"proposed\", check = \"pixel\" }"
    ))
    .is_err());
    // On a yes/no rule it is the share of the image that may break it, so from 0 to 1.
    for share in ["0.0", "0.01", "1.0"] {
        assert!(
            load(&rule(&format!(
                "no_pure_black = {{ value = true, tolerance = {share}, status = \"proposed\", check = \"pixel\" }}"
            )))
            .is_ok(),
            "{share}"
        );
    }
    assert!(
        load(&rule(
            "no_pure_white = { tolerance = 0.01, status = \"pending\", check = \"pixel\" }"
        ))
        .is_ok()
    );
    let e = error(&rule(
        "no_pure_black = { value = true, tolerance = 1.5, status = \"proposed\", check = \"pixel\" }",
    ));
    assert_eq!(e.line, 5);
    assert!(e.message.contains("share of the image"), "{e}");
    assert!(load(&rule(
        "no_pure_white = { value = true, tolerance = -0.01, status = \"proposed\", check = \"pixel\" }"
    ))
    .is_err());
    // A distance may exceed 1.
    assert!(
        load(&rule(
            "near = { value = 0.05, tolerance = 2.0, status = \"proposed\", check = \"pixel\" }"
        ))
        .is_ok()
    );
}

#[test]
fn values_must_be_in_range() {
    let bad = [
        "share_within = { value = 1.2, status = \"proposed\", check = \"pixel\" }",
        "share_within = { value = -0.1, status = \"proposed\", check = \"pixel\" }",
        "max_chroma = { value = -0.1, status = \"proposed\", check = \"pixel\" }",
        "lightness_range = { value = [0.9, 0.1], status = \"proposed\", check = \"pixel\" }",
        "lightness_range = { value = [0.1, 1.1], status = \"proposed\", check = \"pixel\" }",
        "lightness_range = { value = [0.1], status = \"proposed\", check = \"pixel\" }",
        "no_pure_black = { value = 1, status = \"proposed\", check = \"pixel\" }",
        "max_chroma = { value = \"0.2\", status = \"proposed\", check = \"pixel\" }",
    ];
    for body in bad {
        assert!(
            load(&format!("[palette]\n{body}\n")).is_err(),
            "{body} should be rejected"
        );
    }
    let bad = [
        "canvas = { value = [0, 72], status = \"proposed\", check = \"exact\" }",
        "canvas = { value = [72.0, 72], status = \"proposed\", check = \"exact\" }",
        "canvas = { value = [72, 72, 72], status = \"proposed\", check = \"exact\" }",
        "feet_line = { value = -1, status = \"proposed\", check = \"exact\" }",
        "feet_line = { value = 55.5, status = \"proposed\", check = \"exact\" }",
        "thumbnail_height = { value = 0, status = \"proposed\", check = \"geometry\" }",
    ];
    for body in bad {
        assert!(
            load(&format!("[characters]\n{body}\n")).is_err(),
            "{body} should be rejected"
        );
    }
    assert!(
        load("[characters]\nfeet_line = { value = 0, status = \"proposed\", check = \"exact\" }\n")
            .is_ok()
    );
}

#[test]
fn missing_status_or_check_is_rejected() {
    let e = error("[palette]\nmax_chroma = { value = 0.2, check = \"pixel\" }\n");
    assert_eq!(e.line, 5);
    assert!(e.message.contains("status"), "{e}");
    let e = error("[palette]\nmax_chroma = { value = 0.2, status = \"proposed\" }\n");
    assert_eq!(e.line, 5);
    assert!(e.message.contains("check"), "{e}");
    let e = error("[[motion.note]]\nid = \"x\"\ntext = \"t\"\ncheck = \"owner\"\n");
    assert!(e.message.contains("status"), "{e}");
    let e = error("[[motion.note]]\nid = \"x\"\ntext = \"t\"\nstatus = \"proposed\"\n");
    assert!(e.message.contains("check"), "{e}");
}

#[test]
fn unknown_status_and_check_names_are_rejected() {
    let e =
        error("[palette]\nmax_chroma = { value = 0.2, status = \"done\", check = \"pixel\" }\n");
    assert!(e.message.contains("done"), "{e}");
    let e =
        error("[palette]\nmax_chroma = { value = 0.2, status = \"proposed\", check = \"eye\" }\n");
    assert!(e.message.contains("eye"), "{e}");
}

#[test]
fn a_value_is_needed_unless_pending() {
    let e = error("[palette]\nmax_chroma = { status = \"proposed\", check = \"pixel\" }\n");
    assert!(e.message.contains("value"), "{e}");
    assert!(load("[palette]\nmax_chroma = { status = \"pending\", check = \"pixel\" }\n").is_ok());
}

#[test]
fn the_metric_defaults_to_deltae_ok_and_only_colour_rules_take_one() {
    let bible =
        load("[palette]\nnear = { value = 0.05, status = \"pending\", check = \"pixel\" }\n")
            .unwrap();
    assert_eq!(
        bible.rule(Field::Near).unwrap().metric,
        Some(Metric::DeltaEOk)
    );
    let bible = load(
        "[palette]\nnear = { value = 0.05, metric = \"deltaE_ok\", status = \"pending\", check = \"pixel\" }\n",
    )
    .unwrap();
    assert_eq!(
        bible.rule(Field::Near).unwrap().metric,
        Some(Metric::DeltaEOk)
    );
    let e = error(
        "[palette]\nnear = { value = 0.05, metric = \"deltaE_2000\", status = \"pending\", check = \"pixel\" }\n",
    );
    assert!(e.message.contains("deltaE_2000"), "{e}");
    let e = error(
        "[palette]\nmax_chroma = { value = 0.2, metric = \"deltaE_ok\", status = \"pending\", check = \"pixel\" }\n",
    );
    assert!(e.message.contains("metric"), "{e}");
}

#[test]
fn text_rules_default_to_the_text_check_and_take_no_other() {
    let ok = "[[subjects.rule]]\nid = \"x\"\napplies_to = [\"brief\"]\nforbid = [\"tepee\"]\nsource = \"s\"\nstatus = \"proposed\"\ncheck = \"text\"\n";
    assert!(load(ok).is_ok());
    let e = error(
        "[[subjects.rule]]\nid = \"x\"\napplies_to = [\"brief\"]\nforbid = [\"tepee\"]\nsource = \"s\"\nstatus = \"proposed\"\ncheck = \"pixel\"\n",
    );
    assert!(e.message.contains("text"), "{e}");
}

#[test]
fn a_text_rule_needs_somewhere_to_apply_and_something_to_find() {
    let e = error(
        "[[subjects.rule]]\nid = \"x\"\napplies_to = []\nforbid = [\"tepee\"]\nstatus = \"proposed\"\n",
    );
    assert!(e.message.contains("applies_to"), "{e}");
    let e =
        error("[[subjects.rule]]\nid = \"x\"\napplies_to = [\"brief\"]\nstatus = \"proposed\"\n");
    assert!(e.message.contains("forbid"), "{e}");
    let e = error(
        "[[subjects.rule]]\nid = \"x\"\napplies_to = [\"essay\"]\nforbid = [\"tepee\"]\nstatus = \"proposed\"\n",
    );
    assert!(e.message.contains("essay"), "{e}");
    let e = error(
        "[[subjects.rule]]\nid = \"x\"\napplies_to = [\"brief\"]\nforbid = [\"!!\"]\nstatus = \"proposed\"\n",
    );
    assert!(e.message.contains("!!"), "{e}");
}

#[test]
fn a_term_records_whether_it_has_punctuation() {
    // Any character that is neither a letter, a digit nor whitespace counts (the owner, Nov 9).
    assert!(Term::new("How!").unwrap().is_punctuated());
    assert!(Term::new("war-whoop").unwrap().is_punctuated());
    assert!(Term::new("chief's").unwrap().is_punctuated());
    assert!(!Term::new("war whooping").unwrap().is_punctuated());
    assert!(!Term::new("Tepee").unwrap().is_punctuated());
    // A term still needs a letter or digit.
    assert!(Term::new("!!").is_err());
    assert!(Term::new("   ").is_err());
}

#[test]
fn styles_are_declared() {
    assert!(Bible::parse("format = 1\nname = \"t\"\nstyles = []\n").is_err());
    assert!(Bible::parse("format = 1\nname = \"t\"\nstyles = [\"oil\"]\n").is_err());
    assert!(Bible::parse("format = 1\nname = \"t\"\nstyles = [\"vector\", \"vector\"]\n").is_err());
    assert!(Bible::parse("format = 1\nname = \"t\"\n").is_err());
    assert!(Bible::parse("format = 1\nstyles = [\"vector\"]\n").is_err());
    let bible = Bible::parse(
        "format = 1\nname = \"t\"\nstyles = [\"hand_painted\", \"pixel\", \"rendered_3d\"]\n",
    )
    .unwrap();
    assert_eq!(
        bible.styles(),
        [Style::HandPainted, Style::Pixel, Style::Rendered3d]
    );
}

const EXEMPLAR: &str = "[[exemplar]]\npath = \"exemplars/hero-01.png\"\nsha256 = \"9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08\"\nrole = \"hero\"\nowner_date = \"2026-11-12\"\n";

#[test]
fn exemplars_are_checked_for_format_only() {
    // The images live on the owner's 5090 machine, so the files are never required.
    let bible = load(EXEMPLAR).unwrap();
    let e = &bible.exemplars()[0];
    assert_eq!(e.path, "exemplars/hero-01.png");
    assert_eq!(e.role, "hero");
    assert_eq!(e.owner_date, Date::parse("2026-11-12").unwrap());
    assert_eq!(e.sha256.len(), 64);
}

#[test]
fn bad_exemplars_are_rejected() {
    let good_sha = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
    let cases = [
        EXEMPLAR.replace(good_sha, &good_sha[1..]),
        EXEMPLAR.replace(good_sha, &good_sha.to_uppercase()),
        EXEMPLAR.replace(good_sha, &format!("{}z", &good_sha[1..])),
        EXEMPLAR.replace("exemplars/hero-01.png", "/exemplars/hero-01.png"),
        EXEMPLAR.replace("exemplars/hero-01.png", "C:/exemplars/hero-01.png"),
        EXEMPLAR.replace("exemplars/hero-01.png", "exemplars\\\\hero-01.png"),
        EXEMPLAR.replace("exemplars/hero-01.png", "exemplars/../hero-01.png"),
        EXEMPLAR.replace("exemplars/hero-01.png", ""),
        EXEMPLAR.replace("\"hero\"", "\"\""),
        EXEMPLAR.replace("2026-11-12", "2026-11-31"),
        EXEMPLAR.replace("owner_date = \"2026-11-12\"\n", ""),
        format!("{EXEMPLAR}seed = 4\n"),
        format!("{EXEMPLAR}\n{EXEMPLAR}"),
    ];
    for body in cases {
        assert!(load(&body).is_err(), "should be rejected:\n{body}");
    }
}

#[test]
fn forbidden_works_need_names() {
    let ok = "[[forbidden_work]]\nid = \"a-game\"\nnames = [\"A Game\", \"AG2\"]\nstatus = \"proposed\"\n";
    let bible = load(ok).unwrap();
    assert_eq!(bible.forbidden_works()[0].names.len(), 2);
    assert_eq!(bible.forbidden_works()[0].record.check, Check::Text);
    assert!(
        load("[[forbidden_work]]\nid = \"a-game\"\nnames = []\nstatus = \"proposed\"\n").is_err()
    );
    assert!(load(&format!("{ok}\n{ok}")).is_err());
}
