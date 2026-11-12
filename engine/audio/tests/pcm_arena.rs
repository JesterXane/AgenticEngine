//! PCM into a running graph: the arena reserved at start, chunked writes, ready and free
//! (part C step 2; `DECISIONS.md`, 2026-11-09, "Track G wave 2, M3 audio parts C and E":
//! "PCM reaches a running graph through an arena reserved at start, filled by chunked write
//! commands with ready and free ... Samples are i16 in an arena the game sizes").

use engine_audio::{
    AudioConfig, BusDesc, Command, Gain, PCM_CHUNK_SAMPLES, PcmId, Sender, Source, command_queue,
    sample_from_i16, sample_to_i16,
};
use engine_testkit::audio::{RecordingSink, max_step};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;
/// 5 ms at 48 kHz.
const RAMP: usize = 240;

/// A sink whose arena holds `samples` samples and `buffers` buffers.
fn sink_with(samples: usize, buffers: u32) -> RecordingSink {
    let mut config = AudioConfig::new(vec![BusDesc::root("master")]);
    config.pcm_arena_bytes = samples * 2;
    config.pcm_buffers = buffers;
    RecordingSink::new(&config, RATE).unwrap()
}

fn sink(samples: usize) -> RecordingSink {
    sink_with(samples, 16)
}

fn reserve(sink: &mut RecordingSink, buffer: u32, frames: u32, channels: u8) {
    sink.send(
        Command::PcmReserve {
            buffer: PcmId(buffer),
            frames,
            channels,
        },
        None,
    );
}

fn ready(sink: &mut RecordingSink, buffer: u32) {
    sink.send(
        Command::PcmReady {
            buffer: PcmId(buffer),
        },
        None,
    );
}

fn free(sink: &mut RecordingSink, buffer: u32) {
    sink.send(
        Command::PcmFree {
            buffer: PcmId(buffer),
        },
        None,
    );
}

/// Reserves, fills and readies a buffer in one go.
fn load(sink: &mut RecordingSink, buffer: u32, channels: u8, samples: &[i16]) {
    reserve(
        sink,
        buffer,
        (samples.len() / channels as usize) as u32,
        channels,
    );
    assert!(sink.graph_mut().pcm_write(PcmId(buffer), 0, samples));
    ready(sink, buffer);
}

/// A ramp of distinct values that fits i16.
fn pattern(len: usize) -> Vec<i16> {
    (0..len)
        .map(|i| (i as i32 * 37 % 20_011 - 10_000) as i16)
        .collect()
}

fn play(sink: &mut RecordingSink, buffer: u32, at: u64) -> engine_audio::VoiceId {
    let master = sink.layout().root();
    sink.play(
        Source::Pcm {
            buffer: PcmId(buffer),
        },
        master,
        Gain::UNITY,
        Some(at),
    )
}

#[test]
fn samples_convert_between_i16_and_f32() {
    assert_eq!(sample_from_i16(0), 0.0);
    assert_eq!(sample_from_i16(16_384), 0.5);
    assert_eq!(sample_from_i16(i16::MIN), -1.0);
    assert_eq!(sample_from_i16(i16::MAX), 32_767.0 / 32_768.0);
    assert_eq!(sample_to_i16(0.0), 0);
    assert_eq!(sample_to_i16(0.5), 16_384);
    assert_eq!(sample_to_i16(-1.0), i16::MIN);
    assert_eq!(sample_to_i16(1.0), i16::MAX, "full scale clamps");
    assert_eq!(sample_to_i16(7.0), i16::MAX);
    assert_eq!(sample_to_i16(-7.0), i16::MIN);
    assert_eq!(sample_to_i16(f32::NAN), 0);
    for v in [-32_768i16, -12_345, -1, 0, 1, 255, 32_767] {
        assert_eq!(sample_to_i16(sample_from_i16(v)), v, "round trip of {v}");
    }
}

#[test]
fn a_loaded_buffer_plays_its_samples() {
    let mut sink = sink(4096);
    let data = pattern(1000);
    load(&mut sink, 0, 1, &data);
    assert!(sink.graph().pcm_ready(PcmId(0)));
    let voice = play(&mut sink, 0, 0);
    sink.render(1024);
    let left = sink.left();
    for (i, &v) in data.iter().enumerate() {
        assert_eq!(left[i], sample_from_i16(v), "frame {i}");
    }
    assert_eq!(left[1000], 0.0);
    assert_eq!(sink.right()[..1000], left[..1000]);
    assert!(!sink.graph().is_playing(voice));
    assert_eq!(sink.graph().stats().invalid, 0);
}

