//! Phase 3b's gate in headless Chrome (`engine_testkit::pixels::browser_gpu`: SwiftShader's
//! WebGL2, or the machine's GPU through WebGPU): the diorama and the feature grid
//! at 1920×1080 with exact pixel goldens, after the same sanity checks as natively
//! (`tests/look_gate.rs`). WebGL2 has no motion blur, so there the panning diorama matches the
//! still one; WebGPU blurs it.
//! WebGPU goldens: recorded on Nov 1, 2026 on the pinned GPU (`intel`, `xe-lpg`;
//! `engine_testkit::pixels::WEBGPU_PIN`) in Chrome for Testing 156.0.8078.80.

#![cfg(target_arch = "wasm32")]

mod common;

use engine_render::color::Color;
use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::packed::PageFormat;
use engine_render::renderer::Renderer;
use engine_render::scene::View;
use engine_testkit::pixels::{Rasterizer, assert_pixels, browser_gpu};
use look_test::{GOLDEN_TIME, SIZE, VIEWPORT, camera_x, diorama, diorama_groups};
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

wasm_bindgen_test_configure!(run_in_browser);

/// Recorded on Nov 1, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const DIORAMA_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0x4eedf66a0df51479),
    (Rasterizer::WebGpu, 0x832f8180a67467fc),
];
const GRID_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::WebGpu, 0x08916d8964785a3f),
    (Rasterizer::SwiftShader, 0xb49b958338600652),
];

fn renderer(gpu: &Gpu) -> Renderer {
    let mut renderer = Renderer::with_samples(gpu, 4).unwrap();
    look_test::load(gpu, &mut renderer).unwrap();
    renderer
}

async fn draw_diorama(gpu: &Gpu, renderer: &mut Renderer, still: bool) -> Vec<u8> {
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
    read_rgba(gpu, &target).await.unwrap()
}

#[wasm_bindgen_test]
async fn the_diorama_matches_its_golden() {
    let (gpu, r) = browser_gpu().await.unwrap();
    let mut renderer = renderer(&gpu);
    let rgba = draw_diorama(&gpu, &mut renderer, false).await;
    common::check_diorama(&rgba, GOLDEN_TIME).unwrap();
    let still = draw_diorama(&gpu, &mut renderer, true).await;
    let blur = renderer.motion_blur_supported();
    common::check_motion(&rgba, &still, blur).unwrap();
    assert_pixels("look-diorama", r, SIZE, &rgba, &DIORAMA_GOLDENS);
}

#[wasm_bindgen_test]
async fn the_grid_matches_its_golden() {
    let (gpu, r) = browser_gpu().await.unwrap();
    let mut renderer = renderer(&gpu);
    let target = Target::new(&gpu, SIZE);
    look_test::grid::render(&gpu, &mut renderer, &target, GOLDEN_TIME).unwrap();
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    let compressed = PageFormat::choose(gpu.device.features(), false) != PageFormat::Png;
    let blur = renderer.motion_blur_supported();
    common::check_grid(&rgba, blur, compressed).unwrap();
    assert_pixels("look-grid", r, SIZE, &rgba, &GRID_GOLDENS);
}
