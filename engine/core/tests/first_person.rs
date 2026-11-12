//! First-person helpers in the simulation (track G, M5 steps 3 and 4 in
//! `docs/design/g-controls-fpview.md`; `DECISIONS.md`, 2026-11-09, "Track G wave 2: M2, M5, M6
//! rest, M7, M9 and M13": N direction views chosen by the game, the eye pose with helpers, the
//! game doing the walking).
//!
//! Angles on the floor plan: x right, y forward (the render's depth), z up. A heading or yaw of 0
//! points along +y and positive turns toward +x (clockwise seen from above).
//!
//! Written before the code; not yet run.

use engine_core::first_person::{DirectionView, direction_view, direction_view_at};
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn view(index: u32, mirrored: bool) -> DirectionView {
    DirectionView { index, mirrored }
}

// Step 3: direction views.

#[test]
fn a_node_facing_the_eye_shows_view_0() {
    // The eye looks along +y; the node heads back toward it, along -y.
    assert_eq!(direction_view(PI, 0.0, 8, false), view(0, false));
    // The same after both turn together.
    assert_eq!(direction_view(PI + 0.7, 0.7, 8, false), view(0, false));
}

#[test]
fn views_go_round_clockwise_from_facing_the_eye() {
    // At the relative angle itself: 0 faces the eye, a quarter turn on is view N / 4.
    for i in 0..4 {
        let a = i as f64 * FRAC_PI_2;
        assert_eq!(direction_view_at(a, 4, false), view(i, false), "{a}");
    }
    // A node heading the same way as the eye shows its back: view N / 2.
    assert_eq!(direction_view(0.0, 0.0, 4, false), view(2, false));
    assert_eq!(direction_view(0.3, 0.3, 8, false), view(4, false));
    // Heading toward -x while the eye looks along +y: a quarter turn clockwise from facing it.
    assert_eq!(direction_view(-FRAC_PI_2, 0.0, 4, false), view(1, false));
}

#[test]
fn each_view_covers_the_angles_nearest_it() {
    // Four views: 0 covers a quarter turn centred on facing the eye.
    for a in [-0.7, -0.1, 0.0, 0.1, 0.7] {
        assert_eq!(direction_view_at(a, 4, false), view(0, false), "{a}");
    }
    for a in [0.8, FRAC_PI_2, 2.3] {
        assert_eq!(direction_view_at(a, 4, false), view(1, false), "{a}");
    }
    // Angles wrap.
    assert_eq!(direction_view_at(2.0 * PI + 0.1, 4, false), view(0, false));
    assert_eq!(direction_view_at(-FRAC_PI_2, 4, false), view(3, false));
}

#[test]
fn an_angle_on_an_edge_goes_to_the_next_view_clockwise() {
    // Exactly halfway between views 0 and 1 of four.
    assert_eq!(direction_view_at(FRAC_PI_4, 4, false), view(1, false));
    // And between the last view and view 0, it goes round to 0.
    assert_eq!(direction_view_at(-FRAC_PI_4, 4, false), view(0, false));
}

#[test]
fn mirroring_draws_the_far_side_s_views_from_the_near_side_s() {
    // Eight views, mirrored: views 5, 6 and 7 are 3, 2 and 1 flipped; 0 and 4 are as they are.
    let expected = [
        view(0, false),
        view(1, false),
        view(2, false),
        view(3, false),
        view(4, false),
        view(3, true),
        view(2, true),
        view(1, true),
    ];
    for (i, want) in expected.iter().enumerate() {
        let a = i as f64 * PI / 4.0;
        assert_eq!(direction_view_at(a, 8, true), *want, "view {i}");
    }
    // Four views, mirrored: 3 is 1 flipped.
    assert_eq!(direction_view_at(3.0 * FRAC_PI_2, 4, true), view(1, true));
    assert_eq!(direction_view_at(FRAC_PI_2, 4, true), view(1, false));
}

