//! M13 step 9: the awareness meter and the memory of sources. The meter rises with what an
//! animal sees and hears and decays when left alone; its thresholds give calm, wary and alarmed.
//! A short memory keeps where and when each source was last sensed. M11's trees read both
//! through the game's `Context`, with no blackboard.

use core::f64::consts::PI;

use engine_behavior::sense::{
    Alert, Awareness, AwarenessSettings, Eye, HearingSettings, Memory, Noise, SightSettings,
    SightZone, Target,
};
use engine_behavior::{
    Context, Curve, Dice, Tree, action, condition, option, selector, sequence, utility,
};
use engine_core::ease::Ease;
use engine_core::state_hash::state_hash;
use engine_core::vec::Vec2;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 0.25;

/// No hysteresis, so these tests read the thresholds alone; the band has tests of its own.
fn settings() -> AwarenessSettings {
    AwarenessSettings {
        wary: 0.25,
        alarmed: 0.75,
        hysteresis: 0.0,
        decay: 0.5,
        hold_steps: 2,
        memory_slots: 2,
        forget_steps: 100,
    }
}

type Meter = Awareness<u32>;

#[test]
fn an_animal_starts_calm_with_nothing_remembered() {
    let a = Meter::new();
    assert_eq!(a.level(), 0.0);
    assert_eq!(a.alert(&settings()), Alert::Calm);
    assert!(a.memories().is_empty());
    assert_eq!(a.latest(), None);
    assert_eq!(a.freshness(0, &settings()), 0.0);
    assert_eq!(a, Meter::default());
}

#[test]
fn a_stimulus_raises_the_meter_and_the_thresholds_name_the_state() {
    let s = settings();
    let mut a = Meter::new();
    a.sense(0.125, 0);
    assert_eq!((a.level(), a.alert(&s)), (0.125, Alert::Calm));
    a.sense(0.125, 1);
    // A threshold is reached when the level equals it.
    assert_eq!((a.level(), a.alert(&s)), (0.25, Alert::Wary));
    a.sense(0.25, 2);
    assert_eq!((a.level(), a.alert(&s)), (0.5, Alert::Wary));
    a.sense(0.25, 3);
    assert_eq!((a.level(), a.alert(&s)), (0.75, Alert::Alarmed));
    // The meter is full at 1.
    a.sense(5.0, 4);
    assert_eq!((a.level(), a.alert(&s)), (1.0, Alert::Alarmed));
    assert!(Alert::Calm < Alert::Wary && Alert::Wary < Alert::Alarmed);
}

#[test]
fn a_stimulus_that_is_not_above_zero_does_nothing() {
    let s = settings();
    let mut a = Meter::new();
    a.sense(0.5, 10);
    for nothing in [0.0, -1.0, f64::NAN] {
        a.sense(nothing, 20);
    }
    assert_eq!(a.level(), 0.5);
    // Nor did it count as being sensed at step 20: the decay runs from step 10.
    a.settle(DT, 20, &s);
    assert_eq!(a.level(), 0.375);
}

#[test]
fn seeing_adds_the_rate_over_the_time_and_remembers_the_place() {
    let s = settings();
    let sight = SightSettings {
        zones: vec![SightZone {
            range: 100.0,
            half_angle: PI,
            rate: 0.5,
        }],
    };
    let eye = Eye {
        pos: Vec2::ZERO,
        facing: Vec2::new(1.0, 0.0),
    };
    let hunter = Target::plain(Vec2::new(30.0, 40.0));
    let sighting = sight.see(&eye, &hunter).unwrap();
    let mut a = Meter::new();
    // Half a point a second for a quarter second, four times: wary after two, then half way.
    for step in 0..4 {
        a.see(7, hunter.pos, &sighting, DT, step, &s);
    }
    assert_eq!(a.level(), 0.5);
    assert_eq!(
        a.memory(7),
        Some(&Memory {
            source: 7,
            pos: Vec2::new(30.0, 40.0),
            step: 3
        })
    );
}

#[test]
fn hearing_adds_its_stimulus_at_once_and_remembers_where_the_noise_was() {
    let s = settings();
    let ears = HearingSettings {
        threshold: 1.0,
        gain: 0.125,
        max_noises: 4,
    };
    let shot = Noise {
        pos: Vec2::new(50.0, 0.0),
        loudness: 10_000.0,
        source: 3u32,
    };
    // Level 4 at the origin, so the stimulus is half a point.
    let heard = ears.hear_one(Vec2::ZERO, &shot).unwrap();
    let mut a = Meter::new();
    a.hear(&heard, 12, &s);
    assert_eq!(a.level(), 0.5);
    assert_eq!(a.alert(&s), Alert::Wary);
    assert_eq!(
        a.latest(),
        Some(&Memory {
            source: 3,
            pos: Vec2::new(50.0, 0.0),
            step: 12
        })
    );
}

