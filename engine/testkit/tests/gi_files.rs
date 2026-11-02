//! The GI reference files (`DECISIONS.md`, "3b-GI M1 step 3" and "step 3b" rows):
//! little-endian f32 data and a `key: value` manifest naming each file's hash.

use engine_testkit::gi_files::{Manifest, decode, encode, hash};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn manifest() -> Manifest {
    Manifest {
        name: "closed_box_0.9".into(),
        kind: "field".into(),
        size: (128, 128),
        rays: 8192,
        bounces: 53,
        converged: true,
        layout: "fluence per texel, row by row; reflected per occluding texel".into(),
        spots: vec![(12, 40), (100, 7)],
        files: vec![
            ("closed_box_0.9.fluence.bin".into(), 0x0123_4567_89ab_cdef),
            ("closed_box_0.9.reflected.bin".into(), 42),
        ],
    }
}

#[test]
fn values_and_manifests_round_trip() {
    let values = [0.0, -1.5, 3.25e-7, f32::MAX, 1.0 / 3.0];
    let bytes = encode(&values);
    assert_eq!(bytes.len(), 20);
    assert_eq!(&bytes[4..8], &(-1.5f32).to_le_bytes());
    assert_eq!(decode(&bytes).unwrap(), values);
    let m = manifest();
    let text = m.to_text();
    assert!(text.contains("name: closed_box_0.9\n"), "{text}");
    assert_eq!(Manifest::parse(&text).unwrap(), m);
}

#[test]
fn a_changed_byte_fails_its_hash() {
    let bytes = encode(&[1.0, 2.0, 3.0]);
    let mut m = manifest();
    m.files = vec![("a.bin".into(), hash(&bytes))];
    assert_eq!(m.check("a.bin", &bytes), Ok(()));
    let mut changed = bytes.clone();
    changed[5] ^= 1;
    assert!(m.check("a.bin", &changed).is_err());
    assert!(
        m.check("b.bin", &bytes).is_err(),
        "a file the manifest doesn't name"
    );
    // The hash is the engine's state hash of the bytes: stable, so committed manifests hold.
    assert_ne!(hash(&bytes), hash(&changed));
    assert_eq!(hash(&bytes), hash(&encode(&[1.0, 2.0, 3.0])));
}

#[test]
fn bad_files_are_refused() {
    assert!(decode(&[0, 0, 0]).is_err(), "not a whole number of f32s");
    let good = manifest().to_text();
    for bad in [
        good.replace("rays: 8192", "rays: lots"),
        good.replace("size: 128 128", "size: 128"),
        good.replace("converged: true", "converged: maybe"),
        good.replace("spots: 12 40; 100 7", "spots: 12"),
        good.replace("name: closed_box_0.9\n", ""),
        format!("{good}colour: blue\n"),
        good.replacen(
            "file: closed_box_0.9.fluence.bin 0123456789abcdef",
            "file: x.bin zz",
            1,
        ),
    ] {
        assert!(Manifest::parse(&bad).is_err(), "accepted:\n{bad}");
    }
}
