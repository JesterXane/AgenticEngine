//! Audio through `Game` and the runner (`DECISIONS.md`, 2026-11-09, "Track G wave 1, the
//! builders' questions": audio hooks into `Game` and `run`, so focus and update are automatic).
//! Native only, on a fake device; the web output waits for prototype 10.
#![cfg(not(target_arch = "wasm32"))]

use engine_audio::{
    AudioConfig, AudioState, BusDesc, BusId, Gain, PcmId, Report, Sender, Source, VoiceId,
};
use engine_host::audio_native::{
    Backend, DeviceInfo, ErrorFn, OutputError, RenderFn, StreamControl,
};
use engine_host::{AudioInfo, AudioSetup, Config, Game, GraphicsConfig, Runner};
use engine_platform::input::{ActionMap, InputFrame};
use engine_platform::viewport::{Fit, Viewport};
use engine_testkit::clock::FakeClock;
use std::cell::RefCell;
use std::rc::Rc;

const MS: u64 = 1_000_000;

#[derive(Default)]
struct Device {
    no_device: bool,
    opened: u32,
    plays: u32,
    pauses: u32,
    render: Option<RenderFn>,
}

#[derive(Clone)]
struct Fake(Rc<RefCell<Device>>);

impl Fake {
    fn new() -> Fake {
        Fake(Rc::new(RefCell::new(Device::default())))
    }

    fn pull(&self, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; 2 * frames];
        if let Some(render) = self.0.borrow_mut().render.as_mut() {
            render(&mut out);
        }
        out
    }
}

struct FakeStream(Rc<RefCell<Device>>);

impl StreamControl for FakeStream {
    fn play(&self) -> Result<(), OutputError> {
        self.0.borrow_mut().plays += 1;
        Ok(())
    }

    fn pause(&self) -> Result<(), OutputError> {
        self.0.borrow_mut().pauses += 1;
        Ok(())
    }
}

impl Backend for Fake {
    fn open(&mut self) -> Result<DeviceInfo, OutputError> {
        let mut d = self.0.borrow_mut();
        d.opened += 1;
        if d.no_device {
            return Err(OutputError("no output device".into()));
        }
        Ok(DeviceInfo {
            sample_rate: 44_100,
            buffer_range: None,
        })
    }

