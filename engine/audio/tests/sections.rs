//! Sections and the full transition matrix (3d part B, step 1; `DECISIONS.md`, "3d's
//! remaining parts, the design questions", Q1 and Q4; checklist trait 27: "a section switch
//! lands on the next marker within one buffer").
//!
//! The piece writes its own frame number into every frame (left: the high bits, right: the
//! low 15), so the sink's output says exactly which frame of the piece sounds when.

use engine_audio::{
    AudioConfig, BusDesc, Clock, Command, Conductor, Enter, Fade, MusicDesc, MusicFeeder, MusicId,
    MusicSource, Quantize, Score, ScoreError, Section, SectionId, Sender, Transition,
    command_queue,
};
use engine_audio::{Consumer, Plan};
use engine_testkit::audio::RecordingSink;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;
/// 5 ms at 48 kHz: every fade, and every start and stop, takes at least this.
const RAMP: usize = 240;
const A: MusicId = MusicId(0);
const B: MusicId = MusicId(1);
/// At 120 bpm: a beat is 24,000 frames, a bar of 4 is 96,000.
const BEAT: u64 = 24_000;
const BAR: u64 = 96_000;
/// The default lead, 0.1 s.
const LEAD: u64 = 4_800;

/// The piece: frame `n` holds `n` (see the module's notes).
struct Piece {
    at: u64,
    frames: u64,
}

impl MusicSource for Piece {
    fn read(&mut self, out: &mut [i16]) -> usize {
        let frames = ((out.len() / 2) as u64).min(self.frames.saturating_sub(self.at)) as usize;
        for (i, frame) in out
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .take(frames)
            .enumerate()
        {
            let n = self.at + i as u64;
            frame[0] = (n >> 15) as i16;
            frame[1] = (n & 0x7fff) as i16;
        }
        self.at += frames as u64;
        frames
    }

    fn seek(&mut self, frame: u64) {
        self.at = frame;
    }
}

/// Sections "calm" (bar 0) and "tense" (bar 1) of a two-bar piece, with `rule` both ways.
fn score(rule: Transition) -> Score {
    Score::new(
        vec![
            Section::new("calm", 0, BAR as u32),
            Section::new("tense", BAR as u32, 2 * BAR as u32),
        ],
        120.0,
        4,
        0,
    )
    .rest(rule)
}

const CALM: SectionId = SectionId(0);
const TENSE: SectionId = SectionId(1);

/// A sink with two one-stem players, two feeders on two copies of the piece, and a
/// conductor; commands go through a real queue, as on a device.
struct Rig {
    sink: RecordingSink,
    sender: Sender,
    consumer: Consumer,
    feeders: [MusicFeeder; 2],
    sources: [Piece; 2],
    conductor: Conductor,
}

impl Rig {
    fn new(score: Score) -> Rig {
        let mut config = AudioConfig::new(vec![BusDesc::root("master")]);
        config.music = vec![
            MusicDesc::new("a", "master").ring_seconds(4.0),
            MusicDesc::new("b", "master").ring_seconds(4.0),
        ];
        let sink = RecordingSink::new(&config, RATE).unwrap();
        let ring = sink.layout().music_ring_frames(A, RATE);
        let (producer, consumer) = command_queue(8192);
        let piece = || Piece {
            at: 0,
            frames: 2 * BAR,
        };
        Rig {
            sink,
            sender: Sender::new(producer),
            consumer,
            feeders: [MusicFeeder::new(A, 1, ring), MusicFeeder::new(B, 1, ring)],
            sources: [piece(), piece()],
            conductor: Conductor::new(score, [A, B], RATE).unwrap(),
        }
    }

    fn clock(&self) -> Clock {
        Clock {
            now: self.sink.frames() as u64,
            taken: [
                self.sink.graph().music_taken(A),
                self.sink.graph().music_taken(B),
            ],
        }
    }

    fn apply(&mut self, plan: &Plan) {
        let i = plan.feed.player.0 as usize;
        self.sources[i].seek(plan.feed.entry as u64);
        assert!(self.feeders[i].start_at(&mut self.sender, plan.feed.track, plan.feed.entry));
        self.pump();
        for (command, at) in &plan.commands {
            assert!(self.sender.send(*command, *at));
        }
        self.sink.graph_mut().drain(&mut self.consumer);
    }

