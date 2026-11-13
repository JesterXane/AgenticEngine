//! Keys and pads (track G, M1 step 4): automatic nearest focus in each direction with
//! overrides, a fixed tie-break, no wrap by default, tab order, focus remembered per screen,
//! and the last-device mode; plus a replay golden.

mod common;

use common::*;
use engine_core::state_hash::state_hash;
use engine_platform::input::{InputEvent, Key, PadButton};
use engine_testkit::replay::{Checkpoint, assert_golden, replay};
use engine_ui::focus::nearest;
use engine_ui::{
    Arrange, Direction, InputMode, Length, Neighbour, Rect, ScreenSpec, Spec, UiEvent, WidgetId,
};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn button_at(x: f64, y: f64) -> Spec {
    Spec::button("")
        .size(Length::Px(20.0), Length::Px(10.0))
        .at((0.0, 0.0), (x, y))
}

/// A 3x3 grid of buttons 40 apart, opened, in navigate mode.
fn grid() -> (engine_ui::Ui, Vec<WidgetId>) {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let root = ui.root(screen);
    let ids = (0..9)
        .map(|i| {
            ui.add(
                root,
                button_at(40.0 * (i % 3) as f64, 40.0 * (i / 3) as f64),
            )
        })
        .collect();
    ui.open(screen);
    ui.set_mode(InputMode::Navigate);
    ui.layout(&fonts());
    (ui, ids)
}

fn press(ui: &mut engine_ui::Ui, key: Key) -> Vec<UiEvent> {
    let mut map = map();
    step(ui, &mut map, &fonts(), &tap(key))
}

#[test]
fn nearest_picks_the_closest_that_way_preferring_the_same_row() {
    let from = Rect::new(0.0, 0.0, 10.0, 10.0);
    let candidates = [
        Rect::new(100.0, 0.0, 10.0, 10.0), // same row, far
        Rect::new(30.0, 40.0, 10.0, 10.0), // closer, but below
        Rect::new(-50.0, 0.0, 10.0, 10.0), // the other way
    ];
    assert_eq!(
        nearest(&from, Direction::Right, &candidates, false),
        Some(0)
    );
    assert_eq!(nearest(&from, Direction::Down, &candidates, false), Some(1));
    assert_eq!(nearest(&from, Direction::Left, &candidates, false), Some(2));
    assert_eq!(
        nearest(&from, Direction::Up, &candidates, false),
        None,
        "no wrap"
    );
}

#[test]
fn ties_go_to_the_earlier_widget_in_tree_order() {
    let from = Rect::new(50.0, 0.0, 10.0, 10.0);
    // Two below, mirrored left and right: the same score.
    let candidates = [
        Rect::new(80.0, 40.0, 10.0, 10.0),
        Rect::new(20.0, 40.0, 10.0, 10.0),
    ];
    assert_eq!(nearest(&from, Direction::Down, &candidates, false), Some(0));
    let swapped = [candidates[1], candidates[0]];
    assert_eq!(nearest(&from, Direction::Down, &swapped, false), Some(0));
}

#[test]
fn wrapping_goes_to_the_farthest_the_other_way() {
    let from = Rect::new(80.0, 0.0, 10.0, 10.0);
    let candidates = [
        Rect::new(40.0, 0.0, 10.0, 10.0),
        Rect::new(0.0, 0.0, 10.0, 10.0),
    ];
    assert_eq!(nearest(&from, Direction::Right, &candidates, false), None);
    assert_eq!(nearest(&from, Direction::Right, &candidates, true), Some(1));
}

#[test]
fn opening_a_screen_focuses_its_first_widget() {
    let (ui, ids) = grid();
    assert_eq!(ui.focused(), Some(ids[0]));
}

