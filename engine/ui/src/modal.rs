//! A modal confirm: a screen with a dim backdrop over everything, a panel in the middle, a
//! message, and two buttons. Open it with [`crate::Ui::open`]; it takes input until closed, and
//! the screens below still draw. The back action on it arrives as [`crate::UiEvent::Back`],
//! which a game treats as "no". Focus starts on "no", the choice that changes nothing (my
//! judgment, for prompts such as deleting a save).

use crate::spec::{Align, Arrange, Axis, Cross, Length, Spec, TextAlign, WidgetId};
use crate::style::{NineSlice, SpriteStyle};
use crate::ui::{ScreenId, ScreenSpec, Ui};
use engine_platform::viewport::Insets;

/// The widgets of a confirm the game reacts to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Confirm {
    pub screen: ScreenId,
    pub message: WidgetId,
    pub yes: WidgetId,
    pub no: WidgetId,
}

/// How a confirm looks: its backdrop, its panel, the panel's padding and width, and the space
/// between its parts (logical pixels at UI scale 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConfirmLook {
    pub backdrop: SpriteStyle,
    pub panel: NineSlice,
    pub padding: Insets,
    pub width: f64,
    pub spacing: f64,
}

/// Builds a confirm screen (closed).
pub fn confirm(ui: &mut Ui, look: &ConfirmLook, message: &str, yes: &str, no: &str) -> Confirm {
    let screen = ui.add_screen(ScreenSpec {
        backdrop: Some(look.backdrop),
        wrap: false,
        default_focus: None,
    });
    let root = ui.root(screen);
    let panel = ui.add(
        root,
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
    let message = ui.add(
        panel,
        Spec::label(message).text_layout(TextAlign::Center, true),
    );
    let row = ui.add(
        panel,
        Spec::group().arrange(Arrange::Stack {
            axis: Axis::Horizontal,
            spacing: look.spacing,
            align: Align::Center,
            cross: Cross::Center,
        }),
    );
    let yes = ui.add(row, Spec::button(yes));
    let no = ui.add(row, Spec::button(no));
    ui.set_default_focus(screen, no);
    Confirm {
        screen,
        message,
        yes,
        no,
    }
}
