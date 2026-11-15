//! The web side of `check`: the pinned Chrome for Testing that runs browser tests, and the
//! demo's web build, checked against Safari 26 after `wasm-bindgen` (`DECISIONS.md`,
//! "Window host").

use std::path::{Path, PathBuf};
use std::process::Command;

/// The Chrome for Testing build the browser tests run in. It lives, unpacked, in the
/// git-ignored `tools/chrome-for-testing/<version>/`.
pub const CHROME_VERSION: &str = "156.0.8078.80";

/// The wasm-bindgen CLI must match the wasm-bindgen crate in `Cargo.lock`.
pub const WASM_BINDGEN_VERSION: &str = "0.2.130";

/// Chrome flags for the browser tests. The first three stop headless Chrome from throttling
/// animation frames, which the host's loop needs. The last two make WebGL run on SwiftShader,
/// the pinned software rasterizer for pixel goldens (`DECISIONS.md`, "Render foundation");
/// Chrome no longer falls back to it on its own.
pub const CHROME_ARGS: [&str; 4] = [
    "disable-background-timer-throttling",
    "disable-renderer-backgrounding",
    "disable-backgrounding-occluded-windows",
    "window-size=1280,800",
];

/// Chrome's flags forcing SwiftShader, for the WebGL2 run.
pub const SWIFTSHADER_ARGS: [&str; 2] = ["enable-unsafe-swiftshader", "use-angle=swiftshader"];

/// Which GPU a browser test run uses (`DECISIONS.md`, "3b-P step 1 details"): SwiftShader's
/// WebGL2, or the machine's own GPU through WebGPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserGpu {
    SwiftShader,
    WebGpu,
}

/// Chrome for Testing's platform name for this machine.
pub fn platform() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", _) => "win64",
        ("macos", "aarch64") => "mac-arm64",
        ("macos", _) => "mac-x64",
        _ => "linux64",
    }
}

fn tools_dir(root: &Path) -> PathBuf {
    root.join("tools/chrome-for-testing").join(CHROME_VERSION)
}

/// Where the pinned Chrome and its chromedriver are under the repo root. The win64 layout was
/// checked on Oct 30; the Linux and macOS layouts are not confirmed.
pub fn chrome_paths(root: &Path, platform: &str) -> (PathBuf, PathBuf) {
    let dir = tools_dir(root);
    let exe = if platform == "win64" { ".exe" } else { "" };
    let chrome = if platform.starts_with("mac") {
        dir.join(format!(
            "chrome-{platform}/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing"
        ))
    } else {
        dir.join(format!("chrome-{platform}/chrome{exe}"))
    };
    let driver = dir.join(format!("chromedriver-{platform}/chromedriver{exe}"));
    (chrome, driver)
}

fn json_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The capabilities file wasm-bindgen-test-runner reads (`WASM_BINDGEN_TEST_WEBDRIVER_JSON`),
/// forcing SwiftShader for the WebGL2 run. The runner adds its own `headless` flag to these.
pub fn webdriver_json(chrome: &Path, gpu: BrowserGpu) -> String {
    let forced: &[&str] = match gpu {
        BrowserGpu::SwiftShader => &SWIFTSHADER_ARGS,
        BrowserGpu::WebGpu => &[],
    };
    let args: Vec<String> = CHROME_ARGS
        .iter()
        .chain(forced)
        .map(|a| json_string(a))
        .collect();
    format!(
        r#"{{"goog:chromeOptions":{{"binary":{},"args":[{}]}}}}"#,
        json_string(&chrome.to_string_lossy()),
        args.join(",")
    )
}

/// Where a run's capabilities file goes.
pub fn webdriver_path(root: &Path, gpu: BrowserGpu) -> std::path::PathBuf {
    match gpu {
        BrowserGpu::SwiftShader => root.join("target/webdriver.json"),
        BrowserGpu::WebGpu => root.join("target/webdriver-webgpu.json"),
    }
}

/// What a WebGPU run adds: the tests built for WebGPU (`engine_testkit::pixels::browser_webgpu`),
/// in their own target folder so the two runs don't rebuild each other's tests.
pub fn gpu_env(root: &Path, gpu: BrowserGpu) -> Vec<(String, String)> {
    match gpu {
        BrowserGpu::SwiftShader => Vec::new(),
        BrowserGpu::WebGpu => vec![
            ("ENGINE_BROWSER_GPU".into(), "webgpu".into()),
            (
                "CARGO_TARGET_DIR".into(),
                root.join("target/webgpu").to_string_lossy().into_owned(),
            ),
        ],
    }
}

