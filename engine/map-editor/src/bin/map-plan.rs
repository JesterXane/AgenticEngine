//! `cargo run -p engine-map-editor --bin map-plan -- <out folder> <plan.json>...`: lays each of
//! the assistant's plans out as a map, and draws them small on one sheet for the owner to
//! choose from (`DECISIONS.md`, 2026-11-15, "maps from a brief").
//!
//! For a plan `village-a.json` it writes `village-a.map.json`, the map, and `village-a.png`,
//! its picture; and for them all `sheet.png`, the pictures side by side in the order given. A
//! plan with a problem is reported with every problem's path and writes nothing.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    use std::path::{Path, PathBuf};

    use engine_map_editor::plan::{Picture, lay_out, picture, sheet};
    use engine_render::image::Image;

    /// Pixels a cell in a picture, and pictures to a row of the sheet.
    const SCALE: u32 = 3;
    const ACROSS: u32 = 2;

    fn write(path: &Path, picture: &Picture) -> Result<(), String> {
        let png =
            Image::new((picture.width, picture.height), picture.rgba.clone())?.encode_png()?;
        std::fs::write(path, png).map_err(|error| format!("{}: {error}", path.display()))
    }

    let mut arguments = std::env::args().skip(1);
    let Some(out) = arguments.next().map(PathBuf::from) else {
        eprintln!("usage: map-plan <out folder> <plan.json>...");
        return std::process::ExitCode::FAILURE;
    };
    let plans: Vec<PathBuf> = arguments.map(PathBuf::from).collect();
    if plans.is_empty() {
        eprintln!("usage: map-plan <out folder> <plan.json>...");
        return std::process::ExitCode::FAILURE;
    }
    if let Err(error) = std::fs::create_dir_all(&out) {
        eprintln!("{}: {error}", out.display());
        return std::process::ExitCode::FAILURE;
    }
    let mut pictures = Vec::new();
    let mut failed = false;
    for plan in &plans {
        let name = plan
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("plan")
            .to_owned();
        let text = match std::fs::read_to_string(plan) {
            Ok(text) => text,
            Err(error) => {
                eprintln!("{}: {error}", plan.display());
                failed = true;
                continue;
            }
        };
        match lay_out(&text) {
            Err(problems) => {
                failed = true;
                for problem in problems {
                    eprintln!("{}: {}: {}", plan.display(), problem.path, problem.message);
                }
            }
            Ok(map) => {
                let small = picture(&map, SCALE);
                let wrote = std::fs::write(out.join(format!("{name}.map.json")), map.to_text())
                    .map_err(|error| error.to_string())
                    .and_then(|()| write(&out.join(format!("{name}.png")), &small));
                if let Err(error) = wrote {
                    eprintln!("{name}: {error}");
                    failed = true;
                    continue;
                }
                println!(
                    "{name}: {} by {} cells, {} named places, {} things",
                    map.cols(),
                    map.rows(),
                    map.areas().len(),
                    map.things().len()
                );
                pictures.push(small);
            }
        }
    }
    if !pictures.is_empty()
        && let Err(error) = write(&out.join("sheet.png"), &sheet(&pictures, ACROSS, 16))
    {
        eprintln!("sheet: {error}");
        failed = true;
    }
    if failed {
        std::process::ExitCode::FAILURE
    } else {
        std::process::ExitCode::SUCCESS
    }
}
