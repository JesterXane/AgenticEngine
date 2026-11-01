//! What every rasterizer must show before the gate's goldens are recorded (`tests/look_gate.rs`
//! natively, `tests/look_browser.rs` in headless Chrome).

use look_test::grid::{HEADER, PANELS, TILE, tile_origin};
use look_test::{FLAME, SIZE, VIEWPORT, camera_x};

/// The title's cream (the screen pass is drawn after the final pass, untouched).
const CREAM: [u8; 3] = [240, 226, 196];

fn pixel(rgba: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * width + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

fn luma(p: [u8; 4]) -> f64 {
    0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64
}

/// Pixels in a box within `tolerance` of `color`.
fn count_near(
    rgba: &[u8],
    width: u32,
    (x0, y0, x1, y1): (u32, u32, u32, u32),
    color: [u8; 3],
    tolerance: u8,
) -> usize {
    let mut n = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            let p = pixel(rgba, width, x, y);
            if (0..3).all(|c| p[c].abs_diff(color[c]) <= tolerance) {
                n += 1;
            }
        }
    }
    n
}

/// Where a world point is drawn in the diorama's 1920×1080 image at `time` (the middle's view).
fn diorama_device(time: f64, (x, y): (f64, f64)) -> (u32, u32) {
    let scale = SIZE.0 as f64 / VIEWPORT.0;
    let logical = (x - camera_x(time) + VIEWPORT.0 / 2.0, y + VIEWPORT.1 / 2.0);
    ((logical.0 * scale) as u32, (logical.1 * scale) as u32)
}

/// The diorama: the flame is bright, well above the frame's average, the cut-paper title is intact over
/// the final pass, and the frame is not mostly black.
pub fn check_diorama(rgba: &[u8], time: f64) -> Result<(), String> {
    let (fx, fy) = diorama_device(time, FLAME);
    let flame = pixel(rgba, SIZE.0, fx, fy);
    let mean = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&p| luma(p))
        .sum::<f64>()
        / (SIZE.0 * SIZE.1) as f64;
    if luma(flame) < 150.0 || luma(flame) < mean + 60.0 {
        return Err(format!(
            "the flame at ({fx}, {fy}) is {flame:?}, not bright (the frame's mean luma {mean:.0})"
        ));
    }
    let title = count_near(rgba, SIZE.0, (660, 80, 1260, 200), CREAM, 2);
    if title < 2000 {
        return Err(format!("only {title} cream pixels in the title"));
    }
    let black = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] < 4 && p[1] < 4 && p[2] < 4)
        .count();
    if black * 100 > (SIZE.0 * SIZE.1) as usize {
        return Err(format!("{black} pixels are black"));
    }
    Ok(())
}

/// The diorama with the camera panning differs from it still, where motion blur exists.
pub fn check_motion(panning: &[u8], still: &[u8], blur_supported: bool) -> Result<(), String> {
    let differs = panning != still;
    match (blur_supported, differs) {
        (true, false) => Err("motion blur changed nothing".into()),
        (false, true) => Err("without motion blur the frames should match".into()),
        _ => Ok(()),
    }
}

/// The grid: the title row shows, and each panel's halves differ, except motion blur where
/// the device has none and compression where it takes only PNG pages.
pub fn check_grid(rgba: &[u8], blur_supported: bool, compressed: bool) -> Result<(), String> {
    let title = count_near(rgba, SIZE.0, (700, 30, 1220, 110), CREAM, 2);
    if title < 2000 {
        return Err(format!("only {title} cream pixels in the grid's title"));
    }
    let _ = HEADER;
    for (i, panel) in PANELS.iter().enumerate() {
        let (ax, ay) = tile_origin(i, 0);
        let (bx, by) = tile_origin(i, 1);
        let mut differ = 0;
        // Below the labels and the row divider, right of the pair divider (on the left tile
        // only): those differ anyway.
        for y in 30..TILE.1 {
            for x in 4..TILE.0 {
                if pixel(rgba, SIZE.0, ax + x, ay + y) != pixel(rgba, SIZE.0, bx + x, by + y) {
                    differ += 1;
                }
            }
        }
        let expected = match panel.name {
            "motion blur" => blur_supported,
            "compression" => compressed,
            _ => true,
        };
        if expected && differ < 50 {
            return Err(format!(
                "{}: off and on differ in only {differ} pixels",
                panel.name
            ));
        }
        if !expected && differ > 0 {
            return Err(format!(
                "{}: off and on should match, {differ} pixels differ",
                panel.name
            ));
        }
    }
    Ok(())
}
