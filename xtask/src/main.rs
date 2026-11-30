//! Repo tasks, run with `cargo xtask <task>`.
//!
//! `check` is the full suite (CLAUDE.md rule 5): formatting, clippy and every crate's tests,
//! both natively and as WebAssembly (in Node, or in the pinned headless Chrome for browser
//! tests), then the Safari 26 WebAssembly gate on the test binaries and on the demo's web
//! build.

mod asset;
mod audiocpp_runner;
mod comfy_runner;
mod font;
// `package-game` (track G, packaging a game outside the engine).
mod game_package;
mod gi_reference;
// The asset pack format, from engine-host's own source file, so `package-game` writes packs with the
// engine's one copy of the code without xtask depending on the whole host (track G, packaging a game
// outside the engine, step E6).
#[path = "../../engine/host/src/pack.rs"]
#[allow(
    dead_code,
    reason = "xtask writes and checks packs; it reads no file by name"
)]
mod host_pack;
mod http;
mod itch_page;
// `upload-itch`: a package pushed to itch.io with the pinned butler (track G, Q8).
mod itch_upload;
#[cfg(test)]
mod lint_ban;
mod look_art;
mod pack;
mod pack_names;
mod parts;
mod pixel_art;
// `reach`: room ways proved by engine-reach (track D step 4).
mod reach;
// `rough`: what is still rough in a game (track D+Q step 6a).
mod rough;
mod safari;
// SHA-256 lives in engine-core (DECISIONS.md, 2026-11-12, "Track G, M15 where the code-drawn asset
// helper lives"), so the tools and the asset helper share one copy.
pub(crate) use engine_core::sha256;
mod sheet;
mod style;
mod syllables;
mod test_runner;
mod tools;
mod web;
mod web_threads;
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
    /// [`miri_args`]: the ECS crate's tests under Miri (`DECISIONS.md`, "ECS safety tools").
    Miri,
    /// The ECS executor's loom checks.
    Loom,
    /// The ECS's two web builds, run in the pinned Chrome.
    WebEcs,
    /// [`old_ecs_uses`]: no source names the deleted world or schedule (`DECISIONS.md`, "ECS Phase
    /// 6, the engine port").
    OldEcsBan,
}

#[derive(Debug, PartialEq, Eq)]
struct Step {
    name: &'static str,
    action: Action,
}

#[derive(Debug, PartialEq, Eq)]
enum Task {
    Check,
    /// Rooms' ways proved and reported (track D step 4; `DECISIONS.md`, 2026-11-30, "Track D step
    /// 4, the reach report").
    Reach(reach::Args),
    /// What is still rough in a game (track D+Q step 6a; `DECISIONS.md`, 2026-11-30, "Track D+Q
    /// step 6, the agent tools and the rough report").
    Rough {
        game: String,
    },
    /// An example's play binary on a play script ([`play_args`]; `DECISIONS.md`, 2026-11-30, "Track
    /// D+Q step 5, the play tool" and "Track D+Q, `cargo xtask play`'s first example").
    Play {
        example: String,
        script: String,
        out: Option<String>,
    },
    /// [`ecs_steps`]: the checks for a commit on the ECS track (`DECISIONS.md`, "ECS track scope").
    CheckEcs,
    /// The ECS crate's tests under Miri, which run at the end of a phase (`DECISIONS.md`, "ECS safety
    /// tools").
    MiriEcs,
    /// The ECS executor's loom checks (`DECISIONS.md`, "ECS executor").
    LoomEcs,
    /// The ECS's two web builds, run in the pinned Chrome (`DECISIONS.md`, "ECS on the web, step 8").
    WebEcs,
    /// The ECS crowd's two web builds, drawing in the pinned Chrome, saving what they drew in a folder.
    WebCrowd {
        folder: String,
    },
    /// The ECS Family tree's two web builds, drawing each stage in the pinned Chrome, saving what they
    /// drew in a folder.
    WebFamily {
        folder: String,
    },
    /// The ECS Rewind showcase's two web builds, drawing each stage in the pinned Chrome, saving what they
    /// drew in a folder.
    WebRewind {
        folder: String,
    },
    /// The ECS Agent at the wheel showcase's two web builds, drawing each stage in the pinned Chrome,
    /// saving what they drew in a folder.
    WebAgent {
        folder: String,
    },
    /// The ECS Change the game while it runs showcase's two web builds, drawing each stage.
    WebHotreload {
        folder: String,
    },
    /// Builds the hot reload showcase's systems library twice, v1 and v2, into `target/ecs-hotreload`.
    HotreloadLibs,
    /// The ECS benchmark suite in both web builds, in Chrome (`DECISIONS.md`, "ECS Phase 7 step 4").
    BenchEcsWeb(web_threads::BenchWeb),
    /// The sample game's two web builds, drawing the scripted playthrough's checkpoints.
    WebSample {
        folder: String,
    },
    /// The Living Minds showcase's web build, drawing its script's stills (`DECISIONS.md`,
    /// "Living Minds, the showcase's web build and the benchmark's village").
    WebMindsVillage {
        folder: String,
        /// The map's script's stills, not the plan's (`--map`; map build 8).
        map: bool,
        /// The routines demo's script's stills (`--routines`; `DECISIONS.md`, Nov 18, "A demo
        /// script of its own").
        routines: bool,
        /// Build 8's demo script's stills (`--gatherings`; `DECISIONS.md`, Nov 19, "build 8's
        /// demo document").
        gatherings: bool,
    },
    /// The Every target, every tier showcase's two web builds, drawing each scene at each size.
    WebScale {
        folder: String,
        only: Option<String>,
        /// Skips every 1M still, for a rerun where the 1M results are already known.
        skip_1m: bool,
    },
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
    /// [`syllables::run`]: cut a sung recipe's kept masters into syllables (3d step 9).
    AssetCut(syllables::Cut),
    /// [`parts::run`]: cut a kept master into its rig's parts (the bar test, step 3).
    AssetParts {
        art: String,
        rig: String,
    },
    /// [`sheet::pick`]: the builder's pick of a variant as a master, where the owner handed the
    /// choice over.
    AssetPick {
        art: String,
        recipe: String,
        variant: u32,
        why: String,
    },
    /// [`pack::trait_18`]: checklist trait 18's frame budget (3c-A gate).
    FrameBudget,
    /// [`look_art::run`]: the look test's art, painted and packed.
    GenLookArt,
    /// [`pixel_art::run`]: the pixel-camera example's masters reduced to pixel art.
    GenPixelArt,
    /// The timing harness: `look-test-bench` in release with these arguments.
    Bench(Vec<String>),
    /// `ecs-compare` in release with these arguments (`DECISIONS.md`, "ECS benchmarks").
    BenchEcs(Vec<String>),
    /// `minds-bench` in release with these arguments, and with its `gpu` feature if asked
    /// (`DECISIONS.md`, "Living Minds mind networks, step 14").
    BenchMinds {
        gpu: bool,
        args: Vec<String>,
    },
    /// Living Minds' benchmark in its web build, in Chrome (`DECISIONS.md`, "Living Minds mind
    /// networks, step 14").
    BenchMindsWeb(web_threads::BenchWeb),
    /// [`web::package_itch`]: the look test's web build as an itch.io upload.
    PackageItch,
    /// [`game_package::package_game`]: a game outside the engine, from its folder, as an itch.io
    /// upload (track G, packaging a game outside the engine).
    PackageGame {
        game: String,
        /// `--release`: the pinned engine, a clean tree and the confirmed checklist (step E9).
        release: bool,
    },
    /// [`itch_upload::upload_itch`]: a package pushed to the game's itch.io project and channel with
    /// the pinned butler (track G, packaging a game outside the engine, Q8).
    UploadItch {
        zip: String,
    },
    /// [`asset::Command::execute`]: the asset pipeline's `asset-check` and `asset-run`
    /// (track G, M15 wave 2).
    Asset(asset::Command),
    /// [`gi_reference::run`]: the 3b-GI CPU references (all, or `only` the one named), in
    /// release.
    GiReference {
        only: Option<String>,
    },
}

