//! Atlas packing (`DECISIONS.md`, "Sprites and atlases"): the game collects a set of images
//! into an [`AtlasBuilder`] and builds it once.
//!
//! Each image sits in a cell aligned to 2^mip-levels texels, with a border of that width on
//! every side, so no mip level mixes neighbouring images. The whole cell around the image is
//! its edge texels extruded outwards. Cells go on shelves, tallest first, and a full page
//! starts the next; each page shrinks to the smallest aligned size that holds its cells.

use crate::image::{Image, premultiply};
use crate::scene::TextureId;

/// The largest atlas page, on every platform (`DECISIONS.md`, "Render foundation").
pub const MAX_PAGE: u32 = 4096;

/// Mip levels below the full size unless the game picks another count: down to 1/16.
pub const DEFAULT_MIP_LEVELS: u32 = 4;

/// Where an image went: its page, and its top-left texel and size on that page.
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub id: TextureId,
    pub page: usize,
    pub origin: (u32, u32),
    pub size: (u32, u32),
}

/// The page sizes and every image's placement, in the order the images were added.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub pages: Vec<(u32, u32)>,
    pub places: Vec<Placement>,
}

/// A page's full-size level: premultiplied sRGB RGBA8, top row first.
#[derive(Clone, Debug, PartialEq)]
pub struct PageImage {
    pub size: (u32, u32),
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct AtlasBuilder {
    mip_levels: u32,
    page_limit: u32,
    images: Vec<(TextureId, Image)>,
}

impl Default for AtlasBuilder {
    fn default() -> Self {
        AtlasBuilder::new(DEFAULT_MIP_LEVELS)
    }
}

impl AtlasBuilder {
    pub fn new(mip_levels: u32) -> Self {
        let mut builder = AtlasBuilder {
            mip_levels,
            page_limit: MAX_PAGE,
            images: Vec::new(),
        };
        builder.set_page_limit(MAX_PAGE);
        builder
    }

    pub fn add(&mut self, id: TextureId, image: Image) {
        self.images.push((id, image));
    }

    /// Mip levels below the full size.
    pub fn mip_levels(&self) -> u32 {
        self.mip_levels
    }

    /// The border width and cell alignment: 2^mip-levels texels.
    pub fn padding(&self) -> u32 {
        1u32.checked_shl(self.mip_levels).unwrap_or(u32::MAX)
    }

    pub fn page_limit(&self) -> u32 {
        self.page_limit
    }

    /// Caps pages at `limit` (at most [`MAX_PAGE`]), rounded down to the alignment.
    pub fn set_page_limit(&mut self, limit: u32) {
        let pad = self.padding();
        self.page_limit = limit.min(MAX_PAGE) / pad * pad;
    }

    fn cell(&self, size: (u32, u32)) -> (u32, u32) {
        let pad = self.padding();
        let round = |v: u32| (v + 2 * pad).div_ceil(pad) * pad;
        (round(size.0), round(size.1))
    }

    pub fn layout(&self) -> Result<Layout, String> {
        self.layout_within(MAX_PAGE)
    }

    /// [`AtlasBuilder::layout`] with pages also capped at `cap` (a device's limit).
    pub(crate) fn layout_within(&self, cap: u32) -> Result<Layout, String> {
        let pad = self.padding();
        let limit = self.page_limit.min(cap / pad * pad);
        if pad > limit / 3 {
            return Err(format!(
                "{} mip levels need {pad}-texel borders, too wide for {limit}-texel pages",
                self.mip_levels
            ));
        }
        for (i, (id, _)) in self.images.iter().enumerate() {
            if self.images[..i].iter().any(|(other, _)| other == id) {
                return Err(format!("{id:?} is in the atlas twice"));
            }
        }
        let mut order: Vec<usize> = (0..self.images.len()).collect();
        for &i in &order {
            let (id, image) = &self.images[i];
            let (w, h) = self.cell(image.size());
            if w > limit || h > limit {
                let (iw, ih) = image.size();
                return Err(format!(
                    "{id:?} ({iw}x{ih}) with its borders is bigger than a {limit}-texel page"
                ));
            }
        }
        order.sort_by_key(|&i| {
            let (w, h) = self.cell(self.images[i].1.size());
            (std::cmp::Reverse(h), std::cmp::Reverse(w), i)
        });

        let mut pages: Vec<(u32, u32)> = Vec::new();
        let mut origins = vec![(0, (0, 0)); self.images.len()];
        // The shelf being filled: its top, its height, and the next free x.
        let (mut top, mut shelf, mut x) = (0, 0, 0);
        for i in order {
            let (w, h) = self.cell(self.images[i].1.size());
            if pages.is_empty() {
                pages.push((0, 0));
            }
            if x + w > limit {
                (top, shelf, x) = (top + shelf, 0, 0);
            }
            if top + h > limit {
                pages.push((0, 0));
                (top, shelf, x) = (0, 0, 0);
            }
            let page = pages.len() - 1;
            origins[i] = (page, (x + pad, top + pad));
            shelf = shelf.max(h);
            let used = &mut pages[page];
            *used = (used.0.max(x + w), used.1.max(top + h));
            x += w;
        }
        let places = self
            .images
            .iter()
            .zip(origins)
            .map(|((id, image), (page, origin))| Placement {
                id: *id,
                page,
                origin,
                size: image.size(),
            })
            .collect();
        Ok(Layout { pages, places })
    }

    /// Draws each page's full-size level from `layout` (made by [`AtlasBuilder::layout`]).
    pub fn pages(&self, layout: &Layout) -> Vec<PageImage> {
        let mut pages: Vec<PageImage> = layout
            .pages
            .iter()
            .map(|&size| PageImage {
                size,
                rgba: vec![0; size.0 as usize * size.1 as usize * 4],
            })
            .collect();
        let pad = self.padding();
        for ((_, image), place) in self.images.iter().zip(&layout.places) {
            let page = &mut pages[place.page];
            let (iw, ih) = image.size();
            let (cw, ch) = self.cell(image.size());
            let (cx, cy) = (place.origin.0 - pad, place.origin.1 - pad);
            let src = image.rgba();
            for y in 0..ch {
                let iy = (y.max(pad) - pad).min(ih - 1);
                for x in 0..cw {
                    let ix = (x.max(pad) - pad).min(iw - 1);
                    let s = ((iy * iw + ix) * 4) as usize;
                    let d = (((cy + y) * page.size.0 + cx + x) * 4) as usize;
                    let px = [src[s], src[s + 1], src[s + 2], src[s + 3]];
                    page.rgba[d..d + 4].copy_from_slice(&premultiply(px));
                }
            }
        }
        pages
    }
}
