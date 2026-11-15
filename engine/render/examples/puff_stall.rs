//! Throwaway (track G, the first-hit stall): times each frame of a scene set up like
//! harvest-1621's hunt (4× MSAA, HDR, its three layer groups), first without particles, then with
//! the cartoon puff (outlined blob art) added, then a second puff later. Prints each frame's
//! CPU time in `render`, its GPU wait, and the renderer's pipeline count.
//!
//! `cargo run -p engine-render --example puff_stall --release -- [dot|sprite|warm] [fxc|dxc:<path>]`
//!
//! Or `-- hlsl <wgsl in> <entry> <vertex|fragment> <hlsl out>` writes naga's HLSL for one entry
//! point, to time FXC alone (`fxc /T vs_5_1 /E vs`) on a shader the renderer dumped.

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use engine_render::atlas::AtlasBuilder;
    use engine_render::color::Color;
    use engine_render::gpu::{Gpu, Target, read_rgba};
    use engine_render::groups::LayerGroup;
    use engine_render::image::Image;
    use engine_render::particles::{Emitter, ParticleArt};
    use engine_render::renderer::Renderer;
    use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
    use engine_render::spectacle::{Place, Puff, puff};
    use engine_render::transform::Transform;
    use engine_render::wgpu;
    use engine_testkit::pixels::block_on;
    use std::time::Instant;

    const SIZE: (u32, u32) = (1280, 720);
    const WHITE: TextureId = TextureId(931);
    const BLOB: TextureId = TextureId(932);
    const BLOB_SIZE: u32 = 64;
    const SKY: i32 = -30;
    const GROUND: i32 = -25;
    const STANDING: i32 = -1;
    const DT: f64 = 1.0 / 60.0;

    fn groups() -> Vec<LayerGroup> {
        let mut sky = LayerGroup::new(SKY..=SKY);
        sky.parallax = (0.0, 0.0);
        let ground = LayerGroup::new(GROUND..=GROUND);
        let mut standing = LayerGroup::new(STANDING..=STANDING);
        standing.depth = Some(0.0);
        standing.billboard = true;
        vec![sky, ground, standing]
    }

    fn sprite(scene: &mut Scene, layer: i32, at: (f64, f64), size: (f64, f64), tint: Color) {
        scene.add(
            Pass::World,
            None,
            layer,
            Visual::Sprite(Sprite {
                texture: WHITE,
                source: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 4.0,
                    height: 4.0,
                },
                size,
                anchor: (0.5, 1.0),
                tint,
            }),
            Transform::at(at.0, at.1),
        );
    }

    fn base() -> Scene {
        let mut scene = Scene::default();
        scene.teleport_view(View::new((640.0, 360.0), 1.0));
        sprite(
            &mut scene,
            SKY,
            (640.0, 400.0),
            (1400.0, 420.0),
            Color::srgb8(135, 196, 235, 255),
        );
        sprite(
            &mut scene,
            GROUND,
            (640.0, 760.0),
            (1400.0, 380.0),
            Color::srgb8(128, 92, 58, 255),
        );
        for i in 0..12 {
            let x = 60.0 + 100.0 * f64::from(i);
            sprite(
                &mut scene,
                STANDING,
                (x, 520.0),
                (40.0, 160.0),
                Color::srgb8(40, 90, 40, 255),
            );
        }
        scene
    }

    fn blob() -> Image {
        let n = BLOB_SIZE as usize;
        let c = n as f64 / 2.0;
        let mut rgba = vec![0u8; 4 * n * n];
        for y in 0..n {
            for x in 0..n {
                let (dx, dy) = (x as f64 + 0.5 - c, y as f64 + 0.5 - c);
                if dx * dx + dy * dy < (c - 1.0) * (c - 1.0) {
                    rgba[4 * (y * n + x)..4 * (y * n + x) + 4]
                        .copy_from_slice(&[255, 255, 255, 255]);
                }
            }
        }
        Image::new((BLOB_SIZE, BLOB_SIZE), rgba).expect("sized")
    }

    fn hit(scene: &mut Scene, at: (f64, f64), now: f64, dot: bool) {
        let art = if dot {
            ParticleArt::Dot
        } else {
            ParticleArt::Sprite {
                texture: BLOB,
                source: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: f64::from(BLOB_SIZE),
                    height: f64::from(BLOB_SIZE),
                },
            }
        };
        puff(
            scene,
            Place::world(at, STANDING),
            now,
            &Puff {
                size: 90.0,
                art,
                ..Puff::default()
            },
        );
    }

    fn device(compiler: wgpu::Dx12Compiler) -> Result<Gpu, String> {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::DX12;
        desc.backend_options.dx12.shader_compiler = compiler;
        let instance = wgpu::Instance::new(desc);
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .map_err(|e| format!("no GPU adapter: {e}"))?;
        block_on(Gpu::new(adapter))
    }

    pub fn run() -> Result<(), String> {
        let args: Vec<String> = std::env::args().collect();
        let mode = args.get(1).map_or("sprite", String::as_str).to_string();
        if mode == "hlsl" {
            // hlsl <wgsl in> <entry> <vertex|fragment> <hlsl out>
            use wgpu::naga;
            let src = std::fs::read_to_string(&args[2]).map_err(|e| e.to_string())?;
            let module = naga::front::wgsl::parse_str(&src).map_err(|e| e.emit_to_string(&src))?;
            let info = naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .map_err(|e| format!("{e:?}"))?;
            let stage = if args[4] == "vertex" {
                naga::ShaderStage::Vertex
            } else {
                naga::ShaderStage::Fragment
            };
            let options = naga::back::hlsl::Options {
                shader_model: naga::back::hlsl::ShaderModel::V5_1,
                fake_missing_bindings: true,
                ..Default::default()
            };
            let pipeline = naga::back::hlsl::PipelineOptions {
                entry_point: Some((stage, args[3].clone())),
            };
            let mut out = String::new();
            naga::back::hlsl::Writer::new(&mut out, &options, &pipeline)
                .write(&module, &info, None)
                .map_err(|e| format!("{e:?}"))?;
            std::fs::write(&args[5], out).map_err(|e| e.to_string())?;
            return Ok(());
        }
        let compiler = match args.get(2).map(String::as_str) {
            None | Some("fxc") => wgpu::Dx12Compiler::Fxc,
            Some(s) if s.starts_with("dxc:") => wgpu::Dx12Compiler::DynamicDxc {
                dxc_path: s[4..].to_string(),
            },
            Some(s) => return Err(format!("unknown compiler {s}")),
        };
        let t = Instant::now();
        let gpu = device(compiler.clone())?;
        println!(
            "device on {} ({:?}), {compiler:?}: {:.1} ms",
            gpu.adapter.get_info().name,
            gpu.adapter.get_info().backend,
            t.elapsed().as_secs_f64() * 1e3
        );
        let t = Instant::now();
        let mut renderer = Renderer::with_samples(&gpu, 4)?;
        println!(
            "renderer made: {:.1} ms, {} pipelines, hdr {}, motion blur {}",
            t.elapsed().as_secs_f64() * 1e3,
            renderer.pipeline_count(),
            renderer.hdr(),
            renderer.motion_blur()
        );
        let mut atlas = AtlasBuilder::new(2);
        atlas.add(WHITE, Image::new((4, 4), vec![255; 64])?);
        atlas.add(BLOB, blob());
        renderer.load_atlas(&gpu, &atlas)?;
        renderer.set_groups(groups())?;
        if args.iter().any(|a| a == "compile") {
            let t = Instant::now();
            renderer.compile_pipelines(&gpu);
            println!(
                "compile_pipelines: {:.1} ms, {} pipelines",
                t.elapsed().as_secs_f64() * 1e3,
                renderer.pipeline_count()
            );
        }
        let target = Target::new(&gpu, SIZE);
        let viewport = (SIZE.0 as f64, SIZE.1 as f64);
        let mut scene = base();
        let dot = mode == "dot";
        let mut time = 0.0;
        for i in 0..90 {
            time += DT;
            if mode == "warm" && i == 5 {
                // A tiny particle emitter far off screen, once, as a warm-up would.
                scene.add(
                    Pass::World,
                    None,
                    STANDING,
                    Visual::Particles(Emitter::new(1, 1.0, 0.1)),
                    Transform::at(-5000.0, -5000.0),
                );
            }
            if i == 30 {
                hit(&mut scene, (400.0, 480.0), time, dot);
            }
            if i == 60 {
                hit(&mut scene, (800.0, 480.0), time, dot);
            }
            scene.teleport_time(time);
            let frame = scene.frame(1.0, viewport);
            let before = renderer.pipeline_count();
            let t = Instant::now();
            let stats =
                renderer.render(&gpu, &frame, viewport, &target, Color::srgb8(0, 0, 0, 255));
            let cpu = t.elapsed().as_secs_f64() * 1e3;
            let t = Instant::now();
            let _ = block_on(read_rgba(&gpu, &target))?;
            let wait = t.elapsed().as_secs_f64() * 1e3;
            let made = renderer.pipeline_count() - before;
            if i < 3 || made > 0 || cpu > 20.0 || (28..34).contains(&i) || (58..63).contains(&i) {
                println!(
                    "frame {i:2}: render {cpu:8.1} ms, gpu+readback {wait:6.1} ms, \
                     pipelines +{made} = {}, draws {}",
                    renderer.pipeline_count(),
                    stats.draws
                );
            }
        }
        println!("pipelines frames made: {}", renderer.frame_pipelines());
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
