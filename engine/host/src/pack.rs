//! Asset packs (track G, M16; `DECISIONS.md`, "Track G, M1 UI, M14 save slots, M16 loading
//! ..."): code plus one asset pack now, in a format ready for per-scene packs, with a hash per
//! file. The same pack files serve the web build (fetched) and native builds (beside the
//! executable). The format is mine:
//!
//! ```text
//! "AGNTPACK"                  8 bytes
//! format                      u32, 1
//! entries                     u32
//! per entry, sorted by name:  u16 name length, the UTF-8 name, u64 size, u64 XXH3-64 of the file
//! index checksum              u64, XXH3-64 of every byte before it
//! the files' bytes, in index order
//! ```
//!
//! Integers are little-endian. Names are relative paths: `/`-separated, with no empty, `.` or
//! `..` segment and no `\`. Files are stored as they are: a pack named with an extension
//! itch.io compresses in transit (`.pck`) travels gzipped (itch.io, "Uploading HTML5 games").
//! The index comes first, so a download's sizes are known from its first bytes; each file's
//! hash is checked when it is read, so a damaged download is caught before it is used.

use engine_core::xxh3::xxh3_64;

const MAGIC: &[u8; 8] = b"AGNTPACK";
const FORMAT: u32 = 1;
/// Magic, format and entry count.
const HEADER: usize = 16;

/// One file in a pack's index: where its bytes are in the pack, how many, and their hash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackEntry {
    pub name: String,
    pub offset: u64,
    pub size: u64,
    pub hash: u64,
}

/// A pack's index: its entries, where the files' bytes start, and the pack's whole length.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackIndex {
    pub entries: Vec<PackEntry>,
    pub data_start: u64,
    pub total: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackError {
    /// Cut short: at least `needed` bytes are needed, more than were given.
    Short {
        needed: u64,
    },
    /// Longer than its index says.
    Length {
        expected: u64,
        found: u64,
    },
    /// Not a pack at all (an error page, say).
    NotAPack,
    UnknownFormat(u32),
    /// The index doesn't match its checksum, or lists a bad name.
    BadIndex(String),
    /// A file's bytes don't match its hash.
    Damaged(String),
    Missing(String),
}

impl std::fmt::Display for PackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PackError::Short { needed } => write!(f, "cut short (needs {needed} bytes)"),
            PackError::Length { expected, found } => {
                write!(f, "{found} bytes, but its index says {expected}")
            }
            PackError::NotAPack => write!(f, "not an asset pack"),
            PackError::UnknownFormat(n) => write!(f, "unknown pack format {n}"),
            PackError::BadIndex(why) => write!(f, "damaged index: {why}"),
            PackError::Damaged(name) => write!(f, "{name} is damaged"),
            PackError::Missing(name) => write!(f, "{name} is not in the pack"),
        }
    }
}

/// Whether `name` is a relative path a pack can hold.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= u16::MAX as usize
        && !name.contains('\\')
        && name
            .split('/')
            .all(|segment| !segment.is_empty() && segment != "." && segment != "..")
}

/// Writes a pack of `files` (name, bytes), sorted by name. Fails on a bad or repeated name.
pub fn write_pack(files: &[(&str, &[u8])]) -> Result<Vec<u8>, String> {
    let mut sorted: Vec<&(&str, &[u8])> = files.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(b.0));
    for pair in sorted.windows(2) {
        if pair[0].0 == pair[1].0 {
            return Err(format!("{:?} is in the pack twice", pair[0].0));
        }
    }
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&FORMAT.to_le_bytes());
    out.extend_from_slice(&(sorted.len() as u32).to_le_bytes());
    for (name, bytes) in &sorted {
        if !valid_name(name) {
            return Err(format!("{name:?} is not a relative path a pack can hold"));
        }
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        out.extend_from_slice(&xxh3_64(bytes).to_le_bytes());
    }
    let checksum = xxh3_64(&out);
    out.extend_from_slice(&checksum.to_le_bytes());
    for (_, bytes) in &sorted {
        out.extend_from_slice(bytes);
    }
    Ok(out)
}

/// Reads `N` bytes at `*at`, moving past them, or says how many bytes are needed.
fn take<const N: usize>(bytes: &[u8], at: &mut usize) -> Result<[u8; N], PackError> {
    let end = *at + N;
    let slice = bytes
        .get(*at..end)
        .ok_or(PackError::Short { needed: end as u64 })?;
    *at = end;
    Ok(slice.try_into().expect("N bytes"))
}

