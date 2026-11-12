//! The flicker prototype (`DECISIONS.md`, "3c step 6, fire lights"; research prototype 2):
//! `cargo run -p juice --bin juice-flicker --release [<folder>]` renders 1,000 moving glowing
//! particles feeding GI in front of a wall lit only by GI, under a slow camera pan (one device
//! pixel a frame), and measures how much the wall's light jumps from frame to frame.
//!
//! The renders are HDR output (linear `Rgba16Float`), so 8-bit steps don't count. Each wall point
//! is followed across frames (the pan moves it exactly one pixel left a frame), and its jump at a
//! frame is |Lₜ − (Lₜ₋₁ + Lₜ₊₁) / 2| / Lₜ: what a smooth change (the fire's real drift) doesn't
//! explain. Points near a particle in any of the three frames, or too dim to measure, are left
//! out. The bar: a median of at most 1% and a 99th percentile of at most 3%.

// Built for wasm only so the check can lint every target; its native helpers go unused there.
#![cfg_attr(target_arch = "wasm32", allow(unused))]

use engine_render::color::Color;
use engine_render::finish::Finish;
use engine_render::gi::{
    GI_DISC_BUDGET, GI_ELEVATION, GI_HEIGHT_SCALE, GI_RIM, Gi, GiDomain, GiNode, GiPreset, GiSky,
};
use engine_render::gpu::{Gpu, Target, read_pixels};
use engine_render::groups::LayerGroup;
use engine_render::hdr::Levels;
use engine_render::image::Image;
use engine_render::light::LightRange;
use engine_render::particles::{Emitter, Spawn, particle_at};
use engine_render::renderer::Renderer;
use engine_render::scene::{MeshId, Pass, Scene, View, Visual};
use engine_render::shapes::{Paint, Part, Path, Shape};
use engine_render::transform::Transform;
use engine_render::wgpu;
use std::future::Future;

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(value) = future.as_mut().poll(&mut context) {
            return value;
        }
        std::thread::yield_now();
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn device() -> Result<Gpu, String> {
    let mut last = String::from("no backends to try");
    for backends in engine_host::hdr_output::native_backends(cfg!(windows)) {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }));
        match adapter {
            Ok(adapter) => return block_on(Gpu::new(adapter)),
            Err(e) => last = format!("no GPU adapter on {backends:?}: {e}"),
        }
    }
    Err(last)
}

/// A native tool: the web build compiles it but it has no browser GPU to run on.
#[cfg(target_arch = "wasm32")]
fn device() -> Result<Gpu, String> {
    Err("a native tool; run it natively".into())
}

/// The view in world units.
const VIEW: (f64, f64) = (480.0, 270.0);
/// Device pixels per world unit.
const SCALE: f64 = 2.0;
/// Seconds a frame.
const STEP: f64 = 1.0 / 60.0;
/// Frames drawn first for GI to settle, not measured.
const SETTLE: usize = 30;
/// Frames measured.
const MEASURED: usize = 120;
/// Where the fire burns.
const FIRE: (f64, f64) = (240.0, 220.0);
/// Linear luminance below which a wall point is too dim to measure (the wall's own light, in
/// scRGB units, against the fire's at a few tenths).
const DIM: f64 = 0.02;
/// Device pixels around a particle's centre left out (its own glow drawn over the wall).
const CLEAR: f64 = 14.0;
/// The bars (`DECISIONS.md`, "3c step 6, fire lights").
const MEDIAN_BAR: f64 = 0.01;
const P99_BAR: f64 = 0.03;

const WALL: MeshId = MeshId(1);

/// The fire's emission into GI: enough to light the wall well, short of paper white where it's
/// brightest, so HDR output's highlight roll-off can't flatten (and hide) a flicker.
const GI_STRENGTH: f64 = 0.2;

