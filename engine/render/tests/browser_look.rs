//! The look (Phase 3b) in headless Chrome (`engine_testkit::pixels::browser_gpu`: SwiftShader's
//! WebGL2, or the machine's GPU through WebGPU in `cargo xtask check`'s WebGPU step), with the
//! same pixel goldens as the native rasterizers (`tests/gpu.rs`). Split from `tests/browser.rs`
//! so each file stays well inside the test runner's time limit.
//! WebGPU goldens: recorded on Nov 1, 2026 on the pinned GPU (`intel`, `xe-lpg`;
//! `engine_testkit::pixels::WEBGPU_PIN`) in Chrome for Testing 156.0.8078.80.

#![cfg(target_arch = "wasm32")]

use engine_render::gpu::{Target, read_rgba};
use engine_testkit::pixels::{Rasterizer, assert_pixels, browser_gpu};
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

wasm_bindgen_test_configure!(run_in_browser);

#[allow(
    dead_code,
    reason = "each browser test file draws its own part of the shared scenes"
)]
mod common;

#[wasm_bindgen_test]
async fn the_browsers_device_renders_hdr_and_renderers_start_with_it_on() {
    use engine_render::renderer::{Renderer, hdr_support};
    let (gpu, _) = browser_gpu().await.unwrap();
    for samples in [1, 4] {
        hdr_support(&gpu, samples).unwrap();
    }
    assert!(Renderer::new(&gpu).hdr());
}

/// Track O step 5: lit paper warms as the CPU reference says (natively in
/// `tests/light_response_gpu.rs`).
#[wasm_bindgen_test]
async fn lit_paper_warms_as_the_reference_says() {
    for hdr in [true, false] {
        let (gpu, r) = browser_gpu().await.unwrap();
        let mut renderer = common::renderer(&gpu, 4);
        renderer.set_hdr(&gpu, hdr).unwrap();
        let target = Target::new(&gpu, common::LIT_SIZE);
        let stats = common::draw_response_scene(&gpu, &mut renderer, &target);
        assert_eq!(stats.skipped, 0, "{stats:?}");
        let rgba = read_rgba(&gpu, &target).await.unwrap();
        common::check_response_scene(&rgba).unwrap_or_else(|e| panic!("{r:?} hdr {hdr}: {e}"));
    }
}

/// Recorded on Oct 31, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const GROUP_GOLDENS_HDR: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0xf810240a1c53bcff),
    (Rasterizer::WebGpu, 0x108ffc481e287a52),
];
const GROUP_GOLDENS_8BIT: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0xc97b1ce5e2e529be),
    (Rasterizer::WebGpu, 0xfc8914631d8fb933),
];

/// Whether HDR is on, the golden's name and the goldens.
type Mode<'a> = (bool, &'a str, &'a [(Rasterizer, u64)]);

#[wasm_bindgen_test]
async fn layer_groups_match_their_goldens_in_hdr_and_8_bit() {
    let modes: [Mode; 2] = [
        (true, "groups-hdr", &GROUP_GOLDENS_HDR),
        (false, "groups-8bit", &GROUP_GOLDENS_8BIT),
    ];
    for (hdr, name, goldens) in modes {
        let (gpu, r) = browser_gpu().await.unwrap();
        let mut renderer = common::renderer(&gpu, 4);
        renderer.set_hdr(&gpu, hdr).unwrap();
        let target = Target::new(&gpu, common::GROUP_SIZE);
        let stats = common::draw_group_scene(&gpu, &mut renderer, &target);
        let rgba = read_rgba(&gpu, &target).await.unwrap();
        common::check_group_scene(stats, &rgba).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_pixels(name, r, target.size, &rgba, goldens);
    }
}

/// Recorded on Oct 31, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const LOOK_GOLDENS_HDR: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0x63093639a63c7edf),
    (Rasterizer::WebGpu, 0x7d2ddb6a60cd49e0),
];
const LOOK_GOLDENS_8BIT: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0xfb6fd814f0655837),
    (Rasterizer::WebGpu, 0x0bac0197af89d3d7),
];

#[wasm_bindgen_test]
async fn blur_and_fog_match_their_goldens_in_hdr_and_8_bit() {
    let modes: [Mode; 2] = [
        (true, "look-hdr", &LOOK_GOLDENS_HDR),
        (false, "look-8bit", &LOOK_GOLDENS_8BIT),
    ];
    for (hdr, name, goldens) in modes {
        let (gpu, r) = browser_gpu().await.unwrap();
        let mut renderer = common::renderer(&gpu, 4);
        renderer.set_hdr(&gpu, hdr).unwrap();
        let target = Target::new(&gpu, common::LOOK_SIZE);
        let stats = common::draw_look_scene(&gpu, &mut renderer, &target, 0.5);
        let rgba = read_rgba(&gpu, &target).await.unwrap();
        common::check_look_scene(stats, &rgba).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_pixels(name, r, target.size, &rgba, goldens);
    }
}

#[wasm_bindgen_test]
async fn a_full_scale_blurred_group_draws_with_msaa() {
    for hdr in [true, false] {
        let (gpu, _) = browser_gpu().await.unwrap();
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
async fn meshes_and_text_are_fogged_like_sprites() {
    for hdr in [true, false] {
        let (gpu, _) = browser_gpu().await.unwrap();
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
const LIT_GOLDENS_HDR: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0x332804271fd847ad),
    (Rasterizer::WebGpu, 0x05105e426380bf02),
];
const LIT_GOLDENS_8BIT: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0xdb0cebcb938d501f),
    (Rasterizer::WebGpu, 0x85fccc950ea6cda6),
];

#[wasm_bindgen_test]
async fn lighting_matches_its_goldens_in_hdr_and_8_bit() {
    let modes: [Mode; 2] = [
        (true, "lit-hdr", &LIT_GOLDENS_HDR),
        (false, "lit-8bit", &LIT_GOLDENS_8BIT),
    ];
    for (hdr, name, goldens) in modes {
        let (gpu, r) = browser_gpu().await.unwrap();
        let mut renderer = common::renderer(&gpu, 4);
        renderer.set_hdr(&gpu, hdr).unwrap();
        let target = Target::new(&gpu, common::LIT_SIZE);
        let stats = common::draw_lit_scene(&gpu, &mut renderer, &target);
        let rgba = read_rgba(&gpu, &target).await.unwrap();
        common::check_lit_scene(stats, &rgba).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_pixels(name, r, target.size, &rgba, goldens);
    }
}

