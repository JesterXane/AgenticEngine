//! The recording audio sink: the audio stand-in of CLAUDE.md rule 5 (track G, M3 step 1).

use engine_audio::{AudioConfig, BusDesc, Command, Gain, Source};
use engine_testkit::audio::{
    RecordingSink, first_at_or_above, hash_samples, max_step, peak, to_db,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;

fn sink() -> RecordingSink {
    let config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("sfx", "master"),
    ]);
    RecordingSink::new(&config, RATE).unwrap()
}

#[test]
fn the_sink_records_every_frame_it_renders() {
    let mut sink = sink();
    sink.render(1000);
    assert_eq!(sink.samples.len(), 2000);
    assert_eq!(sink.left().len(), 1000);
    assert_eq!(sink.right().len(), 1000);
    assert_eq!(sink.frames(), 1000);
}

#[test]
fn the_sink_logs_commands_with_the_frame_they_were_sent_at() {
    let mut sink = sink();
    let sfx = sink.layout().bus("sfx").unwrap();
    let voice = sink.play(Source::Sine { hz: 440.0 }, sfx, Gain::db(-6.0), Some(64));
    sink.render(300);
    sink.send(Command::Stop { voice }, None);
    assert_eq!(sink.log.len(), 2);
    assert_eq!(sink.log[0].frame, 0);
    assert_eq!(sink.log[0].at, Some(64));
    assert_eq!(sink.log[1].frame, 300);
    assert_eq!(sink.log[1].command, Command::Stop { voice });
    assert_eq!(
        sink.describe(),
        [
            "frame 0: play voice 1 sine 440.00 Hz on bus 1 at -6.00 dB pan 0.00 at frame 64",
            "frame 300: stop voice 1 now",
        ]
    );
}

#[test]
fn the_hash_is_stable_over_two_runs_and_changes_with_the_sound() {
    let run = |seed: u64| {
        let mut sink = sink();
        let sfx = sink.layout().bus("sfx").unwrap();
        sink.play(Source::Noise { seed }, sfx, Gain::UNITY, None);
        sink.render(4800);
        sink.hash()
    };
    assert_eq!(run(1), run(1));
    assert_ne!(run(1), run(2));
}

#[test]
fn numeric_checks_measure_peaks_steps_and_levels() {
    let samples = [0.0, 0.25, -0.75, 0.5];
    assert_eq!(peak(&samples), 0.75);
    assert_eq!(max_step(&samples), 1.25);
    assert_eq!(max_step(&[]), 0.0);
    assert_eq!(first_at_or_above(&samples, 0.5), Some(2));
    assert_eq!(first_at_or_above(&samples, 0.9), None);
    assert_eq!(to_db(1.0), 0.0);
    assert!((to_db(0.5) + 6.0206).abs() < 1e-3);
    assert_eq!(to_db(0.0), f32::NEG_INFINITY);
    // A NaN hashes as the canonical NaN, so its payload bits never change a golden.
    assert_eq!(
        hash_samples(&[f32::from_bits(0x7fc0_0001)]),
        hash_samples(&[f32::NAN])
    );
}
