//! Makes the walkable village's ground and roof sheets from the owner's kept masters (map build
//! 7): `cargo run -p minds-village --bin minds-village-tiles --release` writes
//! `assets/tiles/<ground>.png` for each ground with a keep and `assets/tiles/roof-<material>.png`
//! for each roof material, the furniture's sprites and the villagers' walk sheets
//! (`assets/figures/villagers.png`). Tests check each committed sheet is what this makes.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    use engine_render::image::Image;
    use minds_village::tile_art::{
        FRAMES_MOVING, floor_sheet, furniture_sprite, ground_sheet_at, ground_sheet_from,
        newest_keep, palette_for, roof_sheet, variant_corners,
    };
    use std::path::Path;

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let run = || -> Result<(), String> {
        let bible =
            std::fs::read_to_string(root.join("art/bible.toml")).map_err(|e| e.to_string())?;
        let out = root.join("assets/tiles");
        std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        let masters = root.join("art/masters/tile");
        let mut made = 0;
        // Each kind is made from its newest keep, the highest-numbered (Nov 18).
        let names = |folder: &Path| -> Result<Vec<String>, String> {
            Ok(std::fs::read_dir(folder)
                .map_err(|e| e.to_string())?
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect())
        };
        let tile_keeps = names(&masters)?;
        for name in &tile_keeps {
            let name = name.as_str();
            let path = masters.join(name);
            // A roof's keep is `roof-<material>-<n>.png`, its sheet `roof-<material>.png`.
            if let Some((material, _)) = name
                .strip_prefix("roof-")
                .and_then(|rest| rest.strip_suffix(".png"))
                .and_then(|rest| rest.rsplit_once('-'))
            {
                if newest_keep(
                    tile_keeps.iter().map(String::as_str),
                    &format!("roof-{material}"),
                )
                .as_deref()
                    != Some(name)
                {
                    continue;
                }
                let master = Image::decode_png(&std::fs::read(&path).map_err(|e| e.to_string())?)?;
                let sheet = roof_sheet(&master, &palette_for(&bible, "roof")?);
                let to = out.join(format!("roof-{material}.png"));
                std::fs::write(&to, sheet.encode_png()?).map_err(|e| e.to_string())?;
                println!("{} from {name}", to.display());
                made += 1;
                continue;
            }
            // A ground's keep is `ground-<name>-<n>.png`.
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
            // A ground is made once, at its first keep. With four keeps each variant comes from
            // its own (Nov 18, "More keeps for big grounds"); with one, from its own crops.
            if !name.ends_with("-1.png") {
                continue;
            }
            let mut keeps = Vec::new();
            for n in 1..=4 {
                let keep = masters.join(format!("ground-{ground}-{n}.png"));
                if !keep.exists() {
                    break;
                }
                keeps.push(Image::decode_png(
                    &std::fs::read(&keep).map_err(|e| e.to_string())?,
                )?);
            }
            let palette = palette_for(&bible, &ground)?;
            // The floor is drawn in code, its keep set aside (Nov 18, "Planks drawn in code").
            let sheet = if ground == "floor" {
                floor_sheet(&palette)
            } else if keeps.len() == 4 {
                ground_sheet_from(&keeps, &palette, frames)
            } else {
                ground_sheet_at(&keeps[0], &palette, frames, variant_corners(&ground))
            };
            let to = out.join(format!("{ground}.png"));
            std::fs::write(&to, sheet.encode_png()?).map_err(|e| e.to_string())?;
            println!(
                "{} from {} keep(s), {frames} frame(s)",
                to.display(),
                keeps.len()
            );
            made += 1;
        }
        // Each piece of furniture's sprite, at every size its kind has on the maps, from its keep
        // `art/masters/prop/thing-<kind>-<n>.png` (map build 7, "Generated per kind").
        let things = root.join("assets/things");
        std::fs::create_dir_all(&things).map_err(|e| e.to_string())?;
        let palette = palette_for(&bible, "thing")?;
        let mut sizes = std::collections::BTreeSet::new();
        for (_, map) in minds_village::sim::maps() {
            for thing in map.things() {
                if thing.inside.is_none() && thing.kind != "field" {
                    sizes.insert((thing.kind.clone(), thing.size));
                }
            }
        }
        for (kind, size) in sizes {
            let props = root.join("art/masters/prop");
            let keep = newest_keep(
                names(&props)?.iter().map(String::as_str),
                &format!("thing-{kind}"),
            )
            .ok_or_else(|| format!("no keep for {kind}"))?;
            let keep = props.join(keep);
            let master = Image::decode_png(&std::fs::read(&keep).map_err(|e| e.to_string())?)?;
            let sprite = furniture_sprite(&kind, &master, &palette, size)?;
            let to = things.join(format!("{kind}-{}x{}.png", size.0, size.1));
            std::fs::write(&to, sprite.encode_png()?).map_err(|e| e.to_string())?;
            println!("{}", to.display());
            made += 1;
        }
        // Every villager's walk sheet, each with a build of its own (Nov 18, "A build per
        // villager").
        let figures = root.join("assets/figures");
        std::fs::create_dir_all(&figures).map_err(|e| e.to_string())?;
        let sheet = minds_village::figures::villagers_sheet(
            &minds_village::sim::people(),
            &minds_village::figures::figure_palette()?,
        );
        let to = figures.join("villagers.png");
        std::fs::write(&to, sheet.encode_png()?).map_err(|e| e.to_string())?;
        println!("{}", to.display());
        made += 1;
        println!("{made} sheet(s) and sprite(s)");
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
