//! Living Minds: the trait catalogue the engine ships (`DECISIONS.md`, "Living Minds, the trait
//! catalogue's method" and "the trait catalogue's word groups"): all 2,818 words of the CC0 list
//! of English personality adjectives (Condon, Coughlin & Weston 2022), each in a group and
//! placed on eleven dimensions by the builder's judgment.

use std::collections::HashSet;

use engine_minds::catalogue::{Catalogue, TraitTally};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy};
use engine_minds::temperament::{Rate, Temper, TraitId};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const GROUPS: [&str; 9] = [
    "temperament",
    "insult",
    "sexual",
    "body",
    "circumstance",
    "state",
    "praise",
    "belief",
    "crime",
];

fn temper<'a>(catalogue: &'a Catalogue, name: &str) -> &'a Temper {
    let which = catalogue
        .named(name)
        .unwrap_or_else(|| panic!("{name} isn't in the catalogue"));
    catalogue.get(which).unwrap().temper()
}

fn group<'a>(catalogue: &'a Catalogue, name: &str) -> &'a str {
    catalogue
        .get(catalogue.named(name).unwrap())
        .unwrap()
        .group()
}

/// Every word of the list, in the list's order, and where it came from.
#[test]
fn the_catalogue_is_all_2818_words_of_the_open_list() {
    let catalogue = Catalogue::standard();
    assert_eq!(catalogue.len(), 2_818);
    assert_eq!(catalogue.get(TraitId(0)).unwrap().name(), "able");
    assert_eq!(catalogue.get(TraitId(2_817)).unwrap().name(), "zestful");
    for name in [
        "blasé",
        "cheerful",
        "god-fearing",
        "holier-than-thou",
        "unzealous",
    ] {
        assert!(catalogue.named(name).is_some(), "{name}");
    }
    let source = catalogue.source();
    assert!(source.contains("Condon, Coughlin & Weston"), "{source}");
    assert!(source.contains("CC0"), "{source}");
    assert!(source.contains("10.7910/DVN/5T80PF"), "{source}");
}

/// Each word is in one of nine groups, and out of the box only the insult and sexual groups
/// are not drawn.
#[test]
fn every_word_has_a_group_and_two_groups_are_not_drawn() {
    let catalogue = Catalogue::standard();
    let mut groups: Vec<&str> = catalogue.groups().iter().map(String::as_str).collect();
    groups.sort_unstable();
    let mut expected = GROUPS.to_vec();
    expected.sort_unstable();
    assert_eq!(groups, expected);
    for name in GROUPS {
        assert_eq!(
            catalogue.draws(name),
            name != "insult" && name != "sexual",
            "{name}"
        );
    }
    for (word, its_group) in [
        ("cheerful", "temperament"),
        ("stubborn", "temperament"),
        ("retarded", "insult"),
        ("moronic", "insult"),
        ("nymphomaniacal", "sexual"),
        ("sluttish", "sexual"),
        ("whorish", "sexual"),
        ("lecherous", "sexual"),
        ("fat", "body"),
        ("blind", "body"),
        ("homeless", "circumstance"),
        ("wealthy", "circumstance"),
        ("hungry", "state"),
        ("surprised", "state"),
        ("awful", "praise"),
        ("atheistic", "belief"),
        ("homicidal", "crime"),
    ] {
        assert_eq!(group(&catalogue, word), its_group, "{word}");
    }
    let count = |name: &str| {
        (0..catalogue.len())
            .filter(|&at| catalogue.get(TraitId(at as u16)).unwrap().group() == name)
            .count()
    };
    assert!(count("temperament") > 2_300, "{}", count("temperament"));
    assert!(count("insult") >= 20, "{}", count("insult"));
    assert!(count("sexual") >= 40, "{}", count("sexual"));
}

