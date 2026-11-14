//! Living Minds Phase 1 step 2d, build 8, second part: opinions bend, and the gullible take a
//! first opinion from words. The gossip document may have a `rumour` section; with it, what a
//! listener takes of a speaker's regard for a third is scaled by how it fits what the listener
//! already thinks of them (`leaning`), and a gullible listener takes a first opinion of someone
//! it has none of (`DECISIONS.md`, "organic events, build 8").

use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::world::World;
use engine_minds::data::{DataError, WorldSchema};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy, NpcStream};
use engine_minds::episodes::Episodes;
use engine_minds::geography::Geography;
use engine_minds::gossip::{Chat, GossipSettings, Heard, Mind, Rumour, hear, leaning};
use engine_minds::known::{EntityNumbers, KnownEntities};
use engine_minds::places::PlaceFeelings;
use engine_minds::relationships::{Regard, Relationships};
use engine_minds::start::StartState;
use engine_minds::temperament::{Rate, Temper, Temperament, TraitId};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// A regard is kept to 16 bits.
fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 2.0e-4
}

fn geography() -> Geography {
    Geography::parse(
        r#"{ "regions": [ { "name": "home" } ], "links": [],
             "place_feelings": { "rate_per_second": 0 } }"#,
    )
    .unwrap()
}

