//! M13 step 12: alarm through a flock or herd, and double buffering. An animal that becomes
//! alarmed calls, which its neighbours hear, and neighbours that see an alarmed animal grow
//! alarmed by its distance and apparent size ([P18] in the design document). Every animal reads
//! what the others showed and sounded on the step before, so an alarm moves one hop a step and
//! the order the animals are updated in doesn't matter. An animal spreads alarm by sight only
//! for a short while after it became alarmed, so a herd startles together and then settles
//! (`DECISIONS.md`, 2026-11-12, "Track G, choices revisited in the M9, M3 and M13 demos").

use core::f64::consts::PI;

use engine_behavior::sense::{
    AlarmSettings, Alert, Awareness, AwarenessSettings, Eye, GroupCalls, HearingSettings, Noise,
    NoiseQueue, SightSettings, SightZone, Snapshot,
};
use engine_behavior::{
    Context, Curve, Dice, Tree, action, condition, option, selector, sequence, utility,
};
use engine_core::ease::Ease;
use engine_core::state_hash::{StateHash, StateHasher, state_hash};
use engine_core::vec::Vec2;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 0.25;
/// A bird's width, for its apparent size.
const SIZE: f64 = 5.0;

fn v(x: f64, y: f64) -> Vec2 {
    Vec2::new(x, y)
}

fn all_round(range: f64) -> SightSettings {
    SightSettings {
        zones: vec![SightZone {
            range,
            half_angle: PI,
            rate: 1.0,
        }],
    }
}

fn eye() -> Eye {
    Eye {
        pos: Vec2::ZERO,
        facing: v(1.0, 0.0),
    }
}

const ALARM: AlarmSettings = AlarmSettings {
    call_loudness: 144.0,
    contagion: 8.0,
    spread_steps: AlarmSettings::DEFAULT_SPREAD_STEPS,
    call_gap_steps: AlarmSettings::DEFAULT_CALL_GAP_STEPS,
};

#[test]
fn an_animal_calls_when_it_becomes_alarmed_and_only_then() {
    let pos = v(3.0, 4.0);
    assert_eq!(
        ALARM.call(Alert::Calm, Alert::Alarmed, pos, 7u32),
        Some(Noise {
            pos,
            loudness: 144.0,
            source: 7
        })
    );
    assert!(ALARM.call(Alert::Wary, Alert::Alarmed, pos, 7u32).is_some());
    // Staying alarmed, calming down, or merely growing wary makes no call.
    for (before, after) in [
        (Alert::Alarmed, Alert::Alarmed),
        (Alert::Alarmed, Alert::Wary),
        (Alert::Alarmed, Alert::Calm),
        (Alert::Calm, Alert::Wary),
        (Alert::Calm, Alert::Calm),
        (Alert::Wary, Alert::Wary),
    ] {
        assert_eq!(ALARM.call(before, after, pos, 7u32), None);
    }
    // A kind with no call is silent.
    let silent = AlarmSettings {
        call_loudness: 0.0,
        ..ALARM
    };
    assert_eq!(silent.call(Alert::Calm, Alert::Alarmed, pos, 7u32), None);
}

// At most one alarm call per group within a few seconds (DECISIONS.md, 2026-11-13, "Track G,
// M13's choices revisited in its demo, and three choices built Nov 12", item 3). The game names
// the groups; here a group is a number.

fn call_from(source: u32) -> Noise<u32> {
    Noise {
        pos: v(source as f64, 0.0),
        loudness: 144.0,
        source,
    }
}

