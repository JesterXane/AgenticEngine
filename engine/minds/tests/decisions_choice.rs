//! Living Minds Phase 0 step 10, the choice: the reference mind's score, its candidates, and the
//! spec's two layers of sampling (an intent, then a target), as plain functions.

use engine_ecs::component::Component;
use engine_ecs::entity::Entity;
use engine_ecs::world::World;
use engine_minds::affordances::{AffordanceId, Affordances};
use engine_minds::data::{FeelingsSchema, KindId, WorldSchema};
use engine_minds::decisions::{
    Action, Candidate, Choice, DecisionSettings, Doer, MAX_CANDIDATES, choose, idle,
    intent_chances, nearby, score, target_chances,
};
use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy};
use engine_minds::feelings::{Drives, Moods, Traits};
use engine_minds::relationships::{Regard, Relationships};
use engine_minds::senses::{Percept, Percepts};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const NPC: KindId = KindId(0);
const STALL: KindId = KindId(1);
const BED: KindId = KindId(2);

const EAT: AffordanceId = AffordanceId(0);
const HAGGLE: AffordanceId = AffordanceId(1);
const COMPLAIN: AffordanceId = AffordanceId(2);
const SLEEP: AffordanceId = AffordanceId(3);
const GREET: AffordanceId = AffordanceId(4);

fn world_schema() -> WorldSchema {
    WorldSchema::parse(
        r#"{ "kinds": [
            { "name": "npc", "max": 50 }, { "name": "stall", "max": 20 }, { "name": "bed", "max": 20 }
        ] }"#,
    )
    .unwrap()
}

/// Drives: fed, rested. Moods: irritated. Traits: patient.
fn feelings() -> FeelingsSchema {
    FeelingsSchema::parse(
        r#"{
            "drives": [ { "name": "fed", "rate_per_second": 0 }, { "name": "rested", "rate_per_second": 0 } ],
            "moods": [ { "name": "irritated", "rate_per_second": 0 } ],
            "traits": ["patient"]
        }"#,
    )
    .unwrap()
}

fn affordances() -> Affordances {
    Affordances::parse(
        r#"{ "affordances": [
            { "action": "eat", "offered_by": "stall", "seconds": 300, "drives": { "fed": 0.6 } },
            { "action": "haggle", "offered_by": "stall", "seconds": 60, "appeal": { "base": 0.05 } },
            { "action": "complain", "offered_by": "stall", "seconds": 30,
              "appeal": { "moods": { "irritated": 0.8 }, "traits": { "patient": -0.6 } } },
            { "action": "sleep", "offered_by": "bed", "seconds": 28800,
              "drives": { "rested": 1, "fed": -0.3 } },
            { "action": "greet", "offered_by": "npc", "seconds": 5,
              "appeal": { "affection": 0.5, "fear": -1 } },
            { "action": "eat", "offered_by": "bed", "seconds": 600, "drives": { "fed": 0.1 } }
        ] }"#,
        &world_schema(),
        &feelings(),
    )
    .unwrap()
}

/// The spec's starting temperatures, drive effects at full weight, and idling scored at 0.
fn settings() -> DecisionSettings {
    DecisionSettings {
        need: 1.0,
        idle_score: 0.0,
        idle_seconds: 60.0,
        intent_temperature: 0.5,
        target_temperature: 0.8,
        place: 1.0,
        travel: 0.1,
        fear_detour: 3.0,
        seconds_per_cost: 120.0,
        joining_leaving: None,
        breaking_off: None,
        travel_per_tile: 0.0,
        keep_to_destination: false,
        turn_away_seconds: 0.0,
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1.0e-5
}

struct Marker;
impl Component for Marker {}

/// `count` live entities, to stand for things an NPC perceives.
fn things(count: usize) -> Vec<Entity> {
    let mut world = World::new();
    (0..count).map(|_| world.spawn(Marker)).collect()
}

fn drives(fed: f32, rested: f32) -> Drives {
    let mut drives = Drives::default();
    drives.set(0, fed);
    drives.set(1, rested);
    drives
}

fn mood(irritated: f32) -> Moods {
    let mut moods = Moods::default();
    moods.set(0, irritated);
    moods
}

fn patience(patient: f32) -> Traits {
    let mut traits = Traits::default();
    traits.set(0, patient);
    traits
}

/// A doer with nothing: every part it could have is missing.
fn nobody() -> Doer<'static> {
    Doer {
        drives: None,
        moods: None,
        traits: None,
        relationships: None,
    }
}

