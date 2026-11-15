//! `cargo xtask fetch-tools`: the pinned tools, downloaded into the git-ignored `tools/` folder and
//! checked against SHA-256 sums recorded here: the test-only ones (`DECISIONS.md`, "Pixel test
//! tools"), and itch.io's `butler` uploader, the owner's choice for uploading a game (track G,
//! packaging a game outside the engine, Q8, Nov 15). None of them ships with a game. Windows (win64) only for now; Linux comes with
//! hosted CI.

use crate::sha256;
use std::path::{Path, PathBuf};

/// What to take from an archive.
#[derive(Debug, PartialEq, Eq)]
pub enum Extract {
    /// These members, flattened into the tool's folder.
    Files(&'static [&'static str]),
    /// Everything, keeping the archive's folders.
    All,
}

/// One pinned download.
#[derive(Debug)]
pub struct Tool {
    pub name: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    /// The tool's folder under the repo root.
    pub dir: &'static str,
    pub extract: Extract,
    /// A file whose presence means the tool is installed (relative to `dir`).
    pub marker: &'static str,
}

/// Every tool `fetch-tools` installs. Hashes were recorded from the first download on
/// Oct 30, 2026 (the Chrome ones are also in `docs/spec/host.md`), butler's on Nov 15.
pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "WARP",
            url: "https://www.nuget.org/api/v2/package/Microsoft.Direct3D.WARP/1.0.20",
            sha256: "e5fe5de661ce98b58ef9cfb736e73c0a7a2623d3bbf5f14839b2d55566d87e40",
            dir: "tools/warp/1.0.20",
            extract: Extract::Files(&["build/native/bin/x64/d3d10warp.dll"]),
            marker: "d3d10warp.dll",
        },
        Tool {
            name: "Mesa lavapipe",
            url: "https://github.com/pal1000/mesa-dist-win/releases/download/26.1.3/mesa3d-26.1.3-release-msvc.7z",
            sha256: "6dd431f4620cea73970b13e3ffa94f721f2a3924306b8a4283c97648cdb6eb9c",
            dir: "tools/mesa/26.1.3",
            extract: Extract::Files(&["x64/vulkan_lvp.dll", "x64/lvp_icd.x86_64.json"]),
            marker: "lvp_icd.x86_64.json",
        },
        Tool {
            name: "Chrome for Testing",
            url: "https://storage.googleapis.com/chrome-for-testing-public/156.0.8078.80/win64/chrome-win64.zip",
            sha256: "16edb57d6107bf1c48a7c149b8d78b155fe614410093796dd72441fd6640540f",
            dir: "tools/chrome-for-testing/156.0.8078.80",
            extract: Extract::All,
            marker: "chrome-win64/chrome.exe",
        },
        Tool {
            name: "chromedriver",
            url: "https://storage.googleapis.com/chrome-for-testing-public/156.0.8078.80/win64/chromedriver-win64.zip",
            sha256: "d9e6ac0f49ead56069e4809384e21e024baaa924b6c8bfe0e593506499c57364",
            dir: "tools/chrome-for-testing/156.0.8078.80",
            extract: Extract::All,
            marker: "chromedriver-win64/chromedriver.exe",
        },
        // itch.io's uploader (Q8, Nov 15), from broth, the download host itch.io's butler docs
        // name for scripts ("Installing butler", https://itch.io/docs/butler/installing.html):
        // 15.32.0 of 2026-10-06, the newest on broth on Nov 15. The archive holds butler.exe,
        // 7z.dll and c7zip.dll at its top; butler.exe carries a valid Authenticode signature by
        // "itch corp." (checked Nov 15). The hash was recorded from two downloads that day.
        Tool {
            name: "butler",
            url: "https://broth.itch.zone/butler/windows-amd64/15.32.0/archive/default",
            sha256: "5902c488b86bb3518ca00bf4e706d7687f229e3f0f28653cd943348ea9ec8878",
            dir: "tools/butler/15.32.0",
            extract: Extract::All,
            marker: "butler.exe",
        },
    ]
}

/// Checks `bytes` against a lowercase hex SHA-256.
pub fn verify(name: &str, bytes: &[u8], sha256: &str) -> Result<(), String> {
    let actual = sha256::hex_digest(bytes);
    if actual == sha256 {
        Ok(())
    } else {
        Err(format!(
            "{name}: SHA-256 is {actual}, expected {sha256}; the download changed or is corrupt"
        ))
    }
}

/// Whether `tool` is already installed under `root`.
pub fn installed(root: &Path, tool: &Tool) -> bool {
    root.join(tool.dir).join(tool.marker).is_file()
}

/// Windows' own tar (libarchive's bsdtar), which reads zip and 7z archives.
fn system_tar() -> PathBuf {
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    Path::new(&windows).join("System32").join("tar.exe")
}

fn run(program: &Path, args: &[&std::ffi::OsStr]) -> Result<(), String> {
    let status = std::process::Command::new(program)
        .args(args)
        .status()
        .map_err(|e| format!("could not run {}: {e}", program.display()))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{} failed: {status}", program.display()))
    }
}

