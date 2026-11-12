//! Compute particles on this machine's GPU (`DECISIONS.md`, "3c step 8, compute particles on
//! native"): `cargo run -p juice --bin juice-sim --release [<folder>]` steps a scene at 60 frames
//! a second with one renderer, as a game would, beside the CPU reference
//! ([`engine_render::simulation::Simulator`]) stepped with the same times and node transforms.
//! At the checked frames it prints how many of the CPU's particles the GPU drew there (a lit
//! pixel at each one's centre) and how many lit pixels lie off them, for a world-space fountain
//! whose node sways (gravity, drag and a vortex); then it renders a swarm of 100,000 (an
//! attractor and turbulence) and times its frames.

// Built for wasm only so the check can lint every target; its native helpers go unused there.
#![cfg_attr(target_arch = "wasm32", allow(unused))]

use engine_render::color::Color;
use engine_render::finish::Finish;
use engine_render::gi::{
    GI_DISC_BUDGET, GI_ELEVATION, GI_HEIGHT_SCALE, GI_RIM, Gi, GiDomain, GiPreset, GiSky,
};
use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::groups::LayerGroup;
use engine_render::image::Image;
use engine_render::particles::Emitter;
use engine_render::renderer::Renderer;
use engine_render::scene::{Pass, Scene, View, Visual};
use engine_render::simulation::{Field, Simulation, Simulator, Surroundings};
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

const VIEW: (f64, f64) = (480.0, 270.0);
const SCALE: f64 = 2.0;
const LIT: u8 = 4;
/// The frames checked, of 60 a second from 0.
const CHECKED: [usize; 3] = [90, 150, 210];

/// The fountain: 400 a second up from a swaying node, falling, slowed, swirled; in world space.
fn fountain() -> Emitter {
    Emitter {
        velocity: (0.0, -160.0),
        spread: 0.35,
        speed_spread: 0.3,
        gravity: (0.0, 120.0),
        drag: 0.3,
        size: (4.0, 2.0),
        color: (
            Color::linear(0.6, 0.9, 1.0, 1.0),
            Color::linear(0.2, 0.4, 1.0, 1.0),
        ),
        glow: true,
        simulate: Some(Simulation {
            world_space: true,
            fields: [
                Some(Field::Vortex {
                    at: (240.0, 120.0),
                    strength: 80.0,
                    radius: 120.0,
                }),
                None,
                None,
                None,
            ],
            ..Simulation::new(2000)
        }),
        ..Emitter::new(0x5eed_0008, 400.0, 2.5)
    }
}

/// The fountain's node at time `t`: swaying left and right about the bottom middle.
fn fountain_at(t: f64) -> Transform {
    Transform::at(240.0 + 120.0 * engine_core::math::sin(1.3 * t), 250.0)
}

/// The swarm: 100,000 small dots, 40,000 born a second over most of the view, pulled to the middle and
/// stirred by turbulence.
fn swarm() -> Emitter {
    Emitter {
        spawn: engine_render::particles::Spawn::Box {
            size: (300.0, 170.0),
        },
        size: (1.5, 1.0),
        // Born moving every way, so the birth box's edges blur at once.
        velocity: (50.0, 0.0),
        spread: std::f64::consts::PI,
        speed_spread: 1.0,
        color: (
            Color::linear(0.6, 0.3, 0.12, 1.0),
            Color::linear(0.3, 0.1, 0.5, 1.0),
        ),
        glow: true,
        simulate: Some(Simulation {
            fields: [
                Some(Field::Attractor {
                    at: (0.0, 0.0),
                    strength: 160.0,
                    radius: 400.0,
                }),
                None,
                None,
                None,
            ],
            turbulence: (120.0, 40.0),
            ..Simulation::new(100_000)
        }),
        ..Emitter::new(0x5eed_0009, 40_000.0, 2.5)
    }
}

/// The slab rain falls on: a mesh, its size, and its place (tilted).
const SLAB: engine_render::scene::MeshId = engine_render::scene::MeshId(1);
const SLAB_SIZE: (f64, f64) = (260.0, 24.0);

fn slab() -> engine_render::shapes::Shape {
    use engine_render::shapes::{Paint, Part, Path, Shape};
    Shape {
        parts: vec![Part::fill(
            Path::rect(
                (-SLAB_SIZE.0 / 2.0) as f32,
                (-SLAB_SIZE.1 / 2.0) as f32,
                SLAB_SIZE.0 as f32,
                SLAB_SIZE.1 as f32,
            ),
            Paint::Solid(Color::WHITE),
        )],
        pen: None,
    }
}

