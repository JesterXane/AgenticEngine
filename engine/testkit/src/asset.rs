//! The helper a game's test calls for its code-drawn assets (track G, M15).
//!
//! Decided in `DECISIONS.md`: 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q35 and Q36
//! (a code-drawn asset stays drawn at load; its log records the recipe, seed and source commit;
//! critics run on the test renderer's picture; it needs its log to ship and not a pick);
//! 2026-11-11, "Track G, M15 code-drawn assets, and what comes next" (the game's own tests render
//! the asset and hand the picture to an engine helper, which runs the critics and writes the log;
//! renders of several seeds go on the contact sheet; a record made from uncommitted source says
//! so); and 2026-11-12, "Track G, M15 where the code-drawn asset helper lives" (here).
//!
//! The game's test draws the asset with the engine's test renderer, once per seed it wants on the
//! sheet, and calls [`record_code_renders`] with the art folder, the recipe's id, the renders and
//! where its source came from ([`Source::from_git`]). Each render that is new is written to
//! `variants/<id>/v<n>.png`, gets a `generated` event, and is measured by the critics that need
//! only the picture (pixel, halo, geometry). The critics that compare it with the game's masters
//! (near-duplicate, cast, figure-ground) are the asset tools' to run. A render already recorded,
//! the same picture from the same seed, adds no variant, so a test that runs again leaves the
//! log as it was; but if the bible has changed since it was measured, the critics measure it
//! again under the bible as it is now.
//!
//! **Mine, not asked:** the log is written beside where the asset's masters would be,
//! `masters/<class>/<id>.prov.toml`, so it is committed with the game (the variants folder is
//! not); "already recorded" means the same seed and the same SHA-256; the source counts as having
//! changes when `git status --porcelain` prints anything; which critics run here.

use engine_agent::bible::{Bible, Date};
use engine_agent::critic::{
    GEOMETRY, GEOMETRY_VERSION, HALO, HALO_VERSION, PIXEL, PIXEL_VERSION, geometry_report,
    halo_stats, pixel_report,
};
use engine_agent::layers::Target;
use engine_agent::provenance::{self, CriticEvent, CriticOutcome, GeneratedCode, Log};
use engine_agent::recipe::{FILE_SUFFIX, Recipe};
use engine_core::sha256::hex_digest;
use engine_render::image::Image;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Where a render's drawing code came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// The commit, 40 hex digits.
    pub commit: String,
    /// Whether the working tree had changes no commit holds.
    pub uncommitted: bool,
}

impl Source {
    /// The commit checked out in the git repository holding `dir`, and whether it has changes.
    pub fn from_git(dir: &Path) -> Result<Source, String> {
        let git = |args: &[&str]| -> Result<String, String> {
            let out = Command::new("git")
                .arg("-C")
                .arg(dir)
                .args(args)
                .output()
                .map_err(|e| format!("git: {e}"))?;
            if !out.status.success() {
                return Err(format!(
                    "git {} in {}: {}",
                    args.join(" "),
                    dir.display(),
                    String::from_utf8_lossy(&out.stderr).trim()
                ));
            }
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        };
        let commit = git(&["rev-parse", "HEAD"])?.trim().to_owned();
        let uncommitted = !git(&["status", "--porcelain"])?.trim().is_empty();
        Ok(Source {
            commit,
            uncommitted,
        })
    }
}

/// One critic's reading of a render: its name, version, outcome, measures and finding lines.
type Reading<'a> = (
    &'a str,
    u32,
    CriticOutcome,
    Vec<(&'a str, f64)>,
    Vec<String>,
);

/// What [`record_code_renders`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recorded {
    /// The render files written, by name in the variants folder.
    pub added: Vec<String>,
    /// How many of the renders were already recorded.
    pub already: usize,
    /// The asset's log.
    pub log: PathBuf,
    /// How many renders the critics measured.
    pub measured: usize,
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The recipe with this id under `recipes/<class>/`.
fn find_recipe(art: &Path, id: &str) -> Result<Recipe, String> {
    let path = std::fs::read_dir(art.join("recipes"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|class| class.path().join(format!("{id}{FILE_SUFFIX}")))
        .find(|path| path.is_file())
        .ok_or_else(|| {
            format!(
                "no recipe has the id `{id}` under {}",
                art.join("recipes").display()
            )
        })?;
    Recipe::parse(&read(&path)?).map_err(|e| format!("{}: {e}", path.display()))
}

/// The number the next render takes: one past the highest `v<n>.png` in the folder.
fn next_variant(folder: &Path) -> u32 {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.strip_prefix('v')?
                .strip_suffix(".png")?
                .parse::<u32>()
                .ok()
        })
        .max()
        .map_or(0, |n| n + 1)
}