const USAGE: &str = "usage: cargo xtask check | cargo xtask test [--jobs <n>] [<cargo test options>] [-- <filters>] | cargo xtask check-ecs | cargo xtask miri-ecs | cargo xtask loom-ecs | cargo xtask web-ecs | cargo xtask web-crowd <folder> | cargo xtask web-family <folder> | cargo xtask web-rewind <folder> | cargo xtask web-agent <folder> | cargo xtask web-hotreload <folder> | cargo xtask hotreload-libs | cargo xtask web-sample <folder> | cargo xtask web-minds-village <folder> [--map | --routines | --gatherings] | cargo xtask web-scale <folder> [--only threaded|single] [--no-1m] | cargo xtask bench-ecs-web <folder> [--device <name>] [--rounds <n>] [--save] [--check] | cargo xtask fetch-tools | cargo xtask bench-ecs [--rounds <n>] [--save] [--check] [--device <name>] [--chunks] | cargo xtask bench-minds [--gpu] [--no-gpu] [--rounds <n>] [--steps <n>] [--save] [--check] [--device <name>] | cargo xtask bench-minds-web <folder> [--device <name>] [--rounds <n>] [--save] [--check] |                    cargo xtask bake-font [<font.ttf> <out-stem> [<chars.txt>]] |                      cargo xtask pack-atlas <manifest> <out dir> | cargo xtask frame-budget | cargo xtask gen-look-art | cargo xtask gen-pixel-art |                      cargo xtask bench [--floor desktop|deck|phone] [--device <key>]                      [--frames <warm-up> <measured>] [--runs <n>] [--save] [--compare <file>] |                      cargo xtask package-itch | cargo xtask package-game <game folder> [--release] | cargo xtask upload-itch <zip> | cargo xtask gi-reference [--only <name>] | cargo xtask asset-check <art folder> [--exemplars <folder>] | cargo xtask asset-run <art folder> <recipe id> [--comfy <url>] [--comfy-root <ComfyUI folder>] [--exemplars <folder>] | cargo xtask asset-sheet <art folder> [--port <n>] [--no-open] | cargo xtask asset-critic <art folder> [<recipe id>] | cargo xtask asset-calibrate <art folder> [--write] [--preview [<text>]] | cargo xtask asset-disclosure <art folder> [--write] | cargo xtask asset-ship-check <art folder> | cargo xtask asset-cut <art folder> <recipe id> [--bpm <n>] [--beats <n>] [--longest <ms>] | cargo xtask asset-parts <art folder> <rig id> | cargo xtask asset-pick <art folder> <recipe id> <variant> --why <text> | cargo xtask play <example> <script> [<out folder>]";

/// The cargo arguments that run Living Minds' benchmarks: the `minds-bench` crate in release,
/// with its `gpu` feature if asked, then the benchmark's own arguments.
fn minds_bench_command(gpu: bool, args: &[String]) -> Vec<String> {
    let mut command: Vec<String> = [
        "run",
        "--release",
        "-p",
        "minds-bench",
        "--bin",
        "bench-minds",
    ]
    .map(String::from)
    .to_vec();
    if gpu {
        command.extend(["--features", "gpu"].map(String::from));
    }
    command.push("--".to_owned());
    command.extend(args.iter().cloned());
    command
}

