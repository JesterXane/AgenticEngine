//! The asset pipeline's commands (track G, M15 wave 2): `cargo xtask asset-check <art>` checks a
//! game's art folder without touching the network, and `cargo xtask asset-run <art> <recipe id>`
//! runs one model recipe on ComfyUI and saves its variants for the owner's pick.
//!
//! Decided in `DECISIONS.md`, 2026-11-10: "Track G, M15 a game's art folder" (the layout),
//! "Track G, M15 the runner on the dev box" (variants wait in `art/variants/<recipe id>/`, which
//! is never committed; `cargo xtask` starts and stops ComfyUI), and "Track G wave 2, M15 the
//! asset pipeline" (Q20: xtask does the files, the SHA-256 and the network; Q21: a master is
//! kept byte for byte as received, and 16-bit PNGs are refused with a clear error).
//!
//! The run record this writes, `run-v<first variant>.toml`, is the builder's stopgap: the provenance step
//! replaces it with the decided `<id>.prov.toml`.

use crate::comfy_runner::{ComfyRunner, Server};
use crate::http::Client;
use crate::sha256::hex_digest;
use engine_agent::bible::Bible;
use engine_agent::job::{Plan, Run, run_recipe};
use engine_agent::pipeline::Pipeline;
use engine_agent::recipe::{FILE_SUFFIX, Recipe};
use engine_core::json::{self, Json};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Where ComfyUI listens when nothing else is said: the address the dev box's install uses.
pub const DEFAULT_COMFY: &str = "http://127.0.0.1:8188";

/// The environment variable that names ComfyUI's folder when `--comfy-root` isn't given.
pub const COMFY_ROOT_VAR: &str = "COMFYUI_ROOT";

/// How long a ComfyUI this process starts may take to answer. The builder's number: the dev
/// box's install answered within seconds, with no models to load.
const START_WAIT: Duration = Duration::from_secs(180);

/// A game's art folder.
#[derive(Clone, Debug)]
pub struct Art {
    pub root: PathBuf,
}

impl Art {
    pub fn new(root: impl Into<PathBuf>) -> Art {
        Art { root: root.into() }
    }

    pub fn bible(&self) -> PathBuf {
        self.root.join("bible.toml")
    }

    pub fn pipeline(&self) -> PathBuf {
        self.root.join("pipeline.toml")
    }

    pub fn recipes(&self) -> PathBuf {
        self.root.join("recipes")
    }

    pub fn masters(&self) -> PathBuf {
        self.root.join("masters")
    }

    /// Where a recipe's variants wait for the owner's pick.
    pub fn variants(&self, id: &str) -> PathBuf {
        self.root.join("variants").join(id)
    }
}

/// What an art folder holds, read and checked as files.
#[derive(Debug)]
pub struct Loaded {
    pub bible: Bible,
    pub pipeline: Pipeline,
    /// Every recipe with its file, in path order.
    pub recipes: Vec<(PathBuf, Recipe)>,
    /// The SHA-256 of every PNG under `masters/`: the assets the owner kept.
    pub keepers: Vec<String>,
}

