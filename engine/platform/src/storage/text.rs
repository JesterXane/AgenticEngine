//! The save text format, used for native save files and for export and import:
//!
//! ```text
//! agentic-save 2 <namespace> <version>
//! <key>\t<base64 of the value>
//! checksum <16 hex digits>
//! ```
//!
//! One line per key, sorted, each ending in `\n` (`\r\n` is accepted when parsing). Keys escape
//! `\\`, `\t`, `\n` and `\r` with a backslash. The `2` is the format's own version
//! (`DECISIONS.md`, "Track G, M1 UI, M14 save slots ..."): its last line is the XXH3-64 of every
//! line before it, each ending in `\n`, so a save cut short or altered is caught. Format 1, the
//! same without the checksum line, still reads.

use super::base64;
use engine_core::xxh3::xxh3_64;
use std::collections::BTreeMap;

const MAGIC: &str = "agentic-save";
const FORMAT: &str = "2";
const FORMAT_1: &str = "1";
const CHECKSUM: &str = "checksum ";

/// A parsed save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveText {
    pub namespace: String,
    pub version: u32,
    pub values: BTreeMap<String, Vec<u8>>,
}

/// Namespaces name files, so they use only ASCII letters, digits, `.`, `_` and `-`, and do not
/// start with `.`.
pub fn valid_namespace(namespace: &str) -> bool {
    !namespace.is_empty()
        && !namespace.starts_with('.')
        && namespace
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn escape_key(key: &str) -> String {
    let mut out = String::with_capacity(key.len());
    for c in key.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(c),
        }
    }
    out
}

fn unescape_key(escaped: &str) -> Result<String, String> {
    let mut out = String::with_capacity(escaped.len());
    let mut chars = escaped.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('\\') => out.push('\\'),
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            other => {
                return Err(format!(
                    "unknown escape \\{}",
                    other.map_or(String::new(), String::from)
                ));
            }
        }
    }
    Ok(out)
}

pub fn write_text(namespace: &str, version: u32, values: &BTreeMap<String, Vec<u8>>) -> String {
    let mut text = format!("{MAGIC} {FORMAT} {namespace} {version}\n");
    for (key, value) in values {
        text.push_str(&escape_key(key));
        text.push('\t');
        text.push_str(&base64::encode(value));
        text.push('\n');
    }
    let checksum = checksum_line(&text);
    text.push_str(&checksum);
    text
}

/// The checksum line for `body`, the lines before it.
fn checksum_line(body: &str) -> String {
    format!("{CHECKSUM}{:016x}\n", xxh3_64(body.as_bytes()))
}

/// A checksum line, which, unlike a key line, has no tab.
fn is_checksum_line(line: &str) -> bool {
    line.starts_with(CHECKSUM) && !line.contains('\t')
}

/// Checks format 2's checksum: the last non-empty line, over every line before it. Returns the
/// lines before it.
fn checked_lines<'a>(lines: &[&'a str]) -> Result<Vec<&'a str>, String> {
    let at = lines
        .iter()
        .position(|line| is_checksum_line(line))
        .ok_or("no checksum line: the save is cut short")?;
    if let Some(extra) = lines[at + 1..].iter().position(|line| !line.is_empty()) {
        return Err(format!(
            "line {}: text after the checksum line",
            at + extra + 2
        ));
    }
    let mut body = String::new();
    for line in &lines[..at] {
        body.push_str(line);
        body.push('\n');
    }
    let found = &lines[at][CHECKSUM.len()..];
    let valid = found.len() == 16 && found.bytes().all(|b| b.is_ascii_hexdigit());
    if !valid || checksum_line(&body).trim_end() != lines[at] {
        return Err(format!(
            "line {}: the checksum doesn't match: the save is damaged or cut short",
            at + 1
        ));
    }
    Ok(lines[..at].to_vec())
}

pub fn parse_text(text: &str) -> Result<SaveText, String> {
    let all: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    let header = all[0];
    let fields: Vec<&str> = header.split(' ').collect();
    if fields.len() != 4 || fields[0] != MAGIC {
        return Err(format!("line 1: not an {MAGIC} header"));
    }
    let checked = match fields[1] {
        FORMAT => checked_lines(&all)?,
        FORMAT_1 => all,
        other => return Err(format!("line 1: unknown format {other:?}")),
    };
    let lines = checked.into_iter().skip(1);
    let namespace = fields[2];
    if !valid_namespace(namespace) {
        return Err(format!("line 1: invalid namespace {namespace:?}"));
    }
    let version: u32 = fields[3]
        .parse()
        .map_err(|_| format!("line 1: invalid version {:?}", fields[3]))?;

    let mut values = BTreeMap::new();
    for (i, line) in lines.enumerate() {
        let number = i + 2;
        if line.is_empty() {
            continue;
        }
        let (key, encoded) = line
            .split_once('\t')
            .ok_or_else(|| format!("line {number}: no tab between key and value"))?;
        let key = unescape_key(key).map_err(|e| format!("line {number}: {e}"))?;
        let value = base64::decode(encoded).map_err(|e| format!("line {number}: {e}"))?;
        if values.insert(key, value).is_some() {
            return Err(format!("line {number}: duplicate key"));
        }
    }
    Ok(SaveText {
        namespace: namespace.to_string(),
        version,
        values,
    })
}
