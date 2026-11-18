//! Living Minds, the walkable village, map build 7: the villagers' four facings and walk, and
//! every figure reduced to the map's pixels (`DECISIONS.md`, Nov 17, "Four facings and a walk",
//! "Reduce them to pixels", and "the figures' pixel size, fear colour and shadow").

use engine_render::image::Image;
use minds_village::figures::{
    FIGURE_SIZE, FOOT_LINE, Facing, PIXEL_SIZE, WALK_FRAMES, draw_villager, shadow_ellipse,
    to_pixels, traveller_frame,
};
use minds_village::sim::Figure;
use minds_village::tile_art::Palette;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const SEED: u64 = 1;
const INK: [u8; 3] = [0x3f, 0x2b, 0x22];
const PALE_BUFF: [u8; 3] = [0xe6, 0xd3, 0xb6];

fn palette() -> Palette {
    minds_village::figures::figure_palette().unwrap()
}

fn pixel(image: &Image, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * image.size().0 + x) * 4) as usize;
    image.rgba()[at..at + 4].try_into().unwrap()
}

fn alpha(image: &Image, x: u32, y: u32) -> u8 {
    pixel(image, x, y)[3]
}

/// The rows a picture's solid pixels span: its top and its bottom.
fn rows(image: &Image) -> (u32, u32) {
    let (width, height) = image.size();
    let solid = |y: u32| (0..width).any(|x| alpha(image, x, y) > 128);
    let top = (0..height).find(|&y| solid(y)).expect("a figure");
    let bottom = (0..height).rev().find(|&y| solid(y)).expect("a figure");
    (top, bottom)
}

/// How many solid pixels are this colour.
fn count(image: &Image, colour: [u8; 3]) -> usize {
    image
        .rgba()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[3] > 128 && p[..3] == colour)
        .count()
}

fn frame(figure: Figure, facing: Facing, step: usize) -> Image {
    traveller_frame(&draw_villager(figure, SEED), facing, step)
}

/// Each villager's sheet is the traveller's shape: a row a facing, a column a frame of the walk,
/// each frame a figure's size, its feet on the foot line and its corners clear.
#[test]
fn each_villager_has_four_facings_of_four_frames() {
    for figure in Figure::ALL {
        let sheet = draw_villager(figure, SEED);
        assert_eq!(
            sheet.size(),
            (FIGURE_SIZE.0 * WALK_FRAMES as u32, FIGURE_SIZE.1 * 4),
            "{}",
            figure.name()
        );
        for facing in Facing::ALL {
            for step in 0..WALK_FRAMES {
                let image = traveller_frame(&sheet, facing, step);
                let (width, height) = image.size();
                for (x, y) in [
                    (0, 0),
                    (width - 1, 0),
                    (0, height - 1),
                    (width - 1, height - 1),
                ] {
                    assert_eq!(
                        alpha(&image, x, y),
                        0,
                        "{} {facing:?} {step}",
                        figure.name()
                    );
                }
                let (top, bottom) = rows(&image);
                assert!(
                    bottom.abs_diff(FOOT_LINE) <= 3,
                    "{} {facing:?} {step} stands at {bottom}",
                    figure.name()
                );
                assert!(
                    top >= 2,
                    "{} {facing:?} {step} touches the top",
                    figure.name()
                );
            }
        }
    }
}

/// The four facings differ, the front shows a face the back does not, and the right is the left
/// turned over.
#[test]
fn a_villagers_facings_differ_and_the_back_shows_no_face() {
    for figure in Figure::ALL {
        let standing: Vec<Image> = Facing::ALL
            .iter()
            .map(|&facing| frame(figure, facing, 1))
            .collect();
        for first in 0..standing.len() {
            for second in first + 1..standing.len() {
                assert_ne!(
                    standing[first].rgba(),
                    standing[second].rgba(),
                    "{} {first} {second}",
                    figure.name()
                );
            }
        }
        let (front, back) = (&standing[0], &standing[1]);
        assert!(
            count(front, PALE_BUFF) > count(back, PALE_BUFF) + 50,
            "{}: a face in front ({}) and none behind ({})",
            figure.name(),
            count(front, PALE_BUFF),
            count(back, PALE_BUFF)
        );
        for step in 0..WALK_FRAMES {
            let (left, right) = (
                frame(figure, Facing::West, step),
                frame(figure, Facing::East, step),
            );
            let (width, height) = left.size();
            for y in 0..height {
                for x in 0..width {
                    assert_eq!(
                        pixel(&left, x, y),
                        pixel(&right, width - 1 - x, y),
                        "{} frame {step} at {x}, {y}",
                        figure.name()
                    );
                }
            }
        }
    }
}

