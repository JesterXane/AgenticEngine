//! The sample game drawn in headless Chrome (`engine_testkit::pixels::browser_gpu`: SwiftShader's
//! WebGL2, or the machine's GPU through WebGPU), with exact pixel goldens at each checkpoint (the native ones are in `tests/drawn_gpu.rs`).
//! WebGPU goldens: recorded on Nov 1, 2026 on the pinned GPU (`intel`, `xe-lpg`;
//! `engine_testkit::pixels::WEBGPU_PIN`) in Chrome for Testing 156.0.8078.80.

#![cfg(target_arch = "wasm32")]

mod common;

use common::{CHECKPOINTS, check_drawn, draw};
use engine_render::gpu::read_rgba;
use engine_testkit::pixels::{Rasterizer, assert_pixels, browser_gpu};
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

wasm_bindgen_test_configure!(run_in_browser);

/// (rasterizer, steps, hash); step 10_030 is step 30 at alpha 0.5. SwiftShader's recorded on
/// Oct 31, 2026 in Chrome for Testing 156.0.8078.80.
const GOLDENS: [(Rasterizer, usize, u64); 14] = [
    (Rasterizer::SwiftShader, 1, 0xbdfb5ec5f4b6f553),
    (Rasterizer::SwiftShader, 30, 0x675496229361fd28),
    (Rasterizer::SwiftShader, 57, 0xafc8aba6d20a5172),
    (Rasterizer::SwiftShader, 115, 0xd5c20c6d18effb82),
    (Rasterizer::SwiftShader, 180, 0x7b9f55c49c9b330c),
    (Rasterizer::SwiftShader, 415, 0x805fd57dbbcc50fc),
    (Rasterizer::SwiftShader, 10_030, 0xc2496664d31802b8),
    (Rasterizer::WebGpu, 1, 0x680f732a823f2ead),
    (Rasterizer::WebGpu, 30, 0x082e88b86a21f67e),
    (Rasterizer::WebGpu, 57, 0x7ec254b7514e9b06),
    (Rasterizer::WebGpu, 115, 0x1465c1260b54f4b7),
    (Rasterizer::WebGpu, 180, 0x0f3d7c5b49b121ea),
    (Rasterizer::WebGpu, 415, 0x3ab782609faf7629),
    (Rasterizer::WebGpu, 10030, 0xf38da95f39cebf46),
];

#[wasm_bindgen_test]
async fn every_checkpoint_matches_its_golden() {
    let (gpu, r) = browser_gpu().await.unwrap();
    let shots = CHECKPOINTS
        .iter()
        .map(|&s| (s, s, 1.0))
        .chain([(10_030, 30, 0.5)]);
    for (name, steps, alpha) in shots {
        let target = draw(&gpu, steps, alpha);
        let rgba = read_rgba(&gpu, &target).await.unwrap();
        check_drawn(steps, &rgba).unwrap();
        let golden: Vec<_> = GOLDENS
            .iter()
            .filter(|g| g.1 == name)
            .map(|g| (g.0, g.2))
            .collect();
        assert_pixels(&format!("sample-{name}"), r, target.size, &rgba, &golden);
    }
}
