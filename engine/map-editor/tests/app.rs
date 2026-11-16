//! The map editor's program, driven as its window would drive it (the walkable village, map
//! build 2; `DECISIONS.md`, 2026-11-15, "the map editor's first version and home": the full
//! tool): pointer moves, presses, the wheel and keys go in, and the editor's map, its view and
//! what the scene draws come out. No window and no GPU.

use engine_map::Map;
use engine_map_editor::app::{
    AREAS_LAYER, Action, App, Control, GRID_LAYER, GROUND_LAYER, KEYS, KINDS, PANEL_X,
    THINGS_LAYER, Tool, VIEWPORT,
};
use engine_map_editor::plan::lay_out;
use engine_map_editor::{Layer, Region};
use engine_platform::input::{ActionMap, InputEvent, Key, MouseButton, PointerKind};
use engine_render::backend::RenderBackend;
use engine_testkit::render::{RecordingBackend, describe};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

/// A map of 40 by 30 cells: grass, a pond, a named place and a house.
fn map() -> Map {
    lay_out(
        r#"{ "size": [40, 30], "tile": 32,
             "grounds": [
               { "name": "grass", "letter": "g", "walk": true, "rank": 0 },
               { "name": "path", "letter": "p", "walk": true, "rank": 1 },
               { "name": "water", "letter": "w", "walk": false, "rank": 2 },
               { "name": "trees", "letter": "t", "walk": false, "rank": 3, "see_through": false }
             ],
             "fill": "grass",
             "steps": [
               { "do": "rect", "ground": "water", "at": [30, 20], "size": [4, 4] },
               { "do": "rect", "ground": "trees", "at": [36, 2], "size": [2, 2] },
               { "do": "area", "name": "mill", "at": [2, 2], "size": [6, 5] },
               { "do": "thing", "kind": "house", "at": [3, 3], "size": [4, 3] }
             ] }"#,
    )
    .unwrap_or_else(|errors| panic!("{errors:#?}"))
}

const GRASS: u8 = 0;
const PATH: u8 = 1;
const WATER: u8 = 2;

/// The editor's program with the keys bound and the pointer remembered between steps.
struct Desk {
    app: App,
    input: ActionMap<Action>,
}

impl Desk {
    fn new() -> Desk {
        Desk::with(map())
    }

    /// The program on another map.
    fn with(map: Map) -> Desk {
        let mut input = ActionMap::new();
        for (action, button) in KEYS {
            input.bind_button(action, button);
        }
        let mut desk = Desk {
            app: App::new(map),
            input,
        };
        // A step and a draw, so the panel has been laid out.
        desk.step(&[]);
        desk
    }

    /// One step of these events, and the draw after it.
    fn step(&mut self, events: &[InputEvent]) {
        for event in events {
            self.input.handle(*event);
        }
        self.app.step(&self.input.take_step());
        self.app.sync();
    }

    fn moved(at: (f64, f64)) -> InputEvent {
        InputEvent::PointerMoved {
            id: 0,
            kind: PointerKind::Mouse,
            x: at.0,
            y: at.1,
        }
    }

    fn down(at: (f64, f64), button: MouseButton) -> InputEvent {
        InputEvent::PointerDown {
            id: 0,
            kind: PointerKind::Mouse,
            button,
            x: at.0,
            y: at.1,
        }
    }

    fn up(at: (f64, f64), button: MouseButton) -> InputEvent {
        InputEvent::PointerUp {
            id: 0,
            kind: PointerKind::Mouse,
            button,
            x: at.0,
            y: at.1,
        }
    }

    /// A left click at a point of the window.
    fn click(&mut self, at: (f64, f64)) {
        self.step(&[
            Self::moved(at),
            Self::down(at, MouseButton::Left),
            Self::up(at, MouseButton::Left),
        ]);
        self.step(&[]);
    }

    /// A click on a button of the panel.
    fn press(&mut self, control: Control) {
        let at = self
            .app
            .button_centre(control)
            .unwrap_or_else(|| panic!("no button for {control:?}"));
        assert!(at.0 >= PANEL_X, "{control:?} is in the panel: {at:?}");
        self.click(at);
    }

