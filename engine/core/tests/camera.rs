//! The camera, part 6a: Keren's position-locking, position-averaging, static- and
//! dual-forward-focus, camera-window (one-sided too) with speedup push and pull zones,
//! platform- and position-snapping, lerp- and physics-smoothing, edge-snapping, and the offset
//! hook.

use engine_core::camera::{AxisRig, Bounds, Camera, CameraRig, OneSided, Smoothing, Target};
use engine_core::math::ln;
use engine_core::state_hash::{StateHash, StateHasher, state_hash};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEW: (f64, f64) = (100.0, 60.0);

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9
}

fn rig_x(x: AxisRig) -> CameraRig {
    CameraRig {
        x,
        ..CameraRig::default()
    }
}

fn rig_y(y: AxisRig) -> CameraRig {
    CameraRig {
        y,
        ..CameraRig::default()
    }
}

fn at(x: f64, y: f64) -> Target {
    Target::at(x, y)
}

fn moving(x: f64, vx: f64) -> Target {
    Target {
        velocity: (vx, 0.0),
        ..Target::at(x, 0.0)
    }
}

#[test]
fn by_default_the_camera_is_locked_to_the_target() {
    let mut cam = Camera::new(CameraRig::default(), (0.0, 0.0));
    cam.update(1.0 / 60.0, &[at(12.5, -3.0)], VIEW);
    assert_eq!(cam.position(), (12.5, -3.0));
    assert_eq!(cam.zoom, 1.0);
}

#[test]
fn several_targets_are_averaged_by_weight() {
    let mut cam = Camera::new(CameraRig::default(), (0.0, 0.0));
    let heavy = Target {
        weight: 3.0,
        ..at(10.0, 4.0)
    };
    cam.update(1.0, &[at(0.0, 0.0), heavy], VIEW);
    assert_eq!(cam.position(), (7.5, 3.0));
}

#[test]
fn without_targets_the_camera_keeps_its_goal() {
    let mut cam = Camera::new(CameraRig::default(), (5.0, 5.0));
    cam.update(1.0, &[], VIEW);
    assert_eq!(cam.position(), (5.0, 5.0));
    let zero = Target {
        weight: 0.0,
        ..at(50.0, 50.0)
    };
    cam.update(1.0, &[zero], VIEW);
    assert_eq!(cam.position(), (5.0, 5.0), "all weights zero: no focus");
}

#[test]
fn static_forward_focus_adds_a_fixed_lead() {
    let mut cam = Camera::new(
        rig_x(AxisRig {
            forward: 20.0,
            ..AxisRig::default()
        }),
        (0.0, 0.0),
    );
    cam.update(1.0, &[at(10.0, 0.0)], VIEW);
    assert_eq!(cam.position().0, 30.0);
}

#[test]
fn dual_forward_focus_leads_the_way_the_lead_target_faces() {
    let mut cam = Camera::new(
        rig_x(AxisRig {
            dual_forward: 30.0,
            ..AxisRig::default()
        }),
        (0.0, 0.0),
    );
    cam.update(1.0, &[at(0.0, 0.0)], VIEW);
    assert_eq!(cam.position().0, 30.0, "facing right by default");
    let left = Target {
        facing: -1.0,
        ..at(0.0, 0.0)
    };
    cam.update(1.0, &[left], VIEW);
    assert_eq!(cam.position().0, -30.0);
    let still = Target {
        facing: 0.0,
        ..at(0.0, 0.0)
    };
    cam.update(1.0, &[still], VIEW);
    assert_eq!(cam.position().0, -30.0, "facing 0 keeps the last side");
}

fn window(half: f64) -> AxisRig {
    AxisRig {
        window: half,
        ..AxisRig::default()
    }
}

#[test]
fn the_camera_window_pushes_only_when_the_target_leaves_it() {
    let mut cam = Camera::new(rig_x(window(10.0)), (0.0, 0.0));
    cam.update(1.0, &[at(5.0, 0.0)], VIEW);
    assert_eq!(cam.position().0, 0.0, "inside: still");
    cam.update(1.0, &[at(15.0, 0.0)], VIEW);
    assert_eq!(cam.position().0, 5.0, "pushed so the target is on the edge");
    cam.update(1.0, &[at(12.0, 0.0)], VIEW);
    assert_eq!(cam.position().0, 5.0);
    cam.update(1.0, &[at(-10.0, 0.0)], VIEW);
    assert_eq!(cam.position().0, 0.0);
}

