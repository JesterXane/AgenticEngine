//! The helper a game's test calls for its code-drawn assets (`DECISIONS.md`: 2026-11-10, "Track
//! G wave 2, M15 the asset pipeline", Q36; 2026-11-11, "Track G, M15 code-drawn assets, and what
//! comes next"; 2026-11-12, "Track G, M15 where the code-drawn asset helper lives"). Native only:
//! it reads and writes an art folder.
#![cfg(not(target_arch = "wasm32"))]

use engine_agent::bible::Date;
use engine_agent::provenance::{Actor, Log};
use engine_render::image::Image;
use engine_testkit::asset::{Source, record_code_renders};
use std::path::{Path, PathBuf};

const MINIMAL: &str = include_str!("../../agent/tests/fixtures/minimal.toml");
const LAMP: &str = include_str!("../../agent/tests/fixtures/recipes/test-lamp.recipe.toml");
const BOTTLE: &str = include_str!("../../agent/tests/fixtures/recipes/test-bottle.recipe.toml");

/// A fresh art folder holding the engine's minimal bible, one code recipe and one model recipe.
fn art(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("testkit-asset-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let put = |path: &str, text: &str| {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    put("bible.toml", MINIMAL);
    put("recipes/prop/test-lamp.recipe.toml", LAMP);
    put("recipes/prop/test-bottle.recipe.toml", BOTTLE);
    root
}

/// A 32 by 32 cut-out: a square of `rgb` in the middle on a clear ground.
fn render(rgb: [u8; 3]) -> Image {
    let mut pixels = vec![0u8; 32 * 32 * 4];
    for y in 8..24 {
        for x in 8..24 {
            let at = (y * 32 + x) * 4;
            pixels[at..at + 3].copy_from_slice(&rgb);
            pixels[at + 3] = 255;
        }
    }
    Image::new((32, 32), pixels).unwrap()
}

fn source(uncommitted: bool) -> Source {
    Source {
        commit: "0123456789abcdef0123456789abcdef01234567".to_owned(),
        uncommitted,
    }
}

fn date() -> Date {
    Date::parse("2026-11-12").unwrap()
}

fn log_at(path: &Path) -> Log {
    Log::parse(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn a_render_is_saved_logged_and_measured() {
    let art = art("record");
    let picture = render([120, 90, 60]);
    let done =
        record_code_renders(&art, "test-lamp", &[(5, &picture)], &source(true), date()).unwrap();
    // The render is a variant, for the contact sheet; the log sits where a model asset's copy
    // beside its masters would, so it is committed with the game.
    assert_eq!(done.added, ["v000.png"]);
    assert_eq!(done.already, 0);
    let file = art.join("variants/test-lamp/v000.png");
    let bytes = std::fs::read(&file).unwrap();
    assert_eq!(Image::decode_png(&bytes).unwrap().rgba(), picture.rgba());
    assert_eq!(done.log, art.join("masters/prop/test-lamp.prov.toml"));
    let log = log_at(&done.log);
    assert_eq!(
        (log.asset.as_str(), log.route.as_str()),
        ("test-lamp", "code")
    );
    assert_eq!(log.disclosure, "code");
    let generated = &log.events[0];
    assert_eq!(
        (generated.kind.as_str(), generated.actor),
        ("generated", Actor::Tool)
    );
    assert_eq!(generated.text("file"), Some("v000.png"));
    assert_eq!(
        generated.text("sha256"),
        Some(engine_core::sha256::hex_digest(&bytes).as_str())
    );
    assert_eq!(generated.text("seed"), Some("5"));
    assert_eq!(generated.text("function"), Some("test_art::lamp"));
    assert_eq!(
        generated.text("commit"),
        Some("0123456789abcdef0123456789abcdef01234567")
    );
    assert_eq!(generated.flag("uncommitted"), Some(true));
    assert_eq!(generated.text("color"), Some("rgba"));
    // The critics that need only the picture measured it; the ones that compare with the
    // game's masters are the tools' to run.
    let critics: Vec<&str> = log
        .events
        .iter()
        .filter(|e| e.kind == "critic")
        .filter_map(|e| e.text("critic"))
        .collect();
    assert_eq!(critics, ["pixel", "halo", "geometry"]);
    assert!(log.events[1..].iter().all(|e| e.actor == Actor::Agent));
    assert_eq!(done.measured, 1);
}

#[test]
fn the_same_render_again_adds_nothing_and_a_new_one_is_the_next_variant() {
    let art = art("again");
    let first = render([120, 90, 60]);
    record_code_renders(&art, "test-lamp", &[(5, &first)], &source(false), date()).unwrap();
    let log_path = art.join("masters/prop/test-lamp.prov.toml");
    let before = std::fs::read_to_string(&log_path).unwrap();
    // A test that runs again draws the same picture: nothing is added.
    let again =
        record_code_renders(&art, "test-lamp", &[(5, &first)], &source(false), date()).unwrap();
    assert!(again.added.is_empty());
    assert_eq!(again.already, 1);
    assert_eq!(std::fs::read_to_string(&log_path).unwrap(), before);
    // Another seed, or the same seed drawn differently after a code change, is a new variant.
    let second = render([60, 90, 120]);
    let more = record_code_renders(
        &art,
        "test-lamp",
        &[(5, &first), (6, &first), (5, &second)],
        &source(false),
        date(),
    )
    .unwrap();
    assert_eq!(more.added, ["v001.png", "v002.png"]);
    assert_eq!(more.already, 1);
    let log = log_at(&log_path);
    let generated: Vec<(Option<&str>, Option<&str>)> = log
        .events
        .iter()
        .filter(|e| e.kind == "generated")
        .map(|e| (e.text("file"), e.text("seed")))
        .collect();
    assert_eq!(
        generated,
        [
            (Some("v000.png"), Some("5")),
            (Some("v001.png"), Some("6")),
            (Some("v002.png"), Some("5"))
        ]
    );
}

#[test]
fn only_a_code_recipe_of_the_folder_is_recorded() {
    let art = art("refuse");
    let picture = render([120, 90, 60]);
    let model = record_code_renders(
        &art,
        "test-bottle",
        &[(1, &picture)],
        &source(false),
        date(),
    )
    .unwrap_err();
    assert!(
        model.contains("`test-bottle` is made by a model"),
        "{model}"
    );
    let missing =
        record_code_renders(&art, "no-such", &[(1, &picture)], &source(false), date()).unwrap_err();
    assert!(
        missing.contains("no recipe has the id `no-such`"),
        "{missing}"
    );
    assert!(!art.join("variants").exists() && !art.join("masters").exists());
}

#[test]
fn the_source_is_read_from_git() {
    // This repository: its commit is 40 hex digits. Whether it has changes depends on the
    // moment, so only the type is checked.
    let found = Source::from_git(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
    assert_eq!(found.commit.len(), 40);
    assert!(found.commit.bytes().all(|b| b.is_ascii_hexdigit()));
    let outside = Source::from_git(&std::env::temp_dir().join("testkit-asset-no-such-folder"));
    assert!(outside.is_err());
}

#[test]
fn a_render_already_recorded_is_measured_again_under_a_changed_bible() {
    let art = art("remeasure");
    let picture = render([120, 90, 60]);
    record_code_renders(&art, "test-lamp", &[(5, &picture)], &source(false), date()).unwrap();
    // The rules change: the render is the same, so no new variant, but the critics measure it
    // again under the bible as it is now.
    let changed = MINIMAL.replace("A test colour, not a style choice.", "A test colour.");
    assert_ne!(changed, MINIMAL);
    std::fs::write(art.join("bible.toml"), &changed).unwrap();
    let again =
        record_code_renders(&art, "test-lamp", &[(5, &picture)], &source(false), date()).unwrap();
    assert!(again.added.is_empty());
    assert_eq!((again.already, again.measured), (1, 1));
    let log = log_at(&again.log);
    assert_eq!(
        log.events.iter().filter(|e| e.kind == "generated").count(),
        1
    );
    assert_eq!(log.events.iter().filter(|e| e.kind == "critic").count(), 6);
    // And not a third time.
    let third =
        record_code_renders(&art, "test-lamp", &[(5, &picture)], &source(false), date()).unwrap();
    assert_eq!((third.already, third.measured), (1, 0));
}
