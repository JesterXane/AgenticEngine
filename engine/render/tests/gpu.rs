//! The GPU device, offscreen targets and readback, on the pinned software rasterizers (WARP and
//! lavapipe; SwiftShader in `tests/browser.rs`), with exact-hash pixel goldens.

#![cfg(not(target_arch = "wasm32"))]

use engine_render::color::Color;
use engine_render::gpu::{GPU_WAIT_LIMIT, TARGET_FORMAT, Target, read_rgba, wait_error};
use engine_render::wgpu;
use engine_testkit::pixels::{
    Rasterizer, assert_pixels, block_on, check_test_triangle, draw_test_triangle, gpu,
};

/// The native rasterizers this run draws on: both, or the one `cargo xtask test` names
/// (`DECISIONS.md`, "Test speed").
fn native() -> Vec<Rasterizer> {
    engine_testkit::pixels::native_rasterizers()
}

fn orange() -> Color {
    Color::srgb8(255, 128, 0, 255)
}

#[test]
fn the_pinned_rasterizers_are_the_ones_used() {
    for r in native() {
        let gpu = gpu(r).unwrap_or_else(|e| panic!("{e}"));
        let info = gpu.adapter.get_info();
        assert_eq!(info.device_type, wgpu::DeviceType::Cpu, "{info:?}");
    }
}

#[test]
fn native_devices_open_with_their_adapters_own_limits() {
    for r in native() {
        let gpu = gpu(r).unwrap();
        let limits = gpu.device.limits();
        assert_eq!(limits, gpu.adapter.limits(), "{r:?}");
        assert!(limits.max_storage_buffers_per_shader_stage > 0, "{r:?}");
        assert!(limits.max_storage_textures_per_shader_stage > 0, "{r:?}");
        assert!(limits.max_compute_workgroups_per_dimension > 0, "{r:?}");
        assert!(limits.max_texture_dimension_2d >= 4096, "{r:?}");
    }
}

#[test]
fn compute_fills_a_storage_buffer_and_a_storage_texture_natively() {
    for r in native() {
        let gpu = gpu(r).unwrap();
        let words = block_on(common::compute_buffer(&gpu));
        let wanted: Vec<u32> = (0..256).map(|i| i * i + 7).collect();
        assert_eq!(words, wanted, "{r:?}");
        let texels = block_on(common::compute_texture(&gpu));
        assert_eq!(texels, common::compute_texture_expected(), "{r:?}");
    }
}

#[test]
fn a_target_copies_into_part_of_another() {
    for r in native() {
        let gpu = gpu(r).unwrap();
        let tile = Target::new(&gpu, (4, 2));
        tile.clear(&gpu, orange());
        let big = Target::new(&gpu, (8, 4));
        big.clear(&gpu, Color::BLACK);
        big.copy_from(&gpu, &tile, (3, 1)).unwrap();
        let rgba = block_on(read_rgba(&gpu, &big)).unwrap();
        for (i, pixel) in rgba.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % 8, i / 8);
            let inside = (3..7).contains(&x) && (1..3).contains(&y);
            let want = if inside {
                [255, 128, 0, 255]
            } else {
                [0, 0, 0, 255]
            };
            assert_eq!(pixel, &want, "{r:?} ({x}, {y})");
        }
        let error = big.copy_from(&gpu, &tile, (6, 0)).unwrap_err();
        assert!(error.contains("doesn't fit"), "{error}");
    }
}

#[test]
fn a_cleared_target_reads_back_its_color_with_unaligned_rows() {
    for r in native() {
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
    for r in native() {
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
    for r in native() {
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
    for r in native() {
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
    for r in native() {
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
        pen: None,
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
        pen: None,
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
        pen: None,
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
    for r in native() {
        let gpu = gpu(r).unwrap();
        let limit = Renderer::page_limit(&gpu);
        // Natively, the device's own limit (`DECISIONS.md`, "Web-era caps come off native").
        assert_eq!(limit, gpu.device.limits().max_texture_dimension_2d);
        assert!(limit >= MAX_PAGE);
    }
}

#[test]
fn an_image_bigger_than_the_usual_page_loads_natively() {
    use engine_render::atlas::AtlasBuilder;
    use engine_render::image::Image;
    use engine_render::scene::TextureId;
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    let mut atlas = AtlasBuilder::new(0);
    atlas.add(
        TextureId(7),
        Image::new((5000, 4), vec![255; 5000 * 4 * 4]).unwrap(),
    );
    renderer.load_atlas(&gpu, &atlas).unwrap();
    assert!(renderer.region(TextureId(7)).is_some());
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
    for r in native() {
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

/// Recorded on Oct 31, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe.
#[cfg(feature = "runtime-text")]
const RUNTIME_TEXT_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x52dfc9cf523b6156),
    (Rasterizer::Lavapipe, 0x6e3db1d78ab1da7e),
];
#[cfg(feature = "runtime-text")]
const RUNTIME_TEXT_GOLDENS_MSAA: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x52dfc9cf523b6156),
    (Rasterizer::Lavapipe, 0x6e3db1d78ab1da7e),
];

#[cfg(feature = "runtime-text")]
fn draw_runtime_texts(r: Rasterizer, samples: u32) -> Vec<u8> {
    let gpu = gpu(r).unwrap();
    let mut renderer = common::renderer(&gpu, samples);
    common::add_runtime_texts(&mut renderer);
    let target = Target::new(&gpu, common::TEXT_SIZE);
    let stats = common::draw_runtime_text_scene(&gpu, &mut renderer, &target);
    let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
    let test = format!("runtime-text-{samples}x");
    common::check_runtime_text_scene(stats, &rgba).unwrap_or_else(|e| {
        panic!(
            "{r:?}: {e}{}",
            write_failure(&test, r, common::TEXT_SIZE, &rgba)
        )
    });
    rgba
}

#[cfg(feature = "runtime-text")]
#[test]
fn runtime_text_matches_its_goldens_with_and_without_msaa() {
    for r in native() {
        let single = draw_runtime_texts(r, 1);
        let msaa = draw_runtime_texts(r, 4);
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
}

#[cfg(feature = "runtime-text")]
#[test]
fn runtime_fonts_need_valid_bytes_and_free_ids() {
    use engine_render::renderer::Renderer;
    use engine_render::scene::TextId;
    use engine_render::text::{FontId, TextSpec};
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = Renderer::new(&gpu);
    assert!(
        renderer
            .add_runtime_font(FontId(1), b"no".to_vec())
            .is_err()
    );
    let noto = include_bytes!("../../../assets/fonts/NotoSans-Regular.ttf").to_vec();
    renderer.add_runtime_font(FontId(1), noto.clone()).unwrap();
    let err = renderer.add_runtime_font(FontId(1), noto).unwrap_err();
    assert!(err.contains("FontId(1)"), "{err}");
    renderer
        .set_text(TextId(1), TextSpec::new(FontId(1), "hi", 12.0))
        .unwrap();
    assert!(renderer.remove_text(TextId(1)));
}

#[cfg(feature = "runtime-text")]
fn one_runtime_text(
    gpu: &engine_render::gpu::Gpu,
    string: &str,
    size: f32,
) -> engine_render::renderer::Renderer {
    use engine_render::renderer::Renderer;
    use engine_render::scene::TextId;
    use engine_render::text::{FontId, TextSpec};
    let mut renderer = Renderer::with_samples(gpu, 1).unwrap();
    let noto = include_bytes!("../../../assets/fonts/NotoSans-Regular.ttf").to_vec();
    renderer.add_runtime_font(FontId(1), noto).unwrap();
    renderer
        .set_text(TextId(1), TextSpec::new(FontId(1), string, size))
        .unwrap();
    renderer
}

#[cfg(feature = "runtime-text")]
fn text_node(scale: f64) -> engine_render::scene::Scene {
    use engine_render::scene::{Pass, Scene, TextId, Visual};
    use engine_render::transform::Transform;
    let mut scene = Scene::default();
    let mut at = Transform::at(2.0, 2.0);
    at.scale = (scale, scale);
    let visual = Visual::Text {
        text: TextId(1),
        tint: Color::WHITE,
    };
    scene.add(Pass::Screen, None, 0, visual, at);
    scene
}

#[cfg(feature = "runtime-text")]
#[test]
fn runtime_text_layouts_are_cached_per_bucket_and_freed_after_120_unused_frames() {
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = one_runtime_text(&gpu, "Hi", 10.0);
    let target = Target::new(&gpu, (64, 32));
    let viewport = (64.0, 32.0);
    let draw = |renderer: &mut engine_render::renderer::Renderer, scale: f64| {
        let frame = text_node(scale).frame(1.0, viewport);
        renderer.render(&gpu, &frame, viewport, &target, Color::BLACK)
    };
    // 10 px per em is bucket 16; at scale 4, 40 px per em is bucket 64.
    assert_eq!(draw(&mut renderer, 1.0).instances, 2);
    assert_eq!(renderer.cached_text_layouts(), 1);
    draw(&mut renderer, 4.0);
    assert_eq!(renderer.cached_text_layouts(), 2);
    draw(&mut renderer, 3.5);
    assert_eq!(
        renderer.cached_text_layouts(),
        2,
        "35 px per em is bucket 64 too"
    );
    for _ in 0..120 {
        draw(&mut renderer, 4.0);
    }
    assert_eq!(
        renderer.cached_text_layouts(),
        1,
        "the unused bucket is freed"
    );
}

#[cfg(feature = "runtime-text")]
#[test]
fn full_glyph_pages_are_cleared_once_a_frame_and_drawing_goes_on() {
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = one_runtime_text(&gpu, "ABCDEFGH", 30.0);
    // One 64-texel page holds only a few 32-texel-bucket glyphs.
    renderer.set_runtime_glyph_pages(64, 1);
    let target = Target::new(&gpu, (256, 64));
    let viewport = (256.0, 64.0);
    let frame = text_node(1.0).frame(1.0, viewport);
    let stats = renderer.render(&gpu, &frame, viewport, &target, Color::BLACK);
    assert_eq!(renderer.runtime_glyph_resets(), 1, "one reset, not a loop");
    assert!(stats.instances > 0 && stats.instances < 8, "{stats:?}");
    // New glyphs only fit if the full page is cleared again.
    use engine_render::scene::TextId;
    use engine_render::text::{FontId, TextSpec};
    let other = TextSpec::new(FontId(1), "IJKL", 30.0);
    renderer.set_text(TextId(1), other).unwrap();
    let stats = renderer.render(&gpu, &frame, viewport, &target, Color::BLACK);
    assert_eq!(renderer.runtime_glyph_resets(), 2);
    assert!(stats.instances > 0, "{stats:?}");
    renderer
        .set_text(TextId(1), TextSpec::new(FontId(1), "ABCDEFGH", 30.0))
        .unwrap();
    renderer.set_runtime_glyph_pages(1024, 4);
    let stats = renderer.render(&gpu, &frame, viewport, &target, Color::BLACK);
    assert_eq!(stats.instances, 8, "all glyphs fit again");
}

#[test]
fn cpu_timings_come_from_the_engines_clock() {
    use engine_render::renderer::Renderer;
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    let target = Target::new(&gpu, common::SIZE);
    common::draw_sprite_scene(&gpu, &mut renderer, &target);
    assert!(renderer.timings().is_none(), "no clock, no timings");
    renderer.set_clock(Box::new(common::SteppingClock::new(250_000)));
    common::draw_sprite_scene(&gpu, &mut renderer, &target);
    let t = renderer.timings().unwrap();
    // One read before the frame and one after each part: text, batch, upload, submit.
    assert_eq!(
        (t.text_ms, t.batch_ms, t.upload_ms, t.submit_ms, t.total_ms),
        (0.25, 0.25, 0.25, 0.25, 1.0)
    );
    assert_eq!(t.interval_ms, None, "the first timed frame has no interval");
    common::draw_sprite_scene(&gpu, &mut renderer, &target);
    assert_eq!(renderer.timings().unwrap().interval_ms, Some(1.25));
    let _: fn(&Renderer) -> Option<f64> = Renderer::frame_cost_ms;
}

#[test]
fn a_lost_device_is_noticed_and_rendering_on_it_never_panics() {
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 1);
        common::add_shapes(&gpu, &mut renderer);
        let target = Target::new(&gpu, common::SHAPE_SIZE);
        for _ in 0..3 {
            common::draw_shape_scene(&gpu, &mut renderer, &target);
        }
        assert!(!gpu.is_lost(), "{r:?}");
        gpu.device.destroy();
        // Frames drawn before anything polls the device: a host may not have noticed yet.
        // wgpu makes new resources invalid without an error once the device is lost, so GPU
        // timing's readback must not trip over them.
        for _ in 0..4 {
            common::draw_shape_scene(&gpu, &mut renderer, &target);
        }
        // wgpu reports the loss once the device's queued work is done (wgpu-core 30.0.1,
        // `Device::maintain`): wait for it (a destroyed device may report an error instead).
        let wait = wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(GPU_WAIT_LIMIT),
        };
        let _ = gpu.device.poll(wait);
        assert!(gpu.is_lost(), "{r:?}: noticed once its work is done");
        common::draw_shape_scene(&gpu, &mut renderer, &target);
        assert!(renderer.gpu_timings().is_none(), "{r:?}: GPU timing is off");
    }
}

#[test]
fn gpu_timings_name_each_pass_of_an_hdr_group_frame() {
    for r in native() {
        let gpu = gpu(r).unwrap();
        if !gpu
            .device
            .features()
            .contains(wgpu::Features::TIMESTAMP_QUERY)
        {
            continue;
        }
        let mut renderer = common::renderer(&gpu, 4);
        renderer.set_hdr(&gpu, true).unwrap();
        let target = Target::new(&gpu, common::GROUP_SIZE);
        for _ in 0..8 {
            common::draw_group_scene(&gpu, &mut renderer, &target);
        }
        let wait = wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(GPU_WAIT_LIMIT),
        };
        gpu.device.poll(wait).map_err(wait_error).unwrap();
        common::draw_group_scene(&gpu, &mut renderer, &target);
        let t = renderer.gpu_timings().expect("timings arrive");
        let labels: Vec<&str> = t.passes.iter().map(|(l, _)| l.as_str()).collect();
        // The same passes the frame's cost names, each once (repeats summed).
        let cost = renderer.last_frame_cost().unwrap();
        let mut named: Vec<&str> = Vec::new();
        for pass in &cost.passes {
            if !named.contains(&pass.label) {
                named.push(pass.label);
            }
        }
        assert_eq!(labels, named, "{r:?}");
        assert!(
            labels.contains(&"layer group") && labels.contains(&"scene"),
            "{r:?}"
        );
        let sum: f64 = t.passes.iter().map(|(_, ms)| ms).sum();
        assert!((sum - t.frame_ms).abs() < 1e-9, "{r:?}: {t:?}");
    }
}

#[test]
fn every_finished_frames_gpu_timings_can_be_taken_once() {
    for r in native() {
        let gpu = gpu(r).unwrap();
        if !gpu
            .device
            .features()
            .contains(wgpu::Features::TIMESTAMP_QUERY)
        {
            continue;
        }
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, common::SIZE);
        for _ in 0..6 {
            common::draw_sprite_scene(&gpu, &mut renderer, &target);
        }
        let wait = wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(GPU_WAIT_LIMIT),
        };
        gpu.device.poll(wait).map_err(wait_error).unwrap();
        common::draw_sprite_scene(&gpu, &mut renderer, &target);
        let taken = renderer.take_gpu_timings();
        assert!(
            taken.len() >= 2,
            "{r:?}: several finished frames, not just the latest: {}",
            taken.len()
        );
        assert!(taken.len() <= 7, "{r:?}: at most one a frame");
        assert_eq!(
            taken.last().cloned(),
            renderer.gpu_timings(),
            "{r:?}: the latest last"
        );
        assert!(
            renderer.take_gpu_timings().is_empty(),
            "{r:?}: each taken once"
        );
    }
}

#[test]
fn gpu_timings_arrive_where_the_adapter_has_timestamps() {
    for r in native() {
        let gpu = gpu(r).unwrap();
        let has = gpu
            .device
            .features()
            .contains(wgpu::Features::TIMESTAMP_QUERY);
        let inside = gpu
            .device
            .features()
            .contains(wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES);
        eprintln!("{r:?}: timestamps {has}, inside passes {inside}");
        let mut renderer = common::renderer(&gpu, 1);
        common::add_shapes(&gpu, &mut renderer);
        renderer.set_clock(Box::new(common::SteppingClock::new(250_000)));
        let target = Target::new(&gpu, common::SHAPE_SIZE);
        for _ in 0..8 {
            common::draw_shape_scene(&gpu, &mut renderer, &target);
        }
        // Timings come back asynchronously, once the GPU has finished a frame: wait for it, so
        // the check doesn't race the rasterizer, and let one more frame take them in.
        let wait = wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(GPU_WAIT_LIMIT),
        };
        gpu.device.poll(wait).map_err(wait_error).unwrap();
        common::draw_shape_scene(&gpu, &mut renderer, &target);
        match renderer.gpu_timings() {
            Some(t) => {
                assert!(has, "{r:?}");
                assert!(t.frame_ms > 0.0, "{r:?}: {t:?}");
                if inside {
                    assert!(t.sprites_ms > 0.0 && t.meshes_ms > 0.0, "{r:?}: {t:?}");
                }
                assert_eq!(renderer.frame_cost_ms(), Some(t.frame_ms));
                // Each pass by its cost label; the frame is their sum.
                let labels: Vec<&str> = t.passes.iter().map(|(l, _)| l.as_str()).collect();
                assert_eq!(labels, ["frame"], "{r:?}: an 8-bit frame without groups");
                let sum: f64 = t.passes.iter().map(|(_, ms)| ms).sum();
                assert!((sum - t.frame_ms).abs() < 1e-9, "{r:?}: {t:?}");
            }
            None => {
                assert!(!has, "{r:?} has timestamps but no GPU timings arrived");
                let interval = renderer.timings().unwrap().interval_ms;
                assert_eq!(renderer.frame_cost_ms(), interval);
            }
        }
        renderer.set_gpu_timing(false);
        for _ in 0..8 {
            common::draw_shape_scene(&gpu, &mut renderer, &target);
        }
        assert!(renderer.gpu_timings().is_none(), "{r:?}: turned off");
    }
}

#[test]
fn the_overlay_needs_a_baked_font() {
    use engine_render::renderer::{Corner, Overlay};
    use engine_render::text::FontId;
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    let overlay = |font| {
        Some(Overlay {
            font,
            size: 8.0,
            corner: Corner::BottomRight,
        })
    };
    let err = renderer.set_overlay(overlay(FontId(9))).unwrap_err();
    assert!(err.contains("FontId(9)"), "{err}");
    renderer.set_overlay(None).unwrap();
    assert!(renderer.overlay_text().is_none());
}

/// Recorded on Oct 31, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe.
const OVERLAY_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0xbcc3f482377ab29b),
    (Rasterizer::Lavapipe, 0x72ab9c7ca3b27055),
];

#[test]
fn the_overlay_shows_timings_draws_and_the_target_size() {
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, common::SIZE);
        common::draw_overlay_scene(&gpu, &mut renderer, &target);
        assert_eq!(renderer.overlay_text(), Some(common::OVERLAY_TEXT));
        let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
        common::check_overlay_scene(&rgba).unwrap_or_else(|e| {
            panic!(
                "{r:?}: {e}{}",
                write_failure("overlay", r, common::SIZE, &rgba)
            )
        });
        assert_pixels("overlay", r, target.size, &rgba, &OVERLAY_GOLDENS);
    }
}

/// Recorded on Oct 31, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe.
const PRESENT_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x9e5e07723fd87470),
    (Rasterizer::Lavapipe, 0xe9550a86425ab499),
];

#[test]
fn presenting_letterboxes_and_upscales_into_the_surface() {
    for r in native() {
        let gpu = gpu(r).unwrap();
        let surface = common::present_scene(&gpu, wgpu::TextureFormat::Rgba8UnormSrgb);
        let rgba = block_on(read_rgba(&gpu, &surface)).unwrap();
        common::check_presented(&rgba).unwrap_or_else(|e| {
            panic!(
                "{r:?}: {e}{}",
                write_failure("present", r, common::SURFACE, &rgba)
            )
        });
        assert_pixels("present", r, common::SURFACE, &rgba, &PRESENT_GOLDENS);
        // A surface without sRGB gets the same picture: the presenter encodes it.
        let plain = common::present_scene(&gpu, wgpu::TextureFormat::Rgba8Unorm);
        let plain = block_on(read_rgba(&gpu, &plain)).unwrap();
        let worst = rgba.iter().zip(&plain).map(|(a, b)| a.abs_diff(*b)).max();
        assert!(worst <= Some(1), "{r:?}: off by {worst:?}");
    }
}

#[test]
fn the_pinned_rasterizers_render_hdr_and_renderers_start_with_it_on() {
    use engine_render::renderer::{Renderer, hdr_support};
    for r in native() {
        let gpu = gpu(r).unwrap();
        for samples in [1, 4] {
            hdr_support(&gpu, samples).unwrap_or_else(|e| panic!("{r:?}: {e}"));
        }
        let mut renderer = Renderer::new(&gpu);
        assert!(renderer.hdr(), "{r:?}");
        renderer.set_hdr(&gpu, false).unwrap();
        assert!(!renderer.hdr());
        renderer.set_hdr(&gpu, true).unwrap();
        assert!(renderer.hdr());
    }
}

#[test]
fn layer_groups_are_checked_when_set() {
    use engine_render::groups::LayerGroup;
    use engine_render::renderer::Renderer;
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = Renderer::new(&gpu);
    assert!(renderer.groups().is_empty());
    let overlapping = vec![LayerGroup::new(0..=5), LayerGroup::new(5..=9)];
    let err = renderer.set_groups(overlapping).unwrap_err();
    assert!(err.contains("overlap"), "{err}");
    let mut far = LayerGroup::new(-9..=-1);
    far.scale = 0.53;
    renderer
        .set_groups(vec![LayerGroup::new(0..=5), far])
        .unwrap();
    let scales: Vec<f64> = renderer.groups().iter().map(|g| g.scale).collect();
    assert_eq!(scales, [0.5, 1.0], "sorted and rounded");
    renderer.set_groups(Vec::new()).unwrap();
    assert!(renderer.groups().is_empty());
}

/// Recorded on Oct 31, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe.
const GROUP_GOLDENS_HDR: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0xb525899923bbb797),
    (Rasterizer::Lavapipe, 0x04e2da728bc450c0),
];
const GROUP_GOLDENS_8BIT: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x5eba300450038a2b),
    (Rasterizer::Lavapipe, 0x4c3269966ab02824),
];

/// Whether HDR is on, the golden's name and the goldens.
type Mode<'a> = (bool, &'a str, &'a [(Rasterizer, u64)]);

#[test]
fn layer_groups_match_their_goldens_in_hdr_and_8_bit() {
    let modes: [Mode; 2] = [
        (true, "groups-hdr", &GROUP_GOLDENS_HDR),
        (false, "groups-8bit", &GROUP_GOLDENS_8BIT),
    ];
    for r in native() {
        for (hdr, name, goldens) in modes {
            let gpu = gpu(r).unwrap();
            let mut renderer = common::renderer(&gpu, 4);
            renderer.set_hdr(&gpu, hdr).unwrap();
            let target = Target::new(&gpu, common::GROUP_SIZE);
            let stats = common::draw_group_scene(&gpu, &mut renderer, &target);
            let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
            common::check_group_scene(stats, &rgba).unwrap_or_else(|e| {
                panic!(
                    "{r:?} {name}: {e}{}",
                    write_failure(name, r, common::GROUP_SIZE, &rgba)
                )
            });
            assert_pixels(name, r, target.size, &rgba, goldens);
        }
    }
}

/// Recorded on Oct 31, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe.
const LOOK_GOLDENS_HDR: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x745219cf1c4207aa),
    (Rasterizer::Lavapipe, 0xd1c77bb7da64a62c),
];
const LOOK_GOLDENS_8BIT: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0xb25f7a5a410aaa88),
    (Rasterizer::Lavapipe, 0x25291e92827096dc),
];

#[test]
fn blur_and_fog_match_their_goldens_in_hdr_and_8_bit() {
    let modes: [Mode; 2] = [
        (true, "look-hdr", &LOOK_GOLDENS_HDR),
        (false, "look-8bit", &LOOK_GOLDENS_8BIT),
    ];
    for r in native() {
        for (hdr, name, goldens) in modes {
            let gpu = gpu(r).unwrap();
            let mut renderer = common::renderer(&gpu, 4);
            renderer.set_hdr(&gpu, hdr).unwrap();
            let target = Target::new(&gpu, common::LOOK_SIZE);
            let stats = common::draw_look_scene(&gpu, &mut renderer, &target, 0.5);
            let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
            common::check_look_scene(stats, &rgba).unwrap_or_else(|e| {
                panic!(
                    "{r:?} {name}: {e}{}",
                    write_failure(name, r, common::LOOK_SIZE, &rgba)
                )
            });
            assert_pixels(name, r, target.size, &rgba, goldens);
        }
    }
}

/// A full-scale blurred group gets MSAA at its own size (the output's plus the guard band),
/// frame after frame.
#[test]
fn a_full_scale_blurred_group_draws_with_msaa_frame_after_frame() {
    for r in native() {
        for hdr in [true, false] {
            let gpu = gpu(r).unwrap();
            let mut renderer = common::renderer(&gpu, 4);
            renderer.set_hdr(&gpu, hdr).unwrap();
            let target = Target::new(&gpu, common::LOOK_SIZE);
            for frame in 0..2 {
                let stats = common::draw_look_scene(&gpu, &mut renderer, &target, 1.0);
                let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
                common::check_look_scene(stats, &rgba)
                    .unwrap_or_else(|e| panic!("{r:?} hdr {hdr} frame {frame}: {e}"));
            }
        }
    }
}

