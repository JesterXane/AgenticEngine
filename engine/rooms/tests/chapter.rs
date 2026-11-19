//! Track E step 4, chapters (`DECISIONS.md`, 2026-11-19, "Track E step 4, chapters"): rooms placed
//! by their exits from the first at (0, 0); one Solids for the chapter, tiles turned into boxes
//! and ground-line segments; one camera over the union of the rooms' bounds with every region.

use engine_core::vec::IVec2;
use engine_physics::Aabb;
use engine_rooms::{Chapter, camera, chapter_solids};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn file(name: &str) -> Result<String, String> {
    let room = |name: &str, size: &str, body: &str| {
        format!("[room]\nname = \"{name}\"\nchapter = \"ch\"\nsize = {size}\n{body}")
    };
    Ok(match name {
        "a.room" => room(
            "ch/a",
            "[1000, 600]",
            "[camera]\nbounds = [0, -100, 1000, 700]\n\
             [[solid]]\nbox = [0, 500, 1000, 100]\n\
             [[exit]]\nto = \"ch/b\"\nedge = \"right\"\nspan = [100, 500]\n",
        ),
        "b.room" => room(
            "ch/b",
            "[800, 600]",
            "[[region]]\narea = [0, 0, 400, 600]\npriority = 2\n\
             [tiles]\norigin = [0, 500]\ntile = [50, 50]\nrows = [\"###r\"]\n\
             [[exit]]\nto = \"ch/a\"\nedge = \"left\"\nspan = [100, 500]\n\
             [[exit]]\nto = \"ch/c\"\nedge = \"bottom\"\nspan = [0, 800]\n",
        ),
        "c.room" => room(
            "ch/c",
            "[800, 400]",
            "[[exit]]\nto = \"ch/b\"\nedge = \"top\"\nspan = [0, 800]\n",
        ),
        "lost.room" => room("ch/lost", "[100, 100]", ""),
        other => return Err(format!("no file {other}")),
    })
}

const CHAPTER: &str =
    "[chapter]\nname = \"ch\"\nfirst = \"ch/a\"\nrooms = [\"a.room\", \"b.room\", \"c.room\"]\n";

#[test]
fn rooms_are_placed_by_walking_their_exits() {
    let ch = Chapter::read(CHAPTER, file).unwrap();
    let at = |n: &str| {
        ch.rooms
            .iter()
            .find(|(r, _)| r.name.as_str() == n)
            .map(|(_, o)| *o)
            .unwrap()
    };
    assert_eq!(at("ch/a"), (0.0, 0.0));
    assert_eq!(at("ch/b"), (1000.0, 0.0), "right of a");
    assert_eq!(at("ch/c"), (1000.0, 600.0), "below b");
    let lost = CHAPTER.replace("\"c.room\"]", "\"c.room\", \"lost.room\"]");
    let e = Chapter::read(&lost, file).unwrap_err();
    assert!(e.contains("ch/lost"), "{e}");
    let missing = Chapter::read(&CHAPTER.replace("c.room", "d.room"), file).unwrap_err();
    assert!(missing.contains("d.room"), "{missing}");
}

#[test]
fn one_solids_holds_every_room_with_tiles_as_boxes_and_lines() {
    let ch = Chapter::read(CHAPTER, file).unwrap();
    let s = chapter_solids(&ch);
    let probe = |x, y| s.collides(&Aabb::new(IVec2::new(x, y), IVec2::new(2, 2)), u32::MAX);
    assert!(probe(500, 550), "a's floor");
    assert!(
        probe(1100, 520) && probe(1140, 520),
        "b's tiles, one box for the run of three"
    );
    assert!(!probe(1180, 505), "the slope tile isn't a box");
    assert!(s.tiles().is_none());
    assert_eq!(
        s.lines().len(),
        1,
        "the slope tile as a ground-line segment"
    );
    assert_eq!(
        s.lines()[0].points(),
        [IVec2::new(1150, 550), IVec2::new(1200, 500)]
    );
}

#[test]
fn one_camera_spans_the_chapter_with_every_region() {
    let ch = Chapter::read(CHAPTER, file).unwrap();
    let (bounds, regions) = camera(&ch);
    assert_eq!(bounds, (0.0, -100.0, 1800.0, 1100.0));
    assert_eq!(regions.len(), 1);
    assert_eq!(regions[0].area, (1000.0, 0.0, 400.0, 600.0));
    assert_eq!(regions[0].priority, 2);
}
