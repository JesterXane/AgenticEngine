//! M5 step 0, the first-person prototype (`docs/design/g-controls-fpview.md`, M5.6 step 0; for
//! M5-Q7 and M5-Q12): a throwaway measurement, not shipped.
//!
//! `cargo run -p fp-prototype --release` draws a hunt-like scene (`hunt.rs`) through the engine's
//! first-person eye at five named poses, four ways:
//!
//! - **C-A:** ground option C (a painted band below the horizon, plus scattered tufts and stones)
//!   with GI option A (the engine's per-group GI: three billboard bands, each its own domain; the
//!   fire's light reaches the farther bands by M11's injection across a gap, natively).
//! - **C-B:** ground C with GI option B, emulated (`floor_gi.rs`): one top-down domain over the
//!   roaming area, each billboard tinted by the light at its foot.
//! - **B1-A:** ground option B1 (`ground.rs`, a projective ground draw of this crate's own) with GI
//!   A; A has no ground to light, so the ground takes a stand-in for a 3b point light.
//! - **B1-B:** B1 lit per pixel by B's floor light, the billboards as in C-B.
//!
//! It writes every render to `target/fp-prototype/`, a contact sheet of all of them, the floor
//! plan's light, A's lag after a turn and a walk, and the measured GPU times on this machine, and
//! prints the report (also `target/fp-prototype/report.md`).

// The web build (`web.rs`) uses the shared parts only.
#![cfg_attr(target_arch = "wasm32", allow(dead_code, unused))]

mod art;
mod floor_gi;
mod ground;
mod hunt;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(target_arch = "wasm32")]
fn main() {
    web::start();
}

use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::gi::{Gi, GiDomain, GiHeights, GiPreset, GiSky};
use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::image::Image;
use engine_render::renderer::Renderer;
use engine_render::scene::{Scene, View};
use engine_render::wgpu;
use floor_gi::{FloorGi, FloorLight};
use ground::GroundPass;
use hunt::{Ground, Lighting, Thing};
use std::future::Future;
use std::path::{Path, PathBuf};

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

fn load(gpu: &Gpu, renderer: &mut Renderer) -> Result<(), String> {
    let mut b = AtlasBuilder::default();
    b.add(hunt::SKY, art::sky());
    b.add(hunt::BAND, art::band());
    b.add(hunt::TREELINE, art::treeline());
    b.add(hunt::PINE, art::pine());
    b.add(hunt::OAK, art::oak());
    b.add(hunt::TUFT, art::tuft());
    b.add(hunt::STONE, art::stone());
    b.add(hunt::DEER, art::deer());
    b.add(hunt::TURKEY, art::turkey());
    b.add(hunt::FIRE, art::fire());
    b.add(hunt::DISC, art::disc());
    b.add(hunt::WHITE, art::white());
    renderer.load_atlas(gpu, &b)?;
    Ok(())
}

