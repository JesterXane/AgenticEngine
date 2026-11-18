//! Packed atlases (`DECISIONS.md`, "Texture compression"): shipped art packed offline by
//! `cargo xtask pack-atlas` into pages encoded as BC7 and ASTC 4×4 KTX2 files and as PNGs for
//! the raw fallback, described by a text layout. [`crate::renderer::Renderer::load_packed_atlas`]
//! loads them, each page in the format the device takes ([`PageFormat::choose`]).

use crate::atlas::Placement;
use crate::coverage::Mask;
use crate::lint::Edges;
use crate::scene::TextureId;

/// One page: its size (multiples of 4) and whether it has light-map pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PackedPage {
    pub size: (u32, u32),
    pub maps: bool,
}

/// A packed atlas's layout: its name (the stem of its files), the mip levels below the full size,
/// whether it ships only PNGs, its pages, each image's place, each image's coverage mask and its
/// edge profile for the scene lint.
#[derive(Clone, Debug, PartialEq)]
pub struct AtlasLayout {
    pub name: String,
    pub mip_levels: u32,
    pub raw: bool,
    pub pages: Vec<PackedPage>,
    pub places: Vec<Placement>,
    pub masks: Vec<(TextureId, Mask)>,
    pub edges: Vec<(TextureId, Edges)>,
    /// Each image's `kind/name` (track P step 2), when its manifest named them; empty for a
    /// numbered manifest.
    pub names: Vec<(TextureId, String)>,
}

/// Which of a page's images.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageFile {
    Color,
    MapA,
    MapB,
}

/// How a page is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageFormat {
    Astc,
    Bc7,
    /// ETC2 RGBA8, the fallback for mobile GPUs without ASTC (`DECISIONS.md`, "3b-P step 4").
    Etc2,
    Png,
}

impl PageFormat {
    /// ASTC 4×4 where the device has it, else BC7, else ETC2, else PNGs; always PNGs for a raw
    /// atlas.
    pub fn choose(features: wgpu::Features, raw: bool) -> PageFormat {
        if raw {
            PageFormat::Png
        } else if features.contains(wgpu::Features::TEXTURE_COMPRESSION_ASTC) {
            PageFormat::Astc
        } else if features.contains(wgpu::Features::TEXTURE_COMPRESSION_BC) {
            PageFormat::Bc7
        } else if features.contains(wgpu::Features::TEXTURE_COMPRESSION_ETC2) {
            PageFormat::Etc2
        } else {
            PageFormat::Png
        }
    }

    /// The device feature its pages need; none for PNGs.
    pub fn feature(self) -> Option<wgpu::Features> {
        match self {
            PageFormat::Astc => Some(wgpu::Features::TEXTURE_COMPRESSION_ASTC),
            PageFormat::Bc7 => Some(wgpu::Features::TEXTURE_COMPRESSION_BC),
            PageFormat::Etc2 => Some(wgpu::Features::TEXTURE_COMPRESSION_ETC2),
            PageFormat::Png => None,
        }
    }

    /// Whether a KTX2 page's texture format is this format's.
    pub fn holds(self, format: wgpu::TextureFormat) -> bool {
        use wgpu::TextureFormat as F;
        match self {
            PageFormat::Astc => matches!(format, F::Astc { .. }),
            PageFormat::Bc7 => matches!(format, F::Bc7RgbaUnorm | F::Bc7RgbaUnormSrgb),
            PageFormat::Etc2 => matches!(format, F::Etc2Rgba8Unorm | F::Etc2Rgba8UnormSrgb),
            PageFormat::Png => false,
        }
    }

