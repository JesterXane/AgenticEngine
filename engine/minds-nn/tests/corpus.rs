//! Living Minds Phase 0 step 16: the dialogue corpus's manifest and cleaning (`DECISIONS.md`,
//! "Living Minds dialogue corpus"). The manifest in git names every source; the books themselves
//! are fetched by rsync from a Project Gutenberg mirror and never committed.

use engine_minds_nn::corpus::{Book, Manifest, Spelling, strip_gutenberg};

const SMALL: &str = r#"{
    "source": "Project Gutenberg, by rsync from a mirror it names",
    "mirror": "rsync.ibiblio.org::gutenberg-epub",
    "path": "{number}/pg{number}.txt",
    "books": [
        { "number": 10, "title": "The King James Version of the Bible", "author": "",
          "spelling": "modernised", "notes": "Verse-numbered prose", "bytes": 4455950, "sha256": null },
        { "number": 24950, "title": "Bradford's History of 'Plimoth Plantation'",
          "author": "Bradford, William, 1590-1657", "spelling": "original", "notes": "",
          "bytes": null, "sha256": null }
    ]
}"#;

fn small() -> Manifest {
    Manifest::parse(SMALL).unwrap()
}

// --- the manifest ---

#[test]
fn a_manifest_names_its_mirror_and_its_books() {
    let manifest = small();
    assert_eq!(manifest.mirror, "rsync.ibiblio.org::gutenberg-epub");
    assert_eq!(manifest.path, "{number}/pg{number}.txt");
    assert_eq!(manifest.books.len(), 2);
    let bible = &manifest.books[0];
    assert_eq!(bible.number, 10);
    assert_eq!(bible.title, "The King James Version of the Bible");
    assert_eq!(bible.spelling, Spelling::Modernised);
    assert_eq!(bible.notes, "Verse-numbered prose");
    assert_eq!(bible.bytes, Some(4_455_950));
    assert_eq!(bible.sha256, None);
    assert_eq!(manifest.books[1].spelling, Spelling::Original);
    assert_eq!(manifest.books[1].bytes, None);
}

#[test]
fn a_book_is_fetched_from_its_place_on_the_mirror_into_a_file_of_its_number() {
    let manifest = small();
    assert_eq!(
        manifest.rsync_source(&manifest.books[0]),
        "rsync.ibiblio.org::gutenberg-epub/10/pg10.txt"
    );
    assert_eq!(
        manifest.rsync_source(&manifest.books[1]),
        "rsync.ibiblio.org::gutenberg-epub/24950/pg24950.txt"
    );
    assert_eq!(manifest.books[1].file_name(), "pg24950.txt");
}

#[test]
fn every_problem_in_a_manifest_is_reported() {
    let errors = Manifest::parse(
        r#"{
            "mirror": "",
            "books": [
                { "number": 10, "title": "A", "spelling": "modernised" },
                { "number": 10, "title": "B", "spelling": "olde" },
                { "title": "C", "spelling": "original", "sha256": "abc" }
            ]
        }"#,
    )
    .unwrap_err();
    let all = errors.join("\n");
    assert!(all.contains("mirror"), "{all}");
    assert!(all.contains("path"), "{all}");
    assert!(all.contains("book 2: number 10 is listed twice"), "{all}");
    assert!(all.contains("book 2: spelling"), "{all}");
    assert!(all.contains("book 3: number"), "{all}");
    assert!(all.contains("book 3: sha256"), "{all}");
    assert!(Manifest::parse("not json").unwrap_err()[0].contains("JSON"));
}

/// Recording checksums rewrites the manifest, so it has to come back the same.
#[test]
fn a_manifest_writes_back_as_it_was_read() {
    let mut manifest = small();
    manifest.books[0].record(b"abc");
    let written = manifest.to_json();
    assert_eq!(Manifest::parse(&written).unwrap(), manifest);
    // A book to a line, so a change to one shows as one line in a diff.
    assert_eq!(
        written
            .lines()
            .filter(|line| line.contains("\"number\""))
            .count(),
        2
    );
    assert!(written.ends_with("}\n"));
}

// --- checksums ---

/// SHA-256 of "abc", from the standard's own example.
const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

