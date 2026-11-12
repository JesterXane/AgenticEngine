//! The dialogue corpus's manifest and cleaning (`DECISIONS.md`, "Living Minds dialogue corpus").
//!
//! - **The manifest** is a JSON file in git that names every source text: its Project Gutenberg
//!   number, title, author, what was seen of its spelling, and, once fetched, its size and
//!   SHA-256. The spec's D2 asks for exactly this: "a corpus manifest that lists the source of
//!   every training text".
//! - **The books are never committed.** They are fetched by rsync from a mirror Project
//!   Gutenberg names, since its robot policy keeps automated tools off its website.
//! - **[`strip_gutenberg`]** cuts Project Gutenberg's own header and licence off a book, so the
//!   model isn't taught to write them.
//!
//! Plain Rust, with no Burn in it.

use engine_core::json::{self, Json};
use engine_core::sha256;

/// What was seen of a book's spelling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spelling {
    /// Modern spelling, in the sample read.
    Modernised,
    /// The spelling of its own day ("giue", "vpon"), in the sample read.
    Original,
    /// Nobody looked.
    NotChecked,
}

impl Spelling {
    fn name(self) -> &'static str {
        match self {
            Spelling::Modernised => "modernised",
            Spelling::Original => "original",
            Spelling::NotChecked => "not checked",
        }
    }

    fn named(name: &str) -> Option<Spelling> {
        [
            Spelling::Modernised,
            Spelling::Original,
            Spelling::NotChecked,
        ]
        .into_iter()
        .find(|spelling| spelling.name() == name)
    }
}

/// One source text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Book {
    /// Its Project Gutenberg ebook number.
    pub number: u32,
    pub title: String,
    pub author: String,
    pub spelling: Spelling,
    /// What a reader of the corpus should know: verse, footnotes, an edition's date.
    pub notes: String,
    /// The file's size in bytes: as listed when the book was chosen, then as fetched.
    pub bytes: Option<u64>,
    /// The fetched file's SHA-256, in hex. Nothing until it has been fetched and recorded.
    pub sha256: Option<String>,
}

impl Book {
    /// The name of the book's file in the corpus folder.
    pub fn file_name(&self) -> String {
        format!("pg{}.txt", self.number)
    }

    /// Records a fetched file's size and checksum.
    pub fn record(&mut self, file: &[u8]) {
        self.bytes = Some(file.len() as u64);
        self.sha256 = Some(sha256::hex_digest(file));
    }

    /// Checks a file against the recorded checksum. An error says which book, and what its
    /// checksum is against what was recorded.
    pub fn check(&self, file: &[u8]) -> Result<(), String> {
        let Some(recorded) = &self.sha256 else {
            return Err(format!(
                "book {} has no checksum recorded yet, so its file can't be checked",
                self.number
            ));
        };
        let found = sha256::hex_digest(file);
        if &found == recorded {
            Ok(())
        } else {
            Err(format!(
                "book {}: the file's SHA-256 is {found}, and {recorded} was recorded; the text changed or the file is damaged",
                self.number
            ))
        }
    }
}

/// The corpus: where its books are fetched from, and which they are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    /// Where the texts come from, in words.
    pub source: String,
    /// The rsync address of the mirror's module, such as `rsync.ibiblio.org::gutenberg-epub`.
    pub mirror: String,
    /// A book's path under the mirror's module, with `{number}` for its number.
    pub path: String,
    pub books: Vec<Book>,
}

/// A text member, or nothing if it is missing or isn't text.
fn text_of(entry: &Json, key: &str) -> Option<String> {
    entry.get(key).and_then(Json::as_str).map(str::to_owned)
}