#[test]
fn a_stereo_arena_buffer_plays_each_side() {
    let mut sink = sink(4096);
    let data: Vec<i16> = (0..500)
        .flat_map(|i| [i as i16 * 10, -(i as i16)])
        .collect();
    load(&mut sink, 3, 2, &data);
    play(&mut sink, 3, 0);
    sink.render(512);
    let (left, right) = (sink.left(), sink.right());
    for i in 0..500 {
        assert_eq!(left[i], sample_from_i16(i as i16 * 10));
        assert_eq!(right[i], sample_from_i16(-(i as i16)));
    }
    assert_eq!((left[500], right[500]), (0.0, 0.0));
}

#[test]
fn chunked_writes_give_the_same_samples_as_one_write() {
    let data = pattern(5000);

    let mut whole = sink(8192);
    load(&mut whole, 1, 1, &data);
    play(&mut whole, 1, 0);
    whole.render(5120);

    // The same buffer through the command queue, in uneven pieces.
    let mut chunked = sink(8192);
    let (producer, mut consumer) = command_queue(1024);
    let mut sender = Sender::new(producer);
    assert!(sender.pcm_reserve(PcmId(1), 5000, 1));
    let mut sent = 0;
    for piece in [1usize, 7, 32, 33, 100, 992, 993, 2000, 5000] {
        let end = (sent + piece).min(data.len());
        let took = sender.pcm_write(PcmId(1), sent as u32, &data[sent..end]);
        assert_eq!(took, end - sent, "the queue had room for {piece}");
        sent = end;
        chunked.graph_mut().drain(&mut consumer);
    }
    assert_eq!(sent, data.len());
    assert!(sender.pcm_ready(PcmId(1)));
    chunked.graph_mut().drain(&mut consumer);
    assert!(chunked.graph().pcm_ready(PcmId(1)));
    play(&mut chunked, 1, 0);
    chunked.render(5120);

    assert_eq!(chunked.samples, whole.samples);
    assert_eq!(chunked.graph().stats().invalid, 0);
    assert_eq!(sender.dropped(), 0);
    assert_eq!(whole.left()[4999], sample_from_i16(data[4999]));
}

#[test]
fn a_write_takes_only_what_the_queue_has_room_for() {
    let data = pattern(4000);
    let mut sink = sink(8192);
    // 16 records: one header and 15 records of 32 samples at most.
    let (producer, mut consumer) = command_queue(16);
    let mut sender = Sender::new(producer);
    assert!(sender.pcm_reserve(PcmId(0), 4000, 1));
    sink.graph_mut().drain(&mut consumer);
    let mut sent = 0;
    let mut rounds = 0;
    while sent < data.len() {
        let took = sender.pcm_write(PcmId(0), sent as u32, &data[sent..]);
        assert!(took > 0 && took <= 15 * 32, "took {took}");
        assert_eq!(
            sender.pcm_write(PcmId(0), (sent + took) as u32, &data[sent + took..]),
            0,
            "the queue is full until it is drained"
        );
        sent += took;
        sink.graph_mut().drain(&mut consumer);
        rounds += 1;
    }
    assert_eq!(rounds, 9, "4000 samples at 480 a round");
    assert!(sender.pcm_ready(PcmId(0)));
    sink.graph_mut().drain(&mut consumer);
    assert!(sink.graph().pcm_ready(PcmId(0)));
    assert_eq!(sender.dropped(), 0, "a write that waits is not a drop");
    play(&mut sink, 0, 0);
    sink.render(4096);
    let left = sink.left();
    assert!((0..4000).all(|i| left[i] == sample_from_i16(data[i])));
}

#[test]
fn one_write_command_carries_at_most_a_chunk() {
    assert_eq!(PCM_CHUNK_SAMPLES, 992);
    let data = pattern(3000);
    let (producer, _consumer) = command_queue(1024);
    let mut sender = Sender::new(producer);
    assert_eq!(sender.pcm_write(PcmId(0), 0, &data), 3000);
}