#[test]
fn meshes_and_text_are_fogged_like_sprites() {
    for r in native() {
        for hdr in [true, false] {
            let gpu = gpu(r).unwrap();
            let mut renderer = common::renderer(&gpu, 4);
            renderer.set_hdr(&gpu, hdr).unwrap();
            common::add_fogged_kinds(&gpu, &mut renderer);
            let target = Target::new(&gpu, common::LOOK_SIZE);
            let mut drawn = Vec::new();
            for fogged in [false, true] {
                common::draw_fogged_kinds(&gpu, &mut renderer, &target, fogged);
                drawn.push(block_on(read_rgba(&gpu, &target)).unwrap());
            }
            common::check_fogged_kinds(&drawn[0], &drawn[1])
                .unwrap_or_else(|e| panic!("{r:?} hdr {hdr}: {e}"));
        }
    }
}

#[test]
fn a_flashed_groups_meshes_and_text_turn_the_flash_colour() {
    // `DECISIONS.md`, "3c step 2, flash": inherited, mixed after lighting and fog.
    use engine_render::scene::Flash;
    let red = Flash {
        color: Color::linear(1.0, 0.0, 0.0, 1.0),
        amount: 1.0,
    };
    for r in native() {
        for hdr in [true, false] {
            let gpu = gpu(r).unwrap();
            let mut renderer = common::renderer(&gpu, 4);
            renderer.set_hdr(&gpu, hdr).unwrap();
            common::add_fogged_kinds(&gpu, &mut renderer);
            let target = Target::new(&gpu, common::LOOK_SIZE);
            let mut drawn = Vec::new();
            for flash in [None, Some(red)] {
                common::draw_flashed_kinds(&gpu, &mut renderer, &target, flash);
                drawn.push(block_on(read_rgba(&gpu, &target)).unwrap());
            }
            common::check_flashed_kinds(&drawn[0], &drawn[1])
                .unwrap_or_else(|e| panic!("{r:?} hdr {hdr}: {e}"));
        }
    }
}

#[test]
fn a_screen_flash_lights_the_world_and_leaves_the_ui() {
    // `DECISIONS.md`, "3c step 2, flash": light added before the final pass, in 8-bit too.
    use engine_render::scene::ScreenFlash;
    let flash = ScreenFlash {
        color: Color::WHITE,
        amount: 0.25,
    };
    for r in native() {
        for hdr in [true, false] {
            let gpu = gpu(r).unwrap();
            let mut renderer = common::renderer(&gpu, 4);
            renderer.set_hdr(&gpu, hdr).unwrap();
            common::add_fogged_kinds(&gpu, &mut renderer);
            let target = Target::new(&gpu, common::LOOK_SIZE);
            let mut drawn = Vec::new();
            for f in [ScreenFlash::OFF, flash] {
                common::draw_screen_flash(&gpu, &mut renderer, &target, f);
                drawn.push(block_on(read_rgba(&gpu, &target)).unwrap());
            }
            common::check_screen_flash(&drawn[0], &drawn[1])
                .unwrap_or_else(|e| panic!("{r:?} hdr {hdr}: {e}"));
        }
    }
}

/// Recorded on Oct 31, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe.
const LIT_GOLDENS_HDR: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x9e5b9b526b5d170c),
    (Rasterizer::Lavapipe, 0x9c6f4835f75ed24f),
];
const LIT_GOLDENS_8BIT: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0xa339baed04064b8d),
    (Rasterizer::Lavapipe, 0x7e65b257600e5003),
];

#[test]
fn lighting_matches_its_goldens_in_hdr_and_8_bit() {
    let modes: [Mode; 2] = [
        (true, "lit-hdr", &LIT_GOLDENS_HDR),
        (false, "lit-8bit", &LIT_GOLDENS_8BIT),
    ];
    for r in native() {
        for (hdr, name, goldens) in modes {
            let gpu = gpu(r).unwrap();
            let mut renderer = common::renderer(&gpu, 4);
            renderer.set_hdr(&gpu, hdr).unwrap();
            let target = Target::new(&gpu, common::LIT_SIZE);
            let stats = common::draw_lit_scene(&gpu, &mut renderer, &target);
            let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
            common::check_lit_scene(stats, &rgba).unwrap_or_else(|e| {
                panic!(
                    "{r:?} {name}: {e}{}",
                    write_failure(name, r, common::LIT_SIZE, &rgba)
                )
            });
            assert_pixels(name, r, target.size, &rgba, goldens);
        }
    }
}

/// Lights draw through their group's view: the lit scene in one full-scale layer group is the
/// lit scene without groups.
#[test]
fn lights_in_a_layer_group_light_the_same() {
    use engine_render::groups::LayerGroup;
    for r in native() {
        for hdr in [true, false] {
            let gpu = gpu(r).unwrap();
            let mut drawn = Vec::new();
            for groups in [vec![], vec![LayerGroup::new(-10..=10)]] {
                let mut renderer = common::renderer(&gpu, 4);
                renderer.set_hdr(&gpu, hdr).unwrap();
                renderer.set_groups(groups).unwrap();
                let target = Target::new(&gpu, common::LIT_SIZE);
                common::draw_lit_scene(&gpu, &mut renderer, &target);
                drawn.push(block_on(read_rgba(&gpu, &target)).unwrap());
            }
            assert!(drawn[0] == drawn[1], "{r:?} hdr {hdr}");
        }
    }
}

/// Recorded on Oct 31, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe.
const SIX_WAY_GOLDENS_HDR: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x5ca64fd7653fe7f5),
    (Rasterizer::Lavapipe, 0x64836e815580bf36),
];
const SIX_WAY_GOLDENS_8BIT: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x59ab416785182b9b),
    (Rasterizer::Lavapipe, 0xdffbb8e7648dafec),
];

#[test]
fn normal_art_lights_as_six_way_art_under_3bs_lights_whatever_its_height() {
    // Under 3b's half-axis samples, a normal and six-way maps painted from it agree. A height must
    // not read as back light (`DECISIONS.md`, "3b-GI M7, normal art").
    for r in native() {
        let gpu = gpu(r).unwrap();
        let draw = |normal: bool| {
            let mut renderer = common::renderer(&gpu, 1);
            let target = Target::new(&gpu, common::SIX_SIZE);
            common::draw_normal_or_six_way_sphere(&gpu, &mut renderer, &target, normal);
            block_on(read_rgba(&gpu, &target)).unwrap()
        };
        let (six, normal) = (draw(false), draw(true));
        let worst = six
            .iter()
            .zip(&normal)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        assert!(worst <= 2, "{r:?}: {worst} levels apart");
        let lit = six.chunks(4).filter(|p| p[0] > 40).count();
        assert!(
            lit > 50,
            "{r:?}: the sphere should be lit, {lit} texels are"
        );
    }
}

#[test]
fn six_way_light_maps_match_their_goldens_in_hdr_and_8_bit() {
    let modes: [Mode; 2] = [
        (true, "six-way-hdr", &SIX_WAY_GOLDENS_HDR),
        (false, "six-way-8bit", &SIX_WAY_GOLDENS_8BIT),
    ];
    for r in native() {
        for (hdr, name, goldens) in modes {
            let gpu = gpu(r).unwrap();
            let mut renderer = common::renderer(&gpu, 4);
            renderer.set_hdr(&gpu, hdr).unwrap();
            let target = Target::new(&gpu, common::SIX_SIZE);
            let stats = common::draw_six_way_scene(&gpu, &mut renderer, &target);
            let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
            common::check_six_way_scene(stats, &rgba).unwrap_or_else(|e| {
                panic!(
                    "{r:?} {name}: {e}{}",
                    write_failure(name, r, common::SIX_SIZE, &rgba)
                )
            });
            assert_pixels(name, r, target.size, &rgba, goldens);
        }
    }
}

/// Recorded on Oct 31, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe.
const BLOOM_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0xd5d3e4385b3a1f0a),
    (Rasterizer::Lavapipe, 0x7c0bab22daba0f6d),
];

#[test]
fn bloom_matches_its_golden_in_hdr() {
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 4);
        renderer.set_hdr(&gpu, true).unwrap();
        let target = Target::new(&gpu, common::BLOOM_SIZE);
        common::draw_bloom_scene(&gpu, &mut renderer, &target, true);
        let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
        common::check_bloom_scene(&rgba).unwrap_or_else(|e| {
            panic!(
                "{r:?}: {e}{}",
                write_failure("bloom", r, common::BLOOM_SIZE, &rgba)
            )
        });
        assert_pixels("bloom", r, target.size, &rgba, &BLOOM_GOLDENS);
    }
}

/// Bloom is HDR only: in 8-bit the frame is the same with it on as off.
#[test]
fn bloom_leaves_8_bit_alone() {
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut drawn = Vec::new();
        for on in [false, true] {
            let mut renderer = common::renderer(&gpu, 4);
            let target = Target::new(&gpu, common::BLOOM_SIZE);
            common::draw_bloom_scene(&gpu, &mut renderer, &target, on);
            drawn.push(block_on(read_rgba(&gpu, &target)).unwrap());
        }
        assert!(drawn[0] == drawn[1], "{r:?}");
    }
}

/// Recorded on Oct 31, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe.
const FINISH_GOLDENS_HDR: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x7388a323523550d5),
    (Rasterizer::Lavapipe, 0xff96a1034be3b23d),
];
const FINISH_GOLDENS_8BIT: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x3e838699515efb2f),
    (Rasterizer::Lavapipe, 0x6f7e79291e3eaa23),
];

#[test]
fn the_final_pass_matches_its_goldens_in_hdr_and_8_bit() {
    let modes: [Mode; 2] = [
        (true, "finish-hdr", &FINISH_GOLDENS_HDR),
        (false, "finish-8bit", &FINISH_GOLDENS_8BIT),
    ];
    for r in native() {
        for (hdr, name, goldens) in modes {
            let gpu = gpu(r).unwrap();
            let mut renderer = common::renderer(&gpu, 4);
            renderer.set_hdr(&gpu, hdr).unwrap();
            let target = Target::new(&gpu, common::FINISH_SIZE);
            common::draw_finish_scene(&gpu, &mut renderer, &target);
            let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
            common::check_finish_scene(hdr, &rgba).unwrap_or_else(|e| {
                panic!(
                    "{r:?} {name}: {e}{}",
                    write_failure(name, r, common::FINISH_SIZE, &rgba)
                )
            });
            assert_pixels(name, r, target.size, &rgba, goldens);
        }
    }
}

/// Recorded on Nov 1, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe: the `Rgba16Float`
/// bytes.
const HDR_OUTPUT_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x623a468ad812029b),
    (Rasterizer::Lavapipe, 0x35a4183f9152d3e3),
];

#[test]
fn hdr_output_lifts_highlights_by_the_eetf_and_keeps_the_ui_at_paper_white() {
    use engine_render::gpu::{HDR_OUTPUT_FORMAT, read_pixels};
    use engine_testkit::pixels::check_preview;
    let name = "hdr-output";
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 4);
        renderer.set_hdr(&gpu, true).unwrap();
        renderer
            .set_hdr_output(&gpu, Some(common::HDR_LEVELS))
            .unwrap();
        let target = Target::with_format(&gpu, common::FINISH_SIZE, HDR_OUTPUT_FORMAT);
        common::draw_finish_scene(&gpu, &mut renderer, &target);
        let bytes = block_on(read_pixels(&gpu, &target)).unwrap();
        let pixels = common::halves(&bytes);
        let preview = common::preview(&pixels);
        common::check_hdr_output(&pixels).unwrap_or_else(|e| {
            panic!(
                "{r:?} {name}: {e}{}",
                write_failure(name, r, common::FINISH_SIZE, &preview)
            )
        });
        let size = common::FINISH_SIZE;
        if let Err(e) = check_preview(name, r, size, &bytes, &preview, &HDR_OUTPUT_GOLDENS) {
            panic!("{e}");
        }
    }
}

/// Recorded on Nov 1, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe.
const HDR_PRESENT_GOLDENS_SCRGB: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x9de30e07a44c509f),
    (Rasterizer::Lavapipe, 0x9de30e07a44c509f),
];
const HDR_PRESENT_GOLDENS_HDR10: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x61fe05e3d7ed732b),
    (Rasterizer::Lavapipe, 0x2ccb7c6c24e6d3de),
];

#[test]
fn hdr_presenting_encodes_scrgb_and_hdr10_with_the_bars_encoded_too() {
    use engine_render::hdr::Output;
    use engine_testkit::pixels::check_preview;
    for r in native() {
        let gpu = gpu(r).unwrap();
        for (output, name, goldens) in [
            (
                Output::Scrgb,
                "present-scrgb",
                &HDR_PRESENT_GOLDENS_SCRGB[..],
            ),
            (
                Output::Hdr10,
                "present-hdr10",
                &HDR_PRESENT_GOLDENS_HDR10[..],
            ),
        ] {
            let (bytes, pixels) = common::present_hdr(&gpu, output);
            common::check_present_hdr(output, &pixels)
                .unwrap_or_else(|e| panic!("{r:?} {name}: {e}"));
            let preview = common::preview(&pixels);
            let size = common::HDR_PRESENT_SIZE;
            if let Err(e) = check_preview(name, r, size, &bytes, &preview, goldens) {
                panic!("{e}");
            }
        }
        // SDR has no HDR presenter.
        assert!(
            engine_render::present::Presenter::hdr(&gpu, Output::Sdr, &common::HDR_LEVELS).is_err()
        );
    }
}

#[test]
fn hdr_output_needs_float_rendering() {
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    renderer.set_hdr(&gpu, false).unwrap();
    let error = renderer
        .set_hdr_output(&gpu, Some(common::HDR_LEVELS))
        .unwrap_err();
    assert!(error.contains("HDR"), "{error}");
    renderer.set_hdr_output(&gpu, None).unwrap();
    // On, then float rendering turned off: refused while the output is HDR.
    renderer.set_hdr(&gpu, true).unwrap();
    renderer
        .set_hdr_output(&gpu, Some(common::HDR_LEVELS))
        .unwrap();
    assert!(renderer.set_hdr(&gpu, false).is_err());
    assert_eq!(renderer.hdr_output(), Some(common::HDR_LEVELS));
}

#[test]
fn luts_are_checked_and_their_ids_are_unique() {
    use engine_render::lut::{Lut, LutId};
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    renderer.add_lut(&gpu, LutId(1), &Lut::identity(4)).unwrap();
    assert!(renderer.add_lut(&gpu, LutId(1), &Lut::identity(4)).is_err());
    assert!(renderer.remove_lut(LutId(1)));
    assert!(!renderer.remove_lut(LutId(1)));
    renderer.add_lut(&gpu, LutId(1), &Lut::identity(4)).unwrap();
}

/// Recorded on Oct 31, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe.
const MOTION_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0xfb0426e3c11777df),
    (Rasterizer::Lavapipe, 0x074a8ac91db7272e),
];

/// The motion scene with and without its distortions, in one renderer each.
fn draw_motion(r: Rasterizer, hdr: bool) -> [Vec<u8>; 2] {
    let gpu = gpu(r).unwrap();
    [true, false].map(|distorted| {
        let mut renderer = common::renderer(&gpu, 4);
        renderer.set_hdr(&gpu, hdr).unwrap();
        let target = Target::new(&gpu, common::MOTION_SIZE);
        common::draw_motion_scene(&gpu, &mut renderer, &target, distorted);
        block_on(read_rgba(&gpu, &target)).unwrap()
    })
}

#[test]
fn distortion_and_sway_match_their_golden_in_hdr() {
    for r in native() {
        let [with, without] = draw_motion(r, true);
        common::check_motion_scene(&with, &without).unwrap_or_else(|e| {
            panic!(
                "{r:?}: {e}{}",
                write_failure("motion", r, common::MOTION_SIZE, &with)
            )
        });
        assert_pixels("motion", r, common::MOTION_SIZE, &with, &MOTION_GOLDENS);
    }
}

/// Distortion is HDR only: in 8-bit the frame is the same with it as without.
#[test]
fn distortion_leaves_8_bit_alone() {
    for r in native() {
        let [with, without] = draw_motion(r, false);
        assert!(with == without, "{r:?}");
    }
}

/// Recorded on Oct 31, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe.
const MOTION_BLUR_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x50d484bdbf258586),
    (Rasterizer::Lavapipe, 0xf17774eb4082e2f8),
];

/// A motion blur scene with blur on and off, in one renderer each.
fn draw_motion_blur(r: Rasterizer, hdr: bool, pan: bool) -> [Vec<u8>; 2] {
    let gpu = gpu(r).unwrap();
    [true, false].map(|on| {
        let mut renderer = common::renderer(&gpu, 4);
        renderer.set_hdr(&gpu, hdr).unwrap();
        let target = Target::new(&gpu, common::BLUR_SIZE);
        common::draw_motion_blur_scene(&gpu, &mut renderer, &target, pan, on);
        block_on(read_rgba(&gpu, &target)).unwrap()
    })
}

#[test]
fn prewarming_makes_a_frames_pipelines_and_targets_and_leaves_no_trace() {
    use engine_render::bloom::Bloom;
    // `DECISIONS.md`, "3b-P gate, prewarming plan": the next scene drawn once offscreen, so its
    // first real frame makes nothing new, and timings and the frame cost don't see it.
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let viewport = (96.0, 64.0);
    let size = (96, 64);
    let plain = common::sprite_scene();
    let mut glowing = common::sprite_scene();
    glowing.teleport_bloom(Bloom::new(0.6, 0.8)).unwrap();
    let mut renderer = common::renderer(&gpu, 4);
    renderer.set_hdr(&gpu, true).unwrap();
    renderer.set_clock(Box::new(common::SteppingClock::new(1_000_000)));
    let target = Target::new(&gpu, size);
    for _ in 0..2 {
        renderer.render(
            &gpu,
            &plain.frame(1.0, viewport),
            viewport,
            &target,
            Color::BLACK,
        );
    }
    let before = (
        renderer.timings(),
        renderer.last_frame_cost().cloned(),
        renderer.pipeline_count(),
    );
    renderer.prewarm(&gpu, &glowing.frame(1.0, viewport), viewport, size);
    assert_eq!(renderer.timings(), before.0, "timings unchanged");
    assert_eq!(
        renderer.last_frame_cost().cloned(),
        before.1,
        "frame cost unchanged"
    );
    let warmed = (renderer.pipeline_count(), renderer.gpu_memory().targets);
    assert!(warmed.0 > before.2, "bloom's pipelines were made");
    renderer.render(
        &gpu,
        &glowing.frame(1.0, viewport),
        viewport,
        &target,
        Color::BLACK,
    );
    assert_eq!(
        (renderer.pipeline_count(), renderer.gpu_memory().targets),
        warmed,
        "the first real frame made nothing new"
    );
    // The CPU interval still runs from the last real frame (the stepping clock's reads only).
    assert!(renderer.timings().unwrap().interval_ms.is_some());
}

#[test]
fn motion_blur_can_be_turned_off_for_every_scene() {
    // A quality tier turns it off (`DECISIONS.md`, "3b-P gate, quality tiers in the API"): the
    // scene's motion blur is then ignored, with no motion passes or targets.
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let draw = |allowed: bool, on: bool| {
        let mut renderer = common::renderer(&gpu, 4);
        assert!(renderer.motion_blur(), "on by default where supported");
        renderer.set_motion_blur(allowed).unwrap();
        assert_eq!(renderer.motion_blur(), allowed);
        let target = Target::new(&gpu, common::BLUR_SIZE);
        common::draw_motion_blur_scene(&gpu, &mut renderer, &target, false, on);
        let cost = renderer.last_frame_cost().unwrap().clone();
        (block_on(read_rgba(&gpu, &target)).unwrap(), cost)
    };
    let (blurred, with) = draw(true, true);
    let (off, without) = draw(false, true);
    let (still, _) = draw(true, false);
    assert!(blurred != still, "the scene blurs when allowed");
    assert!(
        off == still,
        "turned off, it draws as if the scene had none"
    );
    let labels = |c: &engine_render::coverage::FrameCost| {
        c.passes.iter().filter(|p| p.label == "motion").count()
    };
    assert!(labels(&with) > 0 && labels(&without) == 0);
    assert!(without.memory < with.memory);
}

#[test]
fn native_adapters_are_the_native_tier_with_their_own_capabilities() {
    use engine_render::gpu::Tier;
    for r in native() {
        let gpu = gpu(r).unwrap();
        assert_eq!(gpu.tier(), Tier::Native, "{r:?}");
        let caps = gpu.capabilities();
        let features = gpu.device.features();
        assert_eq!(caps.tier, Tier::Native);
        assert!(caps.compute, "{r:?}: native adapters run compute shaders");
        assert!(caps.float_targets, "{r:?}");
        // GI's inject pass (`DECISIONS.md`, "3b-GI M2"): one pass for all its targets, and
        // emission in Rgba16Float.
        assert!(caps.independent_blend, "{r:?}");
        assert!(caps.half_float_targets, "{r:?}");
        assert_eq!(
            caps.timestamps,
            features.contains(wgpu::Features::TIMESTAMP_QUERY)
        );
        assert_eq!(
            caps.bc,
            features.contains(wgpu::Features::TEXTURE_COMPRESSION_BC)
        );
        assert_eq!(
            caps.astc,
            features.contains(wgpu::Features::TEXTURE_COMPRESSION_ASTC)
        );
        assert_eq!(
            caps.etc2,
            features.contains(wgpu::Features::TEXTURE_COMPRESSION_ETC2)
        );
        assert_eq!(
            caps.color_attachments,
            gpu.device.limits().max_color_attachments
        );
    }
}

#[test]
fn the_native_tier_has_motion_blur() {
    for r in native() {
        let gpu = gpu(r).unwrap();
        assert!(common::renderer(&gpu, 1).motion_blur_supported(), "{r:?}");
    }
}

#[test]
fn motion_blur_matches_its_golden() {
    for r in native() {
        let [with, without] = draw_motion_blur(r, true, false);
        common::check_motion_blur_scene(&with, &without).unwrap_or_else(|e| {
            panic!(
                "{r:?}: {e}{}",
                write_failure("motion-blur", r, common::BLUR_SIZE, &with)
            )
        });
        assert_pixels(
            "motion-blur",
            r,
            common::BLUR_SIZE,
            &with,
            &MOTION_BLUR_GOLDENS,
        );
    }
}

#[test]
fn motion_blur_works_in_8_bit_and_follows_the_camera() {
    for r in native() {
        let [with, without] = draw_motion_blur(r, false, false);
        common::check_motion_blur_scene(&with, &without)
            .unwrap_or_else(|e| panic!("{r:?} 8-bit: {e}"));
        let [with, without] = draw_motion_blur(r, true, true);
        common::check_panned_blur(&with, &without).unwrap_or_else(|e| panic!("{r:?} pan: {e}"));
    }
}

/// Recorded on Oct 31, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe.
const OVERDRAW_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0xe02ff0dbaf193832),
    (Rasterizer::Lavapipe, 0xe02ff0dbaf193832),
];

#[test]
fn the_overdraw_view_counts_layers_and_matches_its_golden() {
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 4);
        assert!(!renderer.overdraw_view());
        renderer.set_overdraw_view(true);
        let target = Target::new(&gpu, common::OVERDRAW_SIZE);
        common::draw_overdraw_scene(&gpu, &mut renderer, &target);
        let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
        common::check_overdraw_scene(&rgba).unwrap_or_else(|e| {
            panic!(
                "{r:?}: {e}{}",
                write_failure("overdraw", r, common::OVERDRAW_SIZE, &rgba)
            )
        });
        assert_pixels("overdraw", r, target.size, &rgba, &OVERDRAW_GOLDENS);
    }
}

#[test]
fn the_cpu_report_agrees_with_the_overdraw_view() {
    use engine_render::coverage::CoverageSettings;
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    let target = Target::new(&gpu, common::OVERDRAW_SIZE);
    let scene = common::draw_overdraw_scene(&gpu, &mut renderer, &target);
    let settings = CoverageSettings {
        scale: 1.0,
        ..CoverageSettings::DEFAULT
    };
    let frame = scene.frame(1.0, (64.0, 32.0));
    let report = renderer.coverage(&frame, (64.0, 32.0), &settings);
    let at = |x: u32| report.counts[(12 * 64 + x) as usize];
    assert_eq!(
        [at(6), at(12), at(18), at(22), at(28), at(40)],
        [1, 2, 3, 2, 1, 0]
    );
    assert_eq!(report.peak, 3);
    // The first square is mostly under the others: only x 4 to 10 of it shows.
    assert!((report.items[0].contribution - 6.0 * 16.0 / 2048.0).abs() < 1e-9);
}

#[test]
fn the_last_frames_cost_lists_its_passes_and_target_memory() {
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = common::renderer(&gpu, 4);
    assert!(renderer.last_frame_cost().is_none());
    let target = Target::new(&gpu, common::SIZE);
    common::draw_sprite_scene(&gpu, &mut renderer, &target);
    let cost = renderer.last_frame_cost().unwrap();
    // 8-bit without groups: one pass straight into the target, through its 4x MSAA target.
    let (w, h) = common::SIZE;
    assert_eq!(cost.passes.len(), 1);
    let pass = &cost.passes[0];
    assert_eq!(
        (pass.label, pass.size, pass.samples, pass.attachments),
        ("frame", (w, h), 4, 1)
    );
    assert_eq!(cost.pixels, (w * h * 4) as u64);
    assert_eq!(
        cost.memory,
        (w * h * 4 * 4) as u64,
        "the MSAA target, 4 bytes a sample"
    );

    let mut renderer = common::renderer(&gpu, 4);
    renderer.set_hdr(&gpu, true).unwrap();
    let target = Target::new(&gpu, common::GROUP_SIZE);
    common::draw_group_scene(&gpu, &mut renderer, &target);
    let cost = renderer.last_frame_cost().unwrap();
    let labels: Vec<&str> = cost.passes.iter().map(|p| p.label).collect();
    assert_eq!(
        labels,
        [
            "layer group",
            "layer group",
            "layer group",
            "scene",
            "frame"
        ]
    );
    // The far group is drawn at half size without MSAA.
    let (gw, gh) = common::GROUP_SIZE;
    assert_eq!(
        (cost.passes[0].size, cost.passes[0].samples),
        ((gw / 2, gh / 2), 1)
    );
    let pixels: u64 = cost
        .passes
        .iter()
        .map(|p| (p.size.0 * p.size.1 * p.samples * p.attachments) as u64)
        .sum();
    assert_eq!(cost.pixels, pixels);
    assert!(cost.memory > (gw * gh * 8) as u64, "half floats and more");
}

