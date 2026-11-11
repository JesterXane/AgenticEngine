//! `cargo xtask gen-pixel-art` (`DECISIONS.md`, "3b-C gate"): reduces the pixel-camera example's
//! kept masters (`examples/pixel-camera/art/masters`, picked by the owner through the asset
//! pipeline) to true pixel art. Each master is cut into square cells of its texel size; each cell
//! becomes its dominant colour (the most common colour among its opaque pixels, not their
//! average, so edges stay hard) or clear when most of it is clear; and every cell of every asset
//! is then mapped onto one palette shared by all four. Deterministic, so a test can regenerate the
//! art and compare it with the committed files.

use engine_core::math::pow;
use engine_render::image::Image;
use std::path::Path;

/// Where the masters are read from and the pixel art is written.
pub const MASTERS_DIR: &str = "examples/pixel-camera/art/masters";
pub const OUT_DIR: &str = "examples/pixel-camera/assets";

/// The shared palette's size: my choice within the 16 to 32 colours of the gate's plan, at the
/// top so the green cloak, the lamp's yellow, the stone and the night sky all keep their ramps.
pub const PALETTE_SIZE: usize = 32;

/// One asset: its name (the written file's stem), its master's path under [`MASTERS_DIR`], its
/// texel size in master pixels, and whether it's a cut-out cropped to its opaque cells.
struct Source {
    name: &'static str,
    master: &'static str,
    cell: u32,
    crop: bool,
}

/// The assets, by name. Texel sizes are my choices: 16 makes the 1024-pixel figure about 50 art
/// pixels tall and the wall a 64-pixel tile; 4 makes the backdrop 336 by 192, wider than the
/// example's 256 by 144 view so it can scroll behind it.
const SOURCES: [Source; 4] = [
    Source {
        name: "lamplighter",
        master: "character/lamplighter-1.png",
        cell: 16,
        crop: true,
    },
    Source {
        name: "street-lantern",
        master: "prop/street-lantern-1.png",
        cell: 16,
        crop: true,
    },
    Source {
        name: "stone-wall",
        master: "tile/stone-wall-1.png",
        cell: 16,
        crop: false,
    },
    Source {
        name: "night-town",
        master: "backdrop/night-town-1.png",
        cell: 4,
        crop: false,
    },
];

/// A cell of reduced art: its dominant colour (straight sRGB), or None when clear.
type Cell = Option<[u8; 3]>;

/// Reduced art before the palette: cells across and down, row by row.
struct Cells {
    size: (u32, u32),
    cells: Vec<Cell>,
}

/// Cuts `image` into `cell`-sized squares (a partial last row or column is dropped) and reduces
/// each to [`dominant`].
fn reduce(image: &Image, cell: u32) -> Cells {
    let (w, h) = image.size();
    let size = (w / cell, h / cell);
    let mut cells = Vec::with_capacity((size.0 * size.1) as usize);
    let mut pixels = Vec::with_capacity((cell * cell) as usize);
    for cy in 0..size.1 {
        for cx in 0..size.0 {
            pixels.clear();
            for y in cy * cell..(cy + 1) * cell {
                let row = (y * w) as usize * 4;
                for x in cx * cell..(cx + 1) * cell {
                    let i = row + x as usize * 4;
                    pixels.push(image.rgba()[i..i + 4].try_into().unwrap());
                }
            }
            cells.push(dominant(&pixels));
        }
    }
    Cells { size, cells }
}

/// A cell's colour: clear when fewer than half its pixels are opaque (alpha 128 or more);
/// otherwise its opaque pixels are binned by their top 4 bits a channel, and the most populated
/// bin's mean is the colour (the lowest bin wins a tie).
fn dominant(pixels: &[[u8; 4]]) -> Cell {
    let opaque: Vec<[u8; 3]> = pixels
        .iter()
        .filter(|p| p[3] >= 128)
        .map(|p| [p[0], p[1], p[2]])
        .collect();
    if opaque.len() * 2 < pixels.len() {
        return None;
    }
    let bin = |p: &[u8; 3]| {
        ((p[0] as usize >> 4) << 8) | ((p[1] as usize >> 4) << 4) | (p[2] as usize >> 4)
    };
    let mut counts = vec![0u32; 4096];
    for p in &opaque {
        counts[bin(p)] += 1;
    }
    let best = (0..4096)
        .max_by_key(|&b| (counts[b], std::cmp::Reverse(b)))
        .unwrap();
    let mut sum = [0u32; 3];
    for p in opaque.iter().filter(|p| bin(p) == best) {
        for c in 0..3 {
            sum[c] += p[c] as u32;
        }
    }
    let n = counts[best];
    Some(sum.map(|s| ((s + n / 2) / n) as u8))
}

