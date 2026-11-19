//! Cut-out rigs (`DECISIONS.md`, 2026-11-16, "Track G: the cut-out rig code moves into the
//! engine" and "Track G, the engine's cut-out rig: the details"; spec `docs/spec/agent.md`, "The
//! cut-out rig"): an M6 [`Skeleton`] built from parts cut by `cargo xtask asset-parts`.
//!
//! A rig is read at load from its rig file (`rigs/<rig>.rig.toml`: each part's id, parent and
//! pivot, and its joints, bones with no picture) and each part's provenance log (its latest `cut`
//! event's crop and scale). The game names the picture each part uses (the cut part or a kept fill)
//! and hands over the bytes of all of these, so a web build embeds them. One rig may be read from
//! several rig files cut from pictures of the same figure (a body and its clothes): a part's parent
//! may be in another of them.
//!
//! Each part's picture is built at load ([`picture`]): the kept picture scaled back down by the
//! factor the cut recorded, its alpha the cutter's silhouette mask, its soft edges un-mixed from
//! the grey ground it was cut onto, then its feather (the mask's grey) multiplied in. A rig's units
//! are its master's pixels; its root is a point the game gives (the ground under it), and the game
//! scales the root. Rotations are clockwise on screen (y down).

pub mod figure;
mod picture;

pub use picture::{picture, picture_at};

use engine_agent::doc::{self, Item, Table};
use engine_core::bone_clip::BoneTrack;
use engine_core::ease::Ease;
use engine_core::skeleton::{Bone, Skeleton};
use engine_core::slots::{Slot, SlotPose};
use engine_core::timeline::{Key, Lerp, Track};
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
use engine_render::gpu::Gpu;
use engine_render::renderer::Renderer;
use engine_render::rig::{Skin, SkinEntry};
use engine_render::scene::{Rect, Sprite, TextureId, Visual};
use engine_render::transform::Transform;
use std::borrow::Cow;

/// Bytes a game hands over: embedded (`include_bytes!`) or read at run time.
pub type Bytes = Cow<'static, [u8]>;
/// A bone: its id, its parent's, and its pivot (master pixels).
pub type BoneEntry = (String, Option<String>, (f64, f64));
/// A crop in the master's pixels: x, y, width, height.
pub type Crop = (u32, u32, u32, u32);
/// Text a game hands over: embedded (`include_str!`) or read at run time.
pub type Text = Cow<'static, str>;

/// What the game gives for one part of a rig file: the part's id there, the picture it uses (the
/// cut part, or a fill kept for it), the cutter's mask (`rigs/<rig>-<part>.mask.png`) and the
/// part's provenance log (`masters/<class>/<rig>-<part>.prov.toml`).
#[derive(Clone, Debug)]
pub struct PartArt {
    pub id: String,
    pub picture: Bytes,
    pub mask: Bytes,
    pub log: Text,
    /// Whether to key out the grey its fill painted round it: for a part painted whole (all
    /// hidden), where the model set the part on the grey ground inside its outline.
    pub key_ground: bool,
}

impl PartArt {
    /// Part `id`'s art, its ground kept.
    pub fn new(
        id: &str,
        picture: impl Into<Bytes>,
        mask: impl Into<Bytes>,
        log: impl Into<Text>,
    ) -> PartArt {
        PartArt {
            id: id.to_string(),
            picture: picture.into(),
            mask: mask.into(),
            log: log.into(),
            key_ground: false,
        }
    }

    /// The same, with its painted ground keyed out ([`PartArt::key_ground`]).
    pub fn keying_ground(mut self) -> PartArt {
        self.key_ground = true;
        self
    }
}

/// A rig file's text and the art for each of its parts.
#[derive(Clone, Debug)]
pub struct RigFile {
    pub source: Text,
    pub parts: Vec<PartArt>,
}

impl RigFile {
    pub fn new(source: impl Into<Text>, parts: Vec<PartArt>) -> RigFile {
        RigFile {
            source: source.into(),
            parts,
        }
    }
}

/// One part as cut: its id, its parent's, its pivot (master pixels), its crop (x, y, width,
/// height) and scale from its latest `cut` event, and the kept picture and silhouette mask it is
/// built from.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub id: String,
    pub parent: Option<String>,
    pub pivot: (f64, f64),
    pub crop: Crop,
    pub scale: u32,
    pub picture: Bytes,
    pub mask: Bytes,
    pub key_ground: bool,
}

