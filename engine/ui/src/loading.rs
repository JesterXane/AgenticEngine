//! The engine's pack loading and failure screens (track G, M16; `DECISIONS.md`, "Track G, M1
//! UI, M14 save slots, M16 loading ...": the page draws the Wasm download bar, the engine draws
//! pack loading; a failure ends in a Retry button). Built from the UI's own widgets; the game
//! feeds it its loader's progress each step ([`LoadingScreen::show`]) and retries the group when
//! [`LoadingScreen::retry`] is activated.
//!
//! Content (the design's judgment, accepted): the game's title, a bar, and "x of y MB"; no tips.

use crate::spec::{Align, Arrange, Axis, Cross, Length, Spec, TextAlign, WidgetId};
use crate::style::{NineSlice, SpriteStyle};
use crate::ui::{ScreenId, ScreenSpec, Ui};
use engine_platform::viewport::Insets;

/// How the loading screen looks: a backdrop over the whole view, the bar's track and fill, the
/// bar's size, and the spacing and padding of its column (logical pixels at UI scale 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadingLook {
    pub backdrop: SpriteStyle,
    pub track: NineSlice,
    pub fill: NineSlice,
    pub bar: (f64, f64),
    pub spacing: f64,
    pub padding: Insets,
}

/// What the screen shows: progress (`fraction` from 0 to 1, bytes `received` of `total`), or a
/// failure's message.
#[derive(Clone, Debug, PartialEq)]
pub enum LoadView {
    Loading {
        fraction: f64,
        received: u64,
        total: u64,
    },
    Failed {
        message: String,
    },
}

/// A byte count in megabytes (10^6 bytes) to one decimal place.
pub fn megabytes(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / 1e6)
}

/// The loading screen's widgets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadingScreen {
    pub screen: ScreenId,
    pub title: WidgetId,
    pub track: WidgetId,
    pub fill: WidgetId,
    pub status: WidgetId,
    pub message: WidgetId,
    pub retry: WidgetId,
    bar: (f64, f64),
}

impl LoadingScreen {
    /// Builds the screen (closed), showing an empty bar.
    pub fn new(ui: &mut Ui, look: &LoadingLook, title: &str) -> LoadingScreen {
        let screen = ui.add_screen(ScreenSpec {
            backdrop: Some(look.backdrop),
            wrap: false,
            default_focus: None,
        });
        let p = look.padding;
        let column = ui.add(
            ui.root(screen),
            Spec::group()
                .at((0.5, 0.5), (0.0, 0.0))
                .size(Length::Px(look.bar.0 + p.left + p.right), Length::Fit)
                .padding(p)
                .arrange(Arrange::Stack {
                    axis: Axis::Vertical,
                    spacing: look.spacing,
                    align: Align::Start,
                    cross: Cross::Center,
                }),
        );
        let title = ui.add(
            column,
            Spec::label(title).text_layout(TextAlign::Center, false),
        );
        let track = ui.add(
            column,
            Spec::panel(look.track).size(Length::Px(look.bar.0), Length::Px(look.bar.1)),
        );
        let fill = ui.add(
            track,
            Spec::panel(look.fill).size(Length::Px(0.0), Length::Px(look.bar.1)),
        );
        let status = ui.add(
            column,
            Spec::label("").text_layout(TextAlign::Center, false),
        );
        let message = ui.add(
            column,
            Spec::label("")
                .text_layout(TextAlign::Center, true)
                .size(Length::Fill, Length::Fit)
                .hidden(),
        );
        let retry = ui.add(column, Spec::button("Retry").hidden());
        LoadingScreen {
            screen,
            title,
            track,
            fill,
            status,
            message,
            retry,
            bar: look.bar,
        }
    }

    /// Shows progress or a failure. A failure focuses Retry.
    pub fn show(&self, ui: &mut Ui, view: &LoadView) {
        let (width, height) = self.bar;
        match view {
            LoadView::Loading {
                fraction,
                received,
                total,
            } => {
                let fraction = if fraction.is_finite() {
                    fraction.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let fill = ui
                    .spec(self.fill)
                    .clone()
                    .size(Length::Px(width * fraction), Length::Px(height));
                if *ui.spec(self.fill) != fill {
                    ui.set_spec(self.fill, fill);
                }
                ui.set_text(
                    self.status,
                    &format!("{} of {} MB", megabytes(*received), megabytes(*total)),
                );
                ui.set_visible(self.track, true);
                ui.set_visible(self.status, true);
                ui.set_visible(self.message, false);
                ui.set_visible(self.retry, false);
            }
            LoadView::Failed { message } => {
                ui.set_text(self.message, message);
                ui.set_visible(self.track, false);
                ui.set_visible(self.status, false);
                ui.set_visible(self.message, true);
                ui.set_visible(self.retry, true);
                ui.focus(self.retry);
            }
        }
    }
}
