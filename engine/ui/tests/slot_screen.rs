//! The save-slot screen built from the UI's widgets (track G, M14 step 8): one button per slot
//! from `Slots::list`, rebuilt with the list builder, slots that can't be used disabled, and
//! activations mapped back to their slots; plus a replay golden.

mod common;

use common::*;
use engine_platform::input::{InputEvent, Key};
use engine_platform::storage::slots::{Slot, SlotEntry, SlotMeta, SlotState};
use engine_platform::viewport::Insets;
use engine_testkit::replay::{Checkpoint, assert_golden, replay};
use engine_ui::slot_screen::{Purpose, SlotLook, SlotScreen};
use engine_ui::{InputMode, Kind, UiEvent};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn look() -> SlotLook {
    SlotLook {
        panel: panel_look(),
        width: 220.0,
        list_height: 100.0,
        spacing: 4.0,
        padding: Insets::all(8.0),
    }
}

fn meta(day: u8) -> SlotMeta {
    SlotMeta {
        saved_at_ms: 0,
        playtime_ms: 0,
        build: "0.1.0".into(),
        version: 1,
        sequence: day as u64,
        game: format!("Day {day}").into_bytes(),
        thumbnail: None,
    }
}

fn entries() -> Vec<SlotEntry> {
    vec![
        SlotEntry {
            slot: Slot::Manual(1),
            state: SlotState::Saved(meta(4)),
        },
        SlotEntry {
            slot: Slot::Manual(2),
            state: SlotState::Empty,
        },
        SlotEntry {
            slot: Slot::Auto(1),
            state: SlotState::Damaged {
                error: "checksum".into(),
            },
        },
        SlotEntry {
            slot: Slot::Auto(2),
            state: SlotState::Newer { found: 9 },
        },
    ]
}

/// The game's own wording for a slot.
fn label(entry: &SlotEntry) -> String {
    let name = match entry.slot {
        Slot::Manual(n) => format!("Slot {n}"),
        Slot::Auto(n) => format!("Auto {n}"),
    };
    let what = match &entry.state {
        SlotState::Empty => "Empty".to_string(),
        SlotState::Saved(meta) => String::from_utf8_lossy(&meta.game).into_owned(),
        SlotState::Damaged { .. } => "Damaged".to_string(),
        SlotState::Newer { .. } => "From a newer version".to_string(),
    };
    format!("{name}: {what}")
}

fn text(ui: &engine_ui::Ui, id: engine_ui::WidgetId) -> String {
    match &ui.spec(id).kind {
        Kind::Button { text } => text.clone(),
        other => panic!("{other:?}"),
    }
}

fn screen(purpose: Purpose) -> (engine_ui::Ui, SlotScreen) {
    let mut ui = ui();
    let slots = SlotScreen::new(&mut ui, &look(), "Load");
    slots.show(&mut ui, &entries(), &label, purpose);
    ui.open(slots.screen);
    (ui, slots)
}

#[test]
fn each_slot_is_a_button_with_the_games_label() {
    let (ui, slots) = screen(Purpose::Load);
    let buttons = ui.children(slots.list).to_vec();
    let labels: Vec<String> = buttons.iter().map(|&b| text(&ui, b)).collect();
    assert_eq!(
        labels,
        [
            "Slot 1: Day 4",
            "Slot 2: Empty",
            "Auto 1: Damaged",
            "Auto 2: From a newer version"
        ]
    );
    let slots_of: Vec<Option<Slot>> = buttons.iter().map(|&b| slots.slot_of(&ui, b)).collect();
    assert_eq!(
        slots_of,
        [
            Some(Slot::Manual(1)),
            Some(Slot::Manual(2)),
            Some(Slot::Auto(1)),
            Some(Slot::Auto(2))
        ]
    );
    assert_eq!(slots.slot_of(&ui, slots.back), None);
}

