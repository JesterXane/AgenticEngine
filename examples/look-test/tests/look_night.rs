//! The night diorama (`DECISIONS.md`, "3b-P gate, prewarming and the switch"): the day's art
//! and layout under a night sky, a moonlit spot and ray, a second torch, an extra mist group and
//! a cool grade; the destination of the bench's switch. Its lint, its look against the day's,
//! and its golden.

#![cfg(not(target_arch = "wasm32"))]

use engine_render::color::Color;
use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::lint::{Findings, LintSettings};
use engine_render::renderer::Renderer;
use engine_testkit::pixels::{Rasterizer, assert_pixels, block_on, gpu};
use look_test::lint_spec::{diorama_night_spec, lint_times};
use look_test::{
    GOLDEN_TIME, SECOND_FLAME, SIZE, VIEWPORT, diorama, diorama_groups, diorama_night, night_groups,
};

/// Recorded on Nov 2, 2026 from WARP 1.0.20 and Mesa 26.1.3 lavapipe.
const NIGHT_GOLDENS: [(Rasterizer, u64); 2] = [
    (Rasterizer::Warp, 0x6ce516c3df8dc906),
    (Rasterizer::Lavapipe, 0xdbeb64ee1dafa5f8),
];

fn renderer(gpu: &Gpu) -> Renderer {
    let mut renderer = Renderer::with_samples(gpu, 4).unwrap();
    look_test::load(gpu, &mut renderer).unwrap();
    renderer
}

fn draw(gpu: &Gpu, renderer: &mut Renderer, scene: &engine_render::scene::Scene) -> Vec<u8> {
    let target = Target::new(gpu, SIZE);
    let frame = scene.frame(1.0, VIEWPORT);
    renderer.render(gpu, &frame, VIEWPORT, &target, Color::BLACK);
    block_on(read_rgba(gpu, &target)).unwrap()
}

#[test]
fn the_night_diorama_passes_the_lint_over_its_motion() {
    let gpu = gpu(Rasterizer::Warp).unwrap();
    let mut renderer = renderer(&gpu);
    renderer.set_groups(night_groups()).unwrap();
    let (spec, settings) = (diorama_night_spec(), LintSettings::DEFAULT);
    let mut findings = Findings::default();
    for time in lint_times() {
        let frame = diorama_night(time).frame(1.0, VIEWPORT);
        findings.extend(renderer.lint(&frame, VIEWPORT, &spec, &settings));
    }
    assert!(findings.is_clean(), "{findings}");
}

/// The mean of each pixel's channels over a box of device pixels.
fn mean(rgba: &[u8], (x0, y0, x1, y1): (u32, u32, u32, u32)) -> f64 {
    let mut sum = 0.0;
    for y in y0..y1 {
        for x in x0..x1 {
            let i = ((y * SIZE.0 + x) * 4) as usize;
            sum += (rgba[i] as f64 + rgba[i + 1] as f64 + rgba[i + 2] as f64) / 3.0;
        }
    }
    sum / ((x1 - x0) * (y1 - y0)) as f64
}

/// A world point at the golden moment, in device pixels (the view is 2 device pixels a unit,
/// centered on the camera).
fn device(point: (f64, f64)) -> (u32, u32) {
    let center = look_test::camera_x(GOLDEN_TIME);
    let x = (point.0 - center) * 2.0 + SIZE.0 as f64 / 2.0;
    let y = point.1 * 2.0 + SIZE.1 as f64 / 2.0;
    (x as u32, y as u32)
}

#[test]
fn the_night_diorama_matches_its_golden_on_warp_and_lavapipe() {
    for r in [Rasterizer::Warp, Rasterizer::Lavapipe] {
        let gpu = gpu(r).unwrap();
        let mut renderer = renderer(&gpu);
        renderer.set_groups(diorama_groups()).unwrap();
        let day = draw(&gpu, &mut renderer, &diorama(GOLDEN_TIME));
        renderer.set_groups(night_groups()).unwrap();
        let night = draw(&gpu, &mut renderer, &diorama_night(GOLDEN_TIME));
        let whole = (0, 0, SIZE.0, SIZE.1);
        let (day_mean, night_mean) = (mean(&day, whole), mean(&night, whole));
        assert!(
            night_mean < day_mean * 0.8,
            "{r:?}: night ({night_mean:.1}) isn't darker than day ({day_mean:.1})"
        );
        // Both flames read as light against the night.
        for (name, flame) in [("torch", look_test::FLAME), ("second torch", SECOND_FLAME)] {
            let (x, y) = device(flame);
            let glow = mean(&night, (x - 6, y - 6, x + 6, y + 6));
            assert!(glow > 150.0, "{r:?}: the {name}'s flame is {glow:.1}");
        }
        assert_pixels("look-night", r, SIZE, &night, &NIGHT_GOLDENS);
    }
}
