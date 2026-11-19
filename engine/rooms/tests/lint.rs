//! Track E step 2, the room lint (`DECISIONS.md`, 2026-11-19, "Track E step 2, the room lint"):
//! findings naming room, line and rule, for overlapping solids, exits that don't match, entities
//! outside the room, and art missing from the texture registry.

use engine_assets::{Registry, Texture};
use engine_rooms::{Room, lint_room, lint_rooms};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn room(name: &str, body: &str) -> Room {
    Room::read(&format!(
        "[room]\nname = \"{name}\"\nchapter = \"c\"\nsize = [1000, 600]\n{body}"
    ))
    .unwrap()
}

fn art() -> Registry<Texture> {
    Registry::build([("backdrop/tree", "x"), ("backdrop/sky", "x")]).unwrap()
}

#[test]
fn a_clean_room_has_no_findings() {
    let r = room(
        "c/a",
        "[[solid]]\nbox = [0, 500, 500, 100]\n[[solid]]\nbox = [500, 500, 500, 100]\n\
         [[card]]\npicture = \"backdrop/tree\"\ndepth = 1.0\nat = [10, 10]\n\
         [[entity]]\nkind = \"creature/beetle\"\nat = [400, 500]\n",
    );
    assert_eq!(lint_room(&r, &art()), []);
}

#[test]
fn overlaps_entities_outside_and_missing_art_are_found() {
    let r = room(
        "c/a",
        "[[solid]]\nbox = [0, 500, 500, 100]\n[[solid]]\nbox = [450, 450, 100, 100]\n\
         [[card]]\npicture = \"backdrop/trea\"\ndepth = 1.0\nat = [10, 10]\n\
         [[entity]]\nkind = \"creature/beetle\"\nat = [1200, 500]\n\
         [tiles]\norigin = [0, 400]\ntile = [50, 50]\nrows = [\"#..\"]\n",
    );
    let found = lint_room(&r, &art());
    let rules: Vec<&str> = found.iter().map(|f| f.rule).collect();
    assert_eq!(
        rules.iter().filter(|r| **r == "overlapping solids").count(),
        1,
        "{found:#?}"
    );
    assert!(rules.contains(&"entity outside the room"), "{found:#?}");
    assert!(rules.contains(&"missing art"), "{found:#?}");
    let missing = found.iter().find(|f| f.rule == "missing art").unwrap();
    assert!(
        missing.message.contains("backdrop/tree"),
        "near names: {}",
        missing.message
    );
    assert!(found.iter().all(|f| f.room == "c/a" && f.line > 0));
    // The tile at (0, 400) 50 a side doesn't reach the box at y 500: touching isn't overlapping.
}

#[test]
fn exits_must_be_met_by_a_matching_exit_on_the_other_side() {
    let a = room(
        "c/a",
        "[[exit]]\nto = \"c/b\"\nedge = \"right\"\nspan = [100, 400]\n",
    );
    let b = room(
        "c/b",
        "[[exit]]\nto = \"c/a\"\nedge = \"left\"\nspan = [100, 400]\n",
    );
    assert_eq!(lint_rooms(&[a.clone(), b]), []);
    let wrong_span = room(
        "c/b",
        "[[exit]]\nto = \"c/a\"\nedge = \"left\"\nspan = [100, 300]\n",
    );
    let found = lint_rooms(&[a.clone(), wrong_span]);
    assert_eq!(found.len(), 2, "both ends unmatched: {found:#?}");
    assert!(found.iter().all(|f| f.rule == "exit doesn't match"));
    let nowhere = lint_rooms(&[a]);
    assert!(nowhere[0].message.contains("c/b"), "{nowhere:#?}");
}
