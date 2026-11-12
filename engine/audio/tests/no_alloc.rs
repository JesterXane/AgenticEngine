//! The render path never allocates: pushing commands, draining them and rendering, with voice
//! stealing, snapshots and the compressor all running (step 6). A counting global allocator
//! counts allocations on this thread while the check is on.

use engine_audio::{
    AudioConfig, BusDesc, Command, CompressorDesc, Gain, Graph, Sender, SnapshotDesc, Source,
    command_queue,
};
use engine_core::ease::Ease;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

struct Counting;

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    static COUNT: Cell<u64> = const { Cell::new(0) };
}

fn note() {
    // `try_with`: thread-locals may be gone while a thread shuts down.
    let _ = ON.try_with(|on| {
        if on.get() {
            let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        }
    });
}

// SAFETY: every call is forwarded unchanged to the system allocator; counting touches only
// const-initialized thread-locals, which never allocate.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note();
        // SAFETY: the caller upholds `alloc`'s contract, passed straight through.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note();
        // SAFETY: as above.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note();
        // SAFETY: as above.
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        note();
        // SAFETY: as above.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn counted(f: impl FnOnce()) -> u64 {
    COUNT.with(|c| c.set(0));
    ON.with(|on| on.set(true));
    f();
    ON.with(|on| on.set(false));
    COUNT.with(|c| c.get())
}

#[test]
fn pushing_draining_and_rendering_never_allocate() {
    let mut config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("verb", "master"),
        BusDesc::child("music", "master")
            .compressor(CompressorDesc::new(-20.0, 4.0, 6.0, 0.01, 0.1, 0.0).keyed_by("sfx")),
        BusDesc::child("sfx", "master").send("verb", Gain::db(-6.0)),
    ]);
    config.voice_cap = 4;
    config.snapshots = vec![
        SnapshotDesc::new("duck").bus_gain("music", Gain::db(-12.0)),
        SnapshotDesc::new("open").bus_gain("music", Gain::UNITY),
    ];
    let mut graph = Graph::new(&config, 48_000).unwrap();
    let layout = graph.layout().clone();
    let music = layout.bus("music").unwrap();
    let sfx = layout.bus("sfx").unwrap();
    let duck = layout.snapshot("duck").unwrap();
    let open = layout.snapshot("open").unwrap();
    let pcm = graph.add_pcm(vec![0.5; 2000]);
    let (producer, mut consumer) = command_queue(256);
    let mut sender = Sender::new(producer);
    let mut out = vec![0.0f32; 2 * 441];

    let pushes = counted(|| {
        sender.play(Source::Sine { hz: 220.0 }, music, Gain::UNITY, Some(0));
        for i in 0..12u64 {
            sender.play(
                Source::Noise { seed: i },
                sfx,
                Gain::linear(0.1),
                Some(i * 300),
            );
            sender.play(
                Source::Pcm { buffer: pcm },
                sfx,
                Gain::linear(0.2),
                Some(i * 450),
            );
        }
        let snap = |snapshot, curve| Command::Snapshot {
            snapshot,
            seconds: 0.05,
            curve,
        };
        sender.send(snap(duck, Ease::InOutSine), Some(1000));
        sender.send(snap(open, Ease::Linear), Some(2500));
        sender.send(
            Command::BusMute {
                bus: sfx,
                muted: true,
            },
            Some(9000),
        );
    });
    assert_eq!(pushes, 0, "pushing allocated");

    let rendering = counted(|| {
        for _ in 0..100 {
            graph.drain(&mut consumer);
            graph.render(&mut out);
        }
    });
    assert_eq!(rendering, 0, "the render path allocated");
    assert!(graph.stats().stolen > 0, "stealing ran");
    assert_eq!(sender.dropped(), 0);
}

