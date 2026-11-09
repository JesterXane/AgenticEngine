//! Step 7 of `docs/design/g-style-bible.md`: the engine's two bibles, a minimal test bible and the
//! glassworks' (M15-Q4, the boundary test). Both load and validate.

use engine_agent::bible::{Bible, Check, Field, Status, Style};
use engine_agent::layers::{Layer, Target};

const MINIMAL: &str = include_str!("fixtures/minimal.toml");
const GLASSWORKS: &str = include_str!("fixtures/glassworks.toml");

#[test]
fn the_minimal_bible_loads_and_validates() {
    let bible = Bible::parse(MINIMAL).unwrap();
    assert_eq!(bible.name(), "minimal");
    let report = bible.validate();
    assert!(!report.failed(), "{report:?}");
}

#[test]
fn the_glassworks_bible_loads_and_validates() {
    let bible = Bible::parse(GLASSWORKS).unwrap();
    assert_eq!(bible.name(), "glassworks");
    assert_eq!(bible.styles(), [Style::Vector]);
    let report = bible.validate();
    assert!(!report.failed(), "{report:?}");
}

#[test]
fn the_fixtures_hold_no_approved_rules() {
    // Agents write only proposed or pending rules (DECISIONS.md, 2026-11-09).
    for text in [MINIMAL, GLASSWORKS] {
        let bible = Bible::parse(text).unwrap();
        let mut statuses = Vec::new();
        bible.each_record(|_, record| statuses.push(record.status));
        assert!(!statuses.is_empty());
        assert!(
            statuses.iter().all(|s| *s != Status::Approved),
            "{statuses:?}"
        );
    }
}

#[test]
fn the_glassworks_palette_names_its_code_colours() {
    let bible = Bible::parse(GLASSWORKS).unwrap();
    assert_eq!(bible.colors().len(), 11);
    assert!(bible.colors().iter().all(|c| c.record.check == Check::Exact));
    assert_eq!(bible.color("lantern").unwrap().to_hex(), "#ffedc4");
    assert_eq!(bible.color("furnace-mouth").unwrap().to_hex(), "#271919");
    assert_eq!(bible.color("missing"), None);
}

#[test]
fn the_glassworks_rooms_are_places() {
    let bible = Bible::parse(GLASSWORKS).unwrap();
    let places: Vec<&str> = bible.places().keys().map(String::as_str).collect();
    assert_eq!(
        places,
        ["cistern", "colour-room", "furnace", "skylight-hall"]
    );
    let resolved = bible
        .resolve(
            Field::NoPureBlack,
            &Target {
                place: Some("cistern"),
                class: Some("prop"),
                asset: Some("props/lantern"),
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(resolved.layer, Layer::Global);
}
