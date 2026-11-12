//! Music streams: a ring per music player, fed ahead by the game thread, with underruns that
//! are counted and click-free (part C step 6; `DECISIONS.md`, 2026-11-09, "Track G wave 2, M3
//! audio parts C and E": "music is decoded ahead into a ring per stream (2 s by default, a
//! game setting)", M3C-Q6 (b)).

use engine_audio::{
    AudioConfig, BusDesc, Command, ConfigError, FadeCurve, Gain, MusicAction, MusicDesc,
    MusicFeeder, MusicId, MusicSource, MusicTrack, MusicWhen, Sender, command_queue,
};
use engine_testkit::audio::{RecordingSink, max_step};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;
/// 5 ms at 48 kHz: the ramp, and so the fade around an underrun.
const RAMP: usize = 240;
const PLAYER: MusicId = MusicId(0);
/// 0.5 as an i16 sample.
const HALF: i16 = 16_384;

fn config(stems: u32, ring_seconds: f32) -> AudioConfig {
    let mut config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("music", "master"),
    ]);
    config.music = vec![
        MusicDesc::new("score", "music")
            .stems(stems)
            .ring_seconds(ring_seconds),
    ];
    config
}

fn sink(stems: u32, ring_seconds: f32) -> RecordingSink {
    RecordingSink::new(&config(stems, ring_seconds), RATE).unwrap()
}

fn music(sink: &mut RecordingSink, action: MusicAction, at: Option<u64>) {
    sink.send(
        Command::Music {
            when: MusicWhen::Now,
            action,
        },
        at,
    );
}

fn play(sink: &mut RecordingSink, at: Option<u64>) {
    music(sink, MusicAction::Play { player: PLAYER }, at);
}

fn track(sink: &mut RecordingSink) {
    sink.send(
        Command::MusicTrack {
            player: PLAYER,
            track: MusicTrack::unlooped(),
        },
        None,
    );
}

/// `frames` stereo frames of 0.5 on the left and -0.5 on the right.
fn level(frames: usize) -> Vec<i16> {
    (0..frames).flat_map(|_| [HALF, -HALF]).collect()
}

#[test]
fn the_ring_is_sized_from_the_config() {
    let sink = sink(2, 0.5);
    let layout = sink.layout();
    assert_eq!(layout.music("score"), Ok(PLAYER));
    assert!(layout.music("other").is_err());
    assert_eq!(layout.music_count(), 1);
    assert_eq!(layout.music_stems(PLAYER), 2);
    assert_eq!(layout.music_ring_frames(PLAYER, RATE), 24_000);
    // Two seconds unless the game says otherwise.
    assert_eq!(MusicDesc::new("a", "b").ring_seconds, 2.0);
    assert_eq!(MusicDesc::new("a", "b").stems, 1);
}

#[test]
fn a_fed_stream_plays_its_samples_on_its_bus() {
    let mut sink = sink(1, 0.5);
    track(&mut sink);
    assert_eq!(sink.graph_mut().music_write(PLAYER, &level(4000)), 8000);
    assert_eq!(sink.graph().music_buffered(PLAYER), 4000);
    sink.render(128);
    assert!(sink.left().iter().all(|&s| s == 0.0), "silent until played");
    assert!(!sink.graph().music_playing(PLAYER));

    play(&mut sink, Some(200));
    let bus = sink.layout().bus("music").unwrap();
    sink.send(
        Command::BusGain {
            bus,
            gain: Gain::linear(0.5),
        },
        Some(1000),
    );
    sink.render(2048);
    let (left, right) = (sink.left(), sink.right());
    assert_eq!(left[199], 0.0);
    assert_eq!(
        (left[200], right[200]),
        (0.5, -0.5),
        "it starts on its frame"
    );
    assert_eq!((left[999], right[999]), (0.5, -0.5));
    assert_eq!(
        (left[1000 + RAMP], right[1000 + RAMP]),
        (0.25, -0.25),
        "its bus's gain applies"
    );
    assert!(sink.graph().music_playing(PLAYER));
    assert_eq!(sink.graph().music_taken(PLAYER), 2176 - 200);
    assert_eq!(sink.graph().music_position(PLAYER), 2176 - 200);
    assert_eq!(sink.graph().stats().music_underruns, 0);
}