/// The environment for browser tests on `gpu`, after checking the pinned Chrome is unpacked
/// and writing the capabilities file into `target/`.
pub fn chrome_env(root: &Path, gpu: BrowserGpu) -> Result<Vec<(String, String)>, String> {
    let platform = platform();
    let (chrome, driver) = chrome_paths(root, platform);
    if !chrome.is_file() || !driver.is_file() {
        return Err(format!(
            "Chrome for Testing {CHROME_VERSION} is not unpacked in {dir}.\n\
             Download chrome-{platform}.zip and chromedriver-{platform}.zip from\n\
             https://storage.googleapis.com/chrome-for-testing-public/{CHROME_VERSION}/{platform}/\n\
             and unzip both there (docs/spec/host.md lists the win64 SHA-256 sums).",
            dir = tools_dir(root).display()
        ));
    }
    let json_path = webdriver_path(root, gpu);
    std::fs::create_dir_all(root.join("target")).map_err(|e| e.to_string())?;
    std::fs::write(&json_path, webdriver_json(&chrome, gpu))
        .map_err(|e| format!("{}: {e}", json_path.display()))?;
    let mut env = runner_env(&driver, &json_path);
    env.extend(gpu_env(root, gpu));
    Ok(env)
}

/// How long wasm-bindgen's runner waits for a whole test file, in seconds (its default is 20;
/// `DECISIONS.md`, "Browser test time"; raised from 120 at the 3b-P gate, when the bench page's
/// test reached 103 s on SwiftShader).
const WASM_TEST_TIMEOUT: u64 = 900;

/// The test runner's environment: the driver, its capabilities file and the time limit.
fn runner_env(driver: &Path, json: &Path) -> Vec<(String, String)> {
    vec![
        ("CHROMEDRIVER".into(), driver.to_string_lossy().into_owned()),
        (
            "WASM_BINDGEN_TEST_WEBDRIVER_JSON".into(),
            json.to_string_lossy().into_owned(),
        ),
        (
            "WASM_BINDGEN_TEST_TIMEOUT".into(),
            WASM_TEST_TIMEOUT.to_string(),
        ),
    ]
}

fn run(program: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("could not run {program}: {e}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(format!(
            "{program} {}:\n{}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        ))
    }
}

/// Where a web demo's build reads and writes: the crate's built `.wasm`, wasm-bindgen's output
/// folder, the crate's page, and the final `.wasm` the Safari gate checks.
#[derive(Debug, PartialEq)]
pub struct DemoFiles {
    pub built: PathBuf,
    pub out: PathBuf,
    pub page: PathBuf,
    pub final_wasm: PathBuf,
}

pub fn demo_files(root: &Path, package: &str) -> DemoFiles {
    let lib = package.replace('-', "_");
    let out = root.join(format!("target/{package}-web"));
    DemoFiles {
        built: root.join(format!("target/wasm32-unknown-unknown/release/{lib}.wasm")),
        page: root.join(format!("examples/{package}/web/index.html")),
        final_wasm: out.join(format!("{lib}_bg.wasm")),
        out,
    }
}

/// The itch.io upload's files (`DECISIONS.md`, "3b-P gate, itch.io packaging"), each name and
/// where it comes from: the start page as `index.html`, the look test's web bindings, and the
/// page's Wasm download bar (`loader.js`, track G, M16).
pub fn itch_files(root: &Path) -> Vec<(String, PathBuf)> {
    let files = demo_files(root, "look-test");
    vec![
        (
            "index.html".into(),
            root.join("examples/look-test/web/itch.html"),
        ),
        ("look_test.js".into(), files.out.join("look_test.js")),
        ("look_test_bg.wasm".into(), files.final_wasm),
        ("loader.js".into(), loader_js(root)),
    ]
}

/// The page's Wasm download bar, `loader.js`: one engine copy that every upload carries, the
/// look test's and a game's alike (track G, packaging a game outside the engine, step E1).
pub fn loader_js(root: &Path) -> PathBuf {
    root.join("engine/host/web/loader.js")
}

/// Where the itch.io upload is written.
pub fn itch_zip(root: &Path) -> PathBuf {
    root.join("target/itch/look-test.zip")
}

