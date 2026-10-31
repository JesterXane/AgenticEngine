//! The sample game drawn on SwiftShader's WebGL2 in headless Chrome, with exact pixel goldens
//! at each checkpoint (the native ones are in `tests/drawn_gpu.rs`).

#![cfg(target_arch = "wasm32")]

mod common;

use common::{CHECKPOINTS, check_drawn, draw};
use engine_render::gpu::read_rgba;
use engine_testkit::pixels::{Rasterizer, assert_pixels, gpu_swiftshader};
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

wasm_bindgen_test_configure!(run_in_browser);

/// (steps, hash); step 10_030 is step 30 at alpha 0.5. Recorded on Oct 31, 2026 from
/// SwiftShader in Chrome for Testing 156.0.8078.80.
const GOLDENS: [(usize, u64); 7] = [
    (1, 0xbdfb5ec5f4b6f553),
    (30, 0x675496229361fd28),
    (57, 0xafc8aba6d20a5172),
    (115, 0xd5c20c6d18effb82),
    (180, 0x7b9f55c49c9b330c),
    (415, 0x805fd57dbbcc50fc),
    (10_030, 0xc2496664d31802b8),
];

#[wasm_bindgen_test]
async fn every_checkpoint_matches_its_golden_on_swiftshader() {
    let gpu = gpu_swiftshader().await.unwrap();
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
            .filter(|g| g.0 == name)
            .map(|g| (Rasterizer::SwiftShader, g.1))
            .collect();
        assert_pixels(
            &format!("sample-{name}"),
            Rasterizer::SwiftShader,
            target.size,
            &rgba,
            &golden,
        );
    }
}
