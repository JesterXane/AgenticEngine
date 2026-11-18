//! Track P step 1, the asset registry (`DECISIONS.md`, 2026-11-18, "Track P, the asset registry by
//! name" and "Track P step 1, the name rules and lookups"): `kind/name` names, typed handles, a
//! registry per kind with ids in sorted name order, duplicates as errors naming both origins, and
//! a missing name's error listing near names.

use engine_assets::{Data, Name, Registry, RegistryBuilder, Shape, Sound, Texture};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[test]
fn good_names_and_why_bad_ones_are_bad() {
    for good in [
        "prop/fold-bridge",
        "creature/thorn-beetle",
        "ui/lantern-icon",
        "room/ch1/page-3",
    ] {
        let name = Name::new(good).unwrap();
        assert_eq!(name.as_str(), good);
    }
    assert_eq!(Name::new("prop/fold-bridge").unwrap().kind(), "prop");
    let why = |s: &str| Name::new(s).unwrap_err().to_string();
    assert!(why("fold-bridge").contains("two"), "{}", why("fold-bridge"));
    assert!(why("prop/Fold").contains("a-z"), "{}", why("prop/Fold"));
    assert!(why("prop//x").contains("empty"), "{}", why("prop//x"));
    assert!(why("prop/-x").contains("'-'"), "{}", why("prop/-x"));
    assert!(why("prop/x--y").contains("'-'"), "{}", why("prop/x--y"));
    assert!(why("prop/x y").contains("prop/x y"), "the name is named");
}

#[test]
fn ids_follow_sorted_name_order_whatever_the_order_added() {
    let mut b = RegistryBuilder::<Texture>::new();
    for (n, from) in [
        ("ui/b", "line 1"),
        ("prop/z", "line 2"),
        ("prop/a", "line 3"),
    ] {
        b.add(n, from).unwrap();
    }
    let r: Registry<Texture> = b.finish();
    assert_eq!(r.get("prop/a").unwrap().id(), 0);
    assert_eq!(r.get("prop/z").unwrap().id(), 1);
    assert_eq!(r.get("ui/b").unwrap().id(), 2);
    assert_eq!(r.name(r.get("ui/b").unwrap()).as_str(), "ui/b");
    assert_eq!(r.len(), 3);
    let names: Vec<&str> = r.iter().map(|(_, n)| n.as_str()).collect();
    assert_eq!(names, ["prop/a", "prop/z", "ui/b"]);
}

#[test]
fn a_duplicate_is_an_error_naming_both_origins() {
    let mut b = RegistryBuilder::<Sound>::new();
    b.add("sfx/jump", "sounds.manifest line 4").unwrap();
    let e = b
        .add("sfx/jump", "sounds.manifest line 9")
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("sfx/jump") && e.contains("line 4") && e.contains("line 9"),
        "{e}"
    );
    let bad = b.add("Sfx/jump", "line 10").unwrap_err().to_string();
    assert!(bad.contains("a-z"), "{bad}");
    // Built in one go, every problem is listed.
    let all =
        Registry::<Data>::build([("data/a", "x"), ("data/a", "y"), ("Bad", "z")]).unwrap_err();
    assert_eq!(all.len(), 2, "{all:?}");
}

#[test]
fn a_missing_name_lists_up_to_three_near_names_same_kind_first() {
    let r = Registry::<Shape>::build([
        ("prop/fold-bridge", "a"),
        ("prop/fold-bridges", "b"),
        ("prop/old-bridge", "c"),
        ("ui/fold-bridge", "d"),
        ("prop/lantern", "e"),
    ])
    .unwrap();
    let e = r.get("prop/fold-brige").unwrap_err();
    assert_eq!(
        e.near,
        ["prop/fold-bridge", "prop/fold-bridges", "prop/old-bridge"]
    );
    let text = e.to_string();
    assert!(
        text.contains("prop/fold-brige") && text.contains("shape"),
        "{text}"
    );
    // Handles of different kinds are different types: a texture's can't be used as a sound's.
    let t = Registry::<Texture>::build([("prop/a", "x")]).unwrap();
    let _: engine_assets::Handle<Texture> = t.get("prop/a").unwrap();
}
