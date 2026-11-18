//! Living Minds, the walkable village: a twenty-eighth rate, `restlessness`, how readily a mind
//! breaks off what it is doing (decided Nov 15, `DECISIONS.md`, "restlessness": Volatility and
//! sensation seeking raise it, Industriousness and Orderliness lower it). Like `gullible` it
//! stands outside the balance that scales the first twenty-six, so every multiplier that existed
//! is what it was.

use engine_minds::catalogue::Catalogue;
use engine_minds::temperament::{RATES, Rate, TraitId};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn restlessness_is_a_rate_of_its_own_and_the_last() {
    // Thirty-one since routines build 5 added sleep's three after it (Nov 18).
    assert_eq!(RATES, 31);
    assert_eq!(Rate::ALL[27], Rate::Restlessness);
    assert_eq!(Rate::Restlessness.index(), 27);
    assert_eq!(Rate::Restlessness.name(), "restlessness");
    assert_eq!(Rate::named("restlessness"), Some(Rate::Restlessness));
}

/// A catalogue of one trait, placed on two dimensions, the second of which does this.
fn catalogue(second: &str) -> Catalogue {
    let text = r#"{
        "format": 1, "source": "a test catalogue", "strength": 2, "drawn": ["temperament"],
        "effects": { "VOL": { "fright": 1, "moods_fade": -0.5 }, "SEN": { SECOND } },
        "traits": [ ["restless", "temperament", "VOL+2 SEN+1"] ]
    }"#
    .replace("SECOND", second);
    Catalogue::parse(&text).unwrap_or_else(|errors| panic!("{errors:#?}"))
}

#[test]
fn it_stands_outside_the_balance_and_every_other_multiplier_is_as_it_was() {
    let with = catalogue(r#""comfort": 0.5, "gullible": 0.5, "restlessness": 0.5"#);
    let without = catalogue(r#""comfort": 0.5, "gullible": 0.5"#);
    let trait_id = with.named("restless").unwrap();
    let (with, without) = (
        *with.get(trait_id).unwrap().temper(),
        *without.get(trait_id).unwrap().temper(),
    );
    for rate in Rate::ALL {
        if rate != Rate::Restlessness {
            assert_eq!(
                with.get(rate).to_bits(),
                without.get(rate).to_bits(),
                "{}",
                rate.name()
            );
        }
    }
    // Scaled by the same size as gullible, with the same sum, so the same multiplier.
    assert_eq!(
        with.get(Rate::Restlessness).to_bits(),
        with.get(Rate::Gullible).to_bits()
    );
    assert_eq!(without.get(Rate::Restlessness), 1.0);
}

#[test]
fn the_engines_catalogue_makes_the_restless_restless_and_the_diligent_not() {
    let catalogue = Catalogue::standard();
    let restlessness = |name: &str| {
        let which = catalogue.named(name).unwrap_or_else(|| panic!("no {name}"));
        catalogue
            .get(which)
            .unwrap()
            .temper()
            .get(Rate::Restlessness)
    };
    for name in [
        "restless",
        "distractible",
        "flighty",
        "fidgety",
        "scatterbrained",
    ] {
        assert!(restlessness(name) > 1.1, "{name}: {}", restlessness(name));
    }
    for name in [
        "diligent",
        "disciplined",
        "industrious",
        "methodical",
        "orderly",
        "persistent",
    ] {
        assert!(restlessness(name) < 0.9, "{name}: {}", restlessness(name));
    }
    for index in 0..catalogue.len() {
        let value = catalogue
            .get(TraitId(index as u16))
            .unwrap()
            .temper()
            .get(Rate::Restlessness);
        assert!((0.5..=2.0).contains(&value), "{index}: {value}");
    }
}
