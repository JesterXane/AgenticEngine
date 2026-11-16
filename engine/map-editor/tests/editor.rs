//! The map editor's logic (the walkable village, map build 2; `DECISIONS.md`, 2026-11-15, "the
//! map editor's first version and home": the full tool): painting ground with a brush, filling,
//! marking named places, putting things down, copying and pasting a region, undoing, hiding
//! layers, and the arithmetic of the view and the minimap. No window: the program draws what
//! this holds.

use engine_map::{Door, Ground, Map, Side};
use engine_map_editor::{Editor, Layer, Region, ViewPort};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const GRASS: u8 = 0;
const PATH: u8 = 1;
const WATER: u8 = 2;

fn grounds() -> Vec<Ground> {
    vec![
        Ground {
            name: "grass".into(),
            letter: 'g',
            walk: true,
            rank: 0,
            see_through: true,
        },
        Ground {
            name: "path".into(),
            letter: 'p',
            walk: true,
            rank: 1,
            see_through: true,
        },
        Ground {
            name: "water".into(),
            letter: 'w',
            walk: false,
            rank: 2,
            see_through: true,
        },
    ]
}

/// A blank map of grass, twelve cells by eight.
fn editor() -> Editor {
    Editor::new(Map::new(12, 8, 32, grounds()).unwrap())
}

/// How many cells of the map are this ground.
fn count(editor: &Editor, ground: u8) -> usize {
    let map = editor.map();
    (0..map.rows())
        .flat_map(|y| (0..map.cols()).map(move |x| (x, y)))
        .filter(|&(x, y)| map.ground_at(x, y) == Some(ground))
        .count()
}

// --- painting ---

#[test]
fn a_brush_paints_a_square_of_cells_round_the_one_it_is_on() {
    let mut editor = editor();
    assert_eq!(editor.brush(), 1);
    editor.begin();
    editor.paint(5, 4, PATH);
    assert_eq!(count(&editor, PATH), 1);
    // A brush of three paints the cell and those round it; of two, the cell and those to its
    // east and south.
    assert!(editor.set_brush(3));
    editor.paint(5, 4, PATH);
    assert_eq!(count(&editor, PATH), 9);
    assert_eq!(editor.map().ground_at(4, 3), Some(PATH));
    assert_eq!(editor.map().ground_at(6, 5), Some(PATH));
    assert!(editor.set_brush(2));
    editor.paint(0, 0, WATER);
    assert_eq!(count(&editor, WATER), 4);
    assert_eq!(editor.map().ground_at(1, 1), Some(WATER));
    // At the map's edge a brush paints what is on the map.
    assert!(editor.set_brush(5));
    editor.paint(11, 7, WATER);
    assert_eq!(count(&editor, WATER), 4 + 9);
    // A brush is from 1 to 9 cells across.
    assert!(!editor.set_brush(0) && !editor.set_brush(10));
    assert_eq!(editor.brush(), 5);
}

#[test]
fn a_fill_changes_the_joined_cells_of_one_ground() {
    let mut editor = editor();
    editor.begin();
    // A wall of water down the map, with a gap in no place: the west side is cut off.
    for y in 0..8 {
        editor.paint(4, y, WATER);
    }
    editor.fill(0, 0, PATH);
    assert_eq!(count(&editor, PATH), 4 * 8);
    assert_eq!(count(&editor, GRASS), 7 * 8);
    assert_eq!(
        editor.map().ground_at(5, 0),
        Some(GRASS),
        "across the water"
    );
    // Filling a ground with itself, or off the map, changes nothing.
    editor.fill(0, 0, PATH);
    editor.fill(40, 40, WATER);
    assert_eq!(count(&editor, PATH), 4 * 8);
    // Cells that touch only at a corner are not joined.
    let mut editor = self::editor();
    editor.begin();
    editor.paint(0, 0, WATER);
    editor.paint(1, 1, WATER);
    editor.fill(0, 0, PATH);
    assert_eq!(editor.map().ground_at(1, 1), Some(WATER));
}

// --- named places ---

