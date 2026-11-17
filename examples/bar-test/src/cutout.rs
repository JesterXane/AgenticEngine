//! A cut-out bone rig built from parts cut by `cargo xtask asset-parts` (`docs/design/bar-test.md`,
//! "The part cutter"): the code the wanderer and the thorn-beetle share.
//!
//! Each part's picture is built at load: the kept master (a fill, or the cut part where none was
//! needed or kept) scaled back down by the factor the cut recorded, its alpha the cutter's
//! silhouette mask, its soft edges unmixed from the grey ground it was cut onto. A rig's units are
//! its master's pixels; its root is on the ground under it, and a game scales the root. Rotations
//! are clockwise on screen (y down).

use engine_core::bone_clip::BoneTrack;
use engine_core::ease::Ease;
use engine_core::skeleton::{Bone, Skeleton};
use engine_core::slots::Slot;
use engine_core::timeline::{Key, Lerp, Track};
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::gpu::Gpu;
use engine_render::image::Image;
use engine_render::renderer::Renderer;
use engine_render::rig::{Skin, SkinEntry};
use engine_render::scene::{Rect, Sprite, TextureId, Visual};
use engine_render::transform::Transform;

/// The grey the parts were cut onto (the cutter's `GROUND`).
const GROUND: [f64; 3] = [128.0, 128.0, 128.0];

/// One part as cut: its id, its parent's, its pivot (master pixels), its crop (x, y, width,
/// height) and scale from its `cut` event, and the kept picture and silhouette mask it is built
/// from.
pub struct Part {
    pub id: &'static str,
    pub parent: Option<&'static str>,
    pub pivot: (f64, f64),
    pub crop: (u32, u32, u32, u32),
    pub scale: u32,
    pub picture: &'static [u8],
    pub mask: &'static [u8],
    /// Whether to key out the grey its fill painted round it: for a part painted whole (all
    /// hidden), where the model set the part on the grey ground inside its outline.
    pub key_ground: bool,
}

/// A bone with no picture of its own: a joint between parts (the wanderer's thighs, under its
/// cloak). Its id, its parent's, and its pivot (master pixels).
pub struct Joint {
    pub id: &'static str,
    pub parent: Option<&'static str>,
    pub pivot: (f64, f64),
}

/// A rig: its parts (parent before child), its joints, its draw order (back to front), the ground
/// point under it in the master's pixels (the root), and the first texture id its parts use. Its
/// skeleton has a bone a part and a joint, parents first: the parts in order, each joint placed
/// before the first bone that hangs from it.
pub struct Rig {
    pub name: &'static str,
    pub root: (f64, f64),
    pub textures: u32,
    pub parts: &'static [Part],
    pub joints: &'static [Joint],
    pub draw: &'static [&'static str],
}

impl Rig {
    /// The bones in skeleton order: (id, parent, pivot).
    fn bones(&self) -> Vec<(&'static str, Option<&'static str>, (f64, f64))> {
        let mut all: Vec<_> = self
            .parts
            .iter()
            .map(|p| (p.id, p.parent, p.pivot))
            .chain(self.joints.iter().map(|j| (j.id, j.parent, j.pivot)))
            .collect();
        let mut order = Vec::with_capacity(all.len());
        // Each pass takes, in order, every bone whose parent is already placed.
        while !all.is_empty() {
            let before = all.len();
            all.retain(|bone| {
                let ready = bone
                    .1
                    .is_none_or(|parent| order.iter().any(|(id, _, _)| *id == parent));
                if ready {
                    order.push(*bone);
                }
                !ready
            });
            assert!(
                all.len() < before,
                "{}: a bone's parent is missing",
                self.name
            );
        }
        order
    }

    /// The index of bone `id` (a part's or a joint's) in the skeleton.
    pub fn index(&self, id: &str) -> usize {
        self.bones()
            .iter()
            .position(|(b, _, _)| *b == id)
            .unwrap_or_else(|| panic!("{} has no bone `{id}`", self.name))
    }

    /// Part `id`, and its place in the parts (its texture's offset).
    pub fn part(&self, id: &str) -> (usize, &Part) {
        self.parts
            .iter()
            .enumerate()
            .find(|(_, p)| p.id == id)
            .unwrap_or_else(|| panic!("{} has no part `{id}`", self.name))
    }

    /// A bone's setup offset from its parent's pivot (the root's for the root bone).
    fn setup_of(&self, parent: Option<&str>, pivot: (f64, f64)) -> (f64, f64) {
        let bones = self.bones();
        let from = parent.map_or(self.root, |p| {
            bones
                .iter()
                .find(|(b, _, _)| *b == p)
                .map(|(_, _, at)| *at)
                .unwrap_or_else(|| panic!("{} has no bone `{p}`", self.name))
        });
        (pivot.0 - from.0, pivot.1 - from.1)
    }

