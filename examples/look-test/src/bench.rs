//! The timing harness (`DECISIONS.md`, "3b-P step 5" rows): the look test's scenes rendered
//! offscreen at a floor's resolution, their CPU and per-pass GPU times summarized as medians and
//! 99th percentiles in a text report naming the device, and the check of a report against the
//! device's baseline.

use crate::{GOLDEN_TIME, STEP, VIEWPORT, diorama, diorama_groups, grid, load};
use engine_host::HostClock;
use engine_platform::timing::Clock;
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::gi::{Gi, GiDomain, GiNode, GiPreset, GiSky};
use engine_render::gpu::{Gpu, Target};
use engine_render::groups::LayerGroup;
use engine_render::image::Image;
use engine_render::light::{Light, LightRange, PointLight};
use engine_render::renderer::Renderer;
use engine_render::scene::{Pass, Rect, Scene, Sprite, TextureId, View, Visual};
use engine_render::timing::GpuTimings;
use engine_render::transform::Transform;
use std::fmt::Write as _;
use std::future::Future;

/// Warm-up frames, then measured frames, per scene.
pub const WARMUP: usize = 60;
pub const MEASURED: usize = 600;

/// How much slower a measure must be to fail: over its percentage margin and by at least this
/// many milliseconds (Chrome's timestamp step; `DECISIONS.md`, "3b-P step 5, the regression
/// margin").
pub const MEDIAN_MARGIN: f64 = 0.10;
pub const P99_MARGIN: f64 = 0.25;
pub const MIN_SLOWER_MS: f64 = 0.1;

/// A device class's floor, and the resolution its scenes render at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Floor {
    /// 1440p at 120 Hz or more.
    Desktop,
    /// The Steam Deck's 1280×800.
    Deck,
    /// 1080p at 60 fps on the minimum phones.
    Phone,
}

impl Floor {
    pub fn parse(name: &str) -> Result<Floor, String> {
        match name {
            "desktop" => Ok(Floor::Desktop),
            "deck" => Ok(Floor::Deck),
            "phone" => Ok(Floor::Phone),
            _ => Err(format!("`{name}` isn't a floor: desktop, deck or phone")),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Floor::Desktop => "desktop",
            Floor::Deck => "deck",
            Floor::Phone => "phone",
        }
    }

    pub fn size(self) -> (u32, u32) {
        match self {
            Floor::Desktop => (2560, 1440),
            Floor::Deck => (1280, 800),
            Floor::Phone => (1920, 1080),
        }
    }
}

/// A measure's median and 99th percentile, in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stat {
    pub median: f64,
    pub p99: f64,
}

/// The median (the mean of the middle two for an even count) and the nearest-rank 99th
/// percentile (rank ⌈0.99 n⌉) of `values`; none for none.
pub fn stat(values: &[f64]) -> Option<Stat> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let n = sorted.len();
    let median = if n.is_multiple_of(2) {
        (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0
    } else {
        sorted[n / 2]
    };
    let rank = (n * 99).div_ceil(100).max(1);
    Some(Stat {
        median,
        p99: sorted[rank - 1],
    })
}

/// A device's key for its baseline's file name: the parts' words, lowercase, joined by hyphens.
pub fn device_key(parts: &[&str]) -> String {
    parts
        .iter()
        .flat_map(|p| p.split(|c: char| !c.is_ascii_alphanumeric()))
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>()
        .join("-")
}

/// One scene's measures: the CPU frame time, the GPU frame time, and each pass's GPU time (none
/// where the device has no GPU timing).
#[derive(Clone, Debug, PartialEq)]
pub struct SceneResult {
    pub name: String,
    pub cpu: Option<Stat>,
    pub gpu: Option<Stat>,
    pub passes: Vec<(String, Stat)>,
}

/// A benchmark run: the device's key and what is known of it, the floor and resolution, the
/// warm-up and measured frame counts, and each scene's measures.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub device: String,
    pub info: Vec<(String, String)>,
    pub floor: Floor,
    pub size: (u32, u32),
    pub frames: (usize, usize),
    /// Startup and the switch (none in reports from before checklist trait 2).
    pub hitches: Option<Hitches>,
    pub scenes: Vec<SceneResult>,
}

/// Checklist trait 2's measures (`DECISIONS.md`, "3b-P gate, trait 2: hitches" and "3b-P gate,
/// prewarming plan"), wall time in milliseconds: from making the renderer, through the look
/// test's load, to its first frame finished on the GPU; prewarming the night diorama
/// ([`Renderer::prewarm`]) ahead of the switch, to the GPU being done; and the longest of the
/// first [`SWITCH_FRAMES`] night frames after switching from the day, each from its draw to the
/// GPU being done. Reported, not checked, until the switch meets its budget (2× the floor's
/// frame).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hitches {
    pub startup_ms: f64,
    pub prewarm_ms: f64,
    pub switch_ms: f64,
}

/// The frames after the switch whose longest is reported.
pub const SWITCH_FRAMES: usize = 10;

/// A bench run's measures: each scene's, and the hitches.
#[derive(Clone, Debug, PartialEq)]
pub struct Measured {
    pub scenes: Vec<SceneResult>,
    pub hitches: Hitches,
}

