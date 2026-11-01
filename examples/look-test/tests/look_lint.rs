//! The scene lint on the 3b gate's scenes (`DECISIONS.md`, "3b-lint plan"): the diorama at the
//! golden moment and 8 moments across one camera cycle, its golden render's seams and
//! repetition, and every grid tile at the golden moment.

#![cfg(not(target_arch = "wasm32"))]

use engine_render::color::Color;
use engine_render::gpu::{Target, read_rgba};
use engine_render::lint::{Findings, LintSettings};
use engine_render::renderer::Renderer;
use engine_testkit::pixels::{Rasterizer, block_on, gpu};
use look_test::grid::{PANELS, TILE};
use look_test::lint_spec::{diorama_spec, grid_spec, lint_times};
use look_test::{GOLDEN_TIME, SIZE, VIEWPORT, diorama, diorama_groups};

fn renderer(gpu: &engine_render::gpu::Gpu) -> Renderer {
    let mut renderer = Renderer::with_samples(gpu, 4).unwrap();
    look_test::load(gpu, &mut renderer).unwrap();
    renderer
}

#[test]
fn the_diorama_passes_the_lint_over_its_motion() {
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = renderer(&gpu);
    renderer.set_groups(diorama_groups()).unwrap();
    let (spec, settings) = (diorama_spec(), LintSettings::DEFAULT);
    let mut findings = Findings::default();
    for time in lint_times() {
        let frame = diorama(time).frame(1.0, VIEWPORT);
        findings.extend(renderer.lint(&frame, VIEWPORT, &spec, &settings));
    }
    eprintln!("{findings}");
    assert!(findings.is_clean(), "{findings}");
}

#[test]
fn the_diorama_golden_render_has_no_seams_or_repetition() {
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = renderer(&gpu);
    renderer.set_groups(diorama_groups()).unwrap();
    let target = Target::new(&gpu, SIZE);
    let frame = diorama(GOLDEN_TIME).frame(1.0, VIEWPORT);
    renderer.render(&gpu, &frame, VIEWPORT, &target, Color::BLACK);
    let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
    let (spec, settings) = (diorama_spec(), LintSettings::DEFAULT);
    let findings = renderer.lint_pixels(&rgba, SIZE, &frame, VIEWPORT, &spec, &settings);
    eprintln!("{findings}");
    assert!(findings.is_clean(), "{findings}");
}

#[test]
fn every_grid_tile_passes_the_lint() {
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = renderer(&gpu);
    let logical = (TILE.0 as f64, TILE.1 as f64);
    let settings = LintSettings::DEFAULT;
    let (mut report, mut clean) = (Vec::new(), true);
    for panel in &PANELS {
        for on in [false, true] {
            let side = (panel.build)(on, GOLDEN_TIME);
            renderer.set_groups(side.groups).unwrap();
            let frame = side.scene.frame(1.0, logical);
            let spec = grid_spec(panel.name);
            let findings = renderer.lint(&frame, logical, &spec, &settings);
            clean &= findings.is_clean();
            if !findings.list.is_empty() {
                report.push(format!("{} ({}):\n{findings}", panel.name, on));
            }
        }
    }
    let report = report.join("\n");
    eprintln!("{report}");
    assert!(clean, "{report}");
}