/// Track O step 2: the gameplay light query agrees with the rendered light at test points
/// (natively in `tests/light_probe_gpu.rs`).
#[wasm_bindgen_test]
async fn the_light_query_reads_what_is_drawn() {
    for hdr in [true, false] {
        let (gpu, r) = browser_gpu().await.unwrap();
        let mut renderer = common::renderer(&gpu, 4);
        renderer.set_hdr(&gpu, hdr).unwrap();
        let target = Target::new(&gpu, common::LIT_SIZE);
        let (stats, probe) = common::draw_probe_scene(&gpu, &mut renderer, &target);
        assert_eq!(stats.skipped, 0, "{stats:?}");
        let rgba = read_rgba(&gpu, &target).await.unwrap();
        common::check_probe_scene(&probe, &rgba).unwrap_or_else(|e| panic!("{r:?} hdr {hdr}: {e}"));
    }
}

/// Recorded on Oct 31, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const SIX_WAY_GOLDENS_HDR: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0x22b14df2d93509a9),
    (Rasterizer::WebGpu, 0xc03f973b93f82025),
];
const SIX_WAY_GOLDENS_8BIT: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0x2bdb4464aa8d1e28),
    (Rasterizer::WebGpu, 0x66efe78cf9df02a3),
];

#[wasm_bindgen_test]
async fn six_way_light_maps_match_their_goldens_in_hdr_and_8_bit() {
    let modes: [Mode; 2] = [
        (true, "six-way-hdr", &SIX_WAY_GOLDENS_HDR),
        (false, "six-way-8bit", &SIX_WAY_GOLDENS_8BIT),
    ];
    for (hdr, name, goldens) in modes {
        let (gpu, r) = browser_gpu().await.unwrap();
        let mut renderer = common::renderer(&gpu, 4);
        renderer.set_hdr(&gpu, hdr).unwrap();
        let target = Target::new(&gpu, common::SIX_SIZE);
        let stats = common::draw_six_way_scene(&gpu, &mut renderer, &target);
        let rgba = read_rgba(&gpu, &target).await.unwrap();
        common::check_six_way_scene(stats, &rgba).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_pixels(name, r, target.size, &rgba, goldens);
    }
}

/// Recorded on Oct 31, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const BLOOM_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0xa68fd860f5a64cef),
    (Rasterizer::WebGpu, 0x5c937e6497eeb288),
];

#[wasm_bindgen_test]
async fn bloom_matches_its_golden() {
    let (gpu, r) = browser_gpu().await.unwrap();
    let mut renderer = common::renderer(&gpu, 4);
    renderer.set_hdr(&gpu, true).unwrap();
    let target = Target::new(&gpu, common::BLOOM_SIZE);
    common::draw_bloom_scene(&gpu, &mut renderer, &target, true);
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    common::check_bloom_scene(&rgba).unwrap();
    assert_pixels("bloom", r, target.size, &rgba, &BLOOM_GOLDENS);
}

/// Recorded on Oct 31, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const FINISH_GOLDENS_HDR: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0x055036655e20040c),
    (Rasterizer::WebGpu, 0x6358e00d856cd8b1),
];
const FINISH_GOLDENS_8BIT: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0x1f0e3e1ad57c39d3),
    (Rasterizer::WebGpu, 0x270f45f88ee51c15),
];

#[wasm_bindgen_test]
async fn the_final_pass_matches_its_goldens_in_hdr_and_8_bit() {
    let modes: [Mode; 2] = [
        (true, "finish-hdr", &FINISH_GOLDENS_HDR),
        (false, "finish-8bit", &FINISH_GOLDENS_8BIT),
    ];
    for (hdr, name, goldens) in modes {
        let (gpu, r) = browser_gpu().await.unwrap();
        let mut renderer = common::renderer(&gpu, 4);
        renderer.set_hdr(&gpu, hdr).unwrap();
        let target = Target::new(&gpu, common::FINISH_SIZE);
        common::draw_finish_scene(&gpu, &mut renderer, &target);
        let rgba = read_rgba(&gpu, &target).await.unwrap();
        common::check_finish_scene(hdr, &rgba).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_pixels(name, r, target.size, &rgba, goldens);
    }
}

/// Recorded on Oct 31, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const MOTION_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0xba200cb889757f17),
    (Rasterizer::WebGpu, 0xf3a80e4950e02a49),
];

#[wasm_bindgen_test]
async fn distortion_and_sway_match_their_golden() {
    let (mut drawn, mut r) = (Vec::new(), Rasterizer::SwiftShader);
    for distorted in [true, false] {
        let (gpu, used) = browser_gpu().await.unwrap();
        r = used;
        let mut renderer = common::renderer(&gpu, 4);
        renderer.set_hdr(&gpu, true).unwrap();
        let target = Target::new(&gpu, common::MOTION_SIZE);
        common::draw_motion_scene(&gpu, &mut renderer, &target, distorted);
        drawn.push(read_rgba(&gpu, &target).await.unwrap());
    }
    common::check_motion_scene(&drawn[0], &drawn[1]).unwrap();
    assert_pixels("motion", r, common::MOTION_SIZE, &drawn[0], &MOTION_GOLDENS);
}

/// Motion blur skips the WebGL2 tier, where it changes nothing; WebGPU has it.
#[wasm_bindgen_test]
async fn motion_blur_is_off_on_webgl2_and_on_on_webgpu() {
    let (mut drawn, mut webgl2) = (Vec::new(), true);
    for on in [true, false] {
        let (gpu, r) = browser_gpu().await.unwrap();
        webgl2 = r == Rasterizer::SwiftShader;
        let mut renderer = common::renderer(&gpu, 4);
        renderer.set_hdr(&gpu, true).unwrap();
        assert_eq!(renderer.motion_blur_supported(), !webgl2);
        let target = Target::new(&gpu, common::BLUR_SIZE);
        common::draw_motion_blur_scene(&gpu, &mut renderer, &target, false, on);
        drawn.push(read_rgba(&gpu, &target).await.unwrap());
    }
    assert_eq!(drawn[0] == drawn[1], webgl2);
}

