//! The camera, part 6b: Keren's auto-scroll, camera-path, cinematic-paths, projected-focus,
//! target-focus, cue-focus, region-focus, gesture-focus, region-based-anchors and zoom-to-fit.

use engine_core::camera::{
    AxisRig, Bounds, Camera, CameraMode, CameraRig, Cue, PathKey, Region, Smoothing, Target,
    ZoomFit,
};
use engine_core::ease::Ease;
use engine_core::state_hash::{StateHash, StateHasher, state_hash};
use engine_core::timeline::{Key, Playhead, Track};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const VIEW: (f64, f64) = (100.0, 60.0);

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9
}

fn locked() -> Camera {
    Camera::new(CameraRig::default(), (0.0, 0.0))
}

fn both(axis: AxisRig) -> CameraRig {
    CameraRig {
        x: axis,
        y: axis,
        ..CameraRig::default()
    }
}

#[test]
fn projected_focus_leads_by_the_targets_velocity() {
    let mut cam = Camera::new(
        both(AxisRig {
            lookahead: 0.5,
            ..AxisRig::default()
        }),
        (0.0, 0.0),
    );
    let runner = Target {
        velocity: (20.0, -4.0),
        ..Target::at(0.0, 0.0)
    };
    cam.update(1.0, &[runner], VIEW);
    assert_eq!(cam.position(), (10.0, -2.0));
}

#[test]
fn target_focus_follows_the_controllers_aim() {
    let mut cam = Camera::new(
        both(AxisRig {
            aim_distance: 40.0,
            ..AxisRig::default()
        }),
        (0.0, 0.0),
    );
    let aiming = Target {
        aim: (1.0, -0.5),
        ..Target::at(0.0, 0.0)
    };
    cam.update(1.0, &[aiming], VIEW);
    assert_eq!(cam.position(), (40.0, -20.0));
}

#[test]
fn attractor_cues_pull_and_detractors_push_with_linear_falloff() {
    let mut cam = locked();
    cam.cues = vec![Cue {
        position: (100.0, 0.0),
        radius: 100.0,
        weight: 0.5,
    }];
    cam.update(1.0, &[Target::at(0.0, 0.0)], VIEW);
    assert_eq!(cam.position().0, 0.0, "at the radius: no pull");
    cam.update(1.0, &[Target::at(50.0, 0.0)], VIEW);
    assert_eq!(
        cam.position().0,
        62.5,
        "half strength: a quarter of the 50 gap"
    );
    cam.cues[0].weight = -0.5;
    cam.update(1.0, &[Target::at(50.0, 0.0)], VIEW);
    assert_eq!(cam.position().0, 37.5, "a detractor pushes the other way");
}

#[test]
fn strong_cues_together_never_pull_past_them() {
    let mut cam = locked();
    let cue = |x| Cue {
        position: (x, 0.0),
        radius: 1000.0,
        weight: 1.0,
    };
    cam.cues = vec![cue(10.0), cue(20.0)];
    cam.update(1.0, &[Target::at(0.0, 0.0)], VIEW);
    let x = cam.position().0;
    assert!(
        x > 10.0 && x < 20.0,
        "scaled down to a weighted average: {x}"
    );
}

fn area(x0: f64, y0: f64, x1: f64, y1: f64) -> Bounds {
    Bounds {
        min: (x0, y0),
        max: (x1, y1),
    }
}

#[test]
fn region_focus_blends_toward_the_regions_anchor() {
    let rig = CameraRig {
        regions: vec![Region {
            anchor: Some((100.0, 50.0)),
            focus_weight: 0.25,
            ..Region::new(area(-10.0, -10.0, 10.0, 10.0))
        }],
        ..CameraRig::default()
    };
    let mut cam = Camera::new(rig, (0.0, 0.0));
    cam.update(1.0, &[Target::at(0.0, 0.0)], VIEW);
    assert_eq!(cam.position(), (25.0, 12.5));
    assert_eq!(cam.region(), Some(0));
    cam.update(1.0, &[Target::at(500.0, 0.0)], VIEW);
    assert_eq!(cam.position(), (500.0, 0.0), "outside every region");
    assert_eq!(cam.region(), None);
}

#[test]
fn the_highest_priority_region_wins_and_ties_go_to_the_later_one() {
    let world = area(-1000.0, -1000.0, 1000.0, 1000.0);
    let room = area(0.0, 0.0, 100.0, 100.0);
    let region = |priority, edges| Region {
        priority,
        bounds: Some(edges),
        ..Region::new(world)
    };
    let rig = CameraRig {
        regions: vec![
            Region {
                priority: 5,
                bounds: Some(room),
                ..Region::new(room)
            },
            region(1, world),
            region(1, area(-500.0, -500.0, 500.0, 500.0)),
        ],
        ..CameraRig::default()
    };
    let mut cam = Camera::new(rig, (50.0, 50.0));
    cam.update(1.0, &[Target::at(50.0, 50.0)], VIEW);
    assert_eq!(cam.region(), Some(0));
    assert_eq!(cam.edges(), Some(room));
    cam.update(1.0, &[Target::at(300.0, 300.0)], VIEW);
    assert_eq!(cam.region(), Some(2), "a tie: the later-listed region");
}

