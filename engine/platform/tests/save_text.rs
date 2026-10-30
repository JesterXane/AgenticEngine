//! Base64 and the save text format.

use engine_platform::storage::base64::{decode, encode};
use engine_platform::storage::text::{SaveText, parse_text, valid_namespace, write_text};
use std::collections::BTreeMap;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// RFC 4648 section 10 test vectors (https://www.rfc-editor.org/rfc/rfc4648.txt).
const RFC_4648: [(&str, &str); 7] = [
    ("", ""),
    ("f", "Zg=="),
    ("fo", "Zm8="),
    ("foo", "Zm9v"),
    ("foob", "Zm9vYg=="),
    ("fooba", "Zm9vYmE="),
    ("foobar", "Zm9vYmFy"),
];

#[test]
fn base64_matches_rfc_4648() {
    for (plain, encoded) in RFC_4648 {
        assert_eq!(encode(plain.as_bytes()), encoded);
        assert_eq!(decode(encoded).unwrap(), plain.as_bytes());
    }
}

#[test]
fn base64_round_trips_every_byte_value() {
    let all: Vec<u8> = (0..=255).collect();
    for len in 0..all.len() {
        assert_eq!(decode(&encode(&all[..len])).unwrap(), &all[..len]);
    }
    assert_eq!(
        &encode(&[0xfb, 0xff])[..2],
        "+/",
        "standard alphabet, not URL-safe"
    );
}

#[test]
fn base64_rejects_malformed_text() {
    for bad in [
        "Z", "Zg=", "Zg", "Z===", "Zm9v!", "Zg==Zg==", "=Zg=", "Zm 9v", "Zh==",
    ] {
        assert!(decode(bad).is_err(), "{bad:?} should be rejected");
    }
}

#[test]
fn namespaces_are_filename_safe() {
    for ok in ["meatGrinder", "my-game_2", "a.b"] {
        assert!(valid_namespace(ok), "{ok}");
    }
    for bad in ["", ".hidden", "a/b", "a\\b", "a b", "con:", "x\ty"] {
        assert!(!valid_namespace(bad), "{bad:?}");
    }
}

fn values(pairs: &[(&str, &[u8])]) -> BTreeMap<String, Vec<u8>> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_vec()))
        .collect()
}

#[test]
fn the_text_is_a_header_then_sorted_key_lines() {
    let text = write_text(
        "meatGrinder",
        3,
        &values(&[("deaths", b"42"), ("best", b"1050")]),
    );
    assert_eq!(
        text,
        "agentic-save 1 meatGrinder 3\nbest\tMTA1MA==\ndeaths\tNDI=\n"
    );
}

#[test]
fn text_round_trips_including_awkward_keys_and_empty_values() {
    let original = values(&[
        ("tab\there", b"\x00\x01"),
        ("line\nbreak", b""),
        ("back\\slash", b"\xff"),
        ("cr\rkey", b"x"),
        ("unicode \u{e9}\u{1f600}", b"y"),
    ]);
    let text = write_text("g", 7, &original);
    assert_eq!(text.lines().count(), 1 + original.len(), "one line per key");
    assert_eq!(
        parse_text(&text).unwrap(),
        SaveText {
            namespace: "g".into(),
            version: 7,
            values: original
        }
    );
}

#[test]
fn parsing_tolerates_windows_line_endings() {
    let parsed = parse_text("agentic-save 1 g 1\r\nk\tdg==\r\n").unwrap();
    assert_eq!(parsed.values, values(&[("k", b"v")]));
}

#[test]
fn parsing_rejects_broken_text_naming_the_line() {
    let cases = [
        ("", "header"),
        ("not-a-save 1 g 1\n", "header"),
        ("agentic-save 2 g 1\n", "format"),
        ("agentic-save 1 bad/ns 1\n", "namespace"),
        ("agentic-save 1 g x\n", "version"),
        ("agentic-save 1 g 1\nno tab here\n", "line 2"),
        ("agentic-save 1 g 1\nk\tZg=\n", "line 2"),
        ("agentic-save 1 g 1\nk\\q\tZg==\n", "line 2"),
        ("agentic-save 1 g 1\nk\tZg==\nk\tZg==\n", "line 3"),
    ];
    for (text, mentions) in cases {
        let error = parse_text(text).expect_err(text);
        assert!(error.contains(mentions), "{text:?}: {error}");
    }
}