    /// A left click on a cell of the map.
    fn click_cell(&mut self, x: u32, y: u32) {
        self.click(self.app.cell_centre(x, y));
    }

    /// A key pressed and let go, with Control held if asked.
    fn key(&mut self, key: Key, control: bool) {
        let mut events = Vec::new();
        if control {
            events.push(InputEvent::KeyDown {
                key: Key::ControlLeft,
                repeat: false,
            });
        }
        events.push(InputEvent::KeyDown { key, repeat: false });
        self.step(&events);
        let mut events = vec![InputEvent::KeyUp { key }];
        if control {
            events.push(InputEvent::KeyUp {
                key: Key::ControlLeft,
            });
        }
        self.step(&events);
    }

    fn ground(&self, x: u32, y: u32) -> u8 {
        self.app.editor().map().ground_at(x, y).unwrap()
    }

    /// What the scene draws, a line an item.
    fn drawn(&self) -> Vec<String> {
        let mut backend = RecordingBackend::default();
        backend.submit(&self.app.scene().frame(1.0, VIEWPORT));
        describe(&backend.frames.pop().unwrap())
    }

    /// How many sprites are drawn on a layer of the world pass.
    fn on_layer(&self, layer: i32) -> usize {
        let prefix = format!("world layer {layer}: sprite ");
        self.drawn()
            .iter()
            .filter(|line| line.starts_with(&prefix))
            .count()
    }
}

// --- what it shows ---

#[test]
fn it_opens_on_the_whole_of_a_small_map_with_its_panel() {
    let desk = Desk::new();
    // Forty by thirty cells all fit the window: a ground sprite each.
    assert_eq!(desk.on_layer(GROUND_LAYER), 40 * 30);
    // The named place is tinted over its thirty cells, and the house is drawn.
    assert_eq!(desk.on_layer(AREAS_LAYER), 6 * 5);
    assert_eq!(desk.on_layer(THINGS_LAYER), 1);
    // Lines between the cells, across and down.
    assert_eq!(desk.on_layer(GRID_LAYER), 41 + 31);
    // The panel has a button for each tool, each ground, each place and each kind of thing.
    for control in [
        Control::Tool(Tool::Paint),
        Control::Tool(Tool::Select),
        Control::Ground(WATER),
        Control::Area(None),
        Control::Area(Some(0)),
        Control::NewArea,
        Control::Kind(KINDS.len() - 1),
        Control::Save,
        Control::Toggle(Layer::Grid),
    ] {
        let at = desk
            .app
            .button_centre(control)
            .unwrap_or_else(|| panic!("{control:?}"));
        assert!(
            at.0 > PANEL_X && at.0 < VIEWPORT.0 && at.1 > 0.0 && at.1 < VIEWPORT.1,
            "{control:?} at {at:?}"
        );
    }
    // And says where things stand.
    assert_eq!(desk.app.status()[0], "Paint: grass; brush 1");
    assert!(desk.app.status()[2].starts_with("40 by 30 cells, zoom 1.00; saved"));
}

// --- painting ---

#[test]
fn a_click_paints_the_chosen_ground_and_holding_the_button_paints_along() {
    let mut desk = Desk::new();
    desk.press(Control::Ground(WATER));
    assert_eq!(desk.app.tool(), Tool::Paint);
    desk.click_cell(10, 10);
    assert_eq!(desk.ground(10, 10), WATER);
    assert_eq!(desk.ground(11, 10), GRASS);
    assert!(desk.app.status()[2].ends_with("changed"));
    // Held from cell 12 to cell 15 along a row, a step a cell.
    desk.press(Control::Ground(PATH));
    let from = desk.app.cell_centre(12, 14);
    desk.step(&[Desk::moved(from), Desk::down(from, MouseButton::Left)]);
    for x in 13..=15 {
        desk.step(&[Desk::moved(desk.app.cell_centre(x, 14))]);
    }
    let end = desk.app.cell_centre(15, 14);
    desk.step(&[Desk::up(end, MouseButton::Left)]);
    for x in 12..=15 {
        assert_eq!(desk.ground(x, 14), PATH, "cell {x}, 14");
    }
    // With the button up, moving on paints nothing.
    desk.step(&[Desk::moved(desk.app.cell_centre(18, 14))]);
    assert_eq!(desk.ground(18, 14), GRASS);
    // The whole drag is one stroke to undo.
    desk.key(Key::KeyZ, true);
    assert_eq!(desk.ground(13, 14), GRASS);
    assert_eq!(desk.ground(10, 10), WATER);
}