#[test]
fn region_edges_blend_over_the_regions_time() {
    let wide = area(-1000.0, -1000.0, 1000.0, 1000.0);
    let rig = CameraRig {
        bounds: Some(wide),
        regions: vec![Region {
            bounds: Some(area(0.0, -1000.0, 200.0, 1000.0)),
            blend_time: 1.0,
            ..Region::new(area(-50.0, -50.0, 50.0, 50.0))
        }],
        ..CameraRig::default()
    };
    let mut cam = Camera::new(rig, (-40.0, 0.0));
    cam.update(0.25, &[Target::at(-40.0, 0.0)], VIEW);
    // A quarter of the way from x min -1000 to 0: -750; the camera isn't clamped yet.
    assert_eq!(cam.edges().unwrap().min.0, -750.0);
    assert_eq!(cam.position().0, -40.0);
    for _ in 0..3 {
        cam.update(0.25, &[Target::at(-40.0, 0.0)], VIEW);
    }
    assert_eq!(cam.edges().unwrap().min.0, 0.0);
    assert_eq!(
        cam.position().0,
        50.0,
        "now held half a view inside the new left edge"
    );
}

#[test]
fn edges_switch_at_once_to_or_from_no_edges() {
    let rig = CameraRig {
        regions: vec![Region {
            bounds: Some(area(0.0, -100.0, 200.0, 100.0)),
            blend_time: 1.0,
            ..Region::new(area(-50.0, -50.0, 50.0, 50.0))
        }],
        ..CameraRig::default()
    };
    let mut cam = Camera::new(rig, (0.0, 0.0));
    assert_eq!(cam.edges(), None);
    cam.update(0.25, &[Target::at(0.0, 0.0)], VIEW);
    assert_eq!(cam.edges(), Some(area(0.0, -100.0, 200.0, 100.0)));
    cam.update(0.25, &[Target::at(500.0, 0.0)], VIEW);
    assert_eq!(cam.edges(), None);
}

#[test]
fn zoom_to_fit_frames_targets_and_attractors_in_range() {
    let rig = CameraRig {
        zoom_fit: Some(ZoomFit {
            margin: 50.0,
            min_zoom: 0.25,
            max_zoom: 2.0,
            remaining_after_1s: 0.0,
        }),
        ..CameraRig::default()
    };
    let mut cam = Camera::new(rig, (0.0, 0.0));
    cam.update(1.0, &[Target::at(0.0, 0.0), Target::at(200.0, 0.0)], VIEW);
    // 200 wide plus 50 each side in a 100-wide view.
    assert!(near(cam.zoom, 100.0 / 300.0), "{}", cam.zoom);
    cam.update(1.0, &[Target::at(0.0, 0.0)], VIEW);
    assert_eq!(
        cam.zoom, 0.6,
        "one target: the margins in the 60-high view decide"
    );
    cam.cues = vec![Cue {
        position: (400.0, 0.0),
        radius: 1000.0,
        weight: 0.0,
    }];
    cam.update(1.0, &[Target::at(0.0, 0.0)], VIEW);
    assert_eq!(cam.zoom, 0.6, "weight 0 isn't an attractor");
    cam.cues[0].weight = 0.1;
    cam.cues[0].radius = 300.0;
    cam.update(1.0, &[Target::at(0.0, 0.0)], VIEW);
    assert_eq!(
        cam.zoom, 0.6,
        "an attractor out of range of the lead isn't framed"
    );
    cam.cues[0].radius = 1000.0;
    cam.update(1.0, &[Target::at(0.0, 0.0)], VIEW);
    assert_eq!(
        cam.zoom, 0.25,
        "an attractor in range is framed too, down to min_zoom"
    );
}

#[test]
fn zoom_to_fit_smooths_its_zoom() {
    let rig = CameraRig {
        zoom_fit: Some(ZoomFit {
            margin: 0.0,
            min_zoom: 0.1,
            max_zoom: 10.0,
            remaining_after_1s: 0.25,
        }),
        ..CameraRig::default()
    };
    let mut cam = Camera::new(rig, (0.0, 0.0));
    cam.update(
        0.5,
        &[Target::at(-100.0, 0.0), Target::at(100.0, 0.0)],
        VIEW,
    );
    // From 1 halfway to 0.5.
    assert_eq!(cam.zoom, 0.75);
}