/// Part C step 1: stereo buffers, fractional rates and rate changes stay allocation-free.
#[test]
fn stereo_voices_and_playback_rates_never_allocate() {
    let config = AudioConfig::new(vec![BusDesc::root("master")]);
    let mut graph = Graph::new(&config, 48_000).unwrap();
    let master = graph.layout().root();
    let mono = graph.add_pcm(vec![0.25; 4000]);
    let stereo = graph.add_pcm_stereo(vec![0.25; 8000]);
    let (producer, mut consumer) = command_queue(256);
    let mut sender = Sender::new(producer);
    let mut out = vec![0.0f32; 2 * 441];

    let pushes = counted(|| {
        for (i, buffer) in [mono, stereo, mono, stereo].into_iter().enumerate() {
            let at = Some(i as u64 * 500);
            let voice = sender.play_panned(
                Source::Pcm { buffer },
                master,
                Gain::linear(0.2),
                i as f32 / 2.0 - 1.0,
                at,
            );
            sender.send(
                Command::VoiceRate {
                    voice,
                    rate: 0.37 + i as f32 * 0.5,
                },
                at,
            );
            sender.send(
                Command::VoiceRate { voice, rate: 1.9 },
                Some(i as u64 * 500 + 700),
            );
            sender.send(
                Command::VoicePan { voice, pan: 0.5 },
                Some(i as u64 * 500 + 900),
            );
        }
    });
    assert_eq!(pushes, 0, "pushing allocated");

    let rendering = counted(|| {
        for _ in 0..20 {
            graph.drain(&mut consumer);
            graph.render(&mut out);
        }
    });
    assert_eq!(rendering, 0, "the render path allocated");
    assert_eq!(graph.stats().invalid, 0);
    assert_eq!(sender.dropped(), 0);
}

/// Part C step 2: loading PCM into the arena through the queue, playing it and freeing it
/// stay allocation-free.
#[test]
fn loading_playing_and_freeing_arena_pcm_never_allocate() {
    let mut config = AudioConfig::new(vec![BusDesc::root("master")]);
    config.pcm_arena_bytes = 2 * 20_000;
    config.pcm_buffers = 8;
    let mut graph = Graph::new(&config, 48_000).unwrap();
    let master = graph.layout().root();
    let (producer, mut consumer) = command_queue(1024);
    let mut sender = Sender::new(producer);
    let mut out = vec![0.0f32; 2 * 441];
    let data: Vec<i16> = (0..6000).map(|i| (i % 2000) as i16).collect();

    let allocations = counted(|| {
        for round in 0..6u32 {
            let buffer = engine_audio::PcmId(round % 3);
            let channels = 1 + (round % 2) as u8;
            sender.pcm_reserve(buffer, 6000 / channels as u32, channels);
            let mut sent = 0;
            while sent < data.len() {
                sent += sender.pcm_write(buffer, sent as u32, &data[sent..]);
                graph.drain(&mut consumer);
            }
            sender.pcm_ready(buffer);
            let voice = sender.play(Source::Pcm { buffer }, master, Gain::linear(0.1), None);
            sender.send(Command::VoiceRate { voice, rate: 1.7 }, None);
            for _ in 0..3 {
                graph.drain(&mut consumer);
                graph.render(&mut out);
            }
            // Freed while it still plays: its voice ramps out, then the space returns.
            sender.pcm_free(buffer);
            for _ in 0..3 {
                graph.drain(&mut consumer);
                graph.render(&mut out);
            }
        }
    });
    assert_eq!(allocations, 0, "the PCM path allocated");
    assert_eq!(graph.stats().invalid, 0);
    assert_eq!(graph.stats().pcm_refused, 0);
    assert_eq!(graph.pcm_arena_free(), 20_000);
    assert_eq!(sender.dropped(), 0);
}

