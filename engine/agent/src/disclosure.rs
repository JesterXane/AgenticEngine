//! The disclosure draft (track G, M15 wave 2): what a game's provenance logs say about how its
//! shipped assets were made, written out as a draft of the stores' AI disclosure for the owner
//! to edit and approve.
//!
//! Decided in `DECISIONS.md`, 2026-11-10, "Track G wave 2, M15 the asset pipeline", Q37: xtask
//! drafts the disclosure text from the logs; the owner edits and approves it. What the stores
//! ask is from `docs/design/g-asset-pipeline.md`, "Stores and copyright": itch.io's form asks
//! the kinds Graphics, Sound, Text & Dialog and Code ([IT2]); Steam's content survey asks for a
//! description of pre-generated content ([ST1]).
//!
//! This module reads no files: xtask gathers the facts from the logs. The draft states only
//! what the logs hold, and lists what they can't say for the owner to settle. Its wording is
//! the builder's and is the owner's to change.

use crate::bible::Date;

/// What the logs say about one recipe whose assets ship.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    pub recipe: String,
    /// The store disclosure kind its log names, such as `graphics` or `sound`.
    pub kind: String,
    /// `model` or `code`.
    pub route: String,
    /// Its kept masters' file names: the files that ship.
    pub masters: Vec<String>,
    /// The model files that made the kept masters, as `generated` events record them: file,
    /// hash, then the licence and the date it was read.
    pub weights: Vec<String>,
    /// How many variants were generated, shown to the owner, kept and rejected.
    pub generated: usize,
    pub shown: usize,
    pub kept: usize,
    pub rejected: usize,
}

/// A weights line without its hash: `file: licence (read date)`.
fn model_line(weights: &str) -> String {
    let mut parts = weights.splitn(3, ' ');
    let file = parts.next().unwrap_or_default();
    let _hash = parts.next();
    match parts.next() {
        Some(licence) => format!("{file}: {licence}"),
        None => file.to_owned(),
    }
}

/// `3 graphics, 1 sound` for the files of `made`, kinds in the order first seen.
fn by_kind(made: &[&Made]) -> String {
    let mut kinds: Vec<(&str, usize)> = Vec::new();
    for one in made {
        match kinds.iter_mut().find(|(kind, _)| *kind == one.kind) {
            Some((_, count)) => *count += one.masters.len(),
            None => kinds.push((&one.kind, one.masters.len())),
        }
    }
    let said: Vec<String> = kinds
        .iter()
        .map(|(kind, count)| format!("{count} {kind}"))
        .collect();
    said.join(", ")
}

/// The name itch.io's form gives a disclosure kind.
fn itch_kind(kind: &str) -> &str {
    match kind {
        "graphics" => "Graphics",
        "sound" => "Sound",
        "text" => "Text & Dialog",
        "code" => "Code",
        other => other,
    }
}

