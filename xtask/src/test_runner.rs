//! `cargo xtask test [--jobs <n>] [<cargo test options>] [-- <filters>]` (`DECISIONS.md`, "Test
//! speed"): builds the tests with `cargo test --no-run`, then runs each test as its own process,
//! several at a time, longest first by the times kept in `target/test-times.txt`. Run in one
//! process, the GPU tests' heaviest took turns behind a lock and the CPU sat a third busy. Tests in
//! the binaries that draw on both native rasterizers run once per rasterizer
//! (`ENGINE_RASTERIZERS`), which halves the longest.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;
use std::time::Instant;

/// Test binaries whose tests loop over WARP and lavapipe (`engine_testkit::pixels::native_rasterizers`).
const SPLIT: [&str; 2] = ["gpu", "look_gate"];
const RASTERIZERS: [&str; 2] = ["warp", "lavapipe"];
const TIMES: &str = "target/test-times.txt";

/// One test process: a binary, a test in it, and the rasterizer it's limited to, if any.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Job {
    pub exe: String,
    pub binary: String,
    pub test: String,
    pub rasterizer: Option<&'static str>,
}

impl Job {
    /// The job's name in reports and the times file.
    pub fn name(&self) -> String {
        match self.rasterizer {
            Some(r) => format!("{}::{} [{r}]", self.binary, self.test),
            None => format!("{}::{}", self.binary, self.test),
        }
    }
}

/// The runner's own options, and the rest for `cargo test`.
#[derive(Debug, PartialEq, Eq)]
pub struct Options {
    pub jobs: usize,
    pub cargo: Vec<String>,
    pub filters: Vec<String>,
}

/// Parses `--jobs <n>` and the filters after `--`; everything else goes to `cargo test`.
pub fn parse(args: &[String], default_jobs: usize) -> Result<Options, String> {
    let (before, filters) = match args.iter().position(|a| a == "--") {
        Some(i) => (&args[..i], args[i + 1..].to_vec()),
        None => (args, Vec::new()),
    };
    let mut jobs = default_jobs;
    let mut cargo = Vec::new();
    let mut i = 0;
    while i < before.len() {
        if before[i] == "--jobs" {
            let n = before.get(i + 1).ok_or("--jobs needs a number")?;
            jobs = n
                .parse()
                .ok()
                .filter(|&n: &usize| n > 0)
                .ok_or(format!("--jobs takes a number above 0, not {n}"))?;
            i += 2;
        } else {
            cargo.push(before[i].clone());
            i += 1;
        }
    }
    Ok(Options {
        jobs,
        cargo,
        filters,
    })
}

/// The test executables in `cargo test --no-run --message-format=json` output.
pub fn executables(json: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in json.lines() {
        if !line.contains("\"reason\":\"compiler-artifact\"") {
            continue;
        }
        let Some(start) = line.find("\"executable\":\"") else {
            continue;
        };
        let rest = &line[start + "\"executable\":\"".len()..];
        let mut path = String::new();
        let mut chars = rest.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' => match chars.next() {
                    Some('/') => path.push('/'),
                    Some('"') => path.push('"'),
                    Some(other) => path.push(other),
                    None => break,
                },
                c => path.push(c),
            }
        }
        out.push(path);
    }
    out
}

/// The tests a test binary lists (`--list`): lines `name: test`.
pub fn listed(list: &str) -> Vec<String> {
    list.lines()
        .filter_map(|l| l.trim_end().strip_suffix(": test"))
        .map(str::to_string)
        .collect()
}

/// A test binary's name without cargo's hash: `gpu-3ead0bfe8e35f7be.exe` is `gpu`.
pub fn binary_name(exe: &str) -> String {
    let file = Path::new(exe)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    match file.rsplit_once('-') {
        Some((name, hash)) if hash.len() == 16 && hash.chars().all(|c| c.is_ascii_hexdigit()) => {
            name.to_string()
        }
        _ => file,
    }
}

