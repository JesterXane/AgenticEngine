//! 3b-D's near part (track G M4; `DECISIONS.md`, "3b-D's near part: its demo document") shown on
//! two scenes, each feature off and on, drawn on this machine's GPU and on WARP:
//!
//! - **The kitchen,** a three-quarter room: cooks behind and in front of counters, pots on the
//!   island, a bench running into the room, lit by a lamp and a hearth with height-aware GI.
//!   1. Tree order (the level's list, no sorting).
//!   2. Sorted along the floor (`Scene::set_sorting`, axis (0, −1)): the pots sink into the island
//!      (keyed by their own feet, behind its base) and the bench covers the cook beside it.
//!   3. Sorted with each counter and its pots one sort root (`Scene::set_sort_root`): the pots sit
//!      on the island; the bench is still wrong.
//!   4. As 3, plus the depth pass (`LayerGroup::depth_pass`, `Scene::set_opaque`): counter tops
//!      lying and raised 20, counter fronts upright, the bench lying; the bench now right too.
//! - **The hunt,** a perspective diorama of depth groups (far trees at 400, mid at 150, the
//!   playfield, near bushes at −40) under a camera 300 in front:
//!   1. Flat (no view distance): every group at scale 1.
//!   2. Perspective (`View::distance`): each group at `D / (D + depth)`.
//!   3. The dolly in to 150.
//!   4. Billboard Z (`LayerGroup::billboard`, `Scene::set_z`): deer at their own depths inside the
//!      playfield group.
//!   5. Depth fog (`Fog::depths`): fog rising from the playfield to the far trees.
//!   6. Blur from depth (`Scene::set_depth_blur`): focused on the playfield.
//!
//! `cargo run -p depth-demo --bin depth-shots --release -- <out dir>` writes
//! `<scene>-<n>-<device>.png` for each shot.

use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::fog::{Fog, FogRange};
use engine_render::gi::{Gi, GiDomain, GiHeights, GiNode, GiPreset, GiSky, Occlusion};
use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::groups::{DepthBlur, LayerGroup};
use engine_render::image::Image;
use engine_render::light::{Light, LightRange, PointLight};
use engine_render::renderer::Renderer;
use engine_render::scene::{NodeId, Opaque, Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::sort::LayerSort;
use engine_render::transform::Transform;
use engine_render::wgpu;
use engine_testkit::pixels::Rasterizer;
use std::future::Future;

mod art;
use art::{Atlas, Kinds, art};

const SIZE: (u32, u32) = (640, 360);
const VIEWPORT: (f64, f64) = (640.0, 360.0);
const FLOOR: TextureId = TextureId(99);
const SKY: TextureId = TextureId(98);

fn wait<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(value) = future.as_mut().poll(&mut context) {
            return value;
        }
        std::thread::yield_now();
    }
}

/// This machine's GPU (high performance), as the host would pick it.
fn this_gpu() -> Result<Gpu, String> {
    let mut last = String::from("no backends to try");
    for backends in engine_host::hdr_output::native_backends(cfg!(windows)) {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = wait(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }));
        match adapter {
            Ok(adapter) => return wait(Gpu::new(adapter)),
            Err(e) => last = format!("no GPU adapter on {backends:?}: {e}"),
        }
    }
    Err(last)
}

fn texture(kind: usize) -> TextureId {
    TextureId(100 + kind as u32)
}

/// A sprite of all of `kind`'s image (or `rows` of it), drawn texel for texel, anchored at
/// `anchor`.
fn sprite(atlas: &Atlas, kind: usize, rows: Option<(u32, u32)>, anchor: (f64, f64)) -> Visual {
    let (_, _, w, h) = atlas.rects[kind];
    let (top, bottom) = rows.unwrap_or((0, h));
    let size = (w as f64, (bottom - top) as f64);
    Visual::Sprite(Sprite {
        texture: texture(kind),
        source: Rect {
            x: 0.0,
            y: top as f64,
            width: size.0,
            height: size.1,
        },
        size,
        anchor,
        tint: Color::WHITE,
    })
}

