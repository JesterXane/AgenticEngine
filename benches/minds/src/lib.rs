//! Living Minds' benchmarks (`DECISIONS.md`, "Living Minds mind networks, step 14";
//! `docs/spec/minds.md`, "Benchmarks"). `cargo xtask bench-minds` runs them.
//!
//! Two things are measured, and only measured: nothing here chooses a device or changes a game.
//!
//! - **Each system's cost** in a village of 50 and of 1,000, on one thread, against R12's 1 ms of
//!   main-thread time a frame.
//! - **The mind networks' batches** on the CPU and, with the `gpu` feature, the GPU: plain
//!   numbers up, one tick, plain numbers back. From these come the batch size where the GPU
//!   overtakes, and what the spec's tier table costs a frame.

pub mod batches;
pub mod clock;
pub mod lines;
pub mod stats;
pub mod systems;
pub mod village;
#[cfg(target_arch = "wasm32")]
pub mod web;

use engine_minds_nn::dialogue::{DialogueModel, DialogueShape};
use engine_minds_nn::nets::MindNets;
use engine_minds_nn::{Device, cpu, device_name};

use crate::stats::{TIER_BATCHES, crossover, mean_per_frame, median, ms, percentile};

/// R12's bar: a millisecond of main-thread time a frame, in nanoseconds.
pub const R12_NS: f64 = 1.0e6;

/// How many events the salience net is timed judging at once.
const EVENTS: usize = 50;

/// What to run.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// Timed runs of each batch size.
    pub rounds: u32,
    /// A village's untimed steps, then its timed ones.
    pub warm_steps: u32,
    pub steps: u32,
    /// The village sizes to run.
    pub villages: Vec<usize>,
    /// The batch sizes to time.
    pub batches: Vec<usize>,
    pub seed: u64,
    /// Whether to time the GPU as well. It only can in a build with the `gpu` feature.
    pub gpu: bool,
    /// The dialogue model whose line is timed, or nothing to leave the line out.
    pub line: Option<DialogueShape>,
}

impl Default for Options {
    /// The run decided: villages of 50 and 1,000 for twenty game seconds after ten of warm-up,
    /// and 31 rounds of each batch size.
    fn default() -> Options {
        Options {
            rounds: 31,
            warm_steps: 600,
            steps: 1_200,
            villages: vec![50, 1_000],
            batches: batches::BATCHES.to_vec(),
            seed: 1,
            gpu: true,
            line: Some(DialogueShape::BASELINE),
        }
    }
}

/// What a run found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// The report, for a person, with a `LINE name nanoseconds` line for each of `lines`.
    pub text: String,
    /// Each measured line's name and time in nanoseconds: what a baseline file holds.
    pub lines: Vec<(String, f64)>,
}

impl Report {
    fn say(&mut self, text: impl AsRef<str>) {
        self.text.push_str(text.as_ref());
        self.text.push('\n');
    }

    fn line(&mut self, name: String, ns: f64) {
        self.lines.push((name, ns));
    }
}

/// Whether a time is within R12's millisecond.
fn against_r12(ns: f64) -> &'static str {
    if ns <= R12_NS { "within" } else { "over" }
}

/// The GPU device, in a build that has one compiled in.
fn gpu_device() -> Option<Device> {
    #[cfg(feature = "gpu")]
    {
        Some(engine_minds_nn::gpu())
    }
    #[cfg(not(feature = "gpu"))]
    {
        None
    }
}

/// Runs each village, and gives each one's size with its median frame time.
fn systems_section(report: &mut Report, options: &Options) -> Vec<(usize, f64)> {
    let mut frames = Vec::new();
    for &npcs in &options.villages {
        let run = systems::run_systems(npcs, options.warm_steps, options.steps, options.seed);
        let (middle, high, worst) = (
            median(&run.frames_ns),
            percentile(&run.frames_ns, 0.99),
            percentile(&run.frames_ns, 1.0),
        );
        let summary = run.summary;
        report.say(format!(
            "\n== Systems: a village of {npcs} on one thread, {} steps after {} of warm-up ==",
            options.steps, options.warm_steps
        ));
        report.say(format!(
            "minds: {} near, {} mid, {} far; {} acting, {} going, {} idle, {} undecided; {} chats; {} episodes",
            summary.near,
            summary.mid,
            summary.far,
            summary.acting,
            summary.going,
            summary.idle,
            summary.undecided,
            summary.chats,
            summary.episodes
        ));
        report.say(format!(
            "frame: median {} ms ({} R12's 1 ms), 99th percentile {} ms ({}), worst {} ms ({})",
            ms(middle),
            against_r12(middle),
            ms(high),
            against_r12(high),
            ms(worst),
            against_r12(worst)
        ));
        report.say(format!(
            "{:<24}{:>14}{:>10}",
            "system", "mean ms/frame", "share"
        ));
        let total: f64 = run.systems_ns.iter().map(|(_, ns)| ns).sum::<f64>() + run.sync_ns;
        let share = |ns: f64| {
            if total > 0.0 {
                format!("{:.1}%", 100.0 * ns / total)
            } else {
                "-".to_owned()
            }
        };
        for &(system, ns) in &run.systems_ns {
            report.say(format!("{system:<24}{:>14}{:>10}", ms(ns), share(ns)));
        }
        report.say(format!(
            "{:<24}{:>14}{:>10}",
            "(applying commands)",
            ms(run.sync_ns),
            share(run.sync_ns)
        ));
        report.line(format!("systems {npcs} frame"), middle);
        for &(system, ns) in &run.systems_ns {
            report.line(format!("systems {npcs} {system}"), ns);
        }
        frames.push((npcs, middle));
    }
    frames
}

