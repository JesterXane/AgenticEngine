//! Test sources, play and stop, sample-frame times, the voice cap and stealing (step 2).

use engine_audio::{AudioConfig, BusDesc, Command, Gain, Source, VoiceId};
use engine_testkit::audio::{RecordingSink, max_step, peak};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;
/// Voices play centred, where both pan gains are exactly 1, so levels read exactly; hard pans
/// are tested in `pan.rs`.
const CENTRE: f32 = 0.0;
/// 5 ms at 48 kHz.
const RAMP: usize = 240;

fn sink_with_cap(cap: u32) -> RecordingSink {
    let mut config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("sfx", "master"),
    ]);
    config.voice_cap = cap;
    RecordingSink::new(&config, RATE).unwrap()
}

fn sink() -> RecordingSink {
    sink_with_cap(64)
}

/// A PCM buffer of `len` samples at 1.0: a constant level makes gains readable.
fn ones(sink: &mut RecordingSink, len: usize) -> Source {
    Source::Pcm {
        buffer: sink.graph_mut().add_pcm(vec![1.0; len]),
    }
}

#[test]
fn a_sound_starts_on_exactly_the_requested_frame() {
    for at in [0u64, 1, 127, 128, 300, 1000] {
        let mut sink = sink();
        let sfx = sink.layout().bus("sfx").unwrap();
        let source = ones(&mut sink, 10_000);
        sink.play_panned(source, sfx, Gain::UNITY, CENTRE, Some(at));
        sink.render(2000);
        let left = sink.left();
        let first = left.iter().position(|&s| s != 0.0);
        assert_eq!(first, Some(at as usize), "start at frame {at}");
        assert_eq!(left[at as usize], 1.0);
        assert_eq!(
            sink.right()[at as usize],
            1.0,
            "a centred source plays on both channels"
        );
    }
}

#[test]
fn several_times_inside_one_block_each_land_on_their_frame() {
    let mut sink = sink();
    let sfx = sink.layout().bus("sfx").unwrap();
    let a = ones(&mut sink, 10_000);
    let b = ones(&mut sink, 10_000);
    sink.play_panned(a, sfx, Gain::linear(0.25), CENTRE, Some(130));
    sink.play_panned(b, sfx, Gain::linear(0.5), CENTRE, Some(200));
    sink.render(256);
    let left = sink.left();
    assert_eq!(left[129], 0.0);
    assert_eq!(left[130], 0.25);
    assert_eq!(left[199], 0.25);
    assert_eq!(left[200], 0.75);
}

#[test]
fn an_untimed_command_starts_at_the_next_block() {
    let mut sink = sink();
    let sfx = sink.layout().bus("sfx").unwrap();
    sink.render(100); // renders block 0 (frames 0..128) and hands out 100 of them
    let source = ones(&mut sink, 10_000);
    sink.play_panned(source, sfx, Gain::UNITY, CENTRE, None);
    sink.render(300);
    let first = sink.left().iter().position(|&s| s != 0.0);
    assert_eq!(first, Some(128));
}

#[test]
fn a_time_already_past_starts_at_the_next_block() {
    let mut sink = sink();
    let sfx = sink.layout().bus("sfx").unwrap();
    sink.render(256);
    let source = ones(&mut sink, 10_000);
    sink.play_panned(source, sfx, Gain::UNITY, CENTRE, Some(10));
    sink.render(256);
    let first = sink.left().iter().position(|&s| s != 0.0);
    assert_eq!(first, Some(256));
}

