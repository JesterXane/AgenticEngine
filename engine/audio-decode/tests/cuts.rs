//! Syllables cut on a strip's beat grid, the cut list and slicing at load (3d step 9;
//! `DECISIONS.md`, 2026-11-12, "3d step 9, making the syllables" and "3d step 9, how cut
//! syllables are stored").

use engine_audio_decode::cuts::{Cut, CutSettings, find, parse, slice, write};

const RATE: u32 = 48_000;
/// 120 bpm.
const BEAT: usize = 24_000;

/// A strip of `beats` beats after `lead` silent frames: on each beat listed in `sung`, a
/// syllable of `len` frames at 0.5 starting `at` frames into the beat, and a quiet hum (0.001)
/// everywhere else.
fn strip(lead: usize, beats: usize, sung: &[(usize, usize, usize)]) -> Vec<f64> {
    let mut s = vec![0.0; lead + beats * BEAT];
    for x in &mut s[lead..] {
        *x = 0.001;
    }
    for &(beat, at, len) in sung {
        let from = lead + beat * BEAT + at;
        for (i, x) in s[from..from + len].iter_mut().enumerate() {
            // Alternating sign, so it is sound and not a DC step.
            *x = if i % 2 == 0 { 0.5 } else { -0.5 };
        }
    }
    s
}

fn settings(beats: u32) -> CutSettings {
    CutSettings {
        beats,
        ..CutSettings::default()
    }
}

#[test]
fn the_grid_starts_at_the_first_sound_and_keeps_each_beats_voiced_part() {
    // Silence for 0.25 s, then four beats: syllables 9600 frames (0.2 s) long.
    let s = strip(
        12_000,
        4,
        &[(0, 0, 9_600), (1, 2_400, 9_600), (3, 0, 9_600)],
    );
    let cuts = find(&s, RATE, &settings(4));
    assert_eq!(
        cuts,
        vec![
            Cut {
                beat: 0,
                start: 12_000,
                frames: 9_600
            },
            Cut {
                beat: 1,
                start: 12_000 + 24_000 + 2_400,
                frames: 9_600
            },
            // Beat 2 is only the hum: below the threshold, so no syllable.
            Cut {
                beat: 3,
                start: 12_000 + 72_000,
                frames: 9_600
            },
        ]
    );
}

#[test]
fn a_long_syllable_is_capped_and_a_short_one_dropped() {
    // Beat 0 sings for 0.45 s; beat 1 for 2.5 ms, under the 80 ms floor.
    let s = strip(0, 2, &[(0, 0, 21_600), (1, 0, 120)]);
    let cuts = find(&s, RATE, &settings(2));
    assert_eq!(
        cuts,
        vec![Cut {
            beat: 0,
            start: 0,
            frames: 14_400
        }],
        "300 ms at most"
    );
}

#[test]
fn only_the_lyrics_beats_are_cut() {
    let sung: Vec<_> = (0..6).map(|b| (b, 0, 9_600)).collect();
    let s = strip(0, 6, &sung);
    assert_eq!(find(&s, RATE, &settings(4)).len(), 4);
}

#[test]
fn a_silent_strip_has_no_cuts() {
    assert!(find(&vec![0.0; 48_000], RATE, &CutSettings::default()).is_empty());
    let zero_tempo = CutSettings {
        bpm: 0.0,
        ..CutSettings::default()
    };
    assert!(find(&strip(0, 1, &[(0, 0, 9_600)]), RATE, &zero_tempo).is_empty());
}

#[test]
fn a_cut_list_reads_back_what_was_written() {
    let cuts = vec![
        Cut {
            beat: 0,
            start: 1_200,
            frames: 14_400,
        },
        Cut {
            beat: 2,
            start: 49_000,
            frames: 9_000,
        },
    ];
    let text = write("masters/voice/sign-voice-1.flac", "ab12", RATE, &cuts);
    assert!(text.starts_with("# cuts 1\n# master masters/voice/sign-voice-1.flac\n"));
    assert_eq!(parse(&text).unwrap(), cuts);
    assert!(parse("0 1 2\n0 x 2").unwrap_err().starts_with("line 2:"));
    assert!(parse("0 1").is_err());
    assert!(parse("0 1 0").is_err(), "an empty cut");
}

#[test]
fn slicing_fades_each_end_and_stops_at_the_masters_end() {
    let mono = vec![1.0; 100];
    let cuts = [
        Cut {
            beat: 0,
            start: 10,
            frames: 40,
        },
        Cut {
            beat: 1,
            start: 90,
            frames: 40,
        },
        Cut {
            beat: 2,
            start: 500,
            frames: 10,
        },
    ];
    let pieces = slice(&mono, &cuts, 4, 9);
    assert_eq!(pieces[0].len(), 40);
    assert_eq!(pieces[0][0], 0.2, "fading in: 1 of 5");
    assert_eq!(pieces[0][4], 1.0, "full after the fade in");
    assert_eq!(pieces[0][39], 0.1, "fading out: 1 of 10");
    assert_eq!(pieces[1].len(), 10, "shortened at the master's end");
    assert!(pieces[1][0] > 0.0 && pieces[1][9] > 0.0 && pieces[1][9] < 0.5);
    assert!(pieces[2].is_empty(), "past the end");
}
