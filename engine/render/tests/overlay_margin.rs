//! The timing overlay's margin from the frame's edge (`DECISIONS.md`, "ECS Family tree fixes"): 4 by
//! default, and whatever a game sets, which moves the text and nothing else.

#![cfg(not(target_arch = "wasm32"))]

#[allow(
    dead_code,
    reason = "this file draws only the overlay scene of the shared scenes"
)]
mod common;

use engine_render::gpu::{Target, read_rgba};
use engine_testkit::pixels::{Rasterizer, block_on, gpu};

/// The top-left of the white pixels where two renders differ: the overlay's text, in each.
fn text_corners(a: &[u8], b: &[u8], width: u32) -> ((u32, u32), (u32, u32)) {
    let mut corners = [(u32::MAX, u32::MAX); 2];
    for (i, (pa, pb)) in a.chunks(4).zip(b.chunks(4)).enumerate() {
        if pa == pb {
            continue;
        }
        let (x, y) = (i as u32 % width, i as u32 / width);
        for (corner, p) in corners.iter_mut().zip([pa, pb]) {
            if p[..3].iter().all(|&c| c > 220) {
                *corner = (corner.0.min(x), corner.1.min(y));
            }
        }
    }
    (corners[0], corners[1])
}

#[test]
fn the_overlay_keeps_the_margin_a_game_sets() {
    for r in [Rasterizer::Warp, Rasterizer::Lavapipe] {
        let gpu = gpu(r).unwrap();
        let render = |margin: Option<f64>| {
            let mut renderer = common::renderer(&gpu, 1);
            if let Some(margin) = margin {
                renderer.set_overlay_margin(margin);
            }
            let target = Target::new(&gpu, common::SIZE);
            common::draw_overlay_scene(&gpu, &mut renderer, &target);
            block_on(read_rgba(&gpu, &target)).unwrap()
        };
        let (default, wide) = (render(None), render(Some(20.0)));
        let (at_default, at_wide) = text_corners(&default, &wide, common::SIZE.0);
        assert!(
            at_default.0 < 8 && at_default.1 < 8,
            "{r:?}: {at_default:?}"
        );
        assert_eq!(
            (at_wide.0 - at_default.0, at_wide.1 - at_default.1),
            (16, 16),
            "{r:?}: {at_default:?} then {at_wide:?}"
        );
    }
}