/// Crops `cells` to the bounds of its opaque cells.
fn crop(cells: &Cells) -> Cells {
    let (w, h) = cells.size;
    let opaque = |x: u32, y: u32| cells.cells[(y * w + x) as usize].is_some();
    let columns: Vec<u32> = (0..w).filter(|&x| (0..h).any(|y| opaque(x, y))).collect();
    let rows: Vec<u32> = (0..h).filter(|&y| (0..w).any(|x| opaque(x, y))).collect();
    let (Some(&x0), Some(&x1), Some(&y0), Some(&y1)) =
        (columns.first(), columns.last(), rows.first(), rows.last())
    else {
        return Cells {
            size: (0, 0),
            cells: Vec::new(),
        };
    };
    let size = (x1 - x0 + 1, y1 - y0 + 1);
    let mut out = Vec::with_capacity((size.0 * size.1) as usize);
    for y in y0..=y1 {
        for x in x0..=x1 {
            out.push(cells.cells[(y * w + x) as usize]);
        }
    }
    Cells { size, cells: out }
}

fn linear(v: u8) -> f64 {
    let v = v as f64 / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        pow((v + 0.055) / 1.055, 2.4)
    }
}

fn encoded(v: f64) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let v = if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * pow(v, 1.0 / 2.4) - 0.055
    };
    (v * 255.0).round() as u8
}

/// Straight sRGB to OKLab (Björn Ottosson, 2020), where the palette is chosen and matched, so
/// distances follow what the eye sees.
fn oklab(c: [u8; 3]) -> [f64; 3] {
    let [r, g, b] = c.map(linear);
    let l = pow(
        0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b,
        1.0 / 3.0,
    );
    let m = pow(
        0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b,
        1.0 / 3.0,
    );
    let s = pow(
        0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b,
        1.0 / 3.0,
    );
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}

fn cube(v: f64) -> f64 {
    v * v * v
}

/// [`oklab`]'s inverse, back to straight sRGB bytes.
fn srgb(lab: [f64; 3]) -> [u8; 3] {
    let [l, a, b] = lab;
    let l_ = cube(l + 0.3963377774 * a + 0.2158037573 * b);
    let m_ = cube(l - 0.1055613458 * a - 0.0638541728 * b);
    let s_ = cube(l - 0.0894841775 * a - 1.2914855480 * b);
    [
        4.0767416621 * l_ - 3.3077115913 * m_ + 0.2309699292 * s_,
        -1.2684380046 * l_ + 2.6097574011 * m_ - 0.3413193965 * s_,
        -0.0041960863 * l_ - 0.7034186147 * m_ + 1.7076147010 * s_,
    ]
    .map(encoded)
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]) * (a[i] - b[i])).sum()
}

/// The nearest of `palette` to `lab`, by index (the lowest wins a tie).
fn nearest(palette: &[[f64; 3]], lab: [f64; 3]) -> usize {
    let mut best = (f64::INFINITY, 0);
    for (i, p) in palette.iter().enumerate() {
        let d = distance(*p, lab);
        if d < best.0 {
            best = (d, i);
        }
    }
    best.1
}

