//! The bar test's cut-out rigs: engine-cutout's rigs (`engine/cutout`; `DECISIONS.md`, 2026-11-16,
//! "Track G: the cut-out rig code moves into the engine"), read from the bar test's art, and the
//! bar test's own look on top of them, the paper puppet's rims and shadows (`DECISIONS.md`,
//! 2026-11-15, "a pop-up book look").

pub use engine_cutout::{Part, PartArt, Rig, RigFile, picture, track};
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::image::Image;
use engine_render::rig::Skin;
use engine_render::scene::{TextureId, Visual};

/// The art for part `$id` of rig file `$rig` (`art/rigs/$rig.rig.toml`), embedded: the picture
/// named (under `art/`), the cutter's mask and the part's log.
macro_rules! part_art {
    ($rig:literal, $id:literal, $picture:literal) => {
        $crate::cutout::PartArt::new(
            $id,
            &include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/art/", $picture))[..],
            &include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/art/rigs/",
                $rig,
                "-",
                $id,
                ".mask.png"
            ))[..],
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/art/masters/character/",
                $rig,
                "-",
                $id,
                ".prov.toml"
            )),
        )
    };
}
pub(crate) use part_art;

/// Rig file `art/rigs/$rig.rig.toml`, embedded.
macro_rules! rig_file {
    ($rig:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/art/rigs/",
            $rig,
            ".rig.toml"
        ))
    };
}
pub(crate) use rig_file;

/// The paper puppet's look on a rig.
pub trait PaperRig {
    /// Adds the parts' pictures to `atlas` with what makes the rig a paper puppet (`DECISIONS.md`,
    /// 2026-11-15, "a pop-up book look"): each part's silhouette grown by `rim_px` pixels
    /// ([`rim`]), `RIMS` past its texture, and its shadow ([`shadow`]), `SHADOWS` past it. Drawn
    /// as copies of the rig behind it, the rims show only round the whole figure, as if it were
    /// cut in one piece.
    fn add_paper_to(&self, atlas: &mut AtlasBuilder, rim_px: u32) -> Result<(), String>;

    /// The parts' rims, as [`Rig::skin`] places their pictures, tinted `tint`: for a copy of the
    /// rig drawn just behind it.
    fn rim_skin(&self, tint: Color) -> Skin;

    /// The parts' shadows, as [`Rig::skin`] places their pictures, tinted `tint`: for a copy of
    /// the rig drawn behind its rim.
    fn shadow_skin(&self, tint: Color) -> Skin;
}

impl PaperRig for Rig {
    fn add_paper_to(&self, atlas: &mut AtlasBuilder, rim_px: u32) -> Result<(), String> {
        for (i, part) in self.parts.iter().enumerate() {
            let image = picture(part)?;
            let grown = rim(&image, rim_px)?;
            atlas.add(
                TextureId(self.textures + SHADOWS + i as u32),
                shadow(&grown)?,
            );
            atlas.add(TextureId(self.textures + RIMS + i as u32), grown);
            atlas.add(TextureId(self.textures + i as u32), image);
        }
        Ok(())
    }

    fn rim_skin(&self, tint: Color) -> Skin {
        copy_skin(self, "rim", RIMS, 1.0, tint)
    }

    fn shadow_skin(&self, tint: Color) -> Skin {
        copy_skin(self, "shadow", SHADOWS, 0.5, tint)
    }
}

/// [`Rig::skin`] with each texture `offset` on, read at `resolution` of the part's size.
fn copy_skin(rig: &Rig, what: &str, offset: u32, resolution: f64, tint: Color) -> Skin {
    let mut skin = rig.skin();
    for entry in &mut skin.entries {
        if let Visual::Sprite(sprite) = &mut entry.visual {
            sprite.texture = TextureId(sprite.texture.0 + offset);
            sprite.source.width *= resolution;
            sprite.source.height *= resolution;
            sprite.tint = tint;
        }
    }
    skin.name = format!("{} {what}", rig.name);
    skin
}

/// How far past a part's texture its rim's and its shadow's are.
pub const RIMS: u32 = 25;
pub const SHADOWS: u32 = 50;
/// The paper's colour: a warm cream.
const PAPER: [f64; 3] = [236.0, 226.0, 200.0];

/// Where the paint counts as the silhouette a rim grows from: at least half opaque. Fainter wash
/// (a watercolour's bleed, stray specks) lies inside the cut or is trimmed off with the paper.
const SILHOUETTE: u8 = 128;

/// The squared distances along one line to its nearest site, `f` 0 at a site and very large
/// elsewhere: the lower envelope of parabolas rooted at the sites (Felzenszwalb and Huttenlocher,
/// "Distance Transforms of Sampled Functions", Theory of Computing 8, 2012, algorithm 1).
fn line_distances(f: &[f64], out: &mut [f64], roots: &mut [usize], bounds: &mut [f64]) {
    let mut k = 0;
    roots[0] = 0;
    bounds[0] = f64::NEG_INFINITY;
    bounds[1] = f64::INFINITY;
    for q in 1..f.len() {
        let meet =
            |p: usize| ((f[q] + (q * q) as f64) - (f[p] + (p * p) as f64)) / (2.0 * (q - p) as f64);
        let mut s = meet(roots[k]);
        while s <= bounds[k] {
            k -= 1;
            s = meet(roots[k]);
        }
        k += 1;
        roots[k] = q;
        bounds[k] = s;
        bounds[k + 1] = f64::INFINITY;
    }
    k = 0;
    for (q, d) in out.iter_mut().enumerate() {
        while bounds[k + 1] < q as f64 {
            k += 1;
        }
        let dx = q as f64 - roots[k] as f64;
        *d = dx * dx + f[roots[k]];
    }
}

