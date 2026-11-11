//! The music player: stems on one playhead, loop points, crossfades, the beat grid and
//! quantized transitions (part B's music-loop slice, step 7; `DECISIONS.md`, 2026-11-09,
//! "Track G wave 2, M3 audio parts C and E, plus the music-loop slice of B": M3B-Q1 (c),
//! Q2 (b), Q3 (a) and Q4 (a)).

use engine_audio::{
    AudioConfig, BusDesc, Command, FadeCurve, Gain, MusicAction, MusicDesc, MusicFeeder, MusicId,
    MusicSource, MusicTrack, MusicWhen, Sender, command_queue,
};
use engine_testkit::audio::{RecordingSink, max_step};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;
/// 5 ms at 48 kHz.
const RAMP: usize = 240;
const A: MusicId = MusicId(0);
const B: MusicId = MusicId(1);
/// 0.5 as an i16 sample.
const HALF: i16 = 16_384;

/// Two players, `a` with `stems` stems and `b` with one, each with a four-second ring.
fn sink(stems: u32) -> RecordingSink {
    let mut config = AudioConfig::new(vec![BusDesc::root("master")]);
    config.music = vec![
        MusicDesc::new("a", "master").stems(stems).ring_seconds(4.0),
        MusicDesc::new("b", "master").ring_seconds(4.0),
    ];
    RecordingSink::new(&config, RATE).unwrap()
}

fn now(sink: &mut RecordingSink, action: MusicAction, at: Option<u64>) {
    sink.send(
        Command::Music {
            when: MusicWhen::Now,
            action,
        },
        at,
    );
}

fn start(sink: &mut RecordingSink, player: MusicId, track: MusicTrack, frames: &[i16]) {
    sink.send(Command::MusicTrack { player, track }, None);
    assert_eq!(sink.graph_mut().music_write(player, frames), frames.len());
}

/// `frames` stereo frames with `left` and `right` on the two sides.
fn level(frames: usize, left: i16, right: i16) -> Vec<i16> {
    (0..frames).flat_map(|_| [left, right]).collect()
}

fn gain(player: MusicId, to: f32, seconds: f32, curve: FadeCurve) -> MusicAction {
    MusicAction::Gain {
        player,
        gain: Gain::linear(to),
        seconds,
        curve,
    }
}

// ---- Stems ----

#[test]
fn an_inverted_copy_of_a_stem_cancels_so_stems_are_locked() {
    let mut sink = sink(2);
    // Stem 1 is stem 0 upside down, on a wave that never repeats within the test.
    let frames: Vec<i16> = (0..60_000)
        .flat_map(|n: i32| {
            let v = ((n * 37) % 20_011 - 10_000) as i16;
            [v, v / 2, -v, -(v / 2)]
        })
        .collect();
    start(&mut sink, A, MusicTrack::unlooped(), &frames[..4 * 20_000]);
    now(&mut sink, MusicAction::Play { player: A }, Some(0));
    // Fade stem 1 out and back in, across an underrun: it rejoins at the playhead.
    let stem = |to: f32| MusicAction::StemGain {
        player: A,
        stem: 1,
        gain: Gain::linear(to),
        seconds: 0.05,
        curve: FadeCurve::Linear,
    };
    now(&mut sink, stem(0.0), Some(4000));
    now(&mut sink, stem(1.0), Some(30_000));
    sink.render(25_600); // the ring runs dry at 20,000
    assert_eq!(sink.graph().stats().music_underruns, 1);
    assert_eq!(
        sink.graph_mut().music_write(A, &frames[4 * 20_000..]),
        4 * 40_000
    );
    sink.render(25_600);
    let left = sink.left();
    assert!(
        left[..4000].iter().all(|&s| s == 0.0),
        "both stems: silence"
    );
    // Stem 1 is out by 4000 + 2400: stem 0 alone.
    let alone = |n: usize| ((n as i32 * 37) % 20_011 - 10_000) as i16 as f32 / 32_768.0;
    for n in [6400usize, 10_000, 19_000] {
        assert_eq!(left[n], alone(n), "frame {n} is stem 0");
    }
    // After the underrun (frames 20,000 to 25,600 were silence) the playhead is 5600 behind
    // the clock; stem 1 is back by 30,000 + 2400, and they cancel again, exactly.
    assert!(
        left[32_400..].iter().all(|&s| s == 0.0),
        "locked: silence again"
    );
    assert!(left[26_000..30_000].iter().any(|&s| s != 0.0));
}