#[test]
fn stems_share_one_frame_and_mix() {
    let mut sink = sink(3, 0.5);
    track(&mut sink);
    // Each frame: stem 0 (L, R), stem 1 (L, R), stem 2 (L, R).
    let frames: Vec<i16> = (0..1000)
        .flat_map(|_| [8192, 0, 4096, 4096, 0, -2048])
        .collect();
    assert_eq!(sink.graph_mut().music_write(PLAYER, &frames), 6000);
    assert_eq!(sink.graph().music_buffered(PLAYER), 1000);
    play(&mut sink, Some(0));
    sink.render(128);
    assert_eq!(sink.left()[0], 0.25 + 0.125);
    assert_eq!(sink.right()[0], 0.125 - 0.0625);
}

#[test]
fn a_late_decoder_causes_a_counted_underrun_silence_then_recovery_without_a_click() {
    let mut sink = sink(1, 1.0);
    track(&mut sink);
    sink.graph_mut().music_write(PLAYER, &level(1000));
    play(&mut sink, Some(0));
    sink.render(2048);
    {
        let left = sink.left();
        assert_eq!(left[759], 0.5, "full level until a ramp's worth is left");
        assert!(left[760] < 0.5 && left[760] > 0.49, "then it fades");
        assert_eq!(left[999], 0.0, "silent as the ring runs dry");
        assert!(left[1000..].iter().all(|&s| s == 0.0), "silence");
    }
    assert_eq!(sink.graph().stats().music_underruns, 1);
    assert!(sink.graph().music_playing(PLAYER), "still playing, waiting");
    assert_eq!(sink.graph().music_taken(PLAYER), 1000);
    assert_eq!(
        sink.graph().music_position(PLAYER),
        1000,
        "the playhead waits too"
    );

    // The decoder catches up.
    sink.graph_mut().music_write(PLAYER, &level(3000));
    sink.render(2048);
    let left = sink.left();
    assert!(left[2048] > 0.0 && left[2048] < 0.01, "it fades back in");
    assert_eq!(left[2048 + RAMP - 1], 0.5);
    assert_eq!(left[4000], 0.5);
    let bound = 0.5 / RAMP as f32 + 1e-6;
    assert!(max_step(&left) <= bound, "no click: {}", max_step(&left));
    assert!(max_step(&sink.right()) <= bound);
    assert_eq!(
        sink.graph().stats().music_underruns,
        1,
        "one underrun, counted once"
    );
}

#[test]
fn steady_feeding_gives_no_underrun() {
    let mut sink = sink(1, 0.1); // a 4800-frame ring
    track(&mut sink);
    sink.graph_mut().music_write(PLAYER, &level(4800));
    play(&mut sink, Some(0));
    for _ in 0..200 {
        sink.render(128);
        // Top the ring up with what was played.
        let room = 4800 - sink.graph().music_buffered(PLAYER);
        assert_eq!(room, 128);
        assert_eq!(sink.graph_mut().music_write(PLAYER, &level(room)), 2 * room);
    }
    assert_eq!(sink.graph().stats().music_underruns, 0);
    assert_eq!(sink.graph().stats().music_dropped, 0);
    assert!(sink.left().iter().all(|&s| s == 0.5));
    assert_eq!(sink.graph().music_taken(PLAYER), 200 * 128);
}

#[test]
fn a_full_ring_drops_what_does_not_fit_and_counts_it() {
    let mut sink = sink(1, 0.01); // 480 frames
    track(&mut sink);
    assert_eq!(sink.graph_mut().music_write(PLAYER, &level(400)), 800);
    assert_eq!(sink.graph_mut().music_write(PLAYER, &level(100)), 160);
    assert_eq!(sink.graph().music_buffered(PLAYER), 480);
    assert_eq!(sink.graph().stats().music_dropped, 40, "in samples");
    assert_eq!(sink.graph_mut().music_write(PLAYER, &level(1)), 0);
    assert_eq!(sink.graph().stats().music_dropped, 42);
}

