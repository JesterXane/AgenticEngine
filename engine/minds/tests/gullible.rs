//! Living Minds Phase 1 step 2d, build 8, first part: a twenty-seventh rate, `gullible`, how
//! readily a mind takes a first opinion of someone from words alone. It is moved by four of the
//! catalogue's dimensions and stands outside the balance that scales the other twenty-six
//! (`DECISIONS.md`, "organic events, build 8").

use engine_minds::catalogue::Catalogue;
use engine_minds::temperament::{RATES, Rate};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1.0e-3
}

/// The last until restlessness came after it, Nov 15 (`tests/restlessness.rs`).
#[test]
fn gullible_is_a_rate_of_its_own_and_the_twenty_seventh() {
    // Thirty-one since routines build 5 added sleep's three (Nov 18).
    assert_eq!(RATES, 31);
    assert_eq!(Rate::ALL[26], Rate::Gullible);
    assert_eq!(Rate::Gullible.index(), 26);
    assert_eq!(Rate::Gullible.name(), "gullible");
    assert_eq!(Rate::named("gullible"), Some(Rate::Gullible));
}

/// A catalogue of one trait, placed on two dimensions, the second of which does this.
fn catalogue(second: &str) -> Catalogue {
    let text = r#"{
        "format": 1, "source": "a test catalogue", "strength": 2, "drawn": ["temperament"],
        "effects": { "VOL": { "fright": 1, "moods_fade": -0.5 }, "TRU": { SECOND } },
        "traits": [ ["trusting", "temperament", "VOL+2 TRU+1"] ]
    }"#
    .replace("SECOND", second);
    Catalogue::parse(&text).unwrap_or_else(|errors| panic!("{errors:#?}"))
}

#[test]
fn it_stands_outside_the_balance_of_the_other_twenty_six() {
    let with = catalogue(r#""comfort": 0.5, "gullible": 0.5"#);
    let without = catalogue(r#""comfort": 0.5"#);
    let trait_id = with.named("trusting").unwrap();
    let (with, without) = (
        *with.get(trait_id).unwrap().temper(),
        *without.get(trait_id).unwrap().temper(),
    );
    // The twenty-six are what they would be were there no such rate: bit for bit.
    for rate in Rate::ALL {
        if rate != Rate::Gullible {
            assert_eq!(
                with.get(rate).to_bits(),
                without.get(rate).to_bits(),
                "{}",
                rate.name()
            );
        }
    }
    // And gullible is scaled by the same size as they are: the sums are fright 2, moods fade
    // -1, comfort 0.5 and gullible 0.5; the twenty-six have a root mean square of 0.449, which
    // makes gullible 1.113, and the multiplier 2 to the power of half that.
    assert!(
        close(with.get(Rate::Gullible), 1.4705),
        "{}",
        with.get(Rate::Gullible)
    );
    assert_eq!(without.get(Rate::Gullible), 1.0);
}

#[test]
fn a_dimension_that_only_moves_gullible_does_not_make_a_trait() {
    // Nothing among the twenty-six to give it a size.
    let errors = Catalogue::parse(
        r#"{
            "format": 1, "source": "a test catalogue", "strength": 2, "drawn": ["temperament"],
            "effects": { "TRU": { "gullible": 1 } },
            "traits": [ ["trusting", "temperament", "TRU+1"] ]
        }"#,
    )
    .unwrap_err();
    // The trait is refused, and with it the group, which then holds no trait.
    assert!(
        errors
            .iter()
            .any(|error| error.path == "traits[0]" && error.message.contains("changes nothing")),
        "{errors:#?}"
    );
}

#[test]
fn the_engines_catalogue_makes_the_trusting_gullible_and_the_shrewd_not() {
    let catalogue = Catalogue::standard();
    let gullible = |name: &str| {
        let which = catalogue.named(name).unwrap_or_else(|| panic!("no {name}"));
        catalogue.get(which).unwrap().temper().get(Rate::Gullible)
    };
    for name in ["gullible", "credulous", "naive", "trusting", "meek"] {
        assert!(gullible(name) > 1.05, "{name}: {}", gullible(name));
    }
    for name in ["shrewd", "skeptical", "forceful"] {
        assert!(gullible(name) < 0.95, "{name}: {}", gullible(name));
    }
    // It runs from half to twice, as every rate does at the catalogue's strength of 2.
    for index in 0..catalogue.len() {
        let which = engine_minds::temperament::TraitId(index as u16);
        let value = catalogue.get(which).unwrap().temper().get(Rate::Gullible);
        assert!((0.5..=2.0).contains(&value), "{index}: {value}");
    }
}