#[test]
fn cells_are_marked_as_a_named_place_with_the_same_brush() {
    let mut editor = editor();
    editor.begin();
    let mill = editor.add_area("mill").unwrap();
    let market = editor.add_area("market").unwrap();
    assert_eq!(editor.map().areas()[usize::from(mill)].name, "mill");
    // Each place gets a letter of its own for the map's file.
    assert_ne!(
        editor.map().areas()[usize::from(mill)].letter,
        editor.map().areas()[usize::from(market)].letter
    );
    assert!(editor.add_area("mill").is_err());
    editor.set_brush(3);
    editor.mark(5, 4, Some(mill));
    assert_eq!(editor.map().area_at(4, 3), Some(mill));
    assert_eq!(editor.map().area_at(6, 5), Some(mill));
    assert_eq!(editor.map().area_at(7, 5), None);
    // Marking with no place rubs the name out.
    editor.set_brush(1);
    editor.mark(5, 4, None);
    assert_eq!(editor.map().area_at(5, 4), None);
    assert_eq!(editor.map().area_at(4, 4), Some(mill));
}

// --- things ---

#[test]
fn things_are_put_down_named_by_their_kind_moved_and_taken_away() {
    let mut editor = editor();
    editor.begin();
    // A thing is named after its kind, with the first number free.
    assert_eq!(
        editor.place("house", (2, 2), (3, 2), true),
        Ok("house_1".into())
    );
    assert_eq!(
        editor.place("house", (6, 2), (3, 2), true),
        Ok("house_2".into())
    );
    assert_eq!(
        editor.place("stall", (0, 6), (1, 1), true),
        Ok("stall_1".into())
    );
    assert!(
        editor.place("house", (3, 3), (3, 2), true).is_err(),
        "in the first house"
    );
    assert!(
        editor.place("house", (11, 7), (3, 2), true).is_err(),
        "off the map"
    );
    assert_eq!(editor.map().things().len(), 3);
    // The thing under a cell, to pick it up by.
    assert_eq!(editor.thing_at(7, 3), Some(1));
    assert_eq!(editor.thing_at(5, 2), None);
    assert!(editor.move_thing(1, (8, 5)));
    assert_eq!(editor.map().things()[1].at, (8, 5));
    assert!(!editor.move_thing(1, (2, 2)));
    // Taken away, its number is free again.
    assert!(editor.delete_thing(0));
    assert_eq!(
        editor.place("house", (0, 0), (2, 2), true),
        Ok("house_1".into())
    );
    assert!(!editor.delete_thing(9));
}

/// A building with an inside (map build 5; `DECISIONS.md`, Nov 15, "map build 5, insides"): solid,
/// floor within, walled along its outline but for its door.
#[test]
fn a_building_with_an_inside_is_put_down_with_its_door() {
    let mut editor = editor();
    editor.begin();
    let south = Door {
        side: Side::South,
        along: 1,
        open: false,
    };
    // Named by its kind unless it is given a name, as other things are.
    assert_eq!(
        editor.place_building(None, "house", (2, 2), (3, 2), south, None),
        Ok("house_1".into())
    );
    assert_eq!(
        editor.place_building(Some("inn"), "inn", (7, 2), (4, 3), south, None),
        Ok("inn".into())
    );
    let house = &editor.map().things()[0];
    assert!(house.solid);
    assert_eq!(house.inside, Some(south));
    assert_eq!(editor.map().door_cell(0), Some((3, 3)));
    assert!(editor.map().walkable(3, 2));
    assert!(editor.map().wall_between((3, 2), (3, 1)));
    assert!(!editor.map().wall_between((3, 3), (3, 4)));
    // Refused where it wouldn't fit, and for a door further along than its side is long.
    assert!(
        editor
            .place_building(None, "house", (3, 3), (3, 2), south, None)
            .is_err(),
        "in the first house"
    );
    let far = Door {
        side: Side::West,
        along: 2,
        open: false,
    };
    assert!(
        editor
            .place_building(None, "house", (2, 5), (3, 2), far, None)
            .is_err(),
        "the west side is 2 long"
    );
    assert_eq!(editor.map().things().len(), 2);
    // Undone with its stroke, as any thing is.
    assert!(editor.undo());
    assert!(editor.map().things().is_empty());
}

