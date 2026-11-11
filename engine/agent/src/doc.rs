//! Our own strict subset of TOML 1.0 (`DECISIONS.md`, 2026-11-09, "Track G, M15 style bible,
//! wave 1": no `toml` or `serde` dependency). Every file this reads is valid TOML, so the bible
//! could move to a full TOML reader later without changing a file.
//!
//! The subset:
//! - `#` comments, on their own line or after a value. Lines end in `\n` or `\r\n`.
//! - `key = value` with bare keys (ASCII letters, digits, `_` and `-`). No quoted or dotted keys.
//! - `[a.b]` table headers and `[[a.b]]` arrays of tables, with no spaces inside the brackets.
//! - Values: basic strings `"..."` on one line, with the escapes `\" \\ \n \t \r \b \f \uXXXX
//!   \UXXXXXXXX`; decimal integers (64-bit, no leading zeros); decimal floats (digits on both
//!   sides of a `.`, an optional exponent); `true` and `false`; arrays, which may span lines and
//!   hold comments and a trailing comma; inline tables `{ k = v }` on one line, with no trailing
//!   comma.
//! - Not read: literal and multi-line strings, dates and times, `inf` and `nan`, underscores in
//!   numbers, hex, octal and binary integers. Each gives an error that names it.
//!
//! TOML's rules on redefinition hold: a key or table is defined once, an inline table is never
//! extended, and `[[a]]` appends only to an array of tables.
//!
//! Every entry keeps the line it was defined on, so the bible's reader can name the line of an
//! unknown key or a bad value.

use crate::Error;
use std::collections::BTreeMap;

/// A value.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Str(String),
    Int(i64),
    Float(f64),
    Bool(bool),
    Array(Array),
    Table(Table),
}

/// An array: a value `[...]`, or an array of tables made by `[[...]]` headers.
#[derive(Clone, Debug, PartialEq)]
pub struct Array {
    pub items: Vec<Entry>,
    pub of_tables: bool,
}

/// How a table was made, which decides what may extend it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableKind {
    /// Made on the way to a deeper header, as `a` by `[a.b]`; a later `[a]` may still define it.
    Implicit,
    /// Made by a header, or the document's root.
    Header,
    /// Written `{ ... }`: sealed.
    Inline,
}

/// A table, its keys in sorted order.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    entries: BTreeMap<String, Entry>,
    kind: TableKind,
}

/// A value and the 1-based line it was defined on.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub item: Item,
    pub line: usize,
}

impl Table {
    pub fn new(kind: TableKind) -> Table {
        Table {
            entries: BTreeMap::new(),
            kind,
        }
    }

    pub fn get(&self, key: &str) -> Option<&Entry> {
        self.entries.get(key)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn kind(&self) -> TableKind {
        self.kind
    }

    /// The entries in key order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Entry)> {
        self.entries.iter().map(|(k, e)| (k.as_str(), e))
    }
}

/// Reads a document.
pub fn parse(text: &str) -> Result<Table, Error> {
    let mut p = Parser {
        text,
        pos: 0,
        line: 1,
    };
    let mut root = Table::new(TableKind::Header);
    let mut current: Vec<String> = Vec::new();
    loop {
        p.skip_gaps()?;
        if p.at_end() {
            return Ok(root);
        }
        let line = p.line;
        if p.peek() == Some(b'[') {
            let (path, array) = p.header()?;
            if array {
                open_array(&mut root, &path, line)?;
            } else {
                open_table(&mut root, &path, line)?;
            }
            current = path;
        } else {
            let (key, entry) = p.key_value()?;
            p.end_of_line()?;
            let table = walk(&mut root, &current, line)?;
            insert(table, key, entry)?;
        }
    }
}

struct Parser<'a> {
    text: &'a str,
    pos: usize,
    line: usize,
}