#[test]
fn a_play_before_ready_is_invalid() {
    let mut sink = sink(4096);
    reserve(&mut sink, 0, 100, 1);
    assert!(sink.graph_mut().pcm_write(PcmId(0), 0, &[8000; 100]));
    assert!(!sink.graph().pcm_ready(PcmId(0)));
    let voice = play(&mut sink, 0, 0);
    sink.render(256);
    assert_eq!(sink.graph().stats().invalid, 1);
    assert!(!sink.graph().is_playing(voice));
    assert!(sink.left().iter().all(|&s| s == 0.0));

    // Once ready, it plays.
    ready(&mut sink, 0);
    play(&mut sink, 0, 256);
    sink.render(256);
    assert_eq!(sink.left()[256], sample_from_i16(8000));
    assert_eq!(sink.graph().stats().invalid, 1);
}

#[test]
fn a_play_of_an_empty_or_unknown_buffer_is_invalid() {
    let mut sink = sink(4096);
    play(&mut sink, 5, 0);
    play(&mut sink, 5000, 0);
    sink.render(128);
    assert_eq!(sink.graph().stats().invalid, 2);
}

#[test]
fn a_full_arena_refuses_and_counts() {
    let mut sink = sink(1000);
    assert_eq!(sink.graph().pcm_arena_free(), 1000);
    reserve(&mut sink, 0, 600, 1);
    assert_eq!(sink.graph().pcm_arena_free(), 400);
    reserve(&mut sink, 1, 600, 1);
    assert_eq!(sink.graph().stats().pcm_refused, 1);
    assert_eq!(
        sink.graph().stats().invalid,
        0,
        "a refusal is not a bad command"
    );
    assert_eq!(sink.graph().pcm_arena_free(), 400);
    // The refused id is still free to use, and what fits is taken.
    reserve(&mut sink, 1, 200, 2);
    assert_eq!(sink.graph().stats().pcm_refused, 1);
    assert_eq!(sink.graph().pcm_arena_free(), 0);
    reserve(&mut sink, 2, 1, 1);
    assert_eq!(sink.graph().stats().pcm_refused, 2);
}

#[test]
fn with_no_arena_every_load_is_refused() {
    let config = AudioConfig::new(vec![BusDesc::root("master")]);
    assert_eq!(
        config.pcm_arena_bytes, 0,
        "no arena unless the game sizes one"
    );
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    reserve(&mut sink, 0, 10, 1);
    assert_eq!(sink.graph().stats().pcm_refused, 1);
}

#[test]
fn the_buffer_count_is_a_limit_too() {
    let mut sink = sink_with(1000, 2);
    reserve(&mut sink, 0, 10, 1);
    reserve(&mut sink, 1, 10, 1);
    assert_eq!(sink.graph().stats().invalid, 0);
    // There are two slots, so a third id does not exist.
    reserve(&mut sink, 2, 10, 1);
    assert_eq!(sink.graph().stats().invalid, 1);
    assert_eq!(sink.graph().stats().pcm_refused, 0);
}

#[test]
fn freed_space_is_reused() {
    let mut sink = sink(1000);
    load(&mut sink, 0, 1, &[100; 400]);
    load(&mut sink, 1, 1, &[200; 400]);
    assert_eq!(sink.graph().pcm_arena_free(), 200);

    // Freeing the first leaves two holes (400 at the start, 200 at the end): 500 fits neither.
    free(&mut sink, 0);
    assert_eq!(sink.graph().pcm_arena_free(), 600);
    reserve(&mut sink, 2, 500, 1);
    assert_eq!(sink.graph().stats().pcm_refused, 1);

    // The hole at the start is reused, and the second buffer is untouched.
    load(&mut sink, 2, 1, &[300; 400]);
    assert_eq!(sink.graph().pcm_arena_free(), 200);
    play(&mut sink, 1, 0);
    sink.render(128);
    assert_eq!(sink.left()[0], sample_from_i16(200));
    play(&mut sink, 2, 128);
    sink.render(128);
    assert_eq!(
        sink.left()[128],
        sample_from_i16(200) + sample_from_i16(300)
    );

    // Freeing neighbours joins their holes back into one.
    sink.render(512); // both voices have ended
    free(&mut sink, 1);
    free(&mut sink, 2);
    assert_eq!(sink.graph().pcm_arena_free(), 1000);
    reserve(&mut sink, 0, 1000, 1);
    assert_eq!(
        sink.graph().stats().pcm_refused,
        1,
        "the whole arena is one hole again"
    );
    assert_eq!(sink.graph().pcm_arena_free(), 0);
    assert_eq!(sink.graph().stats().invalid, 0);
}

