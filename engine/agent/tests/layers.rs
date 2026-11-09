//! Step 4 of `docs/design/g-style-bible.md`: layers (M15-Q7 C). Global, then place, then asset
//! class, then a per-asset override that carries its reason.

use engine_agent::bible::{Bible, Field, Style, Value};
use engine_agent::layers::{Layer, Target};

const HEAD: &str = "format = 1\nname = \"test\"\nstyles = [\"hand_painted\", \"vector\"]\n";

fn load(body: &str) -> Bible {
    match Bible::parse(&format!("{HEAD}{body}")) {
        Ok(b) => b,
        Err(e) => panic!("{e}\n{body}"),
    }
}

fn error(body: &str) -> engine_agent::Error {
    match Bible::parse(&format!("{HEAD}{body}")) {
        Ok(_) => panic!("expected an error for:\n{body}"),
        Err(e) => e,
    }
}

const GLOBAL: &str = "[palette]\nmax_chroma = { value = 0.10, status = \"proposed\", check = \"pixel\" }\nshare_within = { value = 0.9, status = \"pending\", check = \"pixel\" }\n";
const PLACE: &str = "[places.cistern]\nscript = { value = [\"#203040\", \"#506070\"], status = \"pending\", check = \"pixel\" }\n[places.cistern.palette]\nmax_chroma = { value = 0.08, status = \"proposed\", check = \"pixel\" }\n";
const CLASS: &str = "[classes.fx]\nstyle = \"hand_painted\"\n[classes.fx.palette]\nmax_chroma = { value = 0.25, status = \"proposed\", check = \"pixel\" }\n[classes.prop]\nstyle = \"vector\"\n";
const OVERRIDE: &str = "[[override]]\nasset = \"fx/blast-01\"\nrule = \"palette.max_chroma\"\nreason = \"The owner wants this one blast hotter.\"\nvalue = 0.4\nstatus = \"proposed\"\ncheck = \"pixel\"\n";

fn all() -> Bible {
    load(&format!("{GLOBAL}{PLACE}{CLASS}{OVERRIDE}"))
}

fn chroma(bible: &Bible, target: Target) -> (Option<Value>, String) {
    let resolved = bible
        .resolve(Field::MaxChroma, &target)
        .unwrap()
        .expect("a rule");
    let layer = match resolved.layer {
        Layer::Global => "global".to_string(),
        Layer::Place(p) => format!("place {p}"),
        Layer::Class(c) => format!("class {c}"),
        Layer::Override { asset, reason } => format!("override {asset}: {reason}"),
    };
    (resolved.rule.value.clone(), layer)
}

#[test]
fn precedence_table() {
    let bible = all();
    let cases: [(Target, f64, &str); 8] = [
        (Target::default(), 0.10, "global"),
        (
            Target {
                place: Some("cistern"),
                ..Target::default()
            },
            0.08,
            "place cistern",
        ),
        (
            Target {
                class: Some("fx"),
                ..Target::default()
            },
            0.25,
            "class fx",
        ),
        // The class comes after the place, so it wins.
        (
            Target {
                place: Some("cistern"),
                class: Some("fx"),
                ..Target::default()
            },
            0.25,
            "class fx",
        ),
        // A class without the rule falls back to the place, then to the global rule.
        (
            Target {
                place: Some("cistern"),
                class: Some("prop"),
                ..Target::default()
            },
            0.08,
            "place cistern",
        ),
        (
            Target {
                class: Some("prop"),
                ..Target::default()
            },
            0.10,
            "global",
        ),
        // The override wins over everything, and carries its reason.
        (
            Target {
                place: Some("cistern"),
                class: Some("fx"),
                asset: Some("fx/blast-01"),
            },
            0.4,
            "override fx/blast-01: The owner wants this one blast hotter.",
        ),
        // Another asset has no override.
        (
            Target {
                place: Some("cistern"),
                class: Some("fx"),
                asset: Some("fx/blast-02"),
            },
            0.25,
            "class fx",
        ),
    ];
    for (target, value, layer) in cases {
        assert_eq!(
            chroma(&bible, target),
            (Some(Value::Number(value)), layer.to_string()),
            "{target:?}"
        );
    }
}

#[test]
fn an_override_applies_with_no_place_or_class() {
    let bible = all();
    let (value, layer) = chroma(
        &bible,
        Target {
            asset: Some("fx/blast-01"),
            ..Target::default()
        },
    );
    assert_eq!(value, Some(Value::Number(0.4)));
    assert!(layer.starts_with("override"));
}