/// How much of each pixel the silhouette (alpha at least [`SILHOUETTE`]) grown by `r` pixels
/// covers, 0 to 255: grown round, by true distance, so it has no square corners or stair-steps,
/// its edge anti-aliased over a pixel, as scissors would cut it.
fn grown(alpha: &[u8], (w, h): (u32, u32), r: u32) -> Vec<u8> {
    const FAR: f64 = 1e20;
    let (w, h) = (w as usize, h as usize);
    let mut d: Vec<f64> = alpha
        .iter()
        .map(|&a| if a >= SILHOUETTE { 0.0 } else { FAR })
        .collect();
    let n = w.max(h);
    let (mut line, mut out) = (vec![0.0; n], vec![0.0; n]);
    let (mut roots, mut bounds) = (vec![0usize; n], vec![0.0; n + 1]);
    for x in 0..w {
        for y in 0..h {
            line[y] = d[y * w + x];
        }
        line_distances(&line[..h], &mut out[..h], &mut roots, &mut bounds);
        for y in 0..h {
            d[y * w + x] = out[y];
        }
    }
    for y in 0..h {
        line[..w].copy_from_slice(&d[y * w..(y + 1) * w]);
        line_distances(&line[..w], &mut out[..w], &mut roots, &mut bounds);
        d[y * w..(y + 1) * w].copy_from_slice(&out[..w]);
    }
    let edge = f64::from(r) + 0.5;
    d.iter()
        .map(|&d2| ((edge - d2.sqrt()).clamp(0.0, 1.0) * 255.0).round() as u8)
        .collect()
}

/// `image` (straight alpha) as a paper cut-out: painted on cream paper, cut round its silhouette
/// grown by `r` pixels ([`grown`]); paint past the cut is trimmed off with the paper.
pub fn paper(image: &Image, r: u32) -> Result<Image, String> {
    let (w, h) = image.size();
    let src = image.rgba();
    let alpha: Vec<u8> = src.chunks(4).map(|p| p[3]).collect();
    let cut = grown(&alpha, (w, h), r);
    let mut out = Vec::with_capacity(src.len());
    for (p, &c) in src.chunks(4).zip(&cut) {
        if c == 0 {
            out.extend([0, 0, 0, 0]);
            continue;
        }
        let a = f64::from(p[3]) / 255.0;
        for k in 0..3 {
            let v = f64::from(p[k]) * a + PAPER[k] * (1.0 - a);
            out.push(v.round().clamp(0.0, 255.0) as u8);
        }
        out.push(c);
    }
    Image::new((w, h), out)
}

/// `image`'s silhouette grown by `r` pixels, in white, to be tinted and drawn behind it.
pub fn rim(image: &Image, r: u32) -> Result<Image, String> {
    let (w, h) = image.size();
    let alpha: Vec<u8> = image.rgba().chunks(4).map(|p| p[3]).collect();
    let out = grown(&alpha, (w, h), r)
        .into_iter()
        .flat_map(|a| [255, 255, 255, a])
        .collect();
    Image::new((w, h), out)
}

/// A soft shadow of `image`: white, its alpha `image`'s at half size, blurred (a box blur of 4,
/// three times), to be tinted dark and drawn behind it at its size.
pub fn shadow(image: &Image) -> Result<Image, String> {
    let (w, h) = image.size();
    let (sw, sh) = (w.div_ceil(2), h.div_ceil(2));
    let src = image.rgba();
    let mut a = vec![0f64; (sw * sh) as usize];
    for y in 0..sh {
        for x in 0..sw {
            let mut sum = 0.0;
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (px, py) = ((x * 2 + dx).min(w - 1), (y * 2 + dy).min(h - 1));
                sum += f64::from(src[((py * w + px) * 4 + 3) as usize]);
            }
            a[(y * sw + x) as usize] = sum / 4.0;
        }
    }
    let (sw, sh) = (sw as usize, sh as usize);
    let r = 4usize;
    for _ in 0..3 {
        let mut across = vec![0f64; sw * sh];
        for y in 0..sh {
            for x in 0..sw {
                let (lo, hi) = (x.saturating_sub(r), (x + r).min(sw - 1));
                across[y * sw + x] =
                    (lo..=hi).map(|i| a[y * sw + i]).sum::<f64>() / (2 * r + 1) as f64;
            }
        }
        for y in 0..sh {
            let (lo, hi) = (y.saturating_sub(r), (y + r).min(sh - 1));
            for x in 0..sw {
                a[y * sw + x] =
                    (lo..=hi).map(|j| across[j * sw + x]).sum::<f64>() / (2 * r + 1) as f64;
            }
        }
    }
    let out = a
        .iter()
        .flat_map(|&v| [255, 255, 255, v.round().clamp(0.0, 255.0) as u8])
        .collect();
    Image::new((sw as u32, sh as u32), out)
}
