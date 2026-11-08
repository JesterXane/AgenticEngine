//! Phase 3b's gate on the pinned native rasterizers (WARP, lavapipe): the diorama and the
//! feature grid at 1920×1080 with exact pixel goldens, after sanity checks. The SwiftShader
//! goldens are in `tests/look_browser.rs`.

#![cfg(not(target_arch = "wasm32"))]

mod common;

use engine_render::color::Color;
use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::packed::PageFormat;
use engine_render::renderer::Renderer;
use engine_render::scene::View;
use engine_testkit::pixels::{Rasterizer, assert_pixels, block_on, check_pixels, gpu};
use look_test::{GOLDEN_TIME, SIZE, VIEWPORT, camera_x, diorama, diorama_groups};

/// The native rasterizers this run draws on: both, or the one `cargo xtask test` names
/// (`DECISIONS.md`, "Test speed").
fn native() -> Vec<Rasterizer> {
    engine_testkit::pixels::native_rasterizers()
}

/// Recorded on Nov 1, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe.
const DIORAMA_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x23d529a674eef312),
    (Rasterizer::Lavapipe, 0x6eb723486d5856c2),
];
const GRID_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x833fa79823510d51),
    (Rasterizer::Lavapipe, 0x479da8e6c81302b4),
];

fn renderer(gpu: &Gpu) -> Renderer {
    let mut renderer = Renderer::with_samples(gpu, 4).unwrap();
    look_test::load(gpu, &mut renderer).unwrap();
    renderer
}

/// The diorama at the golden moment, panning, or with the camera held still there.
fn draw_diorama(gpu: &Gpu, renderer: &mut Renderer, still: bool) -> Vec<u8> {
    renderer.set_groups(diorama_groups()).unwrap();
    let target = Target::new(gpu, SIZE);
    let mut scene = diorama(GOLDEN_TIME);
    if still {
        scene.teleport_view(View {
            center: (camera_x(GOLDEN_TIME), 0.0),
            zoom: 1.0,
        });
    }
    renderer.render(
        gpu,
        &scene.frame(1.0, VIEWPORT),
        VIEWPORT,
        &target,
        Color::BLACK,
    );
    block_on(read_rgba(gpu, &target)).unwrap()
}

/// Fails with the image written for review.
fn checked(test: &str, r: Rasterizer, rgba: &[u8], check: Result<(), String>) {
    if let Err(e) = check {
        let written = check_pixels(test, r, SIZE, rgba, &[]).unwrap_err();
        panic!("{r:?}: {e} ({written})");
    }
}

#[test]
fn the_diorama_matches_its_golden_on_warp_and_lavapipe() {
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = renderer(&gpu);
        let rgba = draw_diorama(&gpu, &mut renderer, false);
        checked(
            "look-diorama",
            r,
            &rgba,
            common::check_diorama(&rgba, GOLDEN_TIME),
        );
        let still = draw_diorama(&gpu, &mut renderer, true);
        let blur = renderer.motion_blur_supported();
        checked(
            "look-diorama",
            r,
            &rgba,
            common::check_motion(&rgba, &still, blur),
        );
        assert_pixels("look-diorama", r, SIZE, &rgba, &DIORAMA_GOLDENS);
    }
}

#[test]
fn the_grid_matches_its_golden_on_warp_and_lavapipe() {
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = renderer(&gpu);
        let target = Target::new(&gpu, SIZE);
        look_test::grid::render(&gpu, &mut renderer, &target, GOLDEN_TIME).unwrap();
        let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
        let compressed = PageFormat::choose(gpu.device.features(), false) != PageFormat::Png;
        let blur = renderer.motion_blur_supported();
        checked(
            "look-grid",
            r,
            &rgba,
            common::check_grid(&rgba, blur, compressed),
        );
        assert_pixels("look-grid", r, SIZE, &rgba, &GRID_GOLDENS);
    }
}
