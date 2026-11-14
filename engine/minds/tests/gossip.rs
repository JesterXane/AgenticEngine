//! Living Minds Phase 0 step 8: the gossip part. The gossip document, the blend and its bounds, one
//! direction of a chat (`hear`), and the `socialize` system that draws who chats with whom.

use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::schedule::{IntoSystem, Schedule};
use engine_ecs::world::World;
use engine_minds::Part;
use engine_minds::data::{DataError, WorldSchema};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy, NpcStream};
use engine_minds::episodes::{Episode, Episodes};
use engine_minds::feelings::GameTime;
use engine_minds::geography::{Geography, RegionId};
use engine_minds::gossip::{
    Chat, ChattedAt, GossipSettings, GossipTally, Heard, Mind, blend, hear, socialize,
};
use engine_minds::known::{EntityNumber, EntityNumbers, KnownEntities};
use engine_minds::places::{PlaceFeelings, PlaceTime, Whereabouts};
use engine_minds::relationships::{Regard, Relationships};
use engine_minds::senses::{Census, SENSES_SET, take_census};
use engine_minds::start::StartState;
use engine_minds::temperament::{Rate, Temper, Temperament, TraitId, set_temperament};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const MILL: RegionId = RegionId(0);
const MARKET: RegionId = RegionId(1);
const HOME: RegionId = RegionId(2);

/// A place feeling is kept to about 6 in 100,000, and a regard to 16 bits.
const KEPT: f32 = 2.0e-4;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= KEPT
}

fn geography() -> Geography {
    Geography::parse(
        r#"{
            "regions": [ { "name": "mill" }, { "name": "market" }, { "name": "home" } ],
            "links": [],
            "place_feelings": { "rate_per_second": 0 }
        }"#,
    )
    .unwrap()
}

/// Three regions, numbers 0 to 2, then room for 100 NPCs, the first five named.
fn numbers() -> EntityNumbers {
    let geography = geography();
    let world = WorldSchema::parse(r#"{ "kinds": [ { "name": "npc", "max": 100 } ] }"#).unwrap();
    let start = StartState::parse(
        r#"{ "entities": { "npc": ["ada", "bob", "cyd", "dee", "eve"] } }"#,
        &world,
        &geography,
    )
    .unwrap();
    EntityNumbers::new(&geography, &world, &start)
}

/// Place feelings that never fade, so a test reads exactly what gossip did.
fn now() -> PlaceTime {
    geography().at(0.0)
}

fn settings(text: &str) -> GossipSettings {
    GossipSettings::parse(text).unwrap()
}

/// No noise, no chance: a listener takes half the gap from a speaker it fully trusts.
fn plain() -> GossipSettings {
    GossipSettings {
        chats_per_hour: 1.0,
        stranger_affection: 0.0,
        stranger_trust: 0.0,
        strength: 0.5,
        noise: 0.0,
        share_chance: 0.0,
        calming: 1.0,
        rumour: None,
    }
}

fn entropy(seed: u64) -> Entropy {
    Entropy::new(FixedEntropy::new(seed), EntropySettings::default()).unwrap()
}

fn has(errors: &[DataError], path: &str, part_of_message: &str) -> bool {
    errors
        .iter()
        .any(|error| error.path == path && error.message.contains(part_of_message))
}

fn report(errors: &[DataError]) -> Vec<String> {
    errors
        .iter()
        .map(|error| format!("{}: {}", error.path, error.message))
        .collect()
}

struct Marker;
impl Component for Marker {}

/// `count` live entities, to stand for NPCs.
fn people(count: usize) -> Vec<Entity> {
    let mut world = World::new();
    (0..count).map(|_| world.spawn(Marker)).collect()
}

/// One NPC's gossip state, owned, for the tests that call `hear` directly.
struct Npc {
    entity: Entity,
    places: PlaceFeelings,
    known: KnownEntities,
    relationships: Relationships,
    episodes: Episodes,
    temperament: Option<Temperament>,
    stream: NpcStream,
}

impl Npc {
    fn new(entity: Entity, entropy: &mut Entropy) -> Npc {
        Npc {
            entity,
            places: PlaceFeelings::default(),
            known: KnownEntities::new(&numbers()),
            relationships: Relationships::default(),
            episodes: Episodes::default(),
            temperament: None,
            stream: entropy.new_stream(),
        }
    }

    fn knows_region(&mut self, region: RegionId) {
        self.known.learn(EntityNumber(u32::from(region.0)));
    }

    fn feels(&mut self, region: RegionId, feeling: f32) {
        self.knows_region(region);
        self.places.set(region, feeling, now());
    }

    fn feeling(&self, region: RegionId) -> f32 {
        self.places.feeling(region, now())
    }

    fn trusts(&mut self, other: &Npc, trust: f32) {
        self.relationships.set(
            other.entity,
            Regard {
                trust,
                ..Regard::default()
            },
        );
    }

    fn heard(&self) -> Heard {
        Heard {
            entity: self.entity,
            places: self.places.clone(),
            known: self.known.clone(),
            relationships: Some(self.relationships.clone()),
        }
    }

    /// This NPC listens to `speaker` once.
    fn hears(&mut self, speaker: &Npc, settings: &GossipSettings, entropy: &Entropy) {
        self.hears_at(speaker, settings, entropy, 0.0);
    }

    /// This NPC listens to `speaker` once, at game time `seconds`.
    fn hears_at(
        &mut self,
        speaker: &Npc,
        settings: &GossipSettings,
        entropy: &Entropy,
        seconds: f64,
    ) {
        let numbers = numbers();
        let chat = Chat {
            settings,
            numbers: &numbers,
            time: geography().at(seconds),
        };
        let heard = speaker.heard();
        let mut rng = entropy.rng(&mut self.stream);
        let mut mind = Mind {
            entity: self.entity,
            places: &mut self.places,
            known: &mut self.known,
            relationships: Some(&mut self.relationships),
            episodes: Some(&self.episodes),
            temperament: self.temperament.as_ref(),
        };
        hear(&mut mind, &heard, &chat, &mut rng);
    }
}

/// A witness who fears the mill, and a listener who knows of the mill and feels nothing.
fn witness_and_listener(entropy: &mut Entropy) -> (Npc, Npc) {
    let them = people(2);
    let mut witness = Npc::new(them[0], entropy);
    witness.feels(MILL, -0.8);
    let mut listener = Npc::new(them[1], entropy);
    listener.knows_region(MILL);
    (witness, listener)
}

// --- the gossip document ---

#[test]
fn the_gossip_document_gives_seven_values() {
    let gossip = settings(
        r#"{
            "chats_per_hour": 2,
            "stranger_affection": 0.05,
            "stranger_trust": 0.1,
            "strength": 0.5,
            "noise": 0.3,
            "share_chance": 0.25,
            "calming": 0.4
        }"#,
    );
    assert_eq!(gossip.chats_per_hour, 2.0);
    assert_eq!(gossip.stranger_affection, 0.05);
    assert_eq!(gossip.stranger_trust, 0.1);
    assert_eq!(gossip.strength, 0.5);
    assert_eq!(gossip.noise, 0.3);
    assert_eq!(gossip.share_chance, 0.25);
    assert_eq!(gossip.calming, 0.4);
}

