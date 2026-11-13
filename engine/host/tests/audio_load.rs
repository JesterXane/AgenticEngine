//! The sound loader: a FLAC or WAV file's bytes into the graph's PCM arena, a slice a frame
//! (`DECISIONS.md`, 2026-11-11, "Track G, M3 audio parts C and E as built, and the shipped
//! format": effects ship as their FLAC masters, read by the engine's own reader in
//! `engine-audio-decode`). No device: the graph is rendered here directly.

use engine_audio::{
    AudioConfig, BLOCK_FRAMES, BusDesc, Command, Consumer, Gain, Graph, PcmId, Sender, Source,
    VoiceId, command_queue, resample, resampled_frames, sample_from_i16, sample_to_i16,
};
use engine_audio_decode::wav::Sound;
use engine_host::audio_load::{LoadDone, SoundLoader};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;
/// Half a second of two channels at 22.05 kHz, 16 bits, as ComfyUI wrote it
/// (`engine/audio-decode/tests/flac.rs` describes the file).
const TONES_FLAC: &[u8] = include_bytes!("../../audio-decode/tests/fixtures/audio/tones.flac");

/// A graph with an arena of `samples` samples, and a queue of `records` records to it.
fn graph(samples: usize, records: usize) -> (Graph, Sender, Consumer) {
    let mut config = AudioConfig::new(vec![BusDesc::root("master")]);
    config.pcm_arena_bytes = 2 * samples;
    let graph = Graph::new(&config, RATE).unwrap();
    let (producer, consumer) = command_queue(records);
    (graph, Sender::new(producer), consumer)
}

