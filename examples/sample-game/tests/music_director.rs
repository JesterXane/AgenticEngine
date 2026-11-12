//! The sample game's music director through the recording sink (3d step 10b): the play scene
//! starts calm, an enemy coming close turns it tense, and its leaving turns it calm again, with
//! the music never running dry.

use engine_audio::{Clock, Consumer, MusicId, Sender, command_queue};
use engine_testkit::audio::RecordingSink;
use sample_game::audio::{Music, MusicEvent, config};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;
/// A 60 Hz step.
const STEP: usize = 800;

struct Rig {
    sink: RecordingSink,
    sender: Sender,
    consumer: Consumer,
    music: Music,
}

impl Rig {
    fn new() -> Rig {
        let sink = RecordingSink::new(&config(), RATE).unwrap();
        let music = Music::new(sink.layout(), RATE, 1.0 / 60.0).expect("the score renders");
        let (producer, consumer) = command_queue(16_384);
        Rig {
            sink,
            sender: Sender::new(producer),
            consumer,
            music,
        }
    }

    fn clock(&self) -> Clock {
        let [a, b]: [MusicId; 2] = self.music.players();
        Clock {
            now: self.sink.frames() as u64,
            taken: [
                self.sink.graph().music_taken(a),
                self.sink.graph().music_taken(b),
            ],
        }
    }

    /// Runs `steps` steps with the nearest enemy at `distance`, `events` on the first.
    fn run(&mut self, steps: usize, events: &[MusicEvent], distance: f32) {
        for k in 0..steps {
            let clock = self.clock();
            let now = if k == 0 { events } else { &[] };
            self.music.step(&mut self.sender, now, distance, clock);
            self.sink.graph_mut().drain(&mut self.consumer);
            self.sink.render(STEP);
        }
    }
}

#[test]
fn the_music_follows_the_danger() {
    let mut rig = Rig::new();
    rig.run(120, &[MusicEvent::Start], 500.0);
    assert_eq!(rig.music.section(), Some("calm"));
    // An enemy close for two seconds: tense, from the next bar.
    rig.run(120, &[], 30.0);
    assert_eq!(rig.music.section(), Some("tense"));
    // Gone again for ten seconds: back to calm.
    rig.run(600, &[], 500.0);
    assert_eq!(rig.music.section(), Some("calm"));
    let stats = rig.sink.graph().stats();
    assert_eq!(stats.music_underruns, 0, "the music never ran dry");
    assert_eq!(stats.invalid, 0);
    assert!(
        rig.sink.left().iter().any(|&s| s != 0.0),
        "the score is heard"
    );
}

#[test]
fn a_lost_life_turns_it_tense_at_once() {
    let mut rig = Rig::new();
    rig.run(60, &[MusicEvent::Start], 500.0);
    rig.run(1, &[MusicEvent::Hit], 500.0);
    assert_eq!(rig.music.section(), Some("tense"));
}

#[test]
fn a_win_is_a_stinger_on_the_next_bar() {
    let mut rig = Rig::new();
    rig.run(60, &[MusicEvent::Start], 500.0);
    let clock = rig.clock();
    let hits = rig
        .music
        .step(&mut rig.sender, &[MusicEvent::Win], 500.0, clock);
    assert_eq!(hits.len(), 1);
    // Calm started a 0.1 s lead after frame 0; bars are 2.4 s: the next bar after now.
    let bar = (2.4 * RATE as f64) as u64;
    let lead = RATE as u64 / 10;
    assert_eq!((hits[0].at - lead) % bar, 0, "on a bar line");
    assert!(hits[0].at > clock.now);
}
