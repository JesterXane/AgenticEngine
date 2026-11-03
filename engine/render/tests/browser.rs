//! The GPU in headless Chrome (`engine_testkit::pixels::browser_gpu`: SwiftShader's WebGL2, or
//! the machine's GPU through WebGPU in `cargo xtask check`'s WebGPU step), with the same readback
//! and pixel goldens as the native rasterizers (`tests/gpu.rs`): the Phase 3a features. The look (Phase 3b) is in
//! `tests/browser_look.rs`, so each file stays well inside the runner's time limit.
//! WebGPU goldens: recorded on Nov 1, 2026 on the pinned GPU (`intel`, `xe-lpg`;
//! `engine_testkit::pixels::WEBGPU_PIN`) in Chrome for Testing 156.0.8078.80.

#![cfg(target_arch = "wasm32")]

use engine_render::color::Color;
use engine_render::gpu::{Target, read_rgba};
use engine_render::wgpu;
use engine_testkit::pixels::{
    Rasterizer, assert_pixels, browser_gpu, check_test_triangle, draw_test_triangle,
};
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

wasm_bindgen_test_configure!(run_in_browser);

#[wasm_bindgen_test]
async fn a_cleared_target_reads_back_its_color_with_unaligned_rows() {
    let (gpu, _) = browser_gpu().await.unwrap_or_else(|e| panic!("{e}"));
    let target = Target::new(&gpu, (37, 5));
    target.clear(&gpu, Color::srgb8(255, 128, 0, 255));
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    assert_eq!(rgba.len(), 37 * 5 * 4);
    for pixel in rgba.as_chunks::<4>().0 {
        assert_eq!(pixel, &[255, 128, 0, 255]);
    }
}

#[wasm_bindgen_test]
async fn the_browsers_device_is_its_tier_with_its_capabilities() {
    use engine_render::gpu::Tier;
    let (gpu, r) = browser_gpu().await.unwrap_or_else(|e| panic!("{e}"));
    let caps = gpu.capabilities();
    assert_eq!(caps.tier, gpu.tier());
    if r == Rasterizer::SwiftShader {
        // WebGL2: no compute shaders or timestamp queries.
        assert_eq!(gpu.tier(), Tier::WebGl2);
        assert!(!caps.compute);
        assert!(!caps.timestamps);
    } else {
        assert_eq!(gpu.tier(), Tier::WebGpu);
        assert!(caps.compute, "WebGPU runs compute shaders");
    }
    assert!(
        caps.float_targets,
        "distortion and motion buffers render on both web tiers"
    );
    // GI's inject pass: emission renders in Rgba16Float on both web tiers; one pass for all its
    // targets wherever the adapter blends them independently.
    assert!(caps.half_float_targets);
    let flags = gpu.adapter.get_downlevel_capabilities().flags;
    assert_eq!(
        caps.independent_blend,
        flags.contains(engine_render::wgpu::DownlevelFlags::INDEPENDENT_BLEND)
    );

    assert_eq!(
        caps.color_attachments,
        gpu.device.limits().max_color_attachments
    );
}

#[wasm_bindgen_test]
async fn web_devices_get_their_tiers_floor() {
    let (gpu, r) = browser_gpu().await.unwrap();
    let limits = gpu.device.limits();
    assert!(limits.max_texture_dimension_2d >= 4096);
    if r == Rasterizer::SwiftShader {
        assert_eq!(
            limits.max_storage_buffers_per_shader_stage, 0,
            "WebGL2 has none"
        );
    } else {
        // WebGPU opens with the adapter's own limits (3b-P step 2).
        assert_eq!(limits, gpu.adapter.limits());
        assert!(limits.max_compute_workgroups_per_dimension > 0);
    }
}

#[wasm_bindgen_test]
async fn compute_runs_on_webgpu_and_not_on_webgl2() {
    let (gpu, r) = browser_gpu().await.unwrap();
    if r == Rasterizer::SwiftShader {
        assert!(!gpu.capabilities().compute);
        return;
    }
    assert!(gpu.capabilities().compute);
    let words = common::compute_buffer(&gpu).await;
    let wanted: Vec<u32> = (0..256).map(|i| i * i + 7).collect();
    assert_eq!(words, wanted);
    let texels = common::compute_texture(&gpu).await;
    assert_eq!(texels, common::compute_texture_expected());
}