#[test]
fn the_meter_holds_then_decays_to_zero() {
    let s = settings();
    let mut a = Meter::new();
    a.sense(0.5, 10);
    // Held for the step of the stimulus and the two after it.
    for step in 10..=12 {
        a.settle(DT, step, &s);
        assert_eq!(a.level(), 0.5, "step {step}");
    }
    // Then half a point a second.
    a.settle(DT, 13, &s);
    assert_eq!(a.level(), 0.375);
    a.settle(DT, 14, &s);
    assert_eq!(a.level(), 0.25);
    assert_eq!(a.alert(&s), Alert::Wary);
    a.settle(DT, 15, &s);
    assert_eq!(a.alert(&s), Alert::Calm);
    for step in 16..40 {
        a.settle(DT, step, &s);
    }
    assert_eq!(a.level(), 0.0);
}

#[test]
fn a_new_stimulus_starts_the_hold_again() {
    let s = settings();
    let mut a = Meter::new();
    a.sense(0.5, 10);
    a.settle(DT, 13, &s);
    assert_eq!(a.level(), 0.375);
    a.sense(0.125, 14);
    a.settle(DT, 14, &s);
    a.settle(DT, 16, &s);
    assert_eq!(a.level(), 0.5);
    a.settle(DT, 17, &s);
    assert_eq!(a.level(), 0.375);
}

#[test]
fn settling_notes_the_step_the_meter_became_alarmed() {
    // M13 contagion from fresh alarms only (DECISIONS.md, 2026-11-12, "Track G, choices
    // revisited in the M9, M3 and M13 demos"): the alarm's own clock starts when it begins.
    let s = settings();
    let mut a = Meter::new();
    assert_eq!(a.alarmed_since(), None);
    // Wary is not alarmed.
    a.sense(0.5, 3);
    a.settle(DT, 3, &s);
    assert_eq!(a.alarmed_since(), None);
    // Reaching the threshold is, and it is noted at the step's settle.
    a.sense(0.25, 4);
    assert_eq!(a.alarmed_since(), None);
    a.settle(DT, 4, &s);
    assert_eq!(a.alarmed_since(), Some(4));
    // More fright while alarmed doesn't restart the clock.
    a.sense(0.25, 6);
    a.settle(DT, 6, &s);
    assert_eq!(a.alarmed_since(), Some(4));
    // Falling below the threshold ends the alarm (held for steps 7 and 8, then 0.125 a step:
    // 0.875, 0.75, 0.625); a new one starts its own clock.
    for step in 7..=10 {
        a.settle(DT, step, &s);
    }
    assert_eq!(a.alarmed_since(), Some(4));
    a.settle(DT, 11, &s);
    assert_eq!(a.alert(&s), Alert::Wary);
    assert_eq!(a.alarmed_since(), None);
    a.sense(1.0, 20);
    a.settle(DT, 20, &s);
    assert_eq!(a.alarmed_since(), Some(20));
}

#[test]
fn with_no_decay_awareness_never_falls() {
    // Splinter Cell: Blacklist's guards don't lower raised awareness ([P5]): decay is a setting.
    let s = AwarenessSettings {
        decay: 0.0,
        ..settings()
    };
    let mut a = Meter::new();
    a.sense(0.8, 0);
    for step in 0..10_000 {
        a.settle(DT, step, &s);
    }
    assert_eq!(a.level(), 0.8);
    assert_eq!(a.alert(&s), Alert::Alarmed);
}

// Hysteresis on the thresholds (DECISIONS.md, 2026-11-13, "Track G, M13's choices revisited in
// its demo, and three choices built Nov 12", item 2): an animal leaves a state only once its
// level falls `hysteresis` below that state's threshold; entering is unchanged.

/// A band of an eighth, and a decay of a thirty-second a step with no hold, all exact in
/// binary, so the levels below are exact.
fn banded() -> AwarenessSettings {
    AwarenessSettings {
        hysteresis: 0.125,
        decay: 0.125,
        hold_steps: 0,
        ..settings()
    }
}