impl Report {
    /// The report as text, one fact a line: `bench 1`, `device <key>`, each `info <name>
    /// <value>`, `floor <name> <width> <height>`, `frames <warm-up> <measured>`, then per scene
    /// `scene <name>`, `cpu` and `gpu` medians and 99th percentiles where measured, and each
    /// `pass <label> <median> <p99>`.
    pub fn to_text(&self) -> String {
        let mut out = format!("bench 1\ndevice {}\n", self.device);
        for (name, value) in &self.info {
            let _ = writeln!(out, "info {name} {value}");
        }
        let (w, h) = self.size;
        let _ = writeln!(out, "floor {} {w} {h}", self.floor.name());
        let _ = writeln!(out, "frames {} {}", self.frames.0, self.frames.1);
        if let Some(h) = &self.hitches {
            let _ = writeln!(
                out,
                "startup {:.4}\nprewarm {:.4}\nswitch {:.4}",
                h.startup_ms, h.prewarm_ms, h.switch_ms
            );
        }
        let line = |out: &mut String, name: &str, s: &Stat| {
            let _ = writeln!(out, "{name} {:.4} {:.4}", s.median, s.p99);
        };
        for scene in &self.scenes {
            let _ = writeln!(out, "scene {}", scene.name);
            if let Some(s) = &scene.cpu {
                line(&mut out, "cpu", s);
            }
            if let Some(s) = &scene.gpu {
                line(&mut out, "gpu", s);
            }
            for (label, s) in &scene.passes {
                line(&mut out, &format!("pass {label}"), s);
            }
        }
        out
    }

    /// Reads [`Report::to_text`]'s text. Errors name the line.
    pub fn parse(text: &str) -> Result<Report, String> {
        let mut report = Report {
            device: String::new(),
            info: Vec::new(),
            floor: Floor::Desktop,
            size: (0, 0),
            frames: (0, 0),
            hitches: None,
            scenes: Vec::new(),
        };
        let hitches = |report: &mut Report| {
            *report.hitches.get_or_insert(Hitches {
                startup_ms: 0.0,
                prewarm_ms: 0.0,
                switch_ms: 0.0,
            })
        };
        for (i, line) in text.lines().enumerate() {
            let at = |e: String| format!("line {}: {e}", i + 1);
            let number = |word: &str| -> Result<f64, String> {
                word.parse()
                    .map_err(|_| at(format!("`{word}` isn't a number")))
            };
            let whole = |word: &str| -> Result<u32, String> {
                word.parse()
                    .map_err(|_| at(format!("`{word}` isn't a whole number")))
            };
            let words: Vec<&str> = line.split_whitespace().collect();
            let rest = |n: usize| -> String { words[n..].join(" ") };
            let stat_of = |words: &[&str]| -> Result<Stat, String> {
                match words {
                    [median, p99] => Ok(Stat {
                        median: number(median)?,
                        p99: number(p99)?,
                    }),
                    _ => Err(at("a measure is a median and a 99th percentile".into())),
                }
            };
            match (i, words.as_slice()) {
                (0, ["bench", "1"]) => {}
                (0, _) => return Err(at("a report starts with `bench 1`".into())),
                (_, []) => {}
                (_, ["device", key]) => report.device = key.to_string(),
                (_, ["info", name, _, ..]) => report.info.push((name.to_string(), rest(2))),
                (_, ["floor", name, w, h]) => {
                    report.floor = Floor::parse(name).map_err(at)?;
                    report.size = (whole(w)?, whole(h)?);
                }
                (_, ["frames", warm, measured]) => {
                    report.frames = (whole(warm)? as usize, whole(measured)? as usize);
                }
                (_, ["startup", ms]) => {
                    let mut h = hitches(&mut report);
                    h.startup_ms = number(ms)?;
                    report.hitches = Some(h);
                }
                (_, ["prewarm", ms]) => {
                    let mut h = hitches(&mut report);
                    h.prewarm_ms = number(ms)?;
                    report.hitches = Some(h);
                }
                (_, ["switch", ms]) => {
                    let mut h = hitches(&mut report);
                    h.switch_ms = number(ms)?;
                    report.hitches = Some(h);
                }
                (_, ["scene", name]) => report.scenes.push(SceneResult {
                    name: name.to_string(),
                    cpu: None,
                    gpu: None,
                    passes: Vec::new(),
                }),
                (_, [kind @ ("cpu" | "gpu" | "pass"), ..]) => {
                    let Some(scene) = report.scenes.last_mut() else {
                        return Err(at(format!("`{kind}` comes before any scene")));
                    };
                    match *kind {
                        "cpu" => scene.cpu = Some(stat_of(&words[1..])?),
                        "gpu" => scene.gpu = Some(stat_of(&words[1..])?),
                        _ if words.len() >= 4 => {
                            let label = words[1..words.len() - 2].join(" ");
                            scene
                                .passes
                                .push((label, stat_of(&words[words.len() - 2..])?));
                        }
                        _ => {
                            return Err(at(
                                "a pass is a label, a median and a 99th percentile".into()
                            ));
                        }
                    }
                }
                _ => return Err(at(format!("unknown line `{line}`"))),
            }
        }
        Ok(report)
    }
}

