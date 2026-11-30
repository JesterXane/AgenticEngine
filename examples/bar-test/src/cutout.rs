//! The bar test's cut-out rigs: engine-cutout's rigs (`engine/cutout`; `DECISIONS.md`, 2026-11-16,
//! "Track G: the cut-out rig code moves into the engine"), read from the bar test's art, and the
//! bar test's own look on top of them, the paper puppet's rims and shadows (`DECISIONS.md`,
//! 2026-11-15, "a pop-up book look").

pub use engine_cutout::{Part, PartArt, Rig, RigFile, picture, track};
use engine_render::atlas::AtlasBuilder;
use engine_render::color::Color;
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
/// The paper art, made at load by the engine (track F step 2; `DECISIONS.md`, 2026-11-30, "Track F:
/// the plan"): moved from here unchanged.
pub use engine_popup::art::{paper, rim, shadow};