    /// Bone `id`'s setup offset from its parent's pivot (the root's for the root bone).
    pub fn setup(&self, id: &str) -> (f64, f64) {
        let bones = self.bones();
        let (_, parent, pivot) = bones[self.index(id)];
        self.setup_of(parent, pivot)
    }

    /// The skeleton: a bone a part and a joint at its pivot, unrotated.
    pub fn skeleton(&self) -> Skeleton {
        let bones = self.bones();
        let list = bones
            .iter()
            .map(|(id, parent, pivot)| {
                let (x, y) = self.setup_of(*parent, *pivot);
                Bone::new(id, parent.map(|q| self.index(q)), Transform::at(x, y), 0.0)
            })
            .collect();
        Skeleton::new(list).unwrap_or_else(|e| panic!("{}'s skeleton: {e}", self.name))
    }

    /// A slot a drawn part, in draw order, each on its part's bone.
    pub fn slots(&self) -> Vec<Slot> {
        self.draw
            .iter()
            .map(|id| Slot::new(id, self.index(id), Some(id)))
            .collect()
    }

    /// Each part's sprite, placed so its pivot is its bone's origin.
    pub fn skin(&self) -> Skin {
        let entries = self
            .draw
            .iter()
            .enumerate()
            .map(|(slot, id)| {
                let (i, p) = self.part(id);
                let (x, y, w, h) = p.crop;
                let (w, h) = (f64::from(w), f64::from(h));
                SkinEntry {
                    slot,
                    name: (*id).to_string(),
                    visual: Visual::Sprite(Sprite {
                        texture: TextureId(self.textures + i as u32),
                        source: Rect {
                            x: 0.0,
                            y: 0.0,
                            width: w,
                            height: h,
                        },
                        size: (w, h),
                        anchor: (
                            (p.pivot.0 - f64::from(x)) / w,
                            (p.pivot.1 - f64::from(y)) / h,
                        ),
                        tint: Color::WHITE,
                    }),
                    local: Transform::IDENTITY,
                }
            })
            .collect();
        Skin {
            name: self.name.into(),
            entries,
        }
    }