fn solid(id: TextureId, size: (f64, f64), tint: Color) -> Visual {
    Visual::Sprite(Sprite {
        texture: id,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 8.0,
            height: 8.0,
        },
        size,
        anchor: (0.0, 0.0),
        tint,
    })
}

fn renderer(gpu: &Gpu, atlas: &Atlas, groups: Vec<LayerGroup>) -> Result<Renderer, String> {
    let mut renderer = Renderer::with_samples(gpu, 4)?;
    let mut builder = AtlasBuilder::default();
    builder.add(FLOOR, Image::new((8, 8), vec![255; 8 * 8 * 4])?);
    builder.add(SKY, Image::new((8, 8), vec![255; 8 * 8 * 4])?);
    for (kind, rgba) in atlas.straight.iter().enumerate() {
        let (_, _, w, h) = atlas.rects[kind];
        builder.add(texture(kind), Image::new((w, h), rgba.clone())?);
    }
    renderer.load_atlas(gpu, &builder)?;
    renderer.set_groups(groups)?;
    Ok(renderer)
}

fn render(gpu: &Gpu, renderer: &mut Renderer, scene: &Scene) -> Result<Vec<u8>, String> {
    let target = Target::new(gpu, SIZE);
    // A few frames, so GI's bounce settles.
    for _ in 0..6 {
        let frame = scene.frame(1.0, VIEWPORT);
        renderer.render(gpu, &frame, VIEWPORT, &target, Color::BLACK);
    }
    wait(read_rgba(gpu, &target))
}

// ---------------------------------------------------------------------------------------------
// The kitchen.

#[derive(Clone, Copy)]
struct KitchenShot {
    sorted: bool,
    rooted: bool,
    depth: bool,
}

