//! Speech from sampled syllables (3d part D, step 4; `DECISIONS.md`, "3d's remaining parts,
//! the design questions", Q5; checklist trait 28: "never repeats a syllable twice in a row").

use engine_audio::{
    AudioConfig, BusDesc, BusId, Command, Gain, Mood, PcmId, SPEAKER_VOICES, Speaker, Syllable,
    Tone, VoiceDesc, VoiceId,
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
    // Room for the hush test's one-second buffer (96 KB).
    config.pcm_arena_bytes = 256 * 1024;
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

// ---- Voices and moods (step 6; Q7) ----

/// Syllables 0..n of `line` from a fresh speaker of five samples.
fn line(voice: &VoiceDesc, id: u64, n: u32, tone: Tone, mood: Mood) -> Vec<Syllable> {
    let mut speaker = Speaker::new(set(5), MASTER).unwrap();
    speaker.begin_line();
    (0..n)
        .map(|i| voice.syllable(&mut speaker, id, i, tone, mood))
        .collect()
}

#[test]
fn a_line_always_sounds_the_same_whatever_came_before() {
    let voice = VoiceDesc::default();
    let mut speaker = Speaker::new(set(5), MASTER).unwrap();
    let mut say = |id: u64| {
        speaker.begin_line();
        (0..12)
            .map(|i| voice.syllable(&mut speaker, id, i, Tone::Level, Mood::CALM))
            .collect::<Vec<_>>()
    };
    let first = say(42);
    say(7);
    say(1000);
    assert_eq!(say(42), first);
    assert_ne!(say(43), first, "another line sounds different");
}

#[test]
fn a_line_never_repeats_a_sample_twice_in_a_row() {
    let voice = VoiceDesc::default();
    for id in 0..50u64 {
        let syllables = line(&voice, id, 40, Tone::Level, Mood::CALM);
        for pair in syllables.windows(2) {
            assert_ne!(pair[0].sample, pair[1].sample, "line {id}");
        }
    }
}

#[test]
fn intonation_moves_a_syllable_by_whole_semitones() {
    let voice = VoiceDesc::default();
    for id in 0..20u64 {
        let level = line(&voice, id, 6, Tone::Level, Mood::CALM);
        let fall = line(&voice, id, 6, Tone::Fall, Mood::CALM);
        let rise = line(&voice, id, 6, Tone::Rise, Mood::CALM);
        for i in 0..6 {
            let down = fall[i].rate / level[i].rate;
            let up = rise[i].rate / level[i].rate;
            assert!((down - semitones(-2.0)).abs() < 1e-5, "fall {down}");
            assert!((up - semitones(4.0)).abs() < 1e-5, "rise {up}");
            assert_eq!(
                fall[i].sample, level[i].sample,
                "tone doesn't change the pick"
            );
        }
    }
    assert_eq!(Tone::of(false, true), Tone::Level);
    assert_eq!(Tone::of(true, false), Tone::Fall);
    assert_eq!(Tone::of(true, true), Tone::Rise);
}

#[test]
fn pitch_stays_inside_the_voices_range() {
    let voice = VoiceDesc {
        emphasis: 0.0,
        ..VoiceDesc::default()
    };
    let lowest = semitones(-2.0) - 1e-5;
    let highest = semitones(2.0) + 1e-5;
    for id in 0..100u64 {
        for s in line(&voice, id, 10, Tone::Level, Mood::CALM) {
            assert!(s.rate >= lowest && s.rate <= highest, "rate {}", s.rate);
        }
    }
}

#[test]
fn emphasis_comes_about_as_often_as_its_chance() {
    let voice = VoiceDesc::default(); // 0.15
    let loud = Gain::linear(0.8 * 1.25);
    let emphasized = (0..400u64)
        .flat_map(|id| line(&voice, id, 10, Tone::Level, Mood::CALM))
        .filter(|s| s.gain == loud)
        .count();
    // 4000 syllables at 0.15: 600 expected; hashes aren't dice, but they are close.
    assert!((480..720).contains(&emphasized), "{emphasized} of 4000");
    let never = VoiceDesc {
        emphasis: 0.0,
        ..voice
    };
    let always = VoiceDesc {
        emphasis: 1.0,
        ..voice
    };
    assert!(
        line(&never, 1, 20, Tone::Level, Mood::CALM)
            .iter()
            .all(|s| s.gain != loud)
    );
    assert!(
        line(&always, 1, 20, Tone::Level, Mood::CALM)
            .iter()
            .all(|s| s.gain == loud)
    );
}

#[test]
fn moods_shift_pitch_and_level_as_described() {
    let voice = VoiceDesc {
        emphasis: 0.0,
        ..VoiceDesc::default()
    };
    let mean = |mood: Mood| {
        let all: Vec<Syllable> = (0..200u64)
            .flat_map(|id| line(&voice, id, 10, Tone::Level, mood))
            .collect();
        let rate = all.iter().map(|s| s.rate as f64).sum::<f64>() / all.len() as f64;
        (rate, all[0].gain.as_linear())
    };
    let (sad, sad_gain) = mean(Mood::SAD);
    let (calm, calm_gain) = mean(Mood::CALM);
    let (excited, excited_gain) = mean(Mood::EXCITED);
    assert!(sad < calm && calm < excited, "{sad} < {calm} < {excited}");
    assert!(sad_gain < calm_gain && calm_gain < excited_gain);
    assert_eq!(Mood::default(), Mood::CALM);
}

/// The rate ratio of `n` semitones.
fn semitones(n: f64) -> f32 {
    engine_core::math::exp2(n / 12.0) as f32
}
