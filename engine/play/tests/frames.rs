//! Track D+Q step 5c, frames, contact sheets and files (`DECISIONS.md`, 2026-11-30, "Track D+Q
//! step 5, the play tool" and "Track D+Q step 5c, the play tool's debug view").

use engine_play::contact_sheet;
#[cfg(not(target_arch = "wasm32"))]
use engine_play::{LogLine, write};
use engine_render::image::Image;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn solid(w: u32, h: u32, rgb: [u8; 3]) -> Image {
    Image::new(
        (w, h),
        [rgb[0], rgb[1], rgb[2], 255].repeat((w * h) as usize),
    )
    .unwrap()
}

#[test]
fn a_contact_sheet_shrinks_frames_into_a_grid_with_their_steps() {
    let frames = vec![
        (12, solid(80, 40, [200, 0, 0])),
        (345, solid(80, 40, [0, 200, 0])),
        (6789, solid(80, 40, [0, 0, 200])),
    ];
    // Two across, each shrunk by 4 (20 by 10) over a label strip 21 tall, a gap of 4 between.
    let sheet = contact_sheet(&frames, 2, 4);
    assert_eq!(sheet.size(), (2 * 20 + 3 * 4, 2 * (10 + 21) + 3 * 4));
    let at = |x: u32, y: u32| {
        let i = ((y * sheet.size().0 + x) * 4) as usize;
        [sheet.rgba()[i], sheet.rgba()[i + 1], sheet.rgba()[i + 2]]
    };
    // Each thumbnail, in order, left to right, then down.
    assert_eq!(at(4 + 10, 4 + 5), [200, 0, 0]);
    assert_eq!(at(4 + 20 + 4 + 10, 4 + 5), [0, 200, 0]);
    assert_eq!(at(4 + 10, 4 + 31 + 4 + 5), [0, 0, 200]);
    // Under each, a white strip with its step in dark digits.
    let strip = |x0: u32, y0: u32| -> (usize, usize) {
        let mut dark = 0;
        let mut white = 0;
        for y in y0..y0 + 21 {
            for x in x0..x0 + 20 {
                match at(x, y) {
                    [255, 255, 255] => white += 1,
                    [r, _, _] if r < 80 => dark += 1,
                    _ => {}
                }
            }
        }
        (dark, white)
    };
    let (dark, white) = strip(4, 4 + 10);
    assert!(
        dark > 10 && white > 100,
        "a label: {dark} dark, {white} white"
    );
    // More digits, more ink.
    assert!(
        strip(4, 4 + 31 + 4 + 10).0 > dark,
        "6789 has more ink than 12"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_run_is_written_as_frames_a_sheet_and_a_log() {
    let dir = std::env::temp_dir().join(format!("engine-play-write-{}", std::process::id()));
    let frames = vec![
        (3, solid(8, 4, [10, 20, 30])),
        (40, solid(8, 4, [40, 50, 60])),
    ];
    let log = vec![
        LogLine {
            step: 3,
            what: "jumped".into(),
        },
        LogLine {
            step: 40,
            what: "landed".into(),
        },
    ];
    let written = write(&dir, "run", &frames, &log).unwrap();
    let names: Vec<String> = written
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names,
        [
            "run-step00003.png",
            "run-step00040.png",
            "run-sheet.png",
            "run-log.txt"
        ]
    );
    let text = std::fs::read_to_string(dir.join("run-log.txt")).unwrap();
    assert_eq!(text, "step 3: jumped\nstep 40: landed\n");
    let png = std::fs::read(dir.join("run-step00040.png")).unwrap();
    assert_eq!(Image::decode_png(&png).unwrap().rgba()[..3], [40, 50, 60]);
    std::fs::remove_dir_all(&dir).unwrap();
}