    fn go(&mut self, to: SectionId) -> Option<Plan> {
        let plan = self.conductor.go(to, self.clock());
        if let Some(plan) = &plan {
            self.apply(plan);
        }
        plan
    }

    /// Feeds the players the conductor says to, as a game thread would.
    fn pump(&mut self) {
        let feeding = self.conductor.feeding(self.clock());
        for i in (0..2).filter(|&i| feeding[i]) {
            let taken = self.sink.graph().music_taken(MusicId(i as u16));
            self.feeders[i].pump(&mut self.sources[i], &mut self.sender, taken, 8192);
        }
        self.sink.graph_mut().drain(&mut self.consumer);
    }

    /// Renders up to device frame `to`, a block of 256 at a time, feeding as it goes and
    /// starting any change that was waiting.
    fn run_to(&mut self, to: u64) {
        while (self.sink.frames() as u64) < to {
            let left = (to - self.sink.frames() as u64).min(256) as usize;
            self.sink.render(left);
            self.pump();
            if let Some(plan) = self.conductor.update(self.clock()) {
                self.apply(&plan);
            }
        }
    }

    /// The frame of the piece sounding at device frame `k`.
    fn piece_at(&self, k: u64) -> i64 {
        let q = |s: f32| libm::round(s as f64 * 32_768.0) as i64;
        q(self.sink.left()[k as usize]) * 32_768 + q(self.sink.right()[k as usize])
    }

    /// Checks that device frames `from..to` play the piece from `first` on, frame by frame.
    fn plays(&self, from: u64, to: u64, first: u64) {
        for k in from..to {
            assert_eq!(
                self.piece_at(k),
                (first + k - from) as i64,
                "device frame {k} should play piece frame {}",
                first + k - from
            );
        }
    }

    fn clean(&self) {
        let stats = self.sink.graph().stats();
        assert_eq!(stats.music_underruns, 0, "no underruns");
        assert_eq!(stats.invalid, 0, "no invalid commands");
    }
}

fn cut(when: Quantize) -> Transition {
    Transition::new(when, Fade::Cut)
}

// ---- The score ----

#[test]
fn a_score_needs_a_rule_for_every_pair_of_sections() {
    let sections = vec![
        Section::new("a", 0, 100),
        Section::new("b", 100, 200),
        Section::new("c", 200, 300),
    ];
    let partial = Score::new(sections.clone(), 120.0, 4, 0)
        .rule("a", "b", cut(Quantize::Bar))
        .rule("b", "a", cut(Quantize::Bar));
    assert_eq!(
        partial.check(),
        Err(ScoreError::MissingRule {
            from: SectionId(0),
            to: SectionId(2)
        })
    );
    let full = partial.rest(cut(Quantize::Beat));
    assert_eq!(full.check(), Ok(()));
    assert_eq!(
        full.transition(SectionId(0), SectionId(1)),
        Some(cut(Quantize::Bar)),
        "a rule set first is kept by `rest`"
    );
    assert_eq!(
        full.transition(SectionId(2), SectionId(0)),
        Some(cut(Quantize::Beat))
    );
    assert_eq!(full.transition(SectionId(1), SectionId(1)), None);
}

#[test]
fn a_score_refuses_bad_sections_grids_and_fades() {
    let one = |s: Section| Score::new(vec![s], 120.0, 4, 0);
    assert_eq!(
        Score::new(vec![], 120.0, 4, 0).check(),
        Err(ScoreError::NoSections)
    );
    assert_eq!(
        one(Section::new("a", 100, 100)).check(),
        Err(ScoreError::EmptySection(SectionId(0)))
    );
    assert_eq!(
        Score::new(vec![Section::new("a", 0, 100)], 0.0, 4, 0).check(),
        Err(ScoreError::BadGrid)
    );
    let twice = Score::new(
        vec![Section::new("a", 0, 100), Section::new("a", 100, 200)],
        120.0,
        4,
        0,
    );
    assert_eq!(twice.check(), Err(ScoreError::DuplicateName(SectionId(1))));
    let nan = score(Transition::new(Quantize::Bar, Fade::Cross(f32::NAN)));
    assert_eq!(
        nan.check(),
        Err(ScoreError::BadFade {
            from: CALM,
            to: TENSE
        })
    );
    assert!(Conductor::new(nan, [A, B], RATE).is_err());
}

