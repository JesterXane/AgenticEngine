//! The web build: the same scene and options in the browser's WebGL2, timed by wall clock
//! (WebGL2 has no GPU timers): each option draws `FRAMES` frames, then a one-texel readback waits
//! for the GPU, so a frame's time is CPU and GPU together. Results go into the page (`#report`,
//! and PNGs as base64 in `#png-<name>`), and the title becomes "done" or "failed".

use crate::floor_gi::{self, FloorGi};
use crate::ground::GroundPass;
use crate::hunt::{self, Ground, Lighting};
use crate::{Ctx, OPTIONS, Option_, build, draw, load, median, view_renderer};
use engine_render::color::Color;
use engine_render::gi::{GiHeights, GiPreset};
use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::image::Image;
use engine_render::wgpu;

const FRAMES: usize = 40;

fn now() -> f64 {
    web_sys::window()
        .and_then(|w| w.performance())
        .map_or(0.0, |p| p.now())
}

async fn device() -> Result<Gpu, String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::GL,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let canvas = web_sys::OffscreenCanvas::new(1, 1).map_err(|e| format!("{e:?}"))?;
    let surface = instance
        .create_surface(wgpu::SurfaceTarget::OffscreenCanvas(canvas))
        .map_err(|e| format!("no WebGL2 surface: {e}"))?;
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        })
        .await
        .map_err(|e| format!("no WebGL2 adapter: {e}"))?;
    Gpu::new(adapter).await
}

/// Waits until the GPU has finished everything submitted so far.
async fn sync(gpu: &Gpu, tiny: &Target) -> Result<(), String> {
    tiny.clear(gpu, Color::BLACK);
    read_rgba(gpu, tiny).await.map(|_| ())
}

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn put(id: &str, text: &str) {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    if let (Ok(el), Some(body)) = (doc.create_element("pre"), doc.body()) {
        el.set_id(id);
        el.set_text_content(Some(text));
        let _ = body.append_child(&el);
    }
}

fn title(text: &str) {
    if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
        doc.set_title(text);
    }
}

/// Milliseconds a frame of `frame()` over [`FRAMES`] frames after 10 to warm up.
async fn timed(gpu: &Gpu, tiny: &Target, mut frame: impl FnMut(usize)) -> Result<f64, String> {
    for i in 0..10 {
        frame(i);
    }
    sync(gpu, tiny).await?;
    let start = now();
    for i in 0..FRAMES {
        frame(10 + i);
    }
    sync(gpu, tiny).await?;
    Ok((now() - start) / FRAMES as f64)
}