#[test]
fn a_one_sided_window_never_scrolls_back() {
    let mut cam = Camera::new(
        rig_x(AxisRig {
            one_sided: OneSided::Positive,
            ..window(10.0)
        }),
        (0.0, 0.0),
    );
    cam.update(1.0, &[at(15.0, 0.0)], VIEW);
    assert_eq!(cam.position().0, 5.0);
    cam.update(1.0, &[at(-20.0, 0.0)], VIEW);
    assert_eq!(cam.position().0, 5.0);
    let mut back = Camera::new(
        rig_x(AxisRig {
            one_sided: OneSided::Negative,
            ..window(10.0)
        }),
        (0.0, 0.0),
    );
    back.update(1.0, &[at(15.0, 0.0)], VIEW);
    assert_eq!(back.position().0, 0.0);
    back.update(1.0, &[at(-15.0, 0.0)], VIEW);
    assert_eq!(back.position().0, -5.0);
}

#[test]
fn the_push_zone_eases_the_camera_toward_the_targets_speed() {
    let rig = rig_x(AxisRig {
        push_zone: 4.0,
        ..window(10.0)
    });
    let mut cam = Camera::new(rig.clone(), (0.0, 0.0));
    // Halfway into the 4-wide band at the right edge, moving right at 2/s: half of 2/s.
    cam.update(1.0, &[moving(8.0, 2.0)], VIEW);
    assert_eq!(cam.position().0, 1.0);
    let mut still = Camera::new(rig.clone(), (0.0, 0.0));
    still.update(1.0, &[moving(8.0, 0.0)], VIEW);
    assert_eq!(still.position().0, 0.0, "not moving: no push");
    let mut away = Camera::new(rig, (0.0, 0.0));
    away.update(1.0, &[moving(8.0, -2.0)], VIEW);
    assert_eq!(
        away.position().0,
        0.0,
        "moving back toward the middle: no push"
    );
}

#[test]
fn the_pull_zone_catches_up_after_an_edge_push_while_the_target_keeps_going() {
    let mut cam = Camera::new(
        rig_x(AxisRig {
            pull_rate: ln(2.0),
            ..window(10.0)
        }),
        (0.0, 0.0),
    );
    // Pushed to 5, then pulled half the remaining way toward the target.
    cam.update(1.0, &[moving(15.0, 5.0)], VIEW);
    assert!(near(cam.position().0, 10.0), "{:?}", cam.position());
    cam.update(1.0, &[moving(20.0, 5.0)], VIEW);
    assert!(near(cam.position().0, 15.0), "{:?}", cam.position());
    cam.update(1.0, &[moving(20.0, 0.0)], VIEW);
    assert!(near(cam.position().0, 15.0), "stopped: the pull ends");
    cam.update(1.0, &[moving(21.0, 1.0)], VIEW);
    assert!(
        near(cam.position().0, 15.0),
        "inside the window again: no new pull"
    );
}

#[test]
fn platform_snapping_follows_vertically_only_on_landing() {
    let mut cam = Camera::new(
        rig_y(AxisRig {
            platform_snap: true,
            ..window(10.0)
        }),
        (0.0, 0.0),
    );
    let air = |y| Target {
        grounded: false,
        ..at(0.0, y)
    };
    cam.update(1.0, &[air(-8.0)], VIEW);
    assert_eq!(cam.position().1, 0.0, "a jump inside the window: still");
    cam.update(1.0, &[air(-15.0)], VIEW);
    assert_eq!(cam.position().1, -5.0, "the window still limits it");
    cam.update(1.0, &[at(0.0, -12.0)], VIEW);
    assert_eq!(cam.position().1, -12.0, "landed: snap to the platform");
}

#[test]
fn position_snapping_drifts_back_to_the_target() {
    let mut cam = Camera::new(
        rig_x(AxisRig {
            drift_rate: ln(2.0),
            ..window(10.0)
        }),
        (0.0, 0.0),
    );
    cam.update(1.0, &[at(8.0, 0.0)], VIEW);
    assert!(near(cam.position().0, 4.0), "{:?}", cam.position());
    cam.update(1.0, &[at(8.0, 0.0)], VIEW);
    assert!(near(cam.position().0, 6.0));
}