impl Parser<'_> {
    fn bytes(&self) -> &[u8] {
        self.text.as_bytes()
    }

    fn at_end(&self) -> bool {
        self.pos >= self.text.len()
    }

    fn peek(&self) -> Option<u8> {
        self.bytes().get(self.pos).copied()
    }

    fn peek_at(&self, ahead: usize) -> Option<u8> {
        self.bytes().get(self.pos + ahead).copied()
    }

    fn err(&self, message: impl Into<String>) -> Error {
        Error::at(self.line, message)
    }

    /// What is at the cursor, for an error.
    fn describe(&self) -> String {
        match self.text.get(self.pos..).and_then(|rest| rest.chars().next()) {
            None if self.at_end() => "the end of the file".into(),
            None => "a character".into(),
            Some('\n' | '\r') => "the end of the line".into(),
            Some(c) => format!("`{c}`"),
        }
    }

    fn skip_spaces(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.pos += 1;
        }
    }

    /// Steps over one line end, if the cursor is at one.
    fn newline(&mut self) -> Result<bool, Error> {
        match self.peek() {
            Some(b'\n') => {
                self.pos += 1;
                self.line += 1;
                Ok(true)
            }
            Some(b'\r') if self.peek_at(1) == Some(b'\n') => {
                self.pos += 2;
                self.line += 1;
                Ok(true)
            }
            Some(b'\r') => Err(self.err("a carriage return must be followed by a line feed")),
            _ => Ok(false),
        }
    }

    /// Steps over a `#` comment up to (not over) its line end.
    fn skip_comment(&mut self) -> Result<(), Error> {
        if self.peek() != Some(b'#') {
            return Ok(());
        }
        while let Some(c) = self.peek() {
            if c == b'\n' || (c == b'\r' && self.peek_at(1) == Some(b'\n')) {
                break;
            }
            if (c < 0x20 && c != b'\t') || c == 0x7f {
                return Err(self.err("a control character in a comment"));
            }
            self.pos += 1;
        }
        Ok(())
    }

    /// Spaces, comments and line ends: what may lie between lines, or between an array's items.
    fn skip_gaps(&mut self) -> Result<(), Error> {
        loop {
            self.skip_spaces();
            self.skip_comment()?;
            if !self.newline()? {
                return Ok(());
            }
        }
    }

    /// Spaces and an optional comment, then a line end or the end of the file.
    fn end_of_line(&mut self) -> Result<(), Error> {
        self.skip_spaces();
        self.skip_comment()?;
        if self.at_end() || self.newline()? {
            Ok(())
        } else {
            Err(self.err(format!(
                "expected the end of the line, found {}",
                self.describe()
            )))
        }
    }

    fn key(&mut self) -> Result<String, Error> {
        if matches!(self.peek(), Some(b'"' | b'\'')) {
            return Err(self.err(
                "quoted keys aren't supported; use a bare key of letters, digits, `_` and `-`",
            ));
        }
        let start = self.pos;
        while matches!(self.peek(), Some(c) if c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        {
            self.pos += 1;
        }
        if self.pos == start {
            return Err(self.err(format!("expected a key, found {}", self.describe())));
        }
        Ok(self.text[start..self.pos].to_string())
    }

    /// `[a.b]` or `[[a.b]]` and the rest of its line. Returns the path and whether it is an
    /// array of tables.
    fn header(&mut self) -> Result<(Vec<String>, bool), Error> {
        let array = self.peek_at(1) == Some(b'[');
        self.pos += if array { 2 } else { 1 };
        let no_spaces = |p: &Self| {
            if matches!(p.peek(), Some(b' ' | b'\t')) {
                Err(p.err("no spaces inside a table header"))
            } else {
                Ok(())
            }
        };
        no_spaces(self)?;
        let mut path = vec![self.key()?];
        while self.peek() == Some(b'.') {
            self.pos += 1;
            path.push(self.key()?);
        }
        no_spaces(self)?;
        let close = if array { "]]" } else { "]" };
        if !self.text[self.pos..].starts_with(close) {
            return Err(self.err(format!(
                "expected `{close}` to close the table header, found {}",
                self.describe()
            )));
        }
        self.pos += close.len();
        self.end_of_line()?;
        Ok((path, array))
    }

    fn key_value(&mut self) -> Result<(String, Entry), Error> {
        let line = self.line;
        let key = self.key()?;
        self.skip_spaces();
        if self.peek() == Some(b'.') {
            return Err(self.err("dotted keys aren't supported; use a [table] header"));
        }
        if self.peek() != Some(b'=') {
            return Err(self.err(format!(
                "expected `=` after `{key}`, found {}",
                self.describe()
            )));
        }
        self.pos += 1;
        self.skip_spaces();
        let item = self.value()?;
        Ok((key, Entry { item, line }))
    }

    fn value(&mut self) -> Result<Item, Error> {
        match self.peek() {
            Some(b'"') => self.string().map(Item::Str),
            Some(b'\'') => Err(self.err("literal strings ('...') aren't supported; use \"...\"")),
            Some(b'[') => self.array(),
            Some(b'{') => self.inline_table(),
            Some(c) if c.is_ascii_digit() || c == b'+' || c == b'-' => self.number(),
            Some(c) if c.is_ascii_alphabetic() => self.word(),
            _ => Err(self.err(format!(
                "expected a value (a string, number, true, false, array or inline table), found {}",
                self.describe()
            ))),
        }
    }

    fn word(&mut self) -> Result<Item, Error> {
        let start = self.pos;
        while matches!(self.peek(), Some(c) if c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        {
            self.pos += 1;
        }
        match &self.text[start..self.pos] {
            "true" => Ok(Item::Bool(true)),
            "false" => Ok(Item::Bool(false)),
            "inf" | "nan" => Err(self.err("inf and nan aren't supported")),
            word => Err(self.err(format!(
                "expected a value, found `{word}` (a string needs quotes)"
            ))),
        }
    }

    fn number(&mut self) -> Result<Item, Error> {
        let start = self.pos;
        while matches!(self.peek(), Some(c) if c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.' | b'_' | b':'))
        {
            self.pos += 1;
        }
        parse_number(&self.text[start..self.pos]).map_err(|m| self.err(m))
    }

    fn string(&mut self) -> Result<String, Error> {
        if self.text[self.pos..].starts_with("\"\"\"") {
            return Err(self.err("multi-line strings (\"\"\"...\"\"\") aren't supported"));
        }
        self.pos += 1;
        let mut out = String::new();
        loop {
            let Some(c) = self.peek() else {
                return Err(self.err("a string isn't closed with `\"`"));
            };
            match c {
                b'"' => {
                    self.pos += 1;
                    return Ok(out);
                }
                b'\\' => {
                    self.pos += 1;
                    out.push(self.escape()?);
                }
                b'\n' | b'\r' => return Err(self.err("a string must end on its line")),
                c if (c < 0x20 && c != b'\t') || c == 0x7f => {
                    return Err(self.err(
                        "a control character in a string; write it as an escape such as \\u0001",
                    ));
                }
                _ => {
                    let ch = self.text[self.pos..].chars().next().expect("not at the end");
                    out.push(ch);
                    self.pos += ch.len_utf8();
                }
            }
        }
    }

    fn escape(&mut self) -> Result<char, Error> {
        let Some(c) = self.peek() else {
            return Err(self.err("a string isn't closed with `\"`"));
        };
        let shown = self.describe();
        self.pos += 1;
        Ok(match c {
            b'"' => '"',
            b'\\' => '\\',
            b'n' => '\n',
            b't' => '\t',
            b'r' => '\r',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'u' => self.unicode(4)?,
            b'U' => self.unicode(8)?,
            _ => return Err(self.err(format!("unknown escape \\ before {shown}"))),
        })
    }

    fn unicode(&mut self, digits: usize) -> Result<char, Error> {
        let text = self.text;
        let hex = text
            .get(self.pos..self.pos + digits)
            .filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| self.err(format!("a Unicode escape needs {digits} hex digits")))?;
        let code = u32::from_str_radix(hex, 16).expect("hex digits");
        self.pos += digits;
        char::from_u32(code).ok_or_else(|| {
            self.err(format!(
                "the escape {hex} isn't a Unicode scalar value"
            ))
        })
    }

    fn array(&mut self) -> Result<Item, Error> {
        self.pos += 1;
        let mut items = Vec::new();
        loop {
            self.skip_gaps()?;
            match self.peek() {
                None => return Err(self.err("an array isn't closed with `]`")),
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                _ => {}
            }
            let line = self.line;
            let item = self.value()?;
            items.push(Entry { item, line });
            self.skip_gaps()?;
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                None => return Err(self.err("an array isn't closed with `]`")),
                _ => {
                    return Err(self.err(format!(
                        "expected `,` or `]` in an array, found {}",
                        self.describe()
                    )));
                }
            }
        }
        Ok(Item::Array(Array {
            items,
            of_tables: false,
        }))
    }

    /// Spaces inside an inline table, which must not reach a line end or a comment.
    fn inline_gap(&mut self) -> Result<(), Error> {
        self.skip_spaces();
        if matches!(self.peek(), Some(b'\n' | b'\r' | b'#')) {
            Err(self.err("an inline table must stay on one line"))
        } else {
            Ok(())
        }
    }

    fn inline_table(&mut self) -> Result<Item, Error> {
        self.pos += 1;
        let mut table = Table::new(TableKind::Inline);
        self.inline_gap()?;
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Item::Table(table));
        }
        loop {
            self.inline_gap()?;
            let (key, entry) = self.key_value()?;
            insert(&mut table, key, entry)?;
            self.inline_gap()?;
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                    self.inline_gap()?;
                    if self.peek() == Some(b'}') {
                        return Err(self.err("a trailing comma isn't allowed in an inline table"));
                    }
                }
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Item::Table(table));
                }
                None => return Err(self.err("an inline table isn't closed with `}`")),
                _ => {
                    return Err(self.err(format!(
                        "expected `,` or `}}` in an inline table, found {}",
                        self.describe()
                    )));
                }
            }
        }
    }
}

