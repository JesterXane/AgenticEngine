//! Track O step 2's "done when" (`DECISIONS.md`, 2026-11-17, "Track O, light as gameplay"): the
//! gameplay light query agrees with the rendered light at test points, within the lit scene's 3
//! levels, on each native rasterizer, in HDR and 8-bit. The browser's run is in
//! `tests/browser_look.rs`.

#![cfg(not(target_arch = "wasm32"))]

use engine_render::gpu::{Target, read_rgba};
use engine_testkit::pixels::{block_on, gpu};

// The shared scenes; this file uses only the light query's.
#[allow(dead_code)]
mod common;

#[test]
fn the_light_query_reads_what_is_drawn() {
    for r in engine_testkit::pixels::native_rasterizers() {
        for hdr in [true, false] {
            let gpu = gpu(r).unwrap();
            let mut renderer = common::renderer(&gpu, 4);
            renderer.set_hdr(&gpu, hdr).unwrap();
            let target = Target::new(&gpu, common::LIT_SIZE);
            let (stats, probe) = common::draw_probe_scene(&gpu, &mut renderer, &target);
            assert_eq!(stats.skipped, 0, "{stats:?}");
            let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
            common::check_probe_scene(&probe, &rgba)
                .unwrap_or_else(|e| panic!("{r:?} hdr {hdr}: {e}"));
        }
    }
}