/// The kitchen. The level lists counters first, then cooks, then props, as a level editor would;
/// sorting puts them in depth order.
fn kitchen(atlas: &Atlas, k: &Kinds, shot: KitchenShot) -> Scene {
    let mut scene = Scene::new();
    scene.teleport_view(View::new((320.0, 180.0), 1.0));
    let ambient = Color::linear(0.12, 0.12, 0.13, 1.0);
    scene
        .set_lighting(vec![LightRange::new(-10..=10, ambient)])
        .unwrap();
    if shot.sorted || shot.depth {
        scene
            .set_sorting(vec![LayerSort {
                layers: 0..=0,
                axis: (0.0, -1.0),
                view_depth: false,
            }])
            .unwrap();
    }
    let floor = scene.add(
        Pass::World,
        None,
        -1,
        solid(FLOOR, (640.0, 300.0), Color::srgb8(150, 128, 100, 255)),
        Transform::at(0.0, 60.0),
    );
    scene.set_gi(floor, Some(GiNode::none())).unwrap();
    let occluder =
        |height: f32| GiNode::occluder(Occlusion::Binary { threshold: 0.5 }).height(height);
    let wall = scene.add(
        Pass::World,
        None,
        -1,
        sprite(atlas, k.shelf, None, (0.0, 0.0)),
        Transform::at(0.0, 0.0),
    );
    scene.set_gi(wall, Some(occluder(120.0))).unwrap();
    // A counter: one sort root at its base, its top surface (lying) and front face (upright) as
    // two sprites in it, `wide` times the art's width (the island is one counter, so no seam).
    let counter = |scene: &mut Scene, x: f64, base: f64, wide: f64| -> NodeId {
        let stretched = |at: Transform| Transform {
            scale: (wide, 1.0),
            ..at
        };
        let root = scene.add(Pass::World, None, 0, Visual::Group, Transform::at(x, base));
        scene.set_sort_root(root, true);
        let top = scene.add(
            Pass::World,
            Some(root),
            0,
            sprite(atlas, k.counter, Some((0, 20)), (0.0, 1.0)),
            stretched(Transform::at(0.0, -20.0)),
        );
        let front = scene.add(
            Pass::World,
            Some(root),
            0,
            sprite(atlas, k.counter, Some((20, 40)), (0.0, 1.0)),
            stretched(Transform::IDENTITY),
        );
        for node in [top, front] {
            scene.set_gi(node, Some(occluder(30.0))).unwrap();
        }
        if shot.depth {
            scene.set_opaque(top, Some(Opaque::Lying { raised: 20.0 }));
            scene.set_opaque(front, Some(Opaque::Upright));
        }
        root
    };
    let islands = [
        counter(&mut scene, 40.0, 100.0, 1.0),
        counter(&mut scene, 300.0, 100.0, 1.0),
        counter(&mut scene, 200.0, 230.0, 2.0),
    ];
    let bench = scene.add(
        Pass::World,
        None,
        0,
        sprite(atlas, k.bench, None, (0.0, 1.0)),
        Transform::at(40.0, 340.0),
    );
    scene.set_gi(bench, Some(occluder(15.0))).unwrap();
    if shot.depth {
        scene.set_opaque(bench, Some(Opaque::Lying { raised: 0.0 }));
    }
    // Cooks: behind the back counter, behind the island, at its end, in front, by the bench.
    let cooks = [
        (100.0, 76.0, 0),
        (220.0, 200.0, 0),
        (300.0, 200.0, 1),
        (430.0, 200.0, 2),
        (572.0, 235.0, 1),
        (260.0, 290.0, 2),
        (400.0, 290.0, 0),
        (470.0, 300.0, 1),
        (60.0, 296.0, 0),
        (140.0, 322.0, 2),
        (172.0, 318.0, 1),
    ];
    for (x, foot, look) in cooks {
        let cook = scene.add(
            Pass::World,
            None,
            0,
            sprite(atlas, k.figures[look], None, (0.0, 1.0)),
            Transform::at(x, foot),
        );
        scene.set_gi(cook, Some(occluder(50.0))).unwrap();
    }
    // Pots with steam on the island: children of its counter (drawn after it) when rooted,
    // else their own nodes, keyed by their feet where they stand on the top surface (screen row 206).
    for (x, island) in [
        (240.0, islands[2]),
        (330.0, islands[2]),
        (470.0, islands[2]),
    ] {
        let (parent, at) = if shot.rooted {
            (Some(island), Transform::at(x - 200.0, -24.0))
        } else {
            (None, Transform::at(x, 206.0))
        };
        let pot = scene.add(
            Pass::World,
            parent,
            0,
            sprite(atlas, k.pot, None, (0.0, 1.0)),
            at,
        );
        scene.set_gi(pot, Some(GiNode::none())).unwrap();
        let steam = scene.add(
            Pass::World,
            Some(pot),
            0,
            sprite(atlas, k.steam, None, (0.0, 1.0)),
            Transform::at(-4.0, -16.0),
        );
        scene.set_gi(steam, Some(GiNode::none())).unwrap();
    }
    let mut lamp = PointLight::new(Color::linear(7.0, 5.9, 4.5, 1.0), 420.0, 4.0);
    lamp.height = 70.0;
    let light = Visual::Light(Light::Point(lamp));
    scene.add(Pass::World, None, 1, light, Transform::at(390.0, 175.0));
    let mut hearth = PointLight::new(Color::linear(4.0, 1.8, 0.6, 1.0), 260.0, 6.0);
    hearth.height = 12.0;
    let light = Visual::Light(Light::Point(hearth));
    scene.add(Pass::World, None, 1, light, Transform::at(270.0, 110.0));
    scene
}