#[test]
fn auto_scroll_moves_on_regardless_of_targets() {
    let mut cam = locked();
    cam.mode = CameraMode::AutoScroll {
        velocity: (30.0, 0.0),
    };
    cam.update(1.0, &[Target::at(-500.0, 0.0)], VIEW);
    cam.update(1.0, &[], VIEW);
    assert_eq!(cam.position(), (60.0, 0.0));
}

fn path() -> Track<(f64, f64)> {
    Track::new(vec![
        Key {
            time: 0.0,
            value: (0.0, 0.0),
            ease: Ease::Linear,
        },
        Key {
            time: 100.0,
            value: (50.0, 20.0),
            ease: Ease::Linear,
        },
    ])
}

#[test]
fn a_camera_path_is_sampled_at_the_leads_progress() {
    let mut cam = locked();
    cam.mode = CameraMode::Path {
        track: path(),
        key: PathKey::X,
    };
    cam.update(1.0, &[Target::at(50.0, 999.0)], VIEW);
    assert_eq!(cam.position(), (25.0, 10.0));
    cam.mode = CameraMode::Path {
        track: path(),
        key: PathKey::Y,
    };
    cam.update(1.0, &[Target::at(999.0, 100.0)], VIEW);
    assert_eq!(cam.position(), (50.0, 20.0));
}

#[test]
fn a_cinematic_path_plays_ignoring_edges_then_hands_back() {
    let rig = CameraRig {
        bounds: Some(area(0.0, -100.0, 120.0, 100.0)),
        ..CameraRig::default()
    };
    let mut cam = Camera::new(rig, (60.0, 0.0));
    cam.mode = CameraMode::Cinematic {
        track: Track::tween((60.0, 0.0), (300.0, 0.0), 0.0, 1.0, Ease::Linear),
        playhead: Playhead::once(),
    };
    cam.update(0.5, &[Target::at(60.0, 0.0)], VIEW);
    assert_eq!(cam.position(), (180.0, 0.0), "past the right edge");
    cam.update(0.5, &[Target::at(60.0, 0.0)], VIEW);
    assert_eq!(cam.position(), (300.0, 0.0));
    assert!(
        matches!(cam.mode, CameraMode::Cinematic { .. }),
        "at its end"
    );
    cam.update(0.5, &[Target::at(60.0, 0.0)], VIEW);
    assert_eq!(
        cam.mode,
        CameraMode::Follow,
        "past its end: back to following"
    );
    assert_eq!(cam.position(), (60.0, 0.0));
}

#[test]
fn changing_mode_eases_with_the_axis_smoothing() {
    let mut cam = Camera::new(
        both(AxisRig {
            smoothing: Smoothing::Spring { omega: 6.0 },
            ..AxisRig::default()
        }),
        (0.0, 0.0),
    );
    cam.mode = CameraMode::Path {
        track: Track::new(vec![Key {
            time: 0.0,
            value: (200.0, 0.0),
            ease: Ease::Linear,
        }]),
        key: PathKey::X,
    };
    cam.update(1.0 / 60.0, &[Target::at(0.0, 0.0)], VIEW);
    let x = cam.position().0;
    assert!(x > 0.0 && x < 10.0, "no cut: {x}");
}

#[test]
fn a_gesture_adds_its_offset_while_it_plays() {
    let mut cam = locked();
    cam.gesture(Track::new(vec![
        Key {
            time: 0.0,
            value: (0.0, 0.0),
            ease: Ease::Linear,
        },
        Key {
            time: 0.5,
            value: (0.0, -30.0),
            ease: Ease::Linear,
        },
        Key {
            time: 1.0,
            value: (0.0, 0.0),
            ease: Ease::Linear,
        },
    ]));
    assert!(cam.gesturing());
    cam.update(0.25, &[Target::at(10.0, 0.0)], VIEW);
    assert_eq!(cam.position(), (10.0, -15.0));
    cam.update(0.25, &[Target::at(10.0, 0.0)], VIEW);
    assert_eq!(cam.position(), (10.0, -30.0));
    cam.update(0.5, &[Target::at(10.0, 0.0)], VIEW);
    cam.update(0.25, &[Target::at(10.0, 0.0)], VIEW);
    assert!(!cam.gesturing(), "over");
    assert_eq!(cam.position(), (10.0, 0.0));
}

