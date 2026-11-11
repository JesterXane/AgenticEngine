//! Trauma shake (`DECISIONS.md`, "3c step 1, the clocks and shake"): trauma added and clamped,
//! linear decay on real time, an amount of scale × trauma², smooth seeded noise on x, y and
//! roll, and determinism.

use engine_core::shake::{Shake, ShakeSample, ShakeSettings, value_noise};
use engine_core::state_hash::state_hash;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn settings() -> ShakeSettings {
    ShakeSettings {
        max_offset: (10.0, 6.0),
        max_roll: 0.1,
        frequency: 10.0,
        decay: 0.5,
        scale: 1.0,
    }
}

#[test]
fn trauma_adds_up_to_one_and_decays_linearly() {
    let mut shake = Shake::new(settings(), 1);
    assert_eq!(shake.trauma(), 0.0);
    shake.add_trauma(0.375);
    shake.add_trauma(0.25);
    assert_eq!(shake.trauma(), 0.625);
    shake.add_trauma(2.0);
    assert_eq!(shake.trauma(), 1.0, "clamped at 1");
    shake.advance(0.5);
    assert_eq!(shake.trauma(), 0.75, "decay 0.5 a second");
    shake.advance(10.0);
    assert_eq!(shake.trauma(), 0.0, "never below 0");
}

#[test]
fn the_amount_is_scale_times_trauma_squared() {
    let mut shake = Shake::new(settings(), 1);
    shake.add_trauma(0.5);
    assert_eq!(shake.amount(), 0.25);
    shake.set_settings(ShakeSettings {
        scale: 2.0,
        ..settings()
    });
    assert_eq!(shake.amount(), 0.5);
}

#[test]
fn no_trauma_or_scale_zero_gives_no_shake() {
    let mut shake = Shake::new(settings(), 3);
    shake.advance(0.37);
    assert_eq!(shake.sample(), ShakeSample::NONE);
    shake.add_trauma(1.0);
    shake.set_settings(ShakeSettings {
        scale: 0.0,
        ..settings()
    });
    assert_eq!(shake.sample(), ShakeSample::NONE, "scale 0 turns it off");
}

#[test]
fn the_sample_stays_within_its_maxima_times_the_amount() {
    let mut shake = Shake::new(
        ShakeSettings {
            decay: 0.0,
            ..settings()
        },
        7,
    );
    shake.add_trauma(0.8);
    let amount = shake.amount();
    for _ in 0..200 {
        let s = shake.sample();
        assert!(s.offset.0.abs() <= 10.0 * amount);
        assert!(s.offset.1.abs() <= 6.0 * amount);
        assert!(s.roll.abs() <= 0.1 * amount);
        shake.advance(0.013);
    }
}

#[test]
fn the_channels_differ_and_each_moves() {
    let mut shake = Shake::new(settings(), 11);
    shake.add_trauma(1.0);
    shake.set_settings(ShakeSettings {
        decay: 0.0,
        ..settings()
    });
    let mut seen = Vec::new();
    for _ in 0..50 {
        shake.advance(0.021);
        seen.push(shake.sample());
    }
    // Each channel over its maximum (the amount is 1): x, y and roll.
    let unit = |s: &ShakeSample| [s.offset.0 / 10.0, s.offset.1 / 6.0, s.roll / 0.1];
    assert!(
        seen.iter().any(|s| unit(s)[0] != unit(s)[1]),
        "x and y differ"
    );
    assert!(
        seen.iter().any(|s| unit(s)[0] != unit(s)[2]),
        "x and roll differ"
    );
    for c in 0..3 {
        let (lo, hi) = seen
            .iter()
            .map(|s| unit(s)[c])
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                (lo.min(v), hi.max(v))
            });
        assert!(hi - lo > 0.2, "each channel moves: {lo} to {hi}");
    }
}

#[test]
fn value_noise_is_smooth_bounded_and_hits_its_cells() {
    let seed = 42;
    let mut previous = value_noise(-3.0, seed);
    let mut t = -3.0;
    while t < 3.0 {
        t += 0.001;
        let v = value_noise(t, seed);
        assert!((-1.0..=1.0).contains(&v), "{v} at {t}");
        // The fade's slope is at most 1.875 × the gap (at most 2), so 0.001 apart moves
        // at most 0.00375 (plus rounding).
        assert!((v - previous).abs() < 0.004, "a jump at {t}");
        previous = v;
    }
    // Exactly the cell's value at each whole t: approached from both sides.
    for cell in -2..=2 {
        let at = value_noise(cell as f64, seed);
        assert!((value_noise(cell as f64 - 1e-9, seed) - at).abs() < 1e-6);
        assert!((value_noise(cell as f64 + 1e-9, seed) - at).abs() < 1e-6);
    }
    assert_ne!(value_noise(0.5, 1), value_noise(0.5, 2), "seeded");
}

#[test]
fn the_same_seed_and_steps_give_the_same_shake() {
    let run = |seed: u64| {
        let mut shake = Shake::new(settings(), seed);
        let mut out = Vec::new();
        for i in 0..40 {
            if i % 10 == 0 {
                shake.add_trauma(0.4);
            }
            shake.advance(1.0 / 60.0);
            out.push(shake.sample());
        }
        (out, state_hash(&shake))
    };
    assert_eq!(run(5), run(5));
    assert_ne!(run(5).0, run(6).0, "the seed changes it");
}

#[test]
#[should_panic(expected = "shake decay must be finite and 0 or more")]
fn negative_settings_are_refused() {
    Shake::new(
        ShakeSettings {
            decay: -1.0,
            ..settings()
        },
        0,
    );
}