/// The first load's download budget in unpacked bytes: "first load at most 20 MB"
/// (`DECISIONS.md`, "Render foundation (Phase 3a)"), counted unpacked in 10^6-byte MB (track G;
/// confirmed Nov 9, "Track G wave 1, the builders' questions").
pub const FIRST_LOAD_BUDGET: u64 = 20_000_000;

/// The upload's unpacked total, or an error listing its files largest first when it is over
/// `budget` bytes. The look test's one check.
pub fn check_budget(files: &[(String, u64)], budget: u64) -> Result<u64, String> {
    check_budget_of("the upload", files, budget)
}

/// A game's two budgets in unpacked bytes (track G, packaging a game outside the engine, Q2):
/// the whole upload, and the first load (the page, `loader.js`, the bindings, the Wasm and the
/// packs of the groups loaded first). Both come from the game's package file.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "package-game uses it from step E8")
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budgets {
    pub whole: u64,
    pub first_load: u64,
}

/// What an upload adds up to, unpacked: all of it, and its first load.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "package-game uses it from step E8")
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BudgetTotals {
    pub whole: u64,
    pub first_load: u64,
}

/// The files of `upload` the first load downloads: every file but the packs in `later`, which
/// load in the background behind the title.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "package-game uses it from step E8")
)]
pub fn first_load_files(upload: &[(String, u64)], later: &[String]) -> Vec<(String, u64)> {
    upload
        .iter()
        .filter(|(name, _)| !later.contains(name))
        .cloned()
        .collect()
}

/// Checks `upload` against both `budgets`, with `later` the packs outside the first load. Each
/// budget it is over is named in the error, with its files largest first.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "package-game uses it from step E8")
)]
pub fn check_budgets(
    upload: &[(String, u64)],
    later: &[String],
    budgets: Budgets,
) -> Result<BudgetTotals, String> {
    let whole = check_budget_of("the whole upload", upload, budgets.whole);
    let first = first_load_files(upload, later);
    let first_load = check_budget_of("the first load", &first, budgets.first_load);
    match (whole, first_load) {
        (Ok(whole), Ok(first_load)) => Ok(BudgetTotals { whole, first_load }),
        (whole, first_load) => Err([whole.err(), first_load.err()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("\n")),
    }
}

/// `files`' unpacked total, or an error naming `what` and listing the files largest first when
/// it is over `budget` bytes.
fn check_budget_of(what: &str, files: &[(String, u64)], budget: u64) -> Result<u64, String> {
    let total: u64 = files.iter().map(|(_, size)| size).sum();
    if total <= budget {
        return Ok(total);
    }
    let mut largest: Vec<&(String, u64)> = files.iter().collect();
    largest.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let list: Vec<String> = largest
        .iter()
        .map(|(name, size)| format!("{name} {size}"))
        .collect();
    Err(format!(
        "{what} is {total} bytes unpacked, over its budget of {budget}: {}",
        list.join(", ")
    ))
}

/// Builds the look test's web demo, checks [`itch_files`] against [`FIRST_LOAD_BUDGET`], checks
/// the page's download bar reaches 100% in headless Chrome ([`crate::itch_page`]), and packs the
/// files into [`itch_zip`] as a stored zip; returns the zip's path and size.
pub fn package_itch(cargo: &str, root: &Path) -> Result<(PathBuf, usize), String> {
    build_demo(cargo, root, "look-test")?;
    let (chrome, _) = chrome_paths(root, platform());
    if !chrome.is_file() {
        return Err(format!(
            "Chrome for Testing {CHROME_VERSION} is not unpacked in {}: the page check needs it",
            tools_dir(root).display()
        ));
    }
    crate::itch_page::check_page(&chrome, itch_files(root), crate::itch_page::LOOK_TEST_QUERY)?;
    let mut contents = Vec::new();
    for (name, path) in itch_files(root) {
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        contents.push((name, bytes));
    }
    let sizes: Vec<(String, u64)> = contents
        .iter()
        .map(|(n, b)| (n.clone(), b.len() as u64))
        .collect();
    check_budget(&sizes, FIRST_LOAD_BUDGET)?;
    let entries: Vec<(&str, &[u8])> = contents
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_slice()))
        .collect();
    let zip = crate::zip::stored_zip(&entries)?;
    let out = itch_zip(root);
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(&out, &zip).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok((out, zip.len()))
}

