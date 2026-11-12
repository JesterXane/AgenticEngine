//! The kitchen's GI sub-question (`DECISIONS.md`, "M4's sorting prototype, decided", point 3;
//! `docs/design/g-depth-animation.md`, M4-Q14): the prototype's kitchen drawn through the engine's
//! renderer with GI two ways, for the owner to judge side by side.
//!
//! - **Plain 2D** (`GiHeights::Flat`): every occluder blocks light at every height, so counters
//!   cast shadows across the floor like walls in the screen plane.
//! - **Height-aware** (`GiHeights::March`): occluders have heights (counters 30, cooks 50, the back
//!   wall 120, the bench 15), and light from a lamp hung at 70 passes over what stands lower.
//!
//! Screen y in a three-quarter view mixes floor depth and height, which the top-down height model
//! doesn't separate; this render is how that shows. Lit by a lamp above the island and a low
//! hearth at the back left; painter's order as the prototype's A with sort roots.
//!
//! `cargo run -p sort-prototype --bin kitchen-gi --release` writes `kitchen-gi-flat.png` and
//! `kitchen-gi-march.png` to `target/sort-prototype/`.

use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::gi::{Gi, GiDomain, GiHeights, GiNode, GiPreset, GiSky, Occlusion};
use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::groups::LayerGroup;
use engine_render::image::Image;
use engine_render::light::{Light, LightRange, PointLight};
use engine_render::renderer::Renderer;
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::transform::Transform;
use engine_render::wgpu;
use std::future::Future;

mod art;
use art::{Atlas, Kinds, art};

const SIZE: (u32, u32) = (640, 360);
const FLOOR: TextureId = TextureId(99);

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

fn texture(kind: usize) -> TextureId {
    TextureId(100 + kind as u32)
}

/// One kitchen item: its art, top-left, painter's key (smaller draws later: nearer) and its GI
/// height (none: it neither blocks nor bounces).
struct Item {
    kind: usize,
    at: (f64, f64),
    key: f64,
    height: Option<f32>,
}

/// The prototype's kitchen layout (`main.rs`, `kitchen` with sort roots): keys are the floor rows
/// of the items' feet, nearer rows larger.
fn items(k: &Kinds, atlas: &Atlas) -> Vec<Item> {
    let h = |kind: usize| atlas.rects[kind].3 as f64;
    let mut v = Vec::new();
    let stand = |kind: usize, x: f64, foot: f64, height: Option<f32>, v: &mut Vec<Item>| {
        v.push(Item {
            kind,
            at: (x, foot - h(kind)),
            key: foot,
            height,
        })
    };
    v.push(Item {
        kind: k.shelf,
        at: (0.0, 0.0),
        key: 60.0,
        height: Some(120.0),
    });
    stand(k.figures[0], 100.0, 76.0, Some(50.0), &mut v);
    for x in [40.0, 300.0] {
        v.push(Item {
            kind: k.counter,
            at: (x, 60.0),
            key: 100.0,
            height: Some(30.0),
        });
    }
    for (i, x) in [220.0, 300.0, 430.0].into_iter().enumerate() {
        stand(k.figures[i % 3], x, 200.0, Some(50.0), &mut v);
    }
    for x in [200.0, 392.0] {
        v.push(Item {
            kind: k.counter,
            at: (x, 190.0),
            key: 230.0,
            height: Some(30.0),
        });
    }
    for x in [240.0, 330.0, 470.0] {
        v.push(Item {
            kind: k.pot,
            at: (x, 190.0),
            key: 230.1,
            height: None,
        });
        v.push(Item {
            kind: k.steam,
            at: (x - 4.0, 154.0),
            key: 230.2,
            height: None,
        });
    }
    stand(k.figures[1], 572.0, 235.0, Some(50.0), &mut v);
    stand(k.figures[2], 260.0, 290.0, Some(50.0), &mut v);
    stand(k.figures[0], 400.0, 290.0, Some(50.0), &mut v);
    stand(k.figures[1], 470.0, 300.0, Some(50.0), &mut v);
    stand(k.figures[0], 60.0, 310.0, Some(50.0), &mut v);
    v.push(Item {
        kind: k.bench,
        at: (40.0, 270.0),
        key: 311.0,
        height: Some(15.0),
    });
    stand(k.figures[2], 140.0, 322.0, Some(50.0), &mut v);
    stand(k.figures[1], 172.0, 318.0, Some(50.0), &mut v);
    v.sort_by(|a, b| a.key.total_cmp(&b.key));
    v
}

