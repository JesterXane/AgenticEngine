//! Track E step 6, room plans (`DECISIONS.md`, 2026-11-19, "Track E step 6, room plans"): a plan's
//! steps laid in order into a room file, the same for the same seed, every problem at its step;
//! a room written as text reads back the same; a laid-out room drawn small, and a sheet of them.

use engine_rooms::{Room, lay_out, picture, sheet, write_room};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const PLAN: &str = r#"
[plan]
name = "ch/glade"
chapter = "ch"
size = [2000, 1000]
seed = 7

[[step]]
floor = [0, 2000]
at = 800

[[step]]
gap = [900, 1100]

[[step]]
ledge = [1300, 600]
width = 300

[[step]]
wall = 1980
from = 0
to = 800

[[step]]
slope = [[200, 800], [400, 700]]

[[step]]
row = ["backdrop/tree-1", "backdrop/tree-2"]
depth = 800.0
span = [0, 2000]
feet = 1040
spacing = 500
scale = 0.6
folds = true

[[step]]
place = "creature/thorn-beetle"
at = [1400, 600]
facing = -1

[[step]]
exit = "ch/hollow"
edge = "right"
span = [400, 800]
"#;

#[test]
fn a_plan_lays_out_a_room() {
    let text = lay_out(PLAN).unwrap();
    let room = Room::read(&text).unwrap();
    assert_eq!(
        (room.name.as_str(), room.size),
        ("ch/glade", (2000.0, 1000.0))
    );
    // The floor, cut by the gap into two; the ledge; the wall.
    let boxes: Vec<_> = room.solids.iter().map(|s| s.rect).collect();
    assert!(boxes.contains(&(0, 800, 900, 200)), "{boxes:?}");
    assert!(boxes.contains(&(1100, 800, 900, 200)), "{boxes:?}");
    assert!(boxes.contains(&(1300, 600, 300, 20)), "{boxes:?}");
    assert!(boxes.contains(&(1980, 0, 20, 800)), "{boxes:?}");
    assert_eq!(room.grounds[0].points, [(200, 800), (400, 700)]);
    // A row of four, every 500 from 250, the pictures in turn, standing on their feet.
    assert_eq!(room.cards.len(), 4);
    let xs: Vec<f64> = room.cards.iter().map(|c| c.at.0).collect();
    assert_eq!(xs, [250.0, 750.0, 1250.0, 1750.0]);
    assert_eq!(room.cards[1].picture.as_str(), "backdrop/tree-2");
    assert!(
        room.cards
            .iter()
            .all(|c| c.at.1 == 1040.0 && c.anchor == Some((0.5, 1.0)) && c.folds)
    );
    assert_eq!(room.entities[0].kind.as_str(), "creature/thorn-beetle");
    assert!(room.entities[0].props.get("facing").is_some());
    assert_eq!(room.exits[0].to.as_str(), "ch/hollow");
}

#[test]
fn the_same_seed_lays_out_the_same_room_and_another_may_mirror_otherwise() {
    assert_eq!(lay_out(PLAN).unwrap(), lay_out(PLAN).unwrap());
    let mirrors = |seed: u32| {
        let text = lay_out(&PLAN.replace("seed = 7", &format!("seed = {seed}"))).unwrap();
        Room::read(&text)
            .unwrap()
            .cards
            .iter()
            .map(|c| c.mirror)
            .collect::<Vec<bool>>()
    };
    assert!(
        (0..20).any(|s| mirrors(s) != mirrors(7)),
        "the seed picks the mirroring"
    );
}

#[test]
fn every_problem_is_named_at_its_step() {
    let bad = PLAN
        .replace("ledge = [1300, 600]\nwidth = 300", "ledge = [1300, 600]")
        .replace("edge = \"right\"", "edge = \"up\"")
        .replace("place = \"creature/thorn-beetle\"", "place = \"Beetle\"");
    let e = lay_out(&bad).unwrap_err();
    for want in ["step 3", "width", "step 7", "Beetle", "step 8", "up"] {
        assert!(e.contains(want), "{want} in {e}");
    }
    let e = lay_out(&PLAN.replace("floor = [0, 2000]", "flor = [0, 2000]")).unwrap_err();
    assert!(e.contains("step 1") && e.contains("flor"), "{e}");
}

