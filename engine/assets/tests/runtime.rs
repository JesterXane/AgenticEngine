//! Track P step 3 in engine-assets (`DECISIONS.md`, 2026-11-18, "Track P step 3, names at
//! runtime"): a registry numbered from a base, so named ids stay clear of numbered ones; and data
//! files by name.

use engine_assets::{DataFiles, Registry, RegistryBuilder, Texture};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn names_take_base_base_plus_one_in_sorted_order() {
    let mut b = RegistryBuilder::<Texture>::new();
    b.add("ui/b", "x").unwrap();
    b.add("prop/a", "y").unwrap();
    let r: Registry<Texture> = b.finish_at(100);
    assert_eq!(r.get("prop/a").unwrap().id(), 100);
    assert_eq!(r.get("ui/b").unwrap().id(), 101);
    assert_eq!(r.name(r.get("ui/b").unwrap()).as_str(), "ui/b");
    assert_eq!(r.base(), 100);
    let ids: Vec<u32> = r.iter().map(|(h, _)| h.id()).collect();
    assert_eq!(ids, [100, 101]);
}

#[test]
fn data_files_are_read_by_name() {
    let mut files = DataFiles::builder();
    files
        .add("tuning/hero", "data/movement.toml", "run = 430.0\n")
        .unwrap();
    files
        .add("combat/beetle", "data/beetle.combat.toml", "[target]\n")
        .unwrap();
    let dup = files
        .add("tuning/hero", "elsewhere.toml", "")
        .unwrap_err()
        .to_string();
    assert!(
        dup.contains("data/movement.toml") && dup.contains("elsewhere.toml"),
        "{dup}"
    );
    let files = files.finish();
    assert_eq!(files.get("tuning/hero").unwrap(), "run = 430.0\n");
    let h = files.registry().get("combat/beetle").unwrap();
    assert_eq!(files.text(h), "[target]\n");
    let missing = files.get("tuning/heor").unwrap_err().to_string();
    assert!(missing.contains("tuning/hero"), "{missing}");
}
