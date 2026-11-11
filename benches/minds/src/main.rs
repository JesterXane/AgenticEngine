//! `cargo xtask bench-minds`: times Living Minds' systems and mind networks on this machine. The
//! benchmarks themselves are the library, so the web build runs the same code; this is its
//! command line.
//!
//! Arguments: `--rounds <n>` (timed runs of each batch size; 31), `--steps <n>` (a village's
//! timed steps; 1200), `--no-gpu` (leave the GPU out of a build that has it), `--save` (make this
//! run the device's baseline), `--check` (compare with it, and fail if a line is slower than
//! `stats::REGRESSION` times its baseline), `--device <name>` and `--build <name>` (whose
//! baseline; this processor's, and `native` or `native-gpu`), and `--from <file>` (judge a web run's
//! lines, which `cargo xtask bench-minds-web` wrote, with `--save` or `--check`, without a run here).

use std::process::ExitCode;

use minds_bench::stats::{REGRESSION, baseline_key, format_baseline, parse_baseline, regressions};
use minds_bench::{Options, run};

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    let at = args.iter().position(|arg| arg == flag)?;
    args.get(at + 1).cloned()
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|arg| arg == flag);
    let mut options = Options::default();
    if let Some(rounds) = arg_value(&args, "--rounds") {
        options.rounds = rounds.parse().expect("--rounds takes a count");
    }
    if let Some(steps) = arg_value(&args, "--steps") {
        options.steps = steps.parse().expect("--steps takes a count");
    }
    options.gpu = cfg!(feature = "gpu") && !has("--no-gpu");

    let device = arg_value(&args, "--device")
        .or_else(|| std::env::var("PROCESSOR_IDENTIFIER").ok())
        .unwrap_or_else(|| "unknown-device".to_owned());
    // A run with the GPU has lines a run without doesn't, so each has its own baseline.
    let build = arg_value(&args, "--build").unwrap_or_else(|| {
        if options.gpu {
            "native-gpu".to_owned()
        } else {
            "native".to_owned()
        }
    });
    let path = format!(
        "{}/baselines/{}.txt",
        env!("CARGO_MANIFEST_DIR"),
        baseline_key(&device, &build)
    );

    // A web run's lines, which `cargo xtask bench-minds-web` wrote, are judged without a run here.
    let lines = match arg_value(&args, "--from") {
        Some(file) => {
            let read = std::fs::read_to_string(&file)
                .map_err(|error| error.to_string())
                .and_then(|text| parse_baseline(&text));
            match read {
                Ok(lines) => lines,
                Err(problem) => {
                    eprintln!("could not read the lines in {file}: {problem}");
                    return ExitCode::FAILURE;
                }
            }
        }
        None => {
            let report = run(&options);
            print!("{}", report.text);
            report.lines
        }
    };
    println!("\ndevice: {device}; build: {build}");

    if has("--save") {
        if let Err(error) = std::fs::write(&path, format_baseline(&lines)) {
            eprintln!("could not write the baseline {path}: {error}");
            return ExitCode::FAILURE;
        }
        println!("Saved the baseline: {path}");
    }
    if has("--check") {
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                eprintln!("no baseline to check against at {path}: {error}");
                return ExitCode::FAILURE;
            }
        };
        let baseline = match parse_baseline(&text) {
            Ok(baseline) => baseline,
            Err(problem) => {
                eprintln!("the baseline {path} is malformed: {problem}");
                return ExitCode::FAILURE;
            }
        };
        let slower = regressions(&baseline, &lines);
        if slower.is_empty() {
            println!("No line is slower than {REGRESSION} times its baseline.");
        } else {
            for (name, ratio) in &slower {
                println!("SLOWER: {name} is {ratio:.2} times its baseline");
            }
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}
