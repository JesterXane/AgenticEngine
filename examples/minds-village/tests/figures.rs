//! Living Minds showcase: the four villager figures, drawn in code (`DECISIONS.md`, "Living
//! Minds showcase art, the follow-ups": a man, a woman, a child and an elder, drawn by Rust
//! functions through the asset pipeline's code route). These check the pictures themselves; the
//! pipeline's record of them is `tests/figure_records.rs`.

use engine_render::image::Image;
use minds_village::figures::{FIGURE_SIZE, FOOT_LINE, draw, shadow};
use minds_village::sim::Figure;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const SEED: u64 = 1;

fn alpha(image: &Image, x: u32, y: u32) -> u8 {
    image.rgba()[((y * image.size().0 + x) * 4 + 3) as usize]
}

/// The rows a figure's solid pixels span: its top and its bottom.
fn span(image: &Image) -> (u32, u32) {
    let (width, height) = image.size();
    let solid = |y: u32| (0..width).any(|x| alpha(image, x, y) > 128);
    let top = (0..height).find(|&y| solid(y)).expect("a figure");
    let bottom = (0..height).rev().find(|&y| solid(y)).expect("a figure");
    (top, bottom)
}

fn solid_pixels(image: &Image) -> usize {
    image
        .rgba()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[3] > 128)
        .count()
}

/// Every figure is a cut-out of the same size standing on the same line, so they can share an
/// atlas and a place on the plan.
#[test]
fn every_figure_is_a_cut_out_standing_on_the_foot_line() {
    for figure in Figure::ALL {
        let image = draw(figure, SEED);
        assert_eq!(image.size(), FIGURE_SIZE, "{}", figure.name());
        let (width, height) = image.size();
        for (x, y) in [
            (0, 0),
            (width - 1, 0),
            (0, height - 1),
            (width - 1, height - 1),
        ] {
            assert_eq!(alpha(&image, x, y), 0, "{}: a clear corner", figure.name());
        }
        let (top, bottom) = span(&image);
        assert!(
            bottom.abs_diff(FOOT_LINE) <= 2,
            "{} stands at {bottom}, not {FOOT_LINE}",
            figure.name()
        );
        assert!(top >= 2, "{} touches the top", figure.name());
        // A figure, not a speck and not a block.
        let share = solid_pixels(&image) as f64 / f64::from(width * height);
        assert!((0.12..0.6).contains(&share), "{}: {share}", figure.name());
    }
}

/// The four can be told apart: no two are the same picture, the child is the shortest and the
/// man and the woman stand taller than the stooped elder.
#[test]
fn the_four_figures_differ() {
    let pictures: Vec<Image> = Figure::ALL.iter().map(|&f| draw(f, SEED)).collect();
    for first in 0..pictures.len() {
        for second in first + 1..pictures.len() {
            assert_ne!(pictures[first].rgba(), pictures[second].rgba());
        }
    }
    let height = |figure: Figure| {
        let (top, bottom) = span(&draw(figure, SEED));
        bottom - top
    };
    let (man, woman, child, elder) = (
        height(Figure::Man),
        height(Figure::Woman),
        height(Figure::Child),
        height(Figure::Elder),
    );
    assert!(
        child + 12 < man && child + 12 < woman,
        "{child} {man} {woman}"
    );
    assert!(child < elder, "{child} {elder}");
    assert!(elder < man, "the elder stoops: {elder} {man}");
}

/// A figure is light in tone, since the showcase tints it by the villager's fear, with a dark
/// ink line round it as the game's pictures have.
#[test]
fn a_figure_is_light_with_an_ink_outline() {
    for figure in Figure::ALL {
        let image = draw(figure, SEED);
        let (mut light, mut dark, mut solid) = (0, 0, 0);
        for pixel in image
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] > 128)
        {
            let tone = (u32::from(pixel[0]) + u32::from(pixel[1]) + u32::from(pixel[2])) / 3;
            solid += 1;
            if tone > 150 {
                light += 1;
            } else if tone < 90 {
                dark += 1;
            }
        }
        assert!(
            light * 100 > solid * 55,
            "{}: {light} of {solid} light",
            figure.name()
        );
        assert!(
            dark * 100 > solid * 8,
            "{}: {dark} of {solid} ink",
            figure.name()
        );
    }
}

/// The seed is the recipe's: the same seed draws the same picture, and another seed a villager
/// of slightly different build.
#[test]
fn a_seed_draws_the_same_figure_every_time() {
    for figure in Figure::ALL {
        assert_eq!(draw(figure, 7).rgba(), draw(figure, 7).rgba());
        assert_ne!(
            draw(figure, 7).rgba(),
            draw(figure, 8).rgba(),
            "{}",
            figure.name()
        );
    }
}

/// A figure's shadow is its shape in black, spread a few texels past its edge and fading out:
/// solid under the figure's middle, part-clear just outside it, and clear far from it.
#[test]
fn a_shadow_is_the_figures_shape_spread_and_softened() {
    for figure in Figure::ALL {
        let picture = draw(figure, SEED);
        let shade = shadow(&picture);
        assert_eq!(shade.size(), picture.size());
        let (width, height) = picture.size();
        let (mut under, mut beyond, mut soft) = (0, 0, 0);
        for y in 0..height {
            for x in 0..width {
                let at = ((y * width + x) * 4) as usize;
                assert_eq!(shade.rgba()[at..at + 3], [0, 0, 0], "black");
                let (figure_alpha, shadow_alpha) = (alpha(&picture, x, y), alpha(&shade, x, y));
                if figure_alpha > 250 && shadow_alpha > 200 {
                    under += 1;
                }
                if figure_alpha == 0 && shadow_alpha > 0 {
                    beyond += 1;
                    if shadow_alpha < 200 {
                        soft += 1;
                    }
                }
            }
        }
        assert!(
            under > 300,
            "{}: solid under the figure: {under}",
            figure.name()
        );
        assert!(
            beyond > 200,
            "{}: it spreads past the figure: {beyond}",
            figure.name()
        );
        assert!(
            soft * 2 > beyond,
            "{}: and fades there: {soft} of {beyond}",
            figure.name()
        );
        assert_eq!(alpha(&shade, 0, 0), 0, "{}: clear far away", figure.name());
    }
}
