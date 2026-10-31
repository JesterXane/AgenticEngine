//! The GPU device, offscreen targets and readback, on the pinned software rasterizers (WARP and
//! lavapipe; SwiftShader in `tests/browser.rs`), with exact-hash pixel goldens.

#![cfg(not(target_arch = "wasm32"))]

use engine_render::color::Color;
use engine_render::gpu::{TARGET_FORMAT, Target, read_rgba};
use engine_render::wgpu;
use engine_testkit::pixels::{
    Rasterizer, assert_pixels, block_on, check_test_triangle, draw_test_triangle, gpu,
};

const NATIVE: [Rasterizer; 2] = [Rasterizer::Warp, Rasterizer::Lavapipe];

fn orange() -> Color {
    Color::srgb8(255, 128, 0, 255)
}

#[test]
fn the_pinned_rasterizers_are_the_ones_used() {
    for r in NATIVE {
        let gpu = gpu(r).unwrap_or_else(|e| panic!("{e}"));
        let info = gpu.adapter.get_info();
        assert_eq!(info.device_type, wgpu::DeviceType::Cpu, "{info:?}");
    }
}

#[test]
fn devices_get_the_webgl2_floor_with_the_adapters_texture_size() {
    for r in NATIVE {
        let gpu = gpu(r).unwrap();
        let limits = gpu.device.limits();
        let webgl2 = wgpu::Limits::downlevel_webgl2_defaults();
        assert_eq!(
            limits.max_uniform_buffer_binding_size,
            webgl2.max_uniform_buffer_binding_size
        );
        assert_eq!(
            limits.max_storage_buffers_per_shader_stage, 0,
            "no storage buffers on WebGL2"
        );
        assert!(
            limits.max_texture_dimension_2d >= 4096,
            "{r:?}: {}",
            limits.max_texture_dimension_2d
        );
    }
}

#[test]
fn a_cleared_target_reads_back_its_color_with_unaligned_rows() {
    for r in NATIVE {
        let gpu = gpu(r).unwrap();
        // 37 pixels make 148-byte rows, which the copy pads to 256.
        let target = Target::new(&gpu, (37, 5));
        assert_eq!(target.size, (37, 5));
        target.clear(&gpu, orange());
        let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
        assert_eq!(rgba.len(), 37 * 5 * 4);
        for pixel in rgba.as_chunks::<4>().0 {
            assert_eq!(pixel, &[255, 128, 0, 255], "{r:?}: sRGB in, sRGB out");
        }
    }
}

#[test]
fn targets_are_srgb() {
    assert_eq!(TARGET_FORMAT, wgpu::TextureFormat::Rgba8UnormSrgb);
}

/// Recorded on Oct 30, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe.
const TRIANGLE_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0xab8ab04fe8a03ff3),
    (Rasterizer::Lavapipe, 0xa034f77faef0f0bd),
];

#[test]
fn a_triangle_matches_its_golden_on_each_rasterizer() {
    for r in NATIVE {
        let gpu = gpu(r).unwrap();
        let target = Target::new(&gpu, (64, 48));
        target.clear(&gpu, Color::BLACK);
        draw_test_triangle(&gpu, &target);
        let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
        check_test_triangle(target.size, &rgba).unwrap();
        assert_pixels("triangle", r, target.size, &rgba, &TRIANGLE_GOLDENS);
    }
}
