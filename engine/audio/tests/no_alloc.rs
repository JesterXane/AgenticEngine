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
