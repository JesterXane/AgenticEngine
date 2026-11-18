//! When what a mind wants has no room it turns away a while (`DECISIONS.md`, Nov 18, "Turn away
//! a while"): the decisions document's optional `turn_away_seconds`.

use engine_minds::decisions::DecisionSettings;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DECISIONS: &str = r#"{ "need": 1.4, "idle_score": 0.15, "idle_seconds": 6,
    "intent_temperature": 0.12, "target_temperature": 0.2, "place": 1, "travel": 0.15,
    "fear_detour": 8, "seconds_per_cost": 12 MORE }"#;

#[test]
fn the_decisions_document_says_how_long_a_mind_turns_away() {
    let read = |more: &str| DecisionSettings::parse(&DECISIONS.replace("MORE", more));
    assert_eq!(
        read("").unwrap().turn_away_seconds,
        0.0,
        "nobody turned away"
    );
    assert_eq!(
        read(r#", "turn_away_seconds": 30"#)
            .unwrap()
            .turn_away_seconds,
        30.0
    );
    for bad in [
        r#", "turn_away_seconds": -1"#,
        r#", "turn_away_seconds": "long""#,
    ] {
        let errors = read(bad).unwrap_err();
        assert!(
            errors.iter().any(|error| error.path == "turn_away_seconds"),
            "{bad}: {errors:#?}"
        );
    }
}