#[test]
fn a_rule_set_nowhere_resolves_to_nothing() {
    let bible = all();
    assert!(bible
        .resolve(Field::LineWeight, &Target::default())
        .unwrap()
        .is_none());
    // Set only globally.
    let share = bible
        .resolve(
            Field::ShareWithin,
            &Target {
                place: Some("cistern"),
                class: Some("fx"),
                asset: Some("fx/blast-01"),
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(share.layer, Layer::Global);
}

#[test]
fn an_unknown_place_or_class_is_an_error() {
    let bible = all();
    let e = bible
        .resolve(
            Field::MaxChroma,
            &Target {
                place: Some("attic"),
                ..Target::default()
            },
        )
        .unwrap_err();
    assert!(e.contains("attic"), "{e}");
    let e = bible
        .resolve(
            Field::MaxChroma,
            &Target {
                class: Some("ui"),
                ..Target::default()
            },
        )
        .unwrap_err();
    assert!(e.contains("ui"), "{e}");
}

#[test]
fn resolution_is_the_same_in_any_file_order() {
    let forward = all();
    let backward = load(&format!("{OVERRIDE}{CLASS}{PLACE}{GLOBAL}"));
    let targets = [
        Target::default(),
        Target {
            place: Some("cistern"),
            ..Target::default()
        },
        Target {
            place: Some("cistern"),
            class: Some("fx"),
            ..Target::default()
        },
        Target {
            place: Some("cistern"),
            class: Some("prop"),
            ..Target::default()
        },
        Target {
            class: Some("fx"),
            asset: Some("fx/blast-01"),
            ..Target::default()
        },
    ];
    for target in targets {
        assert_eq!(chroma(&forward, target), chroma(&backward, target));
    }
}

#[test]
fn places_hold_a_colour_script() {
    let bible = all();
    let cistern = bible.place("cistern").unwrap();
    let script = cistern.script.as_ref().unwrap();
    assert_eq!(script.record.id, "script");
    let Some(Value::Colors(colors)) = &script.value else {
        panic!("{:?}", script.value)
    };
    assert_eq!(colors.len(), 2);
    assert_eq!(colors[0].to_hex(), "#203040");
    assert!(script.metric.is_some());
}

#[test]
fn each_class_names_a_declared_style() {
    let bible = all();
    assert_eq!(bible.class("fx").unwrap().style, Style::HandPainted);
    assert_eq!(bible.class("prop").unwrap().style, Style::Vector);
    let e = error("[classes.fx]\nstyle = \"pixel\"\n");
    assert!(e.message.contains("pixel"), "{e}");
    assert!(e.message.contains("styles"), "{e}");
    let e = error("[classes.fx]\n");
    assert!(e.message.contains("style"), "{e}");
}

#[test]
fn layers_take_only_their_domain_fields() {
    // A palette list is not layered.
    let e = error(
        "[places.cistern.palette]\ncolor = { id = \"x\", value = \"#000000\", status = \"proposed\", check = \"exact\" }\n",
    );
    assert!(e.message.contains("unknown key `color`"), "{e}");
    // A field of another domain.
    let e = error(
        "[classes.fx]\nstyle = \"vector\"\n[classes.fx.palette]\nline_weight ={ value = [1.0, 2.0], status = \"proposed\", check = \"geometry\" }\n",
    );
    assert!(e.message.contains("line_weight"), "{e}");
    // A domain that isn't layered.
    let e = error("[places.cistern.motion]\n");
    assert!(e.message.contains("motion"), "{e}");
    // Other layered domains are fine.
    let bible = load(
        "[classes.hero]\nstyle = \"vector\"\n[classes.hero.characters]\ncanvas = { value = [72, 72], status = \"proposed\", check = \"exact\" }\n[classes.hero.line_shape]\nline_weight = { value = [2.0, 3.0], status = \"proposed\", check = \"geometry\" }\n",
    );
    let target = Target {
        class: Some("hero"),
        ..Target::default()
    };
    assert_eq!(
        bible.resolve(Field::Canvas, &target).unwrap().unwrap().rule.value,
        Some(Value::Size(72, 72))
    );
    assert_eq!(
        bible
            .resolve(Field::LineWeight, &target)
            .unwrap()
            .unwrap()
            .layer,
        Layer::Class("hero")
    );
}

#[test]
fn place_and_class_ids_are_checked() {
    assert!(Bible::parse(&format!("{HEAD}[places.Cistern]\n")).is_err());
    assert!(Bible::parse(&format!("{HEAD}[classes.FX]\nstyle = \"vector\"\n")).is_err());
}

#[test]
fn an_override_without_a_reason_is_rejected() {
    let e = error(&OVERRIDE.replace("reason = \"The owner wants this one blast hotter.\"\n", ""));
    assert_eq!(e.line, 4);
    assert!(e.message.contains("reason"), "{e}");
    let e = error(&OVERRIDE.replace("The owner wants this one blast hotter.", "  "));
    assert!(e.message.contains("reason"), "{e}");
}

#[test]
fn an_override_names_an_asset_and_a_layered_rule() {
    let e = error(&OVERRIDE.replace("asset = \"fx/blast-01\"\n", ""));
    assert!(e.message.contains("asset"), "{e}");
    let e = error(&OVERRIDE.replace("fx/blast-01", ""));
    assert!(e.message.contains("asset"), "{e}");
    for bad in [
        "palette.brick",
        "subjects.no-tepees",
        "palette",
        "max_chroma",
        "palette.max_chroma.value",
        "line_shape.max_chroma",
    ] {
        let e = error(&OVERRIDE.replace("palette.max_chroma", bad));
        assert!(e.message.contains(bad), "{bad}: {e}");
    }
}

#[test]
fn an_override_value_is_checked_like_the_rule() {
    let e = error(&OVERRIDE.replace("value = 0.4", "value = -0.4"));
    assert!(e.message.contains("value"), "{e}");
    let e = error(&OVERRIDE.replace("value = 0.4", "value = true"));
    assert!(e.message.contains("value"), "{e}");
}

#[test]
fn two_overrides_of_one_rule_on_one_asset_are_rejected() {
    let e = error(&format!("{OVERRIDE}\n{OVERRIDE}"));
    assert_eq!(e.line, 12);
    assert!(e.message.contains("fx/blast-01"), "{e}");
    // The same rule on another asset is fine.
    load(&format!(
        "{OVERRIDE}\n{}",
        OVERRIDE.replace("fx/blast-01", "fx/blast-02")
    ));
}
