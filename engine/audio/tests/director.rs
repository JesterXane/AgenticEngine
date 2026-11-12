//! The music director (3d part B, step 2; `DECISIONS.md`, "3d's remaining parts, the design
//! questions", Q2 and Q3; checklist trait 27: "a stem fade follows a 2D position curve").

use engine_audio::{
    AudioConfig, BusDesc, Clock, Command, Condition, Conductor, Consumer, Director, DirectorError,
    Fade, Hit, Input, MusicAction, MusicDesc, MusicFeeder, MusicId, MusicSource, MusicWhen,
    Quantize, Score, Section, SectionId, Sender, StemCurve, Transition, command_queue,
};
use engine_testkit::audio::RecordingSink;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;
const A: MusicId = MusicId(0);
const B: MusicId = MusicId(1);
const BAR: u64 = 96_000;
const LEAD: u64 = 4_800;
/// A 60 Hz step at 48 kHz.
const STEP: u64 = 800;
const STEP_SECONDS: f32 = 1.0 / 60.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Event {
    Begin,
    Spotted,
    Won,
    Hush,
}

/// Calm, tense and win, a bar each, cutting on the bar both ways.
fn score() -> Score {
    Score::new(
        vec![
            Section::new("calm", 0, BAR as u32),
            Section::new("tense", BAR as u32, 2 * BAR as u32),
            Section::new("win", 2 * BAR as u32, 3 * BAR as u32),
        ],
        120.0,
        4,
        0,
    )
    .rest(Transition::new(Quantize::Bar, Fade::Cut))
}

const CALM: SectionId = SectionId(0);
const TENSE: SectionId = SectionId(1);
const WIN: SectionId = SectionId(2);

fn director() -> Director<Event> {
    let conductor = Conductor::new(score(), [A, B], RATE).unwrap();
    let mut d = Director::new(conductor, [A, B], STEP_SECONDS).unwrap();
    d.on(Event::Begin, "calm").unwrap();
    d.on(Event::Spotted, "tense").unwrap();
    d.on(Event::Won, "win").unwrap();
    d.on(Event::Hush, "calm").unwrap();
    d
}

/// A clock far enough on that any change before it has sounded.
fn later(n: u64) -> Clock {
    Clock {
        now: n * 10 * BAR,
        taken: [0, 0],
    }
}

fn asked(
    d: &mut Director<Event>,
    events: &[Event],
    values: &[(&str, f32)],
    n: u64,
) -> Option<SectionId> {
    d.step(events, values, [0.0, 0.0], later(n))
        .plan
        .map(|p| p.to)
}

// ---- Events and state ----

#[test]
fn an_event_asks_for_its_section_and_the_last_event_wins() {
    let mut d = director();
    assert_eq!(asked(&mut d, &[], &[], 0), None, "nothing asked");
    assert_eq!(asked(&mut d, &[Event::Begin], &[], 1), Some(CALM));
    assert_eq!(
        asked(&mut d, &[Event::Spotted, Event::Won], &[], 2),
        Some(WIN)
    );
    assert_eq!(
        asked(&mut d, &[Event::Won], &[], 3),
        None,
        "the section already playing"
    );
}

#[test]
fn a_state_rule_fires_on_its_edge_so_a_held_state_doesnt_undo_an_event() {
    let mut d = director();
    d.when("threat", Condition::Above(0.5), "tense").unwrap();
    d.when("threat", Condition::Below(0.2), "calm").unwrap();
    assert_eq!(asked(&mut d, &[], &[("threat", 0.0)], 0), Some(CALM));
    assert_eq!(asked(&mut d, &[], &[("threat", 0.7)], 1), Some(TENSE));
    assert_eq!(asked(&mut d, &[], &[("threat", 0.8)], 2), None, "held");
    // An event moves to calm while the threat stays high: the state doesn't undo it.
    assert_eq!(
        asked(&mut d, &[Event::Hush], &[("threat", 0.9)], 3),
        Some(CALM)
    );
    assert_eq!(asked(&mut d, &[], &[("threat", 0.9)], 4), None);
    // It falls through the middle and rises again: a new edge.
    assert_eq!(asked(&mut d, &[], &[("threat", 0.3)], 5), None);
    assert_eq!(asked(&mut d, &[], &[("threat", 0.6)], 6), Some(TENSE));
    // A value missing from a step doesn't hold.
    assert_eq!(asked(&mut d, &[], &[], 7), None);
    assert_eq!(
        asked(&mut d, &[], &[("threat", 0.6)], 8),
        None,
        "tense already"
    );
}