#[test]
fn a_stem_past_the_players_count_is_invalid() {
    let mut sink = sink(2);
    for stem in [2u8, 200] {
        now(
            &mut sink,
            MusicAction::StemGain {
                player: A,
                stem,
                gain: Gain::UNITY,
                seconds: 0.0,
                curve: FadeCurve::Linear,
            },
            None,
        );
    }
    now(
        &mut sink,
        gain(MusicId(7), 1.0, 0.0, FadeCurve::Linear),
        None,
    );
    sink.render(128);
    assert_eq!(sink.graph().stats().invalid, 3);
}

// ---- Gains and crossfades ----

/// Crossfades from player A (left side only) to player B (right side only) over 0.1 s from
/// frame 1000, and returns the two sides.
fn crossfade(curve: FadeCurve) -> (Vec<f32>, Vec<f32>) {
    let mut sink = sink(1);
    start(
        &mut sink,
        A,
        MusicTrack::unlooped(),
        &level(20_000, HALF, 0),
    );
    start(
        &mut sink,
        B,
        MusicTrack::unlooped(),
        &level(20_000, 0, HALF),
    );
    // A gain set while a player is stopped applies at once.
    now(&mut sink, gain(B, 0.0, 5.0, curve), None);
    now(&mut sink, MusicAction::Play { player: A }, Some(0));
    now(&mut sink, MusicAction::Play { player: B }, Some(0));
    now(&mut sink, gain(A, 0.0, 0.1, curve), Some(1000));
    now(&mut sink, gain(B, 1.0, 0.1, curve), Some(1000));
    sink.render(8192);
    (sink.left(), sink.right())
}

#[test]
fn an_equal_power_crossfade_holds_its_power() {
    let (left, right) = crossfade(FadeCurve::EqualPower);
    assert_eq!((left[999], right[999]), (0.5, 0.0));
    assert_eq!((left[1000 + 4800], right[1000 + 4800]), (0.0, 0.5));
    for n in 0..8192 {
        let power = left[n] * left[n] + right[n] * right[n];
        assert!((power - 0.25).abs() < 1e-5, "frame {n}: power {power}");
    }
    // Halfway, both are at 0.707 of their level.
    let mid = 0.5 * std::f32::consts::FRAC_1_SQRT_2;
    assert!((left[1000 + 2399] - mid).abs() < 1e-4);
    assert!((right[1000 + 2399] - mid).abs() < 1e-4);
    assert!(
        max_step(&left) < 0.001 && max_step(&right) < 0.001,
        "no click"
    );
}

#[test]
fn a_linear_crossfade_dips_in_the_middle() {
    let (left, right) = crossfade(FadeCurve::Linear);
    assert!((left[1000 + 2399] - 0.25).abs() < 1e-4);
    assert!((right[1000 + 2399] - 0.25).abs() < 1e-4);
    assert_eq!((left[1000 + 4800], right[1000 + 4800]), (0.0, 0.5));
    let bound = 0.5 / 4800.0 + 1e-6;
    assert!(max_step(&left) <= bound && max_step(&right) <= bound);
}

