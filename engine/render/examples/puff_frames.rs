//! Throwaway: real renders of the cartoon puff preset (`DECISIONS.md`, 2026-11-13, "Track G, a
//! cartoon puff preset in the particles") at six moments, beside harvest-1621's softened
//! explosion (its settings as of Nov 13) at the same moments, over a mid-brown ground and a
//! sky-blue sky, on the machine's GPU. Writes each frame and a contact sheet (puff above,
//! explosion below).
//!
//! `cargo run -p engine-render --example puff_frames --release -- <out dir>`

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use engine_render::atlas::AtlasBuilder;
    use engine_render::color::Color;
    use engine_render::gpu::{Gpu, Target, read_rgba};
    use engine_render::image::Image;
    use engine_render::particles::{Emitter, Spawn, Window};
    use engine_render::renderer::Renderer;
    use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
    use engine_render::spectacle::{Explosion, Place, Puff, explosion, puff};
    use engine_render::transform::Transform;
    use engine_render::wgpu;
    use engine_testkit::pixels::block_on;

    const SIZE: (u32, u32) = (400, 300);
    const WHITE: TextureId = TextureId(931);
    const TIMES: [f64; 6] = [0.0, 0.05, 0.1, 0.25, 0.5, 0.8];
    const NOW: f64 = 1.0;
    /// Where it goes off, and the ground's top.
    const AT: (f64, f64) = (200.0, 170.0);
    const GROUND: f64 = 215.0;
    /// harvest-1621's small-animal puff size.
    const PUFF_SIZE: f64 = 110.0;

    /// harvest-1621's softened explosion (`src/bow_look.rs`, `puff`).
    fn softened(size: f64) -> Explosion {
        Explosion {
            seed: 0x9f_0000,
            size,
            hot: Color::linear(1.0, 0.98, 0.92, 1.0),
            cool: Color::linear(0.85, 0.66, 0.42, 1.0),
            sparks: 24,
            embers: 12,
            floor: None,
            smoke: false,
            lights: 0,
            trauma: 0.0,
            flash: 0.0,
            hitstop: 0.0,
        }
    }

    /// harvest-1621's white cloud beside it (`src/bow_look.rs`, `cloud`).
    fn cloud(size: f64, now: f64) -> Emitter {
        Emitter {
            spawn: Spawn::Box {
                size: (size * 0.3, size * 0.3),
            },
            velocity: (0.0, 0.0 - size * 1.6),
            spread: std::f64::consts::PI,
            speed_spread: 0.6,
            drag: 4.0,
            size: (size * 0.35, size * 0.7),
            color: (
                Color::linear(1.0, 1.0, 0.97, 0.95),
                Color::linear(0.95, 0.9, 0.8, 0.0),
            ),
            window: Some(Window {
                start: now,
                duration: 0.05,
            }),
            ..Emitter::new(0x9f_0001, 18.0 / 0.05, 0.7)
        }
    }

    fn scene(cartoon: bool, time: f64) -> Scene {
        let mut scene = Scene::default();
        scene.teleport_view(View::new((SIZE.0 as f64 / 2.0, SIZE.1 as f64 / 2.0), 1.0));
        scene.add(
            Pass::World,
            None,
            -1,
            Visual::Sprite(Sprite {
                texture: WHITE,
                source: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 4.0,
                    height: 4.0,
                },
                size: (SIZE.0 as f64 + 40.0, SIZE.1 as f64),
                anchor: (0.0, 0.0),
                tint: Color::srgb8(128, 92, 58, 255),
            }),
            Transform::at(-20.0, GROUND),
        );
        let place = Place::world(AT, 0);
        if cartoon {
            puff(
                &mut scene,
                place,
                NOW,
                &Puff {
                    size: PUFF_SIZE,
                    ..Puff::default()
                },
            );
        } else {
            let shown = explosion(&mut scene, place, NOW, &softened(PUFF_SIZE));
            scene.add(
                Pass::World,
                Some(shown.nodes[0]),
                0,
                Visual::Particles(cloud(PUFF_SIZE, NOW)),
                Transform::IDENTITY,
            );
        }
        scene.teleport_time(time);
        scene
    }

    fn device() -> Result<Gpu, String> {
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

    pub fn run() -> Result<(), String> {
        let out = std::path::PathBuf::from(
            std::env::args()
                .nth(1)
                .ok_or("usage: puff_frames <out dir>")?,
        );
        std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        let gpu = device()?;
        println!("rendering on {}", gpu.adapter.get_info().name);
        let mut renderer = Renderer::with_samples(&gpu, 4)?;
        let mut atlas = AtlasBuilder::new(2);
        atlas.add(WHITE, Image::new((4, 4), vec![255; 64])?);
        renderer.load_atlas(&gpu, &atlas)?;
        let target = Target::new(&gpu, SIZE);
        let viewport = (SIZE.0 as f64, SIZE.1 as f64);
        let sky = Color::srgb8(135, 196, 235, 255);
        let (w, h) = (SIZE.0 as usize, SIZE.1 as usize);
        let cols = TIMES.len();
        let mut sheet = vec![0u8; 4 * w * cols * h * 2];
        for (row, (cartoon, name)) in [(true, "puff"), (false, "explosion")].iter().enumerate() {
            for (col, t) in TIMES.iter().enumerate() {
                let scene = scene(*cartoon, NOW + t);
                let frame = scene.frame(1.0, viewport);
                renderer.render(&gpu, &frame, viewport, &target, sky);
                let rgba = block_on(read_rgba(&gpu, &target))?;
                for y in 0..h {
                    let from = 4 * y * w;
                    let to = 4 * ((row * h + y) * w * cols + col * w);
                    sheet[to..to + 4 * w].copy_from_slice(&rgba[from..from + 4 * w]);
                }
                let path = out.join(format!("{name}-{t:.2}s.png"));
                std::fs::write(&path, Image::new(SIZE, rgba)?.encode_png()?)
                    .map_err(|e| e.to_string())?;
                println!("{}", path.display());
            }
        }
        let path = out.join("sheet.png");
        let png = Image::new((SIZE.0 * cols as u32, SIZE.1 * 2), sheet)?.encode_png()?;
        std::fs::write(&path, png).map_err(|e| e.to_string())?;
        println!("{}", path.display());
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
