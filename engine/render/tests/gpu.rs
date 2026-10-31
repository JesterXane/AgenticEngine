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

mod common;

/// Recorded on Oct 31, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe.
const SPRITE_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0xf29b998053ed09f5),
    (Rasterizer::Lavapipe, 0x807269ff6c328633),
];

#[test]
fn sprites_match_their_golden_on_each_rasterizer() {
    for r in NATIVE {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, common::SIZE);
        let stats = common::draw_sprite_scene(&gpu, &mut renderer, &target);
        let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
        common::check_sprite_scene(stats, &rgba).unwrap_or_else(|e| {
            panic!(
                "{r:?}: {e}{}",
                write_failure("sprites", r, common::SIZE, &rgba)
            )
        });
        assert_pixels("sprites", r, target.size, &rgba, &SPRITE_GOLDENS);
    }
}

/// Writes the image for review when a sanity check fails before the golden is compared.
fn write_failure(test: &str, r: Rasterizer, size: (u32, u32), rgba: &[u8]) -> String {
    let name = format!("{test}-check");
    match engine_testkit::pixels::check_pixels(&name, r, size, rgba, &[]) {
        Err(e) => format!(" ({e})"),
        Ok(()) => String::new(),
    }
}

/// Recorded on Oct 31, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe.
const SHAPE_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x594a6d6c22b8504a),
    (Rasterizer::Lavapipe, 0xa5e7ac44bdb8bcf8),
];
const SHAPE_GOLDENS_MSAA: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x3439bf7966d73375),
    (Rasterizer::Lavapipe, 0x0beaeae35e13ad6a),
];

fn draw_shapes(r: Rasterizer, samples: u32) -> Vec<u8> {
    let gpu = gpu(r).unwrap();
    let mut renderer = common::renderer(&gpu, samples);
    common::add_shapes(&gpu, &mut renderer);
    let target = Target::new(&gpu, common::SHAPE_SIZE);
    let stats = common::draw_shape_scene(&gpu, &mut renderer, &target);
    let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
    let test = format!("shapes-{samples}x");
    common::check_shape_scene(stats, &rgba).unwrap_or_else(|e| {
        panic!(
            "{r:?}: {e}{}",
            write_failure(&test, r, common::SHAPE_SIZE, &rgba)
        )
    });
    rgba
}

#[test]
fn shapes_match_their_goldens_with_and_without_msaa() {
    for r in NATIVE {
        let single = draw_shapes(r, 1);
        let msaa = draw_shapes(r, 4);
        let (a, b) = (
            common::distinct_colors(&single),
            common::distinct_colors(&msaa),
        );
        assert!(
            b > a + 50,
            "{r:?}: MSAA adds edge shades ({a} colors, then {b})"
        );
        assert_pixels("shapes-1x", r, common::SHAPE_SIZE, &single, &SHAPE_GOLDENS);
        assert_pixels(
            "shapes-4x",
            r,
            common::SHAPE_SIZE,
            &msaa,
            &SHAPE_GOLDENS_MSAA,
        );
    }
}

#[test]
fn the_pinned_rasterizers_support_4x_msaa_on_targets() {
    for r in NATIVE {
        let gpu = gpu(r).unwrap();
        let features = gpu.adapter.get_texture_format_features(TARGET_FORMAT);
        assert!(features.flags.sample_count_supported(4), "{r:?}");
    }
}

#[test]
fn the_sample_count_is_one_or_four_and_defaults_to_four() {
    use engine_render::renderer::{DEFAULT_SAMPLES, Renderer};
    let gpu = gpu(Rasterizer::Warp).unwrap();
    assert_eq!(DEFAULT_SAMPLES, 4);
    assert_eq!(Renderer::new(&gpu).samples(), 4);
    assert_eq!(Renderer::with_samples(&gpu, 1).unwrap().samples(), 1);
    for bad in [0, 2, 3, 8] {
        let err = Renderer::with_samples(&gpu, bad).err().unwrap();
        assert!(err.contains("1 or 4"), "{err}");
    }
}

