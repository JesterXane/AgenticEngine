//! Phase 3b's gate budgets (`DECISIONS.md`, "3b gate budgets"): the diorama's coverage report and
//! its measured pass cost at 1920×1080 in HDR, on WARP, with and without motion blur.

#![cfg(not(target_arch = "wasm32"))]

use engine_render::color::Color;
use engine_render::coverage::{CoverageReport, CoverageSettings, FrameCost};
use engine_render::gpu::Target;
use engine_render::motion::MotionBlur;
use engine_render::renderer::Renderer;
use engine_render::scene::Scene;
use engine_testkit::pixels::{Rasterizer, gpu};
use look_test::{GOLDEN_TIME, SIZE, VIEWPORT, diorama, diorama_groups};

const MIB: u64 = 1024 * 1024;

/// The diorama rendered at the golden moment on WARP with 4× MSAA, its coverage and its cost.
fn measure(scene: &Scene) -> (CoverageReport, FrameCost) {
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = Renderer::with_samples(&gpu, 4).unwrap();
    look_test::load(&gpu, &mut renderer).unwrap();
    renderer.set_groups(diorama_groups()).unwrap();
    assert!(renderer.hdr(), "the budgets are for HDR");
    let target = Target::new(&gpu, SIZE);
    let frame = scene.frame(1.0, VIEWPORT);
    renderer.render(&gpu, &frame, VIEWPORT, &target, Color::BLACK);
    let report = renderer.coverage(&frame, VIEWPORT, &CoverageSettings::DEFAULT);
    (report, renderer.last_frame_cost().unwrap().clone())
}

#[test]
fn the_diorama_keeps_within_its_coverage_budget() {
    let (report, _) = measure(&diorama(GOLDEN_TIME));
    let lines = report.lines().join("\n");
    assert!(report.mean_layers <= 2.75, "{lines}");
    assert!(report.peak <= 8, "{lines}");
    // Only the 2 known entries (`DECISIONS.md`, "3b gate budgets"), both panning into view: a
    // grass tuft and a ground tile off screen.
    let mut pruned: Vec<(i32, &str)> = report
        .prune
        .iter()
        .map(|&i| (report.items[i].layer, report.items[i].kind))
        .collect();
    pruned.sort();
    assert_eq!(pruned, [(-5, "sprite"), (0, "sprite")], "{lines}");
}

#[test]
fn the_diorama_keeps_within_its_pass_budgets() {
    let (_, cost) = measure(&diorama(GOLDEN_TIME));
    let lines = cost.lines().join("\n");
    assert!(cost.passes.len() <= 40, "{lines}");
    assert!(cost.pixels <= 90_000_000, "{lines}");
    assert!(cost.memory <= 490 * MIB, "{lines}");

    let mut still = diorama(GOLDEN_TIME);
    still.teleport_motion_blur(MotionBlur::OFF).unwrap();
    let (_, cost) = measure(&still);
    let lines = cost.lines().join("\n");
    assert!(cost.passes.len() <= 30, "without motion blur: {lines}");
    assert!(cost.pixels <= 62_000_000, "without motion blur: {lines}");
    assert!(cost.memory <= 375 * MIB, "without motion blur: {lines}");
}