fn not_a_number(token: &str) -> String {
    format!("`{token}` isn't a number this format reads")
}

/// `dddd-dd-dd...` or anything with a `:`, the shapes of TOML's dates and times.
fn looks_like_date(token: &str) -> bool {
    let b = token.as_bytes();
    token.contains(':')
        || (b.len() >= 10
            && b[..4].iter().all(u8::is_ascii_digit)
            && b[4] == b'-'
            && b[5..7].iter().all(u8::is_ascii_digit)
            && b[7] == b'-')
}

fn parse_number(token: &str) -> Result<Item, String> {
    let unsigned = token.strip_prefix(['+', '-']).unwrap_or(token);
    if unsigned == "inf" || unsigned == "nan" {
        return Err("inf and nan aren't supported".into());
    }
    if token.contains('_') {
        return Err(format!(
            "`{token}`: underscores in numbers aren't supported"
        ));
    }
    if looks_like_date(token) {
        return Err(format!(
            "`{token}`: dates and times aren't supported; write the date as a string, \"{token}\""
        ));
    }
    let b = unsigned.as_bytes();
    if b.len() > 1 && b[0] == b'0' && matches!(b[1], b'x' | b'o' | b'b') {
        return Err(format!(
            "`{token}`: hex, octal and binary numbers aren't supported"
        ));
    }
    let whole = b.iter().take_while(|c| c.is_ascii_digit()).count();
    if whole == 0 {
        return Err(not_a_number(token));
    }
    if whole > 1 && b[0] == b'0' {
        return Err(format!("`{token}`: a leading zero isn't allowed"));
    }
    let mut i = whole;
    let mut float = false;
    if b.get(i) == Some(&b'.') {
        let fraction = b[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
        if fraction == 0 {
            return Err(not_a_number(token));
        }
        i += 1 + fraction;
        float = true;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(b.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let exponent = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        if exponent == 0 {
            return Err(not_a_number(token));
        }
        i += exponent;
        float = true;
    }
    if i != b.len() {
        return Err(not_a_number(token));
    }
    if float {
        let value: f64 = token.parse().map_err(|_| not_a_number(token))?;
        if !value.is_finite() {
            return Err(format!("`{token}` is out of range"));
        }
        Ok(Item::Float(value))
    } else {
        token
            .parse::<i64>()
            .map(Item::Int)
            .map_err(|_| format!("`{token}` is out of range for a 64-bit integer"))
    }
}

fn insert(table: &mut Table, key: String, entry: Entry) -> Result<(), Error> {
    if let Some(old) = table.entries.get(&key) {
        return Err(Error::at(
            entry.line,
            format!("`{key}` is defined twice (first on line {})", old.line),
        ));
    }
    table.entries.insert(key, entry);
    Ok(())
}

/// The table `key` names in `table`, made implicitly if absent. An array of tables gives its
/// last table, as TOML's headers do.
fn descend<'t>(table: &'t mut Table, key: &str, line: usize) -> Result<&'t mut Table, Error> {
    let entry = table
        .entries
        .entry(key.to_string())
        .or_insert_with(|| Entry {
            item: Item::Table(Table::new(TableKind::Implicit)),
            line,
        });
    let defined = entry.line;
    match &mut entry.item {
        Item::Table(t) if t.kind != TableKind::Inline => Ok(t),
        Item::Table(_) => Err(Error::at(
            line,
            format!("`{key}` is an inline table (line {defined}), so it can't be extended"),
        )),
        Item::Array(a) if a.of_tables => match a.items.last_mut() {
            Some(Entry {
                item: Item::Table(t),
                ..
            }) => Ok(t),
            _ => Err(Error::at(line, format!("`{key}` holds no table"))),
        },
        _ => Err(Error::at(
            line,
            format!("`{key}` is already a value (line {defined}), not a table"),
        )),
    }
}