/// No engine defaults: a game states its own values, and the harness tunes them.
#[test]
fn every_gossip_value_is_required() {
    let errors = GossipSettings::parse("{}").unwrap_err();
    for key in [
        "chats_per_hour",
        "stranger_affection",
        "stranger_trust",
        "strength",
        "noise",
        "share_chance",
        "calming",
    ] {
        assert!(has(&errors, key, "missing"), "{key}: {errors:?}");
    }
    assert_eq!(errors.len(), 7, "{:#?}", report(&errors));
    assert!(errors.iter().all(|error| error.document == "gossip"));
}

#[test]
fn every_gossip_value_has_to_be_in_range() {
    let errors = GossipSettings::parse(
        r#"{
            "chats_per_hour": -1,
            "stranger_affection": 1.5,
            "stranger_trust": -0.1,
            "strength": 2,
            "noise": 1.01,
            "share_chance": "often",
            "calming": 1.2,
            "volume": 11
        }"#,
    )
    .unwrap_err();
    assert!(has(&errors, "chats_per_hour", "0 or more"), "{errors:?}");
    assert!(has(&errors, "stranger_affection", "0 to 1"), "{errors:?}");
    assert!(has(&errors, "stranger_trust", "0 to 1"), "{errors:?}");
    assert!(has(&errors, "strength", "0 to 1"), "{errors:?}");
    assert!(has(&errors, "noise", "0 to 1"), "{errors:?}");
    assert!(has(&errors, "share_chance", "0 to 1"), "{errors:?}");
    assert!(has(&errors, "calming", "0 to 1"), "{errors:?}");
    assert!(has(&errors, "volume", "unknown"), "{errors:?}");
    assert_eq!(errors.len(), 8, "{:#?}", report(&errors));
}

// --- the blend ---

#[test]
fn a_blend_moves_a_listener_toward_a_speaker_by_the_weight() {
    assert_eq!(blend(0.0, 1.0, 0.5, 0.0, 0.3), 0.5);
    assert_eq!(blend(0.2, -0.6, 0.25, 0.0, -0.9), 0.0);
    assert_eq!(blend(0.4, -0.6, 0.0, 0.5, 1.0), 0.4, "no weight, no change");
    assert_eq!(
        blend(0.4, -0.6, 1.0, 0.0, 0.0),
        -0.6,
        "full weight is the speaker's"
    );
}

/// The noise scales how much of the gap is taken: overstated at +1, understated at −1.
#[test]
fn noise_scales_the_share_of_the_gap_taken() {
    assert_eq!(blend(0.0, 1.0, 0.5, 0.5, 1.0), 0.75);
    assert_eq!(blend(0.0, 1.0, 0.5, 0.5, -1.0), 0.25);
    assert_eq!(blend(0.0, 1.0, 0.5, 0.5, 0.0), 0.5);
}

#[test]
fn two_who_agree_stay_settled_whatever_the_noise() {
    for u in [-1.0, -0.3, 0.0, 0.9] {
        assert_eq!(blend(-0.7, -0.7, 1.0, 1.0, u), -0.7);
    }
}

/// Gate 0's check, gossip blending stays within bounds: a result lies between the listener's
/// value and the speaker's, passing the speaker's by no more than the noise's share of the gap.
#[test]
fn a_blend_stays_within_its_bounds() {
    let mut entropy = entropy(21);
    let mut stream = entropy.new_stream();
    let mut rng = entropy.rng(&mut stream);
    for _ in 0..20_000 {
        let listener = rng.unit_f32() * 2.0 - 1.0;
        let speaker = rng.unit_f32() * 2.0 - 1.0;
        let weight = rng.unit_f32();
        let noise = rng.unit_f32();
        let u = rng.unit_f32() * 2.0 - 1.0;
        let result = blend(listener, speaker, weight, noise, u);
        let furthest = speaker + noise * (speaker - listener);
        let (low, high) = (listener.min(furthest), listener.max(furthest));
        assert!(
            (low - 1.0e-6..=high + 1.0e-6).contains(&result),
            "{listener} toward {speaker}, weight {weight}, noise {noise}, u {u}: {result}"
        );
    }
}

// --- one direction of a chat ---

#[test]
fn a_fully_trusted_speaker_closes_strength_of_the_gap() {
    let mut entropy = entropy(1);
    let (witness, mut listener) = witness_and_listener(&mut entropy);
    listener.trusts(&witness, 1.0);
    listener.hears(&witness, &plain(), &entropy);
    assert!(
        close(listener.feeling(MILL), -0.4),
        "{}",
        listener.feeling(MILL)
    );
    assert!(close(witness.feeling(MILL), -0.8), "hearing is one way");
}

/// The spec's scenario: who hears of the attack avoids the mill less than who saw it.
#[test]
fn a_listener_fears_less_than_the_witness_however_often_it_hears() {
    let mut entropy = entropy(1);
    let (witness, mut listener) = witness_and_listener(&mut entropy);
    listener.trusts(&witness, 0.6);
    for _ in 0..50 {
        listener.hears(&witness, &plain(), &entropy);
        assert!(listener.feeling(MILL) > witness.feeling(MILL) - KEPT);
    }
    assert!(
        listener.feeling(MILL) < -0.7,
        "it comes to nearly the witness's fear"
    );
}

#[test]
fn a_speaker_is_believed_as_far_as_it_is_trusted() {
    let mut entropy = entropy(1);
    let (witness, mut listener) = witness_and_listener(&mut entropy);
    listener.trusts(&witness, 0.5);
    listener.hears(&witness, &plain(), &entropy);
    // weight = strength 0.5 x trust 0.5.
    assert!(
        close(listener.feeling(MILL), -0.2),
        "{}",
        listener.feeling(MILL)
    );
}

#[test]
fn a_stranger_is_believed_as_far_as_the_floor() {
    let mut entropy = entropy(1);
    let (witness, mut listener) = witness_and_listener(&mut entropy);
    let mut with_floor = plain();
    with_floor.stranger_trust = 0.2;
    listener.hears(&witness, &with_floor, &entropy);
    assert!(
        close(listener.feeling(MILL), -0.08),
        "{}",
        listener.feeling(MILL)
    );
}

/// With a floor of 0 the rule is the spec's sentence: nothing is taken from the untrusted.
#[test]
fn with_no_floor_a_stranger_changes_nothing() {
    let mut entropy = entropy(1);
    let (witness, mut listener) = witness_and_listener(&mut entropy);
    let before = listener.stream.clone();
    listener.hears(&witness, &plain(), &entropy);
    assert_eq!(listener.feeling(MILL), 0.0);
    assert_eq!(listener.stream, before, "and nothing is drawn");
}

