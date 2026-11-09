//! Step 2 of `docs/design/g-style-bible.md`: our own strict TOML-subset reader (DECISIONS.md,
//! 2026-11-09, "Track G, M15 style bible, wave 1"), then the bible's format version and unknown
//! keys.

use engine_agent::bible::Bible;
use engine_agent::doc::{self, Item, Table};

fn parse(text: &str) -> Table {
    match doc::parse(text) {
        Ok(t) => t,
        Err(e) => panic!("{e}\n{text}"),
    }
}

fn error(text: &str) -> engine_agent::Error {
    match doc::parse(text) {
        Ok(_) => panic!("expected an error for:\n{text}"),
        Err(e) => e,
    }
}

fn item<'t>(table: &'t Table, path: &str) -> &'t Item {
    let mut t = table;
    let keys: Vec<&str> = path.split('.').collect();
    for key in &keys[..keys.len() - 1] {
        match &t.get(key).unwrap_or_else(|| panic!("no {key}")).item {
            Item::Table(inner) => t = inner,
            other => panic!("{key} is {other:?}"),
        }
    }
    &t.get(keys[keys.len() - 1])
        .unwrap_or_else(|| panic!("no {path}"))
        .item
}

#[test]
fn scalars() {
    let t = parse(
        "s = \"a \\\"q\\\" \\\\ \\n \\t \\u00e9 \\U0001F600 é\"\ni = -42\nz = 0\np = +7\nf = 3.25\ne = 1e-7\nE = -2.5E+3\nt = true\nn = false\nempty = \"\"\n",
    );
    assert_eq!(*item(&t, "s"), Item::Str("a \"q\" \\ \n \t é 😀 é".into()));
    assert_eq!(*item(&t, "i"), Item::Int(-42));
    assert_eq!(*item(&t, "z"), Item::Int(0));
    assert_eq!(*item(&t, "p"), Item::Int(7));
    assert_eq!(*item(&t, "f"), Item::Float(3.25));
    assert_eq!(*item(&t, "e"), Item::Float(1e-7));
    assert_eq!(*item(&t, "E"), Item::Float(-2500.0));
    assert_eq!(*item(&t, "t"), Item::Bool(true));
    assert_eq!(*item(&t, "n"), Item::Bool(false));
    assert_eq!(*item(&t, "empty"), Item::Str(String::new()));
}

#[test]
fn comments_are_kept_out_of_values() {
    let t = parse("# a comment line\n  # indented\na = \"x # not a comment\" # a comment\nb = 2# tight\n");
    assert_eq!(*item(&t, "a"), Item::Str("x # not a comment".into()));
    assert_eq!(*item(&t, "b"), Item::Int(2));
    assert_eq!(t.len(), 2);
}

#[test]
fn tables_and_arrays_of_tables() {
    let t = parse(
        "top = 1\n[a]\nx = 1\n[a.b]\ny = 2\n[[list]]\nn = 1\n[list.inner]\nk = \"first\"\n[[list]]\nn = 2\n",
    );
    assert_eq!(*item(&t, "top"), Item::Int(1));
    assert_eq!(*item(&t, "a.x"), Item::Int(1));
    assert_eq!(*item(&t, "a.b.y"), Item::Int(2));
    let Item::Array(list) = item(&t, "list") else {
        panic!("list is not an array")
    };
    assert_eq!(list.items.len(), 2);
    let Item::Table(first) = &list.items[0].item else {
        panic!()
    };
    assert_eq!(first.get("n").unwrap().item, Item::Int(1));
    assert_eq!(*item(first, "inner.k"), Item::Str("first".into()));
    let Item::Table(second) = &list.items[1].item else {
        panic!()
    };
    assert_eq!(second.get("n").unwrap().item, Item::Int(2));
    assert!(second.get("inner").is_none());
}

#[test]
fn a_deeper_header_first_makes_its_parent_implicitly() {
    let t = parse("[a.b]\ny = 2\n[a]\nx = 1\n");
    assert_eq!(*item(&t, "a.x"), Item::Int(1));
    assert_eq!(*item(&t, "a.b.y"), Item::Int(2));
}

