//! The GPU on SwiftShader's WebGL2 in headless Chrome, with the same readback and pixel goldens
//! as the native rasterizers (`tests/gpu.rs`).

#![cfg(target_arch = "wasm32")]

use engine_render::color::Color;
use engine_render::gpu::{Target, read_rgba};
use engine_render::wgpu;
use engine_testkit::pixels::{
    Rasterizer, assert_pixels, check_test_triangle, draw_test_triangle, gpu_swiftshader,
};
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
async fn a_cleared_target_reads_back_its_color_with_unaligned_rows() {
    let gpu = gpu_swiftshader().await.unwrap_or_else(|e| panic!("{e}"));
    let target = Target::new(&gpu, (37, 5));
    target.clear(&gpu, Color::srgb8(255, 128, 0, 255));
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    assert_eq!(rgba.len(), 37 * 5 * 4);
    for pixel in rgba.as_chunks::<4>().0 {
        assert_eq!(pixel, &[255, 128, 0, 255]);
    }
}

#[wasm_bindgen_test]
async fn the_device_gets_the_webgl2_floor() {
    let gpu = gpu_swiftshader().await.unwrap();
    assert_eq!(gpu.device.limits().max_storage_buffers_per_shader_stage, 0);
    assert!(gpu.device.limits().max_texture_dimension_2d >= 4096);
}

/// Recorded on Oct 30, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const TRIANGLE_GOLDENS: [(Rasterizer, u64); 1] = [(Rasterizer::SwiftShader, 0x243b35f1f24ca6dc)];

#[wasm_bindgen_test]
async fn a_triangle_matches_its_golden_on_swiftshader() {
    let gpu = gpu_swiftshader().await.unwrap();
    let target = Target::new(&gpu, (64, 48));
    target.clear(&gpu, Color::BLACK);
    draw_test_triangle(&gpu, &target);
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    check_test_triangle(target.size, &rgba).unwrap();
    assert_pixels(
        "triangle",
        Rasterizer::SwiftShader,
        target.size,
        &rgba,
        &TRIANGLE_GOLDENS,
    );
}

mod common;

/// Recorded on Oct 31, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const SPRITE_GOLDENS: [(Rasterizer, u64); 1] = [(Rasterizer::SwiftShader, 0x30a4e34917b7563b)];

#[wasm_bindgen_test]
async fn sprites_match_their_golden_on_swiftshader() {
    let gpu = gpu_swiftshader().await.unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    let target = Target::new(&gpu, common::SIZE);
    let stats = common::draw_sprite_scene(&gpu, &mut renderer, &target);
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    common::check_sprite_scene(stats, &rgba).unwrap();
    assert_pixels(
        "sprites",
        Rasterizer::SwiftShader,
        target.size,
        &rgba,
        &SPRITE_GOLDENS,
    );
}

/// Recorded on Oct 31, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const SHAPE_GOLDENS: [(Rasterizer, u64); 1] = [(Rasterizer::SwiftShader, 0xc2eddb6b75db75eb)];
const SHAPE_GOLDENS_MSAA: [(Rasterizer, u64); 1] = [(Rasterizer::SwiftShader, 0xd7ac3431e4d17bba)];

async fn draw_shapes(samples: u32) -> Vec<u8> {
    let gpu = gpu_swiftshader().await.unwrap();
    let mut renderer = common::renderer(&gpu, samples);
    common::add_shapes(&gpu, &mut renderer);
    let target = Target::new(&gpu, common::SHAPE_SIZE);
    let stats = common::draw_shape_scene(&gpu, &mut renderer, &target);
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    common::check_shape_scene(stats, &rgba).unwrap();
    rgba
}

#[wasm_bindgen_test]
async fn shapes_match_their_goldens_on_swiftshader_with_and_without_msaa() {
    let single = draw_shapes(1).await;
    let msaa = draw_shapes(4).await;
    let (a, b) = (
        common::distinct_colors(&single),
        common::distinct_colors(&msaa),
    );
    assert!(b > a + 50, "MSAA adds edge shades ({a} colors, then {b})");
    let r = Rasterizer::SwiftShader;
    assert_pixels("shapes-1x", r, common::SHAPE_SIZE, &single, &SHAPE_GOLDENS);
    assert_pixels(
        "shapes-4x",
        r,
        common::SHAPE_SIZE,
        &msaa,
        &SHAPE_GOLDENS_MSAA,
    );
}