#[test]
fn arrows_move_through_a_grid_and_stop_at_its_edges() {
    let (mut ui, ids) = grid();
    assert_eq!(
        press(&mut ui, Key::ArrowRight),
        [UiEvent::FocusMoved(ids[1])]
    );
    press(&mut ui, Key::ArrowDown);
    assert_eq!(ui.focused(), Some(ids[4]));
    press(&mut ui, Key::ArrowDown);
    press(&mut ui, Key::ArrowRight);
    assert_eq!(ui.focused(), Some(ids[8]));
    assert_eq!(press(&mut ui, Key::ArrowRight), [], "no wrap");
    assert_eq!(press(&mut ui, Key::ArrowDown), []);
    assert_eq!(ui.focused(), Some(ids[8]));
    press(&mut ui, Key::ArrowUp);
    press(&mut ui, Key::ArrowLeft);
    assert_eq!(ui.focused(), Some(ids[4]));
}

#[test]
fn a_pad_drives_focus_through_the_same_actions() {
    let (mut ui, ids) = grid();
    let mut map = map();
    let pad = |button| {
        [
            InputEvent::PadButtonDown { pad: 0, button },
            InputEvent::PadButtonUp { pad: 0, button },
        ]
    };
    step(&mut ui, &mut map, &fonts(), &pad(PadButton::DPadDown));
    assert_eq!(ui.focused(), Some(ids[3]));
    let events = step(&mut ui, &mut map, &fonts(), &pad(PadButton::South));
    assert_eq!(events, [UiEvent::Activated(ids[3])]);
}

#[test]
fn a_screen_can_wrap() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec {
        wrap: true,
        ..ScreenSpec::default()
    });
    let root = ui.root(screen);
    let a = ui.add(root, button_at(0.0, 0.0));
    let b = ui.add(root, button_at(40.0, 0.0));
    let c = ui.add(root, button_at(80.0, 0.0));
    ui.open(screen);
    ui.set_mode(InputMode::Navigate);
    press(&mut ui, Key::ArrowLeft);
    assert_eq!(ui.focused(), Some(c));
    press(&mut ui, Key::ArrowRight);
    assert_eq!(ui.focused(), Some(a));
    press(&mut ui, Key::KeyQ);
    assert_eq!(ui.focused(), Some(c), "tab order wraps too");
    let _ = b;
}

#[test]
fn irregular_layouts_move_to_the_nearest_overlapping_widget() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let root = ui.root(screen);
    // A wide button on top; two below it, the right one nearer in a straight line from the
    // top button's centre, the left one overlapping its span and nearer down.
    let top = ui.add(
        root,
        Spec::button("")
            .size(Length::Px(100.0), Length::Px(10.0))
            .at((0.0, 0.0), (0.0, 0.0)),
    );
    let below_left = ui.add(root, button_at(0.0, 30.0));
    let far_right = ui.add(root, button_at(150.0, 20.0));
    ui.open(screen);
    ui.set_mode(InputMode::Navigate);
    press(&mut ui, Key::ArrowDown);
    assert_eq!(ui.focused(), Some(below_left));
    press(&mut ui, Key::ArrowUp);
    assert_eq!(ui.focused(), Some(top));
    press(&mut ui, Key::ArrowRight);
    assert_eq!(ui.focused(), Some(far_right));
}

#[test]
fn disabled_and_hidden_widgets_are_skipped() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let root = ui.root(screen);
    let a = ui.add(root, button_at(0.0, 0.0));
    let _disabled = ui.add(root, button_at(40.0, 0.0).disabled());
    let _hidden = ui.add(root, button_at(80.0, 0.0).hidden());
    let d = ui.add(root, button_at(120.0, 0.0));
    ui.open(screen);
    ui.set_mode(InputMode::Navigate);
    assert_eq!(ui.focused(), Some(a));
    press(&mut ui, Key::ArrowRight);
    assert_eq!(ui.focused(), Some(d));
}

#[test]
fn explicit_neighbours_override_or_stop_the_automatic_move() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let root = ui.root(screen);
    let a = ui.add(root, button_at(0.0, 0.0));
    let b = ui.add(root, button_at(40.0, 0.0));
    let c = ui.add(root, button_at(80.0, 0.0));
    ui.set_spec(
        a,
        button_at(0.0, 0.0).neighbour(Direction::Right, Neighbour::To(c)),
    );
    ui.set_spec(
        c,
        button_at(80.0, 0.0).neighbour(Direction::Left, Neighbour::Stop),
    );
    ui.open(screen);
    ui.set_mode(InputMode::Navigate);
    press(&mut ui, Key::ArrowRight);
    assert_eq!(ui.focused(), Some(c));
    assert_eq!(press(&mut ui, Key::ArrowLeft), []);
    assert_eq!(ui.focused(), Some(c));
    let _ = b;
}

