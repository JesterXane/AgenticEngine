//! The sample game's sound (3d step 10a): its mixer builds, and every sound event plays its own
//! patch on the sfx bus, the same on every run.

use engine_audio::{Gain, Layout};
use engine_testkit::audio::{RecordingSink, hash_samples, peak};
use sample_game::Sound;
use sample_game::audio::{SOUNDS, Sfx, config};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;

fn sink() -> (RecordingSink, Sfx) {
    let sink = RecordingSink::new(&config(), RATE).expect("the mixer builds");
    let layout: &Layout = sink.layout();
    let sfx = Sfx::new(layout).expect("every patch and the sfx bus are there");
    (sink, sfx)
}

/// One sound event alone, rendered for 1.2 seconds.
fn render(sound: Sound, seed: u64) -> Vec<f32> {
    let (mut sink, sfx) = sink();
    sink.play(
        sfx.source(sound, seed),
        sfx.bus(),
        Gain::linear(1.0),
        Some(0),
    );
    sink.render(RATE as usize * 6 / 5);
    assert_eq!(sink.graph().stats().invalid, 0);
    sink.left().to_vec()
}

#[test]
fn every_sound_event_is_heard_and_ends() {
    for sound in SOUNDS {
        let left = render(sound, 7);
        let loudest = peak(&left);
        assert!(loudest > 0.01, "{sound:?} is heard ({loudest})");
        assert!(loudest <= 1.0, "{sound:?} doesn't clip ({loudest})");
        // Every patch is under a second long (the longest, "over", 0.92 s): silent after one.
        let tail = &left[RATE as usize..];
        assert!(tail.iter().all(|&s| s == 0.0), "{sound:?} ends");
    }
}

#[test]
fn the_sound_events_sound_different() {
    let hashes: Vec<u64> = SOUNDS
        .iter()
        .map(|&s| hash_samples(&render(s, 7)))
        .collect();
    for (i, a) in hashes.iter().enumerate() {
        for b in &hashes[i + 1..] {
            assert_ne!(a, b);
        }
    }
}

#[test]
fn a_sound_is_the_same_for_the_same_step() {
    assert_eq!(
        hash_samples(&render(Sound::Hit, 120)),
        hash_samples(&render(Sound::Hit, 120))
    );
}