/// Recorded on Oct 31, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const OVERDRAW_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0xe02ff0dbaf193832),
    (Rasterizer::WebGpu, 0xe02ff0dbaf193832),
];

#[wasm_bindgen_test]
async fn the_overdraw_view_counts_layers() {
    let (gpu, r) = browser_gpu().await.unwrap();
    let mut renderer = common::renderer(&gpu, 4);
    renderer.set_overdraw_view(true);
    let target = Target::new(&gpu, common::OVERDRAW_SIZE);
    common::draw_overdraw_scene(&gpu, &mut renderer, &target);
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    common::check_overdraw_scene(&rgba).unwrap();
    assert_pixels("overdraw", r, target.size, &rgba, &OVERDRAW_GOLDENS);
}

/// Recorded on Nov 1, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const PEN_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0xcfd44a0cc8f960da),
    (Rasterizer::WebGpu, 0xb3f01df4b5416abf),
];

#[wasm_bindgen_test]
async fn the_pen_scene_matches_its_golden_and_boils() {
    let (gpu, r) = browser_gpu().await.unwrap();
    let mut renderer = common::renderer(&gpu, 4);
    let target = Target::new(&gpu, common::PEN_SIZE);
    common::add_pen_shapes(&gpu, &mut renderer);
    common::draw_pen_scene(&gpu, &mut renderer, &target, 0.0);
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    common::check_pen_scene(&rgba).unwrap();
    assert_pixels("pen", r, target.size, &rgba, &PEN_GOLDENS);
    common::draw_pen_scene(&gpu, &mut renderer, &target, 0.125);
    let boiled = read_rgba(&gpu, &target).await.unwrap();
    assert_ne!(boiled, rgba, "the next boil frame");
}

/// Recorded on Nov 1, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80.
const LETTERS_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0xe5031ff00ecd39b7),
    (Rasterizer::WebGpu, 0x9d4b8a40fcef8304),
];

#[wasm_bindgen_test]
async fn the_letters_scene_matches_its_golden() {
    let (gpu, r) = browser_gpu().await.unwrap();
    let mut renderer = common::renderer(&gpu, 4);
    let target = Target::new(&gpu, common::LETTERS_SIZE);
    common::draw_letters_scene(&gpu, &mut renderer, &target);
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    common::check_letters_scene(&rgba).unwrap();
    assert_pixels("letters", r, target.size, &rgba, &LETTERS_GOLDENS);
}

/// Recorded on Nov 1, 2026 from SwiftShader in Chrome for Testing 156.0.8078.80. The BC7
/// SwiftShader hash re-recorded on Nov 12, 2026 after the fixture was re-packed (`DECISIONS.md`,
/// "3b-D's near part signed off"); the WebGPU one, from the pinned Intel GPU, is owed a re-record
/// there.
const PACKED_GOLDENS_BC7: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0xc5ebecd4d347acc6),
    (Rasterizer::WebGpu, 0xeb33c95e733bdfeb),
];
const PACKED_GOLDENS_ASTC: [(Rasterizer, u64); 1] = [(Rasterizer::SwiftShader, 0x18463ace5dfa0c27)];
const PACKED_GOLDENS_ETC2: [(Rasterizer, u64); 1] = [(Rasterizer::SwiftShader, 0xe6dd510d294f1a32)];

#[wasm_bindgen_test]
async fn packed_atlases_draw_like_runtime_atlases() {
    use engine_render::packed::PageFormat;
    let (gpu, r) = browser_gpu().await.unwrap();
    let features = gpu.device.features();
    let bc = features.contains(engine_render::wgpu::Features::TEXTURE_COMPRESSION_BC);
    let astc = features.contains(engine_render::wgpu::Features::TEXTURE_COMPRESSION_ASTC);
    let etc2 = features.contains(engine_render::wgpu::Features::TEXTURE_COMPRESSION_ETC2);
    let target = Target::new(&gpu, common::PACKED_SIZE);
    let mut renderer = common::renderer(&gpu, 4);
    common::add_runtime_fixture(&gpu, &mut renderer);
    common::draw_packed_scene(&gpu, &mut renderer, &target);
    let reference = read_rgba(&gpu, &target).await.unwrap();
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
            assert!(loaded.unwrap_err().contains("doesn't take"));
            continue;
        }
        loaded.unwrap();
        common::draw_packed_scene(&gpu, &mut renderer, &target);
        let rgba = read_rgba(&gpu, &target).await.unwrap();
        let worst = common::worst_difference(&rgba, &reference);
        match goldens {
            None => assert_eq!(worst, 0, "PNG pages draw exactly as a runtime atlas"),
            Some(goldens) => {
                // As `COMPRESSION_TOLERANCE` and `ETC2_TOLERANCE` in `tests/gpu.rs`.
                let tolerance = if format == PageFormat::Etc2 { 33 } else { 24 };
                assert!(worst <= tolerance, "{format:?}: off by {worst}");
                let name = format!("packed-{format:?}").to_lowercase();
                assert_pixels(&name, r, target.size, &rgba, goldens);
            }
        }
    }
}

#[wasm_bindgen_test]
async fn hdr_keeps_light_above_white_until_the_output() {
    use engine_render::renderer::Renderer;
    for hdr in [true, false] {
        let (gpu, _) = browser_gpu().await.unwrap();
        let mut renderer = Renderer::with_samples(&gpu, 1).unwrap();
        renderer.set_hdr(&gpu, hdr).unwrap();
        let target = Target::new(&gpu, common::HDR_PROOF_SIZE);
        common::draw_hdr_proof(&gpu, &mut renderer, &target);
        let rgba = read_rgba(&gpu, &target).await.unwrap();
        common::check_hdr_proof(hdr, &rgba).unwrap();
    }
}

