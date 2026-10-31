//! The sample game drawn (Phase 3a's gate), without a GPU: the render-sync system builds and
//! updates the scene from the simulation, and each checkpoint's frame, described by the
//! recording backend, matches a golden hash natively and as WebAssembly.

mod common;

use common::{CHECKPOINTS, sim_at};
use engine_core::state_hash::StateHasher;
use engine_render::scene::{Frame, View};
use engine_testkit::render::describe;
use sample_game::draw::{BANNER_OVER, BANNER_PAUSED, BANNER_WIN, LIVES_TEXT, SCORE_TEXT};
use sample_game::{Sim, VIEW};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn frame(sim: &Sim, alpha: f64) -> Frame {
    sim.state.render.scene.frame(alpha, VIEW)
}

fn lines(sim: &Sim) -> Vec<String> {
    describe(&frame(sim, 1.0))
}

fn count(lines: &[String], what: &str) -> usize {
    lines.iter().filter(|l| l.contains(what)).count()
}

fn has_text(lines: &[String], id: u32) -> bool {
    lines.iter().any(|l| l.contains(&format!("text {id} at")))
}

#[test]
fn the_first_step_draws_every_tile_entity_and_the_hud() {
    let sim = sim_at(1);
    let level = &sim.state.level;
    let solid = (0..level.height as i64)
        .flat_map(|y| (0..level.width as i64).map(move |x| (x, y)))
        .filter(|&(x, y)| level.solid(x, y))
        .count();
    let lines = lines(&sim);
    // Tiles and the two exit tiles in the world pass.
    assert_eq!(count(&lines, "sprite texture"), solid + 2, "{lines:#?}");
    // The player, 5 sparks and 2 enemies.
    assert_eq!(count(&lines, "world layer 3: mesh"), 1);
    assert_eq!(count(&lines, "world layer 1: mesh"), 5);
    assert_eq!(count(&lines, "world layer 2: mesh"), 2);
    assert!(has_text(&lines, SCORE_TEXT), "sparks 0");
    assert!(has_text(&lines, LIVES_TEXT + 3), "lives 3");
    assert_eq!(count(&lines, "screen layer"), 2, "no banner during play");
}

#[test]
fn a_collected_spark_disappears_and_the_score_text_changes() {
    let before = lines(&sim_at(56));
    let after = lines(&sim_at(57));
    assert_eq!(count(&before, "world layer 1: mesh"), 5);
    assert_eq!(count(&after, "world layer 1: mesh"), 4);
    assert!(has_text(&before, SCORE_TEXT) && has_text(&after, SCORE_TEXT + 1));
}

#[test]
fn banners_show_for_pause_and_win() {
    assert!(has_text(&lines(&sim_at(115)), BANNER_PAUSED));
    assert!(
        !has_text(&lines(&sim_at(140)), BANNER_PAUSED),
        "gone after resuming"
    );
    assert!(has_text(&lines(&sim_at(415)), BANNER_WIN));
    assert!(!has_text(&lines(&sim_at(415)), BANNER_OVER));
}

#[test]
fn the_player_blinks_while_safe_after_a_hit() {
    // The hit lands on step 175; safety lasts a second of scaled time.
    let visible: Vec<bool> = (176..260)
        .map(|n| count(&lines(&sim_at(n)), "world layer 3: mesh") == 1)
        .collect();
    assert!(
        visible.contains(&false) && visible.contains(&true),
        "{visible:?}"
    );
    assert_eq!(
        count(&lines(&sim_at(300)), "world layer 3: mesh"),
        1,
        "steady again"
    );
    assert!(has_text(&lines(&sim_at(180)), LIVES_TEXT + 2));
}

#[test]
fn the_view_is_the_camera_and_moves_are_interpolated() {
    let sim = sim_at(30);
    let at_one = frame(&sim, 1.0);
    let expected = View::from_camera(&sim.state.camera);
    let probe = at_one.world.view.apply(expected.center);
    assert_eq!(
        probe,
        (VIEW.0 / 2.0, VIEW.1 / 2.0),
        "the camera's center is mid-view"
    );
    let half = describe(&frame(&sim, 0.5));
    assert_ne!(
        half,
        describe(&at_one),
        "alpha 0.5 is between the last two steps"
    );
}

#[test]
fn the_render_state_stays_out_of_the_simulation_hash() {
    use engine_core::state_hash::state_hash;
    let mut sim = sim_at(30);
    let before = state_hash(&sim);
    sim.state.render = Default::default();
    assert_eq!(state_hash(&sim), before);
}

fn describe_hash(lines: &[String]) -> u64 {
    let mut hasher = StateHasher::new();
    for line in lines {
        hasher.write_bytes(line.as_bytes());
        hasher.write_bytes(b"\n");
    }
    hasher.finish()
}

/// Recorded on Oct 31, 2026 natively; the WebAssembly build must match.
const DESCRIBE_GOLDENS: [(usize, u64); 7] = [
    (1, 0xeb2fc56434c5b7e2),
    (30, 0xd6bf91d7aad61d93),
    (57, 0xadfe46e0154d5497),
    (115, 0x52b829be9462d7fb),
    (180, 0xfdc8868833412967),
    (415, 0x0b196f8c3a1d4b07),
    (10_030, 0x56eb834cb407a181),
];

#[test]
fn each_checkpoints_frame_matches_its_described_golden() {
    let mut actual = Vec::new();
    for steps in CHECKPOINTS {
        actual.push((steps, describe_hash(&lines(&sim_at(steps)))));
    }
    let half = describe_hash(&describe(&frame(&sim_at(30), 0.5)));
    actual.push((10_030, half));
    assert_eq!(
        actual, DESCRIBE_GOLDENS,
        "steps 10_030 is step 30 at alpha 0.5"
    );
}