#[test]
fn trust_above_the_floor_is_used_as_it_is() {
    let mut entropy = entropy(1);
    let (witness, mut listener) = witness_and_listener(&mut entropy);
    let mut with_floor = plain();
    with_floor.stranger_trust = 0.2;
    listener.trusts(&witness, 1.0);
    listener.hears(&witness, &with_floor, &entropy);
    assert!(
        close(listener.feeling(MILL), -0.4),
        "{}",
        listener.feeling(MILL)
    );
}

/// A speaker says nothing about a place it has never heard of, whatever it somehow feels.
#[test]
fn a_speaker_passes_on_nothing_about_a_place_it_does_not_know() {
    let mut entropy = entropy(1);
    let them = people(2);
    let mut speaker = Npc::new(them[0], &mut entropy);
    speaker.places.set(MILL, -0.8, now());
    let mut listener = Npc::new(them[1], &mut entropy);
    listener.knows_region(MILL);
    listener.feels(HOME, 0.6);
    listener.trusts(&speaker, 1.0);
    listener.hears(&speaker, &plain(), &entropy);
    assert_eq!(listener.feeling(MILL), 0.0);
    // And the speaker's ignorance of the listener's home doesn't dilute the listener's comfort.
    assert!(close(listener.feeling(HOME), 0.6));
}

/// A listener can't come to fear a place it has never heard of.
#[test]
fn a_listener_takes_no_feeling_about_a_place_it_was_not_told_of() {
    let mut entropy = entropy(1);
    let them = people(2);
    let mut witness = Npc::new(them[0], &mut entropy);
    witness.feels(MILL, -0.8);
    let mut listener = Npc::new(them[1], &mut entropy);
    listener.trusts(&witness, 1.0);
    listener.hears(&witness, &plain(), &entropy);
    assert!(!listener.known.knows(EntityNumber(0)), "share_chance is 0");
    assert_eq!(listener.feeling(MILL), 0.0);
}

#[test]
fn a_listener_told_of_a_place_learns_it_and_takes_the_feeling() {
    let mut entropy = entropy(1);
    let them = people(2);
    let mut witness = Npc::new(them[0], &mut entropy);
    witness.feels(MILL, -0.8);
    let mut listener = Npc::new(them[1], &mut entropy);
    listener.trusts(&witness, 1.0);
    let mut telling = plain();
    telling.share_chance = 1.0;
    listener.hears(&witness, &telling, &entropy);
    assert!(listener.known.knows(EntityNumber(0)));
    assert!(
        close(listener.feeling(MILL), -0.4),
        "{}",
        listener.feeling(MILL)
    );
}

/// Known entities spread to strangers too: knowing of something needs no trust.
#[test]
fn everything_a_speaker_knows_is_passed_on_at_a_chance_of_one() {
    let mut entropy = entropy(1);
    let them = people(2);
    let mut speaker = Npc::new(them[0], &mut entropy);
    for number in [0, 2, 3, 7, 50, 102] {
        speaker.known.learn(EntityNumber(number));
    }
    let mut listener = Npc::new(them[1], &mut entropy);
    let mut telling = plain();
    telling.share_chance = 1.0;
    listener.hears(&speaker, &telling, &entropy);
    assert_eq!(listener.known, speaker.known);
}

#[test]
fn about_the_share_chance_of_what_a_speaker_knows_is_passed_on() {
    let mut entropy = entropy(5);
    let them = people(2);
    let mut speaker = Npc::new(them[0], &mut entropy);
    for number in 3..103 {
        speaker.known.learn(EntityNumber(number));
    }
    let mut listener = Npc::new(them[1], &mut entropy);
    let mut telling = plain();
    telling.share_chance = 0.25;
    listener.hears(&speaker, &telling, &entropy);
    let learned = listener.known.count();
    assert!(
        (12..=40).contains(&learned),
        "{learned} of 100 at a chance of 0.25"
    );
    // One draw for each entity the speaker knew and the listener didn't.
    assert_eq!(listener.stream.position(), 100);
}

#[test]
fn nothing_a_listener_knows_is_unlearned() {
    let mut entropy = entropy(1);
    let them = people(2);
    let speaker = Npc::new(them[0], &mut entropy);
    let mut listener = Npc::new(them[1], &mut entropy);
    listener.knows_region(HOME);
    let mut telling = plain();
    telling.share_chance = 1.0;
    listener.hears(&speaker, &telling, &entropy);
    assert!(listener.known.knows(EntityNumber(2)));
}

// --- regard for others ---

fn regard(trust: f32, affection: f32, fear: f32) -> Regard {
    Regard {
        trust,
        affection,
        fear,
    }
}

#[test]
fn regard_for_someone_both_know_moves_toward_the_speakers() {
    let mut entropy = entropy(1);
    let them = people(3);
    let cyd = them[2];
    let mut speaker = Npc::new(them[0], &mut entropy);
    speaker.relationships.set(cyd, regard(0.1, 0.2, 0.9));
    let mut listener = Npc::new(them[1], &mut entropy);
    listener.relationships.set(cyd, regard(0.7, 0.6, 0.1));
    listener.trusts(&speaker, 1.0);
    listener.hears(&speaker, &plain(), &entropy);

    let now_felt = listener.relationships.toward(cyd).unwrap();
    assert!(close(now_felt.trust, 0.4), "{now_felt:?}");
    assert!(close(now_felt.affection, 0.4), "{now_felt:?}");
    assert!(close(now_felt.fear, 0.5), "{now_felt:?}");
    assert_eq!(
        speaker.relationships.toward(cyd),
        Some(kept(regard(0.1, 0.2, 0.9)))
    );
}

/// What a 16-bit slot gives back for a regard that was set.
fn kept(regard: Regard) -> Regard {
    let mut relationships = Relationships::default();
    let someone = people(1)[0];
    relationships.set(someone, regard);
    relationships.toward(someone).unwrap()
}

/// Gossip never opens a relationship slot, so it never evicts one.
#[test]
fn hearing_of_someone_unknown_opens_no_slot() {
    let mut entropy = entropy(1);
    let them = people(3);
    let cyd = them[2];
    let mut speaker = Npc::new(them[0], &mut entropy);
    speaker.relationships.set(cyd, regard(0.1, 0.2, 0.9));
    let mut listener = Npc::new(them[1], &mut entropy);
    listener.trusts(&speaker, 1.0);
    listener.hears(&speaker, &plain(), &entropy);
    assert_eq!(listener.relationships.toward(cyd), None);
    assert_eq!(
        listener.relationships.len(),
        1,
        "only its trust in the speaker"
    );
}

/// The speaker's view of the listener, and the listener's of the speaker, aren't third parties.
#[test]
fn how_the_two_regard_each_other_is_not_gossiped() {
    let mut entropy = entropy(1);
    let them = people(2);
    let mut speaker = Npc::new(them[0], &mut entropy);
    let mut listener = Npc::new(them[1], &mut entropy);
    speaker
        .relationships
        .set(listener.entity, regard(0.0, 0.0, 1.0));
    speaker
        .relationships
        .set(speaker.entity, regard(1.0, 1.0, 0.0));
    listener
        .relationships
        .set(speaker.entity, regard(1.0, 0.5, 0.0));
    listener
        .relationships
        .set(listener.entity, regard(0.3, 0.3, 0.3));
    let before = listener.relationships.clone();
    listener.hears(&speaker, &plain(), &entropy);
    assert_eq!(listener.relationships, before);
}