fn percept(entity: Entity, kind: KindId) -> Percept {
    Percept {
        entity,
        number: None,
        kind: Some(kind),
        player: false,
    }
}

fn do_it(affordance: AffordanceId, target: Entity, score: f32) -> Candidate {
    Candidate {
        choice: Choice::Do { affordance, target },
        score,
    }
}

// --- the score ---

/// A drive change counts by how unmet the drive is: food matters to the hungry.
#[test]
fn what_an_affordance_does_for_a_drive_counts_by_how_unmet_it_is() {
    let affordances = affordances();
    let eat = affordances.get(EAT).unwrap();
    let hungry = drives(0.2, 1.0);
    let full = drives(0.9, 1.0);
    let doer = |drives| Doer {
        drives: Some(drives),
        ..nobody()
    };
    // 0.6 x (1 - 0.2), and 0.6 x (1 - 0.9).
    assert!(close(score(eat, &doer(&hungry), None, &settings()), 0.48));
    assert!(close(score(eat, &doer(&full), None, &settings()), 0.06));
}

/// And losing food matters to the hungry too: sleeping costs a starving NPC more.
#[test]
fn a_drive_an_affordance_lowers_counts_against_it_the_same_way() {
    let affordances = affordances();
    let sleep = affordances.get(SLEEP).unwrap();
    let tired_and_hungry = drives(0.1, 0.5);
    let tired_and_fed = drives(0.9, 0.5);
    let doer = |drives| Doer {
        drives: Some(drives),
        ..nobody()
    };
    // 1 x (1 - 0.5) - 0.3 x (1 - 0.1), and 1 x 0.5 - 0.3 x 0.1.
    assert!(close(
        score(sleep, &doer(&tired_and_hungry), None, &settings()),
        0.23
    ));
    assert!(close(
        score(sleep, &doer(&tired_and_fed), None, &settings()),
        0.47
    ));
}

#[test]
fn the_need_weight_scales_what_drives_count_for() {
    let affordances = affordances();
    let hungry = drives(0.2, 1.0);
    let doer = Doer {
        drives: Some(&hungry),
        ..nobody()
    };
    let mut doubled = settings();
    doubled.need = 2.0;
    assert!(close(
        score(affordances.get(EAT).unwrap(), &doer, None, &doubled),
        0.96
    ));
}

/// Appeal: each mood and trait pulls by its level. The spec's hot-tempered NPC reliably flares.
#[test]
fn moods_and_traits_pull_by_their_levels() {
    let affordances = affordances();
    let complain = affordances.get(COMPLAIN).unwrap();
    let (irritated, impatient) = (mood(0.5), patience(0.25));
    let doer = Doer {
        moods: Some(&irritated),
        traits: Some(&impatient),
        ..nobody()
    };
    // 0.8 x 0.5 - 0.6 x 0.25.
    assert!(close(score(complain, &doer, None, &settings()), 0.25));
}

#[test]
fn a_base_pull_counts_whatever_the_npcs_state() {
    let affordances = affordances();
    assert!(close(
        score(
            affordances.get(HAGGLE).unwrap(),
            &nobody(),
            None,
            &settings()
        ),
        0.05
    ));
}

#[test]
fn regard_for_the_target_pulls_too() {
    let affordances = affordances();
    let greet = affordances.get(GREET).unwrap();
    let them = things(2);
    let (friend, stranger) = (them[0], them[1]);
    let mut relationships = Relationships::default();
    relationships.set(
        friend,
        Regard {
            trust: 0.0,
            affection: 0.6,
            fear: 0.2,
        },
    );
    let doer = Doer {
        relationships: Some(&relationships),
        ..nobody()
    };
    // 0.5 x 0.6 - 1 x 0.2. The regard is kept to 16 bits, so allow for that.
    let toward_friend = score(greet, &doer, Some(friend), &settings());
    assert!((toward_friend - 0.1).abs() < 1.0e-4, "{toward_friend}");
    assert_eq!(score(greet, &doer, Some(stranger), &settings()), 0.0);
    assert_eq!(score(greet, &doer, None, &settings()), 0.0);
}

/// An NPC built from only some parts is scored on what it has.
#[test]
fn a_part_an_npc_lacks_adds_nothing() {
    let affordances = affordances();
    assert_eq!(
        score(affordances.get(EAT).unwrap(), &nobody(), None, &settings()),
        0.0
    );
    assert_eq!(
        score(
            affordances.get(COMPLAIN).unwrap(),
            &nobody(),
            None,
            &settings()
        ),
        0.0
    );
}