#[test]
fn lerp_smoothing_closes_the_same_fraction_every_second() {
    let mut cam = Camera::new(
        rig_x(AxisRig {
            smoothing: Smoothing::Lerp {
                remaining_after_1s: 0.25,
            },
            ..AxisRig::default()
        }),
        (0.0, 0.0),
    );
    cam.update(0.5, &[at(10.0, 0.0)], VIEW);
    assert_eq!(
        cam.position().0,
        5.0,
        "a quarter left after 1 s is half left after 0.5 s"
    );
    cam.update(0.5, &[at(10.0, 0.0)], VIEW);
    assert_eq!(cam.position().0, 7.5);
    assert_eq!(cam.goal().0, 10.0);
}

fn spring(omega: f64) -> CameraRig {
    rig_x(AxisRig {
        smoothing: Smoothing::Spring { omega },
        ..AxisRig::default()
    })
}

#[test]
fn physics_smoothing_eases_in_and_out_without_overshooting() {
    let mut cam = Camera::new(spring(8.0), (0.0, 0.0));
    let mut last = 0.0;
    let mut steps = Vec::new();
    for _ in 0..120 {
        cam.update(1.0 / 60.0, &[at(100.0, 0.0)], VIEW);
        let x = cam.position().0;
        assert!(x >= last && x <= 100.0, "monotonic, no overshoot: {x}");
        steps.push(x - last);
        last = x;
    }
    assert!(
        steps[0] < steps[3],
        "starts slowly (ease in): {:?}",
        &steps[..4]
    );
    assert!(steps[119] < steps[30], "and slows down arriving (ease out)");
    assert!((100.0 - last) < 0.01, "arrived: {last}");
}

#[test]
fn physics_smoothing_is_exact_for_any_step_size() {
    let mut one = Camera::new(spring(5.0), (0.0, 0.0));
    let mut two = one.clone();
    one.update(0.25, &[at(40.0, 0.0)], VIEW);
    two.update(0.125, &[at(40.0, 0.0)], VIEW);
    two.update(0.125, &[at(40.0, 0.0)], VIEW);
    assert!((one.position().0 - two.position().0).abs() < 1e-12);
    assert!((one.velocity().0 - two.velocity().0).abs() < 1e-12);
}

fn bounded(x: AxisRig) -> CameraRig {
    CameraRig {
        x,
        bounds: Some(Bounds {
            min: (0.0, -100.0),
            max: (200.0, 100.0),
        }),
        ..CameraRig::default()
    }
}

#[test]
fn edge_snapping_keeps_the_view_inside_the_world() {
    let mut cam = Camera::new(bounded(AxisRig::default()), (100.0, 0.0));
    cam.update(1.0, &[at(10.0, 0.0)], VIEW);
    assert_eq!(
        cam.position().0,
        50.0,
        "half the 100-wide view from the left edge"
    );
    cam.update(1.0, &[at(500.0, 0.0)], VIEW);
    assert_eq!(cam.position().0, 150.0);
    cam.zoom = 2.0;
    cam.update(1.0, &[at(500.0, 0.0)], VIEW);
    assert_eq!(
        cam.position().0,
        175.0,
        "zoomed in, the view is half as wide"
    );
    cam.zoom = 1.0;
    cam.update(1.0, &[at(500.0, 0.0)], (400.0, 60.0));
    assert_eq!(
        cam.position().0,
        100.0,
        "a world narrower than the view: centered"
    );
}

#[test]
fn a_spring_never_passes_the_edge_and_stops_dead_when_clamped() {
    let mut cam = Camera::new(bounded(spring(6.0).x), (100.0, 0.0));
    for _ in 0..60 {
        cam.update(1.0 / 60.0, &[at(1000.0, 0.0)], VIEW);
        assert!(cam.position().0 <= 150.0);
    }
    assert_eq!(cam.goal().0, 150.0, "the goal is held inside the edges too");
    assert!(cam.velocity().0 > 0.0, "still easing toward the edge");
    // Zooming out narrows the allowed range to exactly 100: the clamp moves the camera.
    cam.zoom = 0.5;
    cam.update(1.0 / 60.0, &[at(1000.0, 0.0)], VIEW);
    assert_eq!(cam.position().0, 100.0);
    assert_eq!(cam.velocity().0, 0.0, "clamped: its speed is dropped");
}