fn walk<'t>(root: &'t mut Table, path: &[String], line: usize) -> Result<&'t mut Table, Error> {
    let mut table = root;
    for key in path {
        table = descend(table, key, line)?;
    }
    Ok(table)
}

fn open_table(root: &mut Table, path: &[String], line: usize) -> Result<(), Error> {
    let (last, parents) = path.split_last().expect("a header has a key");
    let name = path.join(".");
    let parent = walk(root, parents, line)?;
    match parent.entries.get_mut(last) {
        None => {
            parent.entries.insert(
                last.clone(),
                Entry {
                    item: Item::Table(Table::new(TableKind::Header)),
                    line,
                },
            );
            Ok(())
        }
        Some(entry) => {
            let defined = entry.line;
            match &mut entry.item {
                Item::Table(t) if t.kind == TableKind::Implicit => {
                    t.kind = TableKind::Header;
                    entry.line = line;
                    Ok(())
                }
                Item::Table(t) if t.kind == TableKind::Header => Err(Error::at(
                    line,
                    format!("table [{name}] is defined twice (first on line {defined})"),
                )),
                _ => Err(Error::at(
                    line,
                    format!("[{name}] names `{last}`, already defined on line {defined}"),
                )),
            }
        }
    }
}

fn open_array(root: &mut Table, path: &[String], line: usize) -> Result<(), Error> {
    let (last, parents) = path.split_last().expect("a header has a key");
    let name = path.join(".");
    let parent = walk(root, parents, line)?;
    let fresh = Entry {
        item: Item::Table(Table::new(TableKind::Header)),
        line,
    };
    match parent.entries.get_mut(last) {
        None => {
            parent.entries.insert(
                last.clone(),
                Entry {
                    item: Item::Array(Array {
                        items: vec![fresh],
                        of_tables: true,
                    }),
                    line,
                },
            );
            Ok(())
        }
        Some(Entry {
            item: Item::Array(a),
            ..
        }) if a.of_tables => {
            a.items.push(fresh);
            Ok(())
        }
        Some(entry) => Err(Error::at(
            line,
            format!(
                "[[{name}]] names `{last}`, already defined on line {} as something other than an array of tables",
                entry.line
            ),
        )),
    }
}

