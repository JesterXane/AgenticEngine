//! `cargo xtask upload-itch <zip>`: a game's package pushed to itch.io with the pinned butler
//! (track G, packaging a game outside the engine, Q8; the owner's answer of Nov 15: an engine
//! task that calls the pinned butler with the game's itch.io project and channel from its
//! `web/package.toml`; the owner logs in to butler once by hand, and no key is kept in the repo).
//!
//! butler's own command is `butler push <directory or .zip> user/game:channel` (itch.io,
//! "Pushing builds", https://itch.io/docs/butler/pushing.html). `butler login` saves the
//! owner's credentials in `%USERPROFILE%\.config\itch\butler_creds` on Windows, and CI can give
//! `BUTLER_API_KEY` instead (itch.io, "Logging in / authentication",
//! https://itch.io/docs/butler/login.html). butler asks to log in when it has neither, which a
//! task can't answer, so this checks first and says what to run.

use crate::game_package::{PACKAGE_FILE, PackageFile, Run};
use std::path::{Path, PathBuf};

/// The pinned butler under the repo root, from `fetch-tools`' list.
pub fn butler_path(root: &Path) -> PathBuf {
    let tool = crate::tools::tools()
        .into_iter()
        .find(|t| t.name == "butler")
        .expect("butler is pinned in fetch-tools");
    root.join(tool.dir).join(tool.marker)
}

/// Where butler keeps the owner's login on Windows, under the user's folder.
pub fn credentials(user_profile: &Path) -> PathBuf {
    user_profile.join(".config/itch/butler_creds")
}

/// Whether butler can push without asking: the owner logged in on this machine, or
/// `BUTLER_API_KEY` is set.
pub fn logged_in(user_profile: Option<&Path>, api_key_set: bool) -> bool {
    api_key_set || user_profile.is_some_and(|home| credentials(home).is_file())
}

/// The game a package belongs to: the nearest folder above `zip` holding a package file (a
/// package is written to `<game>/target/itch/`).
pub fn game_of_zip(zip: &Path) -> Result<PathBuf, String> {
    zip.ancestors()
        .skip(1)
        .find(|dir| dir.join(PACKAGE_FILE).is_file())
        .map(Path::to_path_buf)
        .ok_or_else(|| {
            format!(
                "no game folder with a {PACKAGE_FILE} holds {}: upload a zip package-game wrote",
                zip.display()
            )
        })
}

/// butler's push of `zip` to `target` (`user/game:channel`), run in the game's folder.
pub fn butler_push(butler: &Path, zip: &Path, target: &str, game: &Path) -> Run {
    Run {
        program: butler.to_string_lossy().into_owned(),
        args: vec![
            "push".into(),
            zip.to_string_lossy().into_owned(),
            target.into(),
        ],
        dir: game.to_path_buf(),
        set: Vec::new(),
        remove: Vec::new(),
    }
}

/// Everything checked before pushing: the zip, its game's package file and itch.io target, the
/// pinned butler, and the owner's login. Returns the push to run.
pub fn plan(
    root: &Path,
    zip: &Path,
    user_profile: Option<&Path>,
    api_key_set: bool,
) -> Result<Run, String> {
    let zip = std::path::absolute(zip).map_err(|e| format!("{}: {e}", zip.display()))?;
    if zip.extension().and_then(|e| e.to_str()) != Some("zip") || !zip.is_file() {
        return Err(format!(
            "{} isn't a zip: upload the one package-game wrote",
            zip.display()
        ));
    }
    let game = game_of_zip(&zip)?;
    let package = PackageFile::read(&game)?;
    let target = package.itch.ok_or_else(|| {
        format!(
            "{}: give `itch_project` (user/game) and `itch_channel` for the upload",
            game.join(PACKAGE_FILE).display()
        )
    })?;
    let butler = butler_path(root);
    if !butler.is_file() {
        return Err(format!(
            "butler isn't installed at {}: run `cargo xtask fetch-tools`",
            butler.display()
        ));
    }
    if !logged_in(user_profile, api_key_set) {
        return Err(format!(
            "butler isn't logged in to itch.io on this machine: run `{} login` once by hand (the login stays in your user folder, never in the repo)",
            butler.display()
        ));
    }
    Ok(butler_push(&butler, &zip, &target.push_target(), &game))
}