#[test]
fn the_end_of_a_stream_plays_out_and_stops_without_an_underrun() {
    let mut sink = sink(1, 0.5);
    track(&mut sink);
    sink.graph_mut().music_write(PLAYER, &level(1000));
    sink.send(Command::MusicEnd { player: PLAYER }, None);
    play(&mut sink, Some(0));
    sink.render(2048);
    let left = sink.left();
    assert_eq!(left[999], 0.5, "the last frame plays at full level");
    assert_eq!(left[1000], 0.0);
    assert!(!sink.graph().music_playing(PLAYER), "it stopped by itself");
    assert_eq!(sink.graph().stats().music_underruns, 0);
}

#[test]
fn stop_fades_out_then_empties_the_ring() {
    let mut sink = sink(1, 0.5);
    track(&mut sink);
    sink.graph_mut().music_write(PLAYER, &level(20_000));
    play(&mut sink, Some(0));
    music(
        &mut sink,
        MusicAction::Stop {
            player: PLAYER,
            seconds: 0.1,
            curve: FadeCurve::Linear,
        },
        Some(1000),
    );
    sink.render(8192);
    let left = sink.left();
    assert_eq!(left[999], 0.5);
    assert!((left[1000 + 2400] - 0.25).abs() < 1e-3, "halfway down");
    assert_eq!(left[1000 + 4800], 0.0);
    assert!(max_step(&left) <= 0.5 / 4800.0 + 1e-6);
    assert!(!sink.graph().music_playing(PLAYER));
    assert_eq!(
        sink.graph().music_buffered(PLAYER),
        0,
        "what was left is thrown away"
    );
    assert_eq!(
        sink.graph().music_taken(PLAYER),
        20_000,
        "and counted as taken"
    );

    // Played again, it is at full level.
    sink.graph_mut().music_write(PLAYER, &level(1000));
    play(&mut sink, Some(8192));
    sink.render(128);
    assert_eq!(sink.left()[8192], 0.5);
}

#[test]
fn a_new_track_empties_the_ring_and_rewinds_the_playhead() {
    let mut sink = sink(1, 0.5);
    track(&mut sink);
    sink.graph_mut().music_write(PLAYER, &level(5000));
    play(&mut sink, Some(0));
    sink.render(1024);
    assert_eq!(sink.graph().music_position(PLAYER), 1024);
    track(&mut sink);
    assert_eq!(sink.graph().music_buffered(PLAYER), 0);
    assert_eq!(sink.graph().music_position(PLAYER), 0);
    assert_eq!(
        sink.graph().music_taken(PLAYER),
        5000,
        "taken counts every frame that left the ring, so a feeder's sums stay right"
    );
    assert!(
        !sink.graph().music_playing(PLAYER),
        "a new track waits for its play"
    );
}

#[test]
fn a_looped_tracks_playhead_wraps_at_its_end() {
    let mut sink = sink(1, 0.5);
    sink.send(
        Command::MusicTrack {
            player: PLAYER,
            track: MusicTrack::looped(100, 600),
        },
        None,
    );
    sink.graph_mut().music_write(PLAYER, &level(5000));
    play(&mut sink, Some(0));
    sink.render(1024);
    // 600 frames to the loop's end, then 424 more from its start at 100.
    assert_eq!(sink.graph().music_position(PLAYER), 524);
    assert_eq!(sink.graph().music_taken(PLAYER), 1024);
}