/// A palette of at most `size` colours for weighted points in OKLab: median cut (the box with the
/// most weighted spread along its widest axis is split at its weighted median), then eight rounds
/// of Lloyd's refinement. Each colour is its points' weighted mean.
fn palette(points: &[([f64; 3], f64)], size: usize) -> Vec<[f64; 3]> {
    let mean = |set: &[usize]| {
        let total: f64 = set.iter().map(|&i| points[i].1).sum();
        let mut m = [0.0; 3];
        for &i in set {
            for (m, v) in m.iter_mut().zip(points[i].0) {
                *m += v * points[i].1 / total;
            }
        }
        m
    };
    // The widest axis of a box and how much weighted spread lies along it.
    let spread = |set: &[usize]| {
        let m = mean(set);
        let mut best = (0.0, 0);
        for (c, mc) in m.into_iter().enumerate() {
            let s: f64 = set
                .iter()
                .map(|&i| points[i].1 * (points[i].0[c] - mc) * (points[i].0[c] - mc))
                .sum();
            if s > best.0 {
                best = (s, c);
            }
        }
        best
    };
    let mut boxes: Vec<Vec<usize>> = vec![(0..points.len()).collect()];
    while boxes.len() < size {
        let Some((k, (_, axis))) = boxes
            .iter()
            .enumerate()
            .filter(|(_, b)| b.len() > 1)
            .map(|(k, b)| (k, spread(b)))
            .filter(|(_, (s, _))| *s > 0.0)
            .max_by(|a, b| a.1.0.total_cmp(&b.1.0).then(b.0.cmp(&a.0)))
        else {
            break;
        };
        let mut set = boxes.swap_remove(k);
        set.sort_by(|&a, &b| {
            points[a].0[axis]
                .total_cmp(&points[b].0[axis])
                .then(a.cmp(&b))
        });
        let total: f64 = set.iter().map(|&i| points[i].1).sum();
        let mut acc = 0.0;
        let mut cut = 1;
        for (j, &i) in set.iter().enumerate() {
            acc += points[i].1;
            if acc >= total / 2.0 {
                cut = (j + 1).clamp(1, set.len() - 1);
                break;
            }
        }
        let upper = set.split_off(cut);
        boxes.push(set);
        boxes.push(upper);
    }
    let mut colours: Vec<[f64; 3]> = boxes.iter().map(|b| mean(b)).collect();
    for _ in 0..8 {
        let mut sums = vec![([0.0; 3], 0.0); colours.len()];
        for &(p, w) in points {
            let k = nearest(&colours, p);
            for (s, v) in sums[k].0.iter_mut().zip(p) {
                *s += v * w;
            }
            sums[k].1 += w;
        }
        for (colour, (sum, w)) in colours.iter_mut().zip(sums) {
            if w > 0.0 {
                *colour = sum.map(|s| s / w);
            }
        }
    }
    colours
}