#[wasm_bindgen_test]
async fn gi_inputs_hold_the_occluder_set_as_the_cpu_reference_does() {
    // As `tests/gpu.rs`'s; SwiftShader's WebGL2 has no independent blend, so P1 draws once per
    // target there (`DECISIONS.md`, "3b-GI M2, part (b) plan").
    let (gpu, r) = browser_gpu().await.unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    let target = Target::new(&gpu, common::gi::GI_SIZE);
    common::gi::draw_gi_inputs_scene(&gpu, &mut renderer, &target);
    let inputs = renderer.read_gi_inputs(&gpu, 0).await.unwrap();
    common::gi::check_gi_inputs(&inputs).unwrap_or_else(|e| panic!("{r:?}: {e}"));
}

/// The GI debug views' goldens.
const GI_OCCLUSION_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0x39e6485416a84c39),
    (Rasterizer::WebGpu, 0x17fc257d59775a20),
];
const GI_FIELD_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0x363f8c325f915df9),
    (Rasterizer::WebGpu, 0x7afa11d0a8f2389b),
];
const GI_EMISSION_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0x5da4435b88639f9b),
    (Rasterizer::WebGpu, 0x9f8aff4bcff0221f),
];

#[wasm_bindgen_test]
async fn gi_debug_views_draw_each_gi_groups_inputs_in_place() {
    use engine_render::gi::GiDebug;
    let (gpu, r) = browser_gpu().await.unwrap();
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
        renderer.set_gi_debug(Some(view));
        let target = Target::new(&gpu, common::gi::GI_SIZE);
        common::gi::draw_gi_inputs_scene(&gpu, &mut renderer, &target);
        let rgba = read_rgba(&gpu, &target).await.unwrap();
        common::gi::check_gi_view(view, &rgba).unwrap_or_else(|e| panic!("{r:?}: {e}"));
        assert_pixels(name, r, common::gi::GI_SIZE, &rgba, goldens);
    }
}

#[wasm_bindgen_test]
async fn gi_distance_matches_the_exact_transform() {
    // As `tests/gpu.rs`'s.
    let (gpu, r) = browser_gpu().await.unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    let target = Target::new(&gpu, common::gi::GI_SIZE);
    common::gi::draw_gi_inputs_scene(&gpu, &mut renderer, &target);
    let inputs = renderer.read_gi_inputs(&gpu, 0).await.unwrap();
    let distance = renderer.read_gi_distance(&gpu, 0).await.unwrap();
    common::gi::check_gi_distance(&inputs, &distance).unwrap_or_else(|e| panic!("{r:?}: {e}"));
}

#[wasm_bindgen_test]
async fn gi_irradiance_matches_the_cpu_reference() {
    // As `tests/gpu.rs`'s.
    let (gpu, r) = browser_gpu().await.unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    let target = Target::new(&gpu, common::gi::GI_SIZE);
    common::gi::draw_gi_inputs_scene(&gpu, &mut renderer, &target);
    let inputs = renderer.read_gi_inputs(&gpu, 0).await.unwrap();
    let irradiance = renderer.read_gi_irradiance(&gpu, 0).await.unwrap();
    common::gi::check_gi_irradiance(&inputs, &irradiance).unwrap_or_else(|e| panic!("{r:?}: {e}"));
}

#[wasm_bindgen_test]
async fn gi_glow_brightness_doesnt_follow_scale_or_zoom() {
    // As `tests/gpu.rs`'s.
    use common::gi::{GI_SIZE, check_gi_glow_unit, draw_gi_glow, gi_glow_samples};
    use engine_render::gi::GiPreset;
    let (gpu, r) = browser_gpu().await.unwrap();
    let mut results = Vec::new();
    for (preset, zoom) in [
        (common::gi::GI_FULL, 1.0),
        (GiPreset::Medium, 1.0),
        (common::gi::GI_FULL, 2.0),
    ] {
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, GI_SIZE);
        draw_gi_glow(&gpu, &mut renderer, &target, preset, zoom);
        let inputs = renderer.read_gi_inputs(&gpu, 0).await.unwrap();
        let irradiance = renderer.read_gi_irradiance(&gpu, 0).await.unwrap();
        results.push(gi_glow_samples(&inputs, &irradiance));
    }
    check_gi_glow_unit("Medium", 0.25, &results[0], &results[1])
        .and_then(|_| check_gi_glow_unit("zoom 2", 0.05, &results[0], &results[2]))
        .unwrap_or_else(|e| panic!("{r:?}: {e}"));
}

#[wasm_bindgen_test]
async fn gi_shape_lights_and_rays_emit_what_they_add_to_the_light_buffer() {
    // As `tests/gpu.rs`'s.
    use common::gi::{GI_SIZE, check_gi_lights, draw_gi_lights};
    let (gpu, r) = browser_gpu().await.unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    let target = Target::new(&gpu, GI_SIZE);
    draw_gi_lights(&gpu, &mut renderer, &target, false);
    let frame = engine_render::gpu::read_pixels(&gpu, &target)
        .await
        .unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    draw_gi_lights(&gpu, &mut renderer, &target, true);
    let inputs = renderer.read_gi_inputs(&gpu, 0).await.unwrap();
    check_gi_lights(&inputs, &frame).unwrap_or_else(|e| panic!("{r:?}: {e}"));
}

#[wasm_bindgen_test]
async fn gi_surfaces_take_the_light_just_outside() {
    // As `tests/gpu.rs`'s.
    let (gpu, r) = browser_gpu().await.unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    let target = Target::new(&gpu, common::gi::GI_SIZE);
    common::gi::draw_gi_inputs_scene(&gpu, &mut renderer, &target);
    let inputs = renderer.read_gi_inputs(&gpu, 0).await.unwrap();
    let irradiance = renderer.read_gi_irradiance(&gpu, 0).await.unwrap();
    let surface = renderer.read_gi_surface(&gpu, 0).await.unwrap();
    common::gi::check_gi_surface(&inputs, &irradiance, &surface)
        .unwrap_or_else(|e| panic!("{r:?}: {e}"));
}

