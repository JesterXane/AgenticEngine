//! `cargo xtask asset-parts <art> <rig id>`: cuts a kept master into its rig's parts
//! (`docs/design/bar-test.md`, "The part cutter"; `DECISIONS.md`, 2026-11-13, "The part cutter
//! fits M15 as derived masters").
//!
//! The rig file `rigs/<id>.rig.toml` names the master (its path in the art folder and SHA-256),
//! the class the parts go under, and the parts front to back:
//!
//! ```toml
//! format = 1
//! id = "wanderer"
//! master = "masters/character/bt-wanderer-2.png"
//! master_sha256 = "..."
//! class = "character"
//!
//! [[part]]
//! id = "lantern"
//! parent = "near-hand"
//! pivot = [440, 585]
//! outline = [[398, 580], [495, 580], [492, 760], [398, 760]]
//! exclude = [[423, 592], [465, 592], [465, 615], [423, 615]]   # optional: a gap in it
//! extend = []          # optional: area it covers when it moves that the picture never showed
//! ```
//!
//! A part's pixels are those inside its outline that the master shows opaque and no part in
//! front of it took. Its hidden region is the rest of its outline the master shows opaque (a
//! part in front covers it) plus its extension, less its own pixels. Each part is written as a
//! derived master `masters/<class>/<rig>-<part>-<n>.png`: its pixels opaque on a flat grey
//! ground (alpha 254), its hidden region transparent (what an inpainting workflow paints), traced by a `cut`
//! event in `<rig>-<part>.prov.toml`. Its silhouette (its pixels and its hidden region) is written
//! to `rigs/<rig>-<part>.mask.png`, the shape the part is cut back to at load.

use engine_agent::doc::{self, Item, Table};
use engine_core::sha256::hex_digest;
use engine_render::image::Image;
use std::path::Path;

/// The flat ground behind a part's pixels.
const GROUND: [u8; 3] = [128, 128, 128];
/// The ground's alpha: opaque to the eye and to the sampler, but one step short of 255, so an
/// inpainting workflow can tell the ground (its mask about 0.004) from the hidden region (mask 1)
/// and give the fill a transparent ground, cut to the part's silhouette.
const GROUND_ALPHA: u8 = 254;
/// A master pixel counts as opaque at this alpha or above.
const OPAQUE: u8 = 128;

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub id: String,
    pub parent: Option<String>,
    pub pivot: (f64, f64),
    pub outline: Vec<(f64, f64)>,
    /// Inside the outline but not the part's (a gap in it, such as a handle's loop): those
    /// pixels stay with the parts behind.
    pub exclude: Vec<(f64, f64)>,
    pub extend: Vec<(f64, f64)>,
    /// The width, in master pixels, of the soft alpha ramp along the part's inner seams
    /// (`DECISIONS.md`, 2026-11-16, "Track G, M15: a per-part feather in a rig file"); none for a
    /// hard cut.
    pub feather: Option<f64>,
}

/// The widest feather a part may name, in master pixels.
pub const MAX_FEATHER: f64 = 256.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Rig {
    pub id: String,
    pub master: String,
    pub master_sha256: String,
    pub class: String,
    /// Front to back.
    pub parts: Vec<Part>,
    /// The rig file's content hash, 16 hex digits.
    pub hash: String,
}

fn points(entry: &doc::Entry, what: &str) -> Result<Vec<(f64, f64)>, String> {
    let Item::Array(array) = &entry.item else {
        return Err(format!("line {}: `{what}` is a list of [x, y]", entry.line));
    };
    array
        .items
        .iter()
        .map(|p| point(p, what))
        .collect::<Result<Vec<_>, _>>()
}

fn point(entry: &doc::Entry, what: &str) -> Result<(f64, f64), String> {
    let number = |e: &doc::Entry| match e.item {
        Item::Int(i) => Ok(i as f64),
        Item::Float(f) => Ok(f),
        _ => Err(format!("line {}: `{what}` holds numbers", e.line)),
    };
    match &entry.item {
        Item::Array(a) if a.items.len() == 2 => Ok((number(&a.items[0])?, number(&a.items[1])?)),
        _ => Err(format!("line {}: `{what}` points are [x, y]", entry.line)),
    }
}

fn text(table: &Table, key: &str) -> Result<String, String> {
    match table.get(key).map(|e| &e.item) {
        Some(Item::Str(s)) => Ok(s.clone()),
        _ => Err(format!("the rig needs `{key}`, a string")),
    }
}

impl Rig {
    pub fn parse(source: &str) -> Result<Rig, String> {
        let root = doc::parse(source).map_err(|e| e.to_string())?;
        let mut parts = Vec::new();
        if let Some(entry) = root.get("part") {
            let Item::Array(array) = &entry.item else {
                return Err("`part` is a list of [[part]] tables".into());
            };
            for e in &array.items {
                let Item::Table(t) = &e.item else {
                    return Err(format!("line {}: a part is a table", e.line));
                };
                let outline = points(t.get("outline").ok_or("a part needs `outline`")?, "outline")?;
                if outline.len() < 3 {
                    return Err(format!("line {}: an outline needs three points", e.line));
                }
                parts.push(Part {
                    id: text(t, "id")?,
                    parent: text(t, "parent").ok(),
                    pivot: point(t.get("pivot").ok_or("a part needs `pivot`")?, "pivot")?,
                    outline,
                    exclude: match t.get("exclude") {
                        Some(e) => points(e, "exclude")?,
                        None => Vec::new(),
                    },
                    extend: match t.get("extend") {
                        Some(e) => points(e, "extend")?,
                        None => Vec::new(),
                    },
                    feather: match t.get("feather") {
                        None => None,
                        Some(f) => {
                            let width = match f.item {
                                Item::Int(i) => Some(i as f64),
                                Item::Float(x) => Some(x),
                                _ => None,
                            };
                            match width {
                                Some(w) if w > 0.0 && w <= MAX_FEATHER => Some(w),
                                _ => {
                                    return Err(format!(
                                        "line {}: `feather` is a width in master pixels, above 0 and at most {MAX_FEATHER}",
                                        f.line
                                    ));
                                }
                            }
                        }
                    },
                });
            }
        }
        if parts.is_empty() {
            return Err("the rig has no parts".into());
        }
        Ok(Rig {
            id: text(&root, "id")?,
            master: text(&root, "master")?,
            master_sha256: text(&root, "master_sha256")?,
            class: text(&root, "class")?,
            parts,
            hash: format!("{:016x}", doc::content_hash(&root)),
        })
    }
}

