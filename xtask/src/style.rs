//! The style critic in the asset tools (track G, M15): CSD style similarity to the bible's
//! exemplars, measured by `xtask/python/csd_style.py` with the Python inside ComfyUI's portable
//! folder (`DECISIONS.md`, 2026-11-12, "Track G, M15 how the style critic runs"). Report-only
//! (2026-11-10, Q23 B): it records the closest exemplar and how close, and fails nothing.

use engine_agent::bible::Date;
use engine_agent::provenance::{self, CriticEvent, CriticOutcome, Log, WeightsList};
use engine_core::json::{self, Json};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The style critic's name in a provenance log.
pub const STYLE: &str = "style";

/// Raised whenever the measuring changes (the script, the weights or the preprocessing).
pub const STYLE_VERSION: u32 = 1;

/// CSD's weights, as the model-files list names them: a path under ComfyUI's `models` folder.
pub const STYLE_WEIGHTS: &str = "csd/csd-vit-l.safetensors";

/// What runs the style critic: ComfyUI's own Python, the script and CSD's weights.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StyleRuntime {
    pub python: PathBuf,
    pub script: PathBuf,
    pub weights: PathBuf,
}

impl StyleRuntime {
    /// Finds the runtime in ComfyUI's portable folder `comfy_root`, with the script in the engine
    /// repo `repo`. The weights must be in the model-files list `list` and still hash to what it
    /// names. Fails, in words, for anything missing or changed.
    pub fn find(
        comfy_root: &Path,
        repo: &Path,
        list: &WeightsList,
    ) -> Result<StyleRuntime, String> {
        let python = comfy_root.join("python_embeded").join("python.exe");
        if !python.is_file() {
            return Err(format!(
                "{}: no Python here; the style critic runs with the Python in ComfyUI's portable folder (python_embeded)",
                python.display()
            ));
        }
        let weights = comfy_root
            .join("ComfyUI")
            .join("models")
            .join(STYLE_WEIGHTS);
        if !weights.is_file() {
            return Err(format!(
                "{}: CSD's weights ({STYLE_WEIGHTS}) aren't here",
                weights.display()
            ));
        }
        let Some(listed) = list.all().iter().find(|w| w.file == STYLE_WEIGHTS) else {
            return Err(format!(
                "{STYLE_WEIGHTS} isn't in the model-files list, so nothing records its hash and licence"
            ));
        };
        let bytes = std::fs::read(&weights).map_err(|e| format!("{}: {e}", weights.display()))?;
        let sha = crate::sha256::hex_digest(&bytes);
        if sha != listed.sha256 {
            return Err(format!(
                "{}: this isn't the file the model-files list names (the list has {}, the file is {sha})",
                weights.display(),
                listed.sha256
            ));
        }
        let script = repo.join("xtask").join("python").join("csd_style.py");
        Ok(StyleRuntime {
            python,
            script,
            weights,
        })
    }

    /// Scores `images` against `exemplars`, in one run of the script.
    pub fn score(
        &self,
        exemplars: &[PathBuf],
        images: &[PathBuf],
    ) -> Result<Vec<StyleScore>, String> {
        let text = |paths: &[PathBuf]| -> Vec<String> {
            paths
                .iter()
                .map(|p| json::quote(&p.to_string_lossy()))
                .collect()
        };
        let listing = format!(
            "{{\"exemplars\":[{}],\"images\":[{}]}}",
            text(exemplars).join(","),
            text(images).join(",")
        );
        let file = std::env::temp_dir().join(format!("xtask-style-{}.json", std::process::id()));
        std::fs::write(&file, listing).map_err(|e| format!("{}: {e}", file.display()))?;
        let out = Command::new(&self.python)
            .arg("-I")
            .arg(&self.script)
            .arg("score")
            .arg(&self.weights)
            .arg(&file)
            .output()
            .map_err(|e| format!("{}: {e}", self.python.display()));
        let _ = std::fs::remove_file(&file);
        let out = out?;
        if !out.status.success() {
            let said = String::from_utf8_lossy(&out.stderr);
            let last = said
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("no message");
            return Err(format!("the style script failed: {last}"));
        }
        parse_scores(
            &String::from_utf8_lossy(&out.stdout),
            images.len(),
            exemplars.len(),
        )
    }
}