#[test]
fn the_queue_carries_music_like_the_direct_write() {
    let data: Vec<i16> = (0..3000).map(|i| (i % 2000 - 1000) as i16 * 16).collect();
    let mut direct = sink(1, 0.5);
    track(&mut direct);
    direct.graph_mut().music_write(PLAYER, &data);
    play(&mut direct, Some(0));
    direct.render(2048);

    let mut queued = sink(1, 0.5);
    let (producer, mut consumer) = command_queue(1024);
    let mut sender = Sender::new(producer);
    assert!(sender.send(
        Command::MusicTrack {
            player: PLAYER,
            track: MusicTrack::unlooped(),
        },
        None
    ));
    assert_eq!(sender.music_write(PLAYER, &data), 3000);
    assert!(sender.send(
        Command::Music {
            when: MusicWhen::Now,
            action: MusicAction::Play { player: PLAYER },
        },
        Some(0)
    ));
    queued.graph_mut().drain(&mut consumer);
    queued.render(2048);
    assert_eq!(queued.samples, direct.samples);
    assert_eq!(queued.graph().stats().invalid, 0);
}

/// A source of a known length whose frame `n` holds `n` on the left and `-n` on the right.
struct Counting {
    at: u64,
    frames: u64,
    reads: usize,
}

impl MusicSource for Counting {
    fn read(&mut self, out: &mut [i16]) -> usize {
        self.reads += 1;
        let frames = ((out.len() / 2) as u64).min(self.frames - self.at) as usize;
        for (i, frame) in out
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .take(frames)
            .enumerate()
        {
            let n = (self.at + i as u64) as i16;
            frame[0] = n;
            frame[1] = -n;
        }
        self.at += frames as u64;
        frames
    }

    fn seek(&mut self, frame: u64) {
        self.at = frame;
    }
}

#[test]
fn a_feeder_keeps_the_ring_full_within_its_budget_and_ends_the_stream() {
    let mut sink = sink(1, 0.1); // 4800 frames
    let ring = sink.layout().music_ring_frames(PLAYER, RATE);
    let (producer, mut consumer) = command_queue(1024);
    let mut sender = Sender::new(producer);
    let mut source = Counting {
        at: 0,
        frames: 12_000,
        reads: 0,
    };
    let mut feeder = MusicFeeder::new(PLAYER, 1, ring);
    assert!(feeder.start(&mut sender, MusicTrack::unlooped()));

    // A budget of 1000 frames a call: five calls fill the ring.
    for call in 1..=4 {
        let taken = sink.graph().music_taken(PLAYER);
        assert_eq!(feeder.pump(&mut source, &mut sender, taken, 1000), 1000);
        sink.graph_mut().drain(&mut consumer);
        assert_eq!(sink.graph().music_buffered(PLAYER), call * 1000);
    }
    let taken = sink.graph().music_taken(PLAYER);
    assert_eq!(
        feeder.pump(&mut source, &mut sender, taken, 1000),
        800,
        "the ring is full"
    );
    assert_eq!(feeder.pump(&mut source, &mut sender, taken, 1000), 0);
    sink.graph_mut().drain(&mut consumer);
    assert_eq!(sink.graph().music_buffered(PLAYER), 4800);

    play(&mut sink, Some(0));
    while !feeder.ended() {
        sink.render(256);
        let taken = sink.graph().music_taken(PLAYER);
        feeder.pump(&mut source, &mut sender, taken, 4800);
        sink.graph_mut().drain(&mut consumer);
    }
    sink.render(8192);
    assert!(
        !sink.graph().music_playing(PLAYER),
        "the end was sent, so it stopped"
    );
    assert_eq!(sink.graph().music_taken(PLAYER), 12_000);
    assert_eq!(sink.graph().stats().music_underruns, 0);
    assert_eq!(sink.graph().stats().music_dropped, 0);
    assert_eq!(sink.graph().stats().invalid, 0);
    assert_eq!(sender.dropped(), 0);
    // Every frame arrived once, in order.
    let left = sink.left();
    for n in [0usize, 1, 999, 1000, 4799, 4800, 11_999] {
        assert_eq!(left[n], n as f32 / 32_768.0, "frame {n}");
    }
    assert_eq!(left[12_000], 0.0);
}