/// The jobs for `tests` of the binary at `exe`, one per rasterizer for [`SPLIT`] binaries, kept to
/// those whose name contains a filter, if there are filters.
pub fn jobs_for(exe: &str, tests: &[String], filters: &[String]) -> Vec<Job> {
    let binary = binary_name(exe);
    let split = SPLIT.contains(&binary.as_str());
    let mut out = Vec::new();
    for test in tests {
        if !filters.is_empty() && !filters.iter().any(|f| test.contains(f.as_str())) {
            continue;
        }
        let rasterizers: Vec<Option<&'static str>> = if split {
            RASTERIZERS.iter().map(|&r| Some(r)).collect()
        } else {
            vec![None]
        };
        for rasterizer in rasterizers {
            out.push(Job {
                exe: exe.to_string(),
                binary: binary.clone(),
                test: test.clone(),
                rasterizer,
            });
        }
    }
    out
}

/// Recorded times: a job's name, a tab and its seconds, a line each.
pub fn read_times(text: &str) -> HashMap<String, f64> {
    text.lines()
        .filter_map(|l| {
            let (name, secs) = l.rsplit_once('\t')?;
            Some((name.to_string(), secs.parse().ok()?))
        })
        .collect()
}

pub fn write_times(times: &HashMap<String, f64>) -> String {
    let mut names: Vec<&String> = times.keys().collect();
    names.sort();
    names
        .into_iter()
        .map(|n| format!("{n}\t{:.1}\n", times[n]))
        .collect()
}

/// `jobs` longest first by `times`; jobs without a time first of all, as they may be long.
pub fn order(mut jobs: Vec<Job>, times: &HashMap<String, f64>) -> Vec<Job> {
    jobs.sort_by(|a, b| {
        let t = |j: &Job| times.get(&j.name()).copied().unwrap_or(f64::INFINITY);
        t(b).total_cmp(&t(a)).then_with(|| a.name().cmp(&b.name()))
    });
    jobs
}

struct Outcome {
    job: Job,
    seconds: f64,
    passed: bool,
    output: String,
}