#[test]
fn a_loaded_id_cannot_be_loaded_again_until_its_atlas_is_unloaded() {
    use engine_render::atlas::AtlasBuilder;
    use engine_render::image::Image;
    use engine_render::renderer::Renderer;
    use engine_render::scene::TextureId;
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = Renderer::new(&gpu);
    let mut atlas = AtlasBuilder::new(0);
    atlas.add(TextureId(5), Image::new((1, 1), vec![255; 4]).unwrap());
    let first = renderer.load_atlas(&gpu, &atlas).unwrap();
    assert!(renderer.region(TextureId(5)).is_some());
    let err = renderer.load_atlas(&gpu, &atlas).unwrap_err();
    assert!(err.contains("TextureId(5)"), "{err}");
    assert!(renderer.unload_atlas(first));
    assert!(!renderer.unload_atlas(first), "already unloaded");
    assert!(renderer.region(TextureId(5)).is_none());
    renderer.load_atlas(&gpu, &atlas).unwrap();
}

#[test]
fn shapes_are_validated_and_their_ids_are_unique() {
    use engine_render::renderer::Renderer;
    use engine_render::scene::MeshId;
    use engine_render::shapes::{Paint, Part, Path, Shape, Stroke};
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = Renderer::new(&gpu);
    let square = || Shape {
        parts: vec![Part::fill(
            Path::rect(0.0, 0.0, 1.0, 1.0),
            Paint::Solid(Color::WHITE),
        )],
    };
    renderer.add_shape(&gpu, MeshId(1), square()).unwrap();
    let err = renderer.add_shape(&gpu, MeshId(1), square()).unwrap_err();
    assert!(err.contains("MeshId(1)"), "{err}");
    let bad = Shape {
        parts: vec![Part::stroke(
            Path::rect(0.0, 0.0, 1.0, 1.0),
            Stroke::new(-1.0),
            Paint::Solid(Color::WHITE),
        )],
    };
    assert!(renderer.add_shape(&gpu, MeshId(2), bad).is_err());
    assert!(renderer.remove_shape(MeshId(1)));
    assert!(!renderer.remove_shape(MeshId(1)));
    renderer.add_shape(&gpu, MeshId(1), square()).unwrap();
}

#[test]
fn zoom_buckets_are_tessellated_on_use_and_freed_after_120_unused_frames() {
    use engine_render::renderer::Renderer;
    use engine_render::scene::{MeshId, Pass, Scene, Visual};
    use engine_render::shapes::{Paint, Part, Path, Shape};
    use engine_render::transform::Transform;
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = Renderer::with_samples(&gpu, 1).unwrap();
    let circle = Shape {
        parts: vec![Part::fill(
            Path::circle(0.0, 0.0, 4.0),
            Paint::Solid(Color::WHITE),
        )],
    };
    renderer.add_shape(&gpu, MeshId(9), circle).unwrap();
    let target = Target::new(&gpu, (16, 16));
    let mut scene = Scene::default();
    let visual = Visual::Mesh {
        mesh: MeshId(9),
        tint: Color::WHITE,
    };
    let node = scene.add(Pass::Screen, None, 0, visual, Transform::at(8.0, 8.0));
    let viewport = (16.0, 16.0);
    let draw = |renderer: &mut Renderer, scene: &Scene| {
        let frame = scene.frame(1.0, viewport);
        renderer.render(&gpu, &frame, viewport, &target, Color::BLACK)
    };
    draw(&mut renderer, &scene);
    assert_eq!(renderer.cached_meshes(), 1);
    let mut zoomed = Transform::at(8.0, 8.0);
    zoomed.scale = (3.0, 3.0);
    scene.teleport(node, zoomed);
    draw(&mut renderer, &scene);
    assert_eq!(renderer.cached_meshes(), 2, "a second bucket");
    for _ in 0..119 {
        draw(&mut renderer, &scene);
    }
    assert_eq!(renderer.cached_meshes(), 1, "the unused bucket is freed");
    assert!(renderer.remove_shape(MeshId(9)));
    assert_eq!(renderer.cached_meshes(), 0);
}