/// Recorded on Oct 31, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const TEXT_GOLDENS: [(Rasterizer, u64); 1] = [(Rasterizer::SwiftShader, 0x88e8f8eb155d1f62)];
const TEXT_GOLDENS_MSAA: [(Rasterizer, u64); 1] = [(Rasterizer::SwiftShader, 0xe9270f94bcb86c6b)];

async fn draw_texts(samples: u32) -> Vec<u8> {
    let gpu = gpu_swiftshader().await.unwrap();
    let mut renderer = common::renderer(&gpu, samples);
    common::add_texts(&gpu, &mut renderer);
    let target = Target::new(&gpu, common::TEXT_SIZE);
    let stats = common::draw_text_scene(&gpu, &mut renderer, &target);
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    common::check_text_scene(stats, &rgba).unwrap();
    rgba
}

#[wasm_bindgen_test]
async fn text_matches_its_goldens_on_swiftshader_with_and_without_msaa() {
    let single = draw_texts(1).await;
    let msaa = draw_texts(4).await;
    let r = Rasterizer::SwiftShader;
    assert_pixels("text-1x", r, common::TEXT_SIZE, &single, &TEXT_GOLDENS);
    assert_pixels("text-4x", r, common::TEXT_SIZE, &msaa, &TEXT_GOLDENS_MSAA);
}

/// Recorded on Oct 31, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
#[cfg(feature = "runtime-text")]
const RUNTIME_TEXT_GOLDENS: [(Rasterizer, u64); 1] =
    [(Rasterizer::SwiftShader, 0xbfabcb2e581ec2ca)];
#[cfg(feature = "runtime-text")]
const RUNTIME_TEXT_GOLDENS_MSAA: [(Rasterizer, u64); 1] =
    [(Rasterizer::SwiftShader, 0xbb9e59cd4e887260)];

#[cfg(feature = "runtime-text")]
async fn draw_runtime_texts(samples: u32) -> Vec<u8> {
    let gpu = gpu_swiftshader().await.unwrap();
    let mut renderer = common::renderer(&gpu, samples);
    common::add_runtime_texts(&mut renderer);
    let target = Target::new(&gpu, common::TEXT_SIZE);
    let stats = common::draw_runtime_text_scene(&gpu, &mut renderer, &target);
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    common::check_runtime_text_scene(stats, &rgba).unwrap();
    rgba
}

#[cfg(feature = "runtime-text")]
#[wasm_bindgen_test]
async fn runtime_text_matches_its_goldens_on_swiftshader_with_and_without_msaa() {
    let single = draw_runtime_texts(1).await;
    let msaa = draw_runtime_texts(4).await;
    let r = Rasterizer::SwiftShader;
    let size = common::TEXT_SIZE;
    assert_pixels("runtime-text-1x", r, size, &single, &RUNTIME_TEXT_GOLDENS);
    assert_pixels(
        "runtime-text-4x",
        r,
        size,
        &msaa,
        &RUNTIME_TEXT_GOLDENS_MSAA,
    );
}

/// Recorded on Oct 31, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const OVERLAY_GOLDENS: [(Rasterizer, u64); 1] = [(Rasterizer::SwiftShader, 0xcd8cb50012e35e7b)];

#[wasm_bindgen_test]
async fn the_overlay_matches_its_golden_and_webgl2_has_no_gpu_timings() {
    let gpu = gpu_swiftshader().await.unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    let target = Target::new(&gpu, common::SIZE);
    common::draw_overlay_scene(&gpu, &mut renderer, &target);
    assert_eq!(renderer.overlay_text(), Some(common::OVERLAY_TEXT));
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    common::check_overlay_scene(&rgba).unwrap();
    assert_pixels(
        "overlay",
        Rasterizer::SwiftShader,
        target.size,
        &rgba,
        &OVERLAY_GOLDENS,
    );
    renderer.set_gpu_timing(true);
    for _ in 0..8 {
        common::draw_sprite_scene(&gpu, &mut renderer, &target);
    }
    assert!(renderer.gpu_timings().is_none());
}

/// Recorded on Oct 31, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const PRESENT_GOLDENS: [(Rasterizer, u64); 1] = [(Rasterizer::SwiftShader, 0x8eebfd29b788aadf)];