#[test]
fn one_view_mirrors_by_which_way_the_node_faces() {
    // One painted view, facing one way across the screen; the other way is it flipped.
    assert_eq!(direction_view_at(FRAC_PI_2, 1, true), view(0, false));
    assert_eq!(direction_view_at(3.0 * FRAC_PI_2, 1, true), view(0, true));
    // Facing the eye or away exactly, it is as painted.
    assert_eq!(direction_view_at(0.0, 1, true), view(0, false));
    assert_eq!(direction_view_at(PI, 1, true), view(0, false));
    // Without mirroring, one view is always view 0 as it is.
    assert_eq!(direction_view_at(3.0 * FRAC_PI_2, 1, false), view(0, false));
}

#[test]
fn no_views_or_a_bad_angle_gives_view_0() {
    assert_eq!(direction_view_at(1.0, 0, true), view(0, false));
    assert_eq!(direction_view_at(f64::NAN, 8, true), view(0, false));
    assert_eq!(direction_view(f64::INFINITY, 0.0, 8, false), view(0, false));
}

// Step 4: the eye pose and the look helpers.

use engine_core::first_person::{
    DEFAULT_FOV, DEFAULT_PITCH_LIMIT, EyePose, Look, MAX_FOV, MIN_FOV, floor_to_render,
    render_to_floor,
};
use engine_core::math::{cos, sin, tan};
use engine_core::state_hash::{StateHash, StateHasher, state_hash};
use engine_core::vec::{Vec2, Vec3};

fn close(a: f64, b: f64, what: &str) {
    assert!((a - b).abs() < 1e-12, "{what}: {a} against {b}");
}

