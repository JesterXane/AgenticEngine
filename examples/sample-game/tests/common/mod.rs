//! The scripted playthrough shared by the replay test and the drawn-game tests: run right, jump
//! on a beat, pause and resume. It collects sparks, takes a hit with its hit-stop, and wins.

#![allow(dead_code)]

use engine_platform::input::{InputEvent, InputFrame, Key};
use engine_testkit::input::run_script;
use sample_game::{Action, Sim};

pub const STEPS: u32 = 480;

/// The bot's key events for each step.
pub fn script() -> Vec<Vec<InputEvent>> {
    let down = |key| InputEvent::KeyDown { key, repeat: false };
    let up = |key| InputEvent::KeyUp { key };
    (0..STEPS)
        .map(|step| {
            let mut events = Vec::new();
            if step == 10 {
                events.push(down(Key::ArrowRight));
            }
            if step % 45 == 20 {
                events.push(down(Key::Space));
            }
            if step % 45 == 30 {
                events.push(up(Key::Space));
            }
            if step == 100 || step == 130 {
                events.push(down(Key::Escape));
            }
            if step == 101 || step == 131 {
                events.push(up(Key::Escape));
            }
            events
        })
        .collect()
}

pub fn frames() -> Vec<InputFrame<Action>> {
    let script = script();
    let steps: Vec<&[InputEvent]> = script.iter().map(Vec::as_slice).collect();
    run_script(&mut Sim::bindings(), &steps)
}

/// A sim after the playthrough's first `steps` steps.
pub fn sim_at(steps: usize) -> Sim {
    let mut sim = Sim::new();
    for frame in &frames()[..steps] {
        sim.step(frame);
    }
    sim
}

/// The steps the drawn goldens show: the start, mid-jump, a spark pickup, paused, the
/// hit-stop (blinking) and the win banner.
pub const CHECKPOINTS: [usize; 6] = [1, 30, 57, 115, 180, 415];

/// Draws the playthrough at `steps` (and `alpha`) the way the host does, 4x MSAA at 320x180,
/// but in 8-bit: the goldens were recorded before HDR (`DECISIONS.md`, "Layer groups and HDR").
pub fn draw(gpu: &engine_render::gpu::Gpu, steps: usize, alpha: f64) -> engine_render::gpu::Target {
    use engine_render::gpu::Target;
    use engine_render::renderer::Renderer;
    use sample_game::VIEW;
    let sim = sim_at(steps);
    let mut renderer = Renderer::with_samples(gpu, 4).unwrap();
    renderer.set_hdr(gpu, false).unwrap();
    sample_game::draw::load(gpu, &mut renderer).unwrap();
    let target = Target::new(gpu, (VIEW.0 as u32, VIEW.1 as u32));
    let frame = sim.state.render.scene.frame(alpha, VIEW);
    renderer.render(gpu, &frame, VIEW, &target, sample_game::draw::CLEAR);
    target
}

/// What every rasterizer must agree on: the sky in a corner, the HUD's white text, the player
/// where it's drawn, and the banner when one shows.
pub fn check_drawn(steps: usize, rgba: &[u8]) -> Result<(), String> {
    let width = sample_game::VIEW.0 as usize;
    let pixel = |x: usize, y: usize| {
        let i = (y * width + x) * 4;
        [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
    };
    let count = |x0: usize, y0: usize, x1: usize, y1: usize, test: &dyn Fn([u8; 4]) -> bool| {
        (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .filter(|&(x, y)| test(pixel(x, y)))
            .count()
    };
    // Small text's thin strokes rarely reach full white; nothing else in the scene is this light.
    let white = |p: [u8; 4]| p[..3].iter().all(|&c| c > 200);
    if count(0, 0, 90, 20, &white) < 10 {
        return Err(format!("step {steps}: no score text"));
    }
    if count(230, 0, 320, 20, &white) < 10 {
        return Err(format!("step {steps}: no lives text"));
    }
    let player = |p: [u8; 4]| p[0] > 230 && (120..=180).contains(&p[1]) && p[2] < 90;
    let blinking_off = steps == 180 && !sim_at(steps).state.render.player_visible();
    if !blinking_off && count(0, 0, 320, 180, &player) < 20 {
        return Err(format!("step {steps}: no player"));
    }
    let banner = matches!(steps, 115 | 415);
    let middle = count(100, 70, 220, 110, &white);
    if banner && middle < 40 {
        return Err(format!("step {steps}: no banner ({middle} white pixels)"));
    }
    Ok(())
}