/// Whether the installed wasm-bindgen CLI is [`WASM_BINDGEN_VERSION`], which the crate in
/// `Cargo.lock` must match: the engine's, or an outside game's.
pub fn check_wasm_bindgen_cli() -> Result<(), String> {
    let version = run("wasm-bindgen", &["--version"])?;
    if version.trim() != format!("wasm-bindgen {WASM_BINDGEN_VERSION}") {
        return Err(format!(
            "the wasm-bindgen CLI is {:?}; install {WASM_BINDGEN_VERSION} to match Cargo.lock",
            version.trim()
        ));
    }
    Ok(())
}

/// Builds `package`'s web demo: its library as release WebAssembly, then wasm-bindgen's web
/// bindings next to its page (`examples/<package>/web/index.html`). Returns the final `.wasm`.
pub fn build_demo(cargo: &str, root: &Path, package: &str) -> Result<PathBuf, String> {
    check_wasm_bindgen_cli()?;
    run(
        cargo,
        &[
            "build",
            "--package",
            package,
            "--lib",
            "--release",
            "--target",
            "wasm32-unknown-unknown",
        ],
    )?;
    let files = demo_files(root, package);
    run(
        "wasm-bindgen",
        &[
            "--target",
            "web",
            "--no-typescript",
            "--out-dir",
            &files.out.to_string_lossy(),
            &files.built.to_string_lossy(),
        ],
    )?;
    std::fs::copy(&files.page, files.out.join("index.html"))
        .map_err(|e| format!("{}: {e}", files.page.display()))?;
    Ok(files.final_wasm)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chrome_and_chromedriver_live_in_the_pinned_tools_folder() {
        let (chrome, driver) = chrome_paths(Path::new("/repo"), "win64");
        let base = Path::new("/repo/tools/chrome-for-testing").join(CHROME_VERSION);
        assert_eq!(chrome, base.join("chrome-win64/chrome.exe"));
        assert_eq!(driver, base.join("chromedriver-win64/chromedriver.exe"));
        let (chrome, driver) = chrome_paths(Path::new("/repo"), "linux64");
        assert_eq!(chrome, base.join("chrome-linux64/chrome"));
        assert_eq!(driver, base.join("chromedriver-linux64/chromedriver"));
    }

    #[test]
    fn this_machine_has_a_chrome_for_testing_platform() {
        assert!(["win64", "linux64", "mac-x64", "mac-arm64"].contains(&platform()));
    }

    #[test]
    fn the_capabilities_name_the_binary_and_the_unthrottling_flags() {
        for gpu in [BrowserGpu::SwiftShader, BrowserGpu::WebGpu] {
            let json = webdriver_json(Path::new(r"C:\tools\chrome.exe"), gpu);
            assert!(
                json.contains(r#""binary":"C:\\tools\\chrome.exe""#),
                "{json}"
            );
            for arg in CHROME_ARGS {
                assert!(json.contains(&format!("\"{arg}\"")), "{json}");
            }
            assert!(json.starts_with(r#"{"goog:chromeOptions":{"#), "{json}");
        }
    }

    #[test]
    fn swiftshader_is_forced_only_for_the_webgl2_run() {
        let chrome = Path::new("/c/chrome");
        let webgl2 = webdriver_json(chrome, BrowserGpu::SwiftShader);
        let webgpu = webdriver_json(chrome, BrowserGpu::WebGpu);
        for arg in SWIFTSHADER_ARGS {
            assert!(webgl2.contains(&format!("\"{arg}\"")), "{webgl2}");
            assert!(!webgpu.contains(arg), "{webgpu}");
        }
    }

    #[test]
    fn the_webgpu_run_builds_its_tests_for_webgpu_in_their_own_target_folder() {
        let root = Path::new("/repo");
        let get = |env: &[(String, String)], key: &str| {
            env.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
        };
        let webgl2 = gpu_env(root, BrowserGpu::SwiftShader);
        assert_eq!(get(&webgl2, "ENGINE_BROWSER_GPU"), None);
        assert_eq!(get(&webgl2, "CARGO_TARGET_DIR"), None);
        let webgpu = gpu_env(root, BrowserGpu::WebGpu);
        assert_eq!(
            get(&webgpu, "ENGINE_BROWSER_GPU").as_deref(),
            Some("webgpu")
        );
        assert_eq!(
            get(&webgpu, "CARGO_TARGET_DIR").map(std::path::PathBuf::from),
            Some(root.join("target/webgpu"))
        );
        assert_ne!(
            webdriver_path(root, BrowserGpu::SwiftShader),
            webdriver_path(root, BrowserGpu::WebGpu)
        );
    }

    #[test]
    fn the_itch_package_is_the_start_page_and_the_look_tests_bindings() {
        // `DECISIONS.md`, "3b-P gate, itch.io packaging".
        let files = itch_files(Path::new("/repo"));
        let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            [
                "index.html",
                "look_test.js",
                "look_test_bg.wasm",
                "loader.js"
            ]
        );
        assert_eq!(
            files[0].1,
            Path::new("/repo/examples/look-test/web/itch.html")
        );
        assert_eq!(
            files[1].1,
            Path::new("/repo/target/look-test-web/look_test.js")
        );
        assert_eq!(
            files[2].1,
            Path::new("/repo/target/look-test-web/look_test_bg.wasm")
        );
        // The page's Wasm download bar (track G, M16, Nov 9), from its one engine home, which
        // every game's upload shares (track G, packaging a game outside the engine, step E1).
        assert_eq!(files[3].1, Path::new("/repo/engine/host/web/loader.js"));
        assert_eq!(files[3].1, loader_js(Path::new("/repo")));
        assert_eq!(
            itch_zip(Path::new("/repo")),
            Path::new("/repo/target/itch/look-test.zip")
        );
    }

    #[test]
    fn the_download_bar_script_lives_in_the_engines_host_and_only_there() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let script = std::fs::read_to_string(loader_js(&root)).unwrap();
        assert!(
            script.contains("export async function loadWasm(init, url, bar)"),
            "the bar's entry point"
        );
        assert!(
            !root.join("examples/look-test/web/loader.js").exists(),
            "one copy, not two"
        );
    }

    #[test]
    fn the_start_page_offers_the_look_test_and_each_benchs_floor() {
        let page = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/look-test/web/itch.html"),
        )
        .unwrap();
        for query in ["?look", "?bench=phone", "?bench=deck", "?bench=desktop"] {
            assert!(page.contains(&format!("\"{query}\"")), "{query}");
        }
        assert!(page.contains("import('./look_test.js')"), "loads the build");
    }

    #[test]
    fn the_browser_tests_get_the_driver_their_capabilities_and_fifteen_minutes() {
        let env = runner_env(Path::new("/d/chromedriver"), Path::new("/t/webdriver.json"));
        let get = |key: &str| env.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
        assert_eq!(get("CHROMEDRIVER"), Some("/d/chromedriver"));
        assert_eq!(
            get("WASM_BINDGEN_TEST_WEBDRIVER_JSON"),
            Some("/t/webdriver.json")
        );
        assert_eq!(get("WASM_BINDGEN_TEST_TIMEOUT"), Some("900"));
    }

    #[test]
    fn a_web_demo_is_found_by_its_package_name() {
        let files = demo_files(Path::new("/repo"), "look-test");
        assert_eq!(
            files.built,
            Path::new("/repo/target/wasm32-unknown-unknown/release/look_test.wasm")
        );
        assert_eq!(files.out, Path::new("/repo/target/look-test-web"));
        assert_eq!(
            files.page,
            Path::new("/repo/examples/look-test/web/index.html")
        );
        assert_eq!(
            files.final_wasm,
            Path::new("/repo/target/look-test-web/look_test_bg.wasm")
        );
    }

    #[test]
    fn a_missing_chrome_says_where_to_get_it() {
        let error = chrome_env(Path::new("/no/such/repo"), BrowserGpu::SwiftShader).unwrap_err();
        assert!(error.contains(CHROME_VERSION), "{error}");
        assert!(
            error.contains("https://storage.googleapis.com/chrome-for-testing-public/"),
            "{error}"
        );
    }

    #[test]
    fn the_wasm_bindgen_pin_matches_cargo_lock() {
        let lock =
            std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../Cargo.lock"))
                .unwrap();
        let entry = format!("name = \"wasm-bindgen\"\nversion = \"{WASM_BINDGEN_VERSION}\"");
        assert!(lock.replace("\r\n", "\n").contains(&entry));
    }

    // The download budget (track G, M16: counted in unpacked bytes, checked by package-itch).

    #[test]
    fn an_upload_within_its_budget_passes() {
        let files = [
            ("index.html".to_string(), 1_000),
            ("game_bg.wasm".to_string(), 8_000_000),
        ];
        assert_eq!(check_budget(&files, 20_000_000), Ok(8_001_000));
        assert_eq!(
            check_budget(&files, 8_001_000),
            Ok(8_001_000),
            "exactly at it"
        );
    }

    #[test]
    fn an_over_budget_upload_fails_naming_its_largest_files() {
        let files = [
            ("index.html".to_string(), 1_000),
            ("title.pck".to_string(), 6_000_000),
            ("world.pck".to_string(), 15_000_000),
        ];
        let error = check_budget(&files, FIRST_LOAD_BUDGET).unwrap_err();
        assert!(error.contains("21001000 bytes unpacked"), "{error}");
        assert!(error.contains("20000000"), "{error}");
        let world = error.find("world.pck").unwrap();
        let title = error.find("title.pck").unwrap();
        assert!(world < title, "largest first: {error}");
    }

    #[test]
    fn the_first_load_budget_is_twenty_megabytes() {
        assert_eq!(FIRST_LOAD_BUDGET, 20_000_000);
    }

    // A game's two budgets (track G, packaging a game outside the engine, Q2: the whole upload
    // and the first load, both counted unpacked; step E3).

    fn game_upload() -> Vec<(String, u64)> {
        [
            ("index.html", 2_000),
            ("loader.js", 3_000),
            ("game.js", 50_000),
            ("game_bg.wasm", 9_000_000),
            ("title.pck", 4_000_000),
            ("world.pck", 30_000_000),
        ]
        .iter()
        .map(|(n, s)| (n.to_string(), *s))
        .collect()
    }

    const GAME_BUDGETS: Budgets = Budgets {
        whole: 50_000_000,
        first_load: 20_000_000,
    };

    #[test]
    fn the_first_load_is_everything_but_the_packs_loaded_in_the_background() {
        let first = first_load_files(&game_upload(), &["world.pck".to_string()]);
        let names: Vec<&str> = first.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            [
                "index.html",
                "loader.js",
                "game.js",
                "game_bg.wasm",
                "title.pck"
            ]
        );
        assert_eq!(
            first_load_files(&game_upload(), &[]).len(),
            6,
            "with no background packs, everything is the first load"
        );
    }

    #[test]
    fn an_upload_within_both_budgets_passes_with_both_totals() {
        let later = ["world.pck".to_string()];
        assert_eq!(
            check_budgets(&game_upload(), &later, GAME_BUDGETS),
            Ok(BudgetTotals {
                whole: 43_055_000,
                first_load: 13_055_000,
            })
        );
    }

    #[test]
    fn a_first_load_over_its_budget_fails_though_the_whole_fits() {
        let mut upload = game_upload();
        upload[4].1 = 12_000_000; // title.pck
        upload[5].1 = 20_000_000; // world.pck, so the whole upload is 41055000
        let error = check_budgets(&upload, &["world.pck".to_string()], GAME_BUDGETS).unwrap_err();
        assert!(
            error.contains("the first load is 21055000 bytes"),
            "{error}"
        );
        assert!(error.contains("20000000"), "{error}");
        assert!(!error.contains("the whole upload"), "{error}");
        assert!(
            !error.contains("world.pck"),
            "the first load's files only: {error}"
        );
    }

    #[test]
    fn a_whole_upload_over_its_budget_fails_though_the_first_load_fits() {
        let mut upload = game_upload();
        upload[5].1 = 45_000_000; // world.pck
        let error = check_budgets(&upload, &["world.pck".to_string()], GAME_BUDGETS).unwrap_err();
        assert!(
            error.contains("the whole upload is 58055000 bytes"),
            "{error}"
        );
        assert!(error.contains("50000000"), "{error}");
        assert!(!error.contains("the first load"), "{error}");
        let world = error.find("world.pck").unwrap();
        let wasm = error.find("game_bg.wasm").unwrap();
        assert!(world < wasm, "largest first: {error}");
    }

    #[test]
    fn both_budgets_failing_are_both_named() {
        let mut upload = game_upload();
        upload[3].1 = 25_000_000; // game_bg.wasm
        upload[5].1 = 45_000_000;
        let error = check_budgets(&upload, &["world.pck".to_string()], GAME_BUDGETS).unwrap_err();
        assert!(error.contains("the whole upload is"), "{error}");
        assert!(error.contains("the first load is"), "{error}");
    }

    #[test]
    fn the_look_tests_single_check_still_names_the_upload() {
        let files = [("look_test_bg.wasm".to_string(), 21_000_000)];
        let error = check_budget(&files, FIRST_LOAD_BUDGET).unwrap_err();
        assert!(
            error.starts_with("the upload is 21000000 bytes unpacked"),
            "{error}"
        );
    }
}
