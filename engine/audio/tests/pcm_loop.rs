//! Looping recorded sounds: a PCM buffer started as a loop and stopped by the game
//! (`DECISIONS.md`, 2026-11-11, "Track G, M3 audio parts C and E as built, and the shipped
//! format": "a recorded sound can be started as a loop").

use engine_audio::{AudioConfig, BusDesc, Command, Gain, PcmId, Source, VoiceId};
use engine_testkit::audio::{RecordingSink, max_step};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;
/// 5 ms at 48 kHz.
const RAMP: usize = 240;
const TAU: f64 = std::f64::consts::TAU;
/// One cycle of the test sine: 480 frames, so 100 Hz at a rate of 1.
const CYCLE: usize = 480;

fn sink() -> RecordingSink {
    let mut config = AudioConfig::new(vec![BusDesc::root("master")]);
    config.pcm_arena_bytes = 2 * 4096;
    RecordingSink::new(&config, RATE).unwrap()
}

/// One whole cycle of a sine: its last frame leads into its first, so a loop of it is a
/// continuous sine.
fn sine_cycle() -> Vec<f32> {
    (0..CYCLE)
        .map(|n| libm::sin(TAU * n as f64 / CYCLE as f64) as f32)
        .collect()
}

fn play_loop(sink: &mut RecordingSink, buffer: PcmId, at: u64) -> VoiceId {
    let master = sink.layout().root();
    sink.play(Source::PcmLoop { buffer }, master, Gain::UNITY, Some(at))
}

fn rate(sink: &mut RecordingSink, voice: VoiceId, rate: f32, at: u64) {
    sink.send(Command::VoiceRate { voice, rate }, Some(at));
}

#[test]
fn a_looped_buffer_repeats_until_it_is_stopped() {
    let mut sink = sink();
    let buffer = sink.graph_mut().add_pcm(vec![0.1, 0.2, 0.3, 0.4, 0.5]);
    let voice = play_loop(&mut sink, buffer, 0);
    sink.render(4096);
    let left = sink.left();
    for (n, &s) in left.iter().enumerate() {
        assert_eq!(s, [0.1, 0.2, 0.3, 0.4, 0.5][n % 5], "frame {n}");
    }
    assert_eq!(sink.right(), left);
    assert!(sink.graph().is_playing(voice), "it never ends by itself");

    sink.send(Command::Stop { voice }, Some(5000));
    sink.render(2048);
    let left = sink.left();
    assert!(
        left[5000 + RAMP - 1..].iter().all(|&s| s == 0.0),
        "stopped over the ramp"
    );
    assert!(!sink.graph().is_playing(voice));
    assert_eq!(sink.graph().voices(), 0);
}

#[test]
fn the_same_buffer_plays_once_as_a_plain_source() {
    let mut sink = sink();
    let buffer = sink.graph_mut().add_pcm(vec![0.5; 100]);
    let master = sink.layout().root();
    let voice = sink.play(Source::Pcm { buffer }, master, Gain::UNITY, Some(0));
    sink.render(256);
    assert_eq!(sink.left()[99], 0.5);
    assert_eq!(sink.left()[100], 0.0);
    assert!(!sink.graph().is_playing(voice));
}

#[test]
fn the_seam_is_sample_exact_at_a_rate_of_one() {
    let mut sink = sink();
    let cycle = sine_cycle();
    let buffer = sink.graph_mut().add_pcm(cycle.clone());
    play_loop(&mut sink, buffer, 0);
    sink.render(10 * CYCLE + 128);
    let left = sink.left();
    for (n, &s) in left.iter().enumerate() {
        assert_eq!(s, cycle[n % CYCLE], "frame {n}");
    }
    // The last frame is followed by the first with nothing between: the largest step is the
    // sine's own.
    let own = (TAU / CYCLE as f64) as f32;
    assert!(max_step(&left) <= own, "{} vs {own}", max_step(&left));
}