#[test]
fn a_listener_with_no_relationships_part_still_hears_of_places() {
    let mut entropy = entropy(1);
    let (witness, mut listener) = witness_and_listener(&mut entropy);
    let mut with_floor = plain();
    with_floor.stranger_trust = 1.0;
    let numbers = numbers();
    let chat = Chat {
        settings: &with_floor,
        numbers: &numbers,
        time: now(),
    };
    let mut heard = witness.heard();
    heard.relationships = None;
    let mut rng = entropy.rng(&mut listener.stream);
    let mut mind = Mind {
        entity: listener.entity,
        places: &mut listener.places,
        known: &mut listener.known,
        relationships: None,
        episodes: None,
        temperament: None,
    };
    hear(&mut mind, &heard, &chat, &mut rng);
    drop(rng);
    assert!(
        close(listener.feeling(MILL), -0.4),
        "{}",
        listener.feeling(MILL)
    );
}

/// At full strength and full noise a result can pass the speaker's value, and still stays in range.
#[test]
fn everything_stays_in_range_under_the_loudest_gossip() {
    let mut entropy = entropy(8);
    let them = people(3);
    let cyd = them[2];
    let loud = GossipSettings {
        chats_per_hour: 1.0,
        stranger_affection: 1.0,
        stranger_trust: 1.0,
        strength: 1.0,
        noise: 1.0,
        share_chance: 1.0,
        calming: 1.0,
        rumour: None,
    };
    let mut a = Npc::new(them[0], &mut entropy);
    let mut b = Npc::new(them[1], &mut entropy);
    a.feels(MILL, -1.0);
    a.feels(HOME, 1.0);
    b.feels(MILL, 1.0);
    b.feels(MARKET, -1.0);
    a.relationships.set(cyd, regard(1.0, 0.0, 1.0));
    b.relationships.set(cyd, regard(0.0, 1.0, 0.0));
    for _ in 0..200 {
        a.hears(&b, &loud, &entropy);
        b.hears(&a, &loud, &entropy);
        for npc in [&a, &b] {
            for region in [MILL, MARKET, HOME] {
                assert!((-1.0..=1.0).contains(&npc.feeling(region)));
            }
            let felt = npc.relationships.toward(cyd).unwrap();
            for value in [felt.trust, felt.affection, felt.fear] {
                assert!((0.0..=1.0).contains(&value), "{felt:?}");
            }
        }
    }
}

// --- the socialize system ---

/// A village: its resources, the gossip system, and nobody yet.
fn village(gossip: GossipSettings, seed: u64) -> (World, Schedule) {
    let mut world = World::new();
    world.insert_resource(GameTime { seconds: 0.0 });
    world.insert_resource(gossip);
    world.insert_resource(geography());
    world.insert_resource(numbers());
    world.insert_resource(entropy(seed));
    world.insert_resource(GossipTally::default());
    world.insert_resource(Census::default());
    let mut schedule = Schedule::new();
    schedule.add(take_census.in_set(SENSES_SET));
    schedule.add(
        socialize
            .in_set(Part::Gossip.set_name())
            .after("take_census"),
    );
    schedule.build(&mut world).unwrap();
    (world, schedule)
}

/// Spawns an NPC with the whole gossip part, in `region`, knowing of that region.
fn villager(world: &mut World, region: RegionId) -> Entity {
    let numbers = numbers();
    let mut known = KnownEntities::new(&numbers);
    known.learn(numbers.of_region(region).unwrap());
    let stream = world.resource_mut::<Entropy>().unwrap().new_stream();
    world.spawn((
        Whereabouts(region),
        ChattedAt(0.0),
        stream,
        PlaceFeelings::default(),
        known,
        Relationships::default(),
    ))
}

fn fear_the_mill(world: &mut World, npc: Entity, fear: f32) {
    world
        .get_mut::<KnownEntities>(npc)
        .unwrap()
        .learn(EntityNumber(0));
    world
        .get_mut::<PlaceFeelings>(npc)
        .unwrap()
        .set(MILL, fear, now());
}

fn mill_feeling(world: &World, npc: Entity) -> f32 {
    world
        .get::<PlaceFeelings>(npc)
        .unwrap()
        .feeling(MILL, now())
}

fn run_for(world: &mut World, schedule: &mut Schedule, seconds: f64, tick: f64) {
    let start = world.resource::<GameTime>().unwrap().seconds;
    let ticks = (seconds / tick).round() as u32;
    for step in 1..=ticks {
        world.resource_mut::<GameTime>().unwrap().seconds = start + f64::from(step) * tick;
        schedule.run(world);
    }
}

fn chats(world: &World) -> u64 {
    world.resource::<GossipTally>().unwrap().chats
}

/// Talkative strangers who believe each other a little and tell everything they know.
fn talkative() -> GossipSettings {
    GossipSettings {
        chats_per_hour: 6.0,
        stranger_affection: 0.5,
        stranger_trust: 0.3,
        strength: 0.5,
        noise: 0.2,
        share_chance: 1.0,
        calming: 1.0,
        rumour: None,
    }
}

/// The showcase's heart: fear of the mill reaches someone who never saw the wolf.
#[test]
fn fear_spreads_from_a_witness_to_someone_in_the_same_region() {
    let (mut world, mut schedule) = village(talkative(), 3);
    let witness = villager(&mut world, MARKET);
    let listener = villager(&mut world, MARKET);
    fear_the_mill(&mut world, witness, -0.9);
    assert!(
        !world
            .get::<KnownEntities>(listener)
            .unwrap()
            .knows(EntityNumber(0))
    );

    run_for(&mut world, &mut schedule, 4.0 * 3600.0, 10.0);

    assert!(chats(&world) > 0);
    assert!(
        world
            .get::<KnownEntities>(listener)
            .unwrap()
            .knows(EntityNumber(0))
    );
    let (heard, saw) = (
        mill_feeling(&world, listener),
        mill_feeling(&world, witness),
    );
    assert!(heard < -0.1, "the listener fears the mill: {heard}");
    assert!(saw < -0.1, "the witness still does: {saw}");
}

#[test]
fn npcs_in_different_regions_never_chat() {
    let (mut world, mut schedule) = village(talkative(), 3);
    let witness = villager(&mut world, MARKET);
    let far_away = villager(&mut world, HOME);
    fear_the_mill(&mut world, witness, -0.9);
    run_for(&mut world, &mut schedule, 4.0 * 3600.0, 10.0);
    assert_eq!(chats(&world), 0);
    assert_eq!(mill_feeling(&world, far_away), 0.0);
    assert!(
        !world
            .get::<KnownEntities>(far_away)
            .unwrap()
            .knows(EntityNumber(0))
    );
}