/// The states a meter goes through while its level hovers just under `threshold`: it is
/// raised to the threshold, then on odd steps falls a thirty-second below it and on even steps
/// is raised back, for 40 steps. Also the steps its alarm was noted on.
fn hover(s: &AwarenessSettings, threshold: f64) -> (Vec<Alert>, Vec<Option<u32>>) {
    let mut a = Meter::new();
    a.sense(threshold, 0);
    let mut states = Vec::new();
    let mut since = Vec::new();
    for step in 0..40 {
        if step > 0 && step % 2 == 0 {
            a.sense(0.03125, step);
        }
        a.settle(DT, step, s);
        let want = if step % 2 == 1 {
            threshold - 0.03125
        } else {
            threshold
        };
        assert_eq!(a.level(), want, "step {step}");
        states.push(a.alert(s));
        since.push(a.alarmed_since());
    }
    (states, since)
}

#[test]
fn a_level_hovering_at_a_threshold_no_longer_flickers() {
    // With the band, an animal that reached alarmed stays alarmed, and its alarm keeps the
    // step it began on.
    let (states, since) = hover(&banded(), 0.75);
    assert_eq!(states, vec![Alert::Alarmed; 40]);
    assert_eq!(since, vec![Some(0); 40]);
    // The same at wary.
    let (states, since) = hover(&banded(), 0.25);
    assert_eq!(states, vec![Alert::Wary; 40]);
    assert_eq!(since, vec![None; 40]);
    // Without it, the state flickers every step and every return is a new alarm.
    let plain = AwarenessSettings {
        hysteresis: 0.0,
        ..banded()
    };
    let (states, since) = hover(&plain, 0.75);
    for (step, (state, since)) in states.iter().zip(&since).enumerate() {
        let step = step as u32;
        if step % 2 == 1 {
            assert_eq!((*state, *since), (Alert::Wary, None), "step {step}");
        } else {
            assert_eq!(
                (*state, *since),
                (Alert::Alarmed, Some(step)),
                "step {step}"
            );
        }
    }
}

#[test]
fn leaving_a_state_needs_the_level_to_fall_the_band_below_its_threshold() {
    let s = banded();
    let mut a = Meter::new();
    a.sense(1.0, 0);
    a.settle(DT, 0, &s);
    assert_eq!((a.level(), a.alert(&s)), (1.0, Alert::Alarmed));
    // A thirty-second a step: alarmed down to 0.625 (an eighth below 0.75) inclusive, wary
    // from there down to 0.125 (an eighth below 0.25) inclusive, then calm.
    for step in 1..=32 {
        a.settle(DT, step, &s);
        let level = 1.0 - 0.03125 * step as f64;
        assert_eq!(a.level(), level, "step {step}");
        let want = if level >= 0.625 {
            Alert::Alarmed
        } else if level >= 0.125 {
            Alert::Wary
        } else {
            Alert::Calm
        };
        assert_eq!(a.alert(&s), want, "step {step}");
        // The alarm lasts as long as the state, and ends on the settle that leaves it.
        let since = if want == Alert::Alarmed {
            Some(0)
        } else {
            None
        };
        assert_eq!(a.alarmed_since(), since, "step {step}");
    }
    // Entering is unchanged: a calm animal is wary at the wary threshold, not before, and the
    // band gives no head start back into alarmed.
    let mut b = Meter::new();
    b.sense(0.21875, 0);
    b.settle(DT, 0, &s);
    assert_eq!(b.alert(&s), Alert::Calm);
    b.sense(0.03125, 0);
    assert_eq!(b.alert(&s), Alert::Wary);
    b.settle(DT, 0, &s);
    b.sense(0.5, 0);
    b.settle(DT, 0, &s);
    assert_eq!((b.level(), b.alert(&s)), (0.75, Alert::Alarmed));
    let mut c = Meter::new();
    c.sense(0.71875, 0);
    c.settle(DT, 0, &s);
    c.settle(DT, 0, &s);
    assert_eq!((c.alert(&s), c.alarmed_since()), (Alert::Wary, None));
    // Between settles the state goes up with the level, read live, as before.
    let mut d = Meter::new();
    d.sense(0.8, 0);
    assert_eq!(d.alert(&s), Alert::Alarmed);
}

#[test]
fn the_band_has_a_default() {
    let s = AwarenessSettings {
        hysteresis: AwarenessSettings::DEFAULT_HYSTERESIS,
        ..settings()
    };
    assert!(s.hysteresis > 0.0 && s.hysteresis < s.wary);
    // A band that isn't above 0 is no band.
    for hysteresis in [0.0, -0.5, f64::NAN] {
        let s = AwarenessSettings {
            hysteresis,
            ..banded()
        };
        let (states, _) = hover(&s, 0.75);
        assert_eq!(states[1], Alert::Wary, "band {hysteresis}");
    }
}

