//! GPU memory accounting (`DECISIONS.md`, the "3b-P gate, traits 33 and 34" rows): every texture
//! and buffer the renderer makes, at its real format's bytes, by kind.

#![cfg(not(target_arch = "wasm32"))]

use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::gpu::{Target, texture_bytes};
use engine_render::image::Image;
use engine_render::lut::{LUT_SIZE, Lut, LutId};
use engine_render::renderer::Renderer;
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::transform::Transform;
use engine_render::wgpu;
use engine_testkit::pixels::{Rasterizer, gpu};

fn texture(
    gpu: &engine_render::gpu::Gpu,
    format: wgpu::TextureFormat,
    size: (u32, u32, u32),
    mips: u32,
    samples: u32,
) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: size.2,
        },
        mip_level_count: mips,
        sample_count: samples,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    })
}

#[test]
fn a_textures_bytes_count_its_texels_mips_blocks_samples_and_layers() {
    use wgpu::TextureFormat as F;
    let gpu = gpu(Rasterizer::Warp).unwrap();
    assert_eq!(
        texture_bytes(&texture(&gpu, F::Rgba8UnormSrgb, (256, 128, 1), 1, 1)),
        256 * 128 * 4
    );
    // Mips down to 1×1: 256×128, 128×64, ..., 2×1, 1×1.
    let mips: u64 = (0..9)
        .map(|l| (256u64 >> l).max(1) * (128u64 >> l).max(1) * 4)
        .sum();
    assert_eq!(
        texture_bytes(&texture(&gpu, F::Rgba8UnormSrgb, (256, 128, 1), 9, 1)),
        mips
    );
    // 4 samples, 8 bytes a texel.
    assert_eq!(
        texture_bytes(&texture(&gpu, F::Rgba16Float, (64, 32, 1), 1, 4)),
        64 * 32 * 8 * 4
    );
    // Array layers.
    assert_eq!(
        texture_bytes(&texture(&gpu, F::Rgba8Unorm, (16, 16, 4), 1, 1)),
        16 * 16 * 4 * 4
    );
    // BC7: 16 bytes a 4×4 block, partial blocks rounded up (WARP has BC).
    let bc = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: 20,
            height: 8,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: F::Bc7RgbaUnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    assert_eq!(texture_bytes(&bc), 5 * 2 * 16);
}

#[test]
fn the_renderer_counts_what_it_makes_by_kind() {
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = Renderer::with_samples(&gpu, 4).unwrap();
    let empty = renderer.gpu_memory();
    assert_eq!(empty.targets, 0);
    assert_eq!(
        (empty.atlases, empty.luts, empty.fonts, empty.meshes),
        (0, 0, 0, 0)
    );
    assert!(
        empty.other > 0,
        "the fallback textures and buffers every renderer has"
    );
    assert_eq!(
        empty.total(),
        empty.targets
            + empty.atlases
            + empty.fonts
            + empty.luts
            + empty.ramps
            + empty.meshes
            + empty.buffers
            + empty.other
    );

    // An atlas page: 64×64 RGBA8 with its mips (an atlas's page is its packed size, so the
    // count is checked against the page textures themselves being counted at all).
    let mut atlas = AtlasBuilder::new(0);
    atlas.add(
        TextureId(1),
        Image::new((64, 64), vec![255; 64 * 64 * 4]).unwrap(),
    );
    renderer.load_atlas(&gpu, &atlas).unwrap();
    let with_atlas = renderer.gpu_memory();
    assert!(with_atlas.atlases >= 64 * 64 * 4, "{with_atlas:?}");

    // A LUT: 32³ half-float RGBA.
    renderer.add_lut(&gpu, LutId(1), &Lut::identity(2)).unwrap();
    let with_lut = renderer.gpu_memory();
    assert_eq!(with_lut.luts, (LUT_SIZE as u64).pow(3) * 8);
    assert!(renderer.remove_lut(LutId(1)));
    assert_eq!(renderer.gpu_memory().luts, 0);

    // After a frame, the targets are what the frame cost reports.
    let mut scene = Scene::default();
    scene.teleport_view(View::new((32.0, 32.0), 1.0));
    let sprite = Visual::Sprite(Sprite {
        texture: TextureId(1),
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 64.0,
            height: 64.0,
        },
        size: (64.0, 64.0),
        anchor: (0.0, 0.0),
        tint: Color::WHITE,
    });
    scene.add(Pass::World, None, 0, sprite, Transform::at(0.0, 0.0));
    use engine_render::scene::MeshId;
    use engine_render::shapes::{Paint, Part, Path, Shape};
    let disc = Shape {
        parts: vec![Part::fill(
            Path::circle(0.0, 0.0, 8.0),
            Paint::Solid(Color::WHITE),
        )],
        pen: None,
    };
    renderer.add_shape(&gpu, MeshId(1), disc).unwrap();
    let mesh = Visual::Mesh {
        mesh: MeshId(1),
        tint: Color::WHITE,
    };
    scene.add(Pass::World, None, 1, mesh, Transform::at(32.0, 32.0));
    let target = Target::new(&gpu, (64, 64));
    renderer.render(
        &gpu,
        &scene.frame(1.0, (64.0, 64.0)),
        (64.0, 64.0),
        &target,
        Color::BLACK,
    );
    let after = renderer.gpu_memory();
    assert_eq!(after.targets, renderer.last_frame_cost().unwrap().memory);
    assert!(
        after.targets > 0 && after.buffers > 0 && after.meshes > 0,
        "{after:?}"
    );
    let lines = after.lines().join("\n");
    for kind in [
        "targets", "atlases", "fonts", "LUTs", "ramps", "meshes", "buffers", "other", "total",
    ] {
        assert!(lines.contains(kind), "{lines}");
    }
}

