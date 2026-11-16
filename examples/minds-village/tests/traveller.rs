//! Living Minds showcase: the player's figure, a traveller in a cloak, drawn in code in four
//! facings with a walk cycle (`DECISIONS.md`, Nov 16, "map build 8, the player's figure"). These
//! check the pictures themselves; the pipeline's record of them is `tests/figure_records.rs`.

use engine_render::image::Image;
use minds_village::figures::{
    FIGURE_SIZE, FOOT_LINE, Facing, STEP_SECONDS, WALK_FRAMES, draw, draw_traveller, facing_of,
    traveller_frame, walk_frame,
};
use minds_village::sim::Figure;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const SEED: u64 = 1;

fn alpha(image: &Image, x: u32, y: u32) -> u8 {
    image.rgba()[((y * image.size().0 + x) * 4 + 3) as usize]
}

/// The rows a picture's solid pixels span: its top and its bottom.
fn rows(image: &Image) -> (u32, u32) {
    let (width, height) = image.size();
    let solid = |y: u32| (0..width).any(|x| alpha(image, x, y) > 128);
    let top = (0..height).find(|&y| solid(y)).expect("a figure");
    let bottom = (0..height).rev().find(|&y| solid(y)).expect("a figure");
    (top, bottom)
}

/// How wide its solid pixels are in the rows from `from` to `to`.
fn width_between(image: &Image, from: u32, to: u32) -> u32 {
    let (width, _) = image.size();
    let columns: Vec<u32> = (0..width)
        .filter(|&x| (from..=to).any(|y| alpha(image, x, y) > 128))
        .collect();
    match (columns.first(), columns.last()) {
        (Some(left), Some(right)) => right - left + 1,
        _ => 0,
    }
}

fn solid(image: &Image) -> Vec<[u8; 4]> {
    image
        .rgba()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[3] > 128)
        .copied()
        .collect()
}

fn tone(pixel: &[u8; 4]) -> u32 {
    (u32::from(pixel[0]) + u32::from(pixel[1]) + u32::from(pixel[2])) / 3
}

fn frame(facing: Facing, step: usize) -> Image {
    traveller_frame(&draw_traveller(SEED), facing, step)
}

/// The sheet holds every facing's walk, a row a facing and a column a frame, each frame the size
/// of a villager's picture, so the player can share their atlas and their place on the map.
#[test]
fn the_sheet_is_four_facings_of_four_frames() {
    assert_eq!(WALK_FRAMES, 4);
    let sheet = draw_traveller(SEED);
    assert_eq!(
        sheet.size(),
        (FIGURE_SIZE.0 * WALK_FRAMES as u32, FIGURE_SIZE.1 * 4)
    );
    for facing in Facing::ALL {
        for step in 0..WALK_FRAMES {
            let image = traveller_frame(&sheet, facing, step);
            assert_eq!(image.size(), FIGURE_SIZE);
            let (width, height) = image.size();
            for (x, y) in [
                (0, 0),
                (width - 1, 0),
                (0, height - 1),
                (width - 1, height - 1),
            ] {
                assert_eq!(alpha(&image, x, y), 0, "{facing:?} {step}: a clear corner");
            }
            let (top, bottom) = rows(&image);
            assert!(
                bottom.abs_diff(FOOT_LINE) <= 2,
                "{facing:?} {step} stands at {bottom}, not {FOOT_LINE}"
            );
            assert!(top >= 2, "{facing:?} {step} touches the top");
            let share = solid(&image).len() as f64 / f64::from(width * height);
            assert!((0.12..0.6).contains(&share), "{facing:?} {step}: {share}");
        }
    }
}

/// The traveller faces four ways: no two facings are the same picture, the front shows a face
/// under the hood and the back shows none, and the right is the left turned over.
#[test]
fn the_four_facings_differ_and_the_right_is_the_left_turned_over() {
    let standing: Vec<Image> = Facing::ALL.iter().map(|&facing| frame(facing, 1)).collect();
    for first in 0..standing.len() {
        for second in first + 1..standing.len() {
            assert_ne!(standing[first].rgba(), standing[second].rgba());
        }
    }
    // The face's pale skin, in the head's rows.
    let skin = |image: &Image| {
        let (width, _) = image.size();
        let (top, _) = rows(image);
        (top..top + 22)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let at = ((y * width + x) * 4) as usize;
                let p = &image.rgba()[at..at + 4];
                p[3] > 128 && tone(&[p[0], p[1], p[2], p[3]]) > 190
            })
            .count()
    };
    let (front, back) = (frame(Facing::South, 1), frame(Facing::North, 1));
    assert!(skin(&front) > 30, "a face under the hood: {}", skin(&front));
    assert_eq!(skin(&back), 0, "the back of the hood");
    for step in 0..WALK_FRAMES {
        let (left, right) = (frame(Facing::West, step), frame(Facing::East, step));
        let (width, height) = left.size();
        for y in 0..height {
            for x in 0..width {
                let a = ((y * width + x) * 4) as usize;
                let b = ((y * width + (width - 1 - x)) * 4) as usize;
                assert_eq!(
                    left.rgba()[a..a + 4],
                    right.rgba()[b..b + 4],
                    "frame {step} at {x}, {y}"
                );
            }
        }
    }
}