/// One picture's style score: its highest similarity to an exemplar, and which exemplar that was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StyleScore {
    pub best: f64,
    /// The exemplar's place in the list the script was given.
    pub nearest: usize,
}

/// Reads the script's answer for `images` pictures and `exemplars` exemplars.
pub fn parse_scores(
    answer: &str,
    images: usize,
    exemplars: usize,
) -> Result<Vec<StyleScore>, String> {
    let bad = |why: String| format!("not the script's answer: {why}");
    let parsed = json::parse(answer.trim()).map_err(|e| bad(e.to_string()))?;
    let results = parsed
        .get("results")
        .and_then(Json::as_array)
        .ok_or_else(|| bad("no results".into()))?;
    if results.len() != images {
        return Err(bad(format!(
            "{} results for {images} pictures",
            results.len()
        )));
    }
    let mut scores = Vec::new();
    for result in results {
        let sims: Vec<f64> = result
            .get("similarities")
            .and_then(Json::as_array)
            .ok_or_else(|| bad("a result has no similarities".into()))?
            .iter()
            .filter_map(|n| match n {
                Json::Number(text) => text.parse::<f64>().ok(),
                _ => None,
            })
            .collect();
        if sims.len() != exemplars {
            return Err(bad(format!(
                "{} similarities for {exemplars} exemplars",
                sims.len()
            )));
        }
        let (nearest, best) =
            sims.iter()
                .copied()
                .enumerate()
                .fold(
                    (0, f64::NEG_INFINITY),
                    |b, (i, s)| if s > b.1 { (i, s) } else { b },
                );
        scores.push(StyleScore { best, nearest });
    }
    Ok(scores)
}

/// A stamp of exactly which exemplars a score was against: 16 hex digits over their SHA-256s,
/// in any order.
pub fn exemplars_stamp(sha256s: &[String]) -> String {
    let mut sorted: Vec<&str> = sha256s.iter().map(String::as_str).collect();
    sorted.sort_unstable();
    format!(
        "{:016x}",
        engine_core::xxh3::xxh3_64_with_seed(sorted.join(" ").as_bytes(), 0)
    )
}

/// A picture that hasn't a style score against the current exemplars.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub recipe: String,
    pub variant: u32,
    pub file: String,
    pub sha256: String,
    pub path: PathBuf,
}

/// Every picture variant whose log has its `generated` event, whose file still hashes to it, and
/// that has no style event for this exemplar `stamp` at this version. Sounds aren't pictures and
/// aren't listed. `only` keeps it to one recipe.
pub fn style_waiting(
    art: &crate::asset::Art,
    loaded: &crate::asset::Loaded,
    stamp: &str,
    only: Option<&str>,
) -> Result<Vec<Waiting>, String> {
    let mut waiting = Vec::new();
    for (_, recipe) in &loaded.recipes {
        if only.is_some_and(|id| id != recipe.id) {
            continue;
        }
        let log_path = crate::asset::recipe_log_path(art, recipe);
        if !log_path.is_file() {
            continue;
        }
        let text = crate::asset::read_text(&log_path)?;
        let log = Log::parse(&text).map_err(|e| format!("{}: {e}", log_path.display()))?;
        for event in log
            .events
            .iter()
            .filter(|e| e.kind == "generated" && e.text("format").is_none())
        {
            let (Some(file), Some(sha), Some(variant)) = (
                event.text("file"),
                event.text("sha256"),
                event.integer("variant").and_then(|n| u32::try_from(n).ok()),
            ) else {
                continue;
            };
            let scored = log.events.iter().any(|e| {
                e.kind == "critic"
                    && e.text("critic") == Some(STYLE)
                    && e.integer("version") == Some(i64::from(STYLE_VERSION))
                    && e.text("file") == Some(file)
                    && e.text("sha256") == Some(sha)
                    && e.text("exemplars_hash") == Some(stamp)
            });
            let path = art.variants(&recipe.id).join(file);
            let present =
                std::fs::read(&path).is_ok_and(|bytes| crate::sha256::hex_digest(&bytes) == sha);
            if !scored && present {
                waiting.push(Waiting {
                    recipe: recipe.id.clone(),
                    variant,
                    file: file.to_owned(),
                    sha256: sha.to_owned(),
                    path,
                });
            }
        }
    }
    Ok(waiting)
}