/// Reads a pack's index from its first bytes (the whole pack works too).
pub fn read_index(bytes: &[u8]) -> Result<PackIndex, PackError> {
    let mut at = 0;
    if bytes.len() >= MAGIC.len() && &bytes[..MAGIC.len()] != MAGIC {
        return Err(PackError::NotAPack);
    }
    let magic: [u8; 8] = take(bytes, &mut at)?;
    if &magic != MAGIC {
        return Err(PackError::NotAPack);
    }
    let format = u32::from_le_bytes(take(bytes, &mut at)?);
    if format != FORMAT {
        return Err(PackError::UnknownFormat(format));
    }
    let count = u32::from_le_bytes(take(bytes, &mut at)?);
    debug_assert_eq!(at, HEADER);
    let mut raw = Vec::with_capacity(count.min(4096) as usize);
    for _ in 0..count {
        let len = u16::from_le_bytes(take(bytes, &mut at)?) as usize;
        let end = at + len;
        let name = bytes
            .get(at..end)
            .ok_or(PackError::Short { needed: end as u64 })?
            .to_vec();
        at = end;
        let size = u64::from_le_bytes(take(bytes, &mut at)?);
        let hash = u64::from_le_bytes(take(bytes, &mut at)?);
        raw.push((name, size, hash));
    }
    let index_end = at;
    let checksum = u64::from_le_bytes(take(bytes, &mut at)?);
    if checksum != xxh3_64(&bytes[..index_end]) {
        return Err(PackError::BadIndex("the checksum doesn't match".into()));
    }
    let data_start = at as u64;
    let mut offset = data_start;
    let mut entries = Vec::with_capacity(raw.len());
    for (name, size, hash) in raw {
        let name = String::from_utf8(name)
            .map_err(|_| PackError::BadIndex("a name isn't UTF-8".into()))?;
        if !valid_name(&name) {
            return Err(PackError::BadIndex(format!("bad name {name:?}")));
        }
        if entries
            .last()
            .is_some_and(|last: &PackEntry| last.name >= name)
        {
            return Err(PackError::BadIndex("names out of order".into()));
        }
        entries.push(PackEntry {
            name,
            offset,
            size,
            hash,
        });
        offset = offset
            .checked_add(size)
            .ok_or_else(|| PackError::BadIndex("sizes overflow".into()))?;
    }
    Ok(PackIndex {
        entries,
        data_start,
        total: offset,
    })
}

/// A whole pack, its index read. Files are checked against their hashes as they are read.
#[derive(Clone, Debug)]
pub struct Pack {
    bytes: Vec<u8>,
    index: PackIndex,
}

impl Pack {
    /// Reads a downloaded pack: rejects one cut short, too long, not a pack, of an unknown
    /// format, or with a damaged index.
    pub fn parse(bytes: Vec<u8>) -> Result<Pack, PackError> {
        let index = read_index(&bytes)?;
        let found = bytes.len() as u64;
        if found < index.total {
            return Err(PackError::Short {
                needed: index.total,
            });
        }
        if found > index.total {
            return Err(PackError::Length {
                expected: index.total,
                found,
            });
        }
        Ok(Pack { bytes, index })
    }

    pub fn index(&self) -> &PackIndex {
        &self.index
    }

    /// Every file's name, sorted.
    pub fn names(&self) -> Vec<&str> {
        self.index.entries.iter().map(|e| e.name.as_str()).collect()
    }

    /// The `i`th file's bytes, checked against its hash.
    pub fn file(&self, i: usize) -> Result<&[u8], PackError> {
        let entry = &self.index.entries[i];
        let bytes = &self.bytes[entry.offset as usize..(entry.offset + entry.size) as usize];
        if xxh3_64(bytes) != entry.hash {
            return Err(PackError::Damaged(entry.name.clone()));
        }
        Ok(bytes)
    }

    /// A file's bytes by name, checked against its hash.
    pub fn get(&self, name: &str) -> Result<&[u8], PackError> {
        let i = self
            .index
            .entries
            .binary_search_by(|e| e.name.as_str().cmp(name))
            .map_err(|_| PackError::Missing(name.to_string()))?;
        self.file(i)
    }

    /// The pack's files by name, as `Renderer::load_packed_atlas` takes them; a damaged or
    /// missing file is `None`.
    pub fn lookup(&self) -> impl Fn(&str) -> Option<Vec<u8>> + '_ {
        move |name| self.get(name).ok().map(<[u8]>::to_vec)
    }
}