fn slab_at() -> Transform {
    Transform {
        rotation: 0.3,
        ..Transform::at(240.0, 170.0)
    }
}

/// Rain: 300 a second falling from a line, in world space, bouncing off the scene with
/// `collide` (else falling through).
fn rain(collide: bool) -> Emitter {
    Emitter {
        spawn: engine_render::particles::Spawn::Line { length: 220.0 },
        velocity: (0.0, 40.0),
        speed_spread: 0.3,
        gravity: (0.0, 220.0),
        size: (3.0, 3.0),
        color: (
            Color::linear(0.7, 0.85, 1.0, 1.0),
            Color::linear(0.7, 0.85, 1.0, 1.0),
        ),
        glow: true,
        simulate: Some(Simulation {
            world_space: true,
            collide: collide.then_some(engine_render::simulation::SceneCollide {
                radius: 2.0,
                restitution: 0.3,
                friction: 0.2,
            }),
            ..Simulation::new(3000)
        }),
        ..Emitter::new(0x5eed_000a, 300.0, 3.0)
    }
}

fn untoned(scene: &mut Scene) {
    scene
        .teleport_finish(Finish {
            tone_map: false,
            dither: false,
            ..Finish::DEFAULT
        })
        .expect("a valid finish");
    scene.teleport_view(View::new((VIEW.0 / 2.0, VIEW.1 / 2.0), 1.0));
}