/// The strength starts at 2: no multiplier is past double or under a half, and every trait
/// moves something clearly.
#[test]
fn every_trait_moves_something_and_none_past_the_strength() {
    let catalogue = Catalogue::standard();
    assert_eq!(catalogue.strength(), 2.0);
    let mut moved = [false; Rate::ALL.len()];
    for at in 0..catalogue.len() {
        let held = catalogue.get(TraitId(at as u16)).unwrap();
        let mut most = 1.0f32;
        for rate in Rate::ALL {
            let multiplier = held.temper().get(rate);
            assert!(
                (0.4999..=2.0001).contains(&multiplier),
                "{}: {} is {multiplier}",
                held.name(),
                rate.name()
            );
            most = most.max(multiplier.max(1.0 / multiplier));
            if (multiplier - 1.0).abs() > 0.05 {
                moved[rate.index()] = true;
            }
        }
        assert!(
            most > 1.4,
            "{} moves nothing by more than {most}",
            held.name()
        );
    }
    for rate in Rate::ALL {
        assert!(moved[rate.index()], "no trait moves {}", rate.name());
    }
}

/// The owner's requirement: every trait has its own distinct multipliers.
#[test]
fn no_two_traits_have_the_same_multipliers() {
    let catalogue = Catalogue::standard();
    let mut seen: HashSet<Vec<i32>> = HashSet::new();
    for at in 0..catalogue.len() {
        let held = catalogue.get(TraitId(at as u16)).unwrap();
        let key: Vec<i32> = Rate::ALL
            .iter()
            .map(|&rate| (held.temper().get(rate) * 1_000.0).round() as i32)
            .collect();
        assert!(
            seen.insert(key),
            "{} has the same multipliers, to a thousandth, as an earlier trait",
            held.name()
        );
    }
}

/// A few traits whose direction anyone would expect. Which way each dimension moves each rate
/// is in the catalogue's `effects`; these check the whole chain from a word to a multiplier.
#[test]
fn familiar_traits_move_rates_the_way_they_should() {
    let catalogue = Catalogue::standard();
    let more = |name: &str, rate: Rate| {
        let multiplier = temper(&catalogue, name).get(rate);
        assert!(multiplier > 1.05, "{name}: {} is {multiplier}", rate.name());
    };
    let less = |name: &str, rate: Rate| {
        let multiplier = temper(&catalogue, name).get(rate);
        assert!(multiplier < 0.95, "{name}: {} is {multiplier}", rate.name());
    };
    less("fearless", Rate::Fright);
    less("daring", Rate::RoadCaution);
    more("reckless", Rate::Impulsiveness);
    more("timid", Rate::Fright);
    more("fearful", Rate::RoadCaution);
    more("talkative", Rate::Talkativeness);
    less("taciturn", Rate::Talkativeness);
    more("lazy", Rate::Idleness);
    less("hardworking", Rate::Idleness);
    more("gullible", Rate::Swayed);
    less("stubborn", Rate::Swayed);
    more("trusting", Rate::StrangerTrust);
    less("suspicious", Rate::StrangerTrust);
    more("moody", Rate::MoodSwing);
    more("brooding", Rate::HoldingOn);
    more("imaginative", Rate::Vividness);
    less("methodical", Rate::Impulsiveness);
    more("cheerful", Rate::Comfort);
}

/// Out of the box no NPC draws an insult or a sexual word, however many are spawned, and every
/// other trait is held once before any is held twice.
#[test]
fn no_npc_draws_an_insult_or_a_sexual_word() {
    let catalogue = Catalogue::standard();
    let drawable = (0..catalogue.len())
        .filter(|&at| catalogue.draws(catalogue.get(TraitId(at as u16)).unwrap().group()))
        .count();
    let mut entropy = Entropy::new(FixedEntropy::new(11), EntropySettings::default()).unwrap();
    let mut stream = entropy.new_stream();
    let mut tally = TraitTally::default();
    let mut drawn: HashSet<TraitId> = HashSet::new();
    for _ in 0..drawable {
        let mut rng = entropy.rng(&mut stream);
        let which = catalogue.draw(&mut tally, &mut rng).unwrap().which();
        let its_group = catalogue.get(which).unwrap().group();
        assert!(
            its_group != "insult" && its_group != "sexual",
            "{its_group}"
        );
        assert!(
            drawn.insert(which),
            "a trait was drawn twice before all were drawn once"
        );
    }
    assert_eq!(drawn.len(), drawable);
    assert!(drawable > 2_700, "{drawable}");
}