#[wasm_bindgen_test]
async fn presenting_letterboxes_and_upscales_on_swiftshader() {
    let gpu = gpu_swiftshader().await.unwrap();
    let surface = common::present_scene(&gpu, wgpu::TextureFormat::Rgba8UnormSrgb);
    let rgba = read_rgba(&gpu, &surface).await.unwrap();
    common::check_presented(&rgba).unwrap();
    let r = Rasterizer::SwiftShader;
    assert_pixels("present", r, common::SURFACE, &rgba, &PRESENT_GOLDENS);
    let plain = common::present_scene(&gpu, wgpu::TextureFormat::Rgba8Unorm);
    let plain = read_rgba(&gpu, &plain).await.unwrap();
    let worst = rgba.iter().zip(&plain).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst <= Some(1), "off by {worst:?}");
}

#[wasm_bindgen_test]
async fn swiftshader_renders_hdr_and_renderers_start_with_it_on() {
    use engine_render::renderer::{Renderer, hdr_support};
    let gpu = gpu_swiftshader().await.unwrap();
    for samples in [1, 4] {
        hdr_support(&gpu, samples).unwrap();
    }
    assert!(Renderer::new(&gpu).hdr());
}

/// Recorded on Oct 31, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const GROUP_GOLDENS_HDR: [(Rasterizer, u64); 1] = [(Rasterizer::SwiftShader, 0xf810240a1c53bcff)];
const GROUP_GOLDENS_8BIT: [(Rasterizer, u64); 1] = [(Rasterizer::SwiftShader, 0xc97b1ce5e2e529be)];

/// Whether HDR is on, the golden's name and the goldens.
type Mode<'a> = (bool, &'a str, &'a [(Rasterizer, u64)]);

#[wasm_bindgen_test]
async fn layer_groups_match_their_goldens_on_swiftshader_in_hdr_and_8_bit() {
    let modes: [Mode; 2] = [
        (true, "groups-hdr", &GROUP_GOLDENS_HDR),
        (false, "groups-8bit", &GROUP_GOLDENS_8BIT),
    ];
    for (hdr, name, goldens) in modes {
        let gpu = gpu_swiftshader().await.unwrap();
        let mut renderer = common::renderer(&gpu, 4);
        renderer.set_hdr(&gpu, hdr).unwrap();
        let target = Target::new(&gpu, common::GROUP_SIZE);
        let stats = common::draw_group_scene(&gpu, &mut renderer, &target);
        let rgba = read_rgba(&gpu, &target).await.unwrap();
        common::check_group_scene(stats, &rgba).unwrap_or_else(|e| panic!("{name}: {e}"));
        let r = Rasterizer::SwiftShader;
        assert_pixels(name, r, target.size, &rgba, goldens);
    }
}

/// Recorded on Oct 31, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const LOOK_GOLDENS_HDR: [(Rasterizer, u64); 1] = [(Rasterizer::SwiftShader, 0x63093639a63c7edf)];
const LOOK_GOLDENS_8BIT: [(Rasterizer, u64); 1] = [(Rasterizer::SwiftShader, 0xfb6fd814f0655837)];

#[wasm_bindgen_test]
async fn blur_and_fog_match_their_goldens_on_swiftshader_in_hdr_and_8_bit() {
    let modes: [Mode; 2] = [
        (true, "look-hdr", &LOOK_GOLDENS_HDR),
        (false, "look-8bit", &LOOK_GOLDENS_8BIT),
    ];
    for (hdr, name, goldens) in modes {
        let gpu = gpu_swiftshader().await.unwrap();
        let mut renderer = common::renderer(&gpu, 4);
        renderer.set_hdr(&gpu, hdr).unwrap();
        let target = Target::new(&gpu, common::LOOK_SIZE);
        let stats = common::draw_look_scene(&gpu, &mut renderer, &target, 0.5);
        let rgba = read_rgba(&gpu, &target).await.unwrap();
        common::check_look_scene(stats, &rgba).unwrap_or_else(|e| panic!("{name}: {e}"));
        let r = Rasterizer::SwiftShader;
        assert_pixels(name, r, target.size, &rgba, goldens);
    }
}