fn read_text(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The files under `dir`, one level of folders down, sorted: `(folder name, file path)`.
fn class_files(dir: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let list = |dir: &Path| -> Result<Vec<PathBuf>, String> {
        let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .collect();
        paths.sort();
        Ok(paths)
    };
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    for class in list(dir)? {
        if !class.is_dir() {
            files.push((String::new(), class));
            continue;
        }
        let name = class
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        for file in list(&class)? {
            files.push((name.clone(), file));
        }
    }
    Ok(files)
}

/// Reads an art folder: its bible, its pipeline settings, every recipe under
/// `recipes/<class>/`, and the hashes of its masters. Every fault is reported, each with its
/// file: a file that can't be read or parsed, a recipe that isn't named `<id>.recipe.toml`, one
/// outside its class's folder, and an id used twice.
pub fn load(art: &Art) -> Result<Loaded, Vec<String>> {
    let mut problems = Vec::new();
    let at = |path: &Path, error: &dyn std::fmt::Display| format!("{}: {error}", path.display());
    let bible = read_text(&art.bible())
        .and_then(|text| Bible::parse(&text).map_err(|e| at(&art.bible(), &e)))
        .map_err(|problem| problems.push(problem))
        .ok();
    let pipeline = read_text(&art.pipeline())
        .and_then(|text| Pipeline::parse(&text).map_err(|e| at(&art.pipeline(), &e)))
        .map_err(|problem| problems.push(problem))
        .ok();

    let mut recipes: Vec<(PathBuf, Recipe)> = Vec::new();
    match class_files(&art.recipes()) {
        Err(problem) => problems.push(problem),
        Ok(files) => {
            for (class, path) in files {
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                if class.is_empty() || !name.ends_with(FILE_SUFFIX) {
                    problems.push(format!(
                        "{}: recipes are `recipes/<class>/<id>{FILE_SUFFIX}`; this file isn't one",
                        path.display()
                    ));
                    continue;
                }
                let recipe = match read_text(&path)
                    .and_then(|text| Recipe::parse(&text).map_err(|e| at(&path, &e)))
                {
                    Ok(recipe) => recipe,
                    Err(problem) => {
                        problems.push(problem);
                        continue;
                    }
                };
                if name != recipe.file_name() {
                    problems.push(format!(
                        "{}: the recipe's id is `{}`, so its file must be named `{}`",
                        path.display(),
                        recipe.id,
                        recipe.file_name()
                    ));
                }
                if class != recipe.class {
                    problems.push(format!(
                        "{}: the recipe's class is `{}`, so it belongs in `recipes/{}/`",
                        path.display(),
                        recipe.class,
                        recipe.class
                    ));
                }
                if let Some((first, _)) = recipes.iter().find(|(_, r)| r.id == recipe.id) {
                    problems.push(format!(
                        "{}: the id `{}` is already used by {}",
                        path.display(),
                        recipe.id,
                        first.display()
                    ));
                }
                recipes.push((path, recipe));
            }
        }
    }

    let mut keepers = Vec::new();
    match class_files(&art.masters()) {
        Err(problem) => problems.push(problem),
        Ok(files) => {
            for (_, path) in files {
                if path.extension().is_some_and(|e| e == "png") {
                    match std::fs::read(&path) {
                        Ok(bytes) => keepers.push(hex_digest(&bytes)),
                        Err(e) => problems.push(at(&path, &e)),
                    }
                }
            }
        }
    }

    match (bible, pipeline) {
        (Some(bible), Some(pipeline)) if problems.is_empty() => Ok(Loaded {
            bible,
            pipeline,
            recipes,
            keepers,
        }),
        _ => Err(problems),
    }
}

/// A model recipe's workflow template, read: the parsed workflow and the file's SHA-256.
fn workflow(art: &Art, recipe: &Recipe) -> Result<(Json, String), String> {
    let model = recipe
        .model()
        .ok_or_else(|| format!("the recipe `{}` is drawn in code", recipe.id))?;
    let path = art.root.join(&model.workflow);
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| format!("{}: the workflow isn't UTF-8 text", path.display()))?;
    let parsed = json::parse(text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok((parsed, hex_digest(&bytes)))
}

/// The image a recipe's `reference` names, found by its SHA-256: a master under `masters/`, or
/// a bible exemplar under `exemplars`, the exemplar store (which isn't in the art folder; where
/// it lives is still open, so it is given on the command line).
fn reference(
    art: &Art,
    loaded: &Loaded,
    recipe: &Recipe,
    exemplars: Option<&Path>,
) -> Result<Option<(String, Vec<u8>)>, String> {
    let Some(named) = recipe.model().and_then(|m| m.reference.as_deref()) else {
        return Ok(None);
    };
    let found = |path: &Path| -> Option<Vec<u8>> {
        let bytes = std::fs::read(path).ok()?;
        (hex_digest(&bytes) == named).then_some(bytes)
    };
    for (_, path) in class_files(&art.masters())? {
        if let Some(bytes) = found(&path) {
            return Ok(Some((named.to_string(), bytes)));
        }
    }
    if let Some(exemplar) = loaded.bible.exemplars().iter().find(|x| x.sha256 == named) {
        let Some(store) = exemplars else {
            return Err(format!(
                "the recipe `{}` names the exemplar `{}` as its reference; say where the exemplar store is with --exemplars <folder>",
                recipe.id, exemplar.path
            ));
        };
        let path = store.join(&exemplar.path);
        return match found(&path) {
            Some(bytes) => Ok(Some((named.to_string(), bytes))),
            None => Err(format!(
                "{}: the exemplar is missing, or isn't the file the bible lists by SHA-256",
                path.display()
            )),
        };
    }
    // Neither a master nor an exemplar: the plan's own check says so.
    Ok(None)
}

/// What stops one recipe, in words, each starting with the recipe's id.
fn recipe_problems(
    art: &Art,
    loaded: &Loaded,
    recipe: &Recipe,
    exemplars: Option<&Path>,
) -> Vec<String> {
    let keepers: Vec<&str> = loaded.keepers.iter().map(String::as_str).collect();
    let mut problems = Vec::new();
    if recipe.model().is_none() {
        problems = recipe.problems(&loaded.bible, &keepers);
    } else {
        match workflow(art, recipe) {
            Err(problem) => {
                problems.push(problem);
                problems.extend(recipe.problems(&loaded.bible, &keepers));
            }
            Ok((workflow, workflow_sha256)) => {
                let (found, missing) = match reference(art, loaded, recipe, exemplars) {
                    Ok(found) => (found, None),
                    Err(problem) => (None, Some(problem)),
                };
                let plan = Plan {
                    recipe,
                    bible: &loaded.bible,
                    pipeline: &loaded.pipeline,
                    keepers: &keepers,
                    workflow: &workflow,
                    workflow_sha256: &workflow_sha256,
                    reference: found
                        .as_ref()
                        .map(|(sha, bytes)| (sha.as_str(), &bytes[..])),
                    // Which variant a run starts at changes nothing about what stops it.
                    first_variant: 0,
                };
                // When the image couldn't be found, that message replaces the plan's own.
                let found_none = missing.is_some();
                problems.extend(missing);
                problems.extend(plan.problems().into_iter().filter(|problem| {
                    !(found_none && problem.starts_with("the recipe names the reference"))
                }));
            }
        }
    }
    problems
        .into_iter()
        .map(|problem| format!("{}: {problem}", recipe.id))
        .collect()
}

/// `asset-check`: every problem in an art folder, in words; empty when there are none. Nothing
/// is sent anywhere. It checks the files ([`load`]), the bible's own validity, budgets for
/// classes the bible lacks, and for each recipe everything that would stop its run.
pub fn check(art: &Art, exemplars: Option<&Path>) -> Vec<String> {
    let loaded = match load(art) {
        Ok(loaded) => loaded,
        Err(problems) => return problems,
    };
    let mut problems: Vec<String> = loaded
        .bible
        .validate()
        .findings
        .into_iter()
        .filter(|finding| finding.outcome == engine_agent::check::Outcome::Fail)
        .map(|finding| {
            format!(
                "{}: line {}: {}",
                art.bible().display(),
                finding.line,
                finding.message
            )
        })
        .collect();
    for class in loaded.pipeline.unknown_classes(&loaded.bible) {
        problems.push(format!(
            "{}: `[gpu_seconds]` gives a budget to `{class}`, which isn't an asset class of the bible",
            art.pipeline().display()
        ));
    }
    for (_, recipe) in &loaded.recipes {
        problems.extend(recipe_problems(art, &loaded, recipe, exemplars));
    }
    problems
}

/// What a PNG's header says: its size, its bits per channel and its colour type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PngInfo {
    pub width: u32,
    pub height: u32,
    pub bits: u8,
    pub color: &'static str,
}

