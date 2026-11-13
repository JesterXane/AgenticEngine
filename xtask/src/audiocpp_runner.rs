//! M15's second runner: audio.cpp, a C++ runtime for speech models with no Python
//! (`DECISIONS.md`, 2026-11-13, "3d part D, the voice model: a blind bake-off, run through
//! audio.cpp").
//!
//! An audio.cpp template is an API-format workflow like ComfyUI's, with one node of class
//! [`CLASS`] whose inputs are the generation's settings, so a recipe's slots fill it as they fill
//! a ComfyUI graph and recipes, the contact sheet and provenance work unchanged:
//!
//! ```json
//! { "1": { "class_type": "AudioCpp", "inputs": {
//!     "family": "ming3_tts", "task": "vdes", "model": "ming-3.0-tts-0.5b-bf16.gguf",
//!     "text": "", "instruct": "A kindly old man ...", "language": "en", "seed": 0,
//!     "options": { "temperature": "0.7" } } } }
//! ```
//!
//! `family`, `task`, `model` (a file in audio.cpp's `models` folder) and `text` are required;
//! `instruct`, `language`, `seed`, `backend` (CUDA by default) and `options` (more request
//! options, each passed as `--request-option key=value`) are optional. The seed is folded to 31 bits
//! (`seed % 2^31`), since some models take no more. A template is a
//! character's voice; a recipe's prompt fills `text` with its line. `asset-run` uses this runner
//! for a workflow with such a node, from audio.cpp's folder in [`ROOT_VAR`] or, by default,
//! `audio.cpp` beside the repository.

use engine_agent::job::{Finished, Job, Output, RunError, Runner};
use engine_core::json::Json;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

/// The node class an audio.cpp template's node has.
pub const CLASS: &str = "AudioCpp";
/// The environment variable naming audio.cpp's folder.
pub const ROOT_VAR: &str = "AUDIOCPP_ROOT";

/// Whether a workflow is an audio.cpp template.
pub fn uses_audiocpp(workflow: &Json) -> bool {
    workflow.as_object().is_some_and(|nodes| {
        nodes
            .iter()
            .any(|(_, node)| node.get("class_type").and_then(Json::as_str) == Some(CLASS))
    })
}

/// audio.cpp's folder: [`ROOT_VAR`] if set, else `audio.cpp` beside the repository at `repo`.
pub fn root(repo: &Path, env: Option<&str>) -> PathBuf {
    match env.filter(|v| !v.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => repo.join("..").join("audio.cpp"),
    }
}

