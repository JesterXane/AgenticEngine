//! Living Minds Phase 0 step 2: the developer-only `capture` feature records the entropy behind
//! every key and plays a recording back. Built only with `--features capture`.

use engine_minds::entropy::{Entropy, EntropySettings, FixedEntropy, NpcStream};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn every_second() -> EntropySettings {
    EntropySettings {
        reseed_seconds: 1.0,
        step_hz: 60,
    }
}

fn draw(entropy: &Entropy, stream: &mut NpcStream, count: usize) -> Vec<u32> {
    let mut rng = entropy.rng(stream);
    (0..count).map(|_| rng.next_u32()).collect()
}

/// A session: three keys, with timing noted before the second and third, drawing after each.
fn session(entropy: &mut Entropy, timings: [u64; 2]) -> Vec<u32> {
    let mut stream = entropy.new_stream();
    let mut drawn = draw(entropy, &mut stream, 6);
    for nanos in timings {
        entropy.note_timing(nanos);
        entropy.reseed().unwrap();
        drawn.extend(draw(entropy, &mut stream, 6));
    }
    drawn
}

#[test]
fn every_key_is_recorded_with_its_timing() {
    let mut entropy = Entropy::new(FixedEntropy::new(11), every_second()).unwrap();
    assert_eq!(entropy.recording().len(), 1, "the startup key");
    assert_eq!(entropy.recording()[0].timing, None);

    entropy.note_timing(16_611_204);
    entropy.reseed().unwrap();
    assert_eq!(entropy.recording().len(), 2);
    assert!(entropy.recording()[1].timing.is_some());
    assert_ne!(entropy.recording()[0].block, entropy.recording()[1].block);
}

#[test]
fn a_replay_gives_the_same_draws() {
    let mut live = Entropy::new(FixedEntropy::new(11), every_second()).unwrap();
    let drawn = session(&mut live, [16_611_204, 16_702_958]);

    let mut replay = Entropy::replay(live.recording().to_vec(), every_second()).unwrap();
    assert_eq!(session(&mut replay, [16_611_204, 16_702_958]), drawn);
}

/// Frame times never repeat, so a replay can't depend on the timing noted while it runs.
#[test]
fn a_replay_ignores_the_timing_noted_while_it_runs() {
    let mut live = Entropy::new(FixedEntropy::new(11), every_second()).unwrap();
    let drawn = session(&mut live, [16_611_204, 16_702_958]);

    let mut replay = Entropy::replay(live.recording().to_vec(), every_second()).unwrap();
    assert_eq!(session(&mut replay, [1, 2]), drawn);
}

#[test]
fn a_replay_records_the_recording_it_played() {
    let mut live = Entropy::new(FixedEntropy::new(11), every_second()).unwrap();
    session(&mut live, [16_611_204, 16_702_958]);

    let mut replay = Entropy::replay(live.recording().to_vec(), every_second()).unwrap();
    session(&mut replay, [1, 2]);
    assert_eq!(replay.recording(), live.recording());
}

#[test]
fn when_a_recording_ends_the_last_key_stays() {
    let live = Entropy::new(FixedEntropy::new(11), every_second()).unwrap();
    let mut replay = Entropy::replay(live.recording().to_vec(), every_second()).unwrap();
    let stream = replay.new_stream();
    let before = draw(&replay, &mut stream.clone(), 6);

    let error = replay.reseed().unwrap_err();
    assert!(error.to_string().contains("recording has ended"), "{error}");
    assert_eq!(replay.failed_reseeds(), 1);
    assert_eq!(draw(&replay, &mut stream.clone(), 6), before);
}

#[test]
fn an_empty_recording_can_not_start_a_replay() {
    assert!(Entropy::replay(Vec::new(), every_second()).is_err());
}