/// Records a code-drawn asset's renders, each with the seed it was drawn with, in the art folder
/// `art` (see the module's docs). Fails, in words, for an id that is no code recipe of the
/// folder, a bible that doesn't read or fails its own check, or a file that can't be written.
pub fn record_code_renders(
    art: &Path,
    id: &str,
    renders: &[(u64, &Image)],
    source: &Source,
    date: Date,
) -> Result<Recorded, String> {
    let recipe = find_recipe(art, id)?;
    let Some(code) = recipe.code() else {
        return Err(format!(
            "`{id}` is made by a model, not drawn in code: its variants come from `cargo xtask asset-run`"
        ));
    };
    let bible_path = art.join("bible.toml");
    let bible =
        Bible::parse(&read(&bible_path)?).map_err(|e| format!("{}: {e}", bible_path.display()))?;
    let failing: Vec<String> = bible
        .validate()
        .findings
        .into_iter()
        .filter(|finding| finding.outcome == engine_agent::check::Outcome::Fail)
        .map(|finding| {
            format!(
                "{}: line {}: {}",
                bible_path.display(),
                finding.line,
                finding.message
            )
        })
        .collect();
    if !failing.is_empty() {
        return Err(failing.join("\n"));
    }
    let bible_hash = format!("{:016x}", bible.content_hash());
    let target = Target {
        place: recipe.place.as_deref(),
        class: Some(&recipe.class),
        asset: Some(&recipe.id),
    };
    let log_path = art
        .join("masters")
        .join(&recipe.class)
        .join(provenance::file_name(id));
    let mut text = if log_path.is_file() {
        read(&log_path)?
    } else {
        provenance::header(&recipe, &bible)
    };
    let mut log = Log::parse(&text).map_err(|e| format!("{}: {e}", log_path.display()))?;
    let folder = art.join("variants").join(id);
    let params = code.params_text();
    let mut done = Recorded {
        added: Vec::new(),
        already: 0,
        log: log_path.clone(),
        measured: 0,
    };
    for &(seed, image) in renders {
        let png = image.encode_png()?;
        let sha256 = hex_digest(&png);
        let seed_text = seed.to_string();
        let known = log.events.iter().find(|e| {
            e.kind == "generated"
                && e.text("sha256") == Some(sha256.as_str())
                && e.text("seed") == Some(seed_text.as_str())
        });
        let (variant, file) = match known {
            Some(event) => {
                done.already += 1;
                // Already recorded: measured again only if the bible has changed since.
                let measured = log.events.iter().any(|e| {
                    e.kind == "critic"
                        && e.text("sha256") == Some(sha256.as_str())
                        && e.text("bible_hash") == Some(bible_hash.as_str())
                });
                if measured {
                    continue;
                }
                let variant = event
                    .integer("variant")
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or_else(|| {
                        format!("{}: a render with no variant number", log_path.display())
                    })?;
                let file = event.text("file").unwrap_or_default().to_owned();
                (variant, file)
            }
            None => (next_variant(&folder), String::new()),
        };
        let file = if known.is_some() {
            file
        } else {
            let file = format!("v{variant:03}.png");
            std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
            let path = folder.join(&file);
            std::fs::write(&path, &png).map_err(|e| format!("{}: {e}", path.display()))?;
            file
        };
        let new = known.is_none();
        let (width, height) = image.size();
        if new {
            text = provenance::append(
                &text,
                &GeneratedCode {
                    date,
                    variant,
                    file: &file,
                    sha256: &sha256,
                    seed,
                    function: &code.function,
                    params: &params,
                    commit: &source.commit,
                    uncommitted: source.uncommitted,
                    width,
                    height,
                    bits: 8,
                    color: "rgba",
                }
                .event(),
            );
        }
        // The critics that need only the picture.
        let pixel = pixel_report(&bible, &target, image.rgba())?;
        let halo = halo_stats(image.rgba(), image.size())?
            .map(|halo| halo.measures())
            .unwrap_or_default();
        let geometry = geometry_report(&bible, &target, image.rgba(), image.size())?;
        let readings: [Reading; 3] = [
            (
                PIXEL,
                PIXEL_VERSION,
                pixel.outcome(),
                pixel.measures(),
                pixel.finding_lines(),
            ),
            (HALO, HALO_VERSION, CriticOutcome::Pass, halo, Vec::new()),
            (
                GEOMETRY,
                GEOMETRY_VERSION,
                geometry.outcome(),
                geometry.measures(),
                geometry.finding_lines(),
            ),
        ];
        for (critic, version, outcome, measures, findings) in &readings {
            text = provenance::append(
                &text,
                &CriticEvent {
                    date,
                    variant,
                    file: &file,
                    sha256: &sha256,
                    critic,
                    version: *version,
                    bible_hash: &bible_hash,
                    outcome: *outcome,
                    measures,
                    texts: &[],
                    findings,
                }
                .event(),
            );
        }
        done.measured += 1;
        log = Log::parse(&text).map_err(|e| format!("{}: {e}", log_path.display()))?;
        if new {
            done.added.push(file);
        }
    }
    if done.measured > 0 {
        if let Some(parent) = log_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        std::fs::write(&log_path, &text).map_err(|e| format!("{}: {e}", log_path.display()))?;
    }
    Ok(done)
}
