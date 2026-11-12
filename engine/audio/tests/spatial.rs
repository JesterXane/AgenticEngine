//! Positional audio as pure functions: Web Audio's azimuth and distance models, the rear cue,
//! pan strength, occlusion and the distance low-pass (part E step 8; `DECISIONS.md`,
//! 2026-11-09, "Track G wave 2, M3 audio parts C and E": M3E-Q1 to Q7).
//!
//! The formula vectors are from the Web Audio API Editor's Draft of 6 November 2026 (opened
//! Nov 11, 2026): "Azimuth and elevation", "PannerNode equal-power panning" and
//! `DistanceModelType`.

use engine_audio::{
    DistanceModel, Emitter, Gain, LOWPASS_OPEN, Listener, PlaneY, SpatialSettings, azimuth,
    distance_gain, pan_gains, plane_point, spatialize,
};
use engine_core::vec::Vec2;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn near(a: f32, b: f32, tolerance: f32) -> bool {
    (a - b).abs() <= tolerance
}

/// The spec's default listener: at the origin, facing -z, with +y up, so +x is its right.
fn listener() -> Listener {
    Listener::default()
}

fn settings() -> SpatialSettings {
    SpatialSettings::default()
}

fn at(position: [f32; 3]) -> Emitter {
    Emitter::at(position)
}

// ---- Azimuth ----

#[test]
fn the_default_listener_is_the_specs() {
    let l = listener();
    assert_eq!(l.position, [0.0, 0.0, 0.0]);
    assert_eq!(l.forward, [0.0, 0.0, -1.0]);
    assert_eq!(l.up, [0.0, 1.0, 0.0]);
}

#[test]
fn azimuth_follows_the_specs_algorithm() {
    let l = listener();
    let cases = [
        ([0.0, 0.0, -1.0], 0.0),    // ahead
        ([1.0, 0.0, 0.0], 90.0),    // right
        ([-1.0, 0.0, 0.0], -90.0),  // left
        ([1.0, 0.0, -1.0], 45.0),   // ahead and right
        ([-1.0, 0.0, -1.0], -45.0), // ahead and left
        ([1.0, 0.0, 1.0], 135.0),   // behind and right
        ([-1.0, 0.0, 1.0], -135.0), // behind and left
        ([0.0, 0.0, 1.0], -180.0),  // straight behind
        ([5.0, 0.0, 0.0], 90.0),    // distance doesn't matter
        ([1.0, 7.0, 0.0], 90.0),    // nor does height
        ([2.0, -3.0, -2.0], 45.0),
    ];
    for (position, expected) in cases {
        let got = azimuth(&l, position);
        // Straight behind may come out as 180 or -180: compare round the circle.
        let apart = ((got - expected + 540.0) % 360.0 - 180.0).abs();
        assert!(apart <= 1e-3, "{position:?}: {got} vs {expected}");
    }
}

