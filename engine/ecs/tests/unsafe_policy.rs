//! `unsafe` stays in the named modules (`DECISIONS.md`, "ECS crate and `unsafe`"). The crate's
//! `#![deny(unsafe_code)]` stops it everywhere else unless a module opts out, so this also checks
//! which modules opt out, and that every block carries a SAFETY comment.

#![cfg(not(any(target_arch = "wasm32", miri)))]

use std::path::{Path, PathBuf};

/// The modules allowed to hold `unsafe`, relative to `src/`. Each is a file or a folder.
const ALLOWED: [&str; 2] = ["executor", "storage"];

fn rust_files(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
}

fn relative(path: &Path, src: &Path) -> String {
    let rel = path.strip_prefix(src).unwrap().to_string_lossy();
    rel.replace('\\', "/")
}

fn is_allowed(rel: &str) -> bool {
    ALLOWED
        .iter()
        .any(|a| rel == *a || rel.starts_with(&format!("{a}/")))
}

/// The lines of code in a file, with comments cut, so prose may mention the word.
fn code_lines(text: &str) -> Vec<&str> {
    text.lines()
        .map(|line| line.split("//").next().unwrap_or(""))
        .collect()
}

#[test]
fn unsafe_appears_only_in_the_named_modules() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    assert!(!files.is_empty());
    for file in &files {
        let rel = relative(file, &src);
        if is_allowed(&rel) || rel == "lib.rs" {
            continue;
        }
        let text = std::fs::read_to_string(file).unwrap();
        for (i, line) in code_lines(&text).iter().enumerate() {
            let has_word = line
                .split(|c: char| !c.is_alphanumeric() && c != '_')
                .any(|word| word == "unsafe" || word == "unsafe_code");
            assert!(
                !has_word,
                "{rel}:{}: `unsafe` is only allowed in {ALLOWED:?}",
                i + 1
            );
        }
    }
}

#[test]
fn the_crate_denies_unsafe_code() {
    let lib = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs");
    let text = std::fs::read_to_string(lib).unwrap();
    assert!(text.contains("#![deny(unsafe_code)]"));
}

#[test]
fn every_unsafe_block_says_why_it_is_sound() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    for file in &files {
        let rel = relative(file, &src);
        let text = std::fs::read_to_string(file).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            if !code.contains("unsafe {") {
                continue;
            }
            let before = lines[i.saturating_sub(12)..=i].join("\n");
            assert!(
                before.contains("SAFETY:"),
                "{rel}:{}: an unsafe block needs a SAFETY comment just above it",
                i + 1
            );
        }
    }
}
