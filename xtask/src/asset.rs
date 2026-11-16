//! The asset pipeline's commands (track G, M15 wave 2): `cargo xtask asset-check <art>` checks a
//! game's art folder without touching the network, and `cargo xtask asset-run <art> <recipe id>`
//! runs one model recipe on ComfyUI and saves its variants for the owner's pick. Each variant is
//! measured by the pixel critics as it is saved, and `cargo xtask asset-critic <art>` measures
//! the ones that haven't been (`DECISIONS.md`, 2026-11-11, "Track G, M15 measuring variants").
//!
//! Decided in `DECISIONS.md`, 2026-11-10: "Track G, M15 a game's art folder" (the layout),
//! "Track G, M15 the runner on the dev box" (variants wait in `art/variants/<recipe id>/`, which
//! is never committed; `cargo xtask` starts and stops ComfyUI), and "Track G wave 2, M15 the
//! asset pipeline" (Q20: xtask does the files, the SHA-256 and the network; Q21: a master is
//! kept byte for byte as received, and 16-bit PNGs are refused with a clear error).
//!
//! Each file a run saves is written into the asset's provenance log, `<id>.prov.toml`, which
//! starts in the variants folder and only ever grows (`DECISIONS.md`, 2026-11-10, "Track G, M15
//! provenance layout, and the model test's look and size").

use crate::comfy_runner::{ComfyRunner, Server};
use crate::http::Client;
use crate::sha256::hex_digest;
use engine_agent::bible::{Bible, Date};
use engine_agent::calibrate::{Proposal, Sample, envelope, write_class_rules};
use engine_agent::critic::{
    CAST, CAST_VERSION, COLOUR, COLOUR_VERSION, GEOMETRY, GEOMETRY_VERSION, GROUND, GROUND_VERSION,
    HALO, HALO_VERSION, LEVEL, LEVEL_VERSION, PIXEL, PIXEL_VERSION, Shape, cast_report,
    colour_reading, colour_stamp, geometry_report, ground_report, halo_stats, level_report,
    mean_lightness, pixel_report,
};
use engine_agent::disclosure::{Made, draft};
use engine_agent::job::{Plan, run_recipe};
use engine_agent::layers::Target;
use engine_agent::pipeline::Pipeline;
use engine_agent::provenance::{
    self, CriticEvent, CriticOutcome, Generated, GeneratedSound, Log, WeightsList,
};
use engine_agent::recipe::{FILE_SUFFIX, Kind, Recipe};
use engine_agent::similar::{
    DUPLICATE, DUPLICATE_VERSION, Grey, NEAR_DUPLICATE, duplicate_report, ssim,
};
use engine_audio_decode::flac::flac_info;
use engine_audio_decode::wav::{Sound, wav_info};
use engine_core::json::{self, Json};
use engine_render::image::Image;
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

    /// The owner's approved reference images, which the bible lists by hash (`DECISIONS.md`,
    /// 2026-11-11, "Track G, M15 figure-ground, exemplars, the style critic and audio": in the
    /// game repo, in Git LFS).
    pub fn exemplars(&self) -> PathBuf {
        self.root.join("exemplars")
    }

    pub fn masters(&self) -> PathBuf {
        self.root.join("masters")
    }

    /// Where a recipe's variants wait for the owner's pick.
    pub fn variants(&self, id: &str) -> PathBuf {
        self.root.join("variants").join(id)
    }

    /// The list of model files the templates load, with their hashes and licences.
    pub fn weights(&self) -> PathBuf {
        self.root.join("templates").join("weights.toml")
    }

    /// The folder a class's masters are kept in.
    pub fn master_dir(&self, class: &str) -> PathBuf {
        self.masters().join(class)
    }

    /// The copy of an asset's provenance log beside its masters, made when something is kept.
    pub fn master_log(&self, class: &str, id: &str) -> PathBuf {
        self.master_dir(class).join(provenance::file_name(id))
    }

    /// The tracked list of rejected variants, by hash.
    pub fn rejects(&self) -> PathBuf {
        self.root.join("rejects.manifest")
    }

    /// An asset's provenance log while its variants wait: in the variants folder.
    pub fn log(&self, id: &str) -> PathBuf {
        self.variants(id).join(provenance::file_name(id))
    }
}

/// What an art folder holds, read and checked as files.
#[derive(Debug)]
pub struct Loaded {
    pub bible: Bible,
    pub pipeline: Pipeline,
    /// Every recipe with its file, in path order.
    pub recipes: Vec<(PathBuf, Recipe)>,
    /// The SHA-256 of every picture among the masters: the images the owner kept, which are
    /// what a recipe may name as its reference. Each one passed [`kept_master`].
    pub keepers: Vec<String>,
    /// The SHA-256 of every sound among the masters, each of which passed [`kept_master`] too.
    pub sound_keepers: Vec<String>,
    /// The model files the templates load. Empty when the folder has no `templates/weights.toml`.
    pub weights: WeightsList,
}

pub(crate) fn read_text(path: &Path) -> Result<String, String> {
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

/// The first line of the file Git LFS leaves where an image hasn't been fetched.
const LFS_POINTER: &[u8] = b"version https://git-lfs.github.com/spec/v1";

/// What a variant's or a master's file holds, by how its name ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Media {
    /// `.png`.
    Picture,
    /// `.flac`, which is how ComfyUI saves a sound, or `.wav` (`DECISIONS.md`, 2026-11-11,
    /// "Track G, M15 generated sound arrives as FLAC").
    Sound,
}

/// A file name without its ending, and what the ending says it holds. None for any other
/// ending. The endings are matched as written, in lowercase, as the pipeline writes them.
pub(crate) fn media_of(name: &str) -> Option<(&str, Media)> {
    [
        (".png", Media::Picture),
        (".flac", Media::Sound),
        (".wav", Media::Sound),
    ]
    .into_iter()
    .find_map(|(ending, media)| Some((name.strip_suffix(ending)?, media)))
}

/// Whether a path ends as a picture or a sound does, in any spelling: `X.PNG` or `X.Flac` under
/// `masters/` is still a file someone put there.
fn looks_like_media(path: &Path) -> bool {
    path.extension().is_some_and(|e| {
        ["png", "flac", "wav"]
            .iter()
            .any(|ending| e.eq_ignore_ascii_case(ending))
    })
}

/// A master's file name taken apart, `<id>-<number>.png` for a picture and `.flac` or `.wav`
/// for a sound: the name the contact sheet gives a keep.
pub(crate) fn master_name(name: &str) -> Option<(&str, u32)> {
    let (id, number) = media_of(name)?.0.rsplit_once('-')?;
    let number = number.parse().ok()?;
    (!id.is_empty()).then_some((id, number))
}

/// Whether a file name is a contact sheet's kept picture: `<sheet>.sheet.png` for a sheet's first
/// round and `<sheet>.sheet-<round>.png` for a later one (`DECISIONS.md`, 2026-11-11, "Track G,
/// M15 open points": a production sheet's picture is kept beside the masters it made). Directly
/// in `masters/` such a file is not a master and not a fault.
pub(crate) fn sheet_picture_name(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".png") else {
        return false;
    };
    let sheet = match stem.rsplit_once(".sheet-") {
        // A later round's number, written as the server writes it: 2 or more, no leading zero.
        Some((sheet, round)) => {
            let plain = round
                .parse::<u32>()
                .is_ok_and(|n| n >= 2 && n.to_string() == round);
            if !plain {
                return false;
            }
            sheet
        }
        None => match stem.strip_suffix(".sheet") {
            Some(sheet) => sheet,
            None => return false,
        },
    };
    !sheet.is_empty()
        && sheet
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// The logs beside the masters that [`kept_master`] has read so far, each read once. A log with a
/// fault is `None`: the fault was reported when it was found.
type MasterLogs = Vec<(PathBuf, Option<Log>)>;

/// Whether a PNG under `masters/` is a master the owner kept: its SHA-256 if it is, and if not,
/// why not goes into `problems` (`DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the asset
/// pipeline", Q35, and "Track G, M15 the masters check").
///
/// A kept master is `masters/<class>/<id>-<number>.png`; `<id>.prov.toml` beside it reads as
/// that asset's log; the log has a `selected` event, which only the owner's click on the contact
/// sheet writes, or a `picked` event, which only `asset-pick` writes, naming the file; and the
/// file's bytes still hash to what a `generated` event of the kept variant recorded. So a file
/// copied in by hand, or changed after it was kept, isn't one.
fn kept_master(
    art: &Art,
    class: &str,
    path: &Path,
    bytes: &[u8],
    logs: &mut MasterLogs,
    problems: &mut Vec<String>,
) -> Option<String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let mut fault = |problem: String| {
        problems.push(format!("{}: {problem}", path.display()));
        None
    };
    let Some((id, _)) = master_name(&name).filter(|_| !class.is_empty()) else {
        let picture = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("png"));
        return fault(if picture {
            "a master is `masters/<class>/<id>-<number>.png`, the name the contact sheet gives a keep; this file isn't one"
                .into()
        } else {
            "a sound master is `masters/<class>/<id>-<number>.flac` or `.wav`, the name the contact sheet gives a keep; this file isn't one"
                .into()
        });
    };
    let log_name = provenance::file_name(id);
    let log_path = art.master_log(class, id);
    if !log_path.is_file() {
        return fault(format!(
            "there is no {log_name} beside it; only a keep on the contact sheet makes a master"
        ));
    }
    let known = logs.iter().position(|(path, _)| *path == log_path);
    let index = known.unwrap_or_else(|| {
        let at = |e: &dyn std::fmt::Display| format!("{}: {e}", log_path.display());
        let read = read_text(&log_path)
            .and_then(|text| Log::parse(&text).map_err(|e| at(&e)))
            .and_then(|log| {
                if log.asset == id {
                    Ok(log)
                } else {
                    Err(at(&format!(
                        "this is the log of `{}`, not of `{id}`",
                        log.asset
                    )))
                }
            });
        // A log's own fault is reported once, however many masters it sits beside.
        logs.push((log_path.clone(), read.map_err(|e| problems.push(e)).ok()));
        logs.len() - 1
    });
    let log = logs[index].1.as_ref()?;
    let mut fault = |problem: String| {
        problems.push(format!("{}: {problem}", path.display()));
        None
    };
    // A derived master: a part cut from a kept master (`DECISIONS.md`, 2026-11-13, "The part
    // cutter fits M15 as derived masters"). Valid when a `cut` event names this file with these
    // bytes, and the master it was cut from is still there with the bytes the event recorded;
    // that master is checked as a master in its own right.
    if let Some(cut) = log
        .events
        .iter()
        .rev()
        .find(|e| e.kind == "cut" && e.text("master") == Some(&*name))
    {
        let hash = hex_digest(bytes);
        if cut.text("sha256") != Some(hash.as_str()) {
            return fault(format!(
                "this isn't the part that was cut (the cut recorded {}, this file is {hash})",
                cut.text("sha256").unwrap_or("nothing")
            ));
        }
        let from = cut.text("from").unwrap_or_default();
        let source = std::fs::read(art.root.join(from)).map(|b| hex_digest(&b));
        if source.as_deref().ok() != cut.text("from_sha256") {
            return fault(format!(
                "it was cut from {from}, which is missing or no longer the file it was cut from"
            ));
        }
        return Some(hash);
    }
    // The owner's keep, or the builder's pick where the owner handed the choice over
    // (`DECISIONS.md`, 2026-11-15, "M15: the builder may pick fills"); either names the file.
    let Some(keep) = log
        .events
        .iter()
        .find(|e| (e.kind == "selected" || e.kind == "picked") && e.text("master") == Some(&*name))
    else {
        return fault(format!(
            "no keep of the owner's or pick in {log_name} names this file; only a keep on the contact sheet or `asset-pick` makes a master"
        ));
    };
    let hash = hex_digest(bytes);
    let variant = keep.integer("variant");
    let recorded: Vec<&str> = log
        .events
        .iter()
        .filter(|e| e.kind == "generated" && variant.is_some() && e.integer("variant") == variant)
        .filter_map(|e| e.text("sha256"))
        .collect();
    if recorded.contains(&hash.as_str()) {
        return Some(hash);
    }
    if bytes.starts_with(LFS_POINTER) {
        return fault(
            "this is a Git LFS pointer, not the image; fetch the masters with `git lfs pull`"
                .into(),
        );
    }
    let was = match (variant, recorded.is_empty()) {
        (Some(variant), false) => format!(
            "variant {variant} was generated as {}",
            recorded.join(" or ")
        ),
        _ => format!("{log_name} has no generated file for the variant that was kept"),
    };
    fault(format!(
        "this isn't the file that was kept ({was}, this file is {hash})"
    ))
}

/// Reads an art folder: its bible, its pipeline settings, every recipe under
/// `recipes/<class>/`, and the hashes of its masters. Every fault is reported, each with its
/// file: a file that can't be read or parsed, a recipe that isn't named `<id>.recipe.toml`, one
/// outside its class's folder, an id used twice, and a PNG under `masters/` that isn't a master
/// the owner kept ([`kept_master`]). Every asset command starts here, so each of them stops on
/// such a file.
pub fn load(art: &Art) -> Result<Loaded, Vec<String>> {
    let mut problems = Vec::new();
    let at = |path: &Path, error: &dyn std::fmt::Display| format!("{}: {error}", path.display());
    let bible = read_text(&art.bible())
        .and_then(|text| Bible::parse(&text).map_err(|e| at(&art.bible(), &e)))
        .map_err(|problem| problems.push(problem))
        .ok();
    // A bible that fails its own check (an approved rule that cites no decision, among others)
    // stops every command, not only `asset-check`: on Nov 11 the contact sheet's server
    // measured against an approved rule with no citation.
    if let Some(bible) = &bible {
        problems.extend(
            bible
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
                }),
        );
    }
    let pipeline = read_text(&art.pipeline())
        .and_then(|text| Pipeline::parse(&text).map_err(|e| at(&art.pipeline(), &e)))
        .map_err(|problem| problems.push(problem))
        .ok();

    // A folder with no model recipes needs no weights list, so a missing file is an empty list.
    let weights = if art.weights().is_file() {
        read_text(&art.weights())
            .and_then(|text| WeightsList::parse(&text).map_err(|e| at(&art.weights(), &e)))
            .map_err(|problem| problems.push(problem))
            .ok()
    } else {
        Some(WeightsList::default())
    };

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
    let mut sound_keepers = Vec::new();
    let mut logs = MasterLogs::new();
    match class_files(&art.masters()) {
        Err(problem) => problems.push(problem),
        Ok(files) => {
            for (class, path) in files {
                // A sheet's kept picture sits directly in `masters/` and is not a master.
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                if class.is_empty() && sheet_picture_name(&name) {
                    continue;
                }
                // Any spelling of the ending: `X.PNG` is still an image someone put there.
                if looks_like_media(&path) {
                    let sound = !path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("png"));
                    match std::fs::read(&path) {
                        Ok(bytes) => {
                            let kept =
                                kept_master(art, &class, &path, &bytes, &mut logs, &mut problems);
                            if sound {
                                sound_keepers.extend(kept);
                            } else {
                                keepers.extend(kept);
                            }
                        }
                        Err(e) => problems.push(at(&path, &e)),
                    }
                }
            }
        }
    }

    match (bible, pipeline, weights) {
        (Some(bible), Some(pipeline), Some(weights)) if problems.is_empty() => Ok(Loaded {
            bible,
            pipeline,
            recipes,
            keepers,
            sound_keepers,
            weights,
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
/// a bible exemplar in the exemplar store, which is the art folder's `exemplars/` unless
/// another is given on the command line.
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
        let own = art.exemplars();
        let path = exemplars.unwrap_or(&own).join(&exemplar.path);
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
                // Every model file the workflow loads needs its hash and licence on record.
                if let Err(unlisted) = loaded.weights.for_workflow(&workflow) {
                    problems.extend(
                        unlisted
                            .into_iter()
                            .map(|problem| format!("{problem} ({})", art.weights().display())),
                    );
                }
            }
        }
    }
    problems
        .into_iter()
        .map(|problem| format!("{}: {problem}", recipe.id))
        .collect()
}

/// What is wrong with the exemplar store: an exemplar the bible lists whose file is missing, is
/// a Git LFS pointer, or isn't the bytes the bible lists by SHA-256, and (in the art folder's
/// own store) an image the bible doesn't list. Only the owner adds an exemplar, by listing it.
fn exemplar_problems(art: &Art, loaded: &Loaded, exemplars: Option<&Path>) -> Vec<String> {
    let own = art.exemplars();
    let store = exemplars.unwrap_or(&own);
    let mut problems = Vec::new();
    let mut listed: Vec<PathBuf> = Vec::new();
    for exemplar in loaded.bible.exemplars() {
        let path = store.join(&exemplar.path);
        listed.push(path.clone());
        let fault = match std::fs::read(&path) {
            Err(_) => Some("the bible lists this exemplar and the file isn't there".to_string()),
            Ok(bytes) if bytes.starts_with(LFS_POINTER) => Some(
                "this is a Git LFS pointer, not the image; fetch the exemplars with `git lfs pull`"
                    .to_string(),
            ),
            Ok(bytes) => {
                let hash = hex_digest(&bytes);
                (hash != exemplar.sha256).then(|| {
                    format!(
                        "this isn't the file the bible lists (the bible has {}, the file is {hash})",
                        exemplar.sha256
                    )
                })
            }
        };
        if let Some(fault) = fault {
            problems.push(format!("{}: {fault}", path.display()));
        }
    }
    // Strays, in the folder's own store only: another store may hold other games' images.
    if exemplars.is_none() {
        let mut stack = vec![own];
        let mut strays: Vec<PathBuf> = Vec::new();
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("png"))
                    && !listed.contains(&path)
                {
                    strays.push(path);
                }
            }
        }
        strays.sort();
        for path in strays {
            problems.push(format!(
                "{}: this isn't an exemplar the bible lists; only the owner adds one, by listing it with its SHA-256",
                path.display()
            ));
        }
    }
    problems
}

/// `asset-check`: every problem in an art folder, in words; empty when there are none. Nothing
/// is sent anywhere. It checks the files ([`load`]), the bible's own validity, budgets for
/// classes the bible lacks, and for each recipe everything that would stop its run.
pub fn check(art: &Art, exemplars: Option<&Path>) -> Vec<String> {
    let loaded = match load(art) {
        Ok(loaded) => loaded,
        Err(problems) => return problems,
    };
    // The bible's own check runs in `load`, so a bible that fails it never gets this far.
    let mut problems: Vec<String> = Vec::new();
    for class in loaded.pipeline.unknown_classes(&loaded.bible) {
        problems.push(format!(
            "{}: `[gpu_seconds]` gives a budget to `{class}`, which isn't an asset class of the bible",
            art.pipeline().display()
        ));
    }
    problems.extend(exemplar_problems(art, &loaded, exemplars));
    // A place's backdrop is a recipe of the folder.
    for (id, place) in loaded.bible.places() {
        if let Some(backdrop) = &place.backdrop
            && !loaded.recipes.iter().any(|(_, r)| &r.id == backdrop)
        {
            problems.push(format!(
                "{}: line {}: the place `{id}` names the backdrop `{backdrop}`, and no recipe has that id",
                art.bible().display(),
                place.line
            ));
        }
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

/// What a sound file's header says: its format, sampling rate, channels, bits a sample and
/// samples a channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundInfo {
    /// `flac` or `wav`: also how the file's name ends.
    pub format: &'static str,
    pub rate: u32,
    pub channels: u16,
    pub bits: u16,
    pub frames: u64,
}

/// Reads a sound variant's header: a FLAC file, which is what ComfyUI saves, or a WAV file
/// (`DECISIONS.md`, 2026-11-11, "Track G, M15 generated sound arrives as FLAC"). Anything else
/// is refused, MP3 and Opus among them: ComfyUI can save those, and the engine doesn't read
/// them.
pub fn sound_info(bytes: &[u8]) -> Result<SoundInfo, String> {
    let refused =
        |why: String| format!("not a sound the engine can read (it reads FLAC and WAV): {why}");
    if bytes.starts_with(b"fLaC") {
        let info = flac_info(bytes).map_err(refused)?;
        Ok(SoundInfo {
            format: "flac",
            rate: info.rate,
            channels: u16::from(info.channels),
            bits: u16::from(info.bits),
            frames: info.frames,
        })
    } else if bytes.starts_with(b"RIFF") {
        let info = wav_info(bytes).map_err(refused)?;
        Ok(SoundInfo {
            format: "wav",
            rate: info.rate,
            channels: info.channels,
            bits: info.bits,
            frames: info.frames as u64,
        })
    } else {
        Err(refused("it starts as neither does".into()))
    }
}

/// A sound's samples, from the bytes of a FLAC or a WAV file.
pub(crate) fn sound_of(bytes: &[u8]) -> Result<Sound, String> {
    if bytes.starts_with(b"fLaC") {
        Sound::from_flac(bytes)
    } else {
        Sound::from_wav(bytes)
    }
}

/// How many files the critics measured, by the worst any of them made of each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Outcomes {
    pass: usize,
    report: usize,
    fail: usize,
}