/// One device's batch times: each batch size with its median, in nanoseconds.
fn time_batches(
    report: &mut Report,
    options: &Options,
    nets: &MindNets,
    device: &Device,
    name: &str,
) -> Vec<(usize, f64)> {
    options
        .batches
        .iter()
        .map(|&npcs| {
            let middle = median(&batches::time_ticks(nets, device, npcs, options.rounds));
            report.line(format!("tick {name} {npcs}"), middle);
            (npcs, middle)
        })
        .collect()
}

/// The three tier batches' times, if all three sizes were timed.
fn tier_times(times: &[(usize, f64)]) -> Option<[f64; 3]> {
    let of = |size: usize| {
        times
            .iter()
            .find(|(npcs, _)| *npcs == size)
            .map(|(_, ns)| *ns)
    };
    Some([
        of(TIER_BATCHES[0].0)?,
        of(TIER_BATCHES[1].0)?,
        of(TIER_BATCHES[2].0)?,
    ])
}

fn tier_lines(report: &mut Report, device: &str, times: [f64; 3]) {
    let largest = times.iter().copied().fold(0.0, f64::max);
    let (at_60, at_30) = (mean_per_frame(times, 60.0), mean_per_frame(times, 30.0));
    report.say(format!(
        "{device}: mean {} ms a frame at 60 fps ({} R12's 1 ms), {} ms a frame at 30 fps ({}); the largest single batch is {} ms ({})",
        ms(at_60),
        against_r12(at_60),
        ms(at_30),
        against_r12(at_30),
        ms(largest),
        against_r12(largest)
    ));
}