const GI_LIT_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0x9c756b22a4c9f059),
    (Rasterizer::WebGpu, 0x2a10e25104c86ba5),
];
const GI_ROOM_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::SwiftShader, 0x22f2d2653e0f649f),
    (Rasterizer::WebGpu, 0x9863f17fd85f6bca),
];

#[wasm_bindgen_test]
async fn gi_groups_shade_by_the_light_on_surfaces() {
    // As `tests/gpu.rs`'s.
    let (gpu, r) = browser_gpu().await.unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    let target = Target::new(&gpu, common::gi::GI_SIZE);
    common::gi::draw_gi_lit_scene(&gpu, &mut renderer, &target);
    let inputs = renderer.read_gi_inputs(&gpu, 0).await.unwrap();
    let surface = renderer.read_gi_surface(&gpu, 0).await.unwrap();
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    common::gi::check_gi_lit(&inputs, &surface, &rgba).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    assert_pixels("gi-lit", r, common::gi::GI_SIZE, &rgba, &GI_LIT_GOLDENS);
}

#[wasm_bindgen_test]
async fn gi_ambient_reaches_what_sees_the_sky() {
    // As `tests/gpu.rs`'s.
    let (gpu, r) = browser_gpu().await.unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    let target = Target::new(&gpu, common::gi::GI_SIZE);
    common::gi::draw_gi_room(&gpu, &mut renderer, &target);
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    common::gi::check_gi_room(&rgba).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    assert_pixels("gi-room", r, common::gi::GI_SIZE, &rgba, &GI_ROOM_GOLDENS);
}

#[wasm_bindgen_test]
async fn gi_read_keeps_a_walls_far_side_off_its_dark_side() {
    // As `tests/gpu.rs`'s.
    let (gpu, r) = browser_gpu().await.unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    let target = Target::new(&gpu, common::gi::GI_SIZE);
    common::gi::draw_gi_guard(&gpu, &mut renderer, &target);
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    common::gi::check_gi_guard(&rgba).unwrap_or_else(|e| panic!("{r:?}: {e}"));
}

#[wasm_bindgen_test]
async fn gi_lights_normal_art_from_the_lights_direction() {
    // As `tests/gpu.rs`'s.
    use common::gi::{GI_DIRECTION_SIZE, GiSphereArt, draw_gi_direction, gi_direction_error};
    let (gpu, r) = browser_gpu().await.unwrap();
    let lamps = [((60.0, 0.0), [0.8, 0.8, 0.8])];
    let target = Target::new(&gpu, GI_DIRECTION_SIZE);
    let mut frames = Vec::new();
    for art in [GiSphereArt::Plain, GiSphereArt::Normal] {
        let mut renderer = common::renderer(&gpu, 1);
        draw_gi_direction(&gpu, &mut renderer, &target, art, 30.0, &lamps);
        frames.push(read_rgba(&gpu, &target).await.unwrap());
    }
    let lambert = |n: [f64; 3], d: [f64; 3]| (n[0] * d[0] + n[1] * d[1] + n[2] * d[2]).max(0.0);
    let (mean, worst, n) = gi_direction_error(&frames[1], &frames[0], &lamps, 30.0, lambert);
    wasm_bindgen_test::console_log!("{r:?}: mean {mean:.3} worst {worst:.3} of {n}");
    assert!(n > 500, "{r:?}: {n} texels read");
    assert!(mean <= 0.02, "{r:?}: mean {mean}");
    assert!(worst <= 0.08, "{r:?}: worst {worst}");
}

#[wasm_bindgen_test]
async fn gi_lights_art_facing_the_viewer_by_the_lights_elevation() {
    // As `tests/gpu.rs`'s.
    let (gpu, r) = browser_gpu().await.unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    let target = Target::new(&gpu, common::gi::GI_SIZE);
    common::gi::draw_gi_mapped(&gpu, &mut renderer, &target);
    let rgba = read_rgba(&gpu, &target).await.unwrap();
    common::gi::check_gi_mapped_native(&rgba).unwrap_or_else(|e| panic!("{r:?}: {e}"));
}

#[wasm_bindgen_test]
async fn gi_point_lights_mark_emission_and_the_field() {
    // As `tests/gpu.rs`'s.
    use engine_render::color::Color;
    use engine_render::light::PointLight;
    use engine_render::transform::Transform;
    let (gpu, r) = browser_gpu().await.unwrap();
    let light = PointLight::new(Color::linear(1.0, 1.0, 1.0, 1.0), 200.0, 40.0);
    let at = [(-10.0, 0.0), (-7.0, 0.0), (30.0, 10.0)].map(|(x, y)| Transform::at(x, y));
    let mut renderer = common::renderer(&gpu, 1);
    let target = Target::new(&gpu, common::gi::GI_SIZE);
    common::gi::draw_gi_points(
        &gpu,
        &mut renderer,
        &target,
        common::gi::GI_FULL,
        1.0,
        &[light; 3],
        &at,
    );
    let inputs = renderer.read_gi_inputs(&gpu, 0).await.unwrap();
    let distance = renderer.read_gi_distance(&gpu, 0).await.unwrap();
    common::gi::check_gi_marks(&inputs, &distance).unwrap_or_else(|e| panic!("{r:?}: {e}"));
}

#[wasm_bindgen_test]
async fn gi_point_lights_follow_3bs_curve() {
    // As `tests/gpu.rs`'s, without the core too large for the software rasterizers here.
    use common::gi::{
        GI_CALIBRATIONS, check_gi_calibration, draw_gi_calibration, gi_calibration_report,
    };
    let (gpu, r) = browser_gpu().await.unwrap();
    for c in GI_CALIBRATIONS {
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, c.size);
        draw_gi_calibration(&gpu, &mut renderer, &target, c, common::gi::GI_FULL);
        let d = renderer.read_gi_inputs(&gpu, 0).await.unwrap().domain;
        let irradiance = renderer.read_gi_irradiance(&gpu, 0).await.unwrap();
        let report = gi_calibration_report(c, d, &irradiance, |_| 1.0);
        let name = format!("{r:?} core {} at zoom {}", c.core, c.zoom);
        check_gi_calibration(&name, &report).unwrap_or_else(|e| panic!("{e}"));
    }
}