/// Recorded on Nov 1, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe.
const PEN_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x765020eef1afa9e3),
    (Rasterizer::Lavapipe, 0x1ac352c80fc0df77),
];

#[test]
fn the_pen_scene_matches_its_golden_and_boils() {
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 4);
        let target = Target::new(&gpu, common::PEN_SIZE);
        common::add_pen_shapes(&gpu, &mut renderer);
        common::draw_pen_scene(&gpu, &mut renderer, &target, 0.0);
        let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
        common::check_pen_scene(&rgba).unwrap_or_else(|e| {
            panic!(
                "{r:?}: {e}{}",
                write_failure("pen", r, common::PEN_SIZE, &rgba)
            )
        });
        assert_pixels("pen", r, target.size, &rgba, &PEN_GOLDENS);
        // The same moment draws the same (from the cached meshes); an eighth of a second later
        // the wobble is new.
        common::draw_pen_scene(&gpu, &mut renderer, &target, 0.0);
        assert_eq!(block_on(read_rgba(&gpu, &target)).unwrap(), rgba);
        common::draw_pen_scene(&gpu, &mut renderer, &target, 0.125);
        let boiled = block_on(read_rgba(&gpu, &target)).unwrap();
        assert_ne!(boiled, rgba, "{r:?}: the next boil frame");
        common::check_pen_scene(&boiled).unwrap();
    }
}

/// Recorded on Nov 1, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe.
const LETTERS_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0xa8628fae38d8846f),
    (Rasterizer::Lavapipe, 0x9ffcbe74c7516d5f),
];

#[test]
fn the_letters_scene_matches_its_golden() {
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 4);
        let target = Target::new(&gpu, common::LETTERS_SIZE);
        common::draw_letters_scene(&gpu, &mut renderer, &target);
        let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
        common::check_letters_scene(&rgba).unwrap_or_else(|e| {
            panic!(
                "{r:?}: {e}{}",
                write_failure("letters", r, common::LETTERS_SIZE, &rgba)
            )
        });
        assert_pixels("letters", r, target.size, &rgba, &LETTERS_GOLDENS);
    }
}

/// Recorded on Nov 1, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe: the packed scene from
/// each compressed format the rasterizer has. The BC7 hashes re-recorded on Nov 12, 2026, after
/// the fixture was re-packed on the RTX 5070 Ti machine (`DECISIONS.md`, "3c-A signed off"). Both take BC7 and neither takes ASTC (as the test
/// logs), so ASTC is covered on SwiftShader (`tests/browser_look.rs`).
const PACKED_GOLDENS_BC7: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x48d796aced3b130b),
    (Rasterizer::Lavapipe, 0xdecafcc71c41708a),
];
const PACKED_GOLDENS_ASTC: [(Rasterizer, u64); 0] = [];
/// No native test rasterizer takes ETC2 (WARP and lavapipe, probed Nov 1).
const PACKED_GOLDENS_ETC2: [(Rasterizer, u64); 0] = [];

/// The most a channel of the packed scene may differ from the runtime atlas's when its pages
/// are block-compressed: the worst measured with bc7enc (Nov 1, WARP), on the faintest texels of
/// the disc's soft rim, where a 4x4 block runs from clear to opaque and BC7's alpha steps are
/// coarse (`DECISIONS.md`, "Texture compression, two follow-ups"). Opaque art is far closer.
const COMPRESSION_TOLERANCE: u8 = 24;
/// ETC2's own (`DECISIONS.md`, "3b-P step 4, ETC2's tolerance"): measured 33 on SwiftShader, on
/// soft alpha rims.
const ETC2_TOLERANCE: u8 = 33;

#[test]
fn packed_atlases_draw_like_runtime_atlases_in_every_format_the_device_has() {
    use engine_render::packed::PageFormat;
    for r in native() {
        let gpu = gpu(r).unwrap();
        let features = gpu.device.features();
        let bc = features.contains(wgpu::Features::TEXTURE_COMPRESSION_BC);
        let astc = features.contains(wgpu::Features::TEXTURE_COMPRESSION_ASTC);
        let etc2 = features.contains(wgpu::Features::TEXTURE_COMPRESSION_ETC2);
        eprintln!("{r:?}: BC {bc}, ASTC {astc}, ETC2 {etc2}");
        let target = Target::new(&gpu, common::PACKED_SIZE);
        let mut renderer = common::renderer(&gpu, 4);
        common::add_runtime_fixture(&gpu, &mut renderer);
        common::draw_packed_scene(&gpu, &mut renderer, &target);
        let reference = block_on(read_rgba(&gpu, &target)).unwrap();

        let layout = common::packed_layout();
        let formats = [
            (PageFormat::Png, true, None),
            (PageFormat::Bc7, bc, Some(&PACKED_GOLDENS_BC7[..])),
            (PageFormat::Astc, astc, Some(&PACKED_GOLDENS_ASTC[..])),
            (PageFormat::Etc2, etc2, Some(&PACKED_GOLDENS_ETC2[..])),
        ];
        for (format, has, goldens) in formats {
            let mut renderer = common::renderer(&gpu, 4);
            let loaded = renderer.load_packed_atlas_as(&gpu, &layout, format, &common::packed_file);
            if !has {
                let error = loaded.unwrap_err();
                assert!(error.contains("doesn't take"), "{r:?} {format:?}: {error}");
                continue;
            }
            loaded.unwrap();
            common::draw_packed_scene(&gpu, &mut renderer, &target);
            let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
            let worst = common::worst_difference(&rgba, &reference);
            let name = format!("packed-{format:?}").to_lowercase();
            match goldens {
                None => assert_eq!(worst, 0, "{r:?}: PNG pages draw exactly as a runtime atlas"),
                Some(goldens) => {
                    let tolerance = if format == PageFormat::Etc2 {
                        ETC2_TOLERANCE
                    } else {
                        COMPRESSION_TOLERANCE
                    };
                    if worst > tolerance {
                        let f = write_failure(&name, r, common::PACKED_SIZE, &rgba);
                        panic!("{r:?} {format:?}: off by {worst}{f}");
                    }
                    assert_pixels(&name, r, target.size, &rgba, goldens);
                }
            }
        }
        // The automatic choice takes the best format the device has.
        let mut renderer = common::renderer(&gpu, 4);
        renderer
            .load_packed_atlas(&gpu, &layout, &common::packed_file)
            .unwrap();
        assert!(
            renderer
                .region(engine_render::scene::TextureId(43))
                .is_some()
        );
    }
}

#[test]
fn atlases_keep_each_textures_edges_for_the_lint_until_unloaded() {
    use engine_render::coverage::CoverageLookup;
    use engine_render::image::Image;
    use engine_render::lint::Edges;
    use engine_render::packed::PageFormat;
    use engine_render::scene::TextureId;
    let disc = Image::decode_png(include_bytes!("data/packed/disc.png")).unwrap();
    let wanted = Edges::from_image(&disc);
    let gpu = gpu(Rasterizer::Warp).unwrap();

    let mut runtime = common::renderer(&gpu, 1);
    common::add_runtime_fixture(&gpu, &mut runtime);
    assert_eq!(
        runtime.edges(TextureId(42)),
        Some(&wanted),
        "a runtime atlas"
    );

    let mut packed = common::renderer(&gpu, 1);
    let layout = common::packed_layout();
    let atlas = packed
        .load_packed_atlas_as(&gpu, &layout, PageFormat::Png, &common::packed_file)
        .unwrap();
    assert_eq!(packed.edges(TextureId(42)), Some(&wanted), "a packed atlas");
    assert!(packed.unload_atlas(atlas));
    assert_eq!(packed.edges(TextureId(42)), None, "unloaded");
}

/// 3c-A step 7: the pack tool's byte report (`AtlasLayout::gpu_bytes`) is what the renderer holds
/// once the packed fixture is loaded, in every format the device takes.
#[test]
fn a_packed_atlas_takes_the_gpu_bytes_its_report_gives() {
    use engine_render::packed::PageFormat;
    for r in native() {
        let gpu = gpu(r).unwrap();
        let layout = common::packed_layout();
        for format in [
            PageFormat::Png,
            PageFormat::Bc7,
            PageFormat::Astc,
            PageFormat::Etc2,
        ] {
            if format
                .feature()
                .is_some_and(|f| !gpu.device.features().contains(f))
            {
                continue;
            }
            let mut renderer = common::renderer(&gpu, 1);
            let before = renderer.gpu_memory().atlases;
            renderer
                .load_packed_atlas_as(&gpu, &layout, format, &common::packed_file)
                .unwrap();
            assert_eq!(
                renderer.gpu_memory().atlases - before,
                layout.gpu_bytes(format),
                "{r:?} {format:?}"
            );
        }
    }
}
#[test]
fn a_packed_atlas_with_a_missing_or_wrong_file_fails_clearly() {
    use engine_render::packed::PageFormat;
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let layout = common::packed_layout();
    let mut renderer = common::renderer(&gpu, 1);
    let none = |_: &str| None;
    let error = renderer
        .load_packed_atlas_as(&gpu, &layout, PageFormat::Png, &none)
        .unwrap_err();
    assert_eq!(error, "fixture-0.png is missing");
    // A map page given where the color page belongs: linear, not sRGB.
    let swapped = |name: &str| {
        let name = name.replace("fixture-0.bc7", "fixture-0-a.bc7");
        common::packed_file(&name)
    };
    if gpu
        .device
        .features()
        .contains(wgpu::Features::TEXTURE_COMPRESSION_BC)
    {
        let error = renderer
            .load_packed_atlas_as(&gpu, &layout, PageFormat::Bc7, &swapped)
            .unwrap_err();
        assert!(error.contains("fixture-0.bc7.ktx2"), "{error}");
        assert!(error.contains("sRGB"), "{error}");
    }
    // Nothing was loaded by the failures, so the ids are still free.
    renderer
        .load_packed_atlas_as(&gpu, &layout, PageFormat::Png, &common::packed_file)
        .unwrap();
    let again = renderer.load_packed_atlas_as(&gpu, &layout, PageFormat::Png, &common::packed_file);
    assert!(again.unwrap_err().contains("already loaded"));
}

#[test]
fn hdr_keeps_light_above_white_until_the_output() {
    use engine_render::renderer::Renderer;
    for r in native() {
        for hdr in [true, false] {
            let gpu = gpu(r).unwrap();
            let mut renderer = Renderer::with_samples(&gpu, 1).unwrap();
            renderer.set_hdr(&gpu, hdr).unwrap();
            let target = Target::new(&gpu, common::HDR_PROOF_SIZE);
            common::draw_hdr_proof(&gpu, &mut renderer, &target);
            let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
            common::check_hdr_proof(hdr, &rgba).unwrap_or_else(|e| panic!("{r:?}: {e}"));
        }
    }
}

/// The scene format keeps 6 mantissa bits for red and green and 5 for blue, so HDR may differ
/// from 8-bit by a few sRGB levels; 3 is the most measured on WARP and lavapipe.
#[test]
fn without_groups_hdr_draws_what_8_bit_draws_within_rounding() {
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut drawn = Vec::new();
        for hdr in [false, true] {
            let mut renderer = common::renderer(&gpu, 4);
            renderer.set_hdr(&gpu, hdr).unwrap();
            let target = Target::new(&gpu, common::SIZE);
            common::draw_sprite_scene(&gpu, &mut renderer, &target);
            drawn.push(block_on(read_rgba(&gpu, &target)).unwrap());
        }
        let worst = drawn[0]
            .iter()
            .zip(&drawn[1])
            .map(|(a, b)| a.abs_diff(*b))
            .max();
        assert!(worst <= Some(3), "{r:?}: off by {worst:?}");
    }
}

/// A stalled GPU fails the wait with a clear error after three minutes, instead of hanging forever.
#[test]
fn waiting_for_the_gpu_is_limited_and_says_why_it_stopped() {
    // 180 s since 3b-GI M7 (the calibration test's frames on WARP took past 60 s).
    assert_eq!(GPU_WAIT_LIMIT, std::time::Duration::from_secs(180));
    let timeout = wait_error(wgpu::PollError::Timeout);
    assert!(
        timeout.contains("180 s") && timeout.contains("didn't finish"),
        "{timeout}"
    );
    let other = wait_error(wgpu::PollError::WrongSubmissionIndex(3, 2));
    assert!(other.starts_with("waiting for the GPU: "), "{other}");
}

#[test]
fn gi_settings_are_kept_and_checked() {
    // `DECISIONS.md`, "3b-GI M2": off by default; a bad setting is refused and changes nothing.
    use engine_render::gi::{Gi, GiDomain, GiPreset, GiSky};
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    assert_eq!(renderer.gi(), None);
    let good = Gi {
        preset: GiPreset::Medium,
        domains: vec![GiDomain::group(0..=1)],
        bounce: 1.0,
        rim: engine_render::gi::GI_RIM,
        disc_budget: 0,
        elevation: engine_render::gi::GI_ELEVATION,
        height_scale: engine_render::gi::GI_HEIGHT_SCALE,
        sky: GiSky::Ambient,
    };
    renderer.set_gi(Some(good.clone())).unwrap();
    assert_eq!(renderer.gi(), Some(&good));
    let bad = Gi {
        bounce: -1.0,
        ..good.clone()
    };
    assert!(renderer.set_gi(Some(bad)).is_err());
    assert_eq!(renderer.gi(), Some(&good));
    renderer.set_gi(None).unwrap();
    assert_eq!(renderer.gi(), None);
}

#[test]
fn gi_inputs_hold_the_occluder_set_as_the_cpu_reference_does() {
    // `DECISIONS.md`, "3b-GI M2" rows: P1 writes emission, albedo and transmittance per GI
    // texel, coverage × alpha from the art's mip at a GI texel's footprint. Against the same art
    // averaged on the CPU: transmittance within 4/255 (8-bit targets and mips), emission within
    // 1% (half floats), and the albedo target's albedo × weight and weight (the opacity) within
    // 4/255; binary texels within 0.1 of the threshold over non-uniform art are counted, not
    // compared.
    use common::gi::{GI_SIZE, check_gi_inputs, draw_gi_inputs_scene};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, GI_SIZE);
        draw_gi_inputs_scene(&gpu, &mut renderer, &target);
        let inputs = block_on(renderer.read_gi_inputs(&gpu, 0)).unwrap();
        check_gi_inputs(&inputs).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    }
}

/// The GI debug views' goldens (`DECISIONS.md`, "3b-GI M2").
const GI_OCCLUSION_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x2ba560f6612f459e),
    (Rasterizer::Lavapipe, 0xd95311afdca6d188),
];
const GI_FIELD_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x2e71c4c1edf843ee),
    (Rasterizer::Lavapipe, 0x9761793a29a5dc5c),
];
const GI_EMISSION_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x5da4435b88639f9b),
    (Rasterizer::Lavapipe, 0xd2a88e75ece18ada),
];

#[test]
fn gi_debug_views_draw_each_gi_groups_inputs_in_place() {
    use common::gi::{GI_SIZE, check_gi_view, draw_gi_inputs_scene};
    use engine_render::gi::GiDebug;
    for r in native() {
        let gpu = gpu(r).unwrap();
        for (view, name, goldens) in [
            (
                GiDebug::Occlusion,
                "gi-view-occlusion",
                &GI_OCCLUSION_GOLDENS[..],
            ),
            (
                GiDebug::Emission,
                "gi-view-emission",
                &GI_EMISSION_GOLDENS[..],
            ),
            (
                GiDebug::DistanceField,
                "gi-view-field",
                &GI_FIELD_GOLDENS[..],
            ),
        ] {
            let mut renderer = common::renderer(&gpu, 1);
            assert_eq!(renderer.gi_debug(), None);
            renderer.set_gi_debug(Some(view));
            assert_eq!(renderer.gi_debug(), Some(view));
            let target = Target::new(&gpu, GI_SIZE);
            draw_gi_inputs_scene(&gpu, &mut renderer, &target);
            let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
            check_gi_view(view, &rgba)
                .unwrap_or_else(|e| panic!("{r:?}: {e}{}", write_failure(name, r, GI_SIZE, &rgba)));
            assert_pixels(name, r, GI_SIZE, &rgba, goldens);
        }
    }
}

#[test]
fn gi_distance_matches_the_exact_transform() {
    // P2-P4 (`DECISIONS.md`, "3b-GI M2, part (c)"): one JFA from boundary seeds, within 1 texel
    // of the CPU's exact transform of the same frame's occupancy.
    use common::gi::{GI_SIZE, check_gi_distance, draw_gi_inputs_scene};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, GI_SIZE);
        draw_gi_inputs_scene(&gpu, &mut renderer, &target);
        let inputs = block_on(renderer.read_gi_inputs(&gpu, 0)).unwrap();
        let distance = block_on(renderer.read_gi_distance(&gpu, 0)).unwrap();
        check_gi_distance(&inputs, &distance).unwrap_or_else(|e| panic!("{r:?}: {e}"));
        // The Rg32Float fallback, where Rg16Uint doesn't render (none of the four rasterizers
        // here), forced.
        let mut float = common::renderer(&gpu, 1);
        float.use_float_gi_seeds(&gpu);
        draw_gi_inputs_scene(&gpu, &mut float, &target);
        let inputs = block_on(float.read_gi_inputs(&gpu, 0)).unwrap();
        let distance = block_on(float.read_gi_distance(&gpu, 0)).unwrap();
        check_gi_distance(&inputs, &distance).unwrap_or_else(|e| panic!("{r:?}, float: {e}"));
    }
}

#[test]
fn gi_irradiance_matches_the_cpu_reference() {
    // P5-P6 (`DECISIONS.md`, "3b-GI M3" rows): vanilla radiance cascades against the CPU
    // reference on the frame's own inputs, 15% a texel and 5% on average.
    use common::gi::{GI_SIZE, check_gi_irradiance, draw_gi_inputs_scene};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, GI_SIZE);
        draw_gi_inputs_scene(&gpu, &mut renderer, &target);
        let inputs = block_on(renderer.read_gi_inputs(&gpu, 0)).unwrap();
        let irradiance = block_on(renderer.read_gi_irradiance(&gpu, 0)).unwrap();
        check_gi_irradiance(&inputs, &irradiance).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    }
}

#[test]
fn gi_is_refused_where_half_floats_dont_render() {
    // `DECISIONS.md`, "3b-GI M3": cascades need Rgba16Float until M6's packed encoding. None of
    // the test rasterizers lacks it, so the device is made to look that way.
    use engine_render::gi::{Gi, GiDomain, GiPreset, GiSky};
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    renderer.pretend_no_half_float_targets();
    let gi = Gi {
        preset: GiPreset::Medium,
        domains: vec![GiDomain::group(0..=0)],
        bounce: 1.0,
        rim: engine_render::gi::GI_RIM,
        disc_budget: 0,
        elevation: engine_render::gi::GI_ELEVATION,
        height_scale: engine_render::gi::GI_HEIGHT_SCALE,
        sky: GiSky::Ambient,
    };
    let error = renderer.set_gi(Some(gi)).unwrap_err();
    assert!(error.contains("Rgba16Float"), "{error}");
    assert_eq!(renderer.gi(), None);
}

#[test]
fn gi_glow_brightness_doesnt_follow_scale_or_zoom() {
    // `DECISIONS.md`, "3b-GI M3, part (b)": a glow's emission counts per world unit crossed.
    use common::gi::{GI_SIZE, check_gi_glow_unit, draw_gi_glow, gi_glow_samples};
    use engine_render::gi::GiPreset;
    for r in native() {
        let gpu = gpu(r).unwrap();
        let glow = |preset, zoom| {
            let mut renderer = common::renderer(&gpu, 1);
            let target = Target::new(&gpu, GI_SIZE);
            draw_gi_glow(&gpu, &mut renderer, &target, preset, zoom);
            let inputs = block_on(renderer.read_gi_inputs(&gpu, 0)).unwrap();
            let irradiance = block_on(renderer.read_gi_irradiance(&gpu, 0)).unwrap();
            gi_glow_samples(&inputs, &irradiance)
        };
        let high = glow(common::gi::GI_FULL, 1.0);
        check_gi_glow_unit("Medium", 0.25, &high, &glow(GiPreset::Medium, 1.0))
            .and_then(|_| {
                check_gi_glow_unit("zoom 2", 0.05, &high, &glow(common::gi::GI_FULL, 2.0))
            })
            .unwrap_or_else(|e| panic!("{r:?}: {e}"));
    }
}

#[test]
fn gi_irradiance_at_medium_is_reported() {
    // `DECISIONS.md`, "3b-GI M3, the intervals" and "the cost spike": Medium's and High's errors are
    // printed for M5 and M6, not held to M3's bar (the scene's 2-unit bars are 1 GI texel wide there).
    use common::gi::{GI_SIZE, draw_gi_inputs_scene_at, gi_irradiance_report};
    use engine_render::gi::GiPreset;
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, GI_SIZE);
        draw_gi_inputs_scene_at(&gpu, &mut renderer, &target, GiPreset::Medium);
        let inputs = block_on(renderer.read_gi_inputs(&gpu, 0)).unwrap();
        let irradiance = block_on(renderer.read_gi_irradiance(&gpu, 0)).unwrap();
        let report = gi_irradiance_report(&inputs, &irradiance);
        eprintln!("{r:?} at Medium: {report:?}");
        assert!(report.lit > 0, "{r:?}: {report:?}");
        let mut renderer = common::renderer(&gpu, 1);
        draw_gi_inputs_scene_at(&gpu, &mut renderer, &target, GiPreset::High);
        let inputs = block_on(renderer.read_gi_inputs(&gpu, 0)).unwrap();
        let irradiance = block_on(renderer.read_gi_irradiance(&gpu, 0)).unwrap();
        let report = gi_irradiance_report(&inputs, &irradiance);
        eprintln!("{r:?} at High: {report:?}");
        assert!(report.lit > 0, "{r:?}: {report:?}");
    }
}

#[test]
fn gi_shape_lights_and_rays_emit_what_they_add_to_the_light_buffer() {
    // Design 4.6's check, for `DECISIONS.md`, "3b-GI M3, part (b)"; natively a light ray emits
    // nothing since M9 ("3b-GI M9, participating media", rays).
    use common::gi::{GI_SIZE, check_gi_lights, draw_gi_lights};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, GI_SIZE);
        draw_gi_lights(&gpu, &mut renderer, &target, false);
        let frame = block_on(engine_render::gpu::read_pixels(&gpu, &target)).unwrap();
        let mut renderer = common::renderer(&gpu, 1);
        draw_gi_lights(&gpu, &mut renderer, &target, true);
        let inputs = block_on(renderer.read_gi_inputs(&gpu, 0)).unwrap();
        check_gi_lights(&inputs, &frame).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    }
}

#[test]
fn gi_light_rays_are_dust_lit_by_gi() {
    // M9 (`DECISIONS.md`, "3b-GI M9, participating media", rays): natively a light ray in a GI
    // group draws lit by GI's light, showing where light crosses it and not in shadow; with
    // density it is also a medium, dimming what crosses it.
    use common::gi::{GI_SIZE, check_gi_dust_ray, draw_gi_dust_ray, gi_dust_ray};
    let color = Color::linear(1.5, 1.2, 0.8, 1.0);
    for r in native() {
        let gpu = gpu(r).unwrap();
        let frame = |ray, ambient| {
            let mut renderer = common::renderer(&gpu, 1);
            let target = Target::new(&gpu, GI_SIZE);
            for _ in 0..4 {
                draw_gi_dust_ray(&gpu, &mut renderer, &target, ray, ambient);
            }
            let inputs = block_on(renderer.read_gi_inputs(&gpu, 0)).unwrap();
            let surface = block_on(renderer.read_gi_surface(&gpu, 0)).unwrap();
            let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
            (inputs, surface, rgba)
        };
        for (density, ambient) in [(0.0, false), (0.15, false), (0.15, true)] {
            let (_, _, without) = frame(None, ambient);
            let (inputs, surface, with) = frame(Some(gi_dust_ray(color, density)), ambient);
            // The ambient's red, as the check reads red.
            let sky = if ambient {
                common::gi::GI_LIT_AMBIENT[0]
            } else {
                0.0
            };
            check_gi_dust_ray(&inputs, &surface, &with, &without, color, sky).unwrap_or_else(|e| {
                let name = "gi-dust-ray";
                panic!(
                    "{r:?} {density} {ambient}: {e}{}",
                    write_failure(name, r, GI_SIZE, &with)
                )
            });
            // Only the lamp emits: nothing beyond a texel of its 4 x 4 at (-40, -2).
            let d = inputs.domain;
            for (k, e) in inputs.emission.iter().enumerate() {
                let x = d.origin.0 + ((k as u32 % d.size.0) as f64 + 0.5) * d.texel;
                let y = d.origin.1 + ((k as u32 / d.size.0) as f64 + 0.5) * d.texel;
                let lamp = (-41.0..-35.0).contains(&x) && (-3.0..3.0).contains(&y);
                assert!(lamp || e[..3] == [0.0; 3], "{r:?}: ({x}, {y}) emits {e:?}");
            }
            // Dust dims what it covers, by e^(-density x its intensity) per world unit (a GI texel
            // here), so never below e^(-density); its intensity fades along the ray, so only near
            // its start does it pass under 0.9. The shaft covers about 720 texels.
            let dimmed = inputs
                .transmittance
                .iter()
                .filter(|t| t[0] < 1.0 - 1.0 / 255.0 && t[0] > 0.0)
                .count();
            // Leaving out the wall, which passes nothing.
            let least = inputs
                .transmittance
                .iter()
                .map(|t| t[0])
                .filter(|t| *t > 0.0)
                .fold(1.0f32, f32::min);
            if density > 0.0 {
                assert!(dimmed > 200, "{r:?}: {dimmed} texels of dust");
                let floor = engine_core::math::exp(-density) as f32 - 0.01;
                assert!(least >= floor && least < 0.9, "{r:?}: dims to {least}");
            } else {
                assert_eq!(dimmed, 0, "{r:?}: no dust without density");
            }
        }
    }
}