#[test]
fn arrays_span_lines_with_comments_and_a_trailing_comma() {
    let t = parse("a = [\n  1, # one\n  2,\n\n  # between\n  3,\n]\nb = []\nc = [[1, 2], [\"x\"]]\n");
    let Item::Array(a) = item(&t, "a") else {
        panic!()
    };
    let values: Vec<&Item> = a.items.iter().map(|e| &e.item).collect();
    assert_eq!(values, [&Item::Int(1), &Item::Int(2), &Item::Int(3)]);
    assert_eq!(a.items[2].line, 6);
    let Item::Array(b) = item(&t, "b") else {
        panic!()
    };
    assert!(b.items.is_empty());
    let Item::Array(c) = item(&t, "c") else {
        panic!()
    };
    assert_eq!(c.items.len(), 2);
}

#[test]
fn inline_tables() {
    let t = parse("r = { value = 0.5, status = \"pending\", nested = { k = [1, 2] } }\ne = {}\n");
    assert_eq!(*item(&t, "r.value"), Item::Float(0.5));
    assert_eq!(*item(&t, "r.status"), Item::Str("pending".into()));
    let Item::Array(k) = item(&t, "r.nested.k") else {
        panic!()
    };
    assert_eq!(k.items.len(), 2);
    let Item::Table(e) = item(&t, "e") else {
        panic!()
    };
    assert_eq!(e.len(), 0);
}

#[test]
fn crlf_line_ends_are_accepted() {
    let t = parse("a = 1\r\n[b]\r\nc = \"x\" # c\r\n");
    assert_eq!(*item(&t, "a"), Item::Int(1));
    assert_eq!(*item(&t, "b.c"), Item::Str("x".into()));
}

#[test]
fn entries_remember_their_line() {
    let t = parse("\n\na = 1\n[b]\n\nc = 2\n");
    assert_eq!(t.get("a").unwrap().line, 3);
    assert_eq!(t.get("b").unwrap().line, 4);
    let Item::Table(b) = &t.get("b").unwrap().item else {
        panic!()
    };
    assert_eq!(b.get("c").unwrap().line, 6);
}

#[test]
fn errors_name_their_line() {
    let e = error("a = 1\nb = 2\na = 3\n");
    assert_eq!(e.line, 3);
    assert!(e.message.contains("`a`"), "{e}");
    assert!(e.message.contains("line 1"), "{e}");
    assert_eq!(e.to_string(), format!("line 3: {}", e.message));
}

#[test]
fn redefinitions_are_rejected() {
    // A table twice.
    assert_eq!(error("[a]\nx = 1\n[a]\ny = 2\n").line, 3);
    // A value, then a table of that name.
    assert_eq!(error("a = 1\n[a]\n").line, 2);
    // An inline table can't be extended.
    assert_eq!(error("a = { x = 1 }\n[a.b]\n").line, 2);
    // A table, then an array of tables of that name, and the other way round.
    assert_eq!(error("[a]\n[[a]]\n").line, 2);
    assert_eq!(error("[[a]]\n[a]\n").line, 2);
    // A static array can't be appended to.
    assert_eq!(error("a = [1]\n[[a]]\n").line, 2);
    // A key set in a table that a header made.
    assert_eq!(error("[a.b]\n[a]\nb = 1\n").line, 3);
    // A duplicate key in an inline table.
    assert_eq!(error("a = { x = 1, x = 2 }\n").line, 1);
}

#[test]
fn whats_outside_the_subset_is_rejected_clearly() {
    let cases: [(&str, &str); 19] = [
        ("a = 'literal'\n", "literal"),
        ("a = \"\"\"multi\"\"\"\n", "multi-line"),
        ("a.b = 1\n", "dotted"),
        ("\"a\" = 1\n", "quoted"),
        ("[\"a\"]\n", "quoted"),
        ("[ a ]\n", "space"),
        ("a = 2026-11-09\n", "date"),
        ("a = inf\n", "inf"),
        ("a = nan\n", "nan"),
        ("a = 1_000\n", "underscore"),
        ("a = 0x1f\n", "hex"),
        ("a = 007\n", "leading zero"),
        ("a = .5\n", "number"),
        ("a = 5.\n", "number"),
        ("a = { x = 1, }\n", "trailing comma"),
        ("a = { x = 1,\n y = 2 }\n", "one line"),
        ("a = 1\rb = 2\n", "carriage return"),
        ("a = \"\\x41\"\n", "escape"),
        ("a = 1e400\n", "range"),
    ];
    for (text, word) in cases {
        let e = error(text);
        assert!(
            e.message.to_lowercase().contains(word),
            "{text:?}: {e} should mention {word:?}"
        );
    }
}

