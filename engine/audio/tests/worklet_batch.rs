//! The two messages a graph in another memory needs (the web worklet): a posted batch of
//! records in, and the report as bytes back (`DECISIONS.md`, 2026-11-09, "Track G, M3 audio
//! part A": a second wasm module in an AudioWorklet with no shared memory; 2026-11-11, "Track
//! G, M3 audio parts C and E as built, and the shipped format": the worklet gains the
//! report). These are the pure halves; the worklet module itself waits for prototype 10.

use engine_audio::{
    AudioConfig, BusDesc, COMMAND_BYTES, Command, Gain, Graph, MusicAction, MusicDesc, MusicId,
    MusicTrack, MusicWhen, PcmId, Report, Sender, Source, VoiceId, command_queue,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;

fn graph() -> Graph {
    let mut config = AudioConfig::new(vec![BusDesc::root("master")]);
    config.pcm_arena_bytes = 2 * 8000;
    config.music = vec![MusicDesc::new("score", "master").ring_seconds(0.25)];
    Graph::new(&config, RATE).unwrap()
}

/// A busy frame's worth of commands: a load into the arena, music, and voices.
fn frame_of_commands(sender: &mut Sender) {
    let master = engine_audio::BusId(0);
    let buffer = PcmId(0);
    let samples: Vec<i16> = (0..3000).map(|i| (i * 7 % 4001 - 2000) as i16).collect();
    assert!(sender.pcm_reserve(buffer, 3000, 1));
    assert_eq!(sender.pcm_write(buffer, 0, &samples), 3000);
    assert!(sender.pcm_ready(buffer));
    let player = MusicId(0);
    sender.send(
        Command::MusicTrack {
            player,
            track: MusicTrack::unlooped(),
        },
        None,
    );
    assert_eq!(sender.music_write(player, &samples[..2000]), 2000);
    sender.send(
        Command::Music {
            when: MusicWhen::Now,
            action: MusicAction::Play { player },
        },
        Some(100),
    );
    let voice = sender.play(Source::PcmLoop { buffer }, master, Gain::db(-6.0), Some(0));
    sender.send(Command::VoiceRate { voice, rate: 1.5 }, Some(0));
    sender.send(Command::VoicePan { voice, pan: -0.5 }, Some(700));
    sender.play(
        Source::Sine { hz: 330.0 },
        master,
        Gain::db(-12.0),
        Some(300),
    );
    // A voice that is refused, for the report.
    sender.play(Source::Pcm { buffer: PcmId(9) }, master, Gain::UNITY, None);
}

fn render(graph: &mut Graph, frames: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; 2 * frames];
    graph.render(&mut out);
    out
}

#[test]
fn a_posted_batch_plays_the_same_as_the_queue() {
    // Natively: the graph drains the queue itself.
    let mut direct = graph();
    let (producer, mut consumer) = command_queue(1024);
    let mut sender = Sender::new(producer);
    frame_of_commands(&mut sender);
    direct.drain(&mut consumer);
    let expected = render(&mut direct, 2048);

    // On the web: the game's side empties its queue into bytes, and the graph, in another
    // memory, is given the bytes.
    let mut posted = graph();
    let (producer, mut consumer) = command_queue(1024);
    let mut sender = Sender::new(producer);
    frame_of_commands(&mut sender);
    let mut batch = Vec::new();
    let records = consumer.take_batch(&mut batch);
    assert_eq!(batch.len(), records * COMMAND_BYTES);
    assert!(
        records > 160,
        "the load's and the music's samples are in it: {records}"
    );
    assert_eq!(consumer.take_batch(&mut batch), 0, "the queue is empty now");
    assert_eq!(posted.receive(&batch), records);
    let got = render(&mut posted, 2048);

    assert_eq!(got, expected);
    assert!(got.iter().any(|&s| s != 0.0));
    assert_eq!(posted.stats(), direct.stats());
    assert_eq!(
        posted.stats().invalid,
        1,
        "only the voice that was meant to be refused"
    );
}

#[test]
fn a_batch_can_arrive_in_any_number_of_messages_cut_between_commands() {
    let mut whole = graph();
    let mut split = graph();
    let (producer, mut consumer) = command_queue(1024);
    let mut sender = Sender::new(producer);
    // Two frames' commands, taken as two batches.
    let mut first = Vec::new();
    frame_of_commands(&mut sender);
    consumer.take_batch(&mut first);
    let mut second = Vec::new();
    sender.send(Command::Stop { voice: VoiceId(1) }, Some(900));
    consumer.take_batch(&mut second);

    let mut both = first.clone();
    both.extend_from_slice(&second);
    whole.receive(&both);
    split.receive(&first);
    split.receive(&second);
    assert_eq!(render(&mut split, 2048), render(&mut whole, 2048));
}

#[test]
fn a_damaged_batch_is_counted_and_never_panics() {
    let (producer, mut consumer) = command_queue(1024);
    let mut sender = Sender::new(producer);
    frame_of_commands(&mut sender);
    let mut batch = Vec::new();
    consumer.take_batch(&mut batch);

    // Cut in the middle of the load's sample records.
    let mut graph_a = graph();
    let taken = graph_a.receive(&batch[..10 * COMMAND_BYTES]);
    assert_eq!(taken, 10);
    assert_eq!(
        graph_a.stats().invalid,
        1,
        "the write whose samples were cut off"
    );
    assert!(!graph_a.pcm_ready(PcmId(0)));

    // Not a whole number of records: the odd bytes are ignored and counted.
    let mut graph_b = graph();
    assert_eq!(graph_b.receive(&batch[..COMMAND_BYTES + 5]), 1);
    assert_eq!(graph_b.stats().invalid, 1);

    // Nonsense.
    let mut graph_c = graph();
    assert_eq!(graph_c.receive(&[0xEE; 3 * COMMAND_BYTES]), 3);
    assert_eq!(graph_c.stats().invalid, 3);
    assert_eq!(graph_c.receive(&[]), 0);
    render(&mut graph_c, 256);
}

#[test]
fn the_report_goes_back_as_bytes() {
    let mut graph = graph();
    let (producer, mut consumer) = command_queue(1024);
    let mut sender = Sender::new(producer);
    frame_of_commands(&mut sender);
    let mut batch = Vec::new();
    consumer.take_batch(&mut batch);
    graph.receive(&batch);
    render(&mut graph, 1024);

    // In the worklet: fill a kept report and write it into a kept buffer.
    let mut report = Report::default();
    graph.fill_report(&mut report);
    assert_eq!(report.frame, 1024);
    assert_eq!(report.stats, graph.stats());
    assert_eq!(report.music_taken, vec![1024 - 100]);
    assert_eq!(report.ended, vec![VoiceId(3)], "the refused voice");
    let mut message = vec![0u8; 4096];
    let len = report.write_bytes(&mut message).unwrap();

    // On the game's side.
    let mut back = Report::default();
    assert!(back.read_bytes(&message[..len]));
    assert_eq!(back, report);

    // The next report holds only what ended since.
    render(&mut graph, 256);
    graph.fill_report(&mut report);
    assert!(report.ended.is_empty());
    assert_eq!(report.frame, 1280);
}
