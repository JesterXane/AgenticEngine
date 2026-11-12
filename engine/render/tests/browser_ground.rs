//! The projective ground in headless Chrome (track G, M5 step 6; `engine_testkit::pixels::browser_gpu`:
//! SwiftShader's WebGL2, or the machine's GPU through WebGPU in `cargo xtask check`'s WebGPU step):
//! the same property checks as `tests/gpu_ground.rs`, on the web's paths. No goldens: the per-pose
//! goldens wait for the hunt scene (`DECISIONS.md`, 2026-11-12, "Track G, M5 step 6, the projective
//! ground as built").
//!
//! Written before the code; not yet run.

#![cfg(target_arch = "wasm32")]

#[path = "common/ground.rs"]
mod scenes;

use engine_render::gpu::{Target, read_rgba};
use engine_render::renderer::Renderer;
use engine_render::scene::View;
use engine_testkit::pixels::browser_gpu;
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

wasm_bindgen_test_configure!(run_in_browser);

const WHITE: [u8; 4] = [255, 255, 255, 255];

#[wasm_bindgen_test]
async fn the_ground_s_horizon_and_tiles_land_where_the_geometry_says_on_the_web() {
    let (gpu, rasterizer) = browser_gpu().await.unwrap_or_else(|e| panic!("{e}"));
    let mut renderer = Renderer::with_samples(&gpu, 1).unwrap();
    renderer.set_hdr(&gpu, false).unwrap();
    let draw = async |renderer: &mut Renderer, view: View, ground| {
        let target = Target::new(&gpu, scenes::SIZE);
        let scene = scenes::scene(view, ground);
        renderer.render(
            &gpu,
            &scene.frame(1.0, scenes::VIEWPORT),
            scenes::VIEWPORT,
            &target,
            scenes::background(),
        );
        read_rgba(&gpu, &target).await.unwrap()
    };
    // The horizon, level and pitched, on a white floor reaching it.
    renderer
        .add_ground_texture(&gpu, scenes::FLOOR, &scenes::solid(WHITE))
        .unwrap();
    let white = scenes::floor(1.0e5, 1.0e5, 4.0);
    for view in [
        scenes::eye_view(0.0, 0.0, 0.0, 0.0),
        scenes::eye_view(0.0, 0.0, 0.3, 0.15),
        scenes::eye_view(0.0, 0.0, -0.5, -0.2),
    ] {
        let rgba = draw(&mut renderer, view, white).await;
        scenes::check_horizon(&rgba, &view, WHITE, 0)
            .unwrap_or_else(|e| panic!("{rasterizer:?}, {view:?}: {e}"));
    }
    // The tiles at the named poses.
    renderer.remove_ground_texture(scenes::FLOOR);
    renderer
        .add_ground_texture(&gpu, scenes::FLOOR, &scenes::quadrants())
        .unwrap();
    let ground = scenes::floor(400.0, 2000.0, scenes::TILE);
    for (name, view) in scenes::poses() {
        let rgba = draw(&mut renderer, view, ground).await;
        scenes::check_quadrants(&rgba, &view, &ground, 40)
            .unwrap_or_else(|e| panic!("{rasterizer:?}, {name}: {e}"));
    }
}
