//! Aim assist on the look (track G, M10 steps 3, 4 and 7 of `docs/design/g-aim-assist.md`;
//! `DECISIONS.md`, 2026-11-12, "Track G, M10 aim assist").
//!
//! Step 3, slowdown: a source's look input is scaled down near the target, easing in across
//! the window and letting go when the input steers away. Pads only of the decided classes
//! (touch gets none); the mouse only if the player turns it on.
//!
//! Axes as `first_person`: x right, y forward, z up; yaw 0 looks along +y.
//!
//! Written before the code; not yet run.

use engine_core::aim_assist::{AimTarget, AssistClass, ClassTuning, LookSource, slow};
use engine_core::first_person::Look;
use engine_core::vec::{Vec2, Vec3};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 60.0;

fn look() -> Look {
    Look::new(0.003, 2.0)
}

/// A still target 10 units ahead whose offset and closeness the test picks.
fn target(offset: Vec2, closeness: f64) -> AimTarget<u32> {
    AimTarget {
        key: 1,
        point: Vec3::new(0.0, 10.0, 0.0),
        velocity: Vec3::ZERO,
        distance: 10.0,
        angle: offset.length(),
        offset,
        inner: 0.05,
        outer: 0.1,
        closeness,
        reach: 1.0,
        held: 0,
    }
}

fn tuning() -> ClassTuning {
    ClassTuning {
        slowdown: 0.5,
        away: 0.0,
        ..ClassTuning::OFF
    }
}

fn bits(s: LookSource) -> [u64; 4] {
    [
        s.delta.0.to_bits(),
        s.delta.1.to_bits(),
        s.stick.0.to_bits(),
        s.stick.1.to_bits(),
    ]
}

/// A pad stick pushed right and a little up (the engine's sticks have up negative).
fn pad() -> LookSource {
    LookSource::stick(AssistClass::Pad, (0.8, -0.1))
}

#[test]
fn sources_are_made_from_a_delta_or_a_stick() {
    let s = LookSource::delta(AssistClass::Touch, (3.0, -2.0));
    assert_eq!(s.class, AssistClass::Touch);
    assert_eq!(s.delta, (3.0, -2.0));
    assert_eq!(s.stick, (0.0, 0.0));
    assert!(!s.moving);
    assert!(s.steering());
    let s = LookSource::stick(AssistClass::Pad, (0.0, 0.0));
    assert!(!s.steering(), "a centred stick doesn't steer");
    let s = LookSource {
        moving: true,
        ..LookSource::stick(AssistClass::Pad, (0.0, 0.0))
    };
    assert!(s.steering(), "moving counts as steering (M10-Q4 b)");
}

#[test]
fn off_is_every_strength_zero() {
    let off = ClassTuning::OFF;
    assert_eq!(
        (off.slowdown, off.away, off.magnetism, off.pull, off.bending),
        (0.0, 0.0, 0.0, 0.0, 0.0)
    );
}

#[test]
fn with_no_target_the_input_is_untouched() {
    let s = pad();
    assert_eq!(
        bits(slow::<u32>(&look(), s, DT, None, &tuning(), 1.0)),
        bits(s)
    );
}

#[test]
fn on_the_target_the_full_slowdown_applies() {
    let t = target(Vec2::new(0.01, 0.0), 1.0);
    let got = slow(&look(), pad(), DT, Some(&t), &tuning(), 1.0);
    assert_eq!(got.stick, (0.8 * 0.5, -0.1 * 0.5));
    // A delta is scaled the same way.
    let mouse_like = LookSource::delta(AssistClass::Pad, (10.0, 4.0));
    let got = slow(&look(), mouse_like, DT, Some(&t), &tuning(), 1.0);
    assert_eq!(got.delta, (5.0, 2.0));
}

#[test]
fn it_eases_in_across_the_window_and_with_strength() {
    for (closeness, strength) in [(0.0, 1.0), (0.25, 1.0), (0.5, 1.0), (1.0, 0.5), (0.5, 0.5)] {
        let t = target(Vec2::new(0.07, 0.0), closeness);
        let got = slow(&look(), pad(), DT, Some(&t), &tuning(), strength);
        let scale = 1.0 - 0.5 * closeness * strength;
        assert!(
            (got.stick.0 - 0.8 * scale).abs() < 1e-15,
            "{closeness} {strength}: {:?}",
            got.stick
        );
    }
    // The range fade counts the same as closeness.
    let t = AimTarget {
        reach: 0.5,
        ..target(Vec2::new(0.07, 0.0), 1.0)
    };
    let got = slow(&look(), pad(), DT, Some(&t), &tuning(), 1.0);
    assert!((got.stick.0 - 0.8 * 0.75).abs() < 1e-15);
}