    fn build(
        &mut self,
        _frames: Option<u32>,
        render: RenderFn,
        _on_error: ErrorFn,
    ) -> Result<Box<dyn StreamControl>, OutputError> {
        self.0.borrow_mut().render = Some(render);
        Ok(Box::new(FakeStream(self.0.clone())))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Action {}

#[derive(Default)]
struct Listener {
    /// What `Game::audio` returns.
    setup: Option<AudioConfig>,
    sender: Option<Sender>,
    info: Option<AudioInfo>,
    started: u32,
    states: Vec<AudioState>,
    /// How many reports came, and the last one.
    reports: u32,
    report: Report,
}

impl Game for Listener {
    type Action = Action;

    fn config(&self) -> Config {
        Config {
            title: "listener".into(),
            rate_hz: 60,
            max_frame_ns: 250 * MS,
            max_steps: 8,
            fit: Fit::Fixed {
                width: 960.0,
                height: 540.0,
                max_scale: 4.0,
            },
            wheel_line_px: 40.0,
            graphics: GraphicsConfig::default(),
        }
    }

    fn bind(&self, _map: &mut ActionMap<Action>) {}

    fn step(&mut self, _input: &InputFrame<Action>) {}

    fn draw(&mut self, _alpha: f64, _viewport: &Viewport) {}

    fn focus_changed(&mut self, _focused: bool) {}

    fn audio(&self) -> Option<AudioSetup> {
        self.setup.clone().map(|config| AudioSetup {
            pcm: vec![vec![1.0; 48_000]],
            ..AudioSetup::new(config)
        })
    }

    fn audio_started(&mut self, sender: Sender, info: AudioInfo) {
        self.started += 1;
        self.sender = Some(sender);
        self.info = Some(info);
    }

    fn audio_state_changed(&mut self, state: AudioState) {
        self.states.push(state);
    }

    fn audio_report(&mut self, report: &Report) {
        self.reports += 1;
        self.report = report.clone();
    }
}

fn with_audio() -> Listener {
    Listener {
        setup: Some(AudioConfig::new(vec![BusDesc::root("master")])),
        ..Listener::default()
    }
}

fn runner(game: Listener) -> Runner<Listener, FakeClock> {
    Runner::new(game, FakeClock::new(1_000 * MS), 1280, 720)
}

#[test]
fn a_game_without_audio_opens_no_device() {
    let fake = Fake::new();
    let mut runner = runner(Listener::default());
    runner.start_audio_with(fake.clone());
    assert_eq!(fake.0.borrow().opened, 0);
    assert_eq!(runner.game().started, 0);
    assert_eq!(runner.audio_state(), None);
}

#[test]
fn the_game_gets_its_sender_the_output_info_and_the_state() {
    let fake = Fake::new();
    let mut runner = runner(with_audio());
    runner.start_audio_with(fake.clone());
    let game = runner.game();
    assert_eq!(game.started, 1);
    assert_eq!(
        game.info,
        Some(AudioInfo {
            sample_rate: Some(44_100),
            buffer_frames: Some(256),
        })
    );
    assert_eq!(game.states, [AudioState::Running]);
    assert_eq!(runner.audio_state(), Some(AudioState::Running));
}

#[test]
fn the_game_plays_through_its_sender() {
    let fake = Fake::new();
    let mut runner = runner(with_audio());
    runner.start_audio_with(fake.clone());
    let sender = runner.game_mut().sender.as_mut().unwrap();
    sender.play_panned(
        Source::Pcm { buffer: PcmId(0) },
        BusId(0),
        Gain::linear(0.5),
        0.0,
        Some(0),
    );
    assert_eq!(fake.pull(128)[0], 0.5);
}

#[test]
fn focus_and_frames_drive_the_output() {
    let fake = Fake::new();
    let mut runner = runner(with_audio());
    runner.start_audio_with(fake.clone());
    runner.set_focused(false);
    fake.pull(512); // the fade to silence
    runner.frame();
    assert_eq!(
        fake.0.borrow().pauses,
        1,
        "a frame after the fade pauses the stream"
    );
    runner.set_focused(true);
    assert_eq!(fake.0.borrow().plays, 2, "the start, then the resume");
    assert_eq!(
        runner.game().states,
        [AudioState::Running],
        "no change to report"
    );
}

#[test]
fn audio_started_while_unfocused_starts_faded_out() {
    let fake = Fake::new();
    let mut runner = runner(with_audio());
    runner.set_focused(false);
    runner.start_audio_with(fake.clone());
    let out = fake.pull(512);
    assert_eq!(out[2 * 300], 0.0, "silent while unfocused");
    runner.frame();
    assert_eq!(fake.0.borrow().pauses, 1);
}

#[test]
fn no_device_is_reported_as_failed() {
    let fake = Fake::new();
    fake.0.borrow_mut().no_device = true;
    let mut runner = runner(with_audio());
    runner.start_audio_with(fake);
    let game = runner.game();
    assert_eq!(game.started, 1, "the sender still works, silently");
    assert_eq!(
        game.info,
        Some(AudioInfo {
            sample_rate: None,
            buffer_frames: None,
        })
    );
    assert_eq!(game.states, [AudioState::Failed]);
    runner.set_focused(false);
    runner.frame();
    assert_eq!(runner.game().states, [AudioState::Failed]);
}

#[test]
fn an_invalid_config_is_reported_as_failed() {
    let fake = Fake::new();
    let mut runner = runner(Listener {
        setup: Some(AudioConfig::new(vec![])),
        ..Listener::default()
    });
    runner.start_audio_with(fake.clone());
    assert_eq!(fake.0.borrow().opened, 0);
    assert_eq!(runner.game().started, 0);
    assert_eq!(runner.game().states, [AudioState::Failed]);
}

#[test]
fn audio_starts_once() {
    let fake = Fake::new();
    let mut runner = runner(with_audio());
    runner.start_audio_with(fake.clone());
    runner.start_audio_with(fake.clone());
    assert_eq!(fake.0.borrow().opened, 1);
    assert_eq!(runner.game().started, 1);
}

// ---- The report back (`DECISIONS.md`, 2026-11-11, "Track G, M3 audio parts C and E as
// built, and the shipped format": a small per-frame report through the host) ----

#[test]
fn the_game_gets_a_report_each_frame() {
    let fake = Fake::new();
    let mut runner = runner(with_audio());
    runner.start_audio_with(fake.clone());
    runner.frame();
    assert_eq!(runner.game().reports, 1);
    assert_eq!(runner.game().report.frame, 0, "nothing rendered yet");

    // One voice that plays, and one whose buffer doesn't exist.
    let sender = runner.game_mut().sender.as_mut().unwrap();
    let playing = sender.play(
        Source::Pcm { buffer: PcmId(0) },
        BusId(0),
        Gain::UNITY,
        None,
    );
    let refused = sender.play(
        Source::Pcm { buffer: PcmId(9) },
        BusId(0),
        Gain::UNITY,
        None,
    );
    assert_eq!((playing, refused), (VoiceId(1), VoiceId(2)));
    fake.pull(256);
    runner.frame();
    let game = runner.game();
    assert_eq!(game.reports, 2);
    assert_eq!(game.report.frame, 256);
    assert_eq!(game.report.stats.invalid, 1);
    assert_eq!(
        game.report.ended,
        [refused],
        "the refused voice is reported as ended"
    );
    assert!(game.report.music_taken.is_empty(), "no music players");

    // The next frame's report holds only what ended since.
    fake.pull(256);
    runner.frame();
    assert!(runner.game().report.ended.is_empty());
    assert_eq!(runner.game().report.frame, 512);

    // The playing voice is stopped: its end arrives once its ramp has played.
    let sender = runner.game_mut().sender.as_mut().unwrap();
    sender.send(engine_audio::Command::Stop { voice: playing }, None);
    fake.pull(512);
    runner.frame();
    assert_eq!(runner.game().report.ended, [playing]);
}

#[test]
fn a_failed_output_sends_no_reports() {
    let fake = Fake::new();
    fake.0.borrow_mut().no_device = true;
    let mut runner = runner(with_audio());
    runner.start_audio_with(fake);
    runner.frame();
    runner.frame();
    assert_eq!(runner.game().reports, 0);
}

// ---- The hookup for loading and music (`DECISIONS.md`, 2026-11-11, same row: "a larger
// command queue in the host, sized at the hookup") ----

#[test]
fn the_queue_takes_a_large_load_in_one_frame() {
    use engine_host::audio_native::QUEUE_CAPACITY;
    // 16,384 records: a megabyte, and room for over half a million samples at once.
    assert_eq!(QUEUE_CAPACITY, 16_384);
    let mut config = AudioConfig::new(vec![BusDesc::root("master")]);
    config.pcm_arena_bytes = 2 * 300_000;
    let fake = Fake::new();
    let mut runner = runner(Listener {
        setup: Some(config),
        ..Listener::default()
    });
    runner.start_audio_with(fake.clone());
    let samples = vec![8192i16; 300_000];
    // Buffer 0 is the game's start-up buffer; the load takes the next id.
    let buffer = PcmId(1);
    let sender = runner.game_mut().sender.as_mut().unwrap();
    assert!(sender.pcm_reserve(buffer, 300_000, 1));
    assert_eq!(
        sender.pcm_write(buffer, 0, &samples),
        300_000,
        "all in one call"
    );
    assert!(sender.pcm_ready(buffer));
    sender.play(Source::Pcm { buffer }, BusId(0), Gain::UNITY, None);
    let out = fake.pull(256);
    assert_eq!(out[0], 0.25);
    assert_eq!(sender_dropped(&mut runner), 0);
    runner.frame();
    let report = &runner.game().report;
    assert_eq!((report.stats.invalid, report.stats.pcm_refused), (0, 0));
}

fn sender_dropped(runner: &mut Runner<Listener, FakeClock>) -> u64 {
    runner.game_mut().sender.as_mut().unwrap().dropped()
}

/// Music that is a steady level on both sides, for ever.
struct Level;

impl engine_audio::MusicSource for Level {
    fn read(&mut self, out: &mut [i16]) -> usize {
        out.fill(8192);
        out.len() / 2
    }

    fn seek(&mut self, _frame: u64) {}
}

#[test]
fn a_game_feeds_music_from_the_reports_frames_taken() {
    use engine_audio::{
        Command, MusicAction, MusicDesc, MusicFeeder, MusicId, MusicTrack, MusicWhen,
    };
    let mut config = AudioConfig::new(vec![BusDesc::root("master")]);
    config.music = vec![MusicDesc::new("score", "master").ring_seconds(0.25)];
    let player = MusicId(0);
    // The fake device runs at 44.1 kHz: the game sizes its feeder from the rate it was told.
    let ring = config.layout().unwrap().music_ring_frames(player, 44_100);
    assert_eq!(ring, 11_025);
    let fake = Fake::new();
    let mut runner = runner(Listener {
        setup: Some(config),
        ..Listener::default()
    });
    runner.start_audio_with(fake.clone());
    assert_eq!(runner.game().info.unwrap().sample_rate, Some(44_100));

    let mut feeder = MusicFeeder::new(player, 1, ring);
    let mut source = Level;
    let sender = runner.game_mut().sender.as_mut().unwrap();
    assert!(feeder.start(sender, MusicTrack::unlooped()));
    feeder.pump(&mut source, sender, 0, 8192);
    sender.send(
        Command::Music {
            when: MusicWhen::Now,
            action: MusicAction::Play { player },
        },
        None,
    );
    let mut last = Vec::new();
    for _ in 0..60 {
        // One 60 Hz frame of audio, then the game's frame: the report, then more music.
        last = fake.pull(735);
        runner.frame();
        let taken = runner.game().report.taken(player);
        let sender = runner.game_mut().sender.as_mut().unwrap();
        feeder.pump(&mut source, sender, taken, 4096);
    }
    let report = &runner.game().report;
    assert_eq!(report.stats.music_underruns, 0, "the ring never ran dry");
    assert_eq!(report.stats.music_dropped, 0, "and never overflowed");
    assert_eq!(report.stats.invalid, 0);
    assert!(
        report.taken(player) > 40_000,
        "{} frames played",
        report.taken(player)
    );
    assert!(last.iter().all(|&s| s == 0.25), "the music is playing");
    assert_eq!(sender_dropped(&mut runner), 0);
}

/// Three stereo stems for ever: 0.25, 0.125 and 0.5 on both sides.
struct ThreeStems;

impl engine_audio::MusicSource for ThreeStems {
    fn read(&mut self, out: &mut [i16]) -> usize {
        for frame in out.as_chunks_mut::<6>().0 {
            *frame = [8192, 8192, 4096, 4096, 16_384, 16_384];
        }
        out.len() / 6
    }

    fn seek(&mut self, _frame: u64) {}
}

/// M3's demo through the host (`DECISIONS.md`, 2026-11-12, "Track G, M3's demo: music prefill
/// and rate on filters"): the whole two-second ring of three stereo stems asked for in the
/// first call, then a stem muted and Play. The mute and the Play must not be dropped.
#[test]
fn a_full_music_prefill_leaves_room_for_the_commands_after_it() {
    use engine_audio::{
        Command, FadeCurve, MusicAction, MusicDesc, MusicFeeder, MusicId, MusicTrack, MusicWhen,
    };
    let mut config = AudioConfig::new(vec![BusDesc::root("master")]);
    config.music = vec![MusicDesc::new("score", "master").stems(3)];
    let player = MusicId(0);
    let ring = config.layout().unwrap().music_ring_frames(player, 44_100);
    assert_eq!(ring, 88_200);
    let fake = Fake::new();
    let mut runner = runner(Listener {
        setup: Some(config),
        ..Listener::default()
    });
    runner.start_audio_with(fake.clone());

    let mut feeder = MusicFeeder::new(player, 3, ring);
    let mut source = ThreeStems;
    let sender = runner.game_mut().sender.as_mut().unwrap();
    assert!(feeder.start(sender, MusicTrack::looped(0, 441_000)));
    let first = feeder.pump(&mut source, sender, 0, ring as usize);
    assert!(first > 0 && first < ring as usize, "{first} frames first");
    let music = |action| Command::Music {
        when: MusicWhen::Now,
        action,
    };
    let mute = MusicAction::StemGain {
        player,
        stem: 2,
        gain: Gain::linear(0.0),
        seconds: 0.0,
        curve: FadeCurve::EqualPower,
    };
    assert!(sender.send(music(mute), None), "the mute was taken");
    assert!(
        sender.send(music(MusicAction::Play { player }), None),
        "the Play was taken"
    );
    let mut last = Vec::new();
    for _ in 0..60 {
        last = fake.pull(735);
        runner.frame();
        let taken = runner.game().report.taken(player);
        let sender = runner.game_mut().sender.as_mut().unwrap();
        feeder.pump(&mut source, sender, taken, ring as usize);
    }
    let report = &runner.game().report;
    assert_eq!(report.stats.music_underruns, 0);
    assert_eq!(report.stats.music_dropped, 0);
    assert_eq!(report.stats.dropped, 0);
    assert_eq!(report.stats.invalid, 0);
    assert!(
        last.iter().all(|&s| s == 0.375),
        "the music started, its third stem muted: {}",
        last[last.len() - 1]
    );
    assert_eq!(sender_dropped(&mut runner), 0);
}

/// A 16-bit PCM WAV file of mono samples.
fn mono_wav(rate: u32, samples: &[i16]) -> Vec<u8> {
    let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    let mut out = b"RIFF".to_vec();
    out.extend((36 + data.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes()); // plain PCM
    out.extend(1u16.to_le_bytes()); // one channel
    out.extend(rate.to_le_bytes());
    out.extend((rate * 2).to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    out
}

/// The sound loader through the host's queue (`DECISIONS.md`, 2026-11-12, "Track G, choices
/// revisited in the M9, M3 and M13 demos", M3 loader headroom): a load bigger than the queue,
/// then a command in the same frame. The command must not be dropped, and the sound still
/// loads whole over the next frames.
#[test]
fn a_big_sound_load_leaves_room_for_the_commands_after_it() {
    use engine_audio::Command;
    use engine_host::audio_load::{LoadDone, SoundLoader};
    let mut config = AudioConfig::new(vec![BusDesc::root("master")]);
    config.pcm_arena_bytes = 2 * 700_000;
    let fake = Fake::new();
    let mut runner = runner(Listener {
        setup: Some(config),
        ..Listener::default()
    });
    runner.start_audio_with(fake.clone());
    // 600,000 samples: more than the 16,384-record queue holds (about 508,000).
    let samples = vec![8192i16; 600_000];
    let buffer = PcmId(1);
    let mut loader = SoundLoader::new(44_100);
    loader.load(buffer, mono_wav(44_100, &samples));
    let sender = runner.game_mut().sender.as_mut().unwrap();
    // The first call reads the file; the next sends as much as it may.
    assert!(loader.pump(sender, usize::MAX).is_empty());
    assert!(
        loader.pump(sender, usize::MAX).is_empty(),
        "too big for one frame"
    );
    // A command in the same frame.
    assert!(
        sender.send(
            Command::BusGain {
                bus: BusId(0),
                gain: Gain::UNITY
            },
            None
        ),
        "the command after the load was dropped"
    );
    let mut done = Vec::new();
    for _ in 0..10 {
        fake.pull(735);
        runner.frame();
        let sender = runner.game_mut().sender.as_mut().unwrap();
        done.extend(loader.pump(sender, usize::MAX));
        if !done.is_empty() {
            break;
        }
    }
    assert_eq!(
        done,
        [LoadDone::Loaded {
            buffer,
            frames: 600_000,
            channels: 1
        }]
    );
    let sender = runner.game_mut().sender.as_mut().unwrap();
    sender.play(Source::Pcm { buffer }, BusId(0), Gain::UNITY, None);
    let out = fake.pull(256);
    // It starts at the graph's next block, part way into this pull.
    assert!(
        out.iter().all(|&s| s == 0.0 || s == 0.25),
        "the loaded sound plays"
    );
    assert_eq!(out[out.len() - 1], 0.25, "the loaded sound plays");
    runner.frame();
    let report = &runner.game().report;
    assert_eq!(
        (
            report.stats.invalid,
            report.stats.pcm_refused,
            report.stats.dropped
        ),
        (0, 0, 0)
    );
    assert_eq!(sender_dropped(&mut runner), 0);
}

/// Track A step 4 (`DECISIONS.md`, 2026-11-17): F4's pause pauses the game's audio as losing
/// focus does, and keeps it paused through a focus change; F4 again resumes it.
#[cfg(feature = "debug-view")]
#[test]
fn f4s_pause_pauses_the_audio_and_holds_it_through_focus() {
    use engine_platform::input::{InputEvent, Key};
    let f4 = |runner: &mut Runner<Listener, FakeClock>| {
        runner.handle(InputEvent::KeyDown {
            key: Key::F4,
            repeat: false,
        });
        runner.handle(InputEvent::KeyUp { key: Key::F4 });
    };
    let fake = Fake::new();
    let mut runner = runner(with_audio());
    runner.start_audio_with(fake.clone());
    f4(&mut runner);
    fake.pull(512); // the fade to silence
    runner.frame();
    assert_eq!(fake.0.borrow().pauses, 1, "paused after the fade");
    runner.set_focused(false);
    runner.set_focused(true);
    assert_eq!(fake.0.borrow().plays, 1, "focus back, still paused by F4");
    f4(&mut runner);
    assert_eq!(fake.0.borrow().plays, 2, "the start, then F4's resume");
}
