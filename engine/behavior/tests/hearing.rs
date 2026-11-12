//! M13 step 8: hearing. Noises are simulation events with a place and a loudness; an animal
//! hears one when its intensity, falling as 1/r², is at or above the animal's threshold. That
//! is 6.02 dB less for each doubling of the distance ([P21] in the design document).
//!
//! Scent is not in this step: it waits for the owner's answer on how wind is modelled.

use engine_behavior::sense::{Heard, HearingSettings, Noise, decibels};
use engine_core::events::Events;
use engine_core::state_hash::{StateHash, StateHasher, state_hash};
use engine_core::vec::Vec2;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn ears() -> HearingSettings {
    HearingSettings {
        threshold: 1.0,
        gain: 0.1,
        max_noises: 4,
    }
}

/// A noise at the origin made by entity 9.
fn noise(loudness: f64) -> Noise<u32> {
    Noise {
        pos: Vec2::ZERO,
        loudness,
        source: 9,
    }
}

fn level(settings: &HearingSettings, n: &Noise<u32>, at: Vec2) -> Option<f64> {
    settings.hear_one(at, n).map(|h| h.level)
}

#[test]
fn a_noise_is_heard_out_to_the_distance_where_it_meets_the_threshold() {
    let e = ears();
    let n = noise(10_000.0);
    assert_eq!(e.range(n.loudness), 100.0);
    assert_eq!(level(&e, &n, Vec2::new(100.0, 0.0)), Some(1.0));
    assert_eq!(level(&e, &n, Vec2::new(60.0, 80.0)), Some(1.0));
    assert_eq!(level(&e, &n, Vec2::new(100.5, 0.0)), None);
    assert_eq!(level(&e, &n, Vec2::new(50.0, 0.0)), Some(4.0));
}

#[test]
fn intensity_falls_by_six_decibels_for_each_doubling_of_distance() {
    let n = noise(1.0e6);
    let six = decibels(4.0);
    assert!((six - 6.0206).abs() < 1e-4, "{six}");
    let mut d = 10.0;
    for _ in 0..6 {
        let near = n.intensity_at(Vec2::new(d, 0.0));
        let far = n.intensity_at(Vec2::new(2.0 * d, 0.0));
        assert_eq!(near / far, 4.0, "from {d} to {}", 2.0 * d);
        assert!((decibels(near) - decibels(far) - six).abs() < 1e-9);
        d *= 2.0;
    }
}

#[test]
fn six_decibels_more_at_the_source_doubles_the_range() {
    let e = ears();
    assert_eq!(e.range(2_500.0), 50.0);
    assert_eq!(e.range(4.0 * 2_500.0), 100.0);
    // A keener ear (a quarter of the threshold) hears twice as far.
    let keen = HearingSettings {
        threshold: 0.25,
        ..ears()
    };
    assert_eq!(keen.range(2_500.0), 100.0);
    assert_eq!(
        level(&keen, &noise(2_500.0), Vec2::new(100.0, 0.0)),
        Some(1.0)
    );
    assert_eq!(level(&keen, &noise(2_500.0), Vec2::new(101.0, 0.0)), None);
}

#[test]
fn hearing_gives_the_source_place_distance_direction_and_stimulus() {
    let e = ears();
    let n = Noise {
        pos: Vec2::new(10.0, 20.0),
        loudness: 10_000.0,
        source: 9u32,
    };
    assert_eq!(
        e.hear_one(Vec2::new(40.0, 60.0), &n),
        Some(Heard {
            source: 9,
            pos: Vec2::new(10.0, 20.0),
            level: 4.0,
            distance: 50.0,
            // From the listener toward the noise.
            direction: Vec2::new(-0.6, -0.8),
            // The gain is the awareness a noise at the threshold adds; this one is 4 times it.
            stimulus: 0.4,
        })
    );
}

#[test]
fn within_one_unit_of_the_source_the_intensity_is_the_loudness() {
    let n = noise(9.0);
    assert_eq!(n.intensity_at(Vec2::new(1.0, 0.0)), 9.0);
    assert_eq!(n.intensity_at(Vec2::new(0.5, 0.0)), 9.0);
    assert_eq!(n.intensity_at(Vec2::ZERO), 9.0);
    let heard = ears().hear_one(Vec2::ZERO, &n).unwrap();
    assert_eq!((heard.level, heard.distance), (9.0, 0.0));
    assert_eq!(heard.direction, Vec2::ZERO);
}