#[test]
fn the_brush_grows_and_shrinks_by_its_keys_and_buttons() {
    let mut desk = Desk::new();
    desk.key(Key::BracketRight, false);
    desk.key(Key::BracketRight, false);
    assert_eq!(desk.app.editor().brush(), 3);
    desk.press(Control::BrushDown);
    assert_eq!(desk.app.editor().brush(), 2);
    desk.press(Control::Ground(PATH));
    desk.click_cell(20, 10);
    for (x, y) in [(20, 10), (21, 10), (20, 11), (21, 11)] {
        assert_eq!(desk.ground(x, y), PATH, "cell {x}, {y}");
    }
    assert_eq!(desk.ground(19, 10), GRASS);
    assert_eq!(desk.app.status()[0], "Paint: path; brush 2");
}

#[test]
fn the_fill_tool_floods_from_the_cell_clicked() {
    let mut desk = Desk::new();
    desk.press(Control::Ground(PATH));
    desk.press(Control::Tool(Tool::Fill));
    // The pond is sixteen cells of water: filled with path, the grass round it stays.
    desk.click_cell(31, 21);
    for (x, y) in [(30, 20), (33, 23)] {
        assert_eq!(desk.ground(x, y), PATH, "cell {x}, {y}");
    }
    assert_eq!(desk.ground(29, 20), GRASS);
}

// --- named places ---

#[test]
fn cells_are_given_to_a_named_place_and_a_new_place_can_be_added() {
    let mut desk = Desk::new();
    desk.press(Control::Area(Some(0)));
    assert_eq!(desk.app.tool(), Tool::Mark);
    desk.click_cell(20, 20);
    assert_eq!(desk.app.editor().map().area_at(20, 20), Some(0));
    // Marking with no place rubs it out.
    desk.press(Control::Area(None));
    desk.click_cell(20, 20);
    assert_eq!(desk.app.editor().map().area_at(20, 20), None);
    // A new place is named by number, gets a button, and is the one in hand.
    desk.press(Control::NewArea);
    let map = desk.app.editor().map();
    assert_eq!(map.areas().len(), 2);
    assert_eq!(map.areas()[1].name, "place_1");
    desk.step(&[]);
    assert!(desk.app.button_centre(Control::Area(Some(1))).is_some());
    desk.click_cell(25, 5);
    assert_eq!(desk.app.editor().map().area_at(25, 5), Some(1));
}

// --- things ---

#[test]
fn things_are_put_down_dragged_and_erased() {
    let mut desk = Desk::new();
    // The second kind is a stall, four cells by three.
    desk.press(Control::Kind(1));
    assert_eq!(desk.app.tool(), Tool::Thing);
    desk.click_cell(20, 5);
    let map = desk.app.editor().map();
    let stall = map.thing_named("stall_1").expect("a stall");
    assert_eq!(map.things()[stall].at, (20, 5));
    assert_eq!(desk.on_layer(THINGS_LAYER), 2);
    // Pressed on the stall and let go eight cells east, it moves there.
    let (from, to) = (desk.app.cell_centre(21, 6), desk.app.cell_centre(28, 6));
    desk.step(&[Desk::moved(from), Desk::down(from, MouseButton::Left)]);
    desk.step(&[Desk::moved(to)]);
    desk.step(&[Desk::up(to, MouseButton::Left)]);
    let map = desk.app.editor().map();
    assert_eq!(
        map.things()[map.thing_named("stall_1").unwrap()].at,
        (28, 6)
    );
    // The erase tool takes away the thing clicked.
    desk.press(Control::Tool(Tool::Erase));
    desk.click_cell(4, 4);
    assert!(desk.app.editor().map().thing_named("house_1").is_none());
    assert_eq!(desk.on_layer(THINGS_LAYER), 1);
}

// --- selecting, copying and pasting ---