#[test]
fn the_offset_hook_is_added_last_and_not_clamped() {
    let mut cam = Camera::new(bounded(AxisRig::default()), (100.0, 0.0));
    cam.offset = (-80.0, 3.0);
    cam.update(1.0, &[at(10.0, 0.0)], VIEW);
    assert_eq!(cam.position(), (50.0, 0.0));
    assert_eq!(cam.view_center(), (-30.0, 3.0));
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn bad_settings_are_rejected() {
    let bad = |x: AxisRig| std::panic::catch_unwind(|| Camera::new(rig_x(x), (0.0, 0.0))).is_err();
    assert!(bad(window(-1.0)));
    assert!(bad(AxisRig {
        push_zone: -1.0,
        ..AxisRig::default()
    }));
    assert!(bad(AxisRig {
        drift_rate: f64::NAN,
        ..AxisRig::default()
    }));
    assert!(bad(AxisRig {
        smoothing: Smoothing::Lerp {
            remaining_after_1s: 1.5
        },
        ..AxisRig::default()
    }));
    assert!(bad(AxisRig {
        smoothing: Smoothing::Spring { omega: 0.0 },
        ..AxisRig::default()
    }));
    let mut cam = Camera::new(CameraRig::default(), (0.0, 0.0));
    cam.zoom = 0.0;
    assert!(std::panic::catch_unwind(move || cam.update(1.0, &[], VIEW)).is_err());
}

/// 600 steps at 60 Hz of a platformer-style rig (window with zones, platform snapping, both
/// smoothings, edges) following two targets.
fn scripted() -> (u64, u64) {
    let rig = CameraRig {
        x: AxisRig {
            dual_forward: 24.0,
            window: 30.0,
            push_zone: 10.0,
            pull_rate: 3.0,
            smoothing: Smoothing::Spring { omega: 7.0 },
            ..AxisRig::default()
        },
        y: AxisRig {
            window: 40.0,
            platform_snap: true,
            drift_rate: 0.5,
            smoothing: Smoothing::Lerp {
                remaining_after_1s: 0.02,
            },
            ..AxisRig::default()
        },
        bounds: Some(Bounds {
            min: (-50.0, -400.0),
            max: (2000.0, 120.0),
        }),
        ..CameraRig::default()
    };
    let mut cam = Camera::new(rig, (0.0, 0.0));
    let mut hasher = StateHasher::new();
    let mut positions = StateHasher::new();
    for step in 0..600u32 {
        let t = step as f64 / 60.0;
        let x = t * 180.0 - if step > 300 { (t - 5.0) * 260.0 } else { 0.0 };
        let vx = if step > 300 { -80.0 } else { 180.0 };
        let phase = step % 50;
        let y = if phase < 25 {
            -(phase as f64) * (25.0 - phase as f64) * 0.6
        } else {
            0.0
        };
        let lead = Target {
            position: (x, y),
            velocity: (vx, 0.0),
            weight: 2.0,
            facing: vx.signum(),
            grounded: phase >= 25,
            aim: (0.0, 0.0),
        };
        let friend = Target {
            weight: 1.0,
            ..Target::at(x - 40.0, 0.0)
        };
        cam.update(1.0 / 60.0, &[lead, friend], VIEW);
        cam.position().hash_state(&mut hasher);
        cam.position().hash_state(&mut positions);
    }
    cam.hash_state(&mut hasher);
    (positions.finish(), hasher.finish())
}

/// Recorded natively on Oct 30, 2026; the WebAssembly build must match. The camera's full
/// state hash grew with part 6b; the positions-only golden shows the positions didn't change.
const SCRIPTED_GOLDEN: u64 = 0x381b_348a_e057_4395;
const SCRIPTED_POSITIONS_GOLDEN: u64 = 0x3871_1d5a_22b4_7a19;

#[test]
fn a_scripted_run_matches_its_golden_hash() {
    let (positions, hash) = scripted();
    assert_eq!(
        positions, SCRIPTED_POSITIONS_GOLDEN,
        "positions: got {positions:#018x}"
    );
    assert_eq!(hash, SCRIPTED_GOLDEN, "got {hash:#018x}");
    assert_eq!(
        state_hash(&Camera::new(CameraRig::default(), (0.0, 0.0))),
        state_hash(&Camera::new(CameraRig::default(), (0.0, 0.0)))
    );
}