#[test]
fn a_feeder_keeps_what_a_full_queue_would_not_take() {
    let mut sink = sink(1, 0.5);
    let ring = sink.layout().music_ring_frames(PLAYER, RATE);
    // 16 records: a track command, then one write of at most 14 records of samples.
    let (producer, mut consumer) = command_queue(16);
    let mut sender = Sender::new(producer);
    let mut source = Counting {
        at: 0,
        frames: 3000,
        reads: 0,
    };
    let mut feeder = MusicFeeder::new(PLAYER, 1, ring);
    assert!(feeder.start(&mut sender, MusicTrack::unlooped()));
    let mut rounds = 0;
    while !feeder.ended() {
        let taken = sink.graph().music_taken(PLAYER);
        feeder.pump(&mut source, &mut sender, taken, 1000);
        sink.graph_mut().drain(&mut consumer);
        rounds += 1;
        assert!(rounds < 100, "the feeder stalled");
    }
    assert_eq!(sink.graph().music_buffered(PLAYER), 3000);
    assert_eq!(sender.dropped(), 0);
    assert_eq!(sink.graph().stats().invalid, 0);
    play(&mut sink, Some(0));
    sink.render(4096);
    let left = sink.left();
    assert!(
        (0..3000).all(|n| left[n] == n as f32 / 32_768.0),
        "nothing lost or doubled"
    );
}

#[test]
fn the_meter_reports_frames_taken_across_threads() {
    let mut sink = sink(1, 0.5);
    let meter = sink.graph().music_meter();
    assert_eq!(meter.taken(PLAYER), 0);
    track(&mut sink);
    sink.graph_mut().music_write(PLAYER, &level(5000));
    play(&mut sink, Some(0));
    sink.render(1024);
    assert_eq!(
        meter.taken(PLAYER),
        1024,
        "updated at the end of each block"
    );
    assert_eq!(meter.taken(MusicId(9)), 0, "an unknown player reads 0");
}

#[test]
fn bad_music_commands_are_invalid() {
    let mut sink = sink(1, 0.5);
    let other = MusicId(3);
    sink.send(
        Command::MusicTrack {
            player: other,
            track: MusicTrack::unlooped(),
        },
        None,
    );
    sink.send(Command::MusicEnd { player: other }, None);
    music(&mut sink, MusicAction::Play { player: other }, None);
    assert_eq!(sink.graph_mut().music_write(other, &level(10)), 0);
    // A loop that ends at or before its start.
    sink.send(
        Command::MusicTrack {
            player: PLAYER,
            track: MusicTrack::looped(500, 500),
        },
        None,
    );
    // A write command without its samples.
    sink.send(
        Command::MusicWrite {
            player: PLAYER,
            count: 64,
        },
        None,
    );
    sink.render(128);
    assert_eq!(sink.graph().stats().invalid, 6);
}

#[test]
fn bad_music_configs_are_refused() {
    let with = |music: MusicDesc| {
        let mut config = config(1, 0.5);
        config.music.push(music);
        config.layout()
    };
    assert!(with(MusicDesc::new("b", "music")).is_ok());
    assert_eq!(
        with(MusicDesc::new("score", "music")),
        Err(ConfigError::DuplicateMusic("score".into()))
    );
    assert_eq!(
        with(MusicDesc::new("b", "nowhere")),
        Err(ConfigError::UnknownMusicBus {
            music: "b".into(),
            bus: "nowhere".into()
        })
    );
    let bad = |music: MusicDesc| matches!(with(music), Err(ConfigError::BadValue { .. }));
    assert!(bad(MusicDesc::new("b", "music").stems(0)));
    assert!(
        bad(MusicDesc::new("b", "music").stems(33)),
        "32 stems at most"
    );
    assert!(bad(MusicDesc::new("b", "music").ring_seconds(0.0)));
    assert!(bad(MusicDesc::new("b", "music").ring_seconds(f32::NAN)));
}

