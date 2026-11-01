//! `cargo xtask gen-look-art` (`DECISIONS.md`, "3b gate plan"): paints the look test's art in code
//! (`examples/look-test`), writes it as straight-alpha sRGB PNGs with a `pack-atlas` manifest, and
//! packs it. Everything is deterministic (value noise from `engine_core::hash`), so a test can
//! regenerate it and compare with the committed files.

use engine_render::atlas::LightMaps;
use engine_render::image::Image;
use std::path::Path;

/// Where the art and its packed atlas live.
pub const ART_DIR: &str = "examples/look-test/art";
pub const PACKED_DIR: &str = "examples/look-test/assets";

/// The manifest, by name: ids 101 to 106 (`examples/look-test/src/lib.rs` names them).
const MANIFEST: &str =
    "# The look test's art, made by `cargo xtask gen-look-art` (examples/look-test).
mip_levels 4
image 101 hills.png
lit 102 rock.png rock-a.png rock-b.png
image 103 grass.png
image 104 ground.png
image 105 torch.png
image 106 ember.png
";

/// Value noise in [0, 1) at `(x, y)`: smoothstep between hashed lattice values.
fn noise(x: f64, y: f64, seed: u64) -> f64 {
    wrapped_noise(x, y, seed, 0)
}

/// [`noise`] repeating every `period` lattice cells across (0: never), so art painted with it
/// tiles without a seam.
fn wrapped_noise(x: f64, y: f64, seed: u64, period: i64) -> f64 {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let wrap = |i: i64| if period > 0 { i.rem_euclid(period) } else { i };
    let at = |dx: f64, dy: f64| {
        let column = wrap((x0 + dx) as i64);
        let h = engine_core::hash::hash2(column as u32, (y0 + dy) as i64 as u32, seed);
        (h >> 11) as f64 / (1u64 << 53) as f64
    };
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let top = at(0.0, 0.0) + (at(1.0, 0.0) - at(0.0, 0.0)) * sx;
    let bottom = at(0.0, 1.0) + (at(1.0, 1.0) - at(0.0, 1.0)) * sx;
    top + (bottom - top) * sy
}

/// Four octaves of [`noise`], in [0, 1).
fn fbm(x: f64, y: f64, seed: u64) -> f64 {
    wrapped_fbm(x, y, seed, 0)
}

/// [`fbm`] repeating every `period` cells across (each octave's period doubling with it).
fn wrapped_fbm(x: f64, y: f64, seed: u64, period: i64) -> f64 {
    let (mut sum, mut amplitude, mut frequency, mut total) = (0.0, 0.5, 1.0, 0.0);
    for octave in 0..4 {
        let p = period * frequency as i64;
        sum += amplitude * wrapped_noise(x * frequency, y * frequency, seed + octave, p);
        total += amplitude;
        amplitude *= 0.5;
        frequency *= 2.0;
    }
    sum / total
}