#[test]
fn gi_surfaces_take_the_light_just_outside() {
    // `DECISIONS.md`, "3b-GI M3, part (b)" and "3b-GI M4": P7, so solid art isn't black.
    use common::gi::{GI_SIZE, check_gi_surface, draw_gi_inputs_scene};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, GI_SIZE);
        draw_gi_inputs_scene(&gpu, &mut renderer, &target);
        let inputs = block_on(renderer.read_gi_inputs(&gpu, 0)).unwrap();
        let irradiance = block_on(renderer.read_gi_irradiance(&gpu, 0)).unwrap();
        let surface = block_on(renderer.read_gi_surface(&gpu, 0)).unwrap();
        check_gi_surface(&inputs, &irradiance, &surface).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    }
}

const GI_LIT_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0xa7ad72409a39c372),
    (Rasterizer::Lavapipe, 0x40199326cbc159cd),
];
const GI_ROOM_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0xdc1288d9047d474e),
    (Rasterizer::Lavapipe, 0xe8afacc62500e814),
];

#[test]
fn renderers_on_one_device_share_compiled_pipelines() {
    // `DECISIONS.md`, "Test speed": a renderer's first frame compiled every pipeline it drew,
    // 6 s on WARP and 9.5 s on lavapipe for a GI frame, again for each new renderer. Now the
    // device keeps them, so a second renderer compiles nothing and draws the same.
    use common::gi::{GI_SIZE, draw_gi_lit_scene};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let target = Target::new(&gpu, GI_SIZE);
        let mut first = common::renderer(&gpu, 1);
        draw_gi_lit_scene(&gpu, &mut first, &target);
        let drawn = block_on(read_rgba(&gpu, &target)).unwrap();
        let compiled = gpu.compiled_pipelines();
        assert!(compiled > 10, "{r:?}: {compiled} pipelines for a GI frame");
        let mut second = common::renderer(&gpu, 1);
        draw_gi_lit_scene(&gpu, &mut second, &target);
        assert_eq!(
            gpu.compiled_pipelines(),
            compiled,
            "{r:?}: the second compiled more"
        );
        let again = block_on(read_rgba(&gpu, &target)).unwrap();
        assert!(
            drawn == again,
            "{r:?}: the second renderer drew differently"
        );
    }
}

#[test]
fn gi_groups_shade_by_the_light_on_surfaces() {
    // P8 (`DECISIONS.md`, "3b-GI M3, part (b)" and "the read pass").
    use common::gi::{GI_SIZE, check_gi_lit, draw_gi_lit_scene};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, GI_SIZE);
        draw_gi_lit_scene(&gpu, &mut renderer, &target);
        let inputs = block_on(renderer.read_gi_inputs(&gpu, 0)).unwrap();
        let surface = block_on(renderer.read_gi_surface(&gpu, 0)).unwrap();
        let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
        let name = "gi-lit";
        check_gi_lit(&inputs, &surface, &rgba)
            .unwrap_or_else(|e| panic!("{r:?}: {e}{}", write_failure(name, r, GI_SIZE, &rgba)));
        assert_pixels(name, r, GI_SIZE, &rgba, &GI_LIT_GOLDENS);
    }
}

#[test]
fn gi_fog_on_art_takes_gis_light_where_its_a_medium() {
    // M9 (`DECISIONS.md`, "3b-GI M9, participating media", fog as a medium): in a GI group, fog
    // with GI density on art takes its color times GI's light plus ambient; fog that is only a
    // look stays a fixed color.
    use common::gi::{GI_SIZE, check_gi_lit_fog, draw_gi_lit_scene_fogged};
    use engine_render::fog::Fog;
    let color = [0.5, 0.45, 0.4];
    let look = Fog::flat(Color::linear(color[0], color[1], color[2], 1.0), 1.0);
    for r in native() {
        let gpu = gpu(r).unwrap();
        for (lit, fog) in [
            (
                true,
                Fog {
                    densities: (0.05, 0.05),
                    ..look
                },
            ),
            (false, look),
        ] {
            let mut renderer = common::renderer(&gpu, 1);
            let target = Target::new(&gpu, GI_SIZE);
            draw_gi_lit_scene_fogged(&gpu, &mut renderer, &target, Some(fog));
            let inputs = block_on(renderer.read_gi_inputs(&gpu, 0)).unwrap();
            let surface = block_on(renderer.read_gi_surface(&gpu, 0)).unwrap();
            let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
            check_gi_lit_fog(&inputs, &surface, &rgba, color, lit).unwrap_or_else(|e| {
                let name = "gi-lit-fog";
                panic!(
                    "{r:?}, lit {lit}: {e}{}",
                    write_failure(name, r, GI_SIZE, &rgba)
                )
            });
        }
    }
}

#[test]
fn gi_ambient_reaches_what_sees_the_sky() {
    // No 3b light pass in a GI group, and rays leaving the domain see the layer's ambient.
    use common::gi::{GI_SIZE, check_gi_room, draw_gi_room};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, GI_SIZE);
        draw_gi_room(&gpu, &mut renderer, &target);
        let labels: Vec<&str> = renderer
            .last_frame_cost()
            .unwrap()
            .passes
            .iter()
            .map(|p| p.label)
            .collect();
        assert!(labels.contains(&"gi read"), "{labels:?}");
        assert!(!labels.contains(&"light"), "{labels:?}");
        let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
        let name = "gi-room";
        check_gi_room(&rgba)
            .unwrap_or_else(|e| panic!("{r:?}: {e}{}", write_failure(name, r, GI_SIZE, &rgba)));
        assert_pixels(name, r, GI_SIZE, &rgba, &GI_ROOM_GOLDENS);
    }
}

#[test]
fn gi_ambient_occlusion_darkens_beside_rock_and_most_in_corners() {
    // `DECISIONS.md`, "3b-GI M8, shared distance-field effects".
    use common::gi::{GI_SIZE, check_gi_ao, draw_gi_ao};
    use engine_render::groups::{AO_RADIUS, AmbientOcclusion};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let target = Target::new(&gpu, GI_SIZE);
        let mut frames = Vec::new();
        for strength in [0.0, 1.0] {
            let mut renderer = common::renderer(&gpu, 1);
            let ao = AmbientOcclusion {
                strength,
                radius: AO_RADIUS / 2.0,
            };
            draw_gi_ao(&gpu, &mut renderer, &target, ao);
            frames.push(block_on(read_rgba(&gpu, &target)).unwrap());
        }
        check_gi_ao(&frames[0], &frames[1]).unwrap_or_else(|e| {
            panic!(
                "{r:?}: {e}{}",
                write_failure("gi-ao", r, GI_SIZE, &frames[1])
            )
        });
    }
}

#[test]
fn particles_draw_where_their_closed_form_puts_them() {
    // `docs/spec/particles.md`, step 2: the vertex shader evaluates each slot as
    // `particle_at` does. One slot (1 a second, living 1 s) moving 40 units a second right from
    // the origin: at 0.5 s it's at x 20, a white glowing dot 8 across; nothing at x −20.
    use engine_render::particles::{Emitter, particle_at};
    use engine_render::scene::{Pass, Scene, View, Visual};
    use engine_render::transform::Transform;
    let emitter = Emitter {
        velocity: (40.0, 0.0),
        size: (8.0, 8.0),
        color: (Color::WHITE, Color::WHITE),
        glow: true,
        ..Emitter::new(1, 1.0, 1.0)
    };
    assert_eq!(emitter.slots(), 1);
    let p = particle_at(&emitter, 0, 0.5).unwrap();
    assert!((p.position.0 - 20.0).abs() < 1e-9 && p.position.1 == 0.0);
    for r in native() {
        let gpu = gpu(r).unwrap();
        let size = (96, 64);
        let target = Target::new(&gpu, size);
        let mut renderer = common::renderer(&gpu, 1);
        let mut scene = Scene::default();
        common::untoned(&mut scene);
        scene.teleport_view(View::new((0.0, 0.0), 1.0));
        scene.teleport_time(0.5);
        scene.add(
            Pass::World,
            None,
            0,
            Visual::Particles(emitter),
            Transform::at(0.0, 0.0),
        );
        let viewport = (size.0 as f64, size.1 as f64);
        let frame = scene.frame(1.0, viewport);
        renderer.render(&gpu, &frame, viewport, &target, Color::BLACK);
        let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
        let at = |x: i32, y: i32| {
            let (px, py) = ((x + 48) as usize, (y + 32) as usize);
            rgba[4 * (py * size.0 as usize + px)]
        };
        assert!(at(20, 0) > 200, "{r:?}: the particle at x 20 reads {}", at(20, 0));
        assert_eq!(at(-20, 0), 0, "{r:?}: nothing at x −20");
        assert_eq!(at(20, 10), 0, "{r:?}: the dot is 8 across");
    }
}

#[test]
fn nested_bursts_draw_where_their_closed_form_puts_them() {
    // `DECISIONS.md`, "3c step 3, sub-emitters": a shell (1 a second, living 1 s, moving 20 a
    // second right) whose sparks burst where it dies and fly down 20 a second for 1 s, whose
    // embers burst where they die and stay. At 2.5 s the ember from the first shell's spark is
    // at (20, 20); the second shell's spark, at (20, 10), and the third shell, at (10, 0), are
    // drawn by their own nodes, which are left out here.
    use engine_render::particles::{Burst, Emitter, Trigger, particle_in, plan};
    use engine_render::scene::{Pass, Scene, View, Visual};
    use engine_render::transform::Transform;
    let look = |e: Emitter| Emitter {
        size: (8.0, 8.0),
        color: (Color::WHITE, Color::WHITE),
        glow: true,
        ..e
    };
    let burst = |seed, velocity| {
        look(Emitter {
            velocity,
            burst: Some(Burst {
                trigger: Trigger::Death,
                count: 1,
                inherit_velocity: 0.0,
                inherit_color: false,
            }),
            ..Emitter::new(seed, 1.0, 1.0)
        })
    };
    let shell = look(Emitter {
        velocity: (20.0, 0.0),
        ..Emitter::new(1, 1.0, 1.0)
    });
    let spark = burst(2, (0.0, 20.0));
    let ember = burst(3, (0.0, 0.0));
    let chain = [ember, spark, shell];
    let levels = plan(&chain).unwrap();
    let p = particle_in(&chain, &levels, 0, 2.5).unwrap();
    assert!((p.position.0 - 20.0).abs() < 1e-9 && (p.position.1 - 20.0).abs() < 1e-9);
    for r in native() {
        let gpu = gpu(r).unwrap();
        let size = (96, 64);
        let viewport = (size.0 as f64, size.1 as f64);
        let target = Target::new(&gpu, size);
        let mut renderer = common::renderer(&gpu, 1);
        let mut scene = Scene::default();
        common::untoned(&mut scene);
        scene.teleport_view(View::new((0.0, 0.0), 1.0));
        scene.teleport_time(2.5);
        let at_origin = Transform::at(0.0, 0.0);
        let s = scene.add(Pass::World, None, 0, Visual::Particles(shell), at_origin);
        let k = scene.add(Pass::World, Some(s), 0, Visual::Particles(spark), at_origin);
        let e = scene.add(Pass::World, Some(k), 0, Visual::Particles(ember), at_origin);
        // Only the embers draw.
        let mut frame = scene.frame(1.0, viewport);
        frame.world.items.retain(|i| i.node == e);
        renderer.render(&gpu, &frame, viewport, &target, Color::BLACK);
        let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
        let at = |x: i32, y: i32| {
            let (px, py) = ((x + 48) as usize, (y + 32) as usize);
            rgba[4 * (py * size.0 as usize + px)]
        };
        assert!(
            at(20, 20) > 200,
            "{r:?}: the ember at (20, 20) reads {}",
            at(20, 20)
        );
        assert_eq!(at(20, 10), 0, "{r:?}: no ember where the second spark is");
        assert_eq!(at(10, 0), 0, "{r:?}: no ember where the third shell is");
    }
}

#[test]
fn a_splat_lies_flat_where_its_closed_form_lands_and_a_hit_bursts_there() {
    // `DECISIONS.md`, "3c step 4, collision and splats": a dot thrown right at 20 a second under
    // gravity 40 lands on a floor at y 20 at 1 s, at (20, 20), moving (20, 40). Its splat
    // (0.5 s) is 8 + 0.5 × √2000 ≈ 30 long along the floor and about 2 wide. A splash bursts
    // there and flies up at 20 a second: at 1.5 s it is at (20, 10).
    use engine_render::particles::{
        Burst, Collide, Emitter, Trigger, particle_at, particle_in, plan,
    };
    use engine_render::scene::{Pass, Scene, View, Visual};
    use engine_render::transform::Transform;
    let look = |e: Emitter| Emitter {
        size: (8.0, 8.0),
        color: (Color::WHITE, Color::WHITE),
        glow: true,
        ..e
    };
    let thrown = look(Emitter {
        velocity: (20.0, 0.0),
        gravity: (0.0, 40.0),
        collide: Some(Collide {
            splat: 0.5,
            ..Collide::floor(20.0)
        }),
        ..Emitter::new(1, 0.25, 4.0)
    });
    let splash = look(Emitter {
        velocity: (0.0, -20.0),
        burst: Some(Burst {
            trigger: Trigger::Hit,
            count: 1,
            inherit_velocity: 0.0,
            inherit_color: false,
        }),
        ..Emitter::new(2, 1.0, 1.0)
    });
    let p = particle_at(&thrown, 0, 1.5).unwrap();
    let (length, width) = p.splat.unwrap().extent(p.size);
    assert!((p.position.0 - 20.0).abs() < 1e-9 && (p.position.1 - 20.0).abs() < 1e-9);
    assert!(length > 30.0 && width < 2.2, "{length} {width}");
    let chain = [splash, thrown];
    let levels = plan(&chain).unwrap();
    let c = particle_in(&chain, &levels, 0, 1.5).unwrap();
    assert!((c.position.0 - 20.0).abs() < 1e-9 && (c.position.1 - 10.0).abs() < 1e-9);
    for r in native() {
        let gpu = gpu(r).unwrap();
        let size = (96, 64);
        let viewport = (size.0 as f64, size.1 as f64);
        let target = Target::new(&gpu, size);
        let mut renderer = common::renderer(&gpu, 1);
        let mut scene = Scene::default();
        common::untoned(&mut scene);
        scene.teleport_view(View::new((0.0, 0.0), 1.0));
        scene.teleport_time(1.5);
        let at_origin = Transform::at(0.0, 0.0);
        let t = scene.add(Pass::World, None, 0, Visual::Particles(thrown), at_origin);
        let s = scene.add(
            Pass::World,
            Some(t),
            0,
            Visual::Particles(splash),
            at_origin,
        );
        let mut draw = |node| {
            let mut frame = scene.frame(1.0, viewport);
            frame.world.items.retain(|i| i.node == node);
            renderer.render(&gpu, &frame, viewport, &target, Color::BLACK);
            block_on(read_rgba(&gpu, &target)).unwrap()
        };
        let at = |rgba: &[u8], x: i32, y: i32| {
            let (px, py) = ((x + 48) as usize, (y + 32) as usize);
            rgba[4 * (py * size.0 as usize + px)]
        };
        let splat = draw(t);
        assert!(at(&splat, 20, 20) > 200, "{r:?}: the splat's middle");
        assert!(
            at(&splat, 30, 20) > 20,
            "{r:?}: stretched along the floor, reads {}",
            at(&splat, 30, 20)
        );
        assert_eq!(at(&splat, 20, 23), 0, "{r:?}: squashed across it");
        assert_eq!(at(&splat, 20, 10), 0, "{r:?}: the splash is its own node");
        let splashed = draw(s);
        assert!(
            at(&splashed, 20, 10) > 200,
            "{r:?}: the splash at (20, 10) reads {}",
            at(&splashed, 20, 10)
        );
        assert_eq!(at(&splashed, 20, 20), 0, "{r:?}: nothing left on the floor");
    }
}

#[test]
fn a_smeared_sprite_stretches_along_its_motion() {
    // `DECISIONS.md`, "3c step 5, ribbons, trails and smears": an 8-unit sprite moving right at
    // 200 a second with a 0.04 s smear is 16 long: x 2 to 18 about its origin at 10.
    use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
    use engine_render::smear::Smear;
    use engine_render::transform::Transform;
    let sprite = Sprite {
        // The common renderer's gradient, opaque.
        texture: TextureId(1),
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 16.0,
            height: 16.0,
        },
        size: (8.0, 8.0),
        anchor: (0.5, 0.5),
        tint: Color::WHITE,
    };
    for r in native() {
        let gpu = gpu(r).unwrap();
        let size = (96, 64);
        let viewport = (size.0 as f64, size.1 as f64);
        let target = Target::new(&gpu, size);
        let mut renderer = common::renderer(&gpu, 1);
        let mut drawn = Vec::new();
        for smear in [None, Some(Smear::stretch(0.04))] {
            let mut scene = Scene::default();
            common::untoned(&mut scene);
            scene.teleport_view(View::new((0.0, 0.0), 1.0));
            let n = scene.add(
                Pass::World,
                None,
                0,
                Visual::Sprite(sprite),
                Transform::IDENTITY,
            );
            scene.set_smear(n, smear).unwrap();
            scene.begin_step();
            scene.set_time(0.05);
            scene.set_transform(n, Transform::at(10.0, 0.0));
            let frame = scene.frame(1.0, viewport);
            renderer.render(&gpu, &frame, viewport, &target, Color::BLACK);
            drawn.push(block_on(read_rgba(&gpu, &target)).unwrap());
        }
        let lit = |rgba: &[u8], x: i32, y: i32| {
            let i = 4 * ((y + 32) as usize * size.0 as usize + (x + 48) as usize);
            rgba[i..i + 3].iter().map(|&c| c as u32).sum::<u32>() > 0
        };
        assert!(
            lit(&drawn[0], 10, 0) && !lit(&drawn[0], 16, 0),
            "{r:?}: plain, 8 long"
        );
        assert!(
            lit(&drawn[1], 16, 0) && lit(&drawn[1], 3, 0),
            "{r:?}: smeared, 16 long"
        );
        assert!(!lit(&drawn[1], 10, 5), "{r:?}: no taller");
    }
}

/// Trait 16's golden (`docs/research/aaa-2d-features.md`, "Effects light the scene and are lit by
/// it"; 3c's gate). Recorded on Nov 11, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe, after the
/// owner looked at the image.
const EFFECTS_LIGHT_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x1e6de9d775abec2c),
    (Rasterizer::Lavapipe, 0xe5fe70dccb4e96af),
];

#[test]
fn an_emissive_burst_lights_the_wall_behind_it() {
    // Trait 16: a one-shot glowing burst with fire lights over a lit grey wall in a dim room;
    // the wall brightens around the burst, beyond its particles, and not far away.
    use engine_render::light::LightRange;
    use engine_render::particles::{Emitter, FireLights, Window};
    use engine_render::scene::{MeshId, Pass, Scene, View, Visual};
    use engine_render::shapes::{Paint, Part, Path, Shape};
    use engine_render::transform::Transform;
    let wall = MeshId(77);
    let burst = Emitter {
        velocity: (80.0, 0.0),
        spread: std::f64::consts::PI,
        size: (6.0, 3.0),
        color: (
            Color::linear(1.0, 0.7, 0.3, 1.0),
            Color::linear(0.8, 0.2, 0.05, 1.0),
        ),
        glow: true,
        lights: Some(FireLights {
            count: 2,
            strength: 0.04,
            radius: 60.0,
        }),
        window: Some(Window {
            start: 1.0,
            duration: 0.01,
        }),
        ..Emitter::new(16, 3000.0, 0.6)
    };
    let size = (128, 96);
    let viewport = (size.0 as f64, size.1 as f64);
    for r in native() {
        let gpu = gpu(r).unwrap();
        let target = Target::new(&gpu, size);
        let mut renderer = common::renderer(&gpu, 1);
        let panel = Shape {
            parts: vec![Part::fill(
                Path::rect(-64.0, -48.0, 128.0, 96.0),
                Paint::Solid(Color::linear(0.5, 0.5, 0.5, 1.0)),
            )],
            pen: None,
        };
        renderer.add_shape(&gpu, wall, panel).unwrap();
        let mut drawn = Vec::new();
        for with_burst in [false, true] {
            let mut scene = Scene::default();
            common::untoned(&mut scene);
            scene
                .teleport_lighting(vec![LightRange::new(
                    -10..=10,
                    Color::linear(0.1, 0.1, 0.1, 1.0),
                )])
                .unwrap();
            scene.teleport_view(View::new((0.0, 0.0), 1.0));
            scene.teleport_time(1.3);
            let mesh = Visual::Mesh {
                mesh: wall,
                tint: Color::WHITE,
            };
            scene.add(Pass::World, None, -1, mesh, Transform::IDENTITY);
            if with_burst {
                let at = Transform::at(0.0, 0.0);
                scene.add(Pass::World, None, 0, Visual::Particles(burst), at);
            }
            renderer.render(
                &gpu,
                &scene.frame(1.0, viewport),
                viewport,
                &target,
                Color::BLACK,
            );
            drawn.push(block_on(read_rgba(&gpu, &target)).unwrap());
        }
        let at = |rgba: &[u8], x: i32, y: i32| {
            let i = 4 * ((y + 48) as usize * size.0 as usize + (x + 64) as usize);
            rgba[i] as i32 + rgba[i + 1] as i32 + rgba[i + 2] as i32
        };
        // 0.3 s out at 80 a second the particles are about 24 units from the middle: the wall 36
        // units out is lit by the fire lights only, and the corner is past their reach.
        for (x, y) in [(36, 0), (-36, 0), (0, 36), (0, -36)] {
            assert!(
                at(&drawn[1], x, y) > at(&drawn[0], x, y) + 10,
                "{r:?}: the wall at ({x}, {y}) brightens: {} against {}",
                at(&drawn[1], x, y),
                at(&drawn[0], x, y)
            );
        }
        assert_eq!(
            at(&drawn[1], -62, -46),
            at(&drawn[0], -62, -46),
            "{r:?}: the far corner is untouched"
        );
        assert_pixels("effects-light", r, size, &drawn[1], &EFFECTS_LIGHT_GOLDENS);
    }
}

#[test]
fn a_rig_draws_each_bone_where_its_skeleton_puts_it() {
    // 3c-A step 2d (`docs/design/g-animation-particles.md`, M6.9): a body, an upper arm and a
    // forearm, each a white bar along its length, swinging by a bone clip; at four times each
    // bar's middle, from the CPU's world pose, is lit, and the far corner isn't.
    use engine_core::animation::{Clip, ClipFrame, ClipId, Mode, Player};
    use engine_core::bone_clip::{BoneClip, BoneTrack, animate};
    use engine_core::ease::Ease;
    use engine_core::skeleton::{Bone, Skeleton};
    use engine_core::timeline::{Key, Track};
    use engine_render::rig::{add_rig, attach, sync};
    use engine_render::scene::{MeshId, Pass, Scene, View, Visual};
    use engine_render::shapes::{Paint, Part, Path, Shape};
    use engine_render::transform::Transform;
    let skeleton = Skeleton::new(vec![
        Bone::new("body", None, Transform::IDENTITY, 0.0),
        Bone::new("upper", Some(0), Transform::IDENTITY, 20.0),
        Bone::new("fore", Some(1), Transform::at(20.0, 0.0), 20.0),
    ])
    .unwrap();
    let key = |time, value| Key {
        time,
        value,
        ease: Ease::InOutSine,
    };
    let swing = |bone, amount: f64| BoneTrack {
        bone,
        rotation: Some(Track::new(vec![
            key(0.0, -amount),
            key(0.5, amount),
            key(1.0, -amount),
        ])),
        translation: None,
        scale: None,
    };
    let bone_clips = [BoneClip {
        tracks: vec![swing(1, 1.0), swing(2, 0.8)],
    }];
    let timing: [Clip<(), ()>; 1] = [Clip::new(
        vec![ClipFrame {
            image: (),
            duration: 1.0,
            events: Vec::new(),
        }],
        Mode::Loop,
    )];
    let bar = MeshId(61);
    for r in native() {
        let gpu = gpu(r).unwrap();
        let size = (96, 96);
        let viewport = (size.0 as f64, size.1 as f64);
        let target = Target::new(&gpu, size);
        let mut renderer = common::renderer(&gpu, 1);
        let shape = Shape {
            parts: vec![Part::fill(
                Path::rect(0.0, -2.0, 20.0, 4.0),
                Paint::Solid(Color::WHITE),
            )],
            pen: None,
        };
        renderer.add_shape(&gpu, bar, shape).unwrap();
        let mut scene = Scene::default();
        common::untoned(&mut scene);
        scene.teleport_view(View::new((0.0, 0.0), 1.0));
        let rig = add_rig(
            &mut scene,
            Pass::World,
            None,
            0,
            Transform::IDENTITY,
            &skeleton,
        );
        for bone in [1, 2] {
            let mesh = Visual::Mesh {
                mesh: bar,
                tint: Color::WHITE,
            };
            attach(&mut scene, &rig, bone, mesh, Transform::IDENTITY);
        }
        let mut player = Player::new(ClipId(0));
        let left = skeleton.setup_pose();
        for (k, t) in [0.1, 0.35, 0.6, 0.85].into_iter().enumerate() {
            let dt = if k == 0 { t } else { 0.25 };
            player.advance(&timing, dt);
            let pose = animate(&skeleton, &timing, &bone_clips, &player, &left);
            scene.begin_step();
            sync(&mut scene, &rig, &pose);
            renderer.render(
                &gpu,
                &scene.frame(1.0, viewport),
                viewport,
                &target,
                Color::BLACK,
            );
            let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
            let world = skeleton.world(&pose, engine_render::transform::Affine::IDENTITY);
            let at = |(x, y): (f64, f64)| {
                let i = 4 * ((y + 48.0) as usize * size.0 as usize + (x + 48.0) as usize);
                rgba[i]
            };
            for bone in [1, 2] {
                let middle = world[bone].apply((10.0, 0.0));
                assert!(
                    at(middle) > 200,
                    "{r:?} at {t} s: bone {bone}'s middle {middle:?}"
                );
            }
            assert_eq!(at((-46.0, -46.0)), 0, "{r:?} at {t} s: the far corner");
        }
    }
}

