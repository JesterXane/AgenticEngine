//! Track O step 5 on the GPU (`DECISIONS.md`, 2026-11-18, "Track O step 5, light-reactive
//! materials"): paper warming where lit, drawn as the CPU reference (`light::respond`) gives,
//! within 3 levels a channel, on each native rasterizer, in HDR and 8-bit. The browser's run is
//! in `tests/browser_look.rs`.

#![cfg(not(target_arch = "wasm32"))]

use engine_render::gpu::{Target, read_rgba};
use engine_testkit::pixels::{block_on, gpu};

// The shared scenes; this file uses only the light response's.
#[allow(dead_code)]
mod common;

#[test]
fn lit_paper_warms_as_the_reference_says() {
    for r in engine_testkit::pixels::native_rasterizers() {
        for hdr in [true, false] {
            let gpu = gpu(r).unwrap();
            let mut renderer = common::renderer(&gpu, 4);
            renderer.set_hdr(&gpu, hdr).unwrap();
            let target = Target::new(&gpu, common::LIT_SIZE);
            let stats = common::draw_response_scene(&gpu, &mut renderer, &target);
            assert_eq!(stats.skipped, 0, "{stats:?}");
            let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
            common::check_response_scene(&rgba).unwrap_or_else(|e| panic!("{r:?} hdr {hdr}: {e}"));
        }
    }
}
