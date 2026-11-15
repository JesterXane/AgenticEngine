//! The wanderer's rig on this machine's GPU, for review (`docs/design/bar-test.md`, step 3):
//! `cargo run -p bar-test --bin bar-test-shots --release [<folder>]` writes `wanderer-clips.png`,
//! a sheet of poses at 4x MSAA on the forest's night-sky colour, one row a clip: the rest pose
//! and idle at 0, 0.6, 1.2 and 1.8 s; the walk at eight even steps through its 0.8 s; the jump at
//! 0, 0.1, 0.2, 0.3 and 0.45 s; the land at 0, 0.08, 0.16, 0.28 and 0.4 s. Each tile is also
//! written alone (`wanderer-<clip>-<n>.png`), and the motion at 30 frames a second in `frames/`
//! (`idle-`, `walk-` and `jump-<n>.png`, the jump running into its land).

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    match native::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("bar-test-shots: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use bar_test::wanderer::{self, IDLE, JUMP, LAND, WALK};
    use engine_core::animation::ClipId;
    use engine_render::color::Color;
    use engine_render::gpu::{Gpu, Target, read_rgba};
    use engine_render::image::Image;
    use engine_render::renderer::Renderer;
    use engine_render::rig::{add_rig, add_slots};
    use engine_render::scene::{Pass, Scene, View};
    use engine_render::transform::Transform;
    use engine_render::wgpu;
    use std::future::Future;

    /// A tile's pose: the rest pose, or a clip at a time.
    type Tile = Option<(ClipId, f64)>;

    /// One tile: wide enough for the cape and a stride, tall enough for the jump's rise.
    const TILE: (f64, f64) = (300.0, 440.0);
    /// The rig's scale in the tiles: the wanderer about 330 tall.
    const SCALE: f64 = 0.36;
    /// The bible's night-sky colour, #040b17.
    fn sky() -> Color {
        Color::srgb8(4, 11, 23, 255)
    }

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

    pub fn run() -> Result<(), String> {
        let folder = std::env::args()
            .nth(1)
            .unwrap_or_else(|| "target/bar-test-shots".into());
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let gpu = device()?;
        println!("rendering on {}", gpu.adapter.get_info().name);
        let mut renderer = Renderer::with_samples(&gpu, 4)?;
        renderer.set_hdr(&gpu, false)?;
        wanderer::load(&gpu, &mut renderer)?;

        let skeleton = wanderer::skeleton();
        let slots = wanderer::slots();
        engine_core::slots::check_slots(&skeleton, &slots)?;
        let clips = wanderer::bone_clips();
        for clip in &clips {
            clip.check(&skeleton)?;
        }
        let mut scene = Scene::new();
        let mut at = Transform::at(TILE.0 * 0.5, TILE.1 - 24.0);
        at.scale = (SCALE, SCALE);
        let rig = add_rig(&mut scene, Pass::World, None, 1, at, &skeleton);
        add_slots(&mut scene, &rig, &slots, &[&wanderer::skin()]);
        scene.teleport_view(View::new((TILE.0 * 0.5, TILE.1 * 0.5), 1.0));

        let rest = skeleton.setup_pose();
        let rows: Vec<(&str, Vec<Tile>)> = vec![
            (
                "idle",
                [None]
                    .into_iter()
                    .chain([0.0, 0.6, 1.2, 1.8].map(|t| Some((IDLE, t))))
                    .collect(),
            ),
            (
                "walk",
                (0..8).map(|i| Some((WALK, f64::from(i) * 0.1))).collect(),
            ),
            (
                "jump",
                [0.0, 0.1, 0.2, 0.3, 0.45].map(|t| Some((JUMP, t))).to_vec(),
            ),
            (
                "land",
                [0.0, 0.08, 0.16, 0.28, 0.4]
                    .map(|t| Some((LAND, t)))
                    .to_vec(),
            ),
        ];
        let size = (TILE.0 as u32, TILE.1 as u32);
        let columns = rows.iter().map(|(_, r)| r.len()).max().unwrap_or(1) as u32;
        let sheet_size = (size.0 * columns, size.1 * rows.len() as u32);
        let mut sheet = vec![0u8; (sheet_size.0 * sheet_size.1 * 4) as usize];
        for (row, (name, tiles)) in rows.iter().enumerate() {
            for (column, tile) in tiles.iter().enumerate() {
                let pose = match tile {
                    None => rest.clone(),
                    Some((clip, time)) => wanderer::pose_at(&skeleton, &clips, *clip, *time),
                };
                for (node, local) in rig.bones.iter().zip(&pose.local) {
                    scene.teleport(*node, *local);
                }
                let target = Target::new(&gpu, size);
                let frame = scene.frame(1.0, TILE);
                renderer.render(&gpu, &frame, TILE, &target, sky());
                let rgba = block_on(read_rgba(&gpu, &target))?;
                let path = format!("{folder}/wanderer-{name}-{column}.png");
                std::fs::write(&path, Image::new(size, rgba.clone())?.encode_png()?)
                    .map_err(|e| e.to_string())?;
                for y in 0..size.1 {
                    let from = (y * size.0 * 4) as usize;
                    let to = (((row as u32 * size.1 + y) * sheet_size.0 + column as u32 * size.0)
                        * 4) as usize;
                    sheet[to..to + (size.0 * 4) as usize]
                        .copy_from_slice(&rgba[from..from + (size.0 * 4) as usize]);
                }
            }
        }
        let path = format!("{folder}/wanderer-clips.png");
        std::fs::write(&path, Image::new(sheet_size, sheet)?.encode_png()?)
            .map_err(|e| e.to_string())?;
        println!("{path}");

        // The motion, at 30 frames a second: the idle once round, the walk twice round, and a
        // jump (the root raised on a simple arc while airborne, for reading only: the arc is
        // gameplay's) into its land and back to rest.
        let frames = format!("{folder}/frames");
        std::fs::create_dir_all(&frames).map_err(|e| e.to_string())?;
        let fps = 30.0;
        let count = |seconds: f64| (seconds * fps).round() as u32;
        let (jump_len, air_hold, land_len, rest_hold) = (0.45, 0.25, 0.4, 0.3);
        let takeoff = 0.15;
        let airborne = jump_len - takeoff + air_hold;
        let rise = 60.0;
        let sequences: [(&str, u32); 3] = [
            ("idle", count(2.4)),
            ("walk", count(1.6)),
            ("jump", count(jump_len + air_hold + land_len + rest_hold)),
        ];
        for (name, n) in sequences {
            for i in 0..n {
                let t = f64::from(i) / fps;
                let (pose, lift) = match name {
                    "idle" => (wanderer::pose_at(&skeleton, &clips, IDLE, t), 0.0),
                    "walk" => (wanderer::pose_at(&skeleton, &clips, WALK, t % 0.8), 0.0),
                    _ => {
                        let air = t - takeoff;
                        let lift = if (0.0..airborne).contains(&air) {
                            let u = air / airborne;
                            4.0 * rise * u * (1.0 - u)
                        } else {
                            0.0
                        };
                        let pose = if t < jump_len + air_hold {
                            wanderer::pose_at(&skeleton, &clips, JUMP, t.min(jump_len))
                        } else if t < jump_len + air_hold + land_len {
                            wanderer::pose_at(&skeleton, &clips, LAND, t - jump_len - air_hold)
                        } else {
                            rest.clone()
                        };
                        (pose, lift)
                    }
                };
                for (node, local) in rig.bones.iter().zip(&pose.local) {
                    scene.teleport(*node, *local);
                }
                let mut root = at;
                root.translation.1 -= lift;
                scene.teleport(rig.root, root);
                let target = Target::new(&gpu, size);
                let frame = scene.frame(1.0, TILE);
                renderer.render(&gpu, &frame, TILE, &target, sky());
                let rgba = block_on(read_rgba(&gpu, &target))?;
                let path = format!("{frames}/{name}-{i:03}.png");
                std::fs::write(&path, Image::new(size, rgba)?.encode_png()?)
                    .map_err(|e| e.to_string())?;
            }
        }
        scene.teleport(rig.root, at);
        println!("{frames}");
        beetle(&gpu, &mut renderer, &folder)
    }

    /// One frame of `scene` in a tile of `size`, read back.
    fn shoot(
        gpu: &Gpu,
        renderer: &mut Renderer,
        scene: &mut Scene,
        size: (u32, u32),
    ) -> Result<Vec<u8>, String> {
        let tile = (f64::from(size.0), f64::from(size.1));
        let target = Target::new(gpu, size);
        let frame = scene.frame(1.0, tile);
        renderer.render(gpu, &frame, tile, &target, sky());
        block_on(read_rgba(gpu, &target))
    }

    /// Writes `rgba` (a tile of `size`) as a PNG at `path`.
    fn save(path: &str, size: (u32, u32), rgba: Vec<u8>) -> Result<(), String> {
        std::fs::write(path, Image::new(size, rgba)?.encode_png()?).map_err(|e| e.to_string())
    }

    /// The thorn-beetle (step 4): `thorn-beetle-clips.png`, one row a clip (the rest pose and idle
    /// at 0, 0.5, 1 and 1.5 s; the patrol at eight even steps through its 0.9 s; the turn at 0,
    /// 0.09, 0.18, 0.27 and 0.36 s), each tile also alone, and in `frames/` at 30 a second its idle
    /// once round (`beetle-idle-`) and a patrol (`beetle-patrol-`): two cycles carried right at
    /// the patrol speed, the turn, the root flipped, and two cycles back.
    fn beetle(gpu: &Gpu, renderer: &mut Renderer, folder: &str) -> Result<(), String> {
        use bar_test::thorn_beetle::{self as beetle, IDLE, PATROL, PATROL_SPEED, RIG, TURN};
        const TILE: (f64, f64) = (420.0, 260.0);
        const SCALE: f64 = 0.33;
        let size = (TILE.0 as u32, TILE.1 as u32);
        RIG.load(gpu, renderer)?;
        let skeleton = RIG.skeleton();
        let slots = RIG.slots();
        engine_core::slots::check_slots(&skeleton, &slots)?;
        let clips = beetle::bone_clips();
        for clip in &clips {
            clip.check(&skeleton)?;
        }
        let mut scene = Scene::new();
        let mut at = Transform::at(TILE.0 * 0.5, TILE.1 - 20.0);
        at.scale = (SCALE, SCALE);
        let rig = add_rig(&mut scene, Pass::World, None, 1, at, &skeleton);
        add_slots(&mut scene, &rig, &slots, &[&RIG.skin()]);
        scene.teleport_view(View::new((TILE.0 * 0.5, TILE.1 * 0.5), 1.0));

        let rest = skeleton.setup_pose();
        let rows: Vec<(&str, Vec<Tile>)> = vec![
            (
                "idle",
                [None]
                    .into_iter()
                    .chain([0.0, 0.5, 1.0, 1.5].map(|t| Some((IDLE, t))))
                    .collect(),
            ),
            (
                "patrol",
                (0..8)
                    .map(|i| Some((PATROL, f64::from(i) * 0.9 / 8.0)))
                    .collect(),
            ),
            (
                "turn",
                [0.0, 0.09, 0.18, 0.27, 0.36]
                    .map(|t| Some((TURN, t)))
                    .to_vec(),
            ),
        ];
        let columns = rows.iter().map(|(_, r)| r.len()).max().unwrap_or(1) as u32;
        let sheet_size = (size.0 * columns, size.1 * rows.len() as u32);
        let mut sheet = vec![0u8; (sheet_size.0 * sheet_size.1 * 4) as usize];
        for (row, (name, tiles)) in rows.iter().enumerate() {
            for (column, tile) in tiles.iter().enumerate() {
                let pose = match tile {
                    None => rest.clone(),
                    Some((clip, time)) => beetle::pose_at(&skeleton, &clips, *clip, *time),
                };
                for (node, local) in rig.bones.iter().zip(&pose.local) {
                    scene.teleport(*node, *local);
                }
                let rgba = shoot(gpu, renderer, &mut scene, size)?;
                for y in 0..size.1 {
                    let from = (y * size.0 * 4) as usize;
                    let to = (((row as u32 * size.1 + y) * sheet_size.0 + column as u32 * size.0)
                        * 4) as usize;
                    sheet[to..to + (size.0 * 4) as usize]
                        .copy_from_slice(&rgba[from..from + (size.0 * 4) as usize]);
                }
                save(
                    &format!("{folder}/thorn-beetle-{name}-{column}.png"),
                    size,
                    rgba,
                )?;
            }
        }
        let path = format!("{folder}/thorn-beetle-clips.png");
        save(&path, sheet_size, sheet)?;
        println!("{path}");

        let frames = format!("{folder}/frames");
        let fps = 30.0;
        let walk = 1.8;
        let turn = beetle::CLIPS[TURN.0 as usize].1;
        let travel = PATROL_SPEED * SCALE * walk;
        let start = TILE.0 * 0.5 - travel * 0.5;
        let idle = (beetle::CLIPS[IDLE.0 as usize].1 * fps).round() as u32;
        for i in 0..idle {
            let pose = beetle::pose_at(&skeleton, &clips, IDLE, f64::from(i) / fps);
            for (node, local) in rig.bones.iter().zip(&pose.local) {
                scene.teleport(*node, *local);
            }
            let rgba = shoot(gpu, renderer, &mut scene, size)?;
            save(&format!("{frames}/beetle-idle-{i:03}.png"), size, rgba)?;
        }
        let count = ((2.0 * walk + turn) * fps).round() as u32;
        for i in 0..count {
            let t = f64::from(i) / fps;
            let mut root = at;
            let pose = if t < walk {
                root.translation.0 = start + PATROL_SPEED * SCALE * t;
                beetle::pose_at(&skeleton, &clips, PATROL, t % 0.9)
            } else if t < walk + turn {
                root.translation.0 = start + travel;
                beetle::pose_at(&skeleton, &clips, TURN, t - walk)
            } else {
                let back = t - walk - turn;
                root.translation.0 = start + travel - PATROL_SPEED * SCALE * back;
                root.scale.0 = -SCALE;
                beetle::pose_at(&skeleton, &clips, PATROL, back % 0.9)
            };
            for (node, local) in rig.bones.iter().zip(&pose.local) {
                scene.teleport(*node, *local);
            }
            scene.teleport(rig.root, root);
            let rgba = shoot(gpu, renderer, &mut scene, size)?;
            save(&format!("{frames}/beetle-patrol-{i:03}.png"), size, rgba)?;
        }
        println!("{frames}/beetle-*");
        Ok(())
    }
}