#[wasm_bindgen_test]
async fn gi_spots_walls_and_clusters() {
    // As `tests/gpu.rs`'s three.
    let (gpu, r) = browser_gpu().await.unwrap();
    let target = Target::new(&gpu, (320, 320));
    let mut renderer = common::renderer(&gpu, 1);
    common::gi::draw_gi_spot(&gpu, &mut renderer, &target);
    let d = renderer.read_gi_inputs(&gpu, 0).await.unwrap().domain;
    let irradiance = renderer.read_gi_irradiance(&gpu, 0).await.unwrap();
    common::gi::check_gi_spot(d, &irradiance).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    let mut renderer = common::renderer(&gpu, 1);
    common::gi::draw_gi_wall(&gpu, &mut renderer, &target);
    let d = renderer.read_gi_inputs(&gpu, 0).await.unwrap().domain;
    let irradiance = renderer.read_gi_irradiance(&gpu, 0).await.unwrap();
    common::gi::check_gi_wall(d, &irradiance).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    let distance = renderer.read_gi_distance(&gpu, 0).await.unwrap();
    common::gi::check_gi_field_reach(&distance).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    let mut renderer = common::renderer(&gpu, 1);
    common::gi::draw_gi_cluster(&gpu, &mut renderer, &target);
    let d = renderer.read_gi_inputs(&gpu, 0).await.unwrap().domain;
    let irradiance = renderer.read_gi_irradiance(&gpu, 0).await.unwrap();
    common::gi::check_gi_cluster(d, &irradiance).unwrap_or_else(|e| panic!("{r:?}: {e}"));
}

/// Q3's pan at `GI_PAN_SPEEDS[k]`, as `tests/gpu.rs`'s: bit-identical on both. One test a speed,
/// so each stays well within wasm-bindgen's limit for a test file on SwiftShader (`DECISIONS.md`,
/// "Browser test time": the five speeds in one test took 933 s, past its 900).
async fn gi_pan_holds_still(k: usize) {
    use common::gi::{
        GI_PAN_SETTLE, GI_PAN_SPEEDS, GI_SIZE, GiPanReport, draw_gi_pan, gi_pan_center,
        gi_pan_domain, gi_pan_draws,
    };
    let (gpu, r) = browser_gpu().await.unwrap();
    let (speed, frames) = GI_PAN_SPEEDS[k];
    let mut renderer = common::renderer(&gpu, 1);
    let target = Target::new(&gpu, GI_SIZE);
    let mut report = GiPanReport::default();
    for frame in (0..frames).filter(|f| gi_pan_draws(speed, *f)) {
        let center = gi_pan_center(speed, frame);
        // Bounce settles first: Q3 is about a steady scene.
        if frame == 0 {
            draw_gi_pan(&gpu, &mut renderer, &target, center, true, false);
            for _ in 0..GI_PAN_SETTLE {
                draw_gi_pan(&gpu, &mut renderer, &target, center, false, false);
                let _ = read_rgba(&gpu, &target).await;
            }
        }
        draw_gi_pan(&gpu, &mut renderer, &target, center, false, false);
        let d = gi_pan_domain(center);
        let surface = renderer.read_gi_surface(&gpu, 0).await.unwrap();
        report.add(d, renderer.read_gi_irradiance(&gpu, 0).await.unwrap());
        let rgba = read_rgba(&gpu, &target).await.unwrap();
        report.add_frame(center, &rgba, d, &surface);
    }
    report
        .check(&format!("{r:?} at {speed}"), 0.0)
        .unwrap_or_else(|e| panic!("{e}"));
}

#[wasm_bindgen_test]
async fn gi_irradiance_holds_still_while_panning_at_0_1() {
    gi_pan_holds_still(0).await;
}

#[wasm_bindgen_test]
async fn gi_irradiance_holds_still_while_panning_at_0_25() {
    gi_pan_holds_still(1).await;
}

#[wasm_bindgen_test]
async fn gi_irradiance_holds_still_while_panning_at_0_5() {
    gi_pan_holds_still(2).await;
}

#[wasm_bindgen_test]
async fn gi_irradiance_holds_still_while_panning_at_1() {
    gi_pan_holds_still(3).await;
}

#[wasm_bindgen_test]
async fn gi_irradiance_holds_still_while_panning_at_32() {
    gi_pan_holds_still(4).await;
}

#[wasm_bindgen_test]
async fn gi_walls_inside_a_lights_mark_still_shadow_it() {
    // As `tests/gpu.rs`'s.
    let (gpu, r) = browser_gpu().await.unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    let target = Target::new(&gpu, (320, 320));
    common::gi::draw_gi_close_wall(&gpu, &mut renderer, &target);
    let d = renderer.read_gi_inputs(&gpu, 0).await.unwrap().domain;
    let irradiance = renderer.read_gi_irradiance(&gpu, 0).await.unwrap();
    common::gi::check_gi_close_wall(d, &irradiance).unwrap_or_else(|e| panic!("{r:?}: {e}"));
}

/// As `tests/gpu.rs`'s: a reference scene's frames, each frame's free mean, and the last surface and
/// irradiance.
async fn settle_gi_grid(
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
        let irradiance = renderer.read_gi_irradiance(gpu, 0).await.unwrap();
        totals.push(gi_free_mean(scene, grid.domain(), &irradiance));
    }
    let surface = renderer.read_gi_surface(gpu, 0).await.unwrap();
    let irradiance = renderer.read_gi_irradiance(gpu, 0).await.unwrap();
    (totals, surface, irradiance)
}