fn numbers() -> EntityNumbers {
    let geography = geography();
    let world = WorldSchema::parse(r#"{ "kinds": [ { "name": "npc", "max": 8 } ] }"#).unwrap();
    let start = StartState::parse(r#"{ "entities": {} }"#, &world, &geography).unwrap();
    EntityNumbers::new(&geography, &world, &start)
}

/// A fully trusted speaker closes the whole gap and nothing is misheard, so that what a test
/// reads is the rule. Places and knowledge play no part here.
const PLAIN: &str = r#"{
    "chats_per_hour": 6, "stranger_affection": 0.3, "stranger_trust": 0.3,
    "strength": 1, "noise": 0, "share_chance": 0, "calming": 0.2
}"#;

/// The owner's numbers (Nov 14): slant and bend both 1, and a tale retold at 0.7.
const RUMOUR: &str = r#""rumour": { "bend": 1, "slant": 1, "retold": 0.7 }"#;

fn document(section: &str) -> String {
    let plain = PLAIN.trim_end().strip_suffix('}').unwrap();
    format!("{plain}, {section} }}")
}

fn plain() -> GossipSettings {
    GossipSettings::parse(PLAIN).unwrap()
}

fn bending() -> GossipSettings {
    GossipSettings::parse(&document(RUMOUR)).unwrap_or_else(|errors| panic!("{errors:#?}"))
}

fn has(errors: &[DataError], path: &str) -> bool {
    errors
        .iter()
        .any(|error| error.document == "gossip" && error.path == path)
}

// --- the gossip document ---

#[test]
fn the_gossip_document_may_say_how_rumour_goes() {
    assert_eq!(plain().rumour, None);
    assert_eq!(
        bending().rumour,
        Some(Rumour {
            bend: 1.0,
            slant: 1.0,
            retold: 0.7
        })
    );
}

#[test]
fn every_problem_in_how_rumour_goes_is_reported() {
    let errors = GossipSettings::parse(&document(
        r#""rumour": { "bend": -1, "slant": "hard", "retold": 2, "loudly": true }"#,
    ))
    .unwrap_err();
    for path in [
        "rumour.bend",
        "rumour.slant",
        "rumour.retold",
        "rumour.loudly",
    ] {
        assert!(has(&errors, path), "nothing at {path}: {errors:#?}");
    }
    assert_eq!(errors.len(), 4, "{errors:#?}");
    // Each of the three has to be given, and the section has to be an object.
    let errors = GossipSettings::parse(&document(r#""rumour": {}"#)).unwrap_err();
    assert_eq!(errors.len(), 3, "{errors:#?}");
    let errors = GossipSettings::parse(&document(r#""rumour": true"#)).unwrap_err();
    assert!(has(&errors, "rumour") && errors.len() == 1, "{errors:#?}");
}

// --- how word of someone fits what a listener already thinks ---

fn regard(trust: f32, affection: f32, fear: f32) -> Regard {
    Regard {
        trust,
        affection,
        fear,
    }
}

#[test]
fn word_is_taken_by_how_it_fits_what_is_already_thought() {
    let fond = regard(0.5, 0.7, 0.0);
    let afraid = regard(0.0, 0.0, 0.5);
    // Bad word of someone liked is taken at 0.3 and good word at 1.7; of someone feared, bad
    // word at 1.5 and good word at 0.5.
    assert!(close(leaning(fond, false, 1.0), 0.3));
    assert!(close(leaning(fond, true, 1.0), 1.7));
    assert!(close(leaning(afraid, false, 1.0), 1.5));
    assert!(close(leaning(afraid, true, 1.0), 0.5));
    // Someone of whom nothing is thought: as it is said.
    assert_eq!(leaning(Regard::default(), false, 1.0), 1.0);
    // Half as strong a bend, half as far from 1; none, and nothing is bent.
    assert!(close(leaning(fond, false, 0.5), 0.65));
    assert_eq!(leaning(fond, false, 0.0), 1.0);
    // And never below nothing.
    assert_eq!(leaning(regard(1.0, 1.0, 0.0), false, 2.0), 0.0);
}

// --- one direction of a chat ---

struct Marker;
impl Component for Marker {}

struct Npc {
    entity: Entity,
    places: PlaceFeelings,
    known: KnownEntities,
    relationships: Relationships,
    episodes: Episodes,
    temperament: Option<Temperament>,
    stream: NpcStream,
}

/// Ada, who listens; Bob, who speaks and whom she trusts 0.5; and Cyd, whom they speak of.
struct Three {
    entropy: Entropy,
    ada: Npc,
    bob: Npc,
    cyd: Entity,
}

fn three() -> Three {
    let mut entropy = Entropy::new(FixedEntropy::new(7), EntropySettings::default()).unwrap();
    let mut world = World::new();
    let them: Vec<Entity> = (0..3).map(|_| world.spawn(Marker)).collect();
    let mut npc = |entity: Entity| Npc {
        entity,
        places: PlaceFeelings::default(),
        known: KnownEntities::new(&numbers()),
        relationships: Relationships::default(),
        episodes: Episodes::default(),
        temperament: None,
        stream: entropy.new_stream(),
    };
    let (mut ada, bob) = (npc(them[0]), npc(them[1]));
    ada.relationships.set(bob.entity, regard(0.5, 0.0, 0.0));
    Three {
        entropy,
        ada,
        bob,
        cyd: them[2],
    }
}

impl Three {
    fn ada_thinks(&mut self, of_cyd: Regard) {
        self.ada.relationships.set(self.cyd, of_cyd);
    }

    fn bob_thinks(&mut self, of_cyd: Regard) {
        self.bob.relationships.set(self.cyd, of_cyd);
    }

    fn ada_is(&mut self, rate: Rate, value: f32) {
        self.ada.temperament = Some(Temperament::new(
            TraitId(0),
            Temper::NEUTRAL.with(rate, value),
        ));
    }

    /// Ada hears Bob once, and what she then thinks of Cyd.
    fn ada_hears(&mut self, settings: &GossipSettings) -> Option<Regard> {
        let numbers = numbers();
        let chat = Chat {
            settings,
            numbers: &numbers,
            time: geography().at(0.0),
        };
        let heard = Heard {
            entity: self.bob.entity,
            places: self.bob.places.clone(),
            known: self.bob.known.clone(),
            relationships: Some(self.bob.relationships.clone()),
        };
        let ada = &mut self.ada;
        let mut rng = self.entropy.rng(&mut ada.stream);
        let mut mind = Mind {
            entity: ada.entity,
            places: &mut ada.places,
            known: &mut ada.known,
            relationships: Some(&mut ada.relationships),
            episodes: Some(&ada.episodes),
            temperament: ada.temperament.as_ref(),
        };
        hear(&mut mind, &heard, &chat, &mut rng);
        ada.relationships.toward(self.cyd)
    }
}

#[test]
fn bad_word_of_someone_liked_is_taken_less() {
    // Ada is fond of Cyd; Bob thinks little of him. She trusts Bob 0.5, so without the bend
    // she closes half the gap.
    let start = |three: &mut Three| {
        three.ada_thinks(regard(0.5, 0.7, 0.0));
        three.bob_thinks(regard(0.2, 0.2, 0.0));
    };
    let mut unbent = three();
    start(&mut unbent);
    let heard = unbent.ada_hears(&plain()).unwrap();
    assert!(
        close(heard.trust, 0.35) && close(heard.affection, 0.45),
        "{heard:?}"
    );
    // With it she takes bad word of a friend at 0.3 of that: 0.15 of the gap.
    let mut bent = three();
    start(&mut bent);
    let heard = bent.ada_hears(&bending()).unwrap();
    assert!(
        close(heard.trust, 0.455) && close(heard.affection, 0.625),
        "{heard:?}"
    );
}

#[test]
fn bad_word_of_someone_feared_is_taken_more() {
    let mut three = three();
    three.ada_thinks(regard(0.4, 0.0, 0.5));
    three.bob_thinks(regard(0.0, 0.0, 0.5));
    // 1.5 times half the gap in trust: 0.4 - 0.4 x 0.75.
    let heard = three.ada_hears(&bending()).unwrap();
    assert!(close(heard.trust, 0.1), "{heard:?}");
}

#[test]
fn good_word_of_someone_feared_is_taken_less_and_of_someone_liked_more() {
    let mut wary = three();
    wary.ada_thinks(regard(0.0, 0.0, 0.5));
    wary.bob_thinks(regard(0.8, 0.8, 0.5));
    // Half of half the gap.
    let heard = wary.ada_hears(&bending()).unwrap();
    assert!(
        close(heard.trust, 0.2) && close(heard.affection, 0.2),
        "{heard:?}"
    );
    let mut fond = three();
    fond.ada_thinks(regard(0.2, 0.6, 0.0));
    fond.bob_thinks(regard(0.8, 0.8, 0.0));
    // 1.6 times half the gap: 0.8 of it.
    let heard = fond.ada_hears(&bending()).unwrap();
    assert!(
        close(heard.trust, 0.68) && close(heard.affection, 0.76),
        "{heard:?}"
    );
}

#[test]
fn nobody_passes_the_speaker_however_well_the_word_fits() {
    let mut three = three();
    // Ada trusts Bob wholly and fears Cyd wholly: twice the whole gap would pass him.
    three
        .ada
        .relationships
        .set(three.bob.entity, regard(1.0, 0.0, 0.0));
    three.ada_thinks(regard(0.6, 0.0, 1.0));
    three.bob_thinks(regard(0.2, 0.0, 1.0));
    let heard = three.ada_hears(&bending()).unwrap();
    assert!(close(heard.trust, 0.2), "{heard:?}");
}

// --- a first opinion ---

/// Bob fears Cyd and thinks little of him. Ada has never dealt with Cyd.
fn a_tale_of_a_stranger() -> Three {
    let mut three = three();
    three.bob_thinks(regard(0.2, 0.2, 0.6));
    three
}

#[test]
fn someone_ordinary_takes_no_opinion_of_a_stranger_from_words() {
    let mut three = a_tale_of_a_stranger();
    assert_eq!(three.ada_hears(&bending()), None);
    // Nor someone hard to fool.
    let mut shrewd = a_tale_of_a_stranger();
    shrewd.ada_is(Rate::Gullible, 0.5);
    assert_eq!(shrewd.ada_hears(&bending()), None);
    // Nor someone merely easily swayed about those she knows.
    let mut swayed = a_tale_of_a_stranger();
    swayed.ada_is(Rate::Swayed, 2.0);
    assert_eq!(swayed.ada_hears(&bending()), None);
}

#[test]
fn the_gullible_take_one_by_how_gullible_they_are() {
    // Half the way to gullible: half of what her trust in Bob would carry, a quarter of his view.
    let mut half = a_tale_of_a_stranger();
    half.ada_is(Rate::Gullible, 1.5);
    let heard = half.ada_hears(&bending()).expect("a first opinion");
    assert!(
        close(heard.trust, 0.05) && close(heard.affection, 0.05) && close(heard.fear, 0.15),
        "{heard:?}"
    );
    // The most gullible: all of it, half his view.
    let mut wholly = a_tale_of_a_stranger();
    wholly.ada_is(Rate::Gullible, 2.0);
    let heard = wholly.ada_hears(&bending()).expect("a first opinion");
    assert!(
        close(heard.trust, 0.1) && close(heard.affection, 0.1) && close(heard.fear, 0.3),
        "{heard:?}"
    );
}

#[test]
fn without_the_rumour_section_nobody_takes_a_first_opinion() {
    let mut three = a_tale_of_a_stranger();
    three.ada_is(Rate::Gullible, 2.0);
    assert_eq!(three.ada_hears(&plain()), None);
}

#[test]
fn nobody_takes_a_first_opinion_of_themselves_or_of_the_speaker() {
    let mut three = three();
    three.ada_is(Rate::Gullible, 2.0);
    // Ada has no regard for Bob at all now, and Bob thinks things of Ada and of himself.
    three.ada.relationships = Relationships::default();
    let (ada, bob) = (three.ada.entity, three.bob.entity);
    three.bob.relationships.set(ada, regard(0.9, 0.9, 0.0));
    three.bob.relationships.set(bob, regard(0.9, 0.9, 0.0));
    three.ada_hears(&bending());
    assert!(three.ada.relationships.is_empty());
}

#[test]
fn the_section_costs_someone_ordinary_no_draw() {
    // Two listeners with the same stream hear the same tale of a stranger, one under each
    // document. Neither is gullible, so neither draws for it, and their streams stay together.
    let next = |settings: &GossipSettings| {
        let mut three = a_tale_of_a_stranger();
        three.ada_hears(settings);
        three.entropy.rng(&mut three.ada.stream).unit_f32()
    };
    assert_eq!(next(&plain()).to_bits(), next(&bending()).to_bits());
}