#[test]
fn a_chat_rate_of_zero_means_no_gossip() {
    let mut silent = talkative();
    silent.chats_per_hour = 0.0;
    let (mut world, mut schedule) = village(silent, 3);
    let witness = villager(&mut world, MARKET);
    let listener = villager(&mut world, MARKET);
    fear_the_mill(&mut world, witness, -0.9);
    run_for(&mut world, &mut schedule, 24.0 * 3600.0, 60.0);
    assert_eq!(chats(&world), 0);
    assert_eq!(mill_feeling(&world, listener), 0.0);
}

/// With strangers weighted at 0, an NPC only starts chats with those it has affection for.
#[test]
fn a_partner_is_drawn_by_affection() {
    let mut choosy = talkative();
    choosy.stranger_affection = 0.0;
    let (mut world, mut schedule) = village(choosy, 3);
    let witness = villager(&mut world, MARKET);
    let friend = villager(&mut world, MARKET);
    let stranger = villager(&mut world, MARKET);
    fear_the_mill(&mut world, witness, -0.9);
    world
        .get_mut::<Relationships>(witness)
        .unwrap()
        .set(friend, regard(0.0, 1.0, 0.0));

    run_for(&mut world, &mut schedule, 4.0 * 3600.0, 10.0);

    assert!(chats(&world) > 0);
    assert!(
        mill_feeling(&world, friend) < -0.05,
        "{}",
        mill_feeling(&world, friend)
    );
    assert_eq!(mill_feeling(&world, stranger), 0.0);
    assert!(
        !world
            .get::<KnownEntities>(stranger)
            .unwrap()
            .knows(EntityNumber(0))
    );
}

/// The clock is in game time, so a crowd ticked every minute chats about as much as one ticked
/// once a second, the Mid and Far tiers' rates: 20 NPCs at 6 chats an hour each start about 120
/// chats in an hour. (A 10 Hz run of the same hour passed too, and took 7 s in a debug build.)
#[test]
fn the_amount_of_gossip_does_not_depend_on_the_tick_rate() {
    let count = |tick: f64| -> u64 {
        let (mut world, mut schedule) = village(talkative(), 11);
        for _ in 0..20 {
            villager(&mut world, MARKET);
        }
        run_for(&mut world, &mut schedule, 3600.0, tick);
        chats(&world)
    };
    let (fast, slow) = (count(1.0), count(60.0));
    assert!((75..=165).contains(&fast), "ticked every second: {fast}");
    assert!((75..=165).contains(&slow), "ticked every 60 s: {slow}");
}

#[test]
fn an_npc_alone_in_its_region_has_nobody_to_chat_with() {
    let (mut world, mut schedule) = village(talkative(), 3);
    let hermit = villager(&mut world, HOME);
    run_for(&mut world, &mut schedule, 3600.0, 60.0);
    assert_eq!(chats(&world), 0);
    assert_eq!(world.get::<ChattedAt>(hermit), Some(&ChattedAt(3600.0)));
}

/// A Far mind sleeps. It starts no chat of its own, so two sleepers exchange nothing. But an awake
/// NPC may draw a sleeper as its partner (the owner's choice at step 11, replacing "isn't drawn
/// as a partner"), and the sleeper hears as it sleeps.
#[test]
fn a_sleeping_npc_starts_no_chat_but_can_be_spoken_to() {
    let (mut world, mut schedule) = village(talkative(), 3);
    let witness = villager(&mut world, MARKET);
    let sleeper = villager(&mut world, MARKET);
    fear_the_mill(&mut world, witness, -0.9);
    world.sleep(witness);
    world.sleep(sleeper);
    run_for(&mut world, &mut schedule, 4.0 * 3600.0, 60.0);
    assert_eq!(chats(&world), 0, "nobody is awake to start one");
    assert_eq!(mill_feeling(&world, sleeper), 0.0);

    world.wake(witness);
    run_for(&mut world, &mut schedule, 4.0 * 3600.0, 60.0);
    assert!(chats(&world) > 0);
    assert!(world.is_asleep(sleeper));
    assert!(
        mill_feeling(&world, sleeper) < -0.05,
        "{}",
        mill_feeling(&world, sleeper)
    );
}

#[test]
fn the_same_fixed_entropy_gives_the_same_village() {
    let run = |seed: u64| -> (u64, Vec<f32>) {
        let (mut world, mut schedule) = village(talkative(), seed);
        let npcs: Vec<Entity> = (0..12).map(|_| villager(&mut world, MARKET)).collect();
        fear_the_mill(&mut world, npcs[0], -0.9);
        run_for(&mut world, &mut schedule, 2.0 * 3600.0, 10.0);
        let feelings = npcs.iter().map(|&npc| mill_feeling(&world, npc)).collect();
        (chats(&world), feelings)
    };
    assert_eq!(run(4), run(4));
    assert_ne!(run(4), run(5));
}

/// Gate 0's check in a whole village: after a day of the loudest gossip, every feeling is in range.
#[test]
fn a_village_of_loud_gossips_stays_in_range() {
    let loud = GossipSettings {
        chats_per_hour: 30.0,
        stranger_affection: 1.0,
        stranger_trust: 1.0,
        strength: 1.0,
        noise: 1.0,
        share_chance: 1.0,
        calming: 1.0,
        rumour: None,
    };
    let (mut world, mut schedule) = village(loud, 9);
    let npcs: Vec<Entity> = (0..10).map(|_| villager(&mut world, MARKET)).collect();
    fear_the_mill(&mut world, npcs[0], -1.0);
    fear_the_mill(&mut world, npcs[1], 1.0);
    run_for(&mut world, &mut schedule, 24.0 * 3600.0, 60.0);
    assert!(chats(&world) > 1_000);
    for &npc in &npcs {
        let feeling = mill_feeling(&world, npc);
        assert!((-1.0..=1.0).contains(&feeling), "{feeling}");
    }
}

#[test]
fn a_schedule_without_the_parts_resources_says_which_are_missing() {
    let mut world = World::new();
    let mut schedule = Schedule::new();
    schedule.add(socialize.in_set(Part::Gossip.set_name()));
    let problems = format!("{:?}", schedule.build(&mut world).unwrap_err());
    for resource in [
        "GameTime",
        "GossipSettings",
        "Geography",
        "EntityNumbers",
        "Entropy",
        "GossipTally",
        "Census",
    ] {
        assert!(problems.contains(resource), "{resource}: {problems}");
    }
}

// --- alarm outruns calm, and witnesses hold on (Nov 12) ---
//
// The rule the owner approved as worded (`DECISIONS.md`, "Living Minds gossip, alarm outruns
// calm and witnesses hold on"). A speaker who feels worse about a place moves the listener at
// the full weight, as before. One who feels better moves it by weight x calming x (1 - memory),
// where memory is the intensity now of the listener's strongest frightening episode there.

/// The plain settings, with reassurance passing at `calming` of the weight.
fn slowed(calming: f32) -> GossipSettings {
    GossipSettings { calming, ..plain() }
}

