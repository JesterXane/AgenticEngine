//! 3d's gate on the sample game itself (step 10d; `docs/design/3d-audio-rest.md`, "Step 10, the
//! gate, in parts" and "Part D redesigned"; checklist traits 26 to 30). Trait 27's section and
//! position-fade tests on the game's own score are `tests/music_director.rs`; the engine's own
//! tests for each trait are in engine-audio, engine-ui and engine-core.

use engine_audio::{Consumer, Delivery, Gain, MusicId, Report, Sender, Source, command_queue};
use engine_host::{AudioInfo, Game};
use engine_testkit::audio::RecordingSink;
use engine_ui::lines::LineTable;
use engine_ui::reveal::{Reveal, RevealStyle};
use sample_game::audio::config;
use sample_game::host::SampleGame;
use sample_game::talk::{LINES, Loading, recording, sign_line};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;
/// A 60 Hz step.
const STEP: usize = 800;
/// The scripted playthrough's length.
const STEPS: usize = 480;

/// The scripted playthrough with its audio running through a recording sink: the game's
/// commands go through a real queue, and each step the sink renders one step's frames and the
/// game gets the report the host would give it.
fn play() -> (RecordingSink, Vec<String>) {
    let mut sink = RecordingSink::new(&config(), RATE).unwrap();
    let (producer, mut consumer): (_, Consumer) = command_queue(16_384);
    let mut game = SampleGame::scripted(STEPS);
    game.audio_started(
        Sender::new(producer),
        AudioInfo {
            sample_rate: Some(RATE),
            buffer_frames: None,
        },
    );
    // A scripted game ignores the input it is handed.
    let idle = sample_game::Sim::scripted_frames().swap_remove(0);
    for _ in 0..STEPS {
        game.step(&idle);
        sink.graph_mut().drain(&mut consumer);
        sink.render(STEP);
        let graph = sink.graph();
        let report = Report {
            frame: sink.frames() as u64,
            stats: graph.stats(),
            music_taken: vec![graph.music_taken(MusicId(0)), graph.music_taken(MusicId(1))],
            ended: Vec::new(),
            ended_lost: 0,
        };
        game.audio_report(&report);
    }
    (sink, game.log().to_vec())
}

// ---- Trait 30: audio that reacts to gameplay, the same on every run ----

#[test]
fn the_scripted_playthrough_sounds_the_same_every_time() {
    let (first, log) = play();
    let (second, _) = play();
    assert_eq!(first.hash(), second.hash(), "a replay sounds the same");
    let stats = first.graph().stats();
    assert_eq!(stats.invalid, 0, "no refused commands");
    assert_eq!(stats.music_underruns, 0, "the music never ran dry");
    assert!(
        log.iter().any(|l| l.starts_with("music calm")),
        "the score started: {log:?}"
    );
    assert!(first.left().iter().any(|&s| s != 0.0), "it is heard");
}

/// The playthrough's audio, recorded on Nov 13, 2026 after the owner reviewed 3d's demo
/// document and signed the gate off (`DECISIONS.md`, "3d signed off").
const PLAYTHROUGH_GOLDEN: Option<u64> = Some(0x33ab_0592_705b_4c1c);

#[test]
fn the_scripted_playthrough_matches_its_golden() {
    let (sink, _) = play();
    match PLAYTHROUGH_GOLDEN {
        Some(golden) => assert_eq!(sink.hash(), golden),
        None => eprintln!(
            "playthrough audio hash {:#018x} (not yet a golden)",
            sink.hash()
        ),
    }
}

// ---- Trait 26: dialogue at scale (the 20,000-line load is engine-ui's) ----

#[test]
fn every_voiced_line_has_its_kept_recordings() {
    let table = LineTable::parse(LINES).expect("the game's line table parses");
    for line in table.lines() {
        if let Some(audio) = &line.audio {
            let takes = recording(audio).unwrap_or_else(|| panic!("`{audio}` is kept"));
            assert!(!takes.is_empty());
        }
    }
}

// ---- Trait 28: the line's text drawn with its voice ----

#[test]
fn the_signs_text_is_paced_to_each_kept_take() {
    let line = sign_line();
    let Some(Loading::Line(load)) = Loading::new(Delivery::Lines, &line, RATE).unwrap() else {
        panic!("the sign speaks its line's recordings");
    };
    let frames = load.frames();
    assert_eq!(frames.len(), 4, "the owner's four kept takes");
    for f in frames {
        let seconds = f as f64 / f64::from(RATE);
        assert!((1.0..20.0).contains(&seconds), "a take of {seconds} s");
        let reveal = Reveal::fitted(&line.text, RevealStyle::default(), 3.0, seconds);
        assert!(
            (reveal.ends_at() - (3.0 + seconds)).abs() < 1e-9,
            "the last letter appears as the take ends"
        );
        assert!(!reveal.done(3.0 + seconds - 0.05));
    }
}

// ---- Trait 29: the voice ducks the music ----

/// The output of a sink with a steady tone on the music bus and/or the sign's first take on the
/// voice bus, both from frame 0.
fn mix(music: bool, voice: bool) -> Vec<f32> {
    let mut sink = RecordingSink::new(&config(), RATE).unwrap();
    let layout = sink.layout().clone();
    let take = {
        let line = sign_line();
        let Some(Loading::Line(_)) = Loading::new(Delivery::Lines, &line, RATE).unwrap() else {
            panic!("the sign speaks its line's recordings");
        };
        let bytes = recording(line.audio.as_deref().unwrap()).unwrap()[0];
        let sound = engine_audio_decode::wav::Sound::from_wav(bytes).unwrap();
        let mono: Vec<f32> = sound.channels()[0].iter().map(|&s| s as f32).collect();
        engine_audio::resample(&mono, 1, sound.rate(), RATE)
    };
    let buffer = sink.graph_mut().add_pcm(take);
    if music {
        sink.play(
            Source::Sine { hz: 220.0 },
            layout.bus("music").unwrap(),
            Gain::linear(0.3),
            Some(0),
        );
    }
    if voice {
        sink.play(
            Source::Pcm { buffer },
            layout.bus("voice").unwrap(),
            Gain::linear(1.0),
            Some(0),
        );
    }
    sink.render(RATE as usize * 2);
    sink.left().to_vec()
}

fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

#[test]
fn the_voice_ducks_the_music_under_it() {
    let alone = mix(true, false);
    let both = mix(true, true);
    let voice = mix(false, true);
    // The buses sum, so the music's share of the mix is the mix less the voice alone.
    let ducked: Vec<f32> = both.iter().zip(&voice).map(|(b, v)| b - v).collect();
    // From 0.5 s to 1.5 s, while the sign speaks, past the compressor's 10 ms attack.
    let window = RATE as usize / 2..RATE as usize * 3 / 2;
    let (before, under) = (rms(&alone[window.clone()]), rms(&ducked[window]));
    assert!(
        under < before * 0.8,
        "the music dips under the voice: {under} against {before}"
    );
}