/// Option A's GI: each billboard band its own domain; natively, the near band's fire injected
/// into the two farther bands across the gaps between their planes (lights only, no art).
fn gi_a(preset: GiPreset, inject: bool) -> Gi {
    let mut d = GiDomain::group(hunt::BAND_GROUPS);
    if inject {
        d = d
            .inject_at(4, 3, 1.0, 200.0)
            .art(0.0)
            .inject_at(4, 2, 1.0, 500.0)
            .art(0.0);
    }
    Gi {
        preset,
        domains: vec![d],
        bounce: 0.5,
        rim: engine_render::gi::GI_RIM,
        disc_budget: engine_render::gi::GI_DISC_BUDGET,
        elevation: engine_render::gi::GI_ELEVATION,
        height_scale: engine_render::gi::GI_HEIGHT_SCALE,
        sky: GiSky::Ambient,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Option_ {
    name: &'static str,
    ground: Ground,
    lighting: Lighting,
}

const OPTIONS: [Option_; 4] = [
    Option_ {
        name: "C-A",
        ground: Ground::Band,
        lighting: Lighting::PerPlane,
    },
    Option_ {
        name: "C-B",
        ground: Ground::Band,
        lighting: Lighting::FloorTint,
    },
    Option_ {
        name: "B1-A",
        ground: Ground::Projective,
        lighting: Lighting::PerPlane,
    },
    Option_ {
        name: "B1-B",
        ground: Ground::Projective,
        lighting: Lighting::FloorTint,
    },
];

struct Ctx {
    gpu: Gpu,
    things: Vec<Thing>,
    ground: GroundPass,
    floor: FloorLight,
    dir: PathBuf,
}

fn eye_xy(view: &View) -> (f64, f64) {
    (view.center.0, view.eye.map_or(0.0, |e| e.depth))
}

fn build(ctx: &Ctx, o: Option_, view: View) -> Scene {
    let eye = eye_xy(&view);
    let floor = &ctx.floor;
    hunt::scene(&ctx.things, view, o.ground, o.lighting, &|t| {
        floor.tint(t, eye)
    })
    .0
}

fn view_renderer(
    ctx: &Ctx,
    o: Option_,
    preset: GiPreset,
    samples: u32,
) -> Result<Renderer, String> {
    let mut r = Renderer::with_samples(&ctx.gpu, samples)?;
    load(&ctx.gpu, &mut r)?;
    r.set_groups(hunt::groups())?;
    if o.lighting == Lighting::PerPlane {
        r.set_gi(Some(gi_a(preset, !cfg!(target_arch = "wasm32"))))?;
    }
    Ok(r)
}

/// Draws `scene` into `engine` (`frames` times, so GI settles) and, for B1, the ground under it
/// into `out`; returns the target holding the picture.
#[allow(clippy::too_many_arguments)]
fn draw<'a>(
    ctx: &Ctx,
    renderer: &mut Renderer,
    scene: &Scene,
    o: Option_,
    frames: usize,
    engine: &'a Target,
    white: &'a Target,
    out: &'a Target,
) -> &'a Target {
    for _ in 0..frames {
        let frame = scene.frame(1.0, hunt::VIEWPORT);
        renderer.render(&ctx.gpu, &frame, hunt::VIEWPORT, engine, Color::BLACK);
    }
    if o.ground == Ground::Band {
        return engine;
    }
    // The renderer's output is opaque whatever the clear, so the ground pass finds the engine
    // image's coverage from the same frame cleared white (a prototype's stand-in for drawing the
    // ground first, inside the world pass).
    let frame = scene.frame(1.0, hunt::VIEWPORT);
    renderer.render(&ctx.gpu, &frame, hunt::VIEWPORT, white, Color::WHITE);
    let view = scene.frame(1.0, hunt::VIEWPORT).view;
    ctx.ground
        .prepare(&ctx.gpu, &view, hunt::VIEWPORT, out.size);
    let bind = ctx.ground.bind(&ctx.gpu, engine, white);
    ctx.gpu
        .queue
        .submit([ctx.ground.encode(&ctx.gpu, &bind, out)]);
    out
}

fn save(path: &Path, size: (u32, u32), rgba: Vec<u8>) -> Result<(), String> {
    std::fs::write(path, Image::new(size, rgba)?.encode_png()?).map_err(|e| e.to_string())
}

fn read(ctx: &Ctx, t: &Target) -> Result<Vec<u8>, String> {
    let mut rgba = block_on(read_rgba(&ctx.gpu, t))?;
    for p in rgba.chunks_mut(4) {
        p[3] = 255;
    }
    Ok(rgba)
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(f64::NAN)
}

/// Mean absolute difference (0 to 255 levels) and the share of pixels with a channel more than 8
/// levels apart.
fn difference(a: &[u8], b: &[u8]) -> (f64, f64, Vec<u8>) {
    let (mut sum, mut over, mut n) = (0u64, 0u64, 0u64);
    let mut map = Vec::with_capacity(a.len());
    for (p, q) in a.chunks(4).zip(b.chunks(4)) {
        let mut worst = 0u8;
        for c in 0..3 {
            let d = p[c].abs_diff(q[c]);
            sum += d as u64;
            worst = worst.max(d);
        }
        if worst > 8 {
            over += 1;
        }
        n += 1;
        let v = (worst as u32 * 4).min(255) as u8;
        map.extend([v, v, v, 255]);
    }
    (sum as f64 / (3 * n) as f64, over as f64 / n as f64, map)
}

/// GPU milliseconds a frame (median of the frames after `skip`), and GI's share of them.
struct Gpu_ {
    frame: f64,
    gi: f64,
}

