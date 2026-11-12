//! The report back from the audio thread: counters, each music player's frames taken, and the
//! voices that have ended (`DECISIONS.md`, 2026-11-11, "Track G, M3 audio parts C and E as
//! built, and the shipped format": "a small per-frame report (counters and ended voices)").

use engine_audio::{
    AudioConfig, BusDesc, Command, ENDED_RING, Emitter, Gain, Graph, MusicAction, MusicDesc,
    MusicId, MusicTrack, MusicWhen, PcmId, Report, Source, SpatialSettings, Spatializer, VoiceId,
    report_channel,
};
use engine_testkit::audio::RecordingSink;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;

fn config() -> AudioConfig {
    let mut config = AudioConfig::new(vec![BusDesc::root("master")]);
    config.music = vec![
        MusicDesc::new("a", "master").ring_seconds(0.5),
        MusicDesc::new("b", "master").ring_seconds(0.5),
    ];
    config
}

fn sink() -> RecordingSink {
    RecordingSink::new(&config(), RATE).unwrap()
}

/// Plays a buffer of `frames` frames once and returns its voice.
fn one_shot(sink: &mut RecordingSink, frames: usize, at: u64) -> VoiceId {
    let buffer = sink.graph_mut().add_pcm(vec![0.25; frames]);
    let master = sink.layout().root();
    sink.play(Source::Pcm { buffer }, master, Gain::UNITY, Some(at))
}

/// Writes the graph's report and reads it on the other side.
fn report(sink: &mut RecordingSink) -> Report {
    let (mut writer, mut reader) = report_channel(sink.layout().music_count());
    sink.graph_mut().report(&mut writer);
    let mut report = Report::default();
    reader.read(&mut report);
    report
}

#[test]
fn counters_and_the_frame_cross_the_channel() {
    let mut sink = sink();
    let master = sink.layout().root();
    // Two invalid commands: an unknown buffer and a bad rate.
    sink.play(
        Source::Pcm { buffer: PcmId(99) },
        master,
        Gain::UNITY,
        Some(0),
    );
    sink.send(
        Command::VoiceRate {
            voice: VoiceId(1),
            rate: -1.0,
        },
        Some(0),
    );
    sink.send(
        Command::PcmReserve {
            buffer: PcmId(5),
            frames: 10,
            channels: 1,
        },
        None,
    );
    sink.render(256);
    let report = report(&mut sink);
    assert_eq!(report.frame, 256);
    assert_eq!(report.stats, sink.graph().stats());
    assert_eq!(report.stats.invalid, 2);
    assert_eq!(report.stats.pcm_refused, 1, "no arena");
    assert_eq!(report.music_taken, vec![0, 0]);
    assert_eq!(report.ended_lost, 0);
}

#[test]
fn each_music_players_frames_taken_are_reported() {
    let mut sink = sink();
    let b = MusicId(1);
    sink.send(
        Command::MusicTrack {
            player: b,
            track: MusicTrack::unlooped(),
        },
        None,
    );
    sink.graph_mut().music_write(b, &[100; 2 * 5000]);
    sink.send(
        Command::Music {
            when: MusicWhen::Now,
            action: MusicAction::Play { player: b },
        },
        Some(0),
    );
    sink.render(1024);
    let report = report(&mut sink);
    assert_eq!(report.music_taken, vec![0, 1024]);
    assert_eq!(report.taken(b), 1024);
    assert_eq!(report.taken(MusicId(0)), 0);
    assert_eq!(report.taken(MusicId(9)), 0, "an unknown player reads 0");
}

#[test]
fn a_voice_that_plays_out_is_reported_once() {
    let mut sink = sink();
    // The graph renders whole 128-frame blocks, so the first `render(64)` already plays
    // frames 0..128: the sound must outlast that block to be still playing after it. 200
    // frames ends inside the second block, which the next `render(128)` reaches.
    let voice = one_shot(&mut sink, 200, 0);
    let (mut writer, mut reader) = report_channel(2);
    let mut report = Report::default();

    sink.render(64);
    sink.graph_mut().report(&mut writer);
    reader.read(&mut report);
    assert!(report.ended.is_empty(), "still playing");

    sink.render(128);
    sink.graph_mut().report(&mut writer);
    reader.read(&mut report);
    assert_eq!(report.ended, vec![voice]);

    sink.render(128);
    sink.graph_mut().report(&mut writer);
    reader.read(&mut report);
    assert!(
        report.ended.is_empty(),
        "each read holds only what ended since the last"
    );
}

