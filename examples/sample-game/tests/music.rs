//! The sample game's score, made in code and rendered through the engine's graph (3d step 10b).

use engine_audio::{Conductor, MusicId, MusicSource, SectionId};
use sample_game::music::{BPM, Piece, STEMS, section_frames};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;

fn piece() -> Piece {
    Piece::render(RATE).expect("the score renders")
}

/// Stem `stem`'s left channel over frames `range`, as -1 to 1.
fn stem(piece: &Piece, stem: usize, range: std::ops::Range<u64>) -> Vec<f32> {
    let frame = 2 * STEMS as usize;
    range
        .map(|f| f32::from(piece.frames[f as usize * frame + 2 * stem]) / 32_768.0)
        .collect()
}

fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

#[test]
fn the_piece_is_two_sections_of_four_bars() {
    let piece = piece();
    // 16 beats at 100 bpm is 9.6 s.
    assert_eq!(section_frames(RATE), 460_800);
    assert_eq!(piece.len(), 2 * 460_800);
    assert_eq!(BPM, 100.0);
}

#[test]
fn every_stem_of_every_section_sounds_and_none_clips() {
    let piece = piece();
    let len = section_frames(RATE);
    for (name, range) in [("calm", 0..len), ("tense", len..2 * len)] {
        for s in 0..STEMS as usize {
            let samples = stem(&piece, s, range.clone());
            let level = rms(&samples);
            assert!(level > 0.005, "{name} stem {s} sounds ({level})");
            let peak = samples.iter().fold(0.0f32, |p, x| p.max(x.abs()));
            assert!(peak < 0.99, "{name} stem {s} doesn't clip ({peak})");
        }
    }
}

#[test]
fn the_tense_section_is_busier_than_the_calm_one() {
    let piece = piece();
    let len = section_frames(RATE);
    let calm = rms(&stem(&piece, 1, 0..len));
    let tense = rms(&stem(&piece, 1, len..2 * len));
    assert!(tense > calm, "the drums are louder than the drone and hats");
}

#[test]
fn the_piece_renders_the_same_every_time() {
    assert_eq!(piece().frames, piece().frames);
}

#[test]
fn its_score_plays() {
    let piece = piece();
    let score = piece.score();
    assert_eq!(score.check(), Ok(()));
    assert_eq!(score.find("calm"), Some(SectionId(0)));
    assert_eq!(score.find("tense"), Some(SectionId(1)));
    assert!(Conductor::new(score, [MusicId(0), MusicId(1)], RATE).is_ok());
}

#[test]
fn a_piece_source_reads_whole_frames_and_seeks() {
    let piece = piece();
    let mut source = piece.source();
    source.seek(piece.len() - 3);
    let mut out = vec![0i16; 10 * 2 * STEMS as usize];
    assert_eq!(source.read(&mut out), 3, "three frames left");
    assert_eq!(&out[..12], &piece.frames[piece.frames.len() - 12..]);
    assert_eq!(source.read(&mut out), 0, "the end");
}
