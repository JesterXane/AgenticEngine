//! Research prototype 10 (throwaway): the engine-audio graph exported with raw `extern "C"`
//! functions, for a wasm module that runs inside an AudioWorklet with no wasm-bindgen glue and
//! no imports. `www/worklet.js` calls these; `src/bin/reference.rs` renders the same thing
//! natively, so the hash shown on the phone can be compared with a direct render.
//!
//! Exports:
//! - `p10_init(rate) -> 1 or 0`: builds the graph at the context's sample rate and starts a
//!   440 Hz sine at -12 dB on frame 0;
//! - `p10_render() -> pointer`: renders one 128-frame block, interleaved stereo f32;
//! - `p10_tone(hz, db)`: replaces the tone (ramped by the graph's 5 ms ramps);
//! - `p10_hash_hi()`, `p10_hash_lo()`, `p10_hash_done()`: the FNV-1a 64 hash of the first
//!   `HASH_FRAMES` frames' sample bits, before any `p10_tone` call changes them.

use engine_audio::{
    AudioConfig, BLOCK_FRAMES, BusDesc, CHANNELS, Command, Gain, Graph, Source, VoiceId,
};
use std::cell::RefCell;

/// Frames hashed from the start (1 s at 48 kHz).
pub const HASH_FRAMES: u64 = 48_000;

struct State {
    graph: Graph,
    out: [f32; BLOCK_FRAMES * CHANNELS],
    voice: VoiceId,
    rendered: u64,
    hash: u64,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// Folds samples' bit patterns into an FNV-1a 64 hash.
pub fn fnv(mut hash: u64, samples: &[f32]) -> u64 {
    for s in samples {
        for byte in s.to_bits().to_le_bytes() {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(FNV_PRIME);
        }
    }
    hash
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.borrow_mut().as_mut().map(f))
}

#[unsafe(no_mangle)]
pub extern "C" fn p10_init(rate: u32) -> u32 {
    let config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("tone", "master"),
    ]);
    let Ok(mut graph) = Graph::new(&config, rate) else {
        return 0;
    };
    let tone = graph.layout().bus("tone").expect("declared above");
    let voice = VoiceId(1);
    graph.send(
        Command::Play {
            voice,
            source: Source::Sine { hz: 440.0 },
            bus: tone,
            gain: Gain::db(-12.0),
            pan: 0.0,
        },
        Some(0),
    );
    STATE.with(|s| {
        *s.borrow_mut() = Some(State {
            graph,
            out: [0.0; BLOCK_FRAMES * CHANNELS],
            voice,
            rendered: 0,
            hash: FNV_OFFSET,
        })
    });
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn p10_render() -> *const f32 {
    with(|s| {
        s.graph.render(&mut s.out);
        if s.rendered < HASH_FRAMES {
            let frames = (HASH_FRAMES - s.rendered).min(BLOCK_FRAMES as u64) as usize;
            s.hash = fnv(s.hash, &s.out[..frames * CHANNELS]);
        }
        s.rendered += BLOCK_FRAMES as u64;
        s.out.as_ptr()
    })
    .unwrap_or(std::ptr::null())
}

#[unsafe(no_mangle)]
pub extern "C" fn p10_tone(hz: f32, db: f32) {
    with(|s| {
        let tone = s.graph.layout().bus("tone").expect("declared in p10_init");
        s.graph.send(Command::Stop { voice: s.voice }, None);
        s.voice = VoiceId(s.voice.0 + 1);
        s.graph.send(
            Command::Play {
                voice: s.voice,
                source: Source::Sine { hz },
                bus: tone,
                gain: Gain::db(db),
                pan: 0.0,
            },
            None,
        );
    });
}

fn hash() -> u64 {
    with(|s| s.hash).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn p10_hash_hi() -> u32 {
    (hash() >> 32) as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn p10_hash_lo() -> u32 {
    hash() as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn p10_hash_done() -> u32 {
    with(|s| (s.rendered >= HASH_FRAMES) as u32).unwrap_or(0)
}
