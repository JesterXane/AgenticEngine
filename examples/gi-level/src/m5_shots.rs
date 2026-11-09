//! M5's demo renders, on this machine's GPU: `cargo run -p gi-level --bin gi-level-m5-shots --release
//! [<folder>]`. Three simple rooms, each showing one thing: light behind a wall, a large light entering
//! from off-screen, and a point light beside a small glowing shape.

// Built for wasm only so the check can lint every target; its native helpers go unused there.
#![cfg_attr(target_arch = "wasm32", allow(unused))]

use engine_render::color::Color;
use engine_render::finish::Finish;
use engine_render::gi::{GI_RIM, Gi, GiDomain, GiNode, GiPreset, GiSky};
use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::groups::LayerGroup;
use engine_render::image::Image;
use engine_render::light::{Light, LightRange, PointLight};
use engine_render::renderer::Renderer;
use engine_render::scene::{MeshId, Pass, Scene, View, Visual};
use engine_render::shapes::{Paint, Part, Path, Shape};
use engine_render::transform::Transform;
use engine_render::wgpu;
use std::future::Future;

const VIEWPORT: (f64, f64) = (960.0, 540.0);
const SIZE: (u32, u32) = (1920, 1080);

const BACK: MeshId = MeshId(1);
const ROOF: MeshId = MeshId(2);
const FLOOR: MeshId = MeshId(3);
const WALL: MeshId = MeshId(4);
const LAMP: MeshId = MeshId(5);
const SPECK: MeshId = MeshId(6);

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

/// A native tool: the web build compiles it (the check lints every target for wasm) but it has
/// no browser GPU to run on.
#[cfg(target_arch = "wasm32")]
fn device() -> Result<Gpu, String> {
    Err("a native tool; run it natively".into())
}

fn rect(x: f32, y: f32, w: f32, h: f32, shade: f32) -> Shape {
    let color = Color::linear(shade, shade, shade, 1.0);
    Shape {
        parts: vec![Part::fill(Path::rect(x, y, w, h), Paint::Solid(color))],
        pen: None,
    }
}

fn renderer(gpu: &Gpu) -> Result<Renderer, String> {
    let mut renderer = Renderer::with_samples(gpu, 4)?;
    let shapes = [
        (BACK, rect(-2000.0, -300.0, 4000.0, 600.0, 0.7)),
        (ROOF, rect(-2000.0, -600.0, 4000.0, 370.0, 0.05)),
        (FLOOR, rect(-2000.0, 230.0, 4000.0, 370.0, 0.05)),
        // Two GI texels thick at High.
        (WALL, rect(-1.0, -230.0, 2.0, 460.0, 0.05)),
        (
            LAMP,
            Shape {
                parts: vec![Part::fill(
                    Path::circle(0.0, 0.0, 14.0),
                    Paint::Solid(Color::linear(1.0, 0.9, 0.7, 1.0)),
                )],
                pen: None,
            },
        ),
        (SPECK, rect(-1.0, -1.0, 2.0, 2.0, 1.0)),
    ];
    for (id, shape) in shapes {
        renderer.add_shape(gpu, id, shape)?;
    }
    renderer.set_groups(vec![LayerGroup::new(-50..=50)])?;
    renderer.set_gi(Some(Gi {
        preset: GiPreset::High,
        domains: vec![GiDomain::group(0..=0)],
        bounce: 1.0,
        rim: GI_RIM,
        disc_budget: engine_render::gi::GI_DISC_BUDGET,
        elevation: engine_render::gi::GI_ELEVATION,
        height_scale: engine_render::gi::GI_HEIGHT_SCALE,
        sky: GiSky::Above,
    }))?;
    Ok(renderer)
}