#[test]
fn stop_ramps_out_over_the_ramp_time() {
    let mut sink = sink();
    let sfx = sink.layout().bus("sfx").unwrap();
    let source = ones(&mut sink, 10_000);
    let voice = sink.play_panned(source, sfx, Gain::UNITY, CENTRE, Some(0));
    sink.send(Command::Stop { voice }, Some(1000));
    sink.render(2000);
    let left = sink.left();
    assert_eq!(left[999], 1.0);
    assert!(
        left[1000] < 1.0 && left[1000] > 0.99,
        "the ramp starts at the stop"
    );
    assert_eq!(left[1000 + RAMP - 1], 0.0, "silent after {RAMP} frames");
    assert!(left[1000 + RAMP..].iter().all(|&s| s == 0.0));
    let bound = 1.0 / RAMP as f32 + 1e-6;
    assert!(max_step(&left) <= bound, "no click: {}", max_step(&left));
    assert!(!sink.graph().is_playing(voice));
}

#[test]
fn a_pcm_voice_ends_with_its_buffer() {
    let mut sink = sink();
    let sfx = sink.layout().bus("sfx").unwrap();
    let source = ones(&mut sink, 50);
    let voice = sink.play_panned(source, sfx, Gain::UNITY, CENTRE, Some(10));
    sink.render(256);
    let left = sink.left();
    assert_eq!(left[59], 1.0);
    assert_eq!(left[60], 0.0);
    assert!(!sink.graph().is_playing(voice));
    assert_eq!(sink.graph().voices(), 0);
}

#[test]
fn a_sine_has_the_requested_frequency_and_full_scale() {
    let mut sink = sink();
    let sfx = sink.layout().bus("sfx").unwrap();
    sink.play_panned(
        Source::Sine { hz: 480.0 },
        sfx,
        Gain::UNITY,
        CENTRE,
        Some(0),
    );
    sink.render(RATE as usize);
    let left = sink.left();
    assert_eq!(left[0], 0.0, "it starts at phase 0");
    let rising = left
        .windows(2)
        .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
        .count();
    assert!((479..=480).contains(&rising), "{rising} cycles in 1 s");
    let p = peak(&left);
    assert!(p > 0.999 && p <= 1.0, "peak {p}");
}

#[test]
fn seeded_noise_repeats_per_seed_and_stays_in_range() {
    let render = |seed: u64| {
        let mut sink = sink();
        let sfx = sink.layout().bus("sfx").unwrap();
        sink.play_panned(Source::Noise { seed }, sfx, Gain::UNITY, CENTRE, Some(0));
        sink.render(4800);
        sink.left()
    };
    let a = render(3);
    assert_eq!(a, render(3));
    assert_ne!(a, render(4));
    assert!(a.iter().all(|s| (-1.0..=1.0).contains(s)));
    assert!(peak(&a) > 0.9, "noise fills the range");
}

#[test]
fn the_cap_steals_the_quietest_voice() {
    let mut sink = sink_with_cap(2);
    let sfx = sink.layout().bus("sfx").unwrap();
    let loud = sink.play_panned(
        Source::Sine { hz: 100.0 },
        sfx,
        Gain::linear(0.5),
        CENTRE,
        Some(0),
    );
    let quiet = sink.play_panned(
        Source::Sine { hz: 200.0 },
        sfx,
        Gain::linear(0.2),
        CENTRE,
        Some(0),
    );
    let new = sink.play_panned(
        Source::Sine { hz: 300.0 },
        sfx,
        Gain::linear(0.1),
        CENTRE,
        Some(128),
    );
    sink.render(1024);
    let graph = sink.graph();
    assert!(graph.is_playing(loud));
    assert!(!graph.is_playing(quiet), "the quietest is stolen");
    assert!(graph.is_playing(new));
    assert_eq!(graph.voices(), 2);
    assert_eq!(graph.stats().stolen, 1);
}

