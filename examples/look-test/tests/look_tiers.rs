//! Checklist trait 33 (`DECISIONS.md`, "3b-P gate, trait 33's tolerance"): the diorama keeps its
//! look's structure at every quality tier. Each tier passes the scene lint and has a golden, and
//! Medium and Low stay close to High in 96×54 block averages (p99 at most 3 levels, max at most
//! 8), where a control without bloom doesn't.

#![cfg(not(target_arch = "wasm32"))]

use engine_host::quality::Quality;
use engine_render::bloom::Bloom;
use engine_render::color::Color;
use engine_render::gpu::{Gpu, Target, Tier, read_rgba};
use engine_render::lint::LintSettings;
use engine_render::renderer::Renderer;
use engine_render::scene::Scene;
use engine_testkit::pixels::{Rasterizer, assert_pixels, block_on, gpu};
use look_test::lint_spec::diorama_spec;
use look_test::{GOLDEN_TIME, SIZE, VIEWPORT, diorama, diorama_groups};

const BLOCKS: (usize, usize) = (96, 54);
const MAX_P99: f64 = 3.0;
const MAX_BLOCK: f64 = 8.0;

/// Medium and Low on each rasterizer. Recorded on Nov 1, 2026 from WARP 1.0.20 and Mesa 26.1.3
/// lavapipe; High's golden is `look_gate.rs`'s.
const TIER_GOLDENS: [(Rasterizer, &str, u64); 4] = [
    (Rasterizer::Warp, "medium", 0xae488055f0a95335),
    (Rasterizer::Warp, "low", 0x934ec9774ce146f5),
    (Rasterizer::Lavapipe, "medium", 0x72c3fd8d14989473),
    (Rasterizer::Lavapipe, "low", 0x53c68927111020e1),
];

/// The diorama at the golden moment at `quality`'s settings: its pixels and size.
fn render(gpu: &Gpu, quality: Quality, scene: &Scene) -> (Vec<u8>, (u32, u32)) {
    let s = quality.settings(Tier::Native);
    let mut renderer = Renderer::with_samples(gpu, s.samples).unwrap();
    renderer.set_motion_blur(s.motion_blur).unwrap();
    look_test::load(gpu, &mut renderer).unwrap();
    renderer.set_groups(diorama_groups()).unwrap();
    let scaled = |side: u32| (side as f64 * s.render_scale) as u32;
    let size = (scaled(SIZE.0), scaled(SIZE.1));
    let target = Target::new(gpu, size);
    let frame = scene.frame(1.0, VIEWPORT);
    renderer.render(gpu, &frame, VIEWPORT, &target, Color::BLACK);
    let rgba = block_on(read_rgba(gpu, &target)).unwrap();
    let findings = renderer.lint_pixels(
        &rgba,
        size,
        &frame,
        VIEWPORT,
        &diorama_spec(),
        &LintSettings::DEFAULT,
    );
    assert!(findings.is_clean(), "{quality:?}: {findings}");
    (rgba, size)
}

/// Each block's mean RGB, in 8-bit levels.
fn blocks(rgba: &[u8], (w, h): (u32, u32)) -> Vec<[f64; 3]> {
    let (bw, bh) = BLOCKS;
    let mut sums = vec![[0.0; 3]; bw * bh];
    let mut counts = vec![0u32; bw * bh];
    for y in 0..h as usize {
        for x in 0..w as usize {
            let b = (y * bh / h as usize) * bw + x * bw / w as usize;
            let i = (y * w as usize + x) * 4;
            for c in 0..3 {
                sums[b][c] += rgba[i + c] as f64;
            }
            counts[b] += 1;
        }
    }
    sums.iter()
        .zip(counts)
        .map(|(s, n)| s.map(|v| v / n as f64))
        .collect()
}

/// The 99th-percentile and largest block difference (the largest channel's) from `reference`.
fn drift(blocks: &[[f64; 3]], reference: &[[f64; 3]]) -> (f64, f64) {
    let mut diffs: Vec<f64> = blocks
        .iter()
        .zip(reference)
        .map(|(a, b)| (0..3).map(|c| (a[c] - b[c]).abs()).fold(0.0, f64::max))
        .collect();
    diffs.sort_by(f64::total_cmp);
    let p99 = diffs[(diffs.len() * 99).div_ceil(100) - 1];
    (p99, diffs[diffs.len() - 1])
}

#[test]
fn the_diorama_keeps_its_look_at_every_quality_tier() {
    for r in [Rasterizer::Warp, Rasterizer::Lavapipe] {
        let gpu = gpu(r).unwrap();
        let scene = diorama(GOLDEN_TIME);
        let (high, high_size) = render(&gpu, Quality::High, &scene);
        let reference = blocks(&high, high_size);
        for (quality, name) in [(Quality::Medium, "medium"), (Quality::Low, "low")] {
            let (rgba, size) = render(&gpu, quality, &scene);
            let (p99, max) = drift(&blocks(&rgba, size), &reference);
            assert!(
                p99 <= MAX_P99 && max <= MAX_BLOCK,
                "{r:?} {quality:?}: block drift from High p99 {p99:.2}, max {max:.2} levels"
            );
            let goldens: Vec<_> = TIER_GOLDENS
                .iter()
                .filter(|g| g.1 == name)
                .map(|g| (g.0, g.2))
                .collect();
            assert_pixels(&format!("look-diorama-{name}"), r, size, &rgba, &goldens);
        }
        // The control: High without bloom is a change of look the check must catch.
        let mut unbloomed = diorama(GOLDEN_TIME);
        unbloomed.teleport_bloom(Bloom::OFF).unwrap();
        let (rgba, size) = render(&gpu, Quality::High, &unbloomed);
        let (p99, max) = drift(&blocks(&rgba, size), &reference);
        assert!(
            p99 > MAX_P99 || max > MAX_BLOCK,
            "{r:?}: the check misses bloom turned off (p99 {p99:.2}, max {max:.2})"
        );
    }
}