/// A listener and a speaker who trust each other fully, each knowing of the mill.
fn listener_and_speaker(entropy: &mut Entropy) -> (Npc, Npc) {
    let them = people(2);
    let mut listener = Npc::new(them[0], entropy);
    let mut speaker = Npc::new(them[1], entropy);
    listener.knows_region(MILL);
    speaker.knows_region(MILL);
    let (first, second) = (listener.entity, speaker.entity);
    for (npc, other) in [(&mut listener, second), (&mut speaker, first)] {
        npc.relationships.set(
            other,
            Regard {
                trust: 1.0,
                ..Regard::default()
            },
        );
    }
    (listener, speaker)
}

impl Npc {
    /// Gives this NPC a memory of something at a region: how it felt, how intense it was at
    /// game time 0, and the rate it fades at.
    fn remembers(&mut self, region: RegionId, felt: f32, intensity: f32, rate_per_second: f64) {
        self.episodes.admit(
            Episode {
                what: None,
                place: region,
                who: None,
                felt,
                intensity,
                when: 0.0,
            },
            0.0,
            rate_per_second,
        );
    }
}

/// Alarm is not slowed: a calmer listener takes half the gap from a frightened speaker it
/// trusts, whatever the calming.
#[test]
fn alarm_passes_at_the_full_weight_whatever_the_calming() {
    let mut entropy = entropy(1);
    for calming in [0.0, 0.1, 1.0] {
        let (mut listener, mut speaker) = listener_and_speaker(&mut entropy);
        speaker.feels(MILL, -0.8);
        listener.hears(&speaker, &slowed(calming), &entropy);
        assert!(
            close(listener.feeling(MILL), -0.4),
            "{}",
            listener.feeling(MILL)
        );
    }
}

/// A frightened listener is talked down by a calm speaker at the calming rate: here a quarter
/// of the half it would have closed before.
#[test]
fn reassurance_passes_at_the_calming_rate() {
    let mut entropy = entropy(1);
    let (mut listener, speaker) = listener_and_speaker(&mut entropy);
    listener.feels(MILL, -0.8);
    listener.hears(&speaker, &slowed(0.25), &entropy);
    // 0.5 x 0.25 of a gap of 0.8.
    assert!(
        close(listener.feeling(MILL), -0.7),
        "{}",
        listener.feeling(MILL)
    );
}

#[test]
fn good_news_travels_at_the_calming_rate_too() {
    let mut entropy = entropy(1);
    let (mut listener, mut speaker) = listener_and_speaker(&mut entropy);
    speaker.feels(MILL, 0.8);
    listener.hears(&speaker, &slowed(0.25), &entropy);
    assert!(
        close(listener.feeling(MILL), 0.1),
        "{}",
        listener.feeling(MILL)
    );
}

/// With calming at 1 and no memories, the rule is the one from step 8: half the gap, either way.
#[test]
fn calming_of_one_is_the_rule_as_it_was() {
    let mut entropy = entropy(1);
    let (mut listener, speaker) = listener_and_speaker(&mut entropy);
    listener.feels(MILL, -0.8);
    listener.hears(&speaker, &slowed(1.0), &entropy);
    assert!(
        close(listener.feeling(MILL), -0.4),
        "{}",
        listener.feeling(MILL)
    );
}

#[test]
fn calming_of_nothing_means_nobody_is_talked_down() {
    let mut entropy = entropy(1);
    let (mut listener, speaker) = listener_and_speaker(&mut entropy);
    listener.feels(MILL, -0.8);
    listener.hears(&speaker, &slowed(0.0), &entropy);
    assert!(
        close(listener.feeling(MILL), -0.8),
        "{}",
        listener.feeling(MILL)
    );
}

/// A witness with a vivid memory of the wolf is hardly talked down: the pull is scaled by what
/// the memory leaves.
#[test]
fn a_witness_is_hardly_talked_down_while_its_memory_is_strong() {
    let mut entropy = entropy(1);
    let (mut witness, calm) = listener_and_speaker(&mut entropy);
    witness.feels(MILL, -0.8);
    witness.remembers(MILL, -0.8, 0.9, 0.0);
    witness.hears(&calm, &slowed(0.5), &entropy);
    // 0.5 x 0.5 x (1 - 0.9) of a gap of 0.8.
    assert!(
        close(witness.feeling(MILL), -0.78),
        "{}",
        witness.feeling(MILL)
    );
}

/// As the memory fades the witness can be talked down. The memory halves in a hundred game
/// seconds, so at a hundred it is 0.45.
#[test]
fn as_its_memory_fades_a_witness_can_be_talked_down() {
    let mut entropy = entropy(1);
    let (mut witness, calm) = listener_and_speaker(&mut entropy);
    witness.feels(MILL, -0.8);
    witness.remembers(MILL, -0.8, 0.9, std::f64::consts::LN_2 / 100.0);
    witness.hears_at(&calm, &slowed(0.5), &entropy, 100.0);
    // 0.5 x 0.5 x (1 - 0.45) of a gap of 0.8.
    assert!(
        close(witness.feeling(MILL), -0.69),
        "{}",
        witness.feeling(MILL)
    );
}

/// Only a frightening memory resists being talked down. A pleasant one of the same place
/// doesn't.
#[test]
fn a_pleasant_memory_resists_nothing() {
    let mut entropy = entropy(1);
    let (mut listener, calm) = listener_and_speaker(&mut entropy);
    listener.feels(MILL, -0.8);
    listener.remembers(MILL, 0.4, 0.9, 0.0);
    listener.hears(&calm, &slowed(0.5), &entropy);
    assert!(
        close(listener.feeling(MILL), -0.6),
        "{}",
        listener.feeling(MILL)
    );
}

#[test]
fn a_memory_of_another_place_resists_nothing() {
    let mut entropy = entropy(1);
    let (mut listener, calm) = listener_and_speaker(&mut entropy);
    listener.feels(MILL, -0.8);
    listener.remembers(MARKET, -0.8, 0.9, 0.0);
    listener.hears(&calm, &slowed(0.5), &entropy);
    assert!(
        close(listener.feeling(MILL), -0.6),
        "{}",
        listener.feeling(MILL)
    );
}

/// The strongest frightening memory of the place is the one that counts.
#[test]
fn the_strongest_frightening_memory_of_a_place_is_the_one_that_resists() {
    let mut entropy = entropy(1);
    let (mut witness, calm) = listener_and_speaker(&mut entropy);
    witness.feels(MILL, -0.8);
    // Two different memories at the mill: who they are about tells them apart.
    witness.remembers(MILL, -0.5, 0.3, 0.0);
    witness.episodes.admit(
        Episode {
            what: None,
            place: MILL,
            who: Some(EntityNumber(5)),
            felt: -0.9,
            intensity: 0.7,
            when: 0.0,
        },
        0.0,
        0.0,
    );
    witness.hears(&calm, &slowed(0.5), &entropy);
    // 0.5 x 0.5 x (1 - 0.7) of a gap of 0.8.
    assert!(
        close(witness.feeling(MILL), -0.74),
        "{}",
        witness.feeling(MILL)
    );
}

