//! `cargo xtask bench-ecs`: times `engine-ecs` against `bevy_ecs` and `hecs` on this machine. The suite
//! itself is the library (`compare`, `scheduling`, `relations`, `snapshots`, `budgets`), so the web build
//! runs the same code; this is its command line.
//!
//! Every scenario runs at 10K, 100K and 1M entities, with 101, 31 and 11 rounds (`DECISIONS.md`, "ECS
//! Phase 7, scale and platform proof").
//!
//! Each round times every ECS once, one after another, so all of them see the same machine load,
//! and a scenario's times are medians over rounds, in nanoseconds per operation. Its ratio to
//! `bevy_ecs`, which decides its target, is the median of each round's own ratio. Iteration gets
//! an untimed warm pass first, so a first touch of cold memory doesn't count. Which ECS goes first
//! rotates each round. Arguments:
//! `--rounds <n>`, `--save` (make this run the device's baseline), `--check` (compare with it),
//! `--device <name>`, `--build <native|web-single|web-threaded>` (whose baseline; default native), `--chunks` (also compare chunk sizes), `--scheduling` (Phase 1's measurements
//! in `scheduling.rs`, instead of the rest), `--relations` (Phase 2's relation-heavy benchmark
//! against `flecs_ecs`, in `relations.rs`, instead of the rest) and `--snapshots` (Phase 3's
//! snapshot, save, restore and template measurements, engine-only, in `snapshots.rs`, instead of the
//! rest) and `--budgets` (Phase 7's agent query and warm restart against their budgets, in
//! `budgets.rs`), and `--from <file>` (judge a web run's lines, which `cargo xtask bench-ecs-web`
//! wrote, against this device and build's baseline, with `--check` or `--save`), and `--limits <out.md>
//! --date <YYYY-MM-DD> <platform>=<file>...` (the limits report from saved runs' output, in
//! `limits.rs`).