#[test]
fn freeing_a_playing_buffer_ramps_its_voices_out_first() {
    let mut sink = sink(20_000);
    load(&mut sink, 0, 1, &[16_384; 10_000]);
    let voice = play(&mut sink, 0, 0);
    sink.render(1024);
    free(&mut sink, 0);
    assert!(!sink.graph().is_playing(voice), "it is ramping out");
    assert!(!sink.graph().pcm_ready(PcmId(0)));
    assert_eq!(
        sink.graph().pcm_arena_free(),
        10_000,
        "the space is held until the voice is silent"
    );
    // A new load can't take the id while it is being freed.
    reserve(&mut sink, 0, 10, 1);
    assert_eq!(sink.graph().stats().invalid, 1);

    sink.render(1024);
    let left = sink.left();
    assert_eq!(left[1023], 0.5);
    assert!(
        left[1024] < 0.5 && left[1024] > 0.49,
        "the ramp starts at the free"
    );
    assert_eq!(left[1024 + RAMP - 1], 0.0);
    assert!(max_step(&left) <= 0.5 / RAMP as f32 + 1e-6, "no click");
    assert_eq!(
        sink.graph().pcm_arena_free(),
        20_000,
        "then the space returns"
    );
    reserve(&mut sink, 0, 10, 1);
    assert_eq!(
        sink.graph().stats().invalid,
        1,
        "and the id can be used again"
    );
}

#[test]
fn writes_must_come_in_order_and_fit() {
    let mut sink = sink(4096);
    reserve(&mut sink, 0, 100, 1);
    let graph = sink.graph_mut();
    assert!(!graph.pcm_write(PcmId(0), 10, &[1; 10]), "a gap");
    assert!(graph.pcm_write(PcmId(0), 0, &[1; 60]));
    assert!(!graph.pcm_write(PcmId(0), 0, &[1; 10]), "written already");
    assert!(!graph.pcm_write(PcmId(0), 60, &[1; 41]), "past the end");
    assert!(!graph.pcm_write(PcmId(1), 0, &[1; 10]), "not reserved");
    assert_eq!(graph.stats().invalid, 4);

    // Ready needs every sample.
    ready(&mut sink, 0);
    assert!(!sink.graph().pcm_ready(PcmId(0)));
    assert_eq!(sink.graph().stats().invalid, 5);
    assert!(sink.graph_mut().pcm_write(PcmId(0), 60, &[1; 40]));
    ready(&mut sink, 0);
    assert!(sink.graph().pcm_ready(PcmId(0)));

    // A ready buffer takes no more writes.
    assert!(!sink.graph_mut().pcm_write(PcmId(0), 100, &[]));
    assert_eq!(sink.graph().stats().invalid, 6);
}

#[test]
fn bad_reserves_and_frees_are_invalid() {
    let mut sink = sink(4096);
    let startup = sink.graph_mut().add_pcm(vec![1.0; 10]);
    assert_eq!(startup, PcmId(0), "startup buffers take the lowest ids");
    reserve(&mut sink, 0, 10, 1); // a startup buffer's id
    reserve(&mut sink, 1, 0, 1); // no frames
    reserve(&mut sink, 1, 10, 3); // three channels
    reserve(&mut sink, 99, 10, 1); // past the buffer count
    assert_eq!(sink.graph().stats().invalid, 4);
    reserve(&mut sink, 1, 10, 1);
    reserve(&mut sink, 1, 10, 1); // in use
    assert_eq!(sink.graph().stats().invalid, 5);
    free(&mut sink, 0); // a startup buffer can't be freed
    free(&mut sink, 2); // empty
    free(&mut sink, 99);
    assert_eq!(sink.graph().stats().invalid, 8);
    free(&mut sink, 1); // a loading buffer can be given up
    assert_eq!(sink.graph().stats().invalid, 8);
    assert_eq!(sink.graph().pcm_arena_free(), 4096);
    assert_eq!(sink.graph().stats().pcm_refused, 0);
}

#[test]
fn a_write_command_sent_without_its_samples_is_invalid() {
    let mut sink = sink(4096);
    reserve(&mut sink, 0, 100, 1);
    sink.send(
        Command::PcmWrite {
            buffer: PcmId(0),
            offset: 0,
            count: 32,
        },
        None,
    );
    assert_eq!(sink.graph().stats().invalid, 1);
}