#[test]
fn ribbons_draw_where_their_closed_form_puts_them() {
    // `DECISIONS.md`, "3c step 5, ribbons, trails and smears": a dot moving right at 20 a second
    // leaves a 0.5 s trail 4 wide, so at 1 s it runs from x 20 back to x 10 along y 0; a burst of
    // 4 where a still shell dies at the origin is joined into a ring of links between them.
    use engine_render::particles::{
        Burst, Emitter, Ribbon, RibbonKind, RibbonTexture, Trigger, plan, ribbon_in,
    };
    use engine_render::scene::{Pass, Scene, View, Visual};
    use engine_render::transform::Transform;
    let ribbon = |kind| Ribbon {
        kind,
        width: (4.0, 4.0),
        fade: 0.0,
        texture: RibbonTexture::Stretch,
    };
    let white = |e: Emitter| Emitter {
        color: (Color::WHITE, Color::WHITE),
        glow: true,
        ..e
    };
    let comet = white(Emitter {
        velocity: (20.0, 0.0),
        ribbon: Some(ribbon(RibbonKind::Trail {
            seconds: 0.5,
            points: 6,
        })),
        ..Emitter::new(1, 0.25, 4.0)
    });
    let shell = Emitter::new(2, 1.0, 0.5);
    let ring = white(Emitter {
        velocity: (0.0, 20.0),
        spread: std::f64::consts::PI,
        burst: Some(Burst {
            trigger: Trigger::Death,
            count: 4,
            inherit_velocity: 0.0,
            inherit_color: false,
        }),
        ribbon: Some(ribbon(RibbonKind::Rope)),
        ..Emitter::new(3, 1.0, 1.0)
    });
    let chain = [ring, shell];
    let levels = plan(&chain).unwrap();
    // Shell slot 0 is born at 0 and dies at 0.5 s; at 1 s its children are 0.5 s out.
    let links: Vec<_> = (0..4)
        .map(|j| ribbon_in(&chain, &levels, j, 1.0).expect("a ring link"))
        .collect();
    for r in native() {
        let gpu = gpu(r).unwrap();
        let size = (96, 64);
        let viewport = (size.0 as f64, size.1 as f64);
        let target = Target::new(&gpu, size);
        let mut renderer = common::renderer(&gpu, 1);
        let mut scene = Scene::default();
        common::untoned(&mut scene);
        scene.teleport_view(View::new((0.0, 0.0), 1.0));
        scene.teleport_time(1.0);
        let at_origin = Transform::at(0.0, 0.0);
        let c = scene.add(Pass::World, None, 0, Visual::Particles(comet), at_origin);
        let s = scene.add(Pass::World, None, 0, Visual::Particles(shell), at_origin);
        let g = scene.add(Pass::World, Some(s), 0, Visual::Particles(ring), at_origin);
        let mut draw = |node| {
            let mut frame = scene.frame(1.0, viewport);
            frame.world.items.retain(|i| i.node == node);
            renderer.render(&gpu, &frame, viewport, &target, Color::BLACK);
            block_on(read_rgba(&gpu, &target)).unwrap()
        };
        let at = |rgba: &[u8], x: f64, y: f64| {
            let (px, py) = ((x + 48.0) as usize, (y + 32.0) as usize);
            rgba[4 * (py * size.0 as usize + px)]
        };
        let trail = draw(c);
        for x in [11.0, 15.0, 19.0] {
            assert!(at(&trail, x, 0.0) > 100, "{r:?}: the trail at x {x}");
        }
        assert_eq!(at(&trail, 15.0, 4.0), 0, "{r:?}: 4 wide");
        assert_eq!(at(&trail, 7.0, 0.0), 0, "{r:?}: only 0.5 s back");
        let rope = draw(g);
        for link in &links {
            let (a, b) = (link[0].position, link[1].position);
            let middle = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            assert!(
                at(&rope, middle.0, middle.1) > 100,
                "{r:?}: the link from {a:?} to {b:?}"
            );
        }
    }
}

#[test]
fn gi_ambient_occlusion_stays_smooth_at_a_large_radius() {
    // "3b-GI's cost": at four times the default radius each sample's cover fades over the gap
    // between samples, so moving away from the wall shows no steps.
    use common::gi::{GI_SIZE, check_gi_ao_smooth, draw_gi_ao};
    use engine_render::groups::{AO_RADIUS, AmbientOcclusion};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let target = Target::new(&gpu, GI_SIZE);
        let mut frames = Vec::new();
        for strength in [0.0, 1.0] {
            let mut renderer = common::renderer(&gpu, 1);
            let ao = AmbientOcclusion {
                strength,
                radius: AO_RADIUS * 4.0,
            };
            draw_gi_ao(&gpu, &mut renderer, &target, ao);
            frames.push(block_on(read_rgba(&gpu, &target)).unwrap());
        }
        check_gi_ao_smooth(&frames[0], &frames[1]).unwrap_or_else(|e| {
            panic!(
                "{r:?}: {e}{}",
                write_failure("gi-ao-smooth", r, GI_SIZE, &frames[1])
            )
        });
    }
}

#[test]
fn outlines_and_glows_draw_behind_their_nodes_and_over_what_is_behind() {
    // `DECISIONS.md`, "3b-GI M8, shared distance-field effects".
    use common::gi::{GI_SIZE, check_halos, draw_halos};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let target = Target::new(&gpu, GI_SIZE);
        let mut renderer = common::renderer(&gpu, 1);
        draw_halos(&gpu, &mut renderer, &target);
        let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
        check_halos(&rgba)
            .unwrap_or_else(|e| panic!("{r:?}: {e}{}", write_failure("halos", r, GI_SIZE, &rgba)));
    }
}

#[test]
fn gi_read_keeps_a_walls_far_side_off_its_dark_side() {
    // Design 3.2's occlusion-guarded upsample, at Medium.
    use common::gi::{GI_SIZE, check_gi_guard, draw_gi_guard};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, GI_SIZE);
        draw_gi_guard(&gpu, &mut renderer, &target);
        let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
        check_gi_guard(&rgba).unwrap_or_else(|e| {
            panic!("{r:?}: {e}{}", write_failure("gi-guard", r, GI_SIZE, &rgba))
        });
    }
}

#[test]
fn gi_lights_art_facing_the_viewer_by_the_lights_elevation() {
    // Flat maps face the viewer, so their light comes through the front map and the sine of
    // GI's elevation, set to 30 degrees here: half at both, against the plain sprite (`DECISIONS.md`, "3b-GI M7,
    // reading cascade 1").
    use common::gi::{GI_SIZE, check_gi_mapped_native, draw_gi_mapped};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, GI_SIZE);
        draw_gi_mapped(&gpu, &mut renderer, &target);
        let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
        check_gi_mapped_native(&rgba).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    }
}

#[test]
fn gi_point_lights_mark_emission_and_the_field() {
    // `DECISIONS.md`, "3b-GI M3, part (c), K2".
    use common::gi::{GI_SIZE, check_gi_marks, draw_gi_points};
    use engine_render::light::PointLight;
    use engine_render::transform::Transform;
    let light = PointLight::new(Color::linear(1.0, 1.0, 1.0, 1.0), 200.0, 40.0);
    let at = [(-10.0, 0.0), (-7.0, 0.0), (30.0, 10.0)].map(|(x, y)| Transform::at(x, y));
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, GI_SIZE);
        draw_gi_points(
            &gpu,
            &mut renderer,
            &target,
            common::gi::GI_FULL,
            1.0,
            &[light; 3],
            &at,
        );
        let inputs = block_on(renderer.read_gi_inputs(&gpu, 0)).unwrap();
        let distance = block_on(renderer.read_gi_distance(&gpu, 0)).unwrap();
        check_gi_marks(&inputs, &distance).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    }
}

#[test]
fn gi_memory_counts_gis_targets_alone() {
    // Design 3.4's budgets are for GI, not everything a frame holds.
    use common::gi::{GI_SIZE, draw_gi_lit_scene};
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let target = Target::new(&gpu, GI_SIZE);
    let plain = common::renderer(&gpu, 1);
    assert_eq!(plain.gi_target_memory(), 0);
    let mut renderer = common::renderer(&gpu, 1);
    draw_gi_lit_scene(&gpu, &mut renderer, &target);
    let gi = renderer.gi_target_memory();
    let all = renderer.gpu_memory().targets;
    assert!(gi > 0, "GI has targets");
    assert!(gi < all, "the frame has others too: {gi} of {all}");
}

#[test]
fn gi_fits_its_memory_budgets() {
    use common::gi::{GI_MEMORY_BUDGETS, draw_gi_points};
    use engine_render::light::PointLight;
    use engine_render::transform::Transform;
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let light = PointLight::new(Color::linear(1.0, 1.0, 1.0, 1.0), 200.0, 40.0);
    for (who, preset, size, budget) in GI_MEMORY_BUDGETS {
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, size);
        let at = [Transform::at(0.0, 0.0)];
        draw_gi_points(&gpu, &mut renderer, &target, preset, 1.0, &[light], &at);
        let mib = renderer.gi_target_memory() as f64 / (1024.0 * 1024.0);
        assert!(
            mib <= budget,
            "{who}: {preset:?} takes {mib:.1} MiB of {budget}"
        );
    }
}

/// The sphere's frame as `art` under `lamps`.
fn gi_direction_frame(
    gpu: &engine_render::gpu::Gpu,
    art: common::gi::GiSphereArt,
    elevation: f32,
    lamps: &[common::gi::GiLamp],
) -> Vec<u8> {
    let mut renderer = common::renderer(gpu, 1);
    let target = Target::new(gpu, common::gi::GI_DIRECTION_SIZE);
    common::gi::draw_gi_direction(gpu, &mut renderer, &target, art, elevation, lamps);
    block_on(read_rgba(gpu, &target)).unwrap()
}

#[test]
fn gi_lights_normal_art_from_the_lights_direction() {
    // `DECISIONS.md`, "3b-GI M7, reading cascade 1".
    use common::gi::{GiSphereArt, gi_direction_error};
    let lambert = |n: [f64; 3], d: [f64; 3]| (n[0] * d[0] + n[1] * d[1] + n[2] * d[2]).max(0.0);
    for r in native() {
        let gpu = gpu(r).unwrap();
        for lamps in [
            vec![((60.0, 0.0), [0.8, 0.8, 0.8])],
            vec![((-40.0, -40.0), [0.8, 0.8, 0.8])],
        ] {
            for elevation in [30.0, 60.0] {
                let plain = gi_direction_frame(&gpu, GiSphereArt::Plain, elevation, &lamps);
                let art = gi_direction_frame(&gpu, GiSphereArt::Normal, elevation, &lamps);
                let (mean, worst, n) = gi_direction_error(&art, &plain, &lamps, elevation, lambert);
                println!("{r:?} {lamps:?} at {elevation}: mean {mean:.3} worst {worst:.3} of {n}");
                assert!(n > 500, "{r:?}: {n} texels read");
                assert!(mean <= 0.02, "{r:?} {lamps:?}: mean {mean}");
                assert!(worst <= 0.08, "{r:?} {lamps:?}: worst {worst}");
            }
        }
    }
}

#[test]
fn gi_lights_six_way_art_by_the_half_axis_rule() {
    use common::gi::{GiSphereArt, gi_direction_error};
    let half_axis = |n: [f64; 3], d: [f64; 3]| {
        (0..3)
            .map(|i| n[i].max(0.0) * d[i].max(0.0) + (-n[i]).max(0.0) * (-d[i]).max(0.0))
            .sum::<f64>()
    };
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let lamps = [((60.0, 0.0), [0.8, 0.8, 0.8])];
    let plain = gi_direction_frame(&gpu, GiSphereArt::Plain, 30.0, &lamps);
    let art = gi_direction_frame(&gpu, GiSphereArt::SixWay, 30.0, &lamps);
    let (mean, worst, n) = gi_direction_error(&art, &plain, &lamps, 30.0, half_axis);
    println!("six-way: mean {mean:.3} worst {worst:.3} of {n}");
    assert!(n > 500, "{n} texels read");
    assert!(mean <= 0.02, "mean {mean}");
    assert!(worst <= 0.08, "worst {worst}");
}

#[test]
fn gi_lights_art_that_blocks_light_from_outside_itself() {
    // A sphere that blocks light can't see through itself: each pixel reads outside its surface.
    use common::gi::{GiSphereArt, draw_gi_direction_blocking, gi_direction_error};
    let lambert = |n: [f64; 3], d: [f64; 3]| (n[0] * d[0] + n[1] * d[1] + n[2] * d[2]).max(0.0);
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let lamps = [((60.0, 0.0), [0.8, 0.8, 0.8])];
    let frame = |art| {
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, common::gi::GI_DIRECTION_SIZE);
        draw_gi_direction_blocking(&gpu, &mut renderer, &target, art, 30.0, &lamps);
        block_on(read_rgba(&gpu, &target)).unwrap()
    };
    let (plain, art) = (frame(GiSphereArt::Plain), frame(GiSphereArt::Normal));
    let (mean, worst, n) = gi_direction_error(&art, &plain, &lamps, 30.0, lambert);
    println!("blocking: mean {mean:.3} worst {worst:.3} of {n}");
    assert!(n > 200, "{n} texels read");
    assert!(mean <= 0.05, "mean {mean}");
    assert!(worst <= 0.18, "worst {worst}");
}

/// [`common::gi::draw_gi_height`]'s frame.
fn gi_height_frame(
    gpu: &engine_render::gpu::Gpu,
    tall: bool,
    elevation: f32,
    zoom: f64,
    lamps: &[common::gi::GiLamp],
) -> Vec<u8> {
    let mut renderer = common::renderer(gpu, 1);
    let target = Target::new(gpu, common::gi::GI_HEIGHT_SIZE);
    common::gi::draw_gi_height(gpu, &mut renderer, &target, tall, elevation, zoom, lamps);
    block_on(read_rgba(gpu, &target)).unwrap()
}

#[test]
fn gi_height_casts_a_shadow_as_long_as_it_should() {
    // A 16-unit bar, lit from the left at 45 degrees: its shadow falls to the right, 16 units long
    // (`DECISIONS.md`, "3b-GI M7, height self-shadowing"), at any zoom.
    use common::gi::{GI_HEIGHT_BAR, gi_height_at};
    for r in native() {
        let gpu = gpu(r).unwrap();
        for zoom in [1.0, 2.0] {
            // Inside the zoomed view's domain.
            let lamp_x = if zoom > 1.0 { -50.0 } else { -140.0 };
            let lamps = [((lamp_x, 48.0), [0.9, 0.9, 0.9])];
            let flat = gi_height_frame(&gpu, false, 45.0, zoom, &lamps);
            let tall = gi_height_frame(&gpu, true, 45.0, zoom, &lamps);
            let bar = GI_HEIGHT_BAR as f64 + 1.0;
            let ratio = |x: f64| gi_height_at(&tall, x, zoom) / gi_height_at(&flat, x, zoom);
            let name = format!("{r:?} at zoom {zoom}");
            // Before the bar, and past the shadow's end: as if it weren't there.
            for x in [bar - 30.0, bar - 8.0, bar + 21.0, bar + 30.0] {
                let v = ratio(x);
                assert!(v > 0.95, "{name}: {x} is {v}");
            }
            // In the shadow: dark.
            for x in [bar + 3.0, bar + 8.0, bar + 13.0] {
                let v = ratio(x);
                assert!(v < 0.2, "{name}: {x} is {v}");
            }
        }
    }
}

#[test]
fn gi_height_lets_opposite_lamps_each_cast_a_shadow() {
    // Four sectors keep them apart: each side of the bar loses only the far lamp's light.
    use common::gi::{GI_HEIGHT_BAR, gi_height_at};
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let lamps = [
        ((-140.0, 48.0), [0.9, 0.9, 0.9]),
        ((236.0, 48.0), [0.9, 0.9, 0.9]),
    ];
    let flat = gi_height_frame(&gpu, false, 45.0, 1.0, &lamps);
    let tall = gi_height_frame(&gpu, true, 45.0, 1.0, &lamps);
    let bar = GI_HEIGHT_BAR as f64 + 1.0;
    for x in [bar - 8.0, bar + 8.0] {
        let v = gi_height_at(&tall, x, 1.0) / gi_height_at(&flat, x, 1.0);
        assert!((0.35..=0.65).contains(&v), "{x} is {v}");
    }
}

#[test]
fn gi_keeps_two_colours_apart_on_normal_art() {
    // Red from the left and blue from the right: each colour follows its own lamp.
    use common::gi::{GiSphereArt, gi_direction_error};
    let lambert = |n: [f64; 3], d: [f64; 3]| (n[0] * d[0] + n[1] * d[1] + n[2] * d[2]).max(0.0);
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let lamps = [
        ((-60.0, 0.0), [0.9, 0.0, 0.0]),
        ((60.0, 0.0), [0.0, 0.0, 0.9]),
    ];
    let plain = gi_direction_frame(&gpu, GiSphereArt::Plain, 30.0, &lamps);
    let art = gi_direction_frame(&gpu, GiSphereArt::Normal, 30.0, &lamps);
    let (mean, worst, n) = gi_direction_error(&art, &plain, &lamps, 30.0, lambert);
    println!("two colours: mean {mean:.3} worst {worst:.3} of {n}");
    assert!(mean <= 0.02, "mean {mean}");
    assert!(worst <= 0.08, "worst {worst}");
    // The sphere's left edge is red and its right edge blue.
    let (w, h) = common::gi::GI_DIRECTION_SIZE;
    let texel = |x: u32| {
        let at = (4 * ((h / 2) * w + w / 2 - 16 + x)) as usize;
        [art[at], art[at + 2]]
    };
    let (left, right) = (texel(3), texel(28));
    assert!(left[0] > 2 * left[1].max(1), "left {left:?}");
    assert!(right[1] > 2 * right[0].max(1), "right {right:?}");
}

#[test]
fn gi_lights_take_a_pass_only_where_there_are_lights() {
    // Having the lights' code in the main pass cost 2.9 ms with no lights on the Arc, so it draws
    // separately (`DECISIONS.md`, "3b-GI M6, lights in their own pass").
    use common::gi::{GI_SIZE, draw_gi_lit_scene, draw_gi_points};
    use engine_render::light::PointLight;
    use engine_render::transform::Transform;
    let count = |renderer: &engine_render::renderer::Renderer, label: &str| {
        let cost = renderer.last_frame_cost().unwrap();
        cost.passes.iter().filter(|p| p.label == label).count()
    };
    for r in native() {
        let gpu = gpu(r).unwrap();
        let target = Target::new(&gpu, GI_SIZE);

        let mut dark = common::renderer(&gpu, 1);
        draw_gi_lit_scene(&gpu, &mut dark, &target);
        assert!(count(&dark, "gi cascade") > 0, "{r:?}");
        assert_eq!(count(&dark, "gi lights"), 0, "{r:?}: no lights, no pass");

        let light = PointLight::new(Color::linear(1.0, 1.0, 1.0, 1.0), 200.0, 40.0);
        let mut lit = common::renderer(&gpu, 1);
        draw_gi_points(
            &gpu,
            &mut lit,
            &target,
            common::gi::GI_FULL,
            1.0,
            &[light],
            &[Transform::at(0.0, 0.0)],
        );
        let levels = count(&lit, "gi cascade");
        assert_eq!(count(&lit, "gi lights"), levels, "{r:?}: one per level");
    }
}

#[test]
fn gi_point_lights_follow_3bs_curve() {
    let _turn = heavy_gi_turn();
    // Design 4.6.1's calibration on K2 (`DECISIONS.md`, "3b-GI M3, K2's rays and bars").
    use common::gi::{
        GI_CALIBRATIONS, GI_LARGE_CALIBRATION, check_gi_calibration, draw_gi_calibration,
        gi_calibration_report,
    };
    use engine_render::gi::GiPreset;
    for r in native() {
        let gpu = gpu(r).unwrap();
        let run = |c: common::gi::GiCalibration, preset| {
            let mut renderer = common::renderer(&gpu, 1);
            let target = Target::new(&gpu, c.size);
            draw_gi_calibration(&gpu, &mut renderer, &target, c, preset);
            let d = block_on(renderer.read_gi_inputs(&gpu, 0)).unwrap().domain;
            let irradiance = block_on(renderer.read_gi_irradiance(&gpu, 0)).unwrap();
            gi_calibration_report(c, d, &irradiance, |_| 1.0)
        };
        for c in GI_CALIBRATIONS.into_iter().chain([GI_LARGE_CALIBRATION]) {
            let name = format!("{r:?} core {} at zoom {}", c.core, c.zoom);
            check_gi_calibration(&name, &run(c, common::gi::GI_FULL))
                .unwrap_or_else(|e| panic!("{e}"));
        }
        // The High preset is gated; Medium is printed for M6.
        check_gi_calibration(
            &format!("{r:?} at High"),
            &run(GI_CALIBRATIONS[0], GiPreset::High),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let report = run(GI_CALIBRATIONS[0], GiPreset::Medium);
        eprintln!("{r:?} GI calibration at Medium: {report:?}");
        assert!(report.samples > 0);
    }
}

#[test]
fn gi_spots_keep_3bs_cone_away_from_its_edge() {
    use common::gi::{check_gi_spot, draw_gi_spot};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, (320, 320));
        draw_gi_spot(&gpu, &mut renderer, &target);
        let d = block_on(renderer.read_gi_inputs(&gpu, 0)).unwrap().domain;
        let irradiance = block_on(renderer.read_gi_irradiance(&gpu, 0)).unwrap();
        check_gi_spot(d, &irradiance).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    }
}

#[test]
fn gi_walls_shadow_point_lights() {
    use common::gi::{check_gi_wall, draw_gi_wall};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, (320, 320));
        draw_gi_wall(&gpu, &mut renderer, &target);
        let d = block_on(renderer.read_gi_inputs(&gpu, 0)).unwrap().domain;
        let irradiance = block_on(renderer.read_gi_irradiance(&gpu, 0)).unwrap();
        check_gi_wall(d, &irradiance).unwrap_or_else(|e| panic!("{r:?}: {e}"));
        let distance = block_on(renderer.read_gi_distance(&gpu, 0)).unwrap();
        common::gi::check_gi_field_reach(&distance).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    }
}

#[test]
fn gi_overlapping_lights_both_arrive() {
    use common::gi::{check_gi_cluster, draw_gi_cluster};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, (320, 320));
        draw_gi_cluster(&gpu, &mut renderer, &target);
        let d = block_on(renderer.read_gi_inputs(&gpu, 0)).unwrap().domain;
        let irradiance = block_on(renderer.read_gi_irradiance(&gpu, 0)).unwrap();
        check_gi_cluster(d, &irradiance).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    }
}

#[test]
fn gi_irradiance_holds_still_while_panning() {
    let _turn = heavy_gi_turn();
    // Q3 (`DECISIONS.md`, "3b-GI M3, part (d)"): bit-identical at world-fixed points on WARP, and
    // within lavapipe's half-float noise in its sprites' emission.
    use common::gi::{
        GI_PAN_SETTLE, GI_PAN_SPEEDS, GI_SIZE, GiPanReport, draw_gi_pan, gi_pan_center,
        gi_pan_domain, gi_pan_draws,
    };
    let pan = |gpu: &engine_render::gpu::Gpu, speed: f64, frames: u32, untidy: bool| {
        let mut renderer = common::renderer(gpu, 1);
        let target = Target::new(gpu, GI_SIZE);
        let mut report = GiPanReport::default();
        for frame in (0..frames).filter(|f| gi_pan_draws(speed, *f)) {
            let center = gi_pan_center(speed, frame);
            // Bounce settles first: Q3 is about a steady scene.
            if frame == 0 {
                draw_gi_pan(gpu, &mut renderer, &target, center, true, untidy);
                for _ in 0..GI_PAN_SETTLE {
                    draw_gi_pan(gpu, &mut renderer, &target, center, false, untidy);
                    let _ = block_on(read_rgba(gpu, &target));
                }
            }
            draw_gi_pan(gpu, &mut renderer, &target, center, false, untidy);
            let d = gi_pan_domain(center);
            if frame == 0 {
                let read = block_on(renderer.read_gi_inputs(gpu, 0)).unwrap().domain;
                assert_eq!(read, d, "the renderer's domain");
            }
            let surface = block_on(renderer.read_gi_surface(gpu, 0)).unwrap();
            report.add(d, block_on(renderer.read_gi_irradiance(gpu, 0)).unwrap());
            report.add_frame(
                center,
                &block_on(read_rgba(gpu, &target)).unwrap(),
                d,
                &surface,
            );
        }
        report
    };
    for r in native() {
        let gpu = gpu(r).unwrap();
        let share = if r == Rasterizer::Lavapipe {
            0.002
        } else {
            0.0
        };
        for (speed, frames) in GI_PAN_SPEEDS {
            pan(&gpu, speed, frames, false)
                .check(&format!("{r:?} at {speed}"), share)
                .unwrap_or_else(|e| panic!("{e}"));
        }
    }
    let gpu = gpu(Rasterizer::Warp).unwrap();
    pan(&gpu, 1.0, 240, true)
        .check("WARP, untidy positions", 0.001)
        .unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn gi_walls_inside_a_lights_mark_still_shadow_it() {
    use common::gi::{check_gi_close_wall, draw_gi_close_wall};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, (320, 320));
        draw_gi_close_wall(&gpu, &mut renderer, &target);
        let d = block_on(renderer.read_gi_inputs(&gpu, 0)).unwrap().domain;
        let irradiance = block_on(renderer.read_gi_irradiance(&gpu, 0)).unwrap();
        check_gi_close_wall(d, &irradiance).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    }
}

