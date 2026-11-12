//! Aim assist on the look (track G, M10 steps 3, 4 and 7 of `docs/design/g-aim-assist.md`;
//! `DECISIONS.md`, 2026-11-12, "Track G, M10 aim assist").
//!
//! Step 3, slowdown: a source's look input is scaled down near the target, easing in across
//! the window and letting go when the input steers away. Pads only: touch gets none (decided)
//! and nor does the mouse with its assist on (`DECISIONS.md`, 2026-11-12, "Track G, M10 aim
//! assist as built", answer 1: as touch).
//!
//! Step 4, magnetism and the assisted look: while the player steers, the view follows the
//! target's motion and drifts a little toward it, never past it; the sources are slowed, summed
//! and passed to an unchanged `Look::apply`, so its limits still hold.
//!
//! Step 7, settings and classes: strengths per class with the mouse off by default, lock-on as
//! an accessibility option at a capped turn rate, the bend cone per class, and the checks.
//!
//! Axes as `first_person`: x right, y forward, z up; yaw 0 looks along +y.
//!
//! Written before the code; not yet run.

use engine_core::aim_assist::{
    AimCandidate, AimTarget, AimWindow, AssistClass, AssistSettings, AssistState, AssistStrength,
    ClassTuning, LookSource, assist_look, choose_target, magnetism, slow,
};
use engine_core::first_person::{EyePose, Look};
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
        // The mouse with its assist on gets no slowdown either (as touch).
        assert_eq!(
            bits(slow(&look(), mouse, DT, Some(&t), &tuning(), 1.0)),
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

// Step 4: magnetism and the assisted look.

fn pose_bits(p: &EyePose) -> [u64; 5] {
    [
        p.position.x.to_bits(),
        p.position.y.to_bits(),
        p.position.z.to_bits(),
        p.yaw.to_bits(),
        p.pitch.to_bits(),
    ]
}

/// Pad tuning with every kind on.
fn pad_tuning() -> ClassTuning {
    ClassTuning {
        slowdown: 0.4,
        away: 0.2,
        magnetism: 0.6,
        pull: 3.0,
        bending: 1.0,
    }
}

fn settings() -> AssistSettings {
    AssistSettings {
        pad: pad_tuning(),
        touch: ClassTuning {
            slowdown: 0.0,
            ..pad_tuning()
        },
        mouse: pad_tuning(),
        strength: AssistStrength::new(1.0, 1.0),
        ..AssistSettings::OFF
    }
}

#[test]
fn strengths_and_settings_have_off_defaults() {
    let s = AssistStrength::new(0.7, 0.9);
    assert_eq!(
        (s.pad, s.touch, s.mouse),
        (0.7, 0.9, 0.0),
        "the mouse is off"
    );
    assert_eq!(s.of(AssistClass::Pad), 0.7);
    assert_eq!(s.of(AssistClass::Touch), 0.9);
    assert_eq!(s.of(AssistClass::Mouse), 0.0);
    assert_eq!(s.of(AssistClass::None), 0.0);
    let off = AssistSettings::OFF;
    assert_eq!(off.pad, ClassTuning::OFF);
    assert_eq!(off.touch, ClassTuning::OFF);
    assert_eq!(off.mouse, ClassTuning::OFF);
    assert_eq!(off.strength, AssistStrength::new(0.0, 0.0));
    assert_eq!(off.ramp_in, 0);
    assert_eq!(settings().tuning(AssistClass::None), ClassTuning::OFF);
    assert_eq!(settings().tuning(AssistClass::Pad), pad_tuning());
}

#[test]
fn magnetism_pulls_toward_a_still_target_and_never_past_it() {
    let pose = EyePose::new(Vec3::ZERO);
    let t = target(Vec2::new(0.05, -0.02), 1.0);
    let m = magnetism(&pose, &t, Vec2::ZERO, &pad_tuning(), 1.0, DT);
    // A still target: the pull alone, 3 per second of the way.
    assert!((m.x - 0.05 * 3.0 * DT).abs() < 1e-15, "{m:?}");
    assert!((m.y - -0.02 * 3.0 * DT).abs() < 1e-15, "{m:?}");
    // However strong, never past it.
    let strong = ClassTuning {
        pull: 1.0e6,
        ..pad_tuning()
    };
    let m = magnetism(&pose, &t, Vec2::ZERO, &strong, 1.0, DT);
    assert!(
        m.x <= 0.05 && m.x > 0.0 && m.y >= -0.02 && m.y < 0.0,
        "{m:?}"
    );
    // With the input already turning most of the way, only the rest.
    let m = magnetism(&pose, &t, Vec2::new(0.04, 0.0), &strong, 1.0, DT);
    assert!(m.x <= 0.01 + 1e-15, "{m:?}");
    // With the input already past it, nothing more that way.
    let m = magnetism(&pose, &t, Vec2::new(0.06, 0.0), &strong, 1.0, DT);
    assert_eq!(m.x, 0.0);
    // Strength and weight scale it; 0 is nothing.
    let m = magnetism(&pose, &t, Vec2::ZERO, &pad_tuning(), 0.0, DT);
    assert_eq!(m, Vec2::ZERO);
    let half = AimTarget {
        closeness: 0.5,
        ..t
    };
    let m = magnetism(&pose, &half, Vec2::ZERO, &pad_tuning(), 1.0, DT);
    assert!((m.x - 0.05 * 3.0 * DT * 0.5).abs() < 1e-15);
}

#[test]
fn magnetism_follows_a_moving_target() {
    // A target dead ahead at 10 units, running right at 6 units a second: in a step it turns
    // atan(0.1 / 10) across the view. Adhesion 0.6 follows 0.6 of that.
    let pose = EyePose::new(Vec3::ZERO);
    let t = AimTarget {
        velocity: Vec3::new(6.0, 0.0, 0.0),
        point: Vec3::new(0.0, 10.0, 0.0),
        ..target(Vec2::ZERO, 1.0)
    };
    let tuning = ClassTuning {
        pull: 0.0,
        ..pad_tuning()
    };
    let m = magnetism(&pose, &t, Vec2::ZERO, &tuning, 1.0, DT);
    let across = engine_core::math::atan2(6.0 * DT, 10.0);
    assert!((m.x - 0.6 * across).abs() < 1e-12, "{m:?}");
    assert!(m.y.abs() < 1e-15);
}

#[test]
fn with_no_input_the_view_never_moves() {
    let mut state = AssistState::new();
    let t = target(Vec2::new(0.05, 0.02), 1.0);
    let start = EyePose::new(Vec3::ZERO);
    for sources in [
        vec![],
        vec![LookSource::stick(AssistClass::Pad, (0.0, 0.0))],
        vec![
            LookSource::stick(AssistClass::Pad, (0.0, 0.0)),
            LookSource::delta(AssistClass::Touch, (0.0, 0.0)),
        ],
    ] {
        let mut pose = start;
        let added = assist_look(
            &look(),
            &mut pose,
            &sources,
            DT,
            Some(&t),
            &settings(),
            &mut state,
        );
        assert_eq!(added, Vec2::ZERO);
        let mut plain = start;
        look().apply(&mut plain, (0.0, 0.0), (0.0, 0.0), DT);
        assert_eq!(pose_bits(&pose), pose_bits(&plain), "{sources:?}");
    }
    assert_eq!(state.last_class, AssistClass::None, "nothing steered");
}

#[test]
fn moving_counts_as_steering() {
    let mut state = AssistState::new();
    let t = target(Vec2::new(0.05, 0.0), 1.0);
    let mut pose = EyePose::new(Vec3::ZERO);
    let walking = LookSource {
        moving: true,
        ..LookSource::stick(AssistClass::Pad, (0.0, 0.0))
    };
    let added = assist_look(
        &look(),
        &mut pose,
        &[walking],
        DT,
        Some(&t),
        &settings(),
        &mut state,
    );
    assert!(added.x > 0.0);
    assert!(pose.yaw > 0.0 && pose.yaw <= 0.05 + 1e-12, "{}", pose.yaw);
    assert_eq!(state.last_class, AssistClass::Pad);
}

#[test]
fn assist_off_matches_no_assist_bit_for_bit() {
    let t = target(Vec2::new(0.03, 0.01), 1.0);
    let sources = [
        LookSource::delta(AssistClass::Mouse, (7.0, -3.0)),
        LookSource::delta(AssistClass::Touch, (0.1 + 0.2, 1.0 / 3.0)),
        LookSource::stick(AssistClass::Pad, (0.37, -0.81)),
    ];
    let starts = [
        EyePose::new(Vec3::new(1.0, 2.0, 3.0)),
        EyePose {
            yaw: 3.1,
            pitch: -0.2,
            ..EyePose::new(Vec3::ZERO)
        },
    ];
    let looks = [
        look(),
        Look {
            invert_y: true,
            yaw_limits: Some((-0.5, 0.5)),
            ..look()
        },
    ];
    let cases = [
        // Every strength 0.
        AssistSettings {
            strength: AssistStrength::new(0.0, 0.0),
            ..settings()
        },
        // Every tuning off, every strength full.
        AssistSettings {
            strength: AssistStrength {
                mouse: 1.0,
                ..AssistStrength::new(1.0, 1.0)
            },
            ..AssistSettings::OFF
        },
        AssistSettings::OFF,
    ];
    for settings in cases {
        for look in looks {
            for start in starts {
                for target in [None, Some(&t)] {
                    let mut state = AssistState::new();
                    let mut pose = start;
                    let added = assist_look(
                        &look, &mut pose, &sources, DT, target, &settings, &mut state,
                    );
                    assert_eq!(added, Vec2::ZERO);
                    let mut plain = start;
                    let delta = (
                        sources[0].delta.0 + sources[1].delta.0 + sources[2].delta.0,
                        sources[0].delta.1 + sources[1].delta.1 + sources[2].delta.1,
                    );
                    let stick = (
                        sources[0].stick.0 + sources[1].stick.0 + sources[2].stick.0,
                        sources[0].stick.1 + sources[1].stick.1 + sources[2].stick.1,
                    );
                    look.apply(&mut plain, delta, stick, DT);
                    assert_eq!(pose_bits(&pose), pose_bits(&plain), "{settings:?}");
                }
            }
        }
    }
    // The mouse class alone with its assist off (the default), whatever the mouse tuning.
    let mouse = [LookSource::delta(AssistClass::Mouse, (7.0, -3.0))];
    let mut state = AssistState::new();
    let mut pose = starts[1];
    assist_look(
        &look(),
        &mut pose,
        &mouse,
        DT,
        Some(&t),
        &settings(),
        &mut state,
    );
    let mut plain = starts[1];
    look().apply(&mut plain, (7.0, -3.0), (0.0, 0.0), DT);
    assert_eq!(pose_bits(&pose), pose_bits(&plain));
    // One source of no class, with everything else on.
    let none = [LookSource::stick(AssistClass::None, (0.37, -0.81))];
    let mut pose = starts[0];
    assist_look(
        &look(),
        &mut pose,
        &none,
        DT,
        Some(&t),
        &settings(),
        &mut state,
    );
    let mut plain = starts[0];
    look().apply(&mut plain, (0.0, 0.0), (0.37, -0.81), DT);
    assert_eq!(pose_bits(&pose), pose_bits(&plain));
}

#[test]
fn the_last_class_is_the_strongest_steering_source() {
    let mut state: AssistState<u32> = AssistState::new();
    let mut pose = EyePose::new(Vec3::ZERO);
    let sources = [
        LookSource::delta(AssistClass::Touch, (1.0, 0.0)),
        LookSource::stick(AssistClass::Pad, (0.9, 0.0)),
    ];
    assist_look(
        &look(),
        &mut pose,
        &sources,
        DT,
        None,
        &settings(),
        &mut state,
    );
    // Touch turns 0.003 rad, the pad 0.9 × 2 / 60 = 0.03.
    assert_eq!(state.last_class, AssistClass::Pad);
    let sources = [LookSource::delta(AssistClass::Touch, (20.0, 0.0))];
    assist_look(
        &look(),
        &mut pose,
        &sources,
        DT,
        None,
        &settings(),
        &mut state,
    );
    assert_eq!(state.last_class, AssistClass::Touch);
    // Nothing steering leaves it as it was.
    assist_look(&look(), &mut pose, &[], DT, None, &settings(), &mut state);
    assert_eq!(state.last_class, AssistClass::Touch);
}

#[test]
fn magnetism_ramps_in_over_the_steps_a_target_is_held() {
    let ramped = AssistSettings {
        ramp_in: 10,
        ..settings()
    };
    let t = target(Vec2::new(0.05, 0.0), 1.0);
    let s = [LookSource {
        moving: true,
        ..LookSource::stick(AssistClass::Pad, (0.0, 0.0))
    }];
    let turn = |settings: &AssistSettings, held: u32| {
        let mut state = AssistState::new();
        let mut pose = EyePose::new(Vec3::ZERO);
        let t = AimTarget { held, ..t };
        assist_look(&look(), &mut pose, &s, DT, Some(&t), settings, &mut state).x
    };
    let full = turn(&settings(), 0);
    assert!((turn(&ramped, 0) - full * 0.1).abs() < 1e-15);
    assert!((turn(&ramped, 4) - full * 0.5).abs() < 1e-15);
    assert_eq!(turn(&ramped, 9), full);
    assert_eq!(turn(&ramped, 100), full);
}

#[test]
fn it_tracks_a_crossing_target_better_than_without() {
    // A deer 20 units ahead runs right at 8 units a second. The player holds the stick at a
    // steady push that turns a little too slowly to keep up. With assist the reticle stays
    // nearer the deer.
    let window = AimWindow {
        margin: 1.5,
        min_angle: 0.05,
        range: 100.0,
        fade: 0.0,
        sticky: 0.01,
        tie: 0.0,
    };
    let run = |settings: &AssistSettings| {
        let mut pose = EyePose::new(Vec3::ZERO);
        let mut state = AssistState::new();
        let mut error = 0.0;
        for step in 0..60 {
            let t = step as f64 * DT;
            let deer = AimCandidate {
                velocity: Vec3::new(8.0, 0.0, 0.0),
                ..AimCandidate::new(1u32, Vec3::new(8.0 * t, 20.0, 0.0), 0.8)
            };
            let target = choose_target(&pose, &[deer], &window, &mut state);
            let push = [LookSource::stick(AssistClass::Pad, (0.15, 0.0))];
            assist_look(
                &look(),
                &mut pose,
                &push,
                DT,
                target.as_ref(),
                settings,
                &mut state,
            );
            let off = engine_core::math::atan2(8.0 * (t + DT), 20.0) - pose.yaw;
            error += off.abs();
        }
        error
    };
    let without = run(&AssistSettings::OFF);
    let with = run(&AssistSettings {
        pad: ClassTuning {
            slowdown: 0.0,
            ..pad_tuning()
        },
        ..settings()
    });
    assert!(with < without * 0.8, "with {with}, without {without}");
}

#[test]
fn the_looks_limits_still_hold() {
    // A target far to the right and above, outside a ±0.2 rad yaw arc and a ±0.1 pitch.
    let limited = Look {
        yaw_limits: Some((-0.2, 0.2)),
        pitch_limit: 0.1,
        ..look()
    };
    let strong = AssistSettings {
        pad: ClassTuning {
            pull: 1.0e6,
            ..pad_tuning()
        },
        ..settings()
    };
    let t = target(Vec2::new(0.6, 0.4), 1.0);
    let mut pose = EyePose::new(Vec3::ZERO);
    let mut state = AssistState::new();
    let push = [LookSource::stick(AssistClass::Pad, (0.5, -0.5))];
    for _ in 0..120 {
        assist_look(
            &limited,
            &mut pose,
            &push,
            DT,
            Some(&t),
            &strong,
            &mut state,
        );
        assert!(pose.yaw >= -0.2 && pose.yaw <= 0.2, "{}", pose.yaw);
        assert!(pose.pitch.abs() <= 0.1, "{}", pose.pitch);
    }
}

#[test]
fn magnetism_comes_through_inverted_looks_and_delta_only_looks() {
    // The target is up and to the right; magnetism must turn the view up and right whatever
    // the look's inversion, and with a look that has no stick rate (touch only).
    let t = target(Vec2::new(0.05, 0.03), 1.0);
    let s = [LookSource {
        moving: true,
        ..LookSource::delta(AssistClass::Touch, (0.0, 0.0))
    }];
    for look in [
        look(),
        Look {
            invert_y: true,
            ..look()
        },
        Look::new(0.003, 0.0),
    ] {
        let mut pose = EyePose::new(Vec3::ZERO);
        let mut state = AssistState::new();
        let added = assist_look(&look, &mut pose, &s, DT, Some(&t), &settings(), &mut state);
        assert!(added.x > 0.0 && added.y > 0.0, "{added:?}");
        assert!((pose.yaw - added.x).abs() < 1e-12, "{look:?}");
        assert!((pose.pitch - added.y).abs() < 1e-12, "{look:?}");
    }
}

// Step 7: settings and classes. The player's strengths per class, the mouse off by default,
// lock-on as an accessibility option with a capped turn rate, the bend cone per class, and the
// settings' checks.

#[test]
fn lock_on_is_off_by_default() {
    assert!(!AssistStrength::new(1.0, 1.0).lock_on);
    assert_eq!(AssistSettings::OFF.lock_rate, 0.0);
    // With every kind on but lock-on off, a still player's view never moves (step 4's rule).
    let t = target(Vec2::new(0.3, 0.1), 1.0);
    let with_rate = AssistSettings {
        lock_rate: 2.0,
        ..settings()
    };
    let mut pose = EyePose::new(Vec3::ZERO);
    let mut state = AssistState::new();
    let added = assist_look(
        &look(),
        &mut pose,
        &[],
        DT,
        Some(&t),
        &with_rate,
        &mut state,
    );
    assert_eq!(added, Vec2::ZERO);
    assert_eq!(pose_bits(&pose), pose_bits(&EyePose::new(Vec3::ZERO)));
}

fn locked() -> AssistSettings {
    AssistSettings {
        lock_rate: 1.5,
        strength: AssistStrength {
            lock_on: true,
            ..AssistStrength::new(1.0, 1.0)
        },
        ..settings()
    }
}

#[test]
fn lock_on_turns_onto_the_target_at_a_capped_rate() {
    // A still target 0.3 right and 0.1 up of the aim, with no input at all.
    let mut pose = EyePose::new(Vec3::ZERO);
    let mut state = AssistState::new();
    let window = AimWindow {
        margin: 2.0,
        min_angle: 0.5,
        range: 100.0,
        fade: 0.0,
        sticky: 0.0,
        tie: 0.0,
    };
    let deer = AimCandidate::new(1u32, Vec3::new(3.0, 10.0, 1.0), 0.5);
    let cap = 1.5 * DT;
    let mut last = f64::INFINITY;
    for step in 0..120 {
        let t = choose_target(&pose, &[deer], &window, &mut state).expect("in the window");
        let before = t.offset;
        let added = assist_look(&look(), &mut pose, &[], DT, Some(&t), &locked(), &mut state);
        assert!(added.length() <= cap + 1e-15, "step {step}: {added:?}");
        // Straight toward it, and never past it.
        assert!(added.x * before.x >= 0.0 && added.y * before.y >= 0.0);
        assert!(added.x.abs() <= before.x.abs() + 1e-15);
        assert!(added.y.abs() <= before.y.abs() + 1e-15);
        assert!(before.length() <= last + 1e-15, "closing in");
        last = before.length();
    }
    // Two seconds at 1.5 rad a second is far more than the 0.3 rad it needed: it is on it.
    let t = choose_target(&pose, &[deer], &window, &mut state).unwrap();
    assert!(t.offset.length() < 1e-9, "{:?}", t.offset);
}

#[test]
fn lock_on_needs_a_target_and_a_rate() {
    let t = target(Vec2::new(0.3, 0.1), 1.0);
    let mut state = AssistState::new();
    let mut pose = EyePose::new(Vec3::ZERO);
    assert_eq!(
        assist_look(
            &look(),
            &mut pose,
            &[],
            DT,
            None::<&AimTarget<u32>>,
            &locked(),
            &mut state
        ),
        Vec2::ZERO
    );
    let no_rate = AssistSettings {
        lock_rate: 0.0,
        ..locked()
    };
    assert_eq!(
        assist_look(&look(), &mut pose, &[], DT, Some(&t), &no_rate, &mut state),
        Vec2::ZERO
    );
    assert_eq!(pose_bits(&pose), pose_bits(&EyePose::new(Vec3::ZERO)));
}

#[test]
fn lock_on_takes_the_place_of_magnetism_and_leaves_the_input() {
    // Steering right toward a target to the right: the lock's turn is capped on its own, and
    // the input still turns the view as well.
    let t = target(Vec2::new(0.3, 0.0), 1.0);
    let push = [LookSource::stick(AssistClass::Pad, (0.5, 0.0))];
    let mut pose = EyePose::new(Vec3::ZERO);
    let mut state = AssistState::new();
    let added = assist_look(
        &look(),
        &mut pose,
        &push,
        DT,
        Some(&t),
        &locked(),
        &mut state,
    );
    assert!((added.x - 1.5 * DT).abs() < 1e-15, "{added:?}");
    // The pad's slowdown still applies to the push: 0.4 of it on the target.
    let push_turn = 0.5 * (1.0 - 0.4) * 2.0 * DT;
    assert!(
        (pose.yaw - (push_turn + added.x)).abs() < 1e-12,
        "{}",
        pose.yaw
    );
}

#[test]
fn the_bend_cone_is_the_weapons_scaled_by_class_strength_and_reach() {
    let s = AssistSettings {
        pad: ClassTuning {
            bending: 0.5,
            ..pad_tuning()
        },
        strength: AssistStrength::new(0.8, 1.0),
        ..settings()
    };
    let t = AimTarget {
        reach: 0.5,
        ..target(Vec2::new(0.01, 0.0), 0.3)
    };
    let cone = s.bend_cone(AssistClass::Pad, 0.1, &t);
    assert!((cone - 0.1 * 0.5 * 0.8 * 0.5).abs() < 1e-15, "{cone}");
    // Closeness doesn't narrow it: the cone is the window bending works in.
    let near = AimTarget {
        closeness: 1.0,
        ..t
    };
    assert_eq!(s.bend_cone(AssistClass::Pad, 0.1, &near), cone);
    // No class, and the mouse off, get none.
    assert_eq!(s.bend_cone(AssistClass::None, 0.1, &t), 0.0);
    assert_eq!(s.bend_cone(AssistClass::Mouse, 0.1, &t), 0.0);
    // The mouse turned on (the accessibility setting) gets its own tuning's share.
    let on = AssistSettings {
        strength: AssistStrength {
            mouse: 1.0,
            ..s.strength
        },
        ..s
    };
    assert!(on.bend_cone(AssistClass::Mouse, 0.1, &t) > 0.0);
    // The ramp-in counts too.
    let ramped = AssistSettings { ramp_in: 4, ..s };
    let fresh = AimTarget { held: 0, ..t };
    assert!((ramped.bend_cone(AssistClass::Pad, 0.1, &fresh) - cone * 0.25).abs() < 1e-15);
}

#[test]
fn settings_check_their_numbers() {
    assert!(settings().check().is_ok());
    assert!(locked().check().is_ok());
    assert!(AssistSettings::OFF.check().is_ok());
    let bad_tuning = |f: fn(&mut ClassTuning)| {
        let mut s = settings();
        f(&mut s.touch);
        s
    };
    for bad in [
        bad_tuning(|t| t.slowdown = 1.5),
        bad_tuning(|t| t.away = -0.1),
        bad_tuning(|t| t.magnetism = 2.0),
        bad_tuning(|t| t.pull = -1.0),
        bad_tuning(|t| t.pull = f64::INFINITY),
        bad_tuning(|t| t.bending = f64::NAN),
        AssistSettings {
            strength: AssistStrength::new(1.2, 0.5),
            ..settings()
        },
        AssistSettings {
            strength: AssistStrength {
                mouse: -0.5,
                ..AssistStrength::new(0.5, 0.5)
            },
            ..settings()
        },
        AssistSettings {
            lock_rate: -1.0,
            ..settings()
        },
        AssistSettings {
            lock_rate: f64::NAN,
            ..settings()
        },
    ] {
        assert!(bad.check().is_err(), "{bad:?}");
    }
}