#[test]
fn a_group_calls_once_in_its_gap_and_again_after_it() {
    let alarm = AlarmSettings {
        call_gap_steps: 5,
        ..ALARM
    };
    let mut calls: GroupCalls<u8, u32> = GroupCalls::new();
    assert_eq!(calls.last_call(0), None);
    assert!(!calls.quiet(0, 0, &alarm));
    // Three of group 0 and one of group 1 become alarmed on step 10: one call each.
    for source in [7, 3, 9] {
        calls.offer(0, call_from(source), 10, &alarm);
    }
    calls.offer(1, call_from(20), 10, &alarm);
    // The smallest source of each group calls, in group order.
    assert_eq!(calls.take(10), vec![call_from(3), call_from(20)]);
    assert_eq!(calls.last_call(0), Some(10));
    // Inside the gap (steps 10 to 14) group 0 is quiet: its members' calls are dropped.
    for step in 11..15 {
        assert!(calls.quiet(0, step, &alarm), "step {step}");
        calls.offer(0, call_from(1), step, &alarm);
        assert_eq!(calls.take(step), vec![], "step {step}");
    }
    // After it, the group may call again; its window starts over from that call.
    assert!(!calls.quiet(0, 15, &alarm));
    calls.offer(0, call_from(8), 15, &alarm);
    assert_eq!(calls.take(15), vec![call_from(8)]);
    assert_eq!(calls.last_call(0), Some(15));
    assert_eq!(calls.last_call(1), Some(10));
    // A step with no offers sends nothing and changes nothing.
    assert_eq!(calls.take(16), vec![]);
    assert_eq!(calls.last_call(0), Some(15));
}

#[test]
fn which_member_calls_does_not_depend_on_the_order_of_the_offers() {
    let orders: [[u32; 5]; 3] = [[1, 2, 3, 4, 5], [5, 4, 3, 2, 1], [3, 5, 1, 4, 2]];
    let mut first = None;
    for order in orders {
        let mut calls: GroupCalls<u8, u32> = GroupCalls::new();
        for source in order {
            calls.offer((source % 2) as u8, call_from(source), 0, &ALARM);
        }
        let sent = calls.take(0);
        assert_eq!(sent, vec![call_from(2), call_from(1)], "order {order:?}");
        match &first {
            None => first = Some(state_hash(&calls)),
            Some(hash) => assert_eq!(state_hash(&calls), *hash, "order {order:?}"),
        }
    }
}

#[test]
fn a_silent_kind_offers_no_call_and_the_gap_has_a_default() {
    // Deer are silent (call loudness 0): no call to offer, so none is sent.
    let silent = AlarmSettings {
        call_loudness: 0.0,
        ..ALARM
    };
    let mut calls: GroupCalls<u8, u32> = GroupCalls::new();
    if let Some(call) = silent.call(Alert::Calm, Alert::Alarmed, Vec2::ZERO, 1u32) {
        calls.offer(0, call, 0, &silent);
    }
    assert_eq!(calls.take(0), vec![]);
    assert_eq!(calls.last_call(0), None);
    // Three seconds at a 60-a-second step.
    assert_eq!(AlarmSettings::DEFAULT_CALL_GAP_STEPS, 180);
    // A gap of 0 still lets a group call only once a step.
    let none = AlarmSettings {
        call_gap_steps: 0,
        ..ALARM
    };
    calls.offer(0, call_from(4), 1, &none);
    calls.offer(0, call_from(2), 1, &none);
    assert_eq!(calls.take(1), vec![call_from(2)]);
    assert!(!calls.quiet(0, 1, &none));
    calls.offer(0, call_from(4), 2, &none);
    assert_eq!(calls.take(2), vec![call_from(4)]);
}

#[test]
fn the_group_calls_hash_covers_the_last_calls_and_the_offers() {
    let base = || {
        let mut calls: GroupCalls<u8, u32> = GroupCalls::new();
        calls.offer(0, call_from(3), 10, &ALARM);
        calls.take(10);
        calls
    };
    assert_eq!(state_hash(&base()), state_hash(&base()));
    let later = {
        let mut calls: GroupCalls<u8, u32> = GroupCalls::new();
        calls.offer(0, call_from(3), 11, &ALARM);
        calls.take(11);
        calls
    };
    let other_group = {
        let mut calls: GroupCalls<u8, u32> = GroupCalls::new();
        calls.offer(1, call_from(3), 10, &ALARM);
        calls.take(10);
        calls
    };
    let mut offered = base();
    offered.offer(2, call_from(5), 12, &ALARM);
    let hashes = [
        state_hash(&base()),
        state_hash(&later),
        state_hash(&other_group),
        state_hash(&offered),
        state_hash(&GroupCalls::<u8, u32>::new()),
    ];
    for i in 0..hashes.len() {
        for j in 0..i {
            assert_ne!(hashes[i], hashes[j], "{i} and {j}");
        }
    }
}

