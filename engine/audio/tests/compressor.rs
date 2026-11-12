//! The feed-forward peak compressor with a soft knee and a sidechain key (step 4).

use engine_audio::{AudioConfig, BusDesc, CompressorDesc, Gain, Source, static_curve};
use engine_testkit::audio::{RecordingSink, to_db};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const RATE: u32 = 48_000;
/// Voices play centred, where both pan gains are exactly 1, so levels read exactly; hard pans
/// are tested in `pan.rs`.
const CENTRE: f32 = 0.0;
/// 1 - 1/e: a one-pole smoother covers this much of a step in one time constant.
const ONE_TAU: f32 = 0.632_120_6;

fn dc(sink: &mut RecordingSink, level: f32, len: usize) -> Source {
    Source::Pcm {
        buffer: sink.graph_mut().add_pcm(vec![level; len]),
    }
}

#[test]
fn the_static_curve_matches_its_formula_at_five_levels() {
    // Threshold -20 dB, ratio 4, a 10 dB knee from -25 to -15.
    let curve = |x| static_curve(x, -20.0, 4.0, 10.0);
    let close = |a: f32, b: f32| (a - b).abs() < 1e-4;
    assert!(close(curve(-40.0), -40.0), "below the knee: unchanged");
    assert!(close(curve(-25.0), -25.0), "the knee's start");
    assert!(
        close(curve(-20.0), -20.9375),
        "inside the knee: {}",
        curve(-20.0)
    );
    assert!(close(curve(-15.0), -18.75), "the knee's end");
    assert!(close(curve(0.0), -15.0), "above: threshold + over / ratio");
    // A hard knee has no curve region.
    assert!(close(static_curve(-20.0, -20.0, 4.0, 0.0), -20.0));
    assert!(close(static_curve(-10.0, -20.0, 4.0, 0.0), -17.5));
}

#[test]
fn a_signal_under_the_threshold_passes_unchanged() {
    let config = AudioConfig::new(vec![
        BusDesc::root("master").compressor(CompressorDesc::new(-20.0, 4.0, 0.0, 0.01, 0.1, 0.0)),
    ]);
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let master = sink.layout().root();
    let source = dc(&mut sink, 0.01, 4800);
    sink.play_panned(source, master, Gain::UNITY, CENTRE, Some(0));
    sink.render(4800);
    assert!(sink.left().iter().all(|&s| s == 0.01));
}

#[test]
fn makeup_gain_applies_after_the_curve() {
    let config = AudioConfig::new(vec![
        BusDesc::root("master").compressor(CompressorDesc::new(0.0, 1.0, 0.0, 0.01, 0.1, 6.0)),
    ]);
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let master = sink.layout().root();
    let source = dc(&mut sink, 0.5, 4800);
    sink.play_panned(source, master, Gain::UNITY, CENTRE, Some(0));
    sink.render(128);
    let expected = 0.5 * Gain::db(6.0).as_linear();
    assert!((sink.left()[0] - expected).abs() < 1e-5);
}

#[test]
fn attack_covers_63_percent_of_the_reduction_in_its_time() {
    // 0 dBFS into threshold -20, ratio 4: the static reduction is 15 dB.
    let config = AudioConfig::new(vec![
        BusDesc::root("master").compressor(CompressorDesc::new(-20.0, 4.0, 0.0, 0.01, 0.1, 0.0)),
    ]);
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let master = sink.layout().root();
    let source = dc(&mut sink, 1.0, 48_000);
    sink.play_panned(source, master, Gain::UNITY, CENTRE, Some(0));
    sink.render(48_000);
    let left = sink.left();
    let attack = (0.01 * RATE as f32) as usize; // 480 frames
    let reduction = -to_db(left[attack - 1]);
    assert!(
        (reduction - 15.0 * ONE_TAU).abs() < 0.1,
        "after the attack time: {reduction} dB"
    );
    let settled = -to_db(left[47_999]);
    assert!((settled - 15.0).abs() < 1e-3, "settled: {settled} dB");
}