    /// Adds the parts' pictures to `atlas` with what makes the rig a paper puppet (`DECISIONS.md`,
    /// 2026-11-15, "a pop-up book look"): each part's silhouette grown by `rim_px` pixels
    /// ([`rim`]), `RIMS` past its texture, and its shadow ([`shadow`]), `SHADOWS` past it. Drawn as
    /// copies of the rig behind it, the rims show only round the whole figure, as if it were cut in
    /// one piece.
    pub fn add_paper_to(&self, atlas: &mut AtlasBuilder, rim_px: u32) -> Result<(), String> {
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

    /// The parts' rims, as [`Rig::skin`] places their pictures, tinted `tint`: for a copy of the
    /// rig drawn just behind it.
    pub fn rim_skin(&self, tint: Color) -> Skin {
        self.copy_skin("rim", RIMS, 1.0, tint)
    }

    /// The parts' shadows, as [`Rig::skin`] places their pictures, tinted `tint`: for a copy of the
    /// rig drawn behind its rim.
    pub fn shadow_skin(&self, tint: Color) -> Skin {
        self.copy_skin("shadow", SHADOWS, 0.5, tint)
    }

    /// [`Rig::skin`] with each texture `offset` on, read at `resolution` of the part's size.
    fn copy_skin(&self, what: &str, offset: u32, resolution: f64, tint: Color) -> Skin {
        let mut skin = self.skin();
        for entry in &mut skin.entries {
            if let Visual::Sprite(sprite) = &mut entry.visual {
                sprite.texture = TextureId(sprite.texture.0 + offset);
                sprite.source.width *= resolution;
                sprite.source.height *= resolution;
                sprite.tint = tint;
            }
        }
        skin.name = format!("{} {what}", self.name);
        skin
    }

    /// Adds the parts' pictures to `atlas`.
    pub fn add_to(&self, atlas: &mut AtlasBuilder) -> Result<(), String> {
        for (i, part) in self.parts.iter().enumerate() {
            atlas.add(TextureId(self.textures + i as u32), picture(part)?);
        }
        Ok(())
    }

    /// Loads the parts' pictures into `renderer`, in an atlas of their own.
    pub fn load(&self, gpu: &Gpu, renderer: &mut Renderer) -> Result<(), String> {
        let mut atlas = AtlasBuilder::default();
        self.add_to(&mut atlas)?;
        renderer.load_atlas(gpu, &atlas)?;
        Ok(())
    }

    /// A bone's track from offsets to its setup: (time, (dx, dy), rotation).
    pub fn moves(&self, id: &str, keys: &[(f64, (f64, f64), f64)]) -> BoneTrack {
        let bone = self.index(id);
        let (sx, sy) = self.setup(id);
        BoneTrack {
            bone,
            rotation: track(keys.iter().map(|&(t, _, r)| (t, r)).collect()),
            translation: track(
                keys.iter()
                    .map(|&(t, (dx, dy), _)| (t, (sx + dx, sy + dy)))
                    .collect(),
            ),
            scale: None,
        }
    }

    /// A bone that only turns: (time, rotation).
    pub fn turns(&self, id: &str, keys: &[(f64, f64)]) -> BoneTrack {
        let keys: Vec<_> = keys.iter().map(|&(t, r)| (t, (0.0, 0.0), r)).collect();
        self.moves(id, &keys)
    }
}

/// A track through `keys`, eased in and out between each.
pub fn track<T: Clone + Lerp>(keys: Vec<(f64, T)>) -> Option<Track<T>> {
    Some(Track::new(
        keys.into_iter()
            .map(|(time, value)| Key {
                time,
                value,
                ease: Ease::InOutSine,
            })
            .collect(),
    ))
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

/// `a` with the painted ground keyed out: a neutral mid grey (little chroma, lightness near the
/// ground's), or bare cream paper, goes clear, fading back in as the colour leaves it.
fn keyed(rgb: [u8; 3], a: u8) -> u8 {
    let [r, g, b] = rgb.map(f64::from);
    let chroma = r.max(g).max(b) - r.min(g).min(b);
    let mean = (r + g + b) / 3.0;
    // The cutter's ground grey, near exactly: the ink-and-watercolour washes have grey-teal tones
    // a wider key would eat.
    let grey = (1.0 - (chroma - 6.0) / 6.0).clamp(0.0, 1.0)
        * (1.0 - ((mean - 128.0).abs() - 12.0) / 10.0).clamp(0.0, 1.0);
    // Bare paper (DECISIONS.md, 2026-11-15, "everything repainted in ink and watercolour"): light,
    // warm and nearly colourless, as the style's cream paper is; the washes' pale highlights are
    // cool and stay.
    let paper = ((mean - 150.0) / 25.0).clamp(0.0, 1.0)
        * (1.0 - (chroma - 45.0) / 25.0).clamp(0.0, 1.0)
        * if r >= b { 1.0 } else { 0.0 };
    (f64::from(a) * (1.0 - grey.max(paper))).round() as u8
}

/// A part's picture at the master's scale: each pixel the mean of its `scale`-square block in
/// the kept picture; its alpha the silhouette mask's where the kept picture has the pixel (a hole
/// left unpainted stays clear); a soft edge's colour unmixed from the grey it was cut onto; and
/// that alpha scaled by the mask's grey, the part's feather along its inner seams.
pub fn picture(part: &Part) -> Result<Image, String> {
    let kept = Image::decode_png(part.picture).map_err(|e| format!("{}: {e}", part.id))?;
    let mask = Image::decode_png(part.mask).map_err(|e| format!("{} mask: {e}", part.id))?;
    let (x0, y0, w, h) = part.crop;
    let k = part.scale;
    let (kw, kh) = kept.size();
    if kw < w * k || kh < h * k {
        return Err(format!(
            "{}: the kept picture is {kw}x{kh}, smaller than its crop scaled",
            part.id
        ));
    }
    let (mw, _) = mask.size();
    let (src, m) = (kept.rgba(), mask.rgba());
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    // Each pixel's silhouette alpha, the alpha keyed, and its feather.
    let mut silhouette = vec![0u8; (w * h) as usize];
    let mut drawn = vec![0u8; (w * h) as usize];
    let mut feathers = vec![0u32; (w * h) as usize];
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0u32; 4];
            for dy in 0..k {
                for dx in 0..k {
                    let i = (((y * k + dy) * kw + x * k + dx) * 4) as usize;
                    for c in 0..4 {
                        sum[c] += u32::from(src[i + c]);
                    }
                }
            }
            let n = k * k;
            let a = m[(((y0 + y) * mw + x0 + x) * 4 + 3) as usize];
            if sum[3] == 0 || a == 0 {
                out.extend([0, 0, 0]);
                continue;
            }
            let af = f64::from(a) / 255.0;
            let mut rgb = [0u8; 3];
            for c in 0..3 {
                let v = f64::from(sum[c]) / f64::from(n);
                // Composited as v = s·a + g·(1 − a) when cut; solve for s.
                let s = (v - GROUND[c] * (1.0 - af)) / af;
                rgb[c] = s.round().clamp(0.0, 255.0) as u8;
            }
            out.extend(rgb);
            let i = (y * w + x) as usize;
            silhouette[i] = a;
            drawn[i] = if part.key_ground { keyed(rgb, a) } else { a };
            // The mask's grey is the part's feather (white for none), applied after the colour
            // is un-mixed by the silhouette's alpha (`DECISIONS.md`, 2026-11-16, "Track G,
            // M15's feather: the details").
            feathers[i] = u32::from(m[(((y0 + y) * mw + x0 + x) * 4) as usize]);
        }
    }
    if part.key_ground {
        keep_specks(&silhouette, &mut drawn, (w as usize, h as usize));
    }
    // The colours were pushed three to a pixel; each pixel's alpha goes in after its three.
    let rgba = out
        .chunks(3)
        .zip(drawn.iter().zip(&feathers))
        .flat_map(|(rgb, (&a, &feather))| {
            [
                rgb[0],
                rgb[1],
                rgb[2],
                ((u32::from(a) * feather + 127) / 255) as u8,
            ]
        })
        .collect();
    Image::new((w, h), rgba)
}