impl Outcomes {
    fn add(&mut self, outcome: CriticOutcome) {
        match outcome {
            CriticOutcome::Pass => self.pass += 1,
            CriticOutcome::Report => self.report += 1,
            CriticOutcome::Fail => self.fail += 1,
        }
    }

    fn total(&self) -> usize {
        self.pass + self.report + self.fail
    }

    fn text(&self) -> String {
        format!(
            "{} pass, {} report, {} fail",
            self.pass, self.report, self.fail
        )
    }
}

/// One of a variant's files as the critics see it.
struct Measure<'a> {
    variant: u32,
    file: &'a str,
    sha256: &'a str,
    bytes: &'a [u8],
}

/// The critics that measure a file, each with its version, by the colour type its `generated`
/// event recorded: the pixel critics and the near-duplicate check for every image, and the halo,
/// geometry and cast critics for one with an alpha channel, since only that can be a cut-out.
pub(crate) fn critics_for(color: Option<&str>) -> Vec<(&'static str, u32)> {
    let mut critics = vec![(PIXEL, PIXEL_VERSION), (DUPLICATE, DUPLICATE_VERSION)];
    if matches!(color, Some("rgba" | "grey-alpha")) {
        critics.push((HALO, HALO_VERSION));
        critics.push((GEOMETRY, GEOMETRY_VERSION));
        critics.push((CAST, CAST_VERSION));
        critics.push((GROUND, GROUND_VERSION));
    }
    critics
}

/// The critics that measure the file a `generated` event recorded. A sound, whose event names
/// its `format`, has the level critic and no other; a picture has [`critics_for`] its colour
/// type.
pub(crate) fn critics_of(generated: &provenance::Event) -> Vec<(&'static str, u32)> {
    if generated.text("format").is_some() {
        vec![(LEVEL, LEVEL_VERSION)]
    } else {
        critics_for(generated.text("color"))
    }
}

/// `critics` with the colour critic added where the recipe names a colour target and the file
/// is a picture (`DECISIONS.md`, 2026-11-15, "Track G, M15's colour target: the details"). It is
/// kept out of [`critics_of`], which says which critics a file's verdict waits for: the colour
/// critic ranks and never fails, so a verdict doesn't wait for it.
fn with_colour(recipe: &Recipe, mut critics: Vec<(&'static str, u32)>) -> Vec<(&'static str, u32)> {
    let picture = !critics.iter().any(|(critic, _)| *critic == LEVEL);
    if picture && recipe.colour_target.is_some() {
        critics.push((COLOUR, COLOUR_VERSION));
    }
    critics
}

/// One of the game's kept masters, as the critics that compare against masters see it: the
/// cast critic (`DECISIONS.md`, 2026-11-11, "Track G, M15 the geometry critics": every kept
/// cut-out, whatever its class) and the near-duplicate check ("Track G, M15 the near-duplicate
/// check": every kept master).
struct CastMember {
    /// The master's file name, such as `deer-1.png`.
    name: String,
    /// The recipe it is a master of.
    recipe: String,
    sha256: String,
    path: PathBuf,
    /// Whether its PNG has an alpha channel, so that it may be a cut-out.
    alpha: bool,
    /// Whether it is a sound. No picture is compared with a sound.
    sound: bool,
    /// Its shape, read from the file the first time it is compared with anything. None if the
    /// file doesn't decode, or if nothing was cut out of it.
    shape: std::cell::OnceCell<Option<Shape>>,
    /// Its small grey picture for the near-duplicate check, made the first time it is wanted.
    /// None if the file doesn't decode.
    grey: std::cell::OnceCell<Option<Grey>>,
    /// Its average lightness, for the figure-ground rule where it is a place's backdrop. None
    /// if the file doesn't decode or nothing in it is visible.
    lightness: std::cell::OnceCell<Option<f64>>,
}

impl CastMember {
    fn shape(&self) -> Option<&Shape> {
        self.shape
            .get_or_init(|| {
                let bytes = std::fs::read(&self.path).ok()?;
                let image = Image::decode_png(&bytes).ok()?;
                let shape = Shape::from_rgba(image.rgba(), image.size()).ok()?;
                shape.is_cut_out().then_some(shape)
            })
            .as_ref()
    }

    fn lightness(&self) -> Option<f64> {
        *self.lightness.get_or_init(|| {
            let bytes = std::fs::read(&self.path).ok()?;
            let image = Image::decode_png(&bytes).ok()?;
            mean_lightness(image.rgba()).ok()?
        })
    }

    fn grey(&self) -> Option<&Grey> {
        self.grey
            .get_or_init(|| {
                let bytes = std::fs::read(&self.path).ok()?;
                let image = Image::decode_png(&bytes).ok()?;
                Grey::from_rgba(image.rgba(), image.size()).ok()
            })
            .as_ref()
    }
}

/// Every kept master, in the masters folder's order.
fn cast_of(art: &Art, loaded: &Loaded) -> Result<Vec<CastMember>, String> {
    let mut members = Vec::new();
    for (class, path) in class_files(&art.masters())? {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let Some((recipe, _)) = master_name(&name) else {
            continue;
        };
        if class.is_empty() {
            continue;
        }
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let sha256 = hex_digest(&bytes);
        let alpha = png_info(&bytes).is_ok_and(|info| matches!(info.color, "rgba" | "grey-alpha"));
        let sound = loaded.sound_keepers.contains(&sha256)
            && matches!(media_of(&name), Some((_, Media::Sound)));
        if sound || loaded.keepers.contains(&sha256) {
            members.push(CastMember {
                name: name.clone(),
                recipe: recipe.to_owned(),
                sha256,
                path,
                alpha,
                sound,
                shape: std::cell::OnceCell::new(),
                grey: std::cell::OnceCell::new(),
                lightness: std::cell::OnceCell::new(),
            });
        }
    }
    Ok(members)
}

/// A stamp of exactly which masters a measure was against: 16 hex digits.
fn stamp_of(members: &[&CastMember]) -> String {
    let mut hashes: Vec<&str> = members.iter().map(|m| m.sha256.as_str()).collect();
    hashes.sort_unstable();
    format!(
        "{:016x}",
        engine_core::xxh3::xxh3_64(hashes.join("\n").as_bytes())
    )
}

/// What one recipe's variants are compared with. The cast is every kept master with an alpha
/// channel that isn't that recipe's own. The kept are every kept master, for the near-duplicate
/// check. The grounds are the kept masters of the recipe that the asset's place names as its
/// backdrop, for the figure-ground rule; none for the backdrop's own recipe. Each has a stamp of
/// exactly who is in it, so a log says what a measure was against and a changed set is measured
/// again.
struct Cast<'a> {
    members: Vec<&'a CastMember>,
    hash: String,
    kept: Vec<&'a CastMember>,
    kept_hash: String,
    grounds: Vec<&'a CastMember>,
    ground_hash: String,
}

impl<'a> Cast<'a> {
    fn of(all: &'a [CastMember], recipe: &Recipe, bible: &Bible) -> Cast<'a> {
        let members: Vec<&CastMember> = all
            .iter()
            .filter(|m| m.alpha && !m.sound && m.recipe != recipe.id)
            .collect();
        let kept: Vec<&CastMember> = all.iter().filter(|m| !m.sound).collect();
        let backdrop = recipe
            .place
            .as_deref()
            .and_then(|place| bible.place(place))
            .and_then(|place| place.backdrop.as_deref())
            .filter(|backdrop| *backdrop != recipe.id);
        let grounds: Vec<&CastMember> = all
            .iter()
            .filter(|m| !m.sound && backdrop == Some(m.recipe.as_str()))
            .collect();
        Cast {
            hash: stamp_of(&members),
            members,
            kept_hash: stamp_of(&kept),
            kept,
            ground_hash: stamp_of(&grounds),
            grounds,
        }
    }
}

/// `asset-check`'s notes on the masters: each pair that is nearly the same picture, by the
/// near-duplicate check. They are notes, not problems: nothing is blocked (`DECISIONS.md`,
/// 2026-11-11, "Track G, M15 the near-duplicate check").
pub fn near_duplicates(art: &Art, loaded: &Loaded) -> Result<Vec<String>, String> {
    let masters = cast_of(art, loaded)?;
    let mut notes = Vec::new();
    for (place, one) in masters.iter().enumerate() {
        for two in &masters[place + 1..] {
            let score = one
                .grey()
                .zip(two.grey())
                .and_then(|(one, two)| ssim(one, two));
            if let Some(score) = score.filter(|score| *score >= NEAR_DUPLICATE) {
                notes.push(format!(
                    "`{}` and `{}` are nearly the same: similarity {score:.3}, at or above {NEAR_DUPLICATE:.3}, a starting line that is the builder's guess",
                    one.name, two.name
                ));
            }
        }
    }
    Ok(notes)
}

/// Where a recipe's log is written: a model recipe's in its variants folder (with a copy beside
/// its masters once it has some), a code recipe's beside where its masters would be, since a
/// code-drawn asset has no masters and its log ships with the game.
pub(crate) fn recipe_log_path(art: &Art, recipe: &Recipe) -> PathBuf {
    if recipe.code().is_some() {
        art.master_log(&recipe.class, &recipe.id)
    } else {
        art.log(&recipe.id)
    }
}

/// What stands between each code-drawn asset and shipping (`DECISIONS.md`, 2026-11-12, "Track G,
/// M15 checking code-drawn assets"): no log beside where its masters would be; no render of the
/// recipe as it is now (its function, parameters and seed); a latest such render that failed an
/// approved rule, or that was drawn from source with uncommitted changes; or a seed chosen on the
/// contact sheet that the recipe doesn't carry. `asset-check` prints each as a note and passes;
/// packaging for a store refuses them. One line each, starting with the recipe's id.
pub fn code_asset_findings(art: &Art, loaded: &Loaded) -> Vec<String> {
    let bible_hash = format!("{:016x}", loaded.bible.content_hash());
    let mut findings = Vec::new();
    for (_, recipe) in &loaded.recipes {
        let Some(code) = recipe.code() else {
            continue;
        };
        let id = &recipe.id;
        let path = art.master_log(&recipe.class, id);
        if !path.is_file() {
            findings.push(format!(
                "`{id}` is drawn in code and has no log yet: the game's test that draws it records its renders with `engine_testkit::asset::record_code_renders`"
            ));
            continue;
        }
        let log = match read_text(&path)
            .and_then(|text| Log::parse(&text).map_err(|e| format!("{}: {e}", path.display())))
        {
            Ok(log) => log,
            Err(problem) => {
                findings.push(format!("`{id}`: {problem}"));
                continue;
            }
        };
        if let Some(chosen) = log.chosen_seed().filter(|seed| *seed != recipe.seed) {
            findings.push(format!(
                "`{id}`: the seed chosen on the contact sheet is {chosen}, and the recipe carries seed {}",
                recipe.seed
            ));
        }
        let params = code.params_text();
        let seed = recipe.seed.to_string();
        let latest = log.events.iter().rev().find(|e| {
            e.kind == "generated"
                && e.text("function") == Some(code.function.as_str())
                && e.text("params") == Some(params.as_str())
                && e.text("seed") == Some(seed.as_str())
        });
        let Some(latest) = latest else {
            findings.push(format!(
                "`{id}` has no render of the recipe as it is now (`{}`, seed {}): run the game's test that draws it",
                code.function, recipe.seed
            ));
            continue;
        };
        let file = latest.text("file").unwrap_or_default();
        let critics = [
            (PIXEL, PIXEL_VERSION),
            (HALO, HALO_VERSION),
            (GEOMETRY, GEOMETRY_VERSION),
        ];
        match latest
            .text("sha256")
            .and_then(|sha| log.verdict(file, sha, &bible_hash, &critics))
        {
            None => findings.push(format!(
                "`{id}`'s latest render of the recipe as it is now ({file}) hasn't been measured under the bible as it is now: run the game's test that draws it"
            )),
            Some(verdict) if verdict.outcome == CriticOutcome::Fail => {
                let rules: Vec<&str> = verdict
                    .fails()
                    .into_iter()
                    .map(|line| {
                        let rule = line.strip_prefix("fail ").unwrap_or(line);
                        rule.split(':').next().unwrap_or(rule)
                    })
                    .collect();
                findings.push(format!(
                    "`{id}`'s latest render of the recipe as it is now ({file}) failed the critics: {}",
                    rules.join(", ")
                ));
            }
            Some(_) => {}
        }
        if latest.flag("uncommitted") == Some(true) {
            let commit = latest.text("commit").unwrap_or_default();
            let short = commit.get(..12).unwrap_or(commit);
            findings.push(format!(
                "`{id}`: {file} was drawn from source with uncommitted changes (commit {short}): commit them and run the game's test again before shipping"
            ));
        }
    }
    findings
}

/// `asset-ship-check`: the gate a game's packaging calls before its art ships. Everything
/// `asset-check` would fail on stops it, and so does everything `code_asset_findings` lists,
/// which `asset-check` only notes (`DECISIONS.md`, 2026-11-10, Q35; 2026-11-12, "Track G, M15
/// checking code-drawn assets"). When nothing stops it, the disclosure draft is written beside the
/// art, `disclosure.draft.md`, for the owner to edit and approve before release.
pub fn ship_check(art: &Art) -> Result<String, String> {
    let mut stops = check(art, None);
    if stops.is_empty() {
        let loaded = load(art).map_err(|problems| problems.join("\n"))?;
        stops.extend(code_asset_findings(art, &loaded));
    }
    if !stops.is_empty() {
        return Err(format!(
            "{}\n{} thing(s) stop this art from shipping.",
            stops.join("\n"),
            stops.len()
        ));
    }
    let loaded = load(art).map_err(|problems| problems.join("\n"))?;
    let masters = loaded.keepers.len() + loaded.sound_keepers.len();
    let coded = loaded
        .recipes
        .iter()
        .filter(|(_, r)| r.code().is_some())
        .count();
    disclosure(art, true)?;
    Ok(format!(
        "{}: ready to ship: {masters} master(s), {coded} code-drawn asset(s). The disclosure draft is {}: the owner edits and approves it before release.",
        art.root.display(),
        art.root.join("disclosure.draft.md").display()
    ))
}

/// `asset-disclosure`: the draft of the stores' AI disclosure, from the logs of the recipes whose
/// masters ship (`DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q37). It
/// is for the owner to edit and approve. With `write` it is also written to
/// `disclosure.draft.md` in the art folder.
pub fn disclosure(art: &Art, write: bool) -> Result<String, String> {
    let loaded = load(art).map_err(|problems| problems.join("\n"))?;
    let masters = cast_of(art, &loaded)?;
    let mut made: Vec<Made> = Vec::new();
    for (_, recipe) in &loaded.recipes {
        let Some(log) = recipe_log(art, recipe) else {
            continue;
        };
        let kept: Vec<&CastMember> = masters.iter().filter(|m| m.recipe == recipe.id).collect();
        // The model files behind the kept files, each once, in the order first recorded.
        let mut weights: Vec<String> = Vec::new();
        for master in &kept {
            let generated = log
                .events
                .iter()
                .find(|e| e.kind == "generated" && e.text("sha256") == Some(&master.sha256));
            for line in generated
                .and_then(|e| e.texts("weights"))
                .unwrap_or_default()
            {
                if !weights.iter().any(|seen| seen == line) {
                    weights.push(line.to_owned());
                }
            }
        }
        let count = |kind: &str| log.events.iter().filter(|e| e.kind == kind).count();
        made.push(Made {
            recipe: recipe.id.clone(),
            kind: log.disclosure.clone(),
            route: log.route.clone(),
            masters: kept.iter().map(|m| m.name.clone()).collect(),
            weights,
            generated: count("generated"),
            shown: count("shown"),
            kept: count("selected"),
            rejected: count("rejected"),
        });
    }
    let mut text = draft(loaded.bible.name(), today(), &made);
    if write {
        let path = art.root.join("disclosure.draft.md");
        std::fs::write(&path, &text).map_err(|e| format!("{}: {e}", path.display()))?;
        text.push_str(&format!("\nWritten to {}.", path.display()));
    }
    Ok(text)
}

/// One image as the calibration report sees it, read from its recipe's log: the measures the
/// critics recorded for the file under the bible as it is. None if the log has no `generated`
/// event for the file, or the pixel critics haven't measured it under this bible.
///
/// Shape measures count only for a cut-out: an image whose shape is the whole picture has
/// nothing to say about where a subject stands or how it fills its box.
fn sample_of(log: &Log, file: &str, name: &str, class: &str, bible_hash: &str) -> Option<Sample> {
    let generated = log
        .events
        .iter()
        .find(|e| e.kind == "generated" && e.text("file") == Some(file))?;
    let sha256 = generated.text("sha256")?;
    let latest = |critic: &str, version: u32| {
        log.events.iter().rev().find(|e| {
            e.kind == "critic"
                && e.text("file") == Some(file)
                && e.text("sha256") == Some(sha256)
                && e.text("critic") == Some(critic)
                && e.integer("version") == Some(i64::from(version))
                && e.text("bible_hash") == Some(bible_hash)
        })
    };
    let mut measures: Vec<(String, f64)> = Vec::new();
    let mut take = |event: &provenance::Event, keys: &[&str]| {
        for key in keys {
            if let Some(value) = event.number(key) {
                measures.push(((*key).to_owned(), value));
            }
        }
    };
    // A sound's sample is its level, as the level critic measured it.
    if generated.text("format").is_some() {
        take(latest(LEVEL, LEVEL_VERSION)?, &["loudness", "true_peak"]);
        return Some(Sample {
            name: name.to_owned(),
            class: class.to_owned(),
            size: None,
            measures,
        });
    }
    let pixel = latest(PIXEL, PIXEL_VERSION)?;
    take(
        pixel,
        &[
            "lightness_low",
            "lightness_high",
            "chroma_high",
            "pure_black",
            "pure_white",
        ],
    );
    let shape = latest(GEOMETRY, GEOMETRY_VERSION)
        .filter(|event| event.number("edge_touch").is_some_and(|touch| touch < 1.0));
    if let Some(shape) = shape {
        take(shape, &["fill", "feet_line"]);
        if let Some(cast) = latest(CAST, CAST_VERSION) {
            take(cast, &["overlap"]);
        }
        if let Some(ground) = latest(GROUND, GROUND_VERSION) {
            take(ground, &["difference"]);
        }
    }
    let side = |key: &str| generated.integer(key).and_then(|n| u32::try_from(n).ok());
    Some(Sample {
        name: name.to_owned(),
        class: class.to_owned(),
        size: side("width").zip(side("height")),
        measures,
    })
}

/// The images a calibration rests on, and the rejected ones it is compared with.
#[derive(Default)]
struct Gathered {
    kept: Vec<Sample>,
    rejected: Vec<Sample>,
    /// Kept images the critics haven't measured under this bible, by name.
    unmeasured: Vec<String>,
}

/// A recipe's working log, or the copy beside its masters where the variants folder isn't on
/// this machine. None if it has neither or it doesn't read.
fn recipe_log(art: &Art, recipe: &Recipe) -> Option<Log> {
    [
        art.log(&recipe.id),
        art.master_log(&recipe.class, &recipe.id),
    ]
    .into_iter()
    .find(|path| path.is_file())
    .and_then(|path| std::fs::read_to_string(path).ok())
    .and_then(|text| Log::parse(&text).ok())
}

/// The first file of each variant the owner marked with an event of `kind` in a log.
fn marked(log: &Log, kind: &str) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    for event in log.events.iter().filter(|e| e.kind == kind) {
        let Some(variant) = event.integer("variant").and_then(|n| u32::try_from(n).ok()) else {
            continue;
        };
        // The variant's first file is a picture unless the log recorded it as a sound.
        let file = ["flac", "wav"]
            .iter()
            .map(|ending| variant_file_as(variant, 0, ending))
            .find(|name| {
                log.events
                    .iter()
                    .any(|e| e.kind == "generated" && e.text("file") == Some(name))
            })
            .unwrap_or_else(|| variant_file(variant, 0));
        if !files.contains(&file) {
            files.push(file);
        }
    }
    files
}

