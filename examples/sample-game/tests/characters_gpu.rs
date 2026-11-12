//! 3c-A's gate drawn (checklist trait 19: a blend golden and a replay golden of a procedural rig):
//! the villager and turkey at checkpoints through the walk, the crossfade, and the IK, with exact
//! pixel goldens on the pinned native rasterizers (WARP, lavapipe).

#![cfg(not(target_arch = "wasm32"))]

use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::renderer::Renderer;
use engine_testkit::pixels::{Rasterizer, block_on, check_pixels, gpu};
use sample_game::characters::{self, Characters, TURKEY_AT, VIEW};

/// (name, steps, alpha): the walk's start, mid-stride with the blink, a third and most of the
/// way through the crossfade (the blend goldens), the IK at full mix, and the crossfade between
/// two steps.
const SHOTS: [(usize, usize, f64); 6] = [
    (1, 1, 1.0),
    (50, 50, 1.0),
    (100, 100, 1.0),
    (115, 115, 1.0),
    (200, 200, 1.0),
    (10_100, 100, 0.5),
];

/// (name, rasterizer, hash). Recorded on Nov 12, 2026 from WARP and Mesa lavapipe (the versions
/// `cargo xtask fetch-tools` pins).
const GOLDENS: [(usize, Rasterizer, u64); 12] = [
    (1, Rasterizer::Warp, 0x5ebf27da04341e2b),
    (50, Rasterizer::Warp, 0xb1595691c347c66c),
    (100, Rasterizer::Warp, 0x8c7417190dda2468),
    (115, Rasterizer::Warp, 0xa52b67546e98d1fc),
    (200, Rasterizer::Warp, 0x98cedbf885ee6f3a),
    (10_100, Rasterizer::Warp, 0x99f900a8e3a1a72d),
    (1, Rasterizer::Lavapipe, 0xed6cff81e4fe36ae),
    (50, Rasterizer::Lavapipe, 0xc46c430e4b4868ba),
    (100, Rasterizer::Lavapipe, 0xf38c87ce317dcd3b),
    (115, Rasterizer::Lavapipe, 0xb14cfce38a9a4db2),
    (200, Rasterizer::Lavapipe, 0x0a54ec514343e0dc),
    (10_100, Rasterizer::Lavapipe, 0xeda0d1bd51196a9c),
];

fn draw(gpu: &Gpu, steps: usize, alpha: f64) -> Target {
    let mut c = Characters::new();
    for _ in 0..steps {
        c.step();
    }
    let mut renderer = Renderer::with_samples(gpu, 4).unwrap();
    renderer.set_hdr(gpu, false).unwrap();
    characters::load(gpu, &mut renderer).unwrap();
    let target = Target::new(gpu, (VIEW.0 as u32, VIEW.1 as u32));
    let frame = c.scene().frame(alpha, VIEW);
    renderer.render(gpu, &frame, VIEW, &target, characters::SKY);
    target
}

/// What every rasterizer must agree on: the coat's brown around the villager's x, the turkey's
/// feathers at its place, and the sky above.
fn check(steps: usize, rgba: &[u8]) -> Result<(), String> {
    let width = VIEW.0 as usize;
    let pixel = |x: usize, y: usize| {
        let i = (y * width + x) * 4;
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    };
    let count = |x0: usize, x1: usize, y0: usize, y1: usize, test: &dyn Fn([u8; 3]) -> bool| {
        (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .filter(|&(x, y)| test(pixel(x, y)))
            .count()
    };
    let near = |c: [u8; 3], want: [u8; 3]| c.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 12);
    let coat = count(0, width, 90, 130, &|c| near(c, [78, 58, 44]));
    if coat < 100 {
        return Err(format!("step {steps}: {coat} coat pixels"));
    }
    let (tx, ty) = (TURKEY_AT.0 as usize, TURKEY_AT.1 as usize);
    let feathers = count(tx - 24, tx + 24, ty - 40, ty, &|c| near(c, [112, 72, 46]));
    if feathers < 60 {
        return Err(format!("step {steps}: {feathers} turkey body pixels"));
    }
    if pixel(4, 4) != pixel(316, 4) {
        return Err(format!("step {steps}: the sky isn't even"));
    }
    Ok(())
}

#[test]
fn the_characters_match_their_goldens_on_warp_and_lavapipe() {
    // Every shot is checked before failing, so one run names every new hash.
    let mut failures = Vec::new();
    for r in [Rasterizer::Warp, Rasterizer::Lavapipe] {
        let gpu = gpu(r).unwrap();
        for (name, steps, alpha) in SHOTS {
            let target = draw(&gpu, steps, alpha);
            let rgba = block_on(read_rgba(&gpu, &target)).unwrap();
            let test = format!("characters-{name}");
            if let Err(e) = check(steps, &rgba) {
                let written = check_pixels(&test, r, target.size, &rgba, &[]).unwrap_err();
                panic!("{r:?}: {e} ({written})");
            }
            let goldens: Vec<(Rasterizer, u64)> = GOLDENS
                .iter()
                .filter(|g| g.0 == name)
                .map(|g| (g.1, g.2))
                .collect();
            if let Err(e) = check_pixels(&test, r, target.size, &rgba, &goldens) {
                failures.push(e);
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{}",
        failures.join(
            "
"
        )
    );
}
