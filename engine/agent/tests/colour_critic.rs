//! M15 wave 2, the colour critic (`DECISIONS.md`, 2026-11-15, "Track G, M15: a colour target on
//! a recipe, and contact sheets ranked by it", and "Track G, M15's colour target: the details"):
//! how much of a picture's subject is near a recipe's target colours, less how much is near the
//! colours it should avoid. It ranks a recipe's variants and never fails one.

use engine_agent::bible::Srgb8;
use engine_agent::color::Oklab;
use engine_agent::critic::{COLOUR, COLOUR_VERSION, colour_reading, colour_stamp};
use engine_agent::recipe::{Avoid, ColourTarget};

const CLEAR: [u8; 4] = [0, 0, 0, 0];
const GREY_BROWN: [u8; 4] = [128, 112, 96, 255];
const RED_ORANGE: [u8; 4] = [200, 90, 40, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];

fn lab([r, g, b, _]: [u8; 4]) -> Oklab {
    Oklab::from_srgb8(Srgb8 { r, g, b })
}

/// Pixels in a row, each given as it is with how many of it.
fn image(pixels: &[([u8; 4], usize)]) -> Vec<u8> {
    pixels
        .iter()
        .flat_map(|(pixel, n)| std::iter::repeat_n(*pixel, *n).flatten())
        .collect()
}