#[test]
fn a_region_is_dragged_out_copied_and_pasted_at_the_pointer() {
    let mut desk = Desk::new();
    desk.press(Control::Tool(Tool::Select));
    // Round the pond, six cells by six.
    let (from, to) = (desk.app.cell_centre(29, 19), desk.app.cell_centre(34, 24));
    desk.step(&[Desk::moved(from), Desk::down(from, MouseButton::Left)]);
    desk.step(&[Desk::moved(to)]);
    desk.step(&[Desk::up(to, MouseButton::Left)]);
    assert_eq!(
        desk.app.selection(),
        Some(Region {
            x: 29,
            y: 19,
            cols: 6,
            rows: 6
        })
    );
    assert_eq!(desk.app.status()[0], "Select: 6 by 6; brush 1");
    desk.key(Key::KeyC, true);
    assert_eq!(desk.app.editor().clip_size(), Some((6, 6)));
    // Pasted with its corner under the pointer.
    desk.step(&[Desk::moved(desk.app.cell_centre(10, 20))]);
    desk.key(Key::KeyV, true);
    assert_eq!(desk.ground(11, 21), WATER);
    assert_eq!(desk.ground(14, 24), WATER);
    assert_eq!(desk.ground(10, 20), GRASS);
    // And by the panel's buttons, which are not over the map: nothing is pasted from there.
    desk.press(Control::Copy);
    desk.press(Control::Paste);
    assert_eq!(desk.app.editor().clip_size(), Some((6, 6)));
}

// --- undoing and saving ---

#[test]
fn undo_redo_and_save_work_from_the_keys_and_the_panel() {
    let mut desk = Desk::new();
    desk.press(Control::Ground(WATER));
    desk.click_cell(5, 20);
    desk.press(Control::Undo);
    assert_eq!(desk.ground(5, 20), GRASS);
    desk.press(Control::Redo);
    assert_eq!(desk.ground(5, 20), WATER);
    desk.key(Key::KeyZ, true);
    assert_eq!(desk.ground(5, 20), GRASS);
    desk.key(Key::KeyY, true);
    assert_eq!(desk.ground(5, 20), WATER);
    // Without Control a letter does nothing.
    desk.key(Key::KeyZ, false);
    assert_eq!(desk.ground(5, 20), WATER);
    // Save hands the map's text over once, and the map counts as saved.
    assert!(desk.app.take_save().is_none());
    desk.key(Key::KeyS, true);
    let text = desk.app.take_save().expect("a save");
    assert_eq!(&Map::parse(&text).unwrap(), desk.app.editor().map());
    assert!(desk.app.take_save().is_none());
    assert!(desk.app.status()[2].ends_with("saved"));
    desk.press(Control::Save);
    assert!(desk.app.take_save().is_some());
}

// --- the view ---

#[test]
fn the_map_is_dragged_with_the_right_button_and_zoomed_with_the_wheel() {
    let mut desk = Desk::new();
    let centre = desk.app.view().centre();
    let (from, to) = ((600.0, 500.0), (700.0, 460.0));
    desk.step(&[Desk::moved(from), Desk::down(from, MouseButton::Right)]);
    desk.step(&[Desk::moved(to)]);
    desk.step(&[Desk::up(to, MouseButton::Right)]);
    // Dragged 100 right and 40 up, the view's middle moves the other way.
    assert_eq!(
        desk.app.view().centre(),
        (centre.0 - 100.0, centre.1 + 40.0)
    );
    // Nothing was painted by it.
    assert!(!desk.app.editor().changed());
    // The wheel zooms about the pointer, in for a turn away and out for a turn toward.
    let under = desk.app.view().cell_at(to);
    desk.step(&[InputEvent::Wheel { dx: 0.0, dy: -40.0 }]);
    assert!(desk.app.view().zoom() > 1.1, "{}", desk.app.view().zoom());
    assert_eq!(desk.app.view().cell_at(to), under);
    desk.step(&[InputEvent::Wheel { dx: 0.0, dy: 80.0 }]);
    assert!(desk.app.view().zoom() < 0.95, "{}", desk.app.view().zoom());
    // Over the panel the wheel leaves the map alone.
    let zoom = desk.app.view().zoom();
    desk.step(&[
        Desk::moved((PANEL_X + 50.0, 500.0)),
        InputEvent::Wheel { dx: 0.0, dy: 40.0 },
    ]);
    assert_eq!(desk.app.view().zoom(), zoom);
}