// --- candidates ---

#[test]
fn each_perceived_thing_offers_what_its_kind_does() {
    let affordances = affordances();
    let them = things(3);
    let (stall, bed, villager) = (them[0], them[1], them[2]);
    let percepts = Percepts::from_percepts([
        percept(stall, STALL),
        percept(bed, BED),
        percept(villager, NPC),
    ]);
    let hungry = drives(0.2, 0.9);
    let doer = Doer {
        drives: Some(&hungry),
        ..nobody()
    };
    let candidates = nearby(&percepts, &affordances, &doer, &settings());

    // stall: eat, haggle, complain. bed: sleep, eat. villager: greet.
    assert_eq!(candidates.len(), 6);
    assert_eq!(
        candidates[0].choice,
        Choice::Do {
            affordance: EAT,
            target: stall
        }
    );
    assert!(close(candidates[0].score, 0.48));
    assert!(
        candidates
            .windows(2)
            .all(|pair| pair[0].score >= pair[1].score),
        "highest first"
    );
    assert!(candidates.contains(&do_it(GREET, villager, 0.0)));
}

#[test]
fn a_perceived_thing_with_no_kind_offers_nothing() {
    let affordances = affordances();
    let them = things(1);
    let percepts = Percepts::from_percepts([Percept {
        entity: them[0],
        number: None,
        kind: None,
        player: true,
    }]);
    assert!(nearby(&percepts, &affordances, &nobody(), &settings()).is_empty());
}

/// The spec's cap: the policy scores up to 32 affordance-target pairs.
#[test]
fn the_thirty_two_highest_scoring_candidates_are_kept() {
    assert_eq!(MAX_CANDIDATES, 32);
    let affordances = affordances();
    let them = things(16);
    let percepts = Percepts::from_percepts(them.iter().map(|&stall| percept(stall, STALL)));
    let (hungry, irritated) = (drives(0.2, 1.0), mood(0.5));
    let doer = Doer {
        drives: Some(&hungry),
        moods: Some(&irritated),
        ..nobody()
    };
    // 16 stalls, each offering eat (0.48), complain (0.4) and haggle (0.05): 48 pairs.
    let candidates = nearby(&percepts, &affordances, &doer, &settings());
    assert_eq!(candidates.len(), 32);
    assert!(
        candidates[..16]
            .iter()
            .all(|candidate| close(candidate.score, 0.48))
    );
    assert!(
        candidates[16..]
            .iter()
            .all(|candidate| close(candidate.score, 0.4))
    );
}

#[test]
fn idle_is_a_candidate_at_the_score_the_game_gives() {
    let mut restful = settings();
    restful.idle_score = 0.3;
    assert_eq!(
        idle(&restful),
        Candidate {
            choice: Choice::Idle,
            score: 0.3
        }
    );
}

// --- the intent layer ---

/// chance ~ e^(score / temperature): at 0.5, a score 1 above idle is e^2 times as likely.
#[test]
fn an_action_is_weighed_by_its_score_over_the_temperature() {
    let affordances = affordances();
    let stall = things(1)[0];
    let candidates = [idle(&settings()), do_it(EAT, stall, 1.0)];
    let chances = intent_chances(&candidates, &affordances, &settings());
    assert_eq!(chances.len(), 2);
    assert_eq!(chances[0].0, Action::Idle);
    assert_eq!(chances[1].0, Action::Named("eat".into()));
    assert!(close(chances[0].1, 0.119_203), "{chances:?}");
    assert!(close(chances[1].1, 0.880_797), "{chances:?}");
}

#[test]
fn the_chances_add_up_to_one() {
    let affordances = affordances();
    let them = things(2);
    let candidates = [
        idle(&settings()),
        do_it(EAT, them[0], 0.48),
        do_it(COMPLAIN, them[0], 0.25),
        do_it(GREET, them[1], -0.4),
    ];
    let chances = intent_chances(&candidates, &affordances, &settings());
    assert_eq!(chances.len(), 4);
    let total: f32 = chances.iter().map(|(_, chance)| chance).sum();
    assert!(close(total, 1.0), "{total}");
    assert!(chances.iter().all(|&(_, chance)| chance > 0.0));
}