#[test]
fn the_state_hash_covers_mode_cues_gestures_and_edges() {
    let base = state_hash(&locked());
    let mut moded = locked();
    moded.mode = CameraMode::AutoScroll {
        velocity: (1.0, 0.0),
    };
    let mut cued = locked();
    cued.cues = vec![Cue {
        position: (0.0, 0.0),
        radius: 1.0,
        weight: 1.0,
    }];
    let mut gestured = locked();
    gestured.gesture(path());
    for other in [&moded, &cued, &gestured] {
        assert_ne!(state_hash(other), base);
    }
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn bad_settings_are_rejected() {
    let bad_rig =
        |rig: CameraRig| std::panic::catch_unwind(|| Camera::new(rig, (0.0, 0.0))).is_err();
    assert!(bad_rig(CameraRig {
        zoom_fit: Some(ZoomFit {
            margin: 0.0,
            min_zoom: 2.0,
            max_zoom: 1.0,
            remaining_after_1s: 0.0,
        }),
        ..CameraRig::default()
    }));
    assert!(bad_rig(CameraRig {
        regions: vec![Region {
            focus_weight: 1.5,
            ..Region::new(area(0.0, 0.0, 1.0, 1.0))
        }],
        ..CameraRig::default()
    }));
    assert!(bad_rig(both(AxisRig {
        lookahead: -1.0,
        ..AxisRig::default()
    })));
    let mut cam = locked();
    cam.cues = vec![Cue {
        position: (0.0, 0.0),
        radius: -1.0,
        weight: 1.0,
    }];
    assert!(
        std::panic::catch_unwind(move || cam.update(1.0, &[Target::at(0.0, 0.0)], VIEW)).is_err()
    );
}

/// 600 steps at 60 Hz using every part-6b technique: regions with blended edges and focus,
/// cues, projection, aim, a gesture, zoom-to-fit, then a cinematic and auto-scroll.
fn scripted() -> u64 {
    let rig = CameraRig {
        x: AxisRig {
            lookahead: 0.3,
            aim_distance: 30.0,
            window: 20.0,
            smoothing: Smoothing::Spring { omega: 6.0 },
            ..AxisRig::default()
        },
        y: AxisRig {
            aim_distance: 20.0,
            smoothing: Smoothing::Lerp {
                remaining_after_1s: 0.05,
            },
            ..AxisRig::default()
        },
        bounds: Some(area(-200.0, -300.0, 3000.0, 300.0)),
        regions: vec![
            Region {
                priority: 1,
                bounds: Some(area(400.0, -100.0, 900.0, 200.0)),
                anchor: Some((650.0, 0.0)),
                focus_weight: 0.3,
                blend_time: 0.75,
                ..Region::new(area(400.0, -300.0, 900.0, 300.0))
            },
            Region {
                bounds: Some(area(-200.0, -300.0, 1500.0, 300.0)),
                blend_time: 0.5,
                ..Region::new(area(-200.0, -300.0, 1500.0, 300.0))
            },
        ],
        zoom_fit: Some(ZoomFit {
            margin: 40.0,
            min_zoom: 0.5,
            max_zoom: 1.5,
            remaining_after_1s: 0.1,
        }),
    };
    let mut cam = Camera::new(rig, (0.0, 0.0));
    cam.cues = vec![
        Cue {
            position: (700.0, -40.0),
            radius: 220.0,
            weight: 0.6,
        },
        Cue {
            position: (1100.0, 30.0),
            radius: 150.0,
            weight: -0.4,
        },
    ];
    let mut hasher = StateHasher::new();
    for step in 0..600u32 {
        let t = step as f64 / 60.0;
        let x = t * 200.0;
        let lead = Target {
            position: (x, (t * 3.0).floor() * 10.0 - 20.0),
            velocity: (200.0, 0.0),
            weight: 1.0,
            facing: 1.0,
            grounded: true,
            aim: (if step % 120 < 60 { 1.0 } else { -0.5 }, 0.25),
        };
        let friend = Target::at(x - 120.0, 10.0);
        if step == 100 {
            cam.gesture(Track::tween(
                (0.0, 0.0),
                (0.0, -25.0),
                0.0,
                0.4,
                Ease::OutBack,
            ));
        }
        if step == 400 {
            cam.mode = CameraMode::Cinematic {
                track: Track::tween((1400.0, 0.0), (1700.0, -50.0), 0.0, 1.5, Ease::InOutSine),
                playhead: Playhead::once(),
            };
        }
        if step == 520 {
            cam.mode = CameraMode::AutoScroll {
                velocity: (90.0, 0.0),
            };
        }
        cam.update(1.0 / 60.0, &[lead, friend], VIEW);
        cam.view_center().hash_state(&mut hasher);
        cam.zoom.hash_state(&mut hasher);
    }
    cam.hash_state(&mut hasher);
    hasher.finish()
}

/// Recorded natively on Oct 30, 2026; the WebAssembly build must match.
const SCRIPTED_GOLDEN: u64 = 0x3ed0_c53f_b5e9_25fa;

#[test]
fn a_scripted_run_matches_its_golden_hash() {
    let hash = scripted();
    assert_eq!(hash, SCRIPTED_GOLDEN, "got {hash:#018x}");
}