/// 1,000 particles: a fire rising, swaying and fading, glowing into GI.
fn fire() -> Emitter {
    Emitter {
        spawn: Spawn::Box { size: (50.0, 6.0) },
        velocity: (0.0, -55.0),
        spread: 0.3,
        speed_spread: 0.4,
        gravity: (0.0, -25.0),
        drag: 0.5,
        wobble: (4.0, 1.5),
        size: (5.0, 1.5),
        color: (
            Color::linear(1.0, 0.55, 0.15, 1.0),
            Color::linear(0.4, 0.05, 0.0, 1.0),
        ),
        glow: true,
        gi: GI_STRENGTH,
        ..Emitter::new(0x5eed_f1e7, 1000.0, 1.0)
    }
}

/// The view's centre at frame `k`: panning right half a world unit (one device pixel) a frame.
fn centre(k: usize) -> (f64, f64) {
    (VIEW.0 / 2.0 + 0.5 * k as f64, VIEW.1 / 2.0)
}

fn time(k: usize) -> f64 {
    5.0 + k as f64 * STEP
}

fn scene(k: usize) -> Scene {
    let mut scene = Scene::new();
    scene
        .teleport_finish(Finish {
            tone_map: false,
            dither: false,
            ..Finish::DEFAULT
        })
        .expect("a valid finish");
    // Nearly dark: the wall's light is the fire's, through GI.
    scene
        .teleport_lighting(vec![LightRange::new(
            -50..=50,
            Color::linear(0.01, 0.01, 0.012, 1.0),
        )])
        .expect("a valid range");
    scene.teleport_view(View::new(centre(k), 1.0));
    scene.teleport_time(time(k));
    let wall = scene.add(
        Pass::World,
        None,
        -1,
        Visual::Mesh {
            mesh: WALL,
            tint: Color::WHITE,
        },
        Transform::IDENTITY,
    );
    // The wall takes GI's light but neither blocks nor gives any.
    scene.set_gi(wall, Some(GiNode::none())).expect("a GI node");
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Particles(fire()),
        Transform::at(FIRE.0, FIRE.1),
    );
    scene
}

/// An IEEE half's value.
fn half(bits: u16) -> f64 {
    let sign = if bits & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exponent = ((bits >> 10) & 0x1f) as i32;
    let fraction = (bits & 0x3ff) as f64;
    let magnitude = match exponent {
        0 => fraction / 1024.0 * engine_core::math::exp2(-14.0),
        31 => f64::INFINITY,
        e => (1.0 + fraction / 1024.0) * engine_core::math::exp2((e - 15) as f64),
    };
    sign * magnitude
}

