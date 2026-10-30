//! Repo tasks, run with `cargo xtask <task>`.
//!
//! `check` is the full suite (CLAUDE.md rule 5): formatting, clippy and every crate's tests,
//! both natively and as WebAssembly in Node.

/// One `cargo` invocation in a task.
#[derive(Debug, PartialEq, Eq)]
struct Step {
    name: &'static str,
    args: Vec<&'static str>,
}

#[derive(Debug, PartialEq, Eq)]
enum Task {
    Check,
}

use std::process::{Command, ExitCode};

const USAGE: &str = "usage: cargo xtask check";

fn parse_task(args: &[String]) -> Result<Task, String> {
    match args {
        [task] if task == "check" => Ok(Task::Check),
        _ => Err(USAGE.into()),
    }
}

fn check_steps() -> Vec<Step> {
    // This crate runs processes, so it is left out of the WebAssembly steps.
    const WASM: [&str; 4] = ["--target", "wasm32-unknown-unknown", "--exclude", "xtask"];
    const DENY_WARNINGS: [&str; 3] = ["--", "-D", "warnings"];
    let step = |name, parts: &[&[&'static str]]| Step {
        name,
        args: parts.concat(),
    };
    vec![
        step("format", &[&["fmt", "--all", "--check"]]),
        step(
            "clippy native",
            &[&["clippy", "--workspace", "--all-targets"], &DENY_WARNINGS],
        ),
        step(
            "clippy wasm",
            &[
                &["clippy", "--workspace", "--all-targets"],
                &WASM,
                &DENY_WARNINGS,
            ],
        ),
        step("test native", &[&["test", "--workspace"]]),
        step("test wasm", &[&["test", "--workspace"], &WASM]),
    ]
}

/// Runs each step with the same `cargo` that started this task, stopping at the first failure.
fn run(steps: &[Step]) -> ExitCode {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    for step in steps {
        eprintln!("==> {}: cargo {}", step.name, step.args.join(" "));
        match Command::new(&cargo).args(&step.args).status() {
            Ok(status) if status.success() => {}
            Ok(status) => {
                eprintln!("FAILED: {} ({status})", step.name);
                return ExitCode::FAILURE;
            }
            Err(err) => {
                eprintln!("FAILED: {} could not start cargo: {err}", step.name);
                return ExitCode::FAILURE;
            }
        }
    }
    eprintln!("All {} steps passed.", steps.len());
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_task(&args) {
        Ok(Task::Check) => run(&check_steps()),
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
        check_steps()
            .into_iter()
            .find(|s| s.name == name)
            .unwrap_or_else(|| panic!("no step named {name}"))
            .args
    }

    #[test]
    fn check_is_the_only_task() {
        assert_eq!(parse_task(&["check".into()]), Ok(Task::Check));
        assert!(parse_task(&[]).is_err());
        assert!(parse_task(&["deploy".into()]).is_err());
    }

    #[test]
    fn check_runs_format_lint_and_tests_on_both_targets_in_order() {
        let names: Vec<_> = check_steps().iter().map(|s| s.name).collect();
        assert_eq!(
            names,
            [
                "format",
                "clippy native",
                "clippy wasm",
                "test native",
                "test wasm"
            ]
        );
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
        assert_eq!(args_of("test native"), ["test", "--workspace"]);
    }
}