#[test]
fn seeing_an_alarmed_animal_counts_by_its_distance_and_apparent_size() {
    let sight = all_round(100.0);
    let rate =
        |mate: Vec2, size: f64, visible: f64| ALARM.catch(&sight, &eye(), mate, size, visible);
    // Apparent size is the width over the distance: 5 wide at 10 is a half, so half the rate.
    assert_eq!(rate(v(10.0, 0.0), 5.0, 1.0), 4.0);
    // Twice as far, half as much; twice as big, twice as much.
    assert_eq!(rate(v(20.0, 0.0), 5.0, 1.0), 2.0);
    assert_eq!(rate(v(20.0, 0.0), 10.0, 1.0), 4.0);
    // Filling the view is the most there is.
    assert_eq!(rate(v(4.0, 0.0), 5.0, 1.0), 8.0);
    assert_eq!(rate(Vec2::ZERO, 5.0, 1.0), 8.0);
    // Half hidden, half as much; hidden, nothing.
    assert_eq!(rate(v(10.0, 0.0), 5.0, 0.5), 2.0);
    assert_eq!(rate(v(10.0, 0.0), 5.0, 0.0), 0.0);
    // Out of sight is out of mind: beyond every zone, or behind a cone.
    assert_eq!(rate(v(101.0, 0.0), 5.0, 1.0), 0.0);
    let cone = SightSettings {
        zones: vec![SightZone {
            range: 100.0,
            half_angle: PI / 4.0,
            rate: 0.001,
        }],
    };
    assert_eq!(ALARM.catch(&cone, &eye(), v(-10.0, 0.0), 5.0, 1.0), 0.0);
    // The zone's own rate is for threats; it doesn't scale the contagion.
    assert_eq!(ALARM.catch(&cone, &eye(), v(10.0, 0.0), 5.0, 1.0), 4.0);
    // A size that makes no sense catches nothing.
    assert_eq!(rate(v(10.0, 0.0), -5.0, 1.0), 0.0);
    assert_eq!(rate(v(10.0, 0.0), f64::NAN, 1.0), 0.0);
}

fn noise(x: f64, source: u32) -> Noise<u32> {
    Noise {
        pos: v(x, 0.0),
        loudness: 1.0,
        source,
    }
}

#[test]
fn a_noise_is_heard_the_step_after_it_is_made() {
    let mut queue: NoiseQueue<u32> = NoiseQueue::new();
    queue.send(noise(1.0, 5));
    // Not yet: this step's listeners hear what was made on the step before.
    assert!(queue.is_empty());
    assert_eq!(queue.iter().count(), 0);
    assert_eq!(queue.pending(), 1);
    queue.flip();
    assert_eq!(queue.len(), 1);
    assert_eq!(queue.iter().copied().collect::<Vec<_>>(), [noise(1.0, 5)]);
    assert_eq!(queue.pending(), 0);
    // And only on that step.
    queue.flip();
    assert!(queue.is_empty());
}

#[test]
fn the_queue_orders_noises_by_source_whatever_order_they_were_sent_in() {
    let sent = [noise(1.0, 5), noise(2.0, 2), noise(3.0, 9), noise(4.0, 2)];
    let mut expected: Option<Vec<Noise<u32>>> = None;
    // Each source's own noises are always sent in the same order; the sources' turns vary.
    for order in [[0, 1, 2, 3], [2, 1, 3, 0], [1, 3, 2, 0], [1, 0, 3, 2]] {
        let mut queue = NoiseQueue::new();
        for i in order {
            queue.send(sent[i]);
        }
        queue.flip();
        let heard: Vec<Noise<u32>> = queue.iter().copied().collect();
        assert_eq!(
            heard,
            [noise(2.0, 2), noise(4.0, 2), noise(1.0, 5), noise(3.0, 9)]
        );
        match &expected {
            None => expected = Some(heard),
            Some(first) => assert_eq!(&heard, first),
        }
    }
}