fn kitchen_gi() -> Gi {
    Gi {
        preset: GiPreset::High,
        domains: vec![GiDomain::group(0..=0).heights(GiHeights::March)],
        bounce: 0.5,
        rim: engine_render::gi::GI_RIM,
        disc_budget: 0,
        elevation: engine_render::gi::GI_ELEVATION,
        height_scale: engine_render::gi::GI_HEIGHT_SCALE,
        sky: GiSky::Ambient,
    }
}

// ---------------------------------------------------------------------------------------------
// The hunt.

#[derive(Clone, Copy)]
struct HuntShot {
    distance: Option<f64>,
    billboard: bool,
    fog: bool,
    blur: bool,
}

/// The groups: far trees (−3) at 400, mid trees and bushes (−2) at 150, the playfield (0, with
/// the deer and hunters), near bushes (2) at −40; the sky (−4) flat, filling the frame.
fn hunt_groups(billboard: bool) -> Vec<LayerGroup> {
    let deep = |layer: i32, depth: f64| LayerGroup {
        depth: Some(depth),
        ..LayerGroup::new(layer..=layer)
    };
    vec![
        // The sky stays flat, filling the frame at any distance.
        LayerGroup::new(-4..=-4),
        deep(-3, 400.0),
        deep(-2, 150.0),
        LayerGroup {
            depth: Some(0.0),
            billboard,
            ..LayerGroup::new(-1..=1)
        },
        deep(2, -40.0),
    ]
}

fn hunt(atlas: &Atlas, k: &Kinds, shot: HuntShot) -> Scene {
    let mut scene = Scene::new();
    scene.teleport_view(View {
        distance: shot.distance,
        ..View::new((320.0, 180.0), 1.0)
    });
    scene
        .set_lighting(vec![LightRange::new(
            -10..=10,
            Color::linear(1.0, 1.0, 1.0, 1.0),
        )])
        .unwrap();
    let w = Pass::World;
    scene.add(
        w,
        None,
        -4,
        solid(SKY, (640.0, 360.0), Color::srgb8(150, 176, 196, 255)),
        Transform::at(0.0, 0.0),
    );
    // The ground of each depth, wide enough to fill the frame at its scale.
    for (layer, colour, width) in [
        (-3, Color::srgb8(92, 110, 70, 255), 4000.0),
        (-2, Color::srgb8(84, 104, 62, 255), 3000.0),
        (-1, Color::srgb8(78, 98, 56, 255), 2400.0),
    ] {
        let x = 320.0 - width / 2.0;
        scene.add(
            w,
            None,
            layer,
            solid(FLOOR, (width, 400.0), colour),
            Transform::at(x, 200.0),
        );
    }
    let at = |scene: &mut Scene, layer: i32, kind: usize, x: f64, foot: f64| {
        scene.add(
            w,
            None,
            layer,
            sprite(atlas, kind, None, (0.5, 1.0)),
            Transform::at(x, foot),
        )
    };
    for x in [-160.0, 95.0, 255.0, 395.0, 535.0, 665.0, 810.0] {
        at(&mut scene, -3, k.tree, x, 202.0);
    }
    for x in [-40.0, 120.0, 400.0, 560.0, 700.0] {
        at(&mut scene, -2, k.tree, x, 204.0);
        at(&mut scene, -2, k.bush, x + 50.0, 206.0);
    }
    // The playfield: grass, deer at their own depths, two hunters.
    // Irregular spacing and depth, so the tufts don't read as a pattern.
    for i in 0..14u32 {
        let x = 20.0 + 45.0 * i as f64 + ((i * 37) % 23) as f64 - 11.0;
        at(&mut scene, 0, k.tuft, x, 212.0 + ((i * 7) % 9) as f64);
    }
    for (x, z) in [(200.0, 120.0), (330.0, 40.0), (450.0, 0.0)] {
        let deer = at(&mut scene, 0, k.deer, x, 220.0);
        scene.teleport_z(deer, Some(z)).unwrap();
    }
    at(&mut scene, 1, k.figures[1], 120.0, 236.0);
    at(&mut scene, 1, k.figures[0], 520.0, 240.0);
    // Tall near bushes rising from the frame's bottom edge.
    for x in [60.0, 300.0, 600.0] {
        let tall = Transform {
            scale: (1.8, 2.6),
            ..Transform::at(x, 372.0)
        };
        scene.add(w, None, 2, sprite(atlas, k.bush, None, (0.5, 1.0)), tall);
    }
    if shot.fog {
        let fog = Fog {
            color: Color::srgb8(200, 210, 220, 255),
            depths: (0.0, 800.0),
            depth_amounts: (0.0, 0.5),
            ..Fog::NONE
        };
        scene
            .teleport_fog(vec![FogRange::new(-3..=2, fog)])
            .unwrap();
    }
    if shot.blur {
        let blur = DepthBlur {
            focus: 0.0,
            aperture: 6.0,
            max: 6.0,
        };
        scene.teleport_depth_blur(Some(blur)).unwrap();
    }
    scene
}

