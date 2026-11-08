//! 3b-GI M10's measurement (`DECISIONS.md`, "3b-GI M10, height-aware occlusion"; design 6.2):
//! the CPU reference's top-down heights scene, a lamp at height 16 in a room whose walls stand
//! 64 tall, with walls 8, 16 and 32 tall around it, drawn 1:1 on WARP at full scale, once per way
//! a domain treats height. Each floor texel's share of the lamp is the GPU's irradiance with the
//! walls over that without them, set against the reference's visibility (`heights.visibility.bin`,
//! 256 samples over the lamp's disc). Then each way's cost on this machine's GPU at Medium,
//! 1920×1080, and its GI memory, and the renders as PNGs.
//!
//! `cargo run -p engine-render --example gi_heights --release -- <out dir>`

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use engine_render::atlas::AtlasBuilder;
    use engine_render::color::Color;
    use engine_render::gi::{
        Gi, GiDomain, GiHeights, GiNode, GiPreset, GiQuality, GiSky, Occlusion,
    };
    use engine_render::gpu::{Gpu, Target, read_rgba};
    use engine_render::groups::LayerGroup;
    use engine_render::image::Image;
    use engine_render::light::{Light, LightRange, PointLight};
    use engine_render::renderer::Renderer;
    use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
    use engine_render::transform::Transform;
    use engine_render::wgpu;
    use engine_testkit::gi_heights::HeightScene;
    use engine_testkit::pixels::{Rasterizer, block_on};

    const MODES: [(&str, GiHeights); 2] = [("flat", GiHeights::Flat), ("march", GiHeights::March)];

    /// Full scale, one ray a direction: a GI texel is a world unit, as the reference's texel.
    const FULL: GiPreset = GiPreset::Custom(GiQuality {
        scale: 1.0,
        spacing: 1,
        margin: 0.25,
        rays: 1,
        fix_under: engine_render::gi::GI_FIX_UNDER,
    });

    const FLOOR: TextureId = TextureId(960);
    const LAMP_AT: (f64, f64) = (64.0, 64.0);
    const LAMP_HEIGHT: f64 = 16.0;

    /// The scene's columns by height, each its own mask: (height, texture, mask).
    fn columns(scene: &HeightScene, walls: bool) -> Vec<(f64, TextureId, Vec<u8>)> {
        let (w, h) = scene.size;
        let mut out: Vec<(f64, TextureId, Vec<u8>)> = Vec::new();
        for i in 0..(w * h) as usize {
            let height = scene.heights[i];
            // The room's walls (64) always; the inner walls only with `walls`.
            if height <= 0.0 || (!walls && height < 64.0) {
                continue;
            }
            let k = match out.iter().position(|c| c.0 == height) {
                Some(k) => k,
                None => {
                    let id = TextureId(961 + out.len() as u32 + if walls { 0 } else { 8 });
                    out.push((height, id, vec![0; (w * h * 4) as usize]));
                    out.len() - 1
                }
            };
            out[k].2[4 * i..4 * i + 4].copy_from_slice(&[255; 4]);
        }
        out
    }

    fn gi(heights: GiHeights, preset: GiPreset) -> Gi {
        Gi {
            preset,
            domains: vec![GiDomain::group(0..=0).heights(heights)],
            bounce: 0.0,
            rim: engine_render::gi::GI_RIM,
            disc_budget: 0,
            elevation: engine_render::gi::GI_ELEVATION,
            height_scale: engine_render::gi::GI_HEIGHT_SCALE,
            sky: GiSky::Ambient,
        }
    }

    /// The scene: a white floor taking no part in GI, the columns at their heights, the lamp.
    fn scene_of(columns: &[(f64, TextureId, Vec<u8>)], size: (u32, u32), view: View) -> Scene {
        let (w, h) = (size.0 as f64, size.1 as f64);
        let mut scene = Scene::default();
        let finish = engine_render::finish::Finish {
            tone_map: false,
            dither: false,
            ..engine_render::finish::Finish::DEFAULT
        };
        scene.teleport_finish(finish).unwrap();
        scene.teleport_view(view);
        // Art takes light, with a little ambient so shadows read as floor.
        let ambient = Color::linear(0.03, 0.03, 0.04, 1.0);
        scene
            .set_lighting(vec![LightRange::new(-10..=10, ambient)])
            .unwrap();
        let sprite = |texture, tint| Sprite {
            texture,
            source: Rect {
                x: 0.0,
                y: 0.0,
                width: w,
                height: h,
            },
            size: (w, h),
            anchor: (0.0, 0.0),
            tint,
        };
        let grey = Color::linear(0.6, 0.6, 0.6, 1.0);
        let floor = scene.add(
            Pass::World,
            None,
            -1,
            Visual::Sprite(sprite(FLOOR, grey)),
            Transform::IDENTITY,
        );
        scene.set_gi(floor, Some(GiNode::none())).unwrap();
        for (height, texture, _) in columns {
            let shade = (0.15 + 0.6 * height / 64.0) as f32;
            let tint = Color::linear(shade, shade * 0.9, shade * 0.8, 1.0);
            let node = scene.add(
                Pass::World,
                None,
                0,
                Visual::Sprite(sprite(*texture, tint)),
                Transform::IDENTITY,
            );
            let wall = GiNode::occluder(Occlusion::Binary { threshold: 0.5 })
                .albedo(Color::linear(0.0, 0.0, 0.0, 1.0))
                .height(*height as f32);
            scene.set_gi(node, Some(wall)).unwrap();
        }
        let mut lamp = PointLight::new(Color::linear(8.0, 8.0, 8.0, 1.0), 400.0, 4.0);
        lamp.height = LAMP_HEIGHT;
        let at = Transform::at(LAMP_AT.0, LAMP_AT.1);
        scene.add(Pass::World, None, 0, Visual::Light(Light::Point(lamp)), at);
        scene
    }

    fn load(
        gpu: &Gpu,
        renderer: &mut Renderer,
        sets: &[&[(f64, TextureId, Vec<u8>)]],
        size: (u32, u32),
    ) {
        let mut atlas = AtlasBuilder::new(0);
        atlas.add(
            FLOOR,
            Image::new(size, vec![255; (size.0 * size.1 * 4) as usize]).unwrap(),
        );
        for set in sets {
            for (_, id, mask) in set.iter() {
                atlas.add(*id, Image::new(size, mask.clone()).unwrap());
            }
        }
        renderer.load_atlas(gpu, &atlas).unwrap();
        renderer
            .set_groups(vec![LayerGroup::new(-10..=10)])
            .unwrap();
    }

    /// The red irradiance at each of the scene's texels after a few frames.
    fn irradiance(
        gpu: &Gpu,
        renderer: &mut Renderer,
        scene: &Scene,
        size: (u32, u32),
        target: &Target,
    ) -> Result<Vec<f64>, String> {
        let viewport = (size.0 as f64, size.1 as f64);
        for _ in 0..3 {
            let frame = scene.frame(1.0, viewport);
            renderer.render(gpu, &frame, viewport, target, Color::BLACK);
        }
        let d = block_on(renderer.read_gi_inputs(gpu, 0))?.domain;
        let values = block_on(renderer.read_gi_irradiance(gpu, 0))?;
        let mut out = Vec::with_capacity((size.0 * size.1) as usize);
        for y in 0..size.1 {
            for x in 0..size.0 {
                let tx = (x as f64 - d.origin.0) as u32;
                let ty = (y as f64 - d.origin.1) as u32;
                out.push(values[(ty * d.size.0 + tx) as usize][0] as f64);
            }
        }
        Ok(out)
    }

    fn save(path: &std::path::Path, size: (u32, u32), rgba: Vec<u8>) -> Result<(), String> {
        let png = Image::new(size, rgba)?.encode_png()?;
        std::fs::write(path, png).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// A visibility map: white lit, black shadowed, columns blue by height.
    fn visibility_image(scene: &HeightScene, v: &[f64]) -> Vec<u8> {
        let mut rgba = Vec::with_capacity(v.len() * 4);
        for (i, &v) in v.iter().enumerate() {
            let h = scene.heights[i];
            if h > 0.0 {
                let b = (80.0 + 175.0 * h / 64.0) as u8;
                rgba.extend([20, 40, b, 255]);
            } else {
                let g = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                rgba.extend([g, g, g, 255]);
            }
        }
        rgba
    }

    struct Accuracy {
        mean_error: f64,
        agree: f64,
        clear_agree: f64,
        shadows: [(f64, f64); 3],
    }

    /// The floor's free texels (no column within a texel): the mean |GPU - reference|, the share
    /// on the same side of a half, and the share within 0.2 where the reference is near 0 or 1;
    /// and each inner wall's shadow length out along its axis from the lamp, GPU against reference.
    fn accuracy(scene: &HeightScene, gpu: &[f64], reference: &[f32]) -> Accuracy {
        let (w, h) = scene.size;
        let column = |x: i32, y: i32| {
            x < 0
                || y < 0
                || x >= w as i32
                || y >= h as i32
                || scene.heights[scene.index(x as u32, y as u32)] > 0.0
        };
        let (mut sum, mut n, mut agree, mut clear, mut clear_ok) = (0.0, 0.0, 0.0, 0.0f64, 0.0);
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                if (-1..=1).any(|dy| (-1..=1).any(|dx| column(x + dx, y + dy))) {
                    continue;
                }
                let i = scene.index(x as u32, y as u32);
                let (g, r) = (gpu[i], reference[i] as f64);
                sum += (g - r).abs();
                n += 1.0;
                if (g >= 0.5) == (r >= 0.5) {
                    agree += 1.0;
                }
                if !(0.05..=0.95).contains(&r) {
                    clear += 1.0;
                    if (g - r).abs() <= 0.2 {
                        clear_ok += 1.0;
                    }
                }
            }
        }
        // Shadows: out from the lamp along +x (the 8 wall), -x (16) and +y (32), from just past the
        // wall to the room's wall, the first texel at least half lit.
        let walk = |v: &dyn Fn(usize) -> f64, dir: (i32, i32), from: i32| -> f64 {
            let mut k = from;
            loop {
                let (x, y) = (64 + dir.0 * k, 64 + dir.1 * k);
                if column(x, y) && k > from {
                    return (k - from) as f64;
                }
                if !column(x, y) && v(scene.index(x as u32, y as u32)) >= 0.5 {
                    return (k - from) as f64;
                }
                k += 1;
            }
        };
        let shadow = |dir, from| {
            let g = walk(&|i| gpu[i], dir, from);
            let r = walk(&|i| reference[i] as f64, dir, from);
            (g, r)
        };
        Accuracy {
            mean_error: sum / n,
            agree: agree / n,
            clear_agree: clear_ok / clear.max(1.0),
            shadows: [shadow((1, 0), 15), shadow((-1, 0), 15), shadow((0, 1), 15)],
        }
    }

    fn real_gpu() -> Result<Gpu, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .map_err(|e| format!("no GPU adapter: {e}"))?;
        block_on(Gpu::new(adapter))
    }

    /// GI's median milliseconds, its memory in MiB, and each GI pass's median milliseconds.
    type Cost = (f64, f64, Vec<(String, f64)>);

    fn median(mut values: Vec<f64>) -> f64 {
        values.sort_by(|a, b| a.total_cmp(b));
        values.get(values.len() / 2).copied().unwrap_or(0.0)
    }

    /// The median GPU milliseconds of GI's passes over the settled half of 60 frames at Medium,
    /// 1920×1080, the room filling the screen's height, and GI's memory.
    fn cost(
        gpu: &Gpu,
        heights: GiHeights,
        columns: &[(f64, TextureId, Vec<u8>)],
        size: (u32, u32),
    ) -> Result<Cost, String> {
        let target = Target::new(gpu, (1920, 1080));
        let mut renderer = Renderer::with_samples(gpu, 1)?;
        load(gpu, &mut renderer, &[columns], size);
        renderer.set_gi(Some(gi(heights, GiPreset::Medium)))?;
        let view = View {
            center: (64.0, 64.0),
            zoom: 1080.0 / 128.0,
        };
        let scene = scene_of(columns, size, view);
        let viewport = (1920.0, 1080.0);
        let mut times = Vec::new();
        let mut passes: Vec<(String, Vec<f64>)> = Vec::new();
        for i in 0..60 {
            let frame = scene.frame(1.0, viewport);
            renderer.render(gpu, &frame, viewport, &target, Color::BLACK);
            let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
            let timings = renderer.take_gpu_timings();
            if i < 30 {
                continue;
            }
            for t in timings {
                times.push(
                    t.passes
                        .iter()
                        .filter(|(label, _)| label.starts_with("gi "))
                        .map(|(_, ms)| ms)
                        .sum(),
                );
                // Each GI pass's label's sum this frame.
                let mut frame: Vec<(String, f64)> = Vec::new();
                for (label, ms) in t.passes.iter().filter(|(l, _)| l.starts_with("gi ")) {
                    match frame.iter_mut().find(|(l, _)| l == label) {
                        Some((_, sum)) => *sum += ms,
                        None => frame.push((label.clone(), *ms)),
                    }
                }
                for (label, ms) in frame {
                    match passes.iter_mut().find(|(l, _)| *l == label) {
                        Some((_, v)) => v.push(ms),
                        None => passes.push((label, vec![ms])),
                    }
                }
            }
        }
        let mib = renderer.gi_target_memory() as f64 / (1024.0 * 1024.0);
        let passes = passes.into_iter().map(|(l, v)| (l, median(v))).collect();
        Ok((median(times), mib, passes))
    }

    pub fn run() -> Result<(), String> {
        let out = std::path::PathBuf::from(
            std::env::args()
                .nth(1)
                .ok_or("usage: gi_heights <out dir>")?,
        );
        std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        let scene = engine_testkit::gi_scenes::height_walls();
        let size = scene.size;
        let reference = engine_testkit::gi_files::decode(include_bytes!(
            "../../testkit/references/gi/heights.visibility.bin"
        ))?;
        save(
            &out.join("reference.png"),
            size,
            visibility_image(
                &scene,
                &reference.iter().map(|&v| v as f64).collect::<Vec<_>>(),
            ),
        )?;
        let walled = columns(&scene, true);
        let open = columns(&scene, false);
        // `cost` as a second argument: only the costs.
        let only_cost = std::env::args().nth(2).as_deref() == Some("cost");
        let warp = engine_testkit::pixels::gpu(Rasterizer::Warp)?;
        let target = Target::new(&warp, size);
        let view = View {
            center: (64.0, 64.0),
            zoom: 1.0,
        };
        println!("accuracy on WARP, full scale, floor texels a texel or more from any column:");
        for (name, heights) in MODES.into_iter().filter(|_| !only_cost) {
            let mut renderer = Renderer::with_samples(&warp, 1)?;
            load(&warp, &mut renderer, &[&walled, &open], size);
            renderer.set_gi(Some(gi(heights, FULL)))?;
            let lit = irradiance(
                &warp,
                &mut renderer,
                &scene_of(&walled, size, view),
                size,
                &target,
            )?;
            let frame = block_on(read_rgba(&warp, &target))?;
            save(&out.join(format!("{name}-frame.png")), size, frame)?;
            let free = irradiance(
                &warp,
                &mut renderer,
                &scene_of(&open, size, view),
                size,
                &target,
            )?;
            let share: Vec<f64> = lit
                .iter()
                .zip(&free)
                .map(|(l, f)| {
                    if *f > 1e-9 {
                        (l / f).clamp(0.0, 1.0)
                    } else {
                        0.0
                    }
                })
                .collect();
            save(
                &out.join(format!("{name}-visibility.png")),
                size,
                visibility_image(&scene, &share),
            )?;
            let a = accuracy(&scene, &share, &reference);
            println!(
                "  {name}: mean error {:.3}; same side of a half {:.1}%; within 0.2 where clearly lit or shadowed {:.1}%",
                a.mean_error,
                100.0 * a.agree,
                100.0 * a.clear_agree
            );
            for ((wall, (g, r)), h) in ["right", "left", "below"]
                .iter()
                .zip(a.shadows)
                .zip([8, 16, 32])
            {
                println!("    shadow past the {h}-tall wall ({wall}): {g} texels, reference {r}");
            }
        }
        match real_gpu() {
            Ok(gpu) => {
                println!(
                    "cost on {}, Medium, 1920×1080 (median of 30 settled frames, 3 rounds):",
                    gpu.adapter.get_info().name
                );
                for round in 0..3 {
                    for (name, heights) in MODES {
                        let (ms, mib, passes) = cost(&gpu, heights, &walled, size)?;
                        println!("  round {round}, {name}: GI {ms:.2} ms, {mib:.1} MiB");
                        let list: Vec<String> = passes
                            .iter()
                            .map(|(l, ms)| format!("{l} {ms:.2}"))
                            .collect();
                        println!("    {}", list.join(", "));
                    }
                }
            }
            Err(e) => println!("no cost: {e}"),
        }
        Ok(())
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    match native::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {}
