//! Track E step 3, the room loader (`DECISIONS.md`, 2026-11-19, "Track E step 3, the room
//! loader"): a room's solids for the physics, its cards as sprites in the scene, and its entities
//! through the game's spawners, all moved by the room's offset.

use engine_assets::{Registry, Texture};
use engine_core::vec::IVec2;
use engine_physics::{Aabb, SlopeTile};
use engine_render::scene::{Scene, TextureId};
use engine_rooms::{Room, Spawners, add_cards, solids};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const ROOM: &str = r#"
[room]
name = "c/a"
chapter = "c"
size = [1000, 600]

[[solid]]
box = [0, 500, 1000, 100]

[[ground]]
points = [[0, 400], [200, 380]]

[tiles]
origin = [0, 0]
tile = [10, 10]
rows = ["r.", ".x"]

[[card]]
picture = "backdrop/tree"
depth = 800.0
at = [100, 200]
scale = 0.5
hinge = [150, 400]
mirror = true

[[card]]
picture = "backdrop/sky"
depth = 5000.0
at = [0, 0]
crop = [10, 20, 300, 100]

[[entity]]
kind = "creature/beetle"
at = [400, 500]
speed = 120

[[entity]]
kind = "paper/fold"
at = [600, 500]
"#;

fn room() -> Room {
    Room::read(&ROOM.replace("\".x\"", "\"##\"")).unwrap()
}

fn art() -> Registry<Texture> {
    let mut b = engine_assets::RegistryBuilder::new();
    b.add("backdrop/sky", "x").unwrap();
    b.add("backdrop/tree", "x").unwrap();
    b.finish_at(50)
}

/// Each picture's size in texels.
fn sizes(name: &str) -> Option<(f64, f64)> {
    match name {
        "backdrop/tree" => Some((200.0, 400.0)),
        "backdrop/sky" => Some((1000.0, 500.0)),
        _ => None,
    }
}

#[test]
fn solids_come_from_boxes_tiles_and_ground_lines_moved_by_the_offset() {
    let s = solids(&room(), (1000, 0));
    let probe = |x, y| s.collides(&Aabb::new(IVec2::new(x, y), IVec2::new(2, 2)), u32::MAX);
    assert!(probe(1500, 550), "the box, moved right by 1000");
    assert!(!probe(500, 550), "nothing where it was");
    assert_eq!(s.lines().len(), 1);
    assert_eq!(s.lines()[0].points()[0], IVec2::new(1000, 400));
    let tiles = s.tiles().unwrap();
    assert_eq!(tiles.slope(0, 0), Some(SlopeTile::Rise45));
    assert!(tiles.is_solid(0, 1) && tiles.is_solid(1, 1));
    assert_eq!(tiles.origin(), IVec2::new(1000, 0));
}

#[test]
fn cards_become_sprites_on_the_games_layers() {
    let mut scene = Scene::default();
    let placed = add_cards(
        &room(),
        &mut scene,
        &art(),
        sizes,
        |depth| -(depth / 100.0) as i32,
        (1000.0, 0.0),
    )
    .unwrap();
    assert_eq!(placed.len(), 2);
    assert_eq!(scene.len(), 2);
    let tree = &placed[0];
    assert_eq!(tree.layer, -8);
    assert_eq!(tree.sprite.texture, TextureId(51), "backdrop/tree by name");
    assert_eq!(tree.sprite.size, (100.0, 200.0), "half size");
    // Hung from its hinge: 50 across and 200 down its 100 by 200.
    assert_eq!(tree.sprite.anchor, (0.5, 1.0));
    assert_eq!(tree.transform.translation, (1150.0, 400.0));
    assert_eq!(tree.transform.scale, (-1.0, 1.0), "mirrored");
    let sky = &placed[1];
    assert_eq!(
        (sky.sprite.source.x, sky.sprite.source.width),
        (10.0, 300.0)
    );
    assert_eq!(sky.sprite.size, (300.0, 100.0));
    assert_eq!(
        (sky.sprite.anchor, sky.transform.translation),
        ((0.0, 0.0), (1000.0, 0.0))
    );
    let missing = add_cards(&room(), &mut scene, &art(), |_| None, |_| 0, (0.0, 0.0)).unwrap_err();
    assert!(
        missing.contains("line") && missing.contains("backdrop/tree"),
        "{missing}"
    );
}