/// Part C step 3: synth patch voices (oscillators, noise, filters, automation and an LFO)
/// start, play, end and are stolen without allocating.
#[test]
fn patch_voices_never_allocate() {
    use engine_audio::{Filter, FilterKind, Layer, Lfo, LfoTarget, Param, Patch, Wave};
    let mut config = AudioConfig::new(vec![BusDesc::root("master")]);
    config.voice_cap = 3;
    config.patches = vec![
        Patch::new("blip")
            .layer(
                Layer::wave(
                    Wave::Saw,
                    Param::constant(300.0).exponential_to(900.0, 0.01),
                )
                .filter(Filter::new(
                    FilterKind::Lowpass,
                    Param::constant(4000.0).linear_to(500.0, 0.02),
                    Param::constant(1.0),
                ))
                .lfo(Lfo {
                    wave: Wave::Square,
                    hz: 30.0,
                    depth: 0.5,
                    target: LfoTarget::Gain,
                }),
            )
            .layer(Layer::noise_at(Param::constant(0.5)).gain(Param::constant(0.2)))
            .gain(
                Param::constant(0.0)
                    .linear_to(0.5, 0.002)
                    .target(0.004, 0.1, 0.003),
            )
            .seconds(0.02),
        Patch::new("held").layer(Layer::wave(Wave::Triangle, Param::constant(110.0))),
    ];
    let mut graph = Graph::new(&config, 48_000).unwrap();
    let layout = graph.layout().clone();
    let master = layout.root();
    let blip = layout.patch("blip").unwrap();
    let held = layout.patch("held").unwrap();
    let (producer, mut consumer) = command_queue(256);
    let mut sender = Sender::new(producer);
    let mut out = vec![0.0f32; 2 * 441];

    let allocations = counted(|| {
        sender.play(
            Source::Patch {
                patch: held,
                seed: 0,
            },
            master,
            Gain::linear(0.1),
            Some(0),
        );
        for i in 0..12u64 {
            let voice = sender.play(
                Source::Patch {
                    patch: blip,
                    seed: i,
                },
                master,
                Gain::linear(0.2),
                Some(i * 300),
            );
            sender.send(
                Command::VoiceRate {
                    voice,
                    rate: 0.5 + i as f32 * 0.1,
                },
                Some(i * 300),
            );
        }
        for _ in 0..20 {
            graph.drain(&mut consumer);
            graph.render(&mut out);
        }
    });
    assert_eq!(allocations, 0, "patch voices allocated");
    assert!(graph.stats().stolen > 0, "stealing ran");
    assert_eq!(graph.stats().invalid, 0);
    assert_eq!(sender.dropped(), 0);
}

/// Part C step 6: feeding a music player's ring through the queue, playing it through an
/// underrun, stopping it and starting a new track stay allocation-free on the graph's side.
#[test]
fn music_streams_never_allocate() {
    use engine_audio::{FadeCurve, MusicAction, MusicDesc, MusicId, MusicTrack, MusicWhen};
    let mut config = AudioConfig::new(vec![BusDesc::root("master")]);
    config.music = vec![
        MusicDesc::new("score", "master")
            .stems(2)
            .ring_seconds(0.05),
    ];
    let mut graph = Graph::new(&config, 48_000).unwrap();
    let player = MusicId(0);
    let (producer, mut consumer) = command_queue(1024);
    let mut sender = Sender::new(producer);
    let mut out = vec![0.0f32; 2 * 441];
    let frames: Vec<i16> = (0..4 * 1000).map(|i| (i % 3000) as i16).collect();
    let music = |action| Command::Music {
        when: MusicWhen::Now,
        action,
    };

    let allocations = counted(|| {
        for round in 0..4 {
            sender.send(
                Command::MusicTrack {
                    player,
                    track: MusicTrack::looped(0, 700).grid(120.0, 4, 0),
                },
                None,
            );
            sender.music_write(player, &frames);
            sender.send(music(MusicAction::Play { player }), None);
            for _ in 0..5 {
                graph.drain(&mut consumer);
                graph.render(&mut out);
            }
            if round % 2 == 0 {
                sender.music_write(player, &frames);
                sender.send(Command::MusicEnd { player }, None);
            } else {
                sender.send(
                    music(MusicAction::Stop {
                        player,
                        seconds: 0.01,
                        curve: FadeCurve::EqualPower,
                    }),
                    None,
                );
            }
            for _ in 0..5 {
                graph.drain(&mut consumer);
                graph.render(&mut out);
            }
        }
    });
    assert_eq!(allocations, 0, "the music path allocated");
    assert!(graph.stats().music_underruns > 0, "an underrun ran");
    assert_eq!(graph.stats().invalid, 0);
    assert_eq!(sender.dropped(), 0);
}