/// A part from another rig file drawn in a slot's place when the slot shows `name` (`DECISIONS.md`,
/// 2026-11-16, "Track G, the engine's cut-out rig: the details", 3): a deer's raised tail for its
/// resting one. Its own pivot sits on the slot's bone.
#[derive(Clone, Debug, PartialEq)]
pub struct Alternate {
    pub slot: String,
    pub name: String,
    pub part: Part,
}
/// A bone with no picture of its own: a joint between parts (a rig file's `[[joint]]`). Its id,
/// its parent's, and its pivot (master pixels).
#[derive(Clone, Debug, PartialEq)]
pub struct Joint {
    pub id: String,
    pub parent: Option<String>,
    pub pivot: (f64, f64),
}

/// A rig: its parts (in the order the game gave their art: each part's texture is the rig's first
/// texture id plus its place), its joints (in file order), its draw order (back to front), the
/// ground point under it in the master's pixels (the root), and the first texture id its parts
/// use. Its skeleton has a bone a part and a joint, parents first: the parts in order, each joint
/// placed before the first bone that hangs from it.
#[derive(Clone, Debug, PartialEq)]
pub struct Rig {
    pub name: String,
    pub root: (f64, f64),
    pub textures: u32,
    pub parts: Vec<Part>,
    pub joints: Vec<Joint>,
    pub draw: Vec<String>,
    /// The scale its pictures are built at, of the master's (1 unless the game gives another,
    /// [`Rig::with_scale`]).
    pub scale: f64,
    /// Parts from other rig files shown in place of a drawn part ([`Rig::with_alternate`]).
    pub alternates: Vec<Alternate>,
    /// The bones in skeleton order: (id, parent, pivot).
    bones: Vec<BoneEntry>,
    /// Each picture's texture id by name (track P step 4, [`Rig::use_names`]), in add order; until
    /// then, `textures` plus each picture's place.
    named: Option<Vec<u32>>,
}

impl Rig {
    /// Reads rig `name` from `files`: each part's parent and pivot and the joints from its rig
    /// file, its crop and scale from its log's latest `cut` event. Every part of every file needs
    /// art, and every piece of art a part. The draw order is back to front, each file's parts
    /// reversed (a rig file lists them front to back), the first file's behind; [`Rig::with_draw`]
    /// sets another.
    pub fn read(
        name: &str,
        root: (f64, f64),
        textures: u32,
        files: Vec<RigFile>,
    ) -> Result<Rig, String> {
        let mut parts = Vec::new();
        let mut joints = Vec::new();
        let mut draw = Vec::new();
        for file in files {
            let table = doc::parse(&file.source).map_err(|e| format!("{name}'s rig file: {e}"))?;
            let id = text(&table, "id").unwrap_or_else(|| name.to_string());
            let listed = tables(&table, "part");
            if listed.is_empty() {
                return Err(format!("{id}: the rig file has no parts"));
            }
            let mut ids = Vec::with_capacity(listed.len());
            for t in &listed {
                let part = text(t, "id").ok_or_else(|| format!("{id}: a part needs an `id`"))?;
                match file.parts.iter().filter(|a| a.id == part).count() {
                    0 => return Err(format!("{id}: part `{part}` has no art")),
                    1 => {}
                    _ => return Err(format!("{id}: part `{part}` has art twice")),
                }
                ids.push(part);
            }
            for art in &file.parts {
                parts.push(cut_part(&id, &listed, art)?);
            }
            for t in tables(&table, "joint") {
                let joint = text(t, "id").ok_or_else(|| format!("{id}: a joint needs an `id`"))?;
                joints.push(Joint {
                    pivot: pivot(t).map_err(|e| format!("{id}: joint `{joint}`: {e}"))?,
                    parent: text(t, "parent"),
                    id: joint,
                });
            }
            draw.extend(ids.into_iter().rev());
        }
        let mut rig = Rig {
            name: name.to_string(),
            root,
            textures,
            parts,
            joints,
            draw,
            scale: 1.0,
            alternates: Vec::new(),
            bones: Vec::new(),
            named: None,
        };
        rig.bones = rig.order()?;
        Ok(rig)
    }

    /// The same rig with its pictures built at `scale` of the master's (above 0, at most 1:
    /// [`picture_at`]), to save memory where it is drawn small. Its sprites keep their size in
    /// master pixels.
    pub fn with_scale(self, scale: f64) -> Result<Rig, String> {
        if !(scale > 0.0 && scale <= 1.0) {
            return Err(format!(
                "{}: a build scale is above 0 and at most 1, not {scale}",
                self.name
            ));
        }
        Ok(Rig { scale, ..self })
    }