/// Whether the point is inside the polygon (even-odd).
pub fn inside(polygon: &[(f64, f64)], x: f64, y: f64) -> bool {
    if polygon.len() < 3 {
        return false;
    }
    let mut hit = false;
    let mut j = polygon.len() - 1;
    for i in 0..polygon.len() {
        let (xi, yi) = polygon[i];
        let (xj, yj) = polygon[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            hit = !hit;
        }
        j = i;
    }
    hit
}

/// Whether a part's outline holds the point, outside its exclusion.
fn holds(part: &Part, x: f64, y: f64) -> bool {
    inside(&part.outline, x, y) && !inside(&part.exclude, x, y)
}

/// Own pixels this close (each way) to a pixel of a part in front become hidden too: the soft edge
/// of the part in front, which its outline leaves to the part behind, gets painted over.
const FRINGE: i64 = 2;
/// Ground left around a part's pixels when it is cropped.
const MARGIN: u32 = 16;
/// A cropped part is scaled up, by a whole number, to about this size, so the model paints it
/// at a size where it reads.
const TARGET: u32 = 1024;
/// The most a part is scaled up.
const MAX_SCALE: u32 = 8;

/// One cut part: the derived master's pixels (cropped and scaled up) and the silhouette mask (the
/// master's size).
pub struct Cut {
    pub rgba: Vec<u8>,
    /// The derived master's size: the crop times `scale`, padded with ground to a multiple of 16.
    pub size: (u32, u32),
    /// The crop in the master's pixels: x, y, width, height.
    pub crop: (u32, u32, u32, u32),
    /// Each master pixel is `scale` by `scale` pixels in the derived master; scaling it back down
    /// by the same factor gives the part's own pixels exactly.
    pub scale: u32,
    pub mask: Vec<u8>,
    /// The feather at each master pixel, 0 to 255: 255 where there is none, ramping down to 0 at
    /// an inner seam where the part names a feather. Kept apart from `mask`, whose alpha a loader
    /// still un-mixes edge colour by; written into the mask's grey channels.
    pub feather: Vec<u8>,
    /// Pixels of its own, and pixels hidden, in the master's pixels.
    pub own: usize,
    pub hidden: usize,
}

/// The squared distance from each place to the nearest place where `f` is 0, along one line, with
/// `f` the squared distance so far (a large number where unknown): the lower envelope of
/// parabolas of Felzenszwalb and Huttenlocher, "Distance Transforms of Sampled Functions"
/// (Theory of Computing 8, 2012), section 3. Exact, in linear time.
fn distance_1d(f: &[f64]) -> Vec<f64> {
    let n = f.len();
    let mut d = vec![0.0; n];
    if n == 0 {
        return d;
    }
    let mut v = vec![0usize; n];
    let mut z = vec![0.0f64; n + 1];
    let mut k = 0;
    z[0] = f64::NEG_INFINITY;
    z[1] = f64::INFINITY;
    for q in 1..n {
        loop {
            let p = v[k];
            let s = ((f[q] + (q * q) as f64) - (f[p] + (p * p) as f64)) / (2.0 * (q - p) as f64);
            if s <= z[k] && k > 0 {
                k -= 1;
            } else if s <= z[k] {
                // k is 0: the first parabola is replaced.
                v[0] = q;
                z[0] = f64::NEG_INFINITY;
                z[1] = f64::INFINITY;
                break;
            } else {
                k += 1;
                v[k] = q;
                z[k] = s;
                z[k + 1] = f64::INFINITY;
                break;
            }
        }
    }
    k = 0;
    for (q, out) in d.iter_mut().enumerate() {
        while z[k + 1] < q as f64 {
            k += 1;
        }
        let p = v[k];
        let dq = q as f64 - p as f64;
        *out = dq * dq + f[p];
    }
    d
}

/// The straight-line distance from each pixel's centre to the centre of the nearest `seed`
/// pixel; very large where there is none.
fn distance(seed: &[bool], (w, h): (u32, u32)) -> Vec<f64> {
    const FAR: f64 = 1e20;
    let (w, h) = (w as usize, h as usize);
    let mut grid: Vec<f64> = seed.iter().map(|&s| if s { 0.0 } else { FAR }).collect();
    let mut column = vec![0.0; h];
    for x in 0..w {
        for y in 0..h {
            column[y] = grid[y * w + x];
        }
        for (y, d) in distance_1d(&column).into_iter().enumerate() {
            grid[y * w + x] = d;
        }
    }
    for y in 0..h {
        let row = distance_1d(&grid[y * w..(y + 1) * w]);
        grid[y * w..(y + 1) * w].copy_from_slice(&row);
    }
    grid.into_iter().map(f64::sqrt).collect()
}