/// Reads a variant's PNG header. A file that isn't a PNG, or has 16 bits a channel, is refused:
/// 16-bit PNGs wait until the decoder and the critics are checked against them.
pub fn png_info(bytes: &[u8]) -> Result<PngInfo, String> {
    let reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .map_err(|e| format!("not a PNG the engine can read: {e}"))?;
    let info = reader.info();
    let bits = match info.bit_depth {
        png::BitDepth::One => 1,
        png::BitDepth::Two => 2,
        png::BitDepth::Four => 4,
        png::BitDepth::Eight => 8,
        png::BitDepth::Sixteen => {
            return Err(
                "a 16-bit PNG: the pipeline takes 8 bits a channel until 16-bit is checked".into(),
            );
        }
    };
    let color = match info.color_type {
        png::ColorType::Grayscale => "grey",
        png::ColorType::Rgb => "rgb",
        png::ColorType::Indexed => "indexed",
        png::ColorType::GrayscaleAlpha => "grey-alpha",
        png::ColorType::Rgba => "rgba",
    };
    Ok(PngInfo {
        width: info.width,
        height: info.height,
        bits,
        color,
    })
}

/// Text as a string of the TOML subset `engine_agent::doc` reads.
fn toml_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\u{:04X}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A variant's file as saved: its name in the variants folder, its bytes, and what they are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub file: String,
    pub sha256: String,
    pub info: PngInfo,
    pub variant: u32,
}

/// The name a variant's file is saved under: `v000.png`, or `v000-1.png` and up for a job that
/// made more than one file.
pub fn variant_file(variant: u32, nth: usize) -> String {
    if nth == 0 {
        format!("v{variant:03}.png")
    } else {
        format!("v{variant:03}-{nth}.png")
    }
}

/// A run's record, `run-v<first variant>.toml`, in the TOML subset: what ran, and each saved file with its
/// variant's seed and time. A seed is written as text, since it may be above the subset's
/// 64-bit signed integers.
pub fn run_record(
    loaded: &Loaded,
    recipe: &Recipe,
    workflow_sha256: &str,
    run: &Run,
    saved: &[Saved],
) -> String {
    let mut out = String::new();
    let mut line = |text: String| {
        out.push_str(&text);
        out.push('\n');
    };
    line("format = 1".into());
    line(format!("recipe = {}", toml_string(&recipe.id)));
    line(format!("recipe_hash = \"{:016x}\"", recipe.content_hash()));
    line(format!("bible = {}", toml_string(loaded.bible.name())));
    line(format!(
        "bible_hash = \"{:016x}\"",
        loaded.bible.content_hash()
    ));
    line(format!(
        "workflow_sha256 = {}",
        toml_string(workflow_sha256)
    ));
    line(format!("runner = {}", toml_string(&run.runner)));
    line(format!("budget_seconds = {}", run.budget));
    line(format!("spent_seconds = {:?}", run.spent));
    if let Some(error) = &run.error {
        line(format!("stopped = {}", toml_string(&error.to_string())));
    }
    for file in saved {
        let variant = run.variants.iter().find(|v| v.number == file.variant);
        line(String::new());
        line("[[variant]]".into());
        line(format!("number = {}", file.variant));
        line(format!("file = {}", toml_string(&file.file)));
        line(format!("sha256 = {}", toml_string(&file.sha256)));
        if let Some(variant) = variant {
            line(format!("seed = \"{}\"", variant.seed));
            line(format!("gpu_seconds = {:?}", variant.gpu_seconds));
        }
        line(format!("width = {}", file.info.width));
        line(format!("height = {}", file.info.height));
        line(format!("bits = {}", file.info.bits));
        line(format!("color = {}", toml_string(file.info.color)));
    }
    out
}

/// What `asset-run` needs beyond the art folder and the recipe's id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunOptions {
    /// Where ComfyUI listens.
    pub comfy: String,
    /// ComfyUI's portable folder, to start it from when it isn't running.
    pub comfy_root: Option<PathBuf>,
    /// The exemplar store, for a recipe whose reference is a bible exemplar.
    pub exemplars: Option<PathBuf>,
    /// Where a ComfyUI this process starts writes its output.
    pub log: PathBuf,
}