#[test]
fn a_gain_change_takes_at_least_the_ramp() {
    let mut sink = sink(1);
    start(
        &mut sink,
        A,
        MusicTrack::unlooped(),
        &level(5000, HALF, HALF),
    );
    now(&mut sink, MusicAction::Play { player: A }, Some(0));
    now(&mut sink, gain(A, 0.5, 0.0, FadeCurve::Linear), Some(1000));
    sink.render(2048);
    let left = sink.left();
    assert_eq!(left[999], 0.5);
    assert_eq!(left[1000 + RAMP], 0.25);
    assert!(max_step(&left) <= 0.25 / RAMP as f32 + 1e-6);
}

// ---- The beat grid and quantized transitions ----

/// A sink whose player A plays a level with a grid of 120 beats a minute in 4, first beat at
/// frame 100: beats every 24,000 frames from 100, bars every 96,000.
fn on_a_grid() -> RecordingSink {
    let mut sink = sink(1);
    let track = MusicTrack::unlooped().grid(120.0, 4, 100);
    start(&mut sink, A, track, &level(150_000, HALF, HALF));
    now(&mut sink, MusicAction::Play { player: A }, Some(0));
    sink
}

fn at_next(sink: &mut RecordingSink, when: MusicWhen, action: MusicAction, at: u64) {
    sink.send(Command::Music { when, action }, Some(at));
}

#[test]
fn next_beat_and_next_bar_land_on_the_computed_frame() {
    let mut sink = on_a_grid();
    let dip = gain(A, 0.5, 0.0, FadeCurve::Linear);
    let back = gain(A, 1.0, 0.0, FadeCurve::Linear);
    // Asked at frame 1000: the next beat is at 24,100, the next bar at 96,100.
    at_next(&mut sink, MusicWhen::Beat(A), dip, 1000);
    at_next(&mut sink, MusicWhen::Bar(A), back, 1000);
    sink.render(100_096);
    let left = sink.left();
    assert_eq!(left[24_099], 0.5, "untouched until the beat");
    assert!(
        left[24_100] < 0.5,
        "the change starts on the beat's own frame"
    );
    assert_eq!(left[24_100 + RAMP], 0.25);
    assert_eq!(left[96_099], 0.25, "untouched until the bar");
    assert!(
        left[96_100] > 0.25,
        "the change starts on the bar's own frame"
    );
    assert_eq!(left[96_100 + RAMP], 0.5);
}

#[test]
fn a_command_on_a_beat_waits_for_the_next_one() {
    let mut sink = on_a_grid();
    // Frame 24,100 is a beat: "next" is the one after.
    at_next(
        &mut sink,
        MusicWhen::Beat(A),
        gain(A, 0.5, 0.0, FadeCurve::Linear),
        24_100,
    );
    sink.render(50_048);
    let left = sink.left();
    assert_eq!(left[48_099], 0.5);
    assert!(left[48_100] < 0.5);
}

#[test]
fn another_player_starts_on_this_ones_bar() {
    let mut sink = on_a_grid();
    start(
        &mut sink,
        B,
        MusicTrack::unlooped(),
        &level(20_000, 0, HALF),
    );
    at_next(
        &mut sink,
        MusicWhen::Bar(A),
        MusicAction::Play { player: B },
        5000,
    );
    sink.render(100_096);
    let right = sink.right();
    // A plays 0.5 on both sides; B adds 0.5 to the right from the bar at 96,100.
    assert_eq!(right[96_099], 0.5);
    assert_eq!(right[96_100], 1.0);
    assert!(sink.graph().music_playing(B));
}

#[test]
fn the_grid_follows_the_music_through_an_underrun() {
    let mut sink = sink(1);
    let track = MusicTrack::unlooped().grid(120.0, 4, 100);
    start(&mut sink, A, track, &level(10_000, HALF, HALF));
    now(&mut sink, MusicAction::Play { player: A }, Some(0));
    at_next(
        &mut sink,
        MusicWhen::Beat(A),
        gain(A, 0.5, 0.0, FadeCurve::Linear),
        1000,
    );
    sink.render(12_800); // dry from 10,000
    assert_eq!(
        sink.graph_mut().music_write(A, &level(30_000, HALF, HALF)),
        60_000
    );
    sink.render(25_600);
    // The music lost 2800 frames to the underrun, so its beat at 24,100 plays at 26,900.
    let left = sink.left();
    assert_eq!(left[26_899], 0.5);
    assert!(left[26_900] < 0.5);
    assert_eq!(left[26_900 + RAMP], 0.25);
}