#[test]
fn tab_order_follows_the_tree_without_wrapping() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let root = ui.root(screen);
    let column = ui.add(
        root,
        Spec::group().arrange(Arrange::stack(engine_ui::Axis::Vertical, 2.0)),
    );
    let first = ui.add(
        column,
        Spec::button("A").size(Length::Px(20.0), Length::Px(10.0)),
    );
    let second = ui.add(
        column,
        Spec::button("B").size(Length::Px(20.0), Length::Px(10.0)),
    );
    let after = ui.add(root, button_at(200.0, 0.0));
    ui.open(screen);
    ui.set_mode(InputMode::Navigate);
    press(&mut ui, Key::Tab);
    assert_eq!(ui.focused(), Some(second));
    press(&mut ui, Key::Tab);
    assert_eq!(ui.focused(), Some(after));
    assert_eq!(press(&mut ui, Key::Tab), [], "no wrap");
    press(&mut ui, Key::KeyQ);
    press(&mut ui, Key::KeyQ);
    assert_eq!(ui.focused(), Some(first));
}

#[test]
fn each_screen_remembers_its_focus() {
    let (mut ui, ids) = grid();
    press(&mut ui, Key::ArrowRight);
    press(&mut ui, Key::ArrowDown);
    assert_eq!(ui.focused(), Some(ids[4]));
    let options = ui.add_screen(ScreenSpec::default());
    let back = ui.add(ui.root(options), button_at(0.0, 0.0));
    let other = ui.add(ui.root(options), button_at(0.0, 40.0));
    ui.open(options);
    assert_eq!(ui.focused(), Some(back));
    press(&mut ui, Key::ArrowDown);
    assert_eq!(ui.focused(), Some(other));
    ui.close();
    assert_eq!(ui.focused(), Some(ids[4]), "the menu's focus came back");
    ui.open(options);
    assert_eq!(ui.focused(), Some(other), "and the options screen's");
}

#[test]
fn a_screens_default_focus_wins_on_first_open() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let _a = ui.add(ui.root(screen), button_at(0.0, 0.0));
    let b = ui.add(ui.root(screen), button_at(40.0, 0.0));
    ui.set_default_focus(screen, b);
    ui.open(screen);
    assert_eq!(ui.focused(), Some(b));
}

#[test]
fn only_the_top_screen_takes_input() {
    let (mut ui, ids) = grid();
    let modal = ui.add_screen(ScreenSpec::default());
    let ok = ui.add(ui.root(modal), button_at(200.0, 100.0));
    ui.open(modal);
    assert_eq!(
        press(&mut ui, Key::ArrowLeft),
        [],
        "the grid below can't be reached"
    );
    assert_eq!(ui.focused(), Some(ok));
    assert_eq!(press(&mut ui, Key::Escape), [UiEvent::Back(modal)]);
    let _ = ids;
}

#[test]
fn the_first_navigation_press_reveals_focus_without_acting() {
    let (mut ui, ids) = grid();
    ui.set_mode(InputMode::Pointer);
    assert!(ui.ring().is_none(), "no ring for the mouse");
    assert_eq!(press(&mut ui, Key::ArrowRight), []);
    assert_eq!(ui.mode(), InputMode::Navigate);
    assert_eq!(ui.focused(), Some(ids[0]), "revealed, not moved");
    assert!(ui.ring().is_some());
    assert_eq!(
        press(&mut ui, Key::ArrowRight),
        [UiEvent::FocusMoved(ids[1])]
    );
}