// ---------------------------------------------------------------------------------------------

fn run() -> Result<(), String> {
    let out = std::env::args()
        .nth(1)
        .ok_or("usage: depth-shots <out dir>")?;
    let out = std::path::Path::new(&out);
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let mut atlas = Atlas::new();
    let kinds = art(&mut atlas);
    let devices = [
        ("gpu", this_gpu()?),
        ("warp", engine_testkit::pixels::gpu(Rasterizer::Warp)?),
    ];
    let save = |name: String, rgba: Vec<u8>| -> Result<(), String> {
        let path = out.join(name);
        std::fs::write(&path, Image::new(SIZE, rgba)?.encode_png()?).map_err(|e| e.to_string())?;
        println!("wrote {}", path.display());
        Ok(())
    };
    let kitchen_shots = [
        KitchenShot {
            sorted: false,
            rooted: false,
            depth: false,
        },
        KitchenShot {
            sorted: true,
            rooted: false,
            depth: false,
        },
        KitchenShot {
            sorted: true,
            rooted: true,
            depth: false,
        },
        KitchenShot {
            sorted: true,
            rooted: true,
            depth: true,
        },
    ];
    let hunt_shots = [
        HuntShot {
            distance: None,
            billboard: false,
            fog: false,
            blur: false,
        },
        HuntShot {
            distance: Some(300.0),
            billboard: false,
            fog: false,
            blur: false,
        },
        HuntShot {
            distance: Some(150.0),
            billboard: false,
            fog: false,
            blur: false,
        },
        HuntShot {
            distance: Some(300.0),
            billboard: true,
            fog: false,
            blur: false,
        },
        HuntShot {
            distance: Some(300.0),
            billboard: true,
            fog: true,
            blur: false,
        },
        HuntShot {
            distance: Some(300.0),
            billboard: true,
            fog: false,
            blur: true,
        },
    ];
    for (device, gpu) in &devices {
        for (n, shot) in kitchen_shots.into_iter().enumerate() {
            let group = LayerGroup {
                depth_pass: shot.depth,
                ..LayerGroup::new(-10..=10)
            };
            let mut renderer = renderer(gpu, &atlas, vec![group])?;
            renderer.set_gi(Some(kitchen_gi()))?;
            let scene = kitchen(&atlas, &kinds, shot);
            save(
                format!("kitchen-{}-{device}.png", n + 1),
                render(gpu, &mut renderer, &scene)?,
            )?;
        }
        for (n, shot) in hunt_shots.into_iter().enumerate() {
            let mut renderer = renderer(gpu, &atlas, hunt_groups(shot.billboard))?;
            let scene = hunt(&atlas, &kinds, shot);
            save(
                format!("hunt-{}-{device}.png", n + 1),
                render(gpu, &mut renderer, &scene)?,
            )?;
        }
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