#[test]
fn a_click_on_the_minimap_moves_the_view_there() {
    let mut desk = Desk::new();
    // The minimap's point for the map's cell 30, 20.
    desk.click(desk.app.minimap_point(30, 20));
    let (x, y) = desk.app.view().centre();
    assert!(
        (x - 30.5 * 32.0).abs() < 1.0 && (y - 20.5 * 32.0).abs() < 1.0,
        "{x}, {y}"
    );
    // A click on the panel beside it paints nothing and moves nothing.
    assert!(!desk.app.editor().changed());
}

#[test]
fn hidden_layers_are_not_drawn() {
    let mut desk = Desk::new();
    for (layer, drawn_on, shown) in [
        (Layer::Ground, GROUND_LAYER, 1200),
        (Layer::Areas, AREAS_LAYER, 30),
        (Layer::Things, THINGS_LAYER, 1),
        (Layer::Grid, GRID_LAYER, 72),
    ] {
        assert_eq!(desk.on_layer(drawn_on), shown, "{layer:?}");
        desk.press(Control::Toggle(layer));
        assert_eq!(desk.on_layer(drawn_on), 0, "{layer:?} hidden");
        desk.press(Control::Toggle(layer));
        assert_eq!(desk.on_layer(drawn_on), shown, "{layer:?} shown again");
    }
    // Zoomed far out the grid's lines are left off, with the layer still on.
    desk.step(&[
        Desk::moved((500.0, 500.0)),
        InputEvent::Wheel { dx: 0.0, dy: 400.0 },
    ]);
    assert!(desk.app.view().zoom() < 0.5);
    assert_eq!(desk.on_layer(GRID_LAYER), 0);
}

/// Trees block sight (decided Nov 15, `DECISIONS.md`, "trees block sight"), and the editor says
/// so of the cell under the pointer.
#[test]
fn the_status_says_when_a_cell_cannot_be_seen_through() {
    let mut desk = Desk::new();
    desk.step(&[Desk::moved(desk.app.cell_centre(36, 2))]);
    assert_eq!(
        desk.app.status()[1],
        "cell 36, 2: trees, can't be seen through, no place"
    );
    desk.step(&[Desk::moved(desk.app.cell_centre(20, 20))]);
    assert_eq!(desk.app.status()[1], "cell 20, 20: grass, no place");
}

/// A building with an inside (map build 5; `DECISIONS.md`, Nov 15, "map build 5, insides"): the
/// status names it as any thing, and says the cell is inside it, and which is its door.
#[test]
fn the_status_says_when_a_cell_is_inside_a_building_and_which_is_its_door() {
    let map = lay_out(
        r#"{ "size": [40, 30], "tile": 32,
             "grounds": [ { "name": "grass", "letter": "g", "walk": true, "rank": 0 } ],
             "fill": "grass",
             "steps": [
               { "do": "area", "name": "mill", "at": [2, 2], "size": [6, 5] },
               { "do": "thing", "kind": "house", "at": [3, 3], "size": [4, 3],
                 "inside": { "door": ["south", 1] } },
               { "do": "thing", "kind": "house", "at": [20, 3], "size": [4, 3] }
             ] }"#,
    )
    .unwrap_or_else(|errors| panic!("{errors:#?}"));
    let mut desk = Desk::with(map);
    desk.step(&[Desk::moved(desk.app.cell_centre(5, 4))]);
    assert_eq!(
        desk.app.status()[1],
        "cell 5, 4: grass, mill, house_1, inside"
    );
    desk.step(&[Desk::moved(desk.app.cell_centre(4, 5))]);
    assert_eq!(
        desk.app.status()[1],
        "cell 4, 5: grass, mill, house_1, inside, door south"
    );
    // A house without an inside is named as before.
    desk.step(&[Desk::moved(desk.app.cell_centre(21, 4))]);
    assert_eq!(desk.app.status()[1], "cell 21, 4: grass, no place, house_2");
}