/// A measure slower than its baseline past the margins.
#[derive(Clone, Debug, PartialEq)]
pub struct Slower {
    pub scene: String,
    /// `cpu`, `gpu`, or a pass's label.
    pub measure: String,
    /// `median` or `p99`.
    pub which: &'static str,
    pub baseline: f64,
    pub now: f64,
}

/// Every measure of `now` slower than `baseline`'s: a median over [`MEDIAN_MARGIN`] or a frame
/// total's (CPU or GPU) 99th percentile over [`P99_MARGIN`], and by at least [`MIN_SLOWER_MS`].
/// A pass's 99th percentile isn't checked (`DECISIONS.md`, "3b-P step 5, what can fail a
/// check"). Measures the baseline lacks aren't compared.
pub fn compare(now: &Report, baseline: &Report) -> Vec<Slower> {
    let mut slower = Vec::new();
    for scene in &now.scenes {
        let Some(base) = baseline.scenes.iter().find(|s| s.name == scene.name) else {
            continue;
        };
        // Each measure, its baseline, and whether its 99th percentile is checked.
        let mut measures: Vec<(String, Option<Stat>, Option<Stat>, bool)> = vec![
            ("cpu".into(), scene.cpu, base.cpu, true),
            ("gpu".into(), scene.gpu, base.gpu, true),
        ];
        for (label, s) in &scene.passes {
            let b = base
                .passes
                .iter()
                .find(|(l, _)| l == label)
                .map(|(_, b)| *b);
            measures.push((label.clone(), Some(*s), b, false));
        }
        for (measure, now, base, p99_checked) in measures {
            let (Some(now), Some(base)) = (now, base) else {
                continue;
            };
            for (which, n, b, margin, checked) in [
                ("median", now.median, base.median, MEDIAN_MARGIN, true),
                ("p99", now.p99, base.p99, P99_MARGIN, p99_checked),
            ] {
                if checked && n > b * (1.0 + margin) && n - b >= MIN_SLOWER_MS {
                    slower.push(Slower {
                        scene: scene.name.clone(),
                        measure: measure.clone(),
                        which,
                        baseline: b,
                        now: n,
                    });
                }
            }
        }
    }
    slower
}

/// Renders the look test's scenes and measures them: the diorama at `size` (a floor's
/// resolution), then the grid at its own 1920×1080 (its 30 tiles are laid out for it), each for
/// `frames` (warm-up, measured) frames. `pause` lets a browser run its tasks between frames
/// (GPU readbacks finish there); natively it can do nothing. The grid's CPU measure is per whole
/// grid; its GPU measures are per render (the header and each tile, 31 a grid).
pub async fn run<P, F>(
    gpu: &Gpu,
    size: (u32, u32),
    frames: (usize, usize),
    mut pause: P,
) -> Result<Measured, String>
where
    P: FnMut() -> F,
    F: Future<Output = ()>,
{
    let clock = HostClock::new();
    let ms_since = |start: u64| clock.now_ns().saturating_sub(start) as f64 / 1e6;
    let started = clock.now_ns();
    let mut renderer = Renderer::with_samples(gpu, 4)?;
    load(gpu, &mut renderer)?;
    renderer.set_gpu_timing(true);
    let target = Target::new(gpu, size);
    renderer.set_groups(diorama_groups())?;
    let diorama_frame = |renderer: &mut Renderer, i: usize| {
        let scene = diorama(GOLDEN_TIME + i as f64 * STEP);
        let frame = scene.frame(1.0, VIEWPORT);
        renderer.render(gpu, &frame, VIEWPORT, &target, Color::BLACK);
        Ok(())
    };
    // Startup: to the first diorama frame finished on the GPU.
    diorama_frame(&mut renderer, 0)?;
    finish(gpu, &mut pause).await;
    let startup_ms = ms_since(started);
    let scene = "diorama";
    let diorama = measure(
        scene,
        gpu,
        &mut renderer,
        frames,
        1,
        &clock,
        &mut pause,
        diorama_frame,
        Repeats::First,
    );
    let mut scenes = vec![diorama.await?];
    let grid_target = Target::new(gpu, crate::SIZE);
    let grid_frame = |renderer: &mut Renderer, i: usize| {
        grid::render(gpu, renderer, &grid_target, GOLDEN_TIME + i as f64 * STEP)
    };
    // The switch: from the day to the night diorama, prewarmed first as a game would during a
    // fade, then its first frames, each to the GPU being done.
    renderer.set_groups(crate::night_groups())?;
    let night = |i: usize| crate::diorama_night(GOLDEN_TIME + i as f64 * STEP).frame(1.0, VIEWPORT);
    let start = clock.now_ns();
    renderer.prewarm(gpu, &night(0), VIEWPORT, size);
    finish(gpu, &mut pause).await;
    let prewarm_ms = ms_since(start);
    let mut switch_ms: f64 = 0.0;
    for i in 0..SWITCH_FRAMES {
        let start = clock.now_ns();
        renderer.render(gpu, &night(i), VIEWPORT, &target, Color::BLACK);
        finish(gpu, &mut pause).await;
        switch_ms = switch_ms.max(ms_since(start));
    }
    let renders = grid::PANELS.len() * 2 + 1;
    let grid = measure(
        "grid",
        gpu,
        &mut renderer,
        frames,
        renders,
        &clock,
        &mut pause,
        grid_frame,
        Repeats::First,
    );
    scenes.push(grid.await?);
    Ok(Measured {
        scenes,
        hitches: Hitches {
            startup_ms,
            prewarm_ms,
            switch_ms,
        },
    })
}