#[test]
fn a_room_is_drawn_small_and_set_on_a_sheet() {
    let room = Room::read(&lay_out(PLAN).unwrap()).unwrap();
    let small = picture(&room, 0.1);
    assert_eq!(small.size(), (200, 100));
    let at = |x: u32, y: u32| {
        let i = ((y * 200 + x) * 4) as usize;
        [small.rgba()[i], small.rgba()[i + 1], small.rgba()[i + 2]]
    };
    let ground = at(20, 90);
    let sky = at(20, 20);
    assert_ne!(ground, sky, "the floor is drawn");
    assert_eq!(at(100, 90), sky, "the gap is open");
    // The beetle at (1400, 600) is a red mark five pixels across, readable at a glance.
    assert_eq!(at(142, 60), [200, 40, 40], "the entity's mark");
    assert_eq!(at(138, 58), [200, 40, 40], "the entity's mark");
    let two = sheet(&[small.clone(), small], 4);
    assert_eq!(two.size(), (404, 100));
}
const EVERY: &str = r##"
[room]
name = "chapter-1/glade"
chapter = "chapter-1"
size = [3000, 1080]

[camera]
bounds = [0, -150, 3000, 1230]

[[region]]
area = [2000, 0, 1000, 1080]
priority = 1
anchor = [2600, 700]
focus_weight = 0.5
blend_time = 0.4
bounds = [2000, 0, 1000, 1080]

[sound]
music = "music/forest"
ambience = "ambience/wind"

[[card]]
picture = "backdrop/bt-ink-trunk-1"
depth = 800.0
at = [420, 1040]
scale = 0.6
mirror = true
hinge = [420, 1040]
folds = true

[[card]]
picture = "backdrop/bt-ink-sky-1"
depth = 5000.0
at = [0, 0]
crop = [100, 90, 1144, 570]
anchor = [0.5, 0.5]
layer = -400
size = [3000.5, 1080.25]
tint = [0.1, 0.2, 0.30000000000000004, 1.0]

[[solid]]
box = [-200, -1000, 200, 2000]

[[ground]]
points = [[-400, 900], [0, 900], [600, 860], [3400, 900]]

[tiles]
origin = [0, 1000]
tile = [32, 32]
rows = ["..r#", "#.##"]

[[entity]]
kind = "creature/thorn-beetle"
at = [1500, 900]
patrol = [1300, 1700]
facing = "left"

[[entity]]
kind = "paper/fold"
at = [900, 900]
size = [240, 40]

[[trigger]]
name = "shrine-light"
circle = [2400, 800, 120]

[[trigger]]
name = "gate"
box = [10, 20, 30, 40]

[[trigger]]
name = "pond"
polygon = [[0, 0], [10, 0], [5, 8]]

[[exit]]
to = "chapter-1/hollow"
edge = "right"
span = [600, 1000]
"##;

#[test]
fn a_room_written_as_text_reads_back_the_same() {
    let room = Room::read(EVERY).unwrap();
    assert_eq!(room.triggers.len(), 3);
    assert!(room.cards[1].tint.is_some() && room.regions[0].bounds.is_some());
    let text = write_room(&room);
    let again = Room::read(&text).unwrap();
    // The same room, but for the source lines its entities' properties keep.
    let unlined = |r: &Room| {
        let s = format!("{r:?}");
        let mut out = String::new();
        let mut rest = s.as_str();
        while let Some(i) = rest.find("line: ") {
            out += &rest[..i];
            rest = rest[i + 6..].trim_start_matches(|c: char| c.is_ascii_digit());
        }
        out + rest
    };
    assert_eq!(unlined(&again), unlined(&room), "{text}");
    assert_eq!(write_room(&again), text, "writing is a fixed point");
}