/// The pixel art: each asset's image, by name, and the shared palette as straight sRGB.
pub struct PixelArt {
    pub images: Vec<(&'static str, Image)>,
    pub palette: Vec<[u8; 3]>,
}

/// Reduces masters (by their paths under [`MASTERS_DIR`], decoded by `read`) to [`PixelArt`]. The
/// palette weighs each asset equally, so the backdrop's many cells don't crowd out the lamp.
fn reduce_all(read: impl Fn(&str) -> Result<Image, String>) -> Result<PixelArt, String> {
    let mut reduced = Vec::new();
    for source in &SOURCES {
        let cells = reduce(&read(source.master)?, source.cell);
        reduced.push((source.name, if source.crop { crop(&cells) } else { cells }));
    }
    let mut points = Vec::new();
    for (_, cells) in &reduced {
        let opaque: Vec<[u8; 3]> = cells.cells.iter().flatten().copied().collect();
        let weight = 1.0 / opaque.len().max(1) as f64;
        points.extend(opaque.into_iter().map(|c| (oklab(c), weight)));
    }
    let lab = palette(&points, PALETTE_SIZE);
    let palette: Vec<[u8; 3]> = lab.iter().map(|&c| srgb(c)).collect();
    let mut images = Vec::new();
    for (name, cells) in reduced {
        let mut rgba = Vec::with_capacity(cells.cells.len() * 4);
        for cell in &cells.cells {
            match cell {
                Some(c) => {
                    let [r, g, b] = palette[nearest(&lab, oklab(*c))];
                    rgba.extend([r, g, b, 255]);
                }
                None => rgba.extend([0, 0, 0, 0]),
            }
        }
        images.push((name, Image::new(cells.size, rgba)?));
    }
    Ok(PixelArt { images, palette })
}

/// Reads the masters from `masters`, reduces them, and writes each asset as `<name>.png` and the
/// palette as `palette.png` (one texel a colour, in a row) into `out`. Returns the files written.
pub fn run(masters: &Path, out: &Path) -> Result<Vec<String>, String> {
    let art = reduce_all(|path| {
        let path = masters.join(path);
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        Image::decode_png(&bytes).map_err(|e| format!("{}: {e}", path.display()))
    })?;
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut files = art.images;
    let swatch: Vec<u8> = art
        .palette
        .iter()
        .flat_map(|&[r, g, b]| [r, g, b, 255])
        .collect();
    files.push((
        "palette",
        Image::new((art.palette.len() as u32, 1), swatch)?,
    ));
    let mut written = Vec::new();
    for (name, image) in files {
        let file = format!("{name}.png");
        let path = out.join(&file);
        std::fs::write(&path, image.encode_png()?)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        written.push(file);
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_path_buf()
    }

    #[test]
    fn a_cell_takes_its_most_common_colour_not_the_average() {
        let mut pixels = vec![[200, 40, 40, 255]; 10];
        pixels.extend(vec![[20, 20, 200, 255]; 6]);
        assert_eq!(dominant(&pixels), Some([200, 40, 40]));
        // Near colours share a bin; its mean is the colour.
        let near = [[200, 40, 40, 255], [202, 42, 40, 255], [10, 10, 10, 255]];
        assert_eq!(dominant(&near), Some([201, 41, 40]));
    }

    #[test]
    fn a_mostly_clear_cell_is_clear() {
        let mut pixels = vec![[255, 255, 255, 255]; 7];
        pixels.extend(vec![[0, 0, 0, 0]; 9]);
        assert_eq!(dominant(&pixels), None);
        pixels[8] = [255, 255, 255, 200];
        assert_eq!(
            dominant(&pixels),
            Some([255, 255, 255]),
            "half opaque is opaque"
        );
    }

    #[test]
    fn reducing_keeps_whole_cells_and_cropping_keeps_the_opaque_ones() {
        // A 6 by 4 image of 2-pixel cells: one red cell at (1, 0), the rest clear; the partial
        // column past 6 / 2 = 3 cells doesn't exist here, but a 7-wide one would drop it.
        let mut rgba = vec![0u8; 7 * 4 * 4];
        for y in 0..2 {
            for x in 2..4 {
                let i = (y * 7 + x) * 4;
                rgba[i..i + 4].copy_from_slice(&[255, 0, 0, 255]);
            }
        }
        let cells = reduce(&Image::new((7, 4), rgba).unwrap(), 2);
        assert_eq!(cells.size, (3, 2));
        assert_eq!(cells.cells[1], Some([255, 0, 0]));
        assert_eq!(cells.cells.iter().flatten().count(), 1);
        let cropped = crop(&cells);
        assert_eq!(cropped.size, (1, 1));
        assert_eq!(cropped.cells, vec![Some([255, 0, 0])]);
    }

    #[test]
    fn oklab_round_trips() {
        for c in [
            [0, 0, 0],
            [255, 255, 255],
            [12, 200, 90],
            [250, 220, 10],
            [30, 40, 120],
        ] {
            assert_eq!(srgb(oklab(c)), c);
        }
    }

    #[test]
    fn the_palette_keeps_a_small_heavy_cluster_apart_from_a_large_one() {
        // Many dark blues, a few yellows weighted up as their own asset: both survive.
        let mut points: Vec<([f64; 3], f64)> = (0..200)
            .map(|i| {
                (
                    oklab([10 + (i % 20) as u8, 20, 90 + (i % 30) as u8]),
                    1.0 / 200.0,
                )
            })
            .collect();
        points.extend((0..4).map(|i| (oklab([250, 220 + i, 20]), 1.0 / 4.0)));
        let colours = palette(&points, 4);
        assert!(colours.len() <= 4);
        let yellow = srgb(colours[nearest(&colours, oklab([250, 222, 20]))]);
        assert!(
            yellow[0] > 230 && yellow[1] > 200 && yellow[2] < 60,
            "{yellow:?}"
        );
    }

    #[test]
    fn the_pixel_art_uses_only_the_shared_palette() {
        let masters = root().join(MASTERS_DIR);
        let art = reduce_all(|path| Image::decode_png(&std::fs::read(masters.join(path)).unwrap()))
            .unwrap();
        assert!(art.palette.len() <= PALETTE_SIZE && art.palette.len() >= 16);
        for (name, image) in &art.images {
            for p in image.rgba().as_chunks::<4>().0 {
                assert!(p[3] == 0 || p[3] == 255, "{name}: alpha {}", p[3]);
                assert!(
                    p[3] == 0 || art.palette.contains(&[p[0], p[1], p[2]]),
                    "{name}: {p:?} isn't in the palette"
                );
            }
        }
        let size = |n: &str| art.images.iter().find(|(m, _)| *m == n).unwrap().1.size();
        assert_eq!(size("stone-wall"), (64, 64));
        assert_eq!(size("night-town"), (336, 192));
    }

    #[test]
    fn the_committed_pixel_art_matches_a_fresh_reduction() {
        let scratch = std::env::temp_dir().join(format!("xtask-pixel-art-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        let written = run(&root().join(MASTERS_DIR), &scratch).unwrap();
        for file in written {
            let fresh = std::fs::read(scratch.join(&file)).unwrap();
            let committed = root().join(OUT_DIR).join(&file);
            let committed = std::fs::read(&committed)
                .unwrap_or_else(|e| panic!("{} isn't committed: {e}", committed.display()));
            assert!(
                fresh == committed,
                "{file} differs: run `cargo xtask gen-pixel-art`"
            );
        }
        let _ = std::fs::remove_dir_all(scratch);
    }
}
