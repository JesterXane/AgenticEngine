//! Track P step 3 in engine-audio (`DECISIONS.md`, 2026-11-18, "Track P step 3, names at
//! runtime"): sounds added by name, a duplicate refused as it is added; at finish each goes to the
//! graph in sorted name order and the bank turns a name into its PCM buffer.

use engine_audio::named::NamedSounds;
use engine_audio::{AudioConfig, BusDesc, Graph};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn sounds_by_name_become_pcm_buffers_in_sorted_name_order() {
    let config = AudioConfig::new(vec![BusDesc::root("master")]);
    let mut graph = Graph::new(&config, 48_000).unwrap();
    let mut named = NamedSounds::new();
    named.add("sfx/jump", "jump.flac", vec![0.1; 64]).unwrap();
    named
        .add_stereo("sfx/flare", "flare.flac", vec![0.2; 64])
        .unwrap();
    let dup = named
        .add("sfx/jump", "jump2.flac", vec![0.0; 8])
        .unwrap_err()
        .to_string();
    assert!(
        dup.contains("jump.flac") && dup.contains("jump2.flac"),
        "{dup}"
    );
    let bank = named.finish(&mut graph);
    let (flare, jump) = (
        bank.get("sfx/flare").unwrap(),
        bank.get("sfx/jump").unwrap(),
    );
    // Added in sorted name order: flare's buffer before jump's.
    assert!(flare < jump, "{flare:?} {jump:?}");
    assert_eq!(bank.registry().get("sfx/flare").unwrap().id(), 0, "sorted");
    let missing = bank.get("sfx/jmup").unwrap_err().to_string();
    assert!(missing.contains("sfx/jump"), "{missing}");
}
