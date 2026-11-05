//! Real renders and timings for 3b-GI M7's directional light on mapped art, on this machine's GPU:
//! `cargo run -p gi-level --bin gi-level-m7-shots --release -- <folder>` writes one image per
//! elevation (plain, normal and six-way spheres under a warm and a teal lamp), then prints what
//! a screenful of mapped art costs against plain art.

use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::gi::{GI_DISC_BUDGET, GI_RIM, Gi, GiDomain, GiNode, GiPreset, GiSky};
use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::groups::LayerGroup;
use engine_render::image::Image;
use engine_render::light::{Light, LightRange, PointLight};
use engine_render::renderer::Renderer;
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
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

const SIZE: (u32, u32) = (1280, 480);
const SIDE: u32 = 256;
const PLAIN: TextureId = TextureId(1);
const NORMAL: TextureId = TextureId(2);
const SIX: TextureId = TextureId(3);
const WALL: TextureId = TextureId(4);

fn normal_at(x: u32, y: u32) -> Option<[f64; 3]> {
    let half = SIDE as f64 / 2.0;
    let nx = (x as f64 + 0.5 - half) / half;
    let ny = -(y as f64 + 0.5 - half) / half;
    let r = nx * nx + ny * ny;
    (r < 1.0).then(|| [nx, ny, (1.0 - r).sqrt()])
}

fn disc() -> Result<Image, String> {
    let mut rgba = Vec::new();
    for y in 0..SIDE {
        for x in 0..SIDE {
            let alpha = if normal_at(x, y).is_some() { 255 } else { 0 };
            rgba.extend([255, 255, 255, alpha]);
        }
    }
    Image::new((SIDE, SIDE), rgba)
}