fn parse_task(args: &[String]) -> Result<Task, String> {
    match args {
        [task] if task == "check" => Ok(Task::Check),
        [task, rest @ ..] if task == "test" => Ok(Task::Test(rest.to_vec())),
        [task] if task == "check-ecs" => Ok(Task::CheckEcs),
        [task] if task == "miri-ecs" => Ok(Task::MiriEcs),
        [task] if task == "loom-ecs" => Ok(Task::LoomEcs),
        [task] if task == "web-ecs" => Ok(Task::WebEcs),
        [task, folder] if task == "web-crowd" => Ok(Task::WebCrowd {
            folder: folder.clone(),
        }),
        [task, folder] if task == "web-family" => Ok(Task::WebFamily {
            folder: folder.clone(),
        }),
        [task, folder] if task == "web-rewind" => Ok(Task::WebRewind {
            folder: folder.clone(),
        }),
        [task, folder] if task == "web-agent" => Ok(Task::WebAgent {
            folder: folder.clone(),
        }),
        [task, folder] if task == "web-hotreload" => Ok(Task::WebHotreload {
            folder: folder.clone(),
        }),
        [task] if task == "hotreload-libs" => Ok(Task::HotreloadLibs),
        [task, folder] if task == "web-sample" => Ok(Task::WebSample {
            folder: folder.clone(),
        }),
        [task, folder] if task == "web-minds-village" => Ok(Task::WebMindsVillage {
            folder: folder.clone(),
            map: false,
            routines: false,
            gatherings: false,
        }),
        [task, folder, flag]
            if task == "web-minds-village"
                && (flag == "--map" || flag == "--routines" || flag == "--gatherings") =>
        {
            Ok(Task::WebMindsVillage {
                folder: folder.clone(),
                map: flag == "--map",
                routines: flag == "--routines",
                gatherings: flag == "--gatherings",
            })
        }
        [task, folder, rest @ ..] if task == "web-scale" => {
            let mut only = None;
            let mut skip_1m = false;
            let mut flags = rest.iter();
            while let Some(flag) = flags.next() {
                match flag.as_str() {
                    "--only" => only = Some(flags.next().ok_or("--only takes a build")?.clone()),
                    "--no-1m" => skip_1m = true,
                    other => return Err(format!("unexpected {other}")),
                }
            }
            Ok(Task::WebScale {
                folder: folder.clone(),
                only,
                skip_1m,
            })
        }
        [task, rest @ ..] if task == "bench-ecs-web" => {
            web_threads::BenchWeb::parse(rest).map(Task::BenchEcsWeb)
        }
        [task, rest @ ..] if task == "reach" => reach::parse(rest).map(Task::Reach),
        [task, game] if task == "rough" => Ok(Task::Rough { game: game.clone() }),
        [task, example, script, rest @ ..] if task == "play" && rest.len() <= 1 => Ok(Task::Play {
            example: example.clone(),
            script: script.clone(),
            out: rest.first().cloned(),
        }),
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
        [task] if task == "frame-budget" => Ok(Task::FrameBudget),
        [task] if task == "gen-pixel-art" => Ok(Task::GenPixelArt),
        [task, rest @ ..] if task == "bench" => Ok(Task::Bench(rest.to_vec())),
        [task, rest @ ..] if task == "bench-ecs" => Ok(Task::BenchEcs(rest.to_vec())),
        [task, rest @ ..] if task == "bench-minds-web" => web_threads::BenchWeb::parse(rest)
            .map(Task::BenchMindsWeb)
            .map_err(|error| error.replace("bench-ecs-web", "bench-minds-web")),
        [task, rest @ ..] if task == "bench-minds" => Ok(Task::BenchMinds {
            gpu: rest.iter().any(|arg| arg == "--gpu"),
            args: rest.iter().filter(|arg| *arg != "--gpu").cloned().collect(),
        }),
        [task] if task == "package-itch" => Ok(Task::PackageItch),
        [task, game] if task == "package-game" => Ok(Task::PackageGame {
            game: game.clone(),
            release: false,
        }),
        [task, game, flag] if task == "package-game" && flag == "--release" => {
            Ok(Task::PackageGame {
                game: game.clone(),
                release: true,
            })
        }
        [task, zip] if task == "upload-itch" => Ok(Task::UploadItch { zip: zip.clone() }),
        [task, rest @ ..] if task == "asset-check" => {
            asset::Command::parse_check(rest).map(Task::Asset)
        }
        [task, rest @ ..] if task == "asset-run" => {
            asset::Command::parse_run(rest).map(Task::Asset)
        }
        [task, rest @ ..] if task == "asset-sheet" => {
            asset::Command::parse_sheet(rest).map(Task::Asset)
        }
        [task, rest @ ..] if task == "asset-critic" => {
            asset::Command::parse_critic(rest).map(Task::Asset)
        }
        [task, rest @ ..] if task == "asset-ship-check" => {
            asset::Command::parse_ship_check(rest).map(Task::Asset)
        }
        [task, rest @ ..] if task == "asset-disclosure" => {
            asset::Command::parse_disclosure(rest).map(Task::Asset)
        }
        [task, rest @ ..] if task == "asset-calibrate" => {
            asset::Command::parse_calibrate(rest).map(Task::Asset)
        }
        [task, rest @ ..] if task == "asset-cut" => syllables::Cut::parse(rest).map(Task::AssetCut),
        [task, art, rig] if task == "asset-parts" => Ok(Task::AssetParts {
            art: art.clone(),
            rig: rig.clone(),
        }),
        [task, art, recipe, variant, flag, why] if task == "asset-pick" && flag == "--why" => {
            Ok(Task::AssetPick {
                art: art.clone(),
                recipe: recipe.clone(),
                variant: variant
                    .parse()
                    .map_err(|_| format!("asset-pick: `{variant}` isn't a variant number"))?,
                why: why.clone(),
            })
        }
        [task, ..] if task == "asset-pick" => {
            Err("asset-pick takes the art folder, a recipe's id, a variant and --why <text>".into())
        }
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
        Step {
            name: "old ECS ban",
            action: Action::OldEcsBan,
        },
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
            action: Action::Tests(vec!["--package", "engine-render", "--no-default-features"]),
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
            name: "miri ecs",
            action: Action::Miri,
        },
        Step {
            name: "loom ecs",
            action: Action::Loom,
        },
        Step {
            name: "web ecs",
            action: Action::WebEcs,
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

/// The nightly used for Miri, since the pinned stable toolchain has no Miri component, and for the
/// threaded web build, since `-Zbuild-std` is nightly only (`DECISIONS.md`, "ECS on the web, step 8").
const MIRI_TOOLCHAIN: &str = "nightly-2026-11-01";

/// `cargo`'s arguments for the ECS executor's loom checks, as loom's docs set them out
/// (<https://docs.rs/loom/0.7.2/loom/>).
fn loom_args() -> [&'static str; 6] {
    [
        "test",
        "--package",
        "engine-ecs",
        "--test",
        "loom_executor",
        "--release",
    ]
}

/// `rustup`'s arguments for the ECS crate's tests under Miri.
fn miri_args() -> [&'static str; 7] {
    [
        "run",
        MIRI_TOOLCHAIN,
        "cargo",
        "miri",
        "test",
        "--package",
        "engine-ecs",
    ]
}

/// The checks for a commit on the ECS track: the ECS crate alone. Miri runs at the end of a phase.
fn ecs_steps() -> Vec<Step> {
    const ECS: [&str; 2] = ["--package", "engine-ecs"];
    // Formatted and linted with the ECS crate; its code runs in that crate's tests.
    const DERIVE: [&str; 2] = ["--package", "engine-ecs-derive"];
    const WASM: [&str; 2] = ["--target", "wasm32-unknown-unknown"];
    const DENY_WARNINGS: [&str; 3] = ["--", "-D", "warnings"];
    // The dev-only rewind ring (`DECISIONS.md`, "ECS rewind, step 9").
    // Named by its crate, since other packages share the command.
    const REWIND: [&str; 2] = ["--features", "engine-ecs/rewind"];
    // The agent API, native only, since its server is (`DECISIONS.md`, "ECS Phase 4 plan").
    const AGENT: [&str; 2] = ["--package", "engine-ecs-agent"];
    // Hot reload, native only too (`DECISIONS.md`, "ECS Phase 5 plan").
    const RELOAD: [&str; 2] = ["--package", "engine-reload"];
    let cargo = |name, parts: &[&[&'static str]]| Step {
        name,
        action: Action::Cargo(parts.concat()),
    };
    vec![
        cargo(
            "format ecs",
            &[&["fmt"], &ECS, &DERIVE, &AGENT, &RELOAD, &["--check"]],
        ),
        cargo(
            "clippy ecs native",
            &[
                &["clippy"],
                &ECS,
                &DERIVE,
                &AGENT,
                &RELOAD,
                &REWIND,
                &["--all-targets"],
                &DENY_WARNINGS,
            ],
        ),
        cargo(
            "clippy ecs wasm",
            &[&["clippy"], &ECS, &["--all-targets"], &WASM, &DENY_WARNINGS],
        ),
        cargo(
            "test ecs native",
            &[&["test"], &ECS, &AGENT, &RELOAD, &REWIND],
        ),
        cargo("test ecs wasm", &[&["test"], &ECS, &REWIND, &WASM]),
    ]
}

/// The hot reload showcase's systems library built twice, v1 and with the `v2` feature, each copied to
/// `target/ecs-hotreload/v1` or `v2` with the platform's library extension (`DECISIONS.md`, "ECS Phase 5
/// showcase, Change the game while it runs").
fn hotreload_libs() -> Result<(), String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = root().join("target/ecs-hotreload");
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let (prefix, extension) = if cfg!(windows) {
        ("", "dll")
    } else if cfg!(target_os = "macos") {
        ("lib", "dylib")
    } else {
        ("lib", "so")
    };
    let built = root()
        .join("target/release")
        .join(format!("{prefix}ecs_hotreload_systems.{extension}"));
    for (name, features) in [("v1", None), ("v2", Some("v2"))] {
        let mut command = std::process::Command::new(&cargo);
        command.current_dir(root()).args([
            "build",
            "--release",
            "--package",
            "ecs-hotreload-systems",
        ]);
        if let Some(features) = features {
            command.args(["--features", features]);
        }
        let status = command.status().map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("building {name}: {status}"));
        }
        let to = out.join(format!("{name}.{extension}"));
        std::fs::copy(&built, &to).map_err(|e| format!("{}: {e}", built.display()))?;
        eprintln!("{name}: {}", to.display());
    }
    Ok(())
}

