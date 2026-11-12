//! Living Minds: the trait catalogue (`DECISIONS.md`, "Living Minds, the trait catalogue's
//! method" and "the trait catalogue's word groups"). A catalogue is a document: its dimensions
//! and what each does to the 26 rates, its traits with a group and a placement each, how strong
//! a trait may be, and which groups NPCs may draw. These tests use a small catalogue of their
//! own; the one the engine ships is checked in `tests/catalogue_standard.rs`.

use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::catalogue::{Catalogue, TraitTally, give_temperament, tally_traits};
use engine_minds::data::DataError;
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy};
use engine_minds::inspect::inspect;
use engine_minds::temperament::{Rate, Temperament, TraitId};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const SMALL: &str = r#"{
    "format": 1,
    "source": "a test catalogue",
    "strength": 2,
    "drawn": ["temperament", "body"],
    "effects": {
        "VOL": { "fright": 1, "moods_fade": -0.5 },
        "ENT": { "talkativeness": 1, "comfort": 0.5 },
        "SEN": { "road_caution": -1, "fright": -0.5 }
    },
    "traits": [
        ["grumpy", "temperament", "VOL+2 ENT-1"],
        ["cheerful", "temperament", "ENT+3 VOL-1"],
        ["daring", "temperament", "SEN+1 ENT+1"],
        ["tall", "body", "ENT+1 SEN+2"],
        ["lewd", "sexual", "SEN+2 VOL+1"]
    ]
}"#;

const GRUMPY: TraitId = TraitId(0);
const CHEERFUL: TraitId = TraitId(1);
const TALL: TraitId = TraitId(3);
const LEWD: TraitId = TraitId(4);

fn small() -> Catalogue {
    Catalogue::parse(SMALL).unwrap()
}

/// The small catalogue with one piece of its text replaced.
fn changed(from: &str, to: &str) -> Result<Catalogue, Vec<DataError>> {
    assert!(SMALL.contains(from), "{from:?} isn't in the test catalogue");
    Catalogue::parse(&SMALL.replacen(from, to, 1))
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.002
}

fn has(errors: &[DataError], path: &str, part_of_message: &str) -> bool {
    errors
        .iter()
        .any(|error| error.path == path && error.message.contains(part_of_message))
}

fn entropy(seed: u64) -> Entropy {
    Entropy::new(FixedEntropy::new(seed), EntropySettings::default()).unwrap()
}

// --- the document ---

#[test]
fn a_catalogue_names_its_traits_and_their_groups() {
    let catalogue = small();
    assert_eq!(catalogue.len(), 5);
    assert!(!catalogue.is_empty());
    assert_eq!(catalogue.source(), "a test catalogue");
    assert_eq!(catalogue.strength(), 2.0);
    let cheerful = catalogue.get(CHEERFUL).unwrap();
    assert_eq!(cheerful.name(), "cheerful");
    assert_eq!(cheerful.group(), "temperament");
    assert_eq!(catalogue.named("cheerful"), Some(CHEERFUL));
    assert_eq!(catalogue.named("lewd"), Some(LEWD));
    assert_eq!(catalogue.named("nobody"), None);
    assert!(catalogue.get(TraitId(5)).is_none());
    assert_eq!(catalogue.groups(), ["temperament", "body", "sexual"]);
    assert!(catalogue.draws("temperament") && catalogue.draws("body"));
    assert!(!catalogue.draws("sexual"));
    assert!(!catalogue.draws("no such group"));
    assert_eq!(catalogue.temperament(GRUMPY).unwrap().which(), GRUMPY);
}

