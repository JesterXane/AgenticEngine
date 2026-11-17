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
        std::fs::create_dir_all(format!("{folder}/frames")).map_err(|e| e.to_string())?;
        let gpu = device()?;
        println!("rendering on {}", gpu.adapter.get_info().name);
        // `play` or `lose` as the second argument draws only that scripted run of the vignette.
        match std::env::args().nth(2).as_deref() {
            Some("play") => return play(&gpu, &folder, false, false),
            Some("lose") => return play(&gpu, &folder, true, false),
            Some("listen") => return play(&gpu, &folder, false, true),
            Some("time") => return time(&gpu),
            Some("measure") => return measure(&gpu),
            Some("stills") => return stills(&gpu, &folder),
            Some("figure") => return figure(&gpu, &folder),
            _ => {}
        }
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
        beetle(&gpu, &mut renderer, &folder)?;
        giant(&gpu, &mut renderer, &folder)
    }

    /// The vignette (step 6) played by a script, as the window would play it at 60 steps a second,
    /// every third step drawn at half size into `frames/play-<n>.png` (20 a second): walk right,
    /// a jump on the floor, onto the ledge, a jump along it, off its end, on to the end wall, where
    /// it stands still before the giant for the ending. With
    /// `lose` (into `frames/lose-<n>.png`) it climbs onto the ledge and stands in the beetle's
    /// path until its lives are gone and the vignette restarts.
    /// `play`'s run through the vignette's mixer (step 7), drawing nothing: the engine's own
    /// graph at 48 kHz, drained, rendered a step's 800 frames and reported each step as the host
    /// does on its audio thread, into `listen.wav`, with each change of the score's section and
    /// the graph's counters printed.
    struct Listener {
        graph: engine_audio::Graph,
        consumer: engine_audio::Consumer,
        writer: engine_audio::ReportWriter,
        reader: engine_audio::ReportReader,
        report: engine_audio::Report,
        audio: bar_test::sound::Audio,
        samples: Vec<f32>,
        section: Option<String>,
        underruns: u64,
    }

    const LISTEN_RATE: u32 = 48_000;

    impl Listener {
        fn new() -> Result<Listener, String> {
            let config = bar_test::sound::config();
            let (producer, consumer) = engine_audio::command_queue(16_384);
            let graph =
                engine_audio::Graph::new(&config, LISTEN_RATE).map_err(|e| format!("{e:?}"))?;
            let (writer, reader) = engine_audio::report_channel(graph.layout().music_count());
            let audio =
                bar_test::sound::Audio::new(engine_audio::Sender::new(producer), LISTEN_RATE)?;
            Ok(Listener {
                graph,
                consumer,
                writer,
                reader,
                report: engine_audio::Report::default(),
                audio,
                samples: Vec::new(),
                section: None,
                underruns: 0,
            })
        }

        fn step(&mut self, game: &bar_test::vignette::Vignette, step: u64) {
            for heard in &game.heard {
                println!("step {step}: {:?}", heard.sound);
            }
            self.step_quiet(game, step);
        }

        /// The sound's step and the graph's render, printing only changes of section and
        /// underruns.
        fn step_quiet(&mut self, game: &bar_test::vignette::Vignette, step: u64) {
            let x = game.camera.position().0;
            self.audio.step(&game.heard, step, x, game.danger());
            self.graph.drain(&mut self.consumer);
            let mut block = vec![0.0f32; (LISTEN_RATE / 60) as usize * 2];
            self.graph.render(&mut block);
            self.samples.extend(block);
            self.graph.report(&mut self.writer);
            self.reader.read(&mut self.report);
            if let Some([a, b]) = self.audio.players() {
                self.audio.set_clock(engine_audio::Clock {
                    now: self.report.frame,
                    taken: [self.report.taken(a), self.report.taken(b)],
                });
            }
            if self.report.stats.music_underruns != self.underruns {
                self.underruns = self.report.stats.music_underruns;
                println!("step {step}: a music player's ring ran dry");
            }
            let section = self.audio.section().map(str::to_string);
            if section != self.section {
                println!(
                    "step {step} ({:.2} s): the score's section {:?}, danger {:.2}",
                    step as f64 / 60.0,
                    section,
                    game.danger()
                );
                self.section = section;
            }
        }

        /// The render as a 16-bit stereo WAV at `path`, and the graph's counters.
        fn finish(&self, path: &str) -> Result<(), String> {
            let data: Vec<u8> = self
                .samples
                .iter()
                .flat_map(|&s| engine_audio::sample_to_i16(s).to_le_bytes())
                .collect();
            let mut wav = Vec::with_capacity(44 + data.len());
            wav.extend(b"RIFF");
            wav.extend((36 + data.len() as u32).to_le_bytes());
            wav.extend(b"WAVEfmt ");
            wav.extend(16u32.to_le_bytes());
            wav.extend(1u16.to_le_bytes());
            wav.extend(2u16.to_le_bytes());
            wav.extend(LISTEN_RATE.to_le_bytes());
            wav.extend((LISTEN_RATE * 4).to_le_bytes());
            wav.extend(4u16.to_le_bytes());
            wav.extend(16u16.to_le_bytes());
            wav.extend(b"data");
            wav.extend((data.len() as u32).to_le_bytes());
            wav.extend(data);
            std::fs::write(path, wav).map_err(|e| e.to_string())?;
            println!("{path}; the graph's counters: {:?}", self.report.stats);
            Ok(())
        }
    }

    fn play(gpu: &Gpu, folder: &str, lose: bool, listen: bool) -> Result<(), String> {
        use bar_test::vignette::{self, Action, VIEW, Vignette};
        use engine_platform::input::{ActionMap, InputEvent, Key};
        // HDR, as the window draws it: the lantern's light and the bloom need it.
        let mut renderer = Renderer::with_samples(gpu, 4)?;
        renderer.set_hdr(gpu, true)?;
        vignette::load(gpu, &mut renderer)?;
        let mut map: ActionMap<Action> = ActionMap::new();
        vignette::bind(&mut map);
        let mut game = Vignette::new();
        let size = ((VIEW.0 * 0.5) as u32, (VIEW.1 * 0.5) as u32);
        let frames = format!("{folder}/frames");
        // The script reacts to the game, as a player would: it holds right, jumps once when it is
        // stopped against a step (and, in `play`, once more to clear the beetle when near it),
        // and lets go on the mound's top (`lose`, to stand in the beetle's way) or before the
        // giant (`play`, for the ending).
        use bar_test::vignette::{END, FLOOR, HERO_SIZE};
        let name = if lose { "lose" } else { "play" };
        let (mut holding, mut jump_held, mut jumped_beetle) = (false, 0u32, false);
        let mut listener = if listen { Some(Listener::new()?) } else { None };
        // Listening runs on through the ending's bow and fade.
        let steps: u32 = if listen { 1_500 } else { 1_200 };
        for step in 0..steps {
            let hero = &game.hero;
            let blocked = holding && hero.on_ground && hero.vel.0.abs() < 1.0 && step > 40;
            let beetle_ahead = {
                let (body, _) = game.beetle.body(&game.ground);
                let gap = body.0 - (hero.pos.0 + HERO_SIZE.0);
                (0.0..90.0).contains(&gap)
            };
            let on_mound = hero.on_ground && hero.pos.1 + HERO_SIZE.1 < FLOOR - 120.0;
            let wants_hold = if lose {
                step >= 10 && !on_mound
            } else {
                step >= 10 && hero.pos.0 + HERO_SIZE.0 < END - 60.0
            };
            if wants_hold != holding {
                holding = wants_hold;
                map.handle(if holding {
                    InputEvent::KeyDown {
                        key: Key::ArrowRight,
                        repeat: false,
                    }
                } else {
                    InputEvent::KeyUp {
                        key: Key::ArrowRight,
                    }
                });
            }
            let jump_beetle = !lose && !jumped_beetle && beetle_ahead && hero.on_ground;
            if jump_held == 0 && (blocked || jump_beetle) {
                jumped_beetle |= jump_beetle;
                jump_held = 12;
                map.handle(InputEvent::KeyDown {
                    key: Key::Space,
                    repeat: false,
                });
            } else if jump_held > 0 {
                jump_held -= 1;
                if jump_held == 0 {
                    map.handle(InputEvent::KeyUp { key: Key::Space });
                }
            }
            game.step(&map.take_step());
            if let Some(listener) = &mut listener {
                listener.step(&game, u64::from(step) + 1);
                continue;
            }
            if step % 3 == 2 {
                let target = Target::new(gpu, size);
                let frame = game.scene.frame(1.0, VIEW);
                renderer.render(gpu, &frame, VIEW, &target, vignette::sky());
                let rgba = block_on(read_rgba(gpu, &target))?;
                save(&format!("{frames}/{name}-{:03}.png", step / 3), size, rgba)?;
            }
        }
        if let Some(listener) = &listener {
            return listener.finish(&format!("{folder}/listen.wav"));
        }
        println!("{frames}/{name}-*");
        Ok(())
    }

    /// Where a frame's time goes, for the frame rate: `play`'s scripted run, each step's game,
    /// sound (through the mixer, as `listen`) and a frame (HDR, read back so the GPU's work is
    /// counted) timed apart; the mean and the worst of each, and the GPU's passes. After `time`:
    /// the MSAA samples (default 4), the output's size as a multiple of the 1920 by 1080 view
    /// (default 1; 2 is a 4K screen), and the layer groups' scales, comma-separated (default the
    /// vignette's). Steps 120, 600 and 880's frames are saved as
    /// `target/bar-test-shots/time-<step>.png`, to see what was timed.
    fn time(gpu: &Gpu) -> Result<(), String> {
        use bar_test::vignette::{self, Action, END, HERO_SIZE, VIEW, Vignette};
        use engine_platform::input::{ActionMap, InputEvent, Key};
        use std::time::Instant;
        let arg = |n: usize| std::env::args().nth(n);
        let samples: u32 = arg(3).and_then(|a| a.parse().ok()).unwrap_or(4);
        let out: f64 = arg(4).and_then(|a| a.parse().ok()).unwrap_or(1.0);
        let mut renderer = Renderer::with_samples(gpu, samples)?;
        renderer.set_hdr(gpu, true)?;
        vignette::load(gpu, &mut renderer)?;
        if let Some(scales) = arg(5) {
            let mut groups = vignette::groups();
            for (group, scale) in groups.iter_mut().zip(scales.split(',')) {
                group.scale = scale.parse().map_err(|e| format!("{scale}: {e}"))?;
            }
            renderer.set_groups(groups)?;
        }
        println!(
            "{samples}x MSAA, output {out}x the view, groups {:?}",
            arg(5)
        );
        let mut map: ActionMap<Action> = ActionMap::new();
        vignette::bind(&mut map);
        let mut game = Vignette::new();
        let mut listener = Listener::new()?;
        renderer.set_gpu_timing(true);
        let mut gpu_times: Vec<engine_render::renderer::GpuTimings> = Vec::new();
        let size = ((VIEW.0 * out) as u32, (VIEW.1 * out) as u32);
        let target = Target::new(gpu, size);
        let mut times = [Vec::new(), Vec::new(), Vec::new()];
        let mut holding = false;
        let mut jump_held = 0u32;
        for step in 0..900u32 {
            let hero = &game.hero;
            let blocked = holding && hero.on_ground && hero.vel.0.abs() < 1.0 && step > 40;
            let wants_hold = step >= 10 && hero.pos.0 + HERO_SIZE.0 < END - 60.0;
            if wants_hold != holding {
                holding = wants_hold;
                map.handle(if holding {
                    InputEvent::KeyDown {
                        key: Key::ArrowRight,
                        repeat: false,
                    }
                } else {
                    InputEvent::KeyUp {
                        key: Key::ArrowRight,
                    }
                });
            }
            if jump_held == 0 && blocked {
                jump_held = 12;
                map.handle(InputEvent::KeyDown {
                    key: Key::Space,
                    repeat: false,
                });
            } else if jump_held > 0 {
                jump_held -= 1;
                if jump_held == 0 {
                    map.handle(InputEvent::KeyUp { key: Key::Space });
                }
            }
            let t = Instant::now();
            game.step(&map.take_step());
            times[0].push(t.elapsed().as_secs_f64() * 1000.0);
            let t = Instant::now();
            listener.step_quiet(&game, u64::from(step) + 1);
            times[1].push(t.elapsed().as_secs_f64() * 1000.0);
            if step % 10 == 0 {
                let t = Instant::now();
                let frame = game.scene.frame(1.0, VIEW);
                renderer.render(gpu, &frame, VIEW, &target, vignette::sky());
                let rgba = block_on(read_rgba(gpu, &target))?;
                times[2].push(t.elapsed().as_secs_f64() * 1000.0);
                gpu_times.extend(renderer.take_gpu_timings());
                if [120, 600, 880].contains(&step) {
                    save(
                        &format!("target/bar-test-shots/time-{step}.png"),
                        size,
                        rgba,
                    )?;
                }
            }
        }
        // The GPU's passes, averaged over the frames timed after the first few.
        let late: Vec<_> = gpu_times.iter().skip(5).collect();
        if let Some(first) = late.first() {
            let n = late.len() as f64;
            let frame = late.iter().map(|g| g.frame_ms).sum::<f64>() / n;
            println!("GPU frame: mean {frame:.2} ms over {} frames", late.len());
            for (label, _) in &first.passes {
                let ms = late
                    .iter()
                    .map(|g| {
                        g.passes
                            .iter()
                            .filter(|(l, _)| l == label)
                            .map(|(_, v)| v)
                            .sum::<f64>()
                    })
                    .sum::<f64>()
                    / n;
                println!("  {label}: {ms:.2} ms");
            }
        } else {
            println!("no GPU timings (the adapter has no timestamps here)");
        }
        for (name, t) in ["game step", "sound step", "frame"].iter().zip(&times) {
            let mean = t.iter().sum::<f64>() / t.len() as f64;
            let worst = t.iter().fold(0.0f64, |m, &v| m.max(v));
            println!(
                "{name}: mean {mean:.2} ms, worst {worst:.2} ms over {}",
                t.len()
            );
        }
        Ok(())
    }

    /// The scripted run `play` draws, as inputs: hold right; jump when stopped against a step or
    /// once when the beetle is just ahead; let go before the giant, for the ending.
    struct Script {
        holding: bool,
        jump_held: u32,
        jumped_beetle: bool,
    }

    impl Script {
        fn new() -> Script {
            Script {
                holding: false,
                jump_held: 0,
                jumped_beetle: false,
            }
        }

        fn input(
            &mut self,
            game: &bar_test::vignette::Vignette,
            map: &mut engine_platform::input::ActionMap<bar_test::vignette::Action>,
            step: u32,
        ) {
            use bar_test::vignette::{END, HERO_SIZE};
            use engine_platform::input::{InputEvent, Key};
            let hero = &game.hero;
            let blocked = self.holding && hero.on_ground && hero.vel.0.abs() < 1.0 && step > 40;
            let beetle_ahead = {
                let (body, _) = game.beetle.body(&game.ground);
                (0.0..90.0).contains(&(body.0 - (hero.pos.0 + HERO_SIZE.0)))
            };
            let wants_hold = step >= 10 && hero.pos.0 + HERO_SIZE.0 < END - 60.0;
            if wants_hold != self.holding {
                self.holding = wants_hold;
                map.handle(if wants_hold {
                    InputEvent::KeyDown {
                        key: Key::ArrowRight,
                        repeat: false,
                    }
                } else {
                    InputEvent::KeyUp {
                        key: Key::ArrowRight,
                    }
                });
            }
            let jump_beetle = !self.jumped_beetle && beetle_ahead && hero.on_ground;
            if self.jump_held == 0 && (blocked || jump_beetle) {
                self.jumped_beetle |= jump_beetle;
                self.jump_held = 12;
                map.handle(InputEvent::KeyDown {
                    key: Key::Space,
                    repeat: false,
                });
            } else if self.jump_held > 0 {
                self.jump_held -= 1;
                if self.jump_held == 0 {
                    map.handle(InputEvent::KeyUp { key: Key::Space });
                }
            }
        }
    }

    /// The comparison page's stills (`docs/design/bar-test.md`, step 9): the scripted run drawn as
    /// the window draws it (1920 by 1080, 1x MSAA, HDR), saved at its moments as
    /// `<folder>/still-<step>.png`: the opening, the climb to the mound, the jump over the beetle,
    /// the giant waking, the giant following the wanderer, and the bow.
    fn stills(gpu: &Gpu, folder: &str) -> Result<(), String> {
        use bar_test::vignette::{self, Action, VIEW, Vignette};
        use engine_platform::input::ActionMap;
        const AT: [u32; 9] = [120, 330, 385, 420, 820, 900, 990, 1100, 1240];
        let mut renderer = Renderer::with_samples(gpu, 1)?;
        renderer.set_hdr(gpu, true)?;
        vignette::load(gpu, &mut renderer)?;
        let mut map: ActionMap<Action> = ActionMap::new();
        vignette::bind(&mut map);
        let mut game = Vignette::new();
        let mut script = Script::new();
        let size = (VIEW.0 as u32, VIEW.1 as u32);
        let target = Target::new(gpu, size);
        // Each still's last 90 steps are drawn too, so what the GPU simulates (the lantern's
        // embers) has run as it would in play.
        const LEAD: u32 = 90;
        for step in 0..=AT[AT.len() - 1] {
            script.input(&game, &mut map, step);
            game.step(&map.take_step());
            if AT
                .iter()
                .any(|&at| (at.saturating_sub(LEAD)..=at).contains(&step))
            {
                let frame = game.scene.frame(1.0, VIEW);
                renderer.render(gpu, &frame, VIEW, &target, vignette::sky());
                if AT.contains(&step) {
                    let rgba = block_on(read_rgba(gpu, &target))?;
                    let path = format!("{folder}/still-{step}.png");
                    save(&path, size, rgba)?;
                    println!("{path}");
                }
            }
        }
        Ok(())
    }

    /// The bar test's measure (`docs/design/bar-test.md`, step 8): the scripted run, 1,200 steps
    /// at 1080p, as the window draws it (1x MSAA, HDR, the vignette's groups) at render scale 1
    /// (the dev box) and 0.75 (a phone's Medium tier), every step drawn. Prints each setting's GPU
    /// and CPU frame times (median, 99th percentile, worst), the worst overdraw (sampled every 30
    /// frames) and frame cost against the 3b gate budgets (`DECISIONS.md`, "3b gate budgets"),
    /// and the GPU memory a phone would hold (the renderer's, its output target, a 1080p
    /// double-buffered swapchain) against its 350 MB share. GI is out of the vignette, so no GI
    /// reserve is added.
    fn measure(gpu: &Gpu) -> Result<(), String> {
        use bar_test::vignette::{self, Action, VIEW, Vignette};
        use engine_platform::input::ActionMap;
        use engine_render::coverage::CoverageSettings;
        use std::time::Instant;
        const MIB: f64 = 1024.0 * 1024.0;
        let stats = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
            format!(
                "median {:.2} ms, 99th percentile {:.2} ms, worst {:.2} ms over {} frames",
                at(0.5),
                at(0.99),
                v[v.len() - 1],
                v.len()
            )
        };
        let settings = [
            ("dev box, render scale 1", 1.0),
            ("phone Medium, render scale 0.75", 0.75),
        ];
        for (name, scale) in settings {
            let mut renderer = Renderer::with_samples(gpu, 1)?;
            renderer.set_hdr(gpu, true)?;
            vignette::load(gpu, &mut renderer)?;
            renderer.set_gpu_timing(true);
            let mut map: ActionMap<Action> = ActionMap::new();
            vignette::bind(&mut map);
            let mut game = Vignette::new();
            let mut listener = Listener::new()?;
            let mut script = Script::new();
            let size = ((VIEW.0 * scale) as u32, (VIEW.1 * scale) as u32);
            let target = Target::new(gpu, size);
            let (mut gpu_ms, mut cpu_ms) = (Vec::new(), Vec::new());
            let (mut layers, mut peak) = (0.0f64, 0u32);
            let mut worst: Option<engine_render::coverage::CoverageReport> = None;
            // The same outside the fades in and out, where a full-screen fade is drawn.
            let (mut clear_layers, mut clear_peak, mut clear_sum, mut clear_n) =
                (0.0f64, 0u32, 0.0f64, 0u32);
            let (mut passes, mut samples, mut memory) = (0usize, 0u64, 0u64);
            for step in 0..1_200u32 {
                script.input(&game, &mut map, step);
                let t = Instant::now();
                game.step(&map.take_step());
                listener.step_quiet(&game, u64::from(step) + 1);
                let frame = game.scene.frame(1.0, VIEW);
                renderer.render(gpu, &frame, VIEW, &target, vignette::sky());
                cpu_ms.push(t.elapsed().as_secs_f64() * 1000.0);
                block_on(read_rgba(gpu, &target))?;
                // The first frames compile pipelines and fill caches.
                let times = renderer.take_gpu_timings();
                if step >= 30 {
                    gpu_ms.extend(times.iter().map(|g| g.frame_ms));
                }
                if let Some(cost) = renderer.last_frame_cost() {
                    passes = passes.max(cost.passes.len());
                    samples = samples.max(cost.pixels);
                    memory = memory.max(cost.memory);
                }
                if step % 30 == 0 {
                    let report = renderer.coverage(&frame, VIEW, &CoverageSettings::DEFAULT);
                    layers = layers.max(report.mean_layers);
                    peak = peak.max(report.peak);
                    if game.fade() == 0.0 {
                        clear_layers = clear_layers.max(report.mean_layers);
                        clear_peak = clear_peak.max(report.peak);
                        clear_sum += report.mean_layers;
                        clear_n += 1;
                    }
                    if worst
                        .as_ref()
                        .is_none_or(|w| report.mean_layers > w.mean_layers)
                    {
                        worst = Some(report);
                    }
                }
            }
            // A wall-clock check on the GPU timer: the last frame drawn 300 times back to back,
            // waited for once at the end.
            let frame = game.scene.frame(1.0, VIEW);
            let t = Instant::now();
            for _ in 0..300 {
                renderer.render(gpu, &frame, VIEW, &target, vignette::sky());
            }
            block_on(read_rgba(gpu, &target))?;
            println!(
                "  wall clock, the last frame 300 times: {:.2} ms a frame",
                t.elapsed().as_secs_f64() * 1000.0 / 300.0
            );
            let held = renderer.gpu_memory().total()
                + engine_render::gpu::texture_bytes(&target.texture)
                + engine_host::hdr_output::swapchain_bytes(
                    engine_render::wgpu::TextureFormat::Bgra8UnormSrgb,
                    (VIEW.0 as u32, VIEW.1 as u32),
                    2,
                );
            println!("{name} ({}x{}):", size.0, size.1);
            println!("  GPU: {}", stats(gpu_ms));
            println!("  CPU (step, sound, scene, submit): {}", stats(cpu_ms));
            println!(
                "  overdraw: worst mean {layers:.2} layers a pixel (budget 2.75), peak {peak} (budget 8)"
            );
            println!(
                "  overdraw outside the fades: mean {:.2}, worst {clear_layers:.2} layers a pixel, peak {clear_peak}",
                clear_sum / f64::from(clear_n.max(1))
            );
            // Where the worst frame's layers come from: each group, then the layers adding most.
            if let Some(worst) = &worst {
                for (range, mean) in &worst.groups {
                    println!("    group {range:?}: {mean:.2} layers a pixel");
                }
                let mut by_layer: std::collections::BTreeMap<i32, (f64, usize)> =
                    std::collections::BTreeMap::new();
                for item in &worst.items {
                    let e = by_layer.entry(item.layer).or_insert((0.0, 0));
                    e.0 += item.covered;
                    e.1 += 1;
                }
                let mut top: Vec<_> = by_layer.into_iter().collect();
                top.sort_by(|a, b| b.1.0.total_cmp(&a.1.0));
                for (layer, (covered, n)) in top.iter().take(12) {
                    println!("    layer {layer}: {covered:.2} screens covered by {n} items");
                }
            }
            println!(
                "  frame cost at worst: {passes} passes (budget 40), {:.1}M samples (budget 90M), {:.1} MiB of targets (budget 490)",
                samples as f64 / 1e6,
                memory as f64 / MIB
            );
            println!(
                "  GPU memory held: {:.1} MiB, against the phone share of 350 MB ({:.1} MiB)",
                held as f64 / MIB,
                350e6 / MIB
            );
        }
        Ok(())
    }

    /// The rebuilt wanderer's body (`figure`) at 30 frames a second into `frames/figure-<n>.png`:
    /// standing a second, walking two seconds at the vignette's run speed, a jump with its landing,
    /// and a second's stand.
    fn figure(gpu: &Gpu, folder: &str) -> Result<(), String> {
        use bar_test::figure::{self, Clothes, Motion, RIG};
        const TILE: (f64, f64) = (300.0, 440.0);
        const SCALE: f64 = 0.36;
        let size = (TILE.0 as u32, TILE.1 as u32);
        let mut renderer = Renderer::with_samples(gpu, 4)?;
        renderer.set_hdr(gpu, false)?;
        RIG.load(gpu, &mut renderer)?;
        let skeleton = RIG.skeleton();
        let mut scene = Scene::new();
        let mut at = Transform::at(TILE.0 * 0.5, TILE.1 - 24.0);
        at.scale = (SCALE, SCALE);
        let rig = add_rig(&mut scene, Pass::World, None, 1, at, &skeleton);
        add_slots(&mut scene, &rig, &RIG.slots(), &[&RIG.skin()]);
        scene.teleport_view(View::new((TILE.0 * 0.5, TILE.1 * 0.5), 1.0));
        let frames = format!("{folder}/frames");
        let mut travelled = 0.0;
        let mut clothes = Clothes::new(&skeleton, SCALE);
        // As the vignette drives it (its speeds in world units at its scale of 0.137): speed
        // gathering from a stand through a walk into a run, held, then shed.
        let (mut speed, mut phase, mut urge) = (0.0_f64, 0.0, 0.0);
        for i in 0..165u32 {
            let t = f64::from(i) / 30.0;
            let dt = 1.0 / 30.0;
            let wanted = if (1.0..3.0).contains(&t) { 330.0 } else { 0.0 };
            let rate = if wanted > speed { 650.0 } else { 1800.0 };
            let before = speed;
            speed += (wanted - speed).clamp(-rate * dt, rate * dt);
            let pushed = ((speed - before) / (650.0 * dt)).clamp(-1.0, 1.0);
            urge += (pushed - urge) * (dt * 8.0).min(1.0);
            let pace = ((speed - 130.0) / 200.0).clamp(0.0, 1.0);
            let distance = speed * dt / 0.137;
            phase = figure::advance(phase, distance, pace);
            travelled += distance;
            let walking = (speed / 130.0).min(1.0);
            let airborne = (3.3..3.9).contains(&t).then_some(t - 3.3);
            let landing = if (3.9..4.3).contains(&t) {
                1.0 - (t - 3.9) / 0.4
            } else {
                0.0
            };
            let lift = airborne.map_or(0.0, |a| 4.0 * 220.0 * (a / 0.6) * (1.0 - a / 0.6));
            let motion = Motion {
                phase,
                walking,
                pace,
                urge,
                airborne,
                rise: airborne.map_or(0.0, |a| 2.0 * a / 0.6 - 1.0),
                landing,
                time: t,
            };
            let mut pose = figure::pose(&skeleton, &motion);
            // The clothes see the figure move through a world as the game would carry it.
            let mut world = Transform::at(travelled * SCALE, -lift * SCALE);
            world.scale = (SCALE, SCALE);
            clothes.step(&skeleton, &mut pose, world.matrix(), 1.0 / 30.0, (0.0, 0.0));
            for (node, local) in rig.bones.iter().zip(&pose.local) {
                scene.teleport(*node, *local);
            }
            let mut root = at;
            root.translation.1 -= lift * SCALE;
            scene.teleport(rig.root, root);
            let rgba = shoot(gpu, &mut renderer, &mut scene, size)?;
            save(&format!("{frames}/figure-{i:03}.png"), size, rgba)?;
        }
        println!("{frames}/figure-*");
        Ok(())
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

    /// The forest giant (step 5): `forest-giant-clips.png`, one row a clip (sleep at 0, 1.25, 2.5
    /// and 3.75 s; the wake at seven even steps through its 1.8 s; awake at 0, 0.75, 1.5 and 2.25
    /// s), each tile also alone; and in `frames/` at 30 a second `giant-meet-`: the wanderer walks
    /// in toward the giant's face, the giant wakes as it nears and then follows its head through
    /// a stop, a jump and a landing.
    fn giant(gpu: &Gpu, renderer: &mut Renderer, folder: &str) -> Result<(), String> {
        use bar_test::forest_giant::{self as giant, AWAKE, RIG, SLEEP, WAKE};
        use bar_test::wanderer;
        const TILE: (f64, f64) = (520.0, 380.0);
        const SCALE: f64 = 0.34;
        let size = (TILE.0 as u32, TILE.1 as u32);
        RIG.load(gpu, renderer)?;
        let skeleton = RIG.skeleton();
        let slots = RIG.slots();
        engine_core::slots::check_slots(&skeleton, &slots)?;
        let clips = giant::bone_clips();
        for clip in &clips {
            clip.check(&skeleton)?;
        }
        let mut scene = Scene::new();
        let mut at = Transform::at(TILE.0 * 0.5 - 20.0, TILE.1 - 16.0);
        at.scale = (SCALE, SCALE);
        let rig = add_rig(&mut scene, Pass::World, None, 1, at, &skeleton);
        add_slots(&mut scene, &rig, &slots, &[&RIG.skin()]);
        scene.teleport_view(View::new((TILE.0 * 0.5, TILE.1 * 0.5), 1.0));
        let pose_rig = |scene: &mut Scene, pose: &engine_core::skeleton::Pose| {
            for (node, local) in rig.bones.iter().zip(&pose.local) {
                scene.teleport(*node, *local);
            }
        };

        let rows: [(&str, ClipId, Vec<f64>); 3] = [
            ("sleep", SLEEP, vec![0.0, 1.25, 2.5, 3.75]),
            ("wake", WAKE, (0..7).map(|i| f64::from(i) * 0.3).collect()),
            ("awake", AWAKE, vec![0.0, 0.75, 1.5, 2.25]),
        ];
        let columns = rows.iter().map(|(_, _, r)| r.len()).max().unwrap_or(1) as u32;
        let sheet_size = (size.0 * columns, size.1 * rows.len() as u32);
        let mut sheet = vec![0u8; (sheet_size.0 * sheet_size.1 * 4) as usize];
        for (row, (name, clip, times)) in rows.iter().enumerate() {
            for (column, time) in times.iter().enumerate() {
                pose_rig(&mut scene, &giant::pose_at(&skeleton, &clips, *clip, *time));
                let rgba = shoot(gpu, renderer, &mut scene, size)?;
                for y in 0..size.1 {
                    let from = (y * size.0 * 4) as usize;
                    let to = (((row as u32 * size.1 + y) * sheet_size.0 + column as u32 * size.0)
                        * 4) as usize;
                    sheet[to..to + (size.0 * 4) as usize]
                        .copy_from_slice(&rgba[from..from + (size.0 * 4) as usize]);
                }
                save(
                    &format!("{folder}/forest-giant-{name}-{column}.png"),
                    size,
                    rgba,
                )?;
            }
        }
        let path = format!("{folder}/forest-giant-clips.png");
        save(&path, sheet_size, sheet)?;
        println!("{path}");

        // The meeting: a wider tile, the giant to the left, the wanderer (its atlas already
        // loaded) walking in from the right, mirrored to face left, at a tenth of its size.
        const MEET: (f64, f64) = (760.0, 380.0);
        const SMALL: f64 = 0.1;
        let meet = (MEET.0 as u32, MEET.1 as u32);
        let mut scene = Scene::new();
        let mut at = Transform::at(250.0, MEET.1 - 16.0);
        at.scale = (SCALE, SCALE);
        let rig = add_rig(&mut scene, Pass::World, None, 1, at, &skeleton);
        add_slots(&mut scene, &rig, &slots, &[&RIG.skin()]);
        let w_skeleton = wanderer::skeleton();
        let w_clips = wanderer::bone_clips();
        let ground = MEET.1 - 24.0;
        let mut w_at = Transform::at(MEET.0 + 40.0, ground);
        w_at.scale = (-SMALL, SMALL);
        let walker = add_rig(&mut scene, Pass::World, None, 2, w_at, &w_skeleton);
        add_slots(
            &mut scene,
            &walker,
            &wanderer::slots(),
            &[&wanderer::skin()],
        );
        scene.teleport_view(View::new((MEET.0 * 0.5, MEET.1 * 0.5), 1.0));

        // The wanderer's path: walk in at 80 px a second until 2.9 s, stand, jump at 3.6 s (rise
        // 40 while airborne, as the wanderer's own frames do), stand again.
        let (start, speed, stop) = (MEET.0 + 40.0, 80.0, 2.9);
        let (jump_at, jump_len, air_hold, land_len, takeoff) = (3.6, 0.45, 0.25, 0.4, 0.15);
        let near = 720.0;
        let wakes = (start - near) / speed;
        let wake_len = giant::CLIPS[WAKE.0 as usize].1;
        let total = 5.5;
        // The giant's root as an affine map of its own pixels into the tile, for `follow`.
        let root = at.matrix();
        let frames = format!("{folder}/frames");
        let count = (total * 30.0_f64).round() as u32;
        for i in 0..count {
            let t = f64::from(i) / 30.0;
            // The wanderer.
            let x = start - speed * t.min(stop);
            let (w_pose, lift) = if t < stop {
                (
                    wanderer::pose_at(&w_skeleton, &w_clips, wanderer::WALK, t % 0.8),
                    0.0,
                )
            } else if t < jump_at {
                (
                    wanderer::pose_at(&w_skeleton, &w_clips, wanderer::IDLE, t - stop),
                    0.0,
                )
            } else {
                let j = t - jump_at;
                let airborne = jump_len - takeoff + air_hold;
                let air = j - takeoff;
                let lift = if (0.0..airborne).contains(&air) {
                    let u = air / airborne;
                    4.0 * 40.0 * u * (1.0 - u)
                } else {
                    0.0
                };
                let pose = if j < jump_len + air_hold {
                    wanderer::pose_at(&w_skeleton, &w_clips, wanderer::JUMP, j.min(jump_len))
                } else if j < jump_len + air_hold + land_len {
                    wanderer::pose_at(
                        &w_skeleton,
                        &w_clips,
                        wanderer::LAND,
                        j - jump_len - air_hold,
                    )
                } else {
                    w_skeleton.setup_pose()
                };
                (pose, lift)
            };
            for (node, local) in walker.bones.iter().zip(&w_pose.local) {
                scene.teleport(*node, *local);
            }
            let mut w_root = w_at;
            w_root.translation = (x, ground - lift);
            scene.teleport(walker.root, w_root);
            // The wanderer's head, about 85% of its 930 up, in the tile.
            let head = (x, ground - lift - 930.0 * 0.85 * SMALL);

            // The giant: asleep until the wanderer is near, then waking, then awake and looking.
            let mut pose = if t < wakes {
                giant::pose_at(&skeleton, &clips, SLEEP, t)
            } else if t < wakes + wake_len {
                giant::pose_at(&skeleton, &clips, WAKE, t - wakes)
            } else {
                giant::pose_at(&skeleton, &clips, AWAKE, t - wakes - wake_len)
            };
            // It starts to look as it lifts its head, fully once awake.
            let look = ((t - wakes - 0.8) / (wake_len - 0.8)).clamp(0.0, 1.0);
            if look > 0.0 {
                giant::follow(&skeleton, &mut pose, root, head, look);
            }
            for (node, local) in rig.bones.iter().zip(&pose.local) {
                scene.teleport(*node, *local);
            }
            let rgba = shoot(gpu, renderer, &mut scene, meet)?;
            save(&format!("{frames}/giant-meet-{i:03}.png"), meet, rgba)?;
        }
        println!("{frames}/giant-meet-*");
        Ok(())
    }
}
