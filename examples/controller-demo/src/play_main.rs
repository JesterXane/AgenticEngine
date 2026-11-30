//! `cargo run --release -p controller-demo --bin controller-demo-play -- <script> [out folder]`, or
//! `cargo xtask play controller-demo <script>`: a play script run over the course
//! (`controller_demo::play`), headless (`DECISIONS.md`, 2026-11-30, "Track D+Q step 5, the play
//! tool" and "Track D+Q, `cargo xtask play`'s first example"). Frames are drawn on WARP at 960 by
//! 540 and written, with a contact sheet and the log, to the out folder (`target/play/<script's
//! name>` if not given); the log and where the body ended are printed. The script's room must be
//! left out (there is one course), and `debug` off (this example draws no debug shapes; mine).
//!
//! Native only: on wasm32 (built when the example's browser tests are) it does nothing.

#[cfg(not(target_arch = "wasm32"))]
fn go() -> Result<(), String> {
    use controller_demo::SIZE;
    use controller_demo::play::Course;
    use engine_play::{Script, draw, run, write};
    use engine_render::image::Image;
    use engine_render::renderer::Renderer;
    use engine_testkit::pixels::{Rasterizer, block_on, gpu};
    use std::path::PathBuf;

    let mut args = std::env::args().skip(1);
    let path = args
        .next()
        .ok_or("usage: controller-demo-play <script> [out folder]")?;
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
    let script = Script::read(&text).map_err(|e| format!("{path}: {e}"))?;
    if let Some(room) = &script.room {
        return Err(format!(
            "{path}: the course has no rooms to choose (got {room})"
        ));
    }
    if script.debug {
        return Err(format!("{path}: controller-demo draws no debug view"));
    }
    let name = std::path::Path::new(&path)
        .file_stem()
        .map_or("play".into(), |s| {
            s.to_string_lossy().trim_end_matches(".play").to_string()
        });
    let out = args
        .next()
        .map_or_else(|| PathBuf::from("target/play").join(&name), PathBuf::from);

    let mut course = Course::try_new(&script.powers).map_err(|e| format!("{path}: {e}"))?;
    let gpu = gpu(Rasterizer::Warp)?;
    let mut renderer = Renderer::with_samples(&gpu, 1)?;
    course.load(&gpu, &mut renderer)?;
    let mut frames: Vec<(u32, Image)> = Vec::new();
    let log = run(&script, &mut course, |course: &Course, step, _| {
        let rgba = block_on(draw(
            &gpu,
            &mut renderer,
            course.scene(),
            SIZE,
            Course::clear(),
            None,
        ))?;
        frames.push((step, Image::new(SIZE, rgba)?));
        Ok(())
    })?;
    let written = write(&out, &name, &frames, &log)?;
    for line in &log {
        println!("{line}");
    }
    let (x, y) = course.feet();
    println!("end: the feet at ({x:.0}, {y:.0})");
    for p in written {
        println!("wrote {}", p.display());
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    use std::process::ExitCode;
    match go() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("controller-demo-play: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {}