/// Waits for the GPU to finish the frame's work before the next frame starts, so frames don't
/// pile up ahead of it (with no vsync to hold them back): natively by waiting on the device, in
/// a browser by letting the page run until the queue says its work is done (at most a second).
async fn finish<P, F>(gpu: &Gpu, pause: &mut P)
where
    P: FnMut() -> F,
    F: Future<Output = ()>,
{
    #[cfg(not(target_arch = "wasm32"))]
    let _ = gpu.device.poll(engine_render::wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(std::time::Duration::from_secs(60)),
    });
    #[cfg(target_arch = "wasm32")]
    {
        use std::sync::atomic::{AtomicBool, Ordering};
        let done = std::sync::Arc::new(AtomicBool::new(false));
        let flag = done.clone();
        gpu.queue
            .on_submitted_work_done(move || flag.store(true, Ordering::SeqCst));
        for _ in 0..1000 {
            // WebGL2 runs the callback only when the device is polled; WebGPU's comes from
            // the browser's own tasks.
            let _ = gpu.device.poll(engine_render::wgpu::PollType::Poll);
            if done.load(Ordering::SeqCst) {
                break;
            }
            pause().await;
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    pause().await;
}

/// Waits for the GPU to finish: natively by waiting on it, in a browser by letting the page
/// run its tasks a while.
async fn settle<P, F>(gpu: &Gpu, pause: &mut P)
where
    P: FnMut() -> F,
    F: Future<Output = ()>,
{
    #[cfg(not(target_arch = "wasm32"))]
    let _ = gpu.device.poll(engine_render::wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(std::time::Duration::from_secs(60)),
    });
    #[cfg(target_arch = "wasm32")]
    let _ = gpu;
    for _ in 0..10 {
        pause().await;
    }
}

/// What a pass label that's repeated in a frame measures: its first pass (the look test's scenes,
/// whose baselines were recorded so), or all of them (GI's, which run many passes a label).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Repeats {
    First,
    Summed,
}

/// One scene's measures: `warm-up` frames, then the GPU settled and its timings so far dropped,
/// then `measured` frames timed on the CPU, then a few more frames until every measured frame's
/// `renders` GPU timings have arrived (where there are any).
#[allow(clippy::too_many_arguments)]
async fn measure<P, F>(
    name: &str,
    gpu: &Gpu,
    renderer: &mut Renderer,
    (warmup, measured): (usize, usize),
    renders: usize,
    clock: &HostClock,
    pause: &mut P,
    mut frame: impl FnMut(&mut Renderer, usize) -> Result<(), String>,
    repeats: Repeats,
) -> Result<SceneResult, String>
where
    P: FnMut() -> F,
    F: Future<Output = ()>,
{
    for i in 0..warmup {
        frame(renderer, i)?;
        finish(gpu, pause).await;
    }
    settle(gpu, pause).await;
    frame(renderer, warmup)?;
    renderer.take_gpu_timings();
    let mut cpu = Vec::with_capacity(measured);
    let mut timings: Vec<GpuTimings> = Vec::new();
    for i in 0..measured {
        let start = clock.now_ns();
        frame(renderer, warmup + 1 + i)?;
        cpu.push(clock.now_ns().saturating_sub(start) as f64 / 1e6);
        finish(gpu, pause).await;
        timings.extend(renderer.take_gpu_timings());
    }
    // Late timings: wait for them where the device times anything at all.
    let wanted = if gpu.capabilities().timestamps {
        measured * renders
    } else {
        0
    };
    for i in 0..16 {
        if timings.len() >= wanted {
            break;
        }
        settle(gpu, pause).await;
        frame(renderer, warmup + 1 + measured + i)?;
        timings.extend(renderer.take_gpu_timings());
    }
    timings.truncate(wanted);
    let frames: Vec<f64> = timings.iter().map(|t| t.frame_ms).collect();
    let mut labels: Vec<String> = Vec::new();
    for t in &timings {
        for (label, _) in &t.passes {
            if !labels.contains(label) {
                labels.push(label.clone());
            }
        }
    }
    let passes = labels
        .into_iter()
        .filter_map(|label| {
            let values: Vec<f64> = timings
                .iter()
                .filter_map(|t| {
                    let mut same = t.passes.iter().filter(|(l, _)| *l == label);
                    match repeats {
                        Repeats::First => same.next().map(|(_, ms)| *ms),
                        Repeats::Summed => same.map(|(_, ms)| *ms).reduce(|a, b| a + b),
                    }
                })
                .collect();
            stat(&values).map(|s| (label, s))
        })
        .collect();
    Ok(SceneResult {
        name: name.into(),
        cpu: stat(&cpu),
        gpu: stat(&frames),
        passes,
    })
}

/// This machine's high-performance adapter, trying backends in the order games do
/// (`engine_host::hdr_output::native_backends`: DX12 first on Windows).
#[cfg(not(target_arch = "wasm32"))]
pub fn native_gpu() -> Result<Gpu, String> {
    use engine_render::wgpu;
    let mut last = String::from("no backends to try");
    for backends in engine_host::hdr_output::native_backends(cfg!(windows)) {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = ready_block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        }));
        match adapter {
            Ok(adapter) => return ready_block_on(Gpu::new(adapter)),
            Err(e) => last = format!("no GPU adapter on {backends:?}: {e}"),
        }
    }
    Err(last)
}