/// Part `k`'s feather (`DECISIONS.md`, 2026-11-16, "Track G, M15's feather: the details" and
/// "only seams over a part behind"): over its mask (`mask` above 0), the alpha eases with
/// smoothstep from 0 at a seam to full `width` pixels in, by straight-line distance. A seam is the
/// boundary with a pixel just outside the mask (left, right, above or below) that a part behind
/// owns (`owner` above `k`). The boundary with a part in front, with a clear pixel, with opaque
/// paint no part holds, or with the picture's edge stays hard. The seam lies between pixels, half
/// a pixel from each side's centre.
fn feather_of(mask: &[u8], owner: &[usize], k: usize, (w, h): (u32, u32), width: f64) -> Vec<u8> {
    let mut seam = vec![false; mask.len()];
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            if mask[i] > 0 || owner[i] <= k || owner[i] == usize::MAX {
                continue;
            }
            let near = [
                (x > 0).then(|| i - 1),
                (x + 1 < w).then(|| i + 1),
                (y > 0).then(|| i - w as usize),
                (y + 1 < h).then(|| i + w as usize),
            ];
            seam[i] = near.into_iter().flatten().any(|n| mask[n] > 0);
        }
    }
    let far = distance(&seam, (w, h));
    mask.iter()
        .zip(far)
        .map(|(&m, d)| {
            if m == 0 {
                return 255;
            }
            let t = ((d - 0.5) / width).clamp(0.0, 1.0);
            (255.0 * t * t * (3.0 - 2.0 * t)).round() as u8
        })
        .collect()
}

/// A part's mask as written to `rigs/<rig>-<part>.mask.png`: its feather in the grey channels
/// (white where there is none) and its silhouette in the alpha.
pub fn mask_rgba(cut: &Cut) -> Vec<u8> {
    cut.mask
        .iter()
        .zip(&cut.feather)
        .flat_map(|(&a, &f)| [f, f, f, a])
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Px {
    Ground,
    Own,
    Hidden,
}

/// A starting colour for each hidden pixel: the colour of the nearest of the part's own pixels
/// through hidden ones (grown out a ring at a time), or the ground where none reaches. The
/// inpainting workflow repaints the hidden region from part-way, so it refines this instead of
/// continuing the ground around the part.
fn seed_hidden(px: &[Px], src: &[u8], (w, h): (u32, u32)) -> Vec<[u8; 3]> {
    let mut seed = vec![GROUND; px.len()];
    let mut queue = std::collections::VecDeque::new();
    let mut reached = vec![false; px.len()];
    for (i, p) in px.iter().enumerate() {
        if *p == Px::Own {
            let a = u32::from(src[i * 4 + 3]);
            for c in 0..3 {
                let v = u32::from(src[i * 4 + c]) * a + u32::from(GROUND[c]) * (255 - a);
                seed[i][c] = (v / 255) as u8;
            }
            reached[i] = true;
            queue.push_back(i);
        }
    }
    while let Some(i) = queue.pop_front() {
        let (x, y) = ((i as u32) % w, (i as u32) / w);
        let near = [
            (x > 0).then(|| i - 1),
            (x + 1 < w).then(|| i + 1),
            (y > 0).then(|| i - w as usize),
            (y + 1 < h).then(|| i + w as usize),
        ];
        for n in near.into_iter().flatten() {
            if px[n] == Px::Hidden && !reached[n] {
                reached[n] = true;
                seed[n] = seed[i];
                queue.push_back(n);
            }
        }
    }
    seed
}

/// [`cut`], refused where a part's feather would show what is behind the rig: each feathered
/// pixel (its feather under 255) must have a part behind it whose mask covers it, its own pixels
/// or its hidden region (`DECISIONS.md`, 2026-11-16, "Track G, M15's feather: the details").
/// The rig's author fixes one with an `extend` on a part behind. One problem a part, naming how
/// many such pixels it has and the first (row by row).
pub fn try_cut(rig: &Rig, master: &Image) -> Result<Vec<Cut>, Vec<String>> {
    let cuts = cut(rig, master);
    let (w, _) = master.size();
    let mut problems = Vec::new();
    for (k, (part, one)) in rig.parts.iter().zip(&cuts).enumerate() {
        let bare: Vec<usize> = (0..one.feather.len())
            .filter(|&i| one.mask[i] > 0 && one.feather[i] < 255)
            .filter(|&i| !cuts[k + 1..].iter().any(|behind| behind.mask[i] > 0))
            .collect();
        if let Some(&first) = bare.first() {
            let (x, y) = (first as u32 % w, first as u32 / w);
            problems.push(format!(
                "`{}`: {} feathered pixels have no part behind painted under them (the first at {x}, {y}); give a part behind an `extend` there",
                part.id,
                bare.len()
            ));
        }
    }
    if problems.is_empty() {
        Ok(cuts)
    } else {
        Err(problems)
    }
}

/// Cuts every part of `rig` from `master` (see the module's notes).
pub fn cut(rig: &Rig, master: &Image) -> Vec<Cut> {
    let (w, h) = master.size();
    let src = master.rgba();
    // Each opaque pixel belongs to the frontmost part whose outline holds it.
    let mut owner = vec![usize::MAX; (w * h) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            if src[i * 4 + 3] < OPAQUE {
                continue;
            }
            let (cx, cy) = (x as f64 + 0.5, y as f64 + 0.5);
            if let Some(p) = rig.parts.iter().position(|p| holds(p, cx, cy)) {
                owner[i] = p;
            }
        }
    }
    let in_front = |k: usize, x: i64, y: i64| -> bool {
        (-FRINGE..=FRINGE).any(|dy| {
            (-FRINGE..=FRINGE).any(|dx| {
                let (nx, ny) = (x + dx, y + dy);
                nx >= 0
                    && ny >= 0
                    && nx < i64::from(w)
                    && ny < i64::from(h)
                    && owner[(ny * i64::from(w) + nx) as usize] < k
            })
        })
    };
    rig.parts
        .iter()
        .enumerate()
        .map(|(k, part)| {
            let mut px = vec![Px::Ground; (w * h) as usize];
            let mut mask = vec![0u8; (w * h) as usize];
            let (mut own, mut hidden) = (0, 0);
            let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
            for y in 0..h {
                for x in 0..w {
                    let i = (y * w + x) as usize;
                    let (cx, cy) = (x as f64 + 0.5, y as f64 + 0.5);
                    let mine = owner[i] == k;
                    let covered = !mine
                        && ((src[i * 4 + 3] >= OPAQUE && owner[i] < k && holds(part, cx, cy))
                            || inside(&part.extend, cx, cy));
                    px[i] = if mine && !in_front(k, i64::from(x), i64::from(y)) {
                        own += 1;
                        mask[i] = src[i * 4 + 3];
                        Px::Own
                    } else if mine || covered {
                        hidden += 1;
                        mask[i] = 255;
                        Px::Hidden
                    } else {
                        continue;
                    };
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
                }
            }
            if x1 <= x0 {
                (x0, y0, x1, y1) = (0, 0, w, h);
            }
            let feather = match part.feather {
                Some(width) => feather_of(&mask, &owner, k, (w, h), width),
                None => vec![255; mask.len()],
            };
            let seed = seed_hidden(&px, src, (w, h));
            let (x0, y0) = (x0.saturating_sub(MARGIN), y0.saturating_sub(MARGIN));
            let (x1, y1) = ((x1 + MARGIN).min(w), (y1 + MARGIN).min(h));
            let (cw, ch) = (x1 - x0, y1 - y0);
            let scale = (TARGET / cw.max(ch)).clamp(1, MAX_SCALE);
            let size = (
                (cw * scale).div_ceil(16) * 16,
                (ch * scale).div_ceil(16) * 16,
            );
            let mut rgba = Vec::with_capacity((size.0 * size.1 * 4) as usize);
            for oy in 0..size.1 {
                for ox in 0..size.0 {
                    let (sx, sy) = (x0 + ox / scale, y0 + oy / scale);
                    if sx >= x1 || sy >= y1 {
                        rgba.extend([GROUND[0], GROUND[1], GROUND[2], GROUND_ALPHA]);
                        continue;
                    }
                    let i = (sy * w + sx) as usize;
                    match px[i] {
                        Px::Own => {
                            let a = u32::from(src[i * 4 + 3]);
                            for c in 0..3 {
                                let v = u32::from(src[i * 4 + c]) * a
                                    + u32::from(GROUND[c]) * (255 - a);
                                rgba.push((v / 255) as u8);
                            }
                            rgba.push(255);
                        }
                        Px::Hidden => {
                            let [r, g, b] = seed[i];
                            rgba.extend([r, g, b, 0]);
                        }
                        Px::Ground => rgba.extend([GROUND[0], GROUND[1], GROUND[2], GROUND_ALPHA]),
                    }
                }
            }
            Cut {
                rgba,
                size,
                crop: (x0, y0, cw, ch),
                scale,
                mask,
                feather,
                own,
                hidden,
            }
        })
        .collect()
}