#[wasm_bindgen_test]
async fn a_full_scale_blurred_group_draws_with_msaa_on_swiftshader() {
    for hdr in [true, false] {
        let gpu = gpu_swiftshader().await.unwrap();
        let mut renderer = common::renderer(&gpu, 4);
        renderer.set_hdr(&gpu, hdr).unwrap();
        let target = Target::new(&gpu, common::LOOK_SIZE);
        for frame in 0..2 {
            let stats = common::draw_look_scene(&gpu, &mut renderer, &target, 1.0);
            let rgba = read_rgba(&gpu, &target).await.unwrap();
            common::check_look_scene(stats, &rgba)
                .unwrap_or_else(|e| panic!("hdr {hdr} frame {frame}: {e}"));
        }
    }
}

#[wasm_bindgen_test]
async fn meshes_and_text_are_fogged_like_sprites_on_swiftshader() {
    for hdr in [true, false] {
        let gpu = gpu_swiftshader().await.unwrap();
        let mut renderer = common::renderer(&gpu, 4);
        renderer.set_hdr(&gpu, hdr).unwrap();
        common::add_fogged_kinds(&gpu, &mut renderer);
        let target = Target::new(&gpu, common::LOOK_SIZE);
        let mut drawn = Vec::new();
        for fogged in [false, true] {
            common::draw_fogged_kinds(&gpu, &mut renderer, &target, fogged);
            drawn.push(read_rgba(&gpu, &target).await.unwrap());
        }
        common::check_fogged_kinds(&drawn[0], &drawn[1])
            .unwrap_or_else(|e| panic!("hdr {hdr}: {e}"));
    }
}

/// Recorded on Oct 31, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const LIT_GOLDENS_HDR: [(Rasterizer, u64); 1] = [(Rasterizer::SwiftShader, 0x332804271fd847ad)];
const LIT_GOLDENS_8BIT: [(Rasterizer, u64); 1] = [(Rasterizer::SwiftShader, 0xdb0cebcb938d501f)];

#[wasm_bindgen_test]
async fn lighting_matches_its_goldens_on_swiftshader_in_hdr_and_8_bit() {
    let modes: [Mode; 2] = [
        (true, "lit-hdr", &LIT_GOLDENS_HDR),
        (false, "lit-8bit", &LIT_GOLDENS_8BIT),
    ];
    for (hdr, name, goldens) in modes {
        let gpu = gpu_swiftshader().await.unwrap();
        let mut renderer = common::renderer(&gpu, 4);
        renderer.set_hdr(&gpu, hdr).unwrap();
        let target = Target::new(&gpu, common::LIT_SIZE);
        let stats = common::draw_lit_scene(&gpu, &mut renderer, &target);
        let rgba = read_rgba(&gpu, &target).await.unwrap();
        common::check_lit_scene(stats, &rgba).unwrap_or_else(|e| panic!("{name}: {e}"));
        let r = Rasterizer::SwiftShader;
        assert_pixels(name, r, target.size, &rgba, goldens);
    }
}

/// Recorded on Oct 31, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const SIX_WAY_GOLDENS_HDR: [(Rasterizer, u64); 1] = [(Rasterizer::SwiftShader, 0x22b14df2d93509a9)];
const SIX_WAY_GOLDENS_8BIT: [(Rasterizer, u64); 1] =
    [(Rasterizer::SwiftShader, 0x2bdb4464aa8d1e28)];

#[wasm_bindgen_test]
async fn six_way_light_maps_match_their_goldens_on_swiftshader_in_hdr_and_8_bit() {
    let modes: [Mode; 2] = [
        (true, "six-way-hdr", &SIX_WAY_GOLDENS_HDR),
        (false, "six-way-8bit", &SIX_WAY_GOLDENS_8BIT),
    ];
    for (hdr, name, goldens) in modes {
        let gpu = gpu_swiftshader().await.unwrap();
        let mut renderer = common::renderer(&gpu, 4);
        renderer.set_hdr(&gpu, hdr).unwrap();
        let target = Target::new(&gpu, common::SIX_SIZE);
        let stats = common::draw_six_way_scene(&gpu, &mut renderer, &target);
        let rgba = read_rgba(&gpu, &target).await.unwrap();
        common::check_six_way_scene(stats, &rgba).unwrap_or_else(|e| panic!("{name}: {e}"));
        let r = Rasterizer::SwiftShader;
        assert_pixels(name, r, target.size, &rgba, goldens);
    }
}

/// Recorded on Oct 31, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const BLOOM_GOLDENS: [(Rasterizer, u64); 1] = [(Rasterizer::SwiftShader, 0xa68fd860f5a64cef)];

