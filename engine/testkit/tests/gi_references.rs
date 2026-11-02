//! The committed GI references (`DECISIONS.md`, the "3b-GI M1 step 3" rows), made by `cargo
//! xtask gi-reference`: every file matches its manifest's hash and shape, and three full fields'
//! spot texels recompute bit for bit from the committed reflected light, natively and in the
//! browser, so drift in the tracer shows without retracing.

use engine_testkit::gi_files::{Manifest, decode};
use engine_testkit::gi_reference::{GiScene, fluence_at, reflecting, texel_center};
use engine_testkit::gi_scenes::{self as scenes, Mode};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// A reference: its name, its manifest, and its data files.
type Reference = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static [u8])],
);

macro_rules! data {
    ($file:expr) => {
        (
            $file,
            include_bytes!(concat!("../references/gi/", $file)) as &[u8],
        )
    };
}

/// A full field: fluence and reflected light.
macro_rules! field {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!("../references/gi/", $name, ".txt")),
            &[
                data!(concat!($name, ".fluence.bin")),
                data!(concat!($name, ".reflected.bin")),
            ],
        )
    };
}

/// A reduced reference with one data file.
macro_rules! single {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!("../references/gi/", $name, ".txt")),
            &[data!(concat!($name, ".bin"))],
        )
    };
}

const REFERENCES: [Reference; 36] = [
    field!("closed_box_0.9"),
    field!("closed_box_0.99"),
    field!("ringing_probe"),
    field!("small_lights_1"),
    field!("small_lights_10"),
    field!("small_lights_100"),
    field!("small_lights_1000"),
    field!("area_lights"),
    field!("dense_occluders"),
    field!("bleed_box_red"),
    field!("bleed_box_grey"),
    field!("switch_on"),
    field!("lit_wall"),
    field!("soft_rock_binary"),
    field!("soft_rock_fractional"),
    field!("glow_over_wall"),
    field!("glass_binary"),
    field!("glass_fractional"),
    field!("threshold_0.5"),
    field!("threshold_0.49"),
    single!("thin_walls_0"),
    single!("thin_walls_30"),
    single!("thin_walls_45"),
    single!("thin_walls_open"),
    single!("sphere_orbit_0"),
    single!("sphere_orbit_1"),
    single!("sphere_orbit_2"),
    single!("sphere_orbit_3"),
    single!("sphere_orbit_4"),
    single!("sphere_orbit_5"),
    single!("sphere_orbit_6"),
    single!("sphere_orbit_7"),
    single!("sphere_opposite"),
    single!("sphere_strip"),
    (
        "heights",
        include_str!("../references/gi/heights.txt"),
        &[
            data!("heights.visibility.bin"),
            data!("heights.fluence.bin"),
        ],
    ),
    single!("layers"),
];

/// How many f32s each of a reference's files holds, from its kind and size.
fn lengths(m: &Manifest) -> Vec<Option<usize>> {
    let (a, b) = (m.size.0 as usize, m.size.1 as usize);
    match m.kind.as_str() {
        // The reflected file's length depends on the scene: checked where the scene is built.
        "field" => vec![Some(a * b * 3), None],
        "thin-walls" => vec![Some(a * 3)],
        "sphere-bins" => vec![Some(a * b * 3)],
        "heights" => vec![Some(a * b), Some((a / 4) * (b / 4) * 3)],
        "layers" => vec![Some(a * b * 3)],
        other => panic!("{}: unknown kind {other}", m.name),
    }
}

#[test]
fn every_reference_matches_its_manifest() {
    for (name, text, files) in REFERENCES {
        let m = Manifest::parse(text).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(m.name, name);
        assert!(m.converged, "{name}");
        // At least one doubling from 1,024 rays, at most 65,536.
        assert!((2048..=65536).contains(&m.rays), "{name}: {} rays", m.rays);
        let named: Vec<&str> = m.files.iter().map(|f| f.0.as_str()).collect();
        let given: Vec<&str> = files.iter().map(|f| f.0).collect();
        assert_eq!(named, given, "{name}");
        for ((file, bytes), want) in files.iter().zip(lengths(&m)) {
            m.check(file, bytes).unwrap();
            let values = decode(bytes).unwrap();
            if let Some(want) = want {
                assert_eq!(values.len(), want, "{file}");
            }
            assert!(
                values.iter().all(|v| v.is_finite() && *v >= 0.0),
                "{file}: a value that isn't finite and at least 0"
            );
        }
    }
}

#[test]
fn spot_texels_recompute_bit_for_bit_from_the_committed_light() {
    let scenes: [(&str, GiScene); 3] = [
        ("closed_box_0.9", scenes::closed_box(0.9)),
        ("bleed_box_red", scenes::bleed_box(true)),
        ("glass_fractional", scenes::glass(Mode::Fractional)),
    ];
    for (name, scene) in scenes {
        let (_, text, files) = REFERENCES.iter().find(|r| r.0 == name).unwrap();
        let m = Manifest::parse(text).unwrap();
        let fluence = decode(files[0].1).unwrap();
        let committed = decode(files[1].1).unwrap();
        let texels = reflecting(&scene);
        assert_eq!(committed.len(), texels.len() * 3, "{name}");
        let mut reflected = vec![[0.0f64; 3]; scene.opacity.len()];
        for (k, &i) in texels.iter().enumerate() {
            reflected[i] = [0, 1, 2].map(|c| committed[k * 3 + c] as f64);
        }
        assert_eq!(m.spots.len(), 8, "{name}");
        for &(x, y) in &m.spots {
            let i = scene.index(x, y);
            assert_eq!(scene.opacity[i], [0.0; 3], "{name}: ({x}, {y}) is free");
            let got = fluence_at(
                &scene,
                Some(&reflected),
                texel_center(scene.size, i),
                m.rays,
            );
            for c in 0..3 {
                let want = fluence[i * 3 + c];
                assert_eq!(
                    (got[c] as f32).to_bits(),
                    want.to_bits(),
                    "{name} ({x}, {y}) channel {c}: {} against {want}",
                    got[c]
                );
            }
        }
    }
}
