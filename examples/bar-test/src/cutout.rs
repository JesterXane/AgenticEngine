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

/// A part's picture at the master's scale: each pixel the mean of its `scale`-square block in
/// the kept picture; its alpha the silhouette mask's where the kept picture has the pixel (a hole
/// left unpainted stays clear); a soft edge's colour unmixed from the grey it was cut onto.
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
                out.extend([0, 0, 0, 0]);
                continue;
            }
            let af = f64::from(a) / 255.0;
            for c in 0..3 {
                let v = f64::from(sum[c]) / f64::from(n);
                // Composited as v = s·a + g·(1 − a) when cut; solve for s.
                let s = (v - GROUND[c] * (1.0 - af)) / af;
                out.push(s.round().clamp(0.0, 255.0) as u8);
            }
            out.push(a);
        }
    }
    Image::new((w, h), out)
}