fn normal_map() -> Result<Image, String> {
    let encode = |v: f64| ((v * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut rgba = Vec::new();
    for y in 0..SIDE {
        for x in 0..SIDE {
            let n = normal_at(x, y).unwrap_or([0.0, 0.0, 1.0]);
            rgba.extend([encode(n[0]), encode(n[1]), encode(n[2]), 255]);
        }
    }
    Image::new((SIDE, SIDE), rgba)
}

fn six_maps() -> Result<[Image; 2], String> {
    let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for y in 0..SIDE {
        for x in 0..SIDE {
            let n = normal_at(x, y).unwrap_or([0.0, 0.0, 1.0]);
            a.extend([byte(n[0]), byte(n[1]), byte(-n[2]), 255]);
            b.extend([byte(-n[0]), byte(-n[1]), byte(n[2]), 0]);
        }
    }
    Ok([Image::new((SIDE, SIDE), a)?, Image::new((SIDE, SIDE), b)?])
}

fn load(gpu: &Gpu, renderer: &mut Renderer) -> Result<(), String> {
    // Plain art on its own page, so it draws without reading GI's direction.
    let mut plain = AtlasBuilder::new(0);
    plain.add(PLAIN, disc()?);
    plain.add(WALL, Image::new((4, 4), vec![255; 64])?);
    renderer.load_atlas(gpu, &plain)?;
    let mut mapped = AtlasBuilder::new(0);
    mapped.add_normal(NORMAL, disc()?, normal_map()?, None)?;
    mapped.add_lit(SIX, disc()?, six_maps()?);
    renderer.load_atlas(gpu, &mapped)?;
    renderer.set_groups(vec![LayerGroup::new(-10..=10)])?;
    Ok(())
}

fn gi(preset: GiPreset, elevation: f32) -> Gi {
    Gi {
        preset,
        domains: vec![GiDomain::group(0..=0)],
        bounce: 1.0,
        rim: GI_RIM,
        disc_budget: GI_DISC_BUDGET,
        elevation,
        sky: GiSky::Ambient,
    }
}

fn sprite(texture: TextureId, size: (f64, f64), source: Rect) -> Visual {
    Visual::Sprite(Sprite {
        texture,
        source,
        size,
        anchor: (0.0, 0.0),
        tint: Color::WHITE,
    })
}

fn whole(side: f64) -> Rect {
    Rect {
        x: 0.0,
        y: 0.0,
        width: side,
        height: side,
    }
}

fn base(ambient: f32) -> Result<Scene, String> {
    let mut scene = Scene::default();
    scene.teleport_view(View {
        center: (0.0, 0.0),
        zoom: 1.0,
    });
    let dim = Color::linear(ambient, ambient, ambient, 1.0);
    scene.teleport_lighting(vec![LightRange::new(-10..=10, dim)])?;
    Ok(scene)
}

fn add_lamps(scene: &mut Scene, lamps: &[((f64, f64), [f32; 3])]) {
    for &((x, y), c) in lamps {
        let color = Color::linear(c[0], c[1], c[2], 1.0);
        let lamp = Visual::Light(Light::Point(PointLight::new(color, 1400.0, 90.0)));
        scene.add(Pass::World, None, 1, lamp, Transform::at(x, y));
    }
}

/// Plain, normal and six-way spheres in a row, under a warm lamp on the left and a teal on the right.
fn spheres() -> Result<Scene, String> {
    let mut scene = base(0.03)?;
    let side = SIDE as f64;
    for (texture, x) in [(NORMAL, -448.0), (PLAIN, -128.0), (SIX, 192.0)] {
        let art = sprite(texture, (side, side), whole(side));
        let node = scene.add(Pass::World, None, 0, art, Transform::at(x, -128.0));
        scene.set_gi(node, Some(GiNode::none()))?;
    }
    let wall = Visual::Sprite(Sprite {
        texture: WALL,
        source: whole(4.0),
        size: (1280.0, 480.0),
        anchor: (0.0, 0.0),
        tint: Color::linear(0.12, 0.12, 0.13, 1.0),
    });
    let node = scene.add(Pass::World, None, -1, wall, Transform::at(-640.0, -240.0));
    scene.set_gi(node, Some(GiNode::none()))?;
    add_lamps(
        &mut scene,
        &[
            ((-560.0, -60.0), [1.6, 0.95, 0.45]),
            ((560.0, -60.0), [0.3, 1.2, 1.35]),
        ],
    );
    Ok(scene)
}

/// A screenful of one kind of art, `count` layers deep, under one lamp.
fn screenful(texture: TextureId, size: (u32, u32), count: usize) -> Result<Scene, String> {
    let mut scene = base(0.1)?;
    let (w, h) = (size.0 as f64, size.1 as f64);
    let side = SIDE as f64;
    for _ in 0..count {
        // Stretched from the disc's middle, so every pixel draws.
        let source = Rect {
            x: side * 0.3,
            y: side * 0.3,
            width: side * 0.4,
            height: side * 0.4,
        };
        let art = sprite(texture, (w, h), source);
        let node = scene.add(Pass::World, None, 0, art, Transform::at(-w / 2.0, -h / 2.0));
        scene.set_gi(node, Some(GiNode::none()))?;
    }
    add_lamps(&mut scene, &[((200.0, -100.0), [1.0, 0.9, 0.8])]);
    Ok(scene)
}

/// The median milliseconds the group's sprites took.
fn cost(
    gpu: &Gpu,
    renderer: &mut Renderer,
    target: &Target,
    scene: &Scene,
    size: (u32, u32),
) -> f64 {
    let viewport = (size.0 as f64, size.1 as f64);
    let mut times = Vec::new();
    for _ in 0..40 {
        let frame = scene.frame(1.0, viewport);
        renderer.render(gpu, &frame, viewport, target, Color::BLACK);
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        for t in renderer.take_gpu_timings() {
            times.push(t.sprites_ms);
        }
    }
    let half = times.len() / 2;
    let settled = &mut times[half..];
    settled.sort_by(|a, b| a.total_cmp(b));
    settled.get(settled.len() / 2).copied().unwrap_or(0.0)
}

fn run() -> Result<(), String> {
    let folder = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "target/gi-level".into());
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let gpu = device()?;
    println!("rendering on {}", gpu.adapter.get_info().name);
    let target = Target::new(&gpu, SIZE);
    for elevation in [15.0f32, 30.0, 45.0, 60.0, 75.0] {
        let mut renderer = Renderer::with_samples(&gpu, 4)?;
        load(&gpu, &mut renderer)?;
        renderer.set_gi(Some(gi(GiPreset::High, elevation)))?;
        let scene = spheres()?;
        let viewport = (SIZE.0 as f64, SIZE.1 as f64);
        for _ in 0..12 {
            let frame = scene.frame(1.0, viewport);
            renderer.render(&gpu, &frame, viewport, &target, Color::BLACK);
            block_on(read_rgba(&gpu, &target))?;
        }
        let rgba = block_on(read_rgba(&gpu, &target))?;
        let path = format!("{folder}/elevation-{elevation:.0}.png");
        std::fs::write(&path, Image::new(SIZE, rgba)?.encode_png()?).map_err(|e| e.to_string())?;
        println!("wrote {path}");
    }
    // A screenful at Medium 1080p, alternating, so heat affects both alike.
    let size = (1920, 1080);
    let target = Target::new(&gpu, size);
    let mut renderer = Renderer::with_samples(&gpu, 1)?;
    load(&gpu, &mut renderer)?;
    renderer.set_gi(Some(gi(GiPreset::Medium, 30.0)))?;
    for layers in [1, 3] {
        let plain = screenful(PLAIN, size, layers)?;
        let normal = screenful(NORMAL, size, layers)?;
        let six = screenful(SIX, size, layers)?;
        for round in 0..3 {
            let p = cost(&gpu, &mut renderer, &target, &plain, size);
            let n = cost(&gpu, &mut renderer, &target, &normal, size);
            let s = cost(&gpu, &mut renderer, &target, &six, size);
            println!(
                "{layers} screenful(s), round {round}: plain {p:.2} ms, normal {n:.2}, six-way {s:.2}"
            );
        }
    }
    Ok(())
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}
