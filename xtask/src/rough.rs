//! `cargo xtask rough <game folder>` (track D+Q step 6a; `DECISIONS.md`, 2026-11-30, "Track D+Q step
//! 6, the agent tools and the rough report"): what is still rough in a game, read from its own files
//! by the conventions in `docs/spec/rough.md`:
//! - **placeholder art:** each `[[asset]]` in `art/manifest.toml` whose `status` isn't `kept`;
//! - **reused sounds:** each `[[sound]]` in `data/sounds.toml` with more than one of its `uses`;
//! - **untested modules:** each `src/<module>.rs` that no file in `tests/` names as
//!   `<crate>::<module>` (the crate's name from `Cargo.toml`, its dashes as underscores).
//!
//! A file a game doesn't have is said, not an error.

use std::path::Path;

use engine_agent::doc::{self, Item, Table};

fn read(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(path) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

fn text(t: &Table, key: &str) -> Option<String> {
    match t.get(key).map(|e| &e.item) {
        Some(Item::Str(s)) => Some(s.clone()),
        _ => None,
    }
}

fn tables<'a>(root: &'a Table, key: &str) -> Vec<&'a Table> {
    match root.get(key).map(|e| &e.item) {
        Some(Item::Array(a)) => a
            .items
            .iter()
            .filter_map(|e| match &e.item {
                Item::Table(t) => Some(t),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The art not yet kept, grouped by status in the manifest's order: (status, ids).
fn art(manifest: &str) -> Result<Vec<(String, Vec<String>)>, String> {
    let root = doc::parse(manifest).map_err(|e| format!("art/manifest.toml: {e}"))?;
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for a in tables(&root, "asset") {
        let status = text(a, "status").unwrap_or_else(|| "no status".into());
        if status == "kept" {
            continue;
        }
        let id = text(a, "id").unwrap_or_else(|| "(no id)".into());
        match groups.iter_mut().find(|(s, _)| *s == status) {
            Some((_, ids)) => ids.push(id),
            None => groups.push((status, vec![id])),
        }
    }
    Ok(groups)
}

/// The sounds with more than one use: (name, uses).
fn sounds(list: &str) -> Result<Vec<(String, Vec<String>)>, String> {
    let root = doc::parse(list).map_err(|e| format!("data/sounds.toml: {e}"))?;
    Ok(tables(&root, "sound")
        .into_iter()
        .filter_map(|s| {
            let uses: Vec<String> = match s.get("uses").map(|e| &e.item) {
                Some(Item::Array(a)) => a
                    .items
                    .iter()
                    .filter_map(|u| match &u.item {
                        Item::Str(x) => Some(x.clone()),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            (uses.len() > 1).then(|| (text(s, "name").unwrap_or_default(), uses))
        })
        .collect())
}

/// The crate's name as code names it.
/// The `[package]` table's `name`, its dashes as underscores. Read line by line, not through the TOML
/// subset, which doesn't read a workspace member's dotted keys (`edition.workspace = true`) or quoted
/// table names (`[target.'cfg(...)'.dependencies]`).
fn crate_name(cargo: &str) -> Option<String> {
    let mut in_package = false;
    for line in cargo.lines().map(str::trim) {
        if line.starts_with('[') {
            in_package = line == "[package]";
        } else if in_package
            && let Some((key, value)) = line.split_once('=')
            && key.trim() == "name"
        {
            let v = value.trim();
            return v
                .strip_prefix('"')
                .and_then(|v| v.split_once('"'))
                .map(|(name, _)| name.replace('-', "_"));
        }
    }
    None
}

/// The game folder's report.
pub fn report(game: &Path) -> Result<String, String> {
    let mut out = format!("{}: what is still rough\n", game.display());
    match read(&game.join("art/manifest.toml"))? {
        None => out += "art: no art/manifest.toml\n",
        Some(m) => {
            let groups = art(&m)?;
            let n: usize = groups.iter().map(|(_, ids)| ids.len()).sum();
            out += &format!("art not yet kept: {n}\n");
            for (status, ids) in groups {
                out += &format!("  {status} ({}): {}\n", ids.len(), ids.join(", "));
            }
        }
    }
    match read(&game.join("data/sounds.toml"))? {
        None => out += "sounds: no data/sounds.toml\n",
        Some(l) => {
            let reused = sounds(&l)?;
            out += &format!("sounds reused: {}\n", reused.len());
            for (name, uses) in reused {
                out += &format!("  {name}: {}\n", uses.join(", "));
            }
        }
    }
    let name = read(&game.join("Cargo.toml"))?.and_then(|c| crate_name(&c));
    match name {
        None => out += "tests: no Cargo.toml with a package name\n",
        Some(name) => {
            let list = |dir: &str| -> Vec<std::path::PathBuf> {
                let mut v: Vec<_> = std::fs::read_dir(game.join(dir))
                    .map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).collect())
                    .unwrap_or_default();
                v.sort();
                v
            };
            let tests: String = list("tests")
                .iter()
                .filter(|p| p.extension().is_some_and(|e| e == "rs"))
                .filter_map(|p| std::fs::read_to_string(p).ok())
                .collect();
            let untested: Vec<String> = list("src")
                .iter()
                .filter(|p| p.extension().is_some_and(|e| e == "rs"))
                .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
                .filter(|m| m != "lib" && m != "main")
                .filter(|m| !tests.contains(&format!("{name}::{m}")))
                .collect();
            out += &format!("untested modules: {}\n", untested.len());
            if !untested.is_empty() {
                out += &format!("  {}\n", untested.join(", "));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_games_rough_parts_are_read_from_its_files() {
        let dir = std::env::temp_dir().join(format!("xtask-rough-{}", std::process::id()));
        let write = |p: &str, t: &str| {
            let path = dir.join(p);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, t).unwrap();
        };
        write("Cargo.toml", "[package]\nname = \"my-game\"\n");
        write(
            "art/manifest.toml",
            "[[asset]]\nid = \"hero\"\nstatus = \"kept\"\n\n[[asset]]\nid = \"door\"\nstatus = \"planned\"\n\n\
             [[asset]]\nid = \"tree\"\nstatus = \"filled\"\n\n[[asset]]\nid = \"page\"\nstatus = \"planned\"\n",
        );
        write(
            "data/sounds.toml",
            "[[sound]]\nname = \"jump\"\nuses = [\"jump\", \"dash\"]\n\n[[sound]]\nname = \"hurt\"\nuses = [\"hurt\"]\n",
        );
        write("src/lib.rs", "");
        write("src/map.rs", "");
        write("src/sound.rs", "");
        write("tests/map.rs", "use my_game::map;");
        let text = report(&dir).unwrap();
        assert!(
            text.contains("art not yet kept: 3\n  planned (2): door, page\n  filled (1): tree\n"),
            "{text}"
        );
        assert!(
            text.contains("sounds reused: 1\n  jump: jump, dash\n"),
            "{text}"
        );
        assert!(text.contains("untested modules: 1\n  sound\n"), "{text}");
        // A game without a sound list is told so.
        std::fs::remove_file(dir.join("data/sounds.toml")).unwrap();
        assert!(
            report(&dir)
                .unwrap()
                .contains("sounds: no data/sounds.toml")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A workspace member's Cargo.toml has dotted keys and quoted table names, which the TOML subset
    /// doesn't read; its package name is still found (the bug: "no Cargo.toml with a package name").
    #[test]
    fn a_workspace_members_package_name_is_found() {
        let cargo = "[package]
name = \"my-game\"
edition.workspace = true

\n                     [target.'cfg(target_arch = \"wasm32\")'.dev-dependencies]
w = \"1\"
";
        assert_eq!(crate_name(cargo), Some("my_game".into()));
        assert_eq!(crate_name("[dependencies]
name = \"not-it\"
"), None);
    }
}