/// The document as text in the subset: each table's values first, in key order, then its
/// tables as headers. Reading it back gives the same canonical form.
pub fn write(table: &Table) -> String {
    let mut out = String::new();
    write_body(&mut out, &[], table);
    out
}

fn is_inline(item: &Item) -> bool {
    match item {
        Item::Table(t) => t.kind == TableKind::Inline,
        Item::Array(a) => !a.of_tables,
        _ => true,
    }
}

fn write_header(out: &mut String, path: &[&str], array: bool) {
    if !out.is_empty() {
        out.push('\n');
    }
    let (open, close) = if array { ("[[", "]]") } else { ("[", "]") };
    out.push_str(open);
    out.push_str(&path.join("."));
    out.push_str(close);
    out.push('\n');
}

fn write_body(out: &mut String, path: &[&str], table: &Table) {
    for (key, entry) in &table.entries {
        if is_inline(&entry.item) {
            out.push_str(key);
            out.push_str(" = ");
            write_inline(out, &entry.item);
            out.push('\n');
        }
    }
    for (key, entry) in &table.entries {
        let mut inner = path.to_vec();
        inner.push(key);
        match &entry.item {
            Item::Table(t) if t.kind != TableKind::Inline => {
                if t.entries.is_empty() || t.entries.values().any(|e| is_inline(&e.item)) {
                    write_header(out, &inner, false);
                }
                write_body(out, &inner, t);
            }
            Item::Array(a) if a.of_tables => {
                for e in &a.items {
                    if let Item::Table(t) = &e.item {
                        write_header(out, &inner, true);
                        write_body(out, &inner, t);
                    }
                }
            }
            _ => {}
        }
    }
}

