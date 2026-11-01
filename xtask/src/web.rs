//! The web side of `check`: the pinned Chrome for Testing that runs browser tests, and the
//! demo's web build, checked against Safari 15.0 after `wasm-bindgen` (`DECISIONS.md`,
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
pub const CHROME_ARGS: [&str; 6] = [
    "disable-background-timer-throttling",
    "disable-renderer-backgrounding",
    "disable-backgrounding-occluded-windows",
    "window-size=1280,800",
    "enable-unsafe-swiftshader",
    "use-angle=swiftshader",
];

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

/// The capabilities file wasm-bindgen-test-runner reads (`WASM_BINDGEN_TEST_WEBDRIVER_JSON`).
/// The runner adds its own `headless` flag to these.
pub fn webdriver_json(chrome: &Path) -> String {
    let args: Vec<String> = CHROME_ARGS.iter().map(|a| json_string(a)).collect();
    format!(
        r#"{{"goog:chromeOptions":{{"binary":{},"args":[{}]}}}}"#,
        json_string(&chrome.to_string_lossy()),
        args.join(",")
    )
}

/// The environment for browser tests, after checking the pinned Chrome is unpacked and
/// writing the capabilities file into `target/`.
pub fn chrome_env(root: &Path) -> Result<Vec<(String, String)>, String> {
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
    let json_path = root.join("target/webdriver.json");
    std::fs::create_dir_all(root.join("target")).map_err(|e| e.to_string())?;
    std::fs::write(&json_path, webdriver_json(&chrome))
        .map_err(|e| format!("{}: {e}", json_path.display()))?;
    Ok(runner_env(&driver, &json_path))
}

/// How long wasm-bindgen's runner waits for a whole test file, in seconds (its default is 20;
/// `DECISIONS.md`, "Browser test time").
const WASM_TEST_TIMEOUT: u64 = 120;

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

/// Builds `package`'s web demo: its library as release WebAssembly, then wasm-bindgen's web
/// bindings next to its page (`examples/<package>/web/index.html`). Returns the final `.wasm`.
pub fn build_demo(cargo: &str, root: &Path, package: &str) -> Result<PathBuf, String> {
    let version = run("wasm-bindgen", &["--version"])?;
    if version.trim() != format!("wasm-bindgen {WASM_BINDGEN_VERSION}") {
        return Err(format!(
            "the wasm-bindgen CLI is {:?}; install {WASM_BINDGEN_VERSION} to match Cargo.lock",
            version.trim()
        ));
    }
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
        let json = webdriver_json(Path::new(r"C:\tools\chrome.exe"));
        assert!(
            json.contains(r#""binary":"C:\\tools\\chrome.exe""#),
            "{json}"
        );
        for arg in CHROME_ARGS {
            assert!(json.contains(&format!("\"{arg}\"")), "{json}");
        }
        assert!(json.starts_with(r#"{"goog:chromeOptions":{"#), "{json}");
    }

    #[test]
    fn the_browser_tests_get_the_driver_their_capabilities_and_two_minutes() {
        let env = runner_env(Path::new("/d/chromedriver"), Path::new("/t/webdriver.json"));
        let get = |key: &str| env.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
        assert_eq!(get("CHROMEDRIVER"), Some("/d/chromedriver"));
        assert_eq!(
            get("WASM_BINDGEN_TEST_WEBDRIVER_JSON"),
            Some("/t/webdriver.json")
        );
        assert_eq!(get("WASM_BINDGEN_TEST_TIMEOUT"), Some("120"));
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
        let error = chrome_env(Path::new("/no/such/repo")).unwrap_err();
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
}