/// The heaviest GI tests take turns: at once on a software rasterizer, a frame of one could wait past
/// `GPU_WAIT_LIMIT` behind the others.
fn heavy_gi_turn() -> std::sync::MutexGuard<'static, ()> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Draws `frames` frames of a reference scene, giving each frame's free mean and the last surface and
/// irradiance. Each frame waits on the GPU, so they can't queue past its time limit.
fn settle_gi_grid(
    gpu: &engine_render::gpu::Gpu,
    scene: &engine_testkit::gi_reference::GiScene,
    frames: usize,
) -> (Vec<f64>, Vec<[f32; 4]>, Vec<[f32; 4]>) {
    use common::gi::{GiGrid, gi_free_mean};
    let mut renderer = common::renderer(gpu, 1);
    let grid = GiGrid::load(gpu, &mut renderer, scene, 1.0);
    let target = Target::new(gpu, grid.size);
    let mut totals = Vec::new();
    for _ in 0..frames {
        grid.draw(gpu, &mut renderer, &target);
        let irradiance = block_on(renderer.read_gi_irradiance(gpu, 0)).unwrap();
        totals.push(gi_free_mean(scene, grid.domain(), &irradiance));
    }
    let surface = block_on(renderer.read_gi_surface(gpu, 0)).unwrap();
    let irradiance = block_on(renderer.read_gi_irradiance(gpu, 0)).unwrap();
    (totals, surface, irradiance)
}

#[test]
fn gi_bounce_settles_in_a_closed_box() {
    let _turn = heavy_gi_turn();
    // Q5 (`DECISIONS.md`, "3b-GI M4, the bars").
    use common::gi::{check_gi_box, gi_box};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let (scene, want) = gi_box(0.9);
        let (totals, _, irradiance) = settle_gi_grid(&gpu, &scene, 60);
        check_gi_box(
            &format!("{r:?} 0.9"),
            &totals,
            want,
            Some(0.08),
            &irradiance,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }
    // The stress case: stable, its level printed. It's steady by frame 100.
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let (scene, want) = gi_box(0.99);
    let (totals, _, irradiance) = settle_gi_grid(&gpu, &scene, 100);
    check_gi_box("Warp 0.99", &totals, want, None, &irradiance).unwrap_or_else(|e| panic!("{e}"));
}

/// [`common::gi::gi_fog_room`] under `fog`, settled over `frames`: its domain and irradiance.
fn settle_gi_fog(
    gpu: &engine_render::gpu::Gpu,
    fog: Vec<engine_render::fog::FogRange>,
    frames: usize,
) -> (engine_render::gi::internal::Domain, Vec<[f32; 4]>) {
    use common::gi::{GiGrid, gi_fog_room};
    let scene = gi_fog_room();
    let mut renderer = common::renderer(gpu, 1);
    let mut grid = GiGrid::load(gpu, &mut renderer, &scene, 1.0);
    grid.fog = fog;
    let target = Target::new(gpu, grid.size);
    for _ in 0..frames {
        grid.draw(gpu, &mut renderer, &target);
    }
    let irradiance = block_on(renderer.read_gi_irradiance(gpu, 0)).unwrap();
    (grid.domain(), irradiance)
}

#[test]
fn gi_fog_dims_light_as_the_reference_does() {
    let _turn = heavy_gi_turn();
    // M9 (`DECISIONS.md`, "3b-GI M9, participating media", fog as a medium): black fog only
    // absorbs, which the CPU reference models texel by texel.
    use common::gi::{check_gi_fog, gi_fog};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let (d, irradiance) = settle_gi_fog(&gpu, vec![gi_fog(Color::BLACK, 0.03)], 3);
        check_gi_fog(d, &irradiance, 0.03).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    }
}

#[test]
fn gi_fog_shows_the_light_it_catches() {
    let _turn = heavy_gi_turn();
    // M9: white fog passes as much as black, and shows the light it catches, so the room is
    // brighter in and above it; tinted fog passes its own color most.
    use common::gi::{gi_fog, gi_fog_bands};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let bands = |color| {
            let (d, irradiance) = settle_gi_fog(&gpu, vec![gi_fog(color, 0.03)], 12);
            gi_fog_bands(d, &irradiance)
        };
        let black = bands(Color::BLACK);
        let white = bands(Color::WHITE);
        let blue = bands(Color::linear(0.3, 0.6, 1.0, 1.0));
        eprintln!("{r:?}: black {black:?}, white {white:?}, blue {blue:?}");
        for k in 0..3 {
            assert!(
                white[k][0] > 1.05 * black[k][0],
                "{r:?} band {k}: white {:?}, black {:?}",
                white[k],
                black[k]
            );
        }
        let clear = blue[0];
        assert!(
            clear[2] > 1.2 * clear[0] && clear[1] > clear[0],
            "{r:?}: through blue fog {clear:?}"
        );
    }
}

#[test]
fn gi_tinted_glass_passes_tinted_light_as_the_reference_does() {
    let _turn = heavy_gi_turn();
    // M9 (`DECISIONS.md`, "3b-GI M9, participating media").
    use common::gi::{GiGrid, check_gi_glass};
    use engine_testkit::gi_scenes::{Mode, glass};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let scene = glass(Mode::Fractional);
        let mut renderer = common::renderer(&gpu, 1);
        let d = GiGrid::load(&gpu, &mut renderer, &scene, 1.0).domain();
        let (_, _, irradiance) = settle_gi_grid(&gpu, &scene, 25);
        check_gi_glass(d, &irradiance).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    }
}

#[test]
fn gi_walls_match_the_reference_on_both_faces() {
    let _turn = heavy_gi_turn();
    // Q9.
    use common::gi::{GiGrid, check_gi_lit_wall};
    use engine_testkit::gi_scenes::lit_wall;
    for r in native() {
        let gpu = gpu(r).unwrap();
        let scene = lit_wall();
        let mut renderer = common::renderer(&gpu, 1);
        let d = GiGrid::load(&gpu, &mut renderer, &scene, 1.0).domain();
        let (_, surface, _) = settle_gi_grid(&gpu, &scene, 25);
        check_gi_lit_wall(d, &surface).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    }
}

/// One grid scene's domain, surface light and irradiance after a few frames with these settings.
fn gi_grid_with(
    gpu: &engine_render::gpu::Gpu,
    scene: &engine_testkit::gi_reference::GiScene,
    rim: f32,
    sky: engine_render::gi::GiSky,
    view: Option<engine_render::scene::View>,
) -> (
    engine_render::gi::internal::Domain,
    Vec<[f32; 4]>,
    Vec<[f32; 4]>,
) {
    use common::gi::{GI_FULL, GiGrid};
    use engine_render::gi::{Gi, GiDomain};
    let mut renderer = common::renderer(gpu, 1);
    let settings = Gi {
        preset: GI_FULL,
        domains: vec![GiDomain::group(0..=0)],
        bounce: 1.0,
        rim,
        disc_budget: 0,
        elevation: engine_render::gi::GI_ELEVATION,
        height_scale: engine_render::gi::GI_HEIGHT_SCALE,
        sky,
    };
    let grid = GiGrid::load_gi(gpu, &mut renderer, scene, settings);
    let target = Target::new(gpu, grid.size);
    for _ in 0..6 {
        match view {
            Some(view) => grid.draw_zoomed(gpu, &mut renderer, &target, view),
            None => grid.draw(gpu, &mut renderer, &target),
        }
    }
    let surface = block_on(renderer.read_gi_surface(gpu, 0)).unwrap();
    let irradiance = block_on(renderer.read_gi_irradiance(gpu, 0)).unwrap();
    let domain = match view {
        Some(view) => grid.domain_of(view),
        None => grid.domain(),
    };
    (domain, surface, irradiance)
}

/// Q4's run: brightness at the view's left edge, frame by frame, as a point light comes toward it
/// from outside the domain, by moving the light (`pan` false) or the camera (`pan` true).
fn gi_entry_run(gpu: &engine_render::gpu::Gpu, radius: f64, pan: bool) -> Vec<f64> {
    use common::gi::{draw_gi_points_seen, gi_texel_at};
    use engine_render::color::Color;
    use engine_render::light::PointLight;
    use engine_render::transform::Transform;
    let preset = engine_render::gi::GiPreset::Custom(engine_render::gi::GiQuality {
        scale: 1.0,
        spacing: 2,
        margin: 0.25,
        rays: 1,
        fix_under: engine_render::gi::GI_FIX_UNDER,
    });
    let light = PointLight::new(Color::linear(2.0, 2.0, 2.0, 1.0), radius, 16.0);
    let mut values = Vec::new();
    // Until the light is 2 × its core from the sample: closer, the curve itself is steep.
    for frame in 0..=40 {
        let x = -320.0 + 4.0 * frame as f64;
        let (center, at, sample) = if pan {
            ((-x, 0.0), Transform::at(0.0, 0.0), (-x - 127.0, 0.0))
        } else {
            ((0.0, 0.0), Transform::at(x, 0.0), (-127.0, 0.0))
        };
        let mut renderer = common::renderer(gpu, 1);
        let target = Target::new(gpu, (256, 144));
        // A speck keeps the group in GI while the light is off the domain.
        let speck = [(center.0 + 100.0, 60.0, 2.0, 2.0)];
        draw_gi_points_seen(
            gpu,
            &mut renderer,
            &target,
            preset,
            center,
            1.0,
            &[light],
            &[at],
            &speck,
        );
        let d = block_on(renderer.read_gi_inputs(gpu, 0)).unwrap().domain;
        let irradiance = block_on(renderer.read_gi_irradiance(gpu, 0)).unwrap();
        values.push(gi_texel_at(d, &irradiance, sample)[0] as f64);
    }
    values
}

#[test]
fn gi_lights_enter_from_off_screen_without_popping() {
    let _turn = heavy_gi_turn();
    use common::gi::check_gi_entry;
    for r in native() {
        let gpu = gpu(r).unwrap();
        for radius in [64.0, 192.0] {
            for pan in [false, true] {
                let name = format!("{r:?} radius {radius}, panning {pan}");
                check_gi_entry(&name, &gi_entry_run(&gpu, radius, pan))
                    .unwrap_or_else(|e| panic!("{e}"));
            }
        }
    }
}

/// The two probe spacings Q1 and Q2 are held to, at GI texels one world unit wide.
fn gi_m5_presets() -> [(&'static str, engine_render::gi::GiPreset); 2] {
    use engine_render::gi::{GiPreset, GiQuality};
    [
        ("spacing 1", common::gi::GI_FULL),
        (
            "spacing 2",
            GiPreset::Custom(GiQuality {
                scale: 1.0,
                spacing: 2,
                margin: 0.25,
                rays: 1,
                fix_under: engine_render::gi::GI_FIX_UNDER,
            }),
        ),
    ]
}

#[test]
fn gi_point_lights_dont_ring() {
    // Q1 (`DECISIONS.md`, "3b-GI M5"). A small glowing shape's numbers are printed, not gated.
    let _turn = heavy_gi_turn();
    use common::gi::{check_gi_point_profile, draw_gi_points_walled, gi_profile, gi_ringing};
    use engine_render::color::Color;
    use engine_render::light::PointLight;
    use engine_render::transform::Transform;
    for r in native() {
        let gpu = gpu(r).unwrap();
        for (name, preset) in gi_m5_presets() {
            let mut renderer = common::renderer(&gpu, 1);
            let target = Target::new(&gpu, (256, 256));
            let light = PointLight::new(Color::linear(2.0, 2.0, 2.0, 1.0), 256.0, 8.0);
            let at = Transform::at(0.0, 0.0);
            draw_gi_points_walled(
                &gpu,
                &mut renderer,
                &target,
                preset,
                1.0,
                &[light],
                &[at],
                &[],
            );
            let d = block_on(renderer.read_gi_inputs(&gpu, 0)).unwrap().domain;
            let irradiance = block_on(renderer.read_gi_irradiance(&gpu, 0)).unwrap();
            let want = |x: f64| 2.0 * engine_render::light::falloff(x, 256.0, 8.0);
            let profile = gi_profile(d, &irradiance, (0.0, 0.0), 3, 110, want);
            check_gi_point_profile(&format!("{r:?} {name}"), profile)
                .unwrap_or_else(|e| panic!("{e}"));
            let (d, _, irradiance) =
                gi_grid_preset(&gpu, &engine_testkit::gi_scenes::ringing_probe(), preset);
            eprintln!(
                "GI Q1 {r:?} {name}, a 2×2 glowing shape: {:?}",
                gi_ringing(d, &irradiance)
            );
        }
    }
}

/// A grid scene's domain, surface light and irradiance after a few frames at `preset`.
fn gi_grid_preset(
    gpu: &engine_render::gpu::Gpu,
    scene: &engine_testkit::gi_reference::GiScene,
    preset: engine_render::gi::GiPreset,
) -> (
    engine_render::gi::internal::Domain,
    Vec<[f32; 4]>,
    Vec<[f32; 4]>,
) {
    use common::gi::GiGrid;
    use engine_render::gi::{GI_RIM, Gi, GiDomain, GiSky};
    let mut renderer = common::renderer(gpu, 1);
    let settings = Gi {
        preset,
        domains: vec![GiDomain::group(0..=0)],
        bounce: 1.0,
        rim: GI_RIM,
        disc_budget: 0,
        elevation: engine_render::gi::GI_ELEVATION,
        height_scale: engine_render::gi::GI_HEIGHT_SCALE,
        sky: GiSky::Ambient,
    };
    let grid = GiGrid::load_gi(gpu, &mut renderer, scene, settings);
    let target = Target::new(gpu, grid.size);
    for _ in 0..3 {
        grid.draw(gpu, &mut renderer, &target);
    }
    let surface = block_on(renderer.read_gi_surface(gpu, 0)).unwrap();
    let irradiance = block_on(renderer.read_gi_irradiance(gpu, 0)).unwrap();
    (grid.domain(), surface, irradiance)
}

/// Q2 over these thicknesses and offsets (in sixteenths of a texel), at all three angles.
fn gi_thin_walls_hold(r: Rasterizer, thicknesses: &[f64], offsets: &[u32]) {
    use common::gi::{check_gi_thin_wall, gi_thin_region};
    use engine_testkit::gi_scenes::thin_wall;
    let gpu = gpu(r).unwrap();
    for (name, preset) in gi_m5_presets() {
        let region = |thickness: f64, offset: f64, angle: f64| {
            let scene = thin_wall(thickness, offset, angle);
            let (d, _, irradiance) = gi_grid_preset(&gpu, &scene, preset);
            gi_thin_region(d, &irradiance)
        };
        let open = region(0.0, 0.0, 0.0);
        let thick = region(16.0, 0.0, 0.0);
        for angle in [0.0, 30.0, 45.0] {
            for &thickness in thicknesses {
                for &offset in offsets {
                    let got = region(thickness, offset as f64 / 16.0, angle);
                    let label = format!("{r:?} {name}, {thickness} thick, {offset}/16, {angle}°");
                    check_gi_thin_wall(&label, got, thick, open).unwrap_or_else(|e| panic!("{e}"));
                }
            }
        }
    }
}

#[test]
fn gi_walls_at_the_minimum_thickness_dont_leak() {
    // Q2's check on a sample of its cases; the whole grid is the ignored test below.
    let _turn = heavy_gi_turn();
    for r in native() {
        gi_thin_walls_hold(r, &[2.0, 2.25, 3.0], &[0, 8]);
    }
}

#[test]
#[ignore = "Q2's whole grid takes many minutes; run by hand when the march changes"]
fn gi_walls_at_the_minimum_thickness_dont_leak_anywhere() {
    let thicknesses: Vec<f64> = (0..9).map(|k| 2.0 + 0.25 * k as f64).collect();
    let offsets: Vec<u32> = (0..16).collect();
    gi_thin_walls_hold(Rasterizer::Warp, &thicknesses, &offsets);
}

#[test]
fn gi_walls_stop_light_however_far_behind_them() {
    // Q2 at every distance (`DECISIONS.md`, "3b-GI M5").
    let _turn = heavy_gi_turn();
    use common::gi::{check_gi_leak, gi_far_wall};
    for r in native() {
        let gpu = gpu(r).unwrap();
        for (name, preset) in gi_m5_presets() {
            let (d, _, open) = gi_grid_preset(&gpu, &gi_far_wall(0.0), preset);
            for thickness in [2.0, 8.0] {
                let (_, _, walled) = gi_grid_preset(&gpu, &gi_far_wall(thickness), preset);
                let label = format!("{r:?} {name}, {thickness} thick");
                check_gi_leak(&label, d, &walled, &open).unwrap_or_else(|e| panic!("{e}"));
            }
        }
    }
}

#[test]
fn gi_auto_starts_from_the_device_and_changes_level_from_its_timings() {
    // `DECISIONS.md`, "GI follows the machine".
    let _turn = heavy_gi_turn();
    use common::gi::{GiGrid, gi_rock};
    use engine_render::gi::internal::gi_auto_level;
    use engine_render::gi::{GI_RIM, Gi, GiDomain, GiPreset, GiSky};
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    let settings = Gi {
        preset: GiPreset::Auto,
        domains: vec![GiDomain::group(0..=0)],
        bounce: 1.0,
        rim: GI_RIM,
        disc_budget: 0,
        elevation: engine_render::gi::GI_ELEVATION,
        height_scale: engine_render::gi::GI_HEIGHT_SCALE,
        sky: GiSky::Ambient,
    };
    let grid = GiGrid::load_gi(&gpu, &mut renderer, &gi_rock(), settings);
    // WARP is a software device, so it starts at the bottom.
    assert_eq!(renderer.gi_auto_level(), Some(0));
    assert_eq!(renderer.gi_quality(), Some(gi_auto_level(0)));
    // Plenty of spare time: it climbs, and rendering carries on at each level.
    let target = Target::new(&gpu, grid.size);
    renderer.set_frame_period_ms(1000.0 / 60.0);
    for _ in 0..200 {
        renderer.gi_auto_observe(1.0, 0.1, grid.size);
    }
    let climbed = renderer.gi_auto_level().unwrap();
    assert!(climbed > 0, "it should have climbed");
    assert_eq!(renderer.gi_quality(), Some(gi_auto_level(climbed)));
    renderer.set_gpu_timing(false);
    grid.draw(&gpu, &mut renderer, &target);
    let irradiance = block_on(renderer.read_gi_irradiance(&gpu, 0)).unwrap();
    assert!(irradiance.iter().flatten().all(|v| v.is_finite()));
    // Then frames run over: it backs off.
    for _ in 0..40 {
        renderer.gi_auto_observe(40.0, 30.0, grid.size);
    }
    assert!(renderer.gi_auto_level().unwrap() < climbed);
    assert!(
        renderer.gi_auto_level_to_store().is_some(),
        "and its first run is over"
    );
}

#[test]
fn gi_auto_starts_where_this_machine_settled_last_time() {
    use common::gi::{GiGrid, gi_rock};
    use engine_render::gi::internal::gi_auto_level;
    use engine_render::gi::{GI_RIM, Gi, GiDomain, GiPreset, GiSky};
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    renderer.set_gi_auto_stored(Some(3));
    let settings = Gi {
        preset: GiPreset::Auto,
        domains: vec![GiDomain::group(0..=0)],
        bounce: 1.0,
        rim: GI_RIM,
        disc_budget: 0,
        elevation: engine_render::gi::GI_ELEVATION,
        height_scale: engine_render::gi::GI_HEIGHT_SCALE,
        sky: GiSky::Ambient,
    };
    GiGrid::load_gi(&gpu, &mut renderer, &gi_rock(), settings);
    assert_eq!(renderer.gi_quality(), Some(gi_auto_level(3)));
    assert_eq!(renderer.gi_auto_level_to_store(), Some(3));
}

#[test]
fn gi_top_levels_stop_walls_and_gather_even_light() {
    // The knobs above Ultra: the bilinear fix everywhere and more rays per direction. At probe spacing
    // 2, since spacing 1 with 2 or more rays passes the 60 s GPU wait on WARP. The knobs don't depend
    // on spacing, and wider spacing is what makes light leak, so it's the harder case for the wall.
    let _turn = heavy_gi_turn();
    use common::gi::{check_gi_furnace, check_gi_leak, gi_far_wall, gi_furnace};
    use engine_render::gi::internal::gi_auto_level;
    use engine_render::gi::{GiPreset, GiQuality};
    let gpu = gpu(Rasterizer::Warp).unwrap();
    for level in [4, 5, 6] {
        let preset = GiPreset::Custom(GiQuality {
            spacing: 2,
            ..gi_auto_level(level)
        });
        let (d, _, open) = gi_grid_preset(&gpu, &gi_far_wall(0.0), preset);
        let (_, _, walled) = gi_grid_preset(&gpu, &gi_far_wall(2.0), preset);
        check_gi_leak(&format!("level {level}"), d, &walled, &open)
            .unwrap_or_else(|e| panic!("{e}"));
        let (d, surface, irradiance) = gi_grid_preset(&gpu, &gi_furnace(), preset);
        check_gi_furnace(d, &irradiance, &surface).unwrap_or_else(|e| panic!("level {level}: {e}"));
    }
}

#[test]
fn gi_small_glowing_shapes_dont_ring() {
    // `DECISIONS.md`, "3b-GI, small glowing shapes". With no discs the same shape rings, so this test
    // can tell the two apart.
    let _turn = heavy_gi_turn();
    use common::gi::{check_gi_disc, draw_gi_small_emitter, gi_disc_curve, gi_profile, gi_ringing};
    use engine_render::gi::GI_DISC_BUDGET;
    for r in native() {
        let gpu = gpu(r).unwrap();
        let read = |budget: usize| {
            let mut renderer = common::renderer(&gpu, 1);
            let target = Target::new(&gpu, (256, 256));
            let at = (128.0, 128.0);
            draw_gi_small_emitter(&gpu, &mut renderer, &target, at, 2.0, budget, &[]);
            let d = block_on(renderer.read_gi_inputs(&gpu, 0)).unwrap().domain;
            let irradiance = block_on(renderer.read_gi_irradiance(&gpu, 0)).unwrap();
            let curve = |x: f64| gi_disc_curve(2.0, x);
            let profile = gi_profile(d, &irradiance, (128.0, 128.0), 4, 110, curve);
            (gi_ringing(d, &irradiance), profile)
        };
        let (without, _) = read(0);
        assert!(without.rise > 1.0, "{r:?}: no ringing to fix: {without:?}");
        let (with, profile) = read(GI_DISC_BUDGET);
        check_gi_disc(&format!("{r:?}"), with, profile).unwrap_or_else(|e| panic!("{e}"));
    }
}

#[test]
fn gi_walls_shadow_small_glowing_shapes() {
    let _turn = heavy_gi_turn();
    use common::gi::{draw_gi_small_emitter, gi_texel_at};
    use engine_render::gi::GI_DISC_BUDGET;
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, (256, 256));
        let at = (64.0, 128.0);
        let wall = [(96.0, -200.0, 2.0, 700.0)];
        draw_gi_small_emitter(&gpu, &mut renderer, &target, at, 2.0, GI_DISC_BUDGET, &wall);
        let d = block_on(renderer.read_gi_inputs(&gpu, 0)).unwrap().domain;
        let irradiance = block_on(renderer.read_gi_irradiance(&gpu, 0)).unwrap();
        assert!(
            gi_texel_at(d, &irradiance, (80.0, 128.0))[0] > 0.05,
            "{r:?}: in front"
        );
        for x in [110.0, 150.0, 220.0] {
            assert_eq!(
                gi_texel_at(d, &irradiance, (x, 128.0))[0],
                0.0,
                "{r:?}: behind, at {x}"
            );
        }
    }
}

#[test]
fn gi_rock_keeps_a_lit_rim_in_world_units() {
    let _turn = heavy_gi_turn();
    use common::gi::{check_gi_rim, gi_rock};
    use engine_render::gi::GiSky;
    use engine_render::scene::View;
    for r in native() {
        let gpu = gpu(r).unwrap();
        let scene = gi_rock();
        let (d, surface, _) = gi_grid_with(&gpu, &scene, 10.0, GiSky::Ambient, None);
        check_gi_rim(d, &surface, 10.0).unwrap_or_else(|e| panic!("{r:?} at zoom 1: {e}"));
        let view = View::new((40.0, 64.0), 2.0);
        let (d, surface, _) = gi_grid_with(&gpu, &scene, 10.0, GiSky::Ambient, Some(view));
        check_gi_rim(d, &surface, 10.0).unwrap_or_else(|e| panic!("{r:?} at zoom 2: {e}"));
    }
}

#[test]
fn gi_rim_along_a_slope_has_no_stripes() {
    let _turn = heavy_gi_turn();
    use common::gi::{gi_slope, gi_slope_stripes};
    use engine_render::gi::GiSky;
    for r in native() {
        let gpu = gpu(r).unwrap();
        let (d, surface, _) = gi_grid_with(&gpu, &gi_slope(), 10.0, GiSky::Ambient, None);
        // A one-texel gradient faced each stair's riser sideways, losing one lamp: 0.82 here.
        for depth in [1, 2, 4] {
            for spread in [2, 3, 5, 8] {
                let stripes = gi_slope_stripes(d, &surface, depth, spread);
                assert!(
                    stripes < 0.1,
                    "{r:?}: depth {depth}, spread {spread}: {stripes}"
                );
            }
        }
    }
}

