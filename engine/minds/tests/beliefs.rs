//! Living Minds Phase 1 step 2d, build 9, first part: what a mind believes of the others. The
//! `Beliefs` part holds, for up to sixteen people, how each was when last seen or heard of:
//! moods, unmet needs and when. A belief of someone in sight moves toward what is seen over a
//! while (first impressions linger); apart, a believed mood fades as real moods do; and a
//! newer sighting told by another replaces an older one (`DECISIONS.md`, "organic events,
//! build 9").

use std::f64::consts::LN_2;
use std::mem::size_of;

use engine_minds::beliefs::{BELIEFS, BeliefRates, Beliefs};
use engine_minds::data::{DataError, FeelingsSchema};
use engine_minds::known::EntityNumber;
use engine_minds::senses::Shown;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const AFRAID: usize = 0;
const CHEERFUL: usize = 1;
const FED: usize = 0;

const ADA: EntityNumber = EntityNumber(2);
const BOB: EntityNumber = EntityNumber(3);

/// The village's feelings with beliefs on, the owner's number (Nov 14): a belief of someone in
/// sight closes half its gap to what is seen every 30 seconds.
const PLAIN: &str = r#"{
    "drives": [ { "name": "fed", "half_life_seconds": 180 } ],
    "moods": [ { "name": "afraid", "half_life_seconds": 120 },
               { "name": "cheerful", "half_life_seconds": 240 } ],
    "traits": []
}"#;

