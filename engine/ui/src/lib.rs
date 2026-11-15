//! UI layer: retained screens, layout, focus and widgets (track G, M1).
//!
//! Design: `docs/design/g-ui-saves-loading.md` and the track G decisions in `DECISIONS.md`
//! ("Track G, M1 UI, M14 save slots, M16 loading, M4 depth and M6 animation"); the system's
//! spec is `docs/spec/ui.md`.
//!
//! A game builds screens of widgets ([`Spec`]) in a [`Ui`], steps it in its fixed step with its
//! input frame ([`Ui::step`], so menus replay exactly), and syncs it into its scene's screen
//! pass ([`Ui::sync`]), registering the texts it returns with the renderer.

mod draw;
pub mod focus;
mod fonts;
mod layout;
pub mod lines;
pub mod loading;
pub mod modal;
pub mod reveal;
pub mod slot_screen;
mod spec;
mod style;
mod text_field;
pub mod touch;
mod ui;

pub use draw::TextChanges;
pub use fonts::{Fonts, Measured};
pub use spec::{
    Align, Arrange, Axis, CharFilter, Cross, Direction, Kind, Length, Neighbour, Place, Spec,
    TextAlign, WidgetId,
};
pub use style::{
    ButtonLook, ChoiceLook, NineSlice, Rect, SliderLook, SpriteStyle, TextFieldLook, TextStyle,
    Theme, ToggleLook, UiSettings,
};
pub use ui::{InputMode, Repeat, ScreenId, ScreenSpec, TextEnd, Ui, UiBindings, UiConfig, UiEvent};