/// Runs a future whose parts are ready at once natively (wgpu's adapter and device requests).
#[cfg(not(target_arch = "wasm32"))]
fn ready_block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(value) = future.as_mut().poll(&mut context) {
            return value;
        }
        std::thread::yield_now();
    }
}

/// What wgpu knows of a native adapter, and its key: its name and backend.
pub fn native_device(gpu: &Gpu) -> (String, Vec<(String, String)>) {
    let info = gpu.adapter.get_info();
    let backend = format!("{:?}", info.backend);
    let key = device_key(&[&info.name, &backend]);
    let details = vec![
        ("adapter".to_string(), info.name.clone()),
        ("backend".to_string(), backend),
        (
            "driver".to_string(),
            format!("{} {}", info.driver, info.driver_info)
                .trim()
                .to_string(),
        ),
        ("type".to_string(), format!("{:?}", info.device_type)),
    ];
    (key, details)
}

/// What `cargo xtask bench` (the `look-test-bench` binary) was asked for: a floor (desktop by
/// default), the device's key if given (else from the adapter), warm-up and measured frames,
/// how many runs to merge if given, whether to save the result as the baseline, and a saved
/// report to compare instead of a run.
#[derive(Clone, Debug, PartialEq)]
pub struct BenchArgs {
    pub floor: Floor,
    pub device: Option<String>,
    pub frames: (usize, usize),
    pub runs: Option<usize>,
    pub save: bool,
    pub compare: Option<String>,
    /// Runs GI's 1-to-1,000-light scenes instead of the look test's (design 3.3).
    pub gi_lights: bool,
    /// `--gi-lights`' preset, overriding the floor's: low, medium, high or ultra.
    pub preset: Option<GiPreset>,
}

/// A GI preset by its name.
pub fn gi_preset_named(name: &str) -> Result<GiPreset, String> {
    match name {
        "low" => Ok(GiPreset::Low),
        "medium" => Ok(GiPreset::Medium),
        "high" => Ok(GiPreset::High),
        "ultra" => Ok(GiPreset::Ultra),
        _ => Err(format!(
            "`{name}` isn't a preset: low, medium, high or ultra"
        )),
    }
}

impl BenchArgs {
    /// Reads `--floor <name>`, `--device <key>`, `--frames <warm-up> <measured>`, `--runs <n>`,
    /// `--save`, `--compare <file>`, `--gi-lights` and `--preset <name>`.
    pub fn parse(args: &[&str]) -> Result<BenchArgs, String> {
        let mut parsed = BenchArgs {
            floor: Floor::Desktop,
            device: None,
            frames: (WARMUP, MEASURED),
            runs: None,
            save: false,
            compare: None,
            gi_lights: false,
            preset: None,
        };
        let mut rest = args.iter();
        while let Some(&arg) = rest.next() {
            let mut value = || {
                rest.next()
                    .copied()
                    .ok_or_else(|| format!("{arg} needs a value"))
            };
            match arg {
                "--floor" => parsed.floor = Floor::parse(value()?)?,
                "--device" => parsed.device = Some(value()?.to_string()),
                "--frames" => {
                    let count = |v: &str| {
                        v.parse::<usize>()
                            .map_err(|_| format!("--frames takes two whole numbers, not `{v}`"))
                    };
                    let warm = count(value()?)?;
                    let measured = count(value()?)?;
                    parsed.frames = (warm, measured);
                }
                "--runs" => {
                    let v = value()?;
                    match v.parse::<usize>() {
                        Ok(n) if n > 0 => parsed.runs = Some(n),
                        _ => return Err(format!("--runs takes a count of 1 or more, not `{v}`")),
                    }
                }
                "--save" => parsed.save = true,
                "--compare" => parsed.compare = Some(value()?.to_string()),
                "--gi-lights" => parsed.gi_lights = true,
                "--preset" => parsed.preset = Some(gi_preset_named(value()?)?),
                _ => return Err(format!("unknown argument `{arg}`")),
            }
        }
        Ok(parsed)
    }

    /// How many full runs to merge: as given, else 5 for a baseline and 3 for a check
    /// (`DECISIONS.md`, "3b-P step 5, run-to-run noise").
    pub fn runs(&self) -> usize {
        self.runs.unwrap_or(if self.save { 5 } else { 3 })
    }
}

