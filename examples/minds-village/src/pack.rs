//! Packs the region pictures the showcase loads: `cargo run -p minds-village --bin
//! minds-village-pack --release`. For each region on the plan, every master the owner kept
//! (`art/masters/backdrop/region-<name>-<n>.png`) is cropped and shrunk to the region's
//! rectangle and written to `assets/regions/`, and `src/region_art_table.rs` is rewritten to
//! list them. Run it after the owner keeps or drops a master; a test fails until it has been.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    match native::pack() {
        Ok(report) => {
            println!("{report}");
            std::process::ExitCode::SUCCESS
        }
        Err(problem) => {
            eprintln!("{problem}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use engine_render::image::Image;
    use minds_village::plan::{region_names, region_rect};
    use minds_village::region_art::{shrink, without_paper_edge};
    use std::fmt::Write as _;
    use std::path::PathBuf;

    pub fn pack() -> Result<String, String> {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let masters = root.join("art/masters/backdrop");
        let out = root.join("assets/regions");
        std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
        // Pictures packed before, so one whose master is gone doesn't linger.
        for entry in std::fs::read_dir(&out).map_err(|e| format!("{}: {e}", out.display()))? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.extension().is_some_and(|ending| ending == "png") {
                std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            }
        }
        let mut table = String::from(
            "// Written by `cargo run -p minds-village --bin minds-village-pack`. Do not edit by hand.\n\npub(crate) const TABLE: &[(&str, &[&[u8]])] = &[\n",
        );
        let (mut regions, mut pictures) = (0, 0);
        for name in region_names() {
            let rect = region_rect(name).ok_or_else(|| format!("{name} has no rectangle"))?;
            let size = (rect.width as u32, rect.height as u32);
            let mut lines = String::new();
            for number in 1.. {
                let file = format!("region-{name}-{number}.png");
                let path = masters.join(&file);
                if !path.exists() {
                    break;
                }
                let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                let master =
                    Image::decode_png(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
                let packed = shrink(&without_paper_edge(&master), size).encode_png()?;
                let to = out.join(&file);
                std::fs::write(&to, packed).map_err(|e| format!("{}: {e}", to.display()))?;
                let _ = writeln!(
                    lines,
                    "            include_bytes!(\"../assets/regions/{file}\") as &[u8],"
                );
                pictures += 1;
            }
            if !lines.is_empty() {
                let _ = write!(
                    table,
                    "    (\n        \"{name}\",\n        &[\n{lines}        ],\n    ),\n"
                );
                regions += 1;
            }
        }
        table.push_str("];\n");
        let path = root.join("src/region_art_table.rs");
        std::fs::write(&path, table).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(format!(
            "{pictures} picture(s) of {regions} region(s) packed into {}",
            out.display()
        ))
    }
}
