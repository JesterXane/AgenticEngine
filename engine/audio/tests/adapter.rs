//! The graph renders fixed 128-frame blocks, adapted to any callback size (step 1).

use engine_audio::{AudioConfig, BLOCK_FRAMES, BusDesc, Command, Gain, Graph, Source, VoiceId};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;

fn config() -> AudioConfig {
    AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("sfx", "master"),
    ])
}

#[test]
fn an_empty_graph_renders_silence_in_whole_blocks() {
    assert_eq!(BLOCK_FRAMES, 128);
    let mut graph = Graph::new(&config(), RATE).unwrap();
    assert_eq!(graph.sample_rate(), RATE);
    let mut out = vec![1.0f32; 2 * 1000];
    graph.render(&mut out);
    assert!(out.iter().all(|&s| s == 0.0), "silence");
    // 1000 frames need 8 blocks: the graph's clock counts rendered blocks.
    assert_eq!(graph.frame(), 8 * 128);
}

/// Renders `total` frames in callbacks of `chunk` frames, with the same timed commands.
fn render_in(chunk: usize, total: usize) -> Vec<f32> {
    let mut graph = Graph::new(&config(), RATE).unwrap();
    let sfx = graph.layout().bus("sfx").unwrap();
    let pcm = graph.add_pcm((0..500).map(|i| i as f32 / 500.0).collect());
    let commands = [
        (
            Command::Play {
                voice: VoiceId(1),
                source: Source::Noise { seed: 7 },
                bus: sfx,
                gain: Gain::db(-12.0),
                pan: -0.6,
            },
            37,
        ),
        (
            Command::Play {
                voice: VoiceId(2),
                source: Source::Sine { hz: 440.0 },
                bus: sfx,
                gain: Gain::linear(0.5),
                pan: 0.3,
            },
            300,
        ),
        (
            Command::Play {
                voice: VoiceId(3),
                source: Source::Pcm { buffer: pcm },
                bus: sfx,
                gain: Gain::UNITY,
                pan: 0.0,
            },
            1000,
        ),
        (
            Command::BusGain {
                bus: sfx,
                gain: Gain::db(-3.0),
            },
            2222,
        ),
        (Command::Stop { voice: VoiceId(1) }, 3001),
    ];
    for (command, at) in commands {
        graph.send(command, Some(at));
    }
    let mut samples = Vec::new();
    let mut buffer = vec![0.0f32; 2 * chunk];
    while samples.len() < 2 * total {
        let frames = chunk.min(total - samples.len() / 2);
        graph.render(&mut buffer[..2 * frames]);
        samples.extend_from_slice(&buffer[..2 * frames]);
    }
    samples
}

#[test]
fn output_is_identical_for_any_callback_size() {
    let total = 8192;
    let reference = render_in(128, total);
    assert!(reference.iter().any(|&s| s != 0.0), "something plays");
    for chunk in [1, 127, 441, 4096] {
        assert!(
            render_in(chunk, total) == reference,
            "callback size {chunk} changes the output"
        );
    }
}

#[test]
fn an_odd_length_buffer_is_rendered_up_to_its_last_whole_frame() {
    let mut graph = Graph::new(&config(), RATE).unwrap();
    let mut out = [9.0f32; 5];
    graph.render(&mut out);
    assert_eq!(&out[..4], &[0.0; 4]);
    assert_eq!(out[4], 9.0, "the stray sample is left alone");
}