    /// The texture format a colour page of this format is uploaded in (map pages take the
    /// linear twin, at the same bytes): PNG pages go up as RGBA8.
    pub fn texture_format(self) -> wgpu::TextureFormat {
        use wgpu::TextureFormat as F;
        match self {
            PageFormat::Astc => F::Astc {
                block: wgpu::AstcBlock::B4x4,
                channel: wgpu::AstcChannel::UnormSrgb,
            },
            PageFormat::Bc7 => F::Bc7RgbaUnormSrgb,
            PageFormat::Etc2 => F::Etc2Rgba8UnormSrgb,
            PageFormat::Png => crate::gpu::TARGET_FORMAT,
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

impl AtlasLayout {
    /// The GPU bytes page `page` takes loaded in `format`: its colour page and, if lit, its two
    /// map pages, each with its mip levels (3c-A step 7; what `Renderer::gpu_memory` counts).
    pub fn page_bytes(&self, page: usize, format: PageFormat) -> u64 {
        let p = &self.pages[page];
        let one = crate::gpu::format_bytes(format.texture_format(), p.size, self.mip_levels + 1, 1);
        if p.maps { 3 * one } else { one }
    }

    /// [`Self::page_bytes`] summed over every page.
    pub fn gpu_bytes(&self, format: PageFormat) -> u64 {
        (0..self.pages.len())
            .map(|i| self.page_bytes(i, format))
            .sum()
    }

    /// A page file's name: `<name>-<page>[-a|-b].<png|bc7.ktx2|astc.ktx2|etc2.ktx2>`.
    pub fn file(&self, page: usize, which: PageFile, format: PageFormat) -> String {
        let kind = match which {
            PageFile::Color => "",
            PageFile::MapA => "-a",
            PageFile::MapB => "-b",
        };
        let extension = match format {
            PageFormat::Png => "png",
            PageFormat::Bc7 => "bc7.ktx2",
            PageFormat::Astc => "astc.ktx2",
            PageFormat::Etc2 => "etc2.ktx2",
        };
        format!("{}-{page}{kind}.{extension}", self.name)
    }

    /// The layout as text, one fact a line: `atlas`, `mip_levels`, `raw` (when raw), each
    /// `page <index> <width> <height> [maps]`, each `place <id> <page> <x> <y> <width>
    /// <height>`, each `mask <id> <width> <height> <alpha as hex>`, each `edges <id> <width> <top
    /// rows> <bottom rows>` (four hex digits a column, `ffff` for none), and each `name <id>
    /// <kind/name>` when the images are named.
    pub fn to_text(&self) -> String {
        let mut out = format!("atlas {}\nmip_levels {}\n", self.name, self.mip_levels);
        if self.raw {
            out += "raw\n";
        }
        for (i, p) in self.pages.iter().enumerate() {
            let maps = if p.maps { " maps" } else { "" };
            out += &format!("page {i} {} {}{maps}\n", p.size.0, p.size.1);
        }
        for p in &self.places {
            out += &format!(
                "place {} {} {} {} {} {}\n",
                p.id.0, p.page, p.origin.0, p.origin.1, p.size.0, p.size.1
            );
        }
        for (id, mask) in &self.masks {
            out += &format!(
                "mask {} {} {} {}\n",
                id.0,
                mask.size.0,
                mask.size.1,
                hex(&mask.alpha)
            );
        }
        let rows = |rows: &[u16]| -> String { rows.iter().map(|r| format!("{r:04x}")).collect() };
        for (id, edges) in &self.edges {
            out += &format!(
                "edges {} {} {} {}\n",
                id.0,
                edges.size.0,
                rows(&edges.top),
                rows(&edges.bottom)
            );
        }
        for (id, name) in &self.names {
            out += &format!("name {} {name}
", id.0);
        }
        out
    }

    /// Reads [`AtlasLayout::to_text`]'s text. Errors name the line.
    pub fn parse(text: &str) -> Result<AtlasLayout, String> {
        let mut layout = AtlasLayout {
            name: String::new(),
            mip_levels: 0,
            raw: false,
            pages: Vec::new(),
            places: Vec::new(),
            masks: Vec::new(),
            edges: Vec::new(),
            names: Vec::new(),
        };
        for (i, line) in text.lines().enumerate() {
            let at = |e: String| format!("line {}: {e}", i + 1);
            let words: Vec<&str> = line.split_whitespace().collect();
            let number = |k: usize| -> Result<u32, String> {
                let word = words.get(k).copied().unwrap_or("");
                word.parse()
                    .map_err(|_| at(format!("`{word}` isn't a whole number")))
            };
            match (i, words.as_slice()) {
                (0, ["atlas", name]) => layout.name = name.to_string(),
                (0, _) => return Err(at("the layout starts with `atlas <name>`".into())),
                (_, []) => {}
                (_, ["mip_levels", _]) => layout.mip_levels = number(1)?,
                (_, ["raw"]) => layout.raw = true,
                (_, ["page", _, _, _]) | (_, ["page", _, _, _, "maps"]) => {
                    let index = number(1)? as usize;
                    if index != layout.pages.len() {
                        return Err(at(format!("page {index} comes out of order")));
                    }
                    layout.pages.push(PackedPage {
                        size: (number(2)?, number(3)?),
                        maps: words.len() == 5,
                    });
                }
                (_, ["place", _, _, _, _, _, _]) => {
                    let page = number(2)? as usize;
                    if page >= layout.pages.len() {
                        return Err(at(format!("page {page} isn't listed")));
                    }
                    layout.places.push(Placement {
                        id: TextureId(number(1)?),
                        page,
                        origin: (number(3)?, number(4)?),
                        size: (number(5)?, number(6)?),
                        normal: false,
                        height: false,
                    });
                }
                (_, ["name", _, name]) => {
                    layout.names.push((TextureId(number(1)?), name.to_string()));
                }
                (_, ["mask", _, _, _, alpha]) => {
                    let id = TextureId(number(1)?);
                    let size = (number(2)?, number(3)?);
                    let want = (size.0 * size.1) as usize;
                    let alpha = unhex(alpha).filter(|a| a.len() == want).ok_or_else(|| {
                        at(format!("a {}x{} mask needs {want} bytes", size.0, size.1))
                    })?;
                    let place =
                        layout.places.iter().find(|p| p.id == id).ok_or_else(|| {
                            at(format!("{id:?} has no place line before its mask"))
                        })?;
                    let mask = Mask {
                        size,
                        texture_size: place.size,
                        alpha,
                    };
                    layout.masks.push((id, mask));
                }
                (_, ["edges", _, _, top, bottom]) => {
                    let id = TextureId(number(1)?);
                    let width = number(2)?;
                    let place =
                        layout.places.iter().find(|p| p.id == id).ok_or_else(|| {
                            at(format!("{id:?} has no place line before its edges"))
                        })?;
                    let rows = |text: &str| -> Option<Vec<u16>> {
                        let bytes = unhex(text).filter(|b| b.len() == width as usize * 2)?;
                        let (pairs, _) = bytes.as_chunks::<2>();
                        Some(pairs.iter().map(|&b| u16::from_be_bytes(b)).collect())
                    };
                    let (Some(top), Some(bottom)) = (rows(top), rows(bottom)) else {
                        let digits = width * 4;
                        return Err(at(format!(
                            "edges {width} columns wide need {digits} hex digits a row"
                        )));
                    };
                    if width != place.size.0 {
                        let plural = if width == 1 { "column" } else { "columns" };
                        return Err(at(format!(
                            "edges {width} {plural} wide don't fit {id:?}'s {} columns",
                            place.size.0
                        )));
                    }
                    let edges = Edges {
                        size: place.size,
                        top,
                        bottom,
                    };
                    layout.edges.push((id, edges));
                }
                _ => return Err(at(format!("unknown line `{line}`"))),
            }
        }
        Ok(layout)
    }
}
