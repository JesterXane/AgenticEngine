//! Atlas packing (`DECISIONS.md`, "Sprites and atlases"): the game collects a set of images
//! into an [`AtlasBuilder`] and builds it once.
//!
//! Each image sits in a cell aligned to 2^mip-levels texels, with a border of that width on
//! every side, so no mip level mixes neighbouring images. The whole cell around the image is
//! its edge texels extruded outwards. Cells go on shelves, tallest first, and a full page
//! starts the next; each page shrinks to the smallest aligned size that holds its cells.
//!
//! Images added with six-way light maps ([`AtlasBuilder::add_lit`], `DECISIONS.md`, "Six-way
//! painted light maps") give their page two map pages laid out like it: linear RGBA8 in
//! Unity's six-way layout (A: right, top, back; B: left, bottom, front, emissive mask), with
//! A's alpha set to 1 where art has maps and 0 elsewhere.
//!
//! Images added with normal maps ([`AtlasBuilder::add_normal`], `DECISIONS.md`, "3b-GI M7, normal
//! art") use the same two pages: A: right, top, height; B: left, bottom, front, no emissive mask.
//! A normal faces the viewer, so "back" is free for the height, and the placement says which kind
//! an image is.

use crate::image::{Image, premultiply};
use crate::scene::{Rect, TextureId};

/// The usual atlas page, and the largest on the web. Natively, one image bigger than this gets a page
/// its size, up to the device's limit (`DECISIONS.md`, "Web-era caps come off native").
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
    /// Whether its maps hold a normal and height, not six-way light.
    pub normal: bool,
    /// Whether it was given a height map.
    pub height: bool,
}

/// The page sizes and every image's placement, in the order the images were added.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub pages: Vec<(u32, u32)>,
    pub places: Vec<Placement>,
}

/// A page's full-size level: premultiplied sRGB RGBA8, top row first; and when any of its
/// art has light maps, its two map pages (linear RGBA8, not premultiplied).
#[derive(Clone, Debug, PartialEq)]
pub struct PageImage {
    pub size: (u32, u32),
    pub rgba: Vec<u8>,
    pub maps: Option<[Vec<u8>; 2]>,
}

/// Six-way light maps in Unity's layout.
pub struct LightMaps;

impl LightMaps {
    /// Packs six greyscale images (their red channel), `[right, top, back, left, bottom,
    /// front]`, and an optional emissive mask (its red channel) into the two maps: A holds
    /// right, top and back (alpha 1), B left, bottom and front, with the mask in alpha (0
    /// without one). Every image must be the same size.
    pub fn pack(six: [&Image; 6], emissive: Option<&Image>) -> Result<[Image; 2], String> {
        let size = six[0].size();
        if let Some(bad) = six
            .iter()
            .copied()
            .chain(emissive)
            .find(|i| i.size() != size)
        {
            return Err(format!(
                "light maps must all be the same size: {:?} and {:?}",
                size,
                bad.size()
            ));
        }
        let texels = (size.0 * size.1) as usize;
        let red = |image: &Image, i: usize| image.rgba()[i * 4];
        let mut a = Vec::with_capacity(texels * 4);
        let mut b = Vec::with_capacity(texels * 4);
        for i in 0..texels {
            a.extend([red(six[0], i), red(six[1], i), red(six[2], i), 255]);
            let mask = emissive.map_or(0, |e| red(e, i));
            b.extend([red(six[3], i), red(six[4], i), red(six[5], i), mask]);
        }
        Ok([Image::new(size, a)?, Image::new(size, b)?])
    }

    /// Packs a normal map and an optional height map (its red channel) into the two map pages. The
    /// normal map is the usual encoding, each of x, y and z as 0.5 + v / 2, with y up; a normal
    /// pointing away from the viewer is treated as facing sideways.
    pub fn pack_normal(normal: &Image, height: Option<&Image>) -> Result<[Image; 2], String> {
        let size = normal.size();
        if let Some(bad) = height.filter(|h| h.size() != size) {
            return Err(format!(
                "a normal map and its height map must be the same size: {:?} and {:?}",
                size,
                bad.size()
            ));
        }
        let texels = (size.0 * size.1) as usize;
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let mut a = Vec::with_capacity(texels * 4);
        let mut b = Vec::with_capacity(texels * 4);
        for i in 0..texels {
            let [x, y, z] = decode_normal(&normal.rgba()[i * 4..i * 4 + 3]);
            let rise = height.map_or(0, |h| h.rgba()[i * 4]);
            a.extend([byte(x), byte(y), rise, 255]);
            b.extend([byte(-x), byte(-y), byte(z), 0]);
        }
        Ok([Image::new(size, a)?, Image::new(size, b)?])
    }
}