#[test]
fn loading_offers_only_saved_slots_and_saving_never_a_newer_one() {
    let (ui, slots) = screen(Purpose::Load);
    let enabled: Vec<bool> = ui
        .children(slots.list)
        .iter()
        .map(|&b| ui.spec(b).enabled)
        .collect();
    assert_eq!(enabled, [true, false, false, false]);
    let (ui, slots) = screen(Purpose::Save);
    let enabled: Vec<bool> = ui
        .children(slots.list)
        .iter()
        .map(|&b| ui.spec(b).enabled)
        .collect();
    assert_eq!(
        enabled,
        [true, true, true, false],
        "a damaged slot may be saved over"
    );
}

#[test]
fn choosing_a_slot_reports_it_and_back_reports_back() {
    let (mut ui, slots) = screen(Purpose::Save);
    ui.set_mode(InputMode::Navigate);
    let fonts = fonts();
    let mut map = map();
    step(&mut ui, &mut map, &fonts, &tap(Key::ArrowDown));
    let events = step(&mut ui, &mut map, &fonts, &tap(Key::Enter));
    let chosen = events.iter().find_map(|e| match e {
        UiEvent::Activated(id) => slots.slot_of(&ui, *id),
        _ => None,
    });
    assert_eq!(chosen, Some(Slot::Manual(2)));
    assert_eq!(
        step(&mut ui, &mut map, &fonts, &tap(Key::Escape)),
        [UiEvent::Back(slots.screen)]
    );
}

#[test]
fn showing_the_list_again_keeps_focus_on_the_same_slot() {
    let (mut ui, slots) = screen(Purpose::Save);
    ui.set_mode(InputMode::Navigate);
    let fonts = fonts();
    let mut map = map();
    step(&mut ui, &mut map, &fonts, &tap(Key::ArrowDown));
    let focused = ui.focused();
    // Slot 2 is saved now: the same widget, with a new label.
    let mut after = entries();
    after[1].state = SlotState::Saved(meta(5));
    slots.show(&mut ui, &after, &label, Purpose::Save);
    assert_eq!(ui.focused(), focused);
    assert_eq!(text(&ui, focused.unwrap()), "Slot 2: Day 5");
}

#[test]
fn the_screen_fits_without_overflow_at_200_percent_text() {
    let mut ui = ui_with(engine_ui::UiSettings::new(1.0, 2.0));
    let area = engine_ui::Rect::new(0.0, 0.0, 640.0, 400.0);
    ui.set_area(area, area);
    let wide = SlotLook {
        width: 480.0,
        ..look()
    };
    let slots = SlotScreen::new(&mut ui, &wide, "Load");
    slots.show(&mut ui, &entries(), &label, Purpose::Load);
    ui.open(slots.screen);
    let fonts = fonts();
    ui.layout(&fonts);
    assert_eq!(ui.overflows(&fonts), []);
}

/// GOLDEN: recorded on its first run, 2026-11-13, the same natively and as Wasm in Node.
const SLOT_SCREEN_GOLDEN: [Checkpoint; 3] = [
    (0, 0x8a0b2dbc1cdcae02),
    (4, 0x01d77e6bb8aee2b4),
    (6, 0x396b5b337319fac8),
];

#[test]
fn a_scripted_slot_choice_replays_to_its_golden_hashes() {
    let (mut ui, _) = screen(Purpose::Save);
    let script: Vec<Vec<InputEvent>> = vec![
        tap(Key::ArrowDown).to_vec(),
        tap(Key::ArrowDown).to_vec(),
        tap(Key::ArrowDown).to_vec(),
        tap(Key::ArrowUp).to_vec(),
        tap(Key::Enter).to_vec(),
        tap(Key::Escape).to_vec(),
    ];
    let mut map = map();
    let fonts = fonts();
    let checkpoints = replay(&mut ui, &script, 4, |ui, events| {
        step(ui, &mut map, &fonts, events);
    });
    assert_golden(&checkpoints, &SLOT_SCREEN_GOLDEN);
}