#[test]
fn events_win_over_state_rules_in_the_same_step() {
    let mut d = director();
    d.when("threat", Condition::Above(0.5), "tense").unwrap();
    assert_eq!(
        asked(&mut d, &[Event::Won], &[("threat", 0.9)], 0),
        Some(WIN)
    );
}

#[test]
fn rules_name_sections_the_score_has() {
    let mut d = director();
    assert_eq!(
        d.on(Event::Begin, "boss"),
        Err(DirectorError::UnknownSection("boss".into()))
    );
    assert_eq!(
        d.when("threat", Condition::Above(0.5), "boss"),
        Err(DirectorError::UnknownSection("boss".into()))
    );
    let decreasing = StemCurve::new(0, Input::X, vec![(10.0, 1.0), (0.0, 0.0)]);
    assert_eq!(d.curve(decreasing), Err(DirectorError::BadCurve));
    let negative = StemCurve::new(0, Input::X, vec![(0.0, -1.0)]);
    assert_eq!(d.curve(negative), Err(DirectorError::BadCurve));
    let conductor = Conductor::new(score(), [A, B], RATE).unwrap();
    assert!(matches!(
        Director::<Event>::new(conductor, [A, B], 0.0),
        Err(DirectorError::BadStep)
    ));
}

// ---- Stem curves ----

#[test]
fn a_stem_curve_is_piecewise_linear_and_holds_past_its_ends() {
    let near = StemCurve::new(
        1,
        Input::Distance([10.0, 0.0]),
        vec![(0.0, 1.0), (100.0, 0.0)],
    );
    assert_eq!(near.gain([10.0, 0.0]), 1.0);
    assert_eq!(near.gain([10.0, 50.0]), 0.5);
    assert_eq!(near.gain([10.0, 400.0]), 0.0);
    let across = StemCurve::new(0, Input::X, vec![(0.0, 0.0), (10.0, 1.0), (20.0, 0.5)]);
    assert_eq!(across.gain([-5.0, 99.0]), 0.0);
    assert_eq!(across.gain([5.0, 0.0]), 0.5);
    assert_eq!(across.gain([15.0, 0.0]), 0.75);
    assert_eq!(across.gain([25.0, 0.0]), 0.5);
    assert_eq!(StemCurve::new(0, Input::Y, vec![]).gain([1.0, 2.0]), 1.0);
}

#[test]
fn a_curve_sends_its_gain_to_both_players_only_when_it_changes() {
    let mut d = director();
    d.curve(StemCurve::new(1, Input::X, vec![(0.0, 0.0), (100.0, 1.0)]))
        .unwrap();
    let stem_gains = |cue: &engine_audio::Cue| -> Vec<(MusicId, f32)> {
        cue.commands
            .iter()
            .filter_map(|(c, _)| match c {
                Command::Music {
                    when: MusicWhen::Now,
                    action:
                        MusicAction::StemGain {
                            player,
                            stem: 1,
                            gain,
                            seconds,
                            ..
                        },
                } => {
                    assert_eq!(*seconds, STEP_SECONDS, "a ramp of one step");
                    Some((*player, gain.as_linear()))
                }
                _ => None,
            })
            .collect()
    };
    let first = d.step(&[], &[], [50.0, 0.0], later(0));
    assert_eq!(stem_gains(&first), vec![(A, 0.5), (B, 0.5)]);
    let same = d.step(&[], &[], [50.0, 7.0], later(1));
    assert!(stem_gains(&same).is_empty(), "y doesn't move an x curve");
    let moved = d.step(&[], &[], [75.0, 0.0], later(2));
    assert_eq!(stem_gains(&moved), vec![(A, 0.75), (B, 0.75)]);
}

// ---- Stingers ----

#[test]
fn a_stinger_is_timed_on_the_sounding_sections_next_bar() {
    let mut d = director();
    d.stinger(Event::Won, Quantize::Bar, 7);
    let start = Clock {
        now: 0,
        taken: [0, 0],
    };
    assert!(d.step(&[Event::Begin], &[], [0.0; 2], start).plan.is_some());
    // Calm starts at the lead. At 30,000 it has played 25,200; with the lead its playhead is
    // at 30,000, and its next bar is the seam at 96,000: device frame 100,800.
    let at = Clock {
        now: 30_000,
        taken: [25_200, 0],
    };
    let cue = d.step(&[Event::Won], &[], [0.0; 2], at);
    assert_eq!(
        cue.hits,
        vec![Hit {
            sound: 7,
            at: LEAD + BAR
        }]
    );
    // Won also asked for the win section, on the same bar.
    let plan = cue.plan.unwrap();
    assert_eq!(plan.to, WIN);
}