#[test]
fn a_stereo_loop_wraps_both_sides_together() {
    let mut sink = sink();
    let frames = 300usize;
    let samples: Vec<f32> = (0..frames)
        .flat_map(|n| [n as f32 / 1000.0, -(n as f32) / 2000.0])
        .collect();
    let buffer = sink.graph_mut().add_pcm_stereo(samples);
    play_loop(&mut sink, buffer, 0);
    sink.render(2048);
    let (left, right) = (sink.left(), sink.right());
    for n in 0..2048 {
        let at = (n % frames) as f32;
        assert_eq!(
            (left[n], right[n]),
            (at / 1000.0, -at / 2000.0),
            "frame {n}"
        );
    }
}

#[test]
fn a_loop_at_another_rate_reads_across_the_seam() {
    // Between its samples a buffer is read with a cubic through the two samples on each
    // side. In a loop those neighbours wrap round the seam, so a sine cycle looped at any
    // rate is still a sine, with no dip or step where the buffer ends.
    for speed in [0.5f32, 0.8, 1.25, 1.7, 3.3] {
        let mut sink = sink();
        let buffer = sink.graph_mut().add_pcm(sine_cycle());
        let voice = play_loop(&mut sink, buffer, 0);
        rate(&mut sink, voice, speed, 0);
        sink.render(9600);
        let left = sink.left();
        let step = speed as f64;
        for (n, &got) in left.iter().enumerate() {
            let ideal = libm::sin(TAU * n as f64 * step / CYCLE as f64) as f32;
            assert!(
                (got - ideal).abs() < 1e-4,
                "rate {speed}, frame {n}: {got} vs {ideal}"
            );
        }
        let own = (TAU * step / CYCLE as f64) as f32;
        assert!(
            max_step(&left) <= own * 1.01,
            "rate {speed}: no step at a seam"
        );
    }
}

#[test]
fn a_whole_number_rate_reads_exact_samples_round_the_loop() {
    let mut sink = sink();
    let cycle = sine_cycle();
    let buffer = sink.graph_mut().add_pcm(cycle.clone());
    let voice = play_loop(&mut sink, buffer, 0);
    rate(&mut sink, voice, 7.0, 0);
    sink.render(2048);
    for (n, &s) in sink.left().iter().enumerate() {
        assert_eq!(s, cycle[n * 7 % CYCLE], "frame {n}");
    }
}

#[test]
fn a_seam_that_jumps_in_the_samples_jumps_in_the_loop() {
    // A ramp from 0 up to just under 1 has a drop from its last sample to its first. The
    // loop plays that drop as it stands: nothing is smoothed or crossfaded.
    let mut sink = sink();
    let ramp: Vec<f32> = (0..100).map(|n| n as f32 / 100.0).collect();
    let buffer = sink.graph_mut().add_pcm(ramp);
    play_loop(&mut sink, buffer, 0);
    sink.render(512);
    let left = sink.left();
    assert_eq!(left[99], 0.99);
    assert_eq!(left[100], 0.0);
    assert_eq!(left[199], 0.99);
    assert_eq!(left[200], 0.0);
}

#[test]
fn a_rate_change_on_a_loop_ramps_and_keeps_its_place() {
    let mut sink = sink();
    let buffer = sink.graph_mut().add_pcm(sine_cycle());
    let voice = play_loop(&mut sink, buffer, 0);
    rate(&mut sink, voice, 2.0, 4800);
    sink.render(9600);
    let left = sink.left();
    let crossings = |s: &[f32]| s.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
    assert!(
        (9..=10).contains(&crossings(&left[..4800])),
        "100 Hz for 0.1 s"
    );
    let after = crossings(&left[4800 + RAMP..]);
    assert!(
        (18..=20).contains(&after),
        "{after} cycles: 200 Hz after the glide"
    );
    // The glide itself has no step larger than the faster sine's.
    assert!(max_step(&left) <= (TAU * 2.0 / CYCLE as f64) as f32 * 1.01);
}

#[test]
fn a_one_frame_loop_is_a_steady_level() {
    let mut sink = sink();
    let buffer = sink.graph_mut().add_pcm(vec![0.25]);
    let voice = play_loop(&mut sink, buffer, 0);
    rate(&mut sink, voice, 0.37, 0);
    sink.render(1024);
    assert!(sink.left().iter().all(|&s| s == 0.25));
    assert!(sink.graph().is_playing(voice));
}

