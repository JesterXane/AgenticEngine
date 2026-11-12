//! Encoded commands and the fixed-size queue to the audio thread (step 6).

use engine_audio::{
    AudioConfig, BusDesc, BusId, COMMAND_BYTES, Command, CompressorDesc, CompressorParam,
    DecodeError, FadeCurve, Gain, Graph, MusicAction, MusicId, MusicTrack, MusicWhen, PatchId,
    PcmId, SendId, Sender, SnapshotDesc, SnapshotId, Source, VoiceId, command_queue, decode,
    encode,
};
use engine_core::ease::Ease;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn every_command() -> Vec<Command> {
    let mut commands = vec![
        Command::Play {
            voice: VoiceId(7),
            source: Source::Sine { hz: 440.5 },
            bus: BusId(2),
            gain: Gain::db(-6.0),
            pan: 0.25,
        },
        Command::Play {
            voice: VoiceId(u32::MAX),
            source: Source::Noise {
                seed: 0x0123_4567_89ab_cdef,
            },
            bus: BusId(0),
            gain: Gain::SILENT,
            pan: -1.0,
        },
        Command::Play {
            voice: VoiceId(11),
            source: Source::PcmLoop {
                buffer: PcmId(u32::MAX),
            },
            bus: BusId(2),
            gain: Gain::linear(0.5),
            pan: 0.75,
        },
        Command::Play {
            voice: VoiceId(0),
            source: Source::Pcm { buffer: PcmId(3) },
            bus: BusId(u16::MAX),
            gain: Gain::UNITY,
            pan: 1.0,
        },
        Command::Play {
            voice: VoiceId(3),
            source: Source::Patch {
                patch: PatchId(u16::MAX),
                seed: 0xfedc_ba98_7654_3210,
            },
            bus: BusId(1),
            gain: Gain::linear(0.75),
            pan: -0.125,
        },
        Command::VoicePan {
            voice: VoiceId(9),
            pan: -0.5,
        },
        Command::VoiceRate {
            voice: VoiceId(9),
            rate: 1.5,
        },
        Command::VoiceLowpass {
            voice: VoiceId(9),
            hz: 4321.5,
        },
        Command::Stop { voice: VoiceId(9) },
        Command::PcmReserve {
            buffer: PcmId(12),
            frames: 480_000,
            channels: 2,
        },
        Command::PcmWrite {
            buffer: PcmId(12),
            offset: 959_008,
            count: 992,
        },
        Command::PcmReady { buffer: PcmId(12) },
        Command::PcmFree {
            buffer: PcmId(u32::MAX),
        },
        Command::MusicTrack {
            player: MusicId(2),
            track: MusicTrack::looped(4_800, 960_000).grid(96.5, 3, 1_234),
        },
        Command::MusicTrack {
            player: MusicId(0),
            track: MusicTrack::unlooped().length(u32::MAX),
        },
        Command::MusicWrite {
            player: MusicId(u16::MAX),
            count: 992,
        },
        Command::MusicEnd { player: MusicId(7) },
        Command::Music {
            when: MusicWhen::Now,
            action: MusicAction::Play { player: MusicId(5) },
        },
        Command::Music {
            when: MusicWhen::Beat(MusicId(4)),
            action: MusicAction::Gain {
                player: MusicId(5),
                gain: Gain::linear(0.25),
                seconds: 2.5,
                curve: FadeCurve::Linear,
            },
        },
        Command::Music {
            when: MusicWhen::Bar(MusicId(u16::MAX)),
            action: MusicAction::StemGain {
                player: MusicId(1),
                stem: 31,
                gain: Gain::UNITY,
                seconds: 0.0,
                curve: FadeCurve::EqualPower,
            },
        },
        Command::Music {
            when: MusicWhen::End(MusicId(2)),
            action: MusicAction::Play { player: MusicId(3) },
        },
        Command::Music {
            when: MusicWhen::Now,
            action: MusicAction::Stop {
                player: MusicId(5),
                seconds: 1.5,
                curve: FadeCurve::EqualPower,
            },
        },
        Command::Music {
            when: MusicWhen::Now,
            action: MusicAction::Stop {
                player: MusicId(6),
                seconds: 0.0,
                curve: FadeCurve::Linear,
            },
        },
        Command::VoiceGain {
            voice: VoiceId(9),
            gain: Gain::linear(0.3),
        },
        Command::BusGain {
            bus: BusId(1),
            gain: Gain::linear(2.0),
        },
        Command::BusMute {
            bus: BusId(1),
            muted: true,
        },
        Command::BusMute {
            bus: BusId(1),
            muted: false,
        },
        Command::BusBalance {
            bus: BusId(3),
            balance: -0.25,
        },
        Command::SendGain {
            send: SendId(4),
            gain: Gain::db(-3.0),
        },
        Command::Compressor {
            bus: BusId(1),
            effect: 2,
            param: CompressorParam::Threshold,
            value: -18.5,
        },
        Command::Compressor {
            bus: BusId(1),
            effect: 0,
            param: CompressorParam::Ratio,
            value: 3.0,
        },
        Command::Compressor {
            bus: BusId(1),
            effect: 0,
            param: CompressorParam::Makeup,
            value: 1.5,
        },
    ];
    let mut curves: Vec<Ease> = Ease::FUNCTIONS.to_vec();
    curves.push(Ease::Bezier {
        x1: 0.25,
        y1: 0.1,
        x2: 0.25,
        y2: 1.0,
    });
    for (i, curve) in curves.into_iter().enumerate() {
        commands.push(Command::Snapshot {
            snapshot: SnapshotId(i as u16),
            seconds: 0.5 + i as f32,
            curve,
        });
    }
    commands
}

