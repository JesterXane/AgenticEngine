//! The sample game drawn on the pinned native rasterizers (WARP, lavapipe), with exact pixel
//! goldens at each checkpoint. The SwiftShader goldens are in `tests/drawn_browser.rs`.

#![cfg(not(target_arch = "wasm32"))]

mod common;

use common::{CHECKPOINTS, check_drawn, draw};
use engine_render::gpu::read_rgba;
use engine_testkit::pixels::{Rasterizer, assert_pixels, block_on, check_pixels, gpu};

/// (steps, rasterizer, hash); step 10_030 is step 30 at alpha 0.5. Recorded on Oct 31, 2026
/// from WARP 1.0.20 and Mesa 26.1.3 lavapipe.
const GOLDENS: [(usize, Rasterizer, u64); 14] = [
    (1, Rasterizer::Warp, 0xbdbf9305d21ee1c3),
    (30, Rasterizer::Warp, 0x6e5ac0aaa0232c0f),
    (57, Rasterizer::Warp, 0x0d7f30e030262ebc),
    (115, Rasterizer::Warp, 0xa0745ff8a7931aa5),
    (180, Rasterizer::Warp, 0xa587be8ee1e86b43),
    (415, Rasterizer::Warp, 0xd304aa42e3e657e8),
    (10_030, Rasterizer::Warp, 0x050d82bc73adbc92),
    (1, Rasterizer::Lavapipe, 0xcf07e5eed9193566),
    (30, Rasterizer::Lavapipe, 0x67fd37dd6925c712),
    (57, Rasterizer::Lavapipe, 0x8502c5e5dfd974d7),
    (115, Rasterizer::Lavapipe, 0xe8175292df5e59f4),
    (180, Rasterizer::Lavapipe, 0x51b1338811b36953),
    (415, Rasterizer::Lavapipe, 0x74fe293d17071f3d),
    (10_030, Rasterizer::Lavapipe, 0x2609c44c984309ce),
];

fn goldens(steps: usize) -> Vec<(Rasterizer, u64)> {
    GOLDENS
        .iter()
        .filter(|g| g.0 == steps)
        .map(|g| (g.1, g.2))
        .collect()
}

#[test]
fn every_checkpoint_matches_its_golden_on_warp_and_lavapipe() {
    for r in [Rasterizer::Warp, Rasterizer::Lavapipe] {
        let gpu = gpu(r).unwrap();
        let shots = CHECKPOINTS
            .iter()
            .map(|&s| (s, s, 1.0))
            .chain([(10_030, 30, 0.5)]);
        for (name, steps, alpha) in shots {
            let target = draw(&gpu, steps, alpha);
            let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
            let test = format!("sample-{name}");
            if let Err(e) = check_drawn(steps, &rgba) {
                let written = check_pixels(&test, r, target.size, &rgba, &[]).unwrap_err();
                panic!("{r:?}: {e} ({written})");
            }
            assert_pixels(&test, r, target.size, &rgba, &goldens(name));
        }
    }
}