async fn run() -> Result<String, String> {
    let gpu = device().await?;
    let info = gpu.adapter.get_info();
    let mut report = format!(
        "Adapter: {} ({:?}, driver {}, tier {:?}).\n\n",
        info.name,
        info.backend,
        info.driver,
        gpu.tier()
    );
    let things = hunt::layout();
    let tiny = Target::new(&gpu, (1, 1));
    let mut floor = FloorGi::new(
        &gpu,
        &things,
        floor_gi::gi(GiPreset::Low, GiHeights::Flat),
        &load,
    )?;
    for _ in 0..32 {
        floor.render(&gpu);
    }
    let light = floor.light(&gpu).await?;
    let mut ground = GroundPass::new(&gpu, &things);
    ground.set_gi_light(
        &gpu,
        light.origin,
        light.texel,
        light.size,
        &light.texels.clone(),
    );
    let mut ctx = Ctx {
        gpu,
        things,
        ground,
        floor: light,
        dir: std::path::PathBuf::new(),
    };
    let standing = hunt::view(&hunt::poses()[0].pose);

    // Pictures: the standing pose and looking down, B1-B and C-A, at 1280×720.
    let size = (1280, 720);
    let (engine, white, out) = (
        Target::new(&ctx.gpu, size),
        Target::new(&ctx.gpu, size),
        Target::new(&ctx.gpu, size),
    );
    for (pose, o) in [(0usize, OPTIONS[3]), (4, OPTIONS[3]), (0, OPTIONS[0])] {
        let mut r = view_renderer(&ctx, o, GiPreset::Low, 4)?;
        let p = &hunt::poses()[pose];
        let scene = build(&ctx, o, hunt::view(&p.pose));
        let t = draw(&ctx, &mut r, &scene, o, 24, &engine, &white, &out);
        let mut rgba = read_rgba(&ctx.gpu, t).await?;
        for px in rgba.chunks_mut(4) {
            px[3] = 255;
        }
        let png = Image::new(size, rgba)?.encode_png()?;
        put(&format!("png-web-{}-{}", p.name, o.name), &base64(&png));
    }

    report += &format!(
        "Wall time a frame in ms (CPU + GPU; {FRAMES} frames after 10, then a readback), standing pose. B's floor plan: {}×{} texels of {} units, flat (heights are native only); A without injection (native only).\n\n| Size | Preset | No GI (view only) | C-A | A walking | C-B | B's floor plan alone | Ground pass alone | B1-A | B1-B |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |\n",
        ctx.floor.size.0, ctx.floor.size.1, ctx.floor.texel
    );
    for (size, preset) in [
        ((1920u32, 1080u32), GiPreset::Low),
        ((1920, 1080), GiPreset::Medium),
        ((1280, 720), GiPreset::Low),
    ] {
        let engine = Target::new(&ctx.gpu, size);
        let out = Target::new(&ctx.gpu, size);
        let mut rows: Vec<[f64; 8]> = Vec::new();
        for _round in 0..3 {
            let gpu = &ctx.gpu;
            let ob: Option_ = OPTIONS[1];
            let mut rb = view_renderer(&ctx, ob, preset, 4)?;
            let scene_b = build(&ctx, ob, standing);
            let view_only = timed(gpu, &tiny, |_| {
                let f = scene_b.frame(1.0, hunt::VIEWPORT);
                rb.render(gpu, &f, hunt::VIEWPORT, &engine, Color::BLACK);
            })
            .await?;
            let oa: Option_ = OPTIONS[0];
            let mut ra = view_renderer(&ctx, oa, preset, 4)?;
            let scene_a = build(&ctx, oa, standing);
            let a = timed(gpu, &tiny, |_| {
                let f = scene_a.frame(1.0, hunt::VIEWPORT);
                ra.render(gpu, &f, hunt::VIEWPORT, &engine, Color::BLACK);
            })
            .await?;
            let mut scene_w = build(&ctx, oa, standing);
            let walk = timed(gpu, &tiny, |i| {
                let mut p = hunt::poses()[0].pose;
                p.position.y += i as f64;
                p.yaw = i as f64 * 0.4 * std::f64::consts::PI / 180.0;
                scene_w.begin_step();
                scene_w.set_view(hunt::view(&p));
                let f = scene_w.frame(1.0, hunt::VIEWPORT);
                ra.render(gpu, &f, hunt::VIEWPORT, &engine, Color::BLACK);
            })
            .await?;
            let mut fl = FloorGi::new(
                gpu,
                &ctx.things,
                floor_gi::gi(preset, GiHeights::Flat),
                &load,
            )?;
            let floor_only = timed(gpu, &tiny, |_| fl.render(gpu)).await?;
            let cb = timed(gpu, &tiny, |_| {
                fl.render(gpu);
                let f = scene_b.frame(1.0, hunt::VIEWPORT);
                rb.render(gpu, &f, hunt::VIEWPORT, &engine, Color::BLACK);
            })
            .await?;
            ctx.ground.prepare(gpu, &standing, hunt::VIEWPORT, size);
            let bind = ctx.ground.bind(gpu, &engine, &engine);
            let g = timed(gpu, &tiny, |_| {
                gpu.queue.submit([ctx.ground.encode(gpu, &bind, &out)]);
            })
            .await?;
            let b1a = timed(gpu, &tiny, |_| {
                let f = scene_a.frame(1.0, hunt::VIEWPORT);
                ra.render(gpu, &f, hunt::VIEWPORT, &engine, Color::BLACK);
                gpu.queue.submit([ctx.ground.encode(gpu, &bind, &out)]);
            })
            .await?;
            let b1b = timed(gpu, &tiny, |_| {
                fl.render(gpu);
                let f = scene_b.frame(1.0, hunt::VIEWPORT);
                rb.render(gpu, &f, hunt::VIEWPORT, &engine, Color::BLACK);
                gpu.queue.submit([ctx.ground.encode(gpu, &bind, &out)]);
            })
            .await?;
            rows.push([view_only, a, walk, cb, floor_only, g, b1a, b1b]);
        }
        let col = |i: usize| median(rows.iter().map(|r| r[i]).collect());
        report += &format!(
            "| {}×{} | {:?} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} |\n",
            size.0,
            size.1,
            preset,
            col(0),
            col(1),
            col(2),
            col(3),
            col(4),
            col(5),
            col(6),
            col(7)
        );
        put("progress", &format!("timed {size:?} {preset:?}"));
    }
    let _ = (Ground::Band, Lighting::PerPlane);
    Ok(report)
}

pub fn start() {
    wasm_bindgen_futures::spawn_local(async {
        match run().await {
            Ok(report) => {
                put("report", &report);
                title("done");
            }
            Err(e) => {
                put("report", &format!("FAILED: {e}"));
                title("failed");
            }
        }
    });
}