/// A target of grey-brown alone, within 0.02.
fn grey_brown() -> ColourTarget {
    ColourTarget {
        colours: vec![lab(GREY_BROWN)],
        near: 0.02,
        share: 0.6,
        avoid: None,
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-12
}

#[test]
fn the_critics_name_and_version() {
    assert_eq!((COLOUR, COLOUR_VERSION), ("colour", 1));
}

#[test]
fn the_share_is_what_of_the_subject_is_near_the_target() {
    let rgba = image(&[(GREY_BROWN, 3), (RED_ORANGE, 1)]);
    let reading = colour_reading(&grey_brown(), &rgba).unwrap().unwrap();
    assert!(close(reading.share, 0.75), "{reading:?}");
    // With nothing to avoid, the score is the share.
    assert_eq!(reading.avoided, None);
    assert!(close(reading.score, 0.75), "{reading:?}");
    assert_eq!(
        reading.measures(),
        [("share", reading.share), ("score", reading.score)]
    );
}

#[test]
fn each_pixel_counts_by_its_alpha_and_clear_ones_not_at_all() {
    // A clear pixel counts for nothing, whatever colour is under it.
    let rgba = image(&[(GREY_BROWN, 1), (CLEAR, 5), ([200, 90, 40, 0], 5)]);
    let reading = colour_reading(&grey_brown(), &rgba).unwrap().unwrap();
    assert!(close(reading.share, 1.0), "{reading:?}");
    // A half-seen red pixel counts half as much as a solid grey-brown one.
    let rgba = image(&[(GREY_BROWN, 1), ([200, 90, 40, 128], 2)]);
    let reading = colour_reading(&grey_brown(), &rgba).unwrap().unwrap();
    assert!(close(reading.share, 255.0 / (255.0 + 256.0)), "{reading:?}");
    // Nothing visible, nothing measured.
    assert_eq!(
        colour_reading(&grey_brown(), &image(&[(CLEAR, 4)])),
        Ok(None)
    );
    assert_eq!(colour_reading(&grey_brown(), &[]), Ok(None));
    // Bytes that aren't whole pixels are an error.
    assert!(colour_reading(&grey_brown(), &[1, 2, 3]).is_err());
}

#[test]
fn a_pixel_near_two_colours_counts_once() {
    let mut target = grey_brown();
    // A second colour a hair away, so every grey-brown pixel is near both.
    let mut twin = lab(GREY_BROWN);
    twin.l += 0.005;
    target.colours.push(twin);
    let rgba = image(&[(GREY_BROWN, 1), (WHITE, 1)]);
    let reading = colour_reading(&target, &rgba).unwrap().unwrap();
    assert!(close(reading.share, 0.5), "{reading:?}");
}

#[test]
fn near_is_a_distance_in_oklab_and_its_edge_counts() {
    let brown = lab(GREY_BROWN);
    let red = lab(RED_ORANGE);
    let apart = engine_agent::color::delta_e_ok(brown, red);
    let mut target = grey_brown();
    let rgba = image(&[(GREY_BROWN, 1), (RED_ORANGE, 1)]);
    // Just short of the red: only the grey-brown is near.
    target.near = apart * 0.999;
    let reading = colour_reading(&target, &rgba).unwrap().unwrap();
    assert!(close(reading.share, 0.5), "{reading:?}");
    // Exactly as far as the red: it counts.
    target.near = apart;
    let reading = colour_reading(&target, &rgba).unwrap().unwrap();
    assert!(close(reading.share, 1.0), "{reading:?}");
}

#[test]
fn the_score_is_the_wanted_share_less_the_avoided_share() {
    let mut target = grey_brown();
    target.avoid = Some(Avoid {
        colours: vec![lab(RED_ORANGE)],
        near: 0.03,
        share: 0.02,
    });
    let rgba = image(&[(GREY_BROWN, 6), (RED_ORANGE, 2), (WHITE, 2)]);
    let reading = colour_reading(&target, &rgba).unwrap().unwrap();
    assert!(close(reading.share, 0.6), "{reading:?}");
    assert!(close(reading.avoided.unwrap(), 0.2), "{reading:?}");
    assert!(close(reading.score, 0.4), "{reading:?}");
    assert_eq!(
        reading.measures(),
        [
            ("share", reading.share),
            ("avoided", reading.avoided.unwrap()),
            ("score", reading.score),
        ]
    );
    // The avoided colours have their own distance: far from every pixel, nothing is avoided.
    let mut far = target.clone();
    far.avoid.as_mut().unwrap().colours = vec![Oklab {
        l: 0.1,
        a: -0.2,
        b: -0.2,
    }];
    let reading = colour_reading(&far, &rgba).unwrap().unwrap();
    assert_eq!(reading.avoided, Some(0.0));
    assert!(close(reading.score, 0.6), "{reading:?}");
    // A picture all red-orange scores below zero.
    let reading = colour_reading(&target, &image(&[(RED_ORANGE, 3)]))
        .unwrap()
        .unwrap();
    assert!(close(reading.score, -1.0), "{reading:?}");
}

#[test]
fn a_targets_stamp_names_exactly_that_target() {
    let target = grey_brown();
    let stamp = colour_stamp(&target);
    assert_eq!(stamp.len(), 16);
    assert!(
        stamp
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );
    assert_eq!(colour_stamp(&target.clone()), stamp);
    let mut changes: Vec<ColourTarget> = Vec::new();
    let mut c = target.clone();
    c.colours[0].a += 0.001;
    changes.push(c);
    let mut c = target.clone();
    c.colours.push(lab(WHITE));
    changes.push(c);
    let mut c = target.clone();
    c.near = 0.03;
    changes.push(c);
    let mut c = target.clone();
    c.share = 0.7;
    changes.push(c);
    let avoid = Avoid {
        colours: vec![lab(RED_ORANGE)],
        near: 0.03,
        share: 0.02,
    };
    let mut c = target.clone();
    c.avoid = Some(avoid.clone());
    changes.push(c.clone());
    let mut d = c.clone();
    d.avoid.as_mut().unwrap().share = 0.05;
    changes.push(d);
    let mut d = c.clone();
    d.avoid.as_mut().unwrap().near = 0.05;
    changes.push(d);
    // An avoid list's colours aren't the wanted ones, even with the same numbers.
    let swapped = ColourTarget {
        colours: avoid.colours.clone(),
        near: avoid.near,
        share: avoid.share,
        avoid: Some(Avoid {
            colours: target.colours.clone(),
            near: target.near,
            share: target.share,
        }),
    };
    changes.push(swapped);
    let mut stamps: Vec<String> = changes.iter().map(colour_stamp).collect();
    stamps.push(stamp);
    let all = stamps.len();
    stamps.sort();
    stamps.dedup();
    assert_eq!(stamps.len(), all, "two targets share a stamp");
}