/// `upload-itch`: checks, then pushes; returns what butler said.
pub fn upload_itch(
    root: &Path,
    zip: &Path,
    user_profile: Option<&Path>,
    api_key_set: bool,
) -> Result<String, String> {
    let push = plan(root, zip, user_profile, api_key_set)?;
    eprintln!("==> {} {}", push.program, push.args.join(" "));
    push.execute()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_package::tests::BARE;

    const TARGET: &str = "itch_project = \"secondwind/autumn-1621\"\nitch_channel = \"html5\"\n";

    /// A game folder with a package file (with `extra` added) and a zip in `target/itch/`.
    fn game_folder(name: &str, extra: &str) -> (PathBuf, PathBuf) {
        let game = std::env::temp_dir().join(format!("xtask-upload-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&game);
        std::fs::create_dir_all(game.join("web")).unwrap();
        std::fs::write(game.join(PACKAGE_FILE), format!("{BARE}{extra}")).unwrap();
        let zip = game.join("target/itch/autumn-1621.zip");
        std::fs::create_dir_all(zip.parent().unwrap()).unwrap();
        std::fs::write(&zip, b"PK\x05\x06").unwrap();
        (game, zip)
    }

    /// A repo root with the pinned butler in place (an empty stand-in file, never run).
    fn root_with_butler(name: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("xtask-upload-root-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let butler = butler_path(&root);
        std::fs::create_dir_all(butler.parent().unwrap()).unwrap();
        std::fs::write(&butler, b"").unwrap();
        root
    }

    #[test]
    fn butler_is_the_pinned_one() {
        assert_eq!(
            butler_path(Path::new("/repo")),
            Path::new("/repo/tools/butler/15.32.0/butler.exe")
        );
    }

    #[test]
    fn the_login_is_butlers_own_file_or_its_api_key() {
        let home = std::env::temp_dir().join(format!("xtask-upload-home-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        assert_eq!(credentials(&home), home.join(".config/itch/butler_creds"));
        assert!(!logged_in(Some(&home), false));
        assert!(!logged_in(None, false));
        assert!(logged_in(None, true), "BUTLER_API_KEY");
        std::fs::create_dir_all(home.join(".config/itch")).unwrap();
        std::fs::write(credentials(&home), b"a key").unwrap();
        assert!(logged_in(Some(&home), false));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_zip_belongs_to_the_game_folder_above_it() {
        let (game, zip) = game_folder("finds", TARGET);
        assert_eq!(game_of_zip(&zip), Ok(game.clone()));
        let error = game_of_zip(Path::new("/no/such/place/x.zip")).unwrap_err();
        assert!(error.contains("package.toml"), "{error}");
        let _ = std::fs::remove_dir_all(&game);
    }

    #[test]
    fn the_push_is_butlers_own_command_to_the_games_project_and_channel() {
        let (game, zip) = game_folder("plans", TARGET);
        let root = root_with_butler("plans");
        let push = plan(&root, &zip, None, true).unwrap();
        assert_eq!(push.program, butler_path(&root).to_string_lossy());
        assert_eq!(
            push.args,
            [
                "push".to_string(),
                // Made absolute, as butler runs in the game's folder.
                std::path::absolute(&zip)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
                "secondwind/autumn-1621:html5".to_string()
            ]
        );
        assert_eq!(push.dir, game);
        assert!(push.set.is_empty(), "no key is passed by the task");
        let _ = std::fs::remove_dir_all(&game);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_upload_is_refused_before_butler_runs_when_anything_is_missing() {
        let root = root_with_butler("refused");
        // Not a zip, or not there.
        let error = plan(&root, Path::new("/no/such/x.zip"), None, true).unwrap_err();
        assert!(error.contains("isn't a zip"), "{error}");
        // No itch.io target in the package file.
        let (game, zip) = game_folder("no-target", "");
        let error = plan(&root, &zip, None, true).unwrap_err();
        assert!(error.contains("itch_project"), "{error}");
        let _ = std::fs::remove_dir_all(&game);
        // Not logged in.
        let (game, zip) = game_folder("no-login", TARGET);
        let error = plan(&root, &zip, None, false).unwrap_err();
        assert!(
            error.contains("login") && error.contains("by hand"),
            "{error}"
        );
        // No butler installed.
        let error = plan(Path::new("/no/such/repo"), &zip, None, true).unwrap_err();
        assert!(error.contains("cargo xtask fetch-tools"), "{error}");
        let _ = std::fs::remove_dir_all(&game);
        let _ = std::fs::remove_dir_all(&root);
    }
}