fn engine_times(
    renderer: &mut Renderer,
    gpu: &Gpu,
    frames: usize,
    skip: usize,
    mut step: impl FnMut(usize) -> engine_render::scene::Frame,
    target: &Target,
    clear: Color,
) -> Gpu_ {
    renderer.set_gpu_timing(true);
    let _ = renderer.take_gpu_timings();
    let (mut all, mut gi) = (Vec::new(), Vec::new());
    for i in 0..frames {
        let frame = step(i);
        renderer.render(gpu, &frame, hunt::VIEWPORT, target, clear);
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let t = renderer.take_gpu_timings();
        if i < skip {
            continue;
        }
        for t in t {
            all.push(t.frame_ms);
            gi.push(
                t.passes
                    .iter()
                    .filter(|(l, _)| l.starts_with("gi "))
                    .map(|(_, ms)| ms)
                    .sum(),
            );
        }
    }
    Gpu_ {
        frame: median(all),
        gi: median(gi),
    }
}

/// The ground pass's milliseconds a frame: 5 rounds of 200 frames, each timed between two waits.
fn ground_times(ctx: &Ctx, engine: &Target, out: &Target) -> f64 {
    let bind = ctx.ground.bind(&ctx.gpu, engine, engine);
    for _ in 0..20 {
        ctx.gpu
            .queue
            .submit([ctx.ground.encode(&ctx.gpu, &bind, out)]);
    }
    let _ = ctx.gpu.device.poll(wgpu::PollType::wait_indefinitely());
    let rounds: Vec<f64> = (0..5)
        .map(|_| {
            let start = std::time::Instant::now();
            for _ in 0..200 {
                ctx.gpu
                    .queue
                    .submit([ctx.ground.encode(&ctx.gpu, &bind, out)]);
            }
            let _ = ctx.gpu.device.poll(wgpu::PollType::wait_indefinitely());
            start.elapsed().as_secs_f64() * 1000.0 / 200.0
        })
        .collect();
    median(rounds)
}

fn tonemap_floor(light: &FloorLight) -> Vec<u8> {
    let mut out = Vec::with_capacity(light.texels.len() * 4);
    for t in &light.texels {
        for c in 0..3 {
            let v = t[c] + hunt::AMBIENT[c] * (1.0 - t[3]);
            let v = v / (1.0 + v);
            out.push((engine_core::math::pow(v.clamp(0.0, 1.0) as f64, 1.0 / 2.2) * 255.0) as u8);
        }
        out.push(255);
    }
    out
}

