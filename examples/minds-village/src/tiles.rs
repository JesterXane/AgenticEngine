//! Makes the walkable village's ground sheets from the owner's kept masters (map build 7):
//! `cargo run -p minds-village --bin minds-village-tiles --release` writes `assets/tiles/<ground>.png`
//! for each ground with a keep. `tests/tile_art.rs` checks each committed sheet is what this makes.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    use engine_render::image::Image;
    use minds_village::tile_art::{FRAMES_MOVING, Palette, ground_sheet};
    use std::path::Path;

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let run = || -> Result<(), String> {
        let palette = Palette::from_bible(
            &std::fs::read_to_string(root.join("art/bible.toml")).map_err(|e| e.to_string())?,
        )?;
        let out = root.join("assets/tiles");
        std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        let masters = root.join("art/masters/tile");
        let mut made = 0;
        for entry in std::fs::read_dir(&masters).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            // A keep is `ground-<name>-<n>.png`.
            let Some(ground) = name
                .strip_prefix("ground-")
                .and_then(|rest| rest.strip_suffix(".png"))
                .and_then(|rest| rest.rsplit_once('-'))
                .map(|(ground, _)| ground.to_owned())
            else {
                continue;
            };
            let frames = if matches!(ground.as_str(), "water" | "ford") {
                FRAMES_MOVING
            } else {
                1
            };
            let master = Image::decode_png(&std::fs::read(&path).map_err(|e| e.to_string())?)?;
            let sheet = ground_sheet(&master, &palette, frames);
            let to = out.join(format!("{ground}.png"));
            std::fs::write(&to, sheet.encode_png()?).map_err(|e| e.to_string())?;
            println!("{} from {name}, {frames} frame(s)", to.display());
            made += 1;
        }
        println!("{made} sheet(s)");
        Ok(())
    };
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("minds-village-tiles: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