/// Several runs of one bench as one report (`DECISIONS.md`, "3b-P step 5, run-to-run noise"):
/// each measure's median is the median of the runs' medians, its 99th percentile the median of
/// their 99th percentiles, over the runs that have it. The first run gives the rest, and the info
/// gains how many runs were merged; none for no runs.
pub fn merge(runs: &[Report]) -> Option<Report> {
    let first = runs.first()?;
    let median = |stats: Vec<Stat>| {
        let medians: Vec<f64> = stats.iter().map(|s| s.median).collect();
        let p99s: Vec<f64> = stats.iter().map(|s| s.p99).collect();
        Some(Stat {
            median: stat(&medians)?.median,
            p99: stat(&p99s)?.median,
        })
    };
    let scenes = first
        .scenes
        .iter()
        .map(|scene| {
            let all: Vec<&SceneResult> = runs
                .iter()
                .filter_map(|r| r.scenes.iter().find(|s| s.name == scene.name))
                .collect();
            let mut labels: Vec<&String> = Vec::new();
            for (label, _) in all.iter().flat_map(|s| &s.passes) {
                if !labels.contains(&label) {
                    labels.push(label);
                }
            }
            let passes = labels
                .into_iter()
                .filter_map(|label| {
                    let stats = all
                        .iter()
                        .filter_map(|s| s.passes.iter().find(|(l, _)| l == label))
                        .map(|(_, s)| *s)
                        .collect();
                    median(stats).map(|s| (label.clone(), s))
                })
                .collect();
            SceneResult {
                name: scene.name.clone(),
                cpu: median(all.iter().filter_map(|s| s.cpu).collect()),
                gpu: median(all.iter().filter_map(|s| s.gpu).collect()),
                passes,
            }
        })
        .collect();
    let mut info = first.info.clone();
    info.push(("runs".into(), runs.len().to_string()));
    let hitches: Vec<Hitches> = runs.iter().filter_map(|r| r.hitches).collect();
    let middle = |f: fn(&Hitches) -> f64| {
        let values: Vec<f64> = hitches.iter().map(f).collect();
        stat(&values).map(|s| s.median)
    };
    let hitches = middle(|h| h.startup_ms)
        .zip(middle(|h| h.prewarm_ms))
        .zip(middle(|h| h.switch_ms))
        .map(|((startup_ms, prewarm_ms), switch_ms)| Hitches {
            startup_ms,
            prewarm_ms,
            switch_ms,
        });
    Some(Report {
        scenes,
        info,
        hitches,
        ..first.clone()
    })
}

/// `<device>-<floor>.txt`, a report's file name.
fn file_name(report: &Report) -> String {
    format!("{}-{}.txt", report.device, report.floor.name())
}

/// Where a device's baseline for a floor is kept: `bench/baselines/`.
pub fn baseline_path(root: &std::path::Path, report: &Report) -> std::path::PathBuf {
    root.join("bench/baselines").join(file_name(report))
}

/// Where a device's latest result for a floor is written: `bench/results/`.
pub fn result_path(root: &std::path::Path, report: &Report) -> std::path::PathBuf {
    root.join("bench/results").join(file_name(report))
}

/// Each measure of `now`, against `baseline`'s where there is one, then each slower measure.
pub fn summary(now: &Report, baseline: Option<&Report>) -> String {
    let mut out = String::new();
    let (w, h) = now.size;
    let _ = writeln!(
        out,
        "{} at {w}x{h} ({} floor), {} measured frames",
        now.device,
        now.floor.name(),
        now.frames.1
    );
    if baseline.is_none() {
        let _ = writeln!(
            out,
            "no baseline for {}",
            file_name(now).trim_end_matches(".txt")
        );
    }
    if let Some(h) = &now.hitches {
        let _ = writeln!(out, "startup: {:.3} ms", h.startup_ms);
        let _ = writeln!(
            out,
            "prewarm: {:.3} ms (the night diorama, ahead of the switch)",
            h.prewarm_ms
        );
        let _ = writeln!(
            out,
            "switch: {:.3} ms (longest of {SWITCH_FRAMES} frames after the switch)",
            h.switch_ms
        );
    }
    let find = |scene: &str, measure: &str| -> Option<Stat> {
        let base = baseline?.scenes.iter().find(|s| s.name == scene)?;
        match measure {
            "cpu" => base.cpu,
            "gpu" => base.gpu,
            _ => base
                .passes
                .iter()
                .find(|(l, _)| l == measure)
                .map(|(_, s)| *s),
        }
    };
    for scene in &now.scenes {
        let mut measures: Vec<(String, Stat)> = Vec::new();
        measures.extend(scene.cpu.map(|s| ("cpu".to_string(), s)));
        measures.extend(scene.gpu.map(|s| ("gpu".to_string(), s)));
        measures.extend(scene.passes.iter().cloned());
        for (measure, s) in measures {
            let line = match find(&scene.name, &measure) {
                Some(b) => {
                    let pct = |n: f64, b: f64| (n - b) / b * 100.0;
                    // A pass's 99th percentile is only reported (see `compare`).
                    let unchecked = if measure == "cpu" || measure == "gpu" {
                        ""
                    } else {
                        ", not checked"
                    };
                    format!(
                        "median {:.3} ms (baseline {:.3}, {:+.1}%), p99 {:.3} ms (baseline {:.3}, {:+.1}%{unchecked})",
                        s.median,
                        b.median,
                        pct(s.median, b.median),
                        s.p99,
                        b.p99,
                        pct(s.p99, b.p99)
                    )
                }
                None => format!("median {:.3} ms, p99 {:.3} ms", s.median, s.p99),
            };
            let _ = writeln!(out, "{} {measure}: {line}", scene.name);
        }
    }
    if let Some(baseline) = baseline {
        for s in compare(now, baseline) {
            let _ = writeln!(out, "SLOWER: {} {} {}", s.scene, s.measure, s.which);
        }
    }
    out
}