#[cfg(not(target_arch = "wasm32"))]
fn run() -> Result<(), String> {
    let gpu = device()?;
    let info = gpu.adapter.get_info();
    let mut report = format!(
        "# fp-prototype report\n\nAdapter: {} ({:?}, {}).\n\n",
        info.name, info.backend, info.driver
    );
    println!("rendering on {} ({:?})", info.name, info.backend);
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fp-prototype");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let things = hunt::layout();

    // B's floor plan, settled once at High: its light never depends on the eye.
    let heights = GiHeights::March;
    let mut floor = FloorGi::new(&gpu, &things, floor_gi::gi(GiPreset::High, heights), &load)?;
    for _ in 0..32 {
        floor.render(&gpu);
    }
    let light = block_on(floor.light(&gpu))?;
    save(
        &dir.join("floor-plan-light.png"),
        light.size,
        tonemap_floor(&light),
    )?;
    save(
        &dir.join("floor-plan-occluders.png"),
        floor.target.size,
        read_raw(&gpu, &floor.target)?,
    )?;
    report += &format!(
        "B's floor plan: domain {}×{} texels of {} units from ({}, {}).\n\n",
        light.size.0, light.size.1, light.texel, light.origin.0, light.origin.1
    );
    let mut ground = GroundPass::new(&gpu, &things);
    ground.set_stand_in_light();
    let mut ctx = Ctx {
        gpu,
        things,
        ground,
        floor: light,
        dir: dir.clone(),
    };
    save(
        &dir.join("ground-map.png"),
        (ground::MAP.3, ground::MAP.3),
        ground::ground_map(&ctx.things).image().rgba().to_vec(),
    )?;

    // The renders: every option at every pose, 1280×720, GI at High, settled.
    let size = (1280, 720);
    let engine = Target::new(&ctx.gpu, size);
    let out = Target::new(&ctx.gpu, size);
    let white = Target::new(&ctx.gpu, size);
    let poses = hunt::poses();
    let mut sheet = vec![0u8; (4 * 640 * 5 * 360 * 4) as usize];
    for (oi, o) in OPTIONS.iter().enumerate() {
        let mut renderer = view_renderer(&ctx, *o, GiPreset::High, 4)?;
        if o.lighting == Lighting::FloorTint {
            let (origin, texel, s) = (ctx.floor.origin, ctx.floor.texel, ctx.floor.size);
            let texels = ctx.floor.texels.clone();
            ctx.ground.set_gi_light(&ctx.gpu, origin, texel, s, &texels);
        } else {
            ctx.ground.set_stand_in_light();
        }
        for (pi, p) in poses.iter().enumerate() {
            let scene = build(&ctx, *o, hunt::view(&p.pose));
            let t = draw(&ctx, &mut renderer, &scene, *o, 24, &engine, &white, &out);
            let rgba = read(&ctx, t)?;
            save(
                &ctx.dir.join(format!("{}-{}.png", p.name, o.name)),
                size,
                rgba.clone(),
            )?;
            // Half size into the sheet: options across, poses down.
            for y in 0..360u32 {
                for x in 0..640u32 {
                    let src = (((2 * y) * size.0 + 2 * x) * 4) as usize;
                    let dst = (((pi as u32 * 360 + y) * 2560 + oi as u32 * 640 + x) * 4) as usize;
                    sheet[dst..dst + 4].copy_from_slice(&rgba[src..src + 4]);
                }
            }
        }
        println!("rendered {}", o.name);
    }
    save(&dir.join("contact-sheet.png"), (2560, 1800), sheet)?;
    // `renders`: the pictures only.
    if std::env::args().any(|a| a == "renders") {
        std::fs::write(dir.join("report.md"), &report).map_err(|e| e.to_string())?;
        println!("{report}");
        return Ok(());
    }

    // A's lag: settle at the start, turn 30° over 20 frames (or walk 6 m over 30), draw at once,
    // then settle at that pose and compare.
    report += "## Option A's light lag (C-A, High, 1280×720)\n\n| Move | Mean difference (levels) | Pixels more than 8 levels off | Domain sizes seen along the move (near band) |\n| --- | --- | --- | --- |\n";
    {
        let o = OPTIONS[0];
        let start = &poses[0].pose;
        for (name, steps, end) in [
            ("turn 30° in 20 frames", 20usize, &poses[2].pose),
            ("walk 6 m in 30 frames", 30, &poses[1].pose),
        ] {
            let mut renderer = view_renderer(&ctx, o, GiPreset::High, 4)?;
            let mut scene = build(&ctx, o, hunt::view(start));
            let mut sizes = std::collections::BTreeSet::new();
            for _ in 0..24 {
                let frame = scene.frame(1.0, hunt::VIEWPORT);
                renderer.render(&ctx.gpu, &frame, hunt::VIEWPORT, &engine, Color::BLACK);
            }
            for i in 1..=steps {
                let k = i as f64 / steps as f64;
                let mut p = *start;
                p.position.x += (end.position.x - start.position.x) * k;
                p.position.y += (end.position.y - start.position.y) * k;
                p.yaw += (end.yaw - start.yaw) * k;
                scene.begin_step();
                scene.set_view(hunt::view(&p));
                let frame = scene.frame(1.0, hunt::VIEWPORT);
                renderer.render(&ctx.gpu, &frame, hunt::VIEWPORT, &engine, Color::BLACK);
                if let Ok(d) = block_on(renderer.read_gi_inputs(&ctx.gpu, 4)) {
                    sizes.insert(d.domain.size);
                }
            }
            let lagged = read(&ctx, &engine)?;
            scene.begin_step();
            scene.teleport_view(hunt::view(end));
            for _ in 0..40 {
                let frame = scene.frame(1.0, hunt::VIEWPORT);
                renderer.render(&ctx.gpu, &frame, hunt::VIEWPORT, &engine, Color::BLACK);
            }
            let settled = read(&ctx, &engine)?;
            let (mean, share, map) = difference(&lagged, &settled);
            let stem = name.split(' ').next().unwrap();
            save(
                &ctx.dir.join(format!("lag-{stem}-moving.png")),
                size,
                lagged,
            )?;
            save(
                &ctx.dir.join(format!("lag-{stem}-settled.png")),
                size,
                settled,
            )?;
            save(
                &ctx.dir.join(format!("lag-{stem}-difference.png")),
                size,
                map,
            )?;
            report += &format!(
                "| {name} | {mean:.2} | {:.2}% | {} |\n",
                share * 100.0,
                sizes.len()
            );
        }
    }

    // GPU times at 1920×1080 (and 1280×720 at Low), each option's whole frame.
    report +=
        "\n## GPU time a frame (ms, median of 40 frames after 20 to settle; 3 rounds, median)\n\n";
    report += "B = the floor plan's renderer (its GI passes in brackets) + the view's renderer (no GI). B1 adds the ground pass (timed alone, 5 × 200 frames). A: GI passes in brackets.\n\n";
    report += "| Size | Preset | C-A | C-B | B1-A | B1-B | A's GI | B's GI | Ground pass | A walking | A's GI memory | B's GI memory |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |\n";
    let cases = [
        ((1920u32, 1080u32), GiPreset::Low),
        ((1920, 1080), GiPreset::Medium),
        ((1920, 1080), GiPreset::High),
        ((1280, 720), GiPreset::Low),
    ];
    for (size, preset) in cases {
        let engine = Target::new(&ctx.gpu, size);
        let out = Target::new(&ctx.gpu, size);
        let mut rows: Vec<[f64; 6]> = Vec::new();
        let (mut mem_a, mut mem_b) = (0.0, 0.0);
        for _round in 0..3 {
            let standing = hunt::view(&poses[0].pose);
            // A.
            let o = OPTIONS[0];
            let mut ra = view_renderer(&ctx, o, preset, 4)?;
            let scene_a = build(&ctx, o, standing);
            let a = engine_times(
                &mut ra,
                &ctx.gpu,
                60,
                20,
                |_| scene_a.frame(1.0, hunt::VIEWPORT),
                &engine,
                Color::BLACK,
            );
            mem_a = ra.gi_target_memory() as f64 / (1024.0 * 1024.0);
            // A while walking and turning: every frame a new pose.
            let mut scene_w = build(&ctx, o, standing);
            let walk = engine_times(
                &mut ra,
                &ctx.gpu,
                60,
                20,
                |i| {
                    let mut p = poses[0].pose;
                    p.position.y += i as f64 * 1.0;
                    p.yaw = i as f64 * 0.4 * std::f64::consts::PI / 180.0;
                    scene_w.begin_step();
                    scene_w.set_view(hunt::view(&p));
                    scene_w.frame(1.0, hunt::VIEWPORT)
                },
                &engine,
                Color::BLACK,
            );
            // B: the floor plan at this preset, and the view without GI.
            let mut fl = FloorGi::new(&ctx.gpu, &ctx.things, floor_gi::gi(preset, heights), &load)?;
            let fscene = floor_gi::scene(&ctx.things);
            let ft = fl.target_clone(&ctx.gpu);
            let fb = engine_times(
                &mut fl.renderer,
                &ctx.gpu,
                60,
                20,
                |_| fscene.frame(1.0, floor_gi::VIEWPORT),
                &ft,
                Color::BLACK,
            );
            mem_b = fl.renderer.gi_target_memory() as f64 / (1024.0 * 1024.0);
            let o = OPTIONS[1];
            let mut rb = view_renderer(&ctx, o, preset, 4)?;
            let scene_b = build(&ctx, o, standing);
            let vb = engine_times(
                &mut rb,
                &ctx.gpu,
                60,
                20,
                |_| scene_b.frame(1.0, hunt::VIEWPORT),
                &engine,
                Color::BLACK,
            );
            // The ground pass.
            ctx.ground
                .prepare(&ctx.gpu, &standing, hunt::VIEWPORT, size);
            let g = ground_times(&ctx, &engine, &out);
            rows.push([a.frame, fb.frame + vb.frame, a.gi, fb.gi, g, walk.frame]);
            let _ = vb.gi;
            let _ = walk.gi;
        }
        let col = |i: usize| median(rows.iter().map(|r| r[i]).collect());
        let (ca, cb, agi, bgi, g, walk) = (col(0), col(1), col(2), col(3), col(4), col(5));
        report += &format!(
            "| {}×{} | {:?} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} | {:.3} | {:.2} | {:.1} MiB | {:.1} MiB |\n",
            size.0,
            size.1,
            preset,
            ca,
            cb,
            ca + g,
            cb + g,
            agi,
            bgi,
            g,
            walk,
            mem_a,
            mem_b
        );
        println!("timed {size:?} {preset:?}");
    }
    std::fs::write(dir.join("report.md"), &report).map_err(|e| e.to_string())?;
    println!("{report}");
    Ok(())
}

fn read_raw(gpu: &Gpu, t: &Target) -> Result<Vec<u8>, String> {
    let mut rgba = block_on(read_rgba(gpu, t))?;
    for p in rgba.chunks_mut(4) {
        p[3] = 255;
    }
    Ok(rgba)
}

impl FloorGi {
    fn target_clone(&self, gpu: &Gpu) -> Target {
        Target::new(gpu, self.target.size)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("FAILED: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