/// The draft, as Markdown. `made` is every recipe in the game's art folder; only those that
/// ship are counted: a model recipe with kept masters, and a code recipe whose log holds a render
/// (it is drawn at load and has no master file).
pub fn draft(game: &str, date: Date, made: &[Made]) -> String {
    let ships: Vec<&Made> = made
        .iter()
        .filter(|m| !m.masters.is_empty() || (m.route == "code" && m.generated > 0))
        .collect();
    let mut text = format!(
        "# AI disclosure for {game}: a draft\n\nDRAFT, written by `cargo xtask asset-disclosure` on {date} from the provenance logs. The owner edits and approves it; nothing here is published by the tool.\n"
    );
    if ships.is_empty() {
        text.push_str("\nNo kept masters: nothing made with these tools ships yet.\n");
        return text;
    }
    let models: Vec<&Made> = ships
        .iter()
        .copied()
        .filter(|m| m.route == "model")
        .collect();
    let coded: Vec<&Made> = ships
        .iter()
        .copied()
        .filter(|m| m.route != "model")
        .collect();
    let files = |group: &[&Made]| group.iter().map(|m| m.masters.len()).sum::<usize>();

    text.push_str("\n## What the logs say\n\n");
    if !models.is_empty() {
        text.push_str(&format!(
            "- {} shipped file(s) from {} recipe(s) were made with generative AI models: {}.\n",
            files(&models),
            models.len(),
            by_kind(&models)
        ));
        let mut lines: Vec<String> = Vec::new();
        for line in models
            .iter()
            .flat_map(|m| &m.weights)
            .map(|w| model_line(w))
        {
            if !lines.contains(&line) {
                lines.push(line);
            }
        }
        if lines.is_empty() {
            text.push_str("- The models, as the logs recorded them: none recorded.\n");
        } else {
            text.push_str("- The models, as the logs recorded them, each with its licence and the date it was read:\n");
            for line in &lines {
                text.push_str(&format!("  - {line}\n"));
            }
        }
        let sum = |pick: fn(&Made) -> usize| models.iter().map(|m| pick(m)).sum::<usize>();
        text.push_str(&format!(
            "- The owner's part: every one of these files was picked by the owner on a contact sheet. Of {} variant(s) generated for them, the owner was shown {}, kept {} and rejected {}.\n",
            sum(|m| m.generated),
            sum(|m| m.shown),
            sum(|m| m.kept),
            sum(|m| m.rejected)
        ));
    }
    if !coded.is_empty() {
        text.push_str(&format!(
            "- {} asset(s) are drawn at load by the game's own code, from {} recipe(s); no generative model made them.\n",
            coded.len(),
            coded.len()
        ));
    }

    text.push_str("\n## itch.io\n\n");
    let mut kinds: Vec<&str> = Vec::new();
    for one in &models {
        let kind = itch_kind(&one.kind);
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    if kinds.is_empty() {
        text.push_str("The logs show no asset made with a generative AI model.\n");
    } else {
        text.push_str(&format!(
            "The project page's AI Disclosure section asks which kinds of content used generative AI. Kinds to tick, from the logs: {}.\n",
            kinds.join(", ")
        ));
    }

    text.push_str("\n## Steam\n\n");
    text.push_str(
        "The content survey asks for a description of pre-generated AI content. A starting point, from the logs:\n\n",
    );
    if models.is_empty() {
        text.push_str("> No art or sound in this game was made with a generative AI model.\n");
    } else {
        let pictures = models.iter().any(|m| m.kind != "sound");
        let sounds = models.iter().any(|m| m.kind == "sound");
        let (what, with) = match (pictures, sounds) {
            (true, true) => ("art and sound", "image and audio"),
            (false, true) => ("sound", "audio"),
            _ => ("art", "image"),
        };
        text.push_str(&format!(
            "> Some of this game's {what} ({}) was generated ahead of time with AI {with} models running on the developer's own machine. The developer chose each piece by hand from many generated candidates, and nothing is generated while the game runs.\n",
            by_kind(&models)
        ));
    }

    text.push_str("\n## For the owner to check (not in the logs)\n\n");
    text.push_str("- Whether to tick Code on itch.io. The logs cover assets, not source code, and say nothing of how the code was written.\n");
    text.push_str(
        "- Whether any text or dialogue was written with a model: the logs record none.\n",
    );
    text.push_str("- Each model's licence terms for a released game, reread before release. The dates above are when each was last read.\n");
    text.push_str("- Whether any file was edited by hand after it was kept: the logs record the file as kept, and the folder's check fails if it has changed.\n");

    text.push_str("\n## The shipped files\n\n| Asset | Recipe | Kind | Made by |\n| --- | --- | --- | --- |\n");
    for one in &ships {
        if one.route == "code" {
            text.push_str(&format!(
                "| (drawn at load) | {} | {} | {} |\n",
                one.recipe, one.kind, one.route
            ));
            continue;
        }
        for master in &one.masters {
            text.push_str(&format!(
                "| {master} | {} | {} | {} |\n",
                one.recipe, one.kind, one.route
            ));
        }
    }
    text
}