/// The number a variant's file name carries: `v012.png` and `v012-1.png` are both variant 12.
/// None for any other file.
fn variant_number(name: &str) -> Option<u32> {
    let rest = name.strip_prefix('v')?.strip_suffix(".png")?;
    let (number, nth) = match rest.split_once('-') {
        Some((number, nth)) => (number, Some(nth)),
        None => (rest, None),
    };
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    if !digits(number) || nth.is_some_and(|nth| !digits(nth)) {
        return None;
    }
    number.parse().ok()
}

/// The number a run's first variant gets: 0 for an empty or missing folder, else one past the
/// highest variant already there, so a rerun adds to what waits and never overwrites it.
pub fn next_variant(folder: &Path) -> Result<u32, String> {
    if !folder.is_dir() {
        return Ok(0);
    }
    let mut highest = None;
    for entry in std::fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))? {
        let entry = entry.map_err(|e| format!("{}: {e}", folder.display()))?;
        if let Some(number) = variant_number(&entry.file_name().to_string_lossy()) {
            highest = highest.max(Some(number));
        }
    }
    match highest {
        None => Ok(0),
        Some(number) => number.checked_add(1).ok_or_else(|| {
            format!(
                "{} already holds the last variant number there is",
                folder.display()
            )
        }),
    }
}

/// The name of a run's record: `run-v000.toml` for a run whose first variant is 0.
pub fn run_record_file(first: u32) -> String {
    format!("run-v{first:03}.toml")
}

/// `asset-run`: runs one model recipe and saves its variants in `variants/<id>/`, each file
/// byte for byte as ComfyUI gave it, with the run's record beside them. Returns a line or two
/// saying what was made.
///
/// Everything that can stop the recipe is checked before ComfyUI is contacted or started.
/// Variants already in the folder are left as they are: the run's numbers carry on after them
/// (`DECISIONS.md`, 2026-11-10, "Track G, M15 the model test's setup, picks and pushing").
pub fn run(art: &Art, id: &str, options: &RunOptions) -> Result<String, String> {
    let loaded = load(art).map_err(|problems| problems.join("\n"))?;
    let Some((_, recipe)) = loaded.recipes.iter().find(|(_, recipe)| recipe.id == id) else {
        return Err(format!(
            "no recipe has the id `{id}` under {}",
            art.recipes().display()
        ));
    };
    let folder = art.variants(id);
    let first = next_variant(&folder)?;
    let problems = recipe_problems(art, &loaded, recipe, options.exemplars.as_deref());
    if !problems.is_empty() {
        return Err(problems.join("\n"));
    }
    let (workflow, workflow_sha256) = workflow(art, recipe)?;
    let found = reference(art, &loaded, recipe, options.exemplars.as_deref())?;
    let keepers: Vec<&str> = loaded.keepers.iter().map(String::as_str).collect();
    let plan = Plan {
        recipe,
        bible: &loaded.bible,
        pipeline: &loaded.pipeline,
        keepers: &keepers,
        workflow: &workflow,
        workflow_sha256: &workflow_sha256,
        reference: found
            .as_ref()
            .map(|(sha, bytes)| (sha.as_str(), &bytes[..])),
        first_variant: first,
    };

    let client = Client::new(&options.comfy)?;
    let server = Server::ensure(
        &client,
        options.comfy_root.as_deref(),
        &options.log,
        START_WAIT,
    )?;
    let mut runner = ComfyRunner::new(client);
    let run = run_recipe(&mut runner, &plan).map_err(|problems| problems.join("\n"))?;
    let stopped_comfy = server.started_here();
    drop(server);

    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let mut saved = Vec::new();
    let mut refused = Vec::new();
    for variant in &run.variants {
        for (nth, output) in variant.outputs.iter().enumerate() {
            let file = variant_file(variant.number, nth);
            match png_info(&output.bytes) {
                Err(problem) => refused.push(format!("{file} (`{}`): {problem}", output.name)),
                Ok(info) => {
                    let path = folder.join(&file);
                    std::fs::write(&path, &output.bytes)
                        .map_err(|e| format!("{}: {e}", path.display()))?;
                    saved.push(Saved {
                        file,
                        sha256: hex_digest(&output.bytes),
                        info,
                        variant: variant.number,
                    });
                }
            }
        }
    }
    let record = folder.join(run_record_file(first));
    std::fs::write(
        &record,
        run_record(&loaded, recipe, &workflow_sha256, &run, &saved),
    )
    .map_err(|e| format!("{}: {e}", record.display()))?;

    let mut summary = format!(
        "{} file(s) from {} variant(s) of `{id}` saved in {} ({:.1} of {} GPU seconds, on {}).",
        saved.len(),
        run.variants.len(),
        folder.display(),
        run.spent,
        run.budget,
        run.runner
    );
    if stopped_comfy {
        summary.push_str("\nComfyUI was started for this run and stopped after it.");
    }
    for refusal in &refused {
        summary.push_str(&format!("\nNot saved: {refusal}"));
    }
    match &run.error {
        Some(error) => Err(format!("{summary}\nThe run stopped early: {error}")),
        None if saved.is_empty() => Err(format!("{summary}\nNothing was saved.")),
        None => Ok(summary),
    }
}

/// An asset command, as asked for on the command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// `asset-check <art> [--exemplars <folder>]`
    Check {
        art: PathBuf,
        exemplars: Option<PathBuf>,
    },
    /// `asset-run <art> <recipe id> [--comfy <url>] [--comfy-root <folder>] [--exemplars <folder>]`
    Run {
        art: PathBuf,
        id: String,
        comfy: Option<String>,
        comfy_root: Option<PathBuf>,
        exemplars: Option<PathBuf>,
    },
}