/// Recorded on Oct 30, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const TRIANGLE_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0x243b35f1f24ca6dc),
    (Rasterizer::WebGpu, 0x26778eef9a19f391),
];

#[wasm_bindgen_test]
async fn a_triangle_matches_its_golden() {
    let (gpu, r) = browser_gpu().await.unwrap();
    let target = Target::new(&gpu, (64, 48));
    target.clear(&gpu, Color::BLACK);
    draw_test_triangle(&gpu, &target);
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    check_test_triangle(target.size, &rgba).unwrap();
    assert_pixels("triangle", r, target.size, &rgba, &TRIANGLE_GOLDENS);
}

#[allow(
    dead_code,
    reason = "each browser test file draws its own part of the shared scenes"
)]
mod common;

/// Recorded on Oct 31, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const SPRITE_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0x30a4e34917b7563b),
    (Rasterizer::WebGpu, 0x440f825488798833),
];

#[wasm_bindgen_test]
async fn sprites_match_their_golden() {
    let (gpu, r) = browser_gpu().await.unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    let target = Target::new(&gpu, common::SIZE);
    let stats = common::draw_sprite_scene(&gpu, &mut renderer, &target);
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    common::check_sprite_scene(stats, &rgba).unwrap();
    assert_pixels("sprites", r, target.size, &rgba, &SPRITE_GOLDENS);
}

/// Recorded on Oct 31, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const SHAPE_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0xc2eddb6b75db75eb),
    (Rasterizer::WebGpu, 0x407a9943007a6b1e),
];
const SHAPE_GOLDENS_MSAA: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0xd7ac3431e4d17bba),
    (Rasterizer::WebGpu, 0xd8f64d14ea1c2299),
];

async fn draw_shapes(samples: u32) -> (Vec<u8>, Rasterizer) {
    let (gpu, r) = browser_gpu().await.unwrap();
    let mut renderer = common::renderer(&gpu, samples);
    common::add_shapes(&gpu, &mut renderer);
    let target = Target::new(&gpu, common::SHAPE_SIZE);
    let stats = common::draw_shape_scene(&gpu, &mut renderer, &target);
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    common::check_shape_scene(stats, &rgba).unwrap();
    (rgba, r)
}

#[wasm_bindgen_test]
async fn shapes_match_their_goldens_with_and_without_msaa() {
    let (single, r) = draw_shapes(1).await;
    let (msaa, _) = draw_shapes(4).await;
    let (a, b) = (
        common::distinct_colors(&single),
        common::distinct_colors(&msaa),
    );
    assert!(b > a + 50, "MSAA adds edge shades ({a} colors, then {b})");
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
const TEXT_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0x88e8f8eb155d1f62),
    (Rasterizer::WebGpu, 0xeccb12292abc1787),
];
const TEXT_GOLDENS_MSAA: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0xe9270f94bcb86c6b),
    (Rasterizer::WebGpu, 0xce804c26fa01b3ed),
];

async fn draw_texts(samples: u32) -> (Vec<u8>, Rasterizer) {
    let (gpu, r) = browser_gpu().await.unwrap();
    let mut renderer = common::renderer(&gpu, samples);
    common::add_texts(&gpu, &mut renderer);
    let target = Target::new(&gpu, common::TEXT_SIZE);
    let stats = common::draw_text_scene(&gpu, &mut renderer, &target);
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    common::check_text_scene(stats, &rgba).unwrap();
    (rgba, r)
}

#[wasm_bindgen_test]
async fn text_matches_its_goldens_with_and_without_msaa() {
    let (single, r) = draw_texts(1).await;
    let (msaa, _) = draw_texts(4).await;
    assert_pixels("text-1x", r, common::TEXT_SIZE, &single, &TEXT_GOLDENS);
    assert_pixels("text-4x", r, common::TEXT_SIZE, &msaa, &TEXT_GOLDENS_MSAA);
}