#[test]
fn among_equally_quiet_voices_the_oldest_is_stolen() {
    let mut sink = sink_with_cap(2);
    let sfx = sink.layout().bus("sfx").unwrap();
    let old = sink.play_panned(
        Source::Sine { hz: 100.0 },
        sfx,
        Gain::linear(0.3),
        CENTRE,
        Some(0),
    );
    let young = sink.play_panned(
        Source::Sine { hz: 200.0 },
        sfx,
        Gain::linear(0.3),
        CENTRE,
        Some(10),
    );
    let new = sink.play_panned(
        Source::Sine { hz: 300.0 },
        sfx,
        Gain::linear(0.3),
        CENTRE,
        Some(128),
    );
    sink.render(1024);
    let graph = sink.graph();
    assert!(!graph.is_playing(old), "the oldest is stolen");
    assert!(graph.is_playing(young));
    assert!(graph.is_playing(new));
}

#[test]
fn a_stolen_voice_fades_out_instead_of_clicking() {
    let mut sink = sink_with_cap(1);
    let sfx = sink.layout().bus("sfx").unwrap();
    let a = ones(&mut sink, 10_000);
    let b = ones(&mut sink, 10_000);
    sink.play_panned(a, sfx, Gain::linear(0.5), CENTRE, Some(0));
    sink.play_panned(b, sfx, Gain::linear(0.5), CENTRE, Some(500));
    sink.render(1500);
    let left = sink.left();
    assert_eq!(left[499], 0.5);
    // The new voice starts at once, the stolen one ramps out beside it.
    assert!(left[500] > 0.99 && left[500] <= 1.0);
    assert_eq!(left[500 + RAMP], 0.5);
}

#[test]
fn the_cap_holds_however_many_sounds_are_played() {
    let mut sink = sink_with_cap(3);
    let sfx = sink.layout().bus("sfx").unwrap();
    for i in 0..20u64 {
        sink.play_panned(
            Source::Noise { seed: i },
            sfx,
            Gain::linear(0.1),
            CENTRE,
            Some(i * 7),
        );
    }
    sink.render(4096);
    assert_eq!(sink.graph().voices(), 3);
    assert_eq!(sink.graph().stats().stolen, 17);
}

#[test]
fn voice_gain_changes_ramp() {
    let mut sink = sink();
    let sfx = sink.layout().bus("sfx").unwrap();
    let source = ones(&mut sink, 10_000);
    let voice = sink.play_panned(source, sfx, Gain::UNITY, CENTRE, Some(0));
    sink.send(
        Command::VoiceGain {
            voice,
            gain: Gain::linear(0.5),
        },
        Some(256),
    );
    sink.render(1024);
    let left = sink.left();
    assert_eq!(left[255], 1.0);
    assert_eq!(left[256 + RAMP - 1], 0.5);
    assert!(max_step(&left) <= 0.5 / RAMP as f32 + 1e-6);
}

#[test]
fn commands_for_unknown_voices_are_ignored() {
    let mut sink = sink();
    sink.send(Command::Stop { voice: VoiceId(99) }, None);
    sink.render(256);
    assert!(sink.left().iter().all(|&s| s == 0.0));
}

/// GOLDEN: recorded natively on 2026-11-12; WebAssembly (in Node) gives the same hash.
/// Three sources on one bus with a timed stop and a steal: any
/// change to the sources, voices or timing changes it.
const VOICES_GOLDEN: u64 = 0x7903afd73f71fed2;

#[test]
fn voices_golden() {
    let mut sink = sink_with_cap(2);
    let sfx = sink.layout().bus("sfx").unwrap();
    let pcm = sink
        .graph_mut()
        .add_pcm((0..3000).map(|i| ((i % 100) as f32 / 50.0) - 1.0).collect());
    let sine = sink.play(Source::Sine { hz: 330.0 }, sfx, Gain::db(-6.0), Some(0));
    sink.play(Source::Noise { seed: 11 }, sfx, Gain::db(-18.0), Some(77));
    sink.play(Source::Pcm { buffer: pcm }, sfx, Gain::db(-3.0), Some(1500));
    sink.send(Command::Stop { voice: sine }, Some(4000));
    sink.render(9600);
    assert_eq!(
        sink.hash(),
        VOICES_GOLDEN,
        "voices golden: {:#018x}",
        sink.hash()
    );
}
