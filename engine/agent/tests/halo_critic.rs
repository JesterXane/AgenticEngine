//! M15 wave 2, the alpha-halo critic (`DECISIONS.md`, 2026-11-11, "Track G, M15 the pixel
//! critics": its own step, measuring and reporting only). Background removal can leave a fringe
//! of the old background around a cut-out (`docs/research/asset-models.md`, section 6); this
//! measures how the edge of what is visible differs from what is just inside it.

use engine_agent::bible::Srgb8;
use engine_agent::color::{Oklab, delta_e_ok};
use engine_agent::critic::{HALO, HALO_REACH, HALO_VERSION, HaloStats, halo_stats};

const CLEAR: [u8; 4] = [0, 0, 0, 0];
const DARK: [u8; 4] = [64, 64, 64, 255];
const RED: [u8; 4] = [200, 30, 30, 255];

/// A square image of `side` pixels, each from `paint(x, y)`.
fn image(side: usize, paint: impl Fn(usize, usize) -> [u8; 4]) -> (Vec<u8>, (u32, u32)) {
    let mut rgba = Vec::new();
    for y in 0..side {
        for x in 0..side {
            rgba.extend(paint(x, y));
        }
    }
    (rgba, (side as u32, side as u32))
}

/// A 6 by 6 square in the middle of a 16 by 16 image, with `ring` around it one pixel wide.
fn square_with_ring(inside: [u8; 4], ring: [u8; 4]) -> (Vec<u8>, (u32, u32)) {
    image(16, |x, y| {
        let within = |low: usize, high: usize| (low..high).contains(&x) && (low..high).contains(&y);
        if within(5, 11) {
            inside
        } else if within(4, 12) {
            ring
        } else {
            CLEAR
        }
    })
}

fn lab([r, g, b, _]: [u8; 4]) -> Oklab {
    Oklab::from_srgb8(Srgb8 { r, g, b })
}

fn stats((rgba, size): (Vec<u8>, (u32, u32))) -> Option<HaloStats> {
    halo_stats(&rgba, size).unwrap()
}

#[test]
fn the_critic_has_a_name_a_version_and_a_reach() {
    assert_eq!((HALO, HALO_VERSION, HALO_REACH), ("halo", 1, 3));
}

#[test]
fn an_image_with_nothing_clear_has_no_edge_to_measure() {
    assert_eq!(stats(image(8, |_, _| DARK)), None);
    // Soft all over, but nothing is cut out.
    assert_eq!(stats(image(8, |_, _| [64, 64, 64, 200])), None);
    // Nothing visible at all.
    assert_eq!(stats(image(8, |_, _| CLEAR)), None);
}

#[test]
fn a_clean_cut_out_has_no_halo() {
    let clean = stats(square_with_ring(DARK, CLEAR)).unwrap();
    assert!(
        clean.lightness.abs() < 1e-12 && clean.distance < 1e-12,
        "{clean:?}"
    );
    // The edge is the square's outer pixels, 20 of its 36, and each has the inside beside it.
    assert_eq!(clean.edge_share, 20.0 / 36.0);
    assert_eq!(clean.compared, 1.0);
}

#[test]
fn a_pale_fringe_is_a_light_halo() {
    // Half-clear white around a dark square, as removal from white paper leaves it.
    let fringe = [255, 255, 255, 128];
    let halo = stats(square_with_ring(DARK, fringe)).unwrap();
    let lighter = lab(fringe).l - lab(DARK).l;
    assert!(lighter > 0.6);
    assert!((halo.lightness - lighter).abs() < 1e-12, "{halo:?}");
    assert!((halo.distance - delta_e_ok(lab(fringe), lab(DARK))).abs() < 1e-12);
    // The fringe is the edge: 28 pixels at alpha 128 beside 36 opaque ones.
    let (edge, all) = (28.0 * 128.0, 28.0 * 128.0 + 36.0 * 255.0);
    assert_eq!(halo.edge_share, edge / all);
    assert_eq!(halo.compared, 1.0);
}