fn gather(art: &Art, loaded: &Loaded, preview: Option<&str>) -> Result<Gathered, String> {
    let bible_hash = format!("{:016x}", loaded.bible.content_hash());
    let mut out = Gathered::default();
    let masters = cast_of(art, loaded)?;
    for (_, recipe) in &loaded.recipes {
        if preview.is_some_and(|text| !recipe.id.contains(text)) {
            continue;
        }
        let Some(log) = recipe_log(art, recipe) else {
            continue;
        };
        // What counts as approved: a preview takes every keep in the log, score-only ones
        // included, and every pick of the builder's where the owner handed the choice over
        // (`DECISIONS.md`, 2026-11-15, "M15: the builder may pick fills"); the real thing takes
        // only the files that are masters now.
        let kept: Vec<(String, String)> = match preview {
            Some(_) => marked(&log, "selected")
                .into_iter()
                .chain(marked(&log, "picked"))
                .map(|file| (format!("{}/{file}", recipe.id), file))
                .collect(),
            None => masters
                .iter()
                .filter(|master| master.recipe == recipe.id)
                .filter_map(|master| {
                    let file = log
                        .events
                        .iter()
                        .find(|e| {
                            e.kind == "generated" && e.text("sha256") == Some(&master.sha256)
                        })?
                        .text("file")?;
                    Some((master.name.clone(), file.to_owned()))
                })
                .collect(),
        };
        for (name, file) in kept {
            match sample_of(&log, &file, &name, &recipe.class, &bible_hash) {
                Some(sample) => out.kept.push(sample),
                None => out.unmeasured.push(name),
            }
        }
        for file in marked(&log, "rejected") {
            let name = format!("{}/{file}", recipe.id);
            out.rejected
                .extend(sample_of(&log, &file, &name, &recipe.class, &bible_hash));
        }
    }
    Ok(out)
}

/// One group's lines of the report: each proposal in words, how many images it rests on, and
/// how many of the group's rejected images fall outside it.
fn envelope_lines(title: &str, kept: &[&Sample], rejected: &[&Sample]) -> (String, Vec<Proposal>) {
    let proposals = envelope(kept);
    let mut text = format!(
        "\n{title} ({} images, {} rejected)\n",
        kept.len(),
        rejected.len()
    );
    for proposal in &proposals {
        let judged: Vec<bool> = rejected.iter().filter_map(|s| proposal.admits(s)).collect();
        let outside = judged.iter().filter(|inside| !**inside).count();
        text.push_str(&format!(
            "  {:<30} {:<40} from {}; {outside} of {} rejects fall outside it\n",
            proposal.field.path(),
            proposal.says(),
            proposal.from,
            judged.len()
        ));
    }
    if proposals.is_empty() {
        text.push_str("  nothing measured to set a rule from\n");
    }
    (text, proposals)
}

/// `asset-calibrate`: what each rule's number would be if it were set from the owner's kept
/// masters (`DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q29, and
/// 2026-11-11, "Track G, M15 the calibration report"). It shows the envelope for every class
/// together and for each class. With `write`, each class's numbers go into the bible as that
/// class's `proposed` rules; an approved rule is never changed, and nothing becomes approved.
///
/// `preview` runs it instead over every keep in the logs of the recipes whose id contains the
/// text, score-only keeps included, and writes nothing.
pub fn calibrate(art: &Art, write: bool, preview: Option<&str>) -> Result<String, String> {
    if write && preview.is_some() {
        return Err("a preview writes nothing: give --preview or --write, not both".into());
    }
    let loaded = load(art).map_err(|problems| problems.join("\n"))?;
    let gathered = gather(art, &loaded, preview)?;
    let mut report = match preview {
        Some(text) => format!(
            "PREVIEW of {}: {} keep(s) from recipes with `{text}` in their id. A preview proposes nothing and writes nothing.",
            art.root.display(),
            gathered.kept.len() + gathered.unmeasured.len()
        ),
        None => format!(
            "Calibration of {} from {} kept master(s).",
            art.root.display(),
            gathered.kept.len() + gathered.unmeasured.len()
        ),
    };
    report.push_str(&format!(
        "\nThe bible is `{}`, {:016x}.",
        loaded.bible.name(),
        loaded.bible.content_hash()
    ));
    if !gathered.unmeasured.is_empty() {
        let names: Vec<&str> = gathered
            .unmeasured
            .iter()
            .take(5)
            .map(String::as_str)
            .collect();
        let more = gathered.unmeasured.len().saturating_sub(names.len());
        report.push_str(&format!(
            "\n{} image(s) aren't measured under this bible and are left out: {}{}. To measure them, run `asset-critic`.",
            gathered.unmeasured.len(),
            names.join(", "),
            if more > 0 { format!(" and {more} more") } else { String::new() }
        ));
    }
    if gathered.kept.is_empty() {
        report.push_str(match preview {
            Some(_) => "\nNo measured keeps: nothing to show.",
            None => {
                "\nThere are no kept masters measured under this bible: nothing to calibrate from. `--preview [<text>]` runs the report over score-only keeps and writes nothing."
            }
        });
        if preview.is_none() && gathered.unmeasured.is_empty() {
            report.push_str(" (The folder has no kept masters yet.)");
        }
        return Ok(report);
    }

    let all_kept: Vec<&Sample> = gathered.kept.iter().collect();
    let all_rejected: Vec<&Sample> = gathered.rejected.iter().collect();
    report.push_str(&envelope_lines("Every class", &all_kept, &all_rejected).0);
    let mut classes: Vec<&str> = gathered.kept.iter().map(|s| s.class.as_str()).collect();
    classes.sort_unstable();
    classes.dedup();
    let mut per_class: Vec<(&str, Vec<Proposal>)> = Vec::new();
    for class in classes {
        let kept: Vec<&Sample> = all_kept
            .iter()
            .copied()
            .filter(|s| s.class == class)
            .collect();
        let rejected: Vec<&Sample> = all_rejected
            .iter()
            .copied()
            .filter(|s| s.class == class)
            .collect();
        let (text, proposals) = envelope_lines(&format!("Class `{class}`"), &kept, &rejected);
        report.push_str(&text);
        per_class.push((class, proposals));
    }
    report.push_str(
        "\nNot set from images: `palette.near` and `palette.share_within` (they need palette colours), `characters.thumbnail_height` (the owner's to choose) and `line_shape.line_weight` (code-drawn art only).",
    );
    if preview.is_some() {
        return Ok(report);
    }
    if !write {
        report.push_str(
            "\nNothing was written. Run again with --write to put each class's numbers into the bible as that class's proposed rules.",
        );
        return Ok(report);
    }

    let path = art.bible();
    let mut text = read_text(&path)?;
    let date = today();
    let mut notes: Vec<String> = Vec::new();
    for (class, proposals) in &per_class {
        let rules: Vec<(engine_agent::bible::Field, String)> = proposals
            .iter()
            .map(|proposal| {
                let why = format!(
                    "The envelope of {} kept master(s) of class `{class}`, {date} (asset-calibrate).",
                    proposal.from
                );
                (proposal.field, proposal.line(&why))
            })
            .collect();
        let (next, said) = write_class_rules(&text, class, &rules)?;
        report.push_str(&format!(
            "\nWritten to {}: {} rule(s) for class `{class}`, as proposed.",
            path.display(),
            rules.len() - said.len()
        ));
        notes.extend(said);
        text = next;
    }
    std::fs::write(&path, &text).map_err(|e| format!("{}: {e}", path.display()))?;
    for note in &notes {
        report.push_str(&format!("\nNote: {note}."));
    }
    report.push_str(
        "\nNothing is approved by this: each rule is yours to approve or change. The bible has changed, so run `asset-critic` to measure the variants against it.",
    );
    Ok(report)
}

/// Measures one file with each of `critics`: a `critic` event apiece for its log, and the
/// worst of what they made of it. The pixel critics check it against the rules that apply to
/// its recipe (its place, its class and its own overrides). The halo critic has no rule yet: it
/// records its measures and passes, and where nothing was cut out it records only that it
/// looked. The geometry critic checks the shape rules, and the cast critic compares the shape
/// with `cast` and says which cast that was.
fn measure(
    bible: &Bible,
    recipe: &Recipe,
    file: &Measure<'_>,
    critics: &[(&'static str, u32)],
    cast: &Cast<'_>,
    date: Date,
) -> Result<(Vec<String>, CriticOutcome), String> {
    let bible_hash = format!("{:016x}", bible.content_hash());
    let target = Target {
        place: recipe.place.as_deref(),
        class: Some(&recipe.class),
        asset: Some(&recipe.id),
    };
    // A sound has one critic, which checks its level against the bible's sound rules.
    if critics.iter().any(|(critic, _)| *critic == LEVEL) {
        let reading = level_report(bible, &target, &sound_of(file.bytes)?)?;
        let events = critics
            .iter()
            .filter(|(critic, _)| *critic == LEVEL)
            .map(|&(critic, version)| {
                CriticEvent {
                    date,
                    variant: file.variant,
                    file: file.file,
                    sha256: file.sha256,
                    critic,
                    version,
                    bible_hash: &bible_hash,
                    outcome: reading.outcome(),
                    measures: &reading.measures(),
                    texts: &[],
                    findings: &reading.finding_lines(),
                }
                .event()
            })
            .collect();
        return Ok((events, reading.outcome()));
    }
    let image = Image::decode_png(file.bytes)?;
    let mut events = Vec::new();
    let mut worst = CriticOutcome::Pass;
    for &(critic, version) in critics {
        let mut texts: Vec<(&str, String)> = Vec::new();
        let (outcome, measures, findings) = if critic == HALO {
            let measures = halo_stats(image.rgba(), image.size())?
                .map(|halo| halo.measures())
                .unwrap_or_default();
            (CriticOutcome::Pass, measures, Vec::new())
        } else if critic == COLOUR {
            // Rank only: it passes, with no findings, and says which target it measured.
            let Some(target) = &recipe.colour_target else {
                return Err(format!("`{}` names no colour target", recipe.id));
            };
            texts.push(("target_stamp", colour_stamp(target)));
            let measures = colour_reading(target, image.rgba())?
                .map(|reading| reading.measures())
                .unwrap_or_default();
            (CriticOutcome::Pass, measures, Vec::new())
        } else if critic == GEOMETRY {
            let reading = geometry_report(bible, &target, image.rgba(), image.size())?;
            (
                reading.outcome(),
                reading.measures(),
                reading.finding_lines(),
            )
        } else if critic == DUPLICATE {
            let picture = Grey::from_rgba(image.rgba(), image.size())?;
            // A variant that became a master is that master: it isn't compared with itself.
            let masters: Vec<(&str, &Grey)> = cast
                .kept
                .iter()
                .filter(|master| master.sha256 != file.sha256)
                .filter_map(|master| Some((master.name.as_str(), master.grey()?)))
                .collect();
            let reading = duplicate_report(&picture, &masters);
            texts.push(("masters_hash", cast.kept_hash.clone()));
            if let Some((name, _)) = &reading.nearest {
                texts.push(("nearest", name.clone()));
            }
            (
                reading.outcome(),
                reading.measures(),
                reading.finding_lines(),
            )
        } else if critic == GROUND {
            let grounds: Vec<(&str, f64)> = cast
                .grounds
                .iter()
                .filter_map(|master| Some((master.name.as_str(), master.lightness()?)))
                .collect();
            let reading = ground_report(bible, &target, image.rgba(), &grounds)?;
            texts.push(("backdrop_hash", cast.ground_hash.clone()));
            if let Some((name, _, _)) = &reading.nearest {
                texts.push(("backdrop", name.clone()));
            }
            (
                reading.outcome(),
                reading.measures(),
                reading.finding_lines(),
            )
        } else if critic == CAST {
            let shape = Shape::from_rgba(image.rgba(), image.size())?;
            let others: Vec<(&str, &Shape)> = cast
                .members
                .iter()
                .filter_map(|member| Some((member.name.as_str(), member.shape()?)))
                .collect();
            let reading = cast_report(bible, &target, &shape, &others)?;
            texts.push(("cast_hash", cast.hash.clone()));
            if let Some((name, _)) = &reading.nearest {
                texts.push(("nearest", name.clone()));
            }
            (
                reading.outcome(),
                reading.measures(),
                reading.finding_lines(),
            )
        } else {
            let reading = pixel_report(bible, &target, image.rgba())?;
            (
                reading.outcome(),
                reading.measures(),
                reading.finding_lines(),
            )
        };
        let texts: Vec<(&str, &str)> = texts
            .iter()
            .map(|(key, value)| (*key, value.as_str()))
            .collect();
        events.push(
            CriticEvent {
                date,
                variant: file.variant,
                file: file.file,
                sha256: file.sha256,
                critic,
                version,
                bible_hash: &bible_hash,
                outcome,
                measures: &measures,
                texts: &texts,
                findings: &findings,
            }
            .event(),
        );
        worst = match (worst, outcome) {
            (CriticOutcome::Fail, _) | (_, CriticOutcome::Fail) => CriticOutcome::Fail,
            (CriticOutcome::Report, _) | (_, CriticOutcome::Report) => CriticOutcome::Report,
            _ => CriticOutcome::Pass,
        };
    }
    Ok((events, worst))
}

/// `asset-critic`: measures every variant file that a run recorded and that a critic hasn't
/// yet measured under the bible as it is now, and adds that critic's event to its recipe's log. `only` keeps it to one recipe. Nothing already in a log is changed, so a file
/// measured again after the rules change has both results, each with its bible's hash.
///
/// A file is measured only if the log has its `generated` event and it still hashes to what
/// that event recorded. Whatever can be measured is, and written, before the problems with the
/// rest are returned.
pub fn critic(art: &Art, only: Option<&str>) -> Result<String, String> {
    let loaded = load(art).map_err(|problems| problems.join("\n"))?;
    if let Some(id) = only
        && !loaded.recipes.iter().any(|(_, r)| r.id == id)
    {
        return Err(format!(
            "no recipe has the id `{id}` under {}",
            art.recipes().display()
        ));
    }
    let bible_hash = format!("{:016x}", loaded.bible.content_hash());
    let date = today();
    let all_cast = cast_of(art, &loaded)?;
    let mut lines: Vec<String> = Vec::new();
    let mut problems: Vec<String> = Vec::new();
    for (_, recipe) in &loaded.recipes {
        let id = recipe.id.as_str();
        if only.is_some_and(|only| only != id) {
            continue;
        }
        let cast = Cast::of(&all_cast, recipe, &loaded.bible);
        let target_stamp = recipe.colour_target.as_ref().map(colour_stamp);
        let folder = art.variants(id);
        let mut files: Vec<(u32, String)> = std::fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                variant_media(&name).map(|(number, _)| (number, name))
            })
            .collect();
        files.sort();
        if files.is_empty() {
            continue;
        }
        let log_path = recipe_log_path(art, recipe);
        if !log_path.is_file() {
            problems.push(format!(
                "{}: the variants here have no provenance log, so nothing says what made them",
                log_path.display()
            ));
            continue;
        }
        let read = read_text(&log_path).and_then(|text| {
            Log::parse(&text)
                .map(|log| (text, log))
                .map_err(|e| format!("{}: {e}", log_path.display()))
        });
        let (mut text, log) = match read {
            Ok(read) => read,
            Err(problem) => {
                problems.push(problem);
                continue;
            }
        };
        let mut outcomes = Outcomes::default();
        let mut already = 0;
        for (variant, name) in &files {
            let path = folder.join(name);
            let mut fault =
                |problem: String| problems.push(format!("{}: {problem}", path.display()));
            let bytes = match std::fs::read(&path) {
                Ok(bytes) => bytes,
                Err(e) => {
                    fault(e.to_string());
                    continue;
                }
            };
            let hash = hex_digest(&bytes);
            let generated = log.events.iter().find(|e| {
                e.kind == "generated"
                    && e.integer("variant") == Some(i64::from(*variant))
                    && e.text("file") == Some(name)
            });
            let Some(generated) = generated else {
                fault("the log has no `generated` event for this file".into());
                continue;
            };
            if generated.text("sha256") != Some(&hash) {
                fault(format!(
                    "this isn't the file its log says was generated (the log has {}, the file is {hash})",
                    generated.text("sha256").unwrap_or("no hash")
                ));
                continue;
            }
            let measured = |critic: &str, version: u32| {
                log.events.iter().any(|e| {
                    e.kind == "critic"
                        && e.text("file") == Some(name)
                        && e.text("sha256") == Some(&hash)
                        && e.text("critic") == Some(critic)
                        && e.integer("version") == Some(i64::from(version))
                        && e.text("bible_hash") == Some(&bible_hash)
                        // The cast critic's measure is against a cast: a changed one is new.
                        && (critic != CAST || e.text("cast_hash") == Some(&cast.hash))
                        && (critic != DUPLICATE
                            || e.text("masters_hash") == Some(&cast.kept_hash))
                        && (critic != GROUND
                            || e.text("backdrop_hash") == Some(&cast.ground_hash))
                        // A colour measure is against a target: a changed one is new.
                        && (critic != COLOUR
                            || e.text("target_stamp") == target_stamp.as_deref())
                })
            };
            let needed: Vec<(&'static str, u32)> = with_colour(recipe, critics_of(generated))
                .into_iter()
                .filter(|(critic, version)| !measured(critic, *version))
                .collect();
            if needed.is_empty() {
                already += 1;
                continue;
            }
            let file = Measure {
                variant: *variant,
                file: name,
                sha256: &hash,
                bytes: &bytes,
            };
            match measure(&loaded.bible, recipe, &file, &needed, &cast, date) {
                Ok((events, outcome)) => {
                    for event in &events {
                        text = provenance::append(&text, event);
                    }
                    outcomes.add(outcome);
                }
                Err(problem) => fault(problem),
            }
        }
        if outcomes.total() > 0
            && let Err(e) = std::fs::write(&log_path, &text)
        {
            problems.push(format!("{}: {e}", log_path.display()));
            continue;
        }
        lines.push(if outcomes.total() > 0 {
            format!(
                "`{id}`: {} measured ({}), {already} already measured",
                outcomes.total(),
                outcomes.text()
            )
        } else {
            format!("`{id}`: 0 measured, {already} already measured")
        });
    }
    if problems.is_empty() {
        return Ok(if lines.is_empty() {
            format!("{}: no variants to measure.", art.root.display())
        } else {
            lines.join("\n")
        });
    }
    let count = problems.len();
    lines.extend(problems);
    Err(format!(
        "{}\n{count} problem(s) in {}",
        lines.join("\n"),
        art.root.display()
    ))
}

/// What a saved variant's file is: a picture's header or a sound's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SavedInfo {
    Picture(PngInfo),
    Sound(SoundInfo),
}

/// A variant's file as saved: its name in the variants folder, its bytes, and what they are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub file: String,
    pub sha256: String,
    pub info: SavedInfo,
    pub variant: u32,
}

/// The name a variant's picture is saved under: `v000.png`, or `v000-1.png` and up for a job
/// that made more than one file.
pub fn variant_file(variant: u32, nth: usize) -> String {
    variant_file_as(variant, nth, "png")
}