#[test]
fn every_command_round_trips_with_and_without_a_time() {
    for command in every_command() {
        for at in [None, Some(0), Some(48_000), Some(u64::MAX)] {
            let bytes = encode(&command, at);
            assert_eq!(bytes.len(), COMMAND_BYTES);
            assert_eq!(decode(&bytes), Ok((command, at)), "{command:?} at {at:?}");
        }
    }
}

#[test]
fn unknown_tags_fail_to_decode() {
    let mut bytes = encode(&Command::Stop { voice: VoiceId(1) }, None);
    bytes[0] = 200;
    assert_eq!(decode(&bytes), Err(DecodeError::UnknownCommand(200)));
    let mut source = encode(
        &Command::Play {
            voice: VoiceId(1),
            source: Source::Sine { hz: 1.0 },
            bus: BusId(0),
            gain: Gain::UNITY,
            pan: 0.0,
        },
        None,
    );
    source[16] = 9;
    assert_eq!(decode(&source), Err(DecodeError::UnknownSource(9)));
    let mut time = encode(&Command::Stop { voice: VoiceId(1) }, None);
    time[1] = 2;
    assert_eq!(decode(&time), Err(DecodeError::BadFlag(2)));
}

#[test]
fn the_queue_keeps_order_across_its_wrap() {
    let (mut producer, mut consumer) = command_queue(4);
    assert_eq!(producer.capacity(), 4);
    let mut next = 0u32;
    let mut expect = 0u32;
    for _ in 0..10 {
        for _ in 0..3 {
            assert!(producer.push(&encode(
                &Command::Stop {
                    voice: VoiceId(next)
                },
                None
            )));
            next += 1;
        }
        while let Some(bytes) = consumer.pop() {
            assert_eq!(
                decode(&bytes).unwrap().0,
                Command::Stop {
                    voice: VoiceId(expect)
                }
            );
            expect += 1;
        }
    }
    assert_eq!(expect, 30);
}