#[test]
fn an_empty_loop_ends_at_once() {
    let mut sink = sink();
    let buffer = sink.graph_mut().add_pcm(Vec::new());
    let voice = play_loop(&mut sink, buffer, 0);
    sink.render(256);
    assert!(!sink.graph().is_playing(voice));
    assert_eq!(sink.graph().voices(), 0);
    assert!(sink.left().iter().all(|&s| s == 0.0));
}

#[test]
fn a_rate_faster_than_the_whole_buffer_still_wraps() {
    let mut sink = sink();
    let buffer = sink.graph_mut().add_pcm(sine_cycle());
    let voice = play_loop(&mut sink, buffer, 0);
    // 1000.5 frames a frame: more than two whole passes each step.
    rate(&mut sink, voice, 1000.5, 0);
    sink.render(1024);
    let left = sink.left();
    assert!(left.iter().all(|s| s.is_finite() && s.abs() <= 1.01));
    // Frame n reads position 1000.5 n, wrapped: 40.5 n mod 480.
    for n in [1usize, 2, 10, 100, 1000] {
        let at = (40.5 * n as f64) % CYCLE as f64;
        let ideal = libm::sin(TAU * at / CYCLE as f64) as f32;
        assert!((left[n] - ideal).abs() < 1e-4, "frame {n}");
    }
    assert!(sink.graph().is_playing(voice));
}

#[test]
fn an_arena_buffer_loops_and_freeing_it_ramps_the_loop_out() {
    let mut sink = sink();
    let buffer = PcmId(0);
    sink.send(
        Command::PcmReserve {
            buffer,
            frames: 4,
            channels: 1,
        },
        None,
    );
    assert!(sink.graph_mut().pcm_write(buffer, 0, &[16_384; 4]));
    sink.send(Command::PcmReady { buffer }, None);
    let voice = play_loop(&mut sink, buffer, 0);
    sink.render(1024);
    assert!(sink.left().iter().all(|&s| s == 0.5));
    assert!(sink.graph().is_playing(voice));

    sink.send(Command::PcmFree { buffer }, None);
    assert_eq!(
        sink.graph().pcm_arena_free(),
        4096 - 4,
        "held while it fades"
    );
    sink.render(1024);
    let left = sink.left();
    assert_eq!(left[1024 + RAMP - 1], 0.0);
    assert!(max_step(&left) <= 0.5 / RAMP as f32 + 1e-6, "no click");
    assert!(!sink.graph().is_playing(voice));
    assert_eq!(
        sink.graph().pcm_arena_free(),
        4096,
        "then the space returns"
    );
}

#[test]
fn a_loop_of_a_buffer_that_is_not_ready_is_invalid() {
    let mut sink = sink();
    play_loop(&mut sink, PcmId(7), 0);
    play_loop(&mut sink, PcmId(70_000), 0);
    sink.render(128);
    assert_eq!(sink.graph().stats().invalid, 2);
    assert_eq!(sink.graph().voices(), 0);
}

#[test]
fn a_looping_voice_is_stolen_like_any_other() {
    let mut config = AudioConfig::new(vec![BusDesc::root("master")]);
    config.voice_cap = 1;
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let buffer = sink.graph_mut().add_pcm(vec![0.5; 64]);
    let looping = play_loop(&mut sink, buffer, 0);
    let master = sink.layout().root();
    let next = sink.play(Source::Sine { hz: 440.0 }, master, Gain::UNITY, Some(1000));
    sink.render(2048);
    assert!(!sink.graph().is_playing(looping));
    assert!(sink.graph().is_playing(next));
    assert_eq!(sink.graph().stats().stolen, 1);
}

#[test]
fn the_sink_describes_a_looped_source() {
    let mut sink = sink();
    let master = sink.layout().root();
    sink.play(
        Source::PcmLoop { buffer: PcmId(3) },
        master,
        Gain::UNITY,
        None,
    );
    assert_eq!(
        sink.describe()[0],
        "frame 0: play voice 1 pcm 3 looped on bus 0 at 0.00 dB pan 0.00 now"
    );
}