/// What a [`gi_light_scene`]'s N emitters are (design 3.3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GiLightKind {
    Point,
    Shape,
    Emissive,
    /// Point lights whose positions change every frame.
    Moving,
}

const GI_BENCH_WHITE: TextureId = TextureId(990);

/// The light counts design 3.3 names, and 0 to show what K2's own rays cost.
pub const GI_LIGHT_COUNTS: [usize; 5] = [0, 1, 10, 100, 1000];

/// Design 3.3's scene: a room of dense occluders seen at one logical pixel a world unit, with `n`
/// emitters at seeded positions and colors inside the view.
pub fn gi_light_scene(kind: GiLightKind, n: usize, viewport: (f64, f64), time: f64) -> Scene {
    let mut scene = Scene::default();
    scene.teleport_view(View {
        center: (0.0, 0.0),
        zoom: 1.0,
    });
    let dim = Color::linear(0.05, 0.05, 0.06, 1.0);
    scene
        .set_lighting(vec![LightRange::new(-10..=10, dim)])
        .expect("a valid range");
    let (w, h) = viewport;
    let sprite = |size: (f64, f64), tint: Color| Sprite {
        texture: GI_BENCH_WHITE,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: 4.0,
            height: 4.0,
        },
        size,
        anchor: (0.0, 0.0),
        tint,
    };
    // The floor, taking light and not in GI.
    let floor = Visual::Sprite(sprite((3.0 * w, 3.0 * h), Color::WHITE));
    let node = scene.add(
        Pass::World,
        None,
        -1,
        floor,
        Transform::at(-1.5 * w, -1.5 * h),
    );
    scene
        .set_gi(node, Some(GiNode::none()))
        .expect("a valid node");
    // Occluders: a block in every other cell of a grid over the domain.
    let cell = (w / 16.0).max(16.0);
    let grey = Color::linear(0.5, 0.5, 0.5, 1.0);
    let (columns, rows) = ((1.5 * w / cell) as i32, (1.5 * h / cell) as i32);
    for row in 0..rows {
        for column in 0..columns {
            if (row + column) % 2 == 0 {
                let x = (column as f64 - columns as f64 / 2.0) * cell;
                let y = (row as f64 - rows as f64 / 2.0) * cell;
                let block = Visual::Sprite(sprite((cell / 3.0, cell / 3.0), grey));
                scene.add(Pass::World, None, 0, block, Transform::at(x, y));
            }
        }
    }
    // The emitters, from a fixed linear congruential sequence.
    let mut seed = 0x2545_f491u32;
    let mut next = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f64 / (1u32 << 24) as f64
    };
    for _ in 0..n {
        let (mut x, mut y) = ((next() - 0.5) * w * 0.98, (next() - 0.5) * h * 0.98);
        let color = Color::linear(
            (0.2 + next()) as f32,
            (0.2 + next()) as f32,
            (0.2 + next()) as f32,
            1.0,
        );
        let phase = next() * std::f64::consts::TAU;
        if kind == GiLightKind::Moving {
            let swing = 0.01 * w;
            x = (x + swing * engine_core::math::sin(time + phase)).clamp(-0.49 * w, 0.49 * w);
            y = (y + swing * engine_core::math::cos(time + phase)).clamp(-0.49 * h, 0.49 * h);
        }
        let at = Transform::at(x, y);
        let visual = match kind {
            GiLightKind::Point | GiLightKind::Moving => {
                let (radius, core) = (w / 6.0, w / 48.0);
                Visual::Light(Light::Point(PointLight::new(color, radius, core)))
            }
            GiLightKind::Shape => Visual::Light(Light::Sprite(sprite((8.0, 8.0), color))),
            GiLightKind::Emissive => {
                let glow = Color::glow(color.r, color.g, color.b);
                Visual::Sprite(sprite((8.0, 8.0), glow))
            }
        };
        scene.add(Pass::World, None, 0, visual, at);
    }
    scene
}

/// M3's gate on GI's light scaling (`DECISIONS.md`, "3b-GI M3, part (e)"), from a run's scenes: the
/// cascades at 1,000 emitters at most 3× those of 1 (moving lights against still points' 1); the
/// emitters' drawing at most 0.5 ms at 1,000. Empty when within it. M6 sets the final bar.
pub fn gi_lights_misses(scenes: &[SceneResult]) -> Vec<String> {
    let median = |scene: &SceneResult, label: &str| {
        scene
            .passes
            .iter()
            .find(|(l, _)| l == label)
            .map(|(_, s)| s.median)
    };
    let mut misses = Vec::new();
    for scene in scenes.iter().filter(|s| s.name.ends_with("-1000")) {
        let base = scene.name.trim_end_matches("-1000");
        let one = match base {
            "gi-moving" => "gi-points-1".to_string(),
            _ => format!("{base}-1"),
        };
        let Some(one) = scenes.iter().find(|s| s.name == one) else {
            misses.push(format!("{}: no scene to compare with", scene.name));
            continue;
        };
        // The cascades with their lights, which draw in their own pass.
        let traced = |s: &SceneResult| {
            let lights = median(s, "gi lights").unwrap_or(0.0);
            median(s, "gi cascade").map(|cascade| cascade + lights)
        };
        let cascades = (traced(scene), traced(one));
        if let (Some(now), Some(then)) = cascades
            && now > 3.0 * then
        {
            misses.push(format!(
                "{}: gi cascade {now:.3} ms against {then:.3} ms at 1",
                scene.name
            ));
        }
        let drawing =
            median(scene, "gi inject").unwrap_or(0.0) + median(scene, "gi marks").unwrap_or(0.0);
        if drawing > 0.5 {
            misses.push(format!(
                "{}: drawing the emitters {drawing:.3} ms, at most 0.5",
                scene.name
            ));
        }
    }
    misses
}