#[test]
fn a_source_sensed_again_updates_its_one_memory() {
    let s = settings();
    let mut a = Meter::new();
    a.remember(7, Vec2::new(1.0, 1.0), 5, &s);
    a.remember(7, Vec2::new(2.0, 2.0), 9, &s);
    assert_eq!(a.memories().len(), 1);
    let m = *a.memory(7).unwrap();
    assert_eq!((m.pos, m.step), (Vec2::new(2.0, 2.0), 9));
    assert_eq!(m.age(9), 0);
    assert_eq!(m.age(30), 21);
    // An age can't be negative.
    assert_eq!(m.age(4), 0);
    // An older report of the same source doesn't replace a newer one.
    a.remember(7, Vec2::new(3.0, 3.0), 6, &s);
    assert_eq!(a.memory(7).unwrap().step, 9);
    assert_eq!(a.memory(8), None);
}

#[test]
fn the_memory_keeps_the_newest_sources_in_any_order_of_arrival() {
    let s = settings();
    let mut a = Meter::new();
    a.remember(1, Vec2::new(1.0, 0.0), 1, &s);
    a.remember(2, Vec2::new(2.0, 0.0), 2, &s);
    a.remember(3, Vec2::new(3.0, 0.0), 3, &s);
    // Two slots: the oldest went.
    let sources: Vec<u32> = a.memories().iter().map(|m| m.source).collect();
    assert_eq!(sources, [2, 3]);
    // Something older than everything kept is not let in.
    a.remember(9, Vec2::ZERO, 0, &s);
    assert_eq!(a.memory(9), None);

    // The same reports in any order leave the same memory, ties going to the smaller source.
    let reports = [(7u32, 4u32), (4, 4), (5, 4), (6, 2)];
    let mut expected: Option<Meter> = None;
    let orders = [[0, 1, 2, 3], [3, 2, 1, 0], [1, 3, 0, 2], [2, 0, 3, 1]];
    for order in orders {
        let mut b = Meter::new();
        for i in order {
            let (source, step) = reports[i];
            b.remember(source, Vec2::new(source as f64, 0.0), step, &s);
        }
        let kept: Vec<u32> = b.memories().iter().map(|m| m.source).collect();
        assert_eq!(kept, [4, 5], "order {order:?}");
        match &expected {
            None => expected = Some(b),
            Some(first) => assert_eq!(&b, first),
        }
    }
}

#[test]
fn with_no_slots_nothing_is_remembered() {
    let s = AwarenessSettings {
        memory_slots: 0,
        ..settings()
    };
    let mut a = Meter::new();
    a.remember(1, Vec2::ZERO, 1, &s);
    assert!(a.memories().is_empty());
}

#[test]
fn a_memory_is_forgotten_after_the_set_number_of_steps() {
    let s = settings();
    let mut a = Meter::new();
    a.remember(1, Vec2::ZERO, 10, &s);
    a.remember(2, Vec2::ZERO, 60, &s);
    a.settle(DT, 110, &s);
    // 100 steps old is still kept; 101 is not.
    assert_eq!(a.memories().len(), 2);
    a.settle(DT, 111, &s);
    let sources: Vec<u32> = a.memories().iter().map(|m| m.source).collect();
    assert_eq!(sources, [2]);
}

#[test]
fn the_latest_memory_and_its_freshness() {
    let s = settings();
    let mut a = Meter::new();
    a.remember(5, Vec2::new(5.0, 0.0), 20, &s);
    a.remember(2, Vec2::new(2.0, 0.0), 40, &s);
    assert_eq!(a.latest().unwrap().source, 2);
    // Fresh when just sensed, fading in a straight line to nothing at `forget_steps`.
    assert_eq!(a.freshness(40, &s), 1.0);
    assert_eq!(a.freshness(65, &s), 0.75);
    assert_eq!(a.freshness(90, &s), 0.5);
    assert_eq!(a.freshness(140, &s), 0.0);
    assert_eq!(a.freshness(500, &s), 0.0);
    // Two sources at the same step: the smaller source is the latest.
    a.remember(1, Vec2::new(1.0, 0.0), 40, &s);
    assert_eq!(a.latest().unwrap().source, 1);
}