/// Music at 0.1 keyed by sfx; sfx plays 1.0 (0 dBFS) from `start` for `len` frames.
fn ducked(start: u64, len: usize) -> (RecordingSink, Vec<f32>) {
    let config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("music", "master")
            .compressor(CompressorDesc::new(-20.0, 4.0, 0.0, 0.01, 0.1, 0.0).keyed_by("sfx")),
        BusDesc::child("sfx", "master"),
    ]);
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let music = sink.layout().bus("music").unwrap();
    let sfx = sink.layout().bus("sfx").unwrap();
    let bed = dc(&mut sink, 0.1, 192_000);
    let hit = dc(&mut sink, 1.0, len);
    sink.play_panned(bed, music, Gain::UNITY, CENTRE, Some(0));
    sink.play_panned(hit, sfx, Gain::UNITY, CENTRE, Some(start));
    sink.render(144_000);
    let left = sink.left();
    // The music's own gain reduction, frame by frame (the sfx adds 1.0 while it plays).
    let reduction = left
        .iter()
        .enumerate()
        .map(|(i, &s)| {
            let sfx = if (start as usize..start as usize + len).contains(&i) {
                1.0
            } else {
                0.0
            };
            -to_db((s - sfx) / 0.1)
        })
        .collect();
    (sink, reduction)
}

#[test]
fn music_under_an_sfx_key_reaches_its_target_within_the_attack_time() {
    // Checklist trait 29: a bus duck reaches its target gain within its attack time.
    let start = 4800;
    let (_, reduction) = ducked(start as u64, 96_000);
    assert!(
        reduction[..start].iter().all(|&r| r.abs() < 1e-4),
        "no duck before the key"
    );
    let attack = 480;
    let at_attack = reduction[start + attack - 1];
    assert!(
        at_attack >= 15.0 * ONE_TAU - 0.1,
        "{at_attack} dB of 15 within the attack time"
    );
    let at_five = reduction[start + 5 * attack - 1];
    assert!(
        (at_five - 15.0).abs() < 0.15,
        "{at_five} dB after five attack times"
    );
}

#[test]
fn release_covers_63_percent_of_the_way_back_in_its_time() {
    let (_, reduction) = ducked(0, 48_000);
    assert!(
        (reduction[47_999] - 15.0).abs() < 1e-2,
        "settled before the release"
    );
    let release = 4800;
    let after = reduction[48_000 + release - 1];
    assert!(
        (after - 15.0 * (1.0 - ONE_TAU)).abs() < 0.1,
        "after the release time: {after} dB"
    );
}

#[test]
fn a_bus_keyed_by_itself_compresses_its_own_signal_only() {
    // Without a key, a loud sfx bus doesn't touch the music bus.
    let config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("music", "master")
            .compressor(CompressorDesc::new(-20.0, 4.0, 0.0, 0.01, 0.1, 0.0)),
        BusDesc::child("sfx", "master"),
    ]);
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let music = sink.layout().bus("music").unwrap();
    let sfx = sink.layout().bus("sfx").unwrap();
    let bed = dc(&mut sink, 0.01, 4800);
    let hit = dc(&mut sink, 1.0, 4800);
    sink.play_panned(bed, music, Gain::UNITY, CENTRE, Some(0));
    sink.play_panned(hit, sfx, Gain::UNITY, CENTRE, Some(0));
    sink.render(4800);
    assert!(sink.left().iter().all(|&s| s == 1.01));
}

/// GOLDEN: recorded natively on 2026-11-12; WebAssembly (in Node) gives the same hash.
/// Noise ducked by a sine key through a soft knee, with makeup.
const COMPRESSOR_GOLDEN: u64 = 0xfec54081fd3776ee;

#[test]
fn compressor_golden() {
    let config = AudioConfig::new(vec![
        BusDesc::root("master"),
        BusDesc::child("music", "master")
            .compressor(CompressorDesc::new(-24.0, 3.0, 8.0, 0.005, 0.15, 2.0).keyed_by("sfx")),
        BusDesc::child("sfx", "master"),
    ]);
    let mut sink = RecordingSink::new(&config, RATE).unwrap();
    let music = sink.layout().bus("music").unwrap();
    let sfx = sink.layout().bus("sfx").unwrap();
    sink.play(Source::Noise { seed: 9 }, music, Gain::db(-6.0), Some(0));
    let hit = sink.play(Source::Sine { hz: 110.0 }, sfx, Gain::db(-3.0), Some(2400));
    sink.send(engine_audio::Command::Stop { voice: hit }, Some(7200));
    sink.render(14_400);
    assert_eq!(
        sink.hash(),
        COMPRESSOR_GOLDEN,
        "compressor golden: {:#018x}",
        sink.hash()
    );
}