/// The deleted modules' paths, built here so this file doesn't name them itself.
fn old_ecs_paths() -> [String; 2] {
    let core = "engine_core::";
    [format!("{core}world"), format!("{core}schedule")]
}

/// Whether a line of source names the deleted world or schedule.
fn names_old_ecs(line: &str) -> bool {
    old_ecs_paths().iter().any(|path| {
        line.match_indices(path.as_str()).any(|(at, _)| {
            // The path itself, not a longer name that starts with it.
            !line[at + path.len()..]
                .chars()
                .next()
                .is_some_and(|c| c.is_alphanumeric() || c == '_')
        })
    })
}

/// Every Rust source line under the repo's crates that names the deleted world or schedule
/// (`DECISIONS.md`, "ECS Phase 6, the engine port"), as (file, line number). Build output is skipped.
fn old_ecs_uses(root: &std::path::Path) -> Vec<(std::path::PathBuf, usize)> {
    let mut found = Vec::new();
    let mut folders: Vec<std::path::PathBuf> = ["engine", "examples", "xtask", "benches"]
        .iter()
        .map(|f| root.join(f))
        .collect();
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().is_some_and(|n| n != "target") {
                    folders.push(path);
                }
            } else if path.extension().is_some_and(|e| e == "rs")
                && let Ok(text) = std::fs::read_to_string(&path)
            {
                for (n, line) in text.lines().enumerate() {
                    if names_old_ecs(line) {
                        found.push((path.clone(), n + 1));
                    }
                }
            }
        }
    }
    found.sort();
    found
}

/// The repo root: this crate's parent folder.
fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask is inside the repo")
        .to_path_buf()
}

/// The examples with a play binary, `<example>-play` (`DECISIONS.md`, 2026-11-30, "Track D+Q,
/// `cargo xtask play`'s first example").
const PLAYABLE: [&str; 1] = ["controller-demo"];