#[test]
fn malformed_text_is_rejected() {
    assert_eq!(error("a = \"open\nb = 1\n").line, 1);
    assert_eq!(error("a = 1 2\n").line, 1);
    assert_eq!(error("a =\n").line, 1);
    assert_eq!(error("= 1\n").line, 1);
    assert_eq!(error("a 1\n").line, 1);
    assert_eq!(error("[a\n").line, 1);
    assert_eq!(error("[[a]\n").line, 1);
    assert_eq!(error("[a]]\n").line, 1);
    assert_eq!(error("a = [1, 2\n").line, 2);
    assert_eq!(error("a = [1 2]\n").line, 1);
    assert_eq!(error("a = truely\n").line, 1);
    assert_eq!(error("a = 9223372036854775808\n").line, 1);
    assert_eq!(error("a = \"tab\u{1}\"\n").line, 1);
    assert_eq!(error("a = \"\\ud800\"\n").line, 1);
}

#[test]
fn integer_limits() {
    let t = parse("a = 9223372036854775807\nb = -9223372036854775808\n");
    assert_eq!(*item(&t, "a"), Item::Int(i64::MAX));
    assert_eq!(*item(&t, "b"), Item::Int(i64::MIN));
}

#[test]
fn written_text_reads_back_the_same() {
    let texts = [
        include_str!("fixtures/minimal.toml"),
        include_str!("fixtures/glassworks.toml"),
        "a = \"quote \\\" tab \\t nl \\n bell \\u0007 é\"\nf = [0.1, -0.0, 1e-7, 1e21, 2.0]\n[t]\nin = { a = [{ b = 1 }], c = {} }\n[t.u]\n[[l]]\nx = 1\n[l.m]\ny = true\n[[l]]\n",
    ];
    for text in texts {
        let first = parse(text);
        let written = doc::write(&first);
        let again = parse(&written);
        assert_eq!(
            doc::canonical(&first),
            doc::canonical(&again),
            "written:\n{written}"
        );
        // Writing is stable.
        assert_eq!(doc::write(&again), written);
    }
}

#[test]
fn a_wrong_format_version_is_a_clear_error() {
    let e = Bible::parse("format = 2\nname = \"t\"\nstyles = [\"vector\"]\nfuture_key = 1\n")
        .expect_err("format 2 should be rejected");
    assert_eq!(e.line, 1);
    assert!(e.message.contains("format 2"), "{e}");
    assert!(e.message.contains("format 1"), "{e}");

    let e = Bible::parse("name = \"t\"\nstyles = [\"vector\"]\n")
        .expect_err("a missing format should be rejected");
    assert!(e.message.contains("format"), "{e}");

    let e = Bible::parse("format = \"1\"\nname = \"t\"\nstyles = [\"vector\"]\n")
        .expect_err("a string format should be rejected");
    assert_eq!(e.line, 1);
}

#[test]
fn an_unknown_key_names_its_line() {
    let e = Bible::parse("format = 1\nname = \"t\"\nstyles = [\"vector\"]\n\ncolour = \"#fff\"\n")
        .err()
        .unwrap();
    assert_eq!(e.line, 5);
    assert!(e.message.contains("unknown key `colour`"), "{e}");

    let e = Bible::parse(
        "format = 1\nname = \"t\"\nstyles = [\"vector\"]\n[palette.max_chroma]\nvalue = 0.2\nstatus = \"proposed\"\ncheck = \"pixel\"\nvaleu = 0.3\n",
    )
    .err()
    .unwrap();
    assert_eq!(e.line, 8);
    assert!(e.message.contains("unknown key `valeu`"), "{e}");
    assert!(e.message.contains("palette.max_chroma"), "{e}");
}

#[test]
fn of_several_unknown_keys_the_first_line_is_named() {
    let e = Bible::parse("format = 1\nname = \"t\"\nstyles = [\"vector\"]\nzz = 1\naa = 2\n")
        .err()
        .unwrap();
    assert_eq!(e.line, 4);
    assert!(e.message.contains("`zz`"), "{e}");
}