#[test]
fn gi_rim_under_a_rising_roof_has_no_dark_ticks() {
    let _turn = heavy_gi_turn();
    use common::gi::{gi_rising_roof, gi_roof_darkest};
    use engine_render::gi::GiSky;
    for r in native() {
        let gpu = gpu(r).unwrap();
        // A probe tucked into a stair's corner sees little: 0.20 to 0.47 here, gathering there.
        for (rise, run) in [(1, 3), (1, 5), (1, 8), (3, 16), (1, 12)] {
            let scene = gi_rising_roof(rise, run);
            let (d, surface, _) = gi_grid_with(&gpu, &scene, 10.0, GiSky::Ambient, None);
            let darkest = gi_roof_darkest(d, &surface, rise, run);
            assert!(darkest > 0.6, "{r:?}: slope {rise}/{run}: {darkest}");
        }
    }
}

#[test]
fn gi_glowing_rock_keeps_its_own_light_inside() {
    let _turn = heavy_gi_turn();
    use common::gi::{check_gi_glowing_rock, gi_glowing_rock};
    use engine_render::gi::GiSky;
    for r in native() {
        let gpu = gpu(r).unwrap();
        let (d, surface, _) = gi_grid_with(&gpu, &gi_glowing_rock(), 4.0, GiSky::Ambient, None);
        check_gi_glowing_rock(d, &surface).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    }
}

#[test]
fn gi_rock_past_the_fields_reach_reads_nothing() {
    let _turn = heavy_gi_turn();
    use common::gi::{check_gi_deep_rock, gi_deep_rock};
    use engine_render::gi::GiSky;
    for r in native() {
        let gpu = gpu(r).unwrap();
        let (d, surface, _) = gi_grid_with(&gpu, &gi_deep_rock(), 100_000.0, GiSky::Ambient, None);
        check_gi_deep_rock(d, &surface).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    }
}

#[test]
fn gi_sky_above_comes_only_through_the_top() {
    let _turn = heavy_gi_turn();
    use common::gi::{
        check_gi_open_sky, check_gi_tunnel_sky, gi_open, gi_tunnel, gi_tunnel_with_gap,
    };
    use engine_render::gi::GiSky;
    for r in native() {
        let gpu = gpu(r).unwrap();
        let open = gi_open();
        let (d, _, irradiance) = gi_grid_with(&gpu, &open, 10.0, GiSky::Ambient, None);
        check_gi_open_sky(d, &irradiance, 1.0).unwrap_or_else(|e| panic!("{r:?}: {e}"));
        let (d, _, irradiance) = gi_grid_with(&gpu, &open, 10.0, GiSky::Above, None);
        check_gi_open_sky(d, &irradiance, 0.25).unwrap_or_else(|e| panic!("{r:?}: {e}"));
        let (d, _, ambient) = gi_grid_with(&gpu, &gi_tunnel(), 10.0, GiSky::Ambient, None);
        let (_, _, above) = gi_grid_with(&gpu, &gi_tunnel(), 10.0, GiSky::Above, None);
        let (_, _, gap) = gi_grid_with(&gpu, &gi_tunnel_with_gap(), 10.0, GiSky::Above, None);
        check_gi_tunnel_sky(d, &ambient, &above, &gap).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    }
}

#[test]
fn gi_bounce_carries_a_walls_colour() {
    let _turn = heavy_gi_turn();
    // Q6, and no bounce at all at 0.
    use common::gi::{GiGrid, check_gi_bleed};
    use engine_testkit::gi_scenes::bleed_box;
    for r in native() {
        let gpu = gpu(r).unwrap();
        let scene = bleed_box(true);
        let mut renderer = common::renderer(&gpu, 1);
        let d = GiGrid::load(&gpu, &mut renderer, &scene, 1.0).domain();
        let (_, red, _) = settle_gi_grid(&gpu, &scene, 25);
        let (_, grey, _) = settle_gi_grid(&gpu, &bleed_box(false), 25);
        check_gi_bleed(d, &red, &grey).unwrap_or_else(|e| panic!("{r:?}: {e}"));
        // The white wall sees the lamp only through bounce.
        let mut renderer = common::renderer(&gpu, 1);
        let grid = GiGrid::load(&gpu, &mut renderer, &scene, 0.0);
        let target = Target::new(&gpu, grid.size);
        for _ in 0..3 {
            grid.draw(&gpu, &mut renderer, &target);
            let _ = block_on(read_rgba(&gpu, &target));
        }
        let surface = block_on(renderer.read_gi_surface(&gpu, 0)).unwrap();
        let (tx, ty) = ((23.0 - d.origin.0) as u32, (64.0 - d.origin.1) as u32);
        let at = surface[(ty * d.size.0 + tx) as usize];
        assert_eq!(at[0], 0.0, "{r:?}: no bounce at 0: {at:?}");
    }
}

#[test]
fn gi_upper_levels_march_every_other_frame_once_settled() {
    let _turn = heavy_gi_turn();
    // "3b-GI's cost", settle-aware: every level marches while a domain's light settles (for
    // GI_SETTLE_FRAMES after it changes); then levels from GI_KEEP_FROM up march every other frame,
    // a copy going out on marching frames and back on reusing ones, and the light holds within 1%.
    // Switching the light off marches every level again.
    use common::gi::{GiGrid, gi_free_mean};
    use engine_render::gi::internal::{GI_KEEP_FROM, GI_SETTLE_FRAMES};
    use engine_testkit::gi_scenes::switch_room;
    for r in native() {
        let gpu = gpu(r).unwrap();
        let scene = switch_room(true);
        let mut renderer = common::renderer(&gpu, 1);
        let grid = GiGrid::load(&gpu, &mut renderer, &scene, 1.0);
        let target = Target::new(&gpu, grid.size);
        let mut frame = |lit: bool| {
            grid.draw_lit(&gpu, &mut renderer, &target, lit);
            let cost = renderer.last_frame_cost().unwrap();
            let count = |label: &str| cost.passes.iter().filter(|p| p.label == label).count();
            let irradiance = block_on(renderer.read_gi_irradiance(&gpu, 0)).unwrap();
            let mean = gi_free_mean(&scene, grid.domain(), &irradiance);
            (count("gi cascade"), count("gi keep"), mean)
        };
        let on: Vec<_> = (0..50).map(|_| frame(true)).collect();
        let levels = on.iter().map(|f| f.0).max().unwrap();
        assert!(levels > GI_KEEP_FROM, "{r:?}: {levels} levels");
        let settle = GI_SETTLE_FRAMES as usize;
        assert!(
            on[..settle].iter().all(|f| f.0 == levels),
            "{r:?}: settling marches every level: {on:?}"
        );
        for pair in on[settle + 2..].windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let (march, reuse) = if a.0 == levels { (a, b) } else { (b, a) };
            assert_eq!((march.0, reuse.0), (levels, GI_KEEP_FROM), "{r:?}: {on:?}");
            assert_eq!((march.1, reuse.1), (1, 1), "{r:?}: {on:?}");
        }
        let last = on[49].2;
        for f in &on[40..] {
            assert!((f.2 - last).abs() <= 0.01 * last, "{r:?}: {on:?}");
        }
        let off: Vec<_> = (0..settle).map(|_| frame(false)).collect();
        assert!(
            off.iter().all(|f| f.0 == levels),
            "{r:?}: switched off, every level marches: {off:?}"
        );
    }
}

#[test]
fn gi_light_follows_its_switch() {
    let _turn = heavy_gi_turn();
    // Q8.
    use common::gi::{GiGrid, check_gi_switch, gi_free_mean};
    use engine_testkit::gi_scenes::switch_room;
    for r in native() {
        let gpu = gpu(r).unwrap();
        let scene = switch_room(true);
        let mut renderer = common::renderer(&gpu, 1);
        let grid = GiGrid::load(&gpu, &mut renderer, &scene, 1.0);
        let target = Target::new(&gpu, grid.size);
        let mut run = |lit: bool, frames: usize| -> Vec<f64> {
            (0..frames)
                .map(|_| {
                    grid.draw_lit(&gpu, &mut renderer, &target, lit);
                    let irradiance = block_on(renderer.read_gi_irradiance(&gpu, 0)).unwrap();
                    gi_free_mean(&scene, grid.domain(), &irradiance)
                })
                .collect()
        };
        let on = run(true, 30);
        let off = run(false, 16);
        check_gi_switch(&on, &off).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    }
}

#[test]
fn gi_walls_gather_even_light() {
    // The Lambertian gather's normalization.
    use common::gi::{GiGrid, check_gi_furnace, gi_furnace};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 1);
        let grid = GiGrid::load(&gpu, &mut renderer, &gi_furnace(), 1.0);
        let target = Target::new(&gpu, grid.size);
        grid.draw(&gpu, &mut renderer, &target);
        let irradiance = block_on(renderer.read_gi_irradiance(&gpu, 0)).unwrap();
        let surface = block_on(renderer.read_gi_surface(&gpu, 0)).unwrap();
        check_gi_furnace(grid.domain(), &irradiance, &surface)
            .unwrap_or_else(|e| panic!("{r:?}: {e}"));
    }
}

#[test]
fn gi_history_starts_again_when_the_grid_changes() {
    // Design 4.2: last frame's light is only reused where the texels still line up. After a zoom that
    // changes the texel, a frame matches a new renderer's first frame.
    use common::gi::GiGrid;
    use engine_render::renderer::Renderer;
    use engine_render::scene::View;
    use engine_testkit::gi_scenes::lit_wall;
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let scene = lit_wall();
    let view = |zoom| View::new((64.0, 64.0), zoom);
    let frame = |renderer: &mut Renderer, grid: &GiGrid, zoom: f64, target: &Target| {
        grid.draw_zoomed(&gpu, renderer, target, view(zoom));
        block_on(renderer.read_gi_irradiance(&gpu, 0)).unwrap()
    };
    let mut seasoned = common::renderer(&gpu, 1);
    let grid = GiGrid::load(&gpu, &mut seasoned, &scene, 1.0);
    let target = Target::new(&gpu, grid.size);
    for _ in 0..4 {
        frame(&mut seasoned, &grid, 1.0, &target);
    }
    let after = frame(&mut seasoned, &grid, 2.0, &target);
    let mut fresh = common::renderer(&gpu, 1);
    let grid = GiGrid::load(&gpu, &mut fresh, &scene, 1.0);
    let first = frame(&mut fresh, &grid, 2.0, &target);
    assert_eq!(after, first);
}

/// M10's wall scene's frame on `r` (`DECISIONS.md`, "3b-GI M10, height-aware occlusion").
fn gi_height_wall_frame(
    r: Rasterizer,
    heights: engine_render::gi::GiHeights,
    wall: Option<Option<f32>>,
    raised: Option<f32>,
) -> Vec<u8> {
    use common::gi::{GI_HEIGHT_WALL_SIZE, draw_gi_height_wall};
    let gpu = gpu(r).unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    let target = Target::new(&gpu, GI_HEIGHT_WALL_SIZE);
    draw_gi_height_wall(&gpu, &mut renderer, &target, heights, wall, raised);
    block_on(read_rgba(&gpu, &target)).unwrap()
}

#[test]
fn gi_march_lets_a_high_light_over_a_low_wall() {
    // M10 (`DECISIONS.md`, "3b-GI M10, height-aware occlusion"): a lamp at height 16 and a wall 4
    // tall from x = 10 to 14. From the floor at x, the line to the lamp clears the wall's far face
    // where 16 (x - 14) / x > 4, past x = 18.7: just behind it is shadowed, further out lit. A flat
    // domain's wall, and a height-aware domain's wall with no height set, block at every height.
    use common::gi::gi_height_light;
    use engine_render::gi::GiHeights;
    for r in native() {
        let open = gi_height_wall_frame(r, GiHeights::March, None, None);
        let share =
            |frame: &[u8], x: f64| gi_height_light(frame, x, 0.0) / gi_height_light(&open, x, 0.0);
        let low = gi_height_wall_frame(r, GiHeights::March, Some(Some(4.0)), None);
        assert!(
            share(&low, 16.0) < 0.3,
            "{r:?}: just behind: {}",
            share(&low, 16.0)
        );
        assert!(
            share(&low, 30.0) > 0.7,
            "{r:?}: further out: {}",
            share(&low, 30.0)
        );
        let flat = gi_height_wall_frame(r, GiHeights::Flat, Some(Some(4.0)), None);
        assert!(
            share(&flat, 30.0) < 0.3,
            "{r:?}: flat: {}",
            share(&flat, 30.0)
        );
        let full = gi_height_wall_frame(r, GiHeights::March, Some(None), None);
        assert!(
            share(&full, 30.0) < 0.3,
            "{r:?}: no height set: {}",
            share(&full, 30.0)
        );
    }
}

#[test]
fn gi_march_lights_a_receiver_at_its_height() {
    // M10: a wall 12 tall from x = 10 to 14 hides the lamp (height 16) from the floor at x = 30
    // (the line there is 8.5 high at the wall's far face), but not from a patch raised to 10 (13.2
    // there, 14 at the near face).
    use common::gi::gi_height_light;
    use engine_render::gi::GiHeights;
    for r in native() {
        let open = gi_height_wall_frame(r, GiHeights::March, None, None);
        let share =
            |frame: &[u8]| gi_height_light(frame, 30.0, 0.0) / gi_height_light(&open, 30.0, 0.0);
        let floor = gi_height_wall_frame(r, GiHeights::March, Some(Some(12.0)), None);
        let raised = gi_height_wall_frame(r, GiHeights::March, Some(Some(12.0)), Some(10.0));
        assert!(share(&floor) < 0.3, "{r:?}: the floor: {}", share(&floor));
        assert!(
            share(&raised) > 0.6,
            "{r:?}: the raised patch: {}",
            share(&raised)
        );
    }
}

#[test]
fn gi_march_matches_the_height_reference() {
    // M10's milestone test (design 6.2): the heights scene against the CPU reference's visibility.
    use common::gi::{check_gi_height_reference, gi_height_visibility};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let share = gi_height_visibility(&gpu, engine_render::gi::GiHeights::March);
        check_gi_height_reference(&share).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    }
}

#[test]
fn a_faint_group_skips_its_cascades_and_keeps_its_depth_light() {
    // "3b-GI's cost": the back group has nothing of its own in GI and the front's lamp reaches it
    // across a gap, so with skip_faint it draws no field or cascades of its own, only clears, and
    // reads the same light. Injected on the plane instead, it can't skip.
    use common::gi::{draw_gi_two_groups, gi_surface_at};
    use engine_render::gi::GiDomain;
    let count = |renderer: &engine_render::renderer::Renderer, label: &str| {
        let cost = renderer.last_frame_cost().unwrap();
        cost.passes.iter().filter(|p| p.label == label).count()
    };
    for r in native() {
        let gpu = gpu(r).unwrap();
        let target = Target::new(&gpu, (192, 128));
        let deep = GiDomain::group(0..=1).inject_at(1, 0, 1.0, 40.0);
        let mut full = common::renderer(&gpu, 1);
        draw_gi_two_groups(&gpu, &mut full, &target, deep.clone());
        let mut skipping = common::renderer(&gpu, 1);
        draw_gi_two_groups(&gpu, &mut skipping, &target, deep.skip_faint(0, 0.05));
        let levels = count(&full, "gi cascade");
        assert!(levels > 0, "{r:?}");
        assert_eq!(count(&skipping, "gi cascade") * 2, levels, "{r:?}");
        assert_eq!(
            count(&skipping, "gi seed"),
            1,
            "{r:?}: the front's field only"
        );
        assert_eq!(count(&skipping, "gi clear"), 3, "{r:?}");
        for (x, y) in [(0.0, 0.0), (40.0, 0.0), (-60.0, 20.0)] {
            let a = gi_surface_at(&gpu, &full, 0, x, y);
            let b = gi_surface_at(&gpu, &skipping, 0, x, y);
            assert!(
                (a - b).abs() <= 0.02 * a + 1e-4,
                "{r:?}: at ({x}, {y}) {a} in full, {b} skipping"
            );
        }
        let mut plane = common::renderer(&gpu, 1);
        let flat = GiDomain::group(0..=1).inject(1, 0, 1.0).skip_faint(0, 0.05);
        draw_gi_two_groups(&gpu, &mut plane, &target, flat);
        assert_eq!(count(&plane, "gi cascade"), levels, "{r:?}");
        assert_eq!(count(&plane, "gi clear"), 0, "{r:?}");
    }
}

#[test]
fn a_capped_groups_domain_is_coarser_and_still_lit() {
    // "3b-GI's cost": the back group capped at Low runs at Low's scale while the front keeps the
    // game's, and the front's lamp still reaches it across the gap.
    use common::gi::{draw_gi_two_groups, gi_surface_at};
    use engine_render::gi::{GiDomain, GiPreset};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, (192, 128));
        let domain = GiDomain::group(0..=1)
            .inject_at(1, 0, 1.0, 40.0)
            .at_most(0, GiPreset::Low);
        draw_gi_two_groups(&gpu, &mut renderer, &target, domain);
        let back = block_on(renderer.read_gi_inputs(&gpu, 0)).unwrap().domain;
        let front = block_on(renderer.read_gi_inputs(&gpu, 1)).unwrap().domain;
        let ratio = GiPreset::Low.quality().scale as f64;
        assert!(
            (back.texel * ratio - front.texel).abs() < 1e-9,
            "{r:?}: back texel {} against front {}",
            back.texel,
            front.texel
        );
        let lit = gi_surface_at(&gpu, &renderer, 0, 0.0, 0.0);
        assert!(lit > 0.0, "{r:?}: the lamp across the gap reads {lit}");
    }
}

#[test]
fn gi_lights_reach_another_group_across_its_depth_gap() {
    // M11, D with depth (`DECISIONS.md`, "3b-GI M11, light across layer groups"): a light injected
    // into a group 40 units back lights it as it would at the distance through the gap, sqrt(r^2 +
    // 40^2): straight behind it as its own group's light 40 away, and 40 across as its own 56.6
    // away, each within 15%. Without the injection the back group gets nothing.
    use common::gi::{draw_gi_depth_light, gi_surface_at};
    for r in native() {
        let gpu = gpu(r).unwrap();
        let target = Target::new(&gpu, (192, 128));
        let mut renderer = common::renderer(&gpu, 1);
        draw_gi_depth_light(&gpu, &mut renderer, &target, Some(40.0));
        let pairs = [
            ((0.0, 0.0), 40.0),
            ((40.0, 0.0), 40.0 * std::f64::consts::SQRT_2),
        ];
        for ((x, y), d) in pairs {
            let back = gi_surface_at(&gpu, &renderer, 0, x, y);
            let front = gi_surface_at(&gpu, &renderer, 1, d, 0.0);
            assert!(
                (back / front - 1.0).abs() <= 0.15,
                "{r:?}: at ({x}, {y}) {back} against the front's {front} at {d}"
            );
        }
        let mut alone = common::renderer(&gpu, 1);
        draw_gi_depth_light(&gpu, &mut alone, &target, None);
        let back = gi_surface_at(&gpu, &alone, 0, 0.0, 0.0);
        assert!(back.abs() < 1e-6, "{r:?}: {back} without an injection");
    }
}

/// M12's debug view scene's frame on `r` with `view` on.
fn gi_views_frame(r: Rasterizer, view: Option<engine_render::gi::GiDebug>) -> Vec<u8> {
    use common::gi::{GI_VIEWS_SIZE, draw_gi_views};
    let gpu = gpu(r).unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    let target = Target::new(&gpu, GI_VIEWS_SIZE);
    draw_gi_views(&gpu, &mut renderer, &target, view);
    block_on(read_rgba(&gpu, &target)).unwrap()
}

#[test]
fn gi_debug_views_show_light_cascades_direction_bounce_thin_art_and_heights() {
    // M12 (`DECISIONS.md`, "3b-GI M12"): sanity checks at set points. Goldens are recorded at
    // 3b-GI's test run.
    use common::gi::gi_views_at;
    use engine_render::gi::GiDebug;
    let near = |a: f64, b: f64, tol: f64| (a - b).abs() <= tol;
    for r in native() {
        // ThinOccluders: the one-texel wall magenta, the 4-texel one dark grey, the floor black.
        let thin = gi_views_frame(r, Some(GiDebug::ThinOccluders));
        let [tr, tg, tb] = gi_views_at(&thin, 40.5, 25.0);
        assert!(
            tr > 0.9 && tg < 0.05 && tb > 0.9,
            "{r:?}: thin {tr} {tg} {tb}"
        );
        let [gr, gg, gb] = gi_views_at(&thin, 22.0, -5.0);
        assert!(
            near(gr, 0.25, 0.03) && near(gg, 0.25, 0.03) && near(gb, 0.25, 0.03),
            "{r:?}: thick"
        );
        assert_eq!(gi_views_at(&thin, 0.0, -40.0), [0.0; 3], "{r:?}: floor");
        // Heights: full height white; the 32-tall wall's top yellow at full; the 8-tall at a
        // quarter; the floor black.
        let heights = gi_views_at(&gi_views_frame(r, Some(GiDebug::Heights)), 0.0, 26.0);
        assert!(
            heights.iter().all(|v| *v > 0.95),
            "{r:?}: full height {heights:?}"
        );
        let frame = gi_views_frame(r, Some(GiDebug::Heights));
        let [hr, hg, hb] = gi_views_at(&frame, -34.0, -5.0);
        assert!(
            hr > 0.95 && hg > 0.95 && hb < 0.05,
            "{r:?}: 32 tall {hr} {hg} {hb}"
        );
        let [lr, lg, _] = gi_views_at(&frame, 22.0, -5.0);
        assert!(
            near(lr, 0.25, 0.03) && near(lg, 0.25, 0.03),
            "{r:?}: 8 tall {lr} {lg}"
        );
        assert_eq!(gi_views_at(&frame, 0.0, -40.0), [0.0; 3], "{r:?}: floor");
        // Directional: left of the lamp light comes from +x (red over half), above it from +y.
        let direction = gi_views_frame(r, Some(GiDebug::Directional));
        let [dr, _, _] = gi_views_at(&direction, -15.0, 0.0);
        let [_, ug, _] = gi_views_at(&direction, 0.0, -15.0);
        assert!(dr > 0.55 && ug > 0.55, "{r:?}: direction {dr} {ug}");
        // LightOnly and both cascades are lit by the lamp; Bounce lights walls, not the floor.
        for view in [GiDebug::LightOnly, GiDebug::Cascade(0), GiDebug::Cascade(2)] {
            let lit = gi_views_at(&gi_views_frame(r, Some(view)), 0.0, -10.0);
            assert!(lit[0] > 0.05, "{r:?}: {view:?} {lit:?}");
        }
        let bounce = gi_views_frame(r, Some(GiDebug::Bounce));
        assert!(
            gi_views_at(&bounce, 20.5, -5.0)[0] > 0.0,
            "{r:?}: a wall's bounce"
        );
        assert_eq!(
            gi_views_at(&bounce, 0.0, -40.0),
            [0.0; 3],
            "{r:?}: the floor reflects none"
        );
    }
}

/// The water scene (`docs/spec/water.md`), 96 × 64, world units as pixels: a red bar from (40,
/// 10) to (56, 30) over black, and water from y 32 down, half strength, unfaded and sharp,
/// rippled or still.
fn draw_water(r: Rasterizer, hdr: bool, rippled: bool) -> Vec<u8> {
    draw_turned_water(r, hdr, rippled, 0.0)
}

/// [`draw_water`] with the view turned by `rotation` about the scene's middle (3b-C step 5).
fn draw_turned_water(r: Rasterizer, hdr: bool, rippled: bool, rotation: f64) -> Vec<u8> {
    use engine_render::atlas::AtlasBuilder;
    use engine_render::image::Image;
    use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
    use engine_render::transform::Transform;
    use engine_render::water::{Ripples, Water};
    const WHITE: TextureId = TextureId(9);
    let gpu = gpu(r).unwrap();
    let size = (96, 64);
    let target = Target::new(&gpu, size);
    let mut renderer = common::renderer(&gpu, 1);
    renderer.set_hdr(&gpu, hdr).unwrap();
    let mut atlas = AtlasBuilder::new(0);
    atlas.add(WHITE, Image::new((4, 4), vec![255; 64]).unwrap());
    renderer.load_atlas(&gpu, &atlas).unwrap();
    let mut scene = Scene::default();
    common::untoned(&mut scene);
    scene.teleport_view(View {
        rotation,
        ..View::new((48.0, 32.0), 1.0)
    });
    scene.teleport_time(0.75);
    let bar = Visual::Sprite(Sprite {
        texture: WHITE,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 4.0,
            height: 4.0,
        },
        size: (16.0, 20.0),
        anchor: (0.0, 0.0),
        tint: Color::linear(1.0, 0.0, 0.0, 1.0),
    });
    scene.add(Pass::World, None, 0, bar, Transform::at(40.0, 10.0));
    let ripples = if rippled {
        Ripples {
            amplitude: 1.5,
            wavelength: 12.0,
            speed: 10.0,
            seed: 3,
        }
    } else {
        Ripples::NONE
    };
    let water = Water {
        strength: 0.5,
        ripples,
        ..Water::new((96.0, 32.0))
    };
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Water(water),
        Transform::at(0.0, 32.0),
    );
    let viewport = (size.0 as f64, size.1 as f64);
    renderer.render(
        &gpu,
        &scene.frame(1.0, viewport),
        viewport,
        &target,
        Color::BLACK,
    );
    block_on(read_rgba(&gpu, &target)).unwrap()
}

#[test]
fn water_mirrors_what_is_above_its_line_on_every_backend() {
    let px = |rgba: &[u8], x: usize, y: usize| {
        let i = 4 * (y * 96 + x);
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    };
    for r in native() {
        for hdr in [false, true] {
            let rgba = draw_water(r, hdr, false);
            let at = |x, y| px(&rgba, x, y);
            // Above the line the bar is as drawn.
            assert_eq!(at(48, 20), [255, 0, 0], "{r:?} hdr {hdr}: the bar");
            // Row 36 (depth 4.5) mirrors row 27, in the bar: half red over black, in linear
            // light, is about 188 in sRGB.
            let half = at(48, 36);
            assert!(
                half[0].abs_diff(188) <= 3 && half[1] == 0 && half[2] == 0,
                "{r:?} hdr {hdr}: the reflection reads {half:?}"
            );
            // Row 58 mirrors row 6, above the bar: black. Beside the bar, black too.
            assert_eq!(at(48, 58), [0, 0, 0], "{r:?} hdr {hdr}: past the bar's top");
            assert_eq!(at(20, 36), [0, 0, 0], "{r:?} hdr {hdr}: beside the bar");
        }
    }
}