#[test]
fn end_fires_at_a_loops_seam_and_beats_count_across_it() {
    // A loop from 100 to 600 with a beat every 200 frames from 100: beats at 100, 300, 500,
    // and the seam at 600 is the beat at 100 again.
    let bpm = 60.0 * RATE as f32 / 200.0;
    let track = MusicTrack::looped(100, 600).grid(bpm, 2, 100);
    let mut sink = sink(1);
    start(&mut sink, A, track, &level(20_000, HALF, HALF));
    now(&mut sink, MusicAction::Play { player: A }, Some(0));
    let dip = gain(A, 0.5, 0.0, FadeCurve::Linear);
    let back = gain(A, 1.0, 0.0, FadeCurve::Linear);
    // At frame 250 the end is 350 frames on.
    at_next(&mut sink, MusicWhen::End(A), dip, 250);
    sink.render(1024);
    {
        let left = sink.left();
        assert_eq!(left[599], 0.5);
        assert!(left[600] < 0.5, "the end of the loop");
    }
    // The playhead is at 524 after 1024 frames (600, then 424 from 100). The next beat
    // would be 700, past the end: it is the seam, 76 frames on, at frame 1100.
    assert_eq!(sink.graph().music_position(A), 524);
    at_next(&mut sink, MusicWhen::Beat(A), back, 1024);
    sink.render(1024);
    let left = sink.left();
    assert_eq!(left[1099], 0.25);
    assert!(left[1100] > 0.25, "the beat at the seam");
}

#[test]
fn quantized_commands_with_nothing_to_wait_for_apply_at_once() {
    let mut sink = sink(1);
    start(
        &mut sink,
        B,
        MusicTrack::unlooped(),
        &level(5000, HALF, HALF),
    );
    // A is stopped; B has no grid; B's end isn't known but it is stopped too.
    at_next(
        &mut sink,
        MusicWhen::Bar(A),
        MusicAction::Play { player: B },
        500,
    );
    sink.render(1024);
    assert_eq!(sink.left()[499], 0.0);
    assert_eq!(sink.left()[500], 0.5, "played on the command's own frame");
    at_next(
        &mut sink,
        MusicWhen::Beat(B),
        gain(B, 0.5, 0.0, FadeCurve::Linear),
        1024,
    );
    sink.render(1024);
    assert_eq!(sink.left()[1024 + RAMP], 0.25, "no grid: at once");
    // An unknown player to wait for is invalid.
    at_next(
        &mut sink,
        MusicWhen::End(MusicId(9)),
        MusicAction::Play { player: B },
        2048,
    );
    sink.render(128);
    assert_eq!(sink.graph().stats().invalid, 1);
}

#[test]
fn commands_waiting_on_a_player_fire_when_it_stops_or_changes_track() {
    let mut sink = on_a_grid();
    start(
        &mut sink,
        B,
        MusicTrack::unlooped(),
        &level(20_000, 0, HALF),
    );
    at_next(
        &mut sink,
        MusicWhen::Bar(A),
        MusicAction::Play { player: B },
        100,
    );
    now(
        &mut sink,
        MusicAction::Stop {
            player: A,
            seconds: 0.0,
            curve: FadeCurve::Linear,
        },
        Some(1000),
    );
    sink.render(2048);
    assert!(!sink.graph().music_playing(A));
    assert!(
        sink.graph().music_playing(B),
        "the bar never came, so it started"
    );
    let right = sink.right();
    // A's stop ramp ends at 1240; B starts within a block of it.
    let first = right.iter().rposition(|&s| s == 0.0).unwrap() + 1;
    assert!((1240..=1240 + 128).contains(&first), "B from frame {first}");

    // The end of a stream of unknown length: the waiting command fires when it plays out.
    let mut sink = self::sink(1);
    start(
        &mut sink,
        A,
        MusicTrack::unlooped(),
        &level(1000, HALF, HALF),
    );
    start(&mut sink, B, MusicTrack::unlooped(), &level(5000, 0, HALF));
    sink.send(Command::MusicEnd { player: A }, None);
    now(&mut sink, MusicAction::Play { player: A }, Some(0));
    at_next(
        &mut sink,
        MusicWhen::End(A),
        MusicAction::Play { player: B },
        10,
    );
    sink.render(2048);
    let right = sink.right();
    assert_eq!(right[999], 0.5, "A's last frame");
    let first = (1000..2048).find(|&n| right[n] != 0.0).unwrap();
    assert!(first <= 1000 + 128, "B from frame {first}");
}