#[test]
fn a_snapshot_shows_the_step_before_in_key_order() {
    let mut shown: Snapshot<u32, &str> = Snapshot::new();
    shown.record(7, "seven");
    shown.record(3, "three");
    // Nothing shows until the step ends.
    assert_eq!(shown.get(7), None);
    assert!(shown.is_empty());
    shown.flip();
    assert_eq!(shown.len(), 2);
    assert_eq!(shown.get(7), Some(&"seven"));
    assert_eq!(shown.get(3), Some(&"three"));
    assert_eq!(shown.get(5), None);
    let listed: Vec<(u32, &str)> = shown.iter().map(|(k, t)| (k, *t)).collect();
    assert_eq!(listed, [(3, "three"), (7, "seven")]);
    // While the next step records, the last one still shows.
    shown.record(3, "three again");
    assert_eq!(shown.get(3), Some(&"three"));
    shown.flip();
    assert_eq!(shown.get(3), Some(&"three again"));
    // Whoever didn't record is gone.
    assert_eq!(shown.get(7), None);
}

#[test]
fn an_animal_spreads_alarm_only_for_a_while_after_it_became_alarmed() {
    // Never decays, so the animal stays alarmed throughout.
    let s = steady();
    let alarm = AlarmSettings {
        spread_steps: 3,
        ..ALARM
    };
    let mut meter: Awareness<u32> = Awareness::new();
    // A calm animal spreads nothing.
    assert!(!alarm.spreads(&meter, 0));
    meter.sense(1.0, 10);
    meter.settle(DT, 10, &s);
    // Three steps from the one it became alarmed on: 10, 11 and 12.
    for step in 10..13 {
        meter.settle(DT, step, &s);
        assert!(alarm.spreads(&meter, step), "step {step}");
    }
    for step in 13..40 {
        meter.settle(DT, step, &s);
        assert_eq!(meter.alert(&s), Alert::Alarmed);
        assert!(!alarm.spreads(&meter, step), "step {step}");
    }
    // A kind with no spread never passes alarm on by sight.
    let none = AlarmSettings {
        spread_steps: 0,
        ..ALARM
    };
    assert!(!none.spreads(&meter, 10));
    // The default is a second at a 60-a-second step.
    assert_eq!(AlarmSettings::DEFAULT_SPREAD_STEPS, 60);
}

#[test]
fn an_alarm_hovering_at_its_threshold_calls_and_spreads_once() {
    // Hysteresis (DECISIONS.md, 2026-11-13, "Track G, M13's choices revisited in its demo, and
    // three choices built Nov 12", item 2): a level that dips just under the alarmed threshold
    // and comes back is one alarm, not a new one each time, so it calls once and spreads for
    // one window. Without the band, each return was a fresh alarm that called and spread again.
    let alarm = AlarmSettings {
        spread_steps: 3,
        ..ALARM
    };
    let run = |hysteresis: f64| {
        // A thirty-second a step down with no hold, a thirty-second back up on even steps.
        let s = AwarenessSettings {
            hysteresis,
            decay: 0.125,
            hold_steps: 0,
            ..steady()
        };
        let mut meter: Awareness<u32> = Awareness::new();
        let (mut calls, mut spreading) = (Vec::new(), Vec::new());
        for step in 0..40u32 {
            let before = meter.alert(&s);
            if step == 0 {
                meter.sense(0.75, step);
            } else if step % 2 == 0 {
                meter.sense(0.03125, step);
            }
            meter.settle(DT, step, &s);
            if alarm
                .call(before, meter.alert(&s), Vec2::ZERO, 1u32)
                .is_some()
            {
                calls.push(step);
            }
            if alarm.spreads(&meter, step) {
                spreading.push(step);
            }
        }
        (calls, spreading)
    };
    assert_eq!(run(0.125), (vec![0], vec![0, 1, 2]));
    let (calls, spreading) = run(0.0);
    let evens: Vec<u32> = (0..40).step_by(2).collect();
    assert_eq!((calls, spreading), (evens.clone(), evens));
}

// A line of birds, 10 apart, each within reach of the birds beside it only.

#[derive(Clone, Copy, Debug, PartialEq)]
struct Shown {
    pos: Vec2,
    /// Whether it is spreading alarm: freshly alarmed, by its kind's `spread_steps`.
    alarmed: bool,
}