/// The name a variant's file is saved under, ending as its kind does: `v000.flac` for a sound
/// ComfyUI saved.
pub fn variant_file_as(variant: u32, nth: usize, ending: &str) -> String {
    if nth == 0 {
        format!("v{variant:03}.{ending}")
    } else {
        format!("v{variant:03}-{nth}.{ending}")
    }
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

/// The number a variant's file name carries, and whether the file is a picture or a sound:
/// `v012.flac` and `v012-1.flac` are both sounds of variant 12. None for any other file.
pub(crate) fn variant_media(name: &str) -> Option<(u32, Media)> {
    let (stem, media) = media_of(name)?;
    let rest = stem.strip_prefix('v')?;
    let number = variant_stem_number(rest)?;
    Some((number, media))
}

fn variant_stem_number(rest: &str) -> Option<u32> {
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
        if let Some((number, _)) = variant_media(&entry.file_name().to_string_lossy()) {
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

/// Days since 1970-01-01 as a calendar date: [`Date::from_unix_days`], which moved to
/// engine-agent on 2026-11-12. The tests below check it against dates worked by hand.
#[cfg(test)]
pub fn civil_date(days: u64) -> Date {
    Date::from_unix_days(days)
}

/// Today's date in UTC, from the system clock.
pub fn today() -> Date {
    Date::today()
}

/// `asset-run`: runs one model recipe and saves its variants in `variants/<id>/`, each file
/// byte for byte as ComfyUI gave it, and a `generated` event for each in the asset's provenance
/// log there. Returns a line or two saying what was made.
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
    let used_weights = loaded
        .weights
        .for_workflow(&workflow)
        .map_err(|problems| problems.join("\n"))?;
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

    // An audio.cpp template runs on audio.cpp (3d part D's voices); everything else on ComfyUI.
    let (run, stopped_comfy) = if crate::audiocpp_runner::uses_audiocpp(&workflow) {
        let target = options.log.parent().unwrap_or(Path::new("target"));
        let repo = target.parent().unwrap_or(Path::new("."));
        let env = std::env::var(crate::audiocpp_runner::ROOT_VAR).ok();
        let root = crate::audiocpp_runner::root(repo, env.as_deref());
        let mut runner =
            crate::audiocpp_runner::AudioCppRunner::new(&root, &target.join("audiocpp"))?;
        let run = run_recipe(&mut runner, &plan).map_err(|problems| problems.join("\n"))?;
        (run, false)
    } else {
        let client = Client::new(&options.comfy)?;
        let server = Server::ensure(
            &client,
            options.comfy_root.as_deref(),
            &options.log,
            START_WAIT,
        )?;
        let mut runner = ComfyRunner::new(client);
        let run = run_recipe(&mut runner, &plan).map_err(|problems| problems.join("\n"))?;
        let stopped = server.started_here();
        drop(server);
        (run, stopped)
    };

    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let mut saved = Vec::new();
    let mut refused = Vec::new();
    for variant in &run.variants {
        for (nth, output) in variant.outputs.iter().enumerate() {
            // An audio recipe's files are sounds and an image recipe's are pictures: a file of
            // the other kind isn't saved.
            let (file, info) = match recipe.kind {
                Kind::Image => (
                    variant_file(variant.number, nth),
                    png_info(&output.bytes).map(SavedInfo::Picture),
                ),
                Kind::Audio => {
                    let info = sound_info(&output.bytes);
                    let ending = info.as_ref().map_or("flac", |info| info.format);
                    (
                        variant_file_as(variant.number, nth, ending),
                        info.map(SavedInfo::Sound),
                    )
                }
            };
            match info {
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
    // The log: started on the recipe's first run, and only ever added to after that. On a
    // machine that has the masters but not the variants (a fresh clone), it carries on from the
    // copy beside the masters, so that copy stays the start of this one.
    let log_path = art.log(id);
    let master_log = art.master_log(&recipe.class, id);
    let mut log = if log_path.is_file() {
        read_text(&log_path)?
    } else if master_log.is_file() {
        read_text(&master_log)?
    } else {
        provenance::header(recipe, &loaded.bible)
    };
    let date = today();
    let model = recipe.model();
    for file in &saved {
        let Some(variant) = run.variants.iter().find(|v| v.number == file.variant) else {
            continue;
        };
        let event = match file.info {
            SavedInfo::Picture(info) => Generated {
                date,
                variant: file.variant,
                file: &file.file,
                sha256: &file.sha256,
                seed: variant.seed,
                gpu_seconds: variant.gpu_seconds,
                runner: &run.runner,
                workflow_sha256: &workflow_sha256,
                prompt: model.map_or("", |m| m.prompt.as_str()),
                negative: model.and_then(|m| m.negative.as_deref()),
                reference: model.and_then(|m| m.reference.as_deref()),
                weights: &used_weights,
                width: info.width,
                height: info.height,
                bits: info.bits,
                color: info.color,
            }
            .event(),
            SavedInfo::Sound(info) => GeneratedSound {
                date,
                variant: file.variant,
                file: &file.file,
                sha256: &file.sha256,
                seed: variant.seed,
                gpu_seconds: variant.gpu_seconds,
                runner: &run.runner,
                workflow_sha256: &workflow_sha256,
                prompt: model.map_or("", |m| m.prompt.as_str()),
                negative: model.and_then(|m| m.negative.as_deref()),
                weights: &used_weights,
                format: info.format,
                rate: info.rate,
                channels: info.channels,
                bits: info.bits,
                frames: info.frames,
            }
            .event(),
        };
        log = provenance::append(&log, &event);
    }
    // Each saved file is measured by the critics, after the run's own events. A file that
    // can't be measured is still saved and recorded; the summary says so.
    let mut outcomes = Outcomes::default();
    let mut unmeasured = Vec::new();
    // If the kept cut-outs can't be read, the files are still measured, against nobody.
    let all_cast = cast_of(art, &loaded).unwrap_or_else(|problem| {
        unmeasured.push(format!("the cast: {problem}"));
        Vec::new()
    });
    let cast = Cast::of(&all_cast, recipe, &loaded.bible);
    for file in &saved {
        let bytes = run
            .variants
            .iter()
            .filter(|v| v.number == file.variant)
            .flat_map(|v| v.outputs.iter().enumerate())
            .find(|(_, output)| hex_digest(&output.bytes) == file.sha256)
            .map(|(_, output)| &output.bytes[..]);
        let Some(bytes) = bytes else {
            continue;
        };
        let measured = Measure {
            variant: file.variant,
            file: &file.file,
            sha256: &file.sha256,
            bytes,
        };
        let critics = match file.info {
            SavedInfo::Picture(info) => with_colour(recipe, critics_for(Some(info.color))),
            SavedInfo::Sound(_) => vec![(LEVEL, LEVEL_VERSION)],
        };
        match measure(&loaded.bible, recipe, &measured, &critics, &cast, date) {
            Ok((events, outcome)) => {
                for event in &events {
                    log = provenance::append(&log, event);
                }
                outcomes.add(outcome);
            }
            Err(problem) => unmeasured.push(format!("{}: {problem}", file.file)),
        }
    }
    if !saved.is_empty() {
        std::fs::write(&log_path, &log).map_err(|e| format!("{}: {e}", log_path.display()))?;
    }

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
    if outcomes.total() > 0 {
        summary.push_str(&format!(
            "\nCritics: {} file(s) measured ({}).",
            outcomes.total(),
            outcomes.text()
        ));
    }
    for problem in &unmeasured {
        summary.push_str(&format!("\nNot measured: {problem}"));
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
    /// `asset-disclosure <art> [--write]`
    Disclosure { art: PathBuf, write: bool },
    /// `asset-calibrate <art> [--write] [--preview [<text>]]`
    Calibrate {
        art: PathBuf,
        write: bool,
        /// The text a recipe's id must contain for its keeps to be previewed; empty for all.
        preview: Option<String>,
    },
    /// `asset-run <art> <recipe id> [--comfy <url>] [--comfy-root <folder>] [--exemplars <folder>]`
    Run {
        art: PathBuf,
        id: String,
        comfy: Option<String>,
        comfy_root: Option<PathBuf>,
        exemplars: Option<PathBuf>,
    },
    /// `asset-sheet <art> [--port <n>] [--no-open]`
    Sheet { art: PathBuf, port: u16, open: bool },
    /// `asset-critic <art> [<recipe id>]`
    Critic { art: PathBuf, id: Option<String> },
    /// `asset-ship-check <art>`
    ShipCheck { art: PathBuf },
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

    /// Reads what follows `asset-ship-check` on the command line.
    pub fn parse_ship_check(args: &[String]) -> Result<Command, String> {
        match args {
            [art] => Ok(Command::ShipCheck { art: art.into() }),
            _ => Err("asset-ship-check takes the art folder".into()),
        }
    }

    /// Reads what follows `asset-disclosure` on the command line.
    pub fn parse_disclosure(args: &[String]) -> Result<Command, String> {
        match args {
            [art] => Ok(Command::Disclosure {
                art: art.into(),
                write: false,
            }),
            [art, flag] if flag == "--write" => Ok(Command::Disclosure {
                art: art.into(),
                write: true,
            }),
            _ => Err(
                "asset-disclosure takes the art folder, and --write to save the draft in it".into(),
            ),
        }
    }

    /// Reads what follows `asset-calibrate` on the command line.
    pub fn parse_calibrate(args: &[String]) -> Result<Command, String> {
        const USE: &str = "asset-calibrate takes the art folder, then --write, or --preview and a text that the recipes' ids must contain";
        let [art, rest @ ..] = args else {
            return Err(USE.into());
        };
        let (mut write, mut preview) = (false, None);
        let mut rest = rest.iter().peekable();
        while let Some(arg) = rest.next() {
            match arg.as_str() {
                "--write" if !write => write = true,
                "--preview" if preview.is_none() => {
                    preview = Some(
                        rest.next_if(|next| !next.starts_with("--"))
                            .cloned()
                            .unwrap_or_default(),
                    );
                }
                _ => return Err(USE.into()),
            }
        }
        if write && preview.is_some() {
            return Err("a preview writes nothing: give --preview or --write, not both".into());
        }
        Ok(Command::Calibrate {
            art: art.into(),
            write,
            preview,
        })
    }

    /// Reads what follows `asset-critic` on the command line.
    pub fn parse_critic(args: &[String]) -> Result<Command, String> {
        match args {
            [art] => Ok(Command::Critic {
                art: art.into(),
                id: None,
            }),
            [art, id] => Ok(Command::Critic {
                art: art.into(),
                id: Some(id.clone()),
            }),
            _ => Err(
                "asset-critic takes the art folder, and a recipe's id to measure only that one"
                    .into(),
            ),
        }
    }

    /// Reads what follows `asset-sheet` on the command line.
    pub fn parse_sheet(args: &[String]) -> Result<Command, String> {
        let [art, rest @ ..] = args else {
            return Err("asset-sheet takes the art folder".into());
        };
        // `--no-open` takes no value, so it is picked out before the pairs are read.
        let pairs: Vec<String> = rest.iter().filter(|a| *a != "--no-open").cloned().collect();
        if rest.len() - pairs.len() > 1 {
            return Err("--no-open is given twice".into());
        }
        let found = flags(&pairs, &["--port"])?;
        let port = match flag(&found, "--port") {
            None => crate::sheet::DEFAULT_PORT,
            Some(text) => text
                .parse::<u16>()
                .ok()
                .filter(|port| *port > 0)
                .ok_or_else(|| format!("--port takes a number from 1 to 65535, not `{text}`"))?,
        };
        Ok(Command::Sheet {
            art: art.into(),
            port,
            open: pairs.len() == rest.len(),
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
                let loaded = load(&art).map_err(|problems| problems.join("\n"))?;
                let mut said = format!(
                    "{}: {} recipe(s), no problems. Nothing was sent anywhere.",
                    art.root.display(),
                    loaded.recipes.len()
                );
                for (_, recipe) in &loaded.recipes {
                    for subject in recipe.subject_rules(&loaded.bible) {
                        said.push_str(&format!(
                            "\nNote: `{}` falls under `{}` ({}): its tiles are to be reviewed against: {}",
                            recipe.id, subject.rule, subject.why, subject.source
                        ));
                    }
                }
                for note in near_duplicates(&art, &loaded)? {
                    said.push_str(&format!("\nNote: {note}"));
                }
                for note in code_asset_findings(&art, &loaded) {
                    said.push_str(&format!("\nNote: {note}"));
                }
                Ok(said)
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
            Command::Sheet { art, port, open } => crate::sheet::serve(
                art,
                &crate::sheet::Options {
                    port: *port,
                    open: *open,
                    idle: crate::sheet::DEFAULT_IDLE,
                },
            ),
            Command::Critic { art, id } => {
                let art = Art::new(art);
                let said = critic(&art, id.as_deref())?;
                // The style critic, where ComfyUI's folder is known and the bible has exemplars.
                let loaded = load(&art).map_err(|problems| {
                    problems.join(
                        "
",
                    )
                })?;
                if loaded.bible.exemplars().is_empty() {
                    return Ok(said);
                }
                let style = match comfy_root_env.filter(|v| !v.is_empty()) {
                    None => format!(
                        "Style: not measured: set {COMFY_ROOT_VAR} to ComfyUI's portable folder to run the style critic."
                    ),
                    Some(root) => match crate::style::StyleRuntime::find(
                        Path::new(root),
                        repo,
                        &loaded.weights,
                    ) {
                        Ok(runtime) => {
                            crate::style::measure_style(&art, &runtime, id.as_deref(), today())?
                        }
                        Err(why) => format!("Style: not measured: {why}"),
                    },
                };
                Ok(format!(
                    "{said}
{style}"
                ))
            }
            Command::Disclosure { art, write } => disclosure(&Art::new(art), *write),
            Command::ShipCheck { art } => ship_check(&Art::new(art)),
            Command::Calibrate {
                art,
                write,
                preview,
            } => calibrate(&Art::new(art), *write, preview.as_deref()),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::comfy_runner::tests::{ID, PROMPT_OK, SYSTEM_STATS, VIEW_PNG, stand_in};

    const MINIMAL: &str = include_str!("../../engine/agent/tests/fixtures/minimal.toml");
    pub(crate) const BOTTLE: &str =
        include_str!("../../engine/agent/tests/fixtures/recipes/test-bottle.recipe.toml");
    const LAMP: &str =
        include_str!("../../engine/agent/tests/fixtures/recipes/test-lamp.recipe.toml");
    const WORKFLOW: &[u8] =
        include_bytes!("../../engine/agent/tests/fixtures/recipes/templates/sprite.api.json");
    const PIPELINE: &str = include_str!("../../engine/agent/tests/fixtures/recipes/pipeline.toml");
    const HISTORY_DONE: &str =
        include_str!("../../engine/agent/tests/fixtures/comfy/history.done.json");
    /// The one model file the test workflow names, with a test hash and licence.
    const WEIGHTS: &str = "format = 1\n\n[[weights]]\nfile = \"checkpoints/placeholder.safetensors\"\nsha256 = \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"\nlicence = \"A Test Licence\"\nlicence_read = \"2026-11-10\"\nsource = \"https://example.com/placeholder\"\n";

    /// A fresh art folder in the temp folder, laid out as decided, holding the engine's test
    /// bible, settings, two recipes and their workflow template.
    pub(crate) fn art(name: &str) -> Art {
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
        put("templates/weights.toml", WEIGHTS.as_bytes());
        put("recipes/prop/test-bottle.recipe.toml", BOTTLE.as_bytes());
        put("recipes/prop/test-lamp.recipe.toml", LAMP.as_bytes());
        Art::new(root)
    }

    pub(crate) fn put(art: &Art, path: &str, bytes: &[u8]) {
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

    /// A `generated` event as a run writes it for `bytes` saved as `variant`'s first file.
    fn generated(variant: u32, bytes: &[u8]) -> String {
        Generated {
            date: civil_date(20_401),
            variant,
            file: &variant_file(variant, 0),
            sha256: &hex_digest(bytes),
            seed: 7,
            gpu_seconds: 1.0,
            runner: "a test",
            workflow_sha256: &hex_digest(WORKFLOW),
            prompt: "a bottle",
            negative: None,
            reference: None,
            weights: &[],
            width: png_info(bytes).map_or(1, |info| info.width),
            height: png_info(bytes).map_or(1, |info| info.height),
            bits: 8,
            color: png_info(bytes).map_or("rgb", |info| info.color),
        }
        .event()
    }

    /// A log as the contact sheet leaves it beside the masters: `bytes` generated as variant 0
    /// of `recipe`, then kept by the owner as `master`.
    pub(crate) fn kept_log(recipe: &str, bytes: &[u8], master: &str) -> String {
        let recipe = Recipe::parse(recipe).unwrap();
        let generated = generated(0, bytes);
        let log = provenance::append(
            &provenance::header(&recipe, &Bible::parse(MINIMAL).unwrap()),
            &generated,
        );
        provenance::append(
            &log,
            &format!(
                "[[event]]\nkind = \"selected\"\nactor = \"owner\"\ndate = \"2025-11-09\"\nvariant = 0\nsheet = \"jars\"\nmaster = \"{master}\"\n"
            ),
        )
    }

    #[test]
    fn a_master_is_a_kept_asset() {
        let art = art("keepers");
        put(&art, "masters/prop/test-bottle-1.png", VIEW_PNG);
        put(
            &art,
            "masters/prop/test-bottle.prov.toml",
            kept_log(BOTTLE, VIEW_PNG, "test-bottle-1.png").as_bytes(),
        );
        assert_eq!(load(&art).unwrap().keepers, [hex_digest(VIEW_PNG)]);
        assert_eq!(check(&art, None), [] as [String; 0]);
    }

    #[test]
    fn a_file_put_among_the_masters_by_hand_stops_every_command() {
        let art = art("by-hand");
        // A kept master, and beside it: a second image the log has no keep for, an image under
        // a name the sheet never gives, one with no log, and one outside any class's folder.
        put(&art, "masters/prop/test-bottle-1.png", VIEW_PNG);
        put(
            &art,
            "masters/prop/test-bottle.prov.toml",
            kept_log(BOTTLE, VIEW_PNG, "test-bottle-1.png").as_bytes(),
        );
        put(&art, "masters/prop/test-bottle-2.png", VIEW_PNG);
        put(&art, "masters/prop/test-jar.PNG", VIEW_PNG);
        put(&art, "masters/prop/test-lamp-1.png", VIEW_PNG);
        put(&art, "masters/loose-1.png", VIEW_PNG);
        // What isn't an image is left alone, as before.
        put(&art, "masters/prop/notes.txt", b"notes");

        let problems = load(&art).unwrap_err();
        let has = |part: &str| problems.iter().any(|p| p.contains(part));
        assert!(
            has(
                "test-bottle-2.png: no keep of the owner's or pick in test-bottle.prov.toml names this file; only a keep on the contact sheet or `asset-pick` makes a master"
            ),
            "{problems:#?}"
        );
        assert!(has(
            "test-jar.PNG: a master is `masters/<class>/<id>-<number>.png`, the name the contact sheet gives a keep; this file isn't one"
        ));
        assert!(has(
            "test-lamp-1.png: there is no test-lamp.prov.toml beside it; only a keep on the contact sheet makes a master"
        ));
        assert!(has(
            "loose-1.png: a master is `masters/<class>/<id>-<number>.png`, the name the contact sheet gives a keep; this file isn't one"
        ));
        assert_eq!(problems.len(), 4, "{problems:#?}");
        assert_eq!(check(&art, None), problems, "asset-check reports the same");
        // A run stops before ComfyUI is asked anything: nothing listens at this address.
        let error = run(&art, "test-bottle", &options("http://127.0.0.1:9")).unwrap_err();
        assert!(error.contains("test-bottle-2.png: no keep"), "{error}");
        assert!(!art.variants("test-bottle").exists());
    }

    #[test]
    fn a_master_that_is_not_the_file_that_was_kept_is_refused() {
        let art = art("changed");
        let log = kept_log(BOTTLE, VIEW_PNG, "test-bottle-1.png");
        put(&art, "masters/prop/test-bottle.prov.toml", log.as_bytes());
        // The image was edited after it was kept.
        let mut edited = VIEW_PNG.to_vec();
        edited.push(0);
        put(&art, "masters/prop/test-bottle-1.png", &edited);
        let problems = load(&art).unwrap_err();
        assert_eq!(problems.len(), 1, "{problems:#?}");
        assert!(
            problems[0].contains(&format!(
                "test-bottle-1.png: this isn't the file that was kept (variant 0 was generated as {}, this file is {})",
                hex_digest(VIEW_PNG),
                hex_digest(&edited)
            )),
            "{problems:#?}"
        );

        // A clone made without Git LFS has a pointer where the image should be.
        put(
            &art,
            "masters/prop/test-bottle-1.png",
            b"version https://git-lfs.github.com/spec/v1\noid sha256:aa\nsize 1\n",
        );
        let problems = load(&art).unwrap_err();
        assert_eq!(problems.len(), 1, "{problems:#?}");
        assert!(
            problems[0].contains(
                "test-bottle-1.png: this is a Git LFS pointer, not the image; fetch the masters with `git lfs pull`"
            ),
            "{problems:#?}"
        );
    }

    #[test]
    fn a_sheets_picture_among_the_masters_is_not_a_master_or_a_fault() {
        // `DECISIONS.md`, 2026-11-11, "Track G, M15 open points": a production sheet's picture
        // is kept beside the masters it made.
        assert!(sheet_picture_name("jars.sheet.png"));
        assert!(sheet_picture_name("jars.sheet-2.png"));
        assert!(sheet_picture_name("test-jars_2.sheet-12.png"));
        for not_one in [
            "jars.png",
            ".sheet.png",
            "jars.sheet-1.png",
            "jars.sheet-0.png",
            "jars.sheet-x.png",
            "jars.sheet-02.png",
            "jars.sheet.PNG",
            "jars.sheet.png.png",
            "jars-1.png",
        ] {
            assert!(!sheet_picture_name(not_one), "{not_one}");
        }

        let art = art("sheet-picture");
        put(&art, "masters/jars.sheet.png", VIEW_PNG);
        put(&art, "masters/jars.sheet-2.png", VIEW_PNG);
        let loaded = load(&art).unwrap();
        assert!(
            loaded.keepers.is_empty(),
            "a picture of a sheet is not a master"
        );

        // Only there, and only by that name: inside a class's folder it is a stray image.
        put(&art, "masters/prop/jars.sheet.png", VIEW_PNG);
        put(&art, "masters/loose.png", VIEW_PNG);
        let problems = load(&art).err().unwrap();
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(
            problems.iter().any(|p| p.contains("loose.png")),
            "{problems:?}"
        );
        assert!(
            problems
                .iter()
                .any(|p| p.contains("prop") && p.contains("jars.sheet.png")),
            "{problems:?}"
        );
    }

    #[test]
    fn a_masters_log_must_read_and_be_its_own_assets() {
        let art = art("wrong-log");
        // Two masters share a log that doesn't parse: it is reported once.
        put(&art, "masters/prop/test-bottle-1.png", VIEW_PNG);
        put(&art, "masters/prop/test-bottle-2.png", VIEW_PNG);
        put(&art, "masters/prop/test-bottle.prov.toml", b"format = 1\n");
        // The lamp's master sits beside a log that is the bottle's under the lamp's name.
        put(&art, "masters/prop/test-lamp-1.png", VIEW_PNG);
        put(
            &art,
            "masters/prop/test-lamp.prov.toml",
            kept_log(BOTTLE, VIEW_PNG, "test-lamp-1.png").as_bytes(),
        );
        let problems = load(&art).unwrap_err();
        let has = |part: &str| problems.iter().any(|p| p.contains(part));
        assert!(has("test-bottle.prov.toml: line "), "{problems:#?}");
        assert!(has(
            "test-lamp.prov.toml: this is the log of `test-bottle`, not of `test-lamp`"
        ));
        assert_eq!(problems.len(), 2, "{problems:#?}");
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

        // Kept on the contact sheet as the lamp's first master, it can be a reference.
        put(&art, "masters/prop/test-lamp-1.png", VIEW_PNG);
        put(
            &art,
            "masters/prop/test-lamp.prov.toml",
            kept_log(LAMP, VIEW_PNG, "test-lamp-1.png").as_bytes(),
        );
        assert_eq!(check(&art, None), [] as [String; 0]);
    }

    /// The test folder with one exemplar listed in its bible: `refs/bottle.png`, which is
    /// `VIEW_PNG`.
    fn exemplar_art(name: &str) -> Art {
        let art = art(name);
        let bible = format!(
            "{MINIMAL}\n[[exemplar]]\npath = \"refs/bottle.png\"\nsha256 = \"{}\"\nrole = \"a test reference\"\nowner_date = \"2026-11-11\"\n",
            hex_digest(VIEW_PNG)
        );
        put(&art, "bible.toml", bible.as_bytes());
        art
    }

    #[test]
    fn an_exemplar_is_a_file_in_the_art_folder_that_the_bible_lists_by_hash() {
        // `DECISIONS.md`, 2026-11-11, "Track G, M15 figure-ground, exemplars, the style critic
        // and audio": exemplars live in the game repo under `art/exemplars/`, in Git LFS.
        let art = exemplar_art("exemplars");
        assert_eq!(art.exemplars(), art.root.join("exemplars"));
        // Listed and not there.
        let problems = check(&art, None);
        assert_eq!(problems.len(), 1, "{problems:#?}");
        assert!(problems[0].contains("bottle.png"), "{problems:#?}");
        assert!(
            problems[0].contains("the bible lists this exemplar and the file isn't there"),
            "{problems:#?}"
        );
        // There, and the file the bible lists.
        put(&art, "exemplars/refs/bottle.png", VIEW_PNG);
        assert_eq!(check(&art, None), [] as [String; 0]);
        // Changed since the owner approved it.
        put(&art, "exemplars/refs/bottle.png", &flat([9, 9, 9, 255]));
        let problems = check(&art, None);
        assert_eq!(problems.len(), 1, "{problems:#?}");
        assert!(
            problems[0].contains("this isn't the file the bible lists"),
            "{problems:#?}"
        );
        assert!(problems[0].contains(&hex_digest(VIEW_PNG)), "{problems:#?}");
        // Not fetched from Git LFS.
        put(
            &art,
            "exemplars/refs/bottle.png",
            b"version https://git-lfs.github.com/spec/v1\noid sha256:00\nsize 1\n",
        );
        let problems = check(&art, None);
        assert!(problems[0].contains("git lfs pull"), "{problems:#?}");
        // An image there that the bible doesn't list is a stray.
        put(&art, "exemplars/refs/bottle.png", VIEW_PNG);
        put(&art, "exemplars/refs/other.png", &flat([9, 9, 9, 255]));
        let problems = check(&art, None);
        assert_eq!(problems.len(), 1, "{problems:#?}");
        assert!(problems[0].contains("other.png"), "{problems:#?}");
        assert!(
            problems[0].contains("isn't an exemplar the bible lists"),
            "{problems:#?}"
        );
    }

    #[test]
    fn a_recipe_may_name_an_exemplar_in_the_art_folder_as_its_reference() {
        let art = exemplar_art("exemplar-reference");
        put(&art, "exemplars/refs/bottle.png", VIEW_PNG);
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
        // Found in the folder's own store, with no flag.
        assert_eq!(check(&art, None), [] as [String; 0]);
        // A store given on the command line is used in its place.
        let elsewhere = art.root.join("elsewhere");
        let problems = check(&art, Some(&elsewhere));
        assert!(
            problems.iter().any(|p| p.contains("elsewhere")),
            "{problems:#?}"
        );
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
        // The asset's provenance log starts here, with one `generated` event for the file.
        assert_eq!(art.log("test-bottle"), folder.join("test-bottle.prov.toml"));
        let text = std::fs::read_to_string(art.log("test-bottle")).unwrap();
        let recipe = Recipe::parse(&one_second).unwrap();
        let bible = Bible::parse(MINIMAL).unwrap();
        assert!(
            text.starts_with(&provenance::header(&recipe, &bible)),
            "{text}"
        );
        let written = provenance::Log::parse(&text).unwrap();
        assert_eq!(written.asset, "test-bottle");
        assert_eq!(written.bible_name, "minimal");
        assert_eq!(
            written.events.len(),
            3,
            "the file, what it measured, and that no master is like it"
        );
        assert_eq!(written.events[1].kind, "critic");
        assert_eq!(written.events[2].text("critic"), Some("duplicate"));
        let event = &written.events[0];
        assert_eq!(event.kind, "generated");
        assert_eq!(event.actor, provenance::Actor::Tool);
        assert_eq!(event.date, today(), "unless the day turned over mid-test");
        assert_eq!(event.integer("variant"), Some(0));
        assert_eq!(event.text("file"), Some("v000.png"));
        assert_eq!(event.text("sha256"), Some(hex_digest(VIEW_PNG).as_str()));
        assert_eq!(
            event.text("seed"),
            Some(
                engine_agent::job::variant_seed(&recipe, 0)
                    .to_string()
                    .as_str()
            )
        );
        assert_eq!(
            event.text("workflow_sha256"),
            Some("bb6d572870cfd8f12342d04c069f70f286830c9b505306c7d10296c16a545441")
        );
        assert!(event.text("runner").unwrap().starts_with("ComfyUI 0.44.0 "));
        assert_eq!(
            event.text("prompt"),
            Some("a squat glass bottle, side view, plain backdrop")
        );
        assert_eq!(event.text("negative"), Some("lettering, watermark"));
        assert_eq!(event.text("reference"), None);
        assert_eq!(
            (event.integer("width"), event.integer("height")),
            (Some(64), Some(64))
        );
        assert_eq!(event.text("color"), Some("rgb"));
        assert!(
            text.contains(
                "\nweights = [\"placeholder.safetensors aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa A Test Licence (read 2026-11-10)\"]\n"
            ),
            "{text}"
        );
        assert!(text.contains("\ngpu_seconds = 2.0\n"), "{text}");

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
        // Variants 0 and 4 wait from earlier runs, with the asset's log; 4 made two files.
        put(&art, "variants/test-bottle/v000.png", b"an earlier variant");
        put(&art, "variants/test-bottle/v004.png", b"another");
        put(&art, "variants/test-bottle/v004-1.png", b"its second file");
        let recipe = Recipe::parse(&one_second).unwrap();
        let earlier = provenance::append(
            &provenance::header(&recipe, &Bible::parse(MINIMAL).unwrap()),
            "[[event]]\nkind = \"shown\"\nactor = \"tool\"\ndate = \"2026-11-09\"\nvariant = 0\nsheet = \"sheet-1.png\"\n",
        );
        put(
            &art,
            "variants/test-bottle/test-bottle.prov.toml",
            earlier.as_bytes(),
        );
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
        // The log is added to, never rewritten: what was there is still its start, byte for byte.
        let text = std::fs::read_to_string(art.log("test-bottle")).unwrap();
        assert!(text.starts_with(&earlier), "{text}");
        let after = provenance::Log::parse(&text).unwrap();
        let kinds: Vec<(&str, Option<i64>)> = after
            .events
            .iter()
            .map(|e| (e.kind.as_str(), e.integer("variant")))
            .collect();
        assert_eq!(
            kinds,
            [
                ("shown", Some(0)),
                ("generated", Some(5)),
                ("critic", Some(5)),
                ("critic", Some(5))
            ]
        );
        let files: Vec<Option<&str>> = after
            .events
            .iter()
            .filter(|event| event.kind == "generated")
            .map(|event| event.text("file"))
            .collect();
        assert_eq!(files, [Some("v005.png")]);
        let mut names: Vec<String> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "test-bottle.prov.toml",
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
    fn a_run_with_no_variants_folder_carries_on_from_the_log_beside_the_masters() {
        // A fresh clone has the masters and their log, but not the variants folder.
        let art = art("clone");
        let one_second = swap(BOTTLE, "seed = 7", "seed = 7\ngpu_seconds = 1");
        put(
            &art,
            "recipes/prop/test-bottle.recipe.toml",
            one_second.as_bytes(),
        );
        let recipe = Recipe::parse(&one_second).unwrap();
        let kept = provenance::append(
            &provenance::header(&recipe, &Bible::parse(MINIMAL).unwrap()),
            "[[event]]\nkind = \"shown\"\nactor = \"tool\"\ndate = \"2026-11-09\"\nvariant = 0\nsheet = \"jars\"\n",
        );
        put(&art, "masters/prop/test-bottle.prov.toml", kept.as_bytes());
        let (client, _) = two_second_jobs();

        run(&art, "test-bottle", &options(&client.base())).unwrap();

        let working = std::fs::read_to_string(art.log("test-bottle")).unwrap();
        assert!(
            working.starts_with(&kept) && working.len() > kept.len(),
            "the new log is the kept one with this run added"
        );
        assert_eq!(
            std::fs::read_to_string(art.master_log("prop", "test-bottle")).unwrap(),
            kept,
            "a run doesn't touch the copy beside the masters"
        );
        assert_eq!(art.rejects(), art.root.join("rejects.manifest"));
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
    }

    #[test]
    fn days_since_1970_become_calendar_dates() {
        let date = |days: u64| civil_date(days).to_string();
        // Each worked by hand: years times 365, plus the leap days before, plus the days of
        // the months before.
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(58), "1970-02-28");
        assert_eq!(date(59), "1970-03-01");
        assert_eq!(date(364), "1970-12-31");
        assert_eq!(date(11_016), "2000-02-29", "2000 is a leap year");
        assert_eq!(date(11_017), "2000-03-01");
        assert_eq!(date(19_782), "2024-02-29");
        assert_eq!(date(20_767), "2026-11-10");
        assert_eq!(date(47_540), "2100-02-28", "2100 is not a leap year");
        assert_eq!(date(47_541), "2100-03-01");
        // Today is some day from the day this was written on.
        assert!(today() >= civil_date(20_767));
    }

    #[test]
    fn a_model_file_the_weights_list_lacks_stops_the_recipe() {
        let art = art("weights");
        put(&art, "templates/weights.toml", b"format = 1\n");
        let problems = check(&art, None);
        assert_eq!(problems.len(), 1, "{problems:#?}");
        assert!(
            problems[0].starts_with(
                "test-bottle: the workflow loads `placeholder.safetensors`, which the weights list doesn't have"
            ),
            "{}",
            problems[0]
        );
        assert!(problems[0].ends_with("weights.toml)"), "{}", problems[0]);

        // The same with no list at all, and the run is stopped before ComfyUI is contacted.
        std::fs::remove_file(art.weights()).unwrap();
        assert_eq!(check(&art, None), problems);
        let (client, log) = two_second_jobs();
        let error = run(&art, "test-bottle", &options(&client.base())).unwrap_err();
        assert_eq!(error, problems[0]);
        assert!(log.lock().unwrap().is_empty());

        // A list that doesn't parse is reported with its file and line.
        put(&art, "templates/weights.toml", b"format = 1\nextra = 2\n");
        let problems = check(&art, None);
        assert_eq!(problems.len(), 1, "{problems:#?}");
        assert!(
            problems[0].ends_with("weights.toml: line 2: unknown key `extra` in the top level"),
            "{}",
            problems[0]
        );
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

    /// A 4 by 4 PNG of one flat colour.
    fn flat(rgba: [u8; 4]) -> Vec<u8> {
        let pixels: Vec<u8> = (0..16).flat_map(|_| rgba).collect();
        engine_render::image::Image::new((4, 4), pixels)
            .unwrap()
            .encode_png()
            .unwrap()
    }

    /// Puts a variant of the bottle in its folder as a run from before the critics left it: the
    /// file, and its `generated` event at the end of the working log.
    fn add_variant(art: &Art, variant: u32, png: &[u8]) {
        put(
            art,
            &format!("variants/test-bottle/{}", variant_file(variant, 0)),
            png,
        );
        let log = std::fs::read_to_string(art.log("test-bottle")).unwrap_or_else(|_| {
            provenance::header(
                &Recipe::parse(BOTTLE).unwrap(),
                &Bible::parse(MINIMAL).unwrap(),
            )
        });
        let log = provenance::append(&log, &generated(variant, png));
        std::fs::write(art.log("test-bottle"), log).unwrap();
    }

    /// The bottle's `critic` events from one critic, in the order written.
    fn events_of(art: &Art, critic: &str) -> Vec<provenance::Event> {
        let text = std::fs::read_to_string(art.log("test-bottle")).unwrap();
        provenance::Log::parse(&text)
            .unwrap()
            .events
            .into_iter()
            .filter(|event| event.kind == "critic" && event.text("critic") == Some(critic))
            .collect()
    }

    /// The pixel critics' events for the bottle.
    fn critic_events(art: &Art) -> Vec<provenance::Event> {
        events_of(art, "pixel")
    }

    /// A 16 by 16 PNG that is solid where `inside(x, y)` and clear elsewhere.
    fn cut_out(inside: impl Fn(usize, usize) -> bool) -> Vec<u8> {
        let mut pixels = Vec::new();
        for y in 0..16usize {
            for x in 0..16usize {
                pixels.extend(if inside(x, y) {
                    [64, 64, 64, 255]
                } else {
                    [0, 0, 0, 0]
                });
            }
        }
        engine_render::image::Image::new((16, 16), pixels)
            .unwrap()
            .encode_png()
            .unwrap()
    }

    #[test]
    fn a_cut_out_is_also_measured_for_its_shape() {
        let art = art("geometry");
        // Variant 0: a block 6 wide and 10 tall on a clear ground. Variant 1: no alpha channel.
        let block = cut_out(|x, y| (4..10).contains(&x) && (2..12).contains(&y));
        add_variant(&art, 0, &block);
        add_variant(&art, 1, VIEW_PNG);
        critic(&art, None).unwrap();

        let shapes = events_of(&art, "geometry");
        let files: Vec<Option<&str>> = shapes.iter().map(|event| event.text("file")).collect();
        assert_eq!(files, [Some("v000.png")], "not the one with no alpha");
        let shape = &shapes[0];
        assert_eq!(shape.integer("version"), Some(1));
        assert_eq!(shape.text("sha256"), Some(hex_digest(&block).as_str()));
        assert_eq!(shape.number("area"), Some(60.0));
        assert_eq!(shape.number("fill"), Some(1.0));
        assert_eq!(shape.number("feet_line"), Some(12.0));
        assert_eq!(shape.number("edge_touch"), Some(0.0));
        assert_eq!(shape.number("stray"), Some(0.0));
        // The test bible's one shape rule is pending, so the critic reports the image's size.
        assert_eq!(shape.text("outcome"), Some("report"));
        assert_eq!(
            shape.texts("findings"),
            Some(vec![
                "report characters.canvas: `characters.canvas` is pending: this image is 16 by 16"
            ])
        );

        // Once is enough.
        let summary = critic(&art, None).unwrap();
        assert!(
            summary.contains("`test-bottle`: 0 measured, 2 already measured"),
            "{summary}"
        );
        assert_eq!(events_of(&art, "geometry").len(), 1);
    }

    /// Keeps `png` as the first master of a recipe, as the contact sheet would leave it.
    fn keep(art: &Art, recipe: &str, id: &str, png: &[u8]) {
        put(art, &format!("masters/prop/{id}-1.png"), png);
        put(
            art,
            &format!("masters/prop/{id}.prov.toml"),
            kept_log(recipe, png, &format!("{id}-1.png")).as_bytes(),
        );
    }

    fn square() -> Vec<u8> {
        cut_out(|x, y| (4..12).contains(&x) && (4..12).contains(&y))
    }

    #[test]
    fn a_cut_out_is_compared_with_the_games_other_kept_cut_outs() {
        let art = art("cast");
        // The same square with its top right quarter gone: three quarters shared.
        let notched = cut_out(|x, y| {
            (4..12).contains(&x)
                && (4..12).contains(&y)
                && !((8..12).contains(&x) && (4..8).contains(&y))
        });
        add_variant(&art, 0, &square());
        add_variant(&art, 1, VIEW_PNG);

        // Nobody to compare with yet: the critic says it looked, and has no measure.
        critic(&art, None).unwrap();
        let cast = events_of(&art, "cast");
        let files: Vec<Option<&str>> = cast.iter().map(|event| event.text("file")).collect();
        assert_eq!(files, [Some("v000.png")], "not the one with no alpha");
        assert_eq!(cast[0].integer("version"), Some(1));
        assert_eq!(cast[0].number("overlap"), None);
        assert_eq!(cast[0].text("nearest"), None);
        assert_eq!(cast[0].text("outcome"), Some("pass"));
        let alone = cast[0].text("cast_hash").unwrap().to_owned();
        assert_eq!(alone.len(), 16);

        // The lamp gains a master that is a cut-out. The cast has changed, so the bottle's
        // cut-out is compared again, by this critic and the near-duplicate check only. (The
        // other variant is measured again too, by the near-duplicate check.)
        keep(&art, LAMP, "test-lamp", &notched);
        let summary = critic(&art, None).unwrap();
        assert!(
            summary.contains(
                "`test-bottle`: 2 measured (2 pass, 0 report, 0 fail), 0 already measured"
            ),
            "{summary}"
        );
        let cast = events_of(&art, "cast");
        assert_eq!(cast.len(), 2);
        assert_eq!(cast[1].number("overlap"), Some(0.75));
        assert_eq!(cast[1].text("nearest"), Some("test-lamp-1.png"));
        assert_ne!(cast[1].text("cast_hash"), Some(alone.as_str()));
        assert_eq!(events_of(&art, "geometry").len(), 1);
        assert_eq!(events_of(&art, "halo").len(), 1);
        assert_eq!(events_of(&art, "pixel").len(), 2);

        // Nothing has changed since: nothing is measured again.
        let summary = critic(&art, None).unwrap();
        assert!(
            summary.contains("`test-bottle`: 0 measured, 2 already measured"),
            "{summary}"
        );
        assert_eq!(events_of(&art, "cast").len(), 2);
    }

    #[test]
    fn a_recipes_own_masters_and_masters_with_no_alpha_are_not_in_its_cast() {
        let art = art("cast-own");
        add_variant(&art, 0, &square());
        // The bottle's own kept master, the very same cut-out, and a lamp with no alpha channel.
        keep(&art, BOTTLE, "test-bottle", &square());
        keep(&art, LAMP, "test-lamp", VIEW_PNG);
        critic(&art, None).unwrap();
        let cast = events_of(&art, "cast");
        assert_eq!(cast.len(), 1);
        assert_eq!(cast[0].number("overlap"), None);
        assert_eq!(cast[0].text("nearest"), None);
    }

    /// A 16 by 16 opaque PNG of a made-up texture, every pixel `add` lighter.
    fn textured(add: u8) -> Vec<u8> {
        let mut pixels = Vec::new();
        for y in 0..16usize {
            for x in 0..16usize {
                let v = ((x * 37 + y * 91 + (x * y) % 13 * 17) % 200) as u8 + add;
                pixels.extend([v, v, v, 255]);
            }
        }
        engine_render::image::Image::new((16, 16), pixels)
            .unwrap()
            .encode_png()
            .unwrap()
    }

    #[test]
    fn a_variant_nearly_the_same_as_a_kept_master_says_so() {
        let art = art("duplicate");
        add_variant(&art, 0, &textured(0));
        add_variant(&art, 1, &square());

        // No masters yet: the check says it looked, and has no measure.
        critic(&art, None).unwrap();
        let looked = events_of(&art, "duplicate");
        assert_eq!(looked.len(), 2);
        assert_eq!(looked[0].integer("version"), Some(1));
        assert_eq!(looked[0].number("ssim"), None);
        assert_eq!(looked[0].text("outcome"), Some("pass"));
        let before = looked[0].text("masters_hash").unwrap().to_owned();
        assert_eq!(before.len(), 16);

        // The lamp gains a master that is variant 0 a touch lighter. The masters have changed,
        // so both variants are compared again.
        keep(&art, LAMP, "test-lamp", &textured(2));
        critic(&art, None).unwrap();
        let events = events_of(&art, "duplicate");
        assert_eq!(events.len(), 4);
        let twin = &events[2];
        assert_eq!(twin.text("file"), Some("v000.png"));
        assert!(
            twin.number("ssim").unwrap() > 0.95,
            "{:?}",
            twin.number("ssim")
        );
        assert_eq!(twin.text("nearest"), Some("test-lamp-1.png"));
        assert_eq!(twin.text("outcome"), Some("report"));
        let said = twin.texts("findings").unwrap();
        assert!(
            said[0].starts_with(
                "report near_duplicate: nearly the same as `test-lamp-1.png`: similarity "
            ),
            "{said:?}"
        );
        assert!(twin.number("ssim").unwrap() < 1.0, "like it, not it");
        assert_ne!(twin.text("masters_hash"), Some(before.as_str()));
        let unlike = &events[3];
        assert_eq!(unlike.text("file"), Some("v001.png"));
        assert!(unlike.number("ssim").unwrap() < 0.5);
        assert_eq!(unlike.text("nearest"), Some("test-lamp-1.png"));
        assert_eq!(unlike.texts("findings"), None);
        // The other critics had nothing new to measure.
        assert_eq!(events_of(&art, "pixel").len(), 2);

        // Nothing has changed since: nothing is measured again.
        let summary = critic(&art, None).unwrap();
        assert!(
            summary.contains("`test-bottle`: 0 measured, 2 already measured"),
            "{summary}"
        );
    }

    #[test]
    fn a_variant_is_not_compared_with_the_master_it_became() {
        let art = art("duplicate-own");
        add_variant(&art, 0, &textured(0));
        keep(&art, BOTTLE, "test-bottle", &textured(0));
        critic(&art, None).unwrap();
        let events = events_of(&art, "duplicate");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].number("ssim"), None);
        assert_eq!(events[0].texts("findings"), None);
    }

    #[test]
    fn the_asset_check_names_masters_that_are_nearly_the_same() {
        let art = art("duplicate-masters");
        keep(&art, BOTTLE, "test-bottle", &textured(0));
        keep(&art, LAMP, "test-lamp", &textured(2));
        let loaded = load(&art).unwrap();
        let notes = near_duplicates(&art, &loaded).unwrap();
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(
            notes[0].starts_with(
                "`test-bottle-1.png` and `test-lamp-1.png` are nearly the same: similarity "
            ),
            "{notes:?}"
        );
        // A note, not a problem: nothing is blocked.
        assert_eq!(check(&art, None), [] as [String; 0]);
        let said = Command::Check {
            art: art.root.clone(),
            exemplars: None,
        }
        .execute(&art.root, None)
        .unwrap();
        assert!(said.contains("no problems"), "{said}");
        assert!(said.contains("are nearly the same"), "{said}");

        // Unlike masters get no note.
        let other = self::art("duplicate-masters-unlike");
        keep(&other, BOTTLE, "test-bottle", &textured(0));
        keep(&other, LAMP, "test-lamp", &square());
        let loaded = load(&other).unwrap();
        assert_eq!(near_duplicates(&other, &loaded).unwrap(), [] as [String; 0]);
    }

    /// Marks one of the bottle's variants as the sheet would: an owner's event of `kind` at the
    /// end of its working log, and for a keep its file copied to the masters with the log.
    fn mark_variant(art: &Art, variant: u32, kind: &str, master: Option<&str>) {
        let naming = master
            .map(|name| format!("master = \"{name}\"\n"))
            .unwrap_or_default();
        let event = format!(
            "[[event]]\nkind = \"{kind}\"\nactor = \"owner\"\ndate = \"2026-11-11\"\nvariant = {variant}\nsheet = \"jars\"\n{naming}"
        );
        let log = std::fs::read_to_string(art.log("test-bottle")).unwrap();
        let log = provenance::append(&log, &event);
        std::fs::write(art.log("test-bottle"), &log).unwrap();
        if let Some(name) = master {
            let bytes =
                std::fs::read(art.variants("test-bottle").join(variant_file(variant, 0))).unwrap();
            put(art, &format!("masters/prop/{name}"), &bytes);
            put(art, "masters/prop/test-bottle.prov.toml", log.as_bytes());
        }
    }

    /// Three measured variants of the bottle: a texture and a cut-out block, both kept as
    /// masters, and an all-black picture the owner rejected.
    fn calibrated_art(name: &str) -> Art {
        let art = art(name);
        add_variant(&art, 0, &textured(0));
        add_variant(
            &art,
            1,
            &cut_out(|x, y| (4..10).contains(&x) && (2..12).contains(&y)),
        );
        add_variant(&art, 2, &flat([0, 0, 0, 255]));
        critic(&art, None).unwrap();
        mark_variant(&art, 0, "selected", Some("test-bottle-1.png"));
        mark_variant(&art, 1, "selected", Some("test-bottle-2.png"));
        mark_variant(&art, 2, "rejected", None);
        art
    }

    #[test]
    fn calibration_reports_each_classes_envelope_from_its_kept_masters() {
        let art = calibrated_art("calibrate");
        let before = std::fs::read_to_string(art.bible()).unwrap();
        let report = calibrate(&art, false, None).unwrap();
        assert!(report.contains("from 2 kept master(s)"), "{report}");
        assert!(
            report.contains("Every class (2 images, 1 rejected)"),
            "{report}"
        );
        assert!(
            report.contains("Class `prop` (2 images, 1 rejected)"),
            "{report}"
        );
        // Both masters are 16 by 16, and only the block is a cut-out with a shape.
        let line = |start: &str| {
            report
                .lines()
                .find(|l| l.trim_start().starts_with(start))
                .unwrap_or_else(|| panic!("no line for {start} in\n{report}"))
                .to_owned()
        };
        assert!(line("characters.canvas").contains("16 by 16"), "{report}");
        assert!(
            line("characters.feet_line").contains("12 pixels down"),
            "{report}"
        );
        assert!(line("characters.feet_line").contains("from 1"), "{report}");
        assert!(line("palette.max_chroma").contains("from 2"), "{report}");
        // The all-black reject is outside what the masters allow of pure black.
        assert!(
            line("palette.no_pure_black").contains("1 of 1 rejects"),
            "{report}"
        );
        assert!(
            report.contains("`palette.near` and `palette.share_within`"),
            "{report}"
        );
        // Without the flag nothing is written.
        assert!(report.contains("Nothing was written"), "{report}");
        assert_eq!(std::fs::read_to_string(art.bible()).unwrap(), before);
    }

    #[test]
    fn calibration_writes_proposed_rules_per_class_only_when_asked() {
        let art = calibrated_art("calibrate-write");
        let before = std::fs::read_to_string(art.bible()).unwrap();
        let report = calibrate(&art, true, None).unwrap();
        assert!(report.contains("rule(s) for class `prop`"), "{report}");
        assert!(report.contains("run `asset-critic`"), "{report}");
        let after = std::fs::read_to_string(art.bible()).unwrap();
        assert!(after.starts_with(&before), "what was there is kept");
        // The checks below read it whatever its line endings are on this checkout.
        let after = after.replace("\r\n", "\n");
        assert!(after.contains("\n[classes.prop.palette]\n"), "{after}");
        assert!(after.contains("\n[classes.prop.characters]\n"), "{after}");
        assert!(
            after.contains("rationale = \"The envelope of 2 kept master(s) of class `prop`, "),
            "{after}"
        );
        // The folder still loads, the rules are proposed, and they are the class's own.
        let loaded = load(&art).unwrap();
        let target = Target {
            class: Some("prop"),
            ..Target::default()
        };
        let chroma = loaded
            .bible
            .resolve(engine_agent::bible::Field::MaxChroma, &target)
            .unwrap()
            .unwrap();
        assert_eq!(
            chroma.rule.record.status,
            engine_agent::bible::Status::Proposed
        );
        assert!(matches!(
            chroma.layer,
            engine_agent::layers::Layer::Class("prop")
        ));
        assert!(chroma.rule.value.is_some());
        // Nothing here is approved, so nothing can fail an image yet.
        assert!(!after.contains("\"approved\""));
    }

    #[test]
    fn a_preview_runs_over_score_only_keeps_and_writes_nothing() {
        let art = art("calibrate-preview");
        add_variant(&art, 0, &textured(0));
        add_variant(&art, 1, &textured(40));
        critic(&art, None).unwrap();
        // Keeps on a score-only sheet: no master.
        mark_variant(&art, 0, "selected", None);
        mark_variant(&art, 1, "rejected", None);
        let before = std::fs::read_to_string(art.bible()).unwrap();

        // With no masters there is nothing to calibrate from, and it says how to preview.
        let none = calibrate(&art, false, None).unwrap();
        assert!(none.contains("no kept masters"), "{none}");
        assert!(none.contains("--preview"), "{none}");

        let report = calibrate(&art, false, Some("bottle")).unwrap();
        assert!(report.starts_with("PREVIEW"), "{report}");
        assert!(
            report.contains("1 keep(s) from recipes with `bottle` in their id"),
            "{report}"
        );
        assert!(
            report.contains("Class `prop` (1 images, 1 rejected)"),
            "{report}"
        );
        assert!(
            report.contains("proposes nothing and writes nothing"),
            "{report}"
        );
        assert_eq!(std::fs::read_to_string(art.bible()).unwrap(), before);
        // A text no recipe has: no keeps.
        let empty = calibrate(&art, false, Some("turkey")).unwrap();
        assert!(empty.contains("0 keep(s)"), "{empty}");
        // A preview never writes.
        assert!(calibrate(&art, true, Some("bottle")).is_err());
        assert_eq!(std::fs::read_to_string(art.bible()).unwrap(), before);
    }

    #[test]
    fn a_master_not_measured_under_this_bible_is_named_and_left_out() {
        let art = calibrated_art("calibrate-stale");
        // The bible changes after the measuring: the masters' measures are no longer current.
        let bible = std::fs::read_to_string(art.bible()).unwrap();
        put(
            &art,
            "bible.toml",
            bible
                .replace("name = \"minimal\"", "name = \"minimal-two\"")
                .as_bytes(),
        );
        let report = calibrate(&art, false, None).unwrap();
        assert!(
            report.contains("2 image(s) aren't measured under this bible and are left out"),
            "{report}"
        );
        assert!(report.contains("test-bottle-1.png"), "{report}");
        assert!(report.contains("run `asset-critic`"), "{report}");
    }

    #[test]
    fn asset_calibrate_reads_its_flags() {
        let args = |list: &[&str]| -> Vec<String> { list.iter().map(|s| s.to_string()).collect() };
        assert_eq!(
            Command::parse_calibrate(&args(&["art"])),
            Ok(Command::Calibrate {
                art: "art".into(),
                write: false,
                preview: None
            })
        );
        assert_eq!(
            Command::parse_calibrate(&args(&["art", "--write"])),
            Ok(Command::Calibrate {
                art: "art".into(),
                write: true,
                preview: None
            })
        );
        assert_eq!(
            Command::parse_calibrate(&args(&["art", "--preview"])),
            Ok(Command::Calibrate {
                art: "art".into(),
                write: false,
                preview: Some(String::new())
            })
        );
        assert_eq!(
            Command::parse_calibrate(&args(&["art", "--preview", "sd35-large"])),
            Ok(Command::Calibrate {
                art: "art".into(),
                write: false,
                preview: Some("sd35-large".into())
            })
        );
        for bad in [
            &[][..],
            &["art", "--write", "--preview"][..],
            &["art", "--preview", "a", "b"][..],
            &["art", "--nonsense"][..],
        ] {
            assert!(Command::parse_calibrate(&args(bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_disclosure_draft_is_gathered_from_the_logs_of_what_ships() {
        // `DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q37.
        let art = calibrated_art("disclosure");
        let text = disclosure(&art, false).unwrap();
        assert!(
            text.starts_with("# AI disclosure for minimal: a draft"),
            "{text}"
        );
        // The bottle has two kept masters, from three variants of which one was rejected. The
        // lamp has no variants and no masters, so it is not something that ships.
        assert!(
            text.contains("- 2 shipped file(s) from 1 recipe(s) were made with generative AI models: 2 graphics."),
            "{text}"
        );
        assert!(
            text.contains(
                "Of 3 variant(s) generated for them, the owner was shown 0, kept 2 and rejected 1."
            ),
            "{text}"
        );
        assert!(
            text.contains("| test-bottle-1.png | test-bottle | graphics | model |"),
            "{text}"
        );
        assert!(
            text.contains("| test-bottle-2.png | test-bottle | graphics | model |"),
            "{text}"
        );
        assert!(!text.contains("test-lamp"), "{text}");
        assert!(
            text.contains("Kinds to tick, from the logs: Graphics."),
            "{text}"
        );
        // Nothing is written unless asked.
        let file = art.root.join("disclosure.draft.md");
        assert!(!file.exists());
        let written = disclosure(&art, true).unwrap();
        assert!(written.contains("Written to "), "{written}");
        let on_disk = std::fs::read_to_string(&file).unwrap();
        assert!(
            written.starts_with(&on_disk),
            "the file is the draft, and the reply adds where it went"
        );
        // The draft sitting in the art folder doesn't trouble the folder's check.
        assert_eq!(check(&art, None), [] as [String; 0]);
    }

    #[test]
    fn the_disclosure_draft_names_the_models_the_kept_files_came_from() {
        let art = art("disclosure-models");
        let png = textured(0);
        put(&art, "variants/test-bottle/v000.png", &png);
        // A run's record with the model files it used, then the owner's keep.
        let weights = |file: &str, sha256: &str, licence: &str| provenance::Weights {
            file: format!("checkpoints/{file}"),
            sha256: sha256.to_owned(),
            licence: licence.to_owned(),
            licence_read: civil_date(20_402),
            source: "https://example.com".to_owned(),
        };
        let painter = weights("painter.safetensors", "aaaa", "A Test Licence");
        let cutter = weights("cutter.safetensors", "bbbb", "MIT");
        let read = civil_date(20_402);
        let made = Generated {
            date: civil_date(20_401),
            variant: 0,
            file: "v000.png",
            sha256: &hex_digest(&png),
            seed: 7,
            gpu_seconds: 1.0,
            runner: "a test",
            workflow_sha256: &hex_digest(WORKFLOW),
            prompt: "a bottle",
            negative: None,
            reference: None,
            weights: &[&painter, &cutter],
            width: 16,
            height: 16,
            bits: 8,
            color: "rgba",
        }
        .event();
        let log = provenance::append(
            &provenance::header(
                &Recipe::parse(BOTTLE).unwrap(),
                &Bible::parse(MINIMAL).unwrap(),
            ),
            &made,
        );
        std::fs::write(art.log("test-bottle"), log).unwrap();
        mark_variant(&art, 0, "selected", Some("test-bottle-1.png"));
        let text = disclosure(&art, false).unwrap();
        assert!(
            text.contains(&format!(
                "  - painter.safetensors: A Test Licence (read {read})"
            )),
            "{text}"
        );
        assert!(
            text.contains(&format!("  - cutter.safetensors: MIT (read {read})")),
            "{text}"
        );
        assert!(!text.contains("aaaa"), "{text}");
    }

    #[test]
    fn asset_disclosure_reads_its_flag() {
        let args = |list: &[&str]| -> Vec<String> { list.iter().map(|s| s.to_string()).collect() };
        assert_eq!(
            Command::parse_disclosure(&args(&["art"])),
            Ok(Command::Disclosure {
                art: "art".into(),
                write: false
            })
        );
        assert_eq!(
            Command::parse_disclosure(&args(&["art", "--write"])),
            Ok(Command::Disclosure {
                art: "art".into(),
                write: true
            })
        );
        assert!(Command::parse_disclosure(&args(&[])).is_err());
        assert!(Command::parse_disclosure(&args(&["art", "--loud"])).is_err());
    }

    /// The test folder under a bible whose test room names the lamp as its backdrop, with a
    /// pending figure-ground rule. The bottle belongs to the test room.
    fn ground_art(name: &str, backdrop: &str) -> Art {
        let art = art(name);
        let bible = MINIMAL
            .replace(
                "[places.test-room]",
                &format!("[places.test-room]\nbackdrop = \"{backdrop}\""),
            )
            .replace(
                "[palette]",
                "[palette]\nfigure_ground = { status = \"pending\", check = \"pixel\" }",
            );
        assert_ne!(bible, MINIMAL);
        put(&art, "bible.toml", bible.as_bytes());
        art
    }

    #[test]
    fn a_cut_out_is_measured_against_its_places_kept_backdrop() {
        // `DECISIONS.md`, 2026-11-11, "Track G, M15 figure-ground, exemplars, the style critic
        // and audio".
        let art = ground_art("ground", "test-lamp");
        add_variant(&art, 0, &square());
        add_variant(&art, 1, VIEW_PNG);

        // No backdrop is kept yet: the figure is measured and the rule says it couldn't be.
        critic(&art, None).unwrap();
        let first = events_of(&art, "ground");
        let files: Vec<Option<&str>> = first.iter().map(|event| event.text("file")).collect();
        assert_eq!(files, [Some("v000.png")], "not the one with no alpha");
        assert!(first[0].number("figure").is_some());
        assert_eq!(first[0].number("difference"), None);
        assert_eq!(first[0].text("backdrop"), None);
        assert_eq!(first[0].text("outcome"), Some("report"));
        let said = first[0].texts("findings").unwrap();
        assert!(
            said[0].contains("`palette.figure_ground` is pending, and wasn't measured"),
            "{said:?}"
        );

        // The lamp, the room's backdrop, gains a kept master: a flat light picture. The cut-out
        // is measured again, against it.
        keep(&art, LAMP, "test-lamp", &flat([200, 200, 200, 255]));
        critic(&art, None).unwrap();
        let events = events_of(&art, "ground");
        assert_eq!(events.len(), 2);
        let now = &events[1];
        assert_eq!(now.text("backdrop"), Some("test-lamp-1.png"));
        let number = |key: &str| now.number(key).unwrap();
        assert!((number("difference") - (number("ground") - number("figure")).abs()).abs() < 1e-12);
        assert!(number("difference") > 0.3, "a dark block on a light ground");
        assert_ne!(now.text("backdrop_hash"), first[0].text("backdrop_hash"));
        let said = now.texts("findings").unwrap();
        assert!(
            said[0].starts_with(
                "report palette.figure_ground: `palette.figure_ground` is pending: this shape's average lightness is"
            ),
            "{said:?}"
        );

        // Nothing has changed since: nothing is measured again.
        let summary = critic(&art, None).unwrap();
        assert!(
            summary.contains("`test-bottle`: 0 measured, 2 already measured"),
            "{summary}"
        );
        assert_eq!(events_of(&art, "ground").len(), 2);
    }

    #[test]
    fn a_place_whose_backdrop_no_recipe_is_stops_the_asset_check() {
        let art = ground_art("ground-missing", "no-such-backdrop");
        let problems = check(&art, None);
        assert_eq!(problems.len(), 1, "{problems:#?}");
        assert!(
            problems[0].contains(
                "the place `test-room` names the backdrop `no-such-backdrop`, and no recipe has that id"
            ),
            "{problems:#?}"
        );
    }

    #[test]
    fn a_cut_out_is_also_measured_for_a_halo() {
        let art = art("halo");
        // Variant 0: a dark square with a pale half-clear fringe, on a clear ground. Variant 1:
        // an image with no alpha channel. Variant 2: an alpha channel, but nothing cut out.
        let mut pixels = Vec::new();
        for y in 0..16usize {
            for x in 0..16usize {
                let within =
                    |low: usize, high: usize| (low..high).contains(&x) && (low..high).contains(&y);
                pixels.extend(if within(5, 11) {
                    [64, 64, 64, 255]
                } else if within(4, 12) {
                    [255, 255, 255, 128]
                } else {
                    [0, 0, 0, 0]
                });
            }
        }
        let cut_out = engine_render::image::Image::new((16, 16), pixels)
            .unwrap()
            .encode_png()
            .unwrap();
        add_variant(&art, 0, &cut_out);
        add_variant(&art, 1, VIEW_PNG);
        add_variant(&art, 2, &flat(GREY));

        let summary = critic(&art, None).unwrap();
        assert!(
            summary.contains(
                "`test-bottle`: 3 measured (0 pass, 3 report, 0 fail), 0 already measured"
            ),
            "{summary}"
        );
        assert_eq!(events_of(&art, "pixel").len(), 3);
        let halos = events_of(&art, "halo");
        let files: Vec<Option<&str>> = halos.iter().map(|event| event.text("file")).collect();
        assert_eq!(
            files,
            [Some("v000.png"), Some("v002.png")],
            "not the one with no alpha"
        );
        let halo = &halos[0];
        assert_eq!(halo.integer("version"), Some(1));
        assert_eq!(halo.text("sha256"), Some(hex_digest(&cut_out).as_str()));
        // It reports only: there is no rule for it, so it passes and finds nothing.
        assert_eq!(halo.text("outcome"), Some("pass"));
        assert_eq!(halo.texts("findings"), None);
        assert!(halo.number("lightness").unwrap() > 0.6, "a pale fringe");
        assert!(halo.number("distance").unwrap() > 0.6);
        assert_eq!(halo.number("compared"), Some(1.0));
        // Nothing was cut out of variant 2: the event says it was looked at, with no measures.
        assert_eq!(halos[1].number("lightness"), None);
        assert_eq!(halos[1].text("outcome"), Some("pass"));

        // Once is enough.
        let summary = critic(&art, None).unwrap();
        assert!(
            summary.contains("`test-bottle`: 0 measured, 3 already measured"),
            "{summary}"
        );
        assert_eq!(events_of(&art, "halo").len(), 2);
    }

    const GREY: [u8; 4] = [128, 128, 128, 255];
    const BLACK: [u8; 4] = [0, 0, 0, 255];

    #[test]
    fn a_run_measures_each_file_it_saves() {
        let art = art("measures");
        let one_second = swap(BOTTLE, "seed = 7", "seed = 7\ngpu_seconds = 1");
        put(
            &art,
            "recipes/prop/test-bottle.recipe.toml",
            one_second.as_bytes(),
        );
        let (client, _) = two_second_jobs();
        let summary = run(&art, "test-bottle", &options(&client.base())).unwrap();
        assert!(
            summary.contains("Critics: 1 file(s) measured (0 pass, 1 report, 0 fail)."),
            "{summary}"
        );
        let events = critic_events(&art);
        assert_eq!(events.len(), 1);
        let event = &events[0];
        assert_eq!(event.actor, provenance::Actor::Agent);
        assert_eq!(event.date, today(), "unless the day turned over mid-test");
        assert_eq!(event.integer("variant"), Some(0));
        assert_eq!(event.text("file"), Some("v000.png"));
        assert_eq!(event.text("sha256"), Some(hex_digest(VIEW_PNG).as_str()));
        assert_eq!(event.text("critic"), Some("pixel"));
        assert_eq!(event.integer("version"), Some(1));
        let bible_hash = format!("{:016x}", Bible::parse(MINIMAL).unwrap().content_hash());
        assert_eq!(event.text("bible_hash"), Some(bible_hash.as_str()));
        // The test bible's palette share is pending, so there is something to report.
        assert_eq!(event.text("outcome"), Some("report"));
        assert!(event.number("weight").unwrap() > 0.0);
        assert!(event.number("lightness_high").unwrap() >= event.number("lightness_low").unwrap());
        assert!(
            event
                .texts("findings")
                .unwrap()
                .iter()
                .any(|line| line.starts_with("report palette.share_within: "))
        );
    }

    #[test]
    fn asset_critic_measures_what_no_run_did_and_each_file_once() {
        let art = art("critic");
        add_variant(&art, 0, &flat(GREY));
        add_variant(&art, 1, &flat(BLACK));
        let before = std::fs::read_to_string(art.log("test-bottle")).unwrap();

        let summary = critic(&art, None).unwrap();
        assert!(
            summary.contains(
                "`test-bottle`: 2 measured (0 pass, 2 report, 0 fail), 0 already measured"
            ),
            "{summary}"
        );
        let after = std::fs::read_to_string(art.log("test-bottle")).unwrap();
        assert!(after.starts_with(&before), "the log only grew");
        let events = critic_events(&art);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].text("file"), Some("v000.png"));
        assert_eq!(events[1].text("file"), Some("v001.png"));
        assert_eq!(
            events[1].text("sha256"),
            Some(hex_digest(&flat(BLACK)).as_str())
        );
        assert_eq!(events[1].number("pure_black"), Some(1.0));
        // The test bible's proposed rule against pure black reports; it can't fail.
        let black = "report palette.no_pure_black: 100.00% of the image is pure black (#000000), which `palette.no_pure_black` rules out";
        assert!(events[1].texts("findings").unwrap().contains(&black));
        assert!(!events[0].texts("findings").unwrap().contains(&black));

        // A second pass has nothing to add, for the whole folder or for the one recipe.
        let summary = critic(&art, Some("test-bottle")).unwrap();
        assert!(
            summary.contains("`test-bottle`: 0 measured, 2 already measured"),
            "{summary}"
        );
        assert_eq!(
            std::fs::read_to_string(art.log("test-bottle")).unwrap(),
            after
        );

        // The bible changes: every file is measured again under the new rules, beside the old.
        let allowed = swap(
            MINIMAL,
            "no_pure_black = ",
            "no_pure_black = { value = false, status = \"proposed\", check = \"pixel\" }",
        );
        put(&art, "bible.toml", allowed.as_bytes());
        let summary = critic(&art, None).unwrap();
        assert!(summary.contains("2 measured"), "{summary}");
        let events = critic_events(&art);
        assert_eq!(events.len(), 4);
        assert_ne!(events[3].text("bible_hash"), events[1].text("bible_hash"));
        assert!(
            !events[3]
                .texts("findings")
                .unwrap()
                .iter()
                .any(|l| l.contains("pure black"))
        );
        assert!(
            std::fs::read_to_string(art.log("test-bottle"))
                .unwrap()
                .starts_with(&after)
        );
    }

    /// The bottle's recipe with a colour target of the test's grey, wanting `share` of it.
    pub(crate) fn grey_target(share: &str) -> String {
        format!(
            "{BOTTLE}\n[colour_target]\ncolours = [{{ l = 0.5999, a = 0.0, b = 0.0 }}]\nnear = 0.01\nshare = {share}\n"
        )
    }

    #[test]
    fn a_recipes_colour_target_is_measured_once_and_again_when_it_changes() {
        // `DECISIONS.md`, 2026-11-15, "Track G, M15's colour target: the details".
        let art = art("colour");
        add_variant(&art, 0, &flat(GREY));
        add_variant(&art, 1, &flat(BLACK));
        // Without a target, nothing is measured for colour.
        critic(&art, None).unwrap();
        assert_eq!(events_of(&art, "colour").len(), 0);
        let pixel = critic_events(&art).len();

        put(
            &art,
            "recipes/prop/test-bottle.recipe.toml",
            grey_target("0.5").as_bytes(),
        );
        let summary = critic(&art, None).unwrap();
        assert!(summary.contains("`test-bottle`: 2 measured"), "{summary}");
        // Only the colour critic was new.
        assert_eq!(critic_events(&art).len(), pixel);
        let colour = events_of(&art, "colour");
        assert_eq!(colour.len(), 2);
        let target = Recipe::parse(&grey_target("0.5"))
            .unwrap()
            .colour_target
            .unwrap();
        let stamp = engine_agent::critic::colour_stamp(&target);
        for event in &colour {
            assert_eq!(event.integer("version"), Some(1));
            // It ranks; it never fails or reports.
            assert_eq!(event.text("outcome"), Some("pass"));
            assert!(event.texts("findings").unwrap_or_default().is_empty());
            assert_eq!(event.text("target_stamp"), Some(stamp.as_str()));
            assert_eq!(event.number("avoided"), None);
        }
        assert_eq!(colour[0].text("file"), Some("v000.png"));
        assert_eq!(colour[0].number("share"), Some(1.0));
        assert_eq!(colour[0].number("score"), Some(1.0));
        assert_eq!(colour[1].number("share"), Some(0.0));

        // Once is enough.
        let summary = critic(&art, None).unwrap();
        assert!(
            summary.contains("`test-bottle`: 0 measured, 2 already measured"),
            "{summary}"
        );
        // A changed target is measured again, beside the old.
        put(
            &art,
            "recipes/prop/test-bottle.recipe.toml",
            grey_target("0.7").as_bytes(),
        );
        critic(&art, None).unwrap();
        let colour = events_of(&art, "colour");
        assert_eq!(colour.len(), 4);
        assert_ne!(colour[2].text("target_stamp"), Some(stamp.as_str()));
        assert_eq!(critic_events(&art).len(), pixel);
    }

    #[test]
    fn a_run_measures_each_file_against_its_colour_target() {
        let art = art("colour-run");
        let recipe = swap(&grey_target("0.5"), "seed = 7", "seed = 7\ngpu_seconds = 1");
        put(
            &art,
            "recipes/prop/test-bottle.recipe.toml",
            recipe.as_bytes(),
        );
        let (client, _) = two_second_jobs();
        run(&art, "test-bottle", &options(&client.base())).unwrap();
        let colour = events_of(&art, "colour");
        assert_eq!(colour.len(), 1);
        assert_eq!(colour[0].text("file"), Some("v000.png"));
        assert!(colour[0].number("score").is_some());
        // So `asset-critic` has nothing to add.
        let summary = critic(&art, None).unwrap();
        assert!(
            summary.contains("`test-bottle`: 0 measured, 1 already measured"),
            "{summary}"
        );
    }

    #[test]
    fn asset_critic_says_which_recipes_it_cannot_measure() {
        let art = art("critic-which");
        // No recipe has run: there is nothing to measure, and that is not a fault.
        let summary = critic(&art, None).unwrap();
        assert!(summary.contains("no variants to measure"), "{summary}");
        let error = critic(&art, Some("test-missing")).unwrap_err();
        assert!(
            error.starts_with("no recipe has the id `test-missing` under "),
            "{error}"
        );
        // A code recipe's renders are measured too (Nov 12); with none recorded, nothing is.
        let summary = critic(&art, Some("test-lamp")).unwrap();
        assert!(summary.contains("no variants to measure"), "{summary}");
        // Variants with no log beside them can't be tied to a run.
        put(&art, "variants/test-bottle/v000.png", &flat(GREY));
        let error = critic(&art, None).unwrap_err();
        assert!(
            error.contains("test-bottle.prov.toml: the variants here have no provenance log"),
            "{error}"
        );
    }

    #[test]
    fn asset_critic_measures_only_the_files_a_run_recorded() {
        let art = art("critic-faults");
        // Variant 0 was changed after its run, variant 2 isn't an image the engine can read,
        // v007.png was never generated, and variant 3 is as its run left it.
        add_variant(&art, 0, &flat(GREY));
        put(&art, "variants/test-bottle/v000.png", &flat(BLACK));
        add_variant(&art, 2, b"not a png");
        put(&art, "variants/test-bottle/v007.png", &flat(GREY));
        add_variant(&art, 3, &flat(GREY));

        let error = critic(&art, None).unwrap_err();
        let has = |part: &str| error.contains(part);
        assert!(
            has("v000.png: this isn't the file its log says was generated"),
            "{error}"
        );
        assert!(has("v002.png: "), "{error}");
        assert!(
            has("v007.png: the log has no `generated` event for this file"),
            "{error}"
        );
        assert!(
            has("`test-bottle`: 1 measured (0 pass, 1 report, 0 fail), 0 already measured"),
            "{error}"
        );
        assert!(has("3 problem(s)"), "{error}");
        // The good one was still written.
        let events = critic_events(&art);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].text("file"), Some("v003.png"));
    }

    // -----------------------------------------------------------------------------------------
    // Sound through the asset commands (`DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the
    // asset pipeline", Q22; 2026-11-11, "Track G, M15 generated sound arrives as FLAC").
    // -----------------------------------------------------------------------------------------

    const CHIME: &str =
        include_str!("../../engine/agent/tests/fixtures/recipes/test-chime.recipe.toml");
    const SOUND_WORKFLOW: &[u8] =
        include_bytes!("../../engine/agent/tests/fixtures/recipes/templates/sound.api.json");
    /// Half a second of two channels at 22.05 kHz, as the dev box's ComfyUI saved it.
    const TONES_FLAC: &[u8] =
        include_bytes!("../../engine/audio-decode/tests/fixtures/audio/tones.flac");
    const TONES_WAV: &[u8] =
        include_bytes!("../../engine/audio-decode/tests/fixtures/audio/tones.wav");

    /// [`art`] with the sound recipe and its workflow template beside the others.
    fn sound_art(name: &str) -> Art {
        let art = art(name);
        put(&art, "templates/sound.api.json", SOUND_WORKFLOW);
        put(
            &art,
            "recipes/prop/test-chime.recipe.toml",
            CHIME.as_bytes(),
        );
        art
    }

    /// A stand-in ComfyUI whose jobs each report two seconds, so a one-second budget is one
    /// job, and hand back `file` from their save node.
    fn a_job_that_makes(file: &'static [u8]) -> (Client, crate::comfy_runner::tests::Log) {
        stand_in(move |line, _| {
            let done = HISTORY_DONE.replace("1794341992785", "1794341994773");
            assert_ne!(done, HISTORY_DONE);
            match line {
                "GET /system_stats" => ("200 OK", SYSTEM_STATS.to_vec()),
                "POST /prompt" => ("200 OK", PROMPT_OK.to_vec()),
                l if l == format!("GET /history/{ID}") => ("200 OK", done.into_bytes()),
                l if l.starts_with("GET /view?") => ("200 OK", file.to_vec()),
                _ => ("404 Not Found", Vec::new()),
            }
        })
    }

    /// A `generated` event as a run writes it for the sound `bytes` saved as variant 0.
    fn generated_sound(bytes: &[u8]) -> String {
        let info = sound_info(bytes).unwrap();
        provenance::GeneratedSound {
            date: civil_date(20_401),
            variant: 0,
            file: &variant_file_as(0, 0, info.format),
            sha256: &hex_digest(bytes),
            seed: 11,
            gpu_seconds: 1.0,
            runner: "a test",
            workflow_sha256: &hex_digest(SOUND_WORKFLOW),
            prompt: "a small bell",
            negative: None,
            weights: &[],
            format: info.format,
            rate: info.rate,
            channels: info.channels,
            bits: info.bits,
            frames: info.frames,
        }
        .event()
    }

    /// Keeps the test sound as the chime's first master, as the contact sheet would leave it.
    fn keep_sound(art: &Art) {
        let recipe = Recipe::parse(CHIME).unwrap();
        let log = provenance::append(
            &provenance::header(&recipe, &Bible::parse(MINIMAL).unwrap()),
            &generated_sound(TONES_FLAC),
        );
        let log = provenance::append(
            &log,
            "[[event]]\nkind = \"selected\"\nactor = \"owner\"\ndate = \"2025-11-09\"\nvariant = 0\nsheet = \"bells\"\nmaster = \"test-chime-1.flac\"\n",
        );
        put(art, "masters/prop/test-chime-1.flac", TONES_FLAC);
        put(art, "masters/prop/test-chime.prov.toml", log.as_bytes());
    }

    #[test]
    fn a_sound_file_says_what_it_is() {
        assert_eq!(
            sound_info(TONES_FLAC),
            Ok(SoundInfo {
                format: "flac",
                rate: 22_050,
                channels: 2,
                bits: 16,
                frames: 11_025
            })
        );
        assert_eq!(
            sound_info(TONES_WAV),
            Ok(SoundInfo {
                format: "wav",
                rate: 22_050,
                channels: 2,
                bits: 16,
                frames: 11_025
            })
        );
        // ComfyUI can also save MP3 and Opus, which the engine doesn't read, and a picture
        // isn't a sound.
        for other in [&b"ID3\x04 an mp3"[..], b"OggS an opus file", VIEW_PNG] {
            let error = sound_info(other).unwrap_err();
            assert!(
                error.starts_with("not a sound the engine can read (it reads FLAC and WAV)"),
                "{error}"
            );
        }
    }

    #[test]
    fn a_variants_file_is_named_for_what_it_holds() {
        assert_eq!(variant_file_as(0, 0, "flac"), "v000.flac");
        assert_eq!(variant_file_as(12, 2, "wav"), "v012-2.wav");
        assert_eq!(variant_file_as(3, 0, "png"), variant_file(3, 0));
        // A variant's number is read with what the file holds.
        assert_eq!(variant_media("v003.flac"), Some((3, Media::Sound)));
        assert_eq!(variant_media("v003-1.wav"), Some((3, Media::Sound)));
        assert_eq!(variant_media("v003.png"), Some((3, Media::Picture)));
        assert_eq!(variant_media("v003.mp3"), None);
        assert_eq!(variant_media("v3x.flac"), None);
        // A rerun carries on after the sounds that wait, as it does after pictures.
        let art = sound_art("sound-names");
        put(&art, "variants/test-chime/v000.flac", b"an earlier sound");
        put(&art, "variants/test-chime/v006.wav", b"another");
        assert_eq!(next_variant(&art.variants("test-chime")), Ok(7));
        // A master's name is read the same way.
        assert_eq!(master_name("test-chime-1.flac"), Some(("test-chime", 1)));
        assert_eq!(master_name("test-chime-2.wav"), Some(("test-chime", 2)));
        assert_eq!(master_name("test-chime-1.mp3"), None);
    }

    #[test]
    fn a_run_of_an_audio_recipe_saves_its_sound_and_measures_its_level() {
        let art = sound_art("sound-run");
        let one_second = swap(CHIME, "seed = 11", "seed = 11\ngpu_seconds = 1");
        put(
            &art,
            "recipes/prop/test-chime.recipe.toml",
            one_second.as_bytes(),
        );
        let (client, sent) = a_job_that_makes(TONES_FLAC);

        let summary = run(&art, "test-chime", &options(&client.base())).unwrap();
        assert!(
            summary.starts_with("1 file(s) from 1 variant(s) of `test-chime` saved in "),
            "{summary}"
        );
        assert!(
            summary.contains("Critics: 1 file(s) measured (1 pass, 0 report, 0 fail)."),
            "{summary}"
        );
        let folder = art.variants("test-chime");
        assert_eq!(
            std::fs::read(folder.join("v000.flac")).unwrap(),
            TONES_FLAC,
            "the file is kept byte for byte"
        );
        let text = std::fs::read_to_string(art.log("test-chime")).unwrap();
        assert!(text.contains("\ndisclosure = \"sound\"\n"), "{text}");
        let written = provenance::Log::parse(&text).unwrap();
        assert_eq!(written.events.len(), 2, "the file, and its level");
        let event = &written.events[0];
        assert_eq!(event.kind, "generated");
        assert_eq!(event.text("file"), Some("v000.flac"));
        assert_eq!(event.text("sha256"), Some(hex_digest(TONES_FLAC).as_str()));
        assert_eq!(event.text("format"), Some("flac"));
        assert_eq!(
            (
                event.integer("rate"),
                event.integer("channels"),
                event.integer("bits"),
                event.integer("frames")
            ),
            (Some(22_050), Some(2), Some(16), Some(11_025))
        );
        assert_eq!(event.integer("width"), None);
        assert_eq!(
            event.text("prompt"),
            Some("a small bell struck once, dry, close")
        );
        // The level critic is the one critic a sound has. The test bible has no level rule, so
        // it records what it measured and passes.
        let level = &written.events[1];
        assert_eq!(
            (level.kind.as_str(), level.text("critic")),
            ("critic", Some("level"))
        );
        assert_eq!(level.text("file"), Some("v000.flac"));
        let loudness = level.number("loudness").unwrap();
        assert!((loudness + 6.30).abs() < 0.01, "{loudness}");
        assert!((level.number("seconds").unwrap() - 0.5).abs() < 1e-9);
        assert!(level.number("true_peak").is_some());
        // The job sent was the template with the recipe's length in its slot.
        let sent = sent.lock().unwrap();
        let (_, body) = sent
            .iter()
            .find(|(line, _)| line == "POST /prompt")
            .unwrap();
        let body = String::from_utf8_lossy(body);
        assert!(body.contains("\"seconds\":1.5"), "{body}");
    }

    #[test]
    fn a_run_does_not_save_a_file_that_is_not_what_its_recipe_makes() {
        // An audio recipe handed a picture.
        let art = sound_art("sound-wrong");
        let one_second = swap(CHIME, "seed = 11", "seed = 11\ngpu_seconds = 1");
        put(
            &art,
            "recipes/prop/test-chime.recipe.toml",
            one_second.as_bytes(),
        );
        let (client, _) = a_job_that_makes(VIEW_PNG);
        let error = run(&art, "test-chime", &options(&client.base())).unwrap_err();
        assert!(
            error.contains("Not saved: v000.flac")
                && error.contains("not a sound the engine can read"),
            "{error}"
        );
        assert!(error.ends_with("Nothing was saved."), "{error}");
        assert!(!art.variants("test-chime").join("v000.flac").exists());
        assert!(!art.log("test-chime").exists());
        // And an image recipe handed a sound.
        let one_second = swap(BOTTLE, "seed = 7", "seed = 7\ngpu_seconds = 1");
        put(
            &art,
            "recipes/prop/test-bottle.recipe.toml",
            one_second.as_bytes(),
        );
        let (client, _) = a_job_that_makes(TONES_FLAC);
        let error = run(&art, "test-bottle", &options(&client.base())).unwrap_err();
        assert!(
            error.contains("Not saved: v000.png")
                && error.contains("not a PNG the engine can read"),
            "{error}"
        );
    }

    #[test]
    fn asset_critic_measures_a_waiting_sound_once() {
        let art = sound_art("sound-critic");
        put(&art, "variants/test-chime/v000.flac", TONES_FLAC);
        let recipe = Recipe::parse(CHIME).unwrap();
        let log = provenance::append(
            &provenance::header(&recipe, &Bible::parse(MINIMAL).unwrap()),
            &generated_sound(TONES_FLAC),
        );
        put(
            &art,
            "variants/test-chime/test-chime.prov.toml",
            log.as_bytes(),
        );

        let summary = critic(&art, Some("test-chime")).unwrap();
        assert_eq!(
            summary,
            "`test-chime`: 1 measured (1 pass, 0 report, 0 fail), 0 already measured"
        );
        let text = std::fs::read_to_string(art.log("test-chime")).unwrap();
        let written = provenance::Log::parse(&text).unwrap();
        let critics: Vec<_> = written
            .events
            .iter()
            .filter(|e| e.kind == "critic")
            .map(|e| e.text("critic"))
            .collect();
        assert_eq!(
            critics,
            [Some("level")],
            "no picture's critic measures a sound"
        );
        assert_eq!(
            critic(&art, Some("test-chime")).unwrap(),
            "`test-chime`: 0 measured, 1 already measured"
        );
        // A sound that was changed after it was generated isn't measured.
        put(&art, "variants/test-chime/v000.flac", TONES_WAV);
        let error = critic(&art, Some("test-chime")).unwrap_err();
        assert!(
            error.contains("this isn't the file its log says was generated"),
            "{error}"
        );
    }

    #[test]
    fn a_level_rule_fails_a_sound_that_is_too_loud() {
        let art = sound_art("sound-rule");
        // The test sound reads -6.30 LUFS; an approved rule asks for -24 to -16.
        let ruled = format!(
            "{MINIMAL}\n[sound]\nloudness = {{ value = [-24.0, -16.0], status = \"approved\", check = \"sound\", decided = \"2026-11-11\", decision = \"A test decision\" }}\n"
        );
        put(&art, "bible.toml", ruled.as_bytes());
        put(&art, "variants/test-chime/v000.flac", TONES_FLAC);
        let recipe = Recipe::parse(CHIME).unwrap();
        let log = provenance::append(
            &provenance::header(&recipe, &Bible::parse(&ruled).unwrap()),
            &generated_sound(TONES_FLAC),
        );
        put(
            &art,
            "variants/test-chime/test-chime.prov.toml",
            log.as_bytes(),
        );
        let summary = critic(&art, Some("test-chime")).unwrap();
        assert_eq!(
            summary,
            "`test-chime`: 1 measured (0 pass, 0 report, 1 fail), 0 already measured"
        );
        let text = std::fs::read_to_string(art.log("test-chime")).unwrap();
        assert!(text.contains("fail sound.loudness: "), "{text}");
    }

    #[test]
    fn a_kept_sound_is_a_master_and_one_put_there_by_hand_is_not() {
        let art = sound_art("sound-master");
        keep_sound(&art);
        let loaded = load(&art).unwrap();
        // Kept sounds are listed apart from kept pictures, which are what a recipe may name as
        // its reference image.
        assert_eq!(loaded.sound_keepers, [hex_digest(TONES_FLAC)]);
        assert!(loaded.keepers.is_empty());
        assert_eq!(check(&art, None), [] as [String; 0]);
        // It is one of the game's masters, and no picture is compared with it: it is in nobody's
        // cast and in nobody's near-duplicate set.
        let all = cast_of(&art, &loaded).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(
            (all[0].name.as_str(), all[0].sound),
            ("test-chime-1.flac", true)
        );
        let bottle = Recipe::parse(BOTTLE).unwrap();
        let cast = Cast::of(&all, &bottle, &loaded.bible);
        assert!(cast.members.is_empty() && cast.kept.is_empty() && cast.grounds.is_empty());
        // A sound copied in by hand stops every command, as a picture does.
        put(&art, "masters/prop/test-chime-2.flac", TONES_FLAC);
        put(&art, "masters/prop/loose.wav", TONES_WAV);
        let problems = load(&art).unwrap_err();
        assert_eq!(problems.len(), 2, "{problems:#?}");
        assert!(
            problems[0].contains("loose.wav") && problems[0].contains("this file isn't one"),
            "{problems:#?}"
        );
        assert!(
            problems[1].contains("test-chime-2.flac")
                && problems[1].contains("no keep of the owner's"),
            "{problems:#?}"
        );
    }

    #[test]
    fn a_picture_recipe_cannot_take_a_kept_sound_as_its_reference() {
        let art = sound_art("sound-reference");
        keep_sound(&art);
        let with_reference = swap(
            &swap(
                BOTTLE,
                "height = 768",
                &format!("height = 768\nreference = \"{}\"", hex_digest(TONES_FLAC)),
            ),
            "height = { node",
            "height = { node = \"5\", input = \"height\" }\nreference = { node = \"12\", input = \"image\" }",
        );
        put(
            &art,
            "recipes/prop/test-bottle.recipe.toml",
            with_reference.as_bytes(),
        );
        let problems = check(&art, None);
        assert!(
            problems
                .iter()
                .any(|p| p.contains("test-bottle") && p.contains("reference")),
            "{problems:#?}"
        );
    }

    #[test]
    fn the_disclosure_draft_counts_a_kept_sound_as_sound() {
        let art = sound_art("sound-disclosure");
        keep_sound(&art);
        let text = disclosure(&art, false).unwrap();
        assert!(
            text.contains(
                "- 1 shipped file(s) from 1 recipe(s) were made with generative AI models: 1 sound."
            ),
            "{text}"
        );
        assert!(
            text.contains("| test-chime-1.flac | test-chime | sound | model |"),
            "{text}"
        );
    }

    #[test]
    fn calibration_takes_a_kept_sounds_level() {
        let art = sound_art("sound-calibrate");
        keep_sound(&art);
        // Unmeasured, it is named as such.
        let before = calibrate(&art, false, None).unwrap();
        assert!(before.contains("test-chime-1.flac"), "{before}");
        // Measured, its level is what the class's sound rules are proposed from. A fresh clone
        // has the masters and their logs but no variants, so the measure is put in that log.
        let log_path = art.master_log("prop", "test-chime");
        let log = std::fs::read_to_string(&log_path).unwrap();
        let bible = Bible::parse(MINIMAL).unwrap();
        let recipe = Recipe::parse(CHIME).unwrap();
        let file = Measure {
            variant: 0,
            file: "v000.flac",
            sha256: &hex_digest(TONES_FLAC),
            bytes: TONES_FLAC,
        };
        let (events, _) = measure(
            &bible,
            &recipe,
            &file,
            &[(LEVEL, LEVEL_VERSION)],
            &Cast::of(&[], &recipe, &bible),
            civil_date(20_401),
        )
        .unwrap();
        put(
            &art,
            "masters/prop/test-chime.prov.toml",
            provenance::append(&log, &events[0]).as_bytes(),
        );
        let after = calibrate(&art, false, None).unwrap();
        assert!(after.contains("loudness"), "{after}");
        assert!(after.contains("-6.3"), "{after}");
        assert!(after.contains("max_true_peak"), "{after}");
    }

    #[test]
    fn every_command_refuses_a_bible_that_fails_its_own_check() {
        // An approved rule must cite its decision. On Nov 11 the contact sheet server measured
        // sounds against an approved rule with no citation, because only `asset-check`
        // validated the bible; every command reads the folder through `load`, so it is checked
        // there.
        let art = art("uncited");
        let uncited = format!(
            "{MINIMAL}
[sound]
loudness = {{ value = [-24.0, -16.0], status = \"approved\", check = \"sound\" }}
"
        );
        put(&art, "bible.toml", uncited.as_bytes());
        let problems = load(&art).unwrap_err();
        assert_eq!(problems.len(), 1, "{problems:#?}");
        assert!(
            problems[0].contains("bible.toml: line ")
                && problems[0].contains("is approved but cites no decision"),
            "{problems:#?}"
        );
        assert!(
            critic(&art, None)
                .unwrap_err()
                .contains("cites no decision")
        );
        assert!(
            calibrate(&art, false, None)
                .unwrap_err()
                .contains("cites no decision")
        );
        assert!(
            disclosure(&art, false)
                .unwrap_err()
                .contains("cites no decision")
        );
        // asset-check reports it once, not twice.
        assert_eq!(check(&art, None).len(), 1);
        // With its citation it loads.
        let cited = uncited.replace(
            "status = \"approved\",",
            "status = \"approved\", decided = \"2026-11-11\", decision = \"A test decision\",",
        );
        put(&art, "bible.toml", cited.as_bytes());
        assert!(load(&art).is_ok());
    }

    // -----------------------------------------------------------------------------------------
    // Checking code-drawn assets (`DECISIONS.md`, 2026-11-12, "Track G, M15 checking code-drawn
    // assets"): notes while drafting, refused at packaging.
    // -----------------------------------------------------------------------------------------

    /// A code-drawn render of the lamp as the game's test helper records it: a `generated`
    /// event and the three picture-only critics' events, the pixel critic giving `outcome`.
    fn lamp_render(
        variant: u32,
        seed: u64,
        params: &str,
        uncommitted: bool,
        outcome: CriticOutcome,
    ) -> String {
        let sha = format!("{variant:064x}");
        let file = variant_file(variant, 0);
        let date = civil_date(20_404);
        let mut text = provenance::GeneratedCode {
            date,
            variant,
            file: &file,
            sha256: &sha,
            seed,
            function: "test_art::lamp",
            params,
            commit: "0123456789abcdef0123456789abcdef01234567",
            uncommitted,
            width: 32,
            height: 32,
            bits: 8,
            color: "rgba",
        }
        .event();
        let bible_hash = format!("{:016x}", Bible::parse(MINIMAL).unwrap().content_hash());
        for (critic, version) in [
            (PIXEL, PIXEL_VERSION),
            (HALO, HALO_VERSION),
            (GEOMETRY, GEOMETRY_VERSION),
        ] {
            let fails = [
                "fail palette.max_chroma: chroma reaches 0.3, above `palette.max_chroma`, 0.2"
                    .to_owned(),
            ];
            let failed = critic == PIXEL && outcome == CriticOutcome::Fail;
            text.push('\n');
            text.push_str(
                &CriticEvent {
                    date,
                    variant,
                    file: &file,
                    sha256: &sha,
                    critic,
                    version,
                    bible_hash: &bible_hash,
                    outcome: if failed { outcome } else { CriticOutcome::Pass },
                    measures: &[],
                    texts: &[],
                    findings: if failed { &fails } else { &[] },
                }
                .event(),
            );
        }
        text
    }

    const LAMP_PARAMS: &str =
        "{ arms = 3, glow = 0.5, label = \"east\", lit = true, rings = [1, 2] }";

    fn lamp_log(art: &Art, events: &[String]) {
        let recipe = Recipe::parse(LAMP).unwrap();
        let mut log = provenance::header(&recipe, &Bible::parse(MINIMAL).unwrap());
        for event in events {
            log = provenance::append(&log, event);
        }
        put(art, "masters/prop/test-lamp.prov.toml", log.as_bytes());
    }

    fn lamp_notes(art: &Art) -> Vec<String> {
        code_asset_findings(art, &load(art).unwrap())
    }

    #[test]
    fn a_code_recipe_with_no_log_is_noted_not_failed() {
        let art = art("code-none");
        let notes = lamp_notes(&art);
        assert_eq!(notes.len(), 1, "{notes:#?}");
        assert!(
            notes[0].starts_with("`test-lamp` is drawn in code and has no log yet"),
            "{notes:#?}"
        );
        // The folder's check still passes, and says it in a note.
        assert_eq!(check(&art, None), [] as [String; 0]);
        let said = Command::Check {
            art: art.root.clone(),
            exemplars: None,
        }
        .execute(&art.root, None)
        .unwrap();
        assert!(said.contains("no problems"), "{said}");
        assert!(
            said.contains("\nNote: `test-lamp` is drawn in code and has no log yet"),
            "{said}"
        );
    }

    #[test]
    fn a_render_of_the_recipe_as_it_is_that_passed_needs_no_note() {
        let art = art("code-good");
        lamp_log(
            &art,
            &[lamp_render(0, 3, LAMP_PARAMS, false, CriticOutcome::Pass)],
        );
        assert_eq!(lamp_notes(&art), [] as [String; 0]);
    }

    #[test]
    fn a_render_of_an_older_recipe_does_not_count() {
        let art = art("code-old");
        // Drawn with seed 2, and with other parameters; the recipe carries seed 3.
        lamp_log(
            &art,
            &[
                lamp_render(0, 2, LAMP_PARAMS, false, CriticOutcome::Pass),
                lamp_render(1, 3, "{ arms = 2 }", false, CriticOutcome::Pass),
            ],
        );
        let notes = lamp_notes(&art);
        assert_eq!(notes.len(), 1, "{notes:#?}");
        assert!(
            notes[0]
                .contains("has no render of the recipe as it is now (`test_art::lamp`, seed 3)"),
            "{notes:#?}"
        );
    }

    #[test]
    fn the_latest_render_failing_or_drawn_from_uncommitted_source_is_noted() {
        let art = art("code-fail");
        lamp_log(
            &art,
            &[
                lamp_render(0, 3, LAMP_PARAMS, false, CriticOutcome::Pass),
                lamp_render(1, 3, LAMP_PARAMS, true, CriticOutcome::Fail),
            ],
        );
        let notes = lamp_notes(&art);
        assert_eq!(notes.len(), 2, "{notes:#?}");
        assert!(
            notes[0].contains("latest render of the recipe as it is now (v001.png) failed the critics: palette.max_chroma"),
            "{notes:#?}"
        );
        assert!(
            notes[1].contains(
                "v001.png was drawn from source with uncommitted changes (commit 0123456789ab)"
            ),
            "{notes:#?}"
        );
    }

    #[test]
    fn a_seed_chosen_on_the_sheet_must_be_the_recipes() {
        let art = art("code-seed");
        let chosen = provenance::OwnerMark {
            date: civil_date(20_404),
            kind: provenance::OwnerKind::Selected,
            variant: 1,
            sheet: "lamps",
            master: None,
            seed: Some(9),
            note: None,
            over: None,
            subjects: &[],
        }
        .event();
        lamp_log(
            &art,
            &[
                lamp_render(0, 3, LAMP_PARAMS, false, CriticOutcome::Pass),
                chosen,
            ],
        );
        let notes = lamp_notes(&art);
        assert_eq!(notes.len(), 1, "{notes:#?}");
        assert!(
            notes[0].contains(
                "the seed chosen on the contact sheet is 9, and the recipe carries seed 3"
            ),
            "{notes:#?}"
        );
    }

    // -----------------------------------------------------------------------------------------
    // The ship gate (`DECISIONS.md`, 2026-11-10, Q35: a shipped model asset with no log or no
    // owner pick fails packaging; 2026-11-12, "Track G, M15 checking code-drawn assets": what
    // asset-check notes about code-drawn assets, packaging refuses).
    // -----------------------------------------------------------------------------------------

    #[test]
    fn art_ships_only_when_nothing_stops_it() {
        // The test-lamp is drawn in code and has no log yet: noted by asset-check, refused here.
        let art = art("ship-code");
        let error = ship_check(&art).unwrap_err();
        assert!(
            error.contains("`test-lamp` is drawn in code and has no log yet"),
            "{error}"
        );
        assert!(
            error.ends_with("1 thing(s) stop this art from shipping."),
            "{error}"
        );
        assert!(!art.root.join("disclosure.draft.md").exists());
        // Without it, the folder ships: a kept master, and the disclosure draft written beside
        // the art for the owner to edit and approve.
        std::fs::remove_file(art.recipes().join("prop/test-lamp.recipe.toml")).unwrap();
        put(&art, "masters/prop/test-bottle-1.png", VIEW_PNG);
        put(
            &art,
            "masters/prop/test-bottle.prov.toml",
            kept_log(BOTTLE, VIEW_PNG, "test-bottle-1.png").as_bytes(),
        );
        let said = ship_check(&art).unwrap();
        assert!(
            said.contains("ready to ship: 1 master(s), 0 code-drawn asset(s)"),
            "{said}"
        );
        assert!(art.root.join("disclosure.draft.md").is_file());
        // A master copied in by hand stops it, as it stops every command.
        put(&art, "masters/prop/test-bottle-2.png", VIEW_PNG);
        let error = ship_check(&art).unwrap_err();
        assert!(error.contains("test-bottle-2.png"), "{error}");
    }

    #[test]
    fn asset_ship_check_reads_its_folder() {
        assert_eq!(
            Command::parse_ship_check(&["art".to_owned()]),
            Ok(Command::ShipCheck { art: "art".into() })
        );
        assert!(Command::parse_ship_check(&[]).is_err());
        assert!(Command::parse_ship_check(&["a".to_owned(), "b".to_owned()]).is_err());
    }
}