fn write_inline(out: &mut String, item: &Item) {
    match item {
        Item::Str(s) => write_string(out, s),
        Item::Int(i) => out.push_str(&i.to_string()),
        // Debug prints the shortest text that reads back to the same f64, always with a `.` or
        // an exponent, so it reads back as a float.
        Item::Float(f) => out.push_str(&format!("{f:?}")),
        Item::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Item::Array(a) => {
            out.push('[');
            for (i, e) in a.items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_inline(out, &e.item);
            }
            out.push(']');
        }
        Item::Table(t) => {
            if t.entries.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push_str("{ ");
            for (i, (k, e)) in t.entries.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(k);
                out.push_str(" = ");
                write_inline(out, &e.item);
            }
            out.push_str(" }");
        }
    }
}

/// Text as a basic string of the subset, quoted and escaped, for code that writes a file a line
/// at a time (the provenance log) rather than from a [`Table`].
pub fn quote(s: &str) -> String {
    let mut out = String::new();
    write_string(&mut out, s);
    out
}

fn write_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\u{:04X}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// The document's canonical bytes: tables in key order, arrays in order, and nothing of
/// comments, spacing, line ends or whether a table was written inline. Numbers go by value (the
/// owner, Nov 9): a whole float is written as the integer it equals, so `1`, `1.0` and `1e0` are
/// one value, as are `0` and `-0.0`; other floats go by their bits. An integer too large for an
/// exact f64 keeps every digit.
pub fn canonical(table: &Table) -> Vec<u8> {
    let mut out = Vec::new();
    put_table(&mut out, table);
    out
}

/// xxh3-64 of the canonical bytes (`DECISIONS.md`, 2026-11-09: "a format version plus an xxh3
/// content hash, recorded in provenance").
pub fn content_hash(table: &Table) -> u64 {
    engine_core::xxh3::xxh3_64(&canonical(table))
}

fn put_len(out: &mut Vec<u8>, n: usize) {
    out.extend_from_slice(&(n as u64).to_le_bytes());
}

fn put_integer(out: &mut Vec<u8>, i: i64) {
    out.push(b'i');
    out.extend_from_slice(&i.to_le_bytes());
}

/// The integer a float equals exactly, if it is whole and in i64's range. `-0.0` gives 0.
fn whole(f: f64) -> Option<i64> {
    // 2^63 is exact as an f64; i64 holds -2^63 to 2^63 - 1.
    const LIMIT: f64 = 9_223_372_036_854_775_808.0;
    (f.fract() == 0.0 && (-LIMIT..LIMIT).contains(&f)).then_some(f as i64)
}

fn put_table(out: &mut Vec<u8>, table: &Table) {
    out.push(b't');
    put_len(out, table.entries.len());
    for (key, entry) in &table.entries {
        put_len(out, key.len());
        out.extend_from_slice(key.as_bytes());
        put_item(out, &entry.item);
    }
}

fn put_item(out: &mut Vec<u8>, item: &Item) {
    match item {
        Item::Str(s) => {
            out.push(b's');
            put_len(out, s.len());
            out.extend_from_slice(s.as_bytes());
        }
        Item::Int(i) => put_integer(out, *i),
        Item::Float(f) => match whole(*f) {
            Some(i) => put_integer(out, i),
            None => {
                out.push(b'f');
                out.extend_from_slice(&f.to_bits().to_le_bytes());
            }
        },
        Item::Bool(b) => {
            out.push(b'b');
            out.push(u8::from(*b));
        }
        Item::Array(a) => {
            out.push(b'a');
            put_len(out, a.items.len());
            for e in &a.items {
                put_item(out, &e.item);
            }
        }
        Item::Table(t) => put_table(out, t),
    }
}