#[test]
fn a_dark_fringe_is_a_dark_halo_and_a_coloured_one_shows_in_the_distance() {
    let dark = stats(square_with_ring([255, 255, 255, 255], [0, 0, 0, 128])).unwrap();
    assert!(
        (dark.lightness + lab([255, 255, 255, 255]).l).abs() < 1e-12,
        "{dark:?}"
    );
    // A fringe as light as its inside but another colour: little lightness, a clear distance.
    let grey_of_red = {
        let l = lab(RED).l;
        // The grey whose lightness is nearest the red's.
        (0..=255u8)
            .min_by(|a, b| {
                let off = |v: u8| (lab([v, v, v, 255]).l - l).abs();
                off(*a).total_cmp(&off(*b))
            })
            .unwrap()
    };
    let ring = [grey_of_red, grey_of_red, grey_of_red, 128];
    let tinted = stats(square_with_ring(RED, ring)).unwrap();
    assert!(tinted.lightness.abs() < 0.01, "{tinted:?}");
    assert!(tinted.distance > 0.15, "{tinted:?}");
}

#[test]
fn an_opaque_pixel_beside_a_clear_one_is_edge_but_the_pictures_border_is_not() {
    // The left half opaque, the right half clear: the edge is the one column where they meet.
    let half = stats(image(8, |x, _| if x < 4 { DARK } else { CLEAR })).unwrap();
    assert_eq!(half.edge_share, 8.0 / 32.0);
    assert!(
        half.lightness.abs() < 1e-12 && half.distance < 1e-12,
        "{half:?}"
    );
}

#[test]
fn the_inside_is_looked_for_only_within_reach() {
    // A soft band five pixels wide around the square: its outer pixels are more than three
    // from anything opaque, so only part of the edge has an inside to compare with.
    let wide = image(24, |x, y| {
        let within = |low: usize, high: usize| (low..high).contains(&x) && (low..high).contains(&y);
        if within(9, 15) {
            DARK
        } else if within(4, 20) {
            [255, 255, 255, 128]
        } else {
            CLEAR
        }
    });
    let halo = stats(wide).unwrap();
    assert!(halo.compared > 0.0 && halo.compared < 1.0, "{halo:?}");
    // A wisp with nothing opaque near it can't be compared at all.
    let wisp = image(8, |x, y| {
        if (x, y) == (4, 4) {
            [255, 255, 255, 128]
        } else {
            CLEAR
        }
    });
    assert_eq!(stats(wisp), None);
}

#[test]
fn the_size_must_match_the_bytes() {
    let (rgba, _) = image(8, |_, _| DARK);
    assert!(halo_stats(&rgba, (8, 7)).is_err());
    assert!(halo_stats(&rgba[..10], (8, 8)).is_err());
}

#[test]
fn a_reading_becomes_measures_for_the_log() {
    let halo = stats(square_with_ring(DARK, [255, 255, 255, 128])).unwrap();
    let names: Vec<&str> = halo.measures().iter().map(|(name, _)| *name).collect();
    assert_eq!(names, ["edge_share", "compared", "lightness", "distance"]);
    assert_eq!(halo.measures()[2].1, halo.lightness);
}

/// Seen on the dev box's real cut-outs on 2026-11-11 (four 1024 by 1024 variants of the
/// pixel-camera example, cut out with BiRefNet): the subject's body sits at alpha 250 to 254,
/// not 255, and under 0.25% of a picture is from 240 to 249. So the inside can't be "alpha 255".
#[test]
fn a_body_that_is_almost_opaque_is_inside_not_edge() {
    use engine_agent::critic::HALO_SOLID;
    assert_eq!(HALO_SOLID, 240);
    let body = [64, 64, 64, 252];
    let fringe = [255, 255, 255, 128];
    let halo = stats(square_with_ring(body, fringe)).unwrap();
    assert!(
        (halo.lightness - (lab(fringe).l - lab(body).l)).abs() < 1e-12,
        "{halo:?}"
    );
    let (edge, all) = (28.0 * 128.0, 28.0 * 128.0 + 36.0 * 252.0);
    assert_eq!(halo.edge_share, edge / all);
    assert_eq!(halo.compared, 1.0);
    // With nothing around it, an almost-opaque square's own rim is the edge, as an opaque one's.
    let clean = stats(square_with_ring(body, CLEAR)).unwrap();
    assert_eq!(clean.edge_share, 20.0 / 36.0);
    // Just under the line is soft: a square at alpha 239 has no inside at all.
    assert_eq!(stats(square_with_ring([64, 64, 64, 239], CLEAR)), None);
}