#[test]
fn the_defaults_are_the_decided_ones() {
    // 50° vertical, a player setting of 40° to 70°, and a look of ±20° (M5-Q5, Q11).
    close(DEFAULT_FOV, 50.0 * PI / 180.0, "fov");
    close(MIN_FOV, 40.0 * PI / 180.0, "min fov");
    close(MAX_FOV, 70.0 * PI / 180.0, "max fov");
    close(DEFAULT_PITCH_LIMIT, 20.0 * PI / 180.0, "pitch limit");
    let pose = EyePose::new(Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(
        (pose.position, pose.yaw, pose.pitch, pose.fov),
        (Vec3::new(1.0, 2.0, 3.0), 0.0, 0.0, DEFAULT_FOV)
    );
    let look = Look::new(0.002, 2.0);
    assert_eq!(
        (
            look.mouse,
            look.stick,
            look.invert_y,
            look.yaw_limits,
            look.pitch_limit
        ),
        (0.002, 2.0, false, None, DEFAULT_PITCH_LIMIT)
    );
    assert!(pose.check().is_ok());
    assert!(look.check().is_ok());
}

#[test]
fn forward_and_right_come_from_the_yaw_and_right_is_forward_cross_up() {
    let up = Vec3::new(0.0, 0.0, 1.0);
    for yaw in [0.0, 0.4, -1.2, 2.9] {
        let pose = EyePose {
            yaw,
            ..EyePose::new(Vec3::default())
        };
        let (f, r) = (pose.forward(), pose.right());
        close(f.x, sin(yaw), "forward x");
        close(f.y, cos(yaw), "forward y");
        // M9's cards take right as forward × up (x right, y forward, z up).
        let crossed = Vec3::from_plane(f, 0.0).cross(up);
        close(r.x, crossed.x, "right x");
        close(r.y, crossed.y, "right y");
    }
    // Yaw 0 looks along +y with +x on the right.
    let level = EyePose::new(Vec3::default());
    assert_eq!(level.forward(), Vec2::new(0.0, 1.0));
    assert_eq!(level.right(), Vec2::new(1.0, 0.0));
}

#[test]
fn the_aim_is_the_middle_of_the_screen_s_ray() {
    // A y-shear look: the middle pixel's ray rises tan φ per unit along the floor.
    let pose = EyePose {
        yaw: 0.5,
        pitch: 0.2,
        ..EyePose::new(Vec3::default())
    };
    let aim = pose.aim();
    close(aim.x, sin(0.5), "x");
    close(aim.y, cos(0.5), "y");
    close(aim.z, tan(0.2), "z");
}

#[test]
fn the_floor_plan_and_the_render_s_axes_swap_y_and_z() {
    // Render: x right, y down, depth forward. Floor plan: x right, y forward, z up.
    let floor = Vec3::new(3.0, 40.0, 1.5);
    let render = floor_to_render(floor);
    assert_eq!(render, Vec3::new(3.0, -1.5, 40.0));
    assert_eq!(render_to_floor(render), floor);
}

#[test]
fn a_pose_needs_finite_values_and_a_field_of_view_inside_a_half_turn() {
    let ok = EyePose::new(Vec3::default());
    for bad in [
        EyePose {
            position: Vec3::new(f64::NAN, 0.0, 0.0),
            ..ok
        },
        EyePose {
            yaw: f64::INFINITY,
            ..ok
        },
        EyePose {
            pitch: PI / 2.0,
            ..ok
        },
        EyePose { fov: 0.0, ..ok },
        EyePose { fov: PI, ..ok },
    ] {
        assert!(bad.check().is_err(), "{bad:?}");
    }
}

#[test]
fn a_look_needs_finite_rates_and_sane_limits() {
    let ok = Look::new(0.002, 2.0);
    for bad in [
        Look {
            mouse: f64::NAN,
            ..ok
        },
        Look {
            stick: f64::INFINITY,
            ..ok
        },
        Look {
            pitch_limit: -0.1,
            ..ok
        },
        Look {
            pitch_limit: PI / 2.0,
            ..ok
        },
        Look {
            yaw_limits: Some((1.0, -1.0)),
            ..ok
        },
        Look {
            yaw_limits: Some((f64::NEG_INFINITY, 0.0)),
            ..ok
        },
    ] {
        assert!(bad.check().is_err(), "{bad:?}");
    }
}

#[test]
fn mouse_motion_turns_right_and_up_by_its_sensitivity() {
    let look = Look::new(0.01, 2.0);
    let mut pose = EyePose::new(Vec3::default());
    // Right 10 logical pixels and up 5 (y points down).
    look.apply(&mut pose, (10.0, -5.0), (0.0, 0.0), 1.0 / 60.0);
    close(pose.yaw, 0.1, "yaw");
    close(pose.pitch, 0.05, "pitch");
    // Inverted, moving up looks down.
    let inverted = Look {
        invert_y: true,
        ..look
    };
    let mut pose = EyePose::new(Vec3::default());
    inverted.apply(&mut pose, (0.0, -5.0), (0.0, 0.0), 1.0 / 60.0);
    close(pose.pitch, -0.05, "inverted");
}

#[test]
fn a_stick_turns_at_its_rate_per_second() {
    // The engine's stick up is -1 (`docs/spec/host.md`, "Translation").
    let look = Look::new(0.01, 2.0);
    let mut pose = EyePose::new(Vec3::default());
    look.apply(&mut pose, (0.0, 0.0), (0.5, -0.25), 0.1);
    close(
        pose.yaw,
        0.1,
        "half right for a tenth of a second at 2 rad/s",
    );
    close(pose.pitch, 0.05, "a quarter up");
    // Mouse and stick add.
    look.apply(&mut pose, (10.0, 0.0), (0.5, 0.0), 0.1);
    close(pose.yaw, 0.3, "both");
}

#[test]
fn the_look_is_held_inside_its_pitch_limit() {
    let look = Look::new(0.01, 2.0);
    let mut pose = EyePose::new(Vec3::default());
    look.apply(&mut pose, (0.0, -1000.0), (0.0, 0.0), 1.0 / 60.0);
    close(pose.pitch, DEFAULT_PITCH_LIMIT, "up to the limit");
    look.apply(&mut pose, (0.0, 5000.0), (0.0, 0.0), 1.0 / 60.0);
    close(pose.pitch, -DEFAULT_PITCH_LIMIT, "down to the limit");
}

#[test]
fn a_turn_is_held_inside_the_game_s_arc_or_wraps_without_one() {
    // A limited arc facing into the diorama (M5-Q2 B), a setting.
    let arc = Look {
        yaw_limits: Some((-1.0, 1.0)),
        ..Look::new(0.01, 2.0)
    };
    let mut pose = EyePose::new(Vec3::default());
    arc.apply(&mut pose, (500.0, 0.0), (0.0, 0.0), 1.0 / 60.0);
    close(pose.yaw, 1.0, "held at the arc's end");
    arc.apply(&mut pose, (-500.0, 0.0), (0.0, 0.0), 1.0 / 60.0);
    close(pose.yaw, -1.0, "and the other end");
    // Without limits the yaw goes all the way round, kept inside a half turn either way.
    let free = Look::new(0.01, 2.0);
    let mut pose = EyePose::new(Vec3::default());
    free.apply(&mut pose, (400.0, 0.0), (0.0, 0.0), 1.0 / 60.0);
    close(pose.yaw, 4.0 - 2.0 * PI, "4 rad is -2.28");
    assert!(pose.yaw > -PI && pose.yaw <= PI);
}

#[test]
fn bad_input_leaves_the_pose_alone() {
    let look = Look::new(0.01, 2.0);
    let mut pose = EyePose {
        yaw: 0.3,
        pitch: 0.1,
        ..EyePose::new(Vec3::default())
    };
    let before = pose;
    look.apply(&mut pose, (f64::NAN, 1.0), (0.0, f64::INFINITY), 1.0 / 60.0);
    assert_eq!(pose, before);
}

#[test]
fn a_pose_hashes_its_position_angles_and_field_of_view() {
    let base = EyePose::new(Vec3::new(1.0, 2.0, 3.0));
    let mut expected = StateHasher::new();
    base.position.hash_state(&mut expected);
    base.yaw.hash_state(&mut expected);
    base.pitch.hash_state(&mut expected);
    base.fov.hash_state(&mut expected);
    assert_eq!(state_hash(&base), expected.finish());
    for changed in [
        EyePose { yaw: 0.1, ..base },
        EyePose { pitch: 0.1, ..base },
        EyePose { fov: 1.0, ..base },
        EyePose {
            position: Vec3::new(1.0, 2.0, 3.5),
            ..base
        },
    ] {
        assert_ne!(state_hash(&changed), state_hash(&base), "{changed:?}");
    }
}

/// 600 steps at 60 Hz of a player walking forward and strafing with the left stick while
/// looking with the mouse and the right stick, inside a ±60° arc, hashing the pose each step.
fn scripted() -> u64 {
    let look = Look {
        yaw_limits: Some((-PI / 3.0, PI / 3.0)),
        ..Look::new(0.003, 1.5)
    };
    let dt = 1.0 / 60.0;
    let mut pose = EyePose::new(Vec3::new(0.0, -200.0, 48.0));
    let mut hasher = StateHasher::new();
    for step in 0..600u32 {
        let t = step as f64 * dt;
        let mouse = (sin(t * 1.3) * 12.0, cos(t * 0.7) * 4.0);
        let stick = (if step % 200 < 100 { 0.6 } else { -0.4 }, sin(t) * 0.5);
        look.apply(&mut pose, mouse, stick, dt);
        // The game walks: forward at 90 units a second, strafing a little.
        let walk = pose.forward() * (90.0 * dt) + pose.right() * (sin(t * 2.0) * 20.0 * dt);
        pose.position += Vec3::from_plane(walk, 0.0);
        // A crouch from step 300 to 400 (M5-Q6 B: the game sets the eye's height).
        pose.position.z = if (300..400).contains(&step) {
            30.0
        } else {
            48.0
        };
        pose.hash_state(&mut hasher);
    }
    hasher.finish()
}

// GOLDEN: recorded natively 2026-11-12 (the WebAssembly build must match until they first
// diverge, `DECISIONS.md`, Nov 4).
const POSE_GOLDEN: u64 = 0xf89f3c0999a54d02;

#[test]
fn a_walk_and_look_matches_its_golden_hash() {
    let hash = scripted();
    assert_eq!(hash, POSE_GOLDEN, "got {hash:#018x}");
}

#[test]
fn a_walk_and_look_is_the_same_every_time() {
    assert_eq!(scripted(), scripted());
}