fn byte(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// An image from a per-texel function giving straight sRGB color and alpha, 0 to 1.
fn paint(size: (u32, u32), texel: impl Fn(f64, f64) -> [f64; 4]) -> Image {
    let mut rgba = Vec::with_capacity((size.0 * size.1 * 4) as usize);
    for y in 0..size.1 {
        for x in 0..size.0 {
            let [r, g, b, a] = texel(x as f64 + 0.5, y as f64 + 0.5);
            rgba.extend([byte(r), byte(g), byte(b), byte(a)]);
        }
    }
    Image::new(size, rgba).expect("a texel each")
}

fn mix(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// Far hills: two ridgelines, the farther paler, each with a soft edge and a lit crest.
fn hills() -> Image {
    paint((512, 160), |x, y| {
        let far = 58.0 + 34.0 * fbm(x / 96.0, 0.0, 11);
        let near = 98.0 + 30.0 * fbm(x / 64.0, 3.0, 12);
        let edge = |line: f64| ((y - line) / 1.5 + 0.5).clamp(0.0, 1.0);
        let crest = |line: f64| (1.0 - (y - line) / 10.0).clamp(0.0, 1.0);
        let grain = 0.06 * fbm(x / 9.0, y / 9.0, 13);
        let far_color = mix([0.42, 0.46, 0.62], [0.62, 0.62, 0.74], crest(far));
        let near_color = mix([0.22, 0.20, 0.33], [0.42, 0.36, 0.48], crest(near));
        let (a_far, a_near) = (edge(far), edge(near));
        let color = mix(far_color, near_color, a_near);
        let alpha = a_near + a_far * (1.0 - a_near);
        [color[0] - grain, color[1] - grain, color[2] - grain, alpha]
    })
}

/// The rock arch's coverage and bevelled height at a texel: rock everywhere but a noisy
/// opening (the cave mouth) and a rough outer edge.
fn rock_height(x: f64, y: f64) -> (f64, f64) {
    let wobble = 10.0 * (fbm(x / 40.0, y / 40.0, 21) - 0.5);
    let (ox, oy) = ((x - 128.0) / 72.0, (y - 214.0) / 128.0);
    let opening = ((ox * ox + oy * oy).sqrt() - 1.0) * 70.0 + wobble;
    let outer = 120.0 - (x - 128.0).abs().max((y - 128.0).abs()) + wobble;
    let inside = opening.min(outer);
    let coverage = (inside / 1.5 + 0.5).clamp(0.0, 1.0);
    // A rounded bevel whose width wanders, so the edge doesn't read as a uniform frame.
    let width = 10.0 + 22.0 * fbm(x / 30.0, y / 30.0, 25);
    let t = (inside / width).clamp(0.0, 1.0);
    let bevel = t * t * (3.0 - 2.0 * t);
    let height = bevel * (0.6 + 0.4 * fbm(x / 22.0, y / 22.0, 22));
    (coverage, height)
}

/// The rock arch's color and its six-way light maps, from its height field's normals: right,
/// top (up the screen), back (a rim where the surface turns away), left, bottom and front.
fn rock() -> [Image; 3] {
    let size = (256, 256);
    let color = paint(size, |x, y| {
        let (coverage, height) = rock_height(x, y);
        let strata =
            0.5 + 0.5 * engine_core::math::sin(y / 9.0 + 3.0 * fbm(x / 50.0, y / 50.0, 23));
        let base = mix(
            [0.36, 0.31, 0.29],
            [0.50, 0.45, 0.40],
            strata * 0.6 + height * 0.4,
        );
        let grain = 0.08 * (fbm(x / 6.0, y / 6.0, 24) - 0.5);
        [base[0] + grain, base[1] + grain, base[2] + grain, coverage]
    });
    let normal = |x: f64, y: f64| {
        let h = |dx: f64, dy: f64| rock_height(x + dx, y + dy).1;
        let (gx, gy) = (
            (h(1.0, 0.0) - h(-1.0, 0.0)) * 6.0,
            (h(0.0, 1.0) - h(0.0, -1.0)) * 6.0,
        );
        let length = (gx * gx + gy * gy + 1.0).sqrt();
        [-gx / length, -gy / length, 1.0 / length]
    };
    let way = |pick: fn([f64; 3]) -> f64| {
        paint(size, move |x, y| {
            let v = pick(normal(x, y));
            [v, v, v, 1.0]
        })
    };
    let six = [
        way(|n| n[0].max(0.0)),
        way(|n| (-n[1]).max(0.0)),
        way(|n| (1.0 - n[2]) * 1.5),
        way(|n| (-n[0]).max(0.0)),
        way(|n| n[1].max(0.0)),
        way(|n| n[2]),
    ];
    let [a, b] = LightMaps::pack([&six[0], &six[1], &six[2], &six[3], &six[4], &six[5]], None)
        .expect("the same size");
    [color, a, b]
}

/// A tuft of nine tapering blades, darker at the root.
fn grass() -> Image {
    let blades: Vec<(f64, f64, f64)> = (0..9)
        .map(|i| {
            let base = 6.0 + 6.5 * i as f64 + 3.0 * noise(i as f64, 0.0, 31);
            let lean = 14.0 * (noise(i as f64, 1.0, 32) - 0.5);
            let height = 26.0 + 18.0 * noise(i as f64, 2.0, 33);
            (base, lean, height)
        })
        .collect();
    paint((64, 48), |x, y| {
        let mut best = (0.0f64, 0.0f64);
        for &(base, lean, height) in &blades {
            let t = ((48.0 - y) / height).clamp(0.0, 1.0);
            if 48.0 - y > height {
                continue;
            }
            let center = base + lean * t * t;
            let half = 1.6 * (1.0 - t) + 0.2;
            let coverage = (half - (x - center).abs() + 0.5).clamp(0.0, 1.0);
            if coverage > best.0 {
                best = (coverage, t);
            }
        }
        let c = mix([0.16, 0.28, 0.14], [0.52, 0.66, 0.30], best.1);
        [c[0], c[1], c[2], best.0]
    })
}

/// Earth with a rough, grassy top edge, tiling across without a seam (its noise wraps every
/// 512 texels).
fn ground() -> Image {
    paint((512, 64), |x, y| {
        let top = 6.0 + 8.0 * wrapped_fbm(x * 24.0 / 512.0, 0.0, 41, 24);
        let coverage = ((y - top) / 1.2 + 0.5).clamp(0.0, 1.0);
        let depth = ((y - top) / 50.0).clamp(0.0, 1.0);
        let lip = (1.0 - (y - top) / 5.0).clamp(0.0, 1.0);
        let base = mix([0.30, 0.22, 0.17], [0.14, 0.10, 0.09], depth);
        let c = mix(base, [0.28, 0.36, 0.18], lip * 0.8);
        let grain = 0.07 * (wrapped_fbm(x * 100.0 / 512.0, y / 5.0, 42, 100) - 0.5);
        [c[0] + grain, c[1] + grain, c[2] + grain, coverage]
    })
}

/// A wooden torch: a stick, an iron band, a charred head.
fn torch() -> Image {
    paint((24, 96), |x, y| {
        let stick = ((3.2 - (x - 12.0).abs()) + 0.5).clamp(0.0, 1.0) * f64::from(y > 22.0);
        let band =
            f64::from((44.0..50.0).contains(&y)) * ((4.6 - (x - 12.0).abs()) + 0.5).clamp(0.0, 1.0);
        let (hx, hy) = ((x - 12.0) / 6.5, (y - 18.0) / 9.0);
        let head = ((1.0 - (hx * hx + hy * hy).sqrt()) * 6.0 + 0.5).clamp(0.0, 1.0);
        let wood = mix(
            [0.33, 0.21, 0.12],
            [0.45, 0.30, 0.17],
            noise(x / 2.0, y / 7.0, 51),
        );
        let mut c = mix(wood, [0.36, 0.36, 0.40], band);
        c = mix(c, [0.10, 0.08, 0.08], head);
        [c[0], c[1], c[2], stick.max(band).max(head)]
    })
}

/// A soft white glow, for embers and shape lights.
fn ember() -> Image {
    paint((32, 32), |x, y| {
        let r = ((x - 16.0) * (x - 16.0) + (y - 16.0) * (y - 16.0)).sqrt() / 16.0;
        let a = (1.0 - r).clamp(0.0, 1.0);
        [1.0, 1.0, 1.0, a * a]
    })
}

/// Every art file by name, as written.
fn art() -> Result<Vec<(&'static str, Vec<u8>)>, String> {
    let [rock, rock_a, rock_b] = rock();
    let files = [
        ("hills.png", hills()),
        ("rock.png", rock),
        ("rock-a.png", rock_a),
        ("rock-b.png", rock_b),
        ("grass.png", grass()),
        ("ground.png", ground()),
        ("torch.png", torch()),
        ("ember.png", ember()),
    ];
    let mut out = Vec::new();
    for (name, image) in files {
        out.push((name, image.encode_png()?));
    }
    out.push(("look.atlas", MANIFEST.as_bytes().to_vec()));
    Ok(out)
}

/// Writes the art and its manifest into `art`, then packs it into `packed`. Returns every file
/// written, art first.
pub fn run(art_dir: &Path, packed_dir: &Path) -> Result<Vec<String>, String> {
    std::fs::create_dir_all(art_dir).map_err(|e| format!("{}: {e}", art_dir.display()))?;
    let mut written = Vec::new();
    for (name, bytes) in art()? {
        let path = art_dir.join(name);
        std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        written.push(name.to_string());
    }
    written.extend(crate::pack::run(&art_dir.join("look.atlas"), packed_dir)?);
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    fn texel(image: &Image, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * image.size().0 + x) * 4) as usize;
        image.rgba()[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn noise_is_smooth_and_in_range() {
        for i in 0..200 {
            let (x, y) = (i as f64 * 0.37, i as f64 * 0.11);
            let v = fbm(x, y, 5);
            assert!((0.0..1.0).contains(&v), "{v}");
            assert!(
                (noise(x, y, 5) - noise(x + 0.01, y, 5)).abs() < 0.05,
                "smooth"
            );
        }
        assert_eq!(noise(3.0, 4.0, 1), noise(3.0, 4.0, 1));
        assert_ne!(noise(3.5, 4.5, 1), noise(3.5, 4.5, 2), "seeds differ");
    }

    #[test]
    fn the_ground_tiles_across_without_a_seam() {
        let ground = ground();
        for y in [10, 30, 60] {
            let (left, right) = (texel(&ground, 0, y), texel(&ground, 511, y));
            let step = (0..4).map(|c| left[c].abs_diff(right[c])).max().unwrap();
            // Neighbours across the seam differ no more than neighbours inside the art.
            let inside = (0..4)
                .map(|c| texel(&ground, 255, y)[c].abs_diff(texel(&ground, 256, y)[c]))
                .max()
                .unwrap();
            assert!(step <= inside.max(12), "row {y}: {left:?} and {right:?}");
        }
        assert_eq!(
            wrapped_noise(0.25, 3.0, 9, 24),
            wrapped_noise(24.25, 3.0, 9, 24)
        );
    }

    #[test]
    fn the_art_has_the_shapes_it_should() {
        let hills = hills();
        assert_eq!(texel(&hills, 10, 0)[3], 0, "clear sky above the ridges");
        assert_eq!(texel(&hills, 10, 159)[3], 255, "solid hills below");
        let [rock, a, b] = rock();
        assert_eq!(texel(&rock, 128, 250)[3], 0, "the cave mouth is open");
        assert_eq!(texel(&rock, 30, 60)[3], 255, "rock beside it");
        assert_eq!(texel(&a, 30, 60)[3], 255, "map A is opaque");
        assert_eq!(texel(&b, 30, 60)[3], 0, "map B has no emissive mask");
        assert_eq!(texel(&grass(), 1, 1)[3], 0, "clear above the blades");
        assert!(texel(&grass(), 32, 47)[3] > 0 || texel(&grass(), 30, 47)[3] > 0);
        // The glow's middle falls between four texels, equally bright.
        assert_eq!(texel(&ember(), 15, 15), texel(&ember(), 16, 16));
        assert!(texel(&ember(), 16, 16)[3] > 200);
        assert_eq!(texel(&ember(), 0, 0)[3], 0);
        assert_eq!(texel(&torch(), 12, 80)[3], 255, "the stick");
    }

    #[test]
    fn the_committed_art_and_atlas_match_a_fresh_generation() {
        let scratch = std::env::temp_dir().join(format!("xtask-look-art-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        let (art, packed) = (scratch.join("art"), scratch.join("assets"));
        let written = run(&art, &packed).unwrap();
        let index = written.iter().position(|f| f == "look.atlas").unwrap() + 1;
        let (art_files, packed_files) = written.split_at(index);
        let pairs = art_files
            .iter()
            .map(|f| (art.join(f), root().join(ART_DIR).join(f)))
            .chain(
                packed_files
                    .iter()
                    .map(|f| (packed.join(f), root().join(PACKED_DIR).join(f))),
            );
        for (fresh, committed) in pairs {
            let fresh_bytes = std::fs::read(&fresh).unwrap();
            let committed_bytes = std::fs::read(&committed)
                .unwrap_or_else(|e| panic!("{} isn't committed: {e}", committed.display()));
            assert!(
                fresh_bytes == committed_bytes,
                "{} differs: run `cargo xtask gen-look-art`",
                committed.display()
            );
        }
        let _ = std::fs::remove_dir_all(scratch);
    }
}