/// The cargo arguments running `example`'s play binary on `script`, its frames written to `out` (the
/// binary's default if none); an example without one is refused, naming those with one.
fn play_args(example: &str, script: &str, out: Option<&str>) -> Result<Vec<String>, String> {
    if !PLAYABLE.contains(&example) {
        return Err(format!(
            "{example} has no play binary (these do: {})",
            PLAYABLE.join(", ")
        ));
    }
    let bin = format!("{example}-play");
    let mut args: Vec<String> = [
        "run",
        "--release",
        "-p",
        example,
        "--bin",
        &bin,
        "--",
        script,
    ]
    .map(String::from)
    .to_vec();
    args.extend(out.map(String::from));
    Ok(args)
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
        Action::Loom => {
            let args = loom_args();
            eprintln!(
                "==> {}: RUSTFLAGS=\"--cfg loom\" cargo {}",
                step.name,
                args.join(" ")
            );
            // In its own folder, since the flag rebuilds everything.
            let status = Command::new(cargo)
                .args(args)
                .env("RUSTFLAGS", "--cfg loom")
                .env("CARGO_TARGET_DIR", root().join("target").join("loom"))
                .status()
                .map_err(|e| format!("could not start cargo: {e}"))?;
            if status.success() {
                Ok(())
            } else {
                Err(status.to_string())
            }
        }
        Action::WebEcs => {
            eprintln!(
                "==> {}: the ECS's web builds, in the pinned Chrome",
                step.name
            );
            web_threads::run(cargo, &root(), MIRI_TOOLCHAIN)
        }
        Action::OldEcsBan => {
            eprintln!(
                "==> {}: no source names the deleted world or schedule",
                step.name
            );
            let found = old_ecs_uses(&root());
            if found.is_empty() {
                Ok(())
            } else {
                Err(found
                    .iter()
                    .map(|(path, line)| format!("{}:{line}", path.display()))
                    .collect::<Vec<_>>()
                    .join(", "))
            }
        }
        Action::Miri => {
            let args = miri_args();
            eprintln!("==> {}: rustup {}", step.name, args.join(" "));
            // Cargo sets these for the toolchain that started this task; Miri needs its own.
            let status = Command::new("rustup")
                .args(args)
                .env_remove("RUSTUP_TOOLCHAIN")
                .env_remove("CARGO")
                .env_remove("RUSTC")
                .status()
                .map_err(|e| {
                    format!(
                        "could not start rustup: {e}; install Miri with `rustup toolchain install \
                         {MIRI_TOOLCHAIN} --profile minimal --component miri,rust-src`"
                    )
                })?;
            if status.success() {
                Ok(())
            } else {
                Err(format!(
                    "{status}; if Miri is missing, run `rustup toolchain install {MIRI_TOOLCHAIN} \
                     --profile minimal --component miri,rust-src`"
                ))
            }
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
        Ok(Task::Play {
            example,
            script,
            out,
        }) => {
            let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
            let run = play_args(&example, &script, out.as_deref()).and_then(|args| {
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                run_cargo("play", &cargo, &args, &[])
            });
            match run {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("FAILED: play: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Task::Rough { game }) => match rough::report(std::path::Path::new(&game)) {
            Ok(text) => {
                print!("{text}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("FAILED: rough: {error}");
                ExitCode::FAILURE
            }
        },
        Ok(Task::Reach(args)) => match reach::run(&args) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::FAILURE,
            Err(error) => {
                eprintln!("FAILED: reach: {error}");
                ExitCode::FAILURE
            }
        },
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
        Ok(Task::CheckEcs) => run(&ecs_steps()),
        Ok(Task::MiriEcs) => run(&[Step {
            name: "miri ecs",
            action: Action::Miri,
        }]),
        Ok(Task::LoomEcs) => run(&[Step {
            name: "loom ecs",
            action: Action::Loom,
        }]),
        Ok(Task::WebEcs) => run(&[Step {
            name: "web ecs",
            action: Action::WebEcs,
        }]),
        Ok(Task::WebCrowd { folder }) => {
            let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
            match web_threads::run_crowd(
                &cargo,
                &root(),
                MIRI_TOOLCHAIN,
                std::path::Path::new(&folder),
            ) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("FAILED: web crowd: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Task::WebHotreload { folder }) => {
            let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
            match web_threads::run_hotreload(
                &cargo,
                &root(),
                MIRI_TOOLCHAIN,
                std::path::Path::new(&folder),
            ) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("FAILED: web hotreload: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Task::WebMindsVillage {
            folder,
            map,
            routines,
            gatherings,
        }) => {
            let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
            match web_threads::run_minds_village(
                &cargo,
                &root(),
                MIRI_TOOLCHAIN,
                std::path::Path::new(&folder),
                map,
                routines,
                gatherings,
            ) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("FAILED: web-minds-village: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Task::WebSample { folder }) => {
            let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
            match web_threads::run_sample(
                &cargo,
                &root(),
                MIRI_TOOLCHAIN,
                std::path::Path::new(&folder),
            ) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("FAILED: web-sample: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Task::WebScale {
            folder,
            only,
            skip_1m,
        }) => {
            let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
            match web_threads::run_scale(
                &cargo,
                &root(),
                MIRI_TOOLCHAIN,
                std::path::Path::new(&folder),
                only.as_deref(),
                skip_1m,
            ) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("FAILED: web-scale: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Task::BenchEcsWeb(asked)) => {
            let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
            match web_threads::run_bench(&cargo, &root(), MIRI_TOOLCHAIN, &asked) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("FAILED: bench-ecs-web: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Task::HotreloadLibs) => match hotreload_libs() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("FAILED: hotreload libs: {error}");
                ExitCode::FAILURE
            }
        },
        Ok(Task::WebAgent { folder }) => {
            let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
            match web_threads::run_agent(
                &cargo,
                &root(),
                MIRI_TOOLCHAIN,
                std::path::Path::new(&folder),
            ) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("FAILED: web agent: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Task::WebRewind { folder }) => {
            let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
            match web_threads::run_rewind(
                &cargo,
                &root(),
                MIRI_TOOLCHAIN,
                std::path::Path::new(&folder),
            ) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("FAILED: web rewind: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Task::WebFamily { folder }) => {
            let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
            match web_threads::run_family(
                &cargo,
                &root(),
                MIRI_TOOLCHAIN,
                std::path::Path::new(&folder),
            ) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("FAILED: web family: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Task::BenchEcs(args)) => {
            let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
            let manifest = root().join("benches/ecs-compare/Cargo.toml");
            let status = Command::new(cargo)
                .args(["run", "--release", "--manifest-path"])
                .arg(manifest)
                .env("CARGO_TARGET_DIR", root().join("target/ecs-compare"))
                .arg("--")
                .args(args)
                .status();
            match status {
                Ok(status) if status.success() => ExitCode::SUCCESS,
                Ok(status) => {
                    eprintln!("FAILED: bench-ecs: {status}");
                    ExitCode::FAILURE
                }
                Err(error) => {
                    eprintln!("FAILED: could not start cargo: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Task::BenchMindsWeb(asked)) => {
            let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
            match web_threads::run_minds_bench(&cargo, &root(), &asked) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("FAILED: bench-minds-web: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Task::BenchMinds { gpu, args }) => {
            let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
            let status = Command::new(cargo)
                .args(minds_bench_command(gpu, &args))
                .current_dir(root())
                .status();
            match status {
                Ok(status) if status.success() => ExitCode::SUCCESS,
                Ok(status) => {
                    eprintln!("FAILED: bench-minds: {status}");
                    ExitCode::FAILURE
                }
                Err(error) => {
                    eprintln!("FAILED: could not start cargo: {error}");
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
        Ok(Task::Asset(command)) => {
            let comfy_root = std::env::var(asset::COMFY_ROOT_VAR).ok();
            match command.execute(&root(), comfy_root.as_deref()) {
                Ok(text) => {
                    eprintln!("{text}");
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("FAILED: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Task::UploadItch { zip }) => {
            // The owner's butler login, or a CI key; neither is ever kept in the repo.
            let profile = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from);
            let api_key = std::env::var_os("BUTLER_API_KEY").is_some();
            match itch_upload::upload_itch(
                &root(),
                std::path::Path::new(&zip),
                profile.as_deref(),
                api_key,
            ) {
                Ok(said) => {
                    eprintln!("{said}");
                    eprintln!("Pushed {zip} to itch.io.");
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("FAILED: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Task::PackageGame { game, release }) => {
            match game_package::package_game(&root(), std::path::Path::new(&game), release) {
                Ok(done) => {
                    eprintln!("{}", done.gate);
                    for warning in &done.warnings {
                        eprintln!("before a release: {warning}");
                    }
                    eprintln!(
                        "Packed {} ({:.1} MB; {:.1} MB unpacked, {:.1} MB in the first load) for itch.io: upload it to a restricted draft as an HTML game.",
                        done.zip.display(),
                        done.zip_bytes as f64 / 1e6,
                        done.totals.whole as f64 / 1e6,
                        done.totals.first_load as f64 / 1e6
                    );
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
        Ok(Task::FrameBudget) => match pack::trait_18() {
            Ok(text) => {
                eprint!("{text}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("FAILED: {error}");
                ExitCode::FAILURE
            }
        },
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
        Ok(Task::GenPixelArt) => {
            let root = root();
            let (masters, out) = (
                root.join(pixel_art::MASTERS_DIR),
                root.join(pixel_art::OUT_DIR),
            );
            match pixel_art::run(&masters, &out) {
                Ok(files) => {
                    eprintln!("Made the pixel-camera art: {}.", files.join(", "));
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("FAILED: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Task::AssetParts { art, rig }) => {
            let date = asset::today().to_string();
            match parts::run(std::path::Path::new(&art), &rig, &date) {
                Ok(lines) => {
                    for line in lines {
                        eprintln!("{line}");
                    }
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("FAILED: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Task::AssetPick {
            art,
            recipe,
            variant,
            why,
        }) => {
            let art = asset::Art::new(std::path::PathBuf::from(art));
            match sheet::pick(&art, &recipe, variant, &why, asset::today()) {
                Ok(master) => {
                    eprintln!("variant {variant} of `{recipe}` picked as {master}");
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("FAILED: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Ok(Task::AssetCut(cut)) => match syllables::run(&cut) {
            Ok(lines) => {
                for line in lines {
                    eprintln!("{line}");
                }
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("FAILED: {error}");
                ExitCode::FAILURE
            }
        },
        Ok(Task::PackAtlas { manifest, out }) => {
            match pack::run(std::path::Path::new(&manifest), std::path::Path::new(&out)) {
                Ok(files) => {
                    eprintln!("Packed {manifest} into {out}: {}.", files.join(", "));
                    // The byte report (3c-A step 7).
                    let name = std::path::Path::new(&manifest)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or_default();
                    match pack::report(std::path::Path::new(&out), name) {
                        Ok(report) => {
                            eprint!("{}", report.to_text());
                            ExitCode::SUCCESS
                        }
                        Err(error) => {
                            eprintln!("FAILED: the byte report: {error}");
                            ExitCode::FAILURE
                        }
                    }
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
        assert!(matches!(
            parse_task(
                &[
                    "reach",
                    "--tuning",
                    "t.toml",
                    "--body",
                    "56x120",
                    "r.room.toml"
                ]
                .map(String::from)
            ),
            Ok(Task::Reach(_))
        ));
        assert!(parse_task(&[]).is_err());
        assert!(parse_task(&["deploy".into()]).is_err());
    }

    /// `cargo xtask play` (`DECISIONS.md`, 2026-11-30, "Track D+Q step 5, the play tool" and "Track D+Q,
    /// `cargo xtask play`'s first example"): an example's play binary on a script.
    #[test]
    fn play_runs_an_examples_play_binary() {
        let args = |a: &[&str]| parse_task(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        let task = args(&["play", "controller-demo", "s.play.toml"]);
        assert_eq!(
            task,
            Ok(Task::Play {
                example: "controller-demo".into(),
                script: "s.play.toml".into(),
                out: None,
            })
        );
        assert_eq!(
            play_args("controller-demo", "s.play.toml", Some("o")),
            Ok([
                "run",
                "--release",
                "-p",
                "controller-demo",
                "--bin",
                "controller-demo-play",
                "--",
                "s.play.toml",
                "o"
            ]
            .map(String::from)
            .to_vec())
        );
        let refused = play_args("rooms-demo", "s.play.toml", None).unwrap_err();
        assert!(refused.contains("controller-demo"), "{refused}");
        assert!(args(&["play", "controller-demo"]).is_err());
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
        assert_eq!(args(&["frame-budget"]), Ok(Task::FrameBudget));
        assert_eq!(args(&["gen-pixel-art"]), Ok(Task::GenPixelArt));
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
        // A game outside the engine, from its folder (track G, packaging a game outside the
        // engine, step E8).
        assert_eq!(
            args(&["package-game", "../harvest-1621"]),
            Ok(Task::PackageGame {
                game: "../harvest-1621".into(),
                release: false,
            })
        );
        // A release (step E9).
        assert_eq!(
            args(&["package-game", "../harvest-1621", "--release"]),
            Ok(Task::PackageGame {
                game: "../harvest-1621".into(),
                release: true,
            })
        );
        assert!(args(&["package-game", "../harvest-1621", "--draft"]).is_err());
        // The upload (Q8; the owner, Nov 15).
        assert_eq!(
            args(&["upload-itch", "target/itch/harvest-1621.zip"]),
            Ok(Task::UploadItch {
                zip: "target/itch/harvest-1621.zip".into()
            })
        );
        assert!(args(&["upload-itch"]).is_err());
        assert!(USAGE.contains("cargo xtask upload-itch <zip>"));
        assert!(
            args(&["package-game"]).is_err(),
            "it needs the game's folder"
        );
        assert!(USAGE.contains("cargo xtask package-game <game folder> [--release]"));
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
                // ECS Phase 6 step 7: the old world and schedule are banned before anything else.
                "old ECS ban",
                "format",
                "clippy native",
                "clippy wasm",
                "clippy without runtime text",
                "test native",
                "test without runtime text",
                "test wasm",
                "test wasm WebGPU",
                "miri ecs",
                "loom ecs",
                "web ecs",
                "safari gate",
                "web demo",
                "look test web"
            ]
        );
    }

    #[test]
    fn the_old_ecs_ban_finds_the_deleted_paths_and_nothing_else() {
        let [world, schedule] = old_ecs_paths();
        assert!(names_old_ecs(&format!("use {world}::{{Handle, World}};")));
        assert!(names_old_ecs(&format!(
            "let s: {schedule}::Schedule<S, I>;"
        )));
        assert!(!names_old_ecs(&format!("use {world}s::Other;")));
        assert!(!names_old_ecs("use engine_ecs::world::World;"));
        assert!(!names_old_ecs("use engine_core::scene::SceneStack;"));
    }

    #[test]
    fn check_runs_the_old_ecs_ban_first() {
        assert_eq!(check_steps()[0].action, Action::OldEcsBan);
    }

    #[test]
    fn the_asset_tasks_parse() {
        assert_eq!(
            parse_task(&["asset-check".into(), "../game/art".into()]),
            Ok(Task::Asset(asset::Command::Check {
                art: "../game/art".into(),
                exemplars: None,
            }))
        );
        assert_eq!(
            parse_task(&[
                "asset-run".into(),
                "../game/art".into(),
                "test-bottle".into(),
                "--comfy-root".into(),
                "C:/tools/ComfyUI".into(),
                "--comfy".into(),
                "http://127.0.0.1:8000".into(),
                "--exemplars".into(),
                "D:/exemplars".into(),
            ]),
            Ok(Task::Asset(asset::Command::Run {
                art: "../game/art".into(),
                id: "test-bottle".into(),
                comfy: Some("http://127.0.0.1:8000".into()),
                comfy_root: Some("C:/tools/ComfyUI".into()),
                exemplars: Some("D:/exemplars".into()),
            }))
        );
        assert_eq!(
            parse_task(&["asset-run".into(), "art".into()]),
            Err("asset-run takes the art folder and a recipe's id".into())
        );
        assert_eq!(
            parse_task(&["asset-sheet".into(), "art".into()]),
            Ok(Task::Asset(asset::Command::Sheet {
                art: "art".into(),
                port: sheet::DEFAULT_PORT,
                open: true,
            }))
        );
        assert_eq!(
            parse_task(&[
                "asset-sheet".into(),
                "art".into(),
                "--no-open".into(),
                "--port".into(),
                "9000".into()
            ]),
            Ok(Task::Asset(asset::Command::Sheet {
                art: "art".into(),
                port: 9000,
                open: false,
            }))
        );
        assert_eq!(
            parse_task(&["asset-sheet".into()]),
            Err("asset-sheet takes the art folder".into())
        );
        assert_eq!(
            parse_task(&["asset-critic".into(), "art".into()]),
            Ok(Task::Asset(asset::Command::Critic {
                art: "art".into(),
                id: None,
            }))
        );
        assert_eq!(
            parse_task(&[
                "asset-calibrate".into(),
                "art".into(),
                "--preview".into(),
                "sd35-large".into()
            ]),
            Ok(Task::Asset(asset::Command::Calibrate {
                art: "art".into(),
                write: false,
                preview: Some("sd35-large".into()),
            }))
        );
        assert_eq!(
            parse_task(&["asset-critic".into(), "art".into(), "roast-turkey".into()]),
            Ok(Task::Asset(asset::Command::Critic {
                art: "art".into(),
                id: Some("roast-turkey".into()),
            }))
        );
        assert_eq!(
            parse_task(&["asset-critic".into()]),
            Err(
                "asset-critic takes the art folder, and a recipe's id to measure only that one"
                    .into()
            )
        );
        assert_eq!(
            parse_task(&["asset-critic".into(), "art".into(), "a".into(), "b".into()]),
            Err(
                "asset-critic takes the art folder, and a recipe's id to measure only that one"
                    .into()
            )
        );
        assert_eq!(
            parse_task(&[
                "asset-sheet".into(),
                "art".into(),
                "--port".into(),
                "0".into()
            ]),
            Err("--port takes a number from 1 to 65535, not `0`".into())
        );
        assert_eq!(
            parse_task(&[
                "asset-sheet".into(),
                "art".into(),
                "--no-open".into(),
                "--no-open".into()
            ]),
            Err("--no-open is given twice".into())
        );
        assert_eq!(
            parse_task(&["asset-check".into()]),
            Err("asset-check takes the art folder".into())
        );
        assert_eq!(
            parse_task(&[
                "asset-check".into(),
                "art".into(),
                "--comfy".into(),
                "x".into()
            ]),
            Err("unexpected --comfy".into())
        );
        assert_eq!(
            parse_task(&[
                "asset-run".into(),
                "art".into(),
                "id".into(),
                "--comfy".into()
            ]),
            Err("--comfy takes a value".into())
        );
        assert_eq!(
            parse_task(&[
                "asset-run".into(),
                "art".into(),
                "id".into(),
                "--comfy".into(),
                "a".into(),
                "--comfy".into(),
                "b".into(),
            ]),
            Err("--comfy is given twice".into())
        );
    }

    #[test]
    fn the_hotreload_tasks_parse() {
        assert_eq!(
            parse_task(&["web-hotreload".into(), "out".into()]),
            Ok(Task::WebHotreload {
                folder: "out".into()
            })
        );
        assert_eq!(
            parse_task(&["hotreload-libs".into()]),
            Ok(Task::HotreloadLibs)
        );
    }

    #[test]
    fn the_agent_web_run_takes_a_folder() {
        assert_eq!(
            parse_task(&["web-agent".into(), "out".into()]),
            Ok(Task::WebAgent {
                folder: "out".into()
            })
        );
        assert!(parse_task(&["web-agent".into()]).is_err());
        assert_eq!(
            parse_task(&["web-minds-village".into(), "out".into()]),
            Ok(Task::WebMindsVillage {
                folder: "out".into(),
                map: false,
                routines: false,
                gatherings: false
            })
        );
        assert_eq!(
            parse_task(&["web-minds-village".into(), "out".into(), "--map".into()]),
            Ok(Task::WebMindsVillage {
                folder: "out".into(),
                map: true,
                routines: false,
                gatherings: false
            })
        );
        // The routines demo's script (DECISIONS.md, Nov 18, "A demo script of its own").
        assert_eq!(
            parse_task(&[
                "web-minds-village".into(),
                "out".into(),
                "--routines".into()
            ]),
            Ok(Task::WebMindsVillage {
                folder: "out".into(),
                map: false,
                routines: true,
                gatherings: false
            })
        );
        // Build 8's demo script (DECISIONS.md, Nov 19, "build 8's demo document").
        assert_eq!(
            parse_task(&[
                "web-minds-village".into(),
                "out".into(),
                "--gatherings".into()
            ]),
            Ok(Task::WebMindsVillage {
                folder: "out".into(),
                map: false,
                routines: false,
                gatherings: true
            })
        );
        assert!(parse_task(&["web-minds-village".into()]).is_err());
    }

    #[test]
    fn the_rewind_web_run_takes_a_folder() {
        assert_eq!(
            parse_task(&["web-rewind".into(), "out".into()]),
            Ok(Task::WebRewind {
                folder: "out".into()
            })
        );
        assert!(parse_task(&["web-rewind".into()]).is_err());
    }

    #[test]
    fn the_familys_web_run_takes_a_folder() {
        assert_eq!(
            parse_task(&["web-family".into(), "out".into()]),
            Ok(Task::WebFamily {
                folder: "out".into()
            })
        );
        assert!(parse_task(&["web-family".into()]).is_err());
    }

    #[test]
    fn the_crowds_web_run_takes_a_folder() {
        assert_eq!(
            parse_task(&["web-crowd".into(), "out".into()]),
            Ok(Task::WebCrowd {
                folder: "out".into()
            })
        );
        assert!(parse_task(&["web-crowd".into()]).is_err());
    }

    #[test]
    fn the_web_check_runs_on_its_own_and_in_the_full_suite() {
        assert_eq!(parse_task(&["web-ecs".into()]), Ok(Task::WebEcs));
        assert!(check_steps().iter().any(|s| s.action == Action::WebEcs));
        assert!(!ecs_steps().iter().any(|s| s.action == Action::WebEcs));
    }

    #[test]
    fn loom_runs_on_its_own_at_a_phases_end_and_in_the_full_suite() {
        assert_eq!(parse_task(&["loom-ecs".into()]), Ok(Task::LoomEcs));
        assert!(check_steps().iter().any(|s| s.action == Action::Loom));
        assert!(!ecs_steps().iter().any(|s| s.action == Action::Loom));
        assert!(
            loom_args().contains(&"--release"),
            "loom's docs recommend it"
        );
    }

    #[test]
    fn miri_runs_on_its_own_at_a_phases_end_and_in_the_full_suite() {
        assert_eq!(parse_task(&["miri-ecs".into()]), Ok(Task::MiriEcs));
        assert!(check_steps().iter().any(|s| s.action == Action::Miri));
        assert!(!ecs_steps().iter().any(|s| s.action == Action::Miri));
    }

    #[test]
    fn check_ecs_runs_only_the_ecs_crates_checks() {
        assert_eq!(parse_task(&["check-ecs".into()]), Ok(Task::CheckEcs));
        let steps = ecs_steps();
        let names: Vec<_> = steps.iter().map(|s| s.name).collect();
        assert_eq!(
            names,
            [
                "format ecs",
                "clippy ecs native",
                "clippy ecs wasm",
                "test ecs native",
                "test ecs wasm"
            ]
        );
        for step in &steps {
            match &step.action {
                Action::Cargo(args) => {
                    let at = args.iter().position(|a| *a == "--package").unwrap();
                    assert_eq!(args[at + 1], "engine-ecs", "{}", step.name);
                    assert!(!args.contains(&"--workspace"), "{}", step.name);
                    // The derive crate is formatted and linted with it; its code runs in the ECS
                    // crate's tests, native and Wasm (`DECISIONS.md`, "ECS derive, step 2").
                    let derive = args.contains(&"engine-ecs-derive");
                    let wants = matches!(step.name, "format ecs" | "clippy ecs native");
                    assert_eq!(derive, wants, "{}", step.name);
                    // The dev-only rewind ring is linted and tested; Wasm clippy runs without it, so
                    // the build without the feature is linted too (`DECISIONS.md`, "ECS rewind, step 9").
                    let rewind = args
                        .windows(2)
                        .any(|w| w == ["--features", "engine-ecs/rewind"]);
                    let wants = matches!(
                        step.name,
                        "clippy ecs native" | "test ecs native" | "test ecs wasm"
                    );
                    assert_eq!(rewind, wants, "{}", step.name);
                    // The agent crate is formatted, linted and tested natively with them.
                    let agent = args.contains(&"engine-ecs-agent");
                    let wants = matches!(
                        step.name,
                        "format ecs" | "clippy ecs native" | "test ecs native"
                    );
                    assert_eq!(agent, wants, "{}", step.name);
                    // So is the hot reload crate.
                    assert_eq!(args.contains(&"engine-reload"), wants, "{}", step.name);
                }
                other => panic!("{} runs {other:?}", step.name),
            }
        }
    }

    /// `--gpu` is the build's, the rest are the benchmark's.
    #[test]
    fn bench_minds_takes_gpu_for_itself_and_passes_the_rest_along() {
        assert_eq!(
            parse_task(&["bench-minds".into(), "--rounds".into(), "3".into()]),
            Ok(Task::BenchMinds {
                gpu: false,
                args: vec!["--rounds".into(), "3".into()]
            })
        );
        assert_eq!(
            parse_task(&["bench-minds".into(), "--save".into(), "--gpu".into()]),
            Ok(Task::BenchMinds {
                gpu: true,
                args: vec!["--save".into()]
            })
        );
        assert_eq!(
            minds_bench_command(true, &["--save".to_owned()]),
            [
                "run",
                "--release",
                "-p",
                "minds-bench",
                "--bin",
                "bench-minds",
                "--features",
                "gpu",
                "--",
                "--save"
            ]
        );
        assert_eq!(
            minds_bench_command(false, &[]),
            [
                "run",
                "--release",
                "-p",
                "minds-bench",
                "--bin",
                "bench-minds",
                "--"
            ]
        );
    }

    #[test]
    fn bench_minds_web_needs_a_folder_and_says_so_by_its_own_name() {
        assert_eq!(
            parse_task(&[
                "bench-minds-web".into(),
                "out".into(),
                "--rounds".into(),
                "3".into()
            ]),
            Ok(Task::BenchMindsWeb(web_threads::BenchWeb {
                folder: "out".into(),
                rounds: Some(3),
                ..Default::default()
            }))
        );
        let error = parse_task(&["bench-minds-web".into()]).unwrap_err();
        assert!(error.contains("bench-minds-web needs a folder"), "{error}");
    }

    #[test]
    fn bench_ecs_passes_its_arguments_along() {
        assert_eq!(
            parse_task(&["bench-ecs".into(), "--rounds".into(), "3".into()]),
            Ok(Task::BenchEcs(vec!["--rounds".into(), "3".into()]))
        );
        assert_eq!(
            parse_task(&["bench-ecs".into()]),
            Ok(Task::BenchEcs(vec![]))
        );
    }

    #[test]
    fn miri_runs_on_the_pinned_nightly_on_the_ecs_crate_only() {
        assert_eq!(MIRI_TOOLCHAIN, "nightly-2026-11-01");
        assert_eq!(
            miri_args(),
            [
                "run",
                "nightly-2026-11-01",
                "cargo",
                "miri",
                "test",
                "--package",
                "engine-ecs"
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
