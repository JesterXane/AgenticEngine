//! `cargo xtask asset-cut <art> <recipe id> [--bpm <n>] [--beats <n>] [--longest <ms>]` (3d step 9; `DECISIONS.md`,
//! 2026-11-12, "3d step 9, making the syllables" and "3d step 9, how cut syllables are stored"):
//! cuts each kept master of a sung recipe into syllables on its beat grid and writes the cut
//! list beside the art, `cuts/<id>-<n>.cuts`, naming the master and its SHA-256. Only the master
//! ships; the game slices it at load (`engine_audio_decode::cuts`).

use engine_audio_decode::cuts::{CutSettings, find, write};
use engine_audio_decode::wav::Sound;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cut {
    pub art: String,
    pub recipe: String,
    /// Whole beats a minute, as ACE-Step's tempo input takes them.
    pub bpm: u32,
    pub beats: u32,
    /// The longest syllable cut, in milliseconds.
    pub longest_ms: u32,
}

impl Cut {
    /// Reads `<art> <recipe id> [--bpm <n>] [--beats <n>] [--longest <ms>]`; 120 bpm, 16 beats
    /// and 300 ms by default.
    pub fn parse(args: &[String]) -> Result<Cut, String> {
        let usage = || {
            "asset-cut takes the art folder and a recipe's id, then --bpm <n>, --beats <n> and --longest <ms> if not 120, 16 and 300".to_string()
        };
        let [art, recipe, rest @ ..] = args else {
            return Err(usage());
        };
        let defaults = CutSettings::default();
        let mut cut = Cut {
            art: art.clone(),
            recipe: recipe.clone(),
            bpm: defaults.bpm as u32,
            beats: defaults.beats,
            longest_ms: (defaults.longest * 1000.0).round() as u32,
        };
        let mut rest = rest.iter();
        while let Some(flag) = rest.next() {
            let value = rest.next().ok_or_else(usage)?;
            match flag.as_str() {
                "--bpm" => {
                    cut.bpm = value.parse().map_err(|_| usage())?;
                    if cut.bpm == 0 {
                        return Err(usage());
                    }
                }
                "--beats" => cut.beats = value.parse().map_err(|_| usage())?,
                "--longest" => {
                    cut.longest_ms = value.parse().map_err(|_| usage())?;
                    if cut.longest_ms == 0 {
                        return Err(usage());
                    }
                }
                _ => return Err(usage()),
            }
        }
        Ok(cut)
    }
}

/// The recipe's kept masters: `masters/<class>/<id>-<n>.flac` (or `.wav`), by number.
fn masters(art: &Path, recipe: &str) -> Result<Vec<(u32, PathBuf)>, String> {
    let root = art.join("masters");
    let mut found = Vec::new();
    let classes = std::fs::read_dir(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    for class in classes.flatten() {
        let Ok(files) = std::fs::read_dir(class.path()) else {
            continue;
        };
        for file in files.flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            let Some(stem) = name
                .strip_suffix(".flac")
                .or_else(|| name.strip_suffix(".wav"))
            else {
                continue;
            };
            let Some(number) = stem
                .strip_prefix(recipe)
                .and_then(|r| r.strip_prefix('-'))
                .and_then(|n| n.parse::<u32>().ok())
            else {
                continue;
            };
            found.push((number, file.path()));
        }
    }
    found.sort();
    Ok(found)
}

/// Writes every kept master's cut list and returns a line for each.
pub fn run(cut: &Cut) -> Result<Vec<String>, String> {
    let art = Path::new(&cut.art);
    let found = masters(art, &cut.recipe)?;
    if found.is_empty() {
        return Err(format!(
            "`{}` has no kept masters in {}",
            cut.recipe,
            art.join("masters").display()
        ));
    }
    let settings = CutSettings {
        bpm: f64::from(cut.bpm),
        beats: cut.beats,
        longest: f64::from(cut.longest_ms) / 1000.0,
        ..CutSettings::default()
    };
    let out_dir = art.join("cuts");
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    let mut lines = Vec::new();
    for (number, path) in found {
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let sound = if bytes.starts_with(b"fLaC") {
            Sound::from_flac(&bytes)
        } else {
            Sound::from_wav(&bytes)
        }
        .map_err(|e| format!("{}: {e}", path.display()))?;
        let channels = sound.channels();
        let mono: Vec<f64> = (0..sound.frames())
            .map(|i| channels.iter().map(|c| c[i]).sum::<f64>() / channels.len() as f64)
            .collect();
        let cuts = find(&mono, sound.rate(), &settings);
        let relative = path
            .strip_prefix(art)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let text = write(
            &relative,
            &engine_core::sha256::hex_digest(&bytes),
            sound.rate(),
            &cuts,
        );
        let file = out_dir.join(format!("{}-{number}.cuts", cut.recipe));
        std::fs::write(&file, text).map_err(|e| format!("{}: {e}", file.display()))?;
        let ms: Vec<String> = cuts
            .iter()
            .map(|c| format!("{:.0}", c.frames as f64 * 1000.0 / sound.rate() as f64))
            .collect();
        lines.push(format!(
            "{}: {} of {} beats kept ({} ms)",
            file.display(),
            cuts.len(),
            cut.beats,
            ms.join(", ")
        ));
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn asset_cut_reads_its_arguments() {
        assert_eq!(
            Cut::parse(&args(&["art", "sign-voice"])),
            Ok(Cut {
                art: "art".into(),
                recipe: "sign-voice".into(),
                bpm: 120,
                beats: 16,
                longest_ms: 300,
            })
        );
        let set = Cut::parse(&args(&["art", "v", "--beats", "8", "--bpm", "96"])).unwrap();
        assert_eq!((set.bpm, set.beats), (96, 8));
        let short = Cut::parse(&args(&["art", "v", "--longest", "180"])).unwrap();
        assert_eq!(short.longest_ms, 180);
        assert!(Cut::parse(&args(&["art", "v", "--longest", "0"])).is_err());
        assert!(Cut::parse(&args(&["art"])).is_err());
        assert!(Cut::parse(&args(&["art", "v", "--bpm"])).is_err());
        assert!(Cut::parse(&args(&["art", "v", "--bpm", "0"])).is_err());
        assert!(Cut::parse(&args(&["art", "v", "--tempo", "9"])).is_err());
    }
}