// ---- Loop points in the feeder ----

/// A stereo source of `frames` frames: a sine of 100 frames a cycle on the left, the frame
/// number on the right.
struct Tone {
    at: u64,
    frames: u64,
}

fn tone_left(n: u64) -> i16 {
    libm::round(12_000.0 * libm::sin(std::f64::consts::TAU * n as f64 / 100.0)) as i16
}

impl MusicSource for Tone {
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
            *frame = [tone_left(n), n as i16];
        }
        self.at += frames as u64;
        frames
    }

    fn seek(&mut self, frame: u64) {
        self.at = frame;
    }
}

/// Plays `source` on player A through a feeder for `frames` frames and returns the sink.
fn fed(
    mut source: Tone,
    track: MusicTrack,
    crossfade: Option<(u32, FadeCurve)>,
    frames: usize,
) -> RecordingSink {
    let mut sink = sink(1);
    let ring = sink.layout().music_ring_frames(A, RATE);
    let (producer, mut consumer) = command_queue(4096);
    let mut sender = Sender::new(producer);
    let mut feeder = MusicFeeder::new(A, 1, ring);
    if let Some((frames, curve)) = crossfade {
        feeder.crossfade(frames, curve);
    }
    assert!(feeder.start(&mut sender, track));
    feeder.pump(&mut source, &mut sender, 0, 4096);
    sink.graph_mut().drain(&mut consumer);
    assert!(sender.send(
        Command::Music {
            when: MusicWhen::Now,
            action: MusicAction::Play { player: A },
        },
        Some(0)
    ));
    let mut done = 0;
    while done < frames {
        sink.graph_mut().drain(&mut consumer);
        sink.render(256);
        done += 256;
        let taken = sink.graph().music_taken(A);
        feeder.pump(&mut source, &mut sender, taken, 4096);
    }
    assert_eq!(sink.graph().stats().music_underruns, 0);
    assert_eq!(sink.graph().stats().invalid, 0);
    sink
}

#[test]
fn the_loop_seam_is_sample_exact() {
    // Loop 200..1200: ten whole cycles of the tone, so the seam is continuous.
    let source = Tone {
        at: 0,
        frames: 5000,
    };
    let sink = fed(source, MusicTrack::looped(200, 1200), None, 6400);
    let (left, right) = (sink.left(), sink.right());
    // Frame n plays track position n up to 1200, then 200 + (n - 1200) % 1000.
    let position = |n: usize| if n < 1200 { n } else { 200 + (n - 1200) % 1000 };
    for n in 0..6400 {
        assert_eq!(
            left[n],
            tone_left(position(n) as u64) as f32 / 32_768.0,
            "frame {n}"
        );
        assert_eq!(right[n], position(n) as f32 / 32_768.0, "frame {n}");
    }
    // No step at any seam beyond the tone's own largest step.
    let own = 12_000.0 / 32_768.0 * (std::f32::consts::TAU / 100.0);
    assert!(
        max_step(&left) <= own * 1.01,
        "{} vs {own}",
        max_step(&left)
    );
    assert_eq!(sink.graph().music_position(A), position(6400) as u64);
}