/// The header of a log: the source master's, with this asset's id and the rig's hash.
fn header(source_log: &str, asset: &str, rig_hash: &str) -> String {
    let head = source_log
        .split("\n[[event]]")
        .next()
        .unwrap_or(source_log)
        .trim_end();
    head.lines()
        .map(|line| {
            if line.starts_with("asset = ") {
                format!("asset = {}", doc::quote(asset))
            } else if line.starts_with("recipe_hash = ") {
                format!("recipe_hash = {}", doc::quote(rig_hash))
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

/// Cuts the rig `rig_id` in the art folder `art` and writes its derived masters, their logs
/// and the masks; returns a line for each part.
pub fn run(art: &Path, rig_id: &str, date: &str) -> Result<Vec<String>, String> {
    let rig_path = art.join("rigs").join(format!("{rig_id}.rig.toml"));
    let rig = Rig::parse(
        &std::fs::read_to_string(&rig_path).map_err(|e| format!("{}: {e}", rig_path.display()))?,
    )
    .map_err(|e| format!("{}: {e}", rig_path.display()))?;
    let master_path = art.join(&rig.master);
    let bytes =
        std::fs::read(&master_path).map_err(|e| format!("{}: {e}", master_path.display()))?;
    if hex_digest(&bytes) != rig.master_sha256 {
        return Err(format!(
            "{} isn't the master the rig names (its SHA-256 differs)",
            master_path.display()
        ));
    }
    let image = Image::decode_png(&bytes)?;
    // The source master's log, for the derived logs' header.
    let source_name = master_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("the master has no file name")?;
    let source_id = source_name
        .rsplit_once('-')
        .map(|(id, _)| id)
        .ok_or("the master's name isn't <id>-<n>.png")?;
    let source_log_path = master_path.with_file_name(format!("{source_id}.prov.toml"));
    let source_log = std::fs::read_to_string(&source_log_path)
        .map_err(|e| format!("{}: {e}", source_log_path.display()))?;
    let class_dir = art.join("masters").join(&rig.class);
    let rigs_dir = art.join("rigs");
    let mut lines = Vec::new();
    // Every part is cut and checked before anything is written.
    let cuts = try_cut(&rig, &image).map_err(|problems| {
        format!(
            "{}: the cut is stopped:\n{}",
            rig_path.display(),
            problems.join("\n")
        )
    })?;
    for (part, cut) in rig.parts.iter().zip(cuts) {
        let asset = format!("{}-{}", rig.id, part.id);
        let png = Image::new(cut.size, cut.rgba.clone())?.encode_png()?;
        let sha = hex_digest(&png);
        let log_path = class_dir.join(format!("{asset}.prov.toml"));
        let existing = std::fs::read_to_string(&log_path).ok();
        // A cut that reproduces a file on disk reuses it; a new one is the next number.
        let mut n = 1;
        while class_dir.join(format!("{asset}-{n}.png")).exists() {
            let old = std::fs::read(class_dir.join(format!("{asset}-{n}.png"))).unwrap_or_default();
            if hex_digest(&old) == sha {
                break;
            }
            n += 1;
        }
        let file = format!("{asset}-{n}.png");
        let path = class_dir.join(&file);
        // Every recut is logged, whether or not it wrote a new file (`DECISIONS.md`, 2026-11-17,
        // "Track G, M15: the cutter logs every recut"): a recut that reproduces an older file, or
        // only changes the feather (the mask, not the derived master), still names its cut last.
        if !path.exists() {
            std::fs::write(&path, &png).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        let outline: Vec<String> = part
            .outline
            .iter()
            .map(|(x, y)| format!("[{x}, {y}]"))
            .collect();
        let extend: Vec<String> = part
            .extend
            .iter()
            .map(|(x, y)| format!("[{x}, {y}]"))
            .collect();
        let event = format!(
            "\n[[event]]\nkind = \"cut\"\nactor = \"tool\"\ndate = {}\nmaster = {}\nsha256 = {}\nfrom = {}\nfrom_sha256 = {}\nrig = {}\npart = {}\ncrop = [{}, {}, {}, {}]\nscale = {}\noutline = [{}]\nextend = [{}]\n",
            doc::quote(date),
            doc::quote(&file),
            doc::quote(&sha),
            doc::quote(&rig.master),
            doc::quote(&rig.master_sha256),
            doc::quote(&rig.id),
            doc::quote(&part.id),
            cut.crop.0,
            cut.crop.1,
            cut.crop.2,
            cut.crop.3,
            cut.scale,
            outline.join(", "),
            extend.join(", "),
        ) + &part
            .feather
            .map(|width| format!("feather = {width:?}\n"))
            .unwrap_or_default();
        let log = existing.unwrap_or_else(|| header(&source_log, &asset, &rig.hash)) + &event;
        std::fs::write(&log_path, log).map_err(|e| format!("{}: {e}", log_path.display()))?;
        let mask_rgba = mask_rgba(&cut);
        let mask_path = rigs_dir.join(format!("{asset}.mask.png"));
        std::fs::write(
            &mask_path,
            Image::new(image.size(), mask_rgba)?.encode_png()?,
        )
        .map_err(|e| format!("{}: {e}", mask_path.display()))?;
        lines.push(format!(
            "{file}: {} pixels of its own, {} hidden to paint, cropped to {}x{} and scaled {}x",
            cut.own, cut.hidden, cut.crop.2, cut.crop.3, cut.scale
        ));
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rig of two parts over a strip of `width` pixels: `front` outlines x 0 to `split`, `back`
    /// the whole strip. `feather` is written into the front part as given (empty for none).
    fn strip_rig(width: u32, split: u32, feather: &str) -> String {
        format!(
            "format = 1\nid = \"r\"\nmaster = \"m.png\"\nmaster_sha256 = \"x\"\nclass = \"c\"\n\n[[part]]\nid = \"front\"\npivot = [0, 0]\noutline = [[0, 0], [{split}, 0], [{split}, 1], [0, 1]]\n{feather}\n\n[[part]]\nid = \"back\"\npivot = [0, 0]\noutline = [[0, 0], [{width}, 0], [{width}, 1], [0, 1]]\n"
        )
    }

    #[test]
    fn a_part_may_name_a_feather_in_master_pixels() {
        // `DECISIONS.md`, 2026-11-16, "Track G, M15's feather: the details".
        let rig = Rig::parse(&strip_rig(8, 2, "feather = 14")).unwrap();
        assert_eq!(rig.parts[0].feather, Some(14.0));
        assert_eq!(rig.parts[1].feather, None);
        let rig = Rig::parse(&strip_rig(8, 2, "feather = 2.5")).unwrap();
        assert_eq!(rig.parts[0].feather, Some(2.5));
        assert_eq!(
            Rig::parse(&strip_rig(8, 2, "feather = 256")).unwrap().parts[0].feather,
            Some(256.0)
        );
        for bad in [
            "feather = 0",
            "feather = -1",
            "feather = 256.5",
            "feather = \"wide\"",
        ] {
            let said = Rig::parse(&strip_rig(8, 2, bad)).unwrap_err();
            assert!(
                said.contains("`feather` is a width in master pixels, above 0 and at most 256"),
                "{bad}: {said}"
            );
        }
        // A changed feather changes the rig's hash, so the part is cut again.
        assert_ne!(
            Rig::parse(&strip_rig(8, 2, "feather = 14")).unwrap().hash,
            Rig::parse(&strip_rig(8, 2, "feather = 15")).unwrap().hash
        );
    }

    /// An opaque master `width` by `height`, all one colour.
    fn opaque(width: u32, height: u32) -> Image {
        Image::new((width, height), vec![200; (width * height * 4) as usize]).unwrap()
    }

    /// A rig of two parts over a `width` by `height` master: `front` outlines x 0 to `split`,
    /// `back` the whole picture; each takes the lines given for it.
    fn block_rig(width: u32, height: u32, split: u32, front: &str, back: &str) -> Rig {
        Rig::parse(&format!(
            "format = 1\nid = \"r\"\nmaster = \"m.png\"\nmaster_sha256 = \"x\"\nclass = \"c\"\n\n[[part]]\nid = \"front\"\npivot = [0, 0]\noutline = [[0, 0], [{split}, 0], [{split}, {height}], [0, {height}]]\n{front}\n\n[[part]]\nid = \"back\"\npivot = [0, 0]\noutline = [[0, 0], [{width}, 0], [{width}, {height}], [0, {height}]]\n{back}\n"
        ))
        .unwrap()
    }

    /// The ramp's value `d` pixels (centre to centre) from the nearest seam pixel, `width` wide.
    fn ramp(d: f64, width: f64) -> u8 {
        let t = ((d - 0.5) / width).clamp(0.0, 1.0);
        (255.0 * t * t * (3.0 - 2.0 * t)).round() as u8
    }

    #[test]
    fn a_feather_ramps_the_mask_along_its_inner_seam_only() {
        // `DECISIONS.md`, 2026-11-16, "Track G, M15's feather: the details". A 40 by 3 opaque
        // master; the front part is x 0 to 20, so its one inner seam is where x 20 begins.
        let master = opaque(40, 3);
        let cuts = cut(&block_rig(40, 3, 20, "feather = 4", ""), &master);
        let front = &cuts[0];
        let at = |x: u32, y: u32| front.feather[(y * 40 + x) as usize];
        for y in 0..3 {
            // Smoothstep from 0 at the seam to full 4 pixels in, by straight-line distance.
            assert_eq!(at(19, y), ramp(1.0, 4.0), "beside the seam");
            assert_eq!(at(18, y), ramp(2.0, 4.0));
            assert_eq!(at(16, y), ramp(4.0, 4.0));
            assert_eq!(at(15, y), 255, "past the ramp");
            // The outer silhouette (the picture's own edge here) is left as cut.
            assert_eq!(at(0, y), 255);
        }
        assert!(
            at(19, 1) < 30 && at(16, 1) > 230,
            "{} {}",
            at(19, 1),
            at(16, 1)
        );
        // The alpha stays the silhouette: the feather is kept apart from it.
        assert!(front.mask[..20].iter().all(|&a| a == 200));
        // Outside the part's mask nothing is feathered.
        assert_eq!(at(30, 1), 255);
        // The back part names no feather, so it is cut as before.
        assert!(cuts[1].feather.iter().all(|&f| f == 255));
    }

    #[test]
    fn a_part_without_inner_seams_or_feather_is_unchanged() {
        let master = opaque(40, 3);
        let hard = cut(&block_rig(40, 3, 20, "", ""), &master);
        assert!(hard.iter().all(|c| c.feather.iter().all(|&f| f == 255)));
        // The back part's mask covers the whole picture: every edge is the silhouette.
        let soft_back = cut(&block_rig(40, 3, 20, "", "feather = 6"), &master);
        assert!(soft_back[1].feather.iter().all(|&f| f == 255));
        // An edge against clear pixels of the master is silhouette, not seam.
        let mut pixels = vec![200u8; 40 * 3 * 4];
        for y in 0..3 {
            pixels[(y * 40 + 20) * 4 + 3] = 0;
        }
        let gap = Image::new((40, 3), pixels).unwrap();
        let cuts = cut(&block_rig(40, 3, 20, "feather = 4", ""), &gap);
        assert!(cuts[0].feather.iter().all(|&f| f == 255));
    }

    #[test]
    fn distance_to_the_seam_is_straight_line() {
        // A 30 by 30 master; the front part is a 10 by 10 square in a corner, so the seam runs
        // along its right and bottom sides and the corner pixel is diagonal to both.
        let master = opaque(30, 30);
        let rig = Rig::parse(
            "format = 1\nid = \"r\"\nmaster = \"m.png\"\nmaster_sha256 = \"x\"\nclass = \"c\"\n\n[[part]]\nid = \"front\"\npivot = [0, 0]\noutline = [[0, 0], [10, 0], [10, 10], [0, 10]]\nfeather = 8\n\n[[part]]\nid = \"back\"\npivot = [0, 0]\noutline = [[0, 0], [30, 0], [30, 30], [0, 30]]\n",
        )
        .unwrap();
        let cuts = cut(&rig, &master);
        let at = |x: usize, y: usize| cuts[0].feather[y * 30 + x];
        // Pixel (5, 5) is 5 from the seam pixels at x 10 and y 10.
        assert_eq!(at(5, 5), ramp(5.0, 8.0));
        // Pixel (9, 9) is 1 from both sides.
        assert_eq!(at(9, 9), ramp(1.0, 8.0));
        // Pixel (2, 6): 4 down to the seam row, 8 across.
        assert_eq!(at(2, 6), ramp(4.0, 8.0));
    }

    #[test]
    fn an_edge_against_a_part_in_front_stays_hard_and_needs_nothing_behind() {
        // `DECISIONS.md`, 2026-11-16, "Track G, M15's feather: only seams over a part behind".
        // The middle part (x 0 to 30) meets a part in front (x 30 to 34) on its right, and has
        // a part behind only beyond that (x 34 on), so it has no seam over a part behind.
        let rig = Rig::parse(
            "format = 1\nid = \"r\"\nmaster = \"m.png\"\nmaster_sha256 = \"x\"\nclass = \"c\"\n\n[[part]]\nid = \"cap\"\npivot = [0, 0]\noutline = [[30, 0], [34, 0], [34, 3], [30, 3]]\n\n[[part]]\nid = \"mid\"\npivot = [0, 0]\noutline = [[0, 0], [30, 0], [30, 3], [0, 3]]\nfeather = 4\n\n[[part]]\nid = \"back\"\npivot = [0, 0]\noutline = [[34, 0], [40, 0], [40, 3], [34, 3]]\n",
        )
        .unwrap();
        let cuts = match try_cut(&rig, &opaque(40, 3)) {
            Ok(cuts) => cuts,
            Err(problems) => panic!("{problems:?}"),
        };
        assert!(cuts[1].feather.iter().all(|&f| f == 255));
        // With the part behind reaching it instead, the same edge is a seam and ramps.
        let over = Rig::parse(
            "format = 1\nid = \"r\"\nmaster = \"m.png\"\nmaster_sha256 = \"x\"\nclass = \"c\"\n\n[[part]]\nid = \"mid\"\npivot = [0, 0]\noutline = [[0, 0], [30, 0], [30, 3], [0, 3]]\nfeather = 4\n\n[[part]]\nid = \"back\"\npivot = [0, 0]\noutline = [[0, 0], [40, 0], [40, 3], [0, 3]]\n",
        )
        .unwrap();
        let cuts = try_cut(&over, &opaque(40, 3)).unwrap_or_else(|p| panic!("{p:?}"));
        assert_eq!(cuts[0].feather[29], ramp(1.0, 4.0));
    }

    #[test]
    fn a_feather_with_no_paint_behind_it_stops_the_cut() {
        // The back part starts at x 18, so the front part's ramp at x 16 and 17 has nothing
        // painted under it: the picture behind would show through.
        let rig = Rig::parse(
            "format = 1\nid = \"r\"\nmaster = \"m.png\"\nmaster_sha256 = \"x\"\nclass = \"c\"\n\n[[part]]\nid = \"front\"\npivot = [0, 0]\noutline = [[0, 0], [20, 0], [20, 3], [0, 3]]\nfeather = 4\n\n[[part]]\nid = \"back\"\npivot = [0, 0]\noutline = [[18, 0], [40, 0], [40, 3], [18, 3]]\n",
        )
        .unwrap();
        let problems = match try_cut(&rig, &opaque(40, 3)) {
            Ok(_) => panic!("cut"),
            Err(problems) => problems,
        };
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(
            problems[0].contains(
                "`front`: 6 feathered pixels have no part behind painted under them (the first at 16, 0); give a part behind an `extend` there"
            ),
            "{problems:?}"
        );
        // Extended under the ramp, the back part paints it, and the cut goes ahead.
        let fixed = Rig::parse(
            "format = 1\nid = \"r\"\nmaster = \"m.png\"\nmaster_sha256 = \"x\"\nclass = \"c\"\n\n[[part]]\nid = \"front\"\npivot = [0, 0]\noutline = [[0, 0], [20, 0], [20, 3], [0, 3]]\nfeather = 4\n\n[[part]]\nid = \"back\"\npivot = [0, 0]\noutline = [[18, 0], [40, 0], [40, 3], [18, 3]]\nextend = [[14, 0], [18, 0], [18, 3], [14, 3]]\n",
        )
        .unwrap();
        assert!(try_cut(&fixed, &opaque(40, 3)).is_ok());
        // Without a feather, nothing is checked.
        assert!(try_cut(&block_rig(40, 3, 20, "", ""), &opaque(40, 3)).is_ok());
    }

    /// An art folder in the temp folder with a 40 by 3 opaque master, its log, and the strip rig
    /// over it with `front` given to the front part.
    fn strip_art(name: &str, front: &str) -> std::path::PathBuf {
        let art = std::env::temp_dir().join(format!("xtask-parts-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&art);
        let png = opaque(40, 3).encode_png().unwrap();
        std::fs::create_dir_all(art.join("masters/c")).unwrap();
        std::fs::create_dir_all(art.join("rigs")).unwrap();
        std::fs::write(art.join("masters/c/m-1.png"), &png).unwrap();
        std::fs::write(
            art.join("masters/c/m.prov.toml"),
            "format = 1\nasset = \"m\"\nrecipe_hash = \"0000000000000000\"\nroute = \"model\"\nsource_type = \"trainedAlgorithmicMedia\"\ndisclosure = \"graphics\"\n\n[bible]\nname = \"test\"\nformat = 1\nhash = \"0000000000000000\"\n",
        )
        .unwrap();
        set_rig(&art, &hex_digest(&png), front);
        art
    }

    fn set_rig(art: &Path, sha: &str, front: &str) {
        std::fs::write(
            art.join("rigs/r.rig.toml"),
            format!(
                "format = 1\nid = \"r\"\nmaster = \"masters/c/m-1.png\"\nmaster_sha256 = \"{sha}\"\nclass = \"c\"\n\n[[part]]\nid = \"front\"\npivot = [0, 0]\noutline = [[0, 0], [20, 0], [20, 3], [0, 3]]\n{front}\n\n[[part]]\nid = \"back\"\npivot = [0, 0]\noutline = [[0, 0], [40, 0], [40, 3], [0, 3]]\n"
            ),
        )
        .unwrap();
    }

    /// The front part's `cut` events, each one's feather.
    fn cut_feathers(art: &Path) -> Vec<Option<f64>> {
        let text = std::fs::read_to_string(art.join("masters/c/r-front.prov.toml")).unwrap();
        engine_agent::provenance::Log::parse(&text)
            .unwrap()
            .events
            .iter()
            .filter(|e| e.kind == "cut")
            .map(|e| e.number("feather"))
            .collect()
    }

    #[test]
    fn the_cut_event_records_the_feather_and_a_changed_one_is_recorded_again() {
        let art = strip_art("feather-log", "feather = 4");
        run(&art, "r", "2026-11-16").unwrap();
        assert_eq!(cut_feathers(&art), [Some(4.0)]);
        let mask =
            Image::decode_png(&std::fs::read(art.join("rigs/r-front.mask.png")).unwrap()).unwrap();
        assert_eq!(
            mask.rgba()[19 * 4],
            ramp(1.0, 4.0),
            "the grey is the feather"
        );
        // The same cut again is logged again (`DECISIONS.md`, 2026-11-17, "Track G, M15: the cutter
        // logs every recut").
        run(&art, "r", "2026-11-16").unwrap();
        assert_eq!(cut_feathers(&art), [Some(4.0), Some(4.0)]);
        // The derived master doesn't change with the feather, but the log says it changed, and
        // the mask is written anew.
        let sha = hex_digest(&std::fs::read(art.join("masters/c/m-1.png")).unwrap());
        set_rig(&art, &sha, "feather = 6");
        run(&art, "r", "2026-11-16").unwrap();
        assert_eq!(cut_feathers(&art), [Some(4.0), Some(4.0), Some(6.0)]);
        assert!(!art.join("masters/c/r-front-2.png").exists());
        let mask =
            Image::decode_png(&std::fs::read(art.join("rigs/r-front.mask.png")).unwrap()).unwrap();
        assert_eq!(mask.rgba()[19 * 4], ramp(1.0, 6.0));
        // Taken away again: recorded as a cut with no feather.
        set_rig(&art, &sha, "");
        run(&art, "r", "2026-11-16").unwrap();
        assert_eq!(cut_feathers(&art), [Some(4.0), Some(4.0), Some(6.0), None]);
        // A part that never had one is logged at every recut too.
        let back = std::fs::read_to_string(art.join("masters/c/r-back.prov.toml")).unwrap();
        assert_eq!(back.matches("kind = \"cut\"").count(), 4);
    }

    #[test]
    fn a_recut_that_reproduces_an_older_file_is_logged_with_its_own_crop() {
        // `DECISIONS.md`, 2026-11-17, "Track G, M15: the cutter logs every recut": cut, recut
        // narrower (a new file), then back as first cut (the first file again, already on disk).
        let art = strip_art("recut-log", "");
        run(&art, "r", "2026-11-17").unwrap();
        let first = latest_cut(&art);
        let sha = hex_digest(&std::fs::read(art.join("masters/c/m-1.png")).unwrap());
        let narrow = |outline: &str| {
            let rig = std::fs::read_to_string(art.join("rigs/r.rig.toml")).unwrap();
            rig.replacen("outline = [[0, 0], [20, 0], [20, 3], [0, 3]]", outline, 1)
        };
        std::fs::write(
            art.join("rigs/r.rig.toml"),
            narrow("outline = [[0, 0], [10, 0], [10, 3], [0, 3]]"),
        )
        .unwrap();
        run(&art, "r", "2026-11-17").unwrap();
        let second = latest_cut(&art);
        assert_eq!(second.0, "r-front-2.png");
        assert_ne!(second.1, first.1);
        set_rig(&art, &sha, "");
        run(&art, "r", "2026-11-17").unwrap();
        // The log's latest cut is the first file again, with its crop.
        assert_eq!(latest_cut(&art), first);
        assert!(!art.join("masters/c/r-front-3.png").exists());
    }

    /// The front part's latest `cut` event: its file and crop.
    fn latest_cut(art: &Path) -> (String, Vec<i64>) {
        let text = std::fs::read_to_string(art.join("masters/c/r-front.prov.toml")).unwrap();
        let root = doc::parse(&text).unwrap();
        let Some(Item::Array(events)) = root.get("event").map(|e| &e.item) else {
            panic!("the log has events");
        };
        let cut = events
            .items
            .iter()
            .rev()
            .find_map(|e| match &e.item {
                Item::Table(t) if text_of(t, "kind") == Some("cut") => Some(t),
                _ => None,
            })
            .expect("a cut");
        let Some(Item::Array(crop)) = cut.get("crop").map(|e| &e.item) else {
            panic!("a crop");
        };
        (
            text_of(cut, "master").unwrap().to_string(),
            crop.items
                .iter()
                .filter_map(|e| match e.item {
                    Item::Int(i) => Some(i),
                    _ => None,
                })
                .collect(),
        )
    }

    fn text_of<'a>(t: &'a Table, key: &str) -> Option<&'a str> {
        match &t.get(key)?.item {
            Item::Str(s) => Some(s),
            _ => None,
        }
    }

    #[test]
    fn the_mask_carries_the_feather_in_its_grey_and_the_silhouette_in_its_alpha() {
        let master = opaque(40, 3);
        let cuts = cut(&block_rig(40, 3, 20, "feather = 4", ""), &master);
        let rgba = mask_rgba(&cuts[0]);
        assert_eq!(rgba.len(), 40 * 3 * 4);
        let px = |x: usize| &rgba[x * 4..x * 4 + 4];
        let f = ramp(1.0, 4.0);
        assert_eq!(px(19), [f, f, f, 200]);
        assert_eq!(px(0), [255, 255, 255, 200]);
        // Outside the part: white and clear, as before.
        assert_eq!(px(30), [255, 255, 255, 0]);
    }

    #[test]
    fn a_point_is_inside_a_square_and_not_outside() {
        let square = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        assert!(inside(&square, 5.0, 5.0));
        assert!(!inside(&square, 15.0, 5.0));
        assert!(!inside(&[], 1.0, 1.0));
    }

    #[test]
    fn the_front_part_takes_a_shared_pixel_and_the_back_part_paints_it() {
        // An 8x1 opaque strip; the front part outlines x 0..2, the back part x 0..8.
        let master = Image::new((8, 1), vec![200; 32]).unwrap();
        let rig = Rig::parse(
            "format = 1\nid = \"r\"\nmaster = \"m.png\"\nmaster_sha256 = \"x\"\nclass = \"c\"\n\n[[part]]\nid = \"front\"\npivot = [0, 0]\noutline = [[0, 0], [2, 0], [2, 1], [0, 1]]\n\n[[part]]\nid = \"back\"\npivot = [0, 0]\noutline = [[0, 0], [8, 0], [8, 1], [0, 1]]\n",
        )
        .unwrap();
        let cuts = cut(&rig, &master);
        assert_eq!((cuts[0].own, cuts[0].hidden), (2, 0));
        // Behind the front part, and its soft edge: two more.
        assert_eq!((cuts[1].own, cuts[1].hidden), (4, 4));
        // Cropped to the whole strip, scaled 8 times (64 by 8), padded to 64 by 16.
        assert_eq!(
            (cuts[1].crop, cuts[1].scale, cuts[1].size),
            ((0, 0, 8, 1), 8, (64, 16))
        );
        // Its hidden pixels are transparent, its own opaque, the padding ground.
        assert_eq!(cuts[1].rgba[3], 0);
        assert_eq!(cuts[1].rgba[(4 * 8) * 4 + 3], 255);
        assert_eq!(cuts[1].rgba[(64 * 8) * 4 + 3], GROUND_ALPHA);
    }
}