// --- undoing ---

#[test]
fn a_stroke_is_undone_and_done_again_as_one() {
    let mut editor = editor();
    assert!(!editor.can_undo() && !editor.changed());
    // One stroke of three dabs.
    editor.begin();
    editor.paint(1, 1, PATH);
    editor.paint(2, 1, PATH);
    editor.paint(3, 1, PATH);
    // A second stroke.
    editor.begin();
    editor.fill(0, 0, WATER);
    assert!(editor.changed());
    assert_eq!(count(&editor, GRASS), 0);
    assert!(editor.undo());
    assert_eq!((count(&editor, PATH), count(&editor, WATER)), (3, 0));
    assert!(editor.undo());
    assert_eq!(count(&editor, PATH), 0);
    assert!(!editor.undo(), "nothing more to undo");
    assert!(!editor.changed(), "back as it was opened");
    // Done again, in order.
    assert!(editor.redo());
    assert_eq!(count(&editor, PATH), 3);
    assert!(editor.redo());
    assert_eq!(count(&editor, WATER), 12 * 8 - 3);
    assert!(!editor.redo());
    // A new stroke after an undo forgets what was undone.
    editor.undo();
    editor.begin();
    editor.paint(9, 6, WATER);
    assert!(!editor.redo());
    // A stroke that changed nothing leaves nothing to undo.
    let mut editor = self::editor();
    editor.begin();
    editor.paint(0, 0, GRASS);
    editor.begin();
    assert!(!editor.can_undo());
}

#[test]
fn saving_writes_the_map_and_marks_it_unchanged() {
    let mut editor = editor();
    editor.begin();
    editor.paint(1, 1, PATH);
    editor.place("stall", (4, 4), (1, 1), true).unwrap();
    assert!(editor.changed());
    let text = editor.save();
    assert!(!editor.changed());
    assert_eq!(&Map::parse(&text).unwrap(), editor.map());
    // Undoing after a save is a change again.
    assert!(editor.undo());
    assert!(editor.changed());
}

// --- copying and pasting ---

#[test]
fn a_region_is_copied_with_its_ground_places_and_things_and_pasted_elsewhere() {
    let mut editor = editor();
    editor.begin();
    let mill = editor.add_area("mill").unwrap();
    editor.paint(1, 1, WATER);
    editor.paint(2, 1, PATH);
    editor.mark(1, 1, Some(mill));
    editor.place("stall", (2, 2), (1, 1), true).unwrap();
    // A house that sticks out of the region is not copied; the stall inside it is.
    editor.place("house", (3, 1), (3, 2), true).unwrap();
    let region = Region {
        x: 1,
        y: 1,
        cols: 3,
        rows: 2,
    };
    assert!(editor.copy(region));
    assert_eq!(editor.clip_size(), Some((3, 2)));
    editor.begin();
    assert!(editor.paste(7, 5));
    assert_eq!(editor.map().ground_at(7, 5), Some(WATER));
    assert_eq!(editor.map().ground_at(8, 5), Some(PATH));
    assert_eq!(editor.map().ground_at(9, 6), Some(GRASS));
    assert_eq!(editor.map().area_at(7, 5), Some(mill));
    assert_eq!(editor.map().area_at(8, 5), None);
    // The stall comes too, with a name of its own; the house did not.
    let pasted = editor.map().thing_named("stall_2").expect("a second stall");
    assert_eq!(editor.map().things()[pasted].at, (8, 6));
    assert_eq!(editor.map().things().len(), 3);
    // The paste is one stroke.
    assert!(editor.undo());
    assert_eq!(editor.map().ground_at(7, 5), Some(GRASS));
    assert_eq!(editor.map().things().len(), 2);
    // Pasted at the edge, what falls off the map is left out.
    editor.begin();
    assert!(editor.paste(11, 7));
    assert_eq!(editor.map().ground_at(11, 7), Some(WATER));
    // A region off the map can't be copied, and nothing is pasted before a copy.
    assert!(!editor.copy(Region {
        x: 10,
        y: 6,
        cols: 5,
        rows: 5
    }));
    assert!(!self::editor().paste(0, 0));
}