/// A memory makes a witness hard to calm. It doesn't make it deaf to worse news.
#[test]
fn a_memory_does_not_slow_alarm() {
    let mut entropy = entropy(1);
    let (mut listener, mut speaker) = listener_and_speaker(&mut entropy);
    listener.feels(MILL, -0.2);
    listener.remembers(MILL, -0.2, 0.9, 0.0);
    speaker.feels(MILL, -0.8);
    listener.hears(&speaker, &slowed(0.1), &entropy);
    assert!(
        close(listener.feeling(MILL), -0.5),
        "{}",
        listener.feeling(MILL)
    );
}

/// A listener with no episodes part is talked down at the calming rate, like anyone with no
/// memory of the place.
#[test]
fn a_listener_with_no_episodes_part_has_no_memory_to_resist_with() {
    let mut entropy = entropy(1);
    let (mut listener, calm) = listener_and_speaker(&mut entropy);
    listener.feels(MILL, -0.8);
    let numbers = numbers();
    let settings = slowed(0.5);
    let chat = Chat {
        settings: &settings,
        numbers: &numbers,
        time: now(),
    };
    let heard = calm.heard();
    let mut rng = entropy.rng(&mut listener.stream);
    let mut mind = Mind {
        entity: listener.entity,
        places: &mut listener.places,
        known: &mut listener.known,
        relationships: Some(&mut listener.relationships),
        episodes: None,
        temperament: None,
    };
    hear(&mut mind, &heard, &chat, &mut rng);
    drop(rng);
    assert!(
        close(listener.feeling(MILL), -0.6),
        "{}",
        listener.feeling(MILL)
    );
}

/// In a village, by the system: a witness who remembers the wolf, among calm neighbours who
/// talk all day. Under the old rule its fear thinned to the village's average within minutes.
/// Now it holds, and the neighbours come to fear the mill nearly as much as it does.
#[test]
fn in_a_village_the_witness_stays_afraid_and_the_fear_does_not_thin() {
    let talkative = GossipSettings {
        chats_per_hour: 120.0,
        stranger_affection: 0.5,
        stranger_trust: 0.5,
        strength: 0.5,
        noise: 0.0,
        share_chance: 1.0,
        calming: 0.2,
        rumour: None,
    };
    let (mut world, mut schedule) = village(talkative, 5);
    let witness = villager(&mut world, MARKET);
    fear_the_mill(&mut world, witness, -0.9);
    let mut memory = Episodes::default();
    memory.admit(
        Episode {
            what: None,
            place: MILL,
            who: None,
            felt: -0.9,
            intensity: 0.9,
            when: 0.0,
        },
        0.0,
        0.0,
    );
    world.insert(witness, memory);
    let neighbours: Vec<Entity> = (0..9)
        .map(|_| {
            let neighbour = villager(&mut world, MARKET);
            fear_the_mill(&mut world, neighbour, 0.0);
            neighbour
        })
        .collect();

    // Ten game minutes of talk.
    run_for(&mut world, &mut schedule, 600.0, 1.0);
    let witness_now = mill_feeling(&world, witness);
    assert!(witness_now < -0.75, "the witness holds on: {witness_now}");
    let mean: f32 = neighbours
        .iter()
        .map(|&neighbour| mill_feeling(&world, neighbour))
        .sum::<f32>()
        / neighbours.len() as f32;
    // Averaging would leave everyone at -0.09.
    assert!(mean < -0.5, "the neighbours' mean feeling is {mean}");
    for &neighbour in &neighbours {
        assert!(
            mill_feeling(&world, neighbour) >= -0.901,
            "nobody ends more afraid than the witness ever was"
        );
    }
}

// --- what a temperament does to talk (Nov 12) ---
//
// `DECISIONS.md`, "Living Minds, what a personality trait may multiply: all twenty-six", items
// 10 to 18. Each multiplies the gossip document's own value for the listener, or for the NPC
// that starts the chat.

impl Npc {
    /// Gives this NPC a temperament with these multipliers.
    fn tempered(mut self, multipliers: &[(Rate, f32)]) -> Npc {
        let mut temper = Temper::NEUTRAL;
        for &(rate, value) in multipliers {
            temper = temper.with(rate, value);
        }
        self.temperament = Some(Temperament::new(TraitId(0), temper));
        self
    }
}

/// A listener with these multipliers and a speaker, who trust each other fully and both know
/// of the mill.
fn tempered_listener(entropy: &mut Entropy, multipliers: &[(Rate, f32)]) -> (Npc, Npc) {
    let (listener, speaker) = listener_and_speaker(entropy);
    (listener.tempered(multipliers), speaker)
}

/// Item 11. Alarm scales how far a listener moves toward a speaker who feels worse. It never
/// carries the listener past the speaker.
#[test]
fn alarm_scales_how_far_worse_news_moves_a_listener() {
    let mut entropy = entropy(1);
    for (alarm, expected) in [(1.0, -0.4), (0.5, -0.2), (0.0, 0.0), (4.0, -0.8)] {
        let (mut listener, mut speaker) = tempered_listener(&mut entropy, &[(Rate::Alarm, alarm)]);
        speaker.feels(MILL, -0.8);
        listener.hears(&speaker, &slowed(0.5), &entropy);
        assert!(
            close(listener.feeling(MILL), expected),
            "alarm {alarm}: {}",
            listener.feeling(MILL)
        );
    }
}

/// Item 12. Reassurance scales how far a listener moves toward a speaker who feels better, on
/// top of the document's calming. Alarm doesn't touch it.
#[test]
fn reassurance_scales_how_far_better_news_moves_a_listener() {
    let mut entropy = entropy(1);
    let cases: [(&[(Rate, f32)], f32); 4] = [
        (&[], -0.6),
        (&[(Rate::Reassurance, 2.0)], -0.4),
        (&[(Rate::Reassurance, 0.0)], -0.8),
        (&[(Rate::Alarm, 0.0)], -0.6),
    ];
    for (multipliers, expected) in cases {
        let (mut listener, speaker) = tempered_listener(&mut entropy, multipliers);
        listener.feels(MILL, -0.8);
        // 0.5 of weight x 0.5 of calming of a gap of 0.8, before the multiplier.
        listener.hears(&speaker, &slowed(0.5), &entropy);
        assert!(
            close(listener.feeling(MILL), expected),
            "{multipliers:?}: {}",
            listener.feeling(MILL)
        );
    }
}

/// Item 13. Holding on scales how much a listener's own fright resists reassurance: here a
/// memory at 0.5, which at 1 leaves half the pull, at 2 leaves none, and at 0 doesn't resist.
#[test]
fn holding_on_scales_how_much_a_memory_resists_reassurance() {
    let mut entropy = entropy(1);
    for (holding_on, expected) in [(1.0, -0.6), (2.0, -0.8), (0.0, -0.4), (9.0, -0.8)] {
        let (mut witness, calm) = tempered_listener(&mut entropy, &[(Rate::HoldingOn, holding_on)]);
        witness.feels(MILL, -0.8);
        witness.remembers(MILL, -0.8, 0.5, 0.0);
        witness.hears(&calm, &slowed(1.0), &entropy);
        assert!(
            close(witness.feeling(MILL), expected),
            "holding on {holding_on}: {}",
            witness.feeling(MILL)
        );
    }
}