/// A setting as text: a string as it is, a number as written.
fn text_of(value: &Json) -> Option<String> {
    match value {
        Json::Str(s) => Some(s.clone()),
        Json::Number(n) => Some(n.clone()),
        Json::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// The command-line arguments for a job's node, the output going to `out`.
pub fn arguments(workflow: &Json, models: &Path, out: &Path) -> Result<Vec<String>, RunError> {
    let refused = |why: &str| RunError::Refused(why.to_string());
    let node = workflow
        .as_object()
        .and_then(|nodes| {
            nodes
                .iter()
                .find(|(_, n)| n.get("class_type").and_then(Json::as_str) == Some(CLASS))
        })
        .map(|(_, n)| n)
        .ok_or_else(|| refused("the workflow has no AudioCpp node"))?;
    let inputs = node
        .get("inputs")
        .ok_or_else(|| refused("the AudioCpp node has no inputs"))?;
    let required = |key: &str| {
        inputs
            .get(key)
            .and_then(text_of)
            .filter(|v| !v.is_empty())
            .ok_or_else(|| refused(&format!("the AudioCpp node needs `{key}`")))
    };
    let model = required("model")?;
    if model.contains("..") || Path::new(&model).is_absolute() {
        return Err(refused("`model` names a file in audio.cpp's models folder"));
    }
    let backend = inputs
        .get("backend")
        .and_then(text_of)
        .unwrap_or_else(|| "cuda".into());
    let mut args = vec![
        "--family".into(),
        required("family")?,
        "--task".into(),
        required("task")?,
        "--backend".into(),
        backend,
        "--model".into(),
        models.join(&model).to_string_lossy().into_owned(),
        "--text".into(),
        required("text")?,
    ];
    let mut option = |key: &str, value: String| {
        args.push("--request-option".into());
        args.push(format!("{key}={value}"));
    };
    for key in ["language", "instruct"] {
        if let Some(value) = inputs.get(key).and_then(text_of).filter(|v| !v.is_empty()) {
            option(key, value);
        }
    }
    // M15's seeds are 64-bit hashes; some models take only 31 bits (VoxCPM2 refuses more), so
    // every family gets the seed folded to 31 bits, the same rule for all.
    if let Some(seed) = inputs.get("seed").and_then(Json::as_u64) {
        option("seed", (seed % (1 << 31)).to_string());
    }
    if let Some(extra) = inputs.get("options").and_then(Json::as_object) {
        for (key, value) in extra {
            let value = text_of(value)
                .ok_or_else(|| refused(&format!("option `{key}` isn't a string or number")))?;
            option(key, value);
        }
    }
    args.push("--out".into());
    args.push(out.to_string_lossy().into_owned());
    Ok(args)
}

/// Runs audio.cpp's command-line tool, one job at a time.
pub struct AudioCppRunner {
    root: PathBuf,
    /// Where each job's file is written before it is read back.
    scratch: PathBuf,
}

impl AudioCppRunner {
    pub fn new(root: &Path, scratch: &Path) -> Result<AudioCppRunner, String> {
        let runner = AudioCppRunner {
            root: root.to_path_buf(),
            scratch: scratch.to_path_buf(),
        };
        if !runner.cli().is_file() {
            return Err(format!(
                "audio.cpp isn't unpacked: no {} (set {ROOT_VAR} to its folder)",
                runner.cli().display()
            ));
        }
        std::fs::create_dir_all(&runner.scratch)
            .map_err(|e| format!("{}: {e}", runner.scratch.display()))?;
        Ok(runner)
    }

    fn cli(&self) -> PathBuf {
        let name = if cfg!(windows) {
            "audiocpp_cli.exe"
        } else {
            "audiocpp_cli"
        };
        self.root.join("bin").join(name)
    }
}

impl Runner for AudioCppRunner {
    fn describe(&mut self) -> Result<String, RunError> {
        let out = Command::new(self.cli())
            .arg("--version")
            .output()
            .map_err(|e| RunError::Transport(e.to_string()))?;
        let text = String::from_utf8_lossy(&out.stdout);
        let lines: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        if lines.is_empty() {
            return Err(RunError::Transport("audio.cpp printed no version".into()));
        }
        Ok(lines.join("; "))
    }

    fn upload(&mut self, _name: &str, _bytes: &[u8]) -> Result<String, RunError> {
        Err(RunError::Refused(
            "audio.cpp recipes take no reference image".into(),
        ))
    }

    fn run(&mut self, job: &Job) -> Result<Finished, RunError> {
        let out = self
            .scratch
            .join(format!("{}-{}.wav", job.recipe, job.variant));
        let args = arguments(&job.workflow, &self.root.join("models"), &out)?;
        let started = Instant::now();
        let done = Command::new(self.cli())
            .args(&args)
            .output()
            .map_err(|e| RunError::Transport(e.to_string()))?;
        let seconds = started.elapsed().as_secs_f64();
        if !done.status.success() {
            let said = String::from_utf8_lossy(&done.stderr);
            let tail: Vec<&str> = said.lines().rev().take(4).collect();
            return Err(RunError::Failed(
                tail.into_iter().rev().collect::<Vec<_>>().join(" | "),
            ));
        }
        let bytes = std::fs::read(&out).map_err(|_| RunError::NoOutputs)?;
        let _ = std::fs::remove_file(&out);
        Ok(Finished {
            outputs: vec![Output {
                name: format!("{}-{}.wav", job.recipe, job.variant),
                bytes,
            }],
            gpu_seconds: seconds,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template(inputs: &str) -> Json {
        engine_core::json::parse(&format!(
            r#"{{"1": {{"class_type": "AudioCpp", "inputs": {inputs}}}}}"#
        ))
        .unwrap()
    }

    #[test]
    fn a_template_becomes_the_cli_arguments() {
        let workflow = template(
            r#"{"family": "maya1", "task": "tts", "model": "maya1-orig.gguf",
                "text": "Hello there.", "instruct": "A warm voice.", "seed": 7,
                "options": {"temperature": "0.5"}}"#,
        );
        assert!(uses_audiocpp(&workflow));
        let args = arguments(&workflow, Path::new("models"), Path::new("out.wav")).unwrap();
        let joined = args.join(" ");
        assert!(joined.starts_with("--family maya1 --task tts --backend cuda --model "));
        assert!(joined.contains("--text Hello there."));
        assert!(joined.contains("--request-option instruct=A warm voice."));
        assert!(joined.contains("--request-option seed=7"));
        let big = template(
            r#"{"family": "voxcpm2", "task": "vdes", "model": "v.gguf", "text": "Hi.",
                "seed": 4294967298}"#,
        );
        let args = arguments(&big, Path::new("m"), Path::new("o")).unwrap();
        assert!(
            args.join(" ").contains("--request-option seed=2"),
            "folded to 31 bits"
        );
        assert!(joined.contains("--request-option temperature=0.5"));
        assert!(joined.ends_with("--out out.wav"));
    }

    #[test]
    fn a_template_needs_its_settings_and_a_model_inside_the_folder() {
        let missing = template(r#"{"family": "maya1", "task": "tts", "model": "m.gguf"}"#);
        assert!(matches!(
            arguments(&missing, Path::new("m"), Path::new("o")),
            Err(RunError::Refused(_))
        ));
        let outside =
            template(r#"{"family": "maya1", "task": "tts", "model": "../x.gguf", "text": "Hi."}"#);
        assert!(arguments(&outside, Path::new("m"), Path::new("o")).is_err());
        let comfy = engine_core::json::parse(r#"{"1": {"class_type": "KSampler"}}"#).unwrap();
        assert!(!uses_audiocpp(&comfy));
    }

    #[test]
    fn the_folder_comes_from_the_variable_or_beside_the_repository() {
        assert_eq!(root(Path::new("repo"), Some("D:/a")), PathBuf::from("D:/a"));
        assert_eq!(
            root(Path::new("repo"), None),
            Path::new("repo").join("..").join("audio.cpp")
        );
    }
}
