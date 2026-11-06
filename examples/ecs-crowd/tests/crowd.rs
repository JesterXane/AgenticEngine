//! The crowd's simulation, headless: it repeats, its bands follow the camera, its rates hold, and a
//! seeded conflict is caught.

use ecs_crowd::{BAND_NAMES, Crowd, CrowdConfig, DECLARED_HZ, seeded_conflict};
use engine_ecs::lod::Band;
use engine_ecs::world::Threads;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn crowd(rows: u32, threads: u32, deterministic: bool) -> Crowd {
    Crowd::new(CrowdConfig {
        rows,
        threads: Threads::Exactly(threads),
        deterministic,
        ..CrowdConfig::default()
    })
}

fn run(crowd: &mut Crowd, steps: u32) {
    for _ in 0..steps {
        crowd.step();
    }
}

#[test]
fn the_same_seed_reaches_the_same_hash_twice() {
    let mut one = crowd(4_000, 1, true);
    let mut two = crowd(4_000, 1, true);
    run(&mut one, 120);
    run(&mut two, 120);
    assert_eq!(one.hash(), two.hash());
    assert_ne!(one.hash(), crowd(4_000, 1, true).hash(), "it moved");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn one_hash_on_any_thread_count_with_the_flag_on_or_off() {
    for deterministic in [true, false] {
        let mut hashes = Vec::new();
        for threads in [1, 2, 4, 8, 16] {
            let mut crowd = crowd(4_000, threads, deterministic);
            run(&mut crowd, 120);
            hashes.push(crowd.hash());
        }
        assert!(hashes.iter().all(|hash| *hash == hashes[0]), "{hashes:?}");
    }
}

#[test]
fn every_row_is_in_a_band_once_the_first_lod_pass_has_run() {
    let mut crowd = crowd(4_000, 1, true);
    run(&mut crowd, 2);
    let total: u32 = crowd.band_rows().iter().sum();
    assert_eq!(total, 4_000);
}

#[test]
fn high_rows_are_near_the_camera_and_bands_shift_as_it_moves() {
    let mut crowd = crowd(20_000, 1, true);
    run(&mut crowd, 2);
    let before = crowd.band_rows();
    let camera = crowd.camera();
    let limit = crowd.settings().limits[0] * (1.0 + crowd.settings().margin);
    crowd.frame();
    for dot in crowd.dots() {
        if dot.band == Band::High {
            let (dx, dy) = (dot.x - camera.x, dot.y - camera.y);
            // Important rows count as nearer, up to their importance.
            assert!(
                (dx * dx + dy * dy).sqrt() <= limit * 3.0 + 1.0,
                "a high row at ({}, {}), with the camera at ({}, {})",
                dot.x,
                dot.y,
                camera.x,
                camera.y
            );
        }
    }
    assert!(before[0] > 0, "{before:?}");
    run(&mut crowd, 300);
    let camera_after = crowd.camera();
    assert_ne!((camera.x, camera.y), (camera_after.x, camera_after.y));
    assert!(crowd.band_changes() > 0, "bands never shifted");
}

#[test]
fn maximum_counts_hold() {
    let mut crowd = crowd(60_000, 1, true);
    run(&mut crowd, 62);
    let rows = crowd.band_rows();
    let most = crowd.settings().max_counts;
    assert!(rows[0] <= most[0], "{rows:?}");
    assert!(rows[1] <= most[1], "{rows:?}");
}

#[test]
fn each_band_ticks_at_its_declared_rate() {
    let mut crowd = crowd(8_000, 1, true);
    // Long enough to settle, then whole windows.
    run(&mut crowd, 240);
    let measured = crowd.measured_hz();
    for (band, (found, declared)) in measured.iter().zip(DECLARED_HZ).enumerate() {
        if crowd.band_rows()[band] < 100 {
            continue;
        }
        let name = BAND_NAMES[band];
        assert!(
            (found - f64::from(declared)).abs() <= f64::from(declared).max(1.0) * 0.1,
            "{name}: declared {declared} Hz, measured {found:.1}"
        );
    }
    assert_eq!(measured[3], 0.0, "off never ticks");
}

#[test]
fn a_seeded_conflict_is_caught_naming_both_systems_and_the_data() {
    let message = seeded_conflict();
    for word in [
        "wander_again",
        "wander",
        "Velocity",
        ".after",
        ".ambiguous_with",
    ] {
        assert!(message.contains(word), "{word}: {message}");
    }
}

#[test]
fn the_schedule_uses_every_step_phase_and_describes_itself() {
    let crowd = crowd(1_000, 1, true);
    let plan = crowd.describe();
    for word in [
        "input",
        "pre-physics",
        "physics",
        "post-physics",
        "presentation",
        "wander",
        "20",
    ] {
        assert!(plan.contains(word), "{word}: {plan}");
    }
}

#[test]
fn profiling_is_on_and_reports_every_system() {
    let mut crowd = crowd(1_000, 1, true);
    run(&mut crowd, 3);
    crowd.frame();
    let profile = crowd.profile();
    assert!(profile.enabled);
    for name in ["wander", "integrate", "aim_lod", "walls", "gather_dots"] {
        assert!(
            profile.systems.iter().any(|s| s.name == name && s.runs > 0),
            "{name}: {profile}"
        );
    }
}

#[test]
fn only_whats_made_for_display_is_left_out_of_the_hash() {
    let crowd = crowd(1_000, 1, true);
    let lints = crowd.lints();
    assert_eq!(lints.len(), 2, "{lints:?}");
    assert!(lints.iter().any(|l| l.contains("Tally")), "{lints:?}");
    assert!(lints.iter().any(|l| l.contains("DotList")), "{lints:?}");
}

/// The result of the golden run. Changing it means the crowd's behavior changed: the commit message must
/// say what and why.
const GOLDEN: u64 = 11621398673923320589;

#[test]
fn the_golden_run_reaches_its_hash() {
    let mut crowd = crowd(4_000, 1, true);
    run(&mut crowd, 120);
    assert_eq!(crowd.hash(), GOLDEN);
}

/// What the web check reaches, with the same settings as `prepare_check` and `run_check`. `cargo xtask
/// web-crowd` prints the web builds' hash, which a demo document compares with this.
const WEB_CHECK_GOLDEN: u64 = 8587440122362830116;

#[test]
fn the_web_checks_run_reaches_its_hash_natively_too() {
    let mut crowd = Crowd::new(CrowdConfig {
        rows: 20_000,
        threads: Threads::PerCore,
        ..CrowdConfig::default()
    });
    run(&mut crowd, 120);
    assert_eq!(crowd.hash(), WEB_CHECK_GOLDEN);
}

// Native only: the lanes need a clock, which a web host gives it and Wasm's test runner doesn't.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn the_lanes_hold_every_system_that_ran_in_the_last_step_on_its_worker() {
    use ecs_crowd::draw::lane_boxes;
    let mut crowd = crowd(4_000, 1, true);
    run(&mut crowd, 17);
    let (boxes, span_ms) = lane_boxes(&crowd);
    // Eight step systems ran, with `update_bands` skipped on this step and counted out.
    assert_eq!(boxes.len(), 8, "{boxes:?}");
    assert!(span_ms > 0.0);
    for found in &boxes {
        assert_eq!(found.worker, 0);
        assert!(found.start >= 0.0 && found.start <= 1.0, "{found:?}");
        assert!(found.start + found.width <= 1.0 + 1e-9, "{found:?}");
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn the_lanes_use_more_than_one_worker_when_threads_are_there() {
    use ecs_crowd::draw::lane_boxes;
    // Heavy enough that its stages are worth sharing.
    let mut crowd = crowd(100_000, 4, true);
    let begun = std::time::Instant::now();
    loop {
        run(&mut crowd, 5);
        let (boxes, _) = lane_boxes(&crowd);
        if boxes.iter().any(|found| found.worker != 0) {
            assert!(boxes.iter().all(|found| found.worker < 4));
            return;
        }
        assert!(begun.elapsed().as_secs() < 60, "{boxes:?}");
    }
}

fn lane(worker: u32, start: f64, width: f64) -> ecs_crowd::draw::LaneBox {
    ecs_crowd::draw::LaneBox {
        worker,
        start,
        width,
        phase: engine_ecs::schedule::Phase::Physics,
    }
}

#[test]
fn a_short_system_keeps_a_box_wide_enough_to_see_and_nothing_covers_it() {
    use ecs_crowd::draw::{MIN_BOX, lane_rects};
    // The input system's real share, then a long one that starts right after it.
    let rects = lane_rects(&[lane(0, 0.0, 0.002), lane(0, 0.003, 0.3)], 22);
    assert!(rects[0].width >= MIN_BOX, "{rects:?}");
    assert!(rects[1].x >= rects[0].x + rects[0].width, "{rects:?}");
    assert!(rects[1].width >= 0.3 * ecs_crowd::draw::PANEL_WIDTH - 1e-9);
}

#[test]
fn boxes_stay_in_the_panel_and_in_order() {
    use ecs_crowd::draw::{PANEL_WIDTH, PANEL_X, lane_rects};
    let boxes = [
        lane(1, 0.5, 0.2),
        lane(1, 0.99, 0.0001),
        lane(1, 0.995, 0.0001),
        lane(2, 0.0, 1.0),
    ];
    let rects = lane_rects(&boxes, 4);
    for rect in &rects {
        assert!(rect.x >= PANEL_X - 1e-9, "{rects:?}");
        assert!(
            rect.x + rect.width <= PANEL_X + PANEL_WIDTH + 1e-9,
            "{rects:?}"
        );
    }
    // Pushed back from the end, the late ones still keep their order without overlapping.
    assert!(rects[1].x + rects[1].width <= rects[2].x, "{rects:?}");
    assert!(rects[0].x + rects[0].width <= rects[1].x, "{rects:?}");
}

#[test]
fn a_full_lane_shrinks_its_long_boxes_so_short_ones_still_show() {
    use ecs_crowd::draw::{MIN_BOX, PANEL_WIDTH, PANEL_X, lane_rects};
    // One thread: systems back to back across the whole span, with tiny ones at both ends, as the
    // single-thread web build's last step was.
    let boxes = [
        lane(0, 0.0, 0.0),
        lane(0, 0.0, 0.31),
        lane(0, 0.31, 0.25),
        lane(0, 0.56, 0.12),
        lane(0, 0.68, 0.0),
        lane(0, 0.68, 0.30),
        lane(0, 0.98, 0.0),
        lane(0, 0.99, 0.01),
    ];
    let rects = lane_rects(&boxes, 1);
    for (i, rect) in rects.iter().enumerate() {
        assert!(rect.width >= MIN_BOX - 1e-9, "{i}: {rects:?}");
        assert!(rect.x >= PANEL_X - 1e-9, "{i}: {rects:?}");
        assert!(
            rect.x + rect.width <= PANEL_X + PANEL_WIDTH + 1e-9,
            "{i}: {rects:?}"
        );
        if i > 0 {
            let before = rects[i - 1];
            assert!(before.x + before.width <= rect.x + 1e-9, "{i}: {rects:?}");
        }
    }
}

#[test]
fn a_lane_is_placed_by_its_worker_and_no_taller_than_the_cap() {
    use ecs_crowd::draw::{MOST_LANE_HEIGHT, lane_rects};
    let one = lane_rects(&[lane(0, 0.0, 1.0)], 1);
    assert!(one[0].height <= MOST_LANE_HEIGHT, "{one:?}");
    let many = lane_rects(&[lane(0, 0.0, 0.5), lane(3, 0.0, 0.5)], 22);
    assert!(many[1].y > many[0].y, "{many:?}");
    assert_eq!(many[0].height, many[1].height);
}

#[test]
fn the_lanes_caption_names_the_main_thread_and_each_phase() {
    let caption = ecs_crowd::draw::lanes_caption(12.25);
    assert!(
        caption.lines().all(|line| line.chars().count() <= 49),
        "{caption}"
    );
    for word in [
        "12.25 ms",
        "first start to last end",
        "main thread",
        "white input",
        "green pre-physics",
        "orange physics",
        "blue post-physics",
    ] {
        assert!(caption.contains(word), "{word}: {caption}");
    }
}

#[test]
fn the_band_changes_line_counts_changes_not_rows() {
    let mut crowd = crowd(2_000, 1, true);
    run(&mut crowd, 2);
    let text = ecs_crowd::draw::bands_text(&crowd);
    assert!(text.contains("band changes since start: "), "{text}");
    assert!(!text.contains("rows that changed"), "{text}");
}

#[test]
fn the_systems_time_says_its_summed() {
    let mut crowd = crowd(1_000, 1, true);
    run(&mut crowd, 2);
    let text = ecs_crowd::draw::hud_text(&crowd, 0.0);
    assert!(text.contains("systems' time summed, last step"), "{text}");
}

#[test]
fn the_dim_bands_swatches_match_their_dots_and_the_others_keep_their_color() {
    use ecs_crowd::draw::{band_color, dot_tint, swatch_color};
    for band in [Band::Low, Band::Off] {
        assert_eq!(swatch_color(band), dot_tint(band), "{band:?}");
    }
    for band in [Band::High, Band::Medium] {
        assert_eq!(swatch_color(band), band_color(band), "{band:?}");
    }
}

#[test]
fn the_heading_marks_run_ahead_of_the_camera_the_way_it_faces() {
    use ecs_crowd::draw::heading_points;
    for (facing_x, facing_y) in [(1.0, 0.0), (0.0, -1.0), (0.6, 0.8)] {
        let points = heading_points((100.0, 50.0), (facing_x, facing_y));
        assert!(points.len() >= 4, "{points:?}");
        let mut last = 0.0;
        for (x, y) in &points {
            let (dx, dy) = (x - 100.0, y - 50.0);
            let along = dx * facing_x + dy * facing_y;
            let across = dx * facing_y - dy * facing_x;
            assert!(along > last, "{points:?}");
            assert!(across.abs() < 1e-3, "{points:?}");
            last = along;
        }
    }
}

#[test]
fn the_key_gives_the_crowds_real_margin_and_update_rate() {
    let crowd = crowd(1_000, 1, true);
    let key = ecs_crowd::draw::key_text();
    let margin = format!("{:.0}%", crowd.settings().margin * 100.0);
    let rate = format!("{} times a second", ecs_crowd::LOD_HZ);
    assert!(key.contains(&margin), "{margin}: {key}");
    assert!(key.contains(&rate), "{rate}: {key}");
    assert!(key.lines().all(|line| line.chars().count() <= 49), "{key}");
    assert!(key.lines().count() <= 7, "{key}");
    for word in ["where it faces", "three times as important"] {
        assert!(key.contains(word), "{word}: {key}");
    }
}

#[test]
fn every_ring_mark_has_an_outline() {
    use ecs_crowd::draw::CrowdView;
    let mut crowd = crowd(1_000, 1, true);
    run(&mut crowd, 2);
    crowd.frame();
    let mut view = CrowdView::new();
    view.sync(&crowd);
    let marks = view.ring_marks();
    assert_eq!(marks.len(), 3 * 96, "{}", marks.len());
    for (outline, fill) in marks {
        assert!(outline > fill && fill >= 5.0, "{outline} {fill}");
    }
}

#[test]
fn a_game_told_to_stop_holds_at_that_step() {
    let mut game = ecs_crowd::host::CrowdGame::new(CrowdConfig {
        rows: 500,
        threads: Threads::Exactly(1),
        ..CrowdConfig::default()
    })
    .stopping_at(Some(5));
    for _ in 0..12 {
        game.advance();
    }
    assert_eq!(game.crowd().step_number(), 5);
}

#[test]
fn the_view_draws_a_dot_per_row_and_follows_a_smaller_crowd() {
    use ecs_crowd::draw::CrowdView;
    let mut crowd = crowd(3_000, 1, true);
    run(&mut crowd, 2);
    crowd.frame();
    let mut view = CrowdView::new();
    view.sync(&crowd);
    assert_eq!(view.visible_dots(), 3_000);
    assert!(view.panel_nodes() >= 32);
}