#[test]
fn every_way_a_voice_stops_playing_is_reported() {
    let mut config = config();
    config.voice_cap = 2;
    config.pcm_arena_bytes = 2 * 1000;
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let master = sink.layout().root();
    // Stopped by the game.
    let stopped = sink.play(
        Source::Sine { hz: 100.0 },
        master,
        Gain::linear(0.5),
        Some(0),
    );
    sink.send(Command::Stop { voice: stopped }, Some(100));
    // Never started: its buffer doesn't exist.
    let refused = sink.play(
        Source::Pcm { buffer: PcmId(77) },
        master,
        Gain::UNITY,
        Some(0),
    );
    sink.render(1024);
    let mut ended = Vec::new();
    sink.graph_mut().take_ended(&mut ended);
    ended.sort();
    assert_eq!(ended, vec![stopped, refused]);

    // Stolen by the voice cap: the quietest goes.
    let quiet = sink.play(
        Source::Sine { hz: 100.0 },
        master,
        Gain::linear(0.1),
        Some(1024),
    );
    let loud = sink.play(
        Source::Sine { hz: 200.0 },
        master,
        Gain::linear(0.5),
        Some(1024),
    );
    let third = sink.play(
        Source::Sine { hz: 300.0 },
        master,
        Gain::linear(0.4),
        Some(2000),
    );
    sink.render(2048);
    ended.clear();
    sink.graph_mut().take_ended(&mut ended);
    assert_eq!(ended, vec![quiet]);

    // Its arena buffer was freed under it.
    sink.send(Command::Stop { voice: loud }, None);
    sink.send(Command::Stop { voice: third }, None);
    sink.send(
        Command::PcmReserve {
            buffer: PcmId(0),
            frames: 500,
            channels: 1,
        },
        None,
    );
    assert!(sink.graph_mut().pcm_write(PcmId(0), 0, &[1000; 500]));
    sink.send(Command::PcmReady { buffer: PcmId(0) }, None);
    sink.render(1024);
    let looping = sink.play(
        Source::PcmLoop { buffer: PcmId(0) },
        master,
        Gain::UNITY,
        None,
    );
    sink.render(512);
    sink.send(Command::PcmFree { buffer: PcmId(0) }, None);
    sink.render(1024);
    ended.clear();
    sink.graph_mut().take_ended(&mut ended);
    ended.sort();
    assert_eq!(ended, vec![loud, third, looping]);
    assert_eq!(sink.graph().voices(), 0);
}

#[test]
fn a_full_ring_keeps_the_rest_for_the_next_report() {
    let mut sink = sink();
    let master = sink.layout().root();
    // More refused voices than the ring holds, a few at a time so the graph can stage them.
    let (mut writer, mut reader) = report_channel(2);
    let mut all = Vec::new();
    let mut sent = 0;
    for _ in 0..ENDED_RING / 100 + 4 {
        for _ in 0..100 {
            sink.play(Source::Pcm { buffer: PcmId(99) }, master, Gain::UNITY, None);
            sent += 1;
        }
        sink.render(128);
        sink.graph_mut().report(&mut writer);
    }
    let total = sent;
    // Nothing was read yet: the ring is full and the rest wait in the graph.
    let mut report = Report::default();
    reader.read(&mut report);
    assert_eq!(report.ended.len(), ENDED_RING);
    all.extend_from_slice(&report.ended);
    sink.graph_mut().report(&mut writer);
    reader.read(&mut report);
    all.extend_from_slice(&report.ended);
    // What the graph's own list could not hold is counted, not silently dropped.
    assert_eq!(all.len() as u64 + report.ended_lost, total as u64);
    assert!(report.ended_lost > 0);
    let mut sorted = all.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), all.len(), "no voice is reported twice");
    assert_eq!(all[0], VoiceId(1), "in the order they ended");
}