#[test]
fn steering_away_lets_go() {
    // The target is to the right; the stick pushes left, straight away from it.
    let t = target(Vec2::new(0.05, 0.0), 1.0);
    let away = LookSource::stick(AssistClass::Pad, (-0.8, 0.0));
    let got = slow(&look(), away, DT, Some(&t), &tuning(), 1.0);
    assert!(
        (got.stick.0 - -0.8).abs() < 1e-12,
        "away 0: no slowdown at all"
    );
    // With a quarter of the slowdown kept going away.
    let keep = ClassTuning {
        away: 0.25,
        ..tuning()
    };
    let got = slow(&look(), away, DT, Some(&t), &keep, 1.0);
    assert!((got.stick.0 - -0.8 * (1.0 - 0.5 * 0.25)).abs() < 1e-15);
    // Toward it, and across it, keep the full slowdown.
    let toward = LookSource::stick(AssistClass::Pad, (0.8, 0.0));
    assert_eq!(
        slow(&look(), toward, DT, Some(&t), &tuning(), 1.0).stick,
        (0.4, 0.0)
    );
    let across = LookSource::stick(AssistClass::Pad, (0.0, -0.8));
    assert_eq!(
        slow(&look(), across, DT, Some(&t), &tuning(), 1.0).stick,
        (0.0, -0.4)
    );
    // Half way between away and across, half the let-go.
    let diagonal = LookSource::stick(AssistClass::Pad, (-0.6, -0.6));
    let got = slow(&look(), diagonal, DT, Some(&t), &tuning(), 1.0);
    let c = -std::f64::consts::FRAC_1_SQRT_2;
    let scale = 1.0 - 0.5 * (1.0 + c);
    assert!(
        (got.stick.0 - -0.6 * scale).abs() < 1e-12,
        "{:?}",
        got.stick
    );
}

#[test]
fn away_follows_the_look_not_the_raw_input() {
    // Inverted, pushing the stick down looks up. The target is above: down on the stick is
    // toward it, so it is slowed.
    let inverted = Look {
        invert_y: true,
        ..look()
    };
    let t = target(Vec2::new(0.0, 0.05), 1.0);
    let down = LookSource::stick(AssistClass::Pad, (0.0, 0.8));
    assert_eq!(
        slow(&inverted, down, DT, Some(&t), &tuning(), 1.0).stick,
        (0.0, 0.4)
    );
    // Not inverted, the same push looks down, away: let go.
    let got = slow(&look(), down, DT, Some(&t), &tuning(), 1.0);
    assert!((got.stick.1 - 0.8).abs() < 1e-12, "{:?}", got.stick);
}

#[test]
fn strength_zero_and_the_classes_without_slowdown_are_untouched_bit_for_bit() {
    let t = target(Vec2::new(0.01, 0.0), 1.0);
    let odd = LookSource {
        delta: (0.1 + 0.2, -0.0),
        stick: (1.0 / 3.0, -0.0),
        ..pad()
    };
    for s in [pad(), odd] {
        // Strength 0.
        assert_eq!(
            bits(slow(&look(), s, DT, Some(&t), &tuning(), 0.0)),
            bits(s)
        );
        // No class.
        let none = LookSource {
            class: AssistClass::None,
            ..s
        };
        assert_eq!(
            bits(slow(&look(), none, DT, Some(&t), &tuning(), 1.0)),
            bits(none)
        );
        // Touch never gets slowdown (decided), whatever its tuning says.
        let touch = LookSource {
            class: AssistClass::Touch,
            ..s
        };
        assert_eq!(
            bits(slow(&look(), touch, DT, Some(&t), &tuning(), 1.0)),
            bits(touch)
        );
        // The mouse with assist off (strength 0).
        let mouse = LookSource {
            class: AssistClass::Mouse,
            ..s
        };
        assert_eq!(
            bits(slow(&look(), mouse, DT, Some(&t), &tuning(), 0.0)),
            bits(mouse)
        );
        // A tuning with no slowdown.
        assert_eq!(
            bits(slow(&look(), s, DT, Some(&t), &ClassTuning::OFF, 1.0)),
            bits(s)
        );
    }
}

#[test]
fn a_still_input_stays_still() {
    let t = target(Vec2::new(0.01, 0.0), 1.0);
    let still = LookSource::stick(AssistClass::Pad, (0.0, 0.0));
    assert_eq!(
        bits(slow(&look(), still, DT, Some(&t), &tuning(), 1.0)),
        bits(still)
    );
}