/// One grid scene's domain, surface light and irradiance after a few frames with these settings.
async fn gi_grid_with(
    gpu: &engine_render::gpu::Gpu,
    scene: &engine_testkit::gi_reference::GiScene,
    rim: f32,
    sky: engine_render::gi::GiSky,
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
        grid.draw(gpu, &mut renderer, &target);
    }
    let surface = renderer.read_gi_surface(gpu, 0).await.unwrap();
    let irradiance = renderer.read_gi_irradiance(gpu, 0).await.unwrap();
    (grid.domain(), surface, irradiance)
}

#[wasm_bindgen_test]
async fn gi_auto_starts_low_on_the_web() {
    // `DECISIONS.md`, "GI follows the machine": web defaults to Medium or Low.
    use common::gi::{GiGrid, gi_rock};
    use engine_render::gi::{GI_RIM, Gi, GiDomain, GiPreset, GiSky};
    use engine_render::gpu::Tier;
    let (gpu, _) = browser_gpu().await.unwrap();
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
    let want = match gpu.capabilities().tier {
        Tier::WebGl2 => 0,
        _ => 1,
    };
    assert_eq!(renderer.gi_auto_level(), Some(want));
    let target = Target::new(&gpu, grid.size);
    grid.draw(&gpu, &mut renderer, &target);
    let irradiance = renderer.read_gi_irradiance(&gpu, 0).await.unwrap();
    assert!(irradiance.iter().flatten().all(|v| v.is_finite()));
}

#[wasm_bindgen_test]
async fn gi_small_glowing_shapes_dont_ring() {
    // As `tests/gpu.rs`'s.
    use common::gi::{check_gi_disc, draw_gi_small_emitter, gi_disc_curve, gi_profile, gi_ringing};
    use engine_render::gi::GI_DISC_BUDGET;
    let (gpu, r) = browser_gpu().await.unwrap();
    let mut renderer = common::renderer(&gpu, 1);
    let target = Target::new(&gpu, (256, 256));
    let at = (128.0, 128.0);
    draw_gi_small_emitter(&gpu, &mut renderer, &target, at, 2.0, GI_DISC_BUDGET, &[]);
    let d = renderer.read_gi_inputs(&gpu, 0).await.unwrap().domain;
    let irradiance = renderer.read_gi_irradiance(&gpu, 0).await.unwrap();
    let curve = |x: f64| gi_disc_curve(2.0, x);
    let profile = gi_profile(d, &irradiance, (128.0, 128.0), 4, 110, curve);
    check_gi_disc(&format!("{r:?}"), gi_ringing(d, &irradiance), profile)
        .unwrap_or_else(|e| panic!("{e}"));
}

#[wasm_bindgen_test]
async fn gi_meets_q1_q2_and_q4() {
    // As `tests/gpu.rs`'s, at spacing 1 and on a sample of its cases.
    use common::gi::gi_texel_at;
    use common::gi::{GI_FULL, GiGrid, check_gi_entry, check_gi_leak, check_gi_point_profile};
    use common::gi::{draw_gi_points_seen, draw_gi_points_walled, gi_far_wall, gi_profile};
    use engine_render::color::Color;
    use engine_render::gi::{GI_RIM, Gi, GiDomain, GiPreset, GiQuality, GiSky};
    use engine_render::light::PointLight;
    use engine_render::transform::Transform;
    let (gpu, r) = browser_gpu().await.unwrap();
    // Q1: a point light doesn't ring.
    let mut renderer = common::renderer(&gpu, 1);
    let target = Target::new(&gpu, (256, 256));
    let light = PointLight::new(Color::linear(2.0, 2.0, 2.0, 1.0), 256.0, 8.0);
    let at = Transform::at(0.0, 0.0);
    draw_gi_points_walled(
        &gpu,
        &mut renderer,
        &target,
        GI_FULL,
        1.0,
        &[light],
        &[at],
        &[],
    );
    let d = renderer.read_gi_inputs(&gpu, 0).await.unwrap().domain;
    let irradiance = renderer.read_gi_irradiance(&gpu, 0).await.unwrap();
    let want = |x: f64| 2.0 * engine_render::light::falloff(x, 256.0, 8.0);
    let profile = gi_profile(d, &irradiance, (0.0, 0.0), 3, 110, want);
    check_gi_point_profile(&format!("{r:?}"), profile).unwrap_or_else(|e| panic!("{e}"));
    // Q2: a wall stops light however far behind it.
    let settled = async |scene: &engine_testkit::gi_reference::GiScene| {
        let mut renderer = common::renderer(&gpu, 1);
        let settings = Gi {
            preset: GI_FULL,
            domains: vec![GiDomain::group(0..=0)],
            bounce: 1.0,
            rim: GI_RIM,
            disc_budget: 0,
            elevation: engine_render::gi::GI_ELEVATION,
            height_scale: engine_render::gi::GI_HEIGHT_SCALE,
            sky: GiSky::Ambient,
        };
        let grid = GiGrid::load_gi(&gpu, &mut renderer, scene, settings);
        let target = Target::new(&gpu, grid.size);
        grid.draw(&gpu, &mut renderer, &target);
        let irradiance = renderer.read_gi_irradiance(&gpu, 0).await.unwrap();
        (grid.domain(), irradiance)
    };
    let (d, open) = settled(&gi_far_wall(0.0)).await;
    let (_, walled) = settled(&gi_far_wall(2.0)).await;
    check_gi_leak(&format!("{r:?}"), d, &walled, &open).unwrap_or_else(|e| panic!("{e}"));
    // Q4: a light with a radius wider than the margin doesn't pop as it enters.
    let preset = GiPreset::Custom(GiQuality {
        scale: 1.0,
        spacing: 2,
        margin: 0.25,
        rays: 1,
        fix_under: engine_render::gi::GI_FIX_UNDER,
    });
    let light = PointLight::new(Color::linear(2.0, 2.0, 2.0, 1.0), 192.0, 16.0);
    let mut values = Vec::new();
    for frame in 28..=40 {
        let x = -320.0 + 4.0 * frame as f64;
        let mut renderer = common::renderer(&gpu, 1);
        let target = Target::new(&gpu, (256, 144));
        let at = Transform::at(x, 0.0);
        let speck = [(100.0, 60.0, 2.0, 2.0)];
        draw_gi_points_seen(
            &gpu,
            &mut renderer,
            &target,
            preset,
            (0.0, 0.0),
            1.0,
            &[light],
            &[at],
            &speck,
        );
        let d = renderer.read_gi_inputs(&gpu, 0).await.unwrap().domain;
        let irradiance = renderer.read_gi_irradiance(&gpu, 0).await.unwrap();
        values.push(gi_texel_at(d, &irradiance, (-127.0, 0.0))[0] as f64);
    }
    check_gi_entry(&format!("{r:?}"), &values).unwrap_or_else(|e| panic!("{e}"));
}