/// Builds and runs the tests; Ok with the number run when every one passed.
pub fn run(cargo: &str, root: &Path, args: &[String]) -> Result<usize, String> {
    let default_jobs = std::thread::available_parallelism().map_or(4, |n| (n.get() / 2).max(1));
    let options = parse(args, default_jobs)?;
    let begun = Instant::now();
    let built = Command::new(cargo)
        .current_dir(root)
        .args(["test", "--no-run", "--message-format=json"])
        .args(&options.cargo)
        .output()
        .map_err(|e| format!("could not start cargo: {e}"))?;
    if !built.status.success() {
        eprint!("{}", String::from_utf8_lossy(&built.stderr));
        return Err("the tests didn't build".into());
    }
    let mut jobs = Vec::new();
    for exe in executables(&String::from_utf8_lossy(&built.stdout)) {
        let list = Command::new(&exe)
            .args(["--list"])
            .output()
            .map_err(|e| format!("could not list {exe}: {e}"))?;
        let tests = listed(&String::from_utf8_lossy(&list.stdout));
        jobs.extend(jobs_for(&exe, &tests, &options.filters));
    }
    let times_path = root.join(TIMES);
    let mut times = read_times(&std::fs::read_to_string(&times_path).unwrap_or_default());
    let total = jobs.len();
    eprintln!(
        "==> {total} tests, {} at a time (built in {:.0} s)",
        options.jobs,
        begun.elapsed().as_secs_f64()
    );
    let queue = Mutex::new(VecDeque::from(order(jobs, &times)));
    let outcomes = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..options.jobs {
            scope.spawn(|| {
                loop {
                    let Some(job) = queue.lock().unwrap().pop_front() else {
                        return;
                    };
                    let started = Instant::now();
                    let mut command = Command::new(&job.exe);
                    command.args(["--exact", &job.test, "--test-threads=1"]);
                    if let Some(r) = job.rasterizer {
                        command.env("ENGINE_RASTERIZERS", r);
                    }
                    let (passed, output) = match command.output() {
                        Ok(o) => (
                            o.status.success(),
                            format!(
                                "{}{}",
                                String::from_utf8_lossy(&o.stdout),
                                String::from_utf8_lossy(&o.stderr)
                            ),
                        ),
                        Err(e) => (false, format!("could not start it: {e}")),
                    };
                    let seconds = started.elapsed().as_secs_f64();
                    eprintln!(
                        "{} {seconds:7.1}s {}",
                        if passed { "ok  " } else { "FAIL" },
                        job.name()
                    );
                    outcomes.lock().unwrap().push(Outcome {
                        job,
                        seconds,
                        passed,
                        output,
                    });
                }
            });
        }
    });
    let outcomes = outcomes.into_inner().unwrap();
    for o in &outcomes {
        times.insert(o.job.name(), o.seconds);
    }
    let _ = std::fs::write(&times_path, write_times(&times));
    let failed: Vec<&Outcome> = outcomes.iter().filter(|o| !o.passed).collect();
    for o in &failed {
        eprintln!("\n---- {} ----\n{}", o.job.name(), o.output.trim_end());
    }
    eprintln!(
        "==> {} of {total} passed in {:.0} s",
        total - failed.len(),
        begun.elapsed().as_secs_f64()
    );
    if failed.is_empty() {
        Ok(total)
    } else {
        Err(format!(
            "{} failed: {}",
            failed.len(),
            failed
                .iter()
                .map(|o| o.job.name())
                .collect::<Vec<_>>()
                .join(", ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn options_take_jobs_and_filters_and_pass_the_rest_to_cargo() {
        let o = parse(
            &s(&["-p", "engine-render", "--jobs", "6", "--", "gi_", "fog"]),
            4,
        )
        .unwrap();
        assert_eq!(
            o,
            Options {
                jobs: 6,
                cargo: s(&["-p", "engine-render"]),
                filters: s(&["gi_", "fog"]),
            }
        );
        assert_eq!(parse(&[], 4).unwrap().jobs, 4);
        assert!(parse(&s(&["--jobs", "0"]), 4).is_err());
        assert!(parse(&s(&["--jobs"]), 4).is_err());
    }

    #[test]
    fn executables_come_from_cargos_artifact_messages() {
        let json = concat!(
            r#"{"reason":"compiler-artifact","target":{"name":"engine_render"},"executable":null}"#,
            "\n",
            r#"{"reason":"compiler-artifact","executable":"C:\\repo\\target\\debug\\deps\\gpu-3ead0bfe8e35f7be.exe","fresh":true}"#,
            "\n",
            r#"{"reason":"build-finished","success":true}"#,
        );
        assert_eq!(
            executables(json),
            ["C:\\repo\\target\\debug\\deps\\gpu-3ead0bfe8e35f7be.exe"]
        );
    }

    #[test]
    fn tests_are_listed_and_named_without_cargos_hash() {
        let list = "a_test: test\nsome::nested: test\nbench_x: bench\n\n2 tests, 1 benchmark\n";
        assert_eq!(listed(list), ["a_test", "some::nested"]);
        assert_eq!(binary_name("C:\\t\\deps\\gpu-3ead0bfe8e35f7be.exe"), "gpu");
        assert_eq!(
            binary_name("/t/deps/look_gate-0123456789abcdef"),
            "look_gate"
        );
        assert_eq!(binary_name("/t/deps/plain"), "plain");
    }

    #[test]
    fn gpu_tests_run_once_per_rasterizer_and_filters_keep_matches() {
        let tests = s(&["gi_fog", "triangle"]);
        let jobs = jobs_for("/t/gpu-3ead0bfe8e35f7be", &tests, &[]);
        let names: Vec<String> = jobs.iter().map(Job::name).collect();
        assert_eq!(
            names,
            [
                "gpu::gi_fog [warp]",
                "gpu::gi_fog [lavapipe]",
                "gpu::triangle [warp]",
                "gpu::triangle [lavapipe]"
            ]
        );
        let jobs = jobs_for("/t/fog-3ead0bfe8e35f7be", &tests, &s(&["fog"]));
        assert_eq!(
            jobs.iter().map(Job::name).collect::<Vec<_>>(),
            ["fog::gi_fog"]
        );
    }

    #[test]
    fn jobs_run_longest_first_and_unknown_ones_before_all() {
        let job = |t: &str| Job {
            exe: "x".into(),
            binary: "b".into(),
            test: t.into(),
            rasterizer: None,
        };
        let times = read_times("b::short\t1.0\nb::long\t90.5\n");
        assert_eq!(times["b::long"], 90.5);
        let ordered = order(vec![job("short"), job("long"), job("new")], &times);
        let names: Vec<String> = ordered.iter().map(|j| j.test.clone()).collect();
        assert_eq!(names, ["new", "long", "short"]);
        assert_eq!(read_times(&write_times(&times)), times);
    }
}