/// A trait's multipliers come from where it is placed and what each dimension does:
/// - grumpy is VOL+2 ENT-1, so fright 2, moods fade -1, talkativeness -1, comfort -0.5;
/// - those are scaled so every trait has the same overall size (a root mean square of 1 over
///   the 26 rates), which here makes them 4.08, -2.04, -2.04 and -1.02;
/// - a rate at 2 or beyond is multiplied by the strength, one at -2 or beyond divided by it, and
///   between them in proportion: 2, a half, a half, and 2 to the power -0.51.
#[test]
fn a_traits_multipliers_come_from_its_placement() {
    let catalogue = small();
    let grumpy = catalogue.get(GRUMPY).unwrap().temper();
    assert!(close(grumpy.get(Rate::Fright), 2.0));
    assert!(close(grumpy.get(Rate::MoodsFade), 0.5));
    assert!(close(grumpy.get(Rate::Talkativeness), 0.5));
    assert!(
        close(grumpy.get(Rate::Comfort), 0.7023),
        "{}",
        grumpy.get(Rate::Comfort)
    );
    for rate in Rate::ALL {
        let touched = [
            Rate::Fright,
            Rate::MoodsFade,
            Rate::Talkativeness,
            Rate::Comfort,
        ];
        if !touched.contains(&rate) {
            assert_eq!(grumpy.get(rate), 1.0, "{}", rate.name());
        }
    }
}

/// Only the proportions of a placement matter: every trait is scaled to the same overall size.
#[test]
fn a_placement_twice_as_large_is_the_same_trait() {
    let doubled = changed("VOL+2 ENT-1", "VOL+4 ENT-2");
    // Which makes it a different catalogue with the same grumpy.
    let doubled = doubled.unwrap();
    assert_eq!(
        doubled.get(GRUMPY).unwrap().temper(),
        small().get(GRUMPY).unwrap().temper()
    );
}

