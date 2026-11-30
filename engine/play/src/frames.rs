//! Frames, contact sheets and the files a run writes (track D+Q step 5c; `DECISIONS.md`, 2026-11-30,
//! "Track D+Q step 5, the play tool" and "Track D+Q step 5c, the play tool's debug view").
//!
//! - [`draw`] renders a game's scene at a size, on the GPU it is given (a game's play binary gives
//!   WARP, so frames are the same everywhere), with the debug overlay's shapes when the crate's
//!   `debug-view` feature is on;
//! - [`contact_sheet`] sets a run's frames in a grid, each shrunk by a whole factor over a white
//!   strip with its step in small block digits (mine);
//! - [`write`] saves each frame, the sheet and the log.

use engine_render::color::Color;
use engine_render::gpu::{Gpu, Target, read_rgba};
use engine_render::image::Image;
use engine_render::renderer::Renderer;
use engine_render::scene::Scene;

#[cfg(not(target_arch = "wasm32"))]
use crate::run::LogLine;

/// The debug overlay's shapes, when the crate is built with them.
#[cfg(feature = "debug-view")]
pub type DebugShapes = Vec<engine_render::debug::DebugShape>;
/// Without the `debug-view` feature there are no shapes to give.
#[cfg(not(feature = "debug-view"))]
pub type DebugShapes = ();

/// `scene` drawn at `size` pixels over `clear`, its view filling the frame; with `debug`, the
/// debug overlay's shapes drawn over it (an error when the crate is built without them).
pub async fn draw(
    gpu: &Gpu,
    renderer: &mut Renderer,
    scene: &Scene,
    size: (u32, u32),
    clear: Color,
    debug: Option<DebugShapes>,
) -> Result<Vec<u8>, String> {
    let viewport = (f64::from(size.0), f64::from(size.1));
    #[allow(unused_mut)]
    let mut frame = scene.frame(1.0, viewport);
    match debug {
        None => {}
        #[cfg(feature = "debug-view")]
        Some(shapes) => frame.debug = shapes,
        #[cfg(not(feature = "debug-view"))]
        Some(()) => {
            return Err(
                "the script asks for the debug view, but the play tool was built without it \
                 (its `debug-view` feature)"
                    .into(),
            );
        }
    }
    // The renderer hides the overlay until told (track A step 3): shown exactly when shapes are given.
    #[cfg(feature = "debug-view")]
    renderer.set_debug_shown(!frame.debug.is_empty());
    let target = Target::new(gpu, size);
    renderer.render(gpu, &frame, viewport, &target, clear);
    read_rgba(gpu, &target).await
}

/// Each digit, 3 by 5 block pixels, a row a byte (mine).
const DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b010, 0b010, 0b010],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];
/// A label's height (a digit 5 block pixels of 3, with 3 above and 3 below), and the gap between
/// thumbnails and round the sheet.
const STRIP: u32 = 21;
const GAP: u32 = 4;
const BLOCK: u32 = 3;

/// `frames` (each a step and its picture, all one size) in a grid `across` wide, each shrunk by
/// `shrink` (each thumbnail pixel the mean of its block), over a white strip with its step.
pub fn contact_sheet(frames: &[(u32, Image)], across: u32, shrink: u32) -> Image {
    let (fw, fh) = frames.first().map_or((1, 1), |(_, i)| i.size());
    let (tw, th) = ((fw / shrink).max(1), (fh / shrink).max(1));
    let across = across.max(1);
    let rows = (frames.len() as u32).div_ceil(across).max(1);
    let (w, h) = (
        across * tw + (across + 1) * GAP,
        rows * (th + STRIP) + (rows + 1) * GAP,
    );
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for px in rgba.chunks_mut(4) {
        px.copy_from_slice(&[64, 64, 72, 255]);
    }
    let mut put = |x: u32, y: u32, c: [u8; 4]| {
        if x < w && y < h {
            let i = ((y * w + x) * 4) as usize;
            rgba[i..i + 4].copy_from_slice(&c);
        }
    };
    for (k, (step, image)) in frames.iter().enumerate() {
        let (col, row) = (k as u32 % across, k as u32 / across);
        let (x0, y0) = (GAP + col * (tw + GAP), GAP + row * (th + STRIP + GAP));
        let (iw, ih) = image.size();
        let src = image.rgba();
        for ty in 0..th {
            for tx in 0..tw {
                let mut sum = [0u32; 4];
                let mut n = 0;
                for dy in 0..shrink {
                    for dx in 0..shrink {
                        let (sx, sy) = (tx * shrink + dx, ty * shrink + dy);
                        if sx < iw && sy < ih {
                            let i = ((sy * iw + sx) * 4) as usize;
                            for c in 0..4 {
                                sum[c] += u32::from(src[i + c]);
                            }
                            n += 1;
                        }
                    }
                }
                let n = n.max(1);
                put(
                    x0 + tx,
                    y0 + ty,
                    [
                        (sum[0] / n) as u8,
                        (sum[1] / n) as u8,
                        (sum[2] / n) as u8,
                        255,
                    ],
                );
            }
        }
        // The label strip, and the step's digits left-aligned in it.
        for y in 0..STRIP {
            for x in 0..tw {
                put(x0 + x, y0 + th + y, [255, 255, 255, 255]);
            }
        }
        for (d, ch) in step.to_string().chars().enumerate() {
            let glyph = DIGITS[ch.to_digit(10).unwrap_or(0) as usize];
            let gx = x0 + 2 + d as u32 * 4 * BLOCK;
            for (row, bits) in glyph.iter().enumerate() {
                for c in 0..3 {
                    if bits >> (2 - c) & 1 == 1 {
                        for by in 0..BLOCK {
                            for bx in 0..BLOCK {
                                put(
                                    gx + c * BLOCK + bx,
                                    y0 + th + BLOCK + row as u32 * BLOCK + by,
                                    [24, 24, 28, 255],
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    Image::new((w, h), rgba).expect("a sheet's size matches its pixels")
}

/// Writes a run into `dir` (made if missing): each frame as `<name>-step<NNNNN>.png`, the contact
/// sheet as `<name>-sheet.png` (4 across, a quarter size), and the log as `<name>-log.txt`; gives
/// the paths, in that order.
#[cfg(not(target_arch = "wasm32"))]
pub fn write(
    dir: &std::path::Path,
    name: &str,
    frames: &[(u32, Image)],
    log: &[LogLine],
) -> Result<Vec<std::path::PathBuf>, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut out = Vec::new();
    let mut save = |file: String, bytes: &[u8]| -> Result<(), String> {
        let path = dir.join(file);
        std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        out.push(path);
        Ok(())
    };
    for (step, image) in frames {
        save(format!("{name}-step{step:05}.png"), &image.encode_png()?)?;
    }
    save(
        format!("{name}-sheet.png"),
        &contact_sheet(frames, 4, 4).encode_png()?,
    )?;
    let text: String = log.iter().map(|l| format!("{l}\n")).collect();
    save(format!("{name}-log.txt"), text.as_bytes())?;
    Ok(out)
}