/// An action is weighed by its best candidate, so ten stalls don't make eating ten times likelier.
#[test]
fn more_targets_do_not_make_an_action_likelier() {
    let affordances = affordances();
    let them = things(10);
    let one = [idle(&settings()), do_it(EAT, them[0], 1.0)];
    let mut many = vec![idle(&settings())];
    many.extend(them.iter().map(|&stall| do_it(EAT, stall, 1.0)));
    assert_eq!(
        intent_chances(&one, &affordances, &settings()),
        intent_chances(&many, &affordances, &settings())
    );
}

#[test]
fn an_action_is_as_likely_as_its_best_target_makes_it() {
    let affordances = affordances();
    let them = things(2);
    let candidates = [
        idle(&settings()),
        do_it(EAT, them[0], 0.2),
        do_it(EAT, them[1], 1.0),
    ];
    let chances = intent_chances(&candidates, &affordances, &settings());
    assert!(close(chances[1].1, 0.880_797), "{chances:?}");
}

/// Two kinds offering an action of the same name are one intent.
#[test]
fn an_action_offered_by_two_kinds_is_one_intent() {
    let affordances = affordances();
    let them = things(2);
    let eat_at_a_bed = AffordanceId(5);
    let candidates = [
        idle(&settings()),
        do_it(EAT, them[0], 0.5),
        do_it(eat_at_a_bed, them[1], 0.1),
    ];
    let chances = intent_chances(&candidates, &affordances, &settings());
    let actions: Vec<&Action> = chances.iter().map(|(action, _)| action).collect();
    assert_eq!(actions, [&Action::Idle, &Action::Named("eat".into())]);
}

/// The spec: low where character has to hold. A lower temperature makes the best action surer.
#[test]
fn a_lower_temperature_holds_character_more_firmly() {
    let affordances = affordances();
    let stall = things(1)[0];
    let candidates = [idle(&settings()), do_it(EAT, stall, 0.5)];
    let chance_of_eating = |temperature: f32| {
        let mut with = settings();
        with.intent_temperature = temperature;
        intent_chances(&candidates, &affordances, &with)[1].1
    };
    assert!(chance_of_eating(0.1) > 0.99);
    assert!(chance_of_eating(0.5) > chance_of_eating(2.0));
    assert!(chance_of_eating(100.0) < 0.51);
}

/// The spec's scenario: insulted, a hot-tempered NPC mostly confronts and a mild one mostly
/// doesn't. Here the same irritation makes the impatient likelier to complain than the patient.
#[test]
fn the_same_mood_moves_different_characters_differently() {
    let affordances = affordances();
    let stall = things(1)[0];
    let percepts = Percepts::from_percepts([percept(stall, STALL)]);
    let irritated = mood(0.9);
    let chance_of_complaining = |patient: f32| {
        let traits = patience(patient);
        let doer = Doer {
            moods: Some(&irritated),
            traits: Some(&traits),
            ..nobody()
        };
        let mut candidates = vec![idle(&settings())];
        candidates.extend(nearby(&percepts, &affordances, &doer, &settings()));
        intent_chances(&candidates, &affordances, &settings())
            .into_iter()
            .find(|(action, _)| *action == Action::Named("complain".into()))
            .unwrap()
            .1
    };
    let (hot_tempered, mild) = (chance_of_complaining(0.05), chance_of_complaining(0.95));
    assert!(hot_tempered > 0.5, "{hot_tempered}");
    assert!(mild < 0.35, "{mild} against {hot_tempered}");
}

// --- the target layer ---

#[test]
fn a_target_is_weighed_by_its_score_over_the_target_temperature() {
    let affordances = affordances();
    let them = things(3);
    let candidates = [
        idle(&settings()),
        do_it(GREET, them[0], 0.8),
        do_it(GREET, them[1], 0.0),
        do_it(EAT, them[2], 5.0),
    ];
    let chances = target_chances(
        &candidates,
        &Action::Named("greet".into()),
        &affordances,
        &settings(),
    );
    // e^(0.8 / 0.8) to 1.
    assert_eq!(chances.len(), 2);
    assert_eq!(
        chances[0].0.choice,
        Choice::Do {
            affordance: GREET,
            target: them[0]
        }
    );
    assert!(close(chances[0].1, 0.731_059), "{chances:?}");
    assert!(close(chances[1].1, 0.268_941), "{chances:?}");
}

#[test]
fn idle_has_itself_as_its_only_target() {
    let affordances = affordances();
    let stall = things(1)[0];
    let candidates = [idle(&settings()), do_it(EAT, stall, 1.0)];
    let chances = target_chances(&candidates, &Action::Idle, &affordances, &settings());
    assert_eq!(chances, [(idle(&settings()), 1.0)]);
}