/// Reads `--flag value` pairs, each flag one of `allowed` and given at most once.
fn flags(rest: &[String], allowed: &[&str]) -> Result<Vec<(String, String)>, String> {
    let mut found: Vec<(String, String)> = Vec::new();
    let mut rest = rest.iter();
    while let Some(flag) = rest.next() {
        if !allowed.contains(&flag.as_str()) {
            return Err(format!("unexpected {flag}"));
        }
        if found.iter().any(|(name, _)| name == flag) {
            return Err(format!("{flag} is given twice"));
        }
        let value = rest.next().ok_or_else(|| format!("{flag} takes a value"))?;
        found.push((flag.clone(), value.clone()));
    }
    Ok(found)
}

fn flag(found: &[(String, String)], name: &str) -> Option<String> {
    found
        .iter()
        .find(|(flag, _)| flag == name)
        .map(|(_, value)| value.clone())
}

impl Command {
    /// Reads what follows `asset-check` on the command line.
    pub fn parse_check(args: &[String]) -> Result<Command, String> {
        let [art, rest @ ..] = args else {
            return Err("asset-check takes the art folder".into());
        };
        let found = flags(rest, &["--exemplars"])?;
        Ok(Command::Check {
            art: art.into(),
            exemplars: flag(&found, "--exemplars").map(PathBuf::from),
        })
    }

    /// Reads what follows `asset-run` on the command line.
    pub fn parse_run(args: &[String]) -> Result<Command, String> {
        let [art, id, rest @ ..] = args else {
            return Err("asset-run takes the art folder and a recipe's id".into());
        };
        let found = flags(rest, &["--comfy", "--comfy-root", "--exemplars"])?;
        Ok(Command::Run {
            art: art.into(),
            id: id.clone(),
            comfy: flag(&found, "--comfy"),
            comfy_root: flag(&found, "--comfy-root").map(PathBuf::from),
            exemplars: flag(&found, "--exemplars").map(PathBuf::from),
        })
    }

