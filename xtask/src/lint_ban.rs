//! Proves the `disallowed-methods` ban in the repo's `clippy.toml` works.
//!
//! Clippy silently ignores a listed path that doesn't resolve, so a typo would un-ban a method.
//! The test generates a crate under `target/` that calls every banned method once, plus an
//! opted-out call and the allowed `sqrt` and `mul_add`, runs clippy on it, and requires
//! exactly the banned paths to be reported.

/// The `path = "..."` entries of `disallowed-methods` in a clippy.toml.
pub fn banned_paths(clippy_toml: &str) -> Vec<String> {
    const KEY: &str = "path = \"";
    clippy_toml
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .filter_map(|line| line.find(KEY).map(|i| &line[i + KEY.len()..]))
        .filter_map(|rest| rest.split('"').next())
        .map(str::to_string)
        .collect()
}

/// A Rust expression calling the float method `path` (for example `f64::atan2`).
pub fn call_for(path: &str) -> String {
    let (ty, method) = path.split_once("::").expect("a `type::method` path");
    let args = match method {
        "atan2" | "powf" | "log" | "hypot" => "0.5",
        "powi" => "3",
        _ => "",
    };
    format!("1.5_{ty}.{method}({args})")
}

/// Source for the probe crate's lib.rs.
pub fn probe_source(paths: &[String]) -> String {
    let mut src = String::from("pub fn banned() {\n");
    for path in paths {
        src.push_str(&format!("    let _ = {};\n", call_for(path)));
    }
    src.push_str(concat!(
        "}\n\n",
        "#[expect(clippy::disallowed_methods, reason = \"proves the opt-out works\")]\n",
        "pub fn opted_out() -> f64 {\n    1.5_f64.cos()\n}\n\n",
        "pub fn allowed() -> f64 {\n    2.0_f64.sqrt() + 1.5_f64.mul_add(2.0, 1.0)\n}\n",
    ));
    src
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::process::Command;

    fn repo_root() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
    }

    fn clippy_toml() -> String {
        std::fs::read_to_string(repo_root().join("clippy.toml")).unwrap()
    }

    #[test]
    fn banned_paths_reads_every_entry() {
        let toml = "disallowed-methods = [\n    { path = \"f64::sin\", reason = \"x\" },\n    { path = \"f32::powi\", reason = \"y\" },\n]\n";
        assert_eq!(banned_paths(toml), ["f64::sin", "f32::powi"]);
    }

    #[test]
    fn the_ban_covers_both_float_types_and_the_core_functions() {
        let paths = banned_paths(&clippy_toml());
        for ty in ["f64", "f32"] {
            for f in [
                "sin", "cos", "tan", "asin", "acos", "atan", "atan2", "exp", "exp2", "ln", "log",
                "log2", "log10", "powf", "powi", "hypot", "cbrt",
            ] {
                let path = format!("{ty}::{f}");
                assert!(paths.contains(&path), "{path} is not banned");
            }
        }
        assert!(
            !paths
                .iter()
                .any(|p| p.ends_with("::sqrt") || p.ends_with("::mul_add"))
        );
    }

    #[test]
    fn calls_have_the_right_arguments() {
        assert_eq!(call_for("f64::sin"), "1.5_f64.sin()");
        assert_eq!(call_for("f32::atan2"), "1.5_f32.atan2(0.5)");
        assert_eq!(call_for("f64::powi"), "1.5_f64.powi(3)");
        assert_eq!(call_for("f64::log"), "1.5_f64.log(0.5)");
        assert_eq!(call_for("f32::hypot"), "1.5_f32.hypot(0.5)");
        assert_eq!(call_for("f64::powf"), "1.5_f64.powf(0.5)");
    }

    #[test]
    fn clippy_reports_every_banned_method_and_nothing_else() {
        let paths = banned_paths(&clippy_toml());
        assert!(paths.len() >= 34, "only {} banned paths", paths.len());
        let dir = repo_root().join("target").join("lint-ban-probe");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"lint-ban-probe\"\nversion = \"0.0.0\"\nedition = \"2024\"\npublish = false\n\n[workspace]\n",
        )
        .unwrap();
        std::fs::write(dir.join("src").join("lib.rs"), probe_source(&paths)).unwrap();

        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let output = Command::new(cargo)
            .arg("clippy")
            .arg("--manifest-path")
            .arg(dir.join("Cargo.toml"))
            .arg("--target-dir")
            .arg(dir.join("target"))
            .arg("--message-format=short")
            .output()
            .expect("cargo runs");
        let report = String::from_utf8_lossy(&output.stderr);

        let reported: Vec<&str> = report
            .lines()
            .filter_map(|l| l.split("use of a disallowed method `").nth(1))
            .filter_map(|rest| rest.split('`').next())
            .collect();
        let mut expected: Vec<&str> = paths.iter().map(String::as_str).collect();
        let mut got = reported.clone();
        expected.sort_unstable();
        got.sort_unstable();
        assert_eq!(got, expected, "clippy output:\n{report}");
    }
}