// ---- Landing (trait 27) ----

#[test]
fn a_change_on_the_bar_lands_on_the_bars_own_frame() {
    let mut rig = Rig::new(score(cut(Quantize::Bar)));
    assert!(rig.go(CALM).is_some());
    rig.run_to(30_000);
    let plan = rig.go(TENSE).expect("nothing is sounding");
    // Asked at 30,000 with the lead: the next bar is the loop's seam, 96,000 frames after
    // calm started at the lead.
    assert_eq!(plan.feed.entry, BAR as u32, "tense from its start");
    rig.run_to(LEAD + BAR + 2 * RAMP as u64 + 10_000);
    rig.clean();
    let landing = LEAD + BAR;
    rig.plays(LEAD, landing, 0);
    // Across the ramps the two players overlap; after them, only tense.
    rig.plays(landing + RAMP as u64, landing + 10_000, BAR + RAMP as u64);
}

#[test]
fn a_change_on_the_beat_entering_the_same_place_carries_the_position_over() {
    let mut rig = Rig::new(score(cut(Quantize::Beat).enter(Enter::Same)));
    rig.go(CALM);
    rig.run_to(30_000);
    let plan = rig.go(TENSE).unwrap();
    // Calm's playhead at 30,000 + the lead is 30,000; its next beat is 48,000, which lands at
    // device frame 48,000 + the lead and enters tense 48,000 in.
    assert_eq!(plan.lands_at, Some(2 * BEAT));
    assert_eq!(plan.feed.entry, (BAR + 2 * BEAT) as u32);
    let landing = LEAD + 2 * BEAT;
    rig.run_to(landing + 20_000);
    rig.clean();
    rig.plays(LEAD, landing, 0);
    rig.plays(
        landing + RAMP as u64,
        landing + 20_000,
        BAR + 2 * BEAT + RAMP as u64,
    );
}

#[test]
fn entering_where_it_was_left_returns_to_that_place() {
    let mut rig = Rig::new(score(cut(Quantize::Beat).enter(Enter::Previous)));
    rig.go(CALM);
    rig.run_to(30_000);
    // Calm is left on its beat at 48,000; tense never played, so it starts at its start.
    let first = rig.go(TENSE).unwrap();
    assert_eq!(first.feed.entry, BAR as u32);
    rig.run_to(100_000);
    let back = rig.go(CALM).unwrap();
    assert_eq!(back.feed.entry, (2 * BEAT) as u32, "where calm was left");
    let landed = LEAD + 2 * BEAT;
    // Tense started at `landed`; asked at 100,000 (+ the lead), its next beat is 3 beats in.
    let return_at = landed + 3 * BEAT;
    rig.run_to(return_at + 20_000);
    rig.clean();
    rig.plays(landed + RAMP as u64, return_at, BAR + RAMP as u64);
    rig.plays(
        return_at + RAMP as u64,
        return_at + 20_000,
        2 * BEAT + RAMP as u64,
    );
}

#[test]
fn a_change_at_the_end_waits_for_the_sections_seam() {
    let mut rig = Rig::new(score(cut(Quantize::End).enter(Enter::Same)));
    rig.go(CALM);
    rig.run_to(10_000);
    let plan = rig.go(TENSE).unwrap();
    assert_eq!(plan.lands_at, Some(0), "calm's end is its seam, back at 0");
    assert_eq!(
        plan.feed.entry, BAR as u32,
        "the same place at a seam is the start"
    );
    let landing = LEAD + BAR;
    rig.run_to(landing + 5_000);
    rig.clean();
    rig.plays(LEAD, landing, 0);
    rig.plays(landing + RAMP as u64, landing + 5_000, BAR + RAMP as u64);
}