/// Each facing's four frames are a walk: every frame differs from the next, the strides (the
/// first and the third) reach wider at the feet from the side than the passing frames do, and
/// the passing frames stand a little taller, the body lifted over the leg.
#[test]
fn each_facing_walks_in_four_frames() {
    for facing in Facing::ALL {
        let frames: Vec<Image> = (0..WALK_FRAMES).map(|step| frame(facing, step)).collect();
        for step in 0..WALK_FRAMES {
            let next = (step + 1) % WALK_FRAMES;
            assert_ne!(
                frames[step].rgba(),
                frames[next].rgba(),
                "{facing:?} {step} and {next}"
            );
        }
        let top = |step: usize| rows(&frames[step]).0;
        assert!(
            top(1) < top(0) && top(3) < top(2),
            "{facing:?} lifts as it passes"
        );
    }
    let feet = |step: usize| {
        let image = frame(Facing::West, step);
        width_between(&image, FOOT_LINE - 12, FOOT_LINE)
    };
    assert!(
        feet(0) > feet(1) + 6 && feet(2) > feet(3) + 6,
        "strides {} {} passing {} {}",
        feet(0),
        feet(2),
        feet(1),
        feet(3)
    );
}

/// The traveller is darker and warmer than any villager, so it stands apart from them without a
/// marker, and has the same dark ink line round it.
#[test]
fn the_traveller_is_darker_and_warmer_than_the_villagers_with_an_ink_line() {
    let mean = |image: &Image| {
        let pixels = solid(image);
        let sum: u32 = pixels.iter().map(tone).sum();
        f64::from(sum) / pixels.len() as f64
    };
    let warmth = |image: &Image| {
        let pixels = solid(image);
        let sum: i64 = pixels
            .iter()
            .map(|p| i64::from(p[0]) - i64::from(p[2]))
            .sum();
        sum as f64 / pixels.len() as f64
    };
    for facing in Facing::ALL {
        let traveller = frame(facing, 1);
        for figure in Figure::ALL {
            let villager = draw(figure, SEED);
            assert!(
                mean(&traveller) + 30.0 < mean(&villager),
                "{facing:?} against the {}: {} {}",
                figure.name(),
                mean(&traveller),
                mean(&villager)
            );
            assert!(
                warmth(&traveller) > warmth(&villager),
                "{facing:?} against the {}",
                figure.name()
            );
        }
        // The ink line: the darkest tone, round the edge of the cut-out.
        let ink = solid(&traveller).iter().filter(|p| tone(p) < 50).count();
        assert!(
            ink * 100 > solid(&traveller).len() * 8,
            "{facing:?}: {ink} ink"
        );
    }
}

/// The seed is the recipe's: the same seed draws the same sheet, and another a traveller of
/// slightly different build.
#[test]
fn a_seed_draws_the_same_traveller_every_time() {
    assert_eq!(draw_traveller(7).rgba(), draw_traveller(7).rgba());
    assert_ne!(draw_traveller(7).rgba(), draw_traveller(8).rgba());
}

/// Which facing a way of walking shows: the larger part of the way wins, and a still player
/// keeps facing south, toward the viewer.
#[test]
fn a_way_of_walking_shows_its_facing() {
    assert_eq!(facing_of((0.0, 1.0)), Facing::South);
    assert_eq!(facing_of((0.0, -1.0)), Facing::North);
    assert_eq!(facing_of((-1.0, 0.2)), Facing::West);
    assert_eq!(facing_of((1.0, -0.4)), Facing::East);
    assert_eq!(facing_of((0.3, -0.9)), Facing::North);
    assert_eq!(facing_of((0.0, 0.0)), Facing::South);
}

/// A walking player shows each frame for an eighth of a second, so a cycle is half a second, a
/// tile at the walking pace; a still one shows the passing frame.
#[test]
fn the_walk_steps_a_frame_every_eighth_of_a_second() {
    assert_eq!(STEP_SECONDS, 0.125);
    assert_eq!(walk_frame(None), 1);
    assert_eq!(walk_frame(Some(0.0)), 0);
    assert_eq!(walk_frame(Some(0.124)), 0);
    assert_eq!(walk_frame(Some(0.125)), 1);
    assert_eq!(walk_frame(Some(0.3)), 2);
    assert_eq!(walk_frame(Some(0.4)), 3);
    assert_eq!(walk_frame(Some(0.5)), 0);
    assert_eq!(walk_frame(Some(10.0 + 0.26)), 2);
}