fn scene(items: &[Item], atlas: &Atlas) -> Scene {
    let mut scene = Scene::default();
    scene.teleport_view(View::new((SIZE.0 as f64 / 2.0, SIZE.1 as f64 / 2.0), 1.0));
    let ambient = Color::linear(0.04, 0.04, 0.05, 1.0);
    scene
        .set_lighting(vec![LightRange::new(-10..=10, ambient)])
        .unwrap();
    let sprite = |texture, size: (f64, f64), tint| Sprite {
        texture,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: size.0,
            height: size.1,
        },
        size,
        anchor: (0.0, 0.0),
        tint,
    };
    let floor_tint = Color::srgb8(150, 128, 100, 255);
    let floor = scene.add(
        Pass::World,
        None,
        -1,
        Visual::Sprite(sprite(FLOOR, (640.0, 300.0), floor_tint)),
        Transform::at(0.0, 60.0),
    );
    scene.set_gi(floor, Some(GiNode::none())).unwrap();
    for item in items {
        let (_, _, w, h) = atlas.rects[item.kind];
        let node = scene.add(
            Pass::World,
            None,
            0,
            Visual::Sprite(sprite(
                texture(item.kind),
                (w as f64, h as f64),
                Color::WHITE,
            )),
            Transform::at(item.at.0, item.at.1),
        );
        let gi = match item.height {
            Some(height) => GiNode::occluder(Occlusion::Binary { threshold: 0.5 }).height(height),
            None => GiNode::none(),
        };
        scene.set_gi(node, Some(gi)).unwrap();
    }
    let mut lamp = PointLight::new(Color::linear(5.0, 4.2, 3.2, 1.0), 420.0, 4.0);
    lamp.height = 70.0;
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Light(Light::Point(lamp)),
        Transform::at(390.0, 175.0),
    );
    let mut hearth = PointLight::new(Color::linear(4.0, 1.8, 0.6, 1.0), 260.0, 6.0);
    hearth.height = 12.0;
    scene.add(
        Pass::World,
        None,
        0,
        Visual::Light(Light::Point(hearth)),
        Transform::at(270.0, 110.0),
    );
    scene
}

fn gi(heights: GiHeights) -> Gi {
    Gi {
        preset: GiPreset::High,
        domains: vec![GiDomain::group(0..=0).heights(heights)],
        bounce: 0.5,
        rim: engine_render::gi::GI_RIM,
        disc_budget: 0,
        elevation: engine_render::gi::GI_ELEVATION,
        height_scale: engine_render::gi::GI_HEIGHT_SCALE,
        sky: GiSky::Ambient,
    }
}

fn run() -> Result<(), String> {
    let gpu = device()?;
    let mut atlas = Atlas::new();
    let kinds = art(&mut atlas);
    let items = items(&kinds, &atlas);
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/sort-prototype");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    for (name, heights) in [("flat", GiHeights::Flat), ("march", GiHeights::March)] {
        let mut renderer = Renderer::with_samples(&gpu, 4)?;
        let mut builder = AtlasBuilder::default();
        builder.add(FLOOR, Image::new((640, 300), vec![255; 640 * 300 * 4])?);
        for (kind, rgba) in atlas.straight.iter().enumerate() {
            let (_, _, w, h) = atlas.rects[kind];
            builder.add(texture(kind), Image::new((w, h), rgba.clone())?);
        }
        renderer.load_atlas(&gpu, &builder)?;
        renderer.set_groups(vec![LayerGroup::new(-10..=10)])?;
        renderer.set_gi(Some(gi(heights)))?;
        let scene = scene(&items, &atlas);
        let target = Target::new(&gpu, SIZE);
        let viewport = (SIZE.0 as f64, SIZE.1 as f64);
        // A few frames, so the bounce settles.
        for _ in 0..8 {
            let frame = scene.frame(1.0, viewport);
            renderer.render(&gpu, &frame, viewport, &target, Color::BLACK);
        }
        let rgba = block_on(read_rgba(&gpu, &target))?;
        let path = dir.join(format!("kitchen-gi-{name}.png"));
        std::fs::write(&path, Image::new(SIZE, rgba)?.encode_png()?).map_err(|e| e.to_string())?;
        println!("wrote {}", path.display());
    }
    Ok(())
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("FAILED: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
