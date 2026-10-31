//! Runtime glyph helpers (`DECISIONS.md`, "Text, part b"): turning coverage masks into signed
//! distance fields, so runtime glyphs draw with the MSDF shader; size buckets; and the shelf
//! packer for runtime glyph pages. Plain logic, built with or without `runtime-text`.

/// Squared distance stand-in for "no such pixel": far beyond any glyph.
const FAR: f64 = 1e20;

/// The exact 1D squared Euclidean distance transform of `f` (Felzenszwalb and Huttenlocher,
/// "Distance Transforms of Sampled Functions", 2012): each output is min over p of
/// (q - p)² + f[p].
fn transform_1d(f: &[f64], out: &mut [f64]) {
    let n = f.len();
    let mut v = vec![0usize; n];
    let mut z = vec![0f64; n + 1];
    let mut k = 0;
    z[0] = f64::NEG_INFINITY;
    z[1] = f64::INFINITY;
    let intersection = |q: usize, p: usize| {
        let (q, p) = (q as f64, p as f64);
        ((f[q as usize] + q * q) - (f[p as usize] + p * p)) / (2.0 * q - 2.0 * p)
    };
    for q in 1..n {
        let mut s = intersection(q, v[k]);
        while s <= z[k] {
            k -= 1;
            s = intersection(q, v[k]);
        }
        k += 1;
        v[k] = q;
        z[k] = s;
        z[k + 1] = f64::INFINITY;
    }
    k = 0;
    for (q, slot) in out.iter_mut().enumerate() {
        while z[k + 1] < q as f64 {
            k += 1;
        }
        let d = q as f64 - v[k] as f64;
        *slot = d * d + f[v[k]];
    }
}

/// Squared distances from every pixel to the nearest pixel where `seed` is true.
fn squared_distances(seed: &[bool], (w, h): (usize, usize)) -> Vec<f64> {
    let mut grid: Vec<f64> = seed.iter().map(|&s| if s { 0.0 } else { FAR }).collect();
    let mut line = vec![0.0; w.max(h)];
    let mut out = vec![0.0; w.max(h)];
    for x in 0..w {
        for y in 0..h {
            line[y] = grid[y * w + x];
        }
        transform_1d(&line[..h], &mut out[..h]);
        for y in 0..h {
            grid[y * w + x] = out[y];
        }
    }
    for y in 0..h {
        line[..w].copy_from_slice(&grid[y * w..(y + 1) * w]);
        transform_1d(&line[..w], &mut out[..w]);
        grid[y * w..(y + 1) * w].copy_from_slice(&out[..w]);
    }
    grid
}

/// Signed distances in pixels from each pixel's center to the shape's edge, positive inside.
/// A pixel is inside when its coverage is at least 128; the edge lies halfway between an
/// inside and an outside pixel.
pub fn distance_field(coverage: &[u8], size: (u32, u32)) -> Vec<f32> {
    let dims = (size.0 as usize, size.1 as usize);
    let inside: Vec<bool> = coverage.iter().map(|&c| c >= 128).collect();
    let outside: Vec<bool> = inside.iter().map(|&i| !i).collect();
    let to_inside = squared_distances(&inside, dims);
    let to_outside = squared_distances(&outside, dims);
    inside
        .iter()
        .enumerate()
        .map(|(i, &is_in)| {
            if is_in {
                (to_outside[i].sqrt() - 0.5) as f32
            } else {
                -(to_inside[i].sqrt() - 0.5) as f32
            }
        })
        .collect()
}

/// Shrinks a field by `factor`: each texel is the mean of a `factor` × `factor` block,
/// converted to the bigger texels. Rows and columns past a whole block are dropped.
pub fn downsample(field: &[f32], size: (u32, u32), factor: u32) -> (Vec<f32>, (u32, u32)) {
    let (w, h) = (size.0 / factor, size.1 / factor);
    let mut out = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let mut sum = 0.0;
            for dy in 0..factor {
                for dx in 0..factor {
                    sum += field[((y * factor + dy) * size.0 + x * factor + dx) as usize];
                }
            }
            out.push(sum / (factor * factor) as f32 / factor as f32);
        }
    }
    (out, (w, h))
}

/// A signed distance as a texel byte, like the baked MSDF: 0.5 at the edge, saturating at
/// half the range either way.
pub fn encode_field(distance: f32, range: f32) -> u8 {
    ((distance / range + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8
}

/// The glyph size bucket for drawn pixels per em: the power of two at or above it, from 8 to
/// 256. None for zero, negative or non-finite sizes.
pub fn size_bucket(px_per_em: f64) -> Option<u32> {
    if !(px_per_em.is_finite() && px_per_em > 0.0) {
        return None;
    }
    let mut bucket = 8;
    while bucket < 256 && (bucket as f64) < px_per_em {
        bucket *= 2;
    }
    Some(bucket)
}

#[derive(Clone, Copy, Debug)]
struct Shelf {
    y: u32,
    height: u32,
    used: u32,
}

/// Packs rectangles into square pages, shelf by shelf: an item goes on the first shelf at
/// least as tall with room left, else on a new shelf below, else on a new page, up to a page
/// limit. Space is only reclaimed by [`ShelfPacker::reset`].
#[derive(Clone, Debug)]
pub struct ShelfPacker {
    page: u32,
    max_pages: usize,
    pages: Vec<Vec<Shelf>>,
}

impl ShelfPacker {
    pub fn new(page: u32, max_pages: usize) -> Self {
        ShelfPacker {
            page,
            max_pages,
            pages: Vec::new(),
        }
    }

    /// A page and the top-left corner for a `size` rectangle, or None when it can't fit.
    pub fn allocate(&mut self, (w, h): (u32, u32)) -> Option<(usize, (u32, u32))> {
        if w > self.page || h > self.page {
            return None;
        }
        for (index, shelves) in self.pages.iter_mut().enumerate() {
            if let Some(at) = Self::place(shelves, self.page, (w, h)) {
                return Some((index, at));
            }
        }
        if self.pages.len() < self.max_pages {
            let mut shelves = Vec::new();
            let at = Self::place(&mut shelves, self.page, (w, h))?;
            self.pages.push(shelves);
            return Some((self.pages.len() - 1, at));
        }
        None
    }

    fn place(shelves: &mut Vec<Shelf>, page: u32, (w, h): (u32, u32)) -> Option<(u32, u32)> {
        for shelf in shelves.iter_mut() {
            if h <= shelf.height && shelf.used + w <= page {
                let at = (shelf.used, shelf.y);
                shelf.used += w;
                return Some(at);
            }
        }
        let top = shelves.last().map_or(0, |s| s.y + s.height);
        if top + h > page {
            return None;
        }
        shelves.push(Shelf {
            y: top,
            height: h,
            used: w,
        });
        Some((0, top))
    }

    /// Pages with anything on them.
    pub fn pages(&self) -> usize {
        self.pages.len()
    }

    /// Empties every page.
    pub fn reset(&mut self) {
        self.pages.clear();
    }
}
