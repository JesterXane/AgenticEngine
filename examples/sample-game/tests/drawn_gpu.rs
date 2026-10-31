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
    (1, Rasterizer::Warp, 0x09923257344ecec2),
    (30, Rasterizer::Warp, 0x312edcac8c4eeadc),
    (57, Rasterizer::Warp, 0xf4c56bd0cb887932),
    (115, Rasterizer::Warp, 0xd71d49bb592a511d),
    (180, Rasterizer::Warp, 0x9cb2532d114ee940),
    (415, Rasterizer::Warp, 0xcdba024db0be5e68),
    (10_030, Rasterizer::Warp, 0xba9734e23773f74e),
    (1, Rasterizer::Lavapipe, 0x25988374044eba3f),
    (30, Rasterizer::Lavapipe, 0xd83edc4da43694c8),
    (57, Rasterizer::Lavapipe, 0xf12f9d87fd3ea9a3),
    (115, Rasterizer::Lavapipe, 0xd8b795b51b502873),
    (180, Rasterizer::Lavapipe, 0xeccc89efe0126db2),
    (415, Rasterizer::Lavapipe, 0x3bc0ca6e96c1a59d),
    (10_030, Rasterizer::Lavapipe, 0xb50af47395cb7962),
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