// --- layers ---

#[test]
fn layers_can_be_hidden_and_shown() {
    let mut editor = editor();
    for layer in [Layer::Ground, Layer::Areas, Layer::Things, Layer::Grid] {
        assert!(editor.shows(layer), "{layer:?} shows at first");
        editor.toggle(layer);
        assert!(!editor.shows(layer));
        editor.toggle(layer);
        assert!(editor.shows(layer));
    }
    // Hiding a layer changes nothing in the map.
    editor.toggle(Layer::Things);
    assert!(!editor.changed());
}

// --- the view ---

#[test]
fn the_view_scrolls_and_zooms_and_says_which_cell_is_under_a_point() {
    // A 960 by 540 window on a map of 12 by 8 cells of 32 art pixels.
    let mut view = ViewPort::new((960.0, 540.0), 12, 8, 32);
    // It opens on the map's middle at one screen pixel an art pixel.
    assert_eq!(view.centre(), (192.0, 128.0));
    assert_eq!(view.zoom(), 1.0);
    // The window's middle is the map's middle: cell 6, 4.
    assert_eq!(view.cell_at((480.0, 270.0)), Some((6, 4)));
    assert_eq!(view.cell_at((480.0 - 32.0, 270.0)), Some((5, 4)));
    // A point beyond the map is no cell.
    assert_eq!(view.cell_at((0.0, 0.0)), None);
    // Dragging the map 64 pixels right brings the cell two to the west under the middle.
    view.drag((64.0, 0.0));
    assert_eq!(view.centre(), (128.0, 128.0));
    assert_eq!(view.cell_at((480.0, 270.0)), Some((4, 4)));
    // Zooming in about a point keeps the cell under it.
    let point = (500.0, 300.0);
    let under = view.cell_at(point);
    assert!(under.is_some());
    view.zoom_about(2.0, point);
    assert_eq!(view.zoom(), 2.0);
    assert_eq!(view.cell_at(point), under);
    // Zoom stops between an eighth and eight.
    view.zoom_about(100.0, point);
    assert_eq!(view.zoom(), 8.0);
    view.zoom_about(0.0001, point);
    assert_eq!(view.zoom(), 0.125);
    // The view can't be dragged to where the map is out of sight: its centre stays on the map.
    view.drag((-100_000.0, -100_000.0));
    assert_eq!(view.centre(), (384.0, 256.0));
    // The rectangle of the map in view, in cells, for drawing only what shows.
    let mut view = ViewPort::new((960.0, 540.0), 256, 192, 32);
    let shown = view.cells_in_view();
    assert_eq!((shown.cols, shown.rows), (30, 18), "{shown:?}");
    view.zoom_about(0.5, (480.0, 270.0));
    let shown = view.cells_in_view();
    assert_eq!((shown.cols, shown.rows), (60, 34), "{shown:?}");
}

#[test]
fn the_minimap_shows_the_whole_map_and_a_click_on_it_moves_the_view() {
    let mut view = ViewPort::new((960.0, 540.0), 256, 192, 32);
    // A minimap 128 pixels wide keeps the map's shape: 96 tall.
    let mini = view.minimap(128.0);
    assert_eq!((mini.width, mini.height), (128.0, 96.0));
    // The part of the map in view, as a rectangle on the minimap.
    let frame = view.minimap_frame(128.0);
    assert!(
        (frame.width - 128.0 * 960.0 / 8192.0).abs() < 1.0e-9,
        "{frame:?}"
    );
    assert!(
        (frame.x + frame.width / 2.0 - 64.0).abs() < 1.0e-9,
        "in the middle: {frame:?}"
    );
    // A click on the minimap's corner puts that corner of the map under the view's middle.
    view.minimap_click(128.0, (0.0, 0.0));
    assert_eq!(view.centre(), (0.0, 0.0));
    view.minimap_click(128.0, (64.0, 48.0));
    assert_eq!(view.centre(), (4096.0, 3072.0));
}
