//! M15 wave 2, the disclosure draft (`DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the asset
//! pipeline", Q37: xtask drafts the disclosure text from the logs; the owner edits and approves
//! it). The facts here are made up.

use engine_agent::bible::Date;
use engine_agent::disclosure::{Made, draft};

fn date() -> Date {
    Date::parse("2026-11-11").unwrap()
}

fn deer() -> Made {
    Made {
        recipe: "deer".to_owned(),
        kind: "graphics".to_owned(),
        route: "model".to_owned(),
        masters: vec!["deer-1.png".to_owned(), "deer-2.png".to_owned()],
        weights: vec![
            "sd3.5_large.safetensors aaaa Stability AI Community License (read 2026-11-10)"
                .to_owned(),
            "birefnet.safetensors bbbb MIT (read 2026-11-10)".to_owned(),
        ],
        generated: 12,
        shown: 10,
        kept: 2,
        rejected: 7,
    }
}

fn kettle() -> Made {
    Made {
        recipe: "kettle".to_owned(),
        kind: "graphics".to_owned(),
        route: "model".to_owned(),
        masters: vec!["kettle-1.png".to_owned()],
        weights: vec![
            "sd3.5_large.safetensors aaaa Stability AI Community License (read 2026-11-10)"
                .to_owned(),
        ],
        generated: 9,
        shown: 9,
        kept: 1,
        rejected: 8,
    }
}

fn chime() -> Made {
    Made {
        recipe: "chime".to_owned(),
        kind: "sound".to_owned(),
        route: "model".to_owned(),
        masters: vec!["chime-1.wav".to_owned()],
        weights: vec!["audio-model.safetensors cccc A Test Licence (read 2026-11-10)".to_owned()],
        generated: 4,
        shown: 4,
        kept: 1,
        rejected: 0,
    }
}

#[test]
fn the_draft_counts_what_ships_by_kind_and_says_what_the_owner_did() {
    let text = draft("harvest-1621", date(), &[deer(), kettle(), chime()]);
    assert!(
        text.starts_with("# AI disclosure for harvest-1621: a draft\n"),
        "{text}"
    );
    assert!(text.contains("written by `cargo xtask asset-disclosure` on 2026-11-11"));
    assert!(
        text.contains("nothing here is published by the tool"),
        "{text}"
    );
    // Four files ship from three recipes: three graphics and one sound.
    assert!(
        text.contains("- 4 shipped file(s) from 3 recipe(s) were made with generative AI models: 3 graphics, 1 sound."),
        "{text}"
    );
    // The owner's part, added up over those recipes.
    assert!(
        text.contains(
            "Of 25 variant(s) generated for them, the owner was shown 23, kept 4 and rejected 15."
        ),
        "{text}"
    );
    // Each model once, with its licence as the logs recorded it, and no hash.
    assert_eq!(text.matches("sd3.5_large.safetensors").count(), 1, "{text}");
    assert!(
        text.contains(
            "  - sd3.5_large.safetensors: Stability AI Community License (read 2026-11-10)"
        )
    );
    assert!(text.contains("  - birefnet.safetensors: MIT (read 2026-11-10)"));
    assert!(!text.contains("aaaa"));
    // itch.io's form asks the kinds: the ones the logs show are named.
    assert!(
        text.contains("Kinds to tick, from the logs: Graphics, Sound."),
        "{text}"
    );
    // One row for each shipped file.
    assert!(
        text.contains("| deer-1.png | deer | graphics | model |"),
        "{text}"
    );
    assert!(
        text.contains("| chime-1.wav | chime | sound | model |"),
        "{text}"
    );
    assert_eq!(
        text.matches("\n| ").count(),
        4 + 2,
        "four files, a header and its rule"
    );
    // What the logs can't say is listed for the owner, not guessed.
    assert!(
        text.contains("## For the owner to check (not in the logs)"),
        "{text}"
    );
    assert!(text.contains("Code"), "whether to tick Code is the owner's");
}

#[test]
fn the_steam_starting_point_names_only_what_the_logs_show() {
    let pictures = draft("harvest-1621", date(), &[deer(), kettle()]);
    assert!(
        pictures.contains("> Some of this game's art (3 graphics) was generated ahead of time with AI image models running on"),
        "{pictures}"
    );
    let sounds = draft("harvest-1621", date(), &[chime()]);
    assert!(
        sounds.contains("> Some of this game's sound (1 sound) was generated ahead of time with AI audio models running on"),
        "{sounds}"
    );
    let both = draft("harvest-1621", date(), &[deer(), chime()]);
    assert!(
        both.contains("> Some of this game's art and sound (2 graphics, 1 sound) was generated ahead of time with AI image and audio models running on"),
        "{both}"
    );
}

#[test]
fn code_drawn_assets_are_counted_apart() {
    // A code-drawn asset is drawn at load and has no master file (`DECISIONS.md`, 2026-11-11,
    // "Track G, M15 code-drawn assets, and what comes next"): it ships when its log holds a
    // render, which the game's test records.
    let mut glass = deer();
    glass.recipe = "glass".to_owned();
    glass.kind = "code".to_owned();
    glass.route = "code".to_owned();
    glass.masters = Vec::new();
    glass.generated = 2;
    glass.weights.clear();
    let mut unrecorded = glass.clone();
    unrecorded.recipe = "lamp".to_owned();
    unrecorded.generated = 0;
    let text = draft("glassworks", date(), &[glass, unrecorded, kettle()]);
    assert!(
        text.contains(
            "- 1 shipped file(s) from 1 recipe(s) were made with generative AI models: 1 graphics."
        ),
        "{text}"
    );
    assert!(
        text.contains("- 1 asset(s) are drawn at load by the game's own code, from 1 recipe(s); no generative model made them."),
        "{text}"
    );
    assert!(
        text.contains("| (drawn at load) | glass | code | code |"),
        "{text}"
    );
    // A code recipe whose log holds no render isn't counted: the game's test hasn't run.
    assert!(
        !text.contains("| lamp |") && !text.contains("lamp"),
        "{text}"
    );
}

#[test]
fn a_game_with_nothing_kept_has_nothing_to_disclose_yet() {
    let text = draft("harvest-1621", date(), &[]);
    assert!(
        text.contains("No kept masters: nothing made with these tools ships yet."),
        "{text}"
    );
    assert!(!text.contains("| Asset |"));
    // A recipe with variants and no keep is not something that ships.
    let mut unkept = deer();
    unkept.masters.clear();
    unkept.kept = 0;
    let text = draft("harvest-1621", date(), &[unkept]);
    assert!(text.contains("No kept masters"), "{text}");
}

#[test]
fn a_model_asset_with_no_weights_recorded_is_said_plainly() {
    let mut bare = kettle();
    bare.weights.clear();
    let text = draft("harvest-1621", date(), &[bare]);
    assert!(
        text.contains("- The models, as the logs recorded them: none recorded."),
        "{text}"
    );
}