/// A texel of a normal map as a unit normal, its z at least 0; facing the viewer where it's zero.
fn decode_normal(texel: &[u8]) -> [f32; 3] {
    let v = |i: usize| texel[i] as f32 / 255.0 * 2.0 - 1.0;
    let n = [v(0), v(1), v(2).max(0.0)];
    let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if length < 1e-4 {
        [0.0, 0.0, 1.0]
    } else {
        n.map(|c| c / length)
    }
}

/// Names `source` (in texels of `image`, the atlas image `texture`) when it has no gutter
/// (`DECISIONS.md`, 2026-11-12, "Track G, M2's demo: bleed between packed pieces"): smooth
/// (linear) sampling at its edge reads the texels just outside it, and where those lie inside the
/// image and differ from its own edge texels beside them, the drawn piece picks up a line of its
/// neighbour. Edges on the image's border need none, since the atlas extrudes those. Texels are
/// compared premultiplied, as they are sampled, so fully transparent texels all match; a corner's
/// diagonal texel counts with the left or right side. A source is checked on the texels it
/// covers; an empty or non-finite one draws nothing to bleed. One texel of gutter is enough at
/// full size; this doesn't check mip levels. The text is for agents and tools.
pub fn gutter_lint(texture: TextureId, image: &Image, source: Rect) -> Option<String> {
    let Rect {
        x,
        y,
        width,
        height,
    } = source;
    if ![x, y, width, height].iter().all(|v| v.is_finite()) || width <= 0.0 || height <= 0.0 {
        return None;
    }
    let (w, h) = image.size();
    let span = |from: f64, to: f64, max: u32| {
        let clamp = |v: f64| v.clamp(0.0, max as f64) as i64;
        (clamp(from.floor()), clamp(to.ceil()))
    };
    let (x0, x1) = span(x, x + width, w);
    let (y0, y1) = span(y, y + height, h);
    if x0 >= x1 || y0 >= y1 {
        return None;
    }
    let rgba = image.rgba();
    let texel = |tx: i64, ty: i64| {
        let at = ((ty * w as i64 + tx) * 4) as usize;
        premultiply([rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]])
    };
    // Left, right, top, bottom.
    let mut sides = [false; 4];
    for ty in (y0 - 1).max(0)..(y1 + 1).min(h as i64) {
        for tx in (x0 - 1).max(0)..(x1 + 1).min(w as i64) {
            let inside = (x0..x1).contains(&tx) && (y0..y1).contains(&ty);
            if inside || texel(tx, ty) == texel(tx.clamp(x0, x1 - 1), ty.clamp(y0, y1 - 1)) {
                continue;
            }
            let side = if tx < x0 {
                0
            } else if tx >= x1 {
                1
            } else if ty < y0 {
                2
            } else {
                3
            };
            sides[side] = true;
        }
    }
    let names: Vec<&str> = ["left", "right", "top", "bottom"]
        .into_iter()
        .zip(sides)
        .filter_map(|(name, open)| open.then_some(name))
        .collect();
    if names.is_empty() {
        return None;
    }
    Some(format!(
        "{texture:?}: source ({x}, {y}, {width}x{height}) has no gutter on its {}: smooth \
         sampling at its edge reads its neighbour's texels in the image; give it a border of its \
         own edge texels",
        names.join(", ")
    ))
}

/// How an atlas's pages are sampled (`DECISIONS.md`, "3b-C step 1"): `Linear` for painted art,
/// `Nearest` for pixel art, whose texels then stay whole blocks at an integer scale.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sampling {
    #[default]
    Linear,
    Nearest,
}