#[test]
fn moving_the_mouse_returns_to_pointer_mode_and_a_touch_to_touch_mode() {
    let (mut ui, _) = grid();
    let mut map = map();
    step(&mut ui, &mut map, &fonts(), &[mouse_move(300.0, 170.0)]);
    assert_eq!(ui.mode(), InputMode::Pointer);
    assert!(ui.ring().is_none());
    step(&mut ui, &mut map, &fonts(), &[touch_down(5, 300.0, 170.0)]);
    assert_eq!(ui.mode(), InputMode::Touch);
    step(&mut ui, &mut map, &fonts(), &tap(Key::ArrowDown));
    assert_eq!(ui.mode(), InputMode::Navigate);
}

#[test]
fn a_still_mouse_doesnt_take_the_mode_back() {
    let (mut ui, _) = grid();
    let mut map = map();
    step(&mut ui, &mut map, &fonts(), &[mouse_move(300.0, 170.0)]);
    step(&mut ui, &mut map, &fonts(), &tap(Key::ArrowDown));
    assert_eq!(ui.mode(), InputMode::Navigate);
    step(&mut ui, &mut map, &fonts(), &[]);
    assert_eq!(
        ui.mode(),
        InputMode::Navigate,
        "the mouse resting where it was"
    );
}

#[test]
fn the_ring_glides_to_the_new_focus_over_its_steps() {
    let (mut ui, ids) = grid();
    let margin = 2.0;
    let target = |id| {
        let r = ui_rect(&ui, id);
        Rect::new(
            r.x - margin,
            r.y - margin,
            r.width + 2.0 * margin,
            r.height + 2.0 * margin,
        )
    };
    fn ui_rect(ui: &engine_ui::Ui, id: WidgetId) -> Rect {
        ui.rect(id)
    }
    let start = target(ids[0]);
    let end = target(ids[1]);
    let mut map = map();
    step(&mut ui, &mut map, &fonts(), &tap(Key::ArrowRight));
    let first = ui.ring().unwrap();
    assert!(
        first.x > start.x && first.x < end.x,
        "{first:?} between {start:?} and {end:?}"
    );
    for _ in 0..3 {
        step(&mut ui, &mut map, &fonts(), &[]);
    }
    assert!(
        rect_close(ui.ring().unwrap(), end),
        "arrived after the theme's 4 steps"
    );
}

// Replay: the same inputs reach the same UI states on every run and build.

/// GOLDEN: recorded on its first run, 2026-11-13, the same natively and as Wasm in Node.
const NAVIGATION_GOLDEN: [Checkpoint; 4] = [
    (0, 0xf8a0aa5c236e7b97),
    (4, 0xd25cf94aba888c90),
    (8, 0x4117e28f18514968),
    (10, 0xde73b524b3df77f9),
];

#[test]
fn a_scripted_navigation_replays_to_its_golden_hashes() {
    let (mut ui, _) = grid();
    ui.set_mode(InputMode::Pointer);
    let script: Vec<Vec<InputEvent>> = vec![
        tap(Key::ArrowDown).to_vec(),
        tap(Key::ArrowDown).to_vec(),
        tap(Key::ArrowRight).to_vec(),
        vec![],
        tap(Key::Enter).to_vec(),
        tap(Key::Tab).to_vec(),
        vec![mouse_move(45.0, 45.0)],
        vec![],
        tap(Key::ArrowUp).to_vec(),
        tap(Key::ArrowLeft).to_vec(),
    ];
    let mut map = map();
    let fonts = fonts();
    let checkpoints = replay(&mut ui, &script, 4, |ui, events| {
        step(ui, &mut map, &fonts, events);
    });
    assert_golden(&checkpoints, &NAVIGATION_GOLDEN);
}

#[test]
fn the_state_hash_changes_with_focus() {
    let (mut ui, _) = grid();
    let before = state_hash(&ui);
    press(&mut ui, Key::ArrowRight);
    assert_ne!(state_hash(&ui), before);
}

// Held-direction repeat (Nov 9: game settings, by default 0.4 s, then every 0.1 s).

fn held_steps(
    ui: &mut engine_ui::Ui,
    map: &mut engine_platform::input::ActionMap<Action>,
    steps: u32,
) -> Vec<u32> {
    // Steps (from 1) on which focus moved.
    let fonts = fonts();
    (1..=steps)
        .filter(|_| {
            step(ui, map, &fonts, &[])
                .iter()
                .any(|e| matches!(e, UiEvent::FocusMoved(_)))
        })
        .collect()
}

