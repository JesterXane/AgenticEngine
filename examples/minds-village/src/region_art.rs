//! The region pictures on the plan (`DECISIONS.md`, "Living Minds showcase, its art and its
//! pace", "the follow-ups" and "the owner's scoring and what follows from it").
//!
//! - **The masters** are the pictures the owner kept on the contact sheets,
//!   `art/masters/backdrop/region-<name>-<n>.png`, 1344 by 768 each.
//! - **`minds-village-pack`** trims each one's pale paper edge ([`without_paper_edge`]), crops it
//!   about its middle to its region's rectangle and shrinks it to the rectangle's size ([`shrink`]), writing `assets/regions/` and the table this module
//!   reads. A test checks the packed pictures are what packing the masters gives now.
//! - **The showcase's seed picks** which of a region's keeps it shows ([`pick`]).
//!
//! The cropping, the shrinking and the way a seed picks are the builder's.

use engine_render::image::Image;

#[path = "region_art_table.rs"]
mod table;

/// Each region that has pictures, with its packed pictures as PNG bytes, in the order the owner's
/// keeps are numbered.
pub const REGION_ART: &[(&str, &[&[u8]])] = table::TABLE;

/// How many kept pictures a region has.
pub fn keeps(region: &str) -> usize {
    REGION_ART
        .iter()
        .find(|(name, _)| *name == region)
        .map_or(0, |(_, pictures)| pictures.len())
}

/// Which of a region's keeps a seed shows, counting from 0. Nothing for a region with none.
pub fn pick(seed: u64, region: &str) -> Option<usize> {
    let count = keeps(region) as u64;
    if count == 0 {
        return None;
    }
    // The region's name, hashed (FNV-1a), stirred with the seed (SplitMix64's finisher).
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in region.bytes() {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    let mut z = hash ^ seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    Some((z % count) as usize)
}

/// A master without its paper edge: 3% off the top and each side and 9% off the bottom, where a
/// watercolour's ragged pale edge is widest.
pub fn without_paper_edge(master: &Image) -> Image {
    let (width, height) = master.size();
    let (side, top, bottom) = (width * 3 / 100, height * 3 / 100, height * 9 / 100);
    let (new_width, new_height) = (width - 2 * side, height - top - bottom);
    let mut rgba = Vec::with_capacity((new_width * new_height * 4) as usize);
    for y in top..top + new_height {
        let from = ((y * width + side) * 4) as usize;
        rgba.extend_from_slice(&master.rgba()[from..from + (new_width * 4) as usize]);
    }
    Image::new((new_width, new_height), rgba).expect("a trimmed picture has its size's pixels")
}

/// A picture cropped about its middle to `size`'s shape and shrunk to `size`: each new pixel is
/// the average of what it covers, a pixel partly covered counting for the part.
pub fn shrink(picture: &Image, size: (u32, u32)) -> Image {
    let (from_width, from_height) = picture.size();
    let (width, height) = size;
    // How many of the picture's pixels one new pixel spans: the most that fits both ways.
    let scale =
        (f64::from(from_width) / f64::from(width)).min(f64::from(from_height) / f64::from(height));
    let left = (f64::from(from_width) - f64::from(width) * scale) / 2.0;
    let top = (f64::from(from_height) - f64::from(height) * scale) / 2.0;
    let source = picture.rgba();
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let (y0, y1) = (top + f64::from(y) * scale, top + f64::from(y + 1) * scale);
        for x in 0..width {
            let (x0, x1) = (left + f64::from(x) * scale, left + f64::from(x + 1) * scale);
            let (mut sum, mut weight) = ([0.0_f64; 4], 0.0_f64);
            let last_row = (y1.ceil() as u32).min(from_height);
            let last_column = (x1.ceil() as u32).min(from_width);
            for from_y in (y0.floor() as u32)..last_row {
                let down = (f64::from(from_y + 1).min(y1) - f64::from(from_y).max(y0)).max(0.0);
                for from_x in (x0.floor() as u32)..last_column {
                    let across =
                        (f64::from(from_x + 1).min(x1) - f64::from(from_x).max(x0)).max(0.0);
                    let share = down * across;
                    let at = ((from_y * from_width + from_x) * 4) as usize;
                    for (total, &part) in sum.iter_mut().zip(&source[at..at + 4]) {
                        *total += f64::from(part) * share;
                    }
                    weight += share;
                }
            }
            for total in sum {
                rgba.push(if weight > 0.0 {
                    (total / weight).round() as u8
                } else {
                    0
                });
            }
        }
    }
    Image::new(size, rgba).expect("a shrunk picture has its size's pixels")
}
