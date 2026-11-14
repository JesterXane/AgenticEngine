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
//! ground, its hidden region transparent (what an inpainting workflow paints), traced by a `cut`
//! event in `<rig>-<part>.prov.toml`. Its silhouette (its pixels and its hidden region) is written
//! to `rigs/<rig>-<part>.mask.png`, the shape the part is cut back to at load.

use engine_agent::doc::{self, Item, Table};
use engine_core::sha256::hex_digest;
use engine_render::image::Image;
use std::path::Path;

/// The flat ground behind a part's pixels, opaque, so only its hidden region is transparent.
const GROUND: [u8; 3] = [128, 128, 128];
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
}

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

/// One cut part: the derived master's pixels and the silhouette mask, both the master's size.
pub struct Cut {
    pub rgba: Vec<u8>,
    pub mask: Vec<u8>,
    /// Pixels of its own, and pixels hidden.
    pub own: usize,
    pub hidden: usize,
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
    rig.parts
        .iter()
        .enumerate()
        .map(|(k, part)| {
            let mut rgba = Vec::with_capacity(src.len());
            let mut mask = vec![0u8; (w * h) as usize];
            let (mut own, mut hidden) = (0, 0);
            for y in 0..h {
                for x in 0..w {
                    let i = (y * w + x) as usize;
                    let (cx, cy) = (x as f64 + 0.5, y as f64 + 0.5);
                    let mine = owner[i] == k;
                    let covered = !mine
                        && ((src[i * 4 + 3] >= OPAQUE && owner[i] < k && holds(part, cx, cy))
                            || inside(&part.extend, cx, cy));
                    if mine {
                        own += 1;
                        let a = u32::from(src[i * 4 + 3]);
                        for c in 0..3 {
                            let v =
                                u32::from(src[i * 4 + c]) * a + u32::from(GROUND[c]) * (255 - a);
                            rgba.push((v / 255) as u8);
                        }
                        rgba.push(255);
                        mask[i] = src[i * 4 + 3];
                    } else if covered {
                        hidden += 1;
                        rgba.extend([GROUND[0], GROUND[1], GROUND[2], 0]);
                        mask[i] = 255;
                    } else {
                        rgba.extend([GROUND[0], GROUND[1], GROUND[2], 255]);
                    }
                }
            }
            Cut {
                rgba,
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
        let png = Image::new(image.size(), cut.rgba)?.encode_png()?;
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
                "\n[[event]]\nkind = \"cut\"\nactor = \"tool\"\ndate = {}\nmaster = {}\nsha256 = {}\nfrom = {}\nfrom_sha256 = {}\nrig = {}\npart = {}\noutline = [{}]\nextend = [{}]\n",
                doc::quote(date),
                doc::quote(&file),
                doc::quote(&sha),
                doc::quote(&rig.master),
                doc::quote(&rig.master_sha256),
                doc::quote(&rig.id),
                doc::quote(&part.id),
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
            "{file}: {} pixels of its own, {} hidden to paint",
            cut.own, cut.hidden
        ));
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_is_inside_a_square_and_not_outside() {
        let square = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        assert!(inside(&square, 5.0, 5.0));
        assert!(!inside(&square, 15.0, 5.0));
        assert!(!inside(&[], 1.0, 1.0));
    }

    #[test]
    fn the_front_part_takes_a_shared_pixel_and_the_back_part_paints_it() {
        // A 4x1 opaque strip; the front part outlines x 0..2, the back part x 0..4.
        let master = Image::new((4, 1), vec![200; 16]).unwrap();
        let rig = Rig::parse(
            "format = 1\nid = \"r\"\nmaster = \"m.png\"\nmaster_sha256 = \"x\"\nclass = \"c\"\n\n[[part]]\nid = \"front\"\npivot = [0, 0]\noutline = [[0, 0], [2, 0], [2, 1], [0, 1]]\n\n[[part]]\nid = \"back\"\npivot = [0, 0]\noutline = [[0, 0], [4, 0], [4, 1], [0, 1]]\n",
        )
        .unwrap();
        let cuts = cut(&rig, &master);
        assert_eq!((cuts[0].own, cuts[0].hidden), (2, 0));
        assert_eq!(
            (cuts[1].own, cuts[1].hidden),
            (2, 2),
            "behind the front part"
        );
        // The back part's hidden pixels are transparent; its own are opaque.
        assert_eq!(cuts[1].rgba[3], 0);
        assert_eq!(cuts[1].rgba[2 * 4 + 3], 255);
    }
}