/// The room: a lit back wall between a dark roof and floor.
fn room() -> Result<Scene, String> {
    let mut scene = Scene::default();
    scene.teleport_view(View {
        center: (0.0, 0.0),
        zoom: 1.0,
    });
    scene.teleport_finish(Finish {
        exposure: 0.0,
        tone_map: true,
        dither: true,
        grade: None,
        vignette: None,
    })?;
    // A black ambient, so everything here is lit only by GI: a layer with no range keeps its colour.
    scene.teleport_lighting(vec![LightRange::new(-50..=50, Color::BLACK)])?;
    let mesh = |mesh| Visual::Mesh {
        mesh,
        tint: Color::WHITE,
    };
    let back = scene.add(Pass::World, None, -10, mesh(BACK), Transform::IDENTITY);
    scene.set_gi(back, Some(GiNode::none()))?;
    scene.add(Pass::World, None, 0, mesh(ROOF), Transform::IDENTITY);
    scene.add(Pass::World, None, 0, mesh(FLOOR), Transform::IDENTITY);
    Ok(scene)
}

fn glowing(scene: &mut Scene, mesh: MeshId, at: (f64, f64), radiance: f32) -> Result<(), String> {
    let visual = Visual::Mesh {
        mesh,
        tint: Color::WHITE,
    };
    let node = scene.add(Pass::World, None, 5, visual, Transform::at(at.0, at.1));
    let glow = Color::linear(radiance, radiance * 0.86, radiance * 0.62, 1.0);
    scene.set_gi(node, Some(GiNode::emitter(glow)))?;
    scene.set_lit(node, 0.0);
    Ok(())
}

fn point(scene: &mut Scene, at: (f64, f64), brightness: f32, radius: f64, core: f64) {
    let color = Color::linear(brightness, brightness * 0.86, brightness * 0.62, 1.0);
    let light = Visual::Light(Light::Point(PointLight::new(color, radius, core)));
    scene.add(Pass::World, None, 5, light, Transform::at(at.0, at.1));
}

/// A bright lamp left of a thin wall: everything right of the wall should be dark.
fn leak() -> Result<Scene, String> {
    let mut scene = room()?;
    let visual = Visual::Mesh {
        mesh: WALL,
        tint: Color::WHITE,
    };
    scene.add(Pass::World, None, 0, visual, Transform::at(-400.0, 0.0));
    glowing(&mut scene, LAMP, (-440.0, 0.0), 60.0)?;
    Ok(scene)
}

/// A large point light at `x`, its radius wider than the 240-unit margin.
fn entry(x: f64) -> Result<Scene, String> {
    let mut scene = room()?;
    point(&mut scene, (x, 0.0), 8.0, 700.0, 90.0);
    Ok(scene)
}

/// A point light on the left, a small glowing shape on the right, a wall between so neither lights
/// the other's half.
fn small_lights() -> Result<Scene, String> {
    let mut scene = room()?;
    let visual = Visual::Mesh {
        mesh: WALL,
        tint: Color::WHITE,
    };
    scene.add(Pass::World, None, 0, visual, Transform::at(0.0, 0.0));
    point(&mut scene, (-240.0, 0.0), 2.0, 700.0, 12.0);
    glowing(&mut scene, SPECK, (240.0, 0.0), 120.0)?;
    Ok(scene)
}

fn shoot(gpu: &Gpu, folder: &str, name: &str, scene: Result<Scene, String>) -> Result<(), String> {
    let scene = scene?;
    let target = Target::new(gpu, SIZE);
    let mut renderer = renderer(gpu)?;
    let frame = scene.frame(1.0, VIEWPORT);
    for _ in 0..12 {
        renderer.render(gpu, &frame, VIEWPORT, &target, Color::BLACK);
        block_on(read_rgba(gpu, &target))?;
    }
    let rgba = block_on(read_rgba(gpu, &target))?;
    let path = format!("{folder}/{name}.png");
    std::fs::write(&path, Image::new(SIZE, rgba)?.encode_png()?).map_err(|e| e.to_string())?;
    println!("wrote {path}");
    Ok(())
}

fn run() -> Result<(), String> {
    let folder = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "target/gi-m5".into());
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let gpu = device()?;
    println!("rendering on {}", gpu.adapter.get_info().name);
    shoot(&gpu, &folder, "leak", leak())?;
    // The domain's left edge is 240 units left of the view's, at -720.
    for x in [-730.0, -712.0, -660.0, -600.0] {
        shoot(&gpu, &folder, &format!("entry{}", -x as i32), entry(x))?;
    }
    shoot(&gpu, &folder, "small-lights", small_lights())?;
    Ok(())
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("gi-level-m5-shots: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
