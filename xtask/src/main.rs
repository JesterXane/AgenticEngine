//! Repo tasks, run with `cargo xtask <task>`.
//!
//! `check` is the full suite (CLAUDE.md rule 5): formatting, clippy and every crate's tests,
//! both natively and as WebAssembly in Node, then the Safari 15.0 WebAssembly gate.

#[cfg(test)]
mod lint_ban;
mod safari;

use std::process::{Command, ExitCode};

/// What one step of a task does.
#[derive(Debug, PartialEq, Eq)]
enum Action {
    /// A `cargo` invocation with these arguments.
    Cargo(Vec<&'static str>),
    /// [`safari::run`]: release Wasm binaries validated against Safari 15.0's features.
    SafariGate,
}

#[derive(Debug, PartialEq, Eq)]
struct Step {
    name: &'static str,
    action: Action,
}

#[derive(Debug, PartialEq, Eq)]
enum Task {
    Check,
}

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
        cargo("test native", &[&["test", "--workspace"]]),
        cargo("test wasm", &[&["test", "--workspace"], &WASM]),
        Step {
            name: "safari gate",
            action: Action::SafariGate,
        },
    ]
}

/// Runs one step with `cargo`; `Err` describes the failure.
fn run_step(step: &Step, cargo: &str) -> Result<(), String> {
    match &step.action {
        Action::Cargo(args) => {
            eprintln!("==> {}: cargo {}", step.name, args.join(" "));
            let status = Command::new(cargo)
                .args(args)
                .status()
                .map_err(|e| format!("could not start cargo: {e}"))?;
            if status.success() {
                Ok(())
            } else {
                Err(status.to_string())
            }
        }
        Action::SafariGate => {
            eprintln!(
                "==> {}: release Wasm binaries vs Safari 15.0 features",
                step.name
            );
            let passed = safari::run(cargo)?;
            eprintln!("{passed} WebAssembly binaries use only Safari 15.0 features.");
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
                action: Action::Cargo(args),
                ..
            }) => args,
            other => panic!("no cargo step named {name}: {other:?}"),
        }
    }

    #[test]
    fn check_is_the_only_task() {
        assert_eq!(parse_task(&["check".into()]), Ok(Task::Check));
        assert!(parse_task(&[]).is_err());
        assert!(parse_task(&["deploy".into()]).is_err());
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
                "test native",
                "test wasm",
                "safari gate"
            ]
        );
    }

    #[test]
    fn the_safari_gate_step_runs_the_gate() {
        let last = check_steps().pop().unwrap();
        assert_eq!(last.action, Action::SafariGate);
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
