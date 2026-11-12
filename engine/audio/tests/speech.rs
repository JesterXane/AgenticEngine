//! Speech from sampled syllables (3d part D, step 4; `DECISIONS.md`, "3d's remaining parts,
//! the design questions", Q5; checklist trait 28: "never repeats a syllable twice in a row").

use engine_audio::{
    AudioConfig, BusDesc, BusId, Command, Gain, PcmId, SPEAKER_VOICES, Speaker, Syllable, VoiceId,
};
use engine_testkit::audio::RecordingSink;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;
const MASTER: BusId = BusId(0);

fn set(n: u32) -> Vec<PcmId> {
    (0..n).map(PcmId).collect()
}

#[test]
fn an_empty_set_makes_no_speaker() {
    assert!(Speaker::new(vec![], MASTER).is_none());
}

#[test]
fn a_sample_is_never_picked_twice_in_a_row() {
    for n in 2..6 {
        let mut speaker = Speaker::new(set(n), MASTER).unwrap();
        let mut last = None;
        let mut counts = vec![0u32; n as usize];
        // Rolls that would often repeat a naive `roll % n`: the same roll again and again.
        for k in 0..3000u64 {
            let roll = if k % 3 == 0 {
                7
            } else {
                k.wrapping_mul(0x9e37_79b9_7f4a_7c15)
            };
            let picked = speaker.pick(roll);
            assert_ne!(Some(picked), last, "set of {n}, pick {k}");
            last = Some(picked);
            counts[picked.0 as usize] += 1;
        }
        assert!(
            counts.iter().all(|&c| c > 3000 / (4 * n)),
            "set of {n}: every sample is used, {counts:?}"
        );
    }
}

#[test]
fn a_set_of_one_repeats_because_it_must() {
    let mut speaker = Speaker::new(set(1), MASTER).unwrap();
    assert_eq!(speaker.pick(1), PcmId(0));
    assert_eq!(speaker.pick(2), PcmId(0));
}

#[test]
fn the_same_rolls_pick_the_same_samples() {
    let picks = || {
        let mut speaker = Speaker::new(set(4), MASTER).unwrap();
        (0..50u64)
            .map(|k| speaker.pick(k * 31 + 5))
            .collect::<Vec<_>>()
    };
    assert_eq!(picks(), picks());
}

fn sink() -> RecordingSink {
    let mut config = AudioConfig::new(vec![BusDesc::root("master")]);
    config.pcm_arena_bytes = 4 * 4096;
    RecordingSink::new(&config, RATE).unwrap()
}

/// Loads a mono buffer of `frames` frames at 0.5.
fn load(sink: &mut RecordingSink, buffer: PcmId, frames: u32) {
    sink.send(
        Command::PcmReserve {
            buffer,
            frames,
            channels: 1,
        },
        None,
    );
    assert!(
        sink.graph_mut()
            .pcm_write(buffer, 0, &vec![16_384i16; frames as usize])
    );
    sink.send(Command::PcmReady { buffer }, None);
}

/// Frames from `from` that sound before the output goes quiet.
fn sounding(sink: &RecordingSink, from: usize) -> usize {
    sink.left()[from..]
        .iter()
        .position(|&s| s == 0.0)
        .unwrap_or(sink.left().len() - from)
}

#[test]
fn a_syllable_plays_its_sample_at_its_rate() {
    let mut sink = sink();
    load(&mut sink, PcmId(0), 1000);
    let mut speaker = Speaker::new(vec![PcmId(0)], MASTER).unwrap();
    let mut send = |c: Command, at: Option<u64>| {
        sink.send(c, at);
        true
    };
    let normal = Syllable {
        sample: PcmId(0),
        rate: 1.0,
        gain: Gain::linear(1.0),
    };
    let fast = Syllable {
        rate: 2.0,
        ..normal
    };
    assert!(speaker.say(&mut send, VoiceId(1), normal, Some(0)));
    assert!(speaker.say(&mut send, VoiceId(2), fast, Some(4000)));
    sink.render(8000);
    assert_eq!(sink.graph().stats().invalid, 0);
    // A buffer of 1000 frames lasts 1000 at its own rate and 500 at twice it (give or take
    // the read position's last step).
    let at_one = sounding(&sink, 0);
    let at_two = sounding(&sink, 4000);
    assert!((998..=1002).contains(&at_one), "rate 1 sounds {at_one}");
    assert!((498..=502).contains(&at_two), "rate 2 sounds {at_two}");
    // The rate held from the first frame: no glide up from 1.
    assert!(sink.left()[4000] != 0.0);
}

#[test]
fn hushing_stops_every_voice_still_kept() {
    let mut sink = sink();
    load(&mut sink, PcmId(0), 48_000);
    let mut speaker = Speaker::new(vec![PcmId(0)], MASTER).unwrap();
    let syllable = Syllable {
        sample: PcmId(0),
        rate: 1.0,
        gain: Gain::linear(0.05),
    };
    let mut say_to = |c: Command, at: Option<u64>| {
        sink.send(c, at);
        true
    };
    for v in 1..=10u32 {
        speaker.say(&mut say_to, VoiceId(v), syllable, Some(0));
    }
    sink.render(1000);
    let ten = sink.left()[999];
    let mut stops = Vec::new();
    let mut hush_to = |c: Command, at: Option<u64>| {
        stops.push(c);
        sink.send(c, at);
        true
    };
    speaker.hush(&mut hush_to);
    let stopped: Vec<u32> = stops
        .iter()
        .filter_map(|c| match c {
            Command::Stop { voice } => Some(voice.0),
            _ => None,
        })
        .collect();
    // The speaker keeps the last eight; in a real line the two before them have ended.
    assert_eq!(stopped.len(), SPEAKER_VOICES);
    assert_eq!(stopped, (3..=10).collect::<Vec<_>>());
    sink.render(2000);
    let two = sink.left()[2999];
    assert!(
        (two - ten * 0.2).abs() < 1e-5,
        "once the hush has ramped, only voices 1 and 2 sound: {two} against {ten}"
    );
}
