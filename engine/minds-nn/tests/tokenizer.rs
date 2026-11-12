//! Living Minds Phase 0 step 16: the dialogue model's tokenizer. Byte-pair encoding trained in
//! Rust on the corpus, with tokens reserved above it for world entities (`DECISIONS.md`, "Living
//! Minds dialogue spike, step 16").

use engine_minds_nn::tokenizer::{
    BPE_TOKENS, BpeTrainer, END, ENTITY_TOKENS, FIRST_MERGE, Tokenizer, VOCABULARY,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn trained(text: &str, tokens: usize) -> Tokenizer {
    let mut trainer = BpeTrainer::default();
    trainer.feed(text);
    trainer.finish(tokens)
}

fn bytes(tokenizer: &Tokenizer, tokens: &[u16]) -> Vec<Vec<u8>> {
    tokens
        .iter()
        .map(|&token| tokenizer.bytes_of(token).unwrap().to_vec())
        .collect()
}

// --- the layout of the vocabulary ---

/// The sizes decided: 8,192 tokens from BPE and 256 for world entities.
#[test]
fn the_vocabulary_is_the_size_decided() {
    assert_eq!(BPE_TOKENS, 8_192);
    assert_eq!(ENTITY_TOKENS, 256);
    assert_eq!(VOCABULARY, 8_448);
    // A byte each, then the end of a text, then the merges.
    assert_eq!(END, 256);
    assert_eq!(FIRST_MERGE, 257);
}

/// With nothing learned, every byte is its own token, so any text can be written.
#[test]
fn an_untrained_tokenizer_writes_a_token_a_byte() {
    let tokenizer = Tokenizer::default();
    assert_eq!(tokenizer.len(), 257, "256 bytes and the end");
    assert_eq!(tokenizer.encode("hi"), [104, 105]);
    assert_eq!(tokenizer.decode(&[104, 105]), "hi");
    assert!(tokenizer.encode("").is_empty());
}

// --- training ---

/// The commonest pair of neighbours becomes one token, then the next commonest, counting the
/// tokens already made.
#[test]
fn the_commonest_pair_is_merged_first() {
    // "ab" is the commonest pair: four words hold it.
    let tokenizer = trained("ab ab abc abd", 257 + 1);
    assert_eq!(tokenizer.len(), 258);
    assert_eq!(tokenizer.bytes_of(FIRST_MERGE), Some(&b"ab"[..]));
    assert_eq!(
        bytes(&tokenizer, &tokenizer.encode("abc")),
        [&b"ab"[..], b"c"]
    );
}

#[test]
fn a_merge_can_build_on_an_earlier_one() {
    // A line each, so no word carries a leading space to tie with.
    let tokenizer = trained(
        "abc
abc
abc
abc
ab",
        257 + 2,
    );
    assert_eq!(tokenizer.bytes_of(FIRST_MERGE), Some(&b"ab"[..]));
    assert_eq!(tokenizer.bytes_of(FIRST_MERGE + 1), Some(&b"abc"[..]));
    assert_eq!(tokenizer.encode("abc"), [FIRST_MERGE + 1]);
}

/// Among pairs as common as each other, the one with the lower tokens wins, so the same corpus
/// always gives the same tokenizer.
#[test]
fn equal_pairs_are_merged_in_token_order() {
    let tokenizer = trained(
        "xy
xy
ab
ab",
        257 + 2,
    );
    assert_eq!(tokenizer.bytes_of(FIRST_MERGE), Some(&b"ab"[..]));
    assert_eq!(tokenizer.bytes_of(FIRST_MERGE + 1), Some(&b"xy"[..]));
}

/// A word carries the space before it, and a merge never joins two words.
#[test]
fn a_word_carries_its_leading_space_and_merges_stay_inside_words() {
    let tokenizer = trained("to be to be to be", 257 + 4);
    let made: Vec<Vec<u8>> = (FIRST_MERGE..tokenizer.len() as u16)
        .map(|token| tokenizer.bytes_of(token).unwrap().to_vec())
        .collect();
    assert!(made.contains(&b" be".to_vec()), "{made:?}");
    assert!(made.contains(&b" to".to_vec()), "{made:?}");
    for token in &made {
        let inner_space = token.iter().skip(1).any(|&byte| byte == b' ');
        assert!(
            !inner_space,
            "{:?} spans two words",
            String::from_utf8_lossy(token)
        );
    }
}

/// Punctuation is its own word, so "bread," and "bread" share the token for "bread".
#[test]
fn punctuation_is_split_from_the_letters_beside_it() {
    let tokenizer = trained("bread, bread. bread; bread bread!", 257 + 8);
    let comma = tokenizer.encode(" bread,");
    let plain = tokenizer.encode(" bread");
    assert_eq!(comma[..comma.len() - 1], plain[..]);
    assert_eq!(tokenizer.bytes_of(*comma.last().unwrap()), Some(&b","[..]));
}

#[test]
fn training_stops_when_no_pair_occurs_twice() {
    let tokenizer = trained("ab cd", 8_192);
    assert_eq!(tokenizer.len(), 257, "nothing is worth a token");
}

#[test]
fn training_makes_no_more_tokens_than_asked() {
    let text =
        "the quick brown fox jumps over the lazy dog and the quick brown fox again ".repeat(20);
    // This corpus has 39 merges worth making: after them every word is one token.
    let tokenizer = trained(&text, 280);
    assert_eq!(tokenizer.len(), 280);
    assert_eq!(trained(&text, 8_192).len(), 257 + 39);
    assert!(
        trained(&text, 100).len() == 257,
        "fewer than the bytes asks for no merges"
    );
}

#[test]
fn the_same_corpus_gives_the_same_tokenizer() {
    let text = "It was a bright cold day in the market, and the baker was early. ".repeat(30);
    assert_eq!(trained(&text, 400), trained(&text, 400));
}

/// Texts fed one after another train as one corpus.
#[test]
fn texts_can_be_fed_a_piece_at_a_time() {
    let (first, second) = ("the mill by the ford\n", "the miller at the mill\n");
    let mut trainer = BpeTrainer::default();
    trainer.feed(first);
    trainer.feed(second);
    let fed = trainer.finish(280);
    assert_eq!(fed, trained(&format!("{first}{second}"), 280));
}

// --- writing and reading text ---

#[test]
fn training_makes_text_shorter_in_tokens() {
    let text = "the miller went to the mill and the mill was shut ".repeat(40);
    let tokenizer = trained(&text, 400);
    let tokens = tokenizer.encode(&text);
    assert!(
        tokens.len() * 3 < text.len(),
        "{} tokens for {} bytes",
        tokens.len(),
        text.len()
    );
}

/// Whatever the text, reading back what was written gives the same text.
#[test]
fn any_text_reads_back_as_it_was_written() {
    let corpus = "Good morrow, neighbour! The mill-wheel turns; the bread is baked.\n".repeat(20);
    let tokenizer = trained(&corpus, 400);
    for text in [
        "Good morrow, neighbour!",
        "  two  spaces\tand a tab\r\nand lines\n\n",
        "words never seen: zyzzyva, qoph",
        "accents and more: caf\u{e9}, na\u{ef}ve, \u{65e5}\u{672c}, \u{1f33e}",
        "'Tis but a scratch, quoth he; 'twas nought.",
        "",
    ] {
        assert_eq!(tokenizer.decode(&tokenizer.encode(text)), text);
    }
}

#[test]
fn encoding_never_writes_the_end_or_an_entity() {
    let tokenizer = trained(&"the mill and the miller ".repeat(30), 300);
    let tokens = tokenizer.encode("the miller <end> entity 3");
    assert!(
        tokens
            .iter()
            .all(|&token| token != END && !Tokenizer::is_entity(token))
    );
}

// --- entities ---

/// A world entity has a token of its own above the BPE tokens, so a name is never spelled out
/// of pieces.
#[test]
fn an_entity_has_a_token_above_the_learned_ones() {
    assert_eq!(Tokenizer::entity(0), Some(8_192));
    assert_eq!(Tokenizer::entity(255), Some(8_447));
    assert_eq!(Tokenizer::entity(256), None, "past the reserved ones");
    assert_eq!(Tokenizer::entity_of(8_195), Some(3));
    assert_eq!(Tokenizer::entity_of(END), None);
    assert!(Tokenizer::is_entity(8_192) && !Tokenizer::is_entity(8_191));
}

#[test]
fn reading_names_entities_and_stops_at_the_end() {
    let tokenizer = Tokenizer::default();
    let mut tokens = tokenizer.encode("Ask ");
    tokens.push(Tokenizer::entity(2).unwrap());
    tokens.extend(tokenizer.encode(" for bread."));
    tokens.push(END);
    tokens.extend(tokenizer.encode("never read"));

    let names = ["the mill", "the ford", "Goodwife Ames"];
    let read = tokenizer.decode_with(&tokens, |entity| {
        names.get(entity).map(|name| (*name).to_owned())
    });
    assert_eq!(read, "Ask Goodwife Ames for bread.");
    // With no names, an entity reads as a marker a person can see.
    assert_eq!(tokenizer.decode(&tokens), "Ask <entity 2> for bread.");
}

/// A token that was never learned reads as nothing, not a panic: a model can put out any number.
#[test]
fn a_token_nobody_learned_reads_as_nothing() {
    let tokenizer = Tokenizer::default();
    assert_eq!(tokenizer.bytes_of(5_000), None);
    assert_eq!(tokenizer.decode(&[104, 5_000, 105]), "hi");
}

/// Bytes that don't make whole characters read as the replacement character.
#[test]
fn half_a_character_reads_as_a_replacement() {
    let tokenizer = Tokenizer::default();
    assert_eq!(tokenizer.decode(&[0xC3]), "\u{fffd}");
}

// --- saving ---

#[test]
fn a_tokenizer_saves_as_text_and_loads_the_same() {
    let tokenizer = trained(&"the mill and the miller and the ford ".repeat(30), 320);
    let saved = tokenizer.to_text();
    assert!(
        saved.starts_with("living-minds-bpe 1\n"),
        "{}",
        &saved[..40]
    );
    let loaded = Tokenizer::from_text(&saved).unwrap();
    assert_eq!(loaded, tokenizer);
    assert_eq!(loaded.encode("the miller"), tokenizer.encode("the miller"));
}

#[test]
fn a_file_that_is_not_a_tokenizer_is_refused_with_the_reason() {
    assert!(
        Tokenizer::from_text("")
            .unwrap_err()
            .contains("living-minds-bpe")
    );
    assert!(
        Tokenizer::from_text("something else 1\n")
            .unwrap_err()
            .contains("living-minds-bpe")
    );
    let bad_number = "living-minds-bpe 1\n97 x\n";
    assert!(
        Tokenizer::from_text(bad_number)
            .unwrap_err()
            .contains("line 2")
    );
    // A merge may only join tokens that exist by then.
    let too_soon = "living-minds-bpe 1\n97 300\n";
    assert!(
        Tokenizer::from_text(too_soon)
            .unwrap_err()
            .contains("line 2")
    );
}