#[test]
fn a_threshold_that_is_not_above_zero_hears_nothing() {
    for threshold in [0.0, -1.0, f64::NAN] {
        let deaf = HearingSettings {
            threshold,
            ..ears()
        };
        assert_eq!(deaf.hear_one(Vec2::new(1.0, 0.0), &noise(1.0e9)), None);
        assert_eq!(deaf.range(1.0e9), 0.0);
    }
    // And a noise with no loudness is never heard.
    for loudness in [0.0, -5.0, f64::NAN] {
        assert_eq!(ears().hear_one(Vec2::ZERO, &noise(loudness)), None);
        assert_eq!(ears().range(loudness), 0.0);
    }
}

#[test]
fn an_animal_hears_the_queue_loudest_first_but_not_its_own_noise() {
    let e = ears();
    let mut queue: Events<Noise<u32>> = Events::new();
    let at = |x: f64, loudness: f64, source: u32| Noise {
        pos: Vec2::new(x, 0.0),
        loudness,
        source,
    };
    queue.send(at(10.0, 400.0, 1)); // level 4 at the origin
    queue.send(at(10.0, 900.0, 2)); // level 9
    queue.send(at(0.0, 1.0e6, 7)); // the listener's own
    queue.send(at(10.0, 50.0, 3)); // too faint
    queue.send(at(20.0, 1600.0, 4)); // level 4 again, sent later
    let heard = e.hear(Vec2::ZERO, Some(7), queue.iter());
    let order: Vec<(u32, f64)> = heard.iter().map(|h| (h.source, h.level)).collect();
    assert_eq!(order, [(2, 9.0), (1, 4.0), (4, 4.0)]);
    // With nobody to leave out, the listener's own noise is the loudest.
    let all = e.hear(Vec2::ZERO, None, queue.iter());
    assert_eq!(all[0].source, 7);
    assert_eq!(all.len(), 4);
}

#[test]
fn only_the_loudest_few_are_taken_in() {
    let e = HearingSettings {
        max_noises: 2,
        ..ears()
    };
    let noises: Vec<Noise<u32>> = (1..=5)
        .map(|i| Noise {
            pos: Vec2::new(10.0, 0.0),
            loudness: 100.0 * i as f64,
            source: i,
        })
        .collect();
    let heard = e.hear(Vec2::ZERO, None, noises.iter());
    let sources: Vec<u32> = heard.iter().map(|h| h.source).collect();
    assert_eq!(sources, [5, 4]);
    let none = HearingSettings {
        max_noises: 0,
        ..ears()
    };
    assert!(none.hear(Vec2::ZERO, None, noises.iter()).is_empty());
}

#[test]
fn equal_levels_keep_the_order_they_were_sent_in() {
    // The same noises sent in another order give the same set, in that order.
    let e = ears();
    let a = Noise {
        pos: Vec2::new(10.0, 0.0),
        loudness: 400.0,
        source: 1u32,
    };
    let b = Noise {
        pos: Vec2::new(0.0, 10.0),
        loudness: 400.0,
        source: 2u32,
    };
    let ab: Vec<u32> = e
        .hear(Vec2::ZERO, None, [a, b].iter())
        .iter()
        .map(|h| h.source)
        .collect();
    let ba: Vec<u32> = e
        .hear(Vec2::ZERO, None, [b, a].iter())
        .iter()
        .map(|h| h.source)
        .collect();
    assert_eq!(ab, [1, 2]);
    assert_eq!(ba, [2, 1]);
}

#[test]
fn a_noise_hashes_its_place_loudness_and_source() {
    let n = Noise {
        pos: Vec2::new(1.5, -2.0),
        loudness: 400.0,
        source: 9u32,
    };
    let mut expected = StateHasher::new();
    1.5f64.hash_state(&mut expected);
    (-2.0f64).hash_state(&mut expected);
    400.0f64.hash_state(&mut expected);
    9u32.hash_state(&mut expected);
    assert_eq!(state_hash(&n), expected.finish());
    // So a queue of noises can be part of a replay's state.
    let mut queue: Events<Noise<u32>> = Events::new();
    queue.send(n);
    let _ = state_hash(&queue);
}
