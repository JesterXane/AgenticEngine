//! The UI's pixels in headless Chrome (`engine_testkit::pixels::browser_gpu`: SwiftShader's
//! WebGL2, or WebGPU on the pinned GPU), the sample menu at text size 1 and 2 (track G, M1).

#![cfg(target_arch = "wasm32")]

mod common;

use common::*;
use engine_render::color::Color;
use engine_render::gpu::{Target, read_rgba};
use engine_render::renderer::Renderer;
use engine_render::scene::Scene;
use engine_render::text::Font;
use engine_testkit::pixels::{Rasterizer, assert_pixels, browser_gpu};
use engine_ui::{Rect, TextChanges, UiSettings};
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

wasm_bindgen_test_configure!(run_in_browser);

const SIZE: (u32, u32) = (400, 400);

/// GOLDEN: record on first run (both).
const MENU_TEXT_1: [(Rasterizer, u64); 2] = [(Rasterizer::SwiftShader, 0), (Rasterizer::WebGpu, 0)];
/// GOLDEN: record on first run (both).
const MENU_TEXT_2: [(Rasterizer, u64); 2] = [(Rasterizer::SwiftShader, 0), (Rasterizer::WebGpu, 0)];

async fn check(test: &str, settings: UiSettings, goldens: &[(Rasterizer, u64)]) {
    let mut ui = ui_with(settings);
    let area = Rect::new(0.0, 0.0, SIZE.0 as f64, SIZE.1 as f64);
    ui.set_area(area, area);
    sample_menu(&mut ui);
    let fonts = fonts();
    step(&mut ui, &mut map(), &fonts, &[]);
    let mut scene = Scene::new();
    let changes: TextChanges = ui.sync(&mut scene, &fonts);
    assert!(ui.overflows(&fonts).is_empty());

    let (gpu, r) = browser_gpu().await.unwrap_or_else(|e| panic!("{e}"));
    let mut renderer = Renderer::with_samples(&gpu, 1).unwrap();
    renderer.set_hdr(&gpu, false).unwrap();
    let mut atlas = engine_render::atlas::AtlasBuilder::new(0);
    atlas.add(ATLAS, atlas_rgba());
    renderer.load_atlas(&gpu, &atlas).unwrap();
    let page = engine_render::image::Image::decode_png(PAGE).unwrap();
    renderer
        .add_font(&gpu, NOTO, Font::parse(METRICS).unwrap(), &[page])
        .unwrap();
    for (id, spec) in changes.set {
        renderer.set_text(id, spec).unwrap();
    }
    let target = Target::new(&gpu, SIZE);
    let logical = (SIZE.0 as f64, SIZE.1 as f64);
    renderer.render(
        &gpu,
        &scene.frame(1.0, logical),
        logical,
        &target,
        Color::srgb8(20, 24, 32, 255),
    );
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    assert_pixels(test, r, SIZE, &rgba, goldens);
}

#[wasm_bindgen_test]
async fn the_sample_menu_at_text_size_1() {
    check("ui-menu-text-1", UiSettings::DEFAULT, &MENU_TEXT_1).await;
}

#[wasm_bindgen_test]
async fn the_sample_menu_at_text_size_2() {
    check("ui-menu-text-2", UiSettings::new(1.0, 2.0), &MENU_TEXT_2).await;
}
