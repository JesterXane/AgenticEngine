//! Repo tasks, run with `cargo xtask <task>`.
//!
//! `check` is the full suite (CLAUDE.md rule 5): formatting, clippy and every crate's tests,
//! both natively and as WebAssembly (in Node, or in the pinned headless Chrome for browser
//! tests), then the Safari 26 WebAssembly gate on the test binaries and on the demo's web
//! build.

mod font;
mod gi_reference;
#[cfg(test)]
mod lint_ban;
mod look_art;
mod pack;
mod safari;
mod sha256;
mod test_runner;
mod tools;
mod web;
mod zip;

use web::BrowserGpu;

use std::process::{Command, ExitCode};

/// What one step of a task does.
#[derive(Debug, PartialEq, Eq)]
enum Action {
    /// A `cargo` invocation with these arguments.
    Cargo(Vec<&'static str>),
    /// The same, with the pinned Chrome for Testing set up for browser tests on that GPU.
    CargoInChrome(BrowserGpu, Vec<&'static str>),
    /// [`test_runner::run`] with these `cargo test` arguments: each test its own process.
    Tests(Vec<&'static str>),
    /// [`safari::run`]: release Wasm binaries validated against Safari 26's features.
    SafariGate,
    /// [`web::build_demo`] on a package, then its final `.wasm` through the Safari 26 gate.
    WebDemo(&'static str),
}

#[derive(Debug, PartialEq, Eq)]
struct Step {
    name: &'static str,
    action: Action,
}

#[derive(Debug, PartialEq, Eq)]
enum Task {
    Check,
    FetchTools,
    /// [`test_runner::run`] with these arguments.
    Test(Vec<String>),
    /// [`font::run`] on a font, an output stem and an optional character file.
    BakeFont {
        font: String,
        out: String,
        chars: Option<String>,
    },
    /// [`pack::run`] on a manifest and an output folder.
    PackAtlas {
        manifest: String,
        out: String,
    },
    /// [`look_art::run`]: the look test's art, painted and packed.
    GenLookArt,
    /// The timing harness: `look-test-bench` in release with these arguments.
    Bench(Vec<String>),
    /// [`web::package_itch`]: the look test's web build as an itch.io upload.
    PackageItch,
    /// [`gi_reference::run`]: the 3b-GI CPU references (all, or `only` the one named), in
    /// release.
    GiReference {
        only: Option<String>,
    },
}

const USAGE: &str = "usage: cargo xtask check | cargo xtask test [--jobs <n>] [<cargo test options>] [-- <filters>] | cargo xtask fetch-tools |                      cargo xtask bake-font [<font.ttf> <out-stem> [<chars.txt>]] |                      cargo xtask pack-atlas <manifest> <out dir> | cargo xtask gen-look-art |                      cargo xtask bench [--floor desktop|deck|phone] [--device <key>]                      [--frames <warm-up> <measured>] [--runs <n>] [--save] [--compare <file>] |                      cargo xtask package-itch | cargo xtask gi-reference [--only <name>]";

fn parse_task(args: &[String]) -> Result<Task, String> {
    match args {
        [task] if task == "check" => Ok(Task::Check),
        [task, rest @ ..] if task == "test" => Ok(Task::Test(rest.to_vec())),
        [task] if task == "fetch-tools" => Ok(Task::FetchTools),
        [task] if task == "bake-font" => Ok(Task::BakeFont {
            font: font::NOTO_SANS.into(),
            out: font::NOTO_SANS_OUT.into(),
            chars: None,
        }),
        [task, font, out, rest @ ..] if task == "bake-font" && rest.len() <= 1 => {
            Ok(Task::BakeFont {
                font: font.clone(),
                out: out.clone(),
                chars: rest.first().cloned(),
            })
        }
        [task] if task == "gen-look-art" => Ok(Task::GenLookArt),
        [task, rest @ ..] if task == "bench" => Ok(Task::Bench(rest.to_vec())),
        [task] if task == "package-itch" => Ok(Task::PackageItch),
        [task] if task == "gi-reference" => Ok(Task::GiReference { only: None }),
        [task, flag, name] if task == "gi-reference" && flag == "--only" => Ok(Task::GiReference {
            only: Some(name.clone()),
        }),
        [task, manifest, out] if task == "pack-atlas" => Ok(Task::PackAtlas {
            manifest: manifest.clone(),
            out: out.clone(),
        }),
        _ => Err(USAGE.into()),
    }
}

fn check_steps() -> Vec<Step> {
    // This crate runs processes, so it is left out of the WebAssembly steps.
    const WASM: [&str; 4] = ["--target", "wasm32-unknown-unknown", "--exclude", "xtask"];
    const DENY_WARNINGS: [&str; 3] = ["--", "-D", "warnings"];
    let cargo = |name, parts: &[&[&'static str]]| Step {
        name,
        action: Action::Cargo(parts.concat()),
    };
    vec![
        cargo("format", &[&["fmt", "--all", "--check"]]),
        cargo(
            "clippy native",
            &[&["clippy", "--workspace", "--all-targets"], &DENY_WARNINGS],
        ),
        cargo(
            "clippy wasm",
            &[
                &["clippy", "--workspace", "--all-targets"],
                &WASM,
                &DENY_WARNINGS,
            ],
        ),
        // engine-render's runtime text is a default feature; MSDF-only games turn it off.
        cargo(
            "clippy without runtime text",
            &[
                &["clippy", "--package", "engine-render", "--all-targets"],
                &["--no-default-features"],
                &DENY_WARNINGS,
            ],
        ),
        // Each test its own process, several at a time (`DECISIONS.md`, "Test speed").
        Step {
            name: "test native",
            action: Action::Tests(vec!["--workspace"]),
        },
        Step {
            name: "test without runtime text",
            action: Action::Tests(vec![
                "--package",
                "engine-render",
                "--no-default-features",
            ]),
        },
        Step {
            name: "test wasm",
            action: Action::CargoInChrome(
                BrowserGpu::SwiftShader,
                [&["test", "--workspace"][..], &WASM].concat(),
            ),
        },
        // The same browser tests on the machine's GPU through WebGPU (`DECISIONS.md`, "3b-P
        // step 1 details"); goldens are skipped with a notice off the pinned GPU.
        Step {
            name: "test wasm WebGPU",
            action: Action::CargoInChrome(
                BrowserGpu::WebGpu,
                [&["test", "--workspace"][..], &WASM].concat(),
            ),
        },
        Step {
            name: "safari gate",
            action: Action::SafariGate,
        },
        Step {
            name: "web demo",
            action: Action::WebDemo("host-demo"),
        },
        Step {
            name: "look test web",
            action: Action::WebDemo("look-test"),
        },
    ]
}

/// The repo root: this crate's parent folder.
fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask is inside the repo")
        .to_path_buf()
}

fn run_cargo(
    name: &str,
    cargo: &str,
    args: &[&str],
    env: &[(String, String)],
) -> Result<(), String> {
    eprintln!("==> {name}: cargo {}", args.join(" "));
    let status = Command::new(cargo)
        .args(args)
        .envs(env.iter().map(|(k, v)| (k, v)))
        .status()
        .map_err(|e| format!("could not start cargo: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(status.to_string())
    }
}

/// Runs one step with `cargo`; `Err` describes the failure.
fn run_step(step: &Step, cargo: &str) -> Result<(), String> {
    match &step.action {
        Action::Cargo(args) => run_cargo(step.name, cargo, args, &[]),
        Action::Tests(args) => {
            eprintln!("==> {}: cargo xtask test {}", step.name, args.join(" "));
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            test_runner::run(cargo, &root(), &args).map(|_| ())
        }
        Action::CargoInChrome(gpu, args) => {
            let env = web::chrome_env(&root(), *gpu)?;
            run_cargo(step.name, cargo, args, &env)
        }
        Action::SafariGate => {
            eprintln!(
                "==> {}: release Wasm binaries vs Safari 26 features",
                step.name
            );
            let passed = safari::run(cargo)?;
            eprintln!("{passed} WebAssembly binaries use only Safari 26 features.");
            Ok(())
        }
        Action::WebDemo(package) => {
            eprintln!(
                "==> {}: {package} web build, its final .wasm vs Safari 26 features",
                step.name
            );
            let wasm = web::build_demo(cargo, &root(), package)?;
            safari::validate(&wasm, "wasm-opt")?;
            let bytes = std::fs::metadata(&wasm).map_err(|e| e.to_string())?.len();
            eprintln!(
                "{} uses only Safari 26 features ({:.2} MiB).",
                wasm.display(),
                bytes as f64 / (1024.0 * 1024.0)
            );
            Ok(())
        }
    }
}

/// Runs each step with the same `cargo` that started this task, stopping at the first failure.
fn run(steps: &[Step]) -> ExitCode {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    for step in steps {
        if let Err(error) = run_step(step, &cargo) {
            eprintln!("FAILED: {}: {error}", step.name);
            return ExitCode::FAILURE;
        }
    }
    eprintln!("All {} steps passed.", steps.len());
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_task(&args) {
        Ok(Task::Check) => run(&check_steps()),
        Ok(Task::Test(args)) => {
            let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
            match test_runner::run(&cargo, &root(), &args) {
                Ok(_) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("FAILED: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Task::FetchTools) => match tools::fetch_all(&root()) {
            Ok(_) => {
                eprintln!("All tools are installed.");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("FAILED: {error}");
                ExitCode::FAILURE
            }
        },
        Ok(Task::BakeFont { font, out, chars }) => {
            match font::run(&root(), &font, &out, chars.as_deref()) {
                Ok(()) => {
                    eprintln!("Baked {font} into {out}.msdf.txt and its pages.");
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("FAILED: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Task::PackageItch) => {
            let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
            match web::package_itch(&cargo, &root()) {
                Ok((path, size)) => {
                    eprintln!(
                        "Packed {} ({:.1} MB) for itch.io: upload it to the Draft project as an HTML game.",
                        path.display(),
                        size as f64 / 1e6
                    );
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("FAILED: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Task::Bench(args)) => {
            // The look test's timing harness (`DECISIONS.md`, "3b-P step 5" rows), in release.
            let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
            let base = [
                "run",
                "--release",
                "-p",
                "look-test",
                "--bin",
                "look-test-bench",
                "--",
            ];
            let status = Command::new(cargo).args(base).args(&args).status();
            match status {
                Ok(s) if s.success() => ExitCode::SUCCESS,
                Ok(_) => ExitCode::FAILURE,
                Err(error) => {
                    eprintln!("FAILED: could not start cargo: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Task::GiReference { only }) => {
            if cfg!(debug_assertions) {
                // Tracing wants release (`DECISIONS.md`, "3b-GI M1 step 3b plan").
                let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
                let mut args = vec!["run", "--release", "-p", "xtask", "--", "gi-reference"];
                if let Some(name) = &only {
                    args.extend(["--only", name.as_str()]);
                }
                return match Command::new(cargo).args(args).status() {
                    Ok(s) if s.success() => ExitCode::SUCCESS,
                    Ok(_) => ExitCode::FAILURE,
                    Err(error) => {
                        eprintln!("FAILED: could not start cargo: {error}");
                        ExitCode::FAILURE
                    }
                };
            }
            match gi_reference::run(&root(), only.as_deref()) {
                Ok(lines) => {
                    eprintln!(
                        "Made {} GI references under {}.",
                        lines.len() - 1,
                        gi_reference::DIR
                    );
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("FAILED: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Task::GenLookArt) => {
            let root = root();
            let (art, packed) = (
                root.join(look_art::ART_DIR),
                root.join(look_art::PACKED_DIR),
            );
            match look_art::run(&art, &packed) {
                Ok(files) => {
                    eprintln!("Made the look test's art: {}.", files.join(", "));
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("FAILED: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Task::PackAtlas { manifest, out }) => {
            match pack::run(std::path::Path::new(&manifest), std::path::Path::new(&out)) {
                Ok(files) => {
                    eprintln!("Packed {manifest} into {out}: {}.", files.join(", "));
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("FAILED: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Err(usage) => {
            eprintln!("{usage}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args_of(name: &str) -> Vec<&'static str> {
        match check_steps().into_iter().find(|s| s.name == name) {
            Some(Step {
                action: Action::Cargo(args) | Action::CargoInChrome(_, args) | Action::Tests(args),
                ..
            }) => args,
            other => panic!("no cargo step named {name}: {other:?}"),
        }
    }

    #[test]
    fn the_tasks_are_check_fetch_tools_and_bake_font() {
        assert_eq!(parse_task(&["check".into()]), Ok(Task::Check));
        assert_eq!(parse_task(&["fetch-tools".into()]), Ok(Task::FetchTools));
        assert!(parse_task(&[]).is_err());
        assert!(parse_task(&["deploy".into()]).is_err());
    }

    #[test]
    fn bake_font_defaults_to_noto_sans_or_takes_a_font_stem_and_characters() {
        let args = |a: &[&str]| parse_task(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(
            args(&["bake-font"]),
            Ok(Task::BakeFont {
                font: "assets/fonts/NotoSans-Regular.ttf".into(),
                out: "assets/fonts/noto-sans".into(),
                chars: None,
            })
        );
        assert_eq!(
            args(&["bake-font", "a.ttf", "out/a", "chars.txt"]),
            Ok(Task::BakeFont {
                font: "a.ttf".into(),
                out: "out/a".into(),
                chars: Some("chars.txt".into()),
            })
        );
        assert!(args(&["bake-font", "a.ttf"]).is_err());
        assert_eq!(
            args(&["pack-atlas", "art/hero.atlas", "assets/atlases"]),
            Ok(Task::PackAtlas {
                manifest: "art/hero.atlas".into(),
                out: "assets/atlases".into(),
            })
        );
        assert!(args(&["pack-atlas", "art/hero.atlas"]).is_err());
        assert_eq!(args(&["gen-look-art"]), Ok(Task::GenLookArt));
        assert_eq!(
            args(&["bench", "--floor", "deck", "--save"]),
            Ok(Task::Bench(vec![
                "--floor".into(),
                "deck".into(),
                "--save".into()
            ]))
        );
        assert_eq!(args(&["bench"]), Ok(Task::Bench(vec![])));
        assert_eq!(args(&["package-itch"]), Ok(Task::PackageItch));
        assert_eq!(
            args(&["gi-reference"]),
            Ok(Task::GiReference { only: None })
        );
        assert_eq!(
            args(&["gi-reference", "--only", "heights"]),
            Ok(Task::GiReference {
                only: Some("heights".into())
            })
        );
        assert!(args(&["gi-reference", "--only"]).is_err());
        assert!(args(&["bake-font", "a", "b", "c", "d"]).is_err());
    }

    #[test]
    fn engine_render_is_also_linted_and_tested_without_runtime_text() {
        assert_eq!(
            args_of("clippy without runtime text"),
            [
                "clippy",
                "--package",
                "engine-render",
                "--all-targets",
                "--no-default-features",
                "--",
                "-D",
                "warnings"
            ]
        );
        assert_eq!(
            args_of("test without runtime text"),
            ["--package", "engine-render", "--no-default-features"]
        );
    }

    #[test]
    fn check_runs_format_lint_tests_then_the_safari_gate_in_order() {
        let names: Vec<_> = check_steps().iter().map(|s| s.name).collect();
        assert_eq!(
            names,
            [
                "format",
                "clippy native",
                "clippy wasm",
                "clippy without runtime text",
                "test native",
                "test without runtime text",
                "test wasm",
                "test wasm WebGPU",
                "safari gate",
                "web demo",
                "look test web"
            ]
        );
    }

    #[test]
    fn the_webgpu_step_runs_the_same_browser_tests_on_the_real_gpu() {
        let steps = check_steps();
        let find = |name: &str| steps.iter().find(|s| s.name == name).unwrap();
        let (
            Action::CargoInChrome(BrowserGpu::SwiftShader, webgl2),
            Action::CargoInChrome(BrowserGpu::WebGpu, webgpu),
        ) = (&find("test wasm").action, &find("test wasm WebGPU").action)
        else {
            panic!("both run in Chrome, on SwiftShader and on WebGPU");
        };
        assert_eq!(webgl2, webgpu);
    }

    #[test]
    fn the_last_steps_run_the_gate_then_the_web_demos() {
        let mut steps = check_steps();
        assert_eq!(steps.pop().unwrap().action, Action::WebDemo("look-test"));
        assert_eq!(steps.pop().unwrap().action, Action::WebDemo("host-demo"));
        assert_eq!(steps.pop().unwrap().action, Action::SafariGate);
    }

    #[test]
    fn wasm_tests_run_with_the_pinned_chrome() {
        let step = check_steps()
            .into_iter()
            .find(|s| s.name == "test wasm")
            .unwrap();
        assert!(matches!(
            step.action,
            Action::CargoInChrome(BrowserGpu::SwiftShader, _)
        ));
    }

    #[test]
    fn format_only_checks() {
        assert_eq!(args_of("format"), ["fmt", "--all", "--check"]);
    }

    #[test]
    fn clippy_denies_warnings_on_every_target() {
        for name in ["clippy native", "clippy wasm"] {
            let args = args_of(name);
            assert!(args.contains(&"--workspace") && args.contains(&"--all-targets"));
            assert!(
                args.ends_with(&["--", "-D", "warnings"]),
                "{name}: {args:?}"
            );
        }
    }

    #[test]
    fn wasm_steps_target_wasm32_and_skip_this_crate() {
        for name in ["clippy wasm", "test wasm"] {
            let args = args_of(name);
            assert!(
                args.windows(2)
                    .any(|w| w == ["--target", "wasm32-unknown-unknown"])
            );
            assert!(args.windows(2).any(|w| w == ["--exclude", "xtask"]));
        }
    }

    #[test]
    fn native_tests_cover_the_whole_workspace() {
        // Through the runner, each test its own process (`DECISIONS.md`, "Test speed").
        let steps = check_steps();
        let step = steps.iter().find(|s| s.name == "test native").unwrap();
        assert_eq!(step.action, Action::Tests(vec!["--workspace"]));
    }
}