/// The most pixels a keyed-out patch inside a part may have and still be paint that happens to
/// be grey (a wash's neutral fleck), kept, rather than the ground the fill left round it.
const SPECK: usize = 400;

/// Puts back every patch of `drawn` keyed out (to under half its `silhouette` alpha) that is
/// smaller than [`SPECK`]: keying a part's ground otherwise pierces pinholes in its paint.
fn keep_specks(silhouette: &[u8], drawn: &mut [u8], (w, h): (usize, usize)) {
    let gone: Vec<bool> = silhouette
        .iter()
        .zip(drawn.iter())
        .map(|(&a, &d)| a > 0 && u16::from(d) * 2 < u16::from(a))
        .collect();
    let mut seen = vec![false; w * h];
    let (mut stack, mut patch) = (Vec::new(), Vec::new());
    for start in 0..w * h {
        if seen[start] || !gone[start] {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        patch.clear();
        while let Some(i) = stack.pop() {
            patch.push(i);
            let (x, y) = (i % w, i / w);
            let next = [
                (x > 0).then(|| i - 1),
                (x + 1 < w).then(|| i + 1),
                (y > 0).then(|| i - w),
                (y + 1 < h).then(|| i + w),
            ];
            for j in next.into_iter().flatten() {
                if !seen[j] && gone[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
        if patch.len() < SPECK {
            for &i in &patch {
                drawn[i] = silhouette[i];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A part over a 2 by 1 crop at scale 1, its kept picture `picture` and its mask `mask`.
    fn part(picture: [[u8; 4]; 2], mask: [[u8; 4]; 2]) -> Part {
        let png = |pixels: [[u8; 4]; 2]| -> &'static [u8] {
            let bytes = Image::new((2, 1), pixels.concat())
                .unwrap()
                .encode_png()
                .unwrap();
            Box::leak(bytes.into_boxed_slice())
        };
        Part {
            id: "p",
            parent: None,
            pivot: (0.0, 0.0),
            crop: (0, 0, 2, 1),
            scale: 1,
            picture: png(picture),
            mask: png(mask),
            key_ground: false,
        }
    }

    #[test]
    fn a_white_mask_cuts_the_part_as_before() {
        let cut = picture(&part(
            [[100, 150, 200, 255]; 2],
            [[255, 255, 255, 255], [255, 255, 255, 0]],
        ))
        .unwrap();
        assert_eq!(cut.rgba(), [100, 150, 200, 255, 0, 0, 0, 0]);
    }

    #[test]
    fn the_masks_grey_is_a_feather_drawn_after_the_colour_is_unmixed() {
        // `DECISIONS.md`, 2026-11-16, "Track G, M15's feather: the details": the mask's alpha
        // stays the silhouette, which the colour is un-mixed by; its grey scales the alpha drawn.
        let cut = picture(&part(
            [[100, 150, 200, 255]; 2],
            [[128, 128, 128, 255], [0, 0, 0, 255]],
        ))
        .unwrap();
        // The colour is the picture's, not un-mixed as though half of it were the grey ground.
        assert_eq!(&cut.rgba()[..3], [100, 150, 200]);
        assert_eq!(cut.rgba()[3], 128);
        // A feather of 0 draws nothing.
        assert_eq!(cut.rgba()[7], 0);
        // On a soft edge of the master, the alpha drawn is the edge's times the feather.
        let soft = picture(&part(
            [[100, 150, 200, 255]; 2],
            [[128, 128, 128, 128], [255, 255, 255, 255]],
        ))
        .unwrap();
        assert_eq!(soft.rgba()[3], 64);
    }
}