impl StateHash for Shown {
    fn hash_state(&self, hasher: &mut StateHasher) {
        self.pos.hash_state(hasher);
        self.alarmed.hash_state(hasher);
    }
}

struct Kind {
    awareness: AwarenessSettings,
    ears: HearingSettings,
    sight: SightSettings,
    alarm: AlarmSettings,
}

struct Marsh {
    birds: Vec<(Vec2, Awareness<u32>)>,
    noises: NoiseQueue<u32>,
    shown: Snapshot<u32, Shown>,
    step: u32,
}

impl StateHash for Marsh {
    fn hash_state(&self, hasher: &mut StateHasher) {
        (self.birds.len() as u64).hash_state(hasher);
        for (pos, meter) in &self.birds {
            pos.hash_state(hasher);
            meter.hash_state(hasher);
        }
        self.noises.hash_state(hasher);
        self.shown.hash_state(hasher);
        self.step.hash_state(hasher);
    }
}

fn marsh(count: usize) -> Marsh {
    Marsh {
        birds: (0..count)
            .map(|i| (v(10.0 * i as f64, 0.0), Awareness::new()))
            .collect(),
        noises: NoiseQueue::new(),
        shown: Snapshot::new(),
        step: 0,
    }
}

/// One step, updating the birds in `order`. On step 0 something scares bird 0.
fn step(m: &mut Marsh, kind: &Kind, order: &[usize]) {
    for &i in order {
        let (pos, meter) = &mut m.birds[i];
        let me = i as u32;
        let before = meter.alert(&kind.awareness);
        if m.step == 0 && i == 0 {
            meter.sense(1.0, m.step);
        }
        // Last step's calls.
        for heard in kind.ears.hear(*pos, Some(me), m.noises.iter()) {
            meter.hear(&heard, m.step, &kind.awareness);
        }
        // Last step's freshly alarmed birds, as far as this one sees them.
        let eye = Eye {
            pos: *pos,
            facing: v(1.0, 0.0),
        };
        for (key, mate) in m.shown.iter() {
            if key != me && mate.alarmed {
                let rate = kind.alarm.catch(&kind.sight, &eye, mate.pos, SIZE, 1.0);
                meter.sense(rate * DT, m.step);
            }
        }
        meter.settle(DT, m.step, &kind.awareness);
        let after = meter.alert(&kind.awareness);
        if let Some(call) = kind.alarm.call(before, after, *pos, me) {
            m.noises.send(call);
        }
        m.shown.record(
            me,
            Shown {
                pos: *pos,
                alarmed: kind.alarm.spreads(meter, m.step),
            },
        );
    }
    m.noises.flip();
    m.shown.flip();
    m.step += 1;
}

fn alarmed(m: &Marsh, kind: &Kind) -> Vec<bool> {
    m.birds
        .iter()
        .map(|(_, meter)| meter.alert(&kind.awareness) == Alert::Alarmed)
        .collect()
}

fn steady() -> AwarenessSettings {
    AwarenessSettings {
        wary: 0.25,
        alarmed: 0.75,
        hysteresis: AwarenessSettings::DEFAULT_HYSTERESIS,
        decay: 0.0,
        hold_steps: 0,
        memory_slots: 2,
        forget_steps: 100,
    }
}

/// Birds that alarm at once on hearing a call from the bird beside them (12 units of range, so
/// not from two birds away), and don't look at each other.
fn callers() -> Kind {
    Kind {
        awareness: steady(),
        ears: HearingSettings {
            threshold: 1.0,
            gain: 1.0,
            max_noises: 4,
        },
        sight: all_round(12.0),
        alarm: AlarmSettings {
            call_loudness: 144.0,
            contagion: 0.0,
            spread_steps: AlarmSettings::DEFAULT_SPREAD_STEPS,
            call_gap_steps: AlarmSettings::DEFAULT_CALL_GAP_STEPS,
        },
    }
}

