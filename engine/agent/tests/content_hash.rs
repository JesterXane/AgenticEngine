//! Step 6 of `docs/design/g-style-bible.md`: the format version and the xxh3 content hash over a
//! canonical form (M15-Q13 B), which provenance records.

use engine_agent::bible::{Bible, FORMAT_VERSION};
use engine_agent::doc;

fn hash(text: &str) -> u64 {
    match Bible::parse(text) {
        Ok(b) => b.content_hash(),
        Err(e) => panic!("{e}\n{text}"),
    }
}

const A: &str = r##"format = 1
name = "test"
styles = ["vector"]

[palette]
max_chroma = { value = 0.12, status = "pending", check = "pixel" }
no_pure_black = { value = true, status = "proposed", check = "pixel" }

[[palette.color]]
id = "brick"
value = "#7a3b2a"
status = "proposed"
check = "exact"
"##;

#[test]
fn the_format_version_is_one() {
    assert_eq!(FORMAT_VERSION, 1);
    assert_eq!(Bible::parse(A).unwrap().format(), FORMAT_VERSION);
}

#[test]
fn the_hash_is_stable_under_key_reordering() {
    let reordered = r##"styles = ["vector"]
name = "test"
format = 1

[[palette.color]]
check = "exact"
status = "proposed"
value = "#7a3b2a"
id = "brick"

[palette]
no_pure_black = { check = "pixel", status = "proposed", value = true }
max_chroma = { check = "pixel", value = 0.12, status = "pending" }
"##;
    assert_eq!(hash(A), hash(reordered));
}

#[test]
fn comments_whitespace_and_table_form_leave_the_hash_alone() {
    let restyled = r##"# The test bible.
format = 1   # the format
name = "test"
styles = [
    "vector",
]

[palette.max_chroma]
value = 0.12
status = "pending"
check = "pixel"

[palette.no_pure_black]
value = true
status = "proposed"
check = "pixel"

[[palette.color]]
id = "brick"
value = "#7a3b2a"
status = "proposed"
check = "exact"
"##;
    assert_eq!(hash(A), hash(restyled));
    assert_eq!(hash(A), hash(&A.replace('\n', "\r\n")));
}

#[test]
fn the_hash_changes_when_a_value_changes() {
    let base = hash(A);
    for (from, to) in [
        ("0.12", "0.13"),
        ("true", "false"),
        ("#7a3b2a", "#7a3b2b"),
        ("\"pending\"", "\"proposed\""),
        ("\"brick\"", "\"brick-2\""),
        ("name = \"test\"", "name = \"test2\""),
    ] {
        let changed = A.replacen(from, to, 1);
        assert_ne!(base, hash(&changed), "{from} -> {to}");
    }
    let added = format!("{A}rationale = \"Warm.\"\n");
    assert_ne!(base, hash(&added));
}

#[test]
fn the_order_of_listed_rules_is_part_of_the_hash() {
    let two = format!(
        "{A}\n[[palette.color]]\nid = \"slate\"\nvalue = \"#405060\"\nstatus = \"proposed\"\ncheck = \"exact\"\n"
    );
    let swapped = r##"format = 1
name = "test"
styles = ["vector"]

[palette]
max_chroma = { value = 0.12, status = "pending", check = "pixel" }
no_pure_black = { value = true, status = "proposed", check = "pixel" }

[[palette.color]]
id = "slate"
value = "#405060"
status = "proposed"
check = "exact"

[[palette.color]]
id = "brick"
value = "#7a3b2a"
status = "proposed"
check = "exact"
"##;
    assert_ne!(hash(&two), hash(swapped));
}

// Numbers hash by value (the owner, Nov 9): `1` and `1.0` are one value.
#[test]
fn integers_and_floats_of_one_value_hash_the_same() {
    let with = |v: &str| {
        hash(&format!(
            "format = 1\nname = \"t\"\nstyles = [\"vector\"]\n[palette]\nshare_within = {{ value = {v}, status = \"proposed\", check = \"pixel\" }}\n"
        ))
    };
    assert_eq!(with("1"), with("1.0"));
    assert_eq!(with("0"), with("0.0"));
    assert_eq!(with("0"), with("-0.0"));
    assert_ne!(with("1"), with("0.5"));
    // The canonical form itself, over values a bible's reader would reject in places.
    let canon = |text: &str| doc::canonical(&doc::parse(text).unwrap());
    assert_eq!(canon("a = 1"), canon("a = 1.0"));
    assert_eq!(canon("a = 100"), canon("a = 1e2"));
    assert_eq!(canon("a = -3"), canon("a = -3.0"));
    assert_eq!(canon("a = [1, 2.0]"), canon("a = [1.0, 2]"));
    assert_ne!(canon("a = 1"), canon("a = 1.5"));
    assert_ne!(canon("a = 1"), canon("a = \"1\""));
    assert_ne!(canon("a = 1"), canon("a = true"));
}

#[test]
fn large_integers_keep_every_digit() {
    // 2^53 + 1 has no exact f64, so it must not collide with its rounded float.
    let canon = |text: &str| doc::canonical(&doc::parse(text).unwrap());
    assert_ne!(
        canon("a = 9007199254740993"),
        canon("a = 9007199254740992.0")
    );
    assert_eq!(
        canon("a = 9007199254740992"),
        canon("a = 9007199254740992.0")
    );
    assert_ne!(canon("a = 9223372036854775807"), canon("a = 9.3e18"));
    assert_eq!(canon("a = 1e21"), canon("a = 1e21"));
}

/// GOLDEN: record on first run. The minimal fixture's content hash; changing it means the
/// fixture or the canonical form changed, and the commit must say which and why.
const MINIMAL_HASH: u64 = 0;

#[test]
fn the_minimal_fixture_matches_its_golden_hash() {
    let bible = Bible::parse(include_str!("fixtures/minimal.toml")).unwrap();
    assert_eq!(
        bible.content_hash(),
        MINIMAL_HASH,
        "got {:#018x}",
        bible.content_hash()
    );
}