#[test]
fn format_bytes_is_texture_bytes_without_the_texture() {
    // 3c-A step 7: the pack tool's byte report counts with it.
    use engine_render::gpu::format_bytes;
    use wgpu::TextureFormat as F;
    let gpu = gpu(Rasterizer::Warp).unwrap();
    for (format, size, mips, layers) in [
        (F::Rgba8UnormSrgb, (256, 128), 9, 1),
        (F::Rgba8Unorm, (16, 16), 1, 4),
        (F::Rgba16Float, (64, 32), 3, 1),
    ] {
        let made = texture(&gpu, format, (size.0, size.1, layers), mips, 1);
        assert_eq!(
            format_bytes(format, size, mips, layers),
            texture_bytes(&made),
            "{format:?}"
        );
    }
    // 4×4 blocks of 16 bytes, rounded up: 20×8 is 5×2 blocks, 10×4 is 3×1, 5×2 is 2×1.
    let astc = F::Astc {
        block: wgpu::AstcBlock::B4x4,
        channel: wgpu::AstcChannel::UnormSrgb,
    };
    for format in [F::Bc7RgbaUnormSrgb, astc, F::Etc2Rgba8UnormSrgb] {
        assert_eq!(format_bytes(format, (20, 8), 3, 1), (10 + 3 + 2) * 16);
    }
}

#[test]
fn depth24_counts_four_bytes_a_texel() {
    // `DECISIONS.md`, "M4's sorting prototype, decided": the formats have no fixed size, so they
    // are counted at 4 bytes a texel, as drivers commonly store them (an estimate).
    use engine_render::gpu::format_bytes;
    use wgpu::TextureFormat as F;
    for format in [F::Depth24Plus, F::Depth24PlusStencil8] {
        assert_eq!(
            format_bytes(format, (16, 8), 1, 1),
            16 * 8 * 4,
            "{format:?}"
        );
        assert_eq!(
            format_bytes(format, (16, 8), 1, 4),
            16 * 8 * 4 * 4,
            "{format:?}"
        );
    }
    assert_eq!(format_bytes(F::Depth16Unorm, (16, 8), 1, 1), 16 * 8 * 2);
    assert_eq!(format_bytes(F::Depth32Float, (16, 8), 1, 1), 16 * 8 * 4);
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let depth = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: 16,
            height: 8,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: F::Depth24Plus,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    assert_eq!(texture_bytes(&depth), 16 * 8 * 4);
}