/// Part B step 7: stem and player fades, and commands waiting on a beat, a bar and a loop's
/// end, stay allocation-free.
#[test]
fn quantized_music_commands_and_fades_never_allocate() {
    use engine_audio::{FadeCurve, MusicAction, MusicDesc, MusicId, MusicTrack, MusicWhen};
    let mut config = AudioConfig::new(vec![BusDesc::root("master")]);
    config.music = vec![
        MusicDesc::new("a", "master").stems(2).ring_seconds(0.5),
        MusicDesc::new("b", "master").ring_seconds(0.5),
    ];
    let mut graph = Graph::new(&config, 48_000).unwrap();
    let (a, b) = (MusicId(0), MusicId(1));
    let (producer, mut consumer) = command_queue(2048);
    let mut sender = Sender::new(producer);
    let mut out = vec![0.0f32; 2 * 441];
    let frames: Vec<i16> = (0..4 * 6000).map(|i| (i % 3000) as i16).collect();

    let allocations = counted(|| {
        // A beat every 500 frames, bars of two, looping every 2000.
        let bpm = 60.0 * 48_000.0 / 500.0;
        sender.send(
            Command::MusicTrack {
                player: a,
                track: MusicTrack::looped(0, 2000).grid(bpm, 2, 0),
            },
            None,
        );
        sender.music_write(a, &frames);
        sender.send(
            Command::MusicTrack {
                player: b,
                track: MusicTrack::unlooped(),
            },
            None,
        );
        sender.music_write(b, &frames[..8000]);
        let play = |player| MusicAction::Play { player };
        let fade = |player, to: f32| MusicAction::Gain {
            player,
            gain: Gain::linear(to),
            seconds: 0.01,
            curve: FadeCurve::EqualPower,
        };
        let stem = MusicAction::StemGain {
            player: a,
            stem: 1,
            gain: Gain::SILENT,
            seconds: 0.02,
            curve: FadeCurve::Linear,
        };
        let mut send = |when, action, at| sender.send(Command::Music { when, action }, Some(at));
        send(MusicWhen::Now, play(a), 0);
        send(MusicWhen::Beat(a), stem, 10);
        send(MusicWhen::Bar(a), play(b), 20);
        send(MusicWhen::Bar(a), fade(a, 0.0), 20);
        send(MusicWhen::End(a), fade(a, 1.0), 1200);
        send(MusicWhen::End(b), fade(b, 0.5), 1500);
        for _ in 0..12 {
            graph.drain(&mut consumer);
            graph.render(&mut out);
        }
    });
    assert_eq!(allocations, 0, "the music player allocated");
    assert!(graph.music_playing(b), "the bar came");
    assert_eq!(graph.stats().invalid, 0);
    assert_eq!(graph.stats().dropped, 0);
    assert_eq!(sender.dropped(), 0);
}

/// Part E step 9: a spatializer's updates and the voice low-pass stay allocation-free once
/// its voices are tracked.
#[test]
fn spatializer_updates_and_voice_low_passes_never_allocate() {
    use engine_audio::{Emitter, Listener, SpatialSettings, Spatializer};
    let config = AudioConfig::new(vec![BusDesc::root("master")]);
    let mut graph = Graph::new(&config, 48_000).unwrap();
    let master = graph.layout().root();
    let (producer, mut consumer) = command_queue(256);
    let mut sender = Sender::new(producer);
    let mut out = vec![0.0f32; 2 * 441];
    let mut spatializer = Spatializer::new(SpatialSettings::default());
    // Tracking a voice grows the helper's list: that is setup, not the frame loop.
    for i in 0..4u64 {
        let emitter = Emitter::at([i as f32 - 2.0, 0.0, 3.0]);
        let source = Source::Noise { seed: i };
        spatializer.play(
            &mut sender,
            source,
            master,
            Gain::linear(0.2),
            emitter,
            None,
        );
    }

    let allocations = counted(|| {
        for step in 0..40 {
            let turn = step as f32 * 0.2;
            spatializer.set_listener(Listener::new(
                [turn, 0.0, 0.0],
                [turn - 4.0, 0.0, -1.0],
                [0.0, 1.0, 0.0],
            ));
            spatializer.update(&mut sender);
            graph.drain(&mut consumer);
            graph.render(&mut out);
        }
    });
    assert_eq!(allocations, 0, "the spatializer or the low-pass allocated");
    assert_eq!(graph.stats().invalid, 0);
    assert_eq!(sender.dropped(), 0);
}