/// Silent birds that alarm at once on seeing an alarmed bird beside them (sight reaches 12
/// units), and hear nothing.
fn watchers() -> Kind {
    Kind {
        awareness: steady(),
        ears: HearingSettings {
            threshold: 0.0,
            gain: 0.0,
            max_noises: 0,
        },
        sight: all_round(12.0),
        alarm: AlarmSettings {
            call_loudness: 0.0,
            contagion: 8.0,
            spread_steps: AlarmSettings::DEFAULT_SPREAD_STEPS,
            call_gap_steps: AlarmSettings::DEFAULT_CALL_GAP_STEPS,
        },
    }
}

fn one_hop_a_step(kind: &Kind) {
    let orders: [Vec<usize>; 3] = [
        (0..8).collect(),
        (0..8).rev().collect(),
        vec![3, 7, 0, 5, 1, 6, 2, 4],
    ];
    for order in &orders {
        let mut m = marsh(8);
        for steps in 1..=10usize {
            step(&mut m, kind, order);
            let reached = steps.min(8);
            let want: Vec<bool> = (0..8).map(|i| i < reached).collect();
            assert_eq!(
                alarmed(&m, kind),
                want,
                "after {steps} steps in order {order:?}"
            );
        }
    }
}

#[test]
fn an_alarm_call_moves_one_hop_a_step() {
    one_hop_a_step(&callers());
}

#[test]
fn an_alarm_seen_moves_one_hop_a_step() {
    one_hop_a_step(&watchers());
}

#[test]
fn any_update_order_gives_the_same_states() {
    // Both channels, neither enough to alarm a bird in one step (a call from the bird beside
    // it adds 0.45, the sight of it a quarter of a point a second), with decay: the mix of
    // calls, sight and fading has to come out the same however the birds are visited.
    let kind = Kind {
        awareness: AwarenessSettings {
            decay: 0.5,
            hold_steps: 2,
            ..steady()
        },
        ears: HearingSettings {
            threshold: 1.0,
            gain: 0.3,
            max_noises: 4,
        },
        sight: all_round(25.0),
        alarm: AlarmSettings {
            call_loudness: 150.0,
            contagion: 2.0,
            spread_steps: AlarmSettings::DEFAULT_SPREAD_STEPS,
            call_gap_steps: AlarmSettings::DEFAULT_CALL_GAP_STEPS,
        },
    };
    let orders: [Vec<usize>; 4] = [
        (0..12).collect(),
        (0..12).rev().collect(),
        vec![5, 11, 0, 7, 2, 9, 4, 1, 10, 3, 8, 6],
        vec![6, 8, 3, 10, 1, 4, 9, 2, 7, 0, 11, 5],
    ];
    let run = |order: &[usize]| {
        let mut m = marsh(12);
        let mut hashes = Vec::new();
        for _ in 0..40 {
            step(&mut m, &kind, order);
            hashes.push(state_hash(&m));
        }
        (hashes, alarmed(&m, &kind))
    };
    let first = run(&orders[0]);
    for order in &orders[1..] {
        assert_eq!(run(order), first, "order {order:?}");
    }
    // And the alarm did travel: the scare at one end reached past the birds beside it.
    let count = first.1.iter().filter(|&&a| a).count();
    assert!(count >= 3, "{count} alarmed: {:?}", first.1);
    // The hashes change while it travels.
    assert_ne!(first.0[0], first.0[5]);
}

// A herd huddled on a 3 by 3 grid, 5 apart (as wide as an animal, so a neighbour beside one
// fills its view), all in sight of each other, silent, with the hunt replay's awareness
// rates: a single fright at one corner and nothing after it.

/// Awareness as in the hunt replay (decay 0.15 a second), held half a second at this file's
/// quarter-second step.
fn herd_awareness() -> AwarenessSettings {
    AwarenessSettings {
        wary: 0.3,
        alarmed: 0.75,
        hysteresis: AwarenessSettings::DEFAULT_HYSTERESIS,
        decay: 0.15,
        hold_steps: 2,
        memory_slots: 2,
        forget_steps: 100,
    }
}

fn herd_kind(spread_steps: u32) -> Kind {
    Kind {
        awareness: herd_awareness(),
        ears: HearingSettings {
            threshold: 0.0,
            gain: 0.0,
            max_noises: 0,
        },
        sight: all_round(100.0),
        alarm: AlarmSettings {
            call_loudness: 0.0,
            contagion: 2.0,
            spread_steps,
            call_gap_steps: AlarmSettings::DEFAULT_CALL_GAP_STEPS,
        },
    }
}