#[wasm_bindgen_test]
async fn bloom_matches_its_golden_on_swiftshader() {
    let gpu = gpu_swiftshader().await.unwrap();
    let mut renderer = common::renderer(&gpu, 4);
    renderer.set_hdr(&gpu, true).unwrap();
    let target = Target::new(&gpu, common::BLOOM_SIZE);
    common::draw_bloom_scene(&gpu, &mut renderer, &target, true);
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    common::check_bloom_scene(&rgba).unwrap();
    let r = Rasterizer::SwiftShader;
    assert_pixels("bloom", r, target.size, &rgba, &BLOOM_GOLDENS);
}

/// Recorded on Oct 31, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const FINISH_GOLDENS_HDR: [(Rasterizer, u64); 1] = [(Rasterizer::SwiftShader, 0xf6ae15e9e639e189)];
const FINISH_GOLDENS_8BIT: [(Rasterizer, u64); 1] = [(Rasterizer::SwiftShader, 0xa2682cd67228bd2b)];

#[wasm_bindgen_test]
async fn the_final_pass_matches_its_goldens_on_swiftshader_in_hdr_and_8_bit() {
    let modes: [Mode; 2] = [
        (true, "finish-hdr", &FINISH_GOLDENS_HDR),
        (false, "finish-8bit", &FINISH_GOLDENS_8BIT),
    ];
    for (hdr, name, goldens) in modes {
        let gpu = gpu_swiftshader().await.unwrap();
        let mut renderer = common::renderer(&gpu, 4);
        renderer.set_hdr(&gpu, hdr).unwrap();
        let target = Target::new(&gpu, common::FINISH_SIZE);
        common::draw_finish_scene(&gpu, &mut renderer, &target);
        let rgba = read_rgba(&gpu, &target).await.unwrap();
        common::check_finish_scene(hdr, &rgba).unwrap_or_else(|e| panic!("{name}: {e}"));
        let r = Rasterizer::SwiftShader;
        assert_pixels(name, r, target.size, &rgba, goldens);
    }
}

/// Recorded on Oct 31, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const MOTION_GOLDENS: [(Rasterizer, u64); 1] = [(Rasterizer::SwiftShader, 0xba200cb889757f17)];

#[wasm_bindgen_test]
async fn distortion_and_sway_match_their_golden_on_swiftshader() {
    let mut drawn = Vec::new();
    for distorted in [true, false] {
        let gpu = gpu_swiftshader().await.unwrap();
        let mut renderer = common::renderer(&gpu, 4);
        renderer.set_hdr(&gpu, true).unwrap();
        let target = Target::new(&gpu, common::MOTION_SIZE);
        common::draw_motion_scene(&gpu, &mut renderer, &target, distorted);
        drawn.push(read_rgba(&gpu, &target).await.unwrap());
    }
    common::check_motion_scene(&drawn[0], &drawn[1]).unwrap();
    let r = Rasterizer::SwiftShader;
    assert_pixels("motion", r, common::MOTION_SIZE, &drawn[0], &MOTION_GOLDENS);
}

/// WebGL2 is the baseline tier: motion blur changes nothing there.
#[wasm_bindgen_test]
async fn motion_blur_is_native_only() {
    let mut drawn = Vec::new();
    for on in [true, false] {
        let gpu = gpu_swiftshader().await.unwrap();
        let mut renderer = common::renderer(&gpu, 4);
        renderer.set_hdr(&gpu, true).unwrap();
        assert!(!renderer.motion_blur_supported());
        let target = Target::new(&gpu, common::BLUR_SIZE);
        common::draw_motion_blur_scene(&gpu, &mut renderer, &target, false, on);
        drawn.push(read_rgba(&gpu, &target).await.unwrap());
    }
    assert!(drawn[0] == drawn[1]);
}

#[wasm_bindgen_test]
async fn hdr_keeps_light_above_white_until_the_output_on_swiftshader() {
    use engine_render::renderer::Renderer;
    for hdr in [true, false] {
        let gpu = gpu_swiftshader().await.unwrap();
        let mut renderer = Renderer::with_samples(&gpu, 1).unwrap();
        renderer.set_hdr(&gpu, hdr).unwrap();
        let target = Target::new(&gpu, common::HDR_PROOF_SIZE);
        common::draw_hdr_proof(&gpu, &mut renderer, &target);
        let rgba = read_rgba(&gpu, &target).await.unwrap();
        common::check_hdr_proof(hdr, &rgba).unwrap();
    }
}