#[test]
fn a_crossfade_ends_on_the_new_section_alone() {
    let mut rig = Rig::new(score(Transition::new(Quantize::Bar, Fade::Cross(0.25))));
    rig.go(CALM);
    rig.run_to(30_000);
    rig.go(TENSE).unwrap();
    let landing = LEAD + BAR;
    let faded = landing + 12_000;
    rig.run_to(faded + 5_000);
    rig.clean();
    rig.plays(LEAD, landing, 0);
    // Mid-fade the output is neither section alone: calm has looped back to 6,000 in, and
    // tense is 6,000 in.
    let mid = landing + 6_000;
    assert_ne!(rig.piece_at(mid), 6_000);
    assert_ne!(rig.piece_at(mid), (BAR + 6_000) as i64);
    rig.plays(faded, faded + 5_000, BAR + faded - landing);
}

// ---- While a change sounds ----

#[test]
fn a_change_asked_for_while_one_sounds_waits_and_the_latest_wins() {
    let mut rig = Rig::new(score(cut(Quantize::Bar)));
    rig.go(CALM);
    rig.run_to(30_000);
    rig.go(TENSE).unwrap();
    rig.run_to(40_000);
    // Still waiting for the bar: back to calm waits, and asking for tense again (coming
    // in) cancels it.
    assert!(rig.go(CALM).is_none());
    assert!(rig.go(TENSE).is_none());
    rig.run_to(LEAD + BAR + 20_000);
    assert_eq!(rig.conductor.section(), Some(TENSE));
    assert_eq!(rig.conductor.player(), Some(B));
    // Asked again after the bar, it plays: on tense's next bar.
    assert!(rig.go(CALM).is_some());
    rig.run_to(LEAD + 2 * BAR + 10_000);
    rig.clean();
    rig.plays(
        LEAD + 2 * BAR + RAMP as u64,
        LEAD + 2 * BAR + 10_000,
        RAMP as u64,
    );
}

#[test]
fn a_waiting_change_starts_by_itself_once_the_last_one_has_sounded() {
    let mut rig = Rig::new(score(cut(Quantize::Bar)));
    rig.go(CALM);
    rig.run_to(30_000);
    rig.go(TENSE).unwrap();
    rig.run_to(40_000);
    assert!(rig.go(CALM).is_none(), "waits");
    // `run_to` calls `update`: after tense lands, calm comes in on tense's next bar.
    rig.run_to(LEAD + 2 * BAR + 10_000);
    rig.clean();
    assert_eq!(rig.conductor.section(), Some(CALM));
    rig.plays(
        LEAD + 2 * BAR + RAMP as u64,
        LEAD + 2 * BAR + 10_000,
        RAMP as u64,
    );
}

#[test]
fn only_the_playing_player_and_an_outgoing_one_in_its_fade_are_fed() {
    let mut rig = Rig::new(score(Transition::new(Quantize::Bar, Fade::Out(0.5))));
    assert_eq!(rig.conductor.feeding(rig.clock()), [false, false]);
    rig.go(CALM);
    assert_eq!(rig.conductor.feeding(rig.clock()), [true, false]);
    rig.run_to(30_000);
    rig.go(TENSE);
    assert_eq!(rig.conductor.feeding(rig.clock()), [true, true]);
    // Calm is fed until its half-second fade after the bar has played.
    rig.run_to(LEAD + BAR + 24_000 - 256);
    assert_eq!(rig.conductor.feeding(rig.clock()), [true, true]);
    rig.run_to(LEAD + BAR + 24_000);
    assert_eq!(rig.conductor.feeding(rig.clock()), [false, true]);
    rig.run_to(LEAD + BAR + 30_000);
    rig.clean();
    assert_eq!(
        rig.sink.graph().music_buffered(A),
        0,
        "the stopped player's ring is empty"
    );
}

#[test]
fn the_sink_describes_a_section_entry() {
    let mut sink = RecordingSink::new(
        &{
            let mut c = AudioConfig::new(vec![BusDesc::root("master")]);
            c.music = vec![MusicDesc::new("a", "master")];
            c
        },
        RATE,
    )
    .unwrap();
    sink.send(
        Command::MusicEntry {
            player: A,
            position: 1234,
        },
        None,
    );
    assert!(
        sink.describe()
            .iter()
            .any(|line| line.contains("music 0 enters its track at 1234"))
    );
}