/// How far a trait may move a rate is a setting: the document's `strength`, and a game can
/// change it. At 1 no trait changes anything.
#[test]
fn the_strength_is_a_setting_a_game_can_change() {
    let mut catalogue = small();
    catalogue.set_strength(1.5);
    assert_eq!(catalogue.strength(), 1.5);
    let grumpy = *catalogue.get(GRUMPY).unwrap().temper();
    assert!(close(grumpy.get(Rate::Fright), 1.5));
    assert!(close(grumpy.get(Rate::MoodsFade), 1.0 / 1.5));
    assert!(
        close(grumpy.get(Rate::Comfort), 0.8132),
        "{}",
        grumpy.get(Rate::Comfort)
    );

    catalogue.set_strength(1.0);
    let grumpy = catalogue.get(GRUMPY).unwrap().temper();
    for rate in Rate::ALL {
        assert_eq!(grumpy.get(rate), 1.0, "{}", rate.name());
    }
    // A strength below 1, or one that isn't a number, is taken as 1.
    catalogue.set_strength(0.5);
    assert_eq!(catalogue.strength(), 1.0);
    catalogue.set_strength(f32::NAN);
    assert_eq!(catalogue.strength(), 1.0);

    let from_document = changed(r#""strength": 2"#, r#""strength": 3"#).unwrap();
    assert!(close(
        from_document
            .get(GRUMPY)
            .unwrap()
            .temper()
            .get(Rate::Fright),
        3.0
    ));
}

#[test]
fn every_problem_in_a_catalogue_is_reported() {
    let cases: [(&str, &str, &str, &str); 14] = [
        (
            r#""fright": 1, "moods_fade""#,
            r#""fright": 1, "no_such_rate""#,
            "effects.VOL.no_such_rate",
            "26 rates",
        ),
        ("VOL+2 ENT-1", "VOL+2 XYZ-1", "traits[0]", "XYZ"),
        ("VOL+2 ENT-1", "VOL2 ENT-1", "traits[0]", "VOL2"),
        ("VOL+2 ENT-1", "VOL+0 ENT-1", "traits[0]", "VOL+0"),
        ("VOL+2 ENT-1", "VOL+2 VOL-1", "traits[0]", "twice"),
        ("VOL+2 ENT-1", "", "traits[0]", "placement"),
        (r#"["cheerful","#, r#"["grumpy","#, "traits[1]", "grumpy"),
        (
            "ENT+3 VOL-1",
            "VOL+4 ENT-2",
            "traits[1]",
            "same multipliers as grumpy",
        ),
        (
            r#""strength": 2"#,
            r#""strength": 0.5"#,
            "strength",
            "1 or more",
        ),
        (
            r#""drawn": ["temperament", "body"]"#,
            r#""drawn": ["temperament", "bodies"]"#,
            "drawn[1]",
            "bodies",
        ),
        (r#""format": 1"#, r#""format": 2"#, "format", "1"),
        (
            r#""source": "a test catalogue","#,
            r#""source": "a test catalogue", "extra": 1,"#,
            "extra",
            "unknown key",
        ),
        (
            r#"["tall", "body", "ENT+1 SEN+2"]"#,
            r#"["tall", "body"]"#,
            "traits[3]",
            "three",
        ),
        (
            r#""fright": 1, "moods_fade": -0.5"#,
            r#""fright": "much""#,
            "effects.VOL.fright",
            "number",
        ),
    ];
    for (from, to, path, message) in cases {
        let errors = changed(from, to)
            .err()
            .unwrap_or_else(|| panic!("replacing {from:?} with {to:?} should be an error"));
        assert!(
            has(&errors, path, message),
            "{from:?} -> {to:?}: {errors:#?}"
        );
    }
    // A dimension that does nothing can't place a trait.
    let errors = Catalogue::parse(
        r#"{
            "format": 1, "source": "x", "strength": 2, "drawn": ["a"],
            "effects": { "NIL": {}, "VOL": { "fright": 1 } },
            "traits": [ ["blank", "a", "NIL+1"], ["jumpy", "a", "VOL+1"] ]
        }"#,
    )
    .unwrap_err();
    assert!(has(&errors, "traits[0]", "changes nothing"), "{errors:#?}");
    // Every problem at once.
    let errors = Catalogue::parse(
        r#"{ "format": 1, "source": "x", "strength": 0, "drawn": [], "effects": {}, "traits": [] }"#,
    )
    .unwrap_err();
    assert!(has(&errors, "strength", "1 or more"), "{errors:#?}");
    assert!(has(&errors, "traits", "at least one"), "{errors:#?}");
}

// --- drawing a trait ---

/// Balance in numbers: a draw is among the traits the fewest NPCs hold, so every trait that may
/// be drawn is held once before any is held twice. A group that isn't drawn never is.
#[test]
fn a_draw_is_among_the_traits_fewest_hold() {
    let catalogue = small();
    let mut entropy = entropy(5);
    let mut stream = entropy.new_stream();
    let mut tally = TraitTally::default();
    let mut drawn = Vec::new();
    for _ in 0..8 {
        let mut rng = entropy.rng(&mut stream);
        drawn.push(catalogue.draw(&mut tally, &mut rng).unwrap().which());
    }
    assert!(!drawn.contains(&LEWD), "{drawn:?}");
    for round in drawn.chunks(4) {
        let mut round = round.to_vec();
        round.sort();
        assert_eq!(
            round,
            [GRUMPY, CHEERFUL, TraitId(2), TALL],
            "each once a round: {drawn:?}"
        );
    }
    assert_ne!(drawn[..4], drawn[4..], "the order is drawn, not fixed");
    for trait_id in [GRUMPY, CHEERFUL, TraitId(2), TALL] {
        assert_eq!(tally.held(trait_id), 2);
    }
    assert_eq!(tally.held(LEWD), 0);

    // Three already hold grumpy: the next three draws are the others.
    let mut tally = TraitTally::default();
    for _ in 0..3 {
        tally.add(GRUMPY);
    }
    for _ in 0..3 {
        let mut rng = entropy.rng(&mut stream);
        assert_ne!(
            catalogue.draw(&mut tally, &mut rng).unwrap().which(),
            GRUMPY
        );
    }
}

/// The same entropy gives the same draws.
#[test]
fn draws_repeat_with_the_same_entropy() {
    let catalogue = small();
    let run = || {
        let mut entropy = entropy(9);
        let mut stream = entropy.new_stream();
        let mut tally = TraitTally::default();
        (0..6)
            .map(|_| {
                let mut rng = entropy.rng(&mut stream);
                catalogue.draw(&mut tally, &mut rng).unwrap().which()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(run(), run());
}

/// A game says which groups its NPCs may draw.
#[test]
fn a_game_chooses_the_groups_that_are_drawn() {
    let mut catalogue = small();
    assert!(catalogue.set_drawn("sexual", true));
    assert!(catalogue.set_drawn("temperament", false));
    assert!(catalogue.set_drawn("body", false));
    assert!(!catalogue.set_drawn("no such group", true));
    let mut entropy = entropy(5);
    let mut stream = entropy.new_stream();
    let mut tally = TraitTally::default();
    for _ in 0..3 {
        let mut rng = entropy.rng(&mut stream);
        assert_eq!(catalogue.draw(&mut tally, &mut rng).unwrap().which(), LEWD);
    }
    // With no group drawn there is nothing to draw.
    catalogue.set_drawn("sexual", false);
    let mut rng = entropy.rng(&mut stream);
    assert!(catalogue.draw(&mut tally, &mut rng).is_none());
}

// --- in a world ---

fn world() -> World {
    let mut world = World::new();
    world.insert_resource(small());
    world.insert_resource(TraitTally::default());
    world.insert_resource(entropy(3));
    world
}

/// The one call a game makes when it spawns an NPC: a trait is drawn from the NPC's own stream
/// and given to it.
#[test]
fn an_npc_is_given_a_drawn_temperament() {
    let mut world = world();
    let mut given = Vec::new();
    for _ in 0..4 {
        let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
        let npc = world.spawn(stream);
        let which = give_temperament(&mut world, npc).unwrap();
        assert_eq!(world.get::<Temperament>(npc).unwrap().which(), which);
        given.push(which);
    }
    given.sort();
    assert_eq!(
        given,
        [GRUMPY, CHEERFUL, TraitId(2), TALL],
        "four NPCs, four traits"
    );
    assert_eq!(world.resource::<TraitTally>().unwrap().held(GRUMPY), 1);
}

#[test]
fn giving_a_temperament_needs_the_catalogue_the_tally_and_a_stream() {
    // No stream of its own.
    let mut world = world();
    let npc = world.spawn(engine_minds::places::Whereabouts(
        engine_minds::geography::RegionId(0),
    ));
    assert!(give_temperament(&mut world, npc).is_none());
    assert!(world.get::<Temperament>(npc).is_none());

    // No catalogue.
    let mut world = World::new();
    world.insert_resource(TraitTally::default());
    world.insert_resource(entropy(3));
    let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
    let npc = world.spawn(stream);
    assert!(give_temperament(&mut world, npc).is_none());

    // An entity that is gone.
    let mut world = self::world();
    let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
    let gone = world.spawn(stream);
    world.despawn(gone);
    assert!(give_temperament(&mut world, gone).is_none());
    assert_eq!(world.resource::<TraitTally>().unwrap().held(GRUMPY), 0);
}

/// The tally is of the living: a system counts again each step, so a trait whose holders are
/// gone becomes the one to draw.
#[test]
fn the_tally_counts_living_holders() {
    let mut world = world();
    let mut schedule = Schedule::new();
    schedule.add(tally_traits.in_set("minds.temperament"));
    schedule.build(&mut world).unwrap();
    let mut npcs = Vec::new();
    for _ in 0..4 {
        let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
        let npc = world.spawn(stream);
        let which = give_temperament(&mut world, npc).unwrap();
        npcs.push((npc, which));
    }
    let (gone, its_trait) = npcs[1];
    world.despawn(gone);
    schedule.run(&mut world);
    assert_eq!(world.resource::<TraitTally>().unwrap().held(its_trait), 0);
    for &(_, which) in npcs.iter().filter(|(npc, _)| *npc != gone) {
        assert_eq!(world.resource::<TraitTally>().unwrap().held(which), 1);
    }
    // The next NPC gets the trait nobody now holds.
    let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
    let newcomer = world.spawn(stream);
    assert_eq!(give_temperament(&mut world, newcomer), Some(its_trait));
}

/// The inspector names an NPC's trait and its group, from the catalogue.
#[test]
fn the_inspector_names_an_npcs_trait() {
    let mut world = world();
    let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
    let npc = world.spawn(stream);
    let which = give_temperament(&mut world, npc).unwrap();
    let name = small().get(which).unwrap().name().to_owned();
    let group = small().get(which).unwrap().group().to_owned();
    let view = inspect(&world, npc).unwrap();
    assert_eq!(view.temperament, Some((name.clone(), group.clone())));
    assert!(
        view.lines().contains(&format!("trait: {name} ({group})")),
        "{:?}",
        view.lines()
    );
    assert!(
        view.to_json().contains(&format!(
            r#""temperament":{{"trait":"{name}","group":"{group}"}}"#
        )),
        "{}",
        view.to_json()
    );
}