/// Renders design 3.3's scenes at `size`, GI at `preset`, and measures them.
/// What GI's scenes held in offscreen targets, for design 3.4's memory budgets. Native only: the web
/// page reports through its own table.
fn say_gi_memory(preset: GiPreset, size: (u32, u32), gi: u64, targets: u64) {
    #[cfg(not(target_arch = "wasm32"))]
    println!(
        "gi memory at {preset:?}, {}x{}: {:.1} MiB in GI's targets, {:.1} MiB in all targets",
        size.0,
        size.1,
        gi as f64 / (1024.0 * 1024.0),
        targets as f64 / (1024.0 * 1024.0)
    );
    #[cfg(target_arch = "wasm32")]
    let _ = (preset, size, gi, targets);
}

pub async fn run_gi_lights<P, F>(
    gpu: &Gpu,
    size: (u32, u32),
    preset: GiPreset,
    frames: (usize, usize),
    mut pause: P,
) -> Result<Vec<SceneResult>, String>
where
    P: FnMut() -> F,
    F: Future<Output = ()>,
{
    let clock = HostClock::new();
    let mut renderer = Renderer::with_samples(gpu, 1)?;
    let mut atlas = AtlasBuilder::new(0);
    atlas.add(GI_BENCH_WHITE, Image::new((4, 4), vec![255; 64])?);
    renderer.load_atlas(gpu, &atlas)?;
    renderer.set_gpu_timing(true);
    renderer.set_groups(vec![LayerGroup::new(-10..=10)])?;
    renderer.set_gi(Some(Gi {
        preset,
        domains: vec![GiDomain::group(0..=0)],
        bounce: 1.0,
        rim: engine_render::gi::GI_RIM,
        disc_budget: engine_render::gi::GI_DISC_BUDGET,
        elevation: engine_render::gi::GI_ELEVATION,
        height_scale: engine_render::gi::GI_HEIGHT_SCALE,
        sky: GiSky::Ambient,
    }))?;
    let target = Target::new(gpu, size);
    let viewport = (size.0 as f64, size.1 as f64);
    let mut cases: Vec<(String, GiLightKind, usize)> = Vec::new();
    for (name, kind) in [
        ("gi-points", GiLightKind::Point),
        ("gi-shapes", GiLightKind::Shape),
        ("gi-sprites", GiLightKind::Emissive),
    ] {
        for n in GI_LIGHT_COUNTS {
            if n > 0 || kind == GiLightKind::Point {
                cases.push((format!("{name}-{n}"), kind, n));
            }
        }
    }
    cases.push(("gi-moving-1000".to_string(), GiLightKind::Moving, 1000));
    let mut scenes = Vec::new();
    for (name, kind, n) in cases {
        println!("  {name}");
        let frame = |renderer: &mut Renderer, i: usize| {
            let scene = gi_light_scene(kind, n, viewport, i as f64 * STEP);
            let frame = scene.frame(1.0, viewport);
            renderer.render(gpu, &frame, viewport, &target, Color::BLACK);
            Ok(())
        };
        let result = measure(
            &name,
            gpu,
            &mut renderer,
            frames,
            1,
            &clock,
            &mut pause,
            frame,
            Repeats::Summed,
        );
        scenes.push(result.await?);
    }
    let memory = renderer.gpu_memory();
    say_gi_memory(preset, size, renderer.gi_target_memory(), memory.targets);
    Ok(scenes)
}

/// A table of each scene's GI passes, for reading and for recording: the CPU, the whole frame's GPU,
/// all of GI's passes together (what the budgets are for), then each.
pub fn gi_lights_table(scenes: &[SceneResult]) -> String {
    const COLUMNS: [&str; 10] = [
        "gi inject",
        "gi marks",
        "gi seed",
        "gi jfa",
        "gi distance",
        "gi cascade",
        "gi integrate",
        "gi surface",
        "gi read",
        "gi lights",
    ];
    let mut out = format!("{:<16}{:>8}{:>8}{:>8}", "scene", "cpu", "gpu", "gi");
    for c in COLUMNS {
        let _ = write!(out, "{:>9}", &c[3..]);
    }
    out.push('\n');
    for scene in scenes {
        let med = |s: &Option<Stat>| s.map_or(0.0, |s| s.median);
        let pass = |c: &str| {
            scene
                .passes
                .iter()
                .find(|(l, _)| l == c)
                .map_or(0.0, |(_, s)| s.median)
        };
        let total: f64 = COLUMNS.iter().map(|c| pass(c)).sum();
        let _ = write!(
            out,
            "{:<16}{:>8.2}{:>8.2}{total:>8.2}",
            scene.name,
            med(&scene.cpu),
            med(&scene.gpu)
        );
        for c in COLUMNS {
            let _ = write!(out, "{:>9.2}", pass(c));
        }
        out.push('\n');
    }
    out
}
