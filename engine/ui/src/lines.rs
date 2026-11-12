//! The line table: a game's dialogue, one line per text line (3d step 7; `DECISIONS.md`,
//! "3d's remaining parts, the design questions", Q8, and "3d step 7, the line table's format
//! and budget"; checklist trait 26, "dialogue at scale").
//!
//! The file is plain text that writers edit by hand and that ships as is:
//!
//! ```text
//! # The elder, at the harvest.
//! elder.greet.1 | Elder | elder_greet_1 | Welcome to the harvest, friend.
//! elder.greet.2 | Elder |               | Mind the fire \| it bites.
//! ```
//!
//! Each line is `id | speaker | audio | text`. Spaces around fields are trimmed; `audio` may
//! be empty; the text is everything after the third bar, where `\|` is a bar and `\\` a
//! backslash. Blank lines and lines starting with `#` are skipped. Ids are unique and have
//! no spaces or bars. Branching dialogue is the game's (or Living Minds'); this only holds
//! the lines.

use std::collections::HashMap;

/// One line of dialogue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub id: String,
    pub speaker: String,
    /// The audio id of a recorded or generated read of the line, if it has one.
    pub audio: Option<String>,
    pub text: String,
}

impl Line {
    /// A stable number for the line, from its id: the seed a voice hashes its syllables from
    /// (`engine_audio::VoiceDesc::syllable`), so a line sounds the same wherever it sits in
    /// the file.
    pub fn key(&self) -> u64 {
        engine_core::xxh3::xxh3_64(self.id.as_bytes())
    }
}

/// Why a line table didn't load; `line` counts from 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinesError {
    /// Fewer than three bars.
    MissingField { line: usize },
    /// An empty id, or one with whitespace.
    BadId { line: usize },
    EmptySpeaker { line: usize },
    /// An id used before, and the line it was first used on.
    DuplicateId { line: usize, first: usize },
    /// A backslash before something other than `|` or `\`.
    BadEscape { line: usize },
}

/// A loaded line table.
#[derive(Clone, Debug, Default)]
pub struct LineTable {
    lines: Vec<Line>,
    index: HashMap<String, usize>,
}

/// Splits `rest` at the first unescaped bar.
fn field(rest: &str) -> Option<(&str, &str)> {
    let bytes = rest.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'|' => return Some((&rest[..i], &rest[i + 1..])),
            _ => i += 1,
        }
    }
    None
}

/// Undoes `\|` and `\\`.
fn unescape(text: &str, line: usize) -> Result<String, LinesError> {
    if !text.contains('\\') {
        return Ok(text.to_string());
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some(e @ ('|' | '\\')) => out.push(e),
                _ => return Err(LinesError::BadEscape { line }),
            }
        } else {
            out.push(c);
        }
    }
    Ok(out)
}

impl LineTable {
    /// Parses a line table (see the module's notes).
    pub fn parse(source: &str) -> Result<LineTable, LinesError> {
        let mut table = LineTable {
            lines: Vec::new(),
            index: HashMap::new(),
        };
        // The file line each table line came from, for naming a duplicate's first use.
        let mut numbers: Vec<usize> = Vec::new();
        for (n, raw) in source.lines().enumerate() {
            let number = n + 1;
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let missing = LinesError::MissingField { line: number };
            let (id, rest) = field(trimmed).ok_or(missing.clone())?;
            let (speaker, rest) = field(rest).ok_or(missing.clone())?;
            let (audio, text) = field(rest).ok_or(missing)?;
            let id = id.trim();
            if id.is_empty() || id.contains(char::is_whitespace) || id.contains('\\') {
                return Err(LinesError::BadId { line: number });
            }
            let speaker = unescape(speaker.trim(), number)?;
            if speaker.is_empty() {
                return Err(LinesError::EmptySpeaker { line: number });
            }
            if let Some(&earlier) = table.index.get(id) {
                return Err(LinesError::DuplicateId {
                    line: number,
                    first: numbers[earlier],
                });
            }
            numbers.push(number);
            let audio = unescape(audio.trim(), number)?;
            table.index.insert(id.to_string(), table.lines.len());
            table.lines.push(Line {
                id: id.to_string(),
                speaker,
                audio: (!audio.is_empty()).then_some(audio),
                text: unescape(text.trim(), number)?,
            });
        }
        Ok(table)
    }

    /// The line with `id`.
    pub fn get(&self, id: &str) -> Option<&Line> {
        self.index.get(id).map(|&i| &self.lines[i])
    }

    /// Every line, in file order.
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}