#[derive(Clone, Debug)]
pub struct AtlasBuilder {
    mip_levels: u32,
    sampling: Sampling,
    page_limit: u32,
    /// Whether the game chose the limit, which then holds even against a bigger image.
    page_limit_set: bool,
    images: Vec<(TextureId, Image, Option<[Image; 2]>)>,
    /// The images added with normal maps, and those with height maps too.
    normals: Vec<TextureId>,
    heights: Vec<TextureId>,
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
            sampling: Sampling::Linear,
            page_limit_set: false,
            images: Vec::new(),
            normals: Vec::new(),
            heights: Vec::new(),
        };
        builder.set_page_limit(MAX_PAGE);
        builder.page_limit_set = false;
        builder
    }

    /// Whether an image with `id` has been added (track P step 3: a named id may not clash with
    /// a numbered one).
    pub fn has(&self, id: TextureId) -> bool {
        self.images.iter().any(|(i, _, _)| *i == id)
    }

    pub fn add(&mut self, id: TextureId, image: Image) {
        self.images.push((id, image, None));
    }

    /// Adds an image with its six-way light maps `[a, b]` ([`LightMaps`]), each its size.
    pub fn add_lit(&mut self, id: TextureId, image: Image, maps: [Image; 2]) {
        self.images.push((id, image, Some(maps)));
    }

    /// Adds an image with its normal map and optional height map, each its size. Lights it by the
    /// normal: Lambert under GI's direction, the half-axis rule under 3b's point lights.
    pub fn add_normal(
        &mut self,
        id: TextureId,
        image: Image,
        normal_map: Image,
        height_map: Option<Image>,
    ) -> Result<(), String> {
        let maps = LightMaps::pack_normal(&normal_map, height_map.as_ref())?;
        self.images.push((id, image, Some(maps)));
        self.normals.push(id);
        if height_map.is_some() {
            self.heights.push(id);
        }
        Ok(())
    }

    /// Each added image by its id.
    pub(crate) fn images(&self) -> impl Iterator<Item = (TextureId, &Image)> {
        self.images.iter().map(|(id, image, _)| (*id, image))
    }

    /// How the atlas's pages will be sampled: [`Sampling::Linear`] unless set.
    pub fn set_sampling(&mut self, sampling: Sampling) {
        self.sampling = sampling;
    }

    pub fn sampling(&self) -> Sampling {
        self.sampling
    }

    /// Warnings, for agents and tools, about sub-rectangles of this atlas's images that have no
    /// gutter ([`gutter_lint`]), each `(texture, source)` once. None when the atlas samples
    /// [`Sampling::Nearest`], which reads no neighbour; sources of images not in this atlas are
    /// left to the atlas that holds them. Nothing is drawn or packed differently.
    pub fn gutter_lints(
        &self,
        sources: impl IntoIterator<Item = (TextureId, Rect)>,
    ) -> Vec<String> {
        let mut lints = Vec::new();
        if self.sampling == Sampling::Nearest {
            return lints;
        }
        let mut seen: Vec<(TextureId, Rect)> = Vec::new();
        for (id, source) in sources {
            if seen.contains(&(id, source)) {
                continue;
            }
            seen.push((id, source));
            if let Some((_, image)) = self.images().find(|(i, _)| *i == id)
                && let Some(lint) = gutter_lint(id, image, source)
            {
                lints.push(lint);
            }
        }
        lints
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

    /// Caps pages at `limit`, rounded down to the alignment. A device can still cap them lower.
    pub fn set_page_limit(&mut self, limit: u32) {
        let pad = self.padding();
        self.page_limit = limit / pad * pad;
        self.page_limit_set = true;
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
        let items: Vec<(TextureId, (u32, u32))> = self
            .images
            .iter()
            .map(|(id, image, _)| (*id, image.size()))
            .collect();
        self.place(&items, cap, |i| {
            let (id, image, maps) = &self.images[i];
            match maps {
                Some(maps) if maps.iter().any(|m| m.size() != image.size()) => Err(format!(
                    "{id:?}'s light maps must be its size, {:?}",
                    image.size()
                )),
                _ => Ok(()),
            }
        })
    }

    /// The layout images of `sizes` would get with this builder's mip levels and page limit,
    /// without their pixels (the images added are ignored): what the byte report's frame budget
    /// (3c-A gate, checklist trait 18) lays out.
    pub fn layout_sizes(&self, sizes: &[(TextureId, (u32, u32))]) -> Result<Layout, String> {
        self.place(sizes, MAX_PAGE, |_| Ok(()))
    }

    /// Shelf-packs `items` (each id with its image's size) into pages, `check` vetting item `i`
    /// after the duplicate check.
    fn place(
        &self,
        items: &[(TextureId, (u32, u32))],
        cap: u32,
        check: impl Fn(usize) -> Result<(), String>,
    ) -> Result<Layout, String> {
        let pad = self.padding();
        // Pages stay the usual size unless the game set another, but an image bigger than that gets
        // a page its own size, if the device takes it.
        let largest = items
            .iter()
            .map(|(_, size)| {
                let (w, h) = self.cell(*size);
                w.max(h)
            })
            .max()
            .unwrap_or(0);
        let wanted = if self.page_limit_set {
            self.page_limit
        } else {
            self.page_limit.max(largest)
        };
        let limit = wanted.min(cap / pad * pad);
        if pad > limit / 3 {
            return Err(format!(
                "{} mip levels need {pad}-texel borders, too wide for {limit}-texel pages",
                self.mip_levels
            ));
        }
        for (i, (id, _)) in items.iter().enumerate() {
            if items[..i].iter().any(|(other, _)| other == id) {
                return Err(format!("{id:?} is in the atlas twice"));
            }
            check(i)?;
        }
        let mut order: Vec<usize> = (0..items.len()).collect();
        for &i in &order {
            let (id, size) = &items[i];
            let (w, h) = self.cell(*size);
            if w > limit || h > limit {
                let (iw, ih) = *size;
                return Err(format!(
                    "{id:?} ({iw}x{ih}) with its borders is bigger than a {limit}-texel page"
                ));
            }
        }
        order.sort_by_key(|&i| {
            let (w, h) = self.cell(items[i].1);
            (std::cmp::Reverse(h), std::cmp::Reverse(w), i)
        });

        let mut pages: Vec<(u32, u32)> = Vec::new();
        let mut origins = vec![(0, (0, 0)); items.len()];
        // The shelf being filled: its top, its height, and the next free x.
        let (mut top, mut shelf, mut x) = (0, 0, 0);
        for i in order {
            let (w, h) = self.cell(items[i].1);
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
        let places = items
            .iter()
            .zip(origins)
            .map(|((id, size), (page, origin))| Placement {
                id: *id,
                page,
                origin,
                size: *size,
                normal: self.normals.contains(id),
                height: self.heights.contains(id),
            })
            .collect();
        Ok(Layout { pages, places })
    }

    /// Draws each page's full-size level from `layout` (made by [`AtlasBuilder::layout`]),
    /// with its map pages where any of its art has light maps.
    pub fn pages(&self, layout: &Layout) -> Vec<PageImage> {
        let blank = |size: (u32, u32)| vec![0; size.0 as usize * size.1 as usize * 4];
        let mut pages: Vec<PageImage> = layout
            .pages
            .iter()
            .map(|&size| PageImage {
                size,
                rgba: blank(size),
                maps: None,
            })
            .collect();
        for ((_, _, maps), place) in self.images.iter().zip(&layout.places) {
            let page = &mut pages[place.page];
            if maps.is_some() && page.maps.is_none() {
                page.maps = Some([blank(page.size), blank(page.size)]);
            }
        }
        for ((_, image, maps), place) in self.images.iter().zip(&layout.places) {
            let page = &mut pages[place.page];
            let width = page.size.0;
            self.extrude(image, place, width, &mut page.rgba, premultiply);
            if let (Some([a, b]), Some([page_a, page_b])) = (maps, page.maps.as_mut()) {
                self.extrude(a, place, width, page_a, |[r, g, b, _]| [r, g, b, 255]);
                self.extrude(b, place, width, page_b, |px| px);
            }
        }
        pages
    }

    /// Copies `image` into its cell of a page `width` texels wide, its edge texels extruded
    /// through the border, each texel through `texel`.
    fn extrude(
        &self,
        image: &Image,
        place: &Placement,
        width: u32,
        page: &mut [u8],
        texel: impl Fn([u8; 4]) -> [u8; 4],
    ) {
        let pad = self.padding();
        let (iw, ih) = image.size();
        let (cw, ch) = self.cell(image.size());
        let (cx, cy) = (place.origin.0 - pad, place.origin.1 - pad);
        let src = image.rgba();
        for y in 0..ch {
            let iy = (y.max(pad) - pad).min(ih - 1);
            for x in 0..cw {
                let ix = (x.max(pad) - pad).min(iw - 1);
                let s = ((iy * iw + ix) * 4) as usize;
                let d = (((cy + y) * width + cx + x) * 4) as usize;
                let px = [src[s], src[s + 1], src[s + 2], src[s + 3]];
                page[d..d + 4].copy_from_slice(&texel(px));
            }
        }
    }
}