#[test]
fn a_stinger_fires_only_for_its_event_and_can_land_on_a_section_just_asked_for() {
    let mut d = director();
    d.stinger(Event::Hush, Quantize::Beat, 3);
    let cue = d.step(&[Event::Spotted], &[], [0.0; 2], later(0));
    assert!(cue.hits.is_empty());
    let mut quiet = director();
    quiet.stinger(Event::Hush, Quantize::Beat, 3);
    // Hush asks for calm in the same step; the stinger lands on calm's grid.
    assert_eq!(
        quiet
            .step(&[Event::Hush], &[], [0.0; 2], later(0))
            .hits
            .len(),
        1
    );
}

// ---- Through the sink (trait 27) ----

/// A one-section piece of two stems: stem 0 silent, stem 1 at 0.5.
struct TwoStems {
    at: u64,
}

impl MusicSource for TwoStems {
    fn read(&mut self, out: &mut [i16]) -> usize {
        let frames = out.len() / 4;
        for frame in out.as_chunks_mut::<4>().0.iter_mut() {
            *frame = [0, 0, 16_384, 16_384];
        }
        self.at += frames as u64;
        frames
    }

    fn seek(&mut self, frame: u64) {
        self.at = frame;
    }
}

#[test]
fn a_stem_follows_the_listeners_distance_through_the_sink() {
    let mut config = AudioConfig::new(vec![BusDesc::root("master")]);
    config.music = vec![
        MusicDesc::new("a", "master").stems(2).ring_seconds(4.0),
        MusicDesc::new("b", "master").stems(2).ring_seconds(4.0),
    ];
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let ring = sink.layout().music_ring_frames(A, RATE);
    let (producer, mut consumer): (_, Consumer) = command_queue(8192);
    let mut sender = Sender::new(producer);
    let mut feeders = [MusicFeeder::new(A, 2, ring), MusicFeeder::new(B, 2, ring)];
    let mut sources = [TwoStems { at: 0 }, TwoStems { at: 0 }];
    let one = Score::new(vec![Section::new("only", 0, BAR as u32)], 120.0, 4, 0);
    let conductor = Conductor::new(one, [A, B], RATE).unwrap();
    let mut d = Director::new(conductor, [A, B], STEP_SECONDS).unwrap();
    d.on(Event::Begin, "only").unwrap();
    // Full at the point, silent 100 away.
    d.curve(StemCurve::new(
        1,
        Input::Distance([0.0, 0.0]),
        vec![(0.0, 1.0), (100.0, 0.0)],
    ))
    .unwrap();

    // The listener stands at 0 for 10 steps, at 50 for 10, then at 100 for 10.
    let listener = |k: u64| [[0.0, 0.0], [30.0, 40.0], [100.0, 0.0]][(k / 10) as usize];
    for k in 0..30u64 {
        let clock = Clock {
            now: sink.frames() as u64,
            taken: [sink.graph().music_taken(A), sink.graph().music_taken(B)],
        };
        let events = if k == 0 { vec![Event::Begin] } else { vec![] };
        let cue = d.step(&events, &[], listener(k), clock);
        if let Some(plan) = &cue.plan {
            let i = plan.feed.player.0 as usize;
            sources[i].seek(plan.feed.entry as u64);
            assert!(feeders[i].start_at(&mut sender, plan.feed.track, plan.feed.entry));
            for (command, at) in &plan.commands {
                assert!(sender.send(*command, *at));
            }
        }
        for (command, at) in &cue.commands {
            assert!(sender.send(*command, *at));
        }
        let feeding = d.conductor().feeding(clock);
        for i in (0..2).filter(|&i| feeding[i]) {
            let taken = sink.graph().music_taken(MusicId(i as u16));
            feeders[i].pump(&mut sources[i], &mut sender, taken, 8192);
        }
        sink.graph_mut().drain(&mut consumer);
        sink.render(STEP as usize);
    }
    let stats = sink.graph().stats();
    assert_eq!(stats.music_underruns, 0);
    assert_eq!(stats.invalid, 0);
    let left = sink.left();
    // The last frame of each held stretch: stem 1's 0.5 at the curve's gain.
    for (k, want) in [(9u64, 0.5f32), (19, 0.25), (29, 0.0)] {
        let frame = ((k + 1) * STEP - 1) as usize;
        assert!(
            (left[frame] - want).abs() < 1e-4,
            "step {k}: {} should be {want}",
            left[frame]
        );
    }
    // Between stretches the gain ramps over one step, so no frame jumps by more than the
    // ramp's slope allows.
    let most = left
        .windows(2)
        .skip(LEAD as usize + 1)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f32, f32::max);
    assert!(most <= 0.25 / STEP as f32 + 1e-5, "steepest step {most}");
}