// --- choosing ---

fn entropy(seed: u64) -> Entropy {
    Entropy::new(FixedEntropy::new(seed), EntropySettings::default()).unwrap()
}

/// Over many choices, each action comes up about as often as its chance says.
#[test]
fn choices_follow_the_chances() {
    let affordances = affordances();
    let them = things(2);
    let candidates = [
        idle(&settings()),
        do_it(EAT, them[0], 0.6),
        do_it(GREET, them[1], 0.3),
    ];
    let chances = intent_chances(&candidates, &affordances, &settings());
    let mut entropy = entropy(17);
    let mut stream = entropy.new_stream();
    let mut counts = [0u32; 3];
    let draws = 20_000;
    for _ in 0..draws {
        let mut rng = entropy.rng(&mut stream);
        match choose(&candidates, &affordances, &settings(), &mut rng) {
            Choice::Idle => counts[0] += 1,
            Choice::Do { affordance, .. } if affordance == EAT => counts[1] += 1,
            Choice::Do { .. } => counts[2] += 1,
            Choice::Go { .. } => panic!("nowhere to go"),
        }
    }
    for (count, (action, chance)) in counts.iter().zip(&chances) {
        let share = *count as f32 / draws as f32;
        assert!(
            (share - chance).abs() < 0.015,
            "{action:?}: {share} against {chance}"
        );
    }
}

#[test]
fn targets_follow_their_chances_too() {
    let affordances = affordances();
    let them = things(2);
    let candidates = [do_it(GREET, them[0], 0.8), do_it(GREET, them[1], 0.0)];
    let mut entropy = entropy(18);
    let mut stream = entropy.new_stream();
    let draws = 20_000;
    let mut first = 0u32;
    for _ in 0..draws {
        let mut rng = entropy.rng(&mut stream);
        if choose(&candidates, &affordances, &settings(), &mut rng)
            == (Choice::Do {
                affordance: GREET,
                target: them[0],
            })
        {
            first += 1;
        }
    }
    let share = first as f32 / draws as f32;
    assert!((share - 0.731_059).abs() < 0.015, "{share}");
}

/// One draw for the intent and one for the target, and none where there is nothing to choose.
#[test]
fn a_draw_is_made_only_where_there_is_a_choice() {
    let affordances = affordances();
    let them = things(2);
    let mut entropy = entropy(19);
    let draws_for = |candidates: &[Candidate], entropy: &mut Entropy| {
        let mut stream = entropy.new_stream();
        choose(
            candidates,
            &affordances,
            &settings(),
            &mut entropy.rng(&mut stream),
        );
        stream.position()
    };
    assert_eq!(
        draws_for(&[idle(&settings())], &mut entropy),
        0,
        "only idle"
    );
    assert_eq!(
        draws_for(
            &[do_it(EAT, them[0], 1.0), do_it(EAT, them[1], 1.0)],
            &mut entropy
        ),
        1,
        "one action, two targets"
    );
    // Scores this far apart make the intent certain enough to always be eating.
    assert_eq!(
        draws_for(
            &[
                idle(&settings()),
                do_it(EAT, them[0], 500.0),
                do_it(EAT, them[1], 500.0)
            ],
            &mut entropy
        ),
        2,
        "two actions, then two targets"
    );
}

#[test]
fn with_nothing_to_choose_from_an_npc_idles() {
    let affordances = affordances();
    let mut entropy = entropy(19);
    let mut stream = entropy.new_stream();
    let choice = choose(
        &[],
        &affordances,
        &settings(),
        &mut entropy.rng(&mut stream),
    );
    assert_eq!(choice, Choice::Idle);
}

#[test]
fn the_same_stream_makes_the_same_choices() {
    let affordances = affordances();
    let them = things(2);
    let candidates = [
        idle(&settings()),
        do_it(EAT, them[0], 0.6),
        do_it(GREET, them[1], 0.3),
    ];
    let run = |seed: u64| -> Vec<Choice> {
        let mut entropy = entropy(seed);
        let mut stream = entropy.new_stream();
        (0..50)
            .map(|_| {
                choose(
                    &candidates,
                    &affordances,
                    &settings(),
                    &mut entropy.rng(&mut stream),
                )
            })
            .collect()
    };
    assert_eq!(run(3), run(3));
    assert_ne!(run(3), run(4));
}