#[test]
fn ripples_bend_the_reflection_in_hdr_and_drop_in_8_bit() {
    for r in native() {
        let (still, rippled) = (draw_water(r, true, false), draw_water(r, true, true));
        let row = |rgba: &[u8], y: usize| rgba[4 * 96 * y..4 * 96 * (y + 1)].to_vec();
        for y in 0..32 {
            assert_eq!(
                row(&still, y),
                row(&rippled, y),
                "{r:?}: row {y} above the line"
            );
        }
        assert!(
            (33..64).any(|y| row(&still, y) != row(&rippled, y)),
            "{r:?}: the ripples bent nothing"
        );
        // 8-bit has no float ripple buffer: the same as still water.
        assert!(
            draw_water(r, false, true) == draw_water(r, false, false),
            "{r:?}: 8-bit rippled"
        );
    }
}

/// GI's emission with a glowing square from (−6, −28) to (6, −16) above water from y 0 down,
/// half strength (`docs/spec/water.md`, step 3), or without the water.
fn gi_water_emission(r: Rasterizer, water: bool) -> engine_render::renderer::GiInputData {
    use common::gi::{GI_FULL, GI_SIZE};
    use engine_render::atlas::AtlasBuilder;
    use engine_render::gi::{GI_ELEVATION, GI_HEIGHT_SCALE, GI_RIM, Gi, GiDomain, GiSky};
    use engine_render::groups::LayerGroup;
    use engine_render::image::Image;
    use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
    use engine_render::transform::Transform;
    use engine_render::water::Water;
    const WHITE: TextureId = TextureId(9);
    let gpu = gpu(r).unwrap();
    let target = Target::new(&gpu, GI_SIZE);
    let mut renderer = common::renderer(&gpu, 1);
    let mut atlas = AtlasBuilder::new(0);
    atlas.add(WHITE, Image::new((4, 4), vec![255; 64]).unwrap());
    renderer.load_atlas(&gpu, &atlas).unwrap();
    renderer
        .set_groups(vec![LayerGroup::new(-10..=10)])
        .unwrap();
    renderer
        .set_gi(Some(Gi {
            preset: GI_FULL,
            domains: vec![GiDomain::group(0..=0)],
            bounce: 1.0,
            rim: GI_RIM,
            disc_budget: 0,
            elevation: GI_ELEVATION,
            height_scale: GI_HEIGHT_SCALE,
            sky: GiSky::Ambient,
        }))
        .unwrap();
    let mut scene = Scene::default();
    common::untoned(&mut scene);
    scene.teleport_view(View::new((0.0, 0.0), 1.0));
    let glow = Visual::Sprite(Sprite {
        texture: WHITE,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 4.0,
            height: 4.0,
        },
        size: (12.0, 12.0),
        anchor: (0.0, 0.0),
        tint: Color::glow(1.0, 0.5, 0.25),
    });
    scene.add(Pass::World, None, 0, glow, Transform::at(-6.0, -28.0));
    if water {
        let water = Water {
            strength: 0.5,
            ..Water::new((96.0, 32.0))
        };
        let at = Transform::at(-48.0, 0.0);
        scene.add(Pass::World, None, 0, Visual::Water(water), at);
    }
    let viewport = (GI_SIZE.0 as f64, GI_SIZE.1 as f64);
    let frame = scene.frame(1.0, viewport);
    renderer.render(&gpu, &frame, viewport, &target, Color::BLACK);
    block_on(renderer.read_gi_inputs(&gpu, 0)).unwrap()
}

#[test]
fn water_mirrors_emission_into_gi_below_its_line() {
    for r in native() {
        let (plain, mirrored) = (gi_water_emission(r, false), gi_water_emission(r, true));
        let at = |d: &engine_render::renderer::GiInputData, (x, y): (f64, f64)| {
            let domain = d.domain;
            let tx = ((x - domain.origin.0) / domain.texel).floor() as usize;
            let ty = ((y - domain.origin.1) / domain.texel).floor() as usize;
            d.emission[ty * domain.size.0 as usize + tx]
        };
        let glow = at(&plain, (0.0, -22.0));
        assert!(glow[0] > 0.1, "{r:?}: the glow emits {glow:?}");
        // Above the line, unchanged.
        assert_eq!(at(&mirrored, (0.0, -22.0)), glow, "{r:?}: the glow itself");
        // Its mirror, half as strong, in each channel.
        let image = at(&mirrored, (0.0, 22.0));
        for c in 0..3 {
            assert!(
                (image[c] - 0.5 * glow[c]).abs() <= 0.02 * glow[c].max(0.05),
                "{r:?}: channel {c} of the mirror reads {image:?} for a glow of {glow:?}"
            );
        }
        // Where nothing is mirrored, and without water, nothing.
        for p in [(0.0, 6.0), (30.0, 22.0)] {
            assert_eq!(at(&mirrored, p)[..3], [0.0; 3], "{r:?}: at {p:?}");
        }
        assert_eq!(at(&plain, (0.0, 22.0))[..3], [0.0; 3], "{r:?}: no water");
    }
}

#[test]
fn gloss_adds_a_highlight_where_the_sphere_faces_halfway_to_the_lamp() {
    // `docs/spec/glints.md`: the lamp at the sphere's right, in its plane, so the half-vector leans
    // 45° right of the viewer and the highlight peaks around x 35 on the sphere (centre 24,
    // radius 16); the left side faces away and shows none. Six-way and normal art, 8-bit and HDR.
    use engine_render::light::Gloss;
    let gloss = Gloss {
        strength: 1.5,
        sharpness: 12.0,
    };
    let size = common::SIX_SIZE;
    for r in native() {
        let gpu = gpu(r).unwrap();
        for normal in [false, true] {
            for hdr in [false, true] {
                let [dull, shiny] = [None, Some(gloss)].map(|g| {
                    let mut renderer = common::renderer(&gpu, 1);
                    renderer.set_hdr(&gpu, hdr).unwrap();
                    let target = Target::new(&gpu, size);
                    common::draw_sphere_with_gloss(&gpu, &mut renderer, &target, normal, g);
                    block_on(read_rgba(&gpu, &target)).unwrap()
                });
                let at = |rgba: &[u8], x: usize, y: usize| rgba[4 * (y * size.0 as usize + x)];
                let case = format!("{r:?} normal {normal} hdr {hdr}");
                assert!(
                    at(&shiny, 35, 24) as i32 >= at(&dull, 35, 24) as i32 + 20,
                    "{case}: the highlight reads {} over {}",
                    at(&shiny, 35, 24),
                    at(&dull, 35, 24)
                );
                assert_eq!(
                    at(&shiny, 12, 24),
                    at(&dull, 12, 24),
                    "{case}: the far side"
                );
                assert_eq!(
                    at(&shiny, 100, 24),
                    at(&dull, 100, 24),
                    "{case}: off the sphere"
                );
            }
        }
    }
}

/// A steady glint (no twinkle) 24 across at the middle of a 64 × 64 frame over black, on a lit
/// layer under `ambient` (`docs/spec/glints.md`).
fn draw_glint(r: Rasterizer, hdr: bool, ambient: f32) -> Vec<u8> {
    use engine_render::glint::Glint;
    use engine_render::light::LightRange;
    use engine_render::scene::{Pass, Scene, View, Visual};
    use engine_render::transform::Transform;
    let gpu = gpu(r).unwrap();
    let size = (64, 64);
    let target = Target::new(&gpu, size);
    let mut renderer = common::renderer(&gpu, 1);
    renderer.set_hdr(&gpu, hdr).unwrap();
    let mut scene = Scene::default();
    common::untoned(&mut scene);
    scene.teleport_view(View::new((0.0, 0.0), 1.0));
    let light = Color::linear(ambient, ambient, ambient, 1.0);
    scene
        .teleport_lighting(vec![LightRange::new(0..=0, light)])
        .unwrap();
    let glint = Glint {
        low: 1.0,
        ..Glint::new(24.0, 4)
    };
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Glint(glint),
        Transform::IDENTITY,
    );
    let viewport = (size.0 as f64, size.1 as f64);
    renderer.render(
        &gpu,
        &scene.frame(1.0, viewport),
        viewport,
        &target,
        Color::BLACK,
    );
    block_on(read_rgba(&gpu, &target)).unwrap()
}

#[test]
fn a_glint_shines_as_the_light_where_it_stands() {
    for r in native() {
        for hdr in [false, true] {
            let at = |rgba: &[u8], x: usize, y: usize| rgba[4 * (y * 64 + x)];
            let lit = draw_glint(r, hdr, 1.0);
            let case = format!("{r:?} hdr {hdr}");
            assert!(
                at(&lit, 32, 32) > 200,
                "{case}: the core reads {}",
                at(&lit, 32, 32)
            );
            assert!(at(&lit, 38, 32) > 0, "{case}: along a ray");
            assert!(at(&lit, 32, 38) > 0, "{case}: along the other ray");
            assert_eq!(at(&lit, 40, 40), 0, "{case}: off the cross");
            let dark = draw_glint(r, hdr, 0.0);
            assert_eq!(at(&dark, 32, 32), 0, "{case}: in the dark, nothing");
        }
    }
}

/// The shaft scene (`docs/spec/shafts.md`), 96 × 64 with world units as pixels from the middle:
/// a dim grey wall over everything on layer −1 (behind the shaft), a black bar from (−18, −30) to
/// (0, −6) on layer 1 (in front) over the left half of the shaft's source disc (radius 6 at (0,
/// −20)), and, if `shaft`, the shaft on layer 0. The method cuts only what covers the source disc
/// (`docs/spec/shafts.md`, "Each shaft"); the bar first sat off the disc and cut nothing, a scene
/// that came in untested (`DECISIONS.md`, 2026-11-18, "The failing native goldens").
fn draw_shaft(r: Rasterizer, hdr: bool, shaft: bool) -> Vec<u8> {
    use engine_render::atlas::AtlasBuilder;
    use engine_render::image::Image;
    use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
    use engine_render::shafts::Shaft;
    use engine_render::transform::Transform;
    const WHITE: TextureId = TextureId(9);
    let gpu = gpu(r).unwrap();
    let size = (96, 64);
    let target = Target::new(&gpu, size);
    let mut renderer = common::renderer(&gpu, 1);
    renderer.set_hdr(&gpu, hdr).unwrap();
    let mut atlas = AtlasBuilder::new(0);
    atlas.add(WHITE, Image::new((4, 4), vec![255; 64]).unwrap());
    renderer.load_atlas(&gpu, &atlas).unwrap();
    let mut scene = Scene::default();
    common::untoned(&mut scene);
    scene.teleport_view(View::new((0.0, 0.0), 1.0));
    let block = |w: f64, h: f64, c: Color| {
        Visual::Sprite(Sprite {
            texture: WHITE,
            source: Rect {
                x: 0.0,
                y: 0.0,
                width: 4.0,
                height: 4.0,
            },
            size: (w, h),
            anchor: (0.0, 0.0),
            tint: c,
        })
    };
    let wall = block(96.0, 64.0, Color::linear(0.05, 0.05, 0.05, 1.0));
    scene.add(Pass::World, None, -1, wall, Transform::at(-48.0, -32.0));
    let bar = block(18.0, 24.0, Color::linear(0.0, 0.0, 0.0, 1.0));
    scene.add(Pass::World, None, 1, bar, Transform::at(-18.0, -30.0));
    if shaft {
        let s = Shaft {
            strength: 2.0,
            decay: 0.99,
            ..Shaft::new(6.0)
        };
        scene.add(
            Pass::World,
            None,
            0,
            Visual::Shaft(s),
            Transform::at(0.0, -20.0),
        );
    }
    let viewport = (size.0 as f64, size.1 as f64);
    renderer.render(
        &gpu,
        &scene.frame(1.0, viewport),
        viewport,
        &target,
        Color::BLACK,
    );
    block_on(read_rgba(&gpu, &target)).unwrap()
}

#[test]
fn a_shaft_lights_the_open_side_and_what_stands_in_front_casts_a_gap() {
    for r in native() {
        for hdr in [false, true] {
            let at = |rgba: &[u8], x: i32, y: i32| {
                rgba[4 * ((y + 32) as usize * 96 + (x + 48) as usize)] as i32
            };
            let (lit, plain) = (draw_shaft(r, hdr, true), draw_shaft(r, hdr, false));
            let case = format!("{r:?} hdr {hdr}");
            // Down and right, nothing in the way (the wall behind doesn't count): lit.
            assert!(
                at(&lit, 24, 12) >= at(&plain, 24, 12) + 20,
                "{case}: the open side"
            );
            // Down and left, its light from the disc's half the bar in front covers: under a
            // quarter of what the open side gains, the CPU reference test's bar (`DECISIONS.md`,
            // 2026-11-18, "The light-shaft GPU test's gap check").
            let open = at(&lit, 24, 12) - at(&plain, 24, 12);
            let behind = at(&lit, -24, 12) - at(&plain, -24, 12);
            assert!(
                4 * behind < open,
                "{case}: behind the bar gains {behind}, the open side {open}"
            );
        }
    }
}

/// A 4x4 checker of four opaque primaries, drawn 4x at a whole-pixel place on a 32x32 target
/// through an atlas sampled `sampling`, read back.
fn draw_pixel_checker(r: Rasterizer, sampling: engine_render::atlas::Sampling) -> Vec<u8> {
    use engine_render::atlas::AtlasBuilder;
    use engine_render::image::Image;
    use engine_render::renderer::Renderer;
    use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, Visual};
    use engine_render::transform::Transform;
    let gpu = gpu(r).unwrap();
    let mut renderer = Renderer::with_samples(&gpu, 1).unwrap();
    let mut atlas = AtlasBuilder::new(0);
    atlas.set_sampling(sampling);
    let mut rgba = Vec::new();
    for y in 0..4 {
        for x in 0..4 {
            rgba.extend(PIXEL_CHECKER[(x % 2) + 2 * (y % 2)]);
        }
    }
    atlas.add(TextureId(1), Image::new((4, 4), rgba).unwrap());
    renderer.load_atlas(&gpu, &atlas).unwrap();
    let target = Target::new(&gpu, (32, 32));
    let mut scene = Scene::default();
    let sprite = Visual::Sprite(Sprite {
        texture: TextureId(1),
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 4.0,
            height: 4.0,
        },
        size: (4.0, 4.0),
        anchor: (0.0, 0.0),
        tint: Color::WHITE,
    });
    let at = Transform {
        translation: (8.0, 8.0),
        rotation: 0.0,
        scale: (4.0, 4.0),
    };
    scene.add(Pass::Screen, None, 0, sprite, at);
    let viewport = (32.0, 32.0);
    renderer.render(
        &gpu,
        &scene.frame(1.0, viewport),
        viewport,
        &target,
        Color::BLACK,
    );
    block_on(read_rgba(&gpu, &target)).unwrap()
}

const PIXEL_CHECKER: [[u8; 4]; 4] = [
    [255, 0, 0, 255],
    [0, 255, 0, 255],
    [0, 0, 255, 255],
    [255, 255, 0, 255],
];

#[test]
fn a_nearest_atlas_draws_pixel_art_as_whole_source_texels_at_an_integer_scale() {
    // `DECISIONS.md`, "3b-C step 1": per-atlas nearest sampling.
    use engine_render::atlas::Sampling;
    for r in native() {
        let rgba = draw_pixel_checker(r, Sampling::Nearest);
        let at = |x: usize, y: usize| -> [u8; 4] {
            let i = (y * 32 + x) * 4;
            [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
        };
        // Each source texel is one whole 4x4 block of its own color.
        for ty in 0..4 {
            for tx in 0..4 {
                let want = PIXEL_CHECKER[(tx % 2) + 2 * (ty % 2)];
                for y in 0..4 {
                    for x in 0..4 {
                        assert_eq!(
                            at(8 + tx * 4 + x, 8 + ty * 4 + y),
                            want,
                            "{r:?}: texel ({tx}, {ty}), pixel ({x}, {y})"
                        );
                    }
                }
            }
        }
        // Linear sampling blends neighbours across the same blocks.
        let linear = draw_pixel_checker(r, Sampling::Linear);
        let blended = (8..24)
            .flat_map(|y| (8..24).map(move |x| (x, y)))
            .any(|(x, y)| {
                let i = (y * 32 + x) * 4;
                !PIXEL_CHECKER.contains(&[linear[i], linear[i + 1], linear[i + 2], linear[i + 3]])
            });
        assert!(blended, "{r:?}: linear sampling should blend texels");
    }
}

#[test]
fn an_atlas_sampling_changes_only_while_it_is_loaded() {
    use engine_render::atlas::{AtlasBuilder, Sampling};
    use engine_render::image::Image;
    use engine_render::renderer::Renderer;
    use engine_render::scene::TextureId;
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = Renderer::new(&gpu);
    let mut atlas = AtlasBuilder::new(0);
    assert_eq!(atlas.sampling(), Sampling::Linear);
    atlas.add(TextureId(3), Image::new((1, 1), vec![255; 4]).unwrap());
    let handle = renderer.load_atlas(&gpu, &atlas).unwrap();
    assert!(renderer.set_atlas_sampling(&gpu, handle, Sampling::Nearest));
    assert!(
        renderer.set_atlas_sampling(&gpu, handle, Sampling::Nearest),
        "again is fine"
    );
    assert!(renderer.unload_atlas(handle));
    assert!(!renderer.set_atlas_sampling(&gpu, handle, Sampling::Linear));
}

#[test]
fn snapped_pixel_art_holds_only_source_texels_under_fractional_scroll() {
    // The roadmap's 3b-C test (`DECISIONS.md`, "3b-C step 2"): with 4x MSAA, a nearest atlas's
    // sprite under a camera at fractional positions draws only its texels and the background.
    use engine_render::atlas::{AtlasBuilder, Sampling};
    use engine_render::image::Image;
    use engine_render::renderer::Renderer;
    use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
    use engine_render::transform::Transform;
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = Renderer::with_samples(&gpu, 4).unwrap();
        // Exact colours hold only in 8-bit with the finish's tone map and dither off (`DECISIONS.md`,
        // "3b-C gate, exact colour", decided after this test came in untested), as
        // `examples/pixel-camera` renders.
        renderer.set_hdr(&gpu, false).unwrap();
        let mut atlas = AtlasBuilder::new(0);
        atlas.set_sampling(Sampling::Nearest);
        let mut rgba = Vec::new();
        for y in 0..4 {
            for x in 0..4 {
                rgba.extend(PIXEL_CHECKER[(x % 2) + 2 * (y % 2)]);
            }
        }
        atlas.add(TextureId(1), Image::new((4, 4), rgba).unwrap());
        renderer.load_atlas(&gpu, &atlas).unwrap();
        let target = Target::new(&gpu, (64, 64));
        let viewport = (64.0, 64.0);
        for camera in [0.0, 0.25, 0.5, 0.75, 1.3, 2.6] {
            let mut scene = Scene::default();
            scene.teleport_view(View::new((camera, camera * 0.5), 1.0));
            scene
                .set_finish(engine_render::finish::Finish {
                    tone_map: false,
                    dither: false,
                    ..engine_render::finish::Finish::DEFAULT
                })
                .unwrap();
            let sprite = Visual::Sprite(Sprite {
                texture: TextureId(1),
                source: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 4.0,
                    height: 4.0,
                },
                size: (4.0, 4.0),
                anchor: (0.0, 0.0),
                tint: Color::WHITE,
            });
            let at = Transform {
                translation: (-7.6, -9.1),
                rotation: 0.0,
                scale: (4.0, 4.0),
            };
            scene.add(Pass::World, None, 0, sprite, at);
            renderer.render(
                &gpu,
                &scene.frame(1.0, viewport),
                viewport,
                &target,
                Color::BLACK,
            );
            let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
            for (i, px) in rgba.as_chunks::<4>().0.iter().enumerate() {
                let px = *px;
                assert!(
                    px == [0, 0, 0, 255] || PIXEL_CHECKER.contains(&px),
                    "{r:?}: camera {camera}, pixel ({}, {}) is {px:?}",
                    i % 64,
                    i / 64
                );
            }
        }
    }
}

#[test]
fn sharp_bilinear_keeps_texels_solid_at_a_non_integer_scale() {
    // `DECISIONS.md`, "3b-C step 3": at 4.5x a nearest atlas's texels are solid, blended only
    // within a device pixel of their edges.
    use engine_render::atlas::{AtlasBuilder, Sampling};
    use engine_render::image::Image;
    use engine_render::renderer::Renderer;
    use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, Visual};
    use engine_render::transform::Transform;
    for r in native() {
        let gpu = gpu(r).unwrap();
        let mut renderer = Renderer::with_samples(&gpu, 1).unwrap();
        let mut atlas = AtlasBuilder::new(0);
        atlas.set_sampling(Sampling::Nearest);
        let mut rgba = Vec::new();
        for y in 0..4 {
            for x in 0..4 {
                rgba.extend(PIXEL_CHECKER[(x % 2) + 2 * (y % 2)]);
            }
        }
        atlas.add(TextureId(1), Image::new((4, 4), rgba).unwrap());
        renderer.load_atlas(&gpu, &atlas).unwrap();
        let target = Target::new(&gpu, (32, 32));
        let mut scene = Scene::default();
        let sprite = Visual::Sprite(Sprite {
            texture: TextureId(1),
            source: Rect {
                x: 0.0,
                y: 0.0,
                width: 4.0,
                height: 4.0,
            },
            size: (4.0, 4.0),
            anchor: (0.0, 0.0),
            tint: Color::WHITE,
        });
        let at = Transform {
            // On the art-pixel grid (2 × 4.5), so 3b-C step 2's snap leaves it in place; at 8 it
            // snapped to 9 and the test read the wrong pixels (it came in untested).
            translation: (9.0, 9.0),
            rotation: 0.0,
            scale: (4.5, 4.5),
        };
        scene.add(Pass::Screen, None, 0, sprite, at);
        let viewport = (32.0, 32.0);
        renderer.render(
            &gpu,
            &scene.frame(1.0, viewport),
            viewport,
            &target,
            Color::BLACK,
        );
        let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
        // Texel edges inside the sprite at 9 + 4.5 i; a pixel's center is at its index + 0.5.
        let near_edge = |c: f64| (1..4).any(|i| (c - (9.0 + 4.5 * i as f64)).abs() < 1.0);
        let mut solid = 0;
        for y in 9..27 {
            for x in 9..27 {
                let i = (y * 32 + x) * 4;
                let px = [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]];
                let (cx, cy) = (x as f64 + 0.5, y as f64 + 0.5);
                if PIXEL_CHECKER.contains(&px) {
                    solid += 1;
                } else {
                    assert!(
                        near_edge(cx) || near_edge(cy),
                        "{r:?}: ({x}, {y}) is blended ({px:?}) away from any texel edge"
                    );
                }
            }
        }
        // Most of the sprite is solid texels: at least 3 of each 4.5 pixels across and down.
        assert!(solid >= 12 * 12, "{r:?}: {solid} solid pixels");
    }
}

#[test]
fn turned_water_mirrors_across_its_line_as_it_turns_with_the_world() {
    // `DECISIONS.md`, "3b-C step 5": the water line stays fixed in the world. Turned a half turn,
    // the water shows above its line on screen and the bar below it, so the bar's reflection is
    // above the line: world (40..56, 34..54) mirrored lands on screen (40..56, 10..30).
    for r in native() {
        for hdr in [true, false] {
            let rgba = draw_turned_water(r, hdr, false, std::f64::consts::PI);
            let px = |x: usize, y: usize| {
                let i = 4 * (y * 96 + x);
                [rgba[i], rgba[i + 1], rgba[i + 2]]
            };
            // The bar itself, below the line.
            let bar = px(48, 44);
            assert!(
                bar[0] > 200 && bar[1] < 40,
                "{r:?} hdr {hdr}: the bar {bar:?}"
            );
            // Its reflection, in the water above the line.
            let reflected = px(48, 20);
            assert!(
                reflected[0] > reflected[1] + 40,
                "{r:?} hdr {hdr}: the reflection {reflected:?}"
            );
            // Water beside the reflection doesn't redden.
            let beside = px(10, 20);
            assert!(
                beside[0] <= beside[1] + 10,
                "{r:?} hdr {hdr}: beside {beside:?}"
            );
        }
    }
}

#[test]
fn turned_normal_art_is_lit_on_the_side_facing_its_lamp() {
    // `DECISIONS.md`, "3b-C step 5": the art turns with the world, so its normals are turned into
    // the light buffers' screen axes. With the lamp to the sphere's right in the world, the lit
    // half shows right when level and left when turned half a turn.
    for r in native() {
        let gpu = gpu(r).unwrap();
        let draw = |rotation: f64| {
            let mut renderer = common::renderer(&gpu, 1);
            let target = Target::new(&gpu, common::SIX_SIZE);
            common::draw_sphere_turned(&gpu, &mut renderer, &target, true, None, Some(rotation));
            block_on(read_rgba(&gpu, &target)).unwrap()
        };
        // The sphere spans x 112 to 144 and y 8 to 40 either way, its middle at (128, 24).
        let half = |rgba: &[u8], xs: std::ops::Range<usize>| -> u32 {
            let mut sum = 0;
            for y in 16..32 {
                for x in xs.clone() {
                    sum += rgba[4 * (y * common::SIX_SIZE.0 as usize + x)] as u32;
                }
            }
            sum
        };
        let level = draw(0.0);
        assert!(
            half(&level, 130..142) > half(&level, 114..126),
            "{r:?}: level, the right half faces the lamp"
        );
        let turned = draw(std::f64::consts::PI);
        assert!(
            half(&turned, 114..126) > half(&turned, 130..142),
            "{r:?}: turned, the left half faces the lamp"
        );
    }
}
