//! A save-slot screen from the UI's widgets (track G, M14): a title, a scroll list with one
//! button per slot from `Slots::list`, and a Back button. The game words each slot (its own
//! summary bytes are its business) and says whether the player is loading or saving; slots that
//! can't be used for that are disabled. Rebuilt with the list builder, so focus stays on the
//! same slot as its label changes.

use crate::spec::{Align, Arrange, Axis, Cross, Length, Spec, TextAlign, WidgetId};
use crate::style::NineSlice;
use crate::ui::{ScreenId, ScreenSpec, Ui};
use engine_platform::storage::slots::{Slot, SlotEntry, SlotState};
use engine_platform::viewport::Insets;

/// What the slots are chosen for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// Only saved slots can be chosen.
    Load,
    /// Any slot but one from a newer version of the game (never overwritten).
    Save,
}

/// How the slot screen looks (logical pixels at UI scale 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlotLook {
    pub panel: NineSlice,
    pub width: f64,
    pub list_height: f64,
    pub spacing: f64,
    pub padding: Insets,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotScreen {
    pub screen: ScreenId,
    pub title: WidgetId,
    pub list: WidgetId,
    pub back: WidgetId,
}

/// A list key for each slot: manual slots by number, auto slots above them.
fn key(slot: Slot) -> u64 {
    match slot {
        Slot::Manual(n) => n as u64,
        Slot::Auto(n) => (1 << 32) | n as u64,
    }
}

fn slot_of_key(key: u64) -> Option<Slot> {
    let n = (key & 0xffff_ffff) as u32;
    match key >> 32 {
        0 if n > 0 => Some(Slot::Manual(n)),
        1 if n > 0 => Some(Slot::Auto(n)),
        _ => None,
    }
}

impl SlotScreen {
    /// Builds the screen (closed), with an empty list.
    pub fn new(ui: &mut Ui, look: &SlotLook, title: &str) -> SlotScreen {
        let screen = ui.add_screen(ScreenSpec::default());
        let panel = ui.add(
            ui.root(screen),
            Spec::panel(look.panel)
                .at((0.5, 0.5), (0.0, 0.0))
                .size(Length::Px(look.width), Length::Fit)
                .padding(look.padding)
                .arrange(Arrange::Stack {
                    axis: Axis::Vertical,
                    spacing: look.spacing,
                    align: Align::Start,
                    cross: Cross::Stretch,
                }),
        );
        let title = ui.add(
            panel,
            Spec::label(title).text_layout(TextAlign::Center, false),
        );
        let list = ui.add(
            panel,
            Spec::list(look.spacing).size(Length::Fill, Length::Px(look.list_height)),
        );
        let back = ui.add(panel, Spec::button("Back"));
        SlotScreen {
            screen,
            title,
            list,
            back,
        }
    }

    /// Shows `entries` (from `Slots::list`), each worded by `label`, enabled for `purpose`.
    pub fn show(
        &self,
        ui: &mut Ui,
        entries: &[SlotEntry],
        label: &dyn Fn(&SlotEntry) -> String,
        purpose: Purpose,
    ) {
        let items = entries
            .iter()
            .map(|entry| {
                let usable = match (&entry.state, purpose) {
                    (SlotState::Saved(_), _) => true,
                    (SlotState::Newer { .. }, _) => false,
                    (_, Purpose::Save) => true,
                    (_, Purpose::Load) => false,
                };
                let spec = Spec::button(&label(entry))
                    .size(Length::Fill, Length::Fit)
                    .key(key(entry.slot));
                if usable { spec } else { spec.disabled() }
            })
            .collect();
        ui.set_list(self.list, items);
    }

    /// The slot a widget of this screen stands for (`None` for Back or anything else).
    pub fn slot_of(&self, ui: &Ui, widget: WidgetId) -> Option<Slot> {
        if !ui.contains(widget) || !ui.children(self.list).contains(&widget) {
            return None;
        }
        slot_of_key(ui.spec(widget).key)
    }
}
