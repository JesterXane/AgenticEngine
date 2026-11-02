//! The GI reference files (`DECISIONS.md`, "3b-GI M1 step 3" and "step 3b" rows), written by
//! `cargo xtask gi-reference` under `engine/testkit/references/gi/`: data as little-endian
//! f32, and a text manifest per reference naming each data file's hash (the engine's
//! `StateHasher` over its bytes).
//!
//! A manifest is `key: value` lines, every key once except `file`:
//!
//! ```text
//! name: closed_box_0.9
//! kind: field
//! size: 128 128
//! rays: 8192
//! bounces: 53
//! converged: true
//! layout: fluence per texel, row by row; reflected per occluding texel
//! spots: 12 40; 100 7
//! file: closed_box_0.9.fluence.bin 0123456789abcdef
//! ```

use engine_core::state_hash::StateHasher;

/// What a reference holds and how it was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub name: String,
    /// What the data is: `field`, `thin-walls`, `sphere-bins`, `heights` or `layers`.
    pub kind: String,
    /// The grid's size, or the data's shape for reduced kinds.
    pub size: (u32, u32),
    pub rays: u32,
    pub bounces: u32,
    pub converged: bool,
    /// How the values are laid out, in words.
    pub layout: String,
    /// The texels (or points) whose settling chose the ray count.
    pub spots: Vec<(u32, u32)>,
    /// Each data file's name and hash.
    pub files: Vec<(String, u64)>,
}

/// `values` as little-endian bytes.
pub fn encode(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// Little-endian bytes as f32 values.
pub fn decode(bytes: &[u8]) -> Result<Vec<f32>, String> {
    if !bytes.len().is_multiple_of(4) {
        return Err(format!(
            "{} bytes isn't a whole number of f32s",
            bytes.len()
        ));
    }
    Ok(bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect())
}

/// The engine's state hash of `bytes`.
pub fn hash(bytes: &[u8]) -> u64 {
    let mut hasher = StateHasher::new();
    hasher.write_bytes(bytes);
    hasher.finish()
}

impl Manifest {
    pub fn to_text(&self) -> String {
        let spots: Vec<String> = self.spots.iter().map(|(x, y)| format!("{x} {y}")).collect();
        let mut text = format!(
            "name: {}\nkind: {}\nsize: {} {}\nrays: {}\nbounces: {}\nconverged: {}\nlayout: {}\nspots: {}\n",
            self.name,
            self.kind,
            self.size.0,
            self.size.1,
            self.rays,
            self.bounces,
            self.converged,
            self.layout,
            spots.join("; ")
        );
        for (file, h) in &self.files {
            text += &format!("file: {file} {h:016x}\n");
        }
        text
    }

    pub fn parse(text: &str) -> Result<Manifest, String> {
        let mut fields = std::collections::BTreeMap::new();
        let mut files = Vec::new();
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let (key, value) = line
                .split_once(": ")
                .ok_or_else(|| format!("not `key: value`: {line}"))?;
            match key {
                "file" => {
                    let (file, h) = value
                        .rsplit_once(' ')
                        .ok_or_else(|| format!("a file needs a name and a hash: {line}"))?;
                    let h = u64::from_str_radix(h, 16).map_err(|e| format!("{line}: {e}"))?;
                    files.push((file.to_string(), h));
                }
                "name" | "kind" | "size" | "rays" | "bounces" | "converged" | "layout"
                | "spots" => {
                    if fields.insert(key, value).is_some() {
                        return Err(format!("{key} twice"));
                    }
                }
                _ => return Err(format!("unknown key {key}")),
            }
        }
        let get = |key: &str| fields.get(key).copied().ok_or_else(|| format!("no {key}"));
        let number = |key: &str, s: &str| s.parse::<u32>().map_err(|e| format!("{key} {s}: {e}"));
        let pair = |key: &str, s: &str| -> Result<(u32, u32), String> {
            match s.split(' ').collect::<Vec<_>>()[..] {
                [a, b] => Ok((number(key, a)?, number(key, b)?)),
                _ => Err(format!("{key} needs two numbers: {s}")),
            }
        };
        let spots = get("spots")?;
        let spots = if spots.is_empty() {
            Vec::new()
        } else {
            spots
                .split("; ")
                .map(|s| pair("spots", s))
                .collect::<Result<_, _>>()?
        };
        Ok(Manifest {
            name: get("name")?.to_string(),
            kind: get("kind")?.to_string(),
            size: pair("size", get("size")?)?,
            rays: number("rays", get("rays")?)?,
            bounces: number("bounces", get("bounces")?)?,
            converged: match get("converged")? {
                "true" => true,
                "false" => false,
                other => return Err(format!("converged {other}")),
            },
            layout: get("layout")?.to_string(),
            spots,
            files,
        })
    }

    /// Whether `bytes` are `file` as this manifest names it.
    pub fn check(&self, file: &str, bytes: &[u8]) -> Result<(), String> {
        let (_, want) = self
            .files
            .iter()
            .find(|(f, _)| f == file)
            .ok_or_else(|| format!("{} doesn't name {file}", self.name))?;
        let got = hash(bytes);
        if got == *want {
            Ok(())
        } else {
            Err(format!(
                "{file}: hash {got:016x}, the manifest says {want:016x}"
            ))
        }
    }
}
