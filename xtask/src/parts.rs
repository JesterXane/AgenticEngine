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
    /// Pixels of its own, and pixels hidden, in the master's pixels.
    pub own: usize,
    pub hidden: usize,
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
    for (part, cut) in rig.parts.iter().zip(cut(&rig, &image)) {
        let asset = format!("{}-{}", rig.id, part.id);
        let png = Image::new(cut.size, cut.rgba)?.encode_png()?;
        let sha = hex_digest(&png);
        let log_path = class_dir.join(format!("{asset}.prov.toml"));
        let existing = std::fs::read_to_string(&log_path).ok();
        // The same cut again changes nothing; a changed one is the next number.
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
        if !path.exists() {
            std::fs::write(&path, &png).map_err(|e| format!("{}: {e}", path.display()))?;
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
            );
            let log = existing.unwrap_or_else(|| header(&source_log, &asset, &rig.hash)) + &event;
            std::fs::write(&log_path, log).map_err(|e| format!("{}: {e}", log_path.display()))?;
        }
        let mask_rgba: Vec<u8> = cut.mask.iter().flat_map(|&a| [255, 255, 255, a]).collect();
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