/// Each facing's four frames are a walk: every frame differs from the next, and the passing
/// frames stand a little taller, the body lifted over the leg.
#[test]
fn each_villager_walks_in_four_frames() {
    for figure in Figure::ALL {
        for facing in Facing::ALL {
            let frames: Vec<Image> = (0..WALK_FRAMES)
                .map(|step| frame(figure, facing, step))
                .collect();
            for step in 0..WALK_FRAMES {
                let next = (step + 1) % WALK_FRAMES;
                assert_ne!(
                    frames[step].rgba(),
                    frames[next].rgba(),
                    "{} {facing:?} {step} and {next}",
                    figure.name()
                );
            }
            let top = |step: usize| rows(&frames[step]).0;
            assert!(
                top(1) < top(0) && top(3) < top(2),
                "{} {facing:?} lifts as it passes",
                figure.name()
            );
        }
    }
}

/// The villagers are drawn with their kept seeds: the same seed, the same sheet; another seed, a
/// slightly different build.
#[test]
fn a_seed_draws_the_same_villager_every_time() {
    for figure in Figure::ALL {
        assert_eq!(
            draw_villager(figure, 7).rgba(),
            draw_villager(figure, 7).rgba()
        );
        assert_ne!(
            draw_villager(figure, 7).rgba(),
            draw_villager(figure, 8).rgba()
        );
    }
}