/// A 16-bit PCM WAV file of interleaved samples.
fn wav(channels: u16, rate: u32, samples: &[i16]) -> Vec<u8> {
    let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    let block = channels * 2;
    let mut out = b"RIFF".to_vec();
    out.extend((36 + data.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes()); // plain PCM
    out.extend(channels.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * u32::from(block)).to_le_bytes());
    out.extend(block.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    out
}

/// A ramp of distinct values.
fn pattern(len: usize) -> Vec<i16> {
    (0..len)
        .map(|i| (i as i32 * 37 % 20_011 - 10_000) as i16)
        .collect()
}

/// Pumps the loader with `budget` frames a call, draining the queue after each, until it has
/// nothing left. Returns what finished and how many calls it took.
fn run(
    loader: &mut SoundLoader,
    graph: &mut Graph,
    sender: &mut Sender,
    consumer: &mut Consumer,
    budget: usize,
) -> (Vec<LoadDone>, usize) {
    let mut done = Vec::new();
    let mut calls = 0;
    while loader.pending() > 0 {
        done.extend(loader.pump(sender, budget));
        graph.drain(consumer);
        calls += 1;
        assert!(calls < 10_000, "the loader stalled");
    }
    (done, calls)
}

/// Plays a loaded buffer from the next block and returns the two sides, `frames` long.
fn play(graph: &mut Graph, buffer: PcmId, frames: usize) -> (Vec<f32>, Vec<f32>) {
    let master = graph.layout().root();
    graph.send(
        Command::Play {
            voice: VoiceId(1),
            source: Source::Pcm { buffer },
            bus: master,
            gain: Gain::UNITY,
            pan: 0.0,
        },
        None,
    );
    let blocks = frames.div_ceil(BLOCK_FRAMES);
    let mut out = vec![0.0f32; 2 * blocks * BLOCK_FRAMES];
    graph.render(&mut out);
    let left = out.iter().step_by(2).copied().take(frames).collect();
    let right = out
        .iter()
        .skip(1)
        .step_by(2)
        .copied()
        .take(frames)
        .collect();
    (left, right)
}

#[test]
fn a_wav_at_the_graphs_rate_loads_sample_for_sample() {
    let (mut graph, mut sender, mut consumer) = graph(20_000, 1024);
    let samples = pattern(5000);
    let mut loader = SoundLoader::new(RATE);
    loader.load(PcmId(3), wav(1, RATE, &samples));
    assert_eq!(loader.pending(), 1);
    assert!(!graph.pcm_ready(PcmId(3)));
    let (done, _) = run(&mut loader, &mut graph, &mut sender, &mut consumer, 4096);
    assert_eq!(
        done,
        [LoadDone::Loaded {
            buffer: PcmId(3),
            frames: 5000,
            channels: 1
        }]
    );
    assert!(graph.pcm_ready(PcmId(3)));
    assert_eq!(graph.pcm_arena_free(), 15_000);
    let (left, right) = play(&mut graph, PcmId(3), 5000);
    for (n, &s) in samples.iter().enumerate() {
        assert_eq!(left[n], sample_from_i16(s), "frame {n}");
    }
    assert_eq!(right, left);
    assert_eq!(graph.stats().invalid, 0);
    assert_eq!(sender.dropped(), 0);
}

#[test]
fn a_stereo_wav_loads_both_sides() {
    let (mut graph, mut sender, mut consumer) = graph(20_000, 1024);
    let samples = pattern(6000); // 3000 frames
    let mut loader = SoundLoader::new(RATE);
    loader.load(PcmId(0), wav(2, RATE, &samples));
    let (done, _) = run(&mut loader, &mut graph, &mut sender, &mut consumer, 4096);
    assert_eq!(
        done,
        [LoadDone::Loaded {
            buffer: PcmId(0),
            frames: 3000,
            channels: 2
        }]
    );
    let (left, right) = play(&mut graph, PcmId(0), 3000);
    for n in 0..3000 {
        assert_eq!(left[n], sample_from_i16(samples[2 * n]));
        assert_eq!(right[n], sample_from_i16(samples[2 * n + 1]));
    }
}

#[test]
fn a_flac_at_another_rate_is_converted_to_the_graphs() {
    let (mut graph, mut sender, mut consumer) = graph(100_000, 4096);
    let mut loader = SoundLoader::new(RATE);
    loader.load(PcmId(1), TONES_FLAC.to_vec());
    let (done, _) = run(&mut loader, &mut graph, &mut sender, &mut consumer, 2000);
    // 11,025 frames at 22.05 kHz are 24,000 at 48 kHz.
    assert_eq!(resampled_frames(11_025, 22_050, RATE), 24_000);
    assert_eq!(
        done,
        [LoadDone::Loaded {
            buffer: PcmId(1),
            frames: 24_000,
            channels: 2
        }]
    );
    assert!(graph.pcm_ready(PcmId(1)));

    // The same file read and converted in one go, without the loader's slices.
    let sound = Sound::from_flac(TONES_FLAC).unwrap();
    let interleaved: Vec<f32> = (0..sound.frames())
        .flat_map(|n| [sound.channels()[0][n] as f32, sound.channels()[1][n] as f32])
        .collect();
    let expected: Vec<i16> = resample(&interleaved, 2, 22_050, RATE)
        .into_iter()
        .map(sample_to_i16)
        .collect();
    assert_eq!(expected.len(), 48_000);
    let (left, right) = play(&mut graph, PcmId(1), 24_000);
    for n in 0..24_000 {
        assert_eq!(left[n], sample_from_i16(expected[2 * n]), "frame {n}");
        assert_eq!(right[n], sample_from_i16(expected[2 * n + 1]), "frame {n}");
    }
    assert!(left.iter().any(|&s| s.abs() > 0.05), "there is sound in it");
    assert_eq!(graph.stats().invalid, 0);
}

#[test]
fn a_load_is_spread_over_frames_by_its_budget() {
    let (mut graph, mut sender, mut consumer) = graph(40_000, 4096);
    let samples = pattern(30_000);
    let mut loader = SoundLoader::new(RATE);
    loader.load(PcmId(0), wav(1, RATE, &samples));
    // The first call reads the file and nothing more.
    assert!(loader.pump(&mut sender, 1000).is_empty());
    graph.drain(&mut consumer);
    assert_eq!(graph.pcm_arena_free(), 40_000, "nothing reserved yet");
    // Then at most 1000 frames a call: 30 calls of samples.
    let mut calls = 0;
    let mut done = Vec::new();
    while loader.pending() > 0 {
        done.extend(loader.pump(&mut sender, 1000));
        graph.drain(&mut consumer);
        calls += 1;
        if calls == 15 {
            assert!(!graph.pcm_ready(PcmId(0)), "halfway: not ready");
            assert_eq!(graph.pcm_arena_free(), 10_000, "but its room is taken");
        }
        assert!(calls < 100);
    }
    assert!((30..=32).contains(&calls), "{calls} calls");
    assert_eq!(done.len(), 1);
    assert!(graph.pcm_ready(PcmId(0)));
    let (left, _) = play(&mut graph, PcmId(0), 30_000);
    assert!((0..30_000).all(|n| left[n] == sample_from_i16(samples[n])));
}

#[test]
fn a_small_queue_only_slows_a_load() {
    // 32 records: at most 31 x 32 samples a call.
    let (mut graph, mut sender, mut consumer) = graph(20_000, 32);
    let samples = pattern(9000);
    let mut loader = SoundLoader::new(RATE);
    loader.load(PcmId(2), wav(1, RATE, &samples));
    let (done, calls) = run(&mut loader, &mut graph, &mut sender, &mut consumer, 100_000);
    assert_eq!(done.len(), 1);
    assert!(calls >= 9, "{calls} calls for 9000 samples at 992 a call");
    assert_eq!(sender.dropped(), 0, "waiting for room is not dropping");
    assert_eq!(graph.stats().invalid, 0);
    let (left, _) = play(&mut graph, PcmId(2), 9000);
    assert!((0..9000).all(|n| left[n] == sample_from_i16(samples[n])));
}

#[test]
fn loads_finish_in_the_order_they_were_asked_for() {
    let (mut graph, mut sender, mut consumer) = graph(100_000, 4096);
    let mut loader = SoundLoader::new(RATE);
    loader.load(PcmId(5), wav(1, RATE, &pattern(3000)));
    loader.load(PcmId(6), TONES_FLAC.to_vec());
    loader.load(PcmId(7), wav(2, 44_100, &pattern(882)));
    assert_eq!(loader.pending(), 3);
    let (done, _) = run(&mut loader, &mut graph, &mut sender, &mut consumer, 4096);
    let buffers: Vec<PcmId> = done
        .iter()
        .map(|d| match d {
            LoadDone::Loaded { buffer, .. } | LoadDone::Failed { buffer, .. } => *buffer,
        })
        .collect();
    assert_eq!(buffers, [PcmId(5), PcmId(6), PcmId(7)]);
    assert!(graph.pcm_ready(PcmId(5)) && graph.pcm_ready(PcmId(6)) && graph.pcm_ready(PcmId(7)));
    // 441 frames at 44.1 kHz are 480 at 48 kHz.
    assert_eq!(
        done[2],
        LoadDone::Loaded {
            buffer: PcmId(7),
            frames: 480,
            channels: 2
        }
    );
}

#[test]
fn files_it_cannot_use_fail_in_words_and_the_next_still_loads() {
    let (mut graph, mut sender, mut consumer) = graph(20_000, 1024);
    let mut loader = SoundLoader::new(RATE);
    loader.load(PcmId(0), b"not a sound file at all".to_vec());
    loader.load(PcmId(1), wav(3, RATE, &pattern(300))); // three channels
    loader.load(PcmId(2), wav(1, RATE, &[])); // no frames
    let mut cut = TONES_FLAC.to_vec();
    cut.truncate(2000);
    loader.load(PcmId(3), cut);
    loader.load(PcmId(4), wav(1, RATE, &pattern(100)));
    let (done, _) = run(&mut loader, &mut graph, &mut sender, &mut consumer, 4096);
    assert_eq!(done.len(), 5);
    for (i, failed) in done[..4].iter().enumerate() {
        match failed {
            LoadDone::Failed { buffer, why } => {
                assert_eq!(*buffer, PcmId(i as u32));
                assert!(!why.is_empty());
            }
            other => panic!("load {i} should have failed: {other:?}"),
        }
    }
    let LoadDone::Failed { why, .. } = &done[1] else {
        unreachable!()
    };
    assert!(why.contains("3 channels"), "{why}");
    assert_eq!(
        done[4],
        LoadDone::Loaded {
            buffer: PcmId(4),
            frames: 100,
            channels: 1
        }
    );
    // The failed loads took nothing from the arena and sent nothing bad.
    assert_eq!(graph.pcm_arena_free(), 20_000 - 100);
    assert_eq!(graph.stats().invalid, 0);
}

#[test]
fn an_idle_loader_does_nothing() {
    let (_graph, mut sender, _consumer) = graph(1000, 64);
    let mut loader = SoundLoader::new(RATE);
    assert_eq!(loader.pending(), 0);
    assert!(loader.pump(&mut sender, 4096).is_empty());
    assert_eq!(sender.dropped(), 0);
}

/// The loader leaves the queue's last `Sender::command_room()` records free and sends the rest
/// over the next frames, as the music feeder does (`DECISIONS.md`, 2026-11-12, "Track G,
/// choices revisited in the M9, M3 and M13 demos", M3 loader headroom). So commands a game
/// sends after a big load in the same frame are not dropped.
#[test]
fn a_big_load_leaves_room_for_the_commands_after_it() {
    // 4096 records hold about 127,000 samples; the room left is 1024 records.
    let (mut graph, mut sender, mut consumer) = graph(200_000, 4096);
    assert_eq!(sender.command_room(), 1024);
    let samples = pattern(200_000);
    let mut loader = SoundLoader::new(RATE);
    loader.load(PcmId(4), wav(1, RATE, &samples));
    // The first call reads the file.
    assert!(loader.pump(&mut sender, usize::MAX).is_empty());
    graph.drain(&mut consumer);
    // The next may send it all, by its budget, but the queue can't take it in one frame.
    assert!(loader.pump(&mut sender, usize::MAX).is_empty());
    // Commands sent after it in the same frame fit.
    let master = graph.layout().root();
    for n in 0..16 {
        assert!(
            sender.send(
                Command::BusGain {
                    bus: master,
                    gain: Gain::UNITY
                },
                None
            ),
            "command {n} was dropped"
        );
    }
    assert_eq!(sender.dropped(), 0);
    graph.drain(&mut consumer);
    // And the rest of the load follows over the next frames, every sample of it.
    let (done, _) = run(
        &mut loader,
        &mut graph,
        &mut sender,
        &mut consumer,
        usize::MAX,
    );
    assert_eq!(
        done,
        [LoadDone::Loaded {
            buffer: PcmId(4),
            frames: 200_000,
            channels: 1
        }]
    );
    assert_eq!(sender.dropped(), 0);
    assert_eq!((graph.stats().invalid, graph.stats().dropped), (0, 0));
    let (left, _) = play(&mut graph, PcmId(4), 200_000);
    assert!((0..200_000).all(|n| left[n] == sample_from_i16(samples[n])));
}