/// Item 14. Trust in strangers scales the least weight a listener gives anyone's word, up to
/// believing a stranger as it would its closest friend.
#[test]
fn stranger_trust_scales_the_floor_a_stranger_is_believed_at() {
    let mut entropy = entropy(1);
    let mut settings = plain();
    settings.stranger_trust = 0.2;
    for (trusting, expected) in [(1.0, -0.08), (2.0, -0.16), (0.0, 0.0), (10.0, -0.4)] {
        let them = people(2);
        let mut listener =
            Npc::new(them[0], &mut entropy).tempered(&[(Rate::StrangerTrust, trusting)]);
        let mut speaker = Npc::new(them[1], &mut entropy);
        listener.knows_region(MILL);
        speaker.knows_region(MILL);
        speaker.feels(MILL, -0.8);
        listener.hears(&speaker, &settings, &entropy);
        assert!(
            close(listener.feeling(MILL), expected),
            "trusting {trusting}: {}",
            listener.feeling(MILL)
        );
    }
}

/// Item 16. Being swayed scales how far a listener's regard for a third person moves toward a
/// speaker's. Its feelings about places move as they would anyway.
#[test]
fn being_swayed_scales_how_far_regard_for_others_moves() {
    let mut entropy = entropy(1);
    let them = people(3);
    let cyd = them[2];
    let mut speaker = Npc::new(them[0], &mut entropy);
    speaker.relationships.set(cyd, regard(0.1, 0.2, 0.9));
    speaker.knows_region(MILL);
    speaker.feels(MILL, -0.8);
    let mut listener = Npc::new(them[1], &mut entropy).tempered(&[(Rate::Swayed, 0.5)]);
    listener.relationships.set(cyd, regard(0.7, 0.6, 0.1));
    listener.knows_region(MILL);
    listener.trusts(&speaker, 1.0);
    listener.hears(&speaker, &plain(), &entropy);

    // A quarter of each gap, where an NPC with no temperament takes half.
    let now_felt = listener.relationships.toward(cyd).unwrap();
    assert!(close(now_felt.trust, 0.55), "{now_felt:?}");
    assert!(close(now_felt.affection, 0.5), "{now_felt:?}");
    assert!(close(now_felt.fear, 0.3), "{now_felt:?}");
    assert!(close(listener.feeling(MILL), -0.4), "places as before");
}

/// Item 17. Picking up news scales the chance a listener learns of what a speaker knows.
#[test]
fn news_scales_the_chance_of_learning_what_a_speaker_knows() {
    let mut entropy = entropy(1);
    let mut settings = plain();
    settings.share_chance = 0.5;
    let learned = |multiplier: f32, entropy: &mut Entropy| {
        let them = people(2);
        let mut listener = Npc::new(them[0], entropy).tempered(&[(Rate::News, multiplier)]);
        let mut speaker = Npc::new(them[1], entropy);
        for region in [MILL, MARKET, HOME] {
            speaker.knows_region(region);
        }
        let before = listener.known.count();
        listener.hears(&speaker, &settings, entropy);
        listener.known.count() - before
    };
    assert_eq!(learned(2.0, &mut entropy), 3, "a chance of one: everything");
    assert_eq!(learned(0.0, &mut entropy), 0, "no chance: nothing");
}

/// Item 18. Mishearing scales how far off what a listener hears may be. At nothing it hears
/// exactly, whatever the document's noise.
#[test]
fn mishearing_scales_the_noise_in_what_is_heard() {
    let mut entropy = entropy(1);
    let mut noisy = slowed(1.0);
    noisy.noise = 1.0;
    // With no multiplier, full noise puts the listener somewhere other than half the gap.
    let mut unsure = 0;
    for _ in 0..8 {
        let (mut listener, mut speaker) = tempered_listener(&mut entropy, &[]);
        speaker.feels(MILL, -0.8);
        listener.hears(&speaker, &noisy, &entropy);
        if !close(listener.feeling(MILL), -0.4) {
            unsure += 1;
        }
        let (mut exact, mut speaker) = tempered_listener(&mut entropy, &[(Rate::Mishearing, 0.0)]);
        speaker.feels(MILL, -0.8);
        exact.hears(&speaker, &noisy, &entropy);
        assert!(close(exact.feeling(MILL), -0.4), "{}", exact.feeling(MILL));
    }
    assert!(
        unsure >= 6,
        "noise shows without the multiplier: {unsure} of 8"
    );
}

/// A village of ten in the market who all have the same multipliers.
fn tempered_village(multipliers: &[(Rate, f32)], seed: u64) -> (World, Schedule) {
    let (mut world, schedule) = village(talkative(), seed);
    for _ in 0..10 {
        let npc = villager(&mut world, MARKET);
        if !multipliers.is_empty() {
            let mut temper = Temper::NEUTRAL;
            for &(rate, value) in multipliers {
                temper = temper.with(rate, value);
            }
            assert!(set_temperament(
                &mut world,
                npc,
                Temperament::new(TraitId(0), temper)
            ));
        }
    }
    (world, schedule)
}

/// Item 10. Talkativeness scales how often an NPC starts a chat: at six an hour each, ten
/// villagers start about sixty in an hour, about three times that at a multiplier of three, and
/// none at nothing.
#[test]
fn talkativeness_scales_how_often_an_npc_starts_a_chat() {
    let chats_in_an_hour = |multipliers: &[(Rate, f32)]| {
        let (mut world, mut schedule) = tempered_village(multipliers, 7);
        run_for(&mut world, &mut schedule, 3600.0, 1.0);
        chats(&world)
    };
    let plain = chats_in_an_hour(&[]);
    let chatty = chats_in_an_hour(&[(Rate::Talkativeness, 3.0)]);
    let silent = chats_in_an_hour(&[(Rate::Talkativeness, 0.0)]);
    assert!((40..=80).contains(&plain), "{plain}");
    assert!((140..=220).contains(&chatty), "{chatty}");
    assert_eq!(silent, 0);
}

/// Item 15. Warmth to strangers scales how readily an NPC picks someone it barely knows to talk
/// to. These villagers have no relationships, so with no warmth nobody has anyone to pick.
#[test]
fn stranger_warmth_scales_how_readily_a_stranger_is_picked() {
    let (mut world, mut schedule) = tempered_village(&[(Rate::StrangerWarmth, 0.0)], 7);
    run_for(&mut world, &mut schedule, 3600.0, 1.0);
    assert_eq!(chats(&world), 0);

    // Half the village is cold to strangers and half is not: only the warm half start chats, so
    // about half as many happen.
    let (mut world, mut schedule) = village(talkative(), 7);
    for index in 0..10 {
        let npc = villager(&mut world, MARKET);
        if index % 2 == 0 {
            let cold = Temper::NEUTRAL.with(Rate::StrangerWarmth, 0.0);
            set_temperament(&mut world, npc, Temperament::new(TraitId(0), cold));
        }
    }
    run_for(&mut world, &mut schedule, 3600.0, 1.0);
    assert!((15..=45).contains(&chats(&world)), "{}", chats(&world));
}