#[test]
fn the_state_hash_covers_the_level_the_hold_the_state_the_alarm_and_the_memory() {
    let s = settings();
    let base = || {
        let mut a = Meter::new();
        a.sense(0.5, 3);
        a.remember(1, Vec2::new(1.0, 2.0), 3, &s);
        a
    };
    assert_eq!(state_hash(&base()), state_hash(&base()));
    let mut level = base();
    level.sense(0.125, 3);
    let mut hold = Meter::new();
    hold.sense(0.5, 4);
    hold.remember(1, Vec2::new(1.0, 2.0), 3, &s);
    let mut place = base();
    place.remember(1, Vec2::new(1.0, 2.5), 3, &s);
    let mut more = base();
    more.remember(2, Vec2::new(1.0, 2.0), 3, &s);
    let fresh = Meter::new();
    // The same level and hold, one noted as alarmed by a settle and one not yet.
    let mut unnoted = Meter::new();
    unnoted.sense(1.0, 3);
    let mut noted = unnoted.clone();
    noted.settle(DT, 3, &s);
    // The same level, hold and memory, one found wary by a settle and one not yet: the state
    // the band holds is part of the hash.
    let mut wary = base();
    wary.settle(DT, 3, &s);
    assert_eq!(
        (wary.level(), wary.memories()),
        (base().level(), base().memories())
    );
    let hashes = [
        state_hash(&base()),
        state_hash(&level),
        state_hash(&hold),
        state_hash(&place),
        state_hash(&more),
        state_hash(&fresh),
        state_hash(&unnoted),
        state_hash(&noted),
        state_hash(&wary),
    ];
    for i in 0..hashes.len() {
        for j in 0..i {
            assert_ne!(hashes[i], hashes[j], "{i} and {j}");
        }
    }
}

// The meter and the memory as a tree's conditions and utility inputs.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Flee,
    Watch,
    Search,
    Graze,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cond {
    Alarmed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum In {
    Awareness,
    Freshness,
    Ease,
}

struct View<'a> {
    meter: &'a Meter,
    settings: &'a AwarenessSettings,
    step: u32,
}

impl Context<Cond, In> for View<'_> {
    fn condition(&self, c: &Cond) -> bool {
        match c {
            Cond::Alarmed => self.meter.alert(self.settings) == Alert::Alarmed,
        }
    }

    fn input(&self, k: &In) -> f64 {
        match k {
            In::Awareness => self.meter.level(),
            In::Freshness => self.meter.freshness(self.step, self.settings),
            In::Ease => 1.0 - self.meter.level(),
        }
    }
}

#[test]
fn a_tree_reads_the_meter_and_the_memory_through_the_context() {
    let s = settings();
    let tree: Tree<Act, Cond, In> = Tree::build(selector(vec![
        sequence(vec![condition(Cond::Alarmed), action(Act::Flee)]),
        utility(vec![
            option(action(Act::Watch)).consider(In::Awareness, Curve::Ease(Ease::Linear)),
            option(action(Act::Search))
                .weight(0.4)
                .consider(In::Freshness, Curve::Ease(Ease::Linear)),
            option(action(Act::Graze))
                .weight(0.3)
                .consider(In::Ease, Curve::Ease(Ease::Linear)),
        ]),
    ]))
    .unwrap_or_else(|errors| panic!("{errors:?}"));
    let intent = |meter: &Meter, step: u32| {
        let mut brain = tree.brain();
        let view = View {
            meter,
            settings: &s,
            step,
        };
        let dice = Dice {
            seed: 1,
            entity: 0,
            step,
        };
        tree.tick(&mut brain, &view, dice);
        tree.intent(&brain).copied()
    };

    // Calm, nothing remembered: watch scores 0, search 0, graze 0.3.
    let mut a = Meter::new();
    assert_eq!(intent(&a, 0), Some(Act::Graze));
    // Half aware of a noise just heard: watch 0.5, search 0.4, graze 0.15.
    a.sense(0.5, 0);
    a.remember(9, Vec2::new(10.0, 0.0), 0, &s);
    assert_eq!(intent(&a, 0), Some(Act::Watch));
    // The level has decayed to an eighth but the memory is still fresh: watch 0.125, search
    // 0.4 x 0.9, graze 0.2625.
    let mut later = Meter::new();
    later.sense(0.125, 0);
    later.remember(9, Vec2::new(10.0, 0.0), 0, &s);
    assert_eq!(intent(&later, 10), Some(Act::Search));
    // Alarmed: the condition wins before any scoring.
    a.sense(0.25, 1);
    assert_eq!(intent(&a, 1), Some(Act::Flee));
}
