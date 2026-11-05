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