fn column(n: usize) -> (engine_ui::Ui, Vec<WidgetId>) {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let root = ui.root(screen);
    let ids = (0..n)
        .map(|i| ui.add(root, button_at(0.0, 12.0 * i as f64)))
        .collect();
    ui.open(screen);
    ui.set_mode(InputMode::Navigate);
    (ui, ids)
}

#[test]
fn holding_a_direction_repeats_after_the_delay_then_at_the_interval() {
    let (mut ui, ids) = column(10);
    let mut map = map();
    let fonts = fonts();
    let events = step(
        &mut ui,
        &mut map,
        &fonts,
        &[InputEvent::KeyDown {
            key: Key::ArrowDown,
            repeat: false,
        }],
    );
    assert_eq!(
        events,
        [UiEvent::FocusMoved(ids[1])],
        "the press moves at once"
    );
    // At 60 steps a second: 0.4 s is 24 steps, 0.1 s is 6.
    assert_eq!(held_steps(&mut ui, &mut map, 36), [24, 30, 36]);
    assert_eq!(ui.focused(), Some(ids[4]));
    step(
        &mut ui,
        &mut map,
        &fonts,
        &[InputEvent::KeyUp {
            key: Key::ArrowDown,
        }],
    );
    assert_eq!(
        held_steps(&mut ui, &mut map, 30),
        Vec::<u32>::new(),
        "released"
    );
}

#[test]
fn a_new_press_restarts_the_delay() {
    let (mut ui, _) = column(10);
    let mut map = map();
    let fonts = fonts();
    let down = InputEvent::KeyDown {
        key: Key::ArrowDown,
        repeat: false,
    };
    step(&mut ui, &mut map, &fonts, &[down]);
    held_steps(&mut ui, &mut map, 20);
    step(
        &mut ui,
        &mut map,
        &fonts,
        &[
            InputEvent::KeyUp {
                key: Key::ArrowDown,
            },
            down,
        ],
    );
    assert_eq!(held_steps(&mut ui, &mut map, 24), [24]);
}

#[test]
fn the_repeat_timing_is_the_games_setting() {
    let mut ui = engine_ui::Ui::new(
        engine_ui::UiConfig {
            theme: theme(),
            layer: 100,
            texts: 1000..1100,
            repeat: engine_ui::Repeat {
                delay: 0.25,
                every: 0.05,
            },
            step_seconds: 1.0 / 60.0,
        },
        engine_ui::UiSettings::DEFAULT,
    );
    ui.set_area(VIEW, VIEW);
    let screen = ui.add_screen(ScreenSpec::default());
    let root = ui.root(screen);
    for i in 0..10 {
        ui.add(root, button_at(0.0, 12.0 * i as f64));
    }
    ui.open(screen);
    ui.set_mode(InputMode::Navigate);
    let mut map = map();
    step(
        &mut ui,
        &mut map,
        &fonts(),
        &[InputEvent::KeyDown {
            key: Key::ArrowDown,
            repeat: false,
        }],
    );
    // 0.25 s is 15 steps, 0.05 s is 3.
    assert_eq!(held_steps(&mut ui, &mut map, 21), [15, 18, 21]);
}

#[test]
fn a_held_direction_steps_a_slider_too() {
    let mut ui = ui();
    let screen = ui.add_screen(ScreenSpec::default());
    let slider = ui.add(ui.root(screen), Spec::slider(0.0, 0.0, 1.0, 0.1));
    ui.open(screen);
    ui.set_mode(InputMode::Navigate);
    let mut map = map();
    let fonts = fonts();
    step(
        &mut ui,
        &mut map,
        &fonts,
        &[InputEvent::KeyDown {
            key: Key::ArrowRight,
            repeat: false,
        }],
    );
    for _ in 0..30 {
        step(&mut ui, &mut map, &fonts, &[]);
    }
    // The press, then repeats at steps 24 and 30.
    assert!((ui.slider_value(slider).unwrap() - 0.3).abs() < 1e-9);
}