use ecs_compare::{
    REGRESSION, SIZES, baseline_key, compare, fails_check, format_baseline, parse_baseline,
    regressions, rounds_for,
};

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    let at = args.iter().position(|a| a == flag)?;
    args.get(at + 1).cloned()
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // A warm restart's child (`--budgets`): restore and exit.
    if args.iter().any(|a| a == engine_reload::warm::RESTORE_FLAG) {
        return ecs_compare::budgets::restore_child(&args);
    }
    // `--rounds` overrides each size's own count; the chunk-size comparison takes it or 101.
    let rounds_given: Option<u32> =
        arg_value(&args, "--rounds").map(|r| r.parse().expect("a round count"));
    let rounds = rounds_given.unwrap_or(101);
    let rounds_said = match rounds_given {
        Some(rounds) => format!("{rounds} at every size"),
        None => SIZES
            .map(|n| format!("{} at {n}", rounds_for(n)))
            .join(", "),
    };
    let device = arg_value(&args, "--device")
        .or_else(|| std::env::var("PROCESSOR_IDENTIFIER").ok())
        .unwrap_or_else(|| "unknown-device".to_owned());
    // Which build this is: `native` here; the web page passes its own (`DECISIONS.md`, "ECS Phase 7").
    let build = arg_value(&args, "--build").unwrap_or_else(|| "native".to_owned());
    let path = format!(
        "{}/baselines/{}.txt",
        env!("CARGO_MANIFEST_DIR"),
        baseline_key(&device, &build)
    );

    if args.iter().any(|a| a == "--relations") {
        let met = ecs_compare::relations::run(rounds_given);
        println!(
            "
rounds: {rounds_said}; device: {device}; build: {build}"
        );
        return if met {
            println!("All gated lines met.");
            std::process::ExitCode::SUCCESS
        } else {
            println!("Gated lines missed.");
            std::process::ExitCode::FAILURE
        };
    }

    if args.iter().any(|a| a == "--snapshots") {
        let met = ecs_compare::snapshots::run(rounds_given);
        println!(
            "
rounds: {rounds_said}; device: {device}; build: {build}"
        );
        return if met {
            println!("All gated lines met.");
            std::process::ExitCode::SUCCESS
        } else {
            println!("Gated lines missed.");
            std::process::ExitCode::FAILURE
        };
    }

    // `--limits <out.md> --date <YYYY-MM-DD> <platform>=<file>...`: the limits report from saved runs.
    if let Some(out) = arg_value(&args, "--limits") {
        let date = arg_value(&args, "--date").expect("--limits needs --date YYYY-MM-DD");
        let mut sections: Vec<ecs_compare::limits::Section> = Vec::new();
        for arg in &args {
            let Some((platform, file)) = arg.split_once('=') else {
                continue;
            };
            let text = std::fs::read_to_string(file).unwrap_or_else(|e| panic!("{file}: {e}"));
            // A web run marks a page that didn't finish with `=== <mode> at <size>` then `ERROR`.
            let mut failed = Vec::new();
            let mut heading = "";
            for line in text.lines() {
                if let Some(h) = line.strip_prefix("=== ") {
                    heading = h;
                } else if line.starts_with("ERROR") {
                    failed.push(heading.to_owned());
                }
            }
            match sections.iter_mut().find(|s| s.platform == platform) {
                Some(section) => {
                    section
                        .points
                        .extend(ecs_compare::limits::parse_report(&text));
                    section.failed.extend(failed);
                }
                None => sections.push(ecs_compare::limits::Section {
                    platform: platform.to_owned(),
                    points: ecs_compare::limits::parse_report(&text),
                    failed,
                }),
            }
        }
        std::fs::write(&out, ecs_compare::limits::render(&device, &date, &sections))
            .unwrap_or_else(|e| panic!("{out}: {e}"));
        println!("wrote {out}");
        return std::process::ExitCode::SUCCESS;
    }

    if args.iter().any(|a| a == "--budgets") {
        let met = ecs_compare::budgets::run(rounds_given);
        println!("\nrounds: {rounds_said}; device: {device}; build: {build}");
        return if met {
            println!("All gated budgets met.");
            std::process::ExitCode::SUCCESS
        } else {
            println!("Gated budgets missed.");
            std::process::ExitCode::FAILURE
        };
    }

    if args.iter().any(|a| a == "--scheduling") {
        let met = ecs_compare::scheduling::run(rounds_given);
        println!("\nrounds: {rounds_said}; device: {device}; build: {build}");
        return if met {
            println!("All hard checks met.");
            std::process::ExitCode::SUCCESS
        } else {
            println!("Hard checks missed.");
            std::process::ExitCode::FAILURE
        };
    }

    // A web run's lines, judged here, where the baselines are.
    let (mut passed, lines) = match arg_value(&args, "--from") {
        Some(from) => {
            let text = std::fs::read_to_string(&from).unwrap_or_else(|e| panic!("{from}: {e}"));
            (true, parse_baseline(&text))
        }
        None => compare::table(&compare::run_all(rounds_given)),
    };

    if args.iter().any(|a| a == "--chunks") {
        compare::compare_chunks(rounds.min(25));
    }

    if args.iter().any(|a| a == "--check") {
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let slower = regressions(&parse_baseline(&text), &lines);
                for (name, ratio) in &slower {
                    if fails_check(name) {
                        println!(
                            "REGRESSION: {name} is {ratio:.2}x its baseline (limit {REGRESSION})"
                        );
                        passed = false;
                    } else {
                        println!(
                            "report only: {name} is {ratio:.2}x its baseline (limit {REGRESSION})"
                        );
                    }
                }
            }
            Err(error) => {
                println!("no baseline at {path}: {error}");
                passed = false;
            }
        }
    }
    if args.iter().any(|a| a == "--save") {
        std::fs::create_dir_all(format!("{}/baselines", env!("CARGO_MANIFEST_DIR"))).unwrap();
        std::fs::write(&path, format_baseline(&lines)).unwrap();
        println!("saved {path}");
    }

    println!("rounds: {rounds_said}; device: {device}; build: {build}");
    if passed {
        println!("All targets met.");
        std::process::ExitCode::SUCCESS
    } else {
        println!("Targets missed.");
        std::process::ExitCode::FAILURE
    }
}
