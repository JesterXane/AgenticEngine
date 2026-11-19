//! `cargo run -p engine-rooms --bin room-plan -- <out folder> <plan.toml>...`: lays each of the
//! assistant's room plans out, and draws them small on one sheet for the owner to choose from
//! (`DECISIONS.md`, 2026-11-19, "Track E step 6, room plans").
//!
//! For a plan `glade-a.toml` (or `glade-a.plan.toml`) it writes `glade-a.room.toml`, the room,
//! and `glade-a.png`, its picture; and for them all `sheet.png`, the pictures side by side in the
//! order given. A plan with a problem is reported with every problem at its step and nothing is written.

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    use std::path::PathBuf;

    use engine_rooms::{Room, lay_out, picture, sheet};

    /// A picture's pixels per world unit, and the gap between pictures on the sheet.
    const SCALE: f64 = 0.1;
    const GAP: u32 = 16;

    let mut arguments = std::env::args().skip(1);
    let (Some(out), plans) = (
        arguments.next().map(PathBuf::from),
        arguments.map(PathBuf::from).collect::<Vec<_>>(),
    ) else {
        eprintln!("usage: room-plan <out folder> <plan.toml>...");
        return std::process::ExitCode::FAILURE;
    };
    if plans.is_empty() {
        eprintln!("usage: room-plan <out folder> <plan.toml>...");
        return std::process::ExitCode::FAILURE;
    }
    let mut laid = Vec::new();
    let mut failed = false;
    for plan in &plans {
        let result = std::fs::read_to_string(plan)
            .map_err(|e| e.to_string())
            .and_then(|text| lay_out(&text))
            .and_then(|room| Room::read(&room).map(|r| (room, r)));
        match result {
            Ok(done) => laid.push((plan, done)),
            Err(e) => {
                eprintln!("{}:\n{e}", plan.display());
                failed = true;
            }
        }
    }
    if failed {
        return std::process::ExitCode::FAILURE;
    }
    let write = |name: String, bytes: &[u8]| {
        let path = out.join(name);
        std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))
    };
    let mut pictures = Vec::new();
    let result = std::fs::create_dir_all(&out)
        .map_err(|e| format!("{}: {e}", out.display()))
        .and_then(|()| {
            for (plan, (text, room)) in &laid {
                let stem = plan.file_stem().unwrap_or_default().to_string_lossy();
                let stem = stem.strip_suffix(".plan").unwrap_or(&stem);
                let small = picture(room, SCALE);
                write(format!("{stem}.room.toml"), text.as_bytes())?;
                write(format!("{stem}.png"), &small.encode_png()?)?;
                pictures.push(small);
            }
            write("sheet.png".into(), &sheet(&pictures, GAP).encode_png()?)
        });
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}
