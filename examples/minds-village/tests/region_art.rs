//! Living Minds showcase: the region pictures on the plan (`DECISIONS.md`, "Living Minds
//! showcase, the owner's scoring and what follows from it": the showcase's seed picks among the
//! owner's keeps). A kept master is cropped and shrunk to its region's rectangle by
//! `minds-village-pack`, and the small pictures are what the showcase loads.

use engine_render::image::Image;
use minds_village::plan::region_rect;
use minds_village::region_art::{REGION_ART, keeps, pick, shrink, without_paper_edge};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn pixel(image: &Image, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * image.size().0 + x) * 4) as usize;
    image.rgba()[at..at + 4].try_into().unwrap()
}

/// Shrinking averages the pixels each new pixel covers.
#[test]
fn shrinking_averages_what_each_pixel_covers() {
    // Four by two: a left half of two tones and a right half of one.
    let mut rgba = Vec::new();
    for _row in 0..2 {
        for tone in [0_u8, 100, 200, 200] {
            rgba.extend_from_slice(&[tone, tone, tone, 255]);
        }
    }
    let small = shrink(&Image::new((4, 2), rgba).unwrap(), (2, 1));
    assert_eq!(small.size(), (2, 1));
    assert_eq!(pixel(&small, 0, 0), [50, 50, 50, 255]);
    assert_eq!(pixel(&small, 1, 0), [200, 200, 200, 255]);
}

/// A master wider than its rectangle loses its sides, not its proportions: the middle is kept.
#[test]
fn a_master_is_cropped_about_its_middle_to_the_rectangles_shape() {
    // Six by two: red at both ends, blue in the middle four.
    let mut rgba = Vec::new();
    for _row in 0..2 {
        for x in 0..6 {
            let colour = if (1..5).contains(&x) {
                [0, 0, 255, 255]
            } else {
                [255, 0, 0, 255]
            };
            rgba.extend_from_slice(&colour);
        }
    }
    let wide = Image::new((6, 2), rgba).unwrap();
    // A two-to-one rectangle keeps the middle four columns.
    let cropped = shrink(&wide, (2, 1));
    assert_eq!(pixel(&cropped, 0, 0), [0, 0, 255, 255]);
    assert_eq!(pixel(&cropped, 1, 0), [0, 0, 255, 255]);
    // A taller one loses its top and bottom instead.
    let mut rgba = Vec::new();
    for y in 0..6 {
        for _x in 0..2 {
            let colour = if (2..4).contains(&y) {
                [0, 255, 0, 255]
            } else {
                [255, 0, 0, 255]
            };
            rgba.extend_from_slice(&colour);
        }
    }
    let tall = Image::new((2, 6), rgba).unwrap();
    assert_eq!(pixel(&shrink(&tall, (2, 2)), 0, 0), [0, 255, 0, 255]);
    assert_eq!(pixel(&shrink(&tall, (2, 2)), 1, 1), [0, 255, 0, 255]);
}

/// The packed pictures the showcase loads: every region the owner kept a master for, each
/// picture a PNG the size of its region's rectangle.
#[test]
fn every_packed_picture_fits_its_regions_rectangle() {
    assert!(
        REGION_ART.len() >= 7,
        "{} regions have pictures",
        REGION_ART.len()
    );
    for (region, pictures) in REGION_ART {
        let rect = region_rect(region).unwrap_or_else(|| panic!("{region} isn't on the plan"));
        assert!(!pictures.is_empty(), "{region}");
        assert_eq!(keeps(region), pictures.len());
        for bytes in *pictures {
            let image = Image::decode_png(bytes).unwrap();
            assert_eq!(
                image.size(),
                (rect.width as u32, rect.height as u32),
                "{region}"
            );
        }
    }
    for region in ["mill", "market", "farm", "ford", "smithy", "chapel", "wood"] {
        assert!(keeps(region) >= 3, "{region} has {} keeps", keeps(region));
    }
}

/// The seed picks which of the owner's keeps a region shows: the same seed the same picture,
/// and over a few seeds every keep of a region gets its turn.
#[test]
fn the_seed_picks_among_the_keeps() {
    for (region, pictures) in REGION_ART {
        let mut shown = vec![false; pictures.len()];
        for seed in 0..40 {
            let which = pick(seed, region).unwrap();
            assert!(which < pictures.len());
            assert_eq!(pick(seed, region), Some(which), "{region}: the same again");
            shown[which] = true;
        }
        assert!(shown.iter().all(|&seen| seen), "{region}: {shown:?}");
    }
    assert_eq!(pick(1, "no such region"), None);
    assert_eq!(keeps("no such region"), 0);
    // Not every region turns over together.
    let differs = (0..40).any(|seed| pick(seed, "mill") != pick(seed, "market"));
    assert!(differs);
}

/// The packed pictures are what packing the committed masters gives now. Native only: it reads
/// the masters.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn the_packed_pictures_are_fresh() {
    let masters = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("art/masters/backdrop");
    for (region, pictures) in REGION_ART {
        let rect = region_rect(region).unwrap();
        for (at, bytes) in pictures.iter().enumerate() {
            let path = masters.join(format!("region-{region}-{}.png", at + 1));
            let master = Image::decode_png(&std::fs::read(&path).unwrap()).unwrap();
            let fresh = shrink(
                &without_paper_edge(&master),
                (rect.width as u32, rect.height as u32),
            );
            let packed = Image::decode_png(bytes).unwrap();
            assert!(
                fresh.rgba() == packed.rgba(),
                "{region}'s picture {} isn't what packing its master gives: run minds-village-pack",
                at + 1
            );
        }
        // And no master is left unpacked.
        let next = masters.join(format!("region-{region}-{}.png", pictures.len() + 1));
        assert!(
            !next.exists(),
            "{} isn't packed: run minds-village-pack",
            next.display()
        );
    }
}

/// A master's watercolour ends in a ragged pale paper edge, mostly along the bottom. It is
/// trimmed before the picture is shrunk, so a region's picture doesn't end in a white band
/// (found by the independent review of the stills, Nov 12): 9% off the bottom and 3% off the
/// other three sides.
#[test]
fn a_masters_paper_edge_is_trimmed() {
    // A hundred by a hundred of blue, with a white band along the bottom eight rows.
    let mut rgba = Vec::new();
    for y in 0..100 {
        for _x in 0..100 {
            let colour = if y >= 92 {
                [255, 255, 255, 255]
            } else {
                [0, 0, 255, 255]
            };
            rgba.extend_from_slice(&colour);
        }
    }
    let trimmed = without_paper_edge(&Image::new((100, 100), rgba).unwrap());
    assert_eq!(trimmed.size(), (94, 88));
    for y in 0..88 {
        assert_eq!(pixel(&trimmed, 50, y), [0, 0, 255, 255], "row {y}");
    }
}