impl Manifest {
    /// Reads a manifest. Every problem found is reported, not only the first.
    pub fn parse(text: &str) -> Result<Manifest, Vec<String>> {
        let document = json::parse(text).map_err(|error| vec![format!("not JSON: {error:?}")])?;
        let mut errors = Vec::new();
        let mut required = |key: &str, what: &str| -> String {
            match text_of(&document, key) {
                Some(value) if !value.is_empty() => value,
                _ => {
                    errors.push(format!("{key}: missing or empty; it is {what}"));
                    String::new()
                }
            }
        };
        let mirror = required("mirror", "the rsync address of the mirror's module");
        let path = required(
            "path",
            "a book's path under the module, with {number} for its number",
        );
        let source = text_of(&document, "source").unwrap_or_default();

        let mut books: Vec<Book> = Vec::new();
        let entries = document.get("books").and_then(Json::as_array);
        if entries.is_none() {
            errors.push("books: missing; it is the list of source texts".to_owned());
        }
        for (at, entry) in entries.unwrap_or_default().iter().enumerate() {
            let place = at + 1;
            let number = entry
                .get("number")
                .and_then(Json::as_u64)
                .and_then(|number| u32::try_from(number).ok());
            match number {
                None => errors.push(format!(
                    "book {place}: number is missing; it is the Project Gutenberg ebook number"
                )),
                Some(number) if books.iter().any(|book| book.number == number) => {
                    errors.push(format!("book {place}: number {number} is listed twice"));
                }
                Some(_) => {}
            }
            let spelling = text_of(entry, "spelling").unwrap_or_default();
            let known = Spelling::named(&spelling);
            if known.is_none() {
                errors.push(format!(
                    "book {place}: spelling is {spelling:?}; it is modernised, original or not checked"
                ));
            }
            let sha256 = match entry.get("sha256") {
                None | Some(Json::Null) => None,
                Some(value) => match value.as_str() {
                    Some(hex) if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) => {
                        Some(hex.to_owned())
                    }
                    _ => {
                        errors.push(format!("book {place}: sha256 isn't 64 hex digits or null"));
                        None
                    }
                },
            };
            books.push(Book {
                number: number.unwrap_or(0),
                title: text_of(entry, "title").unwrap_or_default(),
                author: text_of(entry, "author").unwrap_or_default(),
                spelling: known.unwrap_or(Spelling::NotChecked),
                notes: text_of(entry, "notes").unwrap_or_default(),
                bytes: entry.get("bytes").and_then(Json::as_u64),
                sha256,
            });
        }
        if errors.is_empty() {
            Ok(Manifest {
                source,
                mirror,
                path,
                books,
            })
        } else {
            Err(errors)
        }
    }

    /// Where rsync fetches a book from: the mirror's module and the book's path under it.
    pub fn rsync_source(&self, book: &Book) -> String {
        format!(
            "{}/{}",
            self.mirror,
            self.path.replace("{number}", &book.number.to_string())
        )
    }

    /// The manifest as JSON, a book to a line, so a change to one book is one line of a diff.
    pub fn to_json(&self) -> String {
        let optional = |value: Option<String>| value.unwrap_or_else(|| "null".to_owned());
        let mut text = format!(
            "{{\n  \"source\": {},\n  \"mirror\": {},\n  \"path\": {},\n  \"books\": [\n",
            json::quote(&self.source),
            json::quote(&self.mirror),
            json::quote(&self.path)
        );
        for (at, book) in self.books.iter().enumerate() {
            text.push_str(&format!(
                "    {{ \"number\": {}, \"title\": {}, \"author\": {}, \"spelling\": {}, \"notes\": {}, \"bytes\": {}, \"sha256\": {} }}{}\n",
                book.number,
                json::quote(&book.title),
                json::quote(&book.author),
                json::quote(book.spelling.name()),
                json::quote(&book.notes),
                optional(book.bytes.map(|bytes| bytes.to_string())),
                optional(book.sha256.as_deref().map(json::quote)),
                if at + 1 < self.books.len() { "," } else { "" }
            ));
        }
        text.push_str("  ]\n}\n");
        text
    }
}

/// Whether a line is one of Project Gutenberg's markers: `*** START OF THE PROJECT GUTENBERG
/// EBOOK ... ***`, or the same with `END`, or the older `THIS PROJECT GUTENBERG`.
fn is_marker(line: &str, which: &str) -> bool {
    let line = line.trim();
    line.strip_prefix("***")
        .map(str::trim_start)
        .and_then(|rest| rest.strip_prefix(which))
        .is_some_and(|rest| rest.contains("PROJECT GUTENBERG"))
}

/// A book's own text: what lies between Project Gutenberg's start and end markers, with the
/// blank space at each end cut off. A text with no start marker is kept from its beginning, and
/// one with no end marker to its end.
///
/// The markers' wording is as I know it from Project Gutenberg's files; it is checked against
/// the fetched books when the corpus is first built.
pub fn strip_gutenberg(text: &str) -> &str {
    let mut start = 0;
    let mut end = text.len();
    let mut started = false;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let after = at + line.len();
        if !started && is_marker(line, "START OF") {
            start = after;
            started = true;
        } else if is_marker(line, "END OF") && at >= start {
            end = at;
            break;
        }
        at = after;
    }
    text[start..end].trim()
}