/// The feelings document with this for its `beliefs` section.
fn feelings(section: &str) -> String {
    let plain = PLAIN.trim_end().strip_suffix('}').unwrap();
    format!(r#"{plain}, "beliefs": {section} }}"#)
}

fn rates() -> BeliefRates {
    FeelingsSchema::parse(&feelings(r#"{ "linger_half_seconds": 30 }"#))
        .unwrap_or_else(|errors| panic!("{errors:#?}"))
        .belief_rates()
        .expect("the document has beliefs")
}

/// The same, with moods that never fade, so that a test reads the lingering alone.
fn lingering_only() -> BeliefRates {
    BeliefRates {
        moods: [0.0; 8],
        ..rates()
    }
}

/// A mood or a need is remembered to the nearest 255th.
fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.5 / 255.0 + 1.0e-6
}

/// Within a hundredth: for what is reached over many looks, each rounded as it is stored.
fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.01
}

fn shown(afraid: f32, cheerful: f32, fed: f32) -> Shown {
    let mut shown = Shown::NOTHING;
    shown.moods[AFRAID] = afraid;
    shown.moods[CHEERFUL] = cheerful;
    shown.drives[FED] = fed;
    shown
}

fn has(errors: &[DataError], path: &str) -> bool {
    errors
        .iter()
        .any(|error| error.document == "feelings" && error.path == path)
}

// --- the part and the document ---

#[test]
fn sixteen_beliefs_are_388_bytes() {
    assert_eq!(BELIEFS, 16);
    // Sixteen of 24 bytes (who, when, eight moods, eight needs), and which are in sight.
    assert_eq!(size_of::<Beliefs>(), 388);
}

#[test]
fn the_feelings_document_may_say_minds_hold_beliefs() {
    let rates = rates();
    assert_eq!(rates.linger, (LN_2 / 30.0) as f32);
    // A believed mood fades as the mood itself does.
    assert_eq!(rates.moods[AFRAID], (LN_2 / 120.0) as f32);
    assert_eq!(rates.moods[CHEERFUL], (LN_2 / 240.0) as f32);
    assert_eq!(rates.moods[2], 0.0);
    // A document that doesn't say has none.
    assert_eq!(FeelingsSchema::parse(PLAIN).unwrap().belief_rates(), None);
}

#[test]
fn every_problem_in_the_beliefs_section_is_reported() {
    let with = |section: &str| FeelingsSchema::parse(&feelings(section)).unwrap_err();
    let errors = with(r#"{ "linger_half_seconds": 0, "loudly": true }"#);
    assert!(has(&errors, "beliefs.linger_half_seconds"), "{errors:#?}");
    assert!(has(&errors, "beliefs.loudly"), "{errors:#?}");
    assert_eq!(errors.len(), 2, "{errors:#?}");
    let errors = with("{}");
    assert!(
        has(&errors, "beliefs.linger_half_seconds") && errors.len() == 1,
        "{errors:#?}"
    );
    let errors = with("true");
    assert!(has(&errors, "beliefs") && errors.len() == 1, "{errors:#?}");
}

// --- seeing ---

#[test]
fn someone_seen_for_the_first_time_is_believed_as_seen() {
    let mut beliefs = Beliefs::default();
    assert_eq!(beliefs.of(ADA, 0.0, &rates()), None);
    assert!(beliefs.is_empty());
    beliefs.see(&[(ADA, shown(0.6, 0.2, 0.7))], 10.0, &rates());
    let believed = beliefs.of(ADA, 10.0, &rates()).expect("a belief of ada");
    assert!(close(believed.moods[AFRAID], 0.6) && close(believed.moods[CHEERFUL], 0.2));
    assert!(close(believed.drives[FED], 0.7));
    assert_eq!(beliefs.len(), 1);
    assert_eq!(beliefs.seen(ADA), Some(10.0));
    assert_eq!(beliefs.seen(BOB), None);
}

#[test]
fn apart_a_believed_mood_fades_as_moods_do_and_a_believed_need_stays() {
    let mut beliefs = Beliefs::default();
    beliefs.see(&[(ADA, shown(0.6, 0.8, 0.3))], 0.0, &rates());
    // She is gone at the next look, which here is at once.
    beliefs.see(&[], 0.0, &rates());
    let later = beliefs.of(ADA, 120.0, &rates()).unwrap();
    // Fear's half-life, and half of cheer's.
    assert!(close(later.moods[AFRAID], 0.3), "{}", later.moods[AFRAID]);
    assert!(
        near(later.moods[CHEERFUL], 0.8 * std::f32::consts::FRAC_1_SQRT_2),
        "{}",
        later.moods[CHEERFUL]
    );
    // Whether she has eaten since nobody can guess: she is believed as hungry as she was.
    assert!(close(later.drives[FED], 0.3));
    // The sighting it rests on is still the last time she was in sight.
    assert_eq!(beliefs.seen(ADA), Some(0.0));
}

#[test]
fn a_first_impression_lingers_when_they_meet_again() {
    let rates = lingering_only();
    let mut beliefs = Beliefs::default();
    beliefs.see(&[(ADA, shown(0.6, 0.0, 1.0))], 0.0, &rates);
    beliefs.see(&[], 1.0, &rates);
    // A hundred seconds on she is in sight again, and calm. At first nothing is put right.
    let truth = shown(0.0, 0.0, 1.0);
    let calm = [(ADA, truth)];
    beliefs.see(&calm, 100.0, &rates);
    let believed = |beliefs: &Beliefs, now: f64| {
        beliefs.of_seen(ADA, &truth, now, &rates).unwrap().moods[AFRAID]
    };
    assert!(close(believed(&beliefs, 100.0), 0.6));
    // In sight, half the gap closes every 30 seconds, looking once a second.
    let mut now = 100.0;
    let mut look_until = |beliefs: &mut Beliefs, until: f64| {
        while now < until {
            now += 1.0;
            beliefs.see(&calm, now, &rates);
        }
        believed(beliefs, now)
    };
    let at_30 = look_until(&mut beliefs, 130.0);
    assert!(near(at_30, 0.3), "{at_30}");
    let at_60 = look_until(&mut beliefs, 160.0);
    assert!(near(at_60, 0.15), "{at_60}");
    let at_600 = look_until(&mut beliefs, 700.0);
    assert!(at_600 < 0.002, "{at_600}");
    // What is stored follows in steps, and by now has arrived too.
    assert!(beliefs.of(ADA, 700.0, &rates).unwrap().moods[AFRAID] < 0.01);
}

#[test]
fn someone_who_has_only_just_come_into_sight_is_believed_as_before() {
    // The look that starts their time in sight has not happened yet: what is seen of them
    // changes nothing so far.
    let rates = rates();
    let mut beliefs = Beliefs::default();
    beliefs.see(&[(ADA, shown(0.6, 0.0, 1.0))], 0.0, &rates);
    beliefs.see(&[], 0.0, &rates);
    let calm = shown(0.0, 0.0, 1.0);
    let believed = beliefs.of_seen(ADA, &calm, 120.0, &rates).unwrap();
    assert!(close(believed.moods[AFRAID], 0.3));
    assert_eq!(beliefs.of_seen(BOB, &calm, 120.0, &rates), None);
}

#[test]
fn looking_often_puts_it_right_no_faster_and_no_slower() {
    // Six looks a second, each of which would move the belief by less than it can be stored
    // to: the time in sight is what counts.
    let rates = lingering_only();
    let mut beliefs = Beliefs::default();
    beliefs.see(&[(ADA, shown(0.2, 0.0, 1.0))], 0.0, &rates);
    beliefs.see(&[], 1.0, &rates);
    let truth = shown(0.0, 0.0, 1.0);
    for look in 0..=180 {
        beliefs.see(&[(ADA, truth)], 100.0 + f64::from(look) / 6.0, &rates);
    }
    let believed = beliefs.of_seen(ADA, &truth, 130.0, &rates).unwrap().moods[AFRAID];
    assert!(near(believed, 0.1), "{believed}");
}

#[test]
fn someone_in_plain_sight_is_not_believed_to_calm_down_while_they_do_not() {
    // Ada stays 0.6 afraid in front of the believer for five minutes, with fading on.
    let rates = rates();
    let mut beliefs = Beliefs::default();
    let truth = shown(0.6, 0.0, 1.0);
    for second in 0..=300 {
        let now = f64::from(second);
        beliefs.see(&[(ADA, truth)], now, &rates);
        let believed = beliefs.of_seen(ADA, &truth, now, &rates).unwrap().moods[AFRAID];
        assert!(near(believed, 0.6), "at {second}: {believed}");
        assert!(near(
            beliefs.of(ADA, now, &rates).unwrap().moods[AFRAID],
            0.6
        ));
    }
}

#[test]
fn a_need_seen_to_change_is_believed_over_a_while_too() {
    let rates = lingering_only();
    let mut beliefs = Beliefs::default();
    beliefs.see(&[(ADA, shown(0.0, 0.0, 0.2))], 0.0, &rates);
    // She eats in front of the believer.
    let fed = shown(0.0, 0.0, 1.0);
    for second in 1..=30 {
        beliefs.see(&[(ADA, fed)], f64::from(second), &rates);
    }
    let believed = beliefs.of_seen(ADA, &fed, 30.0, &rates).unwrap().drives[FED];
    assert!(near(believed, 0.6), "{believed}");
}

// --- hearing ---

#[test]
fn a_newer_sighting_told_replaces_an_older_belief() {
    let rates = rates();
    let (mut walter, mut bess) = (Beliefs::default(), Beliefs::default());
    // Bess saw Ada calm at 10; Walter saw her frightened at 50.
    bess.see(&[(ADA, shown(0.0, 0.0, 1.0))], 10.0, &rates);
    bess.see(&[], 10.0, &rates);
    walter.see(&[(ADA, shown(0.8, 0.0, 0.4))], 50.0, &rates);
    walter.see(&[], 50.0, &rates);
    // They chat at 60: Bess takes Walter's, and Walter keeps his own.
    let (his, hers) = (walter.about(ADA).unwrap(), bess.about(ADA).unwrap());
    assert!(bess.hear(his));
    assert!(!walter.hear(hers));
    let believed = bess.of(ADA, 50.0, &rates).unwrap();
    assert!(close(believed.moods[AFRAID], 0.8) && close(believed.drives[FED], 0.4));
    // It keeps the time of Walter's sighting, so it is as stale as his, and fades from then.
    assert_eq!(bess.seen(ADA), Some(50.0));
    assert!(close(
        bess.of(ADA, 170.0, &rates).unwrap().moods[AFRAID],
        0.4
    ));
    // Told again, it is nothing new.
    assert!(!bess.hear(his));
}

#[test]
fn someone_never_seen_can_be_heard_of() {
    let rates = rates();
    let (mut walter, mut bess) = (Beliefs::default(), Beliefs::default());
    walter.see(&[(ADA, shown(0.5, 0.0, 1.0))], 20.0, &rates);
    assert!(bess.hear(walter.about(ADA).unwrap()));
    assert!(close(
        bess.of(ADA, 20.0, &rates).unwrap().moods[AFRAID],
        0.5
    ));
    assert_eq!(walter.about(BOB), None);
}

#[test]
fn nobody_is_told_how_someone_in_front_of_them_is() {
    let rates = rates();
    let (mut walter, mut bess) = (Beliefs::default(), Beliefs::default());
    // Bess came believing Ada frightened and is looking at her; Walter saw Ada later, calm,
    // before Ada walked over. Bess goes on believing her own lingering impression.
    bess.see(&[(ADA, shown(0.8, 0.0, 1.0))], 0.0, &rates);
    walter.see(&[(ADA, shown(0.0, 0.0, 1.0))], 5.0, &rates);
    bess.see(&[(ADA, shown(0.8, 0.0, 1.0))], 6.0, &rates);
    assert!(!bess.hear(walter.about(ADA).unwrap()));
}

// --- sixteen ---

#[test]
fn the_seventeenth_pushes_out_the_belief_longest_unrefreshed() {
    let rates = rates();
    let mut beliefs = Beliefs::default();
    // Sixteen people, each seen a second after the last and then gone.
    for index in 0..16u32 {
        let now = f64::from(index);
        beliefs.see(
            &[(EntityNumber(10 + index), shown(0.5, 0.0, 1.0))],
            now,
            &rates,
        );
    }
    assert_eq!(beliefs.len(), 16);
    // The first is seen again, so the second is now the longest unrefreshed.
    beliefs.see(&[(EntityNumber(10), shown(0.5, 0.0, 1.0))], 20.0, &rates);
    beliefs.see(&[(EntityNumber(99), shown(0.1, 0.0, 1.0))], 21.0, &rates);
    assert_eq!(beliefs.len(), 16);
    assert!(beliefs.of(EntityNumber(99), 21.0, &rates).is_some());
    assert!(beliefs.of(EntityNumber(10), 21.0, &rates).is_some());
    assert_eq!(beliefs.of(EntityNumber(11), 21.0, &rates), None);
    // A tale of an eighteenth does the same.
    let mut other = Beliefs::default();
    other.see(&[(EntityNumber(77), shown(0.9, 0.0, 1.0))], 22.0, &rates);
    assert!(beliefs.hear(other.about(EntityNumber(77)).unwrap()));
    assert_eq!(beliefs.len(), 16);
    assert_eq!(beliefs.of(EntityNumber(12), 22.0, &rates), None);
}

#[test]
fn a_belief_rests_on_the_last_time_they_were_in_sight() {
    let rates = rates();
    let mut beliefs = Beliefs::default();
    // In sight from 0 to 40, and found gone at the look at 41.
    for second in 0..=40 {
        beliefs.see(&[(ADA, shown(0.6, 0.0, 1.0))], f64::from(second), &rates);
    }
    beliefs.see(&[], 41.0, &rates);
    assert_eq!(beliefs.seen(ADA), Some(41.0));
    // So the fading starts there: a half-life on, half as afraid.
    assert!(close(
        beliefs.of(ADA, 161.0, &rates).unwrap().moods[AFRAID],
        0.3
    ));
}

#[test]
fn a_clock_that_reads_earlier_fades_nothing() {
    let rates = rates();
    let mut beliefs = Beliefs::default();
    beliefs.see(&[(ADA, shown(0.6, 0.0, 1.0))], 100.0, &rates);
    beliefs.see(&[], 101.0, &rates);
    assert!(close(
        beliefs.of(ADA, 40.0, &rates).unwrap().moods[AFRAID],
        0.6
    ));
    assert!(close(
        beliefs.of(ADA, f64::NAN, &rates).unwrap().moods[AFRAID],
        0.6
    ));
}
