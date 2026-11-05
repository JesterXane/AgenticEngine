//! Render scale: the quality factor in 1/16 steps, target sizes, and dynamic resolution
//! driven by measured frame cost.

use engine_render::scale::{DEFAULT_FLOOR, RenderScale};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn frames(scale: &mut RenderScale, n: usize, ms: f64) {
    for _ in 0..n {
        scale.observe(ms);
    }
}

#[test]
fn quality_is_kept_from_half_to_one_in_sixteenths() {
    assert_eq!(RenderScale::new(0.73).quality(), 0.75);
    assert_eq!(RenderScale::new(0.2).quality(), 0.5);
    // Native may supersample; the host keeps the web at 1 or under.
    assert_eq!(RenderScale::new(1.5).quality(), 1.5);
    assert_eq!(RenderScale::new(9.0).quality(), 2.0);
    assert_eq!(RenderScale::new(f64::NAN).quality(), 1.0);
    assert_eq!(
        RenderScale::new(0.75).factor(),
        0.75,
        "the factor starts at the quality"
    );
    assert_eq!(DEFAULT_FLOOR, 0.5);
}

#[test]
fn the_target_is_the_render_size_times_the_factor() {
    assert_eq!(
        RenderScale::new(0.75).target_size((1920, 1080)),
        (1440, 810)
    );
    assert_eq!(RenderScale::new(1.0).target_size((333, 7)), (333, 7));
    assert_eq!(
        RenderScale::new(0.5).target_size((1, 1)),
        (1, 1),
        "at least 1x1"
    );
}

#[test]
fn without_dynamic_resolution_frame_cost_changes_nothing() {
    let mut scale = RenderScale::new(1.0);
    frames(&mut scale, 300, 100.0);
    assert_eq!(scale.factor(), 1.0);
}

#[test]
fn thirty_slow_frames_drop_the_factor_by_a_tenth_rounded_down() {
    let mut scale = RenderScale::new(1.0).with_dynamic(16.0);
    frames(&mut scale, 29, 20.0);
    assert_eq!(scale.factor(), 1.0);
    scale.observe(20.0);
    assert_eq!(scale.factor(), 0.875, "0.9 rounds down to 14/16");
    // The history starts again after a change.
    frames(&mut scale, 29, 20.0);
    assert_eq!(scale.factor(), 0.875);
    scale.observe(20.0);
    assert_eq!(scale.factor(), 0.75, "0.7875 rounds down to 12/16");
}

#[test]
fn the_average_decides_not_single_spikes() {
    let mut scale = RenderScale::new(1.0).with_dynamic(16.0);
    // 15 frames at 30 and 15 at 2 average 16: over 95% of the budget.
    for _ in 0..15 {
        scale.observe(30.0);
        scale.observe(2.0);
    }
    assert_eq!(scale.factor(), 0.875);
    let mut steady = RenderScale::new(1.0).with_dynamic(16.0);
    for _ in 0..15 {
        steady.observe(25.0);
        steady.observe(4.0);
    }
    assert_eq!(steady.factor(), 1.0, "an average of 14.5 is under 95%");
}

#[test]
fn the_factor_stops_at_the_floor() {
    let mut scale = RenderScale::new(1.0).with_dynamic(16.0);
    frames(&mut scale, 30 * 20, 50.0);
    assert_eq!(scale.factor(), 0.5);
    let mut higher = RenderScale::new(1.0).with_dynamic(16.0);
    higher.set_floor(0.625);
    frames(&mut higher, 30 * 20, 50.0);
    assert_eq!(higher.factor(), 0.625);
}

#[test]
fn a_hundred_and_twenty_quick_frames_raise_it_a_sixteenth() {
    let mut scale = RenderScale::new(1.0).with_dynamic(16.0);
    frames(&mut scale, 60, 20.0);
    assert_eq!(scale.factor(), 0.75);
    frames(&mut scale, 119, 10.0);
    assert_eq!(scale.factor(), 0.75);
    scale.observe(10.0);
    assert_eq!(scale.factor(), 0.8125);
}

#[test]
fn between_75_and_95_percent_nothing_changes() {
    let mut scale = RenderScale::new(1.0).with_dynamic(16.0);
    frames(&mut scale, 60, 20.0);
    frames(&mut scale, 500, 14.0);
    assert_eq!(scale.factor(), 0.75);
}

#[test]
fn the_factor_never_rises_above_the_quality() {
    let mut scale = RenderScale::new(0.75).with_dynamic(16.0);
    frames(&mut scale, 500, 1.0);
    assert_eq!(scale.factor(), 0.75);
}

#[test]
fn bad_costs_are_ignored() {
    let mut scale = RenderScale::new(1.0).with_dynamic(16.0);
    frames(&mut scale, 100, f64::NAN);
    frames(&mut scale, 100, -5.0);
    assert_eq!(scale.factor(), 1.0);
    frames(&mut scale, 29, 20.0);
    assert_eq!(scale.factor(), 1.0, "only real costs count toward the 30");
}

#[test]
fn clamping_keeps_the_longer_side_at_most_4096_and_the_shape() {
    use engine_render::scale::{MAX_SIDE, clamp_side};
    assert_eq!(MAX_SIDE, 4096);
    assert_eq!(
        clamp_side((1920, 1080)),
        (1920, 1080),
        "small sizes unchanged"
    );
    assert_eq!(clamp_side((4096, 2304)), (4096, 2304));
    assert_eq!(clamp_side((7680, 4320)), (4096, 2304), "8K to 4096 wide");
    assert_eq!(clamp_side((5000, 5000)), (4096, 4096));
    assert_eq!(clamp_side((3000, 6000)), (2048, 4096), "the taller side");
    // Rounded down, never below a pixel.
    assert_eq!(clamp_side((5000, 1)), (4096, 1));
    assert_eq!(clamp_side((5000, 3)), (4096, 2));
}

#[test]
fn a_supersampled_target_is_bigger_than_the_output() {
    assert_eq!(
        RenderScale::new(1.5).target_size((1920, 1080)),
        (2880, 1620)
    );
}

#[test]
fn clamping_to_a_devices_own_limit_keeps_8k_whole() {
    use engine_render::scale::clamp_side_to;
    assert_eq!(clamp_side_to((7680, 4320), 16384), (7680, 4320));
    assert_eq!(clamp_side_to((7680, 4320), 3840), (3840, 2160));
}