    /// The same rig with `file`'s one part (the one its art is given for) as attachment `name` of
    /// drawn part `slot`'s slot, its texture after the parts' (and any alternates before it).
    pub fn with_alternate(mut self, slot: &str, name: &str, file: RigFile) -> Result<Rig, String> {
        if !self.draw.iter().any(|d| d == slot) {
            return Err(format!("{} has no slot `{slot}` to swap", self.name));
        }
        if self.names(slot).any(|n| n == name) {
            return Err(format!("{}: slot `{slot}` already has `{name}`", self.name));
        }
        let [art] = &file.parts[..] else {
            return Err(format!(
                "{}: the swap for slot `{slot}` needs one part's art, not {}",
                self.name,
                file.parts.len()
            ));
        };
        let table = doc::parse(&file.source).map_err(|e| format!("{name}'s rig file: {e}"))?;
        let id = text(&table, "id").unwrap_or_else(|| name.to_string());
        let part = cut_part(&id, &tables(&table, "part"), art)?;
        self.alternates.push(Alternate {
            slot: slot.to_string(),
            name: name.to_string(),
            part,
        });
        Ok(self)
    }

    /// The attachment names slot `slot` has: its own part's id, then its alternates'.
    fn names<'a>(&'a self, slot: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        std::iter::once(slot).chain(
            self.alternates
                .iter()
                .filter(move |a| a.slot == slot)
                .map(|a| a.name.as_str()),
        )
    }

    /// The index of drawn part `id`'s slot.
    pub fn slot(&self, id: &str) -> usize {
        self.draw
            .iter()
            .position(|d| d == id)
            .unwrap_or_else(|| panic!("{} has no slot `{id}`", self.name))
    }

    /// Shows attachment `name` in slot `slot` of `pose` at once: the slot's own part (its id) or
    /// one of its alternates.
    pub fn show(&self, pose: &mut SlotPose, slot: &str, name: &str) -> Result<(), String> {
        let Some(i) = self.draw.iter().position(|d| d == slot) else {
            return Err(format!("{} has no slot `{slot}`", self.name));
        };
        if !self.names(slot).any(|n| n == name) {
            return Err(format!("{}: slot `{slot}` has no `{name}`", self.name));
        }
        let state = pose
            .slots
            .get_mut(i)
            .ok_or_else(|| format!("{}: the pose has no slot {i}", self.name))?;
        state.attachment = Some(name.to_string());
        Ok(())
    }

    /// The same rig drawn in `draw` order, back to front: each part once (joints draw nothing).
    pub fn with_draw(mut self, draw: &[&str]) -> Result<Rig, String> {
        for (i, id) in draw.iter().enumerate() {
            if !self.parts.iter().any(|p| p.id == *id) {
                return Err(format!("{} has no part `{id}` to draw", self.name));
            }
            if draw[..i].contains(id) {
                return Err(format!("{}: `{id}` is drawn twice", self.name));
            }
        }
        if let Some(p) = self.parts.iter().find(|p| !draw.contains(&p.id.as_str())) {
            return Err(format!("{}: part `{}` isn't drawn", self.name, p.id));
        }
        self.draw = draw.iter().map(|d| d.to_string()).collect();
        Ok(self)
    }

    /// The bones in skeleton order: the parts in order, then the joints, each pass taking every
    /// bone whose parent is already placed.
    fn order(&self) -> Result<Vec<BoneEntry>, String> {
        let mut all: Vec<_> = self
            .parts
            .iter()
            .map(|p| (p.id.clone(), p.parent.clone(), p.pivot))
            .chain(
                self.joints
                    .iter()
                    .map(|j| (j.id.clone(), j.parent.clone(), j.pivot)),
            )
            .collect();
        for (i, (id, _, _)) in all.iter().enumerate() {
            if all[..i].iter().any(|(other, _, _)| other == id) {
                return Err(format!("{}: two bones are named `{id}`", self.name));
            }
        }
        let mut order: Vec<BoneEntry> = Vec::with_capacity(all.len());
        while !all.is_empty() {
            let before = all.len();
            all.retain(|bone| {
                let ready = bone
                    .1
                    .as_ref()
                    .is_none_or(|parent| order.iter().any(|(id, _, _)| id == parent));
                if ready {
                    order.push(bone.clone());
                }
                !ready
            });
            if all.len() == before {
                let (id, parent, _) = &all[0];
                return Err(format!(
                    "{}: `{id}` hangs from `{}`, which is no part or joint above it",
                    self.name,
                    parent.as_deref().unwrap_or_default()
                ));
            }
        }
        Ok(order)
    }

    /// The bones in skeleton order: (id, parent, pivot).
    pub fn bones(&self) -> &[BoneEntry] {
        &self.bones
    }

    /// The index of bone `id` (a part's or a joint's) in the skeleton.
    pub fn index(&self, id: &str) -> usize {
        self.bones
            .iter()
            .position(|(b, _, _)| b == id)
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
        let from = parent.map_or(self.root, |p| {
            self.bones
                .iter()
                .find(|(b, _, _)| b == p)
                .map(|(_, _, at)| *at)
                .unwrap_or_else(|| panic!("{} has no bone `{p}`", self.name))
        });
        (pivot.0 - from.0, pivot.1 - from.1)
    }

    /// Bone `id`'s setup offset from its parent's pivot (the root's for the root bone).
    pub fn setup(&self, id: &str) -> (f64, f64) {
        let (_, parent, pivot) = &self.bones[self.index(id)];
        self.setup_of(parent.as_deref(), *pivot)
    }

    /// The skeleton: a bone a part and a joint at its pivot, unrotated.
    pub fn skeleton(&self) -> Skeleton {
        let list = self
            .bones
            .iter()
            .map(|(id, parent, pivot)| {
                let (x, y) = self.setup_of(parent.as_deref(), *pivot);
                Bone::new(
                    id,
                    parent.as_deref().map(|q| self.index(q)),
                    Transform::at(x, y),
                    0.0,
                )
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

    /// Each drawn part's sprite, placed so its pivot is its bone's origin, then each alternate's
    /// in its slot, its own pivot on the slot's bone.
    pub fn skin(&self) -> Skin {
        let parts = self.draw.iter().enumerate().map(|(slot, id)| {
            let (i, p) = self.part(id);
            SkinEntry {
                slot,
                name: id.clone(),
                visual: Visual::Sprite(sprite(p, self.texture(i), self.scale)),
                local: Transform::IDENTITY,
            }
        });
        let alternates = self.alternates.iter().enumerate().map(|(i, a)| SkinEntry {
            slot: self.slot(&a.slot),
            name: a.name.clone(),
            visual: Visual::Sprite(sprite(
                &a.part,
                self.texture(self.parts.len() + i),
                self.scale,
            )),
            local: Transform::IDENTITY,
        });
        Skin {
            name: self.name.clone(),
            entries: parts.chain(alternates).collect(),
        }
    }

    /// Adds the parts' pictures to `atlas`, then the alternates'.
    pub fn add_to(&self, atlas: &mut AtlasBuilder) -> Result<(), String> {
        let all = self
            .parts
            .iter()
            .chain(self.alternates.iter().map(|a| &a.part));
        for (i, part) in all.enumerate() {
            atlas.add(self.texture(i), picture_at(part, self.scale)?);
        }
        Ok(())
    }

    /// The texture of the picture at `i` in add order (the parts, then the alternates).
    fn texture(&self, i: usize) -> TextureId {
        match &self.named {
            Some(ids) => TextureId(ids[i]),
            None => TextureId(self.textures + i as u32),
        }
    }

    /// Each picture's name, in add order (track P step 4; `DECISIONS.md`, 2026-11-18, "Track P
    /// step 4, rigs and derived textures by name"): `<rig>/<part>` for the parts, then
    /// `<rig>/<slot>-<name>` for the alternates.
    pub fn texture_names(&self) -> Vec<String> {
        self.parts
            .iter()
            .map(|p| format!("{}/{}", self.name, p.id))
            .chain(
                self.alternates
                    .iter()
                    .map(|a| format!("{}/{}-{}", self.name, a.slot, a.name)),
            )
            .collect()
    }

    /// Adds the pictures to `atlas` by name ([`Rig::texture_names`]).
    pub fn add_named(&self, atlas: &mut engine_render::named::NamedAtlas) -> Result<(), String> {
        let all = self
            .parts
            .iter()
            .chain(self.alternates.iter().map(|a| &a.part));
        for (name, part) in self.texture_names().iter().zip(all) {
            atlas
                .add(
                    name,
                    &format!("rig {}", self.name),
                    picture_at(part, self.scale)?,
                )
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Takes each picture's texture id from `registry` by name, in place of the numeric base;
    /// or the first name it lacks.
    pub fn use_names(
        &mut self,
        registry: &engine_assets::Registry<engine_assets::Texture>,
    ) -> Result<(), engine_assets::Missing> {
        let ids = self
            .texture_names()
            .iter()
            .map(|n| registry.get(n).map(|h| h.id()))
            .collect::<Result<Vec<u32>, _>>()?;
        self.named = Some(ids);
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

/// Part `p`'s sprite with texture `texture` (its picture built at `scale`), its size its crop's
/// (master pixels), anchored at its pivot.
fn sprite(p: &Part, texture: TextureId, scale: f64) -> Sprite {
    let (x, y, w, h) = p.crop;
    let (tw, th) = picture::scaled((w, h), scale);
    let (w, h) = (f64::from(w), f64::from(h));
    Sprite {
        texture,
        source: Rect {
            x: 0.0,
            y: 0.0,
            width: f64::from(tw),
            height: f64::from(th),
        },
        size: (w, h),
        anchor: (
            (p.pivot.0 - f64::from(x)) / w,
            (p.pivot.1 - f64::from(y)) / h,
        ),
        tint: Color::WHITE,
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

/// Part `art.id` of rig file `file` (its `[[part]]` tables `listed`): its parent and pivot there,
/// its latest cut's crop and scale, and its art.
fn cut_part(file: &str, listed: &[&Table], art: &PartArt) -> Result<Part, String> {
    let Some(t) = listed
        .iter()
        .find(|t| text(t, "id").as_deref() == Some(art.id.as_str()))
    else {
        return Err(format!("{file} has no part `{}` for its art", art.id));
    };
    let (crop, scale) =
        latest_cut(&art.log).map_err(|e| format!("{file}: part `{}`: {e}", art.id))?;
    Ok(Part {
        id: art.id.clone(),
        parent: text(t, "parent"),
        pivot: pivot(t).map_err(|e| format!("{file}: part `{}`: {e}", art.id))?,
        crop,
        scale,
        picture: art.picture.clone(),
        mask: art.mask.clone(),
        key_ground: art.key_ground,
    })
}
/// A part's crop (x, y, width, height) and scale from the latest `cut` event in its log.
fn latest_cut(log: &str) -> Result<(Crop, u32), String> {
    let table = doc::parse(log).map_err(|e| format!("its log: {e}"))?;
    let cut = tables(&table, "event")
        .into_iter()
        .rev()
        .find(|e| text(e, "kind").as_deref() == Some("cut"))
        .ok_or("its log has no `cut` event")?;
    let whole =
        |v: f64| (v >= 0.0 && v.fract() == 0.0 && v <= f64::from(u32::MAX)).then_some(v as u32);
    let crop: Vec<u32> = numbers(cut, "crop").into_iter().filter_map(whole).collect();
    let [x, y, w, h] = crop[..] else {
        return Err("its cut's `crop` isn't [x, y, width, height]".into());
    };
    let scale = match numbers(cut, "scale")[..] {
        [s] => whole(s).filter(|s| *s > 0),
        _ => None,
    }
    .ok_or("its cut's `scale` isn't a whole number above 0")?;
    if w == 0 || h == 0 {
        return Err("its cut's crop is empty".into());
    }
    Ok(((x, y, w, h), scale))
}

/// A part's or joint's `pivot`, [x, y].
fn pivot(t: &Table) -> Result<(f64, f64), String> {
    match numbers(t, "pivot")[..] {
        [x, y] => Ok((x, y)),
        _ => Err("`pivot` isn't [x, y]".into()),
    }
}

fn text(t: &Table, key: &str) -> Option<String> {
    match &t.get(key)?.item {
        Item::Str(s) => Some(s.clone()),
        _ => None,
    }
}

/// `key`'s numbers, if it is a list of them (a whole number alone is a list of one).
fn numbers(t: &Table, key: &str) -> Vec<f64> {
    let number = |item: &Item| match item {
        Item::Int(i) => Some(*i as f64),
        Item::Float(f) => Some(*f),
        _ => None,
    };
    match t.get(key).map(|e| &e.item) {
        Some(Item::Array(a)) => a.items.iter().filter_map(|e| number(&e.item)).collect(),
        Some(item) => number(item).into_iter().collect(),
        None => Vec::new(),
    }
}

fn tables<'a>(t: &'a Table, key: &str) -> Vec<&'a Table> {
    let Some(Item::Array(a)) = t.get(key).map(|e| &e.item) else {
        return Vec::new();
    };
    a.items
        .iter()
        .filter_map(|e| match &e.item {
            Item::Table(t) => Some(t),
            _ => None,
        })
        .collect()
}