fn fetch(root: &Path, tool: &Tool) -> Result<PathBuf, String> {
    let dir = root.join(tool.dir);
    let downloads = root.join("tools/downloads");
    std::fs::create_dir_all(&downloads).map_err(|e| e.to_string())?;
    let archive = downloads.join(tool.url.rsplit('/').next().unwrap_or("download"));
    eprintln!("==> fetching {} from {}", tool.name, tool.url);
    run(
        Path::new("curl"),
        &[
            "-sSL".as_ref(),
            "--fail".as_ref(),
            "--retry".as_ref(),
            "3".as_ref(),
            "-A".as_ref(),
            "AgenticEngine-build (local)".as_ref(),
            "-o".as_ref(),
            archive.as_os_str(),
            tool.url.as_ref(),
        ],
    )?;
    let bytes = std::fs::read(&archive).map_err(|e| format!("{}: {e}", archive.display()))?;
    verify(tool.name, &bytes, tool.sha256)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    match tool.extract {
        Extract::All => run(
            &system_tar(),
            &[
                "-xf".as_ref(),
                archive.as_os_str(),
                "-C".as_ref(),
                dir.as_os_str(),
            ],
        )?,
        Extract::Files(members) => {
            let unpack = downloads.join(format!("{}-unpack", tool.marker));
            std::fs::create_dir_all(&unpack).map_err(|e| e.to_string())?;
            let mut args: Vec<&std::ffi::OsStr> = vec![
                "-xf".as_ref(),
                archive.as_os_str(),
                "-C".as_ref(),
                unpack.as_os_str(),
            ];
            args.extend(members.iter().map(|m| std::ffi::OsStr::new(*m)));
            run(&system_tar(), &args)?;
            for member in members {
                let name = member.rsplit('/').next().unwrap();
                std::fs::rename(unpack.join(member), dir.join(name))
                    .map_err(|e| format!("{member}: {e}"))?;
            }
            std::fs::remove_dir_all(&unpack).map_err(|e| e.to_string())?;
        }
    }
    std::fs::remove_file(&archive).map_err(|e| e.to_string())?;
    if installed(root, tool) {
        Ok(dir)
    } else {
        Err(format!(
            "{}: unpacked, but {} is missing",
            tool.name, tool.marker
        ))
    }
}

/// Downloads, verifies and unpacks every tool not yet installed; returns what it installed.
pub fn fetch_all(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut done = Vec::new();
    for tool in tools() {
        if installed(root, &tool) {
            eprintln!("{} is installed in {}", tool.name, tool.dir);
        } else {
            done.push(fetch(root, &tool)?);
        }
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::CHROME_VERSION;

    /// The versions in the URLs above; the test kit pins the same ones.
    const WARP_VERSION: &str = "1.0.20";
    const MESA_VERSION: &str = "26.1.3";
    /// itch.io's uploader (Q8).
    const BUTLER_VERSION: &str = "15.32.0";

    #[test]
    fn every_tool_is_pinned_by_version_and_hash() {
        let tools = tools();
        let names: Vec<&str> = tools.iter().map(|t| t.name).collect();
        assert_eq!(
            names,
            [
                "WARP",
                "Mesa lavapipe",
                "Chrome for Testing",
                "chromedriver",
                "butler"
            ]
        );
        for tool in &tools {
            assert_eq!(tool.sha256.len(), 64, "{}", tool.name);
            assert!(
                tool.sha256
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            );
            assert!(tool.url.starts_with("https://"), "{}", tool.url);
            assert!(tool.dir.starts_with("tools/"), "{}", tool.dir);
        }
        assert!(
            tools[0]
                .url
                .ends_with(&format!("Microsoft.Direct3D.WARP/{WARP_VERSION}"))
        );
        assert!(tools[1].url.contains(&format!(
            "pal1000/mesa-dist-win/releases/download/{MESA_VERSION}/"
        )));
        assert!(tools[2].url.contains(CHROME_VERSION) && tools[3].url.contains(CHROME_VERSION));
        assert!(
            tools[4].url.starts_with(&format!(
                "https://broth.itch.zone/butler/windows-amd64/{BUTLER_VERSION}/"
            )),
            "itch.io's own download host, at one version"
        );
        assert_eq!(tools[4].dir, format!("tools/butler/{BUTLER_VERSION}"));
        assert_eq!(tools[4].marker, "butler.exe");
    }

    #[test]
    fn verify_names_both_hashes_on_a_mismatch() {
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(verify("abc", b"abc", abc), Ok(()));
        let error = verify("abc", b"abd", abc).unwrap_err();
        assert!(error.contains(abc) && error.contains("abc"), "{error}");
    }

    #[test]
    fn a_tool_is_installed_once_its_marker_exists() {
        let root = std::env::temp_dir().join(format!("xtask-tools-{}", std::process::id()));
        let tool = &tools()[0];
        assert!(!installed(&root, tool));
        let marker = root.join(tool.dir).join(tool.marker);
        std::fs::create_dir_all(marker.parent().unwrap()).unwrap();
        std::fs::write(&marker, b"").unwrap();
        assert!(installed(&root, tool));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_test_kit_uses_the_same_versions() {
        let pixels = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine/testkit/src/pixels.rs"),
        )
        .unwrap();
        assert!(pixels.contains(&format!("WARP_VERSION: &str = \"{WARP_VERSION}\"")));
        assert!(pixels.contains(&format!("MESA_VERSION: &str = \"{MESA_VERSION}\"")));
    }
}