/// Writes a style event for each of `waiting` with its score, into its recipe's log: report-only,
/// so its outcome is pass. `exemplars` names the exemplars in the order the script was given
/// them. Returns how many events were written.
pub fn write_style_events(
    art: &crate::asset::Art,
    loaded: &crate::asset::Loaded,
    waiting: &[Waiting],
    scores: &[StyleScore],
    exemplars: &[String],
    stamp: &str,
    date: Date,
) -> Result<usize, String> {
    let bible_hash = format!("{:016x}", loaded.bible.content_hash());
    let mut written = 0;
    for (_, recipe) in &loaded.recipes {
        let mine: Vec<(&Waiting, &StyleScore)> = waiting
            .iter()
            .zip(scores)
            .filter(|(w, _)| w.recipe == recipe.id)
            .collect();
        if mine.is_empty() {
            continue;
        }
        let log_path = crate::asset::recipe_log_path(art, recipe);
        let mut text = crate::asset::read_text(&log_path)?;
        for (w, score) in mine {
            let nearest = exemplars.get(score.nearest).map_or("", String::as_str);
            text = provenance::append(
                &text,
                &CriticEvent {
                    date,
                    variant: w.variant,
                    file: &w.file,
                    sha256: &w.sha256,
                    critic: STYLE,
                    version: STYLE_VERSION,
                    bible_hash: &bible_hash,
                    outcome: CriticOutcome::Pass,
                    measures: &[("style", score.best)],
                    texts: &[("nearest", nearest), ("exemplars_hash", stamp)],
                    findings: &[],
                }
                .event(),
            );
            written += 1;
        }
        std::fs::write(&log_path, &text).map_err(|e| format!("{}: {e}", log_path.display()))?;
    }
    Ok(written)
}