#[test]
fn azimuth_is_relative_to_where_the_listener_is_and_faces() {
    // At (10, 0, 10), facing +x: its right is +z.
    let l = Listener::new([10.0, 0.0, 10.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    assert!(near(azimuth(&l, [20.0, 0.0, 10.0]), 0.0, 1e-3));
    assert!(near(azimuth(&l, [10.0, 0.0, 20.0]), 90.0, 1e-3));
    assert!(near(azimuth(&l, [10.0, 0.0, 0.0]), -90.0, 1e-3));
    // The vectors needn't be unit length.
    let long = Listener::new([10.0, 0.0, 10.0], [8.0, 0.0, 0.0], [0.0, 3.0, 0.0]);
    assert!(near(azimuth(&long, [10.0, 0.0, 20.0]), 90.0, 1e-3));
}

#[test]
fn degenerate_geometry_reads_as_straight_ahead() {
    let l = listener();
    assert_eq!(
        azimuth(&l, [0.0, 0.0, 0.0]),
        0.0,
        "the source is at the listener"
    );
    assert_eq!(azimuth(&l, [0.0, 4.0, 0.0]), 0.0, "straight overhead");
    let flat = Listener::new([0.0; 3], [0.0, 1.0, 0.0], [0.0, 2.0, 0.0]);
    assert_eq!(
        azimuth(&flat, [1.0, 0.0, 0.0]),
        0.0,
        "forward and up are in line"
    );
    assert_eq!(azimuth(&l, [f32::NAN, 0.0, 0.0]), 0.0);
}

// ---- Panning ----

#[test]
fn a_source_at_90_degrees_is_fully_left_or_right() {
    let right = spatialize(&listener(), &at([3.0, 0.0, 0.0]), &settings());
    assert_eq!(right.pan, 1.0);
    assert_eq!(pan_gains(right.pan).0, 0.0, "nothing on the left");
    let left = spatialize(&listener(), &at([-3.0, 0.0, 0.0]), &settings());
    assert_eq!(left.pan, -1.0);
    assert_eq!(pan_gains(left.pan).1, 0.0, "nothing on the right");
    let ahead = spatialize(&listener(), &at([0.0, 0.0, -3.0]), &settings());
    assert!(near(ahead.pan, 0.0, 1e-6));
}

#[test]
fn pan_is_the_specs_x_and_folds_behind_into_front() {
    // x = (azimuth + 90) / 180 for a mono source, which is this crate's (pan + 1) / 2.
    let pan = |position| spatialize(&listener(), &at(position), &settings()).pan;
    assert!(near(pan([1.0, 0.0, -1.0]), 0.5, 1e-5), "45 degrees");
    assert!(near(pan([-1.0, 0.0, -1.0]), -0.5, 1e-5));
    // "azimuth > 90 -> 180 - azimuth": 135 degrees pans like 45.
    assert!(near(pan([1.0, 0.0, 1.0]), 0.5, 1e-5));
    assert!(near(pan([-1.0, 0.0, 1.0]), -0.5, 1e-5));
    assert!(
        near(pan([0.0, 0.0, 1.0]), 0.0, 1e-5),
        "straight behind is the centre"
    );
}

#[test]
fn pan_strength_scales_the_pan() {
    let mut s = settings();
    s.pan_strength = 0.5;
    assert_eq!(spatialize(&listener(), &at([3.0, 0.0, 0.0]), &s).pan, 0.5);
    s.pan_strength = 0.0;
    assert_eq!(spatialize(&listener(), &at([3.0, 0.0, 0.0]), &s).pan, 0.0);
    s.pan_strength = 7.0;
    assert_eq!(
        spatialize(&listener(), &at([3.0, 0.0, 0.0]), &s).pan,
        1.0,
        "clamped"
    );
}

// ---- Distance ----

fn model(model: DistanceModel, reference: f32, max: f32, rolloff: f32) -> SpatialSettings {
    SpatialSettings {
        model,
        ref_distance: reference,
        max_distance: max,
        rolloff,
        ..settings()
    }
}

#[test]
fn the_defaults_are_the_specs_inverse_model() {
    let s = settings();
    assert_eq!(s.model, DistanceModel::Inverse);
    assert_eq!((s.ref_distance, s.rolloff), (1.0, 1.0));
    assert_eq!(s.max_distance, 10_000.0);
    assert_eq!(s.cutoff, None);
    assert_eq!(s.pan_strength, 1.0);
    assert_eq!(s.distance_lowpass_hz, None);
}

#[test]
fn the_inverse_model_is_the_specs() {
    // ref / (ref + f (max(d, ref) - ref))
    let s = settings();
    for (d, expected) in [
        (0.0, 1.0),
        (0.5, 1.0),
        (1.0, 1.0),
        (2.0, 0.5),
        (10.0, 0.1),
        (100.0, 0.01),
    ] {
        assert!(near(distance_gain(&s, d), expected, 1e-6), "d {d}");
    }
    let s = model(DistanceModel::Inverse, 2.0, 10_000.0, 0.5);
    assert!(near(distance_gain(&s, 6.0), 0.5, 1e-6), "2 / (2 + 0.5 * 4)");
    // "If d_ref = 0, the value of the inverse model is taken to be 0."
    let s = model(DistanceModel::Inverse, 0.0, 10_000.0, 1.0);
    assert_eq!(distance_gain(&s, 3.0), 0.0);
}

#[test]
fn the_linear_model_is_the_specs() {
    // 1 - f (clamp(d, ref', max') - ref') / (max' - ref')
    let s = model(DistanceModel::Linear, 1.0, 11.0, 1.0);
    for (d, expected) in [(0.0, 1.0), (1.0, 1.0), (6.0, 0.5), (11.0, 0.0), (50.0, 0.0)] {
        assert!(near(distance_gain(&s, d), expected, 1e-6), "d {d}");
    }
    let half = model(DistanceModel::Linear, 1.0, 11.0, 0.5);
    assert!(near(distance_gain(&half, 11.0), 0.5, 1e-6));
    // ref' is the smaller of the two and max' the larger.
    let swapped = model(DistanceModel::Linear, 11.0, 1.0, 1.0);
    assert!(near(distance_gain(&swapped, 6.0), 0.5, 1e-6));
    // "In the case where ref' = max', the value of the linear model is taken to be 1 - f."
    let same = model(DistanceModel::Linear, 4.0, 4.0, 0.25);
    assert!(near(distance_gain(&same, 9.0), 0.75, 1e-6));
}

#[test]
fn the_exponential_model_is_the_specs() {
    // (max(d, ref) / ref)^-f
    let s = model(DistanceModel::Exponential, 1.0, 10_000.0, 2.0);
    for (d, expected) in [(0.5, 1.0), (1.0, 1.0), (2.0, 0.25), (10.0, 0.01)] {
        assert!(near(distance_gain(&s, d), expected, 1e-6), "d {d}");
    }
    let s = model(DistanceModel::Exponential, 0.0, 10_000.0, 1.0);
    assert_eq!(distance_gain(&s, 3.0), 0.0, "ref 0 is taken to be 0");
}

#[test]
fn a_custom_curve_is_read_between_its_points() {
    let curve = DistanceModel::Custom(vec![(2.0, 1.0), (4.0, 0.5), (10.0, 0.0)]);
    let s = model(curve, 1.0, 10_000.0, 1.0);
    for (d, expected) in [
        (0.0, 1.0),
        (2.0, 1.0),
        (3.0, 0.75),
        (4.0, 0.5),
        (7.0, 0.25),
        (10.0, 0.0),
        (99.0, 0.0),
    ] {
        assert!(near(distance_gain(&s, d), expected, 1e-6), "d {d}");
    }
    let empty = model(DistanceModel::Custom(Vec::new()), 1.0, 10.0, 1.0);
    assert_eq!(distance_gain(&empty, 5.0), 1.0, "no points: no change");
}

#[test]
fn distance_past_the_audible_range_ramps_out() {
    let mut s = model(DistanceModel::Inverse, 1.0, 10.0, 1.0);
    assert!(
        near(distance_gain(&s, 100.0), 0.01, 1e-6),
        "no cut-off: inverse never ends"
    );
    s.cutoff = Some(5.0);
    assert!(
        near(distance_gain(&s, 10.0), 0.1, 1e-6),
        "untouched up to the max"
    );
    assert!(
        near(distance_gain(&s, 12.5), 0.5 / 12.5, 1e-6),
        "halfway out"
    );
    assert_eq!(distance_gain(&s, 15.0), 0.0);
    assert_eq!(distance_gain(&s, 100.0), 0.0);
    // No width: silent just past the max (the voice's own gain ramp makes that click-free).
    s.cutoff = Some(0.0);
    assert!(near(distance_gain(&s, 10.0), 0.1, 1e-6));
    assert_eq!(distance_gain(&s, 10.001), 0.0);
}

#[test]
fn distance_scales_the_gain_of_a_placed_source() {
    let s = settings();
    assert!(near(
        spatialize(&listener(), &at([0.0, 0.0, -4.0]), &s).gain,
        0.25,
        1e-6
    ));
    assert!(near(
        spatialize(&listener(), &at([3.0, 0.0, -4.0]), &s).gain,
        0.2,
        1e-6
    ));
    assert_eq!(spatialize(&listener(), &at([0.0, 0.0, 0.0]), &s).gain, 1.0);
}

// ---- The rear cue ----

#[test]
fn a_source_behind_is_quieter_and_darker_than_its_front_mirror() {
    let s = settings();
    let front = spatialize(&listener(), &at([0.0, 0.0, -2.0]), &s);
    let behind = spatialize(&listener(), &at([0.0, 0.0, 2.0]), &s);
    assert!(near(front.gain, 0.5, 1e-6));
    assert_eq!(
        front.lowpass_hz, LOWPASS_OPEN,
        "nothing in front is filtered"
    );
    assert!(near(behind.gain, 0.5 * s.rear_gain.as_linear(), 1e-6));
    assert!(near(behind.lowpass_hz, s.rear_lowpass_hz, 0.5));
    assert!(behind.gain < front.gain && behind.lowpass_hz < front.lowpass_hz);

    // The cue grows from the side to straight behind: at 135 degrees it is halfway, in dB
    // and in octaves.
    let side = spatialize(&listener(), &at([2.0, 0.0, 0.0]), &s);
    assert!(near(side.gain, 0.5, 1e-6));
    assert_eq!(side.lowpass_hz, LOWPASS_OPEN);
    let diagonal = spatialize(&listener(), &at([1.0, 0.0, 1.0]), &s);
    let distance = distance_gain(&s, std::f32::consts::SQRT_2);
    let half_cue = Gain::db(s.rear_gain.as_db() / 2.0).as_linear();
    assert!(near(diagonal.gain, distance * half_cue, 1e-5));
    let half_way = (LOWPASS_OPEN * s.rear_lowpass_hz).sqrt();
    assert!(near(diagonal.lowpass_hz, half_way, 1.0));
}

#[test]
fn the_rear_cue_can_be_turned_off() {
    let mut s = settings();
    s.rear_gain = Gain::UNITY;
    s.rear_lowpass_hz = LOWPASS_OPEN;
    let front = spatialize(&listener(), &at([0.0, 0.0, -2.0]), &s);
    let behind = spatialize(&listener(), &at([0.0, 0.0, 2.0]), &s);
    assert_eq!(
        (behind.gain, behind.lowpass_hz),
        (front.gain, front.lowpass_hz)
    );
}

// ---- Occlusion and the distance low-pass ----

#[test]
fn occlusion_lowers_and_darkens_by_the_amount_the_game_sets() {
    let s = settings();
    let open = spatialize(&listener(), &at([0.0, 0.0, -1.0]), &s);
    assert_eq!((open.gain, open.lowpass_hz), (1.0, LOWPASS_OPEN));
    let full = spatialize(&listener(), &at([0.0, 0.0, -1.0]).occluded(1.0), &s);
    assert!(near(full.gain, s.occlusion_gain.as_linear(), 1e-6));
    assert!(near(full.lowpass_hz, s.occlusion_lowpass_hz, 0.5));
    let half = spatialize(&listener(), &at([0.0, 0.0, -1.0]).occluded(0.5), &s);
    assert!(near(
        half.gain,
        Gain::db(s.occlusion_gain.as_db() / 2.0).as_linear(),
        1e-5
    ));
    assert!(near(
        half.lowpass_hz,
        (LOWPASS_OPEN * s.occlusion_lowpass_hz).sqrt(),
        1.0
    ));
    // The amount is clamped to [0, 1]; NaN is none.
    let over = spatialize(&listener(), &at([0.0, 0.0, -1.0]).occluded(9.0), &s);
    assert_eq!((over.gain, over.lowpass_hz), (full.gain, full.lowpass_hz));
    let nan = spatialize(&listener(), &at([0.0, 0.0, -1.0]).occluded(f32::NAN), &s);
    assert_eq!((nan.gain, nan.lowpass_hz), (1.0, LOWPASS_OPEN));
}

#[test]
fn the_distance_low_pass_closes_from_the_reference_to_the_max() {
    let mut s = model(DistanceModel::Linear, 1.0, 11.0, 0.0);
    s.distance_lowpass_hz = Some(5000.0);
    let hz = |d: f32| spatialize(&listener(), &at([0.0, 0.0, -d]), &s).lowpass_hz;
    assert_eq!(hz(0.5), LOWPASS_OPEN);
    assert_eq!(hz(1.0), LOWPASS_OPEN);
    assert!(
        near(hz(6.0), 10_000.0, 1.0),
        "halfway, in octaves: {}",
        hz(6.0)
    );
    assert!(near(hz(11.0), 5000.0, 0.5));
    assert!(near(hz(40.0), 5000.0, 0.5));
}

#[test]
fn the_darkest_cue_sets_the_low_pass_and_the_gains_multiply() {
    let mut s = settings();
    s.distance_lowpass_hz = Some(9000.0);
    s.max_distance = 3.0;
    // Behind, fully occluded, at the max distance.
    let all = spatialize(&listener(), &at([0.0, 0.0, 3.0]).occluded(1.0), &s);
    let lowest = s.occlusion_lowpass_hz.min(s.rear_lowpass_hz).min(9000.0);
    assert!(near(all.lowpass_hz, lowest, 0.5));
    let expected = (1.0 / 3.0) * s.rear_gain.as_linear() * s.occlusion_gain.as_linear();
    assert!(near(all.gain, expected, 1e-6));
}

// ---- The plane helper ----

#[test]
fn a_listener_on_the_m8_plane_hears_by_its_facing() {
    // A plane drawn with +x to the right and +y away (up the page).
    let up = PlaneY::Up;
    let l = Listener::on_plane(Vec2::new(10.0, 5.0), Vec2::new(0.0, 1.0), up);
    let az = |x: f64, y: f64| azimuth(&l, plane_point(Vec2::new(x, y), up));
    assert!(near(az(10.0, 9.0), 0.0, 1e-3), "ahead");
    assert!(near(az(11.0, 5.0), 90.0, 1e-3), "to its right");
    assert!(near(az(9.0, 5.0), -90.0, 1e-3), "to its left");
    assert!(near(az(10.0, 1.0).abs(), 180.0, 1e-3), "behind");
    // Turned to face +x, what was ahead is on its left.
    let turned = Listener::on_plane(Vec2::new(10.0, 5.0), Vec2::new(1.0, 0.0), up);
    assert!(near(
        azimuth(&turned, plane_point(Vec2::new(10.0, 9.0), up)),
        -90.0,
        1e-3
    ));
    assert!(near(
        azimuth(&turned, plane_point(Vec2::new(10.0, 1.0), up)),
        90.0,
        1e-3
    ));
}

#[test]
fn a_plane_with_y_down_keeps_right_on_the_right() {
    // Screen-style axes: +x right, +y down. Facing up the screen (-y), +x is still its right.
    let down = PlaneY::Down;
    let l = Listener::on_plane(Vec2::new(0.0, 0.0), Vec2::new(0.0, -1.0), down);
    let az = |x: f64, y: f64| azimuth(&l, plane_point(Vec2::new(x, y), down));
    assert!(near(az(0.0, -3.0), 0.0, 1e-3), "ahead");
    assert!(near(az(3.0, 0.0), 90.0, 1e-3), "to its right");
    assert!(near(az(-3.0, 0.0), -90.0, 1e-3));
}

// ---- Bad values ----

#[test]
fn values_that_are_not_finite_give_silence_not_nan() {
    let s = settings();
    for position in [[f32::NAN, 0.0, 0.0], [f32::INFINITY, 0.0, 0.0]] {
        let out = spatialize(&listener(), &at(position), &s);
        assert_eq!(
            (out.gain, out.pan, out.lowpass_hz),
            (0.0, 0.0, LOWPASS_OPEN)
        );
    }
    let broken = Listener::new([f32::NAN; 3], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]);
    let out = spatialize(&broken, &at([1.0, 0.0, 0.0]), &s);
    assert_eq!((out.gain, out.pan), (0.0, 0.0));
    assert_eq!(distance_gain(&s, f32::NAN), 0.0);
    assert_eq!(distance_gain(&s, -4.0), 1.0, "a negative distance is 0");
}
