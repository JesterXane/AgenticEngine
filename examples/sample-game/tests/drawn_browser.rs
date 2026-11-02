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
    (Rasterizer::SwiftShader, 1, 0xac81db35958e2942),
    (Rasterizer::SwiftShader, 30, 0xbf98ffc2441c734d),
    (Rasterizer::SwiftShader, 57, 0x93871e2482207929),
    (Rasterizer::SwiftShader, 115, 0x19996976a7b869dc),
    (Rasterizer::SwiftShader, 180, 0x837410a9aec608a5),
    (Rasterizer::SwiftShader, 415, 0xa1512daccd167f56),
    (Rasterizer::SwiftShader, 10_030, 0x264724ae39561ae1),
    (Rasterizer::WebGpu, 1, 0xa88366c3ff9cad6a),
    (Rasterizer::WebGpu, 30, 0x2729cfae3603fe43),
    (Rasterizer::WebGpu, 57, 0x225d516ab56b74e5),
    (Rasterizer::WebGpu, 115, 0x0df679c0b9e15e14),
    (Rasterizer::WebGpu, 180, 0x8b45e5e0415da645),
    (Rasterizer::WebGpu, 415, 0xbae640c47adbd435),
    (Rasterizer::WebGpu, 10030, 0x1ba5dd8121cb371f),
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