/// Looping buffer voices, mono and stereo, at rates that cross the seam between samples,
/// stay allocation-free.
#[test]
fn looping_pcm_voices_never_allocate() {
    let config = AudioConfig::new(vec![BusDesc::root("master")]);
    let mut graph = Graph::new(&config, 48_000).unwrap();
    let master = graph.layout().root();
    let mono = graph.add_pcm(vec![0.25; 301]);
    let stereo = graph.add_pcm_stereo(vec![0.25; 2 * 97]);
    let (producer, mut consumer) = command_queue(256);
    let mut sender = Sender::new(producer);
    let mut out = vec![0.0f32; 2 * 441];

    let allocations = counted(|| {
        for (i, buffer) in [mono, stereo, mono, stereo].into_iter().enumerate() {
            let source = Source::PcmLoop { buffer };
            let voice = sender.play(source, master, Gain::linear(0.2), Some(0));
            let rate = 0.31 + i as f32 * 0.77;
            sender.send(Command::VoiceRate { voice, rate }, Some(0));
            sender.send(Command::VoiceRate { voice, rate: 211.3 }, Some(3000));
            sender.send(Command::Stop { voice }, Some(6000 + i as u64 * 100));
        }
        for _ in 0..20 {
            graph.drain(&mut consumer);
            graph.render(&mut out);
        }
    });
    assert_eq!(allocations, 0, "looping voices allocated");
    assert_eq!(graph.voices(), 0, "all stopped");
    assert_eq!(graph.stats().invalid, 0);
    assert_eq!(sender.dropped(), 0);
}

/// The report back: writing it on the audio side and reading it into a kept report never
/// allocate once the report's lists have grown.
#[test]
fn reports_never_allocate() {
    use engine_audio::{PcmId, Report, report_channel};
    let config = AudioConfig::new(vec![BusDesc::root("master")]);
    let mut graph = Graph::new(&config, 48_000).unwrap();
    let master = graph.layout().root();
    let (producer, mut consumer) = command_queue(256);
    let mut sender = Sender::new(producer);
    let (mut writer, mut reader) = report_channel(0);
    let mut out = vec![0.0f32; 2 * 441];
    let mut report = Report::default();
    // Let the kept report's list grow once.
    report.ended.reserve(64);

    let mut ended = 0;
    let allocations = counted(|| {
        for round in 0..30u32 {
            // A voice that is refused, and one that plays out.
            sender.play(Source::Pcm { buffer: PcmId(9) }, master, Gain::UNITY, None);
            let voice = sender.play(Source::Sine { hz: 300.0 }, master, Gain::UNITY, None);
            sender.send(Command::Stop { voice }, None);
            graph.drain(&mut consumer);
            graph.render(&mut out);
            graph.report(&mut writer);
            if round % 3 == 0 {
                reader.read(&mut report);
                ended += report.ended.len();
            }
        }
        reader.read(&mut report);
        ended += report.ended.len();
    });
    assert_eq!(allocations, 0, "reporting allocated");
    assert!(ended >= 58, "{ended} voices reported ended");
    assert_eq!(report.stats.invalid, 30);
    assert_eq!(report.ended_lost, 0);
}

/// The worklet's side of the two messages: taking a posted batch, and filling and writing the
/// report into kept memory, never allocate.
#[test]
fn receiving_a_batch_and_writing_the_report_never_allocate() {
    use engine_audio::{PcmId, Report};
    let mut config = AudioConfig::new(vec![BusDesc::root("master")]);
    config.pcm_arena_bytes = 2 * 4000;
    let mut graph = Graph::new(&config, 48_000).unwrap();
    let master = graph.layout().root();
    let (producer, mut consumer) = command_queue(512);
    let mut sender = Sender::new(producer);
    // The game's side, which may allocate: one frame's batch.
    let buffer = PcmId(0);
    sender.pcm_reserve(buffer, 4000, 1);
    sender.pcm_write(buffer, 0, &[1000; 4000]);
    sender.pcm_ready(buffer);
    sender.play(Source::Pcm { buffer }, master, Gain::UNITY, None);
    sender.play(Source::Pcm { buffer: PcmId(5) }, master, Gain::UNITY, None);
    let mut batch = Vec::new();
    consumer.take_batch(&mut batch);
    let mut out = vec![0.0f32; 2 * 128];
    let mut report = Report::default();
    report.ended.reserve(64);
    let mut message = vec![0u8; 1024];

    let mut written = 0;
    let allocations = counted(|| {
        graph.receive(&batch);
        for _ in 0..40 {
            graph.render(&mut out);
            graph.fill_report(&mut report);
            written = report.write_bytes(&mut message).unwrap_or(0);
        }
    });
    assert_eq!(allocations, 0, "the worklet's side allocated");
    assert!(written >= 72);
    assert_eq!(graph.stats().invalid, 1);
    assert!(
        !graph.is_playing(engine_audio::VoiceId(1)),
        "4000 frames have played out"
    );
}
