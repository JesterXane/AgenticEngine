//! `engine_core::json`: the strict JSON reader, the compact writer and string quoting
//! (`DECISIONS.md`, "Track G resumes after the ECS merge", Shared JSON; `docs/spec/core.md`, "JSON").

use engine_core::json::{self, Json, SyntaxError};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn number(text: &str) -> Json {
    Json::Number(text.to_owned())
}

fn string(text: &str) -> Json {
    Json::Str(text.to_owned())
}

/// The message a bad document is refused with.
fn refusal(text: &str) -> String {
    match json::parse(text) {
        Ok(value) => panic!("{text:?} parsed as {value:?}"),
        Err(error) => error.message,
    }
}

#[test]
fn each_kind_of_value_parses() {
    assert_eq!(json::parse("null").unwrap(), Json::Null);
    assert_eq!(json::parse("true").unwrap(), Json::Bool(true));
    assert_eq!(json::parse("false").unwrap(), Json::Bool(false));
    assert_eq!(json::parse("12").unwrap(), number("12"));
    assert_eq!(json::parse(r#""hi""#).unwrap(), string("hi"));
    assert_eq!(
        json::parse("[1, [], {}]").unwrap(),
        Json::Array(vec![number("1"), Json::Array(vec![]), Json::Object(vec![])])
    );
    assert_eq!(
        json::parse(r#"{"a": null, "b": [true]}"#).unwrap(),
        Json::Object(vec![
            ("a".to_owned(), Json::Null),
            ("b".to_owned(), Json::Array(vec![Json::Bool(true)])),
        ])
    );
}

#[test]
fn each_kind_names_itself_for_errors() {
    let kinds = [
        ("null", "null"),
        ("true", "a bool"),
        ("1", "a number"),
        (r#""x""#, "a string"),
        ("[]", "an array"),
        ("{}", "an object"),
    ];
    for (text, kind) in kinds {
        assert_eq!(json::parse(text).unwrap().kind(), kind, "{text}");
    }
}

#[test]
fn numbers_keep_their_text() {
    // One past u64's largest: no integer type holds it, the text does.
    let big = "18446744073709551616";
    assert_eq!(json::parse(big).unwrap(), number(big));
    for text in ["0", "-0", "-12", "0.5", "-0.25e+10", "1E-7", "3e8"] {
        let parsed = json::parse(text).unwrap();
        assert_eq!(parsed, number(text));
        assert_eq!(parsed.to_text(), text, "it writes back as it was read");
    }
}

#[test]
fn a_number_reads_as_u64_only_when_it_is_one() {
    assert_eq!(json::parse("100").unwrap().as_u64(), Some(100));
    assert_eq!(
        json::parse("18446744073709551615").unwrap().as_u64(),
        Some(u64::MAX)
    );
    assert_eq!(
        json::parse(r#""18446744073709551615""#).unwrap().as_u64(),
        Some(u64::MAX),
        "a decimal string counts, since big integers are written as strings"
    );
    assert_eq!(json::parse("18446744073709551616").unwrap().as_u64(), None);
    assert_eq!(json::parse("1.5").unwrap().as_u64(), None);
    assert_eq!(json::parse("-1").unwrap().as_u64(), None);
    assert_eq!(json::parse("true").unwrap().as_u64(), None);
}

#[test]
fn numbers_must_be_written_the_json_way() {
    assert_eq!(refusal("01"), "a number can't start with 0");
    assert_eq!(refusal("-"), "expected digits");
    assert_eq!(refusal("1."), "expected digits after .");
    assert_eq!(refusal("1e"), "expected an exponent");
    assert_eq!(refusal("1e+"), "expected an exponent");
    assert_eq!(refusal("+1"), "expected a value");
    assert_eq!(refusal(".5"), "expected a value");
    assert_eq!(refusal("NaN"), "expected a value");
}

#[test]
fn strings_read_every_escape() {
    // Written with doubled backslashes, so the JSON text holds the escapes themselves: two
    // spellings of e-acute's code, and a surrogate pair.
    let parsed =
        json::parse("\"\\\" \\\\ \\/ \\b \\f \\n \\r \\t \\u00e9 \\u00E9 \\ud83d\\ude00\"")
            .unwrap();
    assert_eq!(
        parsed,
        string("\" \\ / \u{8} \u{c} \n \r \t \u{e9} \u{e9} \u{1f600}")
    );
    assert_eq!(
        json::parse("\"caf\u{e9} \u{1f600}\"").unwrap(),
        string("caf\u{e9} \u{1f600}"),
        "characters outside ASCII need no escape"
    );
}

#[test]
fn bad_strings_are_refused() {
    assert_eq!(refusal(r#""abc"#), "unterminated string");
    assert_eq!(refusal("\"a\nb\""), "a control character must be escaped");
    assert_eq!(refusal(r#""\q""#), "unknown escape");
    assert_eq!(refusal("\"\\"), "unknown escape");
    assert_eq!(refusal(r#""\u12g4""#), "expected 4 hex digits after \\u");
    assert_eq!(refusal(r#""\u12""#), "expected 4 hex digits after \\u");
    assert_eq!(
        refusal(r#""\ud83d""#),
        "a high surrogate needs its low half"
    );
    // A high surrogate followed by an escape that isn't a low one (the code for the letter A).
    assert_eq!(refusal("\"\\ud83d\\u0041\""), "expected a low surrogate");
    // A high surrogate followed by a plain character.
    assert_eq!(
        refusal("\"\\ud83dA\""),
        "a high surrogate needs its low half"
    );
    assert_eq!(refusal(r#""\ude00""#), "not a character");
}

#[test]
fn an_error_says_the_line_and_column() {
    let error = json::parse("{\"a\": 3,\n \"b\": }").unwrap_err();
    assert_eq!(
        error,
        SyntaxError {
            line: 2,
            column: 7,
            message: "expected a value".to_owned(),
        }
    );
    assert_eq!(error.to_string(), "line 2, column 7: expected a value");
    // Columns count characters, not bytes: the e-acute is two bytes and one column.
    let error = json::parse("[\"\u{e9}\", ]").unwrap_err();
    assert_eq!((error.line, error.column), (1, 7));
}

#[test]
fn only_one_value_is_read() {
    assert_eq!(json::parse(" \t\r\n 1 \n").unwrap(), number("1"));
    assert_eq!(refusal("{} x"), "more after the value");
    assert_eq!(refusal("1 2"), "more after the value");
    assert_eq!(refusal(""), "expected a value, found the end");
    assert_eq!(refusal("   "), "expected a value, found the end");
}

#[test]
fn arrays_and_objects_must_be_closed_and_separated() {
    assert_eq!(refusal("[1 2]"), "expected , or ]");
    assert_eq!(refusal("[1,"), "expected a value, found the end");
    assert_eq!(refusal("[1,]"), "expected a value");
    assert_eq!(refusal(r#"{"a" 1}"#), "expected :");
    assert_eq!(refusal(r#"{"a": 1 "b": 2}"#), "expected , or }");
    assert_eq!(refusal("{a: 1}"), "expected a field name in quotes");
    assert_eq!(refusal(r#"{"a": 1,}"#), "expected a field name in quotes");
    assert_eq!(refusal("nul"), "expected a value");
}

#[test]
fn nesting_is_limited() {
    let nested = |depth: usize| format!("{}{}", "[".repeat(depth), "]".repeat(depth));
    assert!(json::parse(&nested(129)).is_ok(), "129 arrays deep reads");
    assert_eq!(refusal(&nested(130)), "nested too deeply");
    let objects = format!("{}1{}", "{\"k\":".repeat(130), "}".repeat(130));
    assert_eq!(refusal(&objects), "nested too deeply");
}

#[test]
fn an_object_keeps_its_members_in_order_repeats_included() {
    let text = r#"{"b":1,"a":2,"b":3}"#;
    let parsed = json::parse(text).unwrap();
    let keys: Vec<&str> = parsed
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, _)| k.as_str())
        .collect();
    assert_eq!(keys, ["b", "a", "b"]);
    assert_eq!(parsed.get("b"), Some(&number("1")), "get finds the first");
    assert_eq!(parsed.to_text(), text);
}

#[test]
fn parsed_json_reads_by_key_and_kind() {
    let parsed = json::parse(
        r#"{"op": "world.query", "page": 100, "on": true, "fields": ["Pos.x", "Purse"]}"#,
    )
    .unwrap();
    assert_eq!(parsed.get("op").and_then(Json::as_str), Some("world.query"));
    assert_eq!(parsed.get("page").and_then(Json::as_u64), Some(100));
    assert_eq!(parsed.get("on").and_then(Json::as_bool), Some(true));
    let fields: Vec<&str> = parsed
        .get("fields")
        .and_then(Json::as_array)
        .unwrap()
        .iter()
        .filter_map(Json::as_str)
        .collect();
    assert_eq!(fields, ["Pos.x", "Purse"]);
    assert!(parsed.get("missing").is_none());
    assert_eq!(parsed.as_object().map(<[_]>::len), Some(4));

    // The wrong kind reads as nothing.
    let list = json::parse("[1]").unwrap();
    assert!(list.get("op").is_none(), "only an object has members");
    assert!(list.as_object().is_none());
    assert!(list.as_str().is_none());
    assert!(list.as_bool().is_none());
    assert!(parsed.as_array().is_none());
    assert!(json::parse("1").unwrap().as_str().is_none());
}

#[test]
fn text_is_written_compact_and_reads_back_the_same() {
    let spaced = "{ \"name\" : \"a \\\"quote\\\"\" ,\n \"list\" : [ 1 , 2.50 , null , false ] ,\n \"in\" : { } }";
    let parsed = json::parse(spaced).unwrap();
    let compact = r#"{"name":"a \"quote\"","list":[1,2.50,null,false],"in":{}}"#;
    assert_eq!(parsed.to_text(), compact);
    assert_eq!(json::parse(compact).unwrap(), parsed);
}

#[test]
fn quote_escapes_what_json_requires() {
    assert_eq!(json::quote("plain"), r#""plain""#);
    assert_eq!(
        json::quote("a\"b\\c\n\r\t\u{1}\u{1f}\u{e9}/"),
        "\"a\\\"b\\\\c\\n\\r\\t\\u0001\\u001f\u{e9}/\""
    );
    let mut out = String::from("x=");
    json::write_str(&mut out, "y");
    assert_eq!(out, r#"x="y""#, "write_str adds to what is there");
}

#[test]
fn quoted_text_reads_back_as_itself() {
    let mut every = String::new();
    for code in 0..0x250u32 {
        every.push(char::from_u32(code).unwrap());
    }
    every.push('\u{1f600}');
    assert_eq!(json::parse(&json::quote(&every)).unwrap(), string(&every));
}