#[test]
fn the_sink_describes_the_music_commands() {
    let mut sink = sink(1, 0.5);
    track(&mut sink);
    sink.send(
        Command::MusicTrack {
            player: PLAYER,
            track: MusicTrack::looped(100, 600).grid(120.0, 4, 50),
        },
        None,
    );
    play(&mut sink, None);
    music(
        &mut sink,
        MusicAction::Stop {
            player: PLAYER,
            seconds: 0.5,
            curve: FadeCurve::EqualPower,
        },
        None,
    );
    sink.send(Command::MusicEnd { player: PLAYER }, None);
    let lines = sink.describe();
    assert_eq!(
        lines[0],
        "frame 0: music 0 track, no loop, no beat grid now"
    );
    assert_eq!(
        lines[1],
        "frame 0: music 0 track, loop 100..600, 120.00 bpm in 4 from frame 50 now"
    );
    assert_eq!(lines[2], "frame 0: play music 0 now");
    assert_eq!(
        lines[3],
        "frame 0: stop music 0 over 0.500 s EqualPower now"
    );
    assert_eq!(lines[4], "frame 0: music 0 stream ends now");
}

/// Three stereo stems that never end: stem 0 plays 0.25, stem 1 0.125 and stem 2 0.5 on both
/// sides.
struct ThreeStems;

impl MusicSource for ThreeStems {
    fn read(&mut self, out: &mut [i16]) -> usize {
        for frame in out.as_chunks_mut::<6>().0 {
            *frame = [8192, 8192, 4096, 4096, HALF, HALF];
        }
        out.len() / 6
    }

    fn seek(&mut self, _frame: u64) {}
}

/// M3's demo (`DECISIONS.md`, 2026-11-12, "Track G, M3's demo: music prefill and rate on
/// filters"): a game that fills a two-second ring of three stereo stems in its first call,
/// then mutes a stem and presses Play. Filling the whole ring at once took the host's whole
/// queue (16,384 records), so the mute and the Play were dropped and the music never started.
/// The feeder now leaves room for commands and fills the rest over the next frames.
#[test]
fn a_full_prefill_leaves_room_for_the_commands_after_it() {
    let mut sink = sink(3, 2.0);
    let ring = sink.layout().music_ring_frames(PLAYER, RATE);
    assert_eq!(ring, 96_000);
    // The host's queue (`engine_host::audio_native::QUEUE_CAPACITY`).
    let (producer, mut consumer) = command_queue(16_384);
    let mut sender = Sender::new(producer);
    let mut source = ThreeStems;
    let mut feeder = MusicFeeder::new(PLAYER, 3, ring);
    assert!(feeder.start(&mut sender, MusicTrack::looped(0, 480_000)));
    let first = feeder.pump(&mut source, &mut sender, 0, ring as usize);
    assert!(first > 0, "the first call queued music");
    assert!(
        first < ring as usize,
        "but not the whole ring: {first} frames"
    );
    let music = |action| Command::Music {
        when: MusicWhen::Now,
        action,
    };
    assert!(sender.send(
        music(MusicAction::StemGain {
            player: PLAYER,
            stem: 2,
            gain: Gain::linear(0.0),
            seconds: 0.0,
            curve: FadeCurve::EqualPower,
        }),
        None
    ));
    assert!(sender.send(music(MusicAction::Play { player: PLAYER }), None));
    assert_eq!(sender.dropped(), 0);

    // A second of 60 Hz frames: the device takes 800 frames, then the game pumps again.
    sink.graph_mut().drain(&mut consumer);
    for _ in 0..60 {
        sink.render(800);
        let taken = sink.graph().music_taken(PLAYER);
        feeder.pump(&mut source, &mut sender, taken, ring as usize);
        sink.graph_mut().drain(&mut consumer);
    }
    assert!(sink.graph().music_playing(PLAYER), "the music started");
    assert_eq!(
        sink.graph().music_buffered(PLAYER),
        ring as usize,
        "the rest of the ring was filled over the next frames"
    );
    let stats = sink.graph().stats();
    assert_eq!(stats.music_underruns, 0);
    assert_eq!(stats.music_dropped, 0);
    assert_eq!(stats.dropped, 0);
    assert_eq!(stats.invalid, 0);
    assert_eq!(sender.dropped(), 0);
    // Drums and bass play; the pad stem is silent.
    let left = sink.left();
    assert!(
        left[left.len() - 800..].iter().all(|&s| s == 0.375),
        "the last frame plays 0.25 + 0.125, the muted stem left out: {}",
        left[left.len() - 1]
    );
}