#[test]
fn a_full_queue_drops_new_commands_and_counts_them() {
    let (mut producer, mut consumer) = command_queue(3);
    assert_eq!(producer.capacity(), 4, "rounded up to a power of two");
    for i in 0..6 {
        producer.push(&encode(&Command::Stop { voice: VoiceId(i) }, None));
    }
    assert_eq!(producer.dropped(), 2);
    let kept: Vec<_> = std::iter::from_fn(|| consumer.pop())
        .map(|b| decode(&b).unwrap().0)
        .collect();
    assert_eq!(
        kept,
        (0..4)
            .map(|i| Command::Stop { voice: VoiceId(i) })
            .collect::<Vec<_>>(),
        "the oldest are kept"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn the_queue_carries_commands_between_threads_in_order() {
    let (mut producer, mut consumer) = command_queue(64);
    let sender = std::thread::spawn(move || {
        let mut sent = 0u32;
        while sent < 100_000 {
            if producer.push(&encode(
                &Command::Stop {
                    voice: VoiceId(sent),
                },
                None,
            )) {
                sent += 1;
            } else {
                std::thread::yield_now();
            }
        }
    });
    let mut expect = 0u32;
    while expect < 100_000 {
        match consumer.pop() {
            Some(bytes) => {
                assert_eq!(
                    decode(&bytes).unwrap().0,
                    Command::Stop {
                        voice: VoiceId(expect)
                    }
                );
                expect += 1;
            }
            None => std::thread::yield_now(),
        }
    }
    sender.join().unwrap();
}

#[test]
fn the_sender_numbers_voices_and_the_graph_plays_what_it_drains() {
    let config = AudioConfig::new(vec![BusDesc::root("master")]);
    let mut graph = Graph::new(&config, 48_000).unwrap();
    let master = graph.layout().root();
    let buffer = graph.add_pcm(vec![1.0; 1000]);
    let (producer, mut consumer) = command_queue(16);
    let mut sender = Sender::new(producer);
    let a = sender.play_panned(
        Source::Pcm { buffer },
        master,
        Gain::linear(0.5),
        0.0,
        Some(10),
    );
    let b = sender.play(Source::Sine { hz: 100.0 }, master, Gain::SILENT, None);
    assert_ne!(a, b);
    assert_eq!(sender.dropped(), 0);
    graph.drain(&mut consumer);
    let mut out = vec![0.0; 256];
    graph.render(&mut out);
    assert_eq!(out[2 * 9], 0.0);
    assert_eq!(out[2 * 10], 0.5);
    assert!(graph.is_playing(a) && graph.is_playing(b));
}

#[test]
fn the_graph_counts_commands_it_cannot_decode() {
    let config = AudioConfig::new(vec![BusDesc::root("master")]);
    let mut graph = Graph::new(&config, 48_000).unwrap();
    let (mut producer, mut consumer) = command_queue(4);
    let mut bytes = encode(&Command::Stop { voice: VoiceId(1) }, None);
    bytes[0] = 250;
    producer.push(&bytes);
    graph.drain(&mut consumer);
    assert_eq!(graph.stats().invalid, 1);
}

#[test]
fn a_compressor_value_changes_by_command() {
    let mut config = AudioConfig::new(vec![
        BusDesc::root("master").compressor(CompressorDesc::new(-20.0, 4.0, 0.0, 0.0, 0.0, 0.0)),
    ]);
    config.snapshots = vec![SnapshotDesc::new("unused")];
    let mut graph = Graph::new(&config, 48_000).unwrap();
    let master = graph.layout().root();
    let buffer = graph.add_pcm(vec![1.0; 48_000]);
    graph.send(
        Command::Play {
            voice: VoiceId(1),
            source: Source::Pcm { buffer },
            bus: master,
            gain: Gain::UNITY,
            pan: 0.0,
        },
        Some(0),
    );
    graph.send(
        Command::Compressor {
            bus: master,
            effect: 0,
            param: CompressorParam::Ratio,
            value: 1.0,
        },
        Some(1000),
    );
    let mut out = vec![0.0; 2 * 2000];
    graph.render(&mut out);
    // Instant attack and release: 15 dB of reduction, then none once the ratio is 1.
    assert!(
        (out[0] - Gain::db(-15.0).as_linear()).abs() < 1e-5,
        "{}",
        out[0]
    );
    assert!((out[2 * 1999] - 1.0).abs() < 1e-5, "{}", out[2 * 1999]);
}