/// Recorded on Oct 31, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
#[cfg(feature = "runtime-text")]
const RUNTIME_TEXT_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0xbfabcb2e581ec2ca),
    (Rasterizer::WebGpu, 0x44cd1157731fb03a),
];
#[cfg(feature = "runtime-text")]
const RUNTIME_TEXT_GOLDENS_MSAA: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0xbb9e59cd4e887260),
    (Rasterizer::WebGpu, 0x44cd1157731fb03a),
];

#[cfg(feature = "runtime-text")]
async fn draw_runtime_texts(samples: u32) -> (Vec<u8>, Rasterizer) {
    let (gpu, r) = browser_gpu().await.unwrap();
    let mut renderer = common::renderer(&gpu, samples);
    common::add_runtime_texts(&mut renderer);
    let target = Target::new(&gpu, common::TEXT_SIZE);
    let stats = common::draw_runtime_text_scene(&gpu, &mut renderer, &target);
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    common::check_runtime_text_scene(stats, &rgba).unwrap();
    (rgba, r)
}

#[cfg(feature = "runtime-text")]
#[wasm_bindgen_test]
async fn runtime_text_matches_its_goldens_with_and_without_msaa() {
    let (single, r) = draw_runtime_texts(1).await;
    let (msaa, _) = draw_runtime_texts(4).await;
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
const OVERLAY_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0xcd8cb50012e35e7b),
    (Rasterizer::WebGpu, 0x98be91226829beb2),
];

#[wasm_bindgen_test]
async fn the_overlay_matches_its_golden_and_only_webgpu_has_gpu_timings() {
    let (gpu, r) = browser_gpu().await.unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    let target = Target::new(&gpu, common::SIZE);
    common::draw_overlay_scene(&gpu, &mut renderer, &target);
    assert_eq!(renderer.overlay_text(), Some(common::OVERLAY_TEXT));
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    common::check_overlay_scene(&rgba).unwrap();
    assert_pixels("overlay", r, target.size, &rgba, &OVERLAY_GOLDENS);
    // GPU timings come back asynchronously: each readback waits on the GPU while letting the
    // page run its tasks, the timer's own readbacks among them.
    renderer.set_gpu_timing(true);
    for _ in 0..8 {
        common::draw_sprite_scene(&gpu, &mut renderer, &target);
        read_rgba(&gpu, &target).await.unwrap();
    }
    let webgpu_timestamps = r != Rasterizer::SwiftShader
        && gpu
            .device
            .features()
            .contains(wgpu::Features::TIMESTAMP_QUERY);
    match renderer.gpu_timings() {
        Some(t) => {
            assert!(webgpu_timestamps, "WebGL2 has no timestamps: {t:?}");
            let labels: Vec<&str> = t.passes.iter().map(|(l, _)| l.as_str()).collect();
            assert_eq!(labels, ["frame"]);
            assert!(t.frame_ms >= 0.0);
        }
        None => assert!(
            !webgpu_timestamps,
            "WebGPU has timestamps but no GPU timings arrived"
        ),
    }
}

/// Recorded on Oct 31, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const PRESENT_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0x8eebfd29b788aadf),
    (Rasterizer::WebGpu, 0xd40299db135b0da6),
];

#[wasm_bindgen_test]
async fn presenting_letterboxes_and_upscales() {
    let (gpu, r) = browser_gpu().await.unwrap();
    let surface = common::present_scene(&gpu, wgpu::TextureFormat::Rgba8UnormSrgb);
    let rgba = read_rgba(&gpu, &surface).await.unwrap();
    common::check_presented(&rgba).unwrap();
    assert_pixels("present", r, common::SURFACE, &rgba, &PRESENT_GOLDENS);
    let plain = common::present_scene(&gpu, wgpu::TextureFormat::Rgba8Unorm);
    let plain = read_rgba(&gpu, &plain).await.unwrap();
    let worst = rgba.iter().zip(&plain).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst <= Some(1), "off by {worst:?}");
}