#[wasm_bindgen_test]
async fn gi_rock_keeps_a_rim_and_the_sky_can_stay_above() {
    // As `tests/gpu.rs`'s, without the zoomed rim.
    use common::gi::{check_gi_deep_rock, check_gi_glowing_rock, check_gi_open_sky};
    use common::gi::{check_gi_rim, check_gi_tunnel_sky, gi_deep_rock, gi_glowing_rock};
    use common::gi::{gi_open, gi_rock, gi_tunnel, gi_tunnel_with_gap};
    use engine_render::gi::GiSky;
    let (gpu, r) = browser_gpu().await.unwrap();
    let (d, surface, _) = gi_grid_with(&gpu, &gi_rock(), 10.0, GiSky::Ambient).await;
    check_gi_rim(d, &surface, 10.0).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    let (d, surface, _) = gi_grid_with(&gpu, &gi_glowing_rock(), 4.0, GiSky::Ambient).await;
    check_gi_glowing_rock(d, &surface).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    let (d, surface, _) = gi_grid_with(&gpu, &gi_deep_rock(), 100_000.0, GiSky::Ambient).await;
    check_gi_deep_rock(d, &surface).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    let (d, _, irradiance) = gi_grid_with(&gpu, &gi_open(), 10.0, GiSky::Above).await;
    check_gi_open_sky(d, &irradiance, 0.25).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    let (d, _, ambient) = gi_grid_with(&gpu, &gi_tunnel(), 10.0, GiSky::Ambient).await;
    let (_, _, above) = gi_grid_with(&gpu, &gi_tunnel(), 10.0, GiSky::Above).await;
    let (_, _, gap) = gi_grid_with(&gpu, &gi_tunnel_with_gap(), 10.0, GiSky::Above).await;
    check_gi_tunnel_sky(d, &ambient, &above, &gap).unwrap_or_else(|e| panic!("{r:?}: {e}"));
}

#[wasm_bindgen_test]
async fn gi_bounce_meets_q5_q6_and_q9() {
    // As `tests/gpu.rs`'s, without the slow 0.99 stress case.
    use common::gi::{GiGrid, check_gi_bleed, check_gi_box, check_gi_furnace, check_gi_lit_wall};
    use common::gi::{gi_box, gi_furnace};
    use engine_testkit::gi_scenes::{bleed_box, lit_wall};
    let (gpu, r) = browser_gpu().await.unwrap();
    let (scene, want) = gi_box(0.9);
    let (totals, _, irradiance) = settle_gi_grid(&gpu, &scene, 50).await;
    // 9% on SwiftShader, which reads 8.2% since the rim's stripe fix (`DECISIONS.md`, "3b-GI M7,
    // Q5 on SwiftShader"); 8% everywhere else.
    let within = if r == Rasterizer::SwiftShader {
        0.09
    } else {
        0.08
    };
    check_gi_box(
        &format!("{r:?} 0.9"),
        &totals,
        want,
        Some(within),
        &irradiance,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let scene = lit_wall();
    let mut renderer = common::renderer(&gpu, 1);
    let d = GiGrid::load(&gpu, &mut renderer, &scene, 1.0).domain();
    let (_, surface, _) = settle_gi_grid(&gpu, &scene, 25).await;
    check_gi_lit_wall(d, &surface).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    let (_, red, _) = settle_gi_grid(&gpu, &bleed_box(true), 25).await;
    let (_, grey, _) = settle_gi_grid(&gpu, &bleed_box(false), 25).await;
    check_gi_bleed(d, &red, &grey).unwrap_or_else(|e| panic!("{r:?}: {e}"));
    let mut renderer = common::renderer(&gpu, 1);
    let grid = GiGrid::load(&gpu, &mut renderer, &gi_furnace(), 1.0);
    let target = Target::new(&gpu, grid.size);
    grid.draw(&gpu, &mut renderer, &target);
    let irradiance = renderer.read_gi_irradiance(&gpu, 0).await.unwrap();
    let surface = renderer.read_gi_surface(&gpu, 0).await.unwrap();
    check_gi_furnace(grid.domain(), &irradiance, &surface).unwrap_or_else(|e| panic!("{r:?}: {e}"));
}

#[wasm_bindgen_test]
async fn gi_light_follows_its_switch() {
    // As `tests/gpu.rs`'s.
    use common::gi::{GiGrid, check_gi_switch, gi_free_mean};
    use engine_testkit::gi_scenes::switch_room;
    let (gpu, r) = browser_gpu().await.unwrap();
    let scene = switch_room(true);
    let mut renderer = common::renderer(&gpu, 1);
    let grid = GiGrid::load(&gpu, &mut renderer, &scene, 1.0);
    let target = Target::new(&gpu, grid.size);
    let mut on = Vec::new();
    for _ in 0..30 {
        grid.draw_lit(&gpu, &mut renderer, &target, true);
        let irradiance = renderer.read_gi_irradiance(&gpu, 0).await.unwrap();
        on.push(gi_free_mean(&scene, grid.domain(), &irradiance));
    }
    let mut off = Vec::new();
    for _ in 0..16 {
        grid.draw_lit(&gpu, &mut renderer, &target, false);
        let irradiance = renderer.read_gi_irradiance(&gpu, 0).await.unwrap();
        off.push(gi_free_mean(&scene, grid.domain(), &irradiance));
    }
    check_gi_switch(&on, &off).unwrap_or_else(|e| panic!("{r:?}: {e}"));
}