fn run() -> Result<(), String> {
    let folder = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "target/juice-sim".into());
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let gpu = device()?;
    let caps = gpu.capabilities();
    println!(
        "rendering on {} (compute: {})",
        gpu.adapter.get_info().name,
        caps.compute
    );
    if !caps.compute {
        return Err("this device has no compute: emitters draw in closed form".into());
    }
    let size = ((VIEW.0 * SCALE) as u32, (VIEW.1 * SCALE) as u32);
    let (w, h) = (size.0 as usize, size.1 as usize);
    let target = Target::new(&gpu, size);
    let lit = |rgba: &[u8], x: usize, y: usize| {
        let i = 4 * (y * w + x);
        rgba[i..i + 3].iter().any(|&c| c >= LIT)
    };

    // The fountain, against the CPU.
    let mut renderer = Renderer::with_samples(&gpu, 4)?;
    let mut scene = Scene::new();
    untoned(&mut scene);
    let e = fountain();
    let sim = e.simulate.unwrap();
    let node = scene.add(Pass::World, None, 0, Visual::Particles(e), fountain_at(0.0));
    let mut cpu = Simulator::new();
    let around = Surroundings {
        wind: (1.0, 0.0),
        distance: None,
    };
    for k in 0..=*CHECKED.last().unwrap() {
        let t = k as f64 / 60.0;
        scene.begin_step();
        scene.set_time(t);
        scene.set_transform(node, fountain_at(t));
        let frame = scene.frame(1.0, VIEW);
        renderer.render(&gpu, &frame, VIEW, &target, Color::BLACK);
        cpu.step(&e, &sim, &around, fountain_at(t).matrix(), t);
        if !CHECKED.contains(&k) {
            continue;
        }
        let rgba = block_on(read_rgba(&gpu, &target))?;
        let centres: Vec<(f64, f64, f64, f32)> = cpu
            .particles()
            .map(|p| {
                let (size, color) = p.look(&e);
                let bright = color.r.max(color.g).max(color.b);
                (
                    p.position.0 * SCALE,
                    p.position.1 * SCALE,
                    size * SCALE / 2.0,
                    bright,
                )
            })
            .collect();
        let inside = |x: f64, y: f64| x >= 0.0 && y >= 0.0 && x < w as f64 && y < h as f64;
        let checked: Vec<_> = centres
            .iter()
            .filter(|c| inside(c.0, c.1) && c.2 >= 1.0)
            .collect();
        let drawn = checked
            .iter()
            .filter(|c| lit(&rgba, c.0 as usize, c.1 as usize))
            .count();
        let mut stray = 0;
        for y in 0..h {
            for x in 0..w {
                let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                let near = centres.iter().any(|c| {
                    let (dx, dy) = (px - c.0, py - c.1);
                    dx * dx + dy * dy <= (c.2 + 1.5) * (c.2 + 1.5)
                });
                if lit(&rgba, x, y) && !near {
                    stray += 1;
                }
            }
        }
        let path = format!("{folder}/fountain-{k}.png");
        std::fs::write(&path, Image::new(size, rgba)?.encode_png()?).map_err(|e| e.to_string())?;
        println!(
            "{path}: {} live on the CPU, {drawn} of {} drawn, {stray} stray pixels",
            centres.len(),
            checked.len()
        );
    }

    // Collision with the scene (step 8c): rain onto a tilted slab GI knows as an occluder, with
    // collision and without, counting the rain's lit pixels inside and under the slab on the last
    // frame (the rain drawn on its own, after the frame that stepped it).
    for collide in [false, true] {
        let mut renderer = Renderer::with_samples(&gpu, 4)?;
        renderer.add_shape(&gpu, SLAB, slab())?;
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
        let mut scene = Scene::new();
        untoned(&mut scene);
        let mesh = Visual::Mesh {
            mesh: SLAB,
            tint: Color::linear(0.05, 0.05, 0.05, 1.0),
        };
        scene.add(Pass::World, None, 0, mesh, slab_at());
        let e = rain(collide);
        let node = scene.add(
            Pass::World,
            None,
            0,
            Visual::Particles(e),
            Transform::at(240.0, 20.0),
        );
        let last = 240;
        for k in 0..=last {
            scene.begin_step();
            scene.set_time(k as f64 / 60.0);
            let frame = scene.frame(1.0, VIEW);
            renderer.render(&gpu, &frame, VIEW, &target, Color::BLACK);
        }
        let mut alone = scene.frame(1.0, VIEW);
        alone.world.items.retain(|i| i.node == node);
        renderer.render(&gpu, &alone, VIEW, &target, Color::BLACK);
        let rgba = block_on(read_rgba(&gpu, &target))?;
        // Each pixel's place in the slab's own space: inside is |x| < half its length and |y| < half
        // its thickness, under is past its far face.
        let at = slab_at();
        let (c, s) = (
            engine_core::math::cos(at.rotation),
            engine_core::math::sin(at.rotation),
        );
        let local = |(x, y): (f64, f64)| {
            let (dx, dy) = (x - at.translation.0, y - at.translation.1);
            (c * dx + s * dy, -s * dx + c * dy)
        };
        let (mut inside, mut under) = (0, 0);
        for y in 0..h {
            for x in 0..w {
                if !lit(&rgba, x, y) {
                    continue;
                }
                let world = ((x as f64 + 0.5) / SCALE, (y as f64 + 0.5) / SCALE);
                let (sx, sy) = local(world);
                if sx.abs() < SLAB_SIZE.0 / 2.0 - 2.0 {
                    if sy.abs() < SLAB_SIZE.1 / 2.0 - 2.0 {
                        inside += 1;
                    } else if sy > SLAB_SIZE.1 / 2.0 + 2.0 {
                        under += 1;
                    }
                }
            }
        }
        let path = format!(
            "{folder}/rain-{}.png",
            if collide { "collide" } else { "free" }
        );
        std::fs::write(&path, Image::new(size, rgba)?.encode_png()?).map_err(|e| e.to_string())?;
        println!(
            "{path}: collision {}, {inside} lit pixels inside the slab, {under} under it",
            if collide { "on" } else { "off" }
        );
    }

    // Smears (`DECISIONS.md`, "3c step 5, ribbons, trails and smears"): three balls moving right at
    // 300 a second, one row each: plain, stretched by a 0.06 s smear, and an artist's streak
    // frame swapped in above 200 a second.
    {
        use engine_render::atlas::AtlasBuilder;
        use engine_render::scene::{Rect, Sprite, TextureId};
        use engine_render::smear::{Smear, SmearFrame};
        let art = |streak: bool| {
            let (w, h) = (32u32, 32u32);
            let mut rgba = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h {
                for x in 0..w {
                    let (dx, dy) = (x as f64 + 0.5 - 16.0, y as f64 + 0.5 - 16.0);
                    // A ball, or a streak: the same ball with a tail behind it that narrows
                    // and fades to nothing well inside the art's back edge.
                    let disc = |cx: f64, r: f64| {
                        let d = ((dx - cx) * (dx - cx) + dy * dy).sqrt();
                        (1.0 - (d - r).max(0.0) / 2.0).clamp(0.0, 1.0)
                    };
                    let a = if streak {
                        // Behind the ball's centre only: 0 at the tail's end, 1 at the centre.
                        let t = if dx <= 0.0 {
                            ((dx + 16.0) / 16.0).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let tail = (1.0 - (dy.abs() - 7.0 * t).max(0.0) / 2.0).clamp(0.0, 1.0)
                            * (3.0 * t).min(1.0);
                        disc(0.0, 7.0).max(tail)
                    } else {
                        disc(0.0, 7.0)
                    };
                    let v = (255.0 * a) as u8;
                    rgba.extend([v, (v as f64 * 0.8) as u8, (v as f64 * 0.4) as u8, v]);
                }
            }
            engine_render::image::Image::new((w, h), rgba).expect("an image")
        };
        let (ball, streak) = (TextureId(1), TextureId(2));
        let mut renderer = Renderer::with_samples(&gpu, 4)?;
        let mut atlas = AtlasBuilder::default();
        atlas.add(ball, art(false));
        atlas.add(streak, art(true));
        renderer.load_atlas(&gpu, &atlas)?;
        let source = Rect {
            x: 0.0,
            y: 0.0,
            width: 32.0,
            height: 32.0,
        };
        let sprite = Sprite {
            texture: ball,
            source,
            size: (24.0, 24.0),
            anchor: (0.5, 0.5),
            tint: Color::WHITE,
        };
        let smears = [
            None,
            Some(Smear::stretch(0.06)),
            Some(Smear {
                frames: vec![SmearFrame {
                    speed: 200.0,
                    texture: streak,
                    source,
                }],
                ..Smear::stretch(0.06)
            }),
        ];
        let mut scene = Scene::new();
        untoned(&mut scene);
        let at = |row: usize, t: f64| Transform::at(120.0 + 300.0 * t, 60.0 + 75.0 * row as f64);
        let nodes: Vec<_> = smears
            .iter()
            .enumerate()
            .map(|(row, smear)| {
                let n = scene.add(Pass::World, None, 0, Visual::Sprite(sprite), at(row, 0.0));
                scene.set_smear(n, smear.clone()).expect("a valid smear");
                n
            })
            .collect();
        for k in 1..=30 {
            let t = k as f64 / 60.0;
            scene.begin_step();
            scene.set_time(t);
            for (row, n) in nodes.iter().enumerate() {
                scene.set_transform(*n, at(row, t));
            }
        }
        renderer.render(&gpu, &scene.frame(1.0, VIEW), VIEW, &target, Color::BLACK);
        let rgba = block_on(read_rgba(&gpu, &target))?;
        let path = format!("{folder}/smears.png");
        std::fs::write(&path, Image::new(size, rgba)?.encode_png()?).map_err(|e| e.to_string())?;
        println!("{path}: plain, stretched (0.06 s) and the artist's frame, at 300 a second");
    }

    // The swarm: 100,000, timed.
    let mut renderer = Renderer::with_samples(&gpu, 4)?;
    let mut scene = Scene::new();
    untoned(&mut scene);
    let at = Transform::at(VIEW.0 / 2.0, VIEW.1 / 2.0);
    scene.add(Pass::World, None, 0, Visual::Particles(swarm()), at);
    let mut times = Vec::new();
    for k in 0..=240 {
        scene.begin_step();
        scene.set_time(k as f64 / 60.0);
        let frame = scene.frame(1.0, VIEW);
        let start = std::time::Instant::now();
        renderer.render(&gpu, &frame, VIEW, &target, Color::BLACK);
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        if k >= 180 {
            times.push(start.elapsed().as_secs_f64() * 1000.0);
        }
    }
    let rgba = block_on(read_rgba(&gpu, &target))?;
    let lit_pixels = (0..w * h).filter(|i| lit(&rgba, i % w, i / w)).count();
    times.sort_by(f64::total_cmp);
    let path = format!("{folder}/swarm.png");
    std::fs::write(&path, Image::new(size, rgba)?.encode_png()?).map_err(|e| e.to_string())?;
    println!(
        "{path}: 100,000 simulated, {lit_pixels} pixels lit, a frame {:.2} ms median (CPU wall \
         clock, render and wait, 60 frames)",
        times[times.len() / 2]
    );
    Ok(())
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("juice-sim: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