fn networks_section(report: &mut Report, options: &Options, frames: &[(usize, f64)]) {
    let cpu_device = cpu();
    let nets = MindNets::seeded(batches::TABLES, options.seed, &cpu_device);
    let gpu_device = if options.gpu { gpu_device() } else { None };

    report.say(format!(
        "\n== Mind networks: upload, tick, read back; {} candidates a mind; median of {} rounds ==",
        batches::CANDIDATES,
        options.rounds
    ));
    report.say(format!("CPU: {}", device_name(&cpu_device)));
    let cpu_times = time_batches(report, options, &nets, &cpu_device, "cpu");
    let gpu_times = match &gpu_device {
        Some(device) => {
            report.say(format!("GPU: {}", device_name(device)));
            let on_gpu = nets.on(device);
            Some(time_batches(report, options, &on_gpu, device, "gpu"))
        }
        None => {
            report.say("GPU: not timed (this build or this run leaves it out)");
            None
        }
    };

    report.say(format!(
        "{:>7}{:>12}{:>14}{:>12}{:>14}",
        "minds", "cpu ms", "us a mind", "gpu ms", "us a mind"
    ));
    let per_mind = |ns: f64, npcs: usize| format!("{:.2}", ns / 1.0e3 / npcs as f64);
    for (at, &(npcs, cpu_ns)) in cpu_times.iter().enumerate() {
        let (gpu_ms, gpu_each) = match &gpu_times {
            Some(times) => (ms(times[at].1), per_mind(times[at].1, npcs)),
            None => ("-".to_owned(), "-".to_owned()),
        };
        report.say(format!(
            "{npcs:>7}{:>12}{:>14}{gpu_ms:>12}{gpu_each:>14}",
            ms(cpu_ns),
            per_mind(cpu_ns, npcs)
        ));
    }
    if let Some(gpu_times) = &gpu_times {
        let both: Vec<(usize, f64, f64)> = cpu_times
            .iter()
            .zip(gpu_times)
            .map(|(&(npcs, cpu_ns), &(_, gpu_ns))| (npcs, cpu_ns, gpu_ns))
            .collect();
        match crossover(&both) {
            Some(npcs) => report.say(format!(
                "crossover: the GPU is no slower from a batch of {npcs} minds up, among the sizes timed"
            )),
            None => report
                .say("crossover: none among the sizes timed; the CPU is faster at the largest"),
        }
    }

    report.say(
        "\n== The spec's tier table: 50 Near minds at 10 Hz, 200 Mid at 1 Hz, 750 Far once a minute ==",
    );
    let cpu_tiers = tier_times(&cpu_times);
    match cpu_tiers {
        Some(times) => tier_lines(report, "CPU", times),
        None => report.say("tier table: not worked out; it needs batches of 50, 200 and 750"),
    }
    if let Some(times) = gpu_times.as_deref().and_then(tier_times) {
        tier_lines(report, "GPU", times);
        report.say(format!(
            "GPU node estimates, a round trip as the calling thread sees it: 50 minds {} ms, 200 minds {} ms, 750 minds {} ms",
            ms(times[0]),
            ms(times[1]),
            ms(times[2])
        ));
    }
    if let (Some(times), Some(&(npcs, frame))) =
        (cpu_tiers, frames.iter().find(|(npcs, _)| *npcs == 1_000))
    {
        let ticks = mean_per_frame(times, 60.0);
        report.say(format!(
            "together on the CPU at 60 fps: the village of {npcs}'s systems, {} ms, and its mind ticks, {} ms, are {} ms a frame ({} R12's 1 ms). The networks don't run in the village yet, so this adds two measurements.",
            ms(frame),
            ms(ticks),
            ms(frame + ticks),
            against_r12(frame + ticks)
        ));
    }

    report.say(format!(
        "\n== Salience net: {EVENTS} events judged at once; median of {} rounds ==",
        options.rounds
    ));
    let cpu_verdicts = median(&batches::time_verdicts(
        &nets,
        &cpu_device,
        EVENTS,
        options.rounds,
    ));
    report.line(format!("salience cpu {EVENTS}"), cpu_verdicts);
    report.say(format!("CPU: {} ms", ms(cpu_verdicts)));
    if let Some(device) = &gpu_device {
        let on_gpu = nets.on(device);
        let gpu_verdicts = median(&batches::time_verdicts(
            &on_gpu,
            device,
            EVENTS,
            options.rounds,
        ));
        report.line(format!("salience gpu {EVENTS}"), gpu_verdicts);
        report.say(format!("GPU: {} ms", ms(gpu_verdicts)));
    }
}

/// Whether a line's time is within R12's half a second.
fn against_r12_line(ns: f64) -> &'static str {
    if ns <= lines::R12_LINE_NS {
        "within"
    } else {
        "over"
    }
}

fn lines_section(report: &mut Report, options: &Options) {
    let Some(shape) = options.line else {
        return;
    };
    let cpu_device = cpu();
    let model = DialogueModel::seeded(shape, options.seed, &cpu_device);
    report.say(format!(
        "
== Dialogue line: {} tokens after a prefix of {}; a model of {} weights, random; median of {} rounds ==",
        lines::WRITTEN,
        lines::PREFIX,
        shape.weights(),
        options.rounds
    ));
    let on_cpu = median(&lines::time_lines(&model, &cpu_device, options.rounds));
    report.line(format!("line cpu {}", lines::WRITTEN), on_cpu);
    report.say(format!(
        "CPU: {} ms ({} R12's 0.5 s)",
        ms(on_cpu),
        against_r12_line(on_cpu)
    ));
    let gpu_device = if options.gpu { gpu_device() } else { None };
    if let Some(device) = &gpu_device {
        let on_gpu = median(&lines::time_lines(
            &model.on(device),
            device,
            options.rounds,
        ));
        report.line(format!("line gpu {}", lines::WRITTEN), on_gpu);
        report.say(format!(
            "GPU: {} ms ({} R12's 0.5 s)",
            ms(on_gpu),
            against_r12_line(on_gpu)
        ));
    }
}

/// Runs the benchmarks.
pub fn run(options: &Options) -> Report {
    let mut report = Report::default();
    report
        .say("Living Minds benchmarks. The networks' weights are random: nothing is trained yet.");
    let frames = systems_section(&mut report, options);
    networks_section(&mut report, options, &frames);
    lines_section(&mut report, options);
    report.say("");
    for (name, ns) in report.lines.clone() {
        report.say(format!("LINE {name} {ns:.3}"));
    }
    report
}
