//! The text reveal and its syllable events (3d part D, step 5; `DECISIONS.md`, "3d's
//! remaining parts, the design questions", Q6; checklist trait 28: "a dialogue line emits
//! syllables matching the text draw").

use engine_ui::reveal::{Reveal, RevealStyle};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const DT: f64 = 1.0 / 60.0;

/// The words of `text`'s syllables, as the letters each syllable starts on.
fn starts(text: &str) -> String {
    let reveal = Reveal::new(text, RevealStyle::default(), 0.0);
    let chars: Vec<char> = text.chars().collect();
    reveal.syllables().iter().map(|s| chars[s.letter]).collect()
}

fn count(word: &str) -> usize {
    Reveal::new(word, RevealStyle::default(), 0.0)
        .syllables()
        .len()
}

#[test]
fn syllables_start_on_vowel_groups() {
    assert_eq!(count("hello"), 2);
    assert_eq!(count("beautiful"), 3);
    assert_eq!(count("yellow"), 2, "a word's first y is a consonant");
    assert_eq!(count("rhythm"), 1, "a y inside a word is a vowel");
    assert_eq!(count("make"), 1, "a silent final e");
    assert_eq!(count("the"), 1, "an e that is the only vowel speaks");
    assert_eq!(count("free"), 1, "ee is one group");
    assert_eq!(
        count("hmm"),
        1,
        "no vowels: one syllable at the first letter"
    );
    assert_eq!(count("don't"), 1, "an apostrophe inside a word joins it");
    assert_eq!(count("café"), 2);
    assert_eq!(count("..."), 0);
    assert_eq!(starts("hmm, hello"), "heo");
}

#[test]
fn letters_appear_at_the_rate_with_pauses_after_punctuation() {
    let style = RevealStyle {
        letters_per_second: 10.0,
        comma_pause: 0.5,
        stop_pause: 1.0,
    };
    // Chars: H i , _ y o u . _ O k. Each 0.1 s after the last, plus the pauses before it.
    let reveal = Reveal::new("Hi, you. Ok", style, 2.0);
    assert_eq!(reveal.shown(1.9), 0);
    assert_eq!(reveal.shown_text(2.0), "H", "the first letter at the start");
    assert_eq!(reveal.shown_text(2.15), "Hi");
    // "," at 2.2; the space after it waits the comma's half second: 2.3 + 0.5 = 2.8.
    assert_eq!(reveal.shown_text(2.75), "Hi,");
    assert_eq!(reveal.shown_text(2.85), "Hi, ");
    // "." at 2.7 + 0.5 = 3.2; the space after it at 2.8 + 0.5 + 1.0 = 4.3.
    assert_eq!(reveal.shown_text(3.25), "Hi, you.");
    assert_eq!(reveal.shown_text(4.25), "Hi, you.");
    assert_eq!(reveal.shown_text(4.35), "Hi, you. ");
    // "k" at 3.0 + 1.5 = 4.5, with no pause after the last char.
    assert!(!reveal.done(4.45));
    assert!(reveal.done(4.55));
    assert!((reveal.ends_at() - 4.5).abs() < 1e-9);
}

#[test]
fn each_syllable_fires_the_moment_its_letter_is_drawn() {
    let text = "Well, the harvest came in early this year, didn't it?";
    let reveal = Reveal::new(text, RevealStyle::default(), 1.0);
    assert!(!reveal.syllables().is_empty());
    for s in reveal.syllables() {
        assert_eq!(
            reveal.shown(s.at),
            s.letter + 1,
            "syllable {} fires as letter {} appears",
            s.index,
            s.letter
        );
        assert_eq!(reveal.shown(s.at - 1e-9), s.letter, "and not before");
    }
}

#[test]
fn every_syllable_fires_in_exactly_one_step() {
    let text = "Bring the pot to the fire, and mind the steam.";
    let reveal = Reveal::new(text, RevealStyle::default(), 0.25);
    let mut fired = Vec::new();
    for step in 0..600 {
        fired.extend(reveal.in_step(step, DT).map(|s| s.index));
    }
    let all: Vec<u32> = (0..reveal.syllables().len() as u32).collect();
    assert_eq!(fired, all);
}

#[test]
fn a_skip_shows_everything_and_silences_what_was_to_come() {
    let text = "This is a long line that the player skips.";
    let mut reveal = Reveal::new(text, RevealStyle::default(), 0.0);
    let total = reveal.syllables().len();
    reveal.skip(0.3);
    reveal.skip(0.9);
    assert_eq!(reveal.shown_text(0.3), text, "the first skip holds");
    assert!(reveal.done(0.3));
    assert!(!reveal.done(0.29));
    let before: Vec<_> = reveal.between(0.0, 10.0).collect();
    assert!(before.iter().all(|s| s.at < 0.3));
    assert!(before.len() < total);
    assert_eq!(reveal.ends_at(), 0.3);
}

#[test]
fn syllables_know_their_words_pauses_and_questions() {
    let reveal = Reveal::new("Are you there? Yes.", RevealStyle::default(), 0.0);
    let s = reveal.syllables();
    assert_eq!(s.len(), 4, "are, you, there, yes: silent final e's");
    let words: Vec<u32> = s.iter().map(|s| s.word).collect();
    assert_eq!(words, vec![0, 1, 2, 3]);
    assert!(s.iter().all(|s| s.first_in_word));
    let pauses: Vec<bool> = s.iter().map(|s| s.before_pause).collect();
    assert_eq!(pauses, vec![false, false, true, true]);
    let questions: Vec<bool> = s.iter().map(|s| s.question).collect();
    assert_eq!(questions, vec![true, true, true, false]);
}

#[test]
fn the_same_line_reveals_the_same_way_every_time() {
    let line = "Turkey's in the oven, mind you don't open it!";
    let a = Reveal::new(line, RevealStyle::default(), 3.0);
    let b = Reveal::new(line, RevealStyle::default(), 3.0);
    assert_eq!(a.syllables(), b.syllables());
}

// ---- Paced to a recording (DECISIONS.md, 2026-11-13, "3d part D redesigned") ----

#[test]
fn a_fitted_line_ends_as_its_recording_does_and_keeps_its_pauses() {
    let text = "Welcome, traveller! Mind the fire.";
    let natural = Reveal::new(text, RevealStyle::default(), 0.0);
    let fitted = Reveal::fitted(text, RevealStyle::default(), 2.0, 3.5);
    assert!(
        (fitted.ends_at() - 5.5).abs() < 1e-9,
        "the last letter at the end"
    );
    // Every letter keeps its share of the line: times scale by one factor.
    let k = 3.5 / natural.ends_at();
    for (a, b) in natural.syllables().iter().zip(fitted.syllables()) {
        assert!((b.at - (2.0 + a.at * k)).abs() < 1e-9);
    }
}

#[test]
fn a_line_with_nothing_to_stretch_shows_whole() {
    let one = Reveal::fitted("A", RevealStyle::default(), 1.0, 2.0);
    assert!(one.done(1.0));
    let no_time = Reveal::fitted("Hello there.", RevealStyle::default(), 1.0, 0.0);
    assert!(no_time.done(1.0));
    let nan = Reveal::fitted("Hello there.", RevealStyle::default(), 1.0, f64::NAN);
    assert!(nan.done(1.0));
}