fn herd() -> Marsh {
    Marsh {
        birds: (0..9)
            .map(|i| {
                (
                    v(5.0 * (i % 3) as f64, 5.0 * (i / 3) as f64),
                    Awareness::new(),
                )
            })
            .collect(),
        noises: NoiseQueue::new(),
        shown: Snapshot::new(),
        step: 0,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Flee,
    Watch,
    Graze,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cond {
    Alarmed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum In {
    Awareness,
    Ease,
}

struct View {
    alarmed: bool,
    level: f64,
}

impl Context<Cond, In> for View {
    fn condition(&self, c: &Cond) -> bool {
        match c {
            Cond::Alarmed => self.alarmed,
        }
    }

    fn input(&self, k: &In) -> f64 {
        match k {
            In::Awareness => self.level,
            In::Ease => 1.0 - self.level,
        }
    }
}

/// What each animal would do now, by the hunt replay's tree: flee when alarmed, otherwise
/// watch by its awareness or graze by its ease.
fn intents(m: &Marsh, kind: &Kind) -> Vec<Option<Act>> {
    let tree: Tree<Act, Cond, In> = Tree::build(selector(vec![
        sequence(vec![condition(Cond::Alarmed), action(Act::Flee)]),
        utility(vec![
            option(action(Act::Watch)).consider(In::Awareness, Curve::Ease(Ease::Linear)),
            option(action(Act::Graze))
                .weight(0.3)
                .consider(In::Ease, Curve::Ease(Ease::Linear))
                .running_bonus(0.25),
        ]),
    ]))
    .unwrap_or_else(|errors| panic!("{errors:?}"));
    m.birds
        .iter()
        .enumerate()
        .map(|(i, (_, meter))| {
            let mut brain = tree.brain();
            let view = View {
                alarmed: meter.alert(&kind.awareness) == Alert::Alarmed,
                level: meter.level(),
            };
            let dice = Dice {
                seed: 1,
                entity: i as u32,
                step: m.step,
            };
            tree.tick(&mut brain, &view, dice);
            tree.intent(&brain).copied()
        })
        .collect()
}

#[test]
fn a_herd_alarmed_by_one_fright_startles_together_and_then_settles() {
    // A second of spreading at this file's quarter-second step.
    let kind = herd_kind(4);
    let order: Vec<usize> = (0..9).collect();
    let mut m = herd();
    let mut ever = [false; 9];
    // Together: within two seconds every animal has been alarmed, not only the one frightened.
    for _ in 0..8 {
        step(&mut m, &kind, &order);
        for (i, alarmed) in alarmed(&m, &kind).into_iter().enumerate() {
            ever[i] |= alarmed;
        }
    }
    assert_eq!(ever, [true; 9], "not all startled");
    // Then, with no further cause, within twenty seconds of the fright every animal's awareness
    // is below wary and it is grazing again.
    let mut settled_at = None;
    for _ in 8..80 {
        step(&mut m, &kind, &order);
        let calm = m
            .birds
            .iter()
            .all(|(_, meter)| meter.alert(&kind.awareness) == Alert::Calm);
        let grazing = intents(&m, &kind).iter().all(|&a| a == Some(Act::Graze));
        if calm && grazing {
            settled_at.get_or_insert(m.step);
        }
    }
    let settled_at = settled_at.expect("the herd never settled");
    // And it stays settled.
    assert!(intents(&m, &kind).iter().all(|&a| a == Some(Act::Graze)));
    assert!(settled_at <= 80, "settled at step {settled_at}");
}

#[test]
fn a_herd_that_spreads_alarm_for_as_long_as_it_lasts_never_settles() {
    // The behaviour before 2026-11-12, kept as a control: an alarm that spreads for as long as
    // it lasts feeds itself, since each animal's neighbours keep its meter full.
    let kind = herd_kind(u32::MAX);
    let order: Vec<usize> = (0..9).collect();
    let mut m = herd();
    for _ in 0..400 {
        step(&mut m, &kind, &order);
    }
    assert_eq!(alarmed(&m, &kind), vec![true; 9]);
}