/// Reducing to pixels halves each side ("32×48, as the ground"): every pixel is clear or solid,
/// every solid one is a palette colour, and the edge of every shape is the ink line.
#[test]
fn a_figure_reduced_to_pixels_is_hard_edged_in_the_palette_with_an_ink_edge() {
    let palette = palette();
    assert_eq!(
        PIXEL_SIZE,
        (FIGURE_SIZE.0 / 2, FIGURE_SIZE.1 / 2),
        "a figure is shown at half its drawn size"
    );
    for figure in Figure::ALL {
        let sheet = to_pixels(&draw_villager(figure, SEED), &palette);
        let (width, height) = sheet.size();
        assert_eq!(
            (width, height),
            (PIXEL_SIZE.0 * WALK_FRAMES as u32, PIXEL_SIZE.1 * 4)
        );
        for y in 0..height {
            for x in 0..width {
                let p = pixel(&sheet, x, y);
                assert!(
                    p[3] == 0 || p[3] == 255,
                    "{} at {x}, {y}: {p:?}",
                    figure.name()
                );
                if p[3] == 0 {
                    continue;
                }
                let rgb = [p[0], p[1], p[2]];
                assert_eq!(
                    palette.rgb(palette.nearest(rgb)),
                    rgb,
                    "{} at {x}, {y}",
                    figure.name()
                );
                let clear_beside = [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().any(|&(dx, dy)| {
                    let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                    nx < 0
                        || ny < 0
                        || nx >= i64::from(width)
                        || ny >= i64::from(height)
                        || alpha(&sheet, nx as u32, ny as u32) == 0
                });
                if clear_beside {
                    assert_eq!(rgb, INK, "{} at {x}, {y}: the edge is ink", figure.name());
                }
            }
        }
        // Still a figure: a face in front, feet near the bottom of each frame.
        let front = traveller_frame_pixels(&sheet, Facing::South, 1);
        assert!(count(&front, PALE_BUFF) > 8, "{}: a face", figure.name());
        let (_, bottom) = rows(&front);
        assert!(
            bottom.abs_diff(FOOT_LINE / 2) <= 2,
            "{}: feet at {bottom}",
            figure.name()
        );
    }
}

/// A thin ink line between two fills survives the halving: a two-texel ink stripe becomes a
/// one-pixel one, with the fill kept on both sides of it.
#[test]
fn a_thin_ink_line_survives_reduction() {
    let palette = palette();
    let fill = PALE_BUFF;
    let (width, height) = (12_u32, 8_u32);
    let mut rgba = Vec::new();
    for _ in 0..height {
        for x in 0..width {
            let colour = if x == 4 || x == 5 { INK } else { fill };
            rgba.extend_from_slice(&[colour[0], colour[1], colour[2], 255]);
        }
    }
    let reduced = to_pixels(&Image::new((width, height), rgba).unwrap(), &palette);
    assert_eq!(reduced.size(), (6, 4));
    for y in 1..3 {
        let line: Vec<[u8; 3]> = (0..6)
            .map(|x| {
                let p = pixel(&reduced, x, y);
                [p[0], p[1], p[2]]
            })
            .collect();
        assert_eq!(line[2], INK, "row {y}: the line: {line:?}");
        assert_eq!(
            (line[1], line[3]),
            (fill, fill),
            "row {y}: the fill each side: {line:?}"
        );
    }
}

/// The shadow is a hard flat ellipse ("Hard ellipse at the feet"): one dark palette colour, about
/// three quarters opaque so it reads on the dark planks too (Nov 18, "More opaque everywhere"), wider than it is tall, its middle solid and its corners clear.
#[test]
fn the_shadow_is_a_hard_mostly_opaque_ellipse() {
    let palette = palette();
    let shadow = shadow_ellipse();
    let (width, height) = shadow.size();
    assert!(width > 2 * height, "{width} by {height}");
    assert!(width <= PIXEL_SIZE.0, "no wider than a figure");
    let mut alphas = std::collections::BTreeSet::new();
    let mut colours = std::collections::BTreeSet::new();
    for y in 0..height {
        for x in 0..width {
            let p = pixel(&shadow, x, y);
            alphas.insert(p[3]);
            if p[3] > 0 {
                colours.insert([p[0], p[1], p[2]]);
            }
        }
    }
    assert_eq!(colours.len(), 1, "one colour: {colours:?}");
    let colour = *colours.iter().next().unwrap();
    assert_eq!(
        palette.rgb(palette.nearest(colour)),
        colour,
        "a palette colour"
    );
    assert!(
        palette.lightness(palette.nearest(colour)) < 0.3,
        "a dark one"
    );
    let solid: Vec<u8> = alphas.into_iter().filter(|&a| a > 0).collect();
    assert_eq!(solid.len(), 1, "one see-through amount: {solid:?}");
    assert!(
        (180..=200).contains(&solid[0]),
        "about three quarters: {}",
        solid[0]
    );
    assert!(pixel(&shadow, width / 2, height / 2)[3] > 0);
    assert_eq!(pixel(&shadow, 0, 0)[3], 0);
    assert_eq!(pixel(&shadow, width - 1, height - 1)[3], 0);
}

fn traveller_frame_pixels(sheet: &Image, facing: Facing, step: usize) -> Image {
    minds_village::figures::pixel_frame(sheet, facing, step)
}

/// Each villager is drawn with a seed of its own from its kind's shapes (Nov 18, "A build per
/// villager"): its kind's kept seed mixed with its name, so no two villagers share a seed and two
/// of one kind differ in build.
#[test]
fn each_villager_has_a_build_of_its_own() {
    use minds_village::show::villager_seed;
    let people = minds_village::sim::people();
    let seeds: std::collections::BTreeSet<u64> = people
        .iter()
        .map(|(name, figure)| villager_seed(name, *figure))
        .collect();
    assert_eq!(seeds.len(), people.len(), "a seed each");
    assert_eq!(
        villager_seed("ann", Figure::Woman),
        villager_seed("ann", Figure::Woman)
    );
    let men: Vec<&String> = people
        .iter()
        .filter(|(_, figure)| *figure == Figure::Man)
        .map(|(name, _)| name)
        .take(2)
        .collect();
    assert_ne!(
        draw_villager(Figure::Man, villager_seed(men[0], Figure::Man)).rgba(),
        draw_villager(Figure::Man, villager_seed(men[1], Figure::Man)).rgba(),
        "{} and {}",
        men[0],
        men[1]
    );
}

/// The villagers' sheet the map draws is what the code makes, byte for byte: every villager's
/// walk sheet drawn with its own seed and reduced to pixels, ten a row in the people document's
/// order (`assets/figures/villagers.png`, made by `minds-village-tiles`).
#[test]
fn the_committed_villagers_sheet_is_made_from_their_seeds() {
    use minds_village::figures::villagers_sheet;
    let made = villagers_sheet(&minds_village::sim::people(), &palette());
    let committed = Image::decode_png(include_bytes!("../assets/figures/villagers.png")).unwrap();
    assert_eq!(committed.size(), made.size());
    assert!(
        committed.rgba() == made.rgba(),
        "run minds-village-tiles to make it again"
    );
    assert_eq!(made.size(), (PIXEL_SIZE.0 * 4 * 10, PIXEL_SIZE.1 * 4 * 5));
}