#[test]
fn pages_are_capped_by_the_device() {
    use engine_render::atlas::MAX_PAGE;
    use engine_render::renderer::Renderer;
    for r in NATIVE {
        let gpu = gpu(r).unwrap();
        let limit = Renderer::page_limit(&gpu);
        assert_eq!(
            limit,
            MAX_PAGE.min(gpu.device.limits().max_texture_dimension_2d)
        );
    }
}

/// Recorded on Oct 31, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe.
const TEXT_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0xb20e19e8d12b450d),
    (Rasterizer::Lavapipe, 0x6f33b05a4c446cc3),
];
const TEXT_GOLDENS_MSAA: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x5ccaa6095fd314a9),
    (Rasterizer::Lavapipe, 0xd149547c52a0965b),
];

fn draw_texts(r: Rasterizer, samples: u32) -> Vec<u8> {
    let gpu = gpu(r).unwrap();
    let mut renderer = common::renderer(&gpu, samples);
    common::add_texts(&gpu, &mut renderer);
    let target = Target::new(&gpu, common::TEXT_SIZE);
    let stats = common::draw_text_scene(&gpu, &mut renderer, &target);
    let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
    let test = format!("text-{samples}x");
    common::check_text_scene(stats, &rgba).unwrap_or_else(|e| {
        panic!(
            "{r:?}: {e}{}",
            write_failure(&test, r, common::TEXT_SIZE, &rgba)
        )
    });
    rgba
}

#[test]
fn text_matches_its_goldens_with_and_without_msaa() {
    for r in NATIVE {
        let single = draw_texts(r, 1);
        let msaa = draw_texts(r, 4);
        assert_pixels("text-1x", r, common::TEXT_SIZE, &single, &TEXT_GOLDENS);
        assert_pixels("text-4x", r, common::TEXT_SIZE, &msaa, &TEXT_GOLDENS_MSAA);
    }
}

#[test]
fn texts_need_their_font_and_fonts_need_their_pages() {
    use engine_render::image::Image;
    use engine_render::renderer::Renderer;
    use engine_render::scene::TextId;
    use engine_render::text::{Font, FontId, TextSpec};
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = Renderer::new(&gpu);
    let spec = TextSpec::new(FontId(3), "hi", 12.0);
    let err = renderer.set_text(TextId(1), spec.clone()).unwrap_err();
    assert!(err.contains("FontId(3)"), "{err}");
    let metrics = include_str!("../../../assets/fonts/noto-sans.msdf.txt");
    let page = include_bytes!("../../../assets/fonts/noto-sans-0.msdf.png");
    let font = || Font::parse(metrics).unwrap();
    let err = renderer.add_font(&gpu, FontId(3), font(), &[]).unwrap_err();
    assert!(err.contains("page"), "{err}");
    let wrong = Image::new((2, 2), vec![0; 16]).unwrap();
    assert!(
        renderer
            .add_font(&gpu, FontId(3), font(), &[wrong])
            .is_err()
    );
    let page = Image::decode_png(page).unwrap();
    renderer
        .add_font(&gpu, FontId(3), font(), std::slice::from_ref(&page))
        .unwrap();
    let again = renderer.add_font(&gpu, FontId(3), font(), &[page]);
    assert!(again.is_err(), "the id is taken");
    renderer.set_text(TextId(1), spec).unwrap();
    assert_eq!(renderer.text_layout(TextId(1)).unwrap().glyphs.len(), 2);
    let longer = TextSpec::new(FontId(3), "hey", 12.0);
    renderer.set_text(TextId(1), longer).unwrap();
    assert_eq!(
        renderer.text_layout(TextId(1)).unwrap().glyphs.len(),
        3,
        "replaced"
    );
    assert!(renderer.remove_text(TextId(1)));
    assert!(!renderer.remove_text(TextId(1)));
    assert!(renderer.text_layout(TextId(1)).is_none());
}