#[test]
fn a_crossfaded_seam_mixes_the_tail_under_the_new_pass() {
    // Past the loop's end at 1200 the old pass fades out over 400 frames while the new pass,
    // from 200, fades in. With a straight-line fade the two always add up to one whole.
    let source = Tone {
        at: 0,
        frames: 5000,
    };
    let track = MusicTrack::looped(200, 1200);
    let sink = fed(source, track, Some((400, FadeCurve::Linear)), 3840);
    let (left, right) = (sink.left(), sink.right());
    // The right side holds frame numbers: the old pass's (1200 + x) and the new one's
    // (200 + x), mixed by x / 400.
    for x in [0usize, 100, 200, 399] {
        let t = x as f32 / 400.0;
        let mixed = (1200 + x) as f32 * (1.0 - t) + (200 + x) as f32 * t;
        let got = right[1200 + x] * 32_768.0;
        assert!((got - mixed).abs() <= 1.0, "x {x}: {got} vs {mixed}");
    }
    assert_eq!(
        right[1199] * 32_768.0,
        1199.0,
        "the pass before the seam is untouched"
    );
    assert_eq!(
        right[1600] * 32_768.0,
        600.0,
        "after the fade the new pass plays alone"
    );
    // The tone is the same in both passes there (whole cycles apart), so the left side is
    // the plain tone right through the fade, to a rounding step.
    for (n, &got) in left.iter().enumerate().take(1600).skip(1200) {
        let plain = tone_left(n as u64) as f32 / 32_768.0;
        assert!((got - plain).abs() <= 1.5 / 32_768.0, "frame {n}");
    }
    // The pass is still exactly 1000 frames: the second seam is at 2200.
    assert_eq!(right[2199] * 32_768.0, 1199.0);
    assert_eq!(sink.graph().music_position(A), 200 + (3840 - 1200) % 1000);
}

#[test]
fn an_equal_power_seam_uses_a_quarter_turn() {
    let source = Tone {
        at: 0,
        frames: 5000,
    };
    let track = MusicTrack::looped(200, 1200);
    let sink = fed(source, track, Some((400, FadeCurve::EqualPower)), 2048);
    let right = sink.right();
    // Halfway: both passes at cos and sin of 45 degrees.
    let k = std::f32::consts::FRAC_1_SQRT_2;
    let mixed = (1400.0 + 400.0) * k;
    assert!((right[1400] * 32_768.0 - mixed).abs() <= 1.0);
}

#[test]
fn a_source_that_ends_before_its_loop_point_just_ends() {
    let source = Tone { at: 0, frames: 800 };
    let sink = fed(source, MusicTrack::looped(200, 1200), None, 2048);
    assert!(!sink.graph().music_playing(A));
    assert_eq!(sink.graph().music_taken(A), 800);
}

#[test]
fn the_sink_describes_quantized_commands() {
    let mut sink = sink(2);
    at_next(
        &mut sink,
        MusicWhen::Beat(A),
        MusicAction::Play { player: B },
        0,
    );
    at_next(
        &mut sink,
        MusicWhen::Bar(B),
        gain(A, 0.5, 0.25, FadeCurve::EqualPower),
        0,
    );
    at_next(
        &mut sink,
        MusicWhen::End(A),
        MusicAction::StemGain {
            player: A,
            stem: 1,
            gain: Gain::UNITY,
            seconds: 2.0,
            curve: FadeCurve::Linear,
        },
        0,
    );
    let lines = sink.describe();
    assert_eq!(
        lines[0],
        "frame 0: play music 1 on music 0's next beat at frame 0"
    );
    assert_eq!(
        lines[1],
        "frame 0: music 0 gain -6.02 dB over 0.250 s EqualPower on music 1's next bar at frame 0"
    );
    assert_eq!(
        lines[2],
        "frame 0: music 0 stem 1 gain 0.00 dB over 2.000 s Linear at music 0's end at frame 0"
    );
}