fn run() -> Result<(), String> {
    let folder = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "target/juice-flicker".into());
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let gpu = device()?;
    println!("rendering on {}", gpu.adapter.get_info().name);
    let mut renderer = Renderer::with_samples(&gpu, 4)?;
    let wall = Shape {
        parts: vec![Part::fill(
            Path::rect(-200.0, -100.0, 1200.0, 500.0),
            Paint::Solid(Color::linear(0.6, 0.6, 0.6, 1.0)),
        )],
        pen: None,
    };
    renderer.add_shape(&gpu, WALL, wall)?;
    renderer.set_hdr_output(
        &gpu,
        Some(Levels {
            paper_white_nits: 80.0,
            peak_nits: 1000.0,
            unit_nits: 80.0,
        }),
    )?;
    renderer.set_groups(vec![LayerGroup::new(-50..=50)])?;
    renderer.set_gi(Some(Gi {
        preset: GiPreset::Auto,
        domains: vec![GiDomain::group(0..=0)],
        bounce: 1.0,
        rim: GI_RIM,
        disc_budget: GI_DISC_BUDGET,
        elevation: GI_ELEVATION,
        height_scale: GI_HEIGHT_SCALE,
        sky: GiSky::Ambient,
    }))?;
    let size = ((VIEW.0 * SCALE) as u32, (VIEW.1 * SCALE) as u32);
    let (w, h) = (size.0 as usize, size.1 as usize);
    let target = Target::with_format(&gpu, size, renderer.output_format());
    let emitter = fire();
    // Each measured frame's linear luminance, and where its particles are (device pixels).
    let mut frames: Vec<Vec<f64>> = Vec::new();
    let mut near: Vec<Vec<bool>> = Vec::new();
    for k in 0..SETTLE + MEASURED {
        let scene = scene(k);
        let frame = scene.frame(1.0, VIEW);
        renderer.render(&gpu, &frame, VIEW, &target, Color::BLACK);
        if k < SETTLE {
            continue;
        }
        let bytes = block_on(read_pixels(&gpu, &target))?;
        let luminance: Vec<f64> = bytes
            .as_chunks::<8>()
            .0
            .iter()
            .map(|p| {
                let c = |i: usize| half(u16::from_le_bytes([p[i], p[i + 1]]));
                0.2126 * c(0) + 0.7152 * c(2) + 0.0722 * c(4)
            })
            .collect();
        let mut mask = vec![false; w * h];
        let (cx, cy) = centre(k);
        for slot in 0..emitter.slots() {
            let Some(p) = particle_at(&emitter, slot, time(k)) else {
                continue;
            };
            let x = (FIRE.0 + p.position.0 - cx) * SCALE + w as f64 / 2.0;
            let y = (FIRE.1 + p.position.1 - cy) * SCALE + h as f64 / 2.0;
            let r = CLEAR + p.size * SCALE;
            let (x0, x1) = ((x - r).max(0.0) as usize, ((x + r) as usize).min(w - 1));
            let (y0, y1) = ((y - r).max(0.0) as usize, ((y + r) as usize).min(h - 1));
            for yy in y0..=y1 {
                for xx in x0..=x1 {
                    mask[yy * w + xx] = true;
                }
            }
        }
        if k == SETTLE || k == SETTLE + MEASURED - 1 {
            // An 8-bit look at the frame, for the eye: the linear light over the frame's brightest,
            // square-rooted, so nothing clips.
            let peak = luminance.iter().copied().fold(1e-9, f64::max);
            let rgba: Vec<u8> = luminance
                .iter()
                .flat_map(|&l| {
                    let v = ((l / peak).clamp(0.0, 1.0).sqrt() * 255.0) as u8;
                    [v, v, v, 255]
                })
                .collect();
            let path = format!("{folder}/flicker-{k}.png");
            std::fs::write(&path, Image::new(size, rgba)?.encode_png()?)
                .map_err(|e| e.to_string())?;
            println!("wrote {path}");
        }
        frames.push(luminance);
        near.push(mask);
    }
    // Follow each wall point: at measured frame m it is m pixels left of where it was at frame 0.
    let mut jumps = Vec::new();
    let mut lights = Vec::new();
    for m in 1..MEASURED - 1 {
        for y in 0..h {
            // The pan moves the wall one pixel left a frame: a point at x now was at x + 1 a
            // frame ago and will be at x − 1.
            for x in 1..w - 1 {
                let (before, now, after) = (y * w + x + 1, y * w + x, y * w + x - 1);
                if near[m - 1][before] || near[m][now] || near[m + 1][after] {
                    continue;
                }
                let (a, b, c) = (frames[m - 1][before], frames[m][now], frames[m + 1][after]);
                if b < DIM {
                    continue;
                }
                jumps.push((b - (a + c) / 2.0).abs() / b);
                lights.push(b);
            }
        }
    }
    if jumps.is_empty() {
        return Err("no wall point was lit enough to measure".into());
    }
    jumps.sort_by(f64::total_cmp);
    lights.sort_by(f64::total_cmp);
    let light = |q: f64| lights[((lights.len() - 1) as f64 * q) as usize];
    println!(
        "wall light measured (linear, 1 = paper white): {:.3} to {:.3}, median {:.3}",
        lights[0],
        lights[lights.len() - 1],
        light(0.5)
    );
    let at = |q: f64| jumps[((jumps.len() - 1) as f64 * q) as usize];
    let (median, p99, worst) = (at(0.5), at(0.99), *jumps.last().unwrap());
    let pass = median <= MEDIAN_BAR && p99 <= P99_BAR;
    println!(
        "{} samples: median {:.3}%, p99 {:.3}%, worst {:.3}% (bars {:.0}% and {:.0}%): {}",
        jumps.len(),
        median * 100.0,
        p99 * 100.0,
        worst * 100.0,
        MEDIAN_BAR * 100.0,
        P99_BAR * 100.0,
        if pass { "PASS" } else { "FAIL" }
    );
    Ok(())
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("juice-flicker: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