#[test]
fn entities_go_to_their_kinds_spawners_and_an_unknown_kind_is_named() {
    let mut spawners: Spawners<Vec<String>> = Spawners::new();
    spawners.add("creature/beetle", |log, e, (dx, dy)| {
        let speed = e.props.get("speed").ok_or("a beetle needs a speed")?;
        log.push(format!(
            "beetle at {:?} {:?}",
            (e.at.0 + dx, e.at.1 + dy),
            speed.item
        ));
        Ok(())
    });
    let mut log = Vec::new();
    let err = spawners
        .spawn(&room(), &mut log, (1000.0, 0.0))
        .unwrap_err();
    assert!(err.contains("paper/fold") && err.contains("line"), "{err}");
    spawners.add("paper/fold", |log, e, _| {
        log.push(format!("fold at {:?}", e.at));
        Ok(())
    });
    let mut log = Vec::new();
    spawners.spawn(&room(), &mut log, (1000.0, 0.0)).unwrap();
    assert_eq!(log.len(), 2);
    assert!(log[0].starts_with("beetle at (1400.0, 500.0)"), "{log:?}");
    let mut strict: Spawners<Vec<String>> = Spawners::new();
    strict.add("creature/beetle", |_, _, _| Err("no".into()));
    strict.add("paper/fold", |_, _, _| Ok(()));
    let e = strict
        .spawn(&room(), &mut Vec::new(), (0.0, 0.0))
        .unwrap_err();
    assert!(e.contains("line") && e.contains("no"), "{e}");
}

/// Track E step 5 (`DECISIONS.md`, 2026-11-19, "Track E step 5, two card keys"): a card's own
/// `layer` overrides the depth's, `size` stretches it in place of `scale`, and `tint` colours it.
#[test]
fn a_card_can_name_its_layer_stretch_and_tint() {
    let room = Room::read(
        "[room]\nname = \"c/a\"\nchapter = \"c\"\nsize = [100, 100]\n\
         [[card]]\npicture = \"backdrop/sky\"\ndepth = 0.0\nat = [0, 0]\nlayer = -3\n\
         crop = [1, 1, 2, 2]\nsize = [500, 40]\ntint = [0.2, 0.1, 0.05, 1.0]\n",
    )
    .unwrap();
    assert_eq!(room.cards[0].layer, Some(-3));
    let mut scene = Scene::default();
    let placed = add_cards(&room, &mut scene, &art(), sizes, |_| 99, (0.0, 0.0)).unwrap();
    assert_eq!(placed[0].layer, -3, "its own layer, not the depth's");
    assert_eq!(placed[0].sprite.size, (500.0, 40.0));
    let t = placed[0].sprite.tint;
    assert_eq!((t.r, t.g, t.b, t.a), (0.2, 0.1, 0.05, 1.0));
}

/// Track E step 5 (`DECISIONS.md`, 2026-11-19, "Track E step 5, a card's anchor"): with an
/// `anchor`, the node sits at `at` and the sprite is anchored there exactly, whatever the hinge.
#[test]
fn a_cards_own_anchor_places_it_exactly() {
    let room = Room::read(
        "[room]\nname = \"c/a\"\nchapter = \"c\"\nsize = [100, 100]\n\
         [[card]]\npicture = \"backdrop/tree\"\ndepth = 800.0\nat = [123.456, 789.0]\n\
         anchor = [0.5, 1.0]\nhinge = [123.456, 789.0]\nscale = 0.3\n",
    )
    .unwrap();
    assert_eq!(room.cards[0].anchor, Some((0.5, 1.0)));
    let mut scene = Scene::default();
    let placed = add_cards(&room, &mut scene, &art(), sizes, |_| 0, (10.0, 0.0)).unwrap();
    assert_eq!(placed[0].sprite.anchor, (0.5, 1.0));
    assert_eq!(placed[0].transform.translation, (123.456 + 10.0, 789.0));
}