#[test]
fn recording_a_book_keeps_its_size_and_checksum() {
    let mut book = small().books[1].clone();
    book.record(b"abc");
    assert_eq!(book.bytes, Some(3));
    assert_eq!(book.sha256.as_deref(), Some(ABC));
    assert_eq!(book.check(b"abc"), Ok(()));
}

#[test]
fn a_book_that_changed_fails_its_check_and_says_which() {
    let mut book = small().books[1].clone();
    book.record(b"abc");
    let error = book.check(b"abd").unwrap_err();
    assert!(error.contains("24950"), "{error}");
    assert!(error.contains(ABC), "{error}");
}

/// A book with no checksum yet can't be said to be right.
#[test]
fn a_book_never_recorded_cannot_be_checked() {
    let book: Book = small().books[0].clone();
    let error = book.check(b"abc").unwrap_err();
    assert!(
        error.contains("10") && error.contains("no checksum"),
        "{error}"
    );
}

// --- cleaning ---

const BOOK: &str = "The Project Gutenberg eBook of A Book\n\nThis ebook is for the use of anyone.\n\n*** START OF THE PROJECT GUTENBERG EBOOK A BOOK ***\n\n\nChapter 1\n\nIt was a bright cold day.\n\n\n*** END OF THE PROJECT GUTENBERG EBOOK A BOOK ***\n\nUpdated editions will replace the previous one.\n";

/// Project Gutenberg's own header and licence aren't period English, and would teach the model
/// to write them.
#[test]
fn a_books_text_is_what_lies_between_gutenbergs_markers() {
    assert_eq!(
        strip_gutenberg(BOOK),
        "Chapter 1\n\nIt was a bright cold day."
    );
}

#[test]
fn older_wordings_of_the_markers_are_known_too() {
    let older = BOOK
        .replace("START OF THE PROJECT", "START OF THIS PROJECT")
        .replace("END OF THE PROJECT", "END OF THIS PROJECT");
    assert_eq!(
        strip_gutenberg(&older),
        "Chapter 1\n\nIt was a bright cold day."
    );
    let crlf = BOOK.replace('\n', "\r\n");
    assert_eq!(
        strip_gutenberg(&crlf),
        "Chapter 1\r\n\r\nIt was a bright cold day."
    );
}

/// A text with no markers is kept whole, and one with only a start keeps what follows it.
#[test]
fn a_text_without_markers_is_kept() {
    assert_eq!(strip_gutenberg("  Just a text.\n"), "Just a text.");
    let no_end = "header\n*** START OF THE PROJECT GUTENBERG EBOOK X ***\nthe text\n";
    assert_eq!(strip_gutenberg(no_end), "the text");
    assert_eq!(strip_gutenberg(""), "");
}

// --- the spike's own manifest ---

/// The list the owner approved (`DECISIONS.md`, "Living Minds dialogue corpus, step 16").
#[test]
fn the_spikes_manifest_is_the_list_the_owner_approved() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/corpus/dialogue-spike.json"
    ))
    .unwrap();
    let manifest = Manifest::parse(&text).unwrap_or_else(|errors| panic!("{errors:#?}"));
    assert_eq!(manifest.books.len(), 63);
    let has = |number: u32| manifest.books.iter().any(|book| book.number == number);
    for number in [10, 100, 4200, 24950, 7182, 40803, 12039, 75607, 12544, 1986] {
        assert!(has(number), "{number} is missing");
    }
    assert!(
        has(66359),
        "Mourt's Relation is included, on the owner's answer"
    );
    assert!(!has(5333), "a second ebook of a play already listed");
    let mourts = manifest
        .books
        .iter()
        .find(|book| book.number == 66359)
        .unwrap();
    assert!(mourts.notes.contains("1963"), "{}", mourts.notes);
    // The sizes the research measured, to notice a file that isn't the one listed.
    let total: u64 = manifest.books.iter().filter_map(|book| book.bytes).sum();
    assert!(manifest.books.iter().all(|book| book.bytes.is_some()));
    assert!((55_000_000..58_000_000).contains(&total), "{total}");
    assert_eq!(manifest.mirror, "rsync.ibiblio.org::gutenberg-epub");
    // Writing it back changes nothing, so recording checksums later changes only those.
    assert_eq!(manifest.to_json(), text.replace("\r\n", "\n"));
}