#[test]
fn a_rejected_chunk_in_the_queue_is_skipped_whole() {
    let mut sink = sink(4096);
    let (producer, mut consumer) = command_queue(256);
    let mut sender = Sender::new(producer);
    // No reserve: the chunk is refused, and the commands after it still arrive intact.
    assert_eq!(sender.pcm_write(PcmId(0), 0, &pattern(500)), 500);
    assert!(sender.pcm_reserve(PcmId(1), 4, 1));
    assert_eq!(
        sender.pcm_write(PcmId(1), 0, &[4096, 8192, 12_288, 16_384]),
        4
    );
    assert!(sender.pcm_ready(PcmId(1)));
    sink.graph_mut().drain(&mut consumer);
    assert_eq!(sink.graph().stats().invalid, 1);
    assert!(sink.graph().pcm_ready(PcmId(1)));
    play(&mut sink, 1, 0);
    sink.render(128);
    assert_eq!(sink.left()[..5], [0.125, 0.25, 0.375, 0.5, 0.0]);
}

#[test]
fn an_arena_buffer_plays_at_a_rate_and_pan_like_any_other() {
    let mut sink = sink(4096);
    load(&mut sink, 0, 1, &[16_384; 1000]);
    let master = sink.layout().root();
    let voice = sink.play_panned(
        Source::Pcm { buffer: PcmId(0) },
        master,
        Gain::UNITY,
        -1.0,
        Some(0),
    );
    sink.send(Command::VoiceRate { voice, rate: 2.0 }, Some(0));
    sink.render(1024);
    let (left, right) = (sink.left(), sink.right());
    assert_eq!(left[499], 0.5 * std::f32::consts::SQRT_2);
    assert_eq!(right[499], 0.0);
    assert_eq!(left[500], 0.0, "half as long at twice the rate");
}

#[test]
fn the_sink_describes_the_pcm_commands() {
    let mut sink = sink(4096);
    reserve(&mut sink, 2, 100, 2);
    ready(&mut sink, 2);
    free(&mut sink, 2);
    let lines = sink.describe();
    assert_eq!(
        lines[0],
        "frame 0: reserve pcm 2: 100 frames, 2 channels now"
    );
    assert_eq!(lines[1], "frame 0: pcm 2 ready now");
    assert_eq!(lines[2], "frame 0: free pcm 2 now");
}

/// GOLDEN: recorded natively on 2026-11-12; WebAssembly (in Node) gives the same hash.
/// A mono and a stereo arena buffer, loaded through the queue in
/// chunks, played at two rates and pans: any change to the arena's storage, the i16
/// conversion, the cubic or the pan laws changes it.
const PCM_ARENA_GOLDEN: u64 = 0xe0be764c1f583f71;

#[test]
fn pcm_arena_golden() {
    let mut sink = sink(16_384);
    let (producer, mut consumer) = command_queue(1024);
    let mut sender = Sender::new(producer);
    let mono = pattern(3000);
    let stereo: Vec<i16> = pattern(4000).iter().map(|&v| v / 2).collect();
    assert!(sender.pcm_reserve(PcmId(0), 3000, 1));
    assert_eq!(sender.pcm_write(PcmId(0), 0, &mono), 3000);
    assert!(sender.pcm_ready(PcmId(0)));
    assert!(sender.pcm_reserve(PcmId(1), 2000, 2));
    assert_eq!(sender.pcm_write(PcmId(1), 0, &stereo), 4000);
    assert!(sender.pcm_ready(PcmId(1)));
    sink.graph_mut().drain(&mut consumer);
    let master = sink.layout().root();
    let a = sink.play_panned(
        Source::Pcm { buffer: PcmId(0) },
        master,
        Gain::db(-6.0),
        -0.3,
        Some(0),
    );
    sink.send(
        Command::VoiceRate {
            voice: a,
            rate: 0.75,
        },
        Some(0),
    );
    let b = sink.play_panned(
        Source::Pcm { buffer: PcmId(1) },
        master,
        Gain::db(-3.0),
        0.6,
        Some(500),
    );
    sink.send(
        Command::VoiceRate {
            voice: b,
            rate: 1.31,
        },
        Some(900),
    );
    sink.render(4800);
    assert_eq!(
        sink.hash(),
        PCM_ARENA_GOLDEN,
        "pcm arena golden: {:#018x}",
        sink.hash()
    );
}
