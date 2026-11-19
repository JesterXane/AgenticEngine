//! Track E step 1, the side-on room format (`DECISIONS.md`, 2026-11-18, "Track E, side-on rooms as
//! data" and "Track E step 1, the room format"): TOML read with `engine_agent::doc`, world units
//! with y down from the room's top-left, cards with their pop-up fields, entities as a kind plus
//! free properties, and errors naming the line.

use engine_rooms::{Edge, Room, Shape};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const GLADE: &str = r##"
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

[[exit]]
to = "chapter-1/hollow"
edge = "right"
span = [600, 1000]
"##;

#[test]
fn a_room_reads_every_section() {
    let room = Room::read(GLADE).unwrap();
    assert_eq!(room.name.as_str(), "chapter-1/glade");
    assert_eq!(room.chapter, "chapter-1");
    assert_eq!(room.size, (3000.0, 1080.0));
    assert_eq!(room.camera, Some((0.0, -150.0, 3000.0, 1230.0)));
    assert_eq!(room.regions.len(), 1);
    assert_eq!(room.regions[0].anchor, Some((2600.0, 700.0)));
    assert_eq!(room.sound.music.as_deref(), Some("music/forest"));
    let trunk = &room.cards[0];
    assert_eq!(trunk.picture.as_str(), "backdrop/bt-ink-trunk-1");
    assert_eq!(
        (trunk.depth, trunk.at, trunk.scale),
        (800.0, (420.0, 1040.0), 0.6)
    );
    assert!(trunk.mirror && trunk.folds);
    assert_eq!(trunk.hinge, Some((420.0, 1040.0)));
    let sky = &room.cards[1];
    assert_eq!(
        (sky.scale, sky.mirror, sky.folds, sky.hinge),
        (1.0, false, false, None)
    );
    assert_eq!(sky.crop, Some((100.0, 90.0, 1144.0, 570.0)));
    assert_eq!(room.solids[0].rect, (-200, -1000, 200, 2000));
    assert_eq!(room.grounds[0].points.len(), 4);
    let tiles = room.tiles.as_ref().unwrap();
    assert_eq!((tiles.origin, tiles.tile), ((0, 1000), (32, 32)));
    assert_eq!(tiles.rows, ["..r#", "#.##"]);
    let beetle = &room.entities[0];
    assert_eq!(beetle.kind.as_str(), "creature/thorn-beetle");
    assert_eq!(beetle.at, (1500.0, 900.0));
    assert!(beetle.props.get("patrol").is_some() && beetle.props.get("facing").is_some());
    assert!(
        beetle.props.get("kind").is_none(),
        "kind and at aren't properties"
    );
    assert!(matches!(room.triggers[0].shape, Shape::Circle { r, .. } if r == 120.0));
    let exit = &room.exits[0];
    assert_eq!(
        (exit.to.as_str(), exit.edge, exit.span),
        ("chapter-1/hollow", Edge::Right, (600.0, 1000.0))
    );
    // Each item keeps its line, for the lint and the spawners' errors.
    assert!(beetle.line > 0 && exit.line > beetle.line);
}

#[test]
fn errors_name_the_line_and_what_is_wrong() {
    let err = |text: &str| Room::read(text).unwrap_err();
    let base = "[room]\nname = \"c/r\"\nchapter = \"c\"\nsize = [10, 10]\n";
    let e = err(&format!(
        "{base}[[card]]\npicture = \"Bad Name\"\ndepth = 1.0\nat = [0, 0]\n"
    ));
    assert!(e.contains("line 6") && e.contains("Bad Name"), "{e}");
    let e = err(&format!("{base}[[solid]]\nbox = [0, 0, 5]\n"));
    assert!(e.contains("line 6") && e.contains("box"), "{e}");
    let e = err(&format!(
        "{base}[[card]]\npicture = \"a/b\"\ndepth = 1.0\nat = [0, 0]\nwobble = 3\n"
    ));
    assert!(e.contains("wobble"), "{e}");
    let e = err(&format!(
        "{base}[[exit]]\nto = \"c/s\"\nedge = \"up\"\nspan = [0, 1]\n"
    ));
    assert!(e.contains("up") && e.contains("left"), "{e}");
    let e = err("[room]\nname = \"c/r\"\nsize = [10, 10]\n");
    assert!(e.contains("chapter"), "{e}");
    let e = err(&format!("{base}[[entity]]\nat = [0, 0]\n"));
    assert!(e.contains("kind"), "{e}");
    let e = err(&format!(
        "{base}[tiles]\norigin = [0, 0]\ntile = [8, 8]\nrows = [\"#?\"]\n"
    ));
    assert!(e.contains('?'), "{e}");
    let e = err(&format!("{base}[weather]\nrain = true\n"));
    assert!(e.contains("weather"), "{e}");
}