/// `asset-critic`'s style pass: scores every waiting picture against the bible's exemplars in
/// one run, and says what it did in a line. A bible with no exemplars measures nothing.
pub fn measure_style(
    art: &crate::asset::Art,
    runtime: &StyleRuntime,
    only: Option<&str>,
    date: Date,
) -> Result<String, String> {
    let loaded = crate::asset::load(art).map_err(|problems| problems.join("\n"))?;
    let exemplars = loaded.bible.exemplars();
    if exemplars.is_empty() {
        return Ok("Style: the bible lists no exemplars, so nothing was measured.".into());
    }
    let shas: Vec<String> = exemplars.iter().map(|x| x.sha256.clone()).collect();
    let stamp = exemplars_stamp(&shas);
    let waiting = style_waiting(art, &loaded, &stamp, only)?;
    if waiting.is_empty() {
        return Ok(format!(
            "Style: every picture already has its score against the {} exemplar(s).",
            exemplars.len()
        ));
    }
    let paths: Vec<PathBuf> = exemplars
        .iter()
        .map(|x| art.exemplars().join(&x.path))
        .collect();
    let images: Vec<PathBuf> = waiting.iter().map(|w| w.path.clone()).collect();
    let scores = runtime.score(&paths, &images)?;
    let names: Vec<String> = exemplars.iter().map(|x| x.path.clone()).collect();
    let written = write_style_events(art, &loaded, &waiting, &scores, &names, &stamp, date)?;
    Ok(format!(
        "Style: {written} picture(s) scored against the {} exemplar(s) (report-only).",
        exemplars.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine_agent::provenance::WeightsList;

    fn temp(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("xtask-style-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn put(path: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn list_with(sha: &str) -> WeightsList {
        WeightsList::parse(&format!(
            "format = 1\n\n[[weights]]\nfile = \"{STYLE_WEIGHTS}\"\nsha256 = \"{sha}\"\nlicence = \"CC BY 4.0\"\nlicence_read = \"2026-11-11\"\nsource = \"https://example.com/csd\"\n"
        ))
        .unwrap()
    }

    #[test]
    fn the_runtime_is_comfyuis_python_and_the_listed_weights() {
        let comfy = temp("runtime");
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let weights = b"stand-in weights";
        let sha = crate::sha256::hex_digest(weights);
        // Nothing there yet.
        let error = StyleRuntime::find(&comfy, repo, &list_with(&sha)).unwrap_err();
        assert!(error.contains("python_embeded"), "{error}");
        put(&comfy.join("python_embeded/python.exe"), b"");
        let error = StyleRuntime::find(&comfy, repo, &list_with(&sha)).unwrap_err();
        assert!(error.contains(STYLE_WEIGHTS), "{error}");
        put(&comfy.join("ComfyUI/models").join(STYLE_WEIGHTS), weights);
        // Present, but the list doesn't name it, or names another hash.
        let error = StyleRuntime::find(&comfy, repo, &WeightsList::default()).unwrap_err();
        assert!(error.contains("isn't in the model-files list"), "{error}");
        let error = StyleRuntime::find(&comfy, repo, &list_with(&"0".repeat(64))).unwrap_err();
        assert!(
            error.contains("isn't the file the model-files list names"),
            "{error}"
        );
        let found = StyleRuntime::find(&comfy, repo, &list_with(&sha)).unwrap();
        assert_eq!(found.python, comfy.join("python_embeded/python.exe"));
        assert!(found.script.ends_with("xtask/python/csd_style.py"));
        assert!(found.script.is_file());
    }

    #[test]
    fn the_scripts_answer_is_read_strictly() {
        let answer = r#"{"device": "cuda", "results": [
            {"image": "a.png", "similarities": [0.25, 0.75], "best": 0.75, "nearest": "y.png"},
            {"image": "b.png", "similarities": [0.5, 0.125], "best": 0.5, "nearest": "x.png"}]}"#;
        let scores = parse_scores(answer, 2, 2).unwrap();
        assert_eq!(
            scores,
            [
                StyleScore {
                    best: 0.75,
                    nearest: 1
                },
                StyleScore {
                    best: 0.5,
                    nearest: 0
                }
            ]
        );
        // The wrong number of pictures or exemplars, or not JSON, is refused in words.
        assert!(
            parse_scores(answer, 3, 2)
                .unwrap_err()
                .contains("3 pictures")
        );
        assert!(
            parse_scores(answer, 2, 3)
                .unwrap_err()
                .contains("3 exemplars")
        );
        assert!(
            parse_scores("Traceback ...", 2, 2)
                .unwrap_err()
                .contains("not the script's answer")
        );
    }

    #[test]
    fn the_exemplars_stamp_changes_with_the_set() {
        let a = exemplars_stamp(&["aa".repeat(32), "bb".repeat(32)]);
        let b = exemplars_stamp(&["bb".repeat(32), "aa".repeat(32)]);
        assert_eq!(a, b, "the order they are listed in doesn't matter");
        assert_eq!(a.len(), 16);
        assert_ne!(a, exemplars_stamp(&["aa".repeat(32)]));
    }

    const MINIMAL: &str = include_str!("../../engine/agent/tests/fixtures/minimal.toml");
    const BOTTLE: &str =
        include_str!("../../engine/agent/tests/fixtures/recipes/test-bottle.recipe.toml");
    const PIPELINE: &str = include_str!("../../engine/agent/tests/fixtures/recipes/pipeline.toml");

    /// An art folder with the bottle recipe and one picture variant recorded in its log.
    fn bottle_art(name: &str) -> (crate::asset::Art, String) {
        let root = temp(name);
        put(&root.join("bible.toml"), MINIMAL.as_bytes());
        put(&root.join("pipeline.toml"), PIPELINE.as_bytes());
        put(
            &root.join("recipes/prop/test-bottle.recipe.toml"),
            BOTTLE.as_bytes(),
        );
        let png = b"not really a png, but the style list only reads hashes";
        put(&root.join("variants/test-bottle/v000.png"), png);
        let sha = crate::sha256::hex_digest(png);
        let recipe = engine_agent::recipe::Recipe::parse(BOTTLE).unwrap();
        let bible = engine_agent::bible::Bible::parse(MINIMAL).unwrap();
        let log = engine_agent::provenance::append(
            &engine_agent::provenance::header(&recipe, &bible),
            &format!(
                "[[event]]\nkind = \"generated\"\nactor = \"tool\"\ndate = \"2026-11-12\"\nvariant = 0\nfile = \"v000.png\"\nsha256 = \"{sha}\"\ncolor = \"rgb\"\n"
            ),
        );
        put(
            &root.join("variants/test-bottle/test-bottle.prov.toml"),
            log.as_bytes(),
        );
        (crate::asset::Art::new(root), sha)
    }

    #[test]
    fn a_picture_waits_for_a_style_score_until_it_has_one_for_these_exemplars() {
        let (art, sha) = bottle_art("waiting");
        let loaded = crate::asset::load(&art).unwrap();
        let stamp = "0123456789abcdef";
        let waiting = style_waiting(&art, &loaded, stamp, None).unwrap();
        assert_eq!(waiting.len(), 1);
        assert_eq!(
            (waiting[0].recipe.as_str(), waiting[0].file.as_str()),
            ("test-bottle", "v000.png")
        );
        assert_eq!(waiting[0].sha256, sha);
        // Scored: its event goes in the log, and it no longer waits for this stamp.
        let written = write_style_events(
            &art,
            &loaded,
            &waiting,
            &[StyleScore {
                best: 0.875,
                nearest: 1,
            }],
            &["a.png".to_owned(), "b.png".to_owned()],
            stamp,
            engine_agent::bible::Date::parse("2026-11-12").unwrap(),
        )
        .unwrap();
        assert_eq!(written, 1);
        let log = engine_agent::provenance::Log::parse(
            &std::fs::read_to_string(art.log("test-bottle")).unwrap(),
        )
        .unwrap();
        let event = log
            .events
            .iter()
            .find(|e| e.text("critic") == Some(STYLE))
            .unwrap();
        assert_eq!(event.number("style"), Some(0.875));
        assert_eq!(event.text("nearest"), Some("b.png"));
        assert_eq!(event.text("exemplars_hash"), Some(stamp));
        assert_eq!(
            event.text("outcome"),
            Some("pass"),
            "report-only: it fails nothing"
        );
        assert!(
            style_waiting(&art, &crate::asset::load(&art).unwrap(), stamp, None)
                .unwrap()
                .is_empty()
        );
        // Other exemplars: it waits again. Another recipe asked for: nothing waits.
        assert_eq!(
            style_waiting(&art, &loaded, "fedcba9876543210", None)
                .unwrap()
                .len(),
            1
        );
        assert!(
            style_waiting(&art, &loaded, "fedcba9876543210", Some("test-lamp"))
                .unwrap()
                .is_empty()
        );
    }
}