    /// Runs the command. `repo` is this repository's folder, whose `target/` takes ComfyUI's
    /// log; `comfy_root_env` is the value of [`COMFY_ROOT_VAR`], used when `--comfy-root` isn't
    /// given. The text returned is for the person who ran it.
    pub fn execute(&self, repo: &Path, comfy_root_env: Option<&str>) -> Result<String, String> {
        match self {
            Command::Check { art, exemplars } => {
                let art = Art::new(art);
                let problems = check(&art, exemplars.as_deref());
                if !problems.is_empty() {
                    return Err(format!(
                        "{}\n{} problem(s) in {}",
                        problems.join("\n"),
                        problems.len(),
                        art.root.display()
                    ));
                }
                let recipes = load(&art).map_or(0, |loaded| loaded.recipes.len());
                Ok(format!(
                    "{}: {recipes} recipe(s), no problems. Nothing was sent anywhere.",
                    art.root.display()
                ))
            }
            Command::Run {
                art,
                id,
                comfy,
                comfy_root,
                exemplars,
            } => {
                let options = RunOptions {
                    comfy: comfy.clone().unwrap_or_else(|| DEFAULT_COMFY.to_string()),
                    comfy_root: comfy_root
                        .clone()
                        .or_else(|| comfy_root_env.filter(|v| !v.is_empty()).map(PathBuf::from)),
                    exemplars: exemplars.clone(),
                    log: repo.join("target").join("comfyui.log"),
                };
                run(&Art::new(art), id, &options)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comfy_runner::tests::{ID, PROMPT_OK, SYSTEM_STATS, VIEW_PNG, stand_in};
    use engine_agent::doc;

    const MINIMAL: &str = include_str!("../../engine/agent/tests/fixtures/minimal.toml");
    const BOTTLE: &str =
        include_str!("../../engine/agent/tests/fixtures/recipes/test-bottle.recipe.toml");
    const LAMP: &str =
        include_str!("../../engine/agent/tests/fixtures/recipes/test-lamp.recipe.toml");
    const WORKFLOW: &[u8] =
        include_bytes!("../../engine/agent/tests/fixtures/recipes/templates/sprite.api.json");
    const PIPELINE: &str = include_str!("../../engine/agent/tests/fixtures/recipes/pipeline.toml");
    const HISTORY_DONE: &str =
        include_str!("../../engine/agent/tests/fixtures/comfy/history.done.json");

    /// A fresh art folder in the temp folder, laid out as decided, holding the engine's test
    /// bible, settings, two recipes and their workflow template.
    fn art(name: &str) -> Art {
        let root = std::env::temp_dir().join(format!("xtask-asset-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let put = |path: &str, bytes: &[u8]| {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        };
        put("bible.toml", MINIMAL.as_bytes());
        put("pipeline.toml", PIPELINE.as_bytes());
        put("templates/sprite.api.json", WORKFLOW);
        put("recipes/prop/test-bottle.recipe.toml", BOTTLE.as_bytes());
        put("recipes/prop/test-lamp.recipe.toml", LAMP.as_bytes());
        Art::new(root)
    }

    fn put(art: &Art, path: &str, bytes: &[u8]) {
        let path = art.root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    /// `text` with its one line that starts with `start` replaced by `with`.
    fn swap(text: &str, start: &str, with: &str) -> String {
        assert_eq!(
            text.lines().filter(|line| line.starts_with(start)).count(),
            1
        );
        text.lines()
            .map(|line| if line.starts_with(start) { with } else { line })
            .map(|line| format!("{line}\n"))
            .collect()
    }

    fn options(comfy: &str) -> RunOptions {
        RunOptions {
            comfy: comfy.to_string(),
            comfy_root: None,
            exemplars: None,
            log: std::env::temp_dir().join("xtask-asset-unused.log"),
        }
    }

    #[test]
    fn an_art_folder_loads_its_bible_settings_and_recipes() {
        let art = art("loads");
        let loaded = load(&art).unwrap();
        assert_eq!(loaded.bible.name(), "minimal");
        assert_eq!(loaded.pipeline.class_gpu_seconds("prop"), Some(60));
        let ids: Vec<&str> = loaded.recipes.iter().map(|(_, r)| r.id.as_str()).collect();
        assert_eq!(ids, ["test-bottle", "test-lamp"]);
        assert!(loaded.keepers.is_empty());
        assert_eq!(check(&art, None), [] as [String; 0]);
    }

    #[test]
    fn a_master_is_a_kept_asset() {
        let art = art("keepers");
        put(&art, "masters/prop/test-jar.png", VIEW_PNG);
        put(&art, "masters/prop/test-jar.prov.toml", b"format = 1\n");
        assert_eq!(load(&art).unwrap().keepers, [hex_digest(VIEW_PNG)]);
    }

    #[test]
    fn every_file_fault_is_reported_with_its_file() {
        let art = art("faults");
        // A recipe under another name, in another class's folder, with an id already used.
        put(&art, "recipes/creature/copy.recipe.toml", BOTTLE.as_bytes());
        // A recipe that doesn't parse, a stray file, and a file outside any class folder.
        put(
            &art,
            "recipes/prop/broken.recipe.toml",
            b"format = 1\nid = \n",
        );
        put(&art, "recipes/prop/notes.txt", b"notes");
        put(&art, "recipes/loose.recipe.toml", LAMP.as_bytes());
        std::fs::remove_file(art.pipeline()).unwrap();

        let problems = load(&art).unwrap_err();
        let has = |part: &str| problems.iter().any(|p| p.contains(part));
        assert!(has("pipeline.toml: "), "{problems:#?}");
        assert!(has(
            "copy.recipe.toml: the recipe's id is `test-bottle`, so its file must be named `test-bottle.recipe.toml`"
        ));
        assert!(has(
            "copy.recipe.toml: the recipe's class is `prop`, so it belongs in `recipes/prop/`"
        ));
        assert!(has(
            "test-bottle.recipe.toml: the id `test-bottle` is already used by "
        ));
        assert!(has("broken.recipe.toml: line 2: "));
        assert!(has(
            "notes.txt: recipes are `recipes/<class>/<id>.recipe.toml`; this file isn't one"
        ));
        assert!(has(
            "loose.recipe.toml: recipes are `recipes/<class>/<id>.recipe.toml`; this file isn't one"
        ));
        assert_eq!(problems.len(), 7, "{problems:#?}");
        assert_eq!(check(&art, None), problems, "asset-check reports the same");
    }

    #[test]
    fn a_folder_with_no_recipes_or_masters_loads() {
        let art = art("empty");
        std::fs::remove_dir_all(art.recipes()).unwrap();
        let loaded = load(&art).unwrap();
        assert!(loaded.recipes.is_empty() && loaded.keepers.is_empty());
    }

    #[test]
    fn asset_check_names_the_recipe_each_problem_belongs_to() {
        let art = art("check");
        // The template changes after the recipe named its hash; a second recipe misses a slot
        // and names a class with no budget.
        put(
            &art,
            "templates/sprite.api.json",
            &[WORKFLOW, b"\n"].concat(),
        );
        let other = swap(
            &swap(BOTTLE, "id =", "id = \"test-flask\""),
            "workflow =",
            "workflow = \"templates/missing.api.json\"",
        );
        put(
            &art,
            "recipes/prop/test-flask.recipe.toml",
            other.as_bytes(),
        );
        put(
            &art,
            "pipeline.toml",
            b"format = 1\n[gpu_seconds]\nprop = 60\ncreature = 5\n",
        );

        let problems = check(&art, None);
        assert_eq!(problems.len(), 3, "{problems:#?}");
        assert!(
            problems[0].ends_with("`[gpu_seconds]` gives a budget to `creature`, which isn't an asset class of the bible"),
            "{}",
            problems[0]
        );
        assert!(
            problems[1].starts_with(
                "test-bottle: the workflow `templates/sprite.api.json` has the SHA-256 "
            ),
            "{}",
            problems[1]
        );
        assert!(problems[2].starts_with("test-flask: "), "{}", problems[2]);
        assert!(problems[2].contains("missing.api.json"), "{}", problems[2]);
    }

    #[test]
    fn a_reference_is_found_among_the_masters_by_its_hash() {
        let art = art("reference");
        let sha = hex_digest(VIEW_PNG);
        let with_reference = swap(
            &swap(
                BOTTLE,
                "height = 768",
                &format!("height = 768\nreference = \"{sha}\""),
            ),
            "height = { node",
            "height = { node = \"5\", input = \"height\" }\nreference = { node = \"12\", input = \"image\" }",
        );
        put(
            &art,
            "recipes/prop/test-bottle.recipe.toml",
            with_reference.as_bytes(),
        );

        // Not a master yet: the reference isn't an asset the owner kept.
        let problems = check(&art, None);
        assert_eq!(problems.len(), 2, "{problems:#?}");
        assert!(
            problems[0]
                .contains("is neither one of the bible's exemplars nor an asset the owner kept")
        );
        assert!(problems[1].contains("but no image was given for it"));

        put(&art, "masters/prop/test-jar.png", VIEW_PNG);
        assert_eq!(check(&art, None), [] as [String; 0]);
    }

    #[test]
    fn a_png_says_its_size_depth_and_colour() {
        assert_eq!(
            png_info(VIEW_PNG),
            Ok(PngInfo {
                width: 64,
                height: 64,
                bits: 8,
                color: "rgb",
            })
        );
        let error = png_info(b"not a png").unwrap_err();
        assert!(
            error.starts_with("not a PNG the engine can read: "),
            "{error}"
        );

        let mut deep = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut deep, 1, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Sixteen);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&[0; 8]).unwrap();
        }
        assert_eq!(
            png_info(&deep),
            Err("a 16-bit PNG: the pipeline takes 8 bits a channel until 16-bit is checked".into())
        );
    }

    #[test]
    fn variant_files_are_named_for_their_number() {
        assert_eq!(variant_file(0, 0), "v000.png");
        assert_eq!(variant_file(12, 0), "v012.png");
        assert_eq!(variant_file(12, 2), "v012-2.png");
        assert_eq!(variant_file(255, 0), "v255.png");
    }

    /// A stand-in ComfyUI whose jobs each report two seconds, so a one-second budget is one job.
    fn two_second_jobs() -> (Client, crate::comfy_runner::tests::Log) {
        stand_in(|line, _| {
            let done = HISTORY_DONE.replace("1794341992785", "1794341994773");
            assert_ne!(done, HISTORY_DONE);
            match line {
                "GET /system_stats" => ("200 OK", SYSTEM_STATS.to_vec()),
                "POST /prompt" => ("200 OK", PROMPT_OK.to_vec()),
                l if l == format!("GET /history/{ID}") => ("200 OK", done.into_bytes()),
                l if l.starts_with("GET /view?") => ("200 OK", VIEW_PNG.to_vec()),
                _ => ("404 Not Found", Vec::new()),
            }
        })
    }

    #[test]
    fn a_run_saves_its_variants_and_a_record_beside_them() {
        let art = art("run");
        let one_second = swap(BOTTLE, "seed = 7", "seed = 7\ngpu_seconds = 1");
        put(
            &art,
            "recipes/prop/test-bottle.recipe.toml",
            one_second.as_bytes(),
        );
        let (client, log) = two_second_jobs();

        let summary = run(&art, "test-bottle", &options(&client.base())).unwrap();
        assert!(
            summary.starts_with("1 file(s) from 1 variant(s) of `test-bottle` saved in "),
            "{summary}"
        );
        assert!(
            summary.contains("(2.0 of 1 GPU seconds, on ComfyUI 0.44.0 "),
            "{summary}"
        );
        assert!(!summary.contains("ComfyUI was started"), "{summary}");

        let folder = art.variants("test-bottle");
        assert_eq!(
            std::fs::read(folder.join("v000.png")).unwrap(),
            VIEW_PNG,
            "the file is kept byte for byte"
        );
        let record = std::fs::read_to_string(folder.join("run-v000.toml")).unwrap();
        let parsed = doc::parse(&record).unwrap();
        let text = |key: &str| match &parsed.get(key).unwrap().item {
            doc::Item::Str(text) => text.clone(),
            other => panic!("{key}: {other:?}"),
        };
        assert_eq!(text("recipe"), "test-bottle");
        assert_eq!(text("bible"), "minimal");
        assert_eq!(
            text("workflow_sha256"),
            "bb6d572870cfd8f12342d04c069f70f286830c9b505306c7d10296c16a545441"
        );
        assert!(text("runner").starts_with("ComfyUI 0.44.0 "));
        assert!(parsed.get("stopped").is_none());
        assert!(
            record.contains("\n[[variant]]\nnumber = 0\nfile = \"v000.png\"\n"),
            "{record}"
        );
        assert!(
            record.contains(&format!("sha256 = \"{}\"", hex_digest(VIEW_PNG))),
            "{record}"
        );
        assert!(
            record.contains(
                "gpu_seconds = 2.0\nwidth = 64\nheight = 64\nbits = 8\ncolor = \"rgb\"\n"
            ),
            "{record}"
        );

        // The job sent was the template with the recipe's values in its slots.
        let log = log.lock().unwrap();
        let (_, body) = log.iter().find(|(line, _)| line == "POST /prompt").unwrap();
        let body = String::from_utf8_lossy(body);
        assert!(
            body.contains("\"text\":\"a squat glass bottle, side view, plain backdrop\""),
            "{body}"
        );
        assert!(body.contains("\"width\":512,\"height\":768"), "{body}");
    }

    #[test]
    fn a_rerun_adds_variants_after_the_ones_already_waiting() {
        let art = art("rerun");
        let one_second = swap(BOTTLE, "seed = 7", "seed = 7\ngpu_seconds = 1");
        put(
            &art,
            "recipes/prop/test-bottle.recipe.toml",
            one_second.as_bytes(),
        );
        // Variants 0 and 4 wait from earlier runs, with a record; 4 made two files.
        put(&art, "variants/test-bottle/v000.png", b"an earlier variant");
        put(&art, "variants/test-bottle/v004.png", b"another");
        put(&art, "variants/test-bottle/v004-1.png", b"its second file");
        put(&art, "variants/test-bottle/run-v000.toml", b"format = 1\n");
        let (client, log) = two_second_jobs();

        let summary = run(&art, "test-bottle", &options(&client.base())).unwrap();
        assert!(
            summary.starts_with("1 file(s) from 1 variant(s)"),
            "{summary}"
        );

        let folder = art.variants("test-bottle");
        let read = |name: &str| std::fs::read(folder.join(name)).unwrap();
        assert_eq!(
            read("v005.png"),
            VIEW_PNG,
            "the new variant follows the highest"
        );
        assert_eq!(read("v000.png"), b"an earlier variant");
        assert_eq!(read("v004.png"), b"another");
        assert_eq!(read("v004-1.png"), b"its second file");
        assert_eq!(
            read("run-v000.toml"),
            b"format = 1\n",
            "the old record is left"
        );
        let record = std::fs::read_to_string(folder.join("run-v005.toml")).unwrap();
        assert!(
            record.contains("\n[[variant]]\nnumber = 5\nfile = \"v005.png\"\n"),
            "{record}"
        );
        let mut names: Vec<String> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "run-v000.toml",
                "run-v005.toml",
                "v000.png",
                "v004-1.png",
                "v004.png",
                "v005.png"
            ]
        );

        // The job sent carried variant 5's seed, not variant 0's.
        let recipe = Recipe::parse(&one_second).unwrap();
        let seed = engine_agent::job::variant_seed(&recipe, 5);
        let log = log.lock().unwrap();
        let (_, body) = log.iter().find(|(line, _)| line == "POST /prompt").unwrap();
        assert!(
            String::from_utf8_lossy(body).contains(&format!("\"seed\":{seed},")),
            "variant 5's seed is {seed}"
        );
    }

    #[test]
    fn the_next_variant_follows_the_highest_file_there() {
        let art = art("next");
        let folder = art.variants("test-bottle");
        assert_eq!(next_variant(&folder), Ok(0), "no folder yet");
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(next_variant(&folder), Ok(0), "an empty folder");
        for name in [
            "run-v009.toml",
            "notes.txt",
            "v.png",
            "vx01.png",
            "v01-.png",
            "v1-a.png",
        ] {
            put(&art, &format!("variants/test-bottle/{name}"), b"x");
        }
        assert_eq!(
            next_variant(&folder),
            Ok(0),
            "none of these is a variant's file"
        );
        put(&art, "variants/test-bottle/v002.png", b"x");
        put(&art, "variants/test-bottle/v011-3.png", b"x");
        put(&art, "variants/test-bottle/v7.png", b"x");
        assert_eq!(next_variant(&folder), Ok(12));
        put(&art, "variants/test-bottle/v4294967295.png", b"x");
        let error = next_variant(&folder).unwrap_err();
        assert!(
            error.ends_with("already holds the last variant number there is"),
            "{error}"
        );
        assert_eq!(run_record_file(0), "run-v000.toml");
        assert_eq!(run_record_file(12), "run-v012.toml");
        assert_eq!(run_record_file(1234), "run-v1234.toml");
    }

    #[test]
    fn a_recipe_with_a_problem_is_stopped_before_comfyui_is_contacted() {
        let art = art("stopped");
        put(
            &art,
            "templates/sprite.api.json",
            &[WORKFLOW, b"\n"].concat(),
        );
        let (client, log) = two_second_jobs();
        let error = run(&art, "test-bottle", &options(&client.base())).unwrap_err();
        assert!(
            error.starts_with(
                "test-bottle: the workflow `templates/sprite.api.json` has the SHA-256 "
            ),
            "{error}"
        );
        assert!(log.lock().unwrap().is_empty());
        assert!(!art.variants("test-bottle").exists(), "no folder is made");

        // A code recipe isn't a model job, and an unknown id is said to be unknown.
        let error = run(&art, "test-lamp", &options(&client.base())).unwrap_err();
        assert!(error.contains("is drawn in code"), "{error}");
        let error = run(&art, "test-missing", &options(&client.base())).unwrap_err();
        assert!(
            error.starts_with("no recipe has the id `test-missing` under "),
            "{error}"
        );
    }

    #[test]
    fn with_no_comfyui_and_no_folder_to_start_it_from_the_run_says_so() {
        let art = art("nocomfy");
        let port = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        let error = run(
            &art,
            "test-bottle",
            &options(&format!("http://127.0.0.1:{port}")),
        )
        .unwrap_err();
        assert_eq!(
            error,
            format!(
                "nothing answers at http://127.0.0.1:{port}, and no ComfyUI folder was given to start it from"
            )
        );
    }

    #[test]
    fn a_record_escapes_what_it_quotes() {
        assert_eq!(toml_string("plain"), "\"plain\"");
        assert_eq!(
            toml_string("a \"b\" \\ c\nd\t\u{1}"),
            "\"a \\\"b\\\" \\\\ c\\nd\\t\\u0001\""
        );
        // What it writes reads back through the engine's TOML subset.
        let odd = "the job failed: \"out of memory\"\n\\";
        let parsed = doc::parse(&format!("stopped = {}\n", toml_string(odd))).unwrap();
        assert_eq!(
            parsed.get("stopped").unwrap().item,
            doc::Item::Str(odd.into())
        );
    }
}