#[test]
fn a_spatializer_forgets_the_voices_a_report_says_have_ended() {
    let mut sink = sink();
    let master = sink.layout().root();
    let mut spatializer = Spatializer::new(SpatialSettings::default());
    let short = sink.graph_mut().add_pcm(vec![0.25; 200]);
    let long = sink.graph_mut().add_pcm(vec![0.25; 20_000]);
    let mut voices = Vec::new();
    for buffer in [short, long] {
        let emitter = Emitter::at([1.0, 0.0, -1.0]);
        let start = spatializer.place(&emitter, Gain::UNITY);
        let voice = sink.play_panned(
            Source::Pcm { buffer },
            master,
            Gain::linear(start.gain),
            start.pan,
            Some(0),
        );
        spatializer.track(voice, emitter, Gain::UNITY);
        voices.push(voice);
    }
    assert_eq!(spatializer.len(), 2);
    sink.render(1024);
    let report = report(&mut sink);
    assert_eq!(report.ended, vec![voices[0]]);
    assert_eq!(spatializer.forget_ended(&report.ended), 1);
    assert_eq!(spatializer.len(), 1);
    assert!(
        spatializer.set_emitter(voices[1], Emitter::at([2.0, 0.0, 0.0])),
        "the long one stays"
    );
    assert!(!spatializer.set_emitter(voices[0], Emitter::at([2.0, 0.0, 0.0])));
    // A voice it never tracked changes nothing.
    assert_eq!(spatializer.forget_ended(&[VoiceId(500)]), 0);
}

#[test]
fn reports_cross_threads() {
    // The writer goes to the audio thread and the reader stays with the game.
    let mut graph = Graph::new(&config(), RATE).unwrap();
    let (mut writer, mut reader) = report_channel(2);
    let master = graph.layout().root();
    graph.send(
        Command::Play {
            voice: VoiceId(7),
            source: Source::Pcm { buffer: PcmId(3) },
            bus: master,
            gain: Gain::UNITY,
            pan: 0.0,
        },
        None,
    );
    #[cfg(not(target_arch = "wasm32"))]
    {
        let audio = std::thread::spawn(move || {
            let mut out = vec![0.0f32; 512];
            graph.render(&mut out);
            graph.report(&mut writer);
        });
        audio.join().unwrap();
    }
    #[cfg(target_arch = "wasm32")]
    {
        let mut out = vec![0.0f32; 512];
        graph.render(&mut out);
        graph.report(&mut writer);
    }
    let mut report = Report::default();
    reader.read(&mut report);
    assert_eq!(report.frame, 256);
    assert_eq!(report.ended, vec![VoiceId(7)]);
    assert_eq!(report.stats.invalid, 1);
}

#[test]
fn a_report_survives_its_byte_form() {
    let report = Report {
        frame: 123_456_789_012,
        stats: engine_audio::Stats {
            dropped: 1,
            invalid: 2,
            stolen: 3,
            pcm_refused: 4,
            music_underruns: 5,
            music_dropped: 6,
        },
        music_taken: vec![7, u64::MAX, 9],
        ended: vec![VoiceId(10), VoiceId(u32::MAX), VoiceId(0)],
        ended_lost: 11,
    };
    let mut bytes = vec![0u8; report.byte_len()];
    assert_eq!(report.write_bytes(&mut bytes), Some(bytes.len()));
    assert_eq!(bytes.len(), 8 * 8 + 8 + 3 * 8 + 3 * 4);
    let mut back = Report::default();
    assert!(back.read_bytes(&bytes));
    assert_eq!(back, report);
    // An empty report is 72 bytes: eight u64 and two u32 counts.
    let empty = Report::default();
    assert_eq!(empty.byte_len(), 72);
    // Too little room, or bytes cut short, change nothing.
    assert_eq!(report.write_bytes(&mut bytes[..10]), None);
    let before = back.clone();
    assert!(!back.read_bytes(&bytes[..bytes.len() - 1]));
    assert!(!back.read_bytes(&bytes[..40]));
    assert!(!back.read_bytes(&[]));
    assert_eq!(back, before);
    // Bytes after the report are ignored.
    bytes.extend_from_slice(&[9; 7]);
    assert!(back.read_bytes(&bytes));
    assert_eq!(back, report);
}
